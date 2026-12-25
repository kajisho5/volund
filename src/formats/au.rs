//! AU（Audio Unit、バージョン 2）の口。変換の部品を通さず、macOS の決まりに直接つなぐ

pub mod abi;
pub(crate) mod mac;
#[cfg(target_os = "macos")]
mod view;

use super::{Unit, apart, complain, hush, list};
#[cfg(target_os = "macos")]
use crate::effect::Effect;
#[cfg(target_os = "macos")]
use crate::glue::Knobs;
use crate::glue::{Curve, ParamInfo};
use crate::memory::Buffer;
use crate::runtime::atom::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicU64};
use crate::runtime::denormals::NoDenormals;
use crate::runtime::engine::{Io, Place};
use crate::runtime::inspect::Inspector;
use crate::runtime::keys::Message;
use crate::runtime::instance::{ASK_REPORT, ASK_RESTART, Instance, Product, Stage, catch_panics, lock, shielded};
use crate::runtime::room::Room;
use crate::runtime::text::copy_text;
use abi::Answer;
use mac::{Mac, Ref};
use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock, Weak};

const FIRST_RATE: f64 = 44100.0; // ホストが決めるまでの、サンプルレート
const FIRST_FRAMES: u32 = 1156; // ホストが決めるまでの、1 ブロックのいちばん大きい長さ。macOS の決まりの値
const ENDLESS: f64 = 3600.0; // ずっと続く残響の長さ（秒）。無限大だと、整数に直すホストで壊れる
const SAMPLE: usize = size_of::<f32>();

/// 口の並び。formats と sources の番号
const MAIN: usize = 0;
const SIDE: usize = 1;
const OUTPUT: usize = 2;

// ---- 音声スレッドに見せるもの ------------------------------------------------

/// メインスレッドが差し替えて、音声スレッドが読むもの。どちらも、相手を待たない
struct Shown<T> {
    now: AtomicPtr<T>, // null なら、ない
    all: Mutex<Vec<NonNull<T>>>, // 今のものと、まだ捨てていない前のもの
}

impl<T> Shown<T> {
    fn new() -> Self {
        Shown { now: AtomicPtr::new(null_mut()), all: Mutex::default() }
    }

    /// # Safety
    /// 部屋（`Unit::room`）に入っている間だけ使うこと
    #[inline]
    unsafe fn get(&self) -> Option<&T> {
        // SAFETY: change() は、だれも部屋にいないときにだけ捨てる
        unsafe { self.now.load(Ordering::Acquire).as_ref() }
    }

    /// 前のものを見て、次のものを決める。前のものを捨てるのは、音声スレッドが使い終わってから
    fn change<S>(&self, room: &Room<S>, next: impl FnOnce(Option<&T>) -> Option<T>) {
        let mut all = lock(&self.all);
        // SAFETY: 捨てるのはこの関数だけで、ほかのスレッドのこの関数は、鍵を待っている
        let next = next(unsafe { self.now.load(Ordering::Acquire).as_ref() }).map(|x| NonNull::from(Box::leak(Box::new(x))));
        self.now.store(next.map_or(null_mut(), NonNull::as_ptr), Ordering::Release);
        all.extend(next);
        if all.len() > usize::from(next.is_some())
            && let Some(_guest) = room.try_enter()
        {
            all.retain(|x| {
                let keep = Some(*x) == next;
                if !keep {
                    // SAFETY: Box から作ったもの。部屋にはだれもいないので、もう使われていない
                    drop(unsafe { Box::from_raw(x.as_ptr()) });
                }
                keep
            });
        }
    }

    /// 今のものの写し。どのスレッドから呼んでもよい
    fn copy(&self) -> Option<T>
    where
        T: Copy,
    {
        let _all = lock(&self.all);
        // SAFETY: 捨てるのは、この鍵を持っているときだけ
        unsafe { self.now.load(Ordering::Acquire).as_ref().copied() }
    }
}

impl<T> Drop for Shown<T> {
    fn drop(&mut self) {
        for x in lock(&self.all).drain(..) {
            // SAFETY: Box から作ったもの。自分が消えるので、もう使われない
            drop(unsafe { Box::from_raw(x.as_ptr()) });
        }
    }
}

/// 入力の音の、取り寄せ先
#[derive(Clone, Copy)]
enum Source {
    Unit(abi::Connection),
    Function(abi::Pull, *mut c_void),
}

// ---- つまみに届いた変化 -------------------------------------------------------

/// 決めた時刻に動くもの。時刻は、ブロックの頭から数えたサンプル
#[derive(Clone, Copy)]
pub(crate) struct Move {
    param: usize,
    order: usize, // 届いた順
    start: f64,
    end: f64, // start と同じなら、線ではなく、その時刻に跳ぶ
    from: f64,
    to: f64,
    now: f64, // どこまで動かしたか
    done: bool,
}

impl Move {
    fn at(&self, x: f64) -> f64 {
        if x >= self.end { self.to } else { self.from + (self.to - self.from) * (x - self.start) / (self.end - self.start) }
    }

    /// 時刻 `x` まで進める
    fn advance(&mut self, x: f64, stage: &mut Stage, it: &Instance) {
        if self.done || self.start > x {
            return;
        }
        let now = x.min(self.end);
        let step = it.param(self.param).curve == Curve::Step;
        if now > self.now && !step {
            stage.along(it, self.param, self.at(now) - self.at(self.now), now - self.now);
        }
        self.now = self.now.max(now);
        self.done = x >= self.end;
        // 段階のあるものは、途中の段階を通らない
        stage.change(it, self.param, if step && !self.done { self.from } else { self.at(now) });
    }
}

/// ホストが動かしたつまみ。AU では、どのスレッドからでも、いつでも届く
pub(crate) struct Turned {
    values: Box<[AtomicU64]>, // 次のブロックの頭での値。f64 のビット
    marks: Box<[AtomicU64]>,  // その値が新しいもの。1 つのつまみが 1 ビット
    any: AtomicBool,          // marks のどれかが立っているか
    timed: Room<Vec<Move>>,   // 時刻の決まっているもの。場所は初めに取ってあり、増えない
}

impl Turned {
    pub(crate) fn new(params: usize) -> Self {
        let zeros = |n| (0..n).map(|_| AtomicU64::new(0)).collect();
        Turned { values: zeros(params), marks: zeros(params.div_ceil(64)), any: AtomicBool::new(false), timed: Room::new(Self::list(params)) }
    }
    fn list(params: usize) -> Vec<Move> {
        Vec::with_capacity(2 * params + 64)
    }

    /// 試験で、読み書きの場所を見分ける。手順（src/tests/order.rs）の番号の順
    #[cfg(test)]
    pub(crate) fn spots(&self) -> Vec<usize> {
        vec![self.marks[0].place(), self.any.place(), self.values[0].place()]
    }

    pub(crate) fn set(&self, i: usize, x: f64) {
        self.values[i].store(x.to_bits(), Ordering::Relaxed);
        self.marks[i / 64].fetch_or(1 << (i % 64), Ordering::Release);
        self.any.swap(true, Ordering::Release); // store だと、2 本のスレッドが続けて回したとき、前の人の印が見えないことがある
    }

    /// 時刻の決まっている変化。置き場がなければ、最後の値だけは合うようにする
    fn plan(&self, mut m: Move) {
        let Some(mut timed) = self.timed.try_enter() else { return self.set(m.param, m.to) };
        m.order = timed.len();
        if timed.len() < timed.capacity() {
            timed.push(m);
        } else if let Some(last) = timed.iter_mut().rev().find(|x| x.param == m.param) {
            (last.to, last.end) = (m.to, last.end.max(m.end));
        } else {
            self.set(m.param, m.to);
        }
    }

    /// まだ音に届いていないものを忘れる
    fn clear(&self) {
        self.any.swap(false, Ordering::Acquire);
        for marks in &self.marks {
            marks.swap(0, Ordering::Relaxed);
        }
        if let Some(mut timed) = self.timed.enter() {
            timed.clear();
        }
    }

    /// 音声スレッドで受け取る。`moves` は空であること
    #[inline]
    pub(crate) fn take(&self, stage: &mut Stage, it: &Instance, moves: &mut Vec<Move>) {
        if self.any.load(Ordering::Relaxed) {
            self.take_marks(stage, it);
        }
        if let Some(mut timed) = self.timed.try_enter()
            && !timed.is_empty()
        {
            std::mem::swap(&mut *timed, moves);
            moves.sort_unstable_by(|a, b| a.start.total_cmp(&b.start).then(a.order.cmp(&b.order)));
        }
    }

