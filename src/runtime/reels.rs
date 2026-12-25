//! 覚えた音の置き場と、そのメモリを裏で用意する倉庫番（docs/spec.md 8.3）

use crate::effect::{GRID, Transport};
use crate::memory::{Buffer, CACHE_LINE, NoMemory, Number};
use crate::runtime::atom::{AtomicBool, AtomicPtr, AtomicUsize};
use crate::runtime::knobs::Change;
use crate::runtime::print::Stamp;
use std::io;
use std::ptr::null_mut;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::Duration;

/// 1 巻きに入る格子の数（48 kHz で 85 ms）
pub(crate) const REEL: usize = 128;
/// 曲の位置が分からない
pub(crate) const NOWHERE: i64 = i64::MIN;
/// この格子のあと、計算を休んだ
pub(crate) const REST: i64 = i64::MIN + 1;

// ---- 覚えた音 ---------------------------------------------------------------

/// 覚えた 1 格子の、音のほかのもの。1 度の取り寄せで全部読めるように、1 つの単位に収める
#[derive(Clone, Copy)]
#[repr(C, align(64))]
pub(crate) struct Note {
    pub before: Stamp, // その格子の前までの指紋。空なら、まだ覚えていない
    pub after: Stamp,  // そのあとの指紋
    pub print: u64,    // その格子に届いたものの指紋
    pub next: i64,     // 前に通ったとき、次に行った格子
    pub next_id: u32,  // それを覚えた巻きの番号
    pub tail: f32,     // そのときの tail()
    pub from: u8,      // 格子の中で、音が入っている範囲
    pub to: u8,
}
const _: () = assert!(size_of::<Note>() == CACHE_LINE);

const EMPTY: Stamp = Stamp::EMPTY;
const BLANK: Note = Note { before: EMPTY, after: EMPTY, print: 0, next: NOWHERE, next_id: 0, tail: 0.0, from: 0, to: 0 };

/// 1 格子の、1 つのチャンネルの音
#[derive(Clone, Copy)]
#[repr(C, align(64))]
pub(crate) struct Sheet(pub [f32; GRID]);

/// 覚えた音の 1 巻き。曲の決まった場所の、続いた 128 格子ぶん
#[repr(C)]
pub(crate) struct Reel {
    pub place: i64, // 曲の頭から数えて何巻き目か
    pub used: i64,  // 最後に使った時（格子の通し番号）
    pub id: u32,    // 棚に置くたびに変わる番号
    newer: Option<Seat>,
    older: Option<Seat>,
    channels: usize,
    sound: Box<[Sheet]>,
    shown: Box<[f32]>, // 製品が窓に見せた値。格子ごとに、並べて
    pub notes: [Note; REEL],
}

impl Reel {
    fn new(channels: usize, shown: usize) -> Self {
        // 0 で作ると、OS は触るまでメモリを割り当てない。音声スレッドで初めて触ることにならないように、0 でない数で埋める
        let sound = vec![Sheet([1.0; GRID]); channels * REEL].into_boxed_slice();
        let shown = vec![1.0; shown * REEL].into_boxed_slice();
        Reel { place: NOWHERE, used: 0, id: 0, newer: None, older: None, channels, sound, shown, notes: [BLANK; REEL] }
    }

    fn bytes(channels: usize, shown: usize) -> usize {
        size_of::<Reel>() + channels * REEL * size_of::<Sheet>() + shown * REEL * size_of::<f32>()
    }

    /// その格子で、製品が窓に見せた値
    pub(crate) fn shown(&self, grid: usize) -> &[f32] {
        let count = self.shown.len() / REEL;
        &self.shown[grid * count..][..count]
    }
    pub(crate) fn shown_mut(&mut self, grid: usize) -> &mut [f32] {
        let count = self.shown.len() / REEL;
        &mut self.shown[grid * count..][..count]
    }

