//! A product whose sound is written in another language (docs/spec.md 6.9). The shapes here are those of `build/core.h`,
//! which the tool makes from tool/core.h. Change them only together: src/tests/foreign.rs compares the two

use crate::effect::{Block, Context, Cut, Effect, GRID, MAX_CHANNELS, Note, Pedal, Setup, Touch, Transport, no_sender};
use crate::glue::Knobs;
use crate::memory::NoMemory;
use crate::params::{Choice, Knob, Level, Range, Readout, Saved, Steps};
use crate::runtime::ports::{self, MAX_OUTPUTS, MAX_SIDES};
use std::ffi::c_void;
use std::marker::PhantomData;
use std::ptr::{null, null_mut};

/// `volund_knob`
#[doc(hidden)]
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct WiredKnob {
    pub(crate) at: *const f32,   // GRID of them
    pub(crate) gain: *const f32, // null unless the unit is dB
    pub(crate) now: f32,
    pub(crate) target: f32,
    pub(crate) step: u32,
    pub(crate) slot: u32,
    pub(crate) changed: bool,
}

/// `volund_saved`
#[doc(hidden)]
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct WiredSaved {
    pub(crate) now: *const f32, // `count` of them
    pub(crate) count: u32,
    pub(crate) slot: u32,
    pub(crate) changed: bool,
}

/// `volund_setup`
#[repr(C)]
pub(crate) struct WiredSetup {
    pub rate: f64,
    pub channels: u32,
    pub offline: bool,
    pub live: bool,
}

/// `volund_transport`
#[repr(C)]
#[derive(Debug, PartialEq)]
pub(crate) struct WiredTransport {
    pub tempo: f64,
    pub beat: f64,
    pub bar: f64,
    pub numerator: u32,
    pub denominator: u32,
    pub playing: bool,
}

/// `volund_note`
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct WiredNote {
    pub hz: f32,
    pub force: f32,
    pub bend: f32,
    pub press: f32,
    pub slide: f32,
    pub key: u8,
    pub channel: u8,
    pub on: bool,
}

/// `volund_touch`
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct WiredTouch {
    pub bend: f32,
    pub press: f32,
    pub slide: f32,
    pub key: u8,
    pub channel: u8,
}

/// `volund_pedal`
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct WiredPedal {
    pub depth: f32,
    pub kind: u8, // the order of PedalKind
    pub channel: u8,
}

/// `volund_cut`. −1 is all of them
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct WiredCut {
    pub channel: i16,
    pub key: i16,
}

/// `volund_context`. `inside` is for the functions in `door`
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct WiredContext {
    pub door: *const Door,
    pub inside: *const c_void,
    pub rate: f32,
}

/// `volund_door`: what a core can ask for
#[repr(C)]
pub(crate) struct Door {
    pub transport: unsafe extern "C" fn(*const WiredContext, *mut WiredTransport),
    pub grid: unsafe extern "C" fn(*const WiredContext) -> i64,
    pub bend: unsafe extern "C" fn(*const WiredContext, u32) -> f32,
    pub wheel: unsafe extern "C" fn(*const WiredContext, u32) -> f32,
    pub show: unsafe extern "C" fn(*const WiredContext, u32, f32),
    pub pressed: unsafe extern "C" fn(*const WiredContext, u32) -> bool,
    pub progress: unsafe extern "C" fn(*const WiredContext, u32, f32),
    pub write: unsafe extern "C" fn(*const WiredContext, u32, f64),
    pub keep: unsafe extern "C" fn(*const WiredContext, *const WiredSaved, *const f32),
    pub send: unsafe extern "C" fn(*const WiredContext, u32, *const WiredNote),
}

/// `volund_block`
#[repr(C)]
pub(crate) struct WiredBlock {
    pub cx: *const WiredContext,
    pub input: [*const f32; MAX_CHANNELS],
    pub side: [*const f32; MAX_CHANNELS],
    pub output: [*mut f32; MAX_CHANNELS],
    pub frames: u32,
    pub channels: u32,
    pub offset: u32,
    pub outputs: *const ports::Place, // those after the main one, MAX_OUTPUTS of them
    pub sidechains: *const [*const f32; MAX_CHANNELS], // those after the first one, MAX_SIDES of them
}

/// `core_params`: as many `volund_knob` as there are knobs, one after the other, and then as many `volund_saved` as there are `[[saved]]`
type Knobs_ = *const WiredKnob;
/// `core`: only the other language knows what is inside
type It = *mut c_void;