    /// 知らせを消してから、印を取る。逆の順に届くと、その間に回した分の印だけが残って、音に届かない（src/tests/order.rs）
    fn take_marks(&self, stage: &mut Stage, it: &Instance) {
        self.any.swap(false, Ordering::Acquire);
        for (word, marks) in self.marks.iter().enumerate() {
            let mut left = marks.swap(0, Ordering::Acquire);
            while left != 0 {
                let i = 64 * word + left.trailing_zeros() as usize;
                left &= left - 1;
                stage.change(it, i, f64::from_bits(self.values[i].load(Ordering::Relaxed)));
            }
        }
    }
}

// ---- 音符 -----------------------------------------------------------------------

/// 届いた音符：ブロックの頭から数えた時刻、届いた順、中身
pub(crate) type Played = Vec<(u32, u32, Message)>;
const MOST_NOTES: usize = 1024;

/// ホストが弾いた音符。描画のスレッドのほか、画面の鍵盤からも届く
pub(crate) struct Struck {
    list: Room<Played>, // 場所は初めに取ってあり、増えない
    /// 受け取れなかったものがある。離した知らせかもしれないので、全部を離して、ペダルも戻す。
    /// 消すのは、部屋の中で、列を空にするときだけ。別々にすると、押した知らせだけが残って、鳴り続けることがある（src/tests/order.rs）
    lost: AtomicBool,
}

impl Struck {
    pub(crate) fn new(notes: bool) -> Self {
        Struck { list: Room::new(Self::list(notes)), lost: AtomicBool::new(false) }
    }
    pub(crate) fn list(notes: bool) -> Played {
        Vec::with_capacity(if notes { MOST_NOTES } else { 0 })
    }
    /// 試験で、読み書きの場所を見分ける。手順（src/tests/order.rs）の番号の順
    #[cfg(test)]
    pub(crate) fn spots(&self) -> Vec<usize> {
        vec![self.lost.place(), self.list.spots()[0]]
    }
    pub(crate) fn push(&self, time: u32, message: Message) {
        // 中にいる人は、1 つ足すか、列を取り替えるだけなので、すぐに出る
        for _ in 0..10_000 {
            let Some(mut list) = self.list.try_enter() else {
                std::hint::spin_loop();
                continue;
            };
            if list.len() == list.capacity() {
                self.lost.swap(true, Ordering::Relaxed);
                return;
            }
            let order = list.len() as u32;
            return list.push((time, order, message));
        }
        self.lost.swap(true, Ordering::Relaxed);
    }
    fn clear(&self) {
        if let Some(mut list) = self.list.enter() {
            list.clear();
            self.lost.swap(false, Ordering::Relaxed);
        }
    }
    /// 音声スレッドで受け取る。`played` は空であること
    pub(crate) fn take(&self, played: &mut Played) {
        let Some(mut list) = self.list.try_enter() else { return }; // 次のブロックで受け取る。印も、そのときに見る
        std::mem::swap(&mut *list, played);
        let lost = self.lost.load(Ordering::Relaxed) && self.lost.swap(false, Ordering::Relaxed);
        drop(list);
        played.sort_unstable_by_key(|x| (x.0, x.1));
        if lost {
            played.clear();
            played.push((0, 0, Message::Cut { channel: None, key: None }));
            played.extend((0..16).map(|channel| (0, 0, Message::Calm { channel })));
        }
    }
}

// ---- メインスレッドへの呼び鈴 -------------------------------------------------

/// 音声スレッドで起きたことを、メインスレッドに知らせる。鳴らすだけなら、待つことも、メモリを確保することもない
struct Bell {
    mac: &'static Mac,
    source: *mut c_void,
}

impl Bell {
    fn new(mac: &'static Mac, au: Weak<Au>) -> Option<Self> {
        unsafe extern "C" fn answer(to: *mut c_void) {
            // SAFETY: to は、下で渡したもの。forget() までは生きている
            let au = unsafe { &*to.cast::<Weak<Au>>() }.upgrade();
            if let Some(au) = au {
                let _ = shielded(|| au.serve());
            }
        }
        unsafe extern "C" fn forget(to: *mut c_void) {
            // SAFETY: 下で Box から作ったもの。もう鳴らない
            let _ = shielded(|| drop(unsafe { Box::from_raw(to.cast::<Weak<Au>>()) }));
        }
        // SAFETY: どれも、macOS の決まりのとおりに渡す。au は、もう鳴らなくなってから、forget() で放す
        unsafe {
            let source = (mac.dispatch_source_create)(mac._dispatch_source_type_data_add, 0, 0, mac._dispatch_main_q);
            if source.is_null() {
                return None;
            }
            (mac.dispatch_set_context)(source, Box::into_raw(Box::new(au)).cast());
            (mac.dispatch_set_finalizer_f)(source, forget);
            (mac.dispatch_source_set_event_handler_f)(source, answer);
            (mac.dispatch_resume)(source);
            Some(Bell { mac, source })
        }
    }
    fn ring(&self) {
        // SAFETY: source は、自分が消えるまでは生きている
        unsafe { (self.mac.dispatch_source_merge_data)(self.source, 1) };
    }
}
impl Drop for Bell {
    fn drop(&mut self) {
        // SAFETY: new() で作ったもの
        unsafe {
            (self.mac.dispatch_source_cancel)(self.source);
            (self.mac.dispatch_release)(self.source);
        }
    }
}

// ---- プラグイン 1 個 ----------------------------------------------------------

/// 音声スレッドが使う場所
struct Desk {
    memory: Buffer<f32>, // 取り寄せた音を置く。1 チャンネルに `length` 個ずつ、主、サイドチェーンの順
    length: usize,
    moves: Vec<Move>, // このブロックで動くつまみ
    played: Played,   // このブロックで弾く音符
}

struct Listener {
    id: u32,
    call: abi::Listener,
    user: *mut c_void,
}

/// 頭に、入口の関数の表がある。ホストは、ここを指すポインターで呼ぶ
#[repr(C)]
pub(crate) struct Au {
    interface: abi::Interface,
    mac: &'static Mac,
    instance: AtomicPtr<c_void>, // ホストの側から見た、この AU。open() で届く
    unit: Unit<Desk>,
    inspector: OnceLock<Inspector>,
    started: AtomicBool,
    formats: Mutex<[abi::Format; 3]>, // 主の入力、サイドチェーン、出力
    most_frames: AtomicU32,
    sources: [Shown<Source>; 2],
    watchers: Shown<Vec<(abi::Pull, *mut c_void)>>, // 描画の前とあとに知らせる先
    song: Shown<abi::HostCallbacks>,
    turned: Turned,
    struck: Struck,
    reset: AtomicBool, // 次のブロックの頭で、残響などを忘れる
    error: AtomicI32,  // いちばん新しい描画の失敗。読まれると消える
    listeners: Mutex<Vec<Listener>>,
    preset: Mutex<(i32, String)>,
    edited: Box<[AtomicBool]>, // 製品が決めた値のうち、まだホストに伝えていないもの
    edits: AtomicBool,         // そのどれかがあるか
    told: [AtomicU32; 2],      // ホストに伝えてある、遅延と残響
    bell: OnceLock<Bell>,
    rung: AtomicBool,
    #[cfg(target_os = "macos")]
    own: Weak<Au>,
    #[cfg(target_os = "macos")]
    windows: Mutex<Vec<Arc<view::Opened>>>,
}

// SAFETY: ホストは、どのスレッドからでも呼ぶ。中のポインターは、ホストか macOS のもので、決まりのとおりなら、どのスレッドで使ってもよい。
// 中身を変えるものは、どれも、atomic か、鍵か、部屋の中にある
unsafe impl Send for Au {}
// SAFETY: 同じ
unsafe impl Sync for Au {}

type Done = Result<(), Answer>;

