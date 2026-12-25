//! VST3 の口。変換の部品を通さず、VST3 の決まりに直接つなぐ

pub mod abi;
mod view;

use super::{Unit, apart, complain, hush, list};
use crate::effect::Effect;
use crate::glue::{Curve, Knobs, ParamInfo};
use crate::runtime::denormals::NoDenormals;
use crate::runtime::engine::{Io, Place};
use crate::runtime::inspect::{INSPECTOR, Inspector};
use crate::runtime::instance::{ASK_REPORT, ASK_RESTART, Instance, Product, Stage, catch_panics, lock, shielded};
use crate::runtime::keys::Message;
use crate::runtime::state::read_state;
use crate::runtime::text::{copy_text, to_utf16};
use crate::runtime::thread;
use abi::{Answer, Object};
use std::ffi::c_void;
use std::marker::PhantomData;
use std::mem::offset_of;
use std::ptr::{NonNull, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

fn speakers(channels: usize) -> u64 {
    if channels == 2 { abi::STEREO } else { abi::MONO }
}
fn channels_of(speakers: u64) -> usize {
    match speakers {
        abi::STEREO => 2,
        abi::MONO => 1,
        _ => 0,
    }
}

/// ホスト値を、VST3 の値（いつも 0〜1）にする
fn to_normal(p: &ParamInfo, x: f64) -> f64 {
    if p.curve == Curve::Step { x / p.host_max().max(1.0) } else { x }
}
/// 段階のあるものは、VST3 の決まりの式で番号にする
fn from_normal(p: &ParamInfo, v: f64) -> f64 {
    if p.curve != Curve::Step || !v.is_finite() {
        return p.clean_host(v);
    }
    (v.clamp(0.0, 1.0) * (p.host_max() + 1.0)).floor().min(p.host_max())
}

// ---- 音符と、MIDI のコントローラー --------------------------------------------

/// VST3 では、コントローラーは「つまみの動き」として届く。そのための隠したつまみの、番号の始まり。
/// ベンド、ホイール、そのあとはチャンネルごとに 4 つ（[`EACH`]）
const HANDS: u32 = 0x4D49_0000;
const EACH: [(i16, &str); 4] = [(64, "Pedal"), (120, "Sound off"), (121, "Reset controllers"), (123, "Notes off")];
const HAND_COUNT: u32 = 2 + 16 * EACH.len() as u32;

/// 音符を受け取る製品だけにある
fn hands(it: &Instance) -> u32 {
    if it.info().notes { HAND_COUNT } else { 0 }
}
fn hand_of(it: &Instance, param: u32) -> Option<u32> {
    param.checked_sub(HANDS).filter(|hand| *hand < hands(it))
}
fn hand_name(hand: u32) -> String {
    match hand.checked_sub(2) {
        None => ["Pitch bend", "Mod wheel"][hand as usize].into(),
        Some(k) => format!("{} {}", EACH[k as usize % EACH.len()].1, k as usize / EACH.len() + 1),
    }
}
fn hand_default(hand: u32) -> f64 {
    if hand == 0 { 0.5 } else { 0.0 }
}
fn hand_for(channel: i16, controller: i16) -> Option<u32> {
    let channel = u32::try_from(channel).ok().filter(|channel| *channel < 16)?;
    match controller {
        abi::PITCH_BEND => Some(0),
        1 => Some(1),
        _ => EACH.iter().position(|x| x.0 == controller).map(|k| 2 + channel * EACH.len() as u32 + k as u32),
    }
}
/// 隠したつまみが `x`（0〜1）になった
fn hand_message(hand: u32, x: f64) -> Message {
    let Some(k) = hand.checked_sub(2) else {
        // まん中は 8192/16383 で届くので、ちょうど 0 に直す
        return if hand == 1 { Message::Wheel(x as f32) } else { Message::Bend(if (x - 0.5).abs() < 1.0 / 16383.0 { 0.0 } else { (x * 2.0 - 1.0) as f32 }) };
    };
    let channel = (k / EACH.len() as u32) as u8;
    match EACH[k as usize % EACH.len()].0 {
        64 => Message::Pedal { channel, down: x >= 0.5 },
        120 => Message::Cut { channel: Some(channel), key: None },
        121 => Message::Calm { channel },
        _ => Message::Off { channel: Some(channel), key: None, force: 0.0 },
    }
}

/// このブロックに届いた音符とコントローラー。時刻の順に取り出す
struct Notes {
    events: *mut Object<abi::Events>, // このブロックの間だけ使える
    next: i32,
    count: i32,
    note: Option<(usize, Message)>, // events から読んだ、次の音符
    hands: Vec<(u32, u32, Message)>, // 時刻、届いた順、中身。場所は、初めに取ってある
    used: usize,
}
const MOST_HANDS: usize = 4096;

impl Notes {
    fn new() -> Self {
        Notes { events: null_mut(), next: 0, count: 0, note: None, hands: Vec::with_capacity(MOST_HANDS), used: 0 }
    }
    /// # Safety
    /// `events` は、null か、ホストが用意した正しいもの
    unsafe fn take(&mut self, events: *mut Object<abi::Events>) {
        self.hands.clear();
        (self.used, self.next, self.count, self.note) = (0, 0, 0, None);
        self.events = events;
        if !events.is_null() {
            // SAFETY: 呼ぶ側の約束どおり
            self.count = unsafe { ((*(*events).table).count)(events.cast()) };
            self.read();
        }
    }
    /// # Safety
    /// `queue` は、ホストが用意した正しいもの
    unsafe fn take_hand(&mut self, hand: u32, queue: *mut Object<abi::Queue>, count: i32) {
        for i in 0..count {
            let (mut time, mut value) = (0, 0.0);
            // SAFETY: 呼ぶ側の約束どおり
            if unsafe { ((*(*queue).table).get)(queue.cast(), i, &mut time, &mut value) } != Answer::OK {
                continue;
            }
            let one = (time.max(0) as u32, self.hands.len() as u32, hand_message(hand, value));
            if self.hands.len() < self.hands.capacity() {
                self.hands.push(one);
            } else if let Some(last) = self.hands.last_mut() {
                *last = one; // 多すぎる。動きは粗くなっても、行き着く先は合わせる
            }
        }
    }
    fn sort(&mut self) {
        self.hands.sort_unstable_by_key(|(time, order, _)| (*time, *order));
    }
    fn read(&mut self) {
        self.note = None;
        while self.note.is_none() && self.next < self.count {
            let mut e = abi::Event::default();
            // SAFETY: events は、このブロックの間は生きている
            let answer = unsafe { ((*(*self.events).table).get)(self.events.cast(), self.next, &mut e) };
            self.next += 1;
            let (Ok(channel @ 0..=15), Ok(key @ 0..=127)) = (u8::try_from(e.channel), u8::try_from(e.key)) else { continue };
            self.note = match e.kind {
                _ if answer != Answer::OK => None,
                abi::NOTE_ON => Some(Message::On { channel, key, force: e.b }),
                abi::NOTE_OFF => Some(Message::Off { channel: Some(channel), key: Some(key), force: e.a }),
                _ => None,
            }
            .map(|message| (e.time.max(0) as usize, message));
        }
    }
    /// `to` より前の、次の 1 つ。同じ時刻なら、コントローラーが先
    fn before(&mut self, to: usize) -> Option<(usize, Message)> {
        let hand = self.hands.get(self.used).map(|x| (x.0 as usize, x.2));
        let first = if hand.is_some_and(|hand| self.note.is_none_or(|note| hand.0 <= note.0)) { hand } else { self.note };
        let first = first.filter(|(time, _)| *time < to)?;
        if Some(first) == hand && self.note.is_none_or(|note| first.0 <= note.0) {
            self.used += 1;
        } else {
            self.read();
        }
        Some(first)
    }
}

// ---- つまみに届いた点 --------------------------------------------------------

/// 1 つのつまみに、この 1 ブロックで届いた変化。VST3 では点と点のあいだを直線でつなぐ。
/// 最初の点の前は、「前のブロックの最後のサンプルに、今の値がある」と決まっている
struct Feed {
    queue: *mut Object<abi::Queue>, // このブロックの間だけ使える
    param: usize,
    next: i32,
    count: i32,
    step: bool,
    from: (f64, f64), // 今の線の、初めの時刻と値
    to: (f64, f64),   // 終わりの時刻と値
    now: f64,         // どこまで読んだか
}

impl Feed {
    /// 次の点を読む。もうなければ false
    fn read(&mut self) -> bool {
        while self.next < self.count {
            let (mut time, mut value) = (0, 0.0);
            // SAFETY: queue は、このブロックの間は生きている
            let answer = unsafe { ((*(*self.queue).table).get)(self.queue.cast(), self.next, &mut time, &mut value) };
            self.next += 1;
            if answer == Answer::OK {
                self.from = self.to;
                self.to = (f64::from(time.max(0)), value);
                return true;
            }
        }
        false
    }
    fn slope(&self) -> f64 {
        (self.to.1 - self.from.1) / (self.to.0 - self.from.0)
    }
    /// `x` まで進む。通った線は engine に伝える
    fn walk(&mut self, x: f64, stage: &mut Stage, it: &Instance) {
        if !self.step && x > self.now && self.to.0 > self.from.0 {
            stage.along(it, self.param, (self.to.1 - self.from.1) * (x - self.now) / (self.to.0 - self.from.0), x - self.now);
        }
        self.now = self.now.max(x);
    }
    fn at(&mut self, x: f64, stage: &mut Stage, it: &Instance) -> f64 {
        while self.to.0 <= x {
            self.walk(self.to.0, stage, it);
            if !self.read() {
                return self.to.1;
            }
        }
        self.walk(x, stage, it);
        if self.step { self.from.1 } else { self.from.1 + self.slope() * (x - self.from.0) }
    }
    /// 届いた点を、もう全部入れたか
    fn is_done(&self) -> bool {
        self.next >= self.count && self.to.0 <= self.now
    }
    fn last(&mut self, stage: &mut Stage, it: &Instance) -> f64 {
        loop {
            self.walk(self.to.0, stage, it);
            if !self.read() {
                return self.to.1;
            }
        }
    }
    fn change(&self, normal: f64, stage: &mut Stage, it: &Instance) {
        stage.change(it, self.param, from_normal(it.param(self.param), normal));
    }
}

/// このブロックに届いた変化の全部。場所は、初めに全部取ってある
struct Feeds {
    list: Vec<Feed>,
    tied: Box<[u32]>, // つまみごとに、最後のサンプルに点が来た、いちばん新しいブロックの番号
    block: u32,       // 今のブロックの番号。tied の初めの 0 とは、隣り合わない
    notes: Option<Notes>, // 音符を受け取る製品だけ。使わない製品では、ないので何もしない
}

impl Feeds {
    fn new(params: usize, notes: bool) -> Self {
        Feeds { list: Vec::with_capacity(params), tied: vec![0; params].into(), block: 1, notes: notes.then(Notes::new) }
    }

    /// # Safety
    /// `changes` は、null か、ホストが用意した正しいもの
    unsafe fn take(&mut self, changes: *mut Object<abi::Changes>, frames: i32, stage: &mut Stage, it: &Instance) {
        self.list.clear();
        if frames > 0 {
            self.block = self.block.wrapping_add(1);
        }
        if changes.is_null() {
            return;
        }
        // SAFETY: 呼ぶ側の約束どおり。この関数の中は、どれも同じ
        let table = unsafe { &*(*changes).table };
        // SAFETY: 同じ
        for i in 0..unsafe { (table.count)(changes.cast()) } {
            // SAFETY: 同じ
            let queue = unsafe { (table.get)(changes.cast(), i) };
            if queue.is_null() {
                continue;
            }
            // SAFETY: 同じ
            let (param, count) = unsafe { (((*(*queue).table).param)(queue.cast()), ((*(*queue).table).count)(queue.cast())) };
            let Some(param) = it.index_of(param) else {
                if let (Some(hand), Some(notes)) = (hand_of(it, param), &mut self.notes) {
                    // SAFETY: 同じ
                    unsafe { notes.take_hand(hand, queue, count) };
                }
                continue;
            };
            let p = it.param(param);
            let before = (-1.0, to_normal(p, stage.value(param)));
            let mut feed = Feed { queue, param, next: 0, count, step: p.curve == Curve::Step, from: before, to: before, now: -1.0 };
            if !feed.read() {
                continue;
            }
            feed.step = feed.step || (frames > 0 && self.only_bends(&feed, frames));
            if self.list.len() < self.tied.len() {
                self.list.push(feed);
            } else {
                let value = feed.last(stage, it);
                feed.change(value, stage, it);
            }
        }
    }

    /// 折れ目しか送らないホストの点か。決まりを守るホストは、動きが続いている間、ブロックの最後のサンプルにも点を置く。
    /// 前のブロックにもこのブロックにもそれがなく、最初の点でもう値が違うなら、どう動いてきたのかは分からない。点の時刻で急に変わったとみなす
    fn only_bends(&mut self, feed: &Feed, frames: i32) -> bool {
        let (mut time, mut value) = (0, 0.0);
        // SAFETY: queue は、このブロックの間は生きている
        let answer = unsafe { ((*(*feed.queue).table).get)(feed.queue.cast(), feed.count - 1, &mut time, &mut value) };
        let ends = answer == Answer::OK && time >= frames - 1;
        let tied = &mut self.tied[feed.param];
        let started = tied.wrapping_add(1) == self.block;
        if ends {
            *tied = self.block;
        }
        !ends && !started && (feed.to.1 - feed.from.1).abs() > 1e-6
    }

    /// 残りの点の、最後の値を入れる
    fn finish(&mut self, stage: &mut Stage, it: &Instance) {
        for mut feed in self.list.drain(..) {
            // 入れ終わった値をもう一度入れると、そのあとで製品が write() した値を消す
            if !feed.is_done() {
                let value = feed.last(stage, it);
                feed.change(value, stage, it);
            }
        }
    }
}

// ---- ホストの IComponentHandler ----------------------------------------------

/// 参照の数は、作るときに増やし、消えるときに減らす
struct Handler(NonNull<Object<abi::Handler>>);

impl Handler {
    /// # Safety
    /// `raw` は、null か、ホストが用意した正しいもの
    unsafe fn new(raw: *mut Object<abi::Handler>) -> Option<Self> {
        let raw = NonNull::new(raw)?;
        // SAFETY: 呼ぶ側の約束どおり
        unsafe { ((*raw.as_ref().table).unknown.add_ref)(raw.as_ptr().cast()) };
        Some(Handler(raw))
    }
    fn table(&self) -> &abi::Handler {
        // SAFETY: 参照の数を増やしてあるので、生きている
        unsafe { &*self.0.as_ref().table }
    }
    fn this(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }
    /// 利用者がつまみを動かしたのと同じ形で、値を伝える
    fn edit(&self, param: u32, normal: f64) {
        // SAFETY: table() と同じ
        unsafe {
            (self.table().begin_edit)(self.this(), param);
            (self.table().perform_edit)(self.this(), param, normal);
            (self.table().end_edit)(self.this(), param);
        }
    }
    fn restart(&self, flags: i32) {
        // SAFETY: table() と同じ
        unsafe { (self.table().restart)(self.this(), flags) };
    }
}
impl Clone for Handler {
    fn clone(&self) -> Self {
        // SAFETY: 自分が生きているので、正しいもの。null ではない
        unsafe { (self.table().unknown.add_ref)(self.this()) };
        Handler(self.0)
    }
}
impl Drop for Handler {
    fn drop(&mut self) {
        // SAFETY: 作ったときに増やした分を返す
        unsafe { (self.table().unknown.release)(self.this()) };
    }
}

// ---- プラグイン 1 個 ----------------------------------------------------------

/// 頭に、部品ごとの関数の表が並ぶ。ホストは、使う部品の表がある所を指すポインターを持つ
#[repr(C)]
struct Component {
    component: *const abi::Component,
    processor: *const abi::Processor,
    controller: *const abi::Controller,
    needs: *const abi::Needs,
    inspect: *const abi::Inspect,
    mapping: *const abi::Mapping,
    references: AtomicU32,
    inspector: Inspector,
    unit: Unit<Feeds>,
    handler: Mutex<Option<Handler>>,
    main: AtomicUsize,        // メインスレッドの番号
    edited: Box<[AtomicBool]>, // 製品が決めた値のうち、performEdit() でまだ伝えていないもの
    edits: AtomicBool,        // そのどれかがあるか
    side_on: AtomicBool,      // サイドチェーンがつながっているか。VST3 の口は、はじめは全部つながっていない
    used: AtomicBool,         // 音を始めてから、処理したことがあるか
    rate: AtomicU64,          // f64 のビット
}

const COMPONENT: usize = offset_of!(Component, component);
const PROCESSOR: usize = offset_of!(Component, processor);
const CONTROLLER: usize = offset_of!(Component, controller);
const NEEDS: usize = offset_of!(Component, needs);
const INSPECT: usize = offset_of!(Component, inspect);
const MAPPING: usize = offset_of!(Component, mapping);

impl Component {
    /// 参照の数は 1
    fn make(product: Product) -> *mut Component {
        let params = product.info.params.len();
        let unit = Unit::new(product, |_| Feeds::new(params, product.info.notes));
        // SAFETY: このあと、本当の場所で作り直す。それまで、だれも使わない
        let inspector = unsafe { Unit::inspector(&raw const unit) };
        let this = Box::into_raw(Box::new(Component {
            component: &raw const COMPONENT_TABLE,
            processor: &raw const PROCESSOR_TABLE,
            controller: &raw const CONTROLLER_TABLE,
            needs: &raw const NEEDS_TABLE,
            inspect: &raw const INSPECT_TABLE,
            mapping: &raw const MAPPING_TABLE,
            references: AtomicU32::new(1),
            inspector,
            unit,
            handler: Mutex::new(None),
            main: AtomicUsize::new(thread::id()),
            edited: (0..params).map(|_| AtomicBool::new(false)).collect(),
            edits: AtomicBool::new(false),
            side_on: AtomicBool::new(false),
            used: AtomicBool::new(false),
            rate: AtomicU64::new(48000.0_f64.to_bits()),
        }));
        // SAFETY: 今作ったばかりで、ほかからは見えていない。最後の release() まで、場所は変わらない
        unsafe { (*this).inspector = Unit::inspector(&raw const (*this).unit) };
        this
    }

    fn set_handler(&self, handler: Option<Handler>) {
        let before = std::mem::replace(&mut *lock(&self.handler), handler);
        drop(before); // 鍵を放してから。ホストが、この中でまた呼ぶことがある
    }

    /// 溜まっている頼みごとを、ホストに伝える。
    /// VST3 では、頼めるのはメインスレッドだけ。音声スレッドで起きたことは、次に呼ばれたときに伝える
    fn serve(&self) {
        let it = &self.unit.it;
        if it.takes(ASK_REPORT) {
            while let Some(text) = it.report() {
                complain(&text);
            }
        }
        if !self.edits.load(Ordering::Relaxed) && !it.asks(ASK_RESTART) {
            return;
        }
        let Some(handler) = lock(&self.handler).clone() else { return };
        if self.edits.swap(false, Ordering::Acquire) {
            for (i, edited) in self.edited.iter().enumerate() {
                if edited.swap(false, Ordering::Relaxed) {
                    handler.edit(it.param(i).n, to_normal(it.param(i), it.value(i)));
                }
            }
        }
        if it.takes(ASK_RESTART) {
            let before = it.starts();
            it.restart_asked();
            handler.restart(abi::LATENCY_CHANGED);
            // VST3 の決まりでは、これで音を止めて始め直してもらえる。遅延を聞き直すだけのホストには、もっと強い頼み方をする
            if it.is_active() && it.starts() == before {
                handler.restart(abi::RELOAD_COMPONENT | abi::LATENCY_CHANGED);
            }
        }
    }
    fn serve_if_main(&self) {
        if thread::id() == self.main.load(Ordering::Relaxed) {
            self.serve();
        }
    }

    fn channels(&self, index: i32) -> usize {
        if index == 0 { self.unit.it.main_channels() } else { self.unit.it.side_channels() }
    }
    fn buses(&self, media: i32, direction: i32) -> i32 {
        match media {
            abi::AUDIO if direction == abi::INPUT && self.unit.it.info().instrument => 0,
            abi::AUDIO if direction == abi::INPUT && self.unit.it.info().sidechain => 2,
            abi::AUDIO => 1,
            abi::EVENT if direction == abi::INPUT => self.unit.it.info().notes.into(),
            _ => 0,
        }
    }

    // ---- 音 ----

    fn place(stage: &mut Stage, c: &abi::Position) {
        let has = |flag| c.state & flag != 0;
        let mut p = Place { sample: Some(c.project_samples), has_bar: has(abi::HAS_BAR), ..Place::default() };
        let to = &mut p.transport;
        to.playing = has(abi::IS_PLAYING);
        if has(abi::HAS_TEMPO) {
            to.tempo = c.tempo;
        }
        if has(abi::HAS_BEATS) {
            to.beat = c.project_beats;
        }
        if has(abi::HAS_BAR) {
            to.bar = c.bar_beats;
        }
        if has(abi::HAS_METER) {
            to.numerator = c.numerator.try_into().unwrap_or(0);
            to.denominator = c.denominator.try_into().unwrap_or(0);
        }
        stage.place(&p);
    }

    /// # Safety
    /// `d` は、ホストが用意した正しいもの
    unsafe fn process(&self, d: &abi::ProcessData) -> Answer {
        let _guard = NoDenormals::new();
        self.used.store(true, Ordering::Relaxed);
        let frames = d.frames.max(0) as usize;
        let it = &self.unit.it;
        let Some(mut sound) = self.unit.room.try_enter() else {
            // SAFETY: 呼ぶ側の約束どおり
            unsafe { silence(d, frames) };
            return Answer::BROKEN;
        };
        let (stage, feeds) = sound.both();
        stage.begin(it, frames);
        if frames > 0 {
            if d.context.is_null() {
                stage.place(&Place::default()); // 位置を教えないホスト
            } else {
                // SAFETY: 同じく
                Self::place(stage, &unsafe { d.context.read_unaligned() });
            }
        }
        // SAFETY: 同じく
        unsafe {
            if let Some(notes) = &mut feeds.notes {
                notes.take(d.in_events);
            }
            feeds.take(d.in_changes, d.frames, stage, it);
        }
        if let Some(notes) = &mut feeds.notes {
            notes.sort();
        }
        let mut answer = Answer::OK;
        if frames > 0 && d.sample_size == abi::SAMPLE_32 {
            let mut heard = false;
            if it.is_active() {
                // SAFETY: 同じく
                heard = shielded(|| unsafe { self.run(d, frames, stage, feeds) }).is_ok();
                if !heard {
                    it.fail(stage);
                }
            }
            if !heard {
                // SAFETY: 同じく
                unsafe { silence(d, frames) };
                if stage.is_spoiled() {
                    answer = Answer::BROKEN;
                }
            }
        }
        if frames == 0 && it.is_active() && shielded(|| rest(stage, &mut feeds.notes)).is_err() {
            it.fail(stage);
        }
        feeds.finish(stage, it);
        stage.end(it);
        answer
    }

    /// # Safety
    /// [`Component::process`] と同じ
    #[inline]
    unsafe fn run(&self, d: &abi::ProcessData, frames: usize, stage: &mut Stage, feeds: &mut Feeds) {
        let it = &self.unit.it;
        // SAFETY: 呼ぶ側の約束どおり。この関数の中は、どれも同じ
        unsafe {
            let sound = |b: &abi::BusBuffers| list(b.buffers.cast::<*const f32>().cast_const(), b.channels.max(0) as usize);
            let inputs = list(d.inputs.cast_const(), d.input_count.max(0) as usize);
            let side = inputs.get(1).filter(|_| self.side_on.load(Ordering::Relaxed));
            let output = d.outputs.cast_const().as_ref().filter(|_| d.output_count > 0).copied();
            let outs = output.map_or(&[][..], |b| list(b.buffers.cast_const(), b.channels.max(0) as usize));
            let mut left = [null_mut(); 2];
            let io = Io::new(inputs.first().map_or(&[], sound), side.map_or(&[], sound), apart(outs, frames, &mut left));

            let run = |stage: &mut Stage, mut from, to| {
                while from < to {
                    from = stage.run(&io, from, to);
                    self.send_writes(stage, d.out_changes, from.min(frames - 1));
                }
            };
            let piece = |stage: &mut Stage, notes: &mut Option<Notes>, mut from: usize, to| {
                while let Some((time, message)) = notes.as_mut().and_then(|notes| notes.before(to)) {
                    run(stage, from, time);
                    from = from.max(time);
                    stage.note(message);
                }
                run(stage, from, to);
            };
            // つまみの線を、格子の頭ごとに読む
            let (mut at, mut next, mut more) = (0, 0, !feeds.list.is_empty());
            while more {
                let head = stage.next_head(at, next);
                if head >= frames {
                    break;
                }
                piece(stage, &mut feeds.notes, at, head);
                (at, next, more) = (head, head + 1, false);
                for feed in &mut feeds.list {
                    if !feed.is_done() {
                        let value = feed.at(head as f64, stage, it);
                        feed.change(value, stage, it);
                        more |= !feed.is_done();
                    }
                }
            }
            piece(stage, &mut feeds.notes, at, frames);
            rest(stage, &mut feeds.notes);
            if let Some(b) = output {
                (&raw mut (*d.outputs).silence).write(if stage.has_sounded() { 0 } else { all_silent(b.channels) });
            }
        }
    }

    /// 製品が自分で決めた値を、ホストに伝える。
    /// ホストが自動化として記録するのは、メインスレッドからの performEdit() だけなので、そちらでも伝える
    ///
    /// # Safety
    /// `out` は、null か、ホストが用意した正しいもの
    #[inline]
    unsafe fn send_writes(&self, stage: &mut Stage, out: *mut Object<abi::Changes>, time: usize) {
        if !stage.has_writes() {
            return;
        }
        let it = &self.unit.it;
        stage.send_writes(it, false, |i, _| {
            let p = it.param(i);
            if !out.is_null() {
                let mut index = 0;
                // SAFETY: 呼ぶ側の約束どおり
                unsafe {
                    let queue = ((*(*out).table).add)(out.cast(), &p.n, &mut index);
                    if queue.is_null() {
                        return false;
                    }
                    ((*(*queue).table).add)(queue.cast(), time as i32, to_normal(p, it.value(i)), &mut index);
                }
            }
            self.edited[i].store(true, Ordering::Relaxed);
            self.edits.store(true, Ordering::Release);
            true
        });
    }
}

/// ブロックの終わりより後の時刻が付いていた音符。なくさずに、次の頭で届ける
fn rest(stage: &mut Stage, notes: &mut Option<Notes>) {
    while let Some((_, message)) = notes.as_mut().and_then(|notes| notes.before(usize::MAX)) {
        stage.note(message);
    }
}

fn all_silent(channels: i32) -> u64 {
    (1_u64 << channels.clamp(0, 63)) - 1
}

/// 音を始められなかったのに呼ばれた、など。無音を出す
///
/// # Safety
/// `d` は、ホストが用意した正しいもの
#[cold]
unsafe fn silence(d: &abi::ProcessData, frames: usize) {
    if d.outputs.is_null() {
        return;
    }
    for i in 0..d.output_count.max(0) as usize {
        // SAFETY: 呼ぶ側の約束どおり
        unsafe {
            let b = d.outputs.add(i);
            hush(list((*b).buffers.cast_const(), (*b).channels.max(0) as usize), frames);
            (*b).silence = all_silent((*b).channels);
        }
    }
}

/// 答えがあれば `to` に書く
///
/// # Safety
/// `to` には書けること
unsafe fn give<T>(to: *mut T, answer: Option<T>) -> Answer {
    let Some(answer) = answer else { return Answer::INVALID };
    if to.is_null() {
        return Answer::INVALID;
    }
    // SAFETY: 呼ぶ側の約束どおり
    unsafe { to.write(answer) };
    Answer::OK
}

fn wide<const N: usize>(from: &str) -> [u16; N] {
    let mut to = [0; N];
    to_utf16(&mut to, from);
    to
}
fn narrow<const N: usize>(from: &str) -> [std::ffi::c_char; N] {
    let mut to = [0; N];
    copy_text(&mut to, from);
    to
}

// ---- ホストから呼ばれる関数 ---------------------------------------------------

/// `this` は、Component の頭から FACE バイトの所を指している。途中で panic しても、ホストへ漏らさない
macro_rules! methods {
    ($(fn $name:ident($me:ident $(, $arg:ident: $t:ty)*) -> $r:ty $body:block)*) => { $(
        unsafe extern "system" fn $name<const FACE: usize>(this: *mut c_void $(, $arg: $t)*) -> $r {
            // SAFETY: ホストは、create() か query() が返したものを、最後の release() までの間だけ渡す
            let $me = unsafe { &*this.byte_sub(FACE).cast::<Component>() };
            shielded(|| $body).unwrap_or_default()
        }
    )* };
}

unsafe extern "system" fn query<const FACE: usize>(this: *mut c_void, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
    // SAFETY: methods! と同じ。id と to は、ホストが用意した正しいもの
    unsafe {
        let face = match id.read_unaligned() {
            abi::UNKNOWN | abi::PLUGIN_BASE | abi::COMPONENT => COMPONENT,
            abi::PROCESSOR => PROCESSOR,
            abi::CONTROLLER => CONTROLLER,
            abi::NEEDS => NEEDS,
            abi::MAPPING if (*this.byte_sub(FACE).cast::<Component>()).unit.it.info().notes => MAPPING,
            id if id == *INSPECTOR => INSPECT,
            _ => {
                to.write(null_mut());
                return Answer::NO_INTERFACE;
            }
        };
        let me = this.byte_sub(FACE).cast::<Component>();
        (*me).references.fetch_add(1, Ordering::Relaxed);
        to.write(me.byte_add(face).cast());
    }
    Answer::OK
}
unsafe extern "system" fn release<const FACE: usize>(this: *mut c_void) -> u32 {
    // SAFETY: methods! と同じ
    unsafe {
        let me = this.byte_sub(FACE).cast::<Component>();
        let left = (*me).references.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            // make() の Box を元に戻す。もう、だれも使っていない
            let _ = shielded(|| drop(Box::from_raw(me)));
        }
        left
    }
}