/// `volund_core`: the functions of the other language
#[doc(hidden)]
#[repr(C)]
#[allow(clippy::type_complexity)] // written out, so that it can be compared with the header line by line
pub struct Table {
    pub(crate) header: u64, // always the first, so that it can be read whatever the rest looks like
    pub(crate) create: Option<unsafe extern "C" fn() -> It>,
    pub(crate) destroy: Option<unsafe extern "C" fn(It)>,
    pub(crate) prepare: Option<unsafe extern "C" fn(It, Knobs_, *const WiredSetup) -> bool>,
    pub(crate) reset: Option<unsafe extern "C" fn(It)>,
    pub(crate) control: Option<unsafe extern "C" fn(It, Knobs_, *const WiredContext)>,
    pub(crate) note: Option<unsafe extern "C" fn(It, Knobs_, *const WiredContext, *const WiredNote)>,
    pub(crate) touch: Option<unsafe extern "C" fn(It, Knobs_, *const WiredContext, *const WiredTouch)>,
    pub(crate) pedal: Option<unsafe extern "C" fn(It, Knobs_, *const WiredContext, *const WiredPedal)>,
    pub(crate) cut: Option<unsafe extern "C" fn(It, Knobs_, *const WiredContext, *const WiredCut)>,
    pub(crate) process: Option<unsafe extern "C" fn(It, Knobs_, *const WiredBlock)>,
    pub(crate) latency: Option<unsafe extern "C" fn(*const c_void, Knobs_) -> u32>,
    pub(crate) tail: Option<unsafe extern "C" fn(*const c_void, Knobs_) -> f64>,
    pub(crate) memory: Option<unsafe extern "C" fn(*const c_void, Knobs_) -> f64>,
}

/// Goes on the `Params` made from a `volund.toml` with `core = "c"`
///
/// # Safety
/// `table()` returns a table that stays as it is, made of functions of the shapes in the header numbered `HEADER`
#[diagnostic::on_unimplemented(message = "volund.toml does not say that the sound is in another language", label = "write core = \"c\" under [build] in volund.toml and run volund forge")]
pub unsafe trait Wired: Knobs {
    /// The number of `build/core.h`
    const HEADER: u64;
    /// `volund_core_entry()`
    fn table() -> *const Table;
    /// The knobs, in the order of `core_params`
    fn wire(&self, to: &mut [WiredKnob]);
    /// What is saved, in the order of `core_params`
    fn wire_saved(&self, _to: &mut [WiredSaved]) {}
}
impl<const N: usize> Saved<N> {
    #[doc(hidden)]
    #[inline]
    pub fn wire(&self) -> WiredSaved {
        WiredSaved { now: self.now().as_ptr(), count: N as u32, slot: self.slot() as u32, changed: self.changed() }
    }
}

const NOTHING: WiredKnob = WiredKnob { at: null(), gain: null(), now: 0.0, target: 0.0, step: 0, slot: 0, changed: false };

impl WiredKnob {
    fn new(knob: &Knob, at: *const f32, gain: *const f32) -> Self {
        WiredKnob { at, gain, now: knob.now, target: knob.target, step: knob.index as u32, slot: knob.slot as u32, changed: knob.changed }
    }
}
/// The kinds of knobs, seen from the other language
#[doc(hidden)]
pub trait Wire {
    fn wire(&self) -> WiredKnob;
}
impl Wire for Range {
    #[inline]
    fn wire(&self) -> WiredKnob {
        WiredKnob::new(self.knob(), self.line().as_ptr(), null())
    }
}
impl Wire for Level {
    #[inline]
    fn wire(&self) -> WiredKnob {
        WiredKnob { gain: self.gains().as_ptr(), ..(**self).wire() }
    }
}
impl<E: Steps> Wire for Choice<E> {
    #[inline]
    fn wire(&self) -> WiredKnob {
        WiredKnob::new(self.knob(), null(), null())
    }
}

const NOT_SAVED: WiredSaved = WiredSaved { now: null(), count: 0, slot: 0, changed: false };
const MAX_SAVED: usize = 8; // docs/spec.md, chapter 23

/// What `core_params` of a product consists of
struct Shape<P>(PhantomData<P>);
impl<P: Knobs> Shape<P> {
    /// How many knobs the product has of its own
    const KNOBS: usize = {
        let (mut n, mut i) = (0, 0);
        while i < P::INFO.params.len() {
            n += P::INFO.params[i].slot.is_some() as usize;
            i += 1;
        }
        n
    };
    const SAVED: usize = P::INFO.saved.len();
    /// The size of all of it, in knobs
    const ROOM: usize = Self::KNOBS + (Self::SAVED * size_of::<WiredSaved>()).div_ceil(size_of::<WiredKnob>());
}