impl Au {
    /// 数え（`Arc`）を 1 つ持った形で返す。close() が返す
    fn make(product: Product, mac: &'static Mac) -> *const Au {
        let (params, notes) = (product.info.params.len(), product.info.notes);
        let unit = Unit::new(product, |_| Desk { memory: Buffer::default(), length: 0, moves: Turned::list(params), played: Struck::list(notes) });
        let format = |channels: usize| abi::Format::usual(FIRST_RATE, channels.max(1) as u32);
        let (main, side) = (unit.it.main_channels(), unit.it.side_channels());
        let au = Arc::new_cyclic(|_own| Au {
            interface: abi::Interface { open, close, lookup: if notes { lookup_notes } else { lookup }, reserved: null_mut() },
            mac,
            instance: AtomicPtr::new(null_mut()),
            unit,
            inspector: OnceLock::new(),
            started: AtomicBool::new(false),
            formats: Mutex::new([format(main), format(side), format(main)]),
            most_frames: AtomicU32::new(FIRST_FRAMES),
            sources: [Shown::new(), Shown::new()],
            watchers: Shown::new(),
            song: Shown::new(),
            turned: Turned::new(params),
            struck: Struck::new(notes),
            reset: AtomicBool::new(false),
            error: AtomicI32::new(0),
            listeners: Mutex::default(),
            preset: Mutex::new((-1, "Untitled".into())),
            edited: (0..params).map(|_| AtomicBool::new(false)).collect(),
            edits: AtomicBool::new(false),
            told: [AtomicU32::new(0), AtomicU32::new(0)],
            bell: OnceLock::new(),
            rung: AtomicBool::new(false),
            #[cfg(target_os = "macos")]
            own: _own.clone(),
            #[cfg(target_os = "macos")]
            windows: Mutex::default(),
        });
        // SAFETY: 数えがなくなるまで、場所は変わらない
        let _ = au.inspector.set(unsafe { Unit::inspector(&raw const au.unit) });
        if let Some(bell) = Bell::new(mac, Arc::downgrade(&au)) {
            let _ = au.bell.set(bell);
        }
        Arc::into_raw(au)
    }

    fn it(&self) -> &Instance {
        &self.unit.it
    }
    fn is_started(&self) -> bool {
        self.started.load(Ordering::Relaxed)
    }
    fn index_of(&self, param: u32) -> Result<usize, Answer> {
        self.it().index_of(param).ok_or(Answer::INVALID_PARAMETER)
    }

    // ---- 始まりと終わり ----

    fn start(&self) -> Done {
        if self.is_started() {
            return Ok(());
        }
        let [input, side, output] = *lock(&self.formats);
        let sides = if self.it().info().sidechain { side.channels as usize } else { 0 };
        let apart = input.channels != output.channels && !self.it().info().instrument;
        if apart || !self.it().layout(output.channels as usize, sides) {
            return Err(Answer::FORMAT_NOT_SUPPORTED);
        }
        let mut sound = self.unit.room.enter().ok_or(Answer::NOT_STARTABLE)?;
        let (stage, desk) = sound.both();
        let length = self.most_frames.load(Ordering::Relaxed) as usize;
        let size = length.checked_mul(output.channels as usize + sides).ok_or(Answer::NOT_STARTABLE)?;
        desk.memory = Buffer::new(size).map_err(|_| Answer::NOT_STARTABLE)?;
        desk.length = length;
        self.turned.clear(); // 値は、もう Instance が覚えている
        self.struck.clear();
        self.reset.store(false, Ordering::Relaxed);
        let started = self.it().activate(stage, output.rate);
        drop(sound);
        if started {
            self.started.store(true, Ordering::Release);
            self.tell_times();
        }
        self.serve_reports();
        if started { Ok(()) } else { Err(Answer::NOT_STARTABLE) }
    }

    fn stop(&self) {
        if self.started.swap(false, Ordering::AcqRel) {
            self.unit.stop();
        }
    }

    /// 作り直しが要る変化があったので、自分で止めて、始め直す。その間の描画は、無音になる
    fn restart(&self) {
        if !self.is_started() || !self.it().is_active() {
            return;
        }
        if let Some(mut sound) = self.unit.room.enter() {
            let rate = sound.stage.rate();
            self.it().deactivate(&mut sound.stage);
            self.it().activate(&mut sound.stage, rate);
        }
    }

    // ---- ホストに伝えること ----

    fn ring(&self) {
        if let Some(bell) = self.bell.get()
            && !self.rung.swap(true, Ordering::AcqRel)
        {
            bell.ring();
        }
    }
    /// 頼みごとが溜まっていたら、メインスレッドを呼ぶ
    #[inline]
    fn ring_if_asked(&self) {
        if self.it().asks(ASK_RESTART | ASK_REPORT) || self.edits.load(Ordering::Relaxed) || self.has_new_times() {
            self.ring();
        }
    }

    /// 溜まっている頼みごとを、メインスレッドで片付ける
    fn serve(&self) {
        self.rung.swap(false, Ordering::AcqRel); // store だと、下の頼みごとを、消す前に読んでしまうことがある
        if self.it().takes(ASK_RESTART) {
            self.it().restart_asked();
            self.restart();
        }
        self.serve_reports();
        if self.edits.swap(false, Ordering::Acquire) {
            for (i, edited) in self.edited.iter().enumerate() {
                if edited.swap(false, Ordering::Relaxed) {
                    // 利用者がつまみを動かしたのと同じ形で伝えると、ホストが自動化として記録できる
                    for kind in [abi::BEGIN_GESTURE, abi::VALUE_CHANGE, abi::END_GESTURE] {
                        self.tell(i, kind);
                    }
                }
            }
        }
        self.tell_times();
    }
    fn serve_reports(&self) {
        if self.it().takes(ASK_REPORT) {
            while let Some(text) = self.it().report() {
                complain(&text);
            }
        }
    }

    fn tell(&self, i: usize, kind: u32) {
        let instance = self.instance.load(Ordering::Relaxed);
        if !instance.is_null() {
            let event = abi::Event { kind, instance, param: self.it().param(i).n, scope: abi::GLOBAL, element: 0 };
            // SAFETY: event は、呼び終わるまで生きている。初めの 2 つは、だれからの知らせとも決めないという印
            unsafe { (self.mac.AUEventListenerNotify)(null_mut(), null_mut(), &event) };
        }
    }

    fn times(&self) -> [u32; 2] {
        [self.it().latency(), self.it().tail()]
    }
    fn has_new_times(&self) -> bool {
        let [latency, tail] = &self.told;
        self.times() != [latency.load(Ordering::Relaxed), tail.load(Ordering::Relaxed)]
    }
    /// 遅延と残響の長さが、伝えてあるものと違っていたら伝える
    fn tell_times(&self) {
        for ((now, told), id) in self.times().into_iter().zip(&self.told).zip([abi::LATENCY, abi::TAIL_TIME]) {
            if told.swap(now, Ordering::Relaxed) != now {
                self.changed(id, abi::GLOBAL, 0);
            }
        }
    }

    /// 性質が変わったことを伝える。伝える先が、この中で自分を外してもよいように、写しを取ってから呼ぶ
    fn changed(&self, id: u32, scope: u32, element: u32) {
        let to: Vec<_> = lock(&self.listeners).iter().filter(|x| x.id == id).map(|x| (x.call, x.user)).collect();
        for (call, user) in to {
            // SAFETY: ホストが頼んだとおりに呼ぶ
            unsafe { call(user, self.instance.load(Ordering::Relaxed), id, scope, element) };
        }
    }

    // ---- つまみ ----

    /// AU の値は 32 ビットなので、読んだ値をそのまま書き戻されたら、元の細かい値のままにする
    fn precise(&self, i: usize, x: f32) -> f64 {
        let now = self.it().value(i);
        if now as f32 == x { now } else { x.into() }
    }

    fn turn(&self, i: usize, x: f32, time: u32) -> Done {
        if !x.is_finite() {
            return Err(Answer::INVALID_NUMBER);
        }
        let x = self.precise(i, x);
        self.it().show(i, x);
        if time == 0 || !self.is_started() {
            self.turned.set(i, x);
        } else {
            let time = f64::from(time);
            self.turned.plan(Move { param: i, order: 0, start: time, end: time, from: x, to: x, now: time, done: false });
        }
        self.ring_if_asked();
        Ok(())
    }

    /// # Safety
    /// `e` は、ホストが用意した正しいもの
    unsafe fn schedule(&self, e: &abi::ParamEvent) -> Done {
        let i = self.param_at(e.param, e.scope, e.element)?;
        match e.kind {
            abi::IMMEDIATE => {
                // SAFETY: 呼ぶ側の約束どおり。中身は、種類で決まる
                let to = unsafe { e.values.jump };
                self.turn(i, to.value, to.time)
            }
            abi::RAMPED => {
                // SAFETY: 同じ
                let line = unsafe { e.values.ramp };
                if !line.from.is_finite() || !line.to.is_finite() {
                    return Err(Answer::INVALID_NUMBER);
                }
                if line.frames == 0 || !self.is_started() {
                    return self.turn(i, line.to, line.start.max(0) as u32);
                }
                let (start, from, to) = (f64::from(line.start), line.from.into(), line.to.into());
                self.turned.plan(Move { param: i, order: 0, start, end: start + f64::from(line.frames), from, to, now: start.max(0.0), done: false });
                Ok(())
            }
            _ => Err(Answer::BAD_ARGUMENT),
        }
    }

