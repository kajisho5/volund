//! The VST3 interface. A small stand-in host calls the functions of the objects directly

use super::host::Trips;
use super::notes::fingers;
use super::*;
use crate::runtime::keys::Message;
use crate::effect::GRID;
use crate::formats::{HISTORY, REPLAY_SWITCH};
use crate::formats::vst3::{abi, factory_of};
use crate::runtime::inspect::INSPECTOR;
use abi::{Answer, Object};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, AtomicU32};

/// Calls a function of an object
macro_rules! call {
    ($object:expr => $($name:ident).+($($arg:expr),*)) => {{
        let object = $object;
        // SAFETY: the object lives until its owner is gone. What is passed also lives until the call is over
        unsafe { ((*(*object).table).$($name).+)(object.cast(), $($arg),*) }
    }};
}
/// Has the answer written. None if it was refused
fn ask<T>(get: impl FnOnce(*mut T) -> Answer) -> Option<T> {
    let mut to = MaybeUninit::uninit();
    // SAFETY: if the answer was OK, it has been written
    (get(to.as_mut_ptr()) == Answer::OK).then(|| unsafe { to.assume_init() })
}

// ---- The objects of the host ---------------------------------------------------

/// References are only counted. It goes away together with its owner
#[repr(C)]
struct Piece<T: 'static, D> {
    table: &'static T,
    refs: AtomicU32,
    data: D,
}
impl<T, D> Piece<T, D> {
    const UNKNOWN: abi::Unknown = abi::Unknown { query: Self::query, add_ref: Self::add_ref, release: Self::release };
    fn of(table: &'static T, data: D) -> Box<Self> {
        Box::new(Piece { table, refs: AtomicU32::new(1), data })
    }
    fn object(&self) -> *mut Object<T> {
        std::ptr::from_ref(self).cast_mut().cast()
    }
    /// # Safety
    /// `this` is what `object()` returned
    unsafe fn at<'a>(this: *mut c_void) -> &'a Self {
        // SAFETY: as the caller promises
        unsafe { &*this.cast() }
    }
    unsafe extern "system" fn query(_: *mut c_void, _: *const abi::Id, to: *mut *mut c_void) -> Answer {
        // SAFETY: valid, passed by the plugin
        unsafe { to.write(null_mut()) };
        Answer::NO_INTERFACE
    }
    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: the same
        unsafe { Self::at(this) }.refs.fetch_add(1, Ordering::Relaxed) + 1
    }
    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: the same
        unsafe { Self::at(this) }.refs.fetch_sub(1, Ordering::Relaxed) - 1
    }
}
// SAFETY: the table is always there
unsafe impl<T, D: Send> Send for Piece<T, D> {}

/// The row of points of one knob. (time, value)
type Points = Vec<(i32, f64)>;
struct Line {
    param: u32,
    points: RefCell<Points>,
    readable: bool, // if false, it says there are points but refuses when asked for them
}
type Queue = Piece<abi::Queue, Line>;
fn queue(param: u32, points: Points, readable: bool) -> Option<Box<Queue>> {
    // SAFETY (everything from here down): this was made by queue() and the like. The rest is valid and passed by the plugin
    unsafe extern "system" fn param_of(this: *mut c_void) -> u32 {
        // SAFETY: as written above
        unsafe { Queue::at(this) }.data.param
    }
    unsafe extern "system" fn count(this: *mut c_void) -> i32 {
        // SAFETY: as written above
        unsafe { Queue::at(this) }.data.points.borrow().len() as i32
    }
    unsafe extern "system" fn get(this: *mut c_void, i: i32, time: *mut i32, value: *mut f64) -> Answer {
        // SAFETY: as written above
        let line = &unsafe { Queue::at(this) }.data;
        let Some(&(at, v)) = line.points.borrow().get(i as usize).filter(|_| line.readable) else { return Answer::INVALID };
        // SAFETY: as written above
        unsafe { (time.write(at), value.write(v)) };
        Answer::OK
    }
    unsafe extern "system" fn add(this: *mut c_void, time: i32, value: f64, _: *mut i32) -> Answer {
        // SAFETY: as written above
        unsafe { Queue::at(this) }.data.points.borrow_mut().push((time, value));
        Answer::OK
    }
    static TABLE: abi::Queue = abi::Queue { unknown: Queue::UNKNOWN, param: param_of, count, get, add };
    Some(Queue::of(&TABLE, Line { param, points: points.into(), readable }))
}

/// All changes of the knobs in one block. For None, null is returned when asked
type Changes = Piece<abi::Changes, RefCell<Vec<Option<Box<Queue>>>>>;
fn all_changes(queues: Vec<Option<Box<Queue>>>) -> Box<Changes> {
    fn object(queue: &Option<Box<Queue>>) -> *mut Object<abi::Queue> {
        queue.as_ref().map_or(null_mut(), |queue| queue.object())
    }
    unsafe extern "system" fn count(this: *mut c_void) -> i32 {
        // SAFETY: as written in queue()
        unsafe { Changes::at(this) }.data.borrow().len() as i32
    }
    unsafe extern "system" fn get(this: *mut c_void, i: i32) -> *mut Object<abi::Queue> {
        // SAFETY: as written in queue()
        object(&unsafe { Changes::at(this) }.data.borrow()[i as usize])
    }
    unsafe extern "system" fn add(this: *mut c_void, param: *const u32, _: *mut i32) -> *mut Object<abi::Queue> {
        // SAFETY: as written in queue()
        let (mut list, param) = unsafe { (Changes::at(this).data.borrow_mut(), *param) };
        if let Some(old) = list.iter().find(|x| x.as_ref().is_some_and(|x| x.data.param == param)) {
            return object(old);
        }
        list.push(queue(param, Vec::new(), true));
        object(&list[list.len() - 1])
    }
    static TABLE: abi::Changes = abi::Changes { unknown: Changes::UNKNOWN, count, get, add };
    Changes::of(&TABLE, queues.into())
}
fn changes(list: impl IntoIterator<Item = (u32, Points)>) -> Box<Changes> {
    all_changes(list.into_iter().map(|(param, points)| queue(param, points, true)).collect())
}

/// Reading and writing of saved data
struct Bytes {
    data: RefCell<Vec<u8>>,
    step: usize, // the most that is handed over at a time
    at: Cell<usize>,
}
type Stream = Piece<abi::Stream, Bytes>;
fn stream(data: &[u8], step: usize) -> Box<Stream> {
    unsafe extern "system" fn read(this: *mut c_void, to: *mut c_void, n: i32, got: *mut i32) -> Answer {
        // SAFETY: as written in queue(). n bytes can be written to `to`
        unsafe {
            let Bytes { data, step, at } = &Stream::at(this).data;
            let (data, from) = (data.borrow(), at.get());
            let n = (n as usize).min(*step).min(data.len() - from);
            to.cast::<u8>().copy_from_nonoverlapping(data[from..].as_ptr(), n);
            at.set(from + n);
            got.write(n as i32);
        }
        Answer::OK
    }
    unsafe extern "system" fn write(this: *mut c_void, from: *mut c_void, n: i32, put: *mut i32) -> Answer {
        // SAFETY: as written in queue(). n bytes can be read from `from`
        unsafe {
            let Bytes { data, step, .. } = &Stream::at(this).data;
            let n = (n as usize).min(*step);
            data.borrow_mut().extend_from_slice(std::slice::from_raw_parts(from.cast(), n));
            put.write(n as i32);
        }
        Answer::OK
    }
    unsafe extern "system" fn seek(_: *mut c_void, _: i64, _: i32, _: *mut i64) -> Answer {
        Answer::NOT_IMPLEMENTED
    }
    unsafe extern "system" fn tell(_: *mut c_void, _: *mut i64) -> Answer {
        Answer::NOT_IMPLEMENTED
    }
    static TABLE: abi::Stream = abi::Stream { unknown: Stream::UNKNOWN, read, write, seek, tell };
    Stream::of(&TABLE, Bytes { data: data.to_vec().into(), step, at: Cell::new(0) })
}

/// The second part of the handler. How many times it was told that the project has changed
type Second = Piece<abi::Handler2, AtomicU32>;
impl Default for Box<Second> {
    fn default() -> Self {
        unsafe extern "system" fn set_dirty(this: *mut c_void, dirty: u8) -> Answer {
            // SAFETY: as written in queue()
            unsafe { Second::at(this) }.data.fetch_add(u32::from(dirty), Ordering::Relaxed);
            Answer::OK
        }
        unsafe extern "system" fn open(_: *mut c_void, _: *const c_char) -> Answer {
            Answer::NO
        }
        unsafe extern "system" fn group(_: *mut c_void) -> Answer {
            Answer::NO
        }
        static TABLE: abi::Handler2 = abi::Handler2 { unknown: Second::UNKNOWN, set_dirty, open_editor: open, start_group: group, finish_group: group };
        Second::of(&TABLE, AtomicU32::new(0))
    }
}

/// What the plugin asked for on the main thread
#[derive(Default)]
struct Asked {
    second: Box<Second>,
    flags: Mutex<Vec<i32>>,           // how a restart was asked for
    edits: Mutex<Vec<(u32, f64)>>,    // notices about knobs. The value is −1 when a movement starts and −2 when it ends
    processing: AtomicBool,
    tangled: AtomicBool,              // asked in the middle of process()
    obeys: Cell<Option<(Face, i32)>>, // if there, the sound is stopped and started again when asked in this way
}
type Handler = Piece<abi::Handler, Asked>;
fn handler() -> Box<Handler> {
    unsafe extern "system" fn begin(this: *mut c_void, param: u32) -> Answer {
        // SAFETY: as written in queue()
        unsafe { perform(this, param, -1.0) }
    }
    unsafe extern "system" fn perform(this: *mut c_void, param: u32, value: f64) -> Answer {
        // SAFETY: as written in queue()
        unsafe { Handler::at(this) }.data.edits.lock().unwrap().push((param, value));
        Answer::OK
    }
    unsafe extern "system" fn end(this: *mut c_void, param: u32) -> Answer {
        // SAFETY: as written in queue()
        unsafe { perform(this, param, -2.0) }
    }
    unsafe extern "system" fn restart(this: *mut c_void, flags: i32) -> Answer {
        // SAFETY: as written in queue()
        let asked = &unsafe { Handler::at(this) }.data;
        asked.flags.lock().unwrap().push(flags);
        asked.tangled.fetch_or(asked.processing.load(Ordering::Relaxed), Ordering::Relaxed);
        if let Some((face, to)) = asked.obeys.get()
            && flags & to != 0
        {
            call!(face.component => set_active(0));
            call!(face.component => set_active(1));
        }
        Answer::OK
    }
    unsafe extern "system" fn query(this: *mut c_void, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
        // SAFETY: as written in queue(). id and to are valid, passed by the plugin
        unsafe {
            if *id != abi::HANDLER_2 {
                return (Handler::UNKNOWN.query)(this, id, to);
            }
            let second = &Handler::at(this).data.second;
            second.refs.fetch_add(1, Ordering::Relaxed);
            to.write(second.object().cast());
        }
        Answer::OK
    }
    static TABLE: abi::Handler = abi::Handler { unknown: abi::Unknown { query, ..Handler::UNKNOWN }, begin_edit: begin, perform_edit: perform, end_edit: end, restart };
    Handler::of(&TABLE, Asked::default())
}
impl Asked {
    /// How many times it was told that the latency changed
    fn restarts(&self) -> usize {
        self.flags.lock().unwrap().iter().filter(|flags| **flags == abi::LATENCY_CHANGED).count()
    }
    fn take_flags(&self) -> Vec<i32> {
        std::mem::take(&mut *self.flags.lock().unwrap())
    }
}