/// The product that calls the other language
#[doc(hidden)]
pub struct Foreign<P: Wired> {
    table: Option<&'static Table>, // None if the core was compiled with another header
    it: It,
    params: PhantomData<fn() -> P>,
}
// SAFETY: `it` belongs to this object alone. The header says that it can come to another thread, and that only one uses it at a time
unsafe impl<P: Wired> Send for Foreign<P> {}

impl<P: Wired> Foreign<P> {
    /// If the core was compiled with another header, nothing past `header` may be read
    fn find() -> Option<&'static Table> {
        let table = P::table();
        // SAFETY: the promise of Wired. `header` is the first in every version of the header
        let is_ours = !table.is_null() && unsafe { (&raw const (*table).header).read() } == P::HEADER;
        // SAFETY: the same
        is_ours.then(|| unsafe { &*table })
    }

    /// Lends the knobs for the time of one call
    #[inline]
    fn lend<T>(p: &P, call: impl FnOnce(Knobs_) -> T) -> T {
        // the room is on the stack: this also happens on the audio thread, where nothing may be allocated
        match Shape::<P>::ROOM {
            0..=16 => Self::lend_in::<16, T>(p, call),
            17..=128 => Self::lend_in::<128, T>(p, call),
            _ => Self::lend_in::<1032, T>(p, call), // the most a product can have (docs/spec.md, chapter 23), and room for what is saved
        }
    }
    #[inline]
    fn lend_in<const ROOM: usize, T>(p: &P, call: impl FnOnce(Knobs_) -> T) -> T {
        let mut room = [NOTHING; ROOM];
        let (knobs, rest) = room.split_at_mut(Shape::<P>::KNOBS);
        p.wire(knobs);
        if Shape::<P>::SAVED > 0 {
            let mut saved = [NOT_SAVED; MAX_SAVED];
            p.wire_saved(&mut saved[..Shape::<P>::SAVED]);
            assert!(size_of_val(rest) >= Shape::<P>::SAVED * size_of::<WiredSaved>());
            // SAFETY: there is room for that many, as was just checked. Both types are aligned like a pointer, and any bytes may be in the room
            unsafe { std::ptr::copy_nonoverlapping(saved.as_ptr(), rest.as_mut_ptr().cast(), Shape::<P>::SAVED) }
        }
        call(room.as_ptr())
    }

    const DOOR: Door = Door { transport, grid, bend, wheel, show, pressed, progress: progress::<P>, write, keep, send };
    #[inline]
    fn context(cx: &Context) -> WiredContext {
        WiredContext { door: const { &Self::DOOR }, inside: std::ptr::from_ref(cx).cast(), rate: cx.rate() }
    }
    /// After a call that can send notes
    #[inline]
    fn check(cx: &Context) {
        if cx.misused.get() {
            no_sender()
        }
    }
}

impl<P: Wired> Default for Foreign<P> {
    fn default() -> Self {
        let table = Self::find();
        // SAFETY: a function of the shape in the header (the promise of Wired)
        let it = table.and_then(|t| t.create).map_or(null_mut(), |create| unsafe { create() });
        Foreign { table, it, params: PhantomData }
    }
}
impl<P: Wired> Drop for Foreign<P> {
    fn drop(&mut self) {
        if !self.it.is_null()
            && let Some(destroy) = self.table.and_then(|t| t.destroy)
        {
            // SAFETY: a function of the shape in the header, and `it` is what create() returned. Only once
            unsafe { destroy(self.it) }
        }
    }
}

impl<P: Wired> Effect for Foreign<P> {
    type Params = P;