// SAFETY（ここから下の methods! の中）：渡されるポインターは、VST3 の決まりのとおり、ホストが用意した正しいもの
methods! {
    fn add_ref(me) -> u32 { me.references.fetch_add(1, Ordering::Relaxed) + 1 }

    fn initialize(me, _host: *mut c_void) -> Answer {
        me.main.store(thread::id(), Ordering::Relaxed);
        Answer::OK
    }
    fn terminate(me) -> Answer {
        me.unit.stop();
        me.set_handler(None);
        Answer::OK
    }
    fn inspector(me) -> *const Inspector { &raw const me.inspector }

    // ---- 入出力の口 ----

    fn controller_class(_me, _to: *mut abi::Id) -> Answer { Answer::NOT_IMPLEMENTED } // 音と設定は同じ 1 個が受け持つ
    fn set_io_mode(_me, _mode: i32) -> Answer { Answer::NOT_IMPLEMENTED }
    fn routing_info(_me, _from: *mut c_void, _to: *mut c_void) -> Answer { Answer::NOT_IMPLEMENTED }

    fn bus_count(me, media: i32, direction: i32) -> i32 { me.buses(media, direction) }
    fn bus_info(me, media: i32, direction: i32, index: i32, to: *mut abi::BusInfo) -> Answer {
        let side = index != 0;
        let info = (0..me.buses(media, direction)).contains(&index).then(|| abi::BusInfo {
            media,
            direction,
            channels: if media == abi::EVENT { 16 } else { me.channels(index) as i32 },
            name: wide(if media == abi::EVENT { "Notes" } else if side { "Sidechain" } else if direction == abi::INPUT { "Input" } else { "Output" }),
            kind: side.into(),
            flags: if side { 0 } else { abi::IS_DEFAULT_ACTIVE },
        });
        // SAFETY: 上に書いたとおり
        unsafe { give(to, info) }
    }
    fn activate_bus(me, media: i32, direction: i32, index: i32, on: u8) -> Answer {
        if !(0..me.buses(media, direction)).contains(&index) {
            return Answer::INVALID;
        }
        if index == 1 {
            me.side_on.store(on != 0, Ordering::Relaxed);
        }
        Answer::OK
    }
    fn set_bus_arrangements(me, inputs: *mut u64, input_count: i32, outputs: *mut u64, output_count: i32) -> Answer {
        if input_count < 0 || output_count < 0 || (input_count > 0 && inputs.is_null()) || (output_count > 0 && outputs.is_null()) {
            return Answer::INVALID;
        }
        // SAFETY: 上に書いたとおり
        let (inputs, outputs) = unsafe { (list(inputs.cast_const(), input_count as usize), list(outputs.cast_const(), output_count as usize)) };
        if let (true, &[], &[output]) = (me.unit.it.info().instrument, inputs, outputs) {
            return me.unit.it.layout(channels_of(output), 0).into();
        }
        let (&[main, ref rest @ ..], &[output]) = (inputs, outputs) else { return Answer::NO };
        if input_count != me.buses(abi::AUDIO, abi::INPUT) || main != output {
            return Answer::NO;
        }
        let side = match rest {
            [] => 0,
            [abi::NO_SPEAKERS, ..] => me.unit.it.side_channels(), // サイドチェーンは使わない、という頼み。主の並びだけ変える
            [side, ..] => channels_of(*side),
        };
        me.unit.it.layout(channels_of(main), side).into()
    }
    fn bus_arrangement(me, direction: i32, index: i32, to: *mut u64) -> Answer {
        let known = (0..me.buses(abi::AUDIO, direction)).contains(&index);
        // SAFETY: 上に書いたとおり
        unsafe { give(to, known.then(|| speakers(me.channels(index)))) }
    }

    // ---- 始まりと終わり ----

    fn can_process_sample_size(_me, size: i32) -> Answer { (size == abi::SAMPLE_32).into() }
    fn setup_processing(me, setup: *mut abi::ProcessSetup) -> Answer {
        // SAFETY: 上に書いたとおり
        let Some(setup) = (unsafe { setup.as_ref() }) else { return Answer::INVALID };
        if me.unit.it.is_active() || setup.sample_size != abi::SAMPLE_32 {
            return Answer::NO;
        }
        me.rate.store(setup.rate.to_bits(), Ordering::Relaxed);
        me.unit.it.offline(setup.mode == abi::OFFLINE);
        Answer::OK
    }
    fn set_active(me, on: u8) -> Answer {
        me.used.store(false, Ordering::Relaxed);
        if on == 0 {
            me.unit.stop();
            return Answer::OK;
        }
        let it = &me.unit.it;
        let rate = f64::from_bits(me.rate.load(Ordering::Relaxed));
        let started = it.is_active() || me.unit.room.enter().is_some_and(|mut sound| it.activate(&mut sound.stage, rate));
        me.serve_if_main();
        started.into()
    }
    fn set_processing(me, on: u8) -> Answer {
        // 止まったあとの再開。前の音を残さない
        if on != 0
            && me.used.swap(false, Ordering::Relaxed)
            && let Some(mut sound) = me.unit.room.enter()
        {
            let stage = &mut sound.stage;
            if shielded(|| stage.reset(&me.unit.it)).is_err() {
                me.unit.it.fail(stage);
            }
        }
        Answer::OK
    }
    fn latency(me) -> u32 { me.unit.it.latency() }
    fn tail(me) -> u32 { me.unit.it.tail() }
    fn needs(_me) -> u32 {
        abi::NEEDS_PLAYING | abi::NEEDS_TEMPO | abi::NEEDS_METER | abi::NEEDS_BEATS | abi::NEEDS_BAR
    }
    fn process(me, data: *mut abi::ProcessData) -> Answer {
        // SAFETY: 上に書いたとおり
        unsafe { data.as_ref().map_or(Answer::INVALID, |data| me.process(data)) }
    }

    // ---- 保存 ----

    fn get_state(me, to: *mut Object<abi::Stream>) -> Answer {
        if to.is_null() {
            return Answer::INVALID;
        }
        let mut data = me.unit.it.save();
        let mut rest = &mut data[..];
        while !rest.is_empty() {
            let mut n = 0;
            // SAFETY: 上に書いたとおり
            let answer = unsafe { ((*(*to).table).write)(to.cast(), rest.as_mut_ptr().cast(), rest.len() as i32, &mut n) };
            match usize::try_from(n) {
                Ok(n) if answer == Answer::OK && (1..=rest.len()).contains(&n) => rest = &mut rest[n..],
                _ => return Answer::NO,
            }
        }
        Answer::OK
    }
    fn set_state(me, from: *mut Object<abi::Stream>) -> Answer {
        if from.is_null() {
            return Answer::INVALID;
        }
        let data = read_state(|to| {
            let mut n = 0;
            // SAFETY: 上に書いたとおり
            let answer = unsafe { ((*(*from).table).read)(from.cast(), to.as_mut_ptr().cast(), to.len().min(1 << 20) as i32, &mut n) };
            usize::try_from(n).ok().filter(|n| answer == Answer::OK || *n > 0)
        });
        let loaded = data.is_some_and(|data| me.unit.it.load(&data));
        me.serve_if_main();
        loaded.into()
    }
    fn set_component_state(_me, _from: *mut Object<abi::Stream>) -> Answer { Answer::OK } // 同じ 1 個なので、set_state() で済んでいる

    // ---- つまみ ----

    fn assignment(me, bus: i32, channel: i16, controller: i16, to: *mut u32) -> Answer {
        let hand = hand_for(channel, controller).filter(|_| bus == 0 && me.unit.it.info().notes);
        // SAFETY: 上に書いたとおり
        hand.map_or(Answer::NO, |hand| unsafe { give(to, Some(HANDS + hand)) })
    }
    fn param_count(me) -> i32 { (me.unit.it.info().params.len() as u32 + hands(&me.unit.it)) as i32 }
    fn param_info(me, index: i32, to: *mut abi::ParamInfo) -> Answer {
        let p = usize::try_from(index).ok().and_then(|i| me.unit.it.info().params.get(i));
        let flag = |on: bool, flag| if on { flag } else { 0 };
        let info = p.map(|p| abi::ParamInfo {
            id: p.n,
            title: wide(p.name),
            short_title: wide(p.name),
            units: [0; 128],
            step_count: p.steps.len().saturating_sub(1) as i32,
            default: to_normal(p, p.default_host()),
            unit: 0,
            flags: flag(p.automate, abi::CAN_AUTOMATE) | flag(p.steps.len() > 2, abi::IS_LIST) | flag(p.is_bypass(), abi::IS_BYPASS),
        });
        let first = me.unit.it.info().params.len();
        let hand = usize::try_from(index).ok().and_then(|i| i.checked_sub(first)).map(|i| i as u32).filter(|hand| *hand < hands(&me.unit.it));
        let info = info.or_else(|| hand.map(|hand| abi::ParamInfo {
            id: HANDS + hand,
            title: wide(&hand_name(hand)),
            short_title: wide(&hand_name(hand)),
            units: [0; 128],
            step_count: 0,
            default: hand_default(hand),
            unit: 0,
            flags: abi::IS_HIDDEN,
        }));
        // SAFETY: 上に書いたとおり
        unsafe { give(to, info) }
    }
    fn to_text(me, param: u32, value: f64, to: *mut [u16; 128]) -> Answer {
        let Some(i) = me.unit.it.index_of(param) else {
            // SAFETY: 上に書いたとおり
            return hand_of(&me.unit.it, param).map_or(Answer::NO, |_| unsafe { give(to, Some(wide(&format!("{value:.3}")))) });
        };
        let p = me.unit.it.param(i);
        // SAFETY: 上に書いたとおり
        unsafe { give(to, Some(wide(&p.format(from_normal(p, value))))) }
    }
    fn from_text(me, param: u32, text: *const u16, to: *mut f64) -> Answer {
        if text.is_null() {
            return Answer::NO;
        }
        // SAFETY: 上に書いたとおり。終わりの 0 より先は読まない
        let units: Vec<u16> = (0..128).map(|k| unsafe { text.add(k).read_unaligned() }).take_while(|unit| *unit != 0).collect();
        let text = String::from_utf16_lossy(&units);
        let x = match me.unit.it.index_of(param) {
            Some(i) => me.unit.it.param(i).parse(&text).map(|x| to_normal(me.unit.it.param(i), x)),
            None => hand_of(&me.unit.it, param).and_then(|_| text.trim().parse().ok()).filter(|x| (0.0..=1.0).contains(x)),
        };
        // SAFETY: 上に書いたとおり
        x.map_or(Answer::NO, |x| unsafe { give(to, Some(x)) })
    }
    fn to_plain(me, param: u32, value: f64) -> f64 {
        let Some(i) = me.unit.it.index_of(param) else { return value };
        let p = me.unit.it.param(i);
        p.to_plain(from_normal(p, value))
    }
    fn from_plain(me, param: u32, plain: f64) -> f64 {
        let Some(i) = me.unit.it.index_of(param) else { return plain };
        let p = me.unit.it.param(i);
        to_normal(p, p.to_host(plain))
    }
    fn value(me, param: u32) -> f64 {
        me.serve();
        let it = &me.unit.it;
        let Some(i) = it.index_of(param) else { return hand_of(it, param).map_or(0.0, hand_default) };
        to_normal(it.param(i), it.value(i))
    }
    fn set_value(me, param: u32, value: f64) -> Answer {
        let it = &me.unit.it;
        let Some(i) = it.index_of(param) else { return if hand_of(it, param).is_some() { Answer::OK } else { Answer::INVALID } };
        it.show(i, from_normal(it.param(i), value));
        me.serve();
        Answer::OK
    }
    fn set_component_handler(me, handler: *mut Object<abi::Handler>) -> Answer {
        // SAFETY: 上に書いたとおり
        me.set_handler(unsafe { Handler::new(handler) });
        Answer::OK
    }
    fn create_view(me, name: *const std::ffi::c_char) -> *mut c_void {
        // SAFETY: 上に書いたとおり。me は、Component の頭を指していて、窓が消えるまで参照の数で生かしておく
        if !name.is_null() && unsafe { std::ffi::CStr::from_ptr(name) } == abi::EDITOR {
            return view::View::make(me).cast();
        }
        null_mut()
    }
}