    /// `grid` は、この巻きの何番目か
    #[inline]
    pub(crate) fn sound(&self, channel: usize, grid: usize) -> &[f32; GRID] {
        &self.sound[grid * self.channels + channel].0
    }
    #[inline]
    pub(crate) fn sound_mut(&mut self, channel: usize, grid: usize) -> &mut [f32; GRID] {
        &mut self.sound[grid * self.channels + channel].0
    }
    /// 1 格子の、全部のチャンネル
    #[inline]
    pub(crate) fn sheets(&self, grid: usize) -> &[Sheet] {
        &self.sound[grid * self.channels..][..self.channels]
    }

    fn clear(&mut self) {
        self.place = NOWHERE;
        (self.newer, self.older) = (None, None);
        for note in &mut self.notes {
            note.before = EMPTY;
        }
    }
}

// ---- 表 ---------------------------------------------------------------------

const SEATS: usize = 8;
const DRAWERS: usize = 512;

/// 表の中の、1 巻きの居場所
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Seat {
    drawer: u16,
    seat: u16,
}

#[repr(C, align(64))]
struct Drawer {
    place: [i64; SEATS],
    reel: [Option<Box<Reel>>; SEATS],
}

/// 曲の場所から、覚えた音を引く表。同じ場所を、設定違いなどで何通りか覚えておける
pub(crate) struct Cabinet {
    drawers: Box<[Drawer]>,
    newest: Option<Seat>,
    oldest: Option<Seat>,
    len: usize,
    serial: u32,
}

impl Cabinet {
    /// 同じ場所を、何通りまで覚えるか
    pub(crate) const WAYS: usize = 4;

    pub(crate) fn new() -> Self {
        let drawers = (0..DRAWERS).map(|_| Drawer { place: [NOWHERE; SEATS], reel: Default::default() }).collect();
        Cabinet { drawers, newest: None, oldest: None, len: 0, serial: 0 }
    }

    fn drawer(place: i64) -> usize {
        place as u64 as usize % DRAWERS
    }

    #[inline]
    pub(crate) fn reel(&self, at: Seat) -> &Reel {
        self.drawers[at.drawer as usize].reel[at.seat as usize].as_deref().expect("空の席を指している")
    }
    #[inline]
    pub(crate) fn reel_mut(&mut self, at: Seat) -> &mut Reel {
        self.drawers[at.drawer as usize].reel[at.seat as usize].as_deref_mut().expect("空の席を指している")
    }

    /// この場所を覚えた、全部の巻き
    #[inline]
    pub(crate) fn at(&self, place: i64) -> impl Iterator<Item = (Seat, &Reel)> {
        let drawer = Self::drawer(place);
        let d = &self.drawers[drawer];
        d.place.iter().zip(&d.reel).enumerate().filter_map(move |(seat, (at, reel))| {
            let reel = if *at == place { reel.as_deref()? } else { return None };
            Some((Seat { drawer: drawer as u16, seat: seat as u16 }, reel))
        })
    }

    /// この引き出しに、もう席がない
    pub(crate) fn is_full(&self, place: i64) -> bool {
        !self.drawers[Self::drawer(place)].place.contains(&NOWHERE)
    }

    /// この引き出しで、いちばん長く使っていないもの
    pub(crate) fn oldest_at(&self, place: i64) -> Option<Seat> {
        let drawer = Self::drawer(place);
        let reels = self.drawers[drawer].reel.iter().enumerate().filter_map(|(seat, reel)| Some((seat, reel.as_deref()?)));
        reels.min_by_key(|(_, reel)| reel.used).map(|(seat, _)| Seat { drawer: drawer as u16, seat: seat as u16 })
    }

    /// 置く。席がなければ、そのまま返す
    pub(crate) fn put(&mut self, mut reel: Box<Reel>, place: i64, now: i64) -> Result<Seat, Box<Reel>> {
        let drawer = Self::drawer(place);
        let d = &mut self.drawers[drawer];
        let Some(seat) = d.place.iter().position(|at| *at == NOWHERE) else { return Err(reel) };
        self.serial = self.serial.wrapping_add(1);
        reel.place = place;
        reel.id = self.serial;
        d.place[seat] = place;
        d.reel[seat] = Some(reel);
        self.len += 1;
        let at = Seat { drawer: drawer as u16, seat: seat as u16 };
        self.touch(at, now);
        Ok(at)
    }

