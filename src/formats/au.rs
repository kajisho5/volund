//! The interface for AU (Audio Unit, version 2). It follows the rules of macOS directly, without a conversion part in between

pub mod abi;
pub(crate) mod mac;
#[cfg(target_os = "macos")]
mod view;

use super::{History, Member, ReplaySwitch, Unit, apart, complain, hush, list};
#[cfg(target_os = "macos")]
use crate::glue::WINDOW;
use crate::glue::{Curve, ParamInfo, PluginInfo, PortInfo};
use crate::memory::Buffer;
use crate::runtime::atom::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicU64};
use crate::runtime::denormals::NoDenormals;
use crate::runtime::engine::{Io, Place};
use crate::runtime::inspect::Inspector;
use crate::runtime::keys::Message;
use crate::runtime::instance::{ASK_REPORT, ASK_RESTART, Instance, Product, Stage, catch_panics, lock, shielded};
use crate::runtime::ports::{Further, MAX_OUTPUTS, MAX_SIDES};
use crate::runtime::room::Room;
use crate::runtime::struck::{Played, Struck};
use crate::runtime::text::copy_text;
use abi::Answer;
use mac::{Mac, Ref};
use std::ffi::{CStr, c_void};
use std::ptr::{NonNull, null, null_mut};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock, Weak};

const FIRST_RATE: f64 = 44100.0; // the sample rate until the host decides
const FIRST_FRAMES: u32 = 1156; // the longest length of one block until the host decides. The value macOS prescribes
const ENDLESS: f64 = 3600.0; // the length of a reverb tail that never ends (seconds). Infinity breaks hosts that turn it into an integer
const SAMPLE: usize = size_of::<f32>();

/// The order of the buses. Indexes into formats and sources
const MAIN: usize = 0;
const SIDE: usize = 1;
const MORE_SIDES: usize = 2;
const OUTPUT: usize = MORE_SIDES + MAX_SIDES; // and the further outputs after it
const PORTS: usize = OUTPUT + 1 + MAX_OUTPUTS;

// ---- What the audio thread sees ----------------------------------------------

/// Something the main thread replaces and the audio thread reads. Neither waits for the other
struct Shown<T> {
    now: AtomicPtr<T>, // null if there is none
    all: Mutex<Vec<NonNull<T>>>, // the current one, and the earlier ones not yet dropped
}

impl<T> Shown<T> {
    fn new() -> Self {
        Shown { now: AtomicPtr::new(null_mut()), all: Mutex::default() }
    }

    /// # Safety
    /// Use it only while inside the room (`Unit::room`)
    #[inline]
    unsafe fn get(&self) -> Option<&T> {
        // SAFETY: change() drops only when nobody is in the room
        unsafe { self.now.load(Ordering::Acquire).as_ref() }
    }

    /// Looks at the previous one to decide the next. The previous one is dropped only after the audio thread is done with it
    fn change<S>(&self, room: &Room<S>, next: impl FnOnce(Option<&T>) -> Option<T>) {
        let mut all = lock(&self.all);
        // SAFETY: only this function drops, and this function on any other thread is waiting for the lock
        let next = next(unsafe { self.now.load(Ordering::Acquire).as_ref() }).map(|x| NonNull::from(Box::leak(Box::new(x))));
        self.now.store(next.map_or(null_mut(), NonNull::as_ptr), Ordering::Release);
        all.extend(next);
        if all.len() > usize::from(next.is_some())
            && let Some(_guest) = room.try_enter()
        {
            all.retain(|x| {
                let keep = Some(*x) == next;
                if !keep {
                    // SAFETY: it was made from a Box. Nobody is in the room, so it is no longer in use
                    drop(unsafe { Box::from_raw(x.as_ptr()) });
                }
                keep
            });
        }
    }

    /// A copy of the current one. May be called from any thread
    fn copy(&self) -> Option<T>
    where
        T: Copy,
    {
        let _all = lock(&self.all);
        // SAFETY: it is dropped only while holding this lock
        unsafe { self.now.load(Ordering::Acquire).as_ref().copied() }
    }
}

impl<T> Drop for Shown<T> {
    fn drop(&mut self) {
        for x in lock(&self.all).drain(..) {
            // SAFETY: it was made from a Box. This is going away, so it will not be used any more
            drop(unsafe { Box::from_raw(x.as_ptr()) });
        }
    }
}

/// Where the input sound is pulled from
#[derive(Clone, Copy)]
enum Source {
    Unit(abi::Connection),
    Function(abi::Pull, *mut c_void),
}

// ---- Changes that reached the knobs -------------------------------------------

/// Something that moves at a set time. Times are samples counted from the start of the block
#[derive(Clone, Copy)]
pub(crate) struct Move {
    param: usize,
    order: u64, // order of arrival, counted together with those that have no set time
    start: f64,
    end: f64, // if the same as start, it is not a line but a jump at that time
    from: f64,
    to: f64,
    now: f64, // how far it has moved
    done: bool,
}

impl Move {
    fn at(&self, x: f64) -> f64 {
        if x >= self.end { self.to } else { self.from + (self.to - self.from) * (x - self.start) / (self.end - self.start) }
    }

    /// Moves on to time `x`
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
        // one with steps does not pass through the steps in between
        stage.change(it, self.param, if step && !self.done { self.from } else { self.at(now) });
    }
}

/// The knobs the host moved. In AU they arrive from any thread, at any time
pub(crate) struct Turned {
    values: Box<[AtomicU64]>, // the values at the start of the next block. The bits of an f64
    marks: Box<[AtomicU64]>,  // which of those values are new. One bit per knob
    any: AtomicBool,          // whether any of marks is set
    timed: Room<Vec<Move>>,   // the ones with a set time. The place is taken at the start and does not grow
    count: AtomicU64,         // the changes that arrived so far
    last: Box<[AtomicU64]>,   // per knob, which of them set its value
    over: Box<[AtomicU64]>,   // per knob, the last one that had a set time but did not get into the list. All before it in the list is out of date
    late: AtomicU64,          // the changes before this one were meant for a block that is over. Only the audio thread uses it
}

impl Turned {
    pub(crate) fn new(params: usize) -> Self {
        let zeros = |n| (0..n).map(|_| AtomicU64::new(0)).collect();
        Turned { values: zeros(params), marks: zeros(params.div_ceil(64)), any: AtomicBool::new(false), timed: Room::new(Self::list(params)), count: AtomicU64::new(1), last: zeros(params), over: zeros(params), late: AtomicU64::new(0) }
    }
    fn list(params: usize) -> Vec<Move> {
        Vec::with_capacity(2 * params + 64)
    }