// ---- The host ------------------------------------------------------------------

/// From the host value to the 0 to 1 of VST3
fn normal(param: u32, x: f64) -> f64 {
    let steps = INFO.params[param as usize - 1].steps.len();
    if steps > 0 { x / (steps - 1) as f64 } else { x }
}
fn query<T, U>(from: *mut Object<T>, id: &abi::Id) -> Option<*mut Object<U>> {
    // SAFETY: every object has the 3 of Unknown at the start of its table
    let table = unsafe { &*(*from).table.cast::<abi::Unknown>() };
    // SAFETY: from is alive
    ask(|to| unsafe { (table.query)(from.cast(), id, to) }).map(<*mut c_void>::cast)
}
/// The name, the maker and the number of every product in the entry, as each of the 3 kinds of description tells it
pub(super) fn classes(factory: *mut Object<abi::Factory>) -> Vec<(String, String, abi::Id)> {
    let count = call!(factory => count());
    assert!([-1, count].iter().all(|i| ask::<abi::ClassInfo>(|to| call!(factory => class_info(*i, to))).is_none()));
    let one = |i| {
        let info = ask::<abi::ClassInfo2>(|to| call!(factory => class_info_2(i, to))).unwrap();
        let (first, wide) = (ask::<abi::ClassInfo>(|to| call!(factory => class_info(i, to))).unwrap(), ask::<abi::ClassInfoW>(|to| call!(factory => class_info_unicode(i, to))).unwrap());
        assert_eq!([first.id, wide.id], [info.id; 2]);
        let text = |from: &[c_char]| from.iter().take_while(|c| **c != 0).map(|c| char::from(c.to_ne_bytes()[0])).collect();
        (text(&info.name), text(&info.vendor), info.id)
    };
    (0..count).map(one).collect()
}
/// Does the entry make the product with this number?
pub(super) fn makes(factory: *mut Object<abi::Factory>, class: &abi::Id) -> bool {
    let made: Option<*mut c_void> = ask(|to| call!(factory => create(class, &abi::COMPONENT, to)));
    made.is_some_and(|it| call!(it.cast::<Object<abi::Component>>() => base.unknown.release()) == 0)
}
/// From the entry, makes an object of the shape named by the number
fn create(product: Product, id: &abi::Id) -> Option<*mut Object<abi::Component>> {
    let factory = factory_of(Member::only(product));
    assert_eq!(call!(factory => count()), 1);
    let class = ask::<abi::ClassInfo>(|to| call!(factory => class_info(0, to))).unwrap().id;
    ask(|to| call!(factory => create(&class, id, to))).map(<*mut c_void>::cast)
}

/// The part used from the main thread. It can be used while sound is being processed too. Not used after Host is gone
#[derive(Clone, Copy)]
pub(super) struct Face {
    component: *mut Object<abi::Component>,
    processor: *mut Object<abi::Processor>,
    controller: *mut Object<abi::Controller>,
}
// SAFETY: apart from processing sound, it may be called from any thread
unsafe impl Send for Face {}
impl Face {
    pub(super) fn value(&self, param: u32) -> f64 {
        call!(self.controller => value(param))
    }
    pub(super) fn set(&self, param: u32, value: f64) -> bool {
        call!(self.controller => set_value(param, value)) == Answer::OK
    }
    fn text(&self, param: u32, value: f64) -> Option<String> {
        let text = ask::<[u16; 128]>(|to| call!(self.controller => to_text(param, value, to)))?;
        Some(String::from_utf16(text.split(|x| *x == 0).next().unwrap()).unwrap())
    }
    fn parse(&self, param: u32, text: &str) -> Option<f64> {
        let text: Vec<_> = text.encode_utf16().chain([0]).collect();
        ask(|to| call!(self.controller => from_text(param, text.as_ptr(), to)))
    }
    fn latency(&self) -> u32 {
        call!(self.processor => latency())
    }
    pub(super) fn save(&self) -> Vec<u8> {
        self.save_by(usize::MAX)
    }
    fn save_by(&self, step: usize) -> Vec<u8> {
        let to = stream(b"", step);
        assert_eq!(call!(self.component => get_state(to.object())), Answer::OK);
        to.data.data.take()
    }
    pub(super) fn load(&self, data: &[u8]) -> bool {
        self.load_by(data, usize::MAX).0
    }
    /// Whether it could be read, and how much was read
    fn load_by(&self, data: &[u8], step: usize) -> (bool, usize) {
        let from = stream(data, step);
        (call!(self.component => set_state(from.object())) == Answer::OK, from.data.at.get())
    }
}

pub(super) struct Host {
    face: Face,
    handler: Box<Handler>,
    told: Option<Box<Changes>>, // receives the values the product decides
    context: Option<abi::Position>,
    side: Option<Audio>,
    side_channels: i32,
    now: BTreeMap<u32, f64>,
    failures: usize,
}
impl std::ops::Deref for Host {
    type Target = Face;
    fn deref(&self) -> &Face {
        &self.face
    }
}
/// Lent to the test that counts instructions (cost.rs). Only plays through the interface of the format
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn player(product: Product) -> impl FnMut(&Audio, &[Event], isize) {
    let mut host = Host::new(product, &[]);
    move |input, events, cut| drop(host.play(input, events, cut))
}
fn host<E: Effect>(settings: &[(u32, f64)]) -> Host {
    Host::new(Product::of::<E>(), settings)
}
/// With a side-chain
fn side_host<E: Effect>() -> Host {
    Host::new(product_of::<E>(&SIDE_INFO), &[])
}
fn bus(channels: i32, buffers: *mut *mut f32) -> abi::BusBuffers {
    abi::BusBuffers { channels, silence: 0, buffers }
}
/// One with no places for sound and no changes of knobs
fn blank(frames: i32) -> abi::ProcessData {
    abi::ProcessData {
        mode: 0, sample_size: abi::SAMPLE_32, frames, input_count: 0, output_count: 0, inputs: null_mut(), outputs: null_mut(), in_changes: null_mut(),
        out_changes: null_mut(), in_events: null_mut(), out_events: null_mut(), context: null_mut(),
    }
}
impl Host {
    pub(super) fn new(product: Product, settings: &[(u32, f64)]) -> Host {
        let component = create(product, &abi::COMPONENT).unwrap();
        let face = Face { component, processor: query(component, &abi::PROCESSOR).unwrap(), controller: query(component, &abi::CONTROLLER).unwrap() };
        assert_eq!(call!(component => base.initialize(null_mut())), Answer::OK);
        for main in [abi::INPUT, abi::OUTPUT] {
            let there = call!(component => bus_count(abi::AUDIO, main)) > 0;
            assert_eq!(call!(component => activate_bus(abi::AUDIO, main, 0, 1)), if there { Answer::OK } else { Answer::INVALID });
        }
        let mut host = Host { face, handler: handler(), told: None, context: None, side: None, side_channels: 2, now: BTreeMap::new(), failures: 0 };
        call!(face.controller => set_handler(host.handler.object()));
        for &(param, x) in settings {
            assert!(face.set(param, normal(param, x)));
        }
        host.now = INFO.params.iter().map(|p| (p.n, face.value(p.n))).collect();
        host.start(48000.0);
        host
    }
    fn start(&self, rate: f64) {
        let mut setup = abi::ProcessSetup { mode: 0, sample_size: abi::SAMPLE_32, max_frames: 4096, rate };
        assert_eq!(call!(self.processor => setup_processing(&mut setup)), Answer::OK);
        assert_eq!(call!(self.component => set_active(1)), Answer::OK);
        self.pause(false);
    }
    fn stop(&self) {
        self.pause(true);
        call!(self.component => set_active(0));
    }
    fn pause(&self, on: bool) {
        assert_eq!(call!(self.processor => set_processing((!on).into())), Answer::OK);
    }
    /// Switches the side-chain bus on or off. `side` is still passed while it is off
    fn connect(&self, on: bool) {
        self.stop();
        assert_eq!(call!(self.component => activate_bus(abi::AUDIO, abi::INPUT, 1, on.into())), Answer::OK);
        self.start(48000.0);
    }
    fn asked(&self) -> &Asked {
        &self.handler.data
    }

    /// Processes one block from `at` of `input` and `out`, and returns the silence flags
    fn block(&mut self, input: &Audio, out: &mut Audio, at: usize, frames: usize, changes: Option<&Changes>) -> u64 {
        let pointers = |x: &Audio| x.0.each_ref().map(|c| c[at..].as_ptr().cast_mut());
        let (mut from, mut key) = (pointers(input), pointers(self.side.as_ref().unwrap_or(input)));
        let mut to = out.0.each_mut().map(|c| c[at..].as_mut_ptr());
        let mut inputs = [bus(2, from.as_mut_ptr()), bus(self.side_channels, key.as_mut_ptr())];
        let (mut output, mut context) = (bus(2, to.as_mut_ptr()), self.context);
        self.process(&mut abi::ProcessData {
            input_count: if self.side.is_some() { 2 } else { 1 }, output_count: 1, inputs: inputs.as_mut_ptr(), outputs: &mut output,
            in_changes: changes.map_or(null_mut(), Piece::object), out_changes: self.told.as_ref().map_or(null_mut(), |told| told.object()),
            context: context.as_mut().map_or(null_mut(), |c| c), ..blank(frames as i32)
        });
        output.silence
    }
    fn process(&mut self, data: &mut abi::ProcessData) {
        let _guard = NoMemory::new();
        self.asked().processing.store(true, Ordering::Relaxed);
        self.failures += usize::from(call!(self.processor => process(data)) != Answer::OK);
        self.asked().processing.store(false, Ordering::Relaxed);
    }

    fn run(&mut self, input: &Audio) -> Audio {
        self.play(input, &[], 64)
    }
    /// The same as `Rig::play()`. A value jumps by 2 points at the same time (the value before and the new one)
    pub(super) fn play(&mut self, input: &Audio, events: &[Event], cut: isize) -> Audio {
        let (mut dice, mut out) = (Dice(cut.unsigned_abs() as u64), Audio::new(input.len()));
        let (mut at, mut events) = (0, events.iter().peekable());
        while at < input.len() {
            let frames = (input.len() - at).min(if cut > 0 { cut as usize } else { dice.below(200) });
            let mut queues: BTreeMap<u32, Points> = BTreeMap::new();
            while let Some(&(when, param, x)) = events.next_if(|e| e.0 < at + frames) {
                let (points, now) = (queues.entry(param).or_default(), self.now.get_mut(&param).unwrap());
                points.push(((when - at) as i32, *now));
                *now = normal(param, x);
                points.push(((when - at) as i32, *now));
            }
            self.block(input, &mut out, at, frames, Some(&changes(queues)));
            at += frames;
        }
        out
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.stop();
        call!(self.component => base.terminate());
        call!(self.processor => unknown.release());
        call!(self.controller => base.unknown.release());
        let left = call!(self.component => base.unknown.release());
        if !std::thread::panicking() {
            assert_eq!(left, 0);
            assert_eq!(self.failures, 0, "some blocks failed to process");
            assert_eq!(self.handler.refs.load(Ordering::Relaxed), 1);
        }
    }
}

