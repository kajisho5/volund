//! Where the remembered sound is kept, and the keeper who gets that memory ready in the background (docs/spec.md 8.3)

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

/// The number of cells in one reel (85 ms at 48 kHz)
pub(crate) const REEL: usize = 128;
/// The song position is not known
pub(crate) const NOWHERE: i64 = i64::MIN;
/// After this cell, the computing rested
pub(crate) const REST: i64 = i64::MIN + 1;

// ---- remembered sound -------------------------------------------------------

/// Everything about one remembered cell except the sound. Kept within one unit, so that a single fetch reads all of it
#[derive(Clone, Copy)]
#[repr(C, align(64))]
pub(crate) struct Note {
    pub before: Stamp, // the fingerprint up to just before the cell. If it is empty, the cell is not remembered yet
    pub after: Stamp,  // the fingerprint after it
    pub print: u64,    // the fingerprint of what came in the cell
    pub next: i64,     // the cell it went to next, the last time it passed
    pub next_id: u32,  // the number of the reel that remembers it
    pub tail: f32,     // tail() at that time
    pub from: u8,      // the part of the cell that has sound
    pub to: u8,
}
const _: () = assert!(size_of::<Note>() == CACHE_LINE);

const EMPTY: Stamp = Stamp::EMPTY;
const BLANK: Note = Note { before: EMPTY, after: EMPTY, print: 0, next: NOWHERE, next_id: 0, tail: 0.0, from: 0, to: 0 };

/// The sound of one channel for one cell
#[derive(Clone, Copy)]
#[repr(C, align(64))]
pub(crate) struct Sheet(pub [f32; GRID]);

/// One reel of remembered sound: 128 cells in a row at a fixed place in the song
#[repr(C)]
pub(crate) struct Reel {
    pub place: i64, // which reel it is, counted from the start of the song
    pub used: i64,  // when it was last used (the running number of the cell)
    pub id: u32,    // a number that changes each time it is put on the shelf
    newer: Option<Seat>,
    older: Option<Seat>,
    channels: usize,
    sound: Box<[Sheet]>,
    shown: Box<[f32]>, // the values the product showed in the window, one cell after another
    pub notes: [Note; REEL],
}

impl Reel {
    fn new(channels: usize, shown: usize) -> Self {
        // If it is made with 0, the OS gives no memory until it is touched. To keep the audio thread from being the first to touch it, it is filled with a number other than 0
        let sound = vec![Sheet([1.0; GRID]); channels * REEL].into_boxed_slice();
        let shown = vec![1.0; shown * REEL].into_boxed_slice();
        Reel { place: NOWHERE, used: 0, id: 0, newer: None, older: None, channels, sound, shown, notes: [BLANK; REEL] }
    }

    fn bytes(channels: usize, shown: usize) -> usize {
        size_of::<Reel>() + channels * REEL * size_of::<Sheet>() + shown * REEL * size_of::<f32>()
    }

    /// The values the product showed in the window in that cell
    pub(crate) fn shown(&self, grid: usize) -> &[f32] {
        let count = self.shown.len() / REEL;
        &self.shown[grid * count..][..count]
    }
    pub(crate) fn shown_mut(&mut self, grid: usize) -> &mut [f32] {
        let count = self.shown.len() / REEL;
        &mut self.shown[grid * count..][..count]
    }

    /// `grid` is which cell of this reel it is
    #[inline]
    pub(crate) fn sound(&self, channel: usize, grid: usize) -> &[f32; GRID] {
        &self.sound[grid * self.channels + channel].0
    }
    #[inline]
    pub(crate) fn sound_mut(&mut self, channel: usize, grid: usize) -> &mut [f32; GRID] {
        &mut self.sound[grid * self.channels + channel].0
    }
    /// All the channels of one cell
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

// ---- the table --------------------------------------------------------------

const SEATS: usize = 8;
const DRAWERS: usize = 512;

/// Where one reel is in the table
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

/// The table that finds remembered sound by the place in the song. The same place can be remembered in several ways, with different settings for example
pub(crate) struct Cabinet {
    drawers: Box<[Drawer]>,
    newest: Option<Seat>,
    oldest: Option<Seat>,
    len: usize,
    serial: u32,
}

impl Cabinet {
    /// In how many ways the same place is remembered at most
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
        self.drawers[at.drawer as usize].reel[at.seat as usize].as_deref().expect("it points to an empty seat")
    }
    #[inline]
    pub(crate) fn reel_mut(&mut self, at: Seat) -> &mut Reel {
        self.drawers[at.drawer as usize].reel[at.seat as usize].as_deref_mut().expect("it points to an empty seat")
    }

    /// All the reels that remember this place
    #[inline]
    pub(crate) fn at(&self, place: i64) -> impl Iterator<Item = (Seat, &Reel)> {
        let drawer = Self::drawer(place);
        let d = &self.drawers[drawer];
        d.place.iter().zip(&d.reel).enumerate().filter_map(move |(seat, (at, reel))| {
            let reel = if *at == place { reel.as_deref()? } else { return None };
            Some((Seat { drawer: drawer as u16, seat: seat as u16 }, reel))
        })
    }

    /// There is no seat left in this drawer
    pub(crate) fn is_full(&self, place: i64) -> bool {
        !self.drawers[Self::drawer(place)].place.contains(&NOWHERE)
    }