    /// For tests, to tell apart the places that are read and written. In the order of the numbers in the steps (src/tests/order.rs)
    #[cfg(test)]
    pub(crate) fn spots(&self) -> Vec<usize> {
        vec![self.marks[0].place(), self.any.place(), self.values[0].place()]
    }
    /// The same, for a change that did not get into the list
    #[cfg(test)]
    pub(crate) fn list_spots(&self) -> Vec<usize> {
        vec![self.timed.spots()[0], self.marks[0].place(), self.over[0].place()]
    }

    /// For tests: a jump with a set time, as it comes from the host
    #[cfg(test)]
    pub(crate) fn jump(&self, param: usize, time: f64, to: f64) {
        self.plan(Move { param, order: 0, start: time, end: time, from: to, to, now: time, done: false });
    }
    /// For tests: as long as what it returns is there, another thread is in the room
    #[cfg(test)]
    pub(crate) fn hold(&self) -> impl Drop + '_ {
        self.timed.try_enter().unwrap()
    }
    /// For tests: a block that is long enough for everything
    #[cfg(test)]
    pub(crate) fn play(&self, stage: &mut Stage, it: &Instance) {
        let mut moves = Vec::new();
        self.take(stage, it, &mut moves);
        moves.iter_mut().for_each(|m| m.advance(f64::INFINITY, stage, it));
    }

    pub(crate) fn set(&self, i: usize, x: f64) {
        self.put(i, x, self.count.fetch_add(1, Ordering::Relaxed));
    }
    fn put(&self, i: usize, x: f64, order: u64) {
        self.values[i].store(x.to_bits(), Ordering::Relaxed);
        self.last[i].store(order, Ordering::Relaxed);
        self.marks[i / 64].fetch_or(1 << (i % 64), Ordering::Release);
        self.any.swap(true, Ordering::Release); // with store, when two threads turn one after the other, the mark of the first may not be seen
    }

    /// A change with a set time. If there is no place to keep it, at least the last value comes out right
    fn plan(&self, mut m: Move) {
        m.order = self.count.fetch_add(1, Ordering::Relaxed);
        let Some(mut timed) = self.timed.try_enter() else {
            // An older one may still be in the list. It must not come after this one (src/tests/order.rs)
            self.over[m.param].store(m.order, Ordering::Relaxed);
            return self.put(m.param, m.to, m.order);
        };
        if timed.len() < timed.capacity() {
            timed.push(m);
        } else if let Some(last) = timed.iter_mut().rev().find(|x| x.param == m.param) {
            (last.to, last.end, last.order) = (m.to, last.end.max(m.end), m.order);
        } else {
            self.put(m.param, m.to, m.order);
        }
    }

    /// Forgets what has not reached the sound yet
    fn clear(&self) {
        self.any.swap(false, Ordering::Acquire);
        for marks in &self.marks {
            marks.swap(0, Ordering::Relaxed);
        }
        if let Some(mut timed) = self.timed.enter() {
            timed.clear();
        }
    }

    /// Received on the audio thread. `moves` must be empty
    #[inline]
    pub(crate) fn take(&self, stage: &mut Stage, it: &Instance, moves: &mut Vec<Move>) {
        if self.any.load(Ordering::Relaxed) {
            self.take_marks(stage, it);
        }
        match self.timed.try_enter() {
            Some(mut timed) if !timed.is_empty() => {
                std::mem::swap(&mut *timed, moves);
                drop(timed);
                self.sort(moves);
            }
            Some(_) => {}
            // They stay in the list until the next block
            None => self.late.store(self.count.load(Ordering::Relaxed), Ordering::Relaxed),
        }
    }

    /// Leaves out what a newer value has replaced, and puts the rest in the order in which it is heard
    fn sort(&self, moves: &mut Vec<Move>) {
        let late = self.late.load(Ordering::Relaxed);
        moves.retain_mut(|m| {
            let is_late = m.order < late;
            if is_late {
                (m.start, m.end, m.now) = (0.0, 0.0, 0.0); // its time is over, so it comes before all that belongs to this block
            }
            m.order >= self.over[m.param].load(Ordering::Relaxed) && !(is_late && m.order < self.last[m.param].load(Ordering::Relaxed))
        });
        moves.sort_unstable_by(|a, b| a.start.total_cmp(&b.start).then(a.order.cmp(&b.order)));
    }

    /// Clears the notice, then takes the marks. The other way round, a turn made in between leaves only its mark and never reaches the sound (src/tests/order.rs)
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

// ---- The bell to the main thread ----------------------------------------------

/// Tells the main thread what happened on the audio thread. Just ringing never waits and never allocates memory
struct Bell {
    mac: &'static Mac,
    source: *mut c_void,
}

impl Bell {
    fn new(mac: &'static Mac, au: Weak<Au>) -> Option<Self> {
        unsafe extern "C" fn answer(to: *mut c_void) {
            // SAFETY: to is what was handed over below. It lives until forget()
            let au = unsafe { &*to.cast::<Weak<Au>>() }.upgrade();
            if let Some(au) = au {
                let _ = shielded(|| au.serve());
            }
        }
        unsafe extern "C" fn forget(to: *mut c_void) {
            // SAFETY: it was made from a Box below. It will not ring any more
            let _ = shielded(|| drop(unsafe { Box::from_raw(to.cast::<Weak<Au>>()) }));
        }
        // SAFETY: all of it is handed over as macOS prescribes. au is released in forget(), once it can no longer ring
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
        // SAFETY: source lives until this goes away
        unsafe { (self.mac.dispatch_source_merge_data)(self.source, 1) };
    }
}
impl Drop for Bell {
    fn drop(&mut self) {
        // SAFETY: it was made in new()
        unsafe {
            (self.mac.dispatch_source_cancel)(self.source);
            (self.mac.dispatch_release)(self.source);
        }
    }
}

// ---- One plugin ---------------------------------------------------------------

/// The place the audio thread uses
struct Desk {
    memory: Buffer<f32>, // holds the sound that was pulled. `length` per channel, first the main ones, then the side-chain
    length: usize,
    moves: Vec<Move>, // the knobs that move in this block
    played: Played,   // the notes to play in this block
    pass: Pass,
}

/// The host renders the outputs of a product one after another, each with a call of its own. The first call computes all of them, and the others get what is ready.
/// An AU is never told which outputs are in use, so it goes by what the host took the last time
#[derive(Default)]
struct Pass {
    when: Option<(u64, usize)>, // the time and the length. None before the first one
    taken: u32,                 // one bit for each output
    on: u32,                    // those that were computed
    silent: bool,
    answer: Option<Answer>, // None if it went well
}

struct Listener {
    id: u32,
    call: abi::Listener,
    user: *mut c_void,
}