    fn param_at(&self, param: u32, scope: u32, element: u32) -> Result<usize, Answer> {
        match (scope, element) {
            (abi::GLOBAL, 0) => self.index_of(param),
            (abi::GLOBAL, _) => Err(Answer::INVALID_ELEMENT),
            _ => Err(Answer::INVALID_SCOPE),
        }
    }

    // ---- 音 ----

    /// ホストが教える、曲の速さと位置
    ///
    /// # Safety
    /// 部屋に入っている間に呼ぶこと
    unsafe fn place(&self) -> Place {
        let mut p = Place::default();
        // SAFETY: 呼ぶ側の約束どおり。呼ぶ関数は、ホストが、描画の間はいつでも呼べるものとして渡した
        unsafe {
            let Some(song) = self.song.get() else { return p };
            let (user, t) = (song.user, &mut p.transport);
            let (mut a, mut b) = (0.0, 0.0);
            if song.beat.is_some_and(|f| f(user, &mut a, &mut b) == Answer::OK) {
                (t.beat, t.tempo) = (a, b);
            }
            let (mut next, mut upper, mut lower, mut bar) = (0, 0.0, 0, 0.0);
            if song.bar.is_some_and(|f| f(user, &mut next, &mut upper, &mut lower, &mut bar) == Answer::OK) {
                (t.numerator, t.denominator, t.bar) = (upper as u32, lower, bar);
                p.has_bar = true;
            }
            let (mut playing, mut recording, mut changed, mut sample, mut cycling) = (0, 0, 0, 0.0, 0);
            let known = match (song.recording, song.playing) {
                (Some(f), _) => f(user, &mut playing, &mut recording, &mut changed, &mut sample, &mut cycling, &mut a, &mut b),
                (_, Some(f)) => f(user, &mut playing, &mut changed, &mut sample, &mut cycling, &mut a, &mut b),
                _ => Answer::BROKEN,
            };
            if known == Answer::OK {
                t.playing = playing != 0;
                p.sample = Some(sample as i64);
            }
        }
        p
    }

    /// 入力の音を取り寄せる。つながっていなければ None
    ///
    /// # Safety
    /// 部屋に入っている間に呼ぶこと。`memory` からは、チャンネルごとに `length` 個ずつ使える。`frames` は `length` 以下
    unsafe fn pull(&self, port: usize, memory: *mut f32, length: usize, channels: usize, time: *const abi::Time, frames: usize) -> Result<Option<[*const f32; 2]>, Answer> {
        // SAFETY: 呼ぶ側の約束どおり。この関数の中は、どれも同じ
        let Some(source) = (unsafe { self.sources[port].get() }) else { return Ok(None) };
        let bytes = (frames * SAMPLE) as u32;
        // SAFETY: チャンネルは 2 つまでなので、memory の中を指す
        let place = |c: usize| if c < channels { unsafe { memory.add(c * length) } } else { null_mut() };
        let list = [0, 1].map(|c| abi::Buffer { channels: 1, bytes, data: place(c).cast() });
        let mut to = abi::Buffers { count: channels as u32, list };
        let (mut flags, list) = (0, (&raw mut to).cast::<abi::Buffers>());
        // SAFETY: どれも、呼び終わるまで生きている
        let answer = unsafe {
            match *source {
                Source::Unit(from) => (self.mac.AudioUnitRender)(from.from, &mut flags, time, from.from_bus, frames as u32, list),
                Source::Function(pull, user) => pull(user, &mut flags, time, port as u32, frames as u32, list),
            }
        };
        if answer != Answer::OK {
            return Err(answer);
        }
        // 取り寄せた先は、自分の場所を指すように書き換えてもよい。「無音」の印が付いていても、中身のほうを信じる
        let mut from = [null(); 2];
        for (c, (from, got)) in from.iter_mut().zip(&to.list).enumerate().take(channels) {
            let have = (got.bytes as usize / SAMPLE).min(frames);
            if got.data == place(c).cast() {
                // SAFETY: 自分の場所の中。書かれなかった所は、前のブロックの音なので消す
                unsafe { place(c).add(have).write_bytes(0, frames - have) };
            } else if have < frames {
                continue; // 足りない分は読めないので、無音とみなす
            }
            *from = got.data.cast::<f32>().cast_const();
        }
        Ok(Some(from))
    }

    /// 描画の前の確かめ。通ったら、ブロックの長さを書く
    ///
    /// # Safety
    /// `to` は、ホストが用意した正しいもの
    unsafe fn check(&self, bus: u32, frames: u32, to: *mut abi::Buffers) -> Done {
        if !self.is_started() {
            return Err(Answer::NOT_STARTED);
        }
        if frames > self.most_frames.load(Ordering::Relaxed) {
            return Err(Answer::TOO_MANY_FRAMES);
        }
        if bus != 0 {
            return Err(Answer::INVALID_ELEMENT);
        }
        // SAFETY: 呼ぶ側の約束どおり
        let list = unsafe { buffers(to) };
        let bytes = frames * SAMPLE as u32;
        if list.len() != self.it().main_channels() || list.iter().any(|b| !b.data.is_null() && b.bytes < bytes) {
            return Err(Answer::BAD_ARGUMENT);
        }
        list.iter_mut().for_each(|b| b.bytes = bytes);
        Ok(())
    }

    /// # Safety
    /// 渡されるものは、macOS の決まりのとおり、ホストが用意した正しいもの
    unsafe fn render(&self, flags: *mut u32, time: *const abi::Time, bus: u32, frames: u32, to: *mut abi::Buffers) -> Answer {
        if time.is_null() || to.is_null() {
            return Answer::BAD_ARGUMENT;
        }
        let mut unused = 0;
        let flags = if flags.is_null() { &raw mut unused } else { flags };
        let Some(mut sound) = self.unit.room.try_enter() else {
            // 始め直している途中。無音で通す
            // SAFETY: 呼ぶ側の約束どおり。この関数の中は、どれも同じ
            return unsafe { quiet(flags, frames, to) };
        };
        // SAFETY: 同じ
        if let Err(why) = unsafe { self.check(bus, frames, to) } {
            self.error.store(why.0, Ordering::Relaxed);
            return why;
        }
        // SAFETY: 同じ
        let tell = |more: u32| unsafe {
            for (call, user) in self.watchers.get().into_iter().flatten() {
                let mut flags = *flags | more;
                call(*user, &mut flags, time, bus, frames, to);
            }
        };
        tell(abi::PRE_RENDER); // ホストは、この中でつまみを動かすことがある
        let (stage, desk) = sound.both();
        // SAFETY: 同じ
        let answer = unsafe { self.compute(stage, desk, flags, time, frames as usize, to) };
        if answer != Answer::OK {
            self.error.store(answer.0, Ordering::Relaxed);
        }
        tell(if answer == Answer::OK { abi::POST_RENDER } else { abi::POST_RENDER | abi::RENDER_FAILED });
        drop(sound);
        self.ring_if_asked();
        answer
    }

    /// # Safety
    /// [`Au::render`] と同じ。check() が通っていること
    unsafe fn compute(&self, stage: &mut Stage, desk: &mut Desk, flags: *mut u32, time: *const abi::Time, frames: usize, to: *mut abi::Buffers) -> Answer {
        let _guard = NoDenormals::new();
        let (it, length) = (self.it(), desk.length);
        let (main, sides) = (it.main_channels(), it.side_channels());
        let memory = desk.memory.as_mut_ptr();
        // SAFETY: 呼ぶ側の約束どおり。memory には、主とサイドチェーンの全部のチャンネルが、length 個ずつある。この関数の中は、どれも同じ
        unsafe {
            let input = if it.info().instrument {
                Ok(None)
            } else {
                self.pull(MAIN, memory, length, main, time, frames).and_then(|x| x.ok_or(Answer::NO_CONNECTION).map(Some))
            };
            // サイドチェーンが取れなくても、主の音は止めない
            let side = if sides > 0 { self.pull(SIDE, memory.add(main * length), length, sides, time, frames).ok().flatten() } else { None };
            let mut outs = [null_mut(); 2];
            for (c, (to, out)) in buffers(to).iter_mut().zip(&mut outs).enumerate() {
                if to.data.is_null() {
                    to.data = memory.add(c * length).cast(); // 置き場は、こちらに任されている
                }
                *out = to.data.cast();
            }
            let outs = &outs[..main];
            let heard = input.and_then(|input| {
                if !it.is_active() {
                    return Err(Answer::BROKEN);
                }
                let input = input.as_ref().map_or(&[][..], |input| &input[..main]);
                let side = side.as_ref().map_or(&[][..], |side| &side[..sides]);
                let events = (&mut desk.moves, &mut desk.played);
                shielded(|| self.run(stage, events, input, side, outs, frames)).map_err(|_| {
                    it.fail(stage);
                    Answer::BROKEN
                })
            });
            if heard.is_err() {
                desk.moves.clear();
                desk.played.clear();
                hush(outs, frames);
            }
            *flags = if matches!(heard, Ok(true)) { *flags & !abi::IS_SILENCE } else { *flags | abi::IS_SILENCE };
            heard.err().unwrap_or(Answer::OK)
        }
    }