    fn prepare(&mut self, p: &P, s: &Setup) {
        let Some(table) = self.table else {
            panic!("the core was compiled with another build/core.h: compile it again after volund forge");
        };
        for (is_there, name) in [(table.create.is_some(), "create"), (table.destroy.is_some(), "destroy"), (table.process.is_some(), "process")] {
            assert!(is_there, "the table of volund_core_entry() has no {name}");
        }
        let setup = WiredSetup { rate: s.rate, channels: s.channels as u32, offline: s.offline, live: s.live };
        // SAFETY: a function of the shape in the header, and `it` is what create() returned
        let done = !self.it.is_null() && table.prepare.is_none_or(|prepare| Self::lend(p, |p| unsafe { prepare(self.it, p, &setup) }));
        if !done {
            std::panic::resume_unwind(Box::new(NoMemory)); // the host is told that there is not enough memory
        }
    }
    fn reset(&mut self) {
        if let Some(reset) = self.table.and_then(|t| t.reset) {
            // SAFETY: as in prepare(). The same goes for every call below
            unsafe { reset(self.it) }
        }
    }
    #[inline]
    fn control(&mut self, p: &P, cx: &Context) {
        if let Some(control) = self.table.and_then(|t| t.control) {
            // SAFETY: the same
            Self::lend(p, |p| unsafe { control(self.it, p, &Self::context(cx)) });
            Self::check(cx);
        }
    }
    fn note(&mut self, p: &P, cx: &Context, note: &Note) {
        if let Some(play) = self.table.and_then(|t| t.note) {
            let note = WiredNote { hz: note.hz(), force: note.force, bend: note.bend, press: note.press, slide: note.slide, key: note.key, channel: note.channel, on: note.on };
            // SAFETY: the same
            Self::lend(p, |p| unsafe { play(self.it, p, &Self::context(cx), &note) });
            Self::check(cx);
        }
    }
    fn touch(&mut self, p: &P, cx: &Context, touch: &Touch) {
        if let Some(follow) = self.table.and_then(|t| t.touch) {
            let touch = WiredTouch { bend: touch.bend, press: touch.press, slide: touch.slide, key: touch.key, channel: touch.channel };
            // SAFETY: the same
            Self::lend(p, |p| unsafe { follow(self.it, p, &Self::context(cx), &touch) });
            Self::check(cx);
        }
    }
    fn pedal(&mut self, p: &P, cx: &Context, pedal: &Pedal) {
        if let Some(step) = self.table.and_then(|t| t.pedal) {
            let pedal = WiredPedal { depth: pedal.depth, kind: pedal.kind as u8, channel: pedal.channel };
            // SAFETY: the same
            Self::lend(p, |p| unsafe { step(self.it, p, &Self::context(cx), &pedal) });
            Self::check(cx);
        }
    }
    fn cut(&mut self, p: &P, cx: &Context, cut: &Cut) {
        if let Some(stop) = self.table.and_then(|t| t.cut) {
            let cut = WiredCut { channel: cut.channel.map_or(-1, Into::into), key: cut.key.map_or(-1, Into::into) };
            // SAFETY: the same
            Self::lend(p, |p| unsafe { stop(self.it, p, &Self::context(cx), &cut) });
            Self::check(cx);
        }
    }
    #[inline]
    fn process(&mut self, p: &P, b: &mut Block) {
        let Some(process) = self.table.and_then(|t| t.process) else { return };
        let (frames, channels) = (b.frames(), b.channels());
        let cx = Self::context(b.cx);
        // also while the sound is made ready and no host plays yet, so that nobody has to ask whether the lists are there
        let (nowhere, silent) = (const { &[[null_mut(); MAX_CHANNELS]; MAX_OUTPUTS] }, const { &[[null(); MAX_CHANNELS]; MAX_SIDES] });
        let mut block = WiredBlock {
            cx: &cx, input: [null(); MAX_CHANNELS], side: [null(); MAX_CHANNELS], output: [null_mut(); MAX_CHANNELS],
            frames: frames as u32, channels: channels as u32, offset: b.offset() as u32, outputs: nowhere.as_ptr(), sidechains: silent.as_ptr(),
        };
        for c in 0..channels {
            block.input[c] = b.input(c).as_ptr();
            block.side[c] = b.side(c).map_or(null(), <[f32]>::as_ptr);
            block.output[c] = b.output(c).as_mut_ptr();
        }
        let (mut outs, mut keys);
        if let Some(ports) = b.ports {
            (outs, keys) = ([[null_mut(); MAX_CHANNELS]; MAX_OUTPUTS], [[null(); MAX_CHANNELS]; MAX_SIDES]);
            for c in 0..channels {
                // SAFETY: only the place is taken here. Nothing else borrows these outputs while the other language has them
                outs.iter_mut().enumerate().for_each(|(i, to)| to[c] = unsafe { ports.out(i, c) }.map_or(null_mut(), <[f32]>::as_mut_ptr));
                keys.iter_mut().enumerate().for_each(|(i, to)| to[c] = ports.side(i, c).map_or(null(), <[f32]>::as_ptr));
            }
            (block.outputs, block.sidechains) = (outs.as_ptr(), keys.as_ptr());
        }
        // SAFETY: the same. Every pointer in block is good for `frames` samples until this returns, and input and output are never the same place
        Self::lend(p, |p| unsafe { process(self.it, p, &block) });
        Self::check(b.cx);
    }
    fn latency(&self, p: &P) -> usize {
        // SAFETY: the same
        self.table.and_then(|t| t.latency).map_or(0, |latency| Self::lend(p, |p| unsafe { latency(self.it, p) }) as usize)
    }
    fn tail(&self, p: &P) -> f64 {
        // SAFETY: the same
        self.table.and_then(|t| t.tail).map_or(0.1, |tail| Self::lend(p, |p| unsafe { tail(self.it, p) }))
    }
    fn memory(&self, p: &P) -> f64 {
        // SAFETY: the same
        self.table.and_then(|t| t.memory).map_or_else(|| self.tail(p) * 1.5, |memory| Self::lend(p, |p| unsafe { memory(self.it, p) }))
    }
}