    /// 表から外す
    pub(crate) fn take(&mut self, at: Seat) -> Box<Reel> {
        self.unlink(at);
        let d = &mut self.drawers[at.drawer as usize];
        d.place[at.seat as usize] = NOWHERE;
        let mut reel = d.reel[at.seat as usize].take().expect("空の席を指している");
        reel.clear();
        self.len -= 1;
        reel
    }

    /// 使った
    #[inline]
    pub(crate) fn touch(&mut self, at: Seat, now: i64) {
        self.reel_mut(at).used = now;
        if self.newest != Some(at) {
            self.raise(at);
        }
    }

    pub(crate) fn oldest(&self) -> Option<Seat> {
        self.oldest
    }
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    #[inline(never)]
    fn raise(&mut self, at: Seat) {
        self.unlink(at);
        if let Some(before) = self.newest {
            self.reel_mut(before).newer = Some(at);
        }
        self.reel_mut(at).older = self.newest;
        self.newest = Some(at);
        self.oldest = self.oldest.or(Some(at));
    }

    fn unlink(&mut self, at: Seat) {
        let reel = self.reel_mut(at);
        let (newer, older) = (reel.newer.take(), reel.older.take());
        if let Some(newer) = newer {
            self.reel_mut(newer).older = older;
        }
        if let Some(older) = older {
            self.reel_mut(older).newer = newer;
        }
        if self.oldest == Some(at) {
            self.oldest = newer;
        }
        if self.newest == Some(at) {
            self.newest = older;
        }
    }
}

// ---- 過ぎた格子 -------------------------------------------------------------

/// 過ぎた 1 格子に届いたものの、指紋と、つまみの変化。いつも取っておく
#[derive(Clone, Copy, Default)]
pub(crate) struct Past {
    pub print: u64,
    pub changes: u32, // つまみの変化が始まる番号
    pub count: u32,   // その数
}
// SAFETY: 全部のビットが 0 なら、default() と同じ値
unsafe impl Number for Past {}

/// 1 格子に届いたもの。追いつくときに、もう一度なぞる
#[derive(Clone, Copy)]
pub(crate) struct Moment {
    pub before: Stamp,
    pub grid: i64,  // 曲の頭から数えた格子
    pub count: i64, // 製品に見せた、格子の番号
    pub transport: Transport,
    pub past: Past,
    pub from: u8, // 格子の中で、音が届いた範囲
    pub to: u8,
    pub side_on: bool,
    pub whole: bool, // before が、音の記憶の全部を表しているか
}
// SAFETY: 数と bool だけなので、全部のビットが 0 でも正しい値
unsafe impl Number for Moment {}

/// 過ぎた格子の輪。`moments` と音は、製品を停めている間だけ書く
pub(crate) struct History {
    pub pasts: Buffer<Past>,
    pub moments: Buffer<Moment>,
    pub changes: Buffer<Change>, // 長さは 2 の累乗。番号が一周しても、続きの場所になる
    lanes: usize,                // 入力とサイドチェーンのチャンネル
    sound: Buffer<[f32; GRID]>,
}

impl History {
    pub(crate) fn new(grids: usize, lanes: usize, knobs: usize) -> Result<Self, NoMemory> {
        Ok(History {
            pasts: Buffer::new(grids)?,
            moments: Buffer::new(grids)?,
            changes: Buffer::new(((grids + knobs) * 2 + 256).next_power_of_two())?,
            lanes,
            sound: Buffer::new(grids * lanes)?,
        })
    }
    /// 何格子ぶん入るか
    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.pasts.len()
    }
    #[inline]
    pub(crate) fn rows(&self, i: usize) -> &[[f32; GRID]] {
        &self.sound[i * self.lanes..][..self.lanes]
    }
    #[inline]
    pub(crate) fn rows_mut(&mut self, i: usize) -> &mut [[f32; GRID]] {
        &mut self.sound[i * self.lanes..][..self.lanes]
    }
    #[inline]
    pub(crate) fn changes_of(&self, p: Past) -> &[Change] {
        &self.changes[p.changes as usize & (self.changes.len() - 1)..][..p.count as usize]
    }
}