// ---- Products ------------------------------------------------------------------

thread_local! {
    static ALIVE: Cell<usize> = const { Cell::new(0) };
    static TOUCHED: Cell<Option<Face>> = const { Cell::new(None) };
}

/// Counts how many are alive
#[derive(Default)]
struct Counted(Alive);
struct Alive;
impl Default for Alive {
    fn default() -> Self {
        ALIVE.set(ALIVE.get() + 1);
        Alive
    }
}
impl Drop for Alive {
    fn drop(&mut self) {
        ALIVE.set(ALIVE.get() - 1);
    }
}
impl Effect for Counted {
    type Params = Params;
    fn process(&mut self, _: &Params, _: &mut Block) {}
}

/// A knob that needs a restart is moved while the sound is starting
#[derive(Default)]
struct Slow(Late);
impl Effect for Slow {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.0.prepare(p, s);
        if let Some(face) = TOUCHED.get() {
            face.set(SIZE, 1.0);
        }
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        self.0.process(p, b);
    }
    fn latency(&self, p: &Params) -> usize {
        self.0.latency(p)
    }
}

/// Sets level to 0.75 in the 4th grid cell (samples 97 to 128)
#[derive(Default)]
struct Learner(usize);
impl Effect for Learner {
    type Params = Params;
    fn reset(&mut self) {
        self.0 = 0;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        if self.0 == 3 {
            cx.write(&p.level, 0.75);
        }
        self.0 += 1;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            y.copy_from_slice(x);
        }
    }
}

/// A line of automation. Straight between the bends, and it jumps where 2 bends have the same time. Flat before the first and after the last
struct Drawn(Points);
impl Drawn {
    /// If there are 2 at the same time, the later one
    fn at(&self, x: i32) -> f64 {
        let (mut x1, mut y1) = (-1, self.0[0].1);
        for &(x2, y2) in &self.0 {
            if x < x2 {
                return y1 + (y2 - y1) / f64::from(x2 - x1) * f64::from(x - x1);
            }
            (x1, y1) = (x2, y2);
        }
        y1
    }
    /// The points a host keeping to the rules of VST3 sends to the block of `frames` samples from `from`. All bends, and the end of the block while it moves
    fn points(&self, from: i32, frames: i32) -> Points {
        let mut out: Points = self.0.iter().filter(|(x, _)| (from..from + frames).contains(x)).map(|(x, y)| (x - from, *y)).collect();
        let (last, before) = (from + frames - 1, (from + frames - 2).max(0));
        if out.last().is_none_or(|x| x.0 < frames - 1) && self.at(before + 1) != self.at(before) {
            out.push((frames - 1, self.at(last)));
        }
        // The point at the start may be left out if the value is still what it was
        if let [(0, first), (1.., _), ..] = out[..]
            && from > 0
            && first == self.at(from - 1)
            && out[out.len() - 1].0 == frames - 1
        {
            out.remove(0);
        }
        out
    }
}

const ALL_KNOBS: [u32; 8] = [BYPASS, MIX, OUTPUT, AUTO, DELTA, GAIN, LEVEL, MODE];

// ---- Points of knobs -----------------------------------------------------------

#[test]
fn vst3_points_are_joined_by_lines_and_two_at_one_time_jump() {
    let mut dice = Dice(61);
    for song in 0..40 {
        let (mut bends, mut x) = (vec![(0, 0.0)], 0);
        while x < 20000 {
            if dice.below(4) != 0 {
                let most = [60, 3000][dice.below(2)];
                x += 1 + dice.below(most) as i32;
            }
            let before = bends[bends.len() - 1].1;
            bends.push((x, if dice.below(4) == 0 { before } else { dice.unit() }));
            if bends.len() > 2 && bends[bends.len() - 3].0 == x {
                bends.pop(); // 2 at most at the same time
            }
        }
        let (curve, mut host) = (Drawn(bends), host::<Scope>(&[]));
        let (mut worst, mut held, mut at) = (0.0_f64, 0.0, 0);
        while at < 20000 {
            let most = [40, 700, 700][dice.below(3)];
            let frames = 1 + dice.below(most);
            let (input, mut out) = (Audio::new(frames), Audio::new(frames));
            host.block(&input, &mut out, 0, frames, Some(&changes([(LEVEL, curve.points(at, frames as i32))])));
            for y in &out.0[1] {
                if at % GRID as i32 == 0 {
                    held = curve.at(at);
                }
                worst = worst.max((f64::from(*y) - held).abs());
                at += 1;
            }
        }
        assert!(worst < 1e-6, "song {song}: {worst}");
    }
}

#[test]
fn vst3_knob_moves_the_same_for_any_bends_and_block_length() {
    let mut dice = Dice(63);
    for song in 0..20 {
        let (mut bends, mut x) = (vec![(0, 0.5)], 0);
        while x < 20000 {
            let most = [60, 900][dice.below(2)];
            x += 1 + dice.below(most) as i32;
            bends.push((x, (dice.below(1001) as f64) / 1000.0));
        }
        let curve = Drawn(bends);
        let play = |cut: usize| {
            let (mut host, input, mut out) = (host::<Scope>(&[]), Audio::new(20000), Audio::new(20000));
            for at in (0..20000).step_by(cut) {
                let frames = cut.min(20000 - at);
                host.block(&input, &mut out, at, frames, Some(&changes([(GAIN, curve.points(at as i32, frames as i32))])));
            }
            out
        };
        let whole = play(20000);
        for cut in [32, 37, 100, 480, 1024] {
            let worst = play(cut).worst_db(&whole);
            assert!(worst < -90.0, "song {song}, {cut} at a time: {worst} dB");
        }
    }
}

#[test]
fn vst3_same_sound_for_any_block_length_when_only_bends_are_sent() {
    let bends = [(700, 0.2), (1500, 0.6), (5000, 0.9), (5021, 0.7), (9333, 0.4), (12288, 0.5), (12800, 0.3), (15001, 1.0), (20481, 0.0)];
    let input = Audio::noise_of(24000, 0.5, 5);
    let play = |cut: usize| {
        let (mut host, mut out) = (host::<Gain>(&[]), Audio::new(input.len()));
        for at in (0..input.len()).step_by(cut) {
            let frames = cut.min(input.len() - at);
            let points: Points = bends.iter().filter(|x| (at..at + frames).contains(&x.0)).map(|x| ((x.0 - at) as i32, x.1)).collect();
            let list = if points.is_empty() { vec![] } else { vec![(GAIN, points)] };
            host.block(&input, &mut out, at, frames, Some(&changes(list)));
        }
        out
    };
    let once = play(32);
    for cut in [1, 37, 64, 480, 1024, 2048, 4096] {
        assert_eq!(play(cut).differs_at(&once), None, "{cut} at a time");
    }
}

#[test]
fn vst3_knob_with_steps_switches_at_the_point_with_none_between() {
    for time in [0_usize, 1, 31, 32, 33, 100, 199] {
        let (mut host, input, mut out) = (host::<Digits>(&[]), Audio::new(300), Audio::new(300));
        host.block(&input, &mut out, 0, 200, Some(&changes([(MODE, vec![(time as i32, 1.0)])])));
        host.block(&input, &mut out, 200, 100, None);
        let head = time.next_multiple_of(GRID);
        assert_eq!(out.0[0], Audio::make(300, |_, i| if i >= head { 2.0 } else { 0.0 }).0[0], "at sample {time}");
    }
}

#[test]
fn vst3_values_match_step_numbers_as_the_rules_say() {
    let mut host = host::<Digits>(&[]);
    // The last one is a value slightly above 1 from a rounding error
    for (value, step) in [(0.0, 0.0), (0.33, 0.0), (0.34, 1.0), (0.5, 1.0), (0.66, 1.0), (0.67, 2.0), (1.0, 2.0), (1.000_000_000_000_000_2, 2.0)] {
        assert!(host.set(MODE, value));
        assert_eq!(host.value(MODE), step / 2.0, "{value}");
        let (input, mut out) = (Audio::new(64), Audio::new(64));
        host.block(&input, &mut out, 0, 64, Some(&changes([(MODE, vec![(0, value)])])));
        assert_eq!(f64::from(out.0[0][63]), step, "{value}");
    }
}

#[test]
fn vst3_strange_points_stay_in_range_and_settle_on_the_last_value() {
    for (what, points, last) in [
        ("in reverse order", vec![(50, 0.9), (10, 0.1)], 0.1),
        ("after the block", vec![(20, 0.4), (5000, 0.8)], 0.8),
        ("before the block", vec![(-7, 0.3), (-7, 0.6)], 0.6),
        ("the very ends of time", vec![(i32::MIN, 0.1), (i32::MAX, 0.7)], 0.7),
        ("values out of range", vec![(5, -3.0), (60, 7.0)], 1.0),
        ("values that are not finite", vec![(5, f64::INFINITY), (40, f64::NEG_INFINITY), (60, f64::NAN)], 0.0),
        ("0 points", vec![], 0.5),
    ] {
        let (mut host, input, mut out) = (host::<Scope>(&[(LEVEL, 0.5)]), Audio::new(200), Audio::new(200));
        host.block(&input, &mut out, 0, 100, Some(&changes([(LEVEL, points)])));
        host.block(&input, &mut out, 100, 100, None);
        assert!(out.0[1].iter().all(|x| (0.0..=1.0).contains(x)), "{what}");
        assert_eq!(out.0[1][199], last as f32, "{what}");
        assert_eq!(host.value(LEVEL), last, "{what}");
    }
}

#[test]
fn vst3_bad_or_too_many_queues_do_not_stop_the_other_knobs() {
    let mut list = vec![None, queue(LEVEL, vec![(0, 0.0); 3], false)];
    list.extend([0, 999, u32::MAX].map(|unknown| queue(unknown, vec![(0, 1.0)], true)));
    list.extend((0..40).map(|k| queue(LEVEL, vec![(0, f64::from(k) / 40.0), (10, 0.75)], true)));
    list.push(queue(GAIN, vec![(0, 1.0)], true));

    let (mut host, input, mut out) = (host::<Scope>(&[]), Audio::new(48000), Audio::new(48000));
    host.block(&input, &mut out, 0, 100, Some(&all_changes(list)));
    host.block(&input, &mut out, 100, 47900, None);
    assert_eq!([out.0[0][47999], out.0[1][47999]], [12.0, 0.75]);
}

// ---- Sound ---------------------------------------------------------------------

#[test]
fn vst3_is_bit_for_bit_the_same_as_clap_wherever_it_is_cut() {
    let (input, events) = (Audio::noise(20000), moves(20000, 200, &ALL_KNOBS, 62));
    let clap = rig::<Echo>(&[]).play(&input, &events, 1024);
    for cut in [1, 7, 32, 37, 64, 1024, -1, -2] {
        assert_eq!(host::<Echo>(&[]).play(&input, &events, cut).differs_at(&clap), None, "{cut} at a time");
    }
}