const fn unknown<const FACE: usize>() -> abi::Unknown {
    abi::Unknown { query: query::<FACE>, add_ref: add_ref::<FACE>, release: release::<FACE> }
}
const fn base<const FACE: usize>() -> abi::Base {
    abi::Base { unknown: unknown::<FACE>(), initialize: initialize::<FACE>, terminate: terminate::<FACE> }
}

static COMPONENT_TABLE: abi::Component = abi::Component {
    base: base::<COMPONENT>(),
    controller_class: controller_class::<COMPONENT>,
    set_io_mode: set_io_mode::<COMPONENT>,
    bus_count: bus_count::<COMPONENT>,
    bus_info: bus_info::<COMPONENT>,
    routing_info: routing_info::<COMPONENT>,
    activate_bus: activate_bus::<COMPONENT>,
    set_active: set_active::<COMPONENT>,
    set_state: set_state::<COMPONENT>,
    get_state: get_state::<COMPONENT>,
};
static PROCESSOR_TABLE: abi::Processor = abi::Processor {
    unknown: unknown::<PROCESSOR>(),
    set_bus_arrangements: set_bus_arrangements::<PROCESSOR>,
    bus_arrangement: bus_arrangement::<PROCESSOR>,
    can_process_sample_size: can_process_sample_size::<PROCESSOR>,
    latency: latency::<PROCESSOR>,
    setup_processing: setup_processing::<PROCESSOR>,
    set_processing: set_processing::<PROCESSOR>,
    process: process::<PROCESSOR>,
    tail: tail::<PROCESSOR>,
};
static CONTROLLER_TABLE: abi::Controller = abi::Controller {
    base: base::<CONTROLLER>(),
    set_component_state: set_component_state::<CONTROLLER>,
    set_state: set_state::<CONTROLLER>,
    get_state: get_state::<CONTROLLER>,
    param_count: param_count::<CONTROLLER>,
    param_info: param_info::<CONTROLLER>,
    to_text: to_text::<CONTROLLER>,
    from_text: from_text::<CONTROLLER>,
    to_plain: to_plain::<CONTROLLER>,
    to_normal: from_plain::<CONTROLLER>,
    value: value::<CONTROLLER>,
    set_value: set_value::<CONTROLLER>,
    set_handler: set_component_handler::<CONTROLLER>,
    create_view: create_view::<CONTROLLER>,
};
static NEEDS_TABLE: abi::Needs = abi::Needs { unknown: unknown::<NEEDS>(), needs: needs::<NEEDS> };
static MAPPING_TABLE: abi::Mapping = abi::Mapping { unknown: unknown::<MAPPING>(), assignment: assignment::<MAPPING> };
static INSPECT_TABLE: abi::Inspect = abi::Inspect { unknown: unknown::<INSPECT>(), inspector: inspector::<INSPECT> };