    /// 1 ブロックを計算する。返すのは、無音でない音を出したかもしれないか
    ///
    /// # Safety
    /// 部屋に入っている間に呼ぶこと。null でないポインターからは、`frames` 個の読み書きができること
    #[inline]
    unsafe fn run(&self, stage: &mut Stage, (moves, played): (&mut Vec<Move>, &mut Played), input: &[*const f32], side: &[*const f32], outs: &[*mut f32], frames: usize) -> bool {
        let it = self.it();
        if self.reset.load(Ordering::Relaxed) && self.reset.swap(false, Ordering::Relaxed) {
            stage.reset(it);
        }
        stage.begin(it, frames);
        // SAFETY: 呼ぶ側の約束どおり
        stage.place(&unsafe { self.place() });
        self.turned.take(stage, it, moves);
        if it.info().notes {
            self.struck.take(played);
        }
        let mut played = played.drain(..).peekable();
        let mut left = [null_mut(); 2];
        // SAFETY: 同じ
        let io = unsafe { Io::new(input, side, apart(outs, frames, &mut left)) };

        let run = |stage: &mut Stage, mut from, to| {
            while from < to {
                from = stage.run(&io, from, to);
                if stage.has_writes() {
                    self.note_writes(stage);
                }
            }
        };
        let mut piece = |stage: &mut Stage, mut from: usize, to: usize| {
            while let Some((time, _, message)) = played.next_if(|x| (x.0 as usize) < to) {
                run(stage, from, time as usize);
                from = from.max(time as usize);
                stage.note(message);
            }
            run(stage, from, to);
        };
        // 時刻の決まっている変化を、格子の頭ごとに読む
        let (mut at, mut next) = (0, 0);
        while moves.iter().any(|m| !m.done) {
            let head = stage.next_head(at, next);
            if head >= frames {
                break;
            }
            piece(stage, at, head);
            (at, next) = (head, head + 1);
            moves.iter_mut().for_each(|m| m.advance(head as f64, stage, it));
        }
        piece(stage, at, frames);
        played.for_each(|x| stage.note(x.2)); // このブロックより先の時刻のもの
        for mut m in moves.drain(..) {
            // 線は、ブロックの終わりまで。続きは、次のブロックでまた届く。跳ぶものは、このブロックより先の時刻でも入れておく
            m.advance(if m.start < m.end { frames as f64 } else { f64::INFINITY }, stage, it);
        }
        stage.end(it);
        stage.has_sounded()
    }

    #[cold]
    fn note_writes(&self, stage: &mut Stage) {
        stage.send_writes(self.it(), false, |i, _| {
            self.edited[i].store(true, Ordering::Relaxed);
            self.edits.store(true, Ordering::Release);
            true
        });
    }
}

/// ホストが渡した、音の場所の並び
///
/// # Safety
/// `to` は、ホストが用意した正しいもの。返したものを使っている間は、ほかで触らないこと
unsafe fn buffers<'a>(to: *mut abi::Buffers) -> &'a mut [abi::Buffer] {
    // SAFETY: 呼ぶ側の約束どおり。並びの長さは count に書いてある
    unsafe { std::slice::from_raw_parts_mut((&raw mut (*to).list).cast(), (*to).count as usize) }
}

/// # Safety
/// [`Au::render`] と同じ
#[cold]
unsafe fn quiet(flags: *mut u32, frames: u32, to: *mut abi::Buffers) -> Answer {
    // SAFETY: 呼ぶ側の約束どおり
    unsafe {
        for b in buffers(to) {
            let bytes = frames as usize * SAMPLE;
            if b.data.is_null() || (b.bytes as usize) < bytes {
                return Answer::NOT_NOW; // 渡せる場所がない
            }
            b.data.write_bytes(0, bytes);
        }
        *flags |= abi::IS_SILENCE;
    }
    Answer::OK
}

// ---- 性質 ---------------------------------------------------------------------

/// 性質の答えを書く場所。大きさは、ホストが決めている
#[derive(Clone, Copy)]
struct Reply {
    to: *mut u8,
    room: usize,
}

impl Reply {
    /// 入る分だけ写す
    ///
    /// # Safety
    /// `to` には `room` バイト書けること
    unsafe fn put<T: Copy>(self, list: &[T]) {
        // SAFETY: 呼ぶ側の約束どおり
        unsafe { self.to.copy_from_nonoverlapping(list.as_ptr().cast(), size_of_val(list).min(self.room)) };
    }
    /// ホストが書いておいた、問いの中身
    ///
    /// # Safety
    /// `to` からは `room` バイト読めること。`T` は、どんなビットの並びでも正しい値になる型
    unsafe fn question<T: Copy>(self) -> Result<T, Answer> {
        // SAFETY: 呼ぶ側の約束どおり
        if self.room < size_of::<T>() { Err(Answer::BAD_ARGUMENT) } else { Ok(unsafe { self.to.cast::<T>().read_unaligned() }) }
    }
}

/// 性質の大きさと、書けるかどうか
type Fact = Result<(usize, bool), Answer>;

/// 大きさの決まった性質。`reply` がなければ、中身は作らない
///
/// # Safety
/// [`Reply::put`] と同じ
unsafe fn one<T: Copy>(reply: Option<Reply>, writable: bool, value: impl FnOnce() -> Result<T, Answer>) -> Fact {
    if let Some(reply) = reply {
        // SAFETY: 呼ぶ側の約束どおり
        unsafe { reply.put(&[value()?]) };
    }
    Ok((size_of::<T>(), writable))
}

/// ホストが渡した中身を読む。短ければ、`least` バイトまでは 0 で補う
///
/// # Safety
/// `from` からは `size` バイト読めること。`T` は、全部のビットが 0 でも、`from` の中身でも、正しい値になる型
unsafe fn given<T: Copy>(from: *const c_void, size: u32, least: usize) -> Result<T, Answer> {
    if (size as usize) < least {
        return Err(Answer::INVALID_VALUE);
    }
    let mut x = std::mem::MaybeUninit::<T>::zeroed();
    // SAFETY: 呼ぶ側の約束どおり
    unsafe {
        x.as_mut_ptr().cast::<u8>().copy_from_nonoverlapping(from.cast(), size_of::<T>().min(size as usize));
        Ok(x.assume_init())
    }
}

impl Au {
    fn elements(&self, scope: u32) -> Result<u32, Answer> {
        match scope {
            abi::INPUT => Ok(u32::from(!self.it().info().instrument) + u32::from(self.it().info().sidechain)),
            abi::GLOBAL | abi::OUTPUT => Ok(1),
            abi::GROUP | abi::PART => Ok(0),
            _ => Err(Answer::INVALID_SCOPE),
        }
    }
    /// 音の口の番号。全体への問いは、出力のことを答える
    fn port(&self, scope: u32, element: u32) -> Result<usize, Answer> {
        match scope {
            abi::GROUP | abi::PART => Err(Answer::INVALID_SCOPE),
            _ if element >= self.elements(scope)? => Err(Answer::INVALID_ELEMENT),
            abi::INPUT => Ok(element as usize),
            _ => Ok(OUTPUT),
        }
    }
    fn rate(&self) -> f64 {
        lock(&self.formats)[OUTPUT].rate
    }
    fn bypass(&self) -> Result<usize, Answer> {
        self.it().info().params.iter().position(ParamInfo::is_bypass).ok_or(Answer::INVALID_PROPERTY)
    }