#[test]
fn vst3_knobs_change_even_with_0_frames() {
    let mut host = host::<Scope>(&[]);
    let turns = changes([(LEVEL, vec![(0, 0.25), (0, 0.75)]), (MODE, vec![(0, 1.0)])]);
    for frames in [0, -1] {
        host.process(&mut abi::ProcessData { in_changes: turns.object(), ..blank(frames) });
    }
    assert_eq!([host.value(LEVEL), host.value(MODE)], [0.75, 1.0]);
    assert_eq!(host.run(&Audio::new(64)).0[1][0], 0.75);
}

#[test]
fn vst3_missing_buffers_do_not_crash_and_the_rest_is_right() {
    type Buffers<'a> = Option<&'a mut [*mut f32]>;
    fn run(from: Buffers, inputs: i32, to: Buffers, outputs: i32) {
        let mut host = host::<Gain>(&[(GAIN, 60.0 / 72.0)]); // 0 dB
        let bus = |x: Buffers| x.map_or(bus(2, null_mut()), |x| bus(x.len() as i32, x.as_mut_ptr()));
        let (mut input, mut output) = (bus(from), bus(to));
        host.process(&mut abi::ProcessData {
            input_count: inputs, output_count: outputs, inputs: if inputs > 0 { &mut input } else { null_mut() },
            outputs: if outputs > 0 { &mut output } else { null_mut() }, ..blank(100)
        });
    }
    let (input, silence) = (Audio::noise(100), Audio::new(100));
    let mut both = input.0.each_ref().map(|c| c.as_ptr().cast_mut());
    let mut right = [null_mut(), both[1]];
    let heard = |from: Buffers, inputs| {
        let mut out = Audio::noise_of(100, 1.0, 9);
        run(from, inputs, Some(&mut out.0.each_mut().map(|c| c.as_mut_ptr())), 1);
        out
    };
    assert_eq!(heard(Some(&mut both), 1), input);
    assert_eq!(heard(Some(&mut both), 0), silence);
    assert_eq!(heard(None, 1), silence);
    assert_eq!(heard(Some(&mut [null_mut(); 2]), 1), silence);
    assert_eq!(heard(Some(&mut right), 1), Audio::make(100, |c, i| if c == 0 { 0.0 } else { input.0[1][i].into() }));

    run(Some(&mut both), 1, None, 0);
    run(Some(&mut both), 1, None, 1);
    run(Some(&mut both), 1, Some(&mut [null_mut(); 2]), 1);
    let mut only = vec![0.0; 100];
    run(Some(&mut both), 1, Some(&mut [null_mut(), only.as_mut_ptr()]), 1);
    assert_eq!(only, input.0[1]);
    run(Some(&mut both), 1, Some(&mut [null_mut(), null_mut(), only.as_mut_ptr()]), 1);
    assert_eq!(only, silence.0[0]); // channels beyond the agreed number are silent
}

#[test]
fn vst3_same_sound_with_input_and_output_in_the_same_place() {
    let input = Audio::noise(5000);
    let (apart, mut host, mut same) = (host::<Echo>(&[]).run(&input), host::<Echo>(&[]), input);
    for at in (0..5000).step_by(50) {
        let mut both = same.0.each_mut().map(|c| c[at..].as_mut_ptr());
        let (mut from, mut to) = (bus(2, both.as_mut_ptr()), bus(2, both.as_mut_ptr()));
        host.process(&mut abi::ProcessData { input_count: 1, output_count: 1, inputs: &mut from, outputs: &mut to, ..blank(50) });
    }
    assert_eq!(same.differs_at(&apart), None);
}

#[test]
fn vst3_panic_in_the_dsp_gives_silence_and_an_error_until_restart() {
    let (mut trips, input, none) = (host::<Trips>(&[]), Audio::noise(64), Audio::new(64));
    assert_eq!(trips.run(&input), input);
    assert_eq!(trips.play(&input, &[(0, MODE, 1.0)], 64), none);
    assert_eq!(trips.failures, 1);
    assert_eq!(trips.run(&input), none);
    assert_eq!(std::mem::take(&mut trips.failures), 2);
    trips.stop();
    trips.start(48000.0);
    assert_eq!(trips.play(&input, &[(0, MODE, 0.0)], 64), input);
}

#[test]
fn vst3_sidechain_tempo_and_position_reach_the_product() {
    let (mut host, key) = (side_host::<Key>(), Audio::noise(640));
    let position = abi::Position {
        state: 0, rate: 48000.0, project_samples: 0, system_time: 0, continuous_samples: 0, project_beats: 7.25, bar_beats: 6.0, cycle_start: 0.0,
        cycle_end: 0.0, tempo: 90.0, numerator: 3, denominator: 8, chord: [0; 4], smpte: 0, frame_rate: [0; 2], next_clock: 0,
    };
    host.side = Some(key.clone());
    host.connect(true);
    host.context = Some(position);
    assert_eq!(host.play(&Audio::new(640), &[], 32), key);
    assert_eq!(HEARD.get(), Some(Transport::default())); // what is not marked as known is not used

    let state = abi::IS_PLAYING | abi::HAS_TEMPO | abi::HAS_BEATS | abi::HAS_BAR | abi::HAS_METER;
    host.context = Some(abi::Position { state, ..position });
    host.play(&Audio::new(640), &[], 32);
    assert_eq!(HEARD.get(), Some(Transport { playing: true, tempo: 90.0, beat: 7.25, bar: 6.0, numerator: 3, denominator: 8 }));

    host.stop();
    let (mut ins, mut outs) = ([abi::STEREO, abi::MONO], [abi::STEREO]);
    assert_eq!(call!(host.processor => set_bus_arrangements(ins.as_mut_ptr(), 2, outs.as_mut_ptr(), 1)), Answer::OK);
    host.start(48000.0);
    host.side_channels = 1; // in mono, it goes to both left and right
    assert_eq!(host.play(&Audio::new(640), &[], 32), Audio::make(640, |_, i| key.0[0][i].into()));
}

#[test]
fn vst3_sidechain_not_connected_reaches_the_product_as_none() {
    let (mut host, input) = (side_host::<Key>(), Audio::noise(64));
    host.side = Some(Audio::new(64));
    host.run(&input);
    assert!(!CONNECTED.get()); // every bus is off until the host switches it on (a rule of VST3)
    for on in [true, false] {
        host.connect(on);
        host.run(&input);
        assert_eq!(CONNECTED.get(), on);
    }
}

#[test]
fn vst3_silence_flag_is_on_while_resting_and_off_with_sound() {
    let input = Audio::bursts(60000, 300, 3000, 63);
    let check = |mut host: Host| {
        let (mut out, mut before, mut silent) = (Audio::new(input.len()), false, 0);
        for at in (0..input.len()).step_by(40) {
            let flags = host.block(&input, &mut out, at, 40, None);
            assert!(flags == 0 || (flags == 3 && out.is_quiet(at..at + 40)), "{at}: {flags} although there is sound");
            assert!(!before || flags == 3 || !input.is_quiet(at..at + 40), "{at}: it was resting, but is no longer silent");
            before = flags == 3;
            silent += usize::from(before);
        }
        assert!(silent > 100, "{silent}");
    };
    check(host::<Gain>(&[]));
    check(host::<Late>(&[]));
    check(host::<Echo>(&[]));
}

#[test]
fn vst3_stop_and_start_is_bit_for_bit_the_same_as_a_new_instance() {
    let input = Audio::noise(5000);
    let (fresh, mut host) = (host::<Echo>(&[]).run(&input), host::<Echo>(&[]));
    host.run(&Audio::noise(1001));
    host.pause(true);
    host.pause(false);
    assert_eq!(host.run(&input).differs_at(&fresh), None);
    host.stop();
    host.start(96000.0);
    host.run(&Audio::noise(1001));
    host.stop();
    host.start(48000.0);
    assert_eq!(host.run(&input).differs_at(&fresh), None);
}

#[test]
fn vst3_outputs_silence_when_called_while_stopped() {
    let (mut host, mut out) = (host::<Gain>(&[]), Audio::noise(64));
    host.stop();
    assert_eq!(host.block(&Audio::noise(64), &mut out, 0, 64, None), 3);
    assert_eq!(out, Audio::new(64));
    host.start(48000.0);
}

// ---- The list of knobs, saving, arrangements -----------------------------------

#[test]
fn vst3_knob_list_and_displayed_text() {
    let host = host::<Gain>(&[]);
    assert_eq!(call!(host.controller => param_count()) as usize, INFO.params.len());
    for (i, p) in INFO.params.iter().enumerate() {
        let info = ask::<abi::ParamInfo>(|to| call!(host.controller => param_info(i as i32, to))).unwrap();
        assert_eq!((info.id, info.step_count as usize), (p.n, p.steps.len().saturating_sub(1)));
        assert_eq!(info.flags & abi::IS_BYPASS != 0, i == 0);
        assert_eq!(host.value(p.n), info.default);
        for value in [0.0, 0.2, 0.5, 0.9, 1.0] {
            let text = host.text(p.n, value).unwrap();
            assert_eq!(host.text(p.n, host.parse(p.n, &text).unwrap()), Some(text));
        }
    }
    assert!(ask::<abi::ParamInfo>(|to| call!(host.controller => param_info(-1, to))).is_none());
    assert_eq!(host.text(GAIN, 0.5).as_deref(), Some("-24.0 dB"));
    assert_eq!(call!(host.controller => to_plain(GAIN, 0.5)), -24.0);
    assert_eq!(call!(host.controller => to_normal(GAIN, -24.0)), 0.5);
    assert_eq!((host.text(999, 0.5), host.parse(999, "0"), host.set(999, 0.5)), (None, None, false));
}

#[test]
fn vst3_state_is_the_same_as_clap_in_pieces_or_with_data_after_it() {
    let settings = [(GAIN, 0.3), (MIX, 0.5), (MODE, 2.0), (SIZE, 1.0)];
    let (one, saved) = (host::<Gain>(&settings), rig::<Gain>(&settings).save());
    for step in [1, 13, usize::MAX] {
        assert_eq!(one.save_by(step), saved);
        let other = host::<Gain>(&[]);
        assert_eq!(other.load_by(&[&saved, b"other data".as_slice()].concat(), step), (true, saved.len()));
        assert_eq!(other.save(), saved);
        assert_eq!(other.value(MODE), 1.0);
    }
    assert!(!one.load(&saved[..50]));
    assert_ne!(call!(one.component => set_state(null_mut())), Answer::OK);
    assert_eq!(one.save(), saved);
}

#[test]
fn vst3_main_arrangement_is_accepted_even_without_the_sidechain() {
    let host = side_host::<Key>();
    host.stop();
    let (mut ins, mut outs) = ([abi::MONO, abi::NO_SPEAKERS], [abi::MONO]);
    assert_eq!(call!(host.processor => set_bus_arrangements(ins.as_mut_ptr(), 2, outs.as_mut_ptr(), 1)), Answer::OK);
    assert_eq!(ask(|to| call!(host.processor => bus_arrangement(abi::INPUT, 0, to))), Some(abi::MONO));
    host.start(48000.0);
}