// ---- 倉庫番との受け渡し -----------------------------------------------------

/// 1 本のスレッドから、もう 1 本のスレッドへ渡す
pub(crate) struct Pipe<T, const N: usize> {
    from: AtomicUsize,
    to: AtomicUsize,
    slots: [AtomicPtr<T>; N],
}

impl<T, const N: usize> Pipe<T, N> {
    /// 試験で、読み書きの場所を見分ける。手順（src/tests/order.rs）の番号の順
    #[cfg(test)]
    pub(crate) fn spots(&self) -> Vec<usize> {
        vec![self.to.place(), self.slots[0].place(), self.from.place()]
    }
    pub(crate) fn new() -> Self {
        Pipe { from: AtomicUsize::new(0), to: AtomicUsize::new(0), slots: std::array::from_fn(|_| AtomicPtr::new(null_mut())) }
    }
    fn is_full(&self) -> bool {
        self.len() == N
    }
    fn len(&self) -> usize {
        self.to.load(Ordering::Acquire).wrapping_sub(self.from.load(Ordering::Acquire))
    }
    /// 渡す側。いっぱいなら、そのまま返す
    pub(crate) fn push(&self, x: Box<T>) -> Result<(), Box<T>> {
        if self.is_full() {
            return Err(x);
        }
        let to = self.to.load(Ordering::Relaxed);
        self.slots[to % N].store(Box::into_raw(x), Ordering::Release);
        self.to.store(to.wrapping_add(1), Ordering::Release);
        Ok(())
    }
    /// 受け取る側
    pub(crate) fn pop(&self) -> Option<Box<T>> {
        let from = self.from.load(Ordering::Relaxed);
        if from == self.to.load(Ordering::Acquire) {
            return None;
        }
        let x = self.slots[from % N].swap(null_mut(), Ordering::Acquire);
        self.from.store(from.wrapping_add(1), Ordering::Release);
        // SAFETY: 空でなければ、push() で into_raw() したもの。取り出すときに空にするので、受け取れるのは 1 度だけ
        (!x.is_null()).then(|| unsafe { Box::from_raw(x) })
    }
}

impl<T, const N: usize> Drop for Pipe<T, N> {
    fn drop(&mut self) {
        while self.pop().is_some() {}
    }
}

/// 1 個のプラグインが、倉庫番から受け取る口。音声スレッドは、待つこともメモリを確保することもない
pub(crate) struct Supply {
    channels: usize,
    lanes: usize,
    knobs: usize,
    shown: usize,
    stock: usize,
    grids: AtomicUsize,
    quota: AtomicUsize,
    wants: AtomicBool,
    reels: Pipe<Reel, 32>,
    old_reels: Pipe<Reel, 32>,
    histories: Pipe<History, 4>,
    old_histories: Pipe<History, 4>,
}

/// 倉庫番が、1 個のプラグインに渡した分
#[derive(Default)]
pub(crate) struct Given {
    reels: usize,
    grids: usize,
}

impl Supply {
    pub(crate) fn new(rate: f64, channels: usize, lanes: usize, knobs: usize, shown: usize) -> Self {
        let stock = 30.min(2 + (rate * 0.3 / (REEL * GRID) as f64) as usize);
        Supply {
            channels, lanes, knobs, shown, stock, grids: AtomicUsize::new(0), quota: AtomicUsize::new(0), wants: AtomicBool::new(false),
            reels: Pipe::new(), old_reels: Pipe::new(), histories: Pipe::new(), old_histories: Pipe::new(),
        }
    }

    // ---- 音声スレッド ----