// ---- What a core can ask for. Called from the other language, so none of these may panic ----

/// # Safety
/// `cx` is what the core was given for this call
pub(crate) unsafe fn inside<'a>(cx: *const WiredContext) -> &'a Context {
    // SAFETY: made by Foreign::context() from a Context that is lent until the call returns
    unsafe { &*(*cx).inside.cast::<Context>() }
}
unsafe extern "C" fn transport(cx: *const WiredContext, to: *mut WiredTransport) {
    // SAFETY: the header passes its own variable as `to`
    let (cx, to) = unsafe { (inside(cx), &mut *to) };
    let &Transport { playing, tempo, beat, bar, numerator, denominator } = cx.transport();
    *to = WiredTransport { tempo, beat, bar, numerator, denominator, playing };
}
unsafe extern "C" fn grid(cx: *const WiredContext) -> i64 {
    // SAFETY: the same promise. So for all below
    unsafe { inside(cx) }.grid()
}
unsafe extern "C" fn bend(cx: *const WiredContext, i: u32) -> f32 {
    // SAFETY: the same
    unsafe { inside(cx) }.wheels.bend.at(i as usize)
}
unsafe extern "C" fn wheel(cx: *const WiredContext, i: u32) -> f32 {
    // SAFETY: the same
    unsafe { inside(cx) }.wheels.wheel.at(i as usize)
}
/// The number in the header (tool/header.rs) says which value it is, plus 256 if the largest one stays within a cell
unsafe extern "C" fn show(cx: *const WiredContext, which: u32, x: f32) {
    // SAFETY: the same
    let cx = unsafe { inside(cx) };
    let slot = (which & 255) as usize;
    if slot < cx.shown.len() {
        cx.show(&Readout::new(slot, which & 256 != 0), x);
    }
}
unsafe extern "C" fn pressed(cx: *const WiredContext, button: u32) -> bool {
    // SAFETY: the same
    let cx = unsafe { inside(cx) };
    button < 32 && cx.pressed(&crate::params::Button::new(button as usize, 0))
}
unsafe extern "C" fn progress<P: Wired>(cx: *const WiredContext, button: u32, x: f32) {
    if let Some(action) = P::INFO.actions.get(button as usize) {
        // SAFETY: the same
        unsafe { show(cx, action.slot as u32 | 256, x) }
    }
}
unsafe extern "C" fn write(cx: *const WiredContext, slot: u32, x: f64) {
    // SAFETY: the same
    let cx = unsafe { inside(cx) };
    if (slot as usize) < cx.requests.len() {
        cx.request(slot as usize, x);
    }
}

unsafe extern "C" fn send(cx: *const WiredContext, i: u32, note: *const WiredNote) {
    // SAFETY: the same, and the header says that `note` is a note
    let (cx, WiredNote { force, key, channel, on, .. }) = unsafe { (inside(cx), *note) };
    if cx.sender.is_none() {
        return cx.misused.set(true);
    }
    cx.send_at(i as usize, &Note { channel, force, ..if on { Note::on(key, force) } else { Note::off(key) } });
}
unsafe extern "C" fn keep(cx: *const WiredContext, saved: *const WiredSaved, x: *const f32) {
    // SAFETY: the same, and the header says that `saved` is a member of `core_params` and that `x` has `count` numbers
    let (cx, now, x) = unsafe {
        let WiredSaved { now, count, .. } = *saved;
        (inside(cx), std::slice::from_raw_parts(now, count as usize), std::slice::from_raw_parts(x, count as usize))
    };
    // SAFETY: the same
    cx.keep_all(unsafe { (*saved).slot } as usize, now, x);
}

// what the header says too
const _: () = assert!(size_of::<WiredSaved>() == 24 && align_of::<WiredSaved>() == align_of::<WiredKnob>());
const _: () = assert!(GRID == 32 && MAX_CHANNELS == 2);
const _: () = assert!(size_of::<WiredKnob>() == 40 && size_of::<WiredSetup>() == 16 && size_of::<WiredTransport>() == 40);
const _: () = assert!(size_of::<WiredNote>() == 24 && size_of::<WiredTouch>() == 16 && size_of::<WiredContext>() == 24 && size_of::<WiredBlock>() == 88);