    /// The one in this drawer that has not been used for the longest time
    pub(crate) fn oldest_at(&self, place: i64) -> Option<Seat> {
        let drawer = Self::drawer(place);
        let reels = self.drawers[drawer].reel.iter().enumerate().filter_map(|(seat, reel)| Some((seat, reel.as_deref()?)));
        reels.min_by_key(|(_, reel)| reel.used).map(|(seat, _)| Seat { drawer: drawer as u16, seat: seat as u16 })
    }

    /// Puts it in. If there is no seat, gives it back as it is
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

    /// Takes it out of the table
    pub(crate) fn take(&mut self, at: Seat) -> Box<Reel> {
        self.unlink(at);
        let d = &mut self.drawers[at.drawer as usize];
        d.place[at.seat as usize] = NOWHERE;
        let mut reel = d.reel[at.seat as usize].take().expect("it points to an empty seat");
        reel.clear();
        self.len -= 1;
        reel
    }

    /// It was used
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

// ---- past cells -------------------------------------------------------------

/// The fingerprint of what came in one past cell, and the changes of the knobs. Always kept
#[derive(Clone, Copy, Default)]
pub(crate) struct Past {
    pub print: u64,
    pub changes: u32, // the number at which the changes of the knobs begin
    pub count: u32,   // how many there are
}
// SAFETY: if all bits are 0, it is the same value as default()
unsafe impl Number for Past {}

/// What came in one cell. It is gone through once more when catching up
#[derive(Clone, Copy)]
pub(crate) struct Moment {
    pub before: Stamp,
    pub grid: i64,  // the cell, counted from the start of the song
    pub count: i64, // the number of the cell shown to the product
    pub transport: Transport,
    pub past: Past,
    pub from: u8, // the part of the cell in which sound came in
    pub to: u8,
    pub side_on: bool,
    pub whole: bool, // whether before stands for the whole audio state
}
// SAFETY: there are only numbers and bool, so it is a correct value even if all bits are 0
unsafe impl Number for Moment {}

/// The ring of past cells. `moments` and the sound are written only while the product is paused
pub(crate) struct History {
    pub pasts: Buffer<Past>,
    pub moments: Buffer<Moment>,
    pub changes: Buffer<Change>, // the length is a power of 2. Even when the numbers wrap around, the place goes on from the last one
    lanes: usize,                // the channels of the input and the side-chain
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
    /// How many cells it holds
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

// ---- exchange with the keeper -----------------------------------------------

/// Hands things from one thread to another
pub(crate) struct Pipe<T, const N: usize> {
    from: AtomicUsize,
    to: AtomicUsize,
    slots: [AtomicPtr<T>; N],
}

impl<T, const N: usize> Pipe<T, N> {
    /// In tests, tells the places of the reads and writes apart. In the order of the numbers in the steps (src/tests/order.rs)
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
    /// The side that hands over. If it is full, gives it back as it is
    pub(crate) fn push(&self, x: Box<T>) -> Result<(), Box<T>> {
        if self.is_full() {
            return Err(x);
        }
        let to = self.to.load(Ordering::Relaxed);
        self.slots[to % N].store(Box::into_raw(x), Ordering::Release);
        self.to.store(to.wrapping_add(1), Ordering::Release);
        Ok(())
    }
    /// The side that receives
    pub(crate) fn pop(&self) -> Option<Box<T>> {
        let from = self.from.load(Ordering::Relaxed);
        if from == self.to.load(Ordering::Acquire) {
            return None;
        }
        let x = self.slots[from % N].swap(null_mut(), Ordering::Acquire);
        self.from.store(from.wrapping_add(1), Ordering::Release);
        // SAFETY: if it is not empty, it came from into_raw() in push(). It is emptied when taken out, so it can be received only once
        (!x.is_null()).then(|| unsafe { Box::from_raw(x) })
    }
}

impl<T, const N: usize> Drop for Pipe<T, N> {
    fn drop(&mut self) {
        while self.pop().is_some() {}
    }
}

/// The interface through which one plugin receives from the keeper. The audio thread neither waits nor allocates memory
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

/// What the keeper has given to one plugin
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

    // ---- the audio thread ----

    pub(crate) fn ask_reels(&self, on: bool) {
        self.wants.store(on, Ordering::Relaxed);
    }
    /// Wants a ring of this length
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
    /// Call it only when [`Supply::can_return`]
    pub(crate) fn return_reel(&self, reel: Box<Reel>) {
        let given = self.old_reels.push(reel);
        debug_assert!(given.is_ok());
    }
    pub(crate) fn return_history(&self, history: Box<History>) {
        let given = self.old_histories.push(history); // it never returns more than it received, so this does not overflow
        debug_assert!(given.is_ok());
    }
    /// How many reels it may hold
    pub(crate) fn quota(&self) -> usize {
        self.quota.load(Ordering::Relaxed)
    }

    // ---- the keeper ----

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

// ---- the keeper -------------------------------------------------------------

/// The keeper. Only while at least one heavy product is running, looks around every 0.1 seconds and gets ready what is missing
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

/// The memory that may be used in total
const LIMIT: usize = 256 << 20;

fn lock<T>(x: &Mutex<T>) -> MutexGuard<'_, T> {
    x.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Warehouse {
    /// All instances of the same plugin share one keeper. An error if the thread cannot be made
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
            let _ = keeper.join(); // even if the keeper has fallen on the way, what to do is the same
        }
    }
}