// ---- Restarts ------------------------------------------------------------------

#[test]
fn vst3_restart_asked_on_the_audio_thread_is_told_once_from_main() {
    let mut host = host::<Late>(&[]);
    std::thread::scope(|scope| {
        scope.spawn(|| host.play(&Audio::noise(200), &[(100, SIZE, 1.0)], 64));
    });
    assert_eq!((host.asked().restarts(), host.latency()), (0, 100));
    for _ in 0..2 {
        assert_eq!(host.value(SIZE), 1.0);
        assert_eq!(host.asked().restarts(), 1);
    }
    host.stop();
    host.start(48000.0);
    assert_eq!(host.latency(), 1000);
    assert!(host.set(SIZE, 0.0));
    assert_eq!(host.asked().restarts(), 2);
}

#[test]
fn vst3_restart_is_asked_by_the_rules_and_harder_if_ignored() {
    const STRONG: i32 = abi::RELOAD_COMPONENT | abi::LATENCY_CHANGED;
    let ask = |host: &Host| {
        host.asked().take_flags();
        host.set(SIZE, 1.0 - host.value(SIZE));
        host.asked().take_flags()
    };
    for (obeys, asked) in [(abi::LATENCY_CHANGED, &[abi::LATENCY_CHANGED][..]), (abi::RELOAD_COMPONENT, &[abi::LATENCY_CHANGED, STRONG])] {
        let host = host::<Late>(&[]);
        host.asked().obeys.set(Some((host.face, obeys)));
        assert_eq!(ask(&host), asked);
        assert_eq!(host.latency(), 1000);
        ask(&host);
        assert_eq!(host.latency(), 100);
        host.asked().obeys.set(None);
    }
    let deaf = host::<Late>(&[]);
    for _ in 0..3 {
        assert_eq!(ask(&deaf), [abi::LATENCY_CHANGED, STRONG]); // even if refused, it asks again at the next change
    }
    assert_eq!(deaf.latency(), 100);
}

#[test]
fn vst3_restart_is_not_asked_during_processing_even_on_main() {
    let mut host = host::<Late>(&[]);
    host.play(&Audio::noise(200), &[(100, SIZE, 1.0)], 64);
    assert_eq!(host.asked().take_flags(), []);
    host.value(SIZE);
    assert_eq!(host.asked().restarts(), 1);
    assert!(!host.asked().tangled.load(Ordering::Relaxed));
}

#[test]
fn vst3_restart_is_asked_again_if_the_knob_changes_while_starting() {
    let host = host::<Slow>(&[]);
    host.stop();
    TOUCHED.set(Some(host.face));
    host.asked().take_flags();
    host.start(48000.0);
    TOUCHED.set(None);
    assert_eq!((host.latency(), host.asked().restarts()), (100, 1));
    host.stop();
    host.start(48000.0);
    assert_eq!(host.latency(), 1000);
}

// ---- Values the product decides ------------------------------------------------

#[test]
fn vst3_value_the_product_decides_reaches_the_host_once() {
    let mut host = host::<Learner>(&[]);
    host.told = Some(changes([]));
    host.run(&Audio::noise(1000));
    let told: Vec<_> = host.told.as_ref().unwrap().data.borrow().iter().flatten().map(|x| (x.data.param, x.data.points.borrow().clone())).collect();
    assert!(matches!(&told[..], [(LEVEL, points)] if matches!(points[..], [(_, 0.75)])), "{told:?}");
    // It does not call in the middle of processing. It also tells it in the same form as when the user moves it, once only
    assert_eq!(*host.asked().edits.lock().unwrap(), []);
    for _ in 0..2 {
        assert_eq!(host.value(LEVEL), 0.75);
        assert_eq!(*host.asked().edits.lock().unwrap(), [(LEVEL, -1.0), (LEVEL, 0.75), (LEVEL, -2.0)]);
    }
}

#[test]
fn vst3_value_the_product_decides_gives_way_only_to_later_ones() {
    let all: [(&[Event], f64); 3] = [
        (&[(10, LEVEL, 0.2)], 0.75),
        (&[(10, LEVEL, 0.2), (900, GAIN, 0.6)], 0.75), // points of another knob still follow
        (&[(10, LEVEL, 0.2), (500, LEVEL, 0.3)], 0.3),
    ];
    for (events, last) in all {
        let mut host = host::<Learner>(&[]);
        host.play(&Audio::noise(1000), events, 1000);
        assert!((host.value(LEVEL) - last).abs() < 1e-9, "with {events:?}: {}", host.value(LEVEL));
    }
}

// ---- Objects and threads -------------------------------------------------------

#[test]
fn vst3_goes_away_when_the_last_reference_is_released() {
    let product = Product::of::<Counted>();
    let it = create(product, &abi::COMPONENT).unwrap();
    assert_eq!(ALIVE.get(), 1);
    let release = |it: *mut Object<abi::Component>| call!(it => base.unknown.release());
    for id in [abi::UNKNOWN, abi::PLUGIN_BASE, abi::PROCESSOR, abi::CONTROLLER] {
        let other: *mut Object<abi::Unknown> = query(it, &id).unwrap();
        assert_eq!(call!(other => add_ref()), 3);
        assert_eq!([release(it), release(it)], [2, 1]);
    }
    let mut unknown = it.cast();
    assert_eq!(call!(it => base.unknown.query(&abi::STREAM, &mut unknown)), Answer::NO_INTERFACE);
    assert!(unknown.is_null());

    let (first, second) = (handler(), handler());
    let controller: *mut Object<abi::Controller> = query(it, &abi::CONTROLLER).unwrap();
    for x in [&first, &first, &second, &first] {
        call!(controller => set_handler(x.object()));
    }
    assert_eq!([&first, &second].map(|x| x.refs.load(Ordering::Relaxed)), [2, 1]);
    assert_eq!((call!(controller => base.unknown.release()), ALIVE.get()), (1, 1));
    assert_eq!((release(it), ALIVE.get()), (0, 0));
    assert_eq!(first.refs.load(Ordering::Relaxed), 1); // even if it is dropped without a call to terminate(), it gives it back

    assert!(create(product, &abi::STREAM).is_none());
    let factory = factory_of(Member::only(product));
    assert!(ask::<*mut c_void>(|to| call!(factory => create(&abi::COMPONENT, &abi::COMPONENT, to))).is_none()); // the number of an unknown product
    assert_eq!(ALIVE.get(), 0);
}

#[test]
fn vst3_panic_while_making_the_product_answers_cannot_be_made() {
    struct Refuses;
    impl Default for Refuses {
        fn default() -> Self {
            panic!("does not want to be made")
        }
    }
    impl Effect for Refuses {
        type Params = Params;
        fn process(&mut self, _: &Params, _: &mut Block) {}
    }
    let factory = factory_of(Member::only(Product::of::<Refuses>()));
    let mut made = factory.cast();
    assert_ne!(call!(factory => create(&abi::class_id(&INFO), &abi::COMPONENT, &mut made)), Answer::OK);
    assert!(made.is_null());
}

#[test]
fn vst3_state_and_knobs_on_the_main_thread_during_processing() {
    let states = [host::<Late>(&[(GAIN, 0.2)]).save(), host::<Late>(&[(MIX, 0.2), (MODE, 2.0)]).save()];
    let mut host = host::<Late>(&[]);
    let (face, stop, rounds) = (host.face, AtomicBool::new(false), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let input = Audio::bursts(4800, 900, 900, 64);
            let events = moves(4800, 100, &[BYPASS, MIX, AUTO, GAIN, MODE, SIZE], 65); // only this side asks for restarts
            while !stop.load(Ordering::Relaxed) {
                host.play(&input, &events, -1);
                rounds.fetch_add(1, Ordering::Relaxed);
            }
        });
        let mut k = 0;
        while k < 1000 || rounds.load(Ordering::Relaxed) < 10 {
            assert!(face.load(&states[k % 2]));
            assert_eq!(face.save().len(), states[0].len());
            let param = 1 + k as u32 % (SIZE - 1);
            assert!(face.text(param, face.value(param)).is_some());
            assert!(face.set(param, (k % 11) as f64 / 10.0));
            assert!(call!(face.processor => tail()) >= face.latency());
            k += 1;
        }
        stop.store(true, Ordering::Relaxed);
    });
    host.value(SIZE); // the last request made arrives at the next call
    assert!(host.asked().restarts() > 0); // this host does not respond, so it is asked again at every change
}

#[test]
fn vst3_audio_thread_neither_allocates_nor_frees_memory() {
    let (mut host, before) = (host::<Echo>(&[]), alloc::calls());
    host.play(&Audio::bursts(48000, 900, 3000, 66), &moves(48000, 50, &ALL_KNOBS, 67), -3);
    assert_eq!(alloc::calls(), before);
}

// ---- The window ----

/// The frame outside the window, and the clock. Both are separate interfaces of the same object
mod frame {
    use super::*;

    #[derive(Default)]
    pub struct Outside {
        pub clock: Cell<Option<*const Piece<abi::RunLoop, Outside>>>,
        pub timer: Cell<Option<(*mut Object<abi::Timer>, u64)>>,
        pub resized: Cell<Option<abi::Rect>>,
        pub sizes: Cell<bool>, // takes the size it is asked for
    }
    pub type Frame = Piece<abi::Frame, Outside>;
    pub type Clock = Piece<abi::RunLoop, Outside>;

    pub fn frame(clock: Option<&Clock>) -> Box<Frame> {
        unsafe extern "system" fn query(this: *mut c_void, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
            // SAFETY: as written in queue()
            unsafe {
                let me = Frame::at(this);
                let found = match *id {
                    abi::FRAME => Some(this),
                    abi::RUN_LOOP => me.data.clock.get().map(|clock| {
                        (*clock).refs.fetch_add(1, Ordering::Relaxed);
                        clock.cast_mut().cast()
                    }),
                    _ => None,
                };
                if found == Some(this) {
                    me.refs.fetch_add(1, Ordering::Relaxed);
                }
                to.write(found.unwrap_or(null_mut()));
                if found.is_some() { Answer::OK } else { Answer::NO_INTERFACE }
            }
        }
        unsafe extern "system" fn resize(this: *mut c_void, view: *mut Object<abi::View>, to: *mut abi::Rect) -> Answer {
            // SAFETY: as written in queue()
            let me = unsafe { Frame::at(this) };
            // SAFETY: the same
            me.data.resized.set(Some(unsafe { *to }));
            if me.data.sizes.get() { call!(view => on_size(to)) } else { Answer::NO }
        }
        static TABLE: abi::Frame = abi::Frame { unknown: abi::Unknown { query, ..Frame::UNKNOWN }, resize };
        Frame::of(&TABLE, Outside { clock: Cell::new(clock.map(std::ptr::from_ref)), sizes: Cell::new(true), ..Outside::default() })
    }
    pub fn clock() -> Box<Clock> {
        unsafe extern "system" fn events(_: *mut c_void, _: *mut c_void, _: i32) -> Answer {
            Answer::NOT_IMPLEMENTED
        }
        unsafe extern "system" fn no_events(_: *mut c_void, _: *mut c_void) -> Answer {
            Answer::NOT_IMPLEMENTED
        }
        unsafe extern "system" fn start(this: *mut c_void, timer: *mut Object<abi::Timer>, period: u64) -> Answer {
            // SAFETY: as written in queue()
            unsafe { Clock::at(this) }.data.timer.set(Some((timer, period)));
            Answer::OK
        }
        unsafe extern "system" fn stop(this: *mut c_void, timer: *mut Object<abi::Timer>) -> Answer {
            // SAFETY: as written in queue()
            let before = unsafe { Clock::at(this) }.data.timer.take();
            (before.map(|(timer, _)| timer) == Some(timer)).into()
        }
        static TABLE: abi::RunLoop =
            abi::RunLoop { unknown: Clock::UNKNOWN, register_events: events, unregister_events: no_events, register_timer: start, unregister_timer: stop };
        Clock::of(&TABLE, Outside::default())
    }
}