/// The table of the entry functions is at the head. The host calls with a pointer to here
#[repr(C)]
pub(crate) struct Au {
    interface: abi::Interface,
    mac: &'static Mac,
    instance: AtomicPtr<c_void>, // this AU as the host sees it. It arrives with open()
    unit: Unit<Desk>,
    inspector: OnceLock<Inspector>,
    replay: OnceLock<ReplaySwitch>,
    history: OnceLock<History>,
    started: AtomicBool,
    formats: Mutex<[abi::Format; PORTS]>, // main input, side-chains, outputs
    most_frames: AtomicU32,
    sources: [Shown<Source>; OUTPUT],
    watchers: Shown<Vec<(abi::Pull, *mut c_void)>>, // whom to tell before and after a render
    song: Shown<abi::HostCallbacks>,
    listener: Shown<abi::MidiListener>, // hears the notes that are sent
    turned: Turned,
    struck: Struck,
    reset: AtomicBool, // at the start of the next block, forget reverb and the like
    error: AtomicI32,  // the latest failure of a render. Cleared once it is read
    listeners: Mutex<Vec<Listener>>,
    preset: Mutex<(i32, String)>,
    edited: Box<[AtomicBool]>, // of the values the product decided, the ones the host has not been told yet
    edits: AtomicBool,         // whether there are any of them
    told: [AtomicU32; 2],      // the latency and tail the host has been told
    bell: OnceLock<Bell>,
    rung: AtomicBool,
    #[cfg(target_os = "macos")]
    own: Weak<Au>,
    #[cfg(target_os = "macos")]
    windows: Mutex<Vec<Arc<view::Opened>>>,
}

// SAFETY: the host calls from any thread. The pointers inside belong to the host or macOS, and by the rules may be used on any thread.
// Everything whose contents change is an atomic, or behind a lock, or in the room
unsafe impl Send for Au {}
// SAFETY: the same
unsafe impl Sync for Au {}

type Done = Result<(), Answer>;