    fn describe(&self, i: usize) -> abi::ParamInfo {
        let (p, info) = (self.it().param(i), self.it().info());
        let (step, real_time) = (p.curve == Curve::Step, p.automate && !p.restart);
        let page = info.pages.iter().position(|page| page.params.contains(&p.n));
        let mut name = [0; abi::NAME];
        copy_text(&mut name, p.name);
        let when = |on, flags| if on { flags } else { 0 };
        abi::ParamInfo {
            name,
            unit_name: null(),
            clump: page.map_or(0, |page| page as u32 + 1),
            long_name: self.mac.text(p.name),
            unit: if !step { abi::GENERIC } else if p.steps == ["Off", "On"] { abi::BOOLEAN } else { abi::INDEXED },
            min: 0.0,
            max: p.host_max() as f32,
            default: p.default_host() as f32,
            flags: abi::READABLE | abi::WRITABLE | abi::HAS_LONG_NAME | abi::NAME_IS_YOURS | abi::HAS_STRINGS
                | when(page.is_some(), abi::HAS_CLUMP) | when(!step, abi::HIGH_RESOLUTION) | when(!step && real_time, abi::CAN_RAMP)
                | when(!real_time, abi::NOT_REALTIME),
        }
    }

    /// 性質を読む。`reply` がなければ、大きさと、書けるかどうかだけを答える
    ///
    /// # Safety
    /// `reply` の場所は、書いてある大きさだけ、読み書きできること
    unsafe fn read(&self, id: u32, scope: u32, element: u32, reply: Option<Reply>) -> Fact {
        let (it, mac, still) = (self.it(), self.mac, !self.is_started());
        // SAFETY: 呼ぶ側の約束どおり。この関数の中は、どれも同じ
        unsafe {
            // 口ごとにあるもの
            match id {
                abi::STREAM_FORMAT | abi::SAMPLE_RATE => {
                    let port = self.port(scope, element)?;
                    let format = || lock(&self.formats)[port];
                    return if id == abi::SAMPLE_RATE { one(reply, still, || Ok(format().rate)) } else { one(reply, still, || Ok(format())) };
                }
                abi::ELEMENT_COUNT => {
                    let count = self.elements(scope)?;
                    return one(reply, false, || Ok(count));
                }
                abi::ELEMENT_NAME if scope != abi::GLOBAL => {
                    let name = ["Input", "Sidechain", "Output"][self.port(scope, element)?];
                    return one(reply, false, || Ok(mac.text(name)));
                }
                abi::MAKE_CONNECTION | abi::SET_RENDER_CALLBACK if matches!(scope, abi::GLOBAL | abi::INPUT) => {
                    // 書くだけのもの
                    return if reply.is_some() { Err(Answer::INVALID_PROPERTY) } else { Ok((size_of::<abi::Connection>(), true)) };
                }
                abi::PARAMETER_LIST if scope != abi::GLOBAL => return self.elements(scope).map(|_| (0, false)), // つまみは、全体に付いている
                _ => {}
            }
            // 製品に 1 つずつのもの
            if scope != abi::GLOBAL {
                let unknown = self.read(id, abi::GLOBAL, element, None) == Err(Answer::INVALID_PROPERTY);
                return Err(if unknown { Answer::INVALID_PROPERTY } else { Answer::INVALID_SCOPE });
            }
            match id {
                abi::CLASS_INFO => one(reply, true, || Ok(self.save())),
                abi::PARAMETER_LIST => {
                    if let Some(reply) = reply {
                        // 番号の順。あとから足したつまみが必ず最後に来るので、順番で覚えるホストでも、前の自動化がずれない
                        let mut list: Vec<u32> = it.info().params.iter().map(|p| p.n).collect();
                        list.sort_unstable();
                        reply.put(&list);
                    }
                    Ok((size_of::<u32>() * it.info().params.len(), false))
                }
                abi::PARAMETER_INFO => {
                    let i = self.index_of(element)?;
                    one(reply, false, || Ok(self.describe(i)))
                }
                abi::VALUE_STRINGS => {
                    let steps = it.param(self.index_of(element)?).steps;
                    if steps.is_empty() {
                        return Err(Answer::INVALID_PROPERTY);
                    }
                    one(reply, false, || Ok(mac.list(&steps.iter().map(|step| mac.text(step)).collect::<Vec<_>>())))
                }
                abi::STRING_FROM_VALUE => {
                    let Some(reply) = reply else { return Ok((size_of::<abi::StringFromValue>(), false)) };
                    let mut ask: abi::StringFromValue = reply.question()?;
                    let i = self.index_of(ask.param)?;
                    let x = if ask.value.is_null() { it.value(i) } else { self.precise(i, ask.value.read_unaligned()) };
                    ask.text = mac.text(&it.param(i).format(x));
                    one(Some(reply), false, || Ok(ask))
                }
                abi::VALUE_FROM_STRING => {
                    let Some(reply) = reply else { return Ok((size_of::<abi::ValueFromString>(), false)) };
                    let mut ask: abi::ValueFromString = reply.question()?;
                    let p = it.param(self.index_of(ask.param)?);
                    let x = mac.text_of(ask.text).and_then(|text| p.parse(&text));
                    ask.value = x.ok_or(Answer::INVALID_VALUE)? as f32;
                    one(Some(reply), false, || Ok(ask))
                }
                abi::CLUMP_NAME => {
                    let Some(reply) = reply else { return Ok((size_of::<abi::NameOf>(), false)) };
                    let mut ask: abi::NameOf = reply.question()?;
                    let page = (ask.id as usize).checked_sub(1).and_then(|page| it.info().pages.get(page));
                    ask.name = mac.text(page.ok_or(Answer::INVALID_VALUE)?.name);
                    one(Some(reply), false, || Ok(ask))
                }
                abi::LATENCY => one(reply, false, || Ok(f64::from(it.latency()) / self.rate())),
                abi::TAIL_TIME => one(reply, false, || {
                    let tail = it.tail();
                    Ok(if tail == u32::MAX { ENDLESS } else { f64::from(tail.saturating_sub(it.latency())) / self.rate() })
                }),
                abi::SUPPORTED_CHANNELS => {
                    let all = [(it.info().mono, 1), (it.info().stereo, 2)].into_iter().filter(|x| x.0);
                    let all: Vec<_> = all.map(|x| abi::Channels { input: if it.info().instrument { 0 } else { x.1 }, output: x.1 }).collect();
                    if let Some(reply) = reply {
                        reply.put(&all);
                    }
                    Ok((size_of_val(&all[..]), false))
                }
                abi::INSTRUMENT_COUNT if it.info().instrument => one(reply, false, || Ok(0_u32)), // 音色は 1 つ
                abi::MAX_FRAMES => one(reply, still, || Ok(self.most_frames.load(Ordering::Relaxed))),
                abi::BYPASS => {
                    let i = self.bypass()?;
                    one(reply, true, || Ok(u32::from(it.value(i) >= 0.5)))
                }
                abi::LAST_RENDER_ERROR => one(reply, false, || Ok(self.error.swap(0, Ordering::Relaxed))),
                abi::HOST_CALLBACKS => one(reply, true, || {
                    let none = abi::HostCallbacks { user: null_mut(), beat: None, bar: None, playing: None, recording: None };
                    Ok(self.song.copy().unwrap_or(none))
                }),
                abi::ELEMENT_NAME => Err(Answer::NOT_IN_USE),
                abi::PRESENT_PRESET => one(reply, true, || {
                    let preset = lock(&self.preset);
                    Ok(abi::Preset { number: preset.0, name: mac.text(&preset.1) })
                }),
                abi::OFFLINE_RENDER => one(reply, true, || Ok(u32::from(it.is_offline()))),
                #[cfg(target_os = "macos")]
                abi::COCOA_UI => {
                    let ui = if reply.is_some() { Some(view::class(mac).ok_or(Answer::INVALID_PROPERTY)?) } else { None };
                    one(reply, false, || ui.ok_or(Answer::INVALID_PROPERTY))
                }
                #[cfg(target_os = "macos")]
                abi::SELF => one(reply, false, || Ok(std::ptr::from_ref(self))),
                abi::INSPECTOR => one(reply, false, || Ok(self.inspector.get().map_or(null(), std::ptr::from_ref))),
                _ => Err(Answer::INVALID_PROPERTY),
            }
        }
    }