#[test]
fn window_vst3_drag_reaches_the_host_and_closing_returns_all() {
    use super::window::{Peer, Server, check, fresh_of, middle};
    use crate::window::KIND;
    let _server = Server::start();
    let mut peer = Peer::new();
    let host = host::<Scope>(&[]);
    let view = |name: &CStr| call!(host.controller => create_view(name.as_ptr())).cast::<Object<abi::View>>();
    assert!(view(c"other").is_null());
    let view = view(abi::EDITOR);
    let parent = std::ptr::without_provenance_mut::<c_void>(peer.parent);
    let size = || ask::<abi::Rect>(|to| call!(view => size(to))).unwrap();

    // Refuses a host without a clock
    assert_eq!(call!(view => is_supported(KIND.1.as_ptr())), Answer::OK);
    assert_ne!(call!(view => is_supported(c"other".as_ptr())), Answer::OK);
    let bare = frame::frame(None);
    if cfg!(target_os = "linux") {
        assert_ne!(call!(view => attached(parent, KIND.1.as_ptr())), Answer::OK);
        assert_eq!(call!(view => set_frame(bare.object())), Answer::OK);
        assert_ne!(call!(view => attached(parent, KIND.1.as_ptr())), Answer::OK);
    }

    let clock = frame::clock();
    let frame = frame::frame(Some(&clock));
    assert_eq!(call!(view => set_frame(frame.object())), Answer::OK);
    assert_eq!(bare.refs.load(Ordering::Relaxed), 1, "it gives back the previous frame");
    assert_eq!(call!(view => attached(parent, KIND.1.as_ptr())), Answer::OK);
    // Outside Linux, the window has its own clock
    #[cfg(not(target_os = "linux"))]
    let beat = super::window::wait_for_clock;
    #[cfg(target_os = "linux")]
    let beat = {
        let (timer, period) = clock.data.timer.get().unwrap();
        assert_eq!(period, 16);
        move || call!(timer => on_timer())
    };
    beat();
    let window = peer.children()[0];
    let shown = |peer: &mut Peer, zoom: f32| {
        let (w, h) = (size().right as u32, size().bottom as u32);
        let values: Vec<f64> = INFO.params.iter().map(|p| host.value(p.n) * if p.steps.is_empty() { 1.0 } else { p.steps.len() as f64 - 1.0 }).collect();
        check(&peer.picture(window, w, h), &fresh_of(&values, w, h), w, &format!("the picture at zoom {zoom}"));
    };
    shown(&mut peer, 1.0);

    let (x, y) = middle(LEVEL);
    peer.press(window, x, y);
    peer.drag(window, x, y - 50.0);
    beat();
    peer.release(window, x, y - 50.0);
    beat();
    let edits = std::mem::take(&mut *host.handler.data.edits.lock().unwrap());
    assert_eq!(edits.len(), 3, "{edits:?}");
    assert!((edits[1].1 - 0.25).abs() < 1e-9 && edits.iter().all(|edit| edit.0 == LEVEL) && (edits[0].1, edits[2].1) == (-1.0, -2.0));
    assert!((host.value(LEVEL) - 0.25).abs() < 1e-9);

    // When the pixel density of the screen changes, it asks the frame to make it larger
    let scaling = query::<_, abi::Scaling>(view, &abi::SCALING).unwrap();
    let before = size();
    let zoom = if cfg!(target_os = "macos") { 1.0 } else { 2.0 }; // on macOS the OS takes care of it, so it is refused
    assert_eq!(call!(scaling => set(2.0)) == Answer::OK, zoom == 2.0);
    assert_ne!(call!(scaling => set(f32::NAN)), Answer::OK);
    call!(scaling => unknown.release());
    assert_eq!(frame.data.resized.get(), (zoom == 2.0).then(size));
    assert_eq!(size().right, before.right * zoom as i32);
    let start = std::time::Instant::now();
    while start.elapsed().as_millis() < 700 {
        beat();
    }
    shown(&mut peer, zoom);
    let mut wanted = abi::Rect { left: 10, top: 20, right: 10 + before.right * 3, bottom: 25 };
    assert_eq!(call!(view => check_size(&raw mut wanted)), Answer::OK);
    // There is not enough height, so it becomes the smallest size (three quarters)
    assert_eq!((wanted.left, wanted.top, wanted.right - 10), (10, 20, (f64::from(before.right) * 0.75 * f64::from(zoom)).round() as i32));

    // Even when closed while held, it tells the end of the movement
    peer.press(window, x * zoom, y * zoom);
    beat();
    assert_eq!(call!(view => removed()), Answer::OK);
    assert_eq!(*host.handler.data.edits.lock().unwrap(), [(LEVEL, -1.0), (LEVEL, -2.0)]);
    assert_eq!(clock.data.timer.get(), None);
    // Opens it once more, and releases the last one without closing it
    assert_eq!(call!(view => attached(parent, KIND.1.as_ptr())), Answer::OK);
    assert_eq!(call!(view => unknown.release()), 0);
    assert_eq!(clock.data.timer.get(), None);
    assert_eq!((clock.refs.load(Ordering::Relaxed), frame.refs.load(Ordering::Relaxed)), (1, 1));
}

// ---- Notes ---------------------------------------------------------------------

type Events = Piece<abi::Events, RefCell<Vec<abi::Event>>>;
fn events(list: Vec<abi::Event>) -> Box<Events> {
    unsafe extern "system" fn count(this: *mut c_void) -> i32 {
        // SAFETY: as written in queue()
        unsafe { Events::at(this) }.data.borrow().len() as i32
    }
    unsafe extern "system" fn get(this: *mut c_void, i: i32, to: *mut abi::Event) -> Answer {
        // SAFETY: as written in queue()
        unsafe { to.write(Events::at(this).data.borrow()[i as usize]) };
        Answer::OK
    }
    unsafe extern "system" fn add(this: *mut c_void, from: *mut abi::Event) -> Answer {
        // SAFETY: as written in queue()
        unsafe { Events::at(this).data.borrow_mut().push(*from) };
        Answer::OK
    }
    static TABLE: abi::Events = abi::Events { unknown: Events::UNKNOWN, count, get, add };
    Events::of(&TABLE, list.into())
}
fn synth() -> Host {
    Host::new(product_of::<notes::Chimes>(&notes::SYNTH), &[])
}
/// The number of the hidden knob that receives a controller
fn hand(host: &Host, channel: i16, controller: i16) -> Option<u32> {
    let mapping = query::<_, abi::Mapping>(host.controller, &abi::MAPPING)?;
    let id = ask(|to| call!(mapping => assignment(0, channel, controller, to)));
    call!(mapping => unknown.release());
    id
}

/// What a product sends arrives in the list of the host, at the same times whatever the blocks
#[test]
fn vst3_notes_are_sent() {
    let whole = notes::sending::plain_run();
    for length in [1, 64, 511, 4096] {
        let mut host = Host::new(product_of::<notes::sending::Runner>(&notes::sending::RUNNING), &[]);
        let count = |media, direction| call!(host.component => bus_count(media, direction));
        assert_eq!([count(abi::AUDIO, abi::INPUT), count(abi::AUDIO, abi::OUTPUT), count(abi::EVENT, abi::INPUT), count(abi::EVENT, abi::OUTPUT)], [0, 1, 1, 1]);
        let [bend, wheel, pedal] = [129, 1, 64].map(|controller| hand(&host, 0, controller).unwrap());
        let mut all = Vec::new();
        for at in (0..notes::sending::FRAMES).step_by(length) {
            let frames = length.min(notes::sending::FRAMES - at);
            let (mut list, mut queues): (Vec<abi::Event>, BTreeMap<u32, Points>) = Default::default();
            for (when, message) in notes::SONG.iter().filter(|x| (at..at + frames).contains(&x.0)) {
                let time = (when - at) as i32;
                let mut point = |param, x| queues.entry(param).or_default().push((time, x));
                match *message {
                    Message::On { channel, key, force, .. } => list.push(abi::Event { time, ..abi::Event::key(true, channel, key, force) }),
                    Message::Off { key, force, .. } => list.push(abi::Event { time, ..abi::Event::key(false, 0, key.unwrap(), force) }),
                    Message::Pedal { to, .. } => point(pedal, f64::from(to) / 127.0),
                    Message::Bend { to: x, .. } => point(bend, if x == 0.0 { 8192.0 / 16383.0 } else { f64::from(x) * 0.5 + 0.5 }),
                    Message::Wheel { to, .. } => point(wheel, to.into()),
                    _ => unreachable!(),
                }
            }
            let (list, queues, sent) = (events(list), changes(queues), events(Vec::new()));
            let mut out = Audio::noise(frames);
            let mut to = out.0.each_mut().map(|c| c.as_mut_ptr());
            let mut output = bus(2, to.as_mut_ptr());
            host.process(&mut abi::ProcessData { output_count: 1, outputs: &mut output, in_changes: queues.object(), in_events: list.object(), out_events: sent.object(), ..blank(frames as i32) });
            assert!(out.is_quiet(0..frames) && output.silence == 3, "this bus never has any sound");
            all.extend(sent.data.borrow().iter().map(|e| (at + e.time as usize, sent_message(e))));
        }
        assert_eq!(all, whole, "{length}");
    }
}
/// Reads what was sent the way a host does
fn sent_message(e: &abi::Event) -> Message {
    let (channel, key) = (e.channel as u8, e.key as u8);
    match e.kind {
        abi::NOTE_ON => {
            assert_eq!(e.pressed_id(), -1);
            Message::On { channel, key, force: e.b, id: -1 }
        }
        abi::NOTE_OFF => {
            assert_eq!(e.b.to_bits() as i32, -1); // the number of the note is here when it is released
            Message::Off { channel: Some(channel), key: Some(key), force: e.a }
        }
        abi::CONTROL_CHANGE => {
            let ([which, channel], [x, more]) = (e.channel.to_ne_bytes(), e.key.to_ne_bytes());
            let bytes = match which {
                128 => [0xd0 | channel, x, 0],
                129 => [0xe0 | channel, x, more],
                _ => [0xb0 | channel, which, x],
            };
            Message::from_midi(bytes).unwrap()
        }
        _ => panic!("{}", e.kind),
    }
}