impl Au {
    /// Returned holding one count (`Arc`). close() gives it back
    fn make(product: Product, mac: &'static Mac) -> *const Au {
        let (params, notes) = (product.info.params.len(), product.info.notes);
        let unit = Unit::new(product, |_| Desk { memory: Buffer::default(), length: 0, moves: Turned::list(params), played: Struck::list(notes), pass: Pass::default() });
        let format = |channels: usize| abi::Format::usual(FIRST_RATE, channels.max(1) as u32);
        let (main, side) = (unit.it.main_channels(), unit.it.side_channels());
        let au = Arc::new_cyclic(|_own| Au {
            interface: abi::Interface { open, close, lookup: if notes { lookup_notes } else { lookup }, reserved: null_mut() },
            mac,
            instance: AtomicPtr::new(null_mut()),
            unit,
            inspector: OnceLock::new(),
            replay: OnceLock::new(),
            history: OnceLock::new(),
            started: AtomicBool::new(false),
            formats: Mutex::new(std::array::from_fn(|port| format(if port == SIDE { side } else { main }))),
            most_frames: AtomicU32::new(FIRST_FRAMES),
            sources: std::array::from_fn(|_| Shown::new()),
            watchers: Shown::new(),
            song: Shown::new(),
            listener: Shown::new(),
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
        // SAFETY: the place does not change until the count is gone
        let _ = au.inspector.set(unsafe { Unit::inspector(&raw const au.unit) });
        // SAFETY: the same
        let _ = au.replay.set(unsafe { Unit::replay_switch(&raw const au.unit) });
        // SAFETY: the same
        let _ = au.history.set(unsafe { Unit::history(&raw const au.unit) });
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

    // ---- Start and end ----

    fn start(&self) -> Done {
        if self.is_started() {
            return Ok(());
        }
        let formats = *lock(&self.formats);
        let (info, [input, side, output]) = (self.it().info(), [MAIN, SIDE, OUTPUT].map(|port| formats[port]));
        let sides = if info.sidechain { side.channels as usize } else { 0 };
        let more = formats[MORE_SIDES..].iter().take(info.sidechains.len()).chain(formats[OUTPUT + 1..].iter().take(info.outputs.len()));
        let apart = input.channels != output.channels && !info.instrument || more.clone().any(|one| one.channels != output.channels);
        if apart || !self.it().layout(output.channels as usize, sides) {
            return Err(Answer::FORMAT_NOT_SUPPORTED);
        }
        let mut sound = self.unit.room.enter().ok_or(Answer::NOT_STARTABLE)?;
        let (stage, desk) = sound.both();
        let length = self.most_frames.load(Ordering::Relaxed) as usize;
        let size = length.checked_mul(output.channels as usize * (1 + more.count()) + sides).ok_or(Answer::NOT_STARTABLE)?;
        desk.memory = Buffer::new(size).map_err(|_| Answer::NOT_STARTABLE)?;
        desk.length = length;
        desk.pass.when = None;
        self.turned.clear(); // Instance already remembers the values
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

    /// There was a change that needs a rebuild, so it stops and starts again by itself. Renders in the meantime are silent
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

    // ---- Telling the host ----

    fn ring(&self) {
        if let Some(bell) = self.bell.get()
            && !self.rung.swap(true, Ordering::AcqRel)
        {
            bell.ring();
        }
    }
    /// If requests have piled up, calls the main thread
    #[inline]
    fn ring_if_asked(&self) {
        if self.it().asks(ASK_RESTART | ASK_REPORT) || self.edits.load(Ordering::Relaxed) || self.has_new_times() {
            self.ring();
        }
    }

    /// Handles the requests that have piled up, on the main thread
    fn serve(&self) {
        self.rung.swap(false, Ordering::AcqRel); // with store, the requests below might be read before this is cleared
        if self.it().takes(ASK_RESTART) {
            self.it().restart_asked();
            self.restart();
        }
        self.serve_reports();
        if self.edits.swap(false, Ordering::Acquire) {
            for (i, edited) in self.edited.iter().enumerate() {
                if edited.swap(false, Ordering::Relaxed) {
                    // told in the same form as when the user moves a knob, the host can record it as automation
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
            // SAFETY: event lives until the call ends. The first two mean that the sender is not specified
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
    /// If the latency or the tail differs from what was told, tells it
    fn tell_times(&self) {
        for ((now, told), id) in self.times().into_iter().zip(&self.told).zip([abi::LATENCY, abi::TAIL_TIME]) {
            if told.swap(now, Ordering::Relaxed) != now {
                self.changed(id, abi::GLOBAL, 0);
            }
        }
    }

    /// Tells that a property changed. Copies the list before calling, so that a listener may remove itself inside the call
    fn changed(&self, id: u32, scope: u32, element: u32) {
        let to: Vec<_> = lock(&self.listeners).iter().filter(|x| x.id == id).map(|x| (x.call, x.user)).collect();
        for (call, user) in to {
            // SAFETY: called just as the host asked
            unsafe { call(user, self.instance.load(Ordering::Relaxed), id, scope, element) };
        }
    }

    // ---- Knobs ----

    /// Values in AU are always 32 bits
    fn precise(&self, i: usize, x: f32) -> f64 {
        ParamInfo::finer(self.it().value(i), x.into())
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
    /// `e` is a correct one that the host prepared
    unsafe fn schedule(&self, e: &abi::ParamEvent) -> Done {
        let i = self.param_at(e.param, e.scope, e.element)?;
        match e.kind {
            abi::IMMEDIATE => {
                // SAFETY: as the caller promised. The kind decides the contents
                let to = unsafe { e.values.jump };
                self.turn(i, to.value, to.time)
            }
            abi::RAMPED => {
                // SAFETY: the same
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

    // ---- Sound ----

    /// The tempo and position of the song, as the host gives them
    ///
    /// # Safety
    /// Call it while inside the room
    unsafe fn place(&self) -> Place {
        let mut p = Place::default();
        // SAFETY: as the caller promised. The host gave these functions as ones that can be called at any time during a render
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

    /// Pulls the input sound. None if nothing is connected
    ///
    /// # Safety
    /// Call it while inside the room. In `memory`, `length` samples per channel can be used. `frames` is at most `length`
    unsafe fn pull(&self, port: usize, memory: *mut f32, length: usize, channels: usize, time: *const abi::Time, frames: usize) -> Result<Option<[*const f32; 2]>, Answer> {
        // SAFETY: as the caller promised. It is the same all through this function
        let Some(source) = (unsafe { self.sources[port].get() }) else { return Ok(None) };
        let bytes = (frames * SAMPLE) as u32;
        // SAFETY: there are at most 2 channels, so it points inside memory
        let place = |c: usize| if c < channels { unsafe { memory.add(c * length) } } else { null_mut() };
        let list = [0, 1].map(|c| abi::Buffer { channels: 1, bytes, data: place(c).cast() });
        let mut to = abi::Buffers { count: channels as u32, list };
        let (mut flags, list) = (0, (&raw mut to).cast::<abi::Buffers>());
        // SAFETY: everything lives until the call ends
        let answer = unsafe {
            match *source {
                Source::Unit(from) => (self.mac.AudioUnitRender)(from.from, &mut flags, time, from.from_bus, frames as u32, list),
                Source::Function(pull, user) => pull(user, &mut flags, time, port as u32, frames as u32, list),
            }
        };
        if answer != Answer::OK {
            return Err(answer);
        }
        // The source may rewrite the pointers to its own place. Even if it is marked as silence, the contents are trusted instead
        let mut from = [null(); 2];
        for (c, (from, got)) in from.iter_mut().zip(&to.list).enumerate().take(channels) {
            let have = (got.bytes as usize / SAMPLE).min(frames);
            if got.data == place(c).cast() {
                // SAFETY: inside its own place. What was not written is sound of the previous block, so it is cleared
                unsafe { place(c).add(have).write_bytes(0, frames - have) };
            } else if have < frames {
                continue; // the missing part cannot be read, so it counts as silence
            }
            *from = got.data.cast::<f32>().cast_const();
        }
        Ok(Some(from))
    }

    /// The checks before a render. If they pass, writes the length of the block
    ///
    /// # Safety
    /// `to` is a correct one that the host prepared
    unsafe fn check(&self, bus: u32, frames: u32, to: *mut abi::Buffers) -> Done {
        if !self.is_started() {
            return Err(Answer::NOT_STARTED);
        }
        if frames > self.most_frames.load(Ordering::Relaxed) {
            return Err(Answer::TOO_MANY_FRAMES);
        }
        if bus as usize > self.it().info().outputs.len() {
            return Err(Answer::INVALID_ELEMENT);
        }
        // SAFETY: as the caller promised
        let list = unsafe { buffers(to) };
        let bytes = frames * SAMPLE as u32;
        if list.len() != self.it().main_channels() || list.iter().any(|b| !b.data.is_null() && b.bytes < bytes) {
            return Err(Answer::BAD_ARGUMENT);
        }
        list.iter_mut().for_each(|b| b.bytes = bytes);
        Ok(())
    }

    /// # Safety
    /// What is passed in are correct ones that the host prepared as macOS prescribes
    unsafe fn render(&self, flags: *mut u32, time: *const abi::Time, bus: u32, frames: u32, to: *mut abi::Buffers) -> Answer {
        if time.is_null() || to.is_null() {
            return Answer::BAD_ARGUMENT;
        }
        let mut unused = 0;
        let flags = if flags.is_null() { &raw mut unused } else { flags };
        let Some(mut sound) = self.unit.room.try_enter() else {
            // In the middle of starting again. Gets by with silence
            // SAFETY: as the caller promised. It is the same all through this function
            return unsafe { quiet(flags, frames, to) };
        };
        // SAFETY: the same
        if let Err(why) = unsafe { self.check(bus, frames, to) } {
            self.error.store(why.0, Ordering::Relaxed);
            return why;
        }
        // SAFETY: the same
        let tell = |more: u32| unsafe {
            for (call, user) in self.watchers.get().into_iter().flatten() {
                let mut flags = *flags | more;
                call(*user, &mut flags, time, bus, frames, to);
            }
        };
        tell(abi::PRE_RENDER); // the host may move knobs in here
        let (stage, desk) = sound.both();
        // SAFETY: the same
        let answer = unsafe {
            let (shares, frames) = (!self.it().info().outputs.is_empty(), frames as usize);
            let (mut said, mut own) = (0, abi::Buffers { count: 0, list: [abi::Buffer { channels: 1, bytes: 0, data: null_mut() }; 2] }); // for several outputs: computed in our own memory
            let mut answer = Answer::OK;
            if !shares || self.begins(&mut desk.pass, time, bus, frames) {
                let (said, to) = if shares {
                    own.count = self.it().main_channels() as u32;
                    (&raw mut said, (&raw mut own).cast())
                } else {
                    (flags, to)
                };
                answer = self.compute(stage, desk, said, time, frames, to);
                if shares {
                    desk.pass.silent = *said & abi::IS_SILENCE != 0;
                    desk.pass.answer = (answer != Answer::OK).then_some(answer);
                }
            }
            if shares { self.hand_over(desk, flags, bus, frames, to) } else { answer }
        };
        if answer != Answer::OK {
            self.error.store(answer.0, Ordering::Relaxed);
        }
        tell(if answer == Answer::OK { abi::POST_RENDER } else { abi::POST_RENDER | abi::RENDER_FAILED });
        drop(sound);
        self.ring_if_asked();
        answer
    }

    /// For a product with several outputs: is this the first one the host asks for in this block? Then all of them have to be computed
    ///
    /// # Safety
    /// The same as [`Au::render`]
    #[inline(never)]
    unsafe fn begins(&self, pass: &mut Pass, time: *const abi::Time, bus: u32, frames: usize) -> bool {
        // SAFETY: as the caller promised
        let time = unsafe { &*time };
        let (bit, when) = (1_u32 << bus, Some((if time.flags & abi::HAS_SAMPLE != 0 { time.sample.to_bits() } else { time.host }, frames)));
        let begins = pass.when != when || pass.taken & bit != 0;
        if begins {
            let on = pass.taken | bit;
            *pass = Pass { when, taken: 0, on, silent: false, answer: None };
        }
        begins
    }

    /// Hands over one of several outputs, after all of them were computed
    ///
    /// # Safety
    /// The same as [`Au::render`]. check() must have passed
    #[inline(never)]
    unsafe fn hand_over(&self, desk: &mut Desk, flags: *mut u32, bus: u32, frames: usize, to: *mut abi::Buffers) -> Answer {
        let (bit, main) = (1_u32 << bus, self.it().main_channels());
        let pass = &mut desk.pass;
        pass.taken |= bit;
        // The main one is where compute() puts a sound without a place, at the start. The others follow it
        let ready = pass.answer.is_none() && (bus == 0 || pass.on & bit != 0);
        // SAFETY: as the caller promised. allocate() made room for every output
        unsafe {
            let from = desk.memory.as_mut_ptr().add(bus as usize * main * desk.length);
            for (c, to) in buffers(to).iter_mut().enumerate() {
                let from = from.add(c * desk.length);
                if !ready {
                    from.write_bytes(0, frames);
                }
                if to.data.is_null() {
                    to.data = from.cast();
                } else {
                    from.copy_to(to.data.cast(), frames); // a host may pass the place it got from us the last time
                }
            }
            *flags = if pass.silent || !ready { *flags | abi::IS_SILENCE } else { *flags & !abi::IS_SILENCE };
        }
        pass.answer.unwrap_or(Answer::OK)
    }

    /// The outputs and the side-chains after the first ones
    ///
    /// # Safety
    /// The same as [`Au::compute`]
    #[inline(never)]
    unsafe fn further(&self, desk: &Desk, memory: *mut f32, time: *const abi::Time, frames: usize) -> Further {
        let (it, mut further) = (self.it(), Further::NOTHING);
        let (main, sides, length) = (it.main_channels(), it.side_channels(), desk.length);
        // SAFETY: as the caller promised. An instrument has no input, and only an instrument has more outputs, so nothing lies between its outputs
        unsafe {
            for i in (0..it.info().outputs.len()).filter(|i| desk.pass.on >> (i + 1) & 1 != 0) {
                further.outs[i].iter_mut().take(main).enumerate().for_each(|(c, to)| *to = memory.add(((i + 1) * main + c) * length));
            }
            for i in 0..it.info().sidechains.len() {
                let place = memory.add((main + sides + i * main) * length);
                if let Ok(Some(from)) = self.pull(MORE_SIDES + i, place, length, main, time, frames) {
                    further.side(i, &from[..main]);
                }
            }
        }
        further
    }

    /// # Safety
    /// The same as [`Au::render`]. check() must have passed
    unsafe fn compute(&self, stage: &mut Stage, desk: &mut Desk, flags: *mut u32, time: *const abi::Time, frames: usize, to: *mut abi::Buffers) -> Answer {
        let _guard = NoDenormals::new();
        let (it, length) = (self.it(), desk.length);
        let (main, sides) = (it.main_channels(), it.side_channels());
        let memory = desk.memory.as_mut_ptr();
        // SAFETY: as the caller promised. memory holds length samples for every channel of main and side-chain. It is the same all through this function
        unsafe {
            let input = if it.info().instrument {
                Ok(None)
            } else {
                self.pull(MAIN, memory, length, main, time, frames).and_then(|x| x.ok_or(Answer::NO_CONNECTION).map(Some))
            };
            // Even if the side-chain cannot be pulled, the main sound does not stop
            let side = if sides > 0 { self.pull(SIDE, memory.add(main * length), length, sides, time, frames).ok().flatten() } else { None };
            let further = it.has_further().then(|| self.further(desk, memory, time, frames));
            let mut outs = [null_mut(); 2];
            for (c, (to, out)) in buffers(to).iter_mut().zip(&mut outs).enumerate() {
                if to.data.is_null() {
                    to.data = memory.add(c * length).cast(); // the choice of the buffer is left to us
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
                shielded(|| self.run(stage, events, (input, side), outs, further.as_ref(), (time, frames))).map_err(|_| {
                    it.fail(stage);
                    self.send_notes(stage, time, frames);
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

    /// Computes one block. Returns whether it may have output a sound that is not silent
    ///
    /// # Safety
    /// Call it while inside the room. `frames` samples can be read and written through every pointer that is not null
    #[inline]
    unsafe fn run(&self, stage: &mut Stage, (moves, played): (&mut Vec<Move>, &mut Played), (input, side): (&[*const f32], &[*const f32]), outs: &[*mut f32], further: Option<&Further>, (time, frames): (*const abi::Time, usize)) -> bool {
        let it = self.it();
        if self.reset.load(Ordering::Relaxed) && self.reset.swap(false, Ordering::Relaxed) {
            stage.reset(it);
        }
        stage.begin(it, frames);
        // SAFETY: as the caller promised
        stage.place(&unsafe { self.place() });
        self.turned.take(stage, it, moves);
        if it.info().notes {
            self.struck.take(played);
        }
        let mut played = played.drain(..).peekable();
        let mut left = [null_mut(); 2];
        // SAFETY: the same
        let io = unsafe { Io::new(input, side, apart(outs, frames, &mut left)).with(further) }; // further() gave each of them a place of its own

        let run = |stage: &mut Stage, mut from, to| {
            while from < to {
                from = stage.run(&io, from, to);
                if stage.has_sent() {
                    // SAFETY: the same
                    unsafe { self.send_notes(stage, time, frames) };
                }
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
        // Reads the changes with a set time at the start of each cell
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
        played.for_each(|x| stage.note(x.2)); // those at times beyond this block
        for mut m in moves.drain(..) {
            // A line goes to the end of the block. The rest arrives again in the next block. A jump is applied even if its time is beyond this block
            m.advance(if m.start < m.end { frames as f64 } else { f64::INFINITY }, stage, it);
        }
        stage.end(it);
        stage.has_sounded()
    }

    /// Tells the host the notes the product sent
    ///
    /// # Safety
    /// Call it while inside the room. `time` is a correct one that the host prepared
    #[inline(never)]
    unsafe fn send_notes(&self, stage: &mut Stage, time: *const abi::Time, frames: usize) {
        // SAFETY: as the caller promised
        let Some(&abi::MidiListener { hear: Some(hear), user }) = (unsafe { self.listener.get() }) else {
            return stage.tell_sent(|_, _| {});
        };
        let (mut packets, mut at) = (abi::Packets::new(), 0);
        stage.tell_sent(|when, message| {
            let Some(bytes) = message.to_midi() else { return };
            let length = if bytes[0] >> 4 == 13 { 2 } else { 3 }; // the pressure of a channel is the only one with 2
            at = packets.add(at, when.min(frames.saturating_sub(1)) as u64, &bytes[..length]);
            if packets.is_full() {
                // SAFETY: the same. The list is only read before this returns
                unsafe { hear(user, time, 0, &packets) };
                (packets, at) = (abi::Packets::new(), 0);
            }
        });
        if !packets.is_empty() {
            // SAFETY: the same
            unsafe { hear(user, time, 0, &packets) };
        }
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

/// The list of sound buffers the host passed
///
/// # Safety
/// `to` is a correct one that the host prepared. While what is returned is in use, touch it nowhere else
unsafe fn buffers<'a>(to: *mut abi::Buffers) -> &'a mut [abi::Buffer] {
    // SAFETY: as the caller promised. The length of the list is in count
    unsafe { std::slice::from_raw_parts_mut((&raw mut (*to).list).cast(), (*to).count as usize) }
}

/// # Safety
/// The same as [`Au::render`]
#[cold]
unsafe fn quiet(flags: *mut u32, frames: u32, to: *mut abi::Buffers) -> Answer {
    // SAFETY: as the caller promised
    unsafe {
        for b in buffers(to) {
            let bytes = frames as usize * SAMPLE;
            if b.data.is_null() || (b.bytes as usize) < bytes {
                return Answer::NOT_NOW; // there is no place to hand over
            }
            b.data.write_bytes(0, bytes);
        }
        *flags |= abi::IS_SILENCE;
    }
    Answer::OK
}

// ---- Properties ----------------------------------------------------------------

/// Where the answer about a property is written. The host decides the size
#[derive(Clone, Copy)]
struct Reply {
    to: *mut u8,
    room: usize,
}

impl Reply {
    /// Copies as much as fits
    ///
    /// # Safety
    /// `room` bytes can be written to `to`
    unsafe fn put<T: Copy>(self, list: &[T]) {
        // SAFETY: as the caller promised
        unsafe { self.to.copy_from_nonoverlapping(list.as_ptr().cast(), size_of_val(list).min(self.room)) };
    }
    /// The contents of the question, which the host wrote there
    ///
    /// # Safety
    /// `room` bytes can be read from `to`. `T` is a type for which any row of bits is a correct value
    unsafe fn question<T: Copy>(self) -> Result<T, Answer> {
        // SAFETY: as the caller promised
        if self.room < size_of::<T>() { Err(Answer::BAD_ARGUMENT) } else { Ok(unsafe { self.to.cast::<T>().read_unaligned() }) }
    }
}

/// The size of a property, and whether it can be written
type Fact = Result<(usize, bool), Answer>;

/// A property of a fixed size. Without `reply`, the contents are not made
///
/// # Safety
/// The same as [`Reply::put`]
unsafe fn one<T: Copy>(reply: Option<Reply>, writable: bool, value: impl FnOnce() -> Result<T, Answer>) -> Fact {
    if let Some(reply) = reply {
        // SAFETY: as the caller promised
        unsafe { reply.put(&[value()?]) };
    }
    Ok((size_of::<T>(), writable))
}

/// Reads the contents the host passed. If they are short, but at least `least` bytes, the rest is filled with 0
///
/// # Safety
/// `size` bytes can be read from `from`. `T` is a type for which both all bits 0 and the contents of `from` are a correct value
unsafe fn given<T: Copy>(from: *const c_void, size: u32, least: usize) -> Result<T, Answer> {
    if (size as usize) < least {
        return Err(Answer::INVALID_VALUE);
    }
    let mut x = std::mem::MaybeUninit::<T>::zeroed();
    // SAFETY: as the caller promised
    unsafe {
        x.as_mut_ptr().cast::<u8>().copy_from_nonoverlapping(from.cast(), size_of::<T>().min(size as usize));
        Ok(x.assume_init())
    }
}

impl Au {
    fn elements(&self, scope: u32) -> Result<u32, Answer> {
        match scope {
            abi::INPUT => Ok(u32::from(!self.it().info().instrument) + u32::from(self.it().info().sidechain) + self.it().info().sidechains.len() as u32),
            abi::GLOBAL => Ok(1),
            abi::OUTPUT => Ok(1 + self.it().info().outputs.len() as u32),
            abi::GROUP | abi::PART => Ok(0),
            _ => Err(Answer::INVALID_SCOPE),
        }
    }
    /// The number of the bus. A question about the global scope is answered for the output
    fn port(&self, scope: u32, element: u32) -> Result<usize, Answer> {
        match scope {
            abi::GROUP | abi::PART => Err(Answer::INVALID_SCOPE),
            _ if element >= self.elements(scope)? => Err(Answer::INVALID_ELEMENT),
            abi::INPUT => Ok(element as usize),
            _ => Ok(OUTPUT + element as usize),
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

    /// Reads a property. Without `reply`, answers only the size and whether it can be written
    ///
    /// # Safety
    /// The place of `reply` can be read and written for the size written in it
    unsafe fn read(&self, id: u32, scope: u32, element: u32, reply: Option<Reply>) -> Fact {
        let (it, mac, still) = (self.it(), self.mac, !self.is_started());
        // SAFETY: as the caller promised. It is the same all through this function
        unsafe {
            // Those that each bus has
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
                    let more = |list: &[PortInfo], i: usize| list.get(i).map(|port| port.name).ok_or(Answer::INVALID_ELEMENT);
                    let name = match self.port(scope, element)? {
                        MAIN => "Input",
                        SIDE => "Sidechain",
                        OUTPUT => "Output",
                        port if port < OUTPUT => more(it.info().sidechains, port - MORE_SIDES)?,
                        port => more(it.info().outputs, port - OUTPUT - 1)?,
                    };
                    return one(reply, false, || Ok(mac.text(name)));
                }
                abi::MAKE_CONNECTION | abi::SET_RENDER_CALLBACK if matches!(scope, abi::GLOBAL | abi::INPUT) => {
                    // Those that are only written
                    return if reply.is_some() { Err(Answer::INVALID_PROPERTY) } else { Ok((size_of::<abi::Connection>(), true)) };
                }
                abi::PARAMETER_LIST if scope != abi::GLOBAL => return self.elements(scope).map(|_| (0, false)), // the knobs belong to the global scope
                _ => {}
            }
            // Those of which a product has one each
            if scope != abi::GLOBAL {
                let unknown = self.read(id, abi::GLOBAL, element, None) == Err(Answer::INVALID_PROPERTY);
                return Err(if unknown { Answer::INVALID_PROPERTY } else { Answer::INVALID_SCOPE });
            }
            match id {
                abi::CLASS_INFO => one(reply, true, || Ok(self.save())),
                abi::PARAMETER_LIST => {
                    if let Some(reply) = reply {
                        // In the order of the numbers. A knob added later always comes last, so existing automation does not shift even in hosts that go by the order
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
                abi::INSTRUMENT_COUNT if it.info().instrument => one(reply, false, || Ok(0_u32)), // there is only one instrument sound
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
                abi::MIDI_OUTPUTS if it.info().sends => one(reply, false, || Ok(mac.list(&[mac.text("Notes")]))),
                abi::MIDI_LISTENER if it.info().sends => one(reply, true, || {
                    Ok(self.listener.copy().unwrap_or(abi::MidiListener { hear: None, user: null_mut() }))
                }),
                abi::ELEMENT_NAME => Err(Answer::NOT_IN_USE),
                abi::PRESENT_PRESET => one(reply, true, || {
                    let preset = lock(&self.preset);
                    Ok(abi::Preset { number: preset.0, name: mac.text(&preset.1) })
                }),
                abi::OFFLINE_RENDER => one(reply, true, || Ok(u32::from(it.is_offline()))),
                #[cfg(target_os = "macos")]
                abi::COCOA_UI if WINDOW => {
                    let ui = if reply.is_some() { Some(view::class(mac).ok_or(Answer::INVALID_PROPERTY)?) } else { None };
                    one(reply, false, || ui.ok_or(Answer::INVALID_PROPERTY))
                }
                #[cfg(target_os = "macos")]
                abi::SELF => one(reply, false, || Ok(std::ptr::from_ref(self))),
                abi::INSPECTOR => one(reply, false, || Ok(self.inspector.get().map_or(null(), std::ptr::from_ref))),
                abi::REPLAY_SWITCH => one(reply, false, || Ok(self.replay.get().map_or(null(), std::ptr::from_ref))),
                abi::HISTORY => one(reply, false, || Ok(self.history.get().map_or(null(), std::ptr::from_ref))),
                _ => Err(Answer::INVALID_PROPERTY),
            }
        }
    }

    /// Writes a property
    ///
    /// # Safety
    /// `size` bytes can be read from `from`. The contents follow the rules of that property
    unsafe fn write(&self, id: u32, scope: u32, element: u32, from: *const c_void, size: u32) -> Done {
        // SAFETY: as the caller promised. It is the same all through this function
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
                abi::STREAM_FORMAT => return self.set_format(self.port(scope, element)?, given(from, size, 36)?, scope, element), // the last 4 bytes are a place that is not used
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
                    let song = given(from, size, size_of::<*mut c_void>())?; // old hosts pass a shorter one
                    self.song.change(&self.unit.room, |_| Some(song));
                }
                abi::MIDI_LISTENER => {
                    let listener: abi::MidiListener = given(from, size, size_of::<abi::MidiListener>())?;
                    self.listener.change(&self.unit.room, |_| listener.hear.is_some().then_some(listener));
                }
                abi::PRESENT_PRESET => {
                    let preset: abi::Preset = given(from, size, size_of::<abi::Preset>())?;
                    let name = self.mac.text_of(preset.name).filter(|_| preset.number < 0); // from 0 on are the factory presets. There are none yet
                    *lock(&self.preset) = (preset.number, name.ok_or(Answer::INVALID_VALUE)?);
                }
                abi::OFFLINE_RENDER => self.it().offline(given::<u32>(from, size, size_of::<u32>())? != 0),
                _ => return Err(Answer::NOT_WRITABLE),
            }
        }
        self.changed(id, scope, element);
        Ok(())
    }

    /// Clears a property
    fn erase(&self, id: u32, scope: u32, element: u32) -> Done {
        // SAFETY: the contents are not read, so there is nothing to keep
        unsafe { self.read(id, scope, element, None)? };
        match id {
            abi::HOST_CALLBACKS => self.song.change(&self.unit.room, |_| None),
            abi::MIDI_LISTENER => self.listener.change(&self.unit.room, |_| None),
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
        let (before, others) = {
            let mut formats = lock(&self.formats);
            let same = (formats[port].rate, formats[port].channels) == (format.rate, format.channels);
            if same {
                return Ok(());
            }
            if self.is_started() {
                return Err(Answer::NOT_WRITABLE);
            }
            let before = std::mem::replace(&mut formats[port], format);
            // The further ones are always like the main output. A host that does not use them never sets them, so they come along
            let others = if port == OUTPUT { self.it().info().outputs.len() } else { 0 };
            formats[OUTPUT + 1..][..others].fill(format);
            if port == OUTPUT {
                formats[MORE_SIDES..OUTPUT].fill(format);
            }
            (before, others)
        };
        self.changed(abi::STREAM_FORMAT, scope, element);
        if before.rate != format.rate {
            self.changed(abi::SAMPLE_RATE, scope, element);
        }
        for other in 1..=others as u32 {
            self.changed(abi::STREAM_FORMAT, abi::OUTPUT, other);
        }
        for other in 0..if port == OUTPUT { self.it().info().sidechains.len() as u32 } else { 0 } {
            self.changed(abi::STREAM_FORMAT, abi::INPUT, MORE_SIDES as u32 + other);
        }
        Ok(())
    }

    fn set_source(&self, bus: u32, source: Option<Source>) -> Done {
        self.port(abi::INPUT, bus)?;
        self.sources[bus as usize].change(&self.unit.room, |_| source);
        Ok(())
    }

    /// Connects to the output of another AU. Disconnects if `from` is null
    ///
    /// # Safety
    /// `from.from` is null, or an AU that is alive
    unsafe fn connect(&self, from: abi::Connection) -> Done {
        let port = self.port(abi::INPUT, from.to_bus)?;
        if from.from.is_null() {
            return self.set_source(from.to_bus, None);
        }
        let mut format = abi::Format::usual(0.0, 0);
        let mut size = size_of::<abi::Format>() as u32;
        // SAFETY: as the caller promised. size bytes can be written to format
        let answer = unsafe { (self.mac.AudioUnitGetProperty)(from.from, abi::STREAM_FORMAT, abi::OUTPUT, from.from_bus, (&raw mut format).cast(), &mut size) };
        if answer != Answer::OK {
            return Err(answer);
        }
        self.set_format(port, format, abi::INPUT, from.to_bus)?;
        self.set_source(from.to_bus, Some(Source::Unit(from)))
    }

    // ---- State ----

    /// A dictionary in the form macOS prescribes. Our own state, the same in every format, goes into `data`
    fn save(&self) -> Ref {
        let (mac, info) = (self.mac, self.it().info());
        let code = |x: &CStr| mac.number(abi::four(x.to_bytes()));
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
    /// `table` is null or a CoreFoundation object
    unsafe fn load(&self, table: Ref) -> Done {
        let (mac, info) = (self.mac, self.it().info());
        // SAFETY: as the caller promised. It is the same all through this function
        unsafe {
            let number = |key| mac.number_of(mac.find(table, key));
            let ours = [("version", 0), ("subtype", abi::four(info.au_subtype.to_bytes())), ("manufacturer", abi::four(info.au_maker.to_bytes()))];
            if ours.iter().any(|(key, x)| number(key) != Some(*x)) || !mac.find(table, "part").is_null() {
                return Err(Answer::INVALID_VALUE);
            }
            let data = mac.data_of(mac.find(table, "data")).ok_or(Answer::INVALID_VALUE)?;
            self.turned.clear(); // so that earlier turns do not overwrite the loaded values
            if !self.it().load(&data) {
                return Err(Answer::INVALID_VALUE);
            }
            *lock(&self.preset) = (-1, mac.text_of(mac.find(table, "name")).unwrap_or("Untitled".into()));
        }
        self.changed(abi::PRESENT_PRESET, abi::GLOBAL, 0);
        Ok(())
    }
}

// ---- Functions called by the host ---------------------------------------------

fn answer(done: Done) -> Answer {
    done.err().unwrap_or(Answer::OK)
}

/// `this` is what the entry returned. Even if it panics halfway, nothing leaks to the host
macro_rules! methods {
    ($(fn $name:ident($me:ident $(, $arg:ident: $t:ty)*) $body:block)*) => { $(
        unsafe extern "C" fn $name(this: *mut c_void $(, $arg: $t)*) -> Answer {
            // SAFETY: the host passes what the entry returned, and only until close()
            let $me = unsafe { &*this.cast::<Au>() };
            shielded(|| $body).unwrap_or_default()
        }
    )* };
}

// SAFETY (inside this methods!): the pointers passed in are correct ones that the host prepared as macOS prescribes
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
        me.reset.store(true, Ordering::Relaxed); // the audio thread forgets at the start of the next block
        Answer::OK
    }

    fn get_property_info(me, id: u32, scope: u32, element: u32, size: *mut u32, writable: *mut u8) {
        // SAFETY: as written above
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
        // SAFETY: as written above
        unsafe {
            let room = if to.is_null() { usize::MAX } else { size.read() as usize };
            if room == 0 {
                return Answer::BAD_ARGUMENT;
            }
            let reply = (!to.is_null()).then_some(Reply { to: to.cast(), room });
            let fact = me.read(id, scope, element, reply);
            let (need, _) = fact.unwrap_or_default();
            if need <= room {
                size.write(need as u32); // if there is not enough room, the size stays as written
            }
            answer(fact.map(|_| ()))
        }
    }
    fn set_property(me, id: u32, scope: u32, element: u32, from: *const c_void, size: u32) {
        let done = match (from.is_null(), size) {
            (true, 0) => me.erase(id, scope, element),
            (true, _) | (_, 0) => Err(Answer::BAD_ARGUMENT),
            // SAFETY: as written above
            _ => unsafe { me.write(id, scope, element, from, size) },
        };
        // If the setting needs a rebuild, it is done here. Put off, the sound would break in the middle of a bounce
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
        // SAFETY: as written above
        answer(me.param_at(param, scope, element).map(|i| unsafe { to.write(me.it().value(i) as f32) }))
    }
    fn set_parameter(me, param: u32, scope: u32, element: u32, value: f32, time: u32) {
        answer(me.param_at(param, scope, element).and_then(|i| me.turn(i, value, time)))
    }
    fn schedule(me, events: *const abi::ParamEvent, count: u32) {
        // SAFETY: as written above
        answer(unsafe { list(events, count as usize).iter().try_for_each(|e| me.schedule(e)) })
    }

    fn render(me, flags: *mut u32, time: *const abi::Time, bus: u32, frames: u32, to: *mut abi::Buffers) {
        // SAFETY: as written above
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
    fn midi_long(_me, _bytes: *const u8, _count: u32) { Answer::OK } // not used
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
    // SAFETY: it is what make() returned. The host does not use it any more
    let au = unsafe { Arc::from_raw(this.cast::<Au>().cast_const()) };
    let _ = shielded(move || {
        #[cfg(target_os = "macos")]
        au.close_windows();
        au.instance.store(null_mut(), Ordering::Relaxed);
        au.stop();
    });
    Answer::OK
}

/// The function asked for by number. null for one that does not exist
unsafe extern "C" fn lookup_notes(selector: i16) -> *const c_void {
    match selector {
        abi::MIDI => midi as abi::Midi as *const c_void,
        abi::MIDI_LONG => midi_long as abi::MidiLong as *const c_void,
        // SAFETY: it only looks at the number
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

/// Makes one. The host then calls open(). null if it cannot be made
pub(crate) fn make(product: Product, mac: Option<&'static Mac>) -> *mut c_void {
    catch_panics();
    match mac.map(|mac| shielded(|| Au::make(product, mac))) {
        Some(Ok(au)) => au.cast_mut().cast(),
        _ => {
            complain(&format!("{}: could not be created", product.info.name.to_string_lossy()));
            null_mut()
        }
    }
}

/// The one that macOS asks for: it passes what is in the list of Info.plist
///
/// # Safety
/// `wanted` is null, or points to a correct one
#[cfg(any(test, target_os = "macos"))]
pub(crate) unsafe fn wanted(all: &'static [Member], wanted: *const abi::Component) -> Option<Product> {
    // SAFETY: as the caller promised
    let wanted = unsafe { wanted.as_ref() }.map(|one| (one.kind, one.subtype, one.maker));
    let code = |text: &CStr| abi::four(text.to_bytes());
    let is_it = |info: &PluginInfo| Some((code(info.au_type), code(info.au_subtype), code(info.au_maker))) == wanted;
    match all {
        [one] => Some(one.product), // there is nothing to choose
        _ => all.iter().map(|one| one.product).find(|one| is_it(one.info)),
    }
}
/// What the function named `volund_au_factory` returns
///
/// # Safety
/// The same as wanted()
#[cfg(target_os = "macos")]
pub(crate) unsafe fn factory(all: &'static [Member], which: *const abi::Component) -> *mut c_void {
    // SAFETY: as the caller promised
    unsafe { wanted(all, which) }.map_or(null_mut(), |product| make(product, Mac::here()))
}

/// For tests, runs one at a time: causing a fault and ringing the bell, and handling it.
/// What `check` gets is the places in the order of the numbers in the steps (src/tests/order.rs), and those two
#[cfg(test)]
pub(crate) fn rehearse(product: Product, mac: &'static Mac, check: impl FnOnce(&[usize], &dyn Fn(), &dyn Fn())) {
    // SAFETY: takes back here the count that make() made it hold
    let au = unsafe { Arc::from_raw(Au::make(product, mac)) };
    let spots = [au.it().spots()[0][1], au.rung.place()];
    let ask = || {
        au.it().fail(&mut au.unit.room.enter().unwrap().stage);
        au.ring_if_asked();
    };
    check(&spots, &ask, &|| au.serve());
}