    /// 性質を書く
    ///
    /// # Safety
    /// `from` からは、`size` バイト読めること。中身は、その性質の決まりのとおりであること
    unsafe fn write(&self, id: u32, scope: u32, element: u32, from: *const c_void, size: u32) -> Done {
        // SAFETY: 呼ぶ側の約束どおり。この関数の中は、どれも同じ
        unsafe {
            if !self.read(id, scope, element, None)?.1 {
                let fixed = matches!(id, abi::STREAM_FORMAT | abi::SAMPLE_RATE | abi::MAX_FRAMES);
                if !fixed {
                    return Err(Answer::NOT_WRITABLE);
                }
            }
            match id {
                abi::CLASS_INFO => self.load(given::<Ref>(from, size, size_of::<Ref>())?)?,
                abi::MAKE_CONNECTION => {
                    let from: abi::Connection = given(from, size, size_of::<abi::Connection>())?;
                    self.connect(from)?;
                    self.changed(id, abi::INPUT, from.to_bus);
                    return Ok(());
                }
                abi::SET_RENDER_CALLBACK => {
                    let from: abi::Callback = given(from, size, size_of::<abi::Callback>())?;
                    self.set_source(element, from.pull.map(|pull| Source::Function(pull, from.user)))?;
                    self.changed(id, abi::INPUT, element);
                    return Ok(());
                }
                abi::STREAM_FORMAT => return self.set_format(self.port(scope, element)?, given(from, size, 36)?, scope, element), // 最後の 4 バイトは、使わない場所
                abi::SAMPLE_RATE => {
                    let port = self.port(scope, element)?;
                    let before = lock(&self.formats)[port];
                    return self.set_format(port, abi::Format { rate: given(from, size, size_of::<f64>())?, ..before }, scope, element);
                }
                abi::MAX_FRAMES => {
                    let frames = given(from, size, size_of::<u32>())?;
                    if frames == self.most_frames.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    if self.is_started() {
                        return Err(Answer::STARTED);
                    }
                    self.most_frames.store(frames, Ordering::Relaxed);
                }
                abi::BYPASS => {
                    let i = self.bypass()?;
                    let on = given::<u32>(from, size, size_of::<u32>())? != 0;
                    self.turn(i, f32::from(u8::from(on)), 0)?;
                    self.tell(i, abi::VALUE_CHANGE);
                }
                abi::HOST_CALLBACKS => {
                    let song = given(from, size, size_of::<*mut c_void>())?; // 古いホストは、短いものを渡す
                    self.song.change(&self.unit.room, |_| Some(song));
                }
                abi::PRESENT_PRESET => {
                    let preset: abi::Preset = given(from, size, size_of::<abi::Preset>())?;
                    let name = self.mac.text_of(preset.name).filter(|_| preset.number < 0); // 0 からは、初めから入っているもの。まだない
                    *lock(&self.preset) = (preset.number, name.ok_or(Answer::INVALID_VALUE)?);
                }
                abi::OFFLINE_RENDER => self.it().offline(given::<u32>(from, size, size_of::<u32>())? != 0),
                _ => return Err(Answer::NOT_WRITABLE),
            }
        }
        self.changed(id, scope, element);
        Ok(())
    }

    /// 性質を消す
    fn erase(&self, id: u32, scope: u32, element: u32) -> Done {
        // SAFETY: 中身を読まないので、守ることはない
        unsafe { self.read(id, scope, element, None)? };
        match id {
            abi::HOST_CALLBACKS => self.song.change(&self.unit.room, |_| None),
            abi::MAKE_CONNECTION | abi::SET_RENDER_CALLBACK => self.set_source(element, None)?,
            _ => return Err(Answer::INVALID_VALUE),
        }
        self.changed(id, scope, element);
        Ok(())
    }

    fn set_format(&self, port: usize, format: abi::Format, scope: u32, element: u32) -> Done {
        if !format.is_usual() {
            return Err(Answer::FORMAT_NOT_SUPPORTED);
        }
        let before = {
            let mut formats = lock(&self.formats);
            let same = (formats[port].rate, formats[port].channels) == (format.rate, format.channels);
            if same {
                return Ok(());
            }
            if self.is_started() {
                return Err(Answer::NOT_WRITABLE);
            }
            std::mem::replace(&mut formats[port], format)
        };
        self.changed(abi::STREAM_FORMAT, scope, element);
        if before.rate != format.rate {
            self.changed(abi::SAMPLE_RATE, scope, element);
        }
        Ok(())
    }

    fn set_source(&self, bus: u32, source: Option<Source>) -> Done {
        self.port(abi::INPUT, bus)?;
        self.sources[bus as usize].change(&self.unit.room, |_| source);
        Ok(())
    }

    /// 別の AU の出力につなぐ。`from` が null なら、外す
    ///
    /// # Safety
    /// `from.from` は、null か、生きている AU
    unsafe fn connect(&self, from: abi::Connection) -> Done {
        let port = self.port(abi::INPUT, from.to_bus)?;
        if from.from.is_null() {
            return self.set_source(from.to_bus, None);
        }
        let mut format = abi::Format::usual(0.0, 0);
        let mut size = size_of::<abi::Format>() as u32;
        // SAFETY: 呼ぶ側の約束どおり。format には、size バイト書ける
        let answer = unsafe { (self.mac.AudioUnitGetProperty)(from.from, abi::STREAM_FORMAT, abi::OUTPUT, from.from_bus, (&raw mut format).cast(), &mut size) };
        if answer != Answer::OK {
            return Err(answer);
        }
        self.set_format(port, format, abi::INPUT, from.to_bus)?;
        self.set_source(from.to_bus, Some(Source::Unit(from)))
    }

    // ---- 保存 ----

    /// macOS の決まりの形の表。`data` に、どの形式でも同じ、こちらの保存を入れる
    fn save(&self) -> Ref {
        let (mac, info) = (self.mac, self.it().info());
        let code = |x: &std::ffi::CStr| mac.number(abi::four(x.to_bytes()));
        mac.table([
            ("version", mac.number(0)),
            ("type", code(info.au_type)),
            ("subtype", code(info.au_subtype)),
            ("manufacturer", code(info.au_maker)),
            ("data", mac.data(&self.it().save())),
            ("name", mac.text(&lock(&self.preset).1)),
        ])
    }

    /// # Safety
    /// `table` は、null か、CoreFoundation の物であること
    unsafe fn load(&self, table: Ref) -> Done {
        let (mac, info) = (self.mac, self.it().info());
        // SAFETY: 呼ぶ側の約束どおり。この関数の中は、どれも同じ
        unsafe {
            let number = |key| mac.number_of(mac.find(table, key));
            let ours = [("version", 0), ("subtype", abi::four(info.au_subtype.to_bytes())), ("manufacturer", abi::four(info.au_maker.to_bytes()))];
            if ours.iter().any(|(key, x)| number(key) != Some(*x)) || !mac.find(table, "part").is_null() {
                return Err(Answer::INVALID_VALUE);
            }
            let data = mac.data_of(mac.find(table, "data")).ok_or(Answer::INVALID_VALUE)?;
            self.turned.clear(); // 前に動かした分が、読み込んだ値を上書きしないように
            if !self.it().load(&data) {
                return Err(Answer::INVALID_VALUE);
            }
            *lock(&self.preset) = (-1, mac.text_of(mac.find(table, "name")).unwrap_or("Untitled".into()));
        }
        self.changed(abi::PRESENT_PRESET, abi::GLOBAL, 0);
        Ok(())
    }
}

// ---- ホストから呼ばれる関数 ---------------------------------------------------

fn answer(done: Done) -> Answer {
    done.err().unwrap_or(Answer::OK)
}

/// `this` は、入口が返したもの。途中で panic しても、ホストへ漏らさない
macro_rules! methods {
    ($(fn $name:ident($me:ident $(, $arg:ident: $t:ty)*) $body:block)*) => { $(
        unsafe extern "C" fn $name(this: *mut c_void $(, $arg: $t)*) -> Answer {
            // SAFETY: ホストは、入口が返したものを、close() までの間だけ渡す
            let $me = unsafe { &*this.cast::<Au>() };
            shielded(|| $body).unwrap_or_default()
        }
    )* };
}