    pub(crate) fn ask_reels(&self, on: bool) {
        self.wants.store(on, Ordering::Relaxed);
    }
    /// この長さの輪がほしい
    pub(crate) fn ask_history(&self, grids: usize) {
        self.grids.store(grids, Ordering::Relaxed);
    }
    pub(crate) fn reel(&self) -> Option<Box<Reel>> {
        self.reels.pop()
    }
    pub(crate) fn history(&self) -> Option<Box<History>> {
        self.histories.pop()
    }
    pub(crate) fn can_return(&self) -> bool {
        !self.old_reels.is_full()
    }
    /// [`Supply::can_return`] のときだけ呼ぶ
    pub(crate) fn return_reel(&self, reel: Box<Reel>) {
        let given = self.old_reels.push(reel);
        debug_assert!(given.is_ok());
    }
    pub(crate) fn return_history(&self, history: Box<History>) {
        let given = self.old_histories.push(history); // 受け取った数より多くは返さないので、あふれない
        debug_assert!(given.is_ok());
    }
    /// 何巻きまで持ってよいか
    pub(crate) fn quota(&self) -> usize {
        self.quota.load(Ordering::Relaxed)
    }

    // ---- 倉庫番 ----

    fn wants(&self) -> bool {
        self.wants.load(Ordering::Relaxed)
    }

    pub(crate) fn serve(&self, given: &mut Given, quota: usize) {
        self.quota.store(quota, Ordering::Relaxed);
        while self.old_reels.pop().is_some() {
            given.reels -= 1;
        }
        while self.old_histories.pop().is_some() {}
        while self.wants() && given.reels < quota && self.reels.len() < self.stock {
            if self.reels.push(Box::new(Reel::new(self.channels, self.shown))).is_err() {
                break;
            }
            given.reels += 1;
        }
        let grids = self.grids.load(Ordering::Relaxed);
        if grids > given.grids
            && self.histories.len() == 0
            && let Ok(history) = History::new(grids, self.lanes, self.knobs)
            && self.histories.push(Box::new(history)).is_ok()
        {
            given.grids = grids;
        }
    }
}

// ---- 倉庫番 -----------------------------------------------------------------

/// 倉庫番。重い製品が 1 つでも動いている間だけ、0.1 秒ごとに見回って、足りないものを用意する
pub(crate) struct Warehouse {
    works: Arc<Works>,
    keeper: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Works {
    book: Mutex<Book>,
    bell: Condvar,
}

#[derive(Default)]
struct Book {
    clients: Vec<(Arc<Supply>, Given)>,
    closing: bool,
}

/// 全部で使ってよいメモリ
const LIMIT: usize = 256 << 20;

fn lock<T>(x: &Mutex<T>) -> MutexGuard<'_, T> {
    x.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Warehouse {
    /// 同じプラグインの全部で、1 人の倉庫番を使う。スレッドを作れなければエラー
    pub(crate) fn open() -> io::Result<Arc<Self>> {
        static SHARED: Mutex<Weak<Warehouse>> = Mutex::new(Weak::new());
        let mut shared = lock(&SHARED);
        if let Some(open) = shared.upgrade() {
            return Ok(open);
        }
        let works = Arc::new(Works::default());
        let keeper = std::thread::Builder::new().name("volund".into()).spawn({
            let works = Arc::clone(&works);
            move || works.keep()
        })?;
        let open = Arc::new(Warehouse { works, keeper: Some(keeper) });
        *shared = Arc::downgrade(&open);
        Ok(open)
    }

    pub(crate) fn join(&self, supply: Arc<Supply>) {
        lock(&self.works.book).clients.push((supply, Given::default()));
    }
    pub(crate) fn leave(&self, supply: &Arc<Supply>) {
        lock(&self.works.book).clients.retain(|(s, _)| !Arc::ptr_eq(s, supply));
    }
}

impl Works {
    fn keep(&self) {
        let mut book = lock(&self.book);
        while !book.closing {
            let busy = book.clients.iter().filter(|(s, _)| s.wants()).count().max(1);
            for (supply, given) in &mut book.clients {
                supply.serve(given, LIMIT / Reel::bytes(supply.channels, supply.shown) / busy);
            }
            book = self.bell.wait_timeout(book, Duration::from_millis(100)).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

impl Drop for Warehouse {
    fn drop(&mut self) {
        lock(&self.works.book).closing = true;
        self.works.bell.notify_all();
        if let Some(keeper) = self.keeper.take() {
            let _ = keeper.join(); // 倉庫番が途中で倒れていても、することは同じ
        }
    }
}