#[test]
fn vst3_notes_arrive() {
    let whole = notes::plain_song();
    for length in [1, 64, 511, 4096] {
        let mut host = synth();
        let [bend, wheel, pedal] = [129, 1, 64].map(|controller| hand(&host, 0, controller).unwrap());
        let mut out = Audio::new(whole.len());
        for at in (0..whole.len()).step_by(length) {
            let frames = length.min(whole.len() - at);
            let (mut list, mut queues): (Vec<abi::Event>, BTreeMap<u32, Points>) = Default::default();
            for (when, message) in notes::SONG.iter().filter(|x| (at..at + frames).contains(&x.0)) {
                let time = (when - at) as i32;
                let note = |kind, key: u8, a, b| abi::Event { time, kind, channel: 0, key: key.into(), a, b, ..abi::Event::default() };
                let mut point = |param, x| queues.entry(param).or_default().push((time, x));
                match *message {
                    Message::On { key, force, .. } => list.push(note(abi::NOTE_ON, key, 0.0, force)),
                    Message::Off { key, force, .. } => list.push(note(abi::NOTE_OFF, key.unwrap(), force, 0.0)),
                    Message::Pedal { to, .. } => point(pedal, f64::from(to) / 127.0),
                    Message::Bend { to: x, .. } => point(bend, if x == 0.0 { 8192.0 / 16383.0 } else { f64::from(x) * 0.5 + 0.5 }),
                    Message::Wheel { to, .. } => point(wheel, to.into()),
                    _ => unreachable!(),
                }
            }
            queues.entry(GAIN).or_default().push((frames as i32 / 2, 0.3)); // notes are not late even with a movement of a knob in between
            let (list, queues) = (events(list), changes(queues));
            let mut to = out.0.each_mut().map(|c| c[at..].as_mut_ptr());
            let mut output = bus(2, to.as_mut_ptr());
            host.process(&mut abi::ProcessData { output_count: 1, outputs: &mut output, in_changes: queues.object(), in_events: list.object(), ..blank(frames as i32) });
        }
        assert_eq!(notes::first_difference(&out.0[0], &whole), None, "{length}");
    }
}

/// The pedals of a product with audio.pedals come through hidden knobs. Products without it keep the same knobs as before
#[test]
fn vst3_pedals_arrive() {
    use crate::tests::notes::feet::{BYTES, PIANO, Scribe, WHOLE, told, wipe};
    for length in [64, 511] {
        let mut host = Host::new(product_of::<Scribe<true>>(&PIANO), &[]);
        wipe();
        for at in (0..1024).step_by(length) {
            let frames = length.min(1024 - at);
            let (mut list, mut queues): (Vec<abi::Event>, BTreeMap<u32, Points>) = Default::default();
            for (when, [status, a, b]) in BYTES.iter().filter(|x| (at..at + frames).contains(&x.0)) {
                let (time, channel) = ((when - at) as i32, status & 15);
                match status >> 4 {
                    11 => queues.entry(hand(&host, channel.into(), (*a).into()).unwrap()).or_default().push((time, f64::from(*b) / 127.0)),
                    kind => list.push(abi::Event { time, ..abi::Event::key(kind == 9, channel, *a, f32::from(*b) / 127.0) }),
                }
            }
            let (list, queues) = (events(list), changes(queues));
            let mut out = Audio::new(frames);
            let mut to = out.0.each_mut().map(|c| c.as_mut_ptr());
            let mut output = bus(2, to.as_mut_ptr());
            host.process(&mut abi::ProcessData { output_count: 1, outputs: &mut output, in_changes: queues.object(), in_events: list.object(), ..blank(frames as i32) });
        }
        // At the same sample VST3 does not say which came first, a key or a controller
        let sorted = |mut all: Vec<_>| {
            all.sort_by_key(|(at, told)| (*at, format!("{told:?}")));
            all
        };
        assert_eq!(sorted(told()), sorted(WHOLE.to_vec()), "{length}");
    }
    let knobs = |info| {
        let host = Host::new(product_of::<Scribe<true>>(info), &[]);
        let count = call!(host.controller => param_count());
        (count, [64, 66, 67].map(|controller| hand(&host, 15, controller)))
    };
    let (plain, more) = (knobs(&notes::SYNTH), knobs(&PIANO));
    assert_eq!((more.0 - plain.0, plain.1[0], plain.1[1], plain.1[2]), (32, more.1[0], None, None));
    // Each of them has one number of its own, and that number is in the list
    static EVERYTHING: PluginInfo = PluginInfo { mpe: true, ..PIANO };
    for info in [&PIANO, &EVERYTHING, &fingers::BOWED, &notes::SYNTH] {
        let host = Host::new(product_of::<Scribe<true>>(info), &[]);
        let ids: Vec<u32> = (0..call!(host.controller => param_count())).map(|i| ask::<abi::ParamInfo>(|to| call!(host.controller => param_info(i, to))).unwrap().id).collect();
        assert_eq!(ids.iter().collect::<std::collections::BTreeSet<_>>().len(), ids.len());
        for (channel, controller) in (0..16).flat_map(|channel| [1, 6, 64, 66, 67, 74, 100, 101, 120, 121, 123, 128, 129].map(|controller| (channel, controller))) {
            assert!(hand(&host, channel, controller).is_none_or(|id| ids.contains(&id)), "{channel} {controller}");
        }
    }
    assert_eq!(knobs(&EVERYTHING).1, more.1);
}

/// What a finger does to a single note: through the note expressions of VST3, and through the hidden knobs that carry MIDI
#[test]
fn vst3_every_note_has_a_pitch_of_its_own() {
    use crate::runtime::touch::Axis;
    let bowed = || Host::new(product_of::<fingers::Bows>(&fingers::BOWED), &[]);
    let whole = fingers::plain();
    let expression = |time, id: i32, axis, to: f32| {
        let (what, x): (u32, f64) = match axis {
            Axis::Bend => (abi::TUNING, f64::from(to) / 240.0 + 0.5),
            Axis::Slide => (abi::BRIGHTNESS, f64::from(to) * 0.5 + 0.5),
            Axis::Press => (abi::PRESSURE, to.into()),
        };
        let e = abi::Event { time, ..abi::Event::of_note(what, id, x) };
        assert_eq!(e.expression(), (what, id, x));
        e
    };
    for length in [64, 511, 4096] {
        for is_midi in [false, true] {
            let mut host = bowed();
            let mut out = Audio::new(whole.len());
            for at in (0..whole.len()).step_by(length) {
                let frames = length.min(whole.len() - at);
                let (mut list, mut queues): (Vec<abi::Event>, BTreeMap<u32, Points>) = Default::default();
                let note = |time, kind, channel: u8, key: u8, b, id: i32| abi::Event { time, kind, channel: channel.into(), key: key.into(), b, rest: [0, id as u32, 0], ..abi::Event::default() };
                let now = |x: &usize| (at..at + frames).contains(x);
                for (when, message) in fingers::named().iter().filter(|x| !is_midi && now(&x.0)) {
                    let time = (when - at) as i32;
                    list.push(match *message {
                        Message::On { channel, key, force, id } => note(time, abi::NOTE_ON, channel, key, force, id),
                        Message::Off { channel, key, .. } => note(time, abi::NOTE_OFF, channel.unwrap(), key.unwrap(), 0.0, 0),
                        Message::Move { id, axis, to, .. } => expression(time, id.unwrap(), axis, to),
                        _ => unreachable!(),
                    });
                }
                for (when, [status, a, b]) in fingers::bytes().iter().filter(|x| is_midi && now(&x.0)) {
                    let (time, channel) = ((when - at) as i32, status & 15);
                    let mut point = |controller, x| queues.entry(hand(&host, channel.into(), controller).unwrap()).or_default().push((time, x));
                    match status >> 4 {
                        9 => list.push(note(time, abi::NOTE_ON, channel, *a, 1.0, -1)),
                        8 => list.push(note(time, abi::NOTE_OFF, channel, *a, 0.0, 0)),
                        0xb => point((*a).into(), f64::from(*b) / 127.0),
                        0xd => point(abi::CHANNEL_PRESSURE, f64::from(*a) / 127.0),
                        _ => point(abi::PITCH_BEND, f64::from(u32::from(*b) << 7 | u32::from(*a)) / 16383.0),
                    }
                }
                let (list, queues) = (events(list), changes(queues));
                let mut to = out.0.each_mut().map(|c| c[at..].as_mut_ptr());
                let mut output = bus(2, to.as_mut_ptr());
                host.process(&mut abi::ProcessData { output_count: 1, outputs: &mut output, in_changes: queues.object(), in_events: list.object(), ..blank(frames as i32) });
            }
            assert_eq!(notes::first_difference(&out.0[0], &whole), None, "{length} {is_midi}");
        }
    }
}

/// How the host learns what a single note can do, and which movement of a finger is for what. Only in a product with audio.mpe
#[test]
fn vst3_tells_what_a_note_can_do() {
    let host = Host::new(product_of::<fingers::Bows>(&fingers::BOWED), &[]);
    let list = query::<_, abi::Expressions>(host.controller, &abi::EXPRESSIONS).unwrap();
    assert_eq!([(0, 0), (0, 15), (0, 16), (0, -1), (1, 0)].map(|(bus, channel)| call!(list => count(bus, channel))), [3, 3, 0, 0, 0]);
    let info = |i| ask::<abi::ExpressionInfo>(|to| call!(list => info(0, 2, i, to)));
    let all: Vec<_> = (0..3).map(|i| info(i).unwrap()).collect();
    assert_eq!(all.iter().map(|x| (x.id, x.default, x.min, x.max, x.flags)).collect::<Vec<_>>(), [(2, 0.5, 0.0, 1.0, 1), (5, 0.5, 0.0, 1.0, 1), (100_000, 0.0, 0.0, 1.0, 0)]);
    assert!(info(3).is_none() && info(-1).is_none());
    let text = |id, x| ask::<[u16; 128]>(|to| call!(list => to_text(0, 0, id, x, to))).map(|t| String::from_utf16_lossy(&t).trim_end_matches('\0').to_string());
    assert_eq!([text(2, 0.55), text(5, 0.25), text(100_000, 0.75), text(3, 0.5)], [Some("12.00".into()), Some("-0.50".into()), Some("0.75".into()), None]);
    let value = |id, text: &str| {
        let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        ask::<f64>(|to| call!(list => from_text(0, 0, id, wide.as_ptr(), to)))
    };
    assert_eq!([value(2, "12"), value(5, " -0.5"), value(100_000, "7"), value(2, "x"), value(2, "nan"), value(9, "1")], [Some(0.55), Some(0.25), Some(1.0), None, None, None]);
    let fingers = query::<_, abi::Fingers>(host.controller, &abi::FINGERS).unwrap();
    let mut asked = [0, 1, 2, 3].map(|movement| abi::Finger { movement, what: 7 });
    let mut wanted = abi::FingerList { count: 4, list: asked.as_mut_ptr() };
    assert_eq!(call!(fingers => fill(0, 3, &mut wanted)), Answer::OK);
    assert_eq!(asked.map(|x| x.what), [abi::TUNING, abi::BRIGHTNESS, abi::PRESSURE, abi::NOTHING]);
    assert_eq!([call!(fingers => fill(1, 3, &mut wanted)), call!(fingers => fill(0, 16, &mut wanted)), call!(fingers => fill(0, 0, null_mut()))], [Answer::NO; 3]);
    call!(list => unknown.release());
    call!(fingers => unknown.release());
    // Six more hidden knobs per channel. The numbers of the others stay as they are
    let list: Vec<_> = (0..call!(host.controller => param_count())).map(|i| ask::<abi::ParamInfo>(|to| call!(host.controller => param_info(i, to))).unwrap()).collect();
    let hidden: BTreeMap<_, _> = list.iter().filter(|p| p.flags & abi::IS_HIDDEN != 0).map(|p| (p.title, p.id)).collect();
    assert_eq!(hidden.len(), 66 + 96);
    let plain = synth();
    let mut seen = std::collections::BTreeSet::new();
    for channel in 0..16 {
        assert_eq!([1, 64, 120, 121, 123].map(|c| hand(&host, channel, c)), [1, 64, 120, 121, 123].map(|c| hand(&plain, channel, c)));
        for controller in [abi::PITCH_BEND, abi::CHANNEL_PRESSURE, 74, 101, 100, 6] {
            assert!(seen.insert(hand(&host, channel, controller).unwrap()), "{channel} {controller}");
        }
    }
    assert_eq!([hand(&host, 3, abi::PITCH_BEND), hand(&host, 3, 74)].map(|id| host.value(id.unwrap())), [0.5, 64.0 / 127.0]);
    assert!(query::<_, abi::Expressions>(plain.controller, &abi::EXPRESSIONS).is_none() && query::<_, abi::Fingers>(plain.controller, &abi::FINGERS).is_none());
}