// SAFETY（この methods! の中）：渡されるポインターは、macOS の決まりのとおり、ホストが用意した正しいもの
methods! {
    fn open(me, instance: *mut c_void) {
        me.instance.store(instance, Ordering::Relaxed);
        Answer::OK
    }
    fn initialize(me) { answer(me.start()) }
    fn uninitialize(me) {
        me.stop();
        Answer::OK
    }
    fn reset(me, _scope: u32, _element: u32) {
        me.reset.store(true, Ordering::Relaxed); // 音声スレッドが、次のブロックの頭で忘れる
        Answer::OK
    }

    fn get_property_info(me, id: u32, scope: u32, element: u32, size: *mut u32, writable: *mut u8) {
        // SAFETY: 上に書いたとおり
        unsafe {
            let fact = me.read(id, scope, element, None);
            let (need, can_write) = fact.unwrap_or_default();
            if !size.is_null() {
                size.write(need as u32);
            }
            if !writable.is_null() {
                writable.write(can_write.into());
            }
            answer(fact.map(|_| ()))
        }
    }
    fn get_property(me, id: u32, scope: u32, element: u32, to: *mut c_void, size: *mut u32) {
        if size.is_null() {
            return Answer::BAD_ARGUMENT;
        }
        // SAFETY: 上に書いたとおり
        unsafe {
            let room = if to.is_null() { usize::MAX } else { size.read() as usize };
            if room == 0 {
                return Answer::BAD_ARGUMENT;
            }
            let reply = (!to.is_null()).then_some(Reply { to: to.cast(), room });
            let fact = me.read(id, scope, element, reply);
            let (need, _) = fact.unwrap_or_default();
            if need <= room {
                size.write(need as u32); // 足りなければ、書いた大きさのまま
            }
            answer(fact.map(|_| ()))
        }
    }
    fn set_property(me, id: u32, scope: u32, element: u32, from: *const c_void, size: u32) {
        let done = match (from.is_null(), size) {
            (true, 0) => me.erase(id, scope, element),
            (true, _) | (_, 0) => Err(Answer::BAD_ARGUMENT),
            // SAFETY: 上に書いたとおり
            _ => unsafe { me.write(id, scope, element, from, size) },
        };
        // 作り直しが要る設定なら、ここで済ませる。あとに回すと、書き出しの途中で音が切れる
        if me.it().takes(ASK_RESTART) {
            me.it().restart_asked();
            me.restart();
            me.tell_times();
        }
        answer(done)
    }
    fn add_listener(me, id: u32, call: abi::Listener, user: *mut c_void) {
        lock(&me.listeners).push(Listener { id, call, user });
        Answer::OK
    }
    fn remove_listener(me, id: u32, call: abi::Listener) {
        lock(&me.listeners).retain(|x| x.id != id || !std::ptr::fn_addr_eq(x.call, call));
        Answer::OK
    }
    fn remove_listener_with_user(me, id: u32, call: abi::Listener, user: *mut c_void) {
        lock(&me.listeners).retain(|x| x.id != id || !std::ptr::fn_addr_eq(x.call, call) || x.user != user);
        Answer::OK
    }

    fn get_parameter(me, param: u32, scope: u32, element: u32, to: *mut f32) {
        if to.is_null() {
            return Answer::BAD_ARGUMENT;
        }
        // SAFETY: 上に書いたとおり
        answer(me.param_at(param, scope, element).map(|i| unsafe { to.write(me.it().value(i) as f32) }))
    }
    fn set_parameter(me, param: u32, scope: u32, element: u32, value: f32, time: u32) {
        answer(me.param_at(param, scope, element).and_then(|i| me.turn(i, value, time)))
    }
    fn schedule(me, events: *const abi::ParamEvent, count: u32) {
        // SAFETY: 上に書いたとおり
        answer(unsafe { list(events, count as usize).iter().try_for_each(|e| me.schedule(e)) })
    }

    fn render(me, flags: *mut u32, time: *const abi::Time, bus: u32, frames: u32, to: *mut abi::Buffers) {
        // SAFETY: 上に書いたとおり
        unsafe { me.render(flags, time, bus, frames, to) }
    }
    fn midi(me, status: u32, a: u32, b: u32, time: u32) {
        if !me.is_started() {
            return Answer::NOT_STARTED;
        }
        if let Some(message) = Message::from_midi([status as u8, a as u8, b as u8]) {
            me.struck.push(time, message);
        }
        Answer::OK
    }
    fn midi_long(_me, _bytes: *const u8, _count: u32) { Answer::OK } // 使わない
    fn add_notify(me, call: abi::Pull, user: *mut c_void) {
        me.watchers.change(&me.unit.room, |before| Some(before.into_iter().flatten().copied().chain([(call, user)]).collect()));
        Answer::OK
    }
    fn remove_notify(me, call: abi::Pull, user: *mut c_void) {
        let is = |x: &(abi::Pull, *mut c_void)| std::ptr::fn_addr_eq(x.0, call) && x.1 == user;
        me.watchers.change(&me.unit.room, |before| Some(before.into_iter().flatten().copied().filter(|x| !is(x)).collect()));
        Answer::OK
    }
}

unsafe extern "C" fn close(this: *mut c_void) -> Answer {
    // SAFETY: make() が返したもの。ホストは、もう使わない
    let au = unsafe { Arc::from_raw(this.cast::<Au>().cast_const()) };
    let _ = shielded(move || {
        #[cfg(target_os = "macos")]
        au.close_windows();
        au.instance.store(null_mut(), Ordering::Relaxed);
        au.stop();
    });
    Answer::OK
}

/// 番号で言われた関数。ないものは null
unsafe extern "C" fn lookup_notes(selector: i16) -> *const c_void {
    match selector {
        abi::MIDI => midi as abi::Midi as *const c_void,
        abi::MIDI_LONG => midi_long as abi::MidiLong as *const c_void,
        // SAFETY: 番号を見るだけ
        _ => unsafe { lookup(selector) },
    }
}
unsafe extern "C" fn lookup(selector: i16) -> *const c_void {
    match selector {
        abi::INITIALIZE => initialize as abi::Start as *const c_void,
        abi::UNINITIALIZE => uninitialize as abi::Start as *const c_void,
        abi::GET_PROPERTY_INFO => get_property_info as abi::GetPropertyInfo as *const c_void,
        abi::GET_PROPERTY => get_property as abi::GetProperty as *const c_void,
        abi::SET_PROPERTY => set_property as abi::SetProperty as *const c_void,
        abi::GET_PARAMETER => get_parameter as abi::GetParameter as *const c_void,
        abi::SET_PARAMETER => set_parameter as abi::SetParameter as *const c_void,
        abi::RESET => reset as abi::Reset as *const c_void,
        abi::ADD_LISTENER => add_listener as abi::AddListener as *const c_void,
        abi::REMOVE_LISTENER => remove_listener as abi::RemoveListener as *const c_void,
        abi::REMOVE_LISTENER_WITH_USER => remove_listener_with_user as abi::AddListener as *const c_void,
        abi::RENDER => render as abi::Render as *const c_void,
        abi::ADD_NOTIFY => add_notify as abi::ChangeNotify as *const c_void,
        abi::REMOVE_NOTIFY => remove_notify as abi::ChangeNotify as *const c_void,
        abi::SCHEDULE => schedule as abi::Schedule as *const c_void,
        _ => null(),
    }
}

/// 1 個作る。ホストは、このあと open() を呼ぶ。作れなければ null
pub(crate) fn make(product: Product, mac: Option<&'static Mac>) -> *mut c_void {
    catch_panics();
    match mac.map(|mac| shielded(|| Au::make(product, mac))) {
        Some(Ok(au)) => au.cast_mut().cast(),
        _ => {
            complain(&format!("{}: 作れなかった", product.info.name.to_string_lossy()));
            null_mut()
        }
    }
}

/// 製品の型から、1 個作る。`volund_au_factory` という名前の関数が返すもの
#[cfg(target_os = "macos")]
pub(crate) fn factory<E: Effect>() -> *mut c_void {
    const { assert!(E::Params::INFO.params.len() <= 4096, "つまみが多すぎる") };
    make(Product::of::<E>(), Mac::here())
}

/// 不具合を 1 つ起こして呼び鈴を鳴らすところと、それを片付けるところを、試験で 1 つずつ動かす。
/// `check` に渡すのは、手順（src/tests/order.rs）の番号の順の場所と、その 2 つ
#[cfg(test)]
pub(crate) fn rehearse(product: Product, mac: &'static Mac, check: impl FnOnce(&[usize], &dyn Fn(), &dyn Fn())) {
    // SAFETY: make() が持たせた数えを、ここで受け取る
    let au = unsafe { Arc::from_raw(Au::make(product, mac)) };
    let spots = [au.it().spots()[0][1], au.rung.place()];
    let ask = || {
        au.it().fail(&mut au.unit.room.enter().unwrap().stage);
        au.ring_if_asked();
    };
    check(&spots, &ask, &|| au.serve());
}