// ---- 入口 --------------------------------------------------------------------

/// 製品 1 つの、入口の中身。ファイルが読み込まれている間、ずっとある
#[repr(C)]
struct Factory {
    table: *const abi::Factory,
    product: Product,
}

static FACTORY_TABLE: abi::Factory = abi::Factory {
    unknown: abi::Unknown { query: Factory::query, add_ref: Factory::one, release: Factory::one },
    info: Factory::info,
    count: Factory::count,
    class_info: Factory::class_info,
    create: Factory::create,
    class_info_2: Factory::class_info_2,
    class_info_unicode: Factory::class_info_unicode,
    set_host: Factory::set_host,
};

impl Factory {
    /// # Safety
    /// `this` は、`Mouth::factory()` が返したもの
    unsafe fn product(this: *mut c_void) -> Product {
        // SAFETY: 呼ぶ側の約束どおり
        unsafe { (*this.cast::<Factory>()).product }
    }

    unsafe extern "system" fn query(this: *mut c_void, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
        // SAFETY: id と to は、ホストが用意した正しいもの
        unsafe {
            let known = matches!(id.read_unaligned(), abi::UNKNOWN | abi::FACTORY | abi::FACTORY_2 | abi::FACTORY_3);
            to.write(if known { this } else { null_mut() });
            if known { Answer::OK } else { Answer::NO_INTERFACE }
        }
    }
    unsafe extern "system" fn one(_: *mut c_void) -> u32 {
        1
    }
    unsafe extern "system" fn count(_: *mut c_void) -> i32 {
        1
    }
    unsafe extern "system" fn info(this: *mut c_void, to: *mut abi::FactoryInfo) -> Answer {
        // SAFETY: this と to は、ホストが渡す正しいもの。下の 3 つも同じ
        unsafe {
            let i = Self::product(this).info;
            give(to, Some(abi::FactoryInfo { vendor: narrow(&i.vendor.to_string_lossy()), url: narrow(&i.url.to_string_lossy()), email: [0; 128], flags: abi::IS_UNICODE }))
        }
    }
    unsafe extern "system" fn class_info(this: *mut c_void, index: i32, to: *mut abi::ClassInfo) -> Answer {
        // SAFETY: info() と同じ
        unsafe {
            let i = Self::product(this).info;
            let info = || abi::ClassInfo { id: abi::class_id(i), cardinality: abi::MANY, category: narrow(abi::AUDIO_EFFECT), name: narrow(&i.name.to_string_lossy()) };
            give(to, (index == 0).then(info))
        }
    }
    unsafe extern "system" fn class_info_2(this: *mut c_void, index: i32, to: *mut abi::ClassInfo2) -> Answer {
        // SAFETY: info() と同じ
        unsafe {
            let i = Self::product(this).info;
            let info = || abi::ClassInfo2 {
                id: abi::class_id(i),
                cardinality: abi::MANY,
                category: narrow(abi::AUDIO_EFFECT),
                name: narrow(&i.name.to_string_lossy()),
                flags: 0,
                sub_categories: narrow(i.vst3_features),
                vendor: narrow(&i.vendor.to_string_lossy()),
                version: narrow(&i.version.to_string_lossy()),
                sdk_version: narrow(abi::SDK),
            };
            give(to, (index == 0).then(info))
        }
    }
    unsafe extern "system" fn class_info_unicode(this: *mut c_void, index: i32, to: *mut abi::ClassInfoW) -> Answer {
        // SAFETY: info() と同じ
        unsafe {
            let i = Self::product(this).info;
            let info = || abi::ClassInfoW {
                id: abi::class_id(i),
                cardinality: abi::MANY,
                category: narrow(abi::AUDIO_EFFECT),
                name: wide(&i.name.to_string_lossy()),
                flags: 0,
                sub_categories: narrow(i.vst3_features),
                vendor: wide(&i.vendor.to_string_lossy()),
                version: wide(&i.version.to_string_lossy()),
                sdk_version: wide(abi::SDK),
            };
            give(to, (index == 0).then(info))
        }
    }
    unsafe extern "system" fn set_host(_: *mut c_void, _host: *mut c_void) -> Answer {
        Answer::OK
    }
    unsafe extern "system" fn create(this: *mut c_void, class: *const abi::Id, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
        // SAFETY: どれも、ホストが渡す正しいもの
        unsafe {
            let product = Self::product(this);
            to.write(null_mut());
            if class.read_unaligned() != abi::class_id(product.info) {
                return Answer::NO_INTERFACE;
            }
            catch_panics();
            let Ok(component) = shielded(|| Component::make(product)) else {
                complain(&format!("{}: 作れなかった", product.info.name.to_string_lossy()));
                return Answer::NO;
            };
            let answer = query::<COMPONENT>(component.cast(), id, to);
            release::<COMPONENT>(component.cast());
            answer
        }
    }
}

/// 試験用。製品の説明を差し替えて、入口を作る
#[cfg(test)]
pub(crate) fn factory_of(product: Product) -> *mut Object<abi::Factory> {
    Box::into_raw(Box::new(Factory { table: &raw const FACTORY_TABLE, product })).cast()
}

/// 製品の型から、入口を作る
pub struct Mouth<E: Effect>(PhantomData<E>);

impl<E: Effect> Mouth<E> {
    const FACTORY: &'static Factory = &Factory { table: &raw const FACTORY_TABLE, product: Product::of::<E>() };

    /// `GetPluginFactory` という名前の関数が返すもの
    pub fn factory() -> *mut c_void {
        const { assert!(E::Params::INFO.params.len() <= 4096, "つまみが多すぎる") };
        std::ptr::from_ref(Self::FACTORY).cast_mut().cast()
    }
}