#[test]
fn vst3_instrument_interface() {
    let host = synth();
    let buses = |media, direction| call!(host.component => bus_count(media, direction));
    assert_eq!([buses(abi::AUDIO, abi::INPUT), buses(abi::AUDIO, abi::OUTPUT), buses(abi::EVENT, abi::INPUT), buses(abi::EVENT, abi::OUTPUT)], [0, 1, 1, 0]);
    let info = ask::<abi::BusInfo>(|to| call!(host.component => bus_info(abi::EVENT, abi::INPUT, 0, to))).unwrap();
    assert_eq!((info.channels, info.flags), (16, abi::IS_DEFAULT_ACTIVE));
    // The hidden knobs are all in the list, and no names or numbers repeat
    let list: Vec<_> = (0..call!(host.controller => param_count())).map(|i| ask::<abi::ParamInfo>(|to| call!(host.controller => param_info(i, to))).unwrap()).collect();
    let hidden: BTreeMap<_, _> = list.iter().filter(|p| p.flags & abi::IS_HIDDEN != 0).map(|p| (p.title, p.id)).collect();
    assert_eq!(hidden.len(), 66);
    for channel in 0..16 {
        for controller in [1, 64, 120, 121, 123, 129] {
            assert!(hidden.values().any(|id| Some(*id) == hand(&host, channel, controller)), "{channel} {controller}");
        }
        assert_eq!([0, 7, 128, 130, -1].map(|controller| hand(&host, channel, controller)), [None; 5]);
    }
    assert_eq!([hand(&host, 16, 64), hand(&host, -1, 64)], [None; 2]);
    let bend = hand(&host, 0, 129).unwrap();
    assert_eq!((host.value(bend), host.set(bend, 0.7), host.text(bend, 0.25), host.parse(bend, "0.25")), (0.5, true, Some("0.250".into()), Some(0.25)));
    // A product that takes no notes has none of them
    let plain = self::host::<Gain>(&[]);
    assert_eq!((hand(&plain, 0, 64), call!(plain.component => bus_count(abi::EVENT, abi::INPUT))), (None, 0));
    assert_eq!(call!(plain.controller => param_count()), INFO.params.len() as i32);
}

/// What the product keeps in [[saved]] is not a knob, so the host cannot see it. It is told through the second part of the handler, on the main thread
#[test]
fn vst3_host_is_told_when_the_product_keeps_something() {
    let mut host = host::<super::saved::Learns>(&[(LEVEL, 0.75)]);
    let told = |host: &Host| {
        let _ = host.value(LEVEL); // anything the host calls on the main thread
        host.asked().second.data.load(Ordering::Relaxed)
    };
    host.run(&Audio::new(200));
    assert_eq!(told(&host), 0);
    host.play(&Audio::new(200), &[(0, MODE, 1.0)], 64);
    assert_eq!(host.asked().second.data.load(Ordering::Relaxed), 0, "not from the audio thread");
    assert_eq!((told(&host), told(&host)), (1, 1));
    let mut other = self::host::<super::saved::Learns>(&[]);
    assert!(other.load(&host.save()));
    assert_eq!(other.run(&Audio::new(200)).0[0][199], 0.75);
    assert_eq!(host.asked().second.refs.load(Ordering::Relaxed), 1);
}

/// The replay memory, turned off by the program that runs the plugin. It finds the switch by its 16 characters
#[test]
fn vst3_replay_memory_can_be_turned_off_from_outside() {
    let host = Host::new(super::replay::kept(), &[]);
    let ours = query::<_, abi::Inspect>(host.component, INSPECTOR).unwrap();
    let switch = query::<_, abi::Switch>(host.component, REPLAY_SWITCH).unwrap();
    let (inspector, inside) = (call!(ours => inspector()), call!(switch => replay_switch()));
    // SAFETY: both live as long as the plugin
    let (inspector, inside) = unsafe { (&*inspector, &*inside) };
    super::replay::switch_works(inspector, inside, || {
        host.stop();
        host.start(48000.0);
    });
    call!(ours => unknown.release());
    call!(switch => unknown.release());
}

/// How far back to start, found in the same way
#[test]
fn vst3_tells_how_far_back_to_start() {
    let host = Host::new(super::history::told(), &[]);
    host.stop();
    let past = query::<_, abi::Past>(host.component, HISTORY).unwrap();
    let inside = call!(past => history());
    // SAFETY: it lives as long as the plugin
    let history = unsafe { &*inside };
    super::history::history_is_told(history, || host.start(48000.0), || host.stop());
    call!(past => unknown.release());
}

// ---- Several outputs and side-chains ---------------------------------------------

/// One block with every bus
fn every_bus(host: &mut Host, inputs: &[&Audio], outs: &mut [Audio], at: usize, frames: usize) {
    let mut from: Vec<_> = inputs.iter().map(|x| x.0.each_ref().map(|c| c[at..].as_ptr().cast_mut())).collect();
    let mut to: Vec<_> = outs.iter_mut().map(|x| x.0.each_mut().map(|c| c[at..].as_mut_ptr())).collect();
    let mut inputs: Vec<_> = from.iter_mut().map(|x| bus(2, x.as_mut_ptr())).collect();
    let mut outputs: Vec<_> = to.iter_mut().map(|x| bus(2, x.as_mut_ptr())).collect();
    host.process(&mut abi::ProcessData {
        input_count: inputs.len() as i32, output_count: outputs.len() as i32, inputs: inputs.as_mut_ptr(), outputs: outputs.as_mut_ptr(), ..blank(frames as i32)
    });
}

#[test]
fn vst3_every_output_gets_its_own_sound() {
    for cut in ports::CUTS {
        for on in [[true, true], [false, true], [true, false], [false, false]] {
            let mut host = Host::new(product_of::<ports::Kit>(&ports::KIT), &[]);
            host.stop();
            for (i, on) in on.into_iter().enumerate() {
                assert_eq!(call!(host.component => activate_bus(abi::AUDIO, abi::OUTPUT, i as i32 + 1, on.into())), Answer::OK);
            }
            host.start(48000.0);
            let mut outs = [0; 3].map(|_| Audio::noise(6000));
            for at in (0..6000).step_by(cut) {
                every_bus(&mut host, &[], &mut outs, at, cut.min(6000 - at));
            }
            let want = ports::expected(on, 6000);
            assert_eq!([0, 1, 2].map(|k| outs[k].differs_at(&want[k])), [None; 3], "{on:?}, {cut} at a time");
        }
    }
}

#[test]
fn vst3_every_sidechain_arrives() {
    let all = [1, 2, 3, 4].map(|seed| Audio::noise_of(3000, 0.1, seed));
    for on in [[true, true], [false, true], [true, false], [false, false]] {
        let mut host = Host::new(product_of::<ports::Keys>(&ports::KEYS), &[]);
        host.stop();
        for (i, on) in on.into_iter().enumerate() {
            assert_eq!(call!(host.component => activate_bus(abi::AUDIO, abi::INPUT, i as i32 + 2, on.into())), Answer::OK);
        }
        host.start(48000.0);
        let mut out = [Audio::new(3000)];
        for at in (0..3000).step_by(511) {
            every_bus(&mut host, &all.each_ref(), &mut out, at, 511.min(3000 - at));
        }
        assert_eq!((ports::PLUGGED.get(), out[0].differs_at(&ports::keyed(&all, on))), (on, None));
    }
}

#[test]
fn vst3_further_buses_are_listed_and_follow_the_main_one() {
    let host = Host::new(product_of::<ports::Kit>(&ports::KIT), &[]);
    let list = |host: &Host, direction| {
        let info = |i| ask::<abi::BusInfo>(|to| call!(host.component => bus_info(abi::AUDIO, direction, i, to))).unwrap();
        let count = call!(host.component => bus_count(abi::AUDIO, direction));
        assert!(ask::<abi::BusInfo>(|to| call!(host.component => bus_info(abi::AUDIO, direction, count, to))).is_none());
        (0..count).map(info).map(|x| (String::from_utf16_lossy(&x.name).trim_end_matches('\0').to_string(), x.channels, x.kind, x.flags)).collect::<Vec<_>>()
    };
    let row = |name: &str, kind| (name.to_string(), 2, kind, if kind == 0 { abi::IS_DEFAULT_ACTIVE } else { 0 });
    assert_eq!(list(&host, abi::OUTPUT), [row("Output", 0), row("Snare", 1), row("Hat", 1)]);
    let keys = Host::new(product_of::<ports::Keys>(&ports::KEYS), &[]);
    assert_eq!(list(&keys, abi::INPUT), [row("Input", 0), row("Sidechain", 1), row("Bass", 1), row("Voice", 1)]);

    host.stop();
    let arrange = |outs: &mut [u64]| call!(host.processor => set_bus_arrangements(null_mut(), 0, outs.as_mut_ptr(), outs.len() as i32));
    assert_eq!(arrange(&mut [abi::MONO, abi::STEREO, abi::MONO]), Answer::NO);
    assert_eq!(arrange(&mut [abi::MONO]), Answer::NO);
    assert_eq!(arrange(&mut [abi::MONO, abi::MONO, abi::NO_SPEAKERS]), Answer::OK);
    assert_eq!(ask(|to| call!(host.processor => bus_arrangement(abi::OUTPUT, 2, to))), Some(abi::MONO));
    assert_eq!(arrange(&mut [abi::STEREO; 3]), Answer::OK);
    host.start(48000.0);
}
