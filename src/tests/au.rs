//! The AU interface. It talks to a stand-in for the Mac (`fake` below), so it can be tested on any OS

use super::host::{Crack, PLAN, Pen, Refuses, Trips};
use super::notes::fingers;
use super::*;
use crate::effect::GRID;
use crate::formats::{History, ReplaySwitch};
use crate::formats::au::abi::{self, Answer};
use crate::formats::au::mac::{Mac, Ref};
use crate::formats::au::make;
use crate::glue::PageInfo;
use crate::runtime::inspect::Inspector;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicPtr};
use crate::runtime::keys::Message;

// ---- The stand-in for the Mac --------------------------------------------------

/// Stand-ins for the functions of macOS. The names are the same as those of macOS
#[allow(non_snake_case, non_upper_case_globals)]
mod fake {
    use super::*;

    /// A stand-in for the objects of CoreFoundation
    pub enum Thing {
        Text(String),
        Data(Vec<u8>),
        Number(u32),
        List(Vec<Ref>),
        Table(Vec<(Ref, Ref)>),
    }
    struct Counted {
        count: Cell<usize>,
        thing: Thing,
    }
    thread_local! {
        pub static ALIVE: Cell<isize> = const { Cell::new(0) }; // the number of objects not yet released
        pub static LAST_BELL: Cell<*mut Source> = const { Cell::new(null_mut()) };
    }

    pub fn new(thing: Thing) -> Ref {
        ALIVE.set(ALIVE.get() + 1);
        Box::into_raw(Box::new(Counted { count: Cell::new(1), thing })).cast_const().cast()
    }
    // SAFETY (everything in this mod): what is passed was made by new() and is not yet released, or was prepared by the caller as the rules say
    pub fn thing<'a>(x: Ref) -> &'a Thing {
        assert!(!x.is_null());
        // SAFETY: as written above
        unsafe { &(*x.cast::<Counted>()).thing }
    }
    fn hold(x: Ref) -> Ref {
        // SAFETY: as written above
        let count = unsafe { &(*x.cast::<Counted>()).count };
        count.set(count.get() + 1);
        x
    }
    fn same(a: Ref, b: Ref) -> bool {
        matches!((thing(a), thing(b)), (Thing::Text(a), Thing::Text(b)) if a == b)
    }

    pub unsafe extern "C" fn CFRelease(x: Ref) {
        // SAFETY: as written above. The same holds inside every unsafe of this mod
        let counted = unsafe { &*x.cast::<Counted>() };
        counted.count.set(counted.count.get() - 1);
        if counted.count.get() == 0 {
            ALIVE.set(ALIVE.get() - 1);
            // SAFETY: the same
            let gone = unsafe { Box::from_raw(x.cast::<Counted>().cast_mut()) };
            let inside: Vec<Ref> = match &gone.thing {
                Thing::List(list) => list.clone(),
                Thing::Table(rows) => rows.iter().flat_map(|row| [row.0, row.1]).collect(),
                _ => Vec::new(),
            };
            // SAFETY: the same
            inside.into_iter().for_each(|x| unsafe { CFRelease(x) });
        }
    }
    pub unsafe extern "C" fn CFGetTypeID(x: Ref) -> usize {
        match thing(x) {
            Thing::Text(_) => 7,
            Thing::Data(_) => 20,
            Thing::Number(_) => 22,
            Thing::List(_) => 19,
            Thing::Table(_) => 18,
        }
    }
    pub unsafe extern "C" fn CFStringGetTypeID() -> usize { 7 }
    pub unsafe extern "C" fn CFDataGetTypeID() -> usize { 20 }
    pub unsafe extern "C" fn CFNumberGetTypeID() -> usize { 22 }
    pub unsafe extern "C" fn CFDictionaryGetTypeID() -> usize { 18 }

    unsafe fn bytes<'a>(at: *const u8, n: isize) -> &'a [u8] {
        // SAFETY: the same
        unsafe { std::slice::from_raw_parts(at, n as usize) }
    }
    pub unsafe extern "C" fn CFStringCreateWithBytes(_: Ref, at: *const u8, n: isize, code: u32, _: u8) -> Ref {
        assert_eq!(code, 0x0800_0100);
        // SAFETY: the same
        new(Thing::Text(std::str::from_utf8(unsafe { bytes(at, n) }).unwrap().into()))
    }
    pub unsafe extern "C" fn CFStringGetLength(x: Ref) -> isize {
        let Thing::Text(text) = thing(x) else { panic!() };
        text.encode_utf16().count() as isize
    }
    pub unsafe extern "C" fn CFStringGetMaximumSizeForEncoding(n: isize, _: u32) -> isize { 3 * n }
    pub unsafe extern "C" fn CFStringGetCString(x: Ref, to: *mut c_char, room: isize, _: u32) -> u8 {
        let Thing::Text(text) = thing(x) else { panic!() };
        if text.len() as isize >= room {
            return 0;
        }
        // SAFETY: the same
        unsafe {
            to.cast::<u8>().copy_from_nonoverlapping(text.as_ptr(), text.len());
            to.add(text.len()).write(0);
        }
        1
    }
    pub unsafe extern "C" fn CFDataCreate(_: Ref, at: *const u8, n: isize) -> Ref {
        // SAFETY: the same
        new(Thing::Data(unsafe { bytes(at, n) }.to_vec()))
    }
    pub unsafe extern "C" fn CFDataGetBytePtr(x: Ref) -> *const u8 {
        let Thing::Data(data) = thing(x) else { panic!() };
        data.as_ptr()
    }
    pub unsafe extern "C" fn CFDataGetLength(x: Ref) -> isize {
        let Thing::Data(data) = thing(x) else { panic!() };
        data.len() as isize
    }
    pub unsafe extern "C" fn CFNumberCreate(_: Ref, kind: isize, at: *const c_void) -> Ref {
        assert_eq!(kind, 3);
        // SAFETY: the same
        new(Thing::Number(unsafe { at.cast::<u32>().read() }))
    }
    pub unsafe extern "C" fn CFNumberGetValue(x: Ref, kind: isize, to: *mut c_void) -> u8 {
        let (Thing::Number(number), 3) = (thing(x), kind) else { panic!() };
        // SAFETY: the same
        unsafe { to.cast::<u32>().write(*number) };
        1
    }
    pub unsafe extern "C" fn CFArrayCreate(_: Ref, at: *const Ref, n: isize, calls: *const c_void) -> Ref {
        assert_eq!(calls, (&raw const kCFTypeArrayCallBacks).cast());
        // SAFETY: the same
        new(Thing::List(unsafe { std::slice::from_raw_parts(at, n as usize) }.iter().map(|x| hold(*x)).collect()))
    }
    pub unsafe extern "C" fn CFDictionaryCreate(_: Ref, keys: *const Ref, values: *const Ref, n: isize, a: *const c_void, b: *const c_void) -> Ref {
        assert_eq!([a, b], [(&raw const kCFTypeDictionaryKeyCallBacks).cast(), (&raw const kCFTypeDictionaryValueCallBacks).cast()]);
        // SAFETY: the same
        let (keys, values) = unsafe { (std::slice::from_raw_parts(keys, n as usize), std::slice::from_raw_parts(values, n as usize)) };
        new(Thing::Table(keys.iter().zip(values).map(|(k, v)| (hold(*k), hold(*v))).collect()))
    }
    pub unsafe extern "C" fn CFDictionaryGetValue(x: Ref, key: Ref) -> Ref {
        let Thing::Table(rows) = thing(x) else { panic!() };
        rows.iter().find(|row| same(row.0, key)).map_or(null(), |row| row.1)
    }

    pub unsafe extern "C" fn AudioUnitRender(unit: *mut c_void, flags: *mut u32, time: *const abi::Time, bus: u32, frames: u32, to: *mut abi::Buffers) -> Answer {
        // SAFETY: the same
        unsafe { (Handle::of(unit).render)(Handle::of(unit).plugin, flags, time, bus, frames, to) }
    }
    pub unsafe extern "C" fn AudioUnitGetProperty(unit: *mut c_void, id: u32, scope: u32, element: u32, to: *mut c_void, size: *mut u32) -> Answer {
        // SAFETY: the same
        unsafe { (Handle::of(unit).get)(Handle::of(unit).plugin, id, scope, element, to, size) }
    }
    pub unsafe extern "C" fn AUEventListenerNotify(from: *mut c_void, object: *mut c_void, e: *const abi::Event) -> Answer {
        assert!(from.is_null() && object.is_null());
        // SAFETY: the same
        let e = unsafe { e.read() };
        assert_eq!((e.scope, e.element), (abi::GLOBAL, 0));
        Handle::of(e.instance).log.lock().unwrap().push(Heard::Param(e.kind, e.param));
        Answer::OK
    }

    /// A stand-in for the bell that calls the main thread
    pub struct Source {
        pub waiting: AtomicUsize,
        pub canceled: AtomicBool,
        context: AtomicPtr<c_void>,
        answer: Cell<Option<unsafe extern "C" fn(*mut c_void)>>,
        forget: Cell<Option<unsafe extern "C" fn(*mut c_void)>>,
        ready: Cell<bool>,
    }
    impl Source {
        /// The main thread became free
        pub fn answer(&self) {
            assert!(self.ready.get());
            if self.waiting.swap(0, Ordering::Relaxed) > 0 && !self.canceled.load(Ordering::Relaxed) {
                // SAFETY: the same
                unsafe { self.answer.get().unwrap()(self.context.load(Ordering::Relaxed)) };
            }
        }
    }
    fn source<'a>(x: *mut c_void) -> &'a Source {
        // SAFETY: the same
        unsafe { &*x.cast::<Source>() }
    }
    pub unsafe extern "C" fn dispatch_source_create(kind: *const c_void, _: usize, _: usize, queue: *const c_void) -> *mut c_void {
        assert_eq!([kind, queue], [(&raw const _dispatch_source_type_data_add).cast(), (&raw const _dispatch_main_q).cast()]);
        ALIVE.set(ALIVE.get() + 1);
        let new = Source {
            waiting: AtomicUsize::new(0), canceled: AtomicBool::new(false), context: AtomicPtr::new(null_mut()), answer: Cell::new(None),
            forget: Cell::new(None), ready: Cell::new(false),
        };
        LAST_BELL.set(Box::into_raw(Box::new(new)));
        LAST_BELL.get().cast()
    }
    pub unsafe extern "C" fn dispatch_source_set_event_handler_f(x: *mut c_void, answer: unsafe extern "C" fn(*mut c_void)) { source(x).answer.set(Some(answer)); }
    pub unsafe extern "C" fn dispatch_source_merge_data(x: *mut c_void, n: usize) { source(x).waiting.fetch_add(n, Ordering::Relaxed); }
    pub unsafe extern "C" fn dispatch_source_cancel(x: *mut c_void) { source(x).canceled.store(true, Ordering::Relaxed); }
    pub unsafe extern "C" fn dispatch_set_context(x: *mut c_void, to: *mut c_void) { source(x).context.store(to, Ordering::Relaxed); }
    pub unsafe extern "C" fn dispatch_set_finalizer_f(x: *mut c_void, forget: unsafe extern "C" fn(*mut c_void)) { source(x).forget.set(Some(forget)); }
    pub unsafe extern "C" fn dispatch_resume(x: *mut c_void) { source(x).ready.set(true); }
    pub unsafe extern "C" fn dispatch_release(x: *mut c_void) {
        ALIVE.set(ALIVE.get() - 1);
        // SAFETY: the same
        unsafe {
            source(x).forget.get().unwrap()(source(x).context.load(Ordering::Relaxed));
            drop(Box::from_raw(x.cast::<Source>()));
        }
    }

    pub static kCFTypeArrayCallBacks: u8 = 1;
    pub static kCFTypeDictionaryKeyCallBacks: u8 = 2;
    pub static kCFTypeDictionaryValueCallBacks: u8 = 3;
    pub static _dispatch_main_q: u8 = 4;
    pub static _dispatch_source_type_data_add: u8 = 5;

    macro_rules! named {
        ($wanted:expr, $($function:ident)*; $($place:ident)*) => {
            match $wanted {
                $(stringify!($function) => $function as *const () as *mut c_void,)*
                $(stringify!($place) => (&raw const $place).cast_mut().cast(),)*
                name => panic!("{name} is not prepared"),
            }
        };
    }
    pub fn find(name: &CStr) -> *mut c_void {
        named!(name.to_str().unwrap(),
            CFRelease CFGetTypeID CFStringGetTypeID CFDataGetTypeID CFNumberGetTypeID CFDictionaryGetTypeID CFStringCreateWithBytes CFStringGetLength
            CFStringGetMaximumSizeForEncoding CFStringGetCString CFDataCreate CFDataGetBytePtr CFDataGetLength CFNumberCreate CFNumberGetValue CFArrayCreate
            CFDictionaryCreate CFDictionaryGetValue AudioUnitRender AudioUnitGetProperty AUEventListenerNotify dispatch_source_create
            dispatch_source_set_event_handler_f dispatch_source_merge_data dispatch_source_cancel dispatch_set_context dispatch_set_finalizer_f dispatch_resume
            dispatch_release;
            kCFTypeArrayCallBacks kCFTypeDictionaryKeyCallBacks kCFTypeDictionaryValueCallBacks _dispatch_main_q _dispatch_source_type_data_add)
    }
}
use fake::{ALIVE, Thing};

pub(super) fn mac() -> &'static Mac {
    static MAC: OnceLock<Mac> = OnceLock::new();
    // SAFETY: find() returns the function of that name, or the place of the value
    MAC.get_or_init(|| unsafe { Mac::new(fake::find) }.unwrap())
}
fn text(x: &str) -> Ref {
    fake::new(Thing::Text(x.into()))
}
fn release(x: Ref) {
    // SAFETY: releases what was received, once only
    unsafe { fake::CFRelease(x) };
}
/// Reads the text received, and releases it
fn read(x: Ref) -> String {
    let Thing::Text(text) = fake::thing(x) else { panic!("not text") };
    let text = text.clone();
    release(x);
    text
}

// ---- The host ------------------------------------------------------------------

/// A notice that reached the host
#[derive(Clone, Copy, Debug, PartialEq)]
enum Heard {
    Param(u32, u32),         // kind, knob
    Property(u32, u32, u32), // property, scope, element
}

/// One AU as seen from the side of the host
struct Handle {
    plugin: *mut c_void,
    get: abi::GetProperty,
    render: abi::Render,
    log: Mutex<Vec<Heard>>,
}
impl Handle {
    fn of<'a>(unit: *mut c_void) -> &'a Handle {
        // SAFETY: Host made it, and it lives until Host is gone
        unsafe { &*unit.cast::<Handle>() }
    }
}

/// Gets the function of a number
fn method<F: Copy>(plugin: *mut c_void, selector: i16) -> F {
    // SAFETY: plugin is what the entry returned. The shape of the function of each number is as the rules say
    unsafe {
        let at = ((*plugin.cast::<abi::Interface>()).lookup)(selector);
        assert!(!at.is_null(), "there is no function number {selector}");
        std::mem::transmute_copy(&at)
    }
}
macro_rules! call {
    ($host:expr, $kind:ident $selector:ident ($($arg:expr),*)) => {{
        let plugin = $host.handle().plugin;
        // SAFETY: everything passed lives until the call is over
        unsafe { method::<abi::$kind>(plugin, abi::$selector)(plugin $(, $arg)*) }
    }};
}

/// How the sound of the input is handed over
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Copy,
    Lend,         // rewrites it to point to its own place
    Short(usize), // writes this much less, and says that it is shorter
    LendShort,
    Fail(i32),
}
/// The side that hands over the sound of the input
struct Feed {
    audio: [Cell<*const Audio>; 4],
    at: Cell<usize>,
    way: Cell<Way>,
    pulls: Cell<usize>,
}
unsafe extern "C" fn feed(user: *mut c_void, _: *mut u32, time: *const abi::Time, bus: u32, frames: u32, to: *mut abi::Buffers) -> Answer {
    // SAFETY: user is the Feed of Host. The rest is what the AU passed as the rules say
    unsafe {
        let me = &*user.cast::<Feed>();
        me.pulls.set(me.pulls.get() + 1);
        assert_eq!((*time).sample, me.at.get() as f64);
        if let Way::Fail(why) = me.way.get() {
            return Answer(why);
        }
        let list = std::slice::from_raw_parts_mut((&raw mut (*to).list).cast::<abi::Buffer>(), (*to).count as usize);
        for (c, b) in list.iter_mut().enumerate() {
            assert_eq!((b.channels, b.bytes), (1, frames * 4));
            let from = (&(*me.audio[bus as usize].get()).0)[c][me.at.get()..].as_ptr();
            match me.way.get() {
                Way::Lend | Way::LendShort => b.data = from.cast_mut().cast(),
                Way::Short(by) => b.data.cast::<f32>().copy_from_nonoverlapping(from, frames as usize - by),
                _ => b.data.cast::<f32>().copy_from_nonoverlapping(from, frames as usize),
            }
            match me.way.get() {
                Way::Short(by) => b.bytes -= 4 * by as u32,
                Way::LendShort => b.bytes -= 4,
                _ => {}
            }
        }
    }
    Answer::OK
}
unsafe extern "C" fn hear(user: *mut c_void, instance: *mut c_void, id: u32, scope: u32, element: u32) {
    assert_eq!(user, instance);
    Handle::of(instance).log.lock().unwrap().push(Heard::Property(id, scope, element));
}

/// The part used from the main thread. It can be used while sound is being processed too. Not used after Host is gone
#[derive(Clone, Copy)]
struct Face(*const Handle);
// SAFETY: apart from processing sound, it may be called from any thread
unsafe impl Send for Face {}
impl Face {
    fn handle(&self) -> &Handle {
        // SAFETY: it lives until Host is gone
        unsafe { &*self.0 }
    }
    fn instance(&self) -> *mut c_void {
        self.0.cast_mut().cast()
    }
    fn info(&self, id: u32, scope: u32, element: u32) -> Result<(u32, bool), Answer> {
        let (mut size, mut writable) = (99, 9);
        let answer = call!(self, GetPropertyInfo GET_PROPERTY_INFO(id, scope, element, &mut size, &mut writable));
        if answer == Answer::OK { Ok((size, writable != 0)) } else { Err(answer) }
    }
    /// Reads a property into a place the size of `T`
    fn get<T: Copy>(&self, id: u32, scope: u32, element: u32) -> Result<T, Answer> {
        let mut x = std::mem::MaybeUninit::<T>::zeroed();
        // SAFETY: the types used in the tests may be all 0
        self.ask(id, scope, element, unsafe { x.assume_init_mut() })?;
        // SAFETY: the same
        Ok(unsafe { x.assume_init() })
    }
    /// Puts in a question and receives the answer
    fn ask<T: Copy>(&self, id: u32, scope: u32, element: u32, x: &mut T) -> Result<(), Answer> {
        let mut size = size_of::<T>() as u32;
        let answer = call!(self, GetProperty GET_PROPERTY(id, scope, element, std::ptr::from_mut(x).cast(), &mut size));
        if answer != Answer::OK {
            assert_eq!(size, 0);
            return Err(answer);
        }
        assert_eq!(size as usize, size_of::<T>(), "the size of {id}");
        Ok(())
    }
    fn global<T: Copy>(&self, id: u32) -> T {
        self.get(id, abi::GLOBAL, 0).unwrap()
    }
    fn list<T: Copy>(&self, id: u32) -> Vec<T> {
        let mut size = self.info(id, abi::GLOBAL, 0).unwrap().0;
        let mut list = Vec::<T>::with_capacity(size as usize / size_of::<T>());
        assert_eq!(call!(self, GetProperty GET_PROPERTY(id, abi::GLOBAL, 0, list.as_mut_ptr().cast(), &mut size)), Answer::OK);
        // SAFETY: size bytes were written
        unsafe { list.set_len(size as usize / size_of::<T>()) };
        list
    }
    fn set<T>(&self, id: u32, scope: u32, element: u32, x: &T) -> Answer {
        call!(self, SetProperty SET_PROPERTY(id, scope, element, std::ptr::from_ref(x).cast(), size_of::<T>() as u32))
    }
    fn erase(&self, id: u32, scope: u32, element: u32) -> Answer {
        call!(self, SetProperty SET_PROPERTY(id, scope, element, null(), 0))
    }
    fn value(&self, param: u32) -> f32 {
        let mut x = -1.0;
        assert_eq!(call!(self, GetParameter GET_PARAMETER(param, abi::GLOBAL, 0, &mut x)), Answer::OK);
        x
    }
    fn turn(&self, param: u32, x: f64, time: usize) -> Answer {
        call!(self, SetParameter SET_PARAMETER(param, abi::GLOBAL, 0, x as f32, time as u32))
    }
    fn schedule(&self, events: &[abi::ParamEvent]) -> Answer {
        call!(self, Schedule SCHEDULE(events.as_ptr(), events.len() as u32))
    }
    fn start(&self) -> Answer {
        call!(self, Start INITIALIZE())
    }
    fn stop(&self) {
        assert_eq!(call!(self, Start UNINITIALIZE()), Answer::OK);
    }
    fn save(&self) -> Ref {
        self.global(abi::CLASS_INFO)
    }
    fn load(&self, table: Ref) -> Answer {
        self.set(abi::CLASS_INFO, abi::GLOBAL, 0, &table)
    }
    /// The part of the saved data that is the same in every format
    fn data(&self) -> Vec<u8> {
        let table = self.save();
        let key = text("data");
        // SAFETY: both are alive
        let Thing::Data(data) = fake::thing(unsafe { fake::CFDictionaryGetValue(table, key) }) else { panic!() };
        let data = data.clone();
        release(key);
        release(table);
        data
    }
    fn listen(&self, ids: &[u32]) {
        for id in ids {
            assert_eq!(call!(self, AddListener ADD_LISTENER(*id, hear, self.instance())), Answer::OK);
        }
    }
    fn heard(&self) -> Vec<Heard> {
        std::mem::take(&mut *self.handle().log.lock().unwrap())
    }
}

struct Host {
    face: Face,
    handle: *mut Handle,
    bell: *mut fake::Source,
    feed: Box<Feed>,
    failures: usize,
    silent: bool, // whether the last block had the silence flag
    alive: isize,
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
    assert_eq!(host.start(), Answer::OK);
    move |input, events, cut| drop(host.play(input, events, cut))
}
fn host<E: Effect>(settings: &[(u32, f64)]) -> Host {
    let host = Host::new(Product::of::<E>(), settings);
    assert_eq!(host.start(), Answer::OK);
    host
}
fn side_host<E: Effect>() -> Host {
    Host::new(product_of::<E>(&SIDE_INFO), &[])
}
const PORTS: [(u32, u32); 3] = [(abi::INPUT, 0), (abi::INPUT, 1), (abi::OUTPUT, 0)];

impl Host {
    /// Makes it, sets it to stereo at 48 kHz and connects the function that hands over the input. Does not start it yet
    fn new(product: Product, settings: &[(u32, f64)]) -> Host {
        let alive = ALIVE.get();
        let plugin = make(product, Some(mac()));
        assert!(!plugin.is_null());
        let handle = Handle { plugin, get: method(plugin, abi::GET_PROPERTY), render: method(plugin, abi::RENDER), log: Mutex::default() };
        let handle = Box::into_raw(Box::new(handle));
        // SAFETY: plugin was made just now
        unsafe { assert_eq!(((*plugin.cast::<abi::Interface>()).open)(plugin, handle.cast()), Answer::OK) };
        let feed = Feed { audio: [const { Cell::new(null()) }; 4], at: Cell::new(0), way: Cell::new(Way::Copy), pulls: Cell::new(0) };
        let mut host = Host { face: Face(handle), handle, bell: fake::LAST_BELL.get(), feed: Box::new(feed), failures: 0, silent: false, alive };
        host.format(48000.0, 2);
        assert_eq!(host.set(abi::MAX_FRAMES, abi::GLOBAL, 0, &4096_u32), Answer::OK);
        if host.info(abi::STREAM_FORMAT, abi::INPUT, 0).is_ok() {
            host.connect(0);
        }
        for &(param, x) in settings {
            assert_eq!(host.turn(param, x, 0), Answer::OK);
        }
        host
    }
    fn format(&self, rate: f64, channels: u32) {
        for (scope, element) in PORTS.into_iter().filter(|port| self.info(abi::STREAM_FORMAT, port.0, port.1).is_ok()) {
            assert_eq!(self.set(abi::STREAM_FORMAT, scope, element, &abi::Format::usual(rate, channels)), Answer::OK);
        }
    }
    fn connect(&mut self, bus: u32) {
        let from = abi::Callback { pull: Some(feed), user: (&raw mut *self.feed).cast() };
        assert_eq!(self.set(abi::SET_RENDER_CALLBACK, abi::INPUT, bus, &from), Answer::OK);
    }
    /// The main thread became free
    fn rest(&self) {
        // SAFETY: it lives until the AU is gone
        unsafe { &*self.bell }.answer();
    }

    /// Renders one block from `at` of the input. Where `to` is null, it is left to the AU
    fn block(&mut self, at: usize, frames: usize, to: &mut [*mut f32; 2]) -> Answer {
        self.feed.at.set(at);
        let list = to.map(|x| abi::Buffer { channels: 1, bytes: 4 * frames as u32, data: x.cast() });
        let mut buffers = abi::Buffers { count: 2, list };
        let answer = self.raw_block(at, frames, (&raw mut buffers).cast());
        *to = buffers.list.map(|b| b.data.cast());
        answer
    }
    fn raw_block(&mut self, at: usize, frames: usize, to: *mut abi::Buffers) -> Answer {
        self.bus_block(0, at, frames, to)
    }
    fn bus_block(&mut self, bus: u32, at: usize, frames: usize, to: *mut abi::Buffers) -> Answer {
        let time = abi::Time { sample: at as f64, host: 0, scale: 1.0, word_clock: 0, smpte: [0; 6], flags: abi::HAS_SAMPLE, reserved: 0 };
        let mut flags = if self.silent { 0 } else { abi::IS_SILENCE }; // the opposite of the last answer is put in, to make sure that it gets written
        let _guard = NoMemory::new();
        let answer = call!(self, Render RENDER(&mut flags, &time, bus, frames as u32, to));
        self.silent = flags & abi::IS_SILENCE != 0;
        self.failures += usize::from(answer != Answer::OK);
        answer
    }
    fn run(&mut self, input: &Audio) -> Audio {
        self.play(input, &[], 64)
    }
    /// The same as `Rig::play()`
    fn play(&mut self, input: &Audio, events: &[Event], cut: isize) -> Audio {
        self.feed.audio[0].set(input);
        let (mut dice, mut out) = (Dice(cut.unsigned_abs() as u64), Audio::new(input.len()));
        let (mut at, mut events) = (0, events.iter().peekable());
        while at < input.len() {
            let frames = (input.len() - at).min(if cut > 0 { cut as usize } else { dice.below(200) });
            while let Some(&(when, param, x)) = events.next_if(|e| e.0 < at + frames) {
                // There are 2 ways to deliver a change with a time
                let time = when - at;
                let answer = if when % 2 == 0 { self.turn(param, x, time) } else { self.schedule(&[jump(param, x, time)]) };
                assert_eq!(answer, Answer::OK);
            }
            self.block(at, frames, &mut out.0.each_mut().map(|c| c[at..].as_mut_ptr()));
            at += frames;
        }
        out
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let plugin = self.handle().plugin;
        // SAFETY: for both, what was made is released once only
        unsafe {
            assert_eq!(((*plugin.cast::<abi::Interface>()).close)(plugin), Answer::OK);
            drop(Box::from_raw(self.handle));
        }
        if !std::thread::panicking() {
            assert_eq!(self.failures, 0, "some blocks failed to process");
            assert_eq!(ALIVE.get(), self.alive, "something was not released");
        }
    }
}

fn jump(param: u32, x: f64, time: usize) -> abi::ParamEvent {
    let values = abi::EventValues { jump: abi::Jump { time: time as u32, value: x as f32 } };
    abi::ParamEvent { scope: abi::GLOBAL, element: 0, param, kind: abi::IMMEDIATE, values }
}
fn line(param: u32, start: i32, frames: u32, from: f32, to: f32) -> abi::ParamEvent {
    let values = abi::EventValues { ramp: abi::Ramp { start, frames, from, to } };
    abi::ParamEvent { scope: abi::GLOBAL, element: 0, param, kind: abi::RAMPED, values }
}
/// The values of AU are 32 bits, so what it is compared with is sent the same values too
fn narrow(events: Vec<Event>) -> Vec<Event> {
    events.into_iter().map(|(at, param, x)| (at, param, f64::from(x as f32))).collect()
}

const ALL_KNOBS: [u32; 8] = [BYPASS, MIX, OUTPUT, AUTO, DELTA, GAIN, LEVEL, MODE];

// ---- Sound ---------------------------------------------------------------------

#[test]
fn au_is_bit_for_bit_the_same_as_clap_wherever_it_is_cut() {
    let (input, events) = (Audio::noise(20000), narrow(moves(20000, 200, &ALL_KNOBS, 62)));
    let clap = rig::<Echo>(&[]).play(&input, &events, 1024);
    for cut in [1, 7, 32, 37, 64, 1024, -1, -2] {
        assert_eq!(host::<Echo>(&[]).play(&input, &events, cut).differs_at(&clap), None, "{cut} at a time");
    }
}

#[test]
fn au_mono_sounds_the_same() {
    let input = Audio::noise(6400);
    let clap = Rig::new(Product::of::<Echo>(), &[], 44100.0, 1).run(&input);
    let mut host = Host::new(Product::of::<Echo>(), &[]);
    host.format(44100.0, 1);
    assert_eq!(host.start(), Answer::OK);
    host.feed.audio[0].set(&input);
    let mut out = Audio::new(6400);
    for at in (0..6400).step_by(64) {
        host.feed.at.set(at);
        let mut to = abi::Buffers { count: 1, list: [abi::Buffer { channels: 1, bytes: 256, data: out.0[0][at..].as_mut_ptr().cast() }] };
        assert_eq!(host.raw_block(at, 64, &mut to), Answer::OK);
    }
    assert_eq!(out.0[0], clap.0[0]);
}

#[test]
fn au_same_sound_however_input_is_passed_and_output_is_placed() {
    let input = Audio::noise(6400);
    let usual = host::<Echo>(&[]).run(&input);
    let mut lent = host::<Echo>(&[]);
    lent.feed.way.set(Way::Lend);
    assert_eq!(lent.run(&input).differs_at(&usual), None);
    // When the place for the output is left to it, it lends its own place
    for way in [Way::Copy, Way::Lend] {
        let mut host = host::<Echo>(&[]);
        host.feed.way.set(way);
        host.feed.audio[0].set(&input);
        for at in (0..6400).step_by(64) {
            let mut to = [null_mut(); 2];
            assert_eq!(host.block(at, 64, &mut to), Answer::OK);
            for c in 0..2 {
                // SAFETY: the AU lends it until the next render
                assert_eq!(unsafe { std::slice::from_raw_parts(to[c], 64) }, &usual.0[c][at..at + 64]);
            }
        }
        assert_eq!(input, Audio::noise(6400)); // it does not write to the place of the side that lent it
    }
    // Writes to the same place as the input
    let (mut host, mut both) = (host::<Echo>(&[]), input.clone());
    host.feed.way.set(Way::Lend);
    host.feed.audio[0].set(&raw const both);
    for at in (0..6400).step_by(64) {
        let mut to = both.0.each_mut().map(|c| c[at..].as_mut_ptr());
        assert_eq!(host.block(at, 64, &mut to), Answer::OK);
    }
    assert_eq!(both.differs_at(&usual), None);
}

#[test]
fn au_short_input_is_filled_with_silence() {
    let input = Audio::noise(640);
    let good = Audio::make(640, |c, i| if i % 64 < 54 { input.0[c][i].into() } else { 0.0 });
    let mut host = host::<Gain>(&[]);
    host.run(&input); // leaves the previous sound in the buffer
    host.feed.way.set(Way::Short(10));
    assert_eq!(host.run(&input).differs_at(&good), None);
    host.feed.way.set(Way::LendShort); // what is missing cannot be cleared in a place that is not its own
    assert_eq!(host.run(&input), Audio::new(640));
}

#[test]
fn au_input_that_cannot_be_had_gives_silence_and_the_reason() {
    let mut host = host::<Gain>(&[]);
    host.feed.way.set(Way::Fail(-1234));
    assert_eq!(host.run(&Audio::noise(64)), Audio::new(64));
    assert!(host.silent);
    assert_eq!([(); 2].map(|_| host.global::<i32>(abi::LAST_RENDER_ERROR)), [-1234, 0]); // it is cleared when read
    host.erase(abi::SET_RENDER_CALLBACK, abi::INPUT, 0);
    host.run(&Audio::noise(64));
    assert_eq!(host.global::<i32>(abi::LAST_RENDER_ERROR), Answer::NO_CONNECTION.0);
    assert_eq!(std::mem::take(&mut host.failures), 2);
    host.feed.way.set(Way::Copy);
    host.connect(0);
    assert_eq!(host.run(&Audio::noise(64)), Audio::noise(64));
}

#[test]
fn au_render_during_a_restart_passes_as_silence() {
    /// Renders once more in the middle of a render. Like a call in the middle of a restart, it is not let in
    unsafe extern "C" fn again(user: *mut c_void, flags: *mut u32, time: *const abi::Time, _: u32, _: u32, _: *mut abi::Buffers) -> Answer {
        // SAFETY: user is what is passed below. The rest is valid and passed by the AU
        let ((face, seen), flags) = unsafe { (&*user.cast::<(Face, Cell<usize>)>(), *flags) };
        if flags & abi::PRE_RENDER != 0 {
            let mut out = Audio::make(64, |_, _| 1.0);
            let list = out.0.each_mut().map(|c| abi::Buffer { channels: 1, bytes: 256, data: c.as_mut_ptr().cast() });
            let (mut to, mut flags) = (abi::Buffers { count: 2, list }, 0);
            assert_eq!(call!(face, Render RENDER(&mut flags, time, 0, 64, (&raw mut to).cast())), Answer::OK);
            assert_eq!((&out, flags), (&Audio::new(64), abi::IS_SILENCE));
            let mut nowhere = abi::Buffers { count: 2, list: list.map(|b| abi::Buffer { data: null_mut(), ..b }) };
            assert_eq!(call!(face, Render RENDER(&mut flags, time, 0, 64, (&raw mut nowhere).cast())), Answer::NOT_NOW); // there is no place it can lend
            seen.set(seen.get() + 1);
        }
        Answer::OK
    }
    let mut host = host::<Gain>(&[]);
    let user = (host.face, Cell::new(0));
    let to = (&raw const user).cast_mut().cast::<c_void>();
    assert_eq!(call!(host, ChangeNotify ADD_NOTIFY(again, to)), Answer::OK);
    let input = Audio::noise(64);
    host.feed.audio[0].set(&input);
    host.feed.at.set(0);
    let mut out = Audio::new(64);
    let list = out.0.each_mut().map(|c| abi::Buffer { channels: 1, bytes: 256, data: c.as_mut_ptr().cast() });
    let mut both = abi::Buffers { count: 2, list };
    let time = abi::Time { sample: 0.0, host: 0, scale: 1.0, word_clock: 0, smpte: [0; 6], flags: 0, reserved: 0 };
    assert_eq!(call!(host, Render RENDER(null_mut(), &time, 0, 64, (&raw mut both).cast())), Answer::OK);
    assert_eq!((out, user.1.get()), (input.clone(), 1)); // the outer render is not affected
    assert_eq!(call!(host, ChangeNotify REMOVE_NOTIFY(again, to)), Answer::OK);
    assert_eq!(host.run(&input), input);
}

#[test]
fn au_failure_is_told_in_the_notice_after_the_render() {
    unsafe extern "C" fn notify(user: *mut c_void, flags: *mut u32, _: *const abi::Time, _: u32, _: u32, _: *mut abi::Buffers) -> Answer {
        // SAFETY: user is the list passed below. flags is valid and passed by the AU
        let (seen, flags) = unsafe { (&*user.cast::<Cell<Vec<u32>>>(), *flags) };
        seen.set([seen.take(), vec![flags & !abi::IS_SILENCE]].concat());
        Answer::OK
    }
    let (host, seen) = (host::<Gain>(&[]), Cell::new(Vec::<u32>::new()));
    assert_eq!(call!(host, ChangeNotify ADD_NOTIFY(notify, (&raw const seen).cast_mut().cast())), Answer::OK);
    let input = Audio::noise(64);
    host.feed.audio[0].set(&input);
    let draw = |way| {
        host.feed.way.set(way);
        let mut out = Audio::new(64);
        let list = out.0.each_mut().map(|c| abi::Buffer { channels: 1, bytes: 256, data: c.as_mut_ptr().cast() });
        let mut to = abi::Buffers { count: 2, list };
        let time = abi::Time { sample: 0.0, host: 0, scale: 1.0, word_clock: 0, smpte: [0; 6], flags: 0, reserved: 0 };
        call!(host, Render RENDER(null_mut(), &time, 0, 64, (&raw mut to).cast()))
    };
    assert_eq!((draw(Way::Copy), draw(Way::Fail(-1))), (Answer::OK, Answer(-1)));
    assert_eq!(seen.take(), [abi::PRE_RENDER, abi::POST_RENDER, abi::PRE_RENDER, abi::POST_RENDER | abi::RENDER_FAILED]);
}

#[test]
fn au_strange_renders_are_refused() {
    let mut host = Host::new(Product::of::<Gain>(), &[]);
    let input = Audio::noise(4096);
    host.feed.audio[0].set(&input);
    let mut out = Audio::new(8192);
    let mut to = out.0.each_mut().map(|c| c.as_mut_ptr());
    assert_eq!(host.block(0, 64, &mut to), Answer::NOT_STARTED);
    assert_eq!(host.start(), Answer::OK);
    assert_eq!(host.block(0, 4097, &mut to), Answer::TOO_MANY_FRAMES);
    assert_eq!(host.global::<i32>(abi::LAST_RENDER_ERROR), Answer::TOO_MANY_FRAMES.0);

    let mut buffers = |count, bytes| abi::Buffers { count, list: out.0.each_mut().map(|c| abi::Buffer { channels: 1, bytes, data: c.as_mut_ptr().cast() }) };
    let (mut one, mut small, mut large) = (buffers(1, 256), buffers(2, 255), buffers(2, 1000));
    assert_eq!(host.raw_block(0, 64, (&raw mut one).cast()), Answer::BAD_ARGUMENT);
    assert_eq!(host.raw_block(0, 64, (&raw mut small).cast()), Answer::BAD_ARGUMENT);
    assert_eq!(host.raw_block(0, 64, null_mut()), Answer::BAD_ARGUMENT);
    assert_eq!(host.raw_block(0, 64, (&raw mut large).cast()), Answer::OK);
    assert_eq!(large.list.map(|b| b.bytes), [256; 2]); // even when given a place that is too large, it tells the length it wrote
    let time: abi::Time = abi::Time { sample: 0.0, host: 0, scale: 1.0, word_clock: 0, smpte: [0; 6], flags: 0, reserved: 0 };
    let mut large = buffers(2, 256);
    assert_eq!(call!(host, Render RENDER(null_mut(), &time, 1, 64, (&raw mut large).cast())), Answer::INVALID_ELEMENT);
    assert_eq!(call!(host, Render RENDER(null_mut(), null(), 0, 64, (&raw mut large).cast())), Answer::BAD_ARGUMENT);
    assert_eq!(call!(host, Render RENDER(null_mut(), &time, 0, 64, (&raw mut large).cast())), Answer::OK); // flags may be missing
    host.failures = 0;
}

#[test]
fn au_silence_flag_is_on_while_resting_and_off_with_sound() {
    let mut host = host::<Echo>(&[]);
    host.run(&Audio::noise(64));
    assert!(!host.silent);
    host.run(&Audio::new(48000));
    assert!(host.silent);
    host.run(&Audio::noise(64));
    assert!(!host.silent);
}

#[test]
fn au_reset_is_bit_for_bit_the_same_as_a_new_instance() {
    let (mut host, input) = (host::<Echo>(&[(GAIN, 0.3)]), Audio::noise(3200));
    let first = host.run(&input);
    assert_eq!(call!(host, Reset RESET(abi::GLOBAL, 0)), Answer::OK);
    assert_eq!(host.run(&input).differs_at(&first), None);
    host.stop();
    assert_eq!(host.start(), Answer::OK);
    assert_eq!(host.run(&input).differs_at(&first), None);
}

#[test]
fn au_sidechain_tempo_and_position_reach_the_product() {
    unsafe extern "C" fn beat(user: *mut c_void, beat: *mut f64, tempo: *mut f64) -> Answer {
        // SAFETY: places prepared by the AU. user is the number passed below. The other 2 are the same
        unsafe { (*beat, *tempo) = (*user.cast::<f64>(), 90.0) };
        Answer::OK
    }
    unsafe extern "C" fn bar(user: *mut c_void, next: *mut u32, upper: *mut f32, lower: *mut u32, bar: *mut f64) -> Answer {
        // SAFETY: the same
        unsafe { (*next, *upper, *lower, *bar) = (0, 6.0, 8, *user.cast::<f64>() - 1.0) };
        Answer::OK
    }
    unsafe extern "C" fn playing(_: *mut c_void, playing: *mut u8, changed: *mut u8, sample: *mut f64, cycling: *mut u8, start: *mut f64, end: *mut f64) -> Answer {
        // SAFETY: the same
        unsafe { (*playing, *changed, *sample, *cycling, *start, *end) = (1, 0, 320.0, 0, 0.0, 0.0) };
        Answer::OK
    }
    let (input, key) = (Audio::noise(GRID), Audio::noise_of(GRID, 0.5, 2));
    let mut host = side_host::<Key>();
    assert_eq!(host.start(), Answer::OK);
    assert_eq!(host.run(&input), input);
    assert!(!CONNECTED.get()); // not there until it is connected
    assert_eq!(HEARD.get(), Some(Transport::default()));

    host.feed.audio[1].set(&key);
    host.connect(1);
    let mut at = 6.0;
    let song = abi::HostCallbacks { user: (&raw mut at).cast(), beat: Some(beat), bar: Some(bar), playing: Some(playing), recording: None };
    assert_eq!(host.set(abi::HOST_CALLBACKS, abi::GLOBAL, 0, &song), Answer::OK);
    let sum = Audio::make(GRID, |c, i| f64::from(input.0[c][i] + key.0[c][i]));
    assert_eq!(host.run(&input), sum);
    assert_eq!(HEARD.get(), Some(Transport { playing: true, tempo: 90.0, beat: 6.0, bar: 5.0, numerator: 6, denominator: 8 }));

    assert_eq!(host.erase(abi::HOST_CALLBACKS, abi::GLOBAL, 0), Answer::OK);
    assert_eq!(host.erase(abi::SET_RENDER_CALLBACK, abi::INPUT, 1), Answer::OK);
    assert_eq!(host.run(&input), input);
    assert_eq!(HEARD.get(), Some(Transport::default()));
    // An old host that passes the shorter form of the rules
    // SAFETY: the first 16 bytes of song
    assert_eq!(host.set(abi::HOST_CALLBACKS, abi::GLOBAL, 0, unsafe { &*(&raw const song).cast::<[usize; 2]>() }), Answer::OK);
    host.run(&input);
    assert_eq!(HEARD.get(), Some(Transport { tempo: 90.0, beat: 6.0, ..Transport::default() }));
}

#[test]
fn au_position_also_comes_from_hosts_that_tell_about_recording() {
    #[allow(clippy::too_many_arguments)] // as macOS defines it
    unsafe extern "C" fn recording(_: *mut c_void, playing: *mut u8, _: *mut u8, _: *mut u8, sample: *mut f64, _: *mut u8, _: *mut f64, _: *mut f64) -> Answer {
        // SAFETY: places prepared by the AU
        unsafe { (*playing, *sample) = (1, 0.0) };
        Answer::OK
    }
    let mut host = host::<Key>(&[]);
    let song = abi::HostCallbacks { user: null_mut(), beat: None, bar: None, playing: None, recording: Some(recording) };
    assert_eq!(host.set(abi::HOST_CALLBACKS, abi::GLOBAL, 0, &song), Answer::OK);
    host.run(&Audio::noise(64));
    assert_eq!(HEARD.get(), Some(Transport { playing: true, ..Transport::default() }));
}

#[test]
fn au_output_of_another_au_can_be_connected() {
    let input = Audio::noise(6400);
    let once = host::<Echo>(&[]).run(&input);
    let twice = host::<Echo>(&[]).run(&once);
    let (first, mut second) = (host::<Echo>(&[]), Host::new(Product::of::<Echo>(), &[]));
    second.format(44100.0, 1);
    let from = abi::Connection { from: first.instance(), from_bus: 0, to_bus: 0 };
    assert_eq!(second.set(abi::MAKE_CONNECTION, abi::INPUT, 0, &from), Answer::OK);
    assert_eq!(second.get(abi::STREAM_FORMAT, abi::INPUT, 0), Ok(abi::Format::usual(48000.0, 2))); // it follows what it is connected to
    assert_eq!(second.set(abi::STREAM_FORMAT, abi::OUTPUT, 0, &abi::Format::usual(48000.0, 2)), Answer::OK);
    assert_eq!(second.start(), Answer::OK);
    first.feed.audio[0].set(&input);
    let mut out = Audio::new(6400);
    for at in (0..6400).step_by(64) {
        first.feed.at.set(at);
        assert_eq!(second.block(at, 64, &mut out.0.each_mut().map(|c| c[at..].as_mut_ptr())), Answer::OK);
    }
    assert_eq!(out.differs_at(&twice), None);
    // Disconnects it
    assert_eq!(second.set(abi::MAKE_CONNECTION, abi::INPUT, 0, &abi::Connection { from: null_mut(), ..from }), Answer::OK);
    assert_eq!(second.block(0, 64, &mut out.0.each_mut().map(|c| c.as_mut_ptr())), Answer::NO_CONNECTION);
    second.failures = 0;
    drop(second);
}

#[test]
fn au_panic_in_the_dsp_gives_silence_and_an_error_until_a_restart() {
    let (mut trips, input, none) = (host::<Trips>(&[]), Audio::noise(64), Audio::new(64));
    assert_eq!(trips.run(&input), input);
    assert_eq!(trips.play(&input, &[(0, MODE, 1.0)], 64), none);
    trips.turn(MODE, 0.0, 0);
    trips.rest(); // even with the cause gone and the notices dealt with, it does not start by itself
    assert_eq!(trips.run(&input), none);
    assert_eq!(std::mem::take(&mut trips.failures), 2);
    assert_eq!(trips.global::<i32>(abi::LAST_RENDER_ERROR), -1);
    trips.stop();
    assert_eq!(trips.start(), Answer::OK);
    assert_eq!(trips.run(&input), input);
}

#[test]
fn au_broken_value_silences_the_rest_of_the_cell_then_restarts() {
    let input = Audio::noise(640);
    let good = Audio::make(640, |c, i| if (128..320).contains(&i) { 0.0 } else { f64::from(input.0[c][i] * 0.5) });
    assert_eq!(host::<Crack>(&[(LEVEL, 0.5)]).play(&input, &[(100, MODE, 1.0), (300, MODE, 0.0)], 64).differs_at(&good), None);
}

// ---- Movement of knobs ---------------------------------------------------------

/// Delivers the lines of `level` block by block
fn drawn(cut: usize, frames: usize, lines: &[(i32, u32, f32, f32)]) -> Audio {
    let mut host = host::<Scope>(&[]);
    let input = Audio::new(frames);
    host.feed.audio[0].set(&input);
    let mut out = Audio::new(frames);
    for at in (0..frames).step_by(cut) {
        let n = cut.min(frames - at);
        // As the rules say, every block it touches gets the same line, with times counted from the start of that block
        let now = lines.iter().filter(|x| x.0 < (at + n) as i32 && x.0 + x.1 as i32 > at as i32);
        let now: Vec<_> = now.flat_map(|&(start, frames, from, to)| [LEVEL, GAIN].map(|p| line(p, start - at as i32, frames, from, to))).collect();
        assert_eq!(host.schedule(&now), Answer::OK);
        assert_eq!(host.block(at, n, &mut out.0.each_mut().map(|c| c[at..].as_mut_ptr())), Answer::OK);
    }
    out
}

#[test]
fn au_knob_on_a_line_takes_the_value_of_the_line_at_each_cell() {
    let lines = [(100, 1000, 0.0, 1.0), (1100, 500, 1.0, 0.25)];
    let whole = drawn(3200, 3200, &lines);
    for head in (0..3200).step_by(GRID) {
        let x = head as f64;
        let good = if x < 100.0 { 0.0 } else if x < 1100.0 { (x - 100.0) / 1000.0 } else { 1.0 - 0.75 * ((x - 1100.0) / 500.0).min(1.0) };
        let end = whole.0[1][head + GRID - 1]; // reaches the target at the end of the cell
        assert!((f64::from(end) - good).abs() < 1e-6, "{head}: {end} (should be {good})");
    }
    for cut in [32, 37, 64, 512] {
        assert!(drawn(cut, 3200, &lines).worst_db(&whole) < -100.0, "{cut} at a time");
    }
}

#[test]
fn au_knob_with_smoothing_follows_a_line_one_grid_cell_late() {
    let line = |x: usize| 0.4 + 0.4 * (x as f64 / 9600.0);
    let out = drawn(480, 9600, &[(0, 9600, 0.4, 0.8)]);
    // Up to 3200 it is joining the jump from the first value
    for next in (3200..9600).step_by(GRID) {
        let (now, good) = (f64::from(out.0[0][next]), 72.0 * line(next - GRID) - 60.0); // dB
        assert!((now - good).abs() < 1e-4, "{next}: {now} dB (should be {good})");
    }
}

#[test]
fn au_knob_on_a_line_moves_the_same_whatever_the_block_length() {
    let mut dice = Dice(64);
    for song in 0..20 {
        let (mut lines, mut x, mut from) = (Vec::new(), 0, 0.5_f32);
        while x < 20000 {
            let most = [60, 900][dice.below(2)];
            let (frames, to) = (1 + dice.below(most) as u32, dice.below(1001) as f32 / 1000.0);
            lines.push((x, frames, from, to));
            (x, from) = (x + frames as i32, to);
        }
        // One block is 4096 at most
        let whole = drawn(4096, 20000, &lines);
        for cut in [32, 37, 100, 480, 1024] {
            let worst = drawn(cut, 20000, &lines).worst_db(&whole);
            assert!(worst < -90.0, "song {song}, {cut} at a time: {worst} dB");
        }
    }
}

#[test]
fn au_knob_with_steps_skips_the_steps_between_on_a_line() {
    let mut host = host::<Digits>(&[]);
    assert_eq!(host.schedule(&[line(MODE, 10, 200, 0.0, 2.0)]), Answer::OK);
    let out = host.play(&Audio::new(640), &[], 640);
    assert!(out.0[0][..224].iter().all(|x| *x == 0.0) && out.0[0][224..].iter().all(|x| *x == 2.0));
}

#[test]
fn au_changes_with_times_work_in_order_of_time_not_of_arrival() {
    let mut host = host::<Digits>(&[]);
    // 3 of them take effect at the start of the same cell (128). At the same time, the one that arrived later
    assert_eq!(host.schedule(&[jump(MODE, 1.0, 120), jump(MODE, 2.0, 120), jump(MODE, 0.0, 99), jump(MODE, 1.0, 300)]), Answer::OK);
    assert_eq!(host.value(MODE), 1.0); // the one that arrived last
    let out = host.play(&Audio::new(640), &[], 640);
    let good = Audio::make(640, |c, i| if c == 1 { out.0[1][i].into() } else if i < 128 { 0.0 } else if i < 320 { 2.0 } else { 1.0 });
    assert_eq!(out.differs_at(&good), None);
}

#[test]
fn au_overflowing_the_buffer_still_ends_at_the_last_value() {
    let mut host = host::<Scope>(&[]);
    for k in 0..1000 {
        assert_eq!(host.schedule(&[jump(LEVEL, f64::from(k) / 1000.0, 1 + k as usize / 10), line(GAIN, k, 50, 0.0, k as f32 / 1000.0)]), Answer::OK);
    }
    host.play(&Audio::new(4096), &[], 4096);
    assert_eq!([LEVEL, GAIN].map(|p| host.value(p)), [0.999, 0.999]);
    assert_eq!(host.play(&Audio::new(4096), &[], 64).0[1][4095], 0.999);
    // A knob with nothing in the buffer is not lost either
    let mut host = self::host::<Digits>(&[]);
    for k in 0..1000 {
        assert_eq!(host.turn(LEVEL, f64::from(k) / 1000.0, 1), Answer::OK);
    }
    assert_eq!(host.turn(MODE, 2.0, 5), Answer::OK);
    assert_eq!(host.run(&Audio::new(64)).0[0][63], 2.0);
}

#[test]
fn au_change_timed_beyond_the_block_is_not_lost() {
    let mut host = host::<Digits>(&[]);
    assert_eq!(host.turn(MODE, 2.0, 100_000), Answer::OK);
    host.run(&Audio::new(64));
    assert_eq!(host.run(&Audio::new(64)).0[0][63], 2.0);
}

#[test]
fn au_knob_moved_in_the_notice_before_a_render_works_in_that_block() {
    unsafe extern "C" fn notify(user: *mut c_void, flags: *mut u32, _: *const abi::Time, _: u32, frames: u32, to: *mut abi::Buffers) -> Answer {
        // SAFETY: user is the Face passed below. The rest is valid and passed by the AU
        let (face, flags, first) = unsafe { (*user.cast::<Face>(), *flags, (*to).list[0].data.cast::<f32>().read()) };
        if flags & abi::PRE_RENDER != 0 {
            assert_eq!(face.turn(MODE, 1.0, 0), Answer::OK);
            assert_eq!(face.schedule(&[jump(MODE, 2.0, 32)]), Answer::OK);
        } else {
            assert_eq!((flags & (abi::POST_RENDER | abi::RENDER_FAILED), frames, first), (abi::POST_RENDER, 64, 1.0));
            // Removes itself inside the notice
            assert_eq!(call!(face, ChangeNotify REMOVE_NOTIFY(notify, user)), Answer::OK);
        }
        Answer::OK
    }
    let (mut host, input) = (host::<Digits>(&[]), Audio::new(64));
    let mut face = host.face;
    let user = (&raw mut face).cast::<c_void>();
    assert_eq!(call!(host, ChangeNotify ADD_NOTIFY(notify, user)), Answer::OK);
    host.feed.audio[0].set(&input);
    let mut out = Audio::new(64);
    host.feed.at.set(0);
    let list = out.0.each_mut().map(|c| abi::Buffer { channels: 1, bytes: 256, data: c.as_mut_ptr().cast() });
    let mut to = abi::Buffers { count: 2, list };
    let time = abi::Time { sample: 0.0, host: 0, scale: 1.0, word_clock: 0, smpte: [0; 6], flags: 0, reserved: 0 };
    assert_eq!(call!(host, Render RENDER(null_mut(), &time, 0, 64, (&raw mut to).cast())), Answer::OK);
    assert!(out.0[0][..32].iter().all(|x| *x == 1.0) && out.0[0][32..].iter().all(|x| *x == 2.0));
    host.run(&input); // it is not called any more
}

#[test]
fn au_writing_back_a_value_as_read_keeps_the_fine_value() {
    let fine = rig::<Gain>(&[(GAIN, 0.123_456_789_012)]);
    let host = host::<Gain>(&[]);
    let table = saved(&fine.save(), &[]);
    assert_eq!(host.load(table), Answer::OK);
    let before = host.data();
    for p in INFO.params {
        assert_eq!(host.turn(p.n, host.value(p.n).into(), 0), Answer::OK);
    }
    assert_eq!(host.data(), before);
    release(table);
}

#[test]
fn au_writing_to_what_is_not_a_knob_is_refused() {
    let host = host::<Gain>(&[]);
    let set = |param, scope, element, x: f32| call!(host, SetParameter SET_PARAMETER(param, scope, element, x, 0));
    assert_eq!(set(99, abi::GLOBAL, 0, 0.0), Answer::INVALID_PARAMETER);
    assert_eq!(set(GAIN, abi::INPUT, 0, 0.0), Answer::INVALID_SCOPE);
    assert_eq!(set(GAIN, abi::GLOBAL, 1, 0.0), Answer::INVALID_ELEMENT);
    for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(set(GAIN, abi::GLOBAL, 0, x), Answer::INVALID_NUMBER);
        assert_eq!(host.schedule(&[line(GAIN, 0, 10, 0.0, x)]), Answer::INVALID_NUMBER);
    }
    assert_eq!(host.schedule(&[abi::ParamEvent { kind: 7, ..jump(GAIN, 0.0, 0) }]), Answer::BAD_ARGUMENT);
    assert_eq!(set(GAIN, abi::GLOBAL, 0, 5.0), Answer::OK);
    assert_eq!(host.value(GAIN), 1.0); // outside the range it is the end
    assert_eq!(call!(host, GetParameter GET_PARAMETER(GAIN, abi::GLOBAL, 0, null_mut())), Answer::BAD_ARGUMENT);
}

// ---- Properties ----------------------------------------------------------------

static PAGED: PluginInfo = PluginInfo { pages: &[PageInfo { name: "Tone", params: &[GAIN, LEVEL] }, PageInfo { name: "Setup", params: &[MODE] }], ..info(true) };

#[test]
fn au_knob_list_and_displayed_text() {
    let host = Host::new(product_of::<Gain>(&PAGED), &[(GAIN, 0.5)]);
    assert_eq!(host.list::<u32>(abi::PARAMETER_LIST), (1..=9).collect::<Vec<_>>());
    assert_eq!(host.info(abi::PARAMETER_LIST, abi::INPUT, 0), Ok((0, false)));
    let about = |param| {
        let x: abi::ParamInfo = host.get(abi::PARAMETER_INFO, abi::GLOBAL, param).unwrap();
        // SAFETY: there is a 0 at the end
        let name = unsafe { CStr::from_ptr(x.name.as_ptr()) }.to_str().unwrap().to_owned();
        assert_eq!(read(x.long_name), name);
        (name, x.unit, x.min, x.max, x.default, x.clump, x.flags & !(abi::READABLE | abi::WRITABLE | abi::HAS_LONG_NAME | abi::NAME_IS_YOURS | abi::HAS_STRINGS))
    };
    let smooth = abi::HIGH_RESOLUTION | abi::CAN_RAMP;
    assert_eq!(about(BYPASS), ("Bypass".into(), abi::BOOLEAN, 0.0, 1.0, 0.0, 0, 0));
    assert_eq!(about(MIX), ("Mix".into(), abi::GENERIC, 0.0, 1.0, 1.0, 0, smooth));
    assert_eq!(about(LEVEL), ("Level".into(), abi::GENERIC, 0.0, 1.0, 0.0, 1, smooth | abi::HAS_CLUMP));
    assert_eq!(about(MODE), ("Mode".into(), abi::INDEXED, 0.0, 2.0, 0.0, 2, abi::HAS_CLUMP));
    assert_eq!(about(SIZE), ("Size".into(), abi::INDEXED, 0.0, 1.0, 0.0, 0, abi::NOT_REALTIME));
    assert_eq!(host.get::<abi::ParamInfo>(abi::PARAMETER_INFO, abi::GLOBAL, 99).err(), Some(Answer::INVALID_PARAMETER));

    let show = |param, x: Option<f32>| {
        let mut ask = abi::StringFromValue { param, value: x.as_ref().map_or(null(), std::ptr::from_ref), text: null() };
        host.ask(abi::STRING_FROM_VALUE, abi::GLOBAL, 0, &mut ask).map(|()| read(ask.text))
    };
    assert_eq!(show(GAIN, Some(1.0)).unwrap(), "12.0 dB");
    assert_eq!(show(GAIN, None).unwrap(), "-24.0 dB"); // the value now
    assert_eq!(show(MODE, Some(1.0)).unwrap(), "B");
    assert_eq!(show(99, None), Err(Answer::INVALID_PARAMETER));
    let parse = |param, x: &str| {
        let mut ask = abi::ValueFromString { param, text: text(x), value: -1.0 };
        let answer = host.ask(abi::VALUE_FROM_STRING, abi::GLOBAL, 0, &mut ask);
        release(ask.text);
        answer.map(|()| ask.value)
    };
    assert_eq!(parse(GAIN, "-24 dB"), Ok(0.5));
    assert_eq!(parse(MODE, "C"), Ok(2.0));
    assert_eq!(parse(GAIN, "音"), Err(Answer::INVALID_VALUE));

    let steps: Ref = host.get(abi::VALUE_STRINGS, abi::GLOBAL, MODE).unwrap();
    let Thing::List(names) = fake::thing(steps) else { panic!() };
    let names: Vec<_> = names.iter().map(|x| if let Thing::Text(x) = fake::thing(*x) { x.as_str() } else { panic!() }).collect();
    assert_eq!(names, ["A", "B", "C"]);
    release(steps);
    assert_eq!(host.get::<Ref>(abi::VALUE_STRINGS, abi::GLOBAL, GAIN), Err(Answer::INVALID_PROPERTY));

    let clump = |id| {
        let mut ask = abi::NameOf { id, length: -1, name: null() };
        host.ask(abi::CLUMP_NAME, abi::GLOBAL, 0, &mut ask).map(|()| read(ask.name))
    };
    assert_eq!([1, 2].map(|id| clump(id).unwrap()), ["Tone", "Setup"]);
    assert_eq!([0, 3].map(clump), [Err(Answer::INVALID_VALUE), Err(Answer::INVALID_VALUE)]);
}

#[test]
fn au_knob_added_later_always_comes_last_in_the_list() {
    let mut params = params();
    params.swap(0, 8); // in volund.toml, what was added is sometimes written first
    let info = Box::leak(Box::new(PluginInfo { params: Box::leak(Box::new(params)), ..info(false) }));
    let host = Host::new(product_of::<Gain>(info), &[]);
    assert_eq!(host.list::<u32>(abi::PARAMETER_LIST), (1..=9).collect::<Vec<_>>());
}

/// What the receiving side releases
const TAKEN: &[u32] = &[
    abi::CLASS_INFO, abi::VALUE_STRINGS, abi::ELEMENT_NAME, abi::PRESENT_PRESET, abi::PARAMETER_INFO,
    #[cfg(target_os = "macos")]
    abi::COCOA_UI,
];

#[test]
fn au_property_size_is_right_and_a_small_place_gets_what_fits() {
    let host = Host::new(product_of::<Gain>(&PAGED), &[]);
    let mut found = BTreeMap::new();
    for id in (0..100).chain([abi::HISTORY, abi::REPLAY_SWITCH, abi::INSPECTOR]) {
        for (scope, element) in (0..10).flat_map(|scope| [0, 1, 2, MODE, 99].map(|element| (scope, element))) {
            let Ok((need, _)) = host.info(id, scope, element) else { continue };
            *found.entry(id).or_insert(0) += 1;
            let mut size = 0;
            assert_eq!(call!(host, GetProperty GET_PROPERTY(id, scope, element, null_mut(), &mut size)), Answer::OK);
            assert_eq!(size, need, "{id}");
            if need == 0 || [abi::STRING_FROM_VALUE, abi::VALUE_FROM_STRING, abi::CLUMP_NAME].contains(&id) {
                continue; // those that need a question
            }
            // A place that is too large, and one that is too small
            let get = |room: u32| {
                let (mut to, mut size) = ([0xAA_u8; 256], room);
                let answer = call!(host, GetProperty GET_PROPERTY(id, scope, element, to.as_mut_ptr().cast(), &mut size));
                assert!(to[room.min(need) as usize..].iter().all(|x| *x == 0xAA), "{id}: wrote outside the place");
                (answer, size, to)
            };
            let (answer, size, whole) = get(200);
            if answer != Answer::OK {
                assert_eq!(size, 0);
                assert!([abi::MAKE_CONNECTION, abi::SET_RENDER_CALLBACK].contains(&id), "{id}: {answer:?}");
                continue;
            }
            assert_eq!(size, need);
            let (answer, size, part) = get(need - 1);
            assert_eq!((answer, size), (Answer::OK, need - 1));
            #[cfg(target_os = "macos")]
            if id == abi::COCOA_UI {
                // The answer on how to make the window is where it is (an NSURL) and the name of the class. The name is released below
                let mac = crate::window::cocoa::Cocoa::here().unwrap();
                for x in [&whole, &part] {
                    let place = std::ptr::with_exposed_provenance_mut(usize::from_le_bytes(x[..8].try_into().unwrap()));
                    // SAFETY: the receiving side releases it once only
                    unsafe { crate::window::cocoa::send!(mac, place, c"release"; ()) };
                }
            }
            if TAKEN.contains(&id) {
                let at = if id == abi::PARAMETER_INFO { 72 } else { need as usize - 8 };
                let pointer = |x: &[u8; 256]| usize::from_le_bytes(x[at..at + 8].try_into().unwrap()) as Ref;
                release(pointer(&whole));
                let mut second = part;
                second[need as usize - 1] = if id == abi::PARAMETER_INFO { second[need as usize - 1] } else { whole[need as usize - 1] };
                release(pointer(&second)); // the top byte of an address is always 0
            }
        }
    }
    let known = [
        abi::CLASS_INFO, abi::MAKE_CONNECTION, abi::SAMPLE_RATE, abi::PARAMETER_LIST, abi::PARAMETER_INFO, abi::STREAM_FORMAT, abi::ELEMENT_COUNT, abi::LATENCY,
        abi::SUPPORTED_CHANNELS, abi::MAX_FRAMES, abi::VALUE_STRINGS, abi::TAIL_TIME, abi::BYPASS, abi::LAST_RENDER_ERROR, abi::SET_RENDER_CALLBACK,
        abi::HOST_CALLBACKS, abi::ELEMENT_NAME, abi::STRING_FROM_VALUE, abi::CLUMP_NAME, abi::PRESENT_PRESET, abi::OFFLINE_RENDER, abi::VALUE_FROM_STRING,
        abi::HISTORY, abi::REPLAY_SWITCH, abi::INSPECTOR,
    ];
    // The window is on macOS only
    #[cfg(target_os = "macos")]
    let known = [&known[..17], &[abi::COCOA_UI], &known[17..]].concat();
    assert_eq!(found.into_keys().collect::<Vec<_>>(), known);
    let mut size = 0;
    assert_eq!(call!(host, GetProperty GET_PROPERTY(abi::LATENCY, abi::GLOBAL, 0, (&raw mut size).cast(), null_mut())), Answer::BAD_ARGUMENT);
    assert_eq!(call!(host, GetProperty GET_PROPERTY(abi::LATENCY, abi::GLOBAL, 0, (&raw mut size).cast(), &mut size)), Answer::BAD_ARGUMENT);
    assert_eq!(host.info(abi::LATENCY, abi::INPUT, 0), Err(Answer::INVALID_SCOPE));
    assert_eq!(host.info(5, abi::INPUT, 0), Err(Answer::INVALID_PROPERTY));
    assert_eq!(host.info(abi::STREAM_FORMAT, abi::OUTPUT, 1), Err(Answer::INVALID_ELEMENT));
}

#[test]
fn au_element_counts_names_and_channels() {
    let host = side_host::<Gain>();
    let count = |scope| host.get::<u32>(abi::ELEMENT_COUNT, scope, 0);
    assert_eq!([0, 1, 2, 3, 4, 5].map(count), [Ok(1), Ok(2), Ok(1), Ok(0), Ok(0), Err(Answer::INVALID_SCOPE)]);
    let name = |(scope, element)| host.get::<Ref>(abi::ELEMENT_NAME, scope, element).map(read);
    assert_eq!(PORTS.map(|port| name(port).unwrap()), ["Input", "Sidechain", "Output"]);
    assert_eq!(name((abi::GLOBAL, 0)), Err(Answer::NOT_IN_USE));
    let pair = |n| abi::Channels { input: n, output: n };
    assert_eq!(host.list::<abi::Channels>(abi::SUPPORTED_CHANNELS), [pair(1), pair(2)]);
}

#[test]
fn au_format_must_be_the_standard_one_and_is_fixed_once_started() {
    let host = Host::new(Product::of::<Gain>(), &[]);
    host.listen(&[abi::STREAM_FORMAT, abi::SAMPLE_RATE, abi::MAX_FRAMES]);
    let usual = abi::Format::usual(96000.0, 2);
    let set = |f: abi::Format| host.set(abi::STREAM_FORMAT, abi::INPUT, 0, &f);
    let bad = [
        abi::Format { kind: abi::four(b"aac "), ..usual },
        abi::Format { flags: abi::IS_FLOAT | abi::IS_PACKED, frame_bytes: 8, packet_bytes: 8, ..usual }, // left and right take turns
        abi::Format { flags: usual.flags | abi::IS_BIG_ENDIAN, ..usual },
        abi::Format { flags: usual.flags & !abi::IS_FLOAT, ..usual },
        abi::Format { bits: 64, ..usual },
        abi::Format { channels: 0, ..usual },
        abi::Format { rate: 0.0, ..usual },
        abi::Format { rate: f64::NAN, ..usual },
        abi::Format { rate: f64::INFINITY, ..usual },
    ];
    for f in bad {
        assert_eq!(set(f), Answer::FORMAT_NOT_SUPPORTED, "{f:?}");
    }
    assert_eq!(host.heard(), []);
    assert_eq!(set(usual), Answer::OK);
    assert_eq!(set(abi::Format { flags: usual.flags & !abi::IS_SEPARATE, ..abi::Format::usual(96000.0, 1) }), Answer::OK); // with 1 channel the layout is the same
    let told = |id| Heard::Property(id, abi::INPUT, 0);
    assert_eq!(host.heard(), [told(abi::STREAM_FORMAT), told(abi::SAMPLE_RATE), told(abi::STREAM_FORMAT)]);
    assert_eq!(host.start(), Answer::FORMAT_NOT_SUPPORTED); // 1 for the input, 2 for the output
    assert_eq!(set(usual), Answer::OK);
    assert_eq!(host.set(abi::SAMPLE_RATE, abi::OUTPUT, 0, &96000.0), Answer::OK);
    assert_eq!(host.get(abi::STREAM_FORMAT, abi::GLOBAL, 0), Ok(usual)); // asked of the whole, it means the output
    assert_eq!(host.start(), Answer::OK);
    host.heard();

    assert_eq!(set(usual), Answer::OK); // the same one is allowed even after the start
    assert_eq!(set(abi::Format::usual(48000.0, 2)), Answer::NOT_WRITABLE);
    assert_eq!(host.set(abi::MAX_FRAMES, abi::GLOBAL, 0, &4096_u32), Answer::OK);
    assert_eq!(host.set(abi::MAX_FRAMES, abi::GLOBAL, 0, &512_u32), Answer::STARTED);
    assert_eq!(host.info(abi::STREAM_FORMAT, abi::INPUT, 0), Ok((40, false)));
    assert_eq!(host.heard(), []);
    host.stop();
    assert_eq!(host.set(abi::MAX_FRAMES, abi::GLOBAL, 0, &512_u32), Answer::OK);
    assert_eq!(host.heard(), [Heard::Property(abi::MAX_FRAMES, abi::GLOBAL, 0)]);
    assert_eq!(host.set(abi::LATENCY, abi::GLOBAL, 0, &0.0), Answer::NOT_WRITABLE);
    assert_eq!(host.set(5, abi::GLOBAL, 0, &0.0), Answer::INVALID_PROPERTY);
    assert_eq!(host.set(abi::STREAM_FORMAT, abi::INPUT, 0, &1_u32), Answer::INVALID_VALUE); // too short
    assert_eq!(call!(host, SetProperty SET_PROPERTY(abi::MAX_FRAMES, abi::GLOBAL, 0, null(), 4)), Answer::BAD_ARGUMENT);
}

#[test]
fn au_block_too_long_for_memory_is_answered_with_cannot_start() {
    let host = Host::new(Product::of::<Gain>(), &[]);
    assert_eq!(host.set(abi::MAX_FRAMES, abi::GLOBAL, 0, &u32::MAX), Answer::OK);
    let answer = host.start(); // some OSes assign nothing until it is touched, so it may start. It is enough that it does not crash
    assert!([Answer::OK, Answer::NOT_STARTABLE].contains(&answer));
}

#[test]
fn au_bypass_property_is_the_same_as_the_knob() {
    let mut host = host::<Gain>(&[(GAIN, 0.5)]);
    host.listen(&[abi::BYPASS]);
    let input = Audio::noise(6400);
    assert_ne!(host.run(&input), input);
    assert_eq!(host.global::<u32>(abi::BYPASS), 0);
    assert_eq!(host.set(abi::BYPASS, abi::GLOBAL, 0, &1_u32), Answer::OK);
    assert_eq!(host.heard(), [Heard::Param(abi::VALUE_CHANGE, BYPASS), Heard::Property(abi::BYPASS, abi::GLOBAL, 0)]);
    assert_eq!((host.global::<u32>(abi::BYPASS), host.value(BYPASS)), (1, 1.0));
    host.run(&input);
    assert_eq!(host.run(&input), input);
    host.turn(BYPASS, 0.0, 0);
    assert_eq!(host.global::<u32>(abi::BYPASS), 0);
}

#[test]
fn au_tail_is_in_seconds_without_latency_and_changes_are_told() {
    let mut host = host::<Echo>(&[]);
    host.listen(&[abi::TAIL_TIME, abi::LATENCY]);
    assert!((host.global::<f64>(abi::TAIL_TIME) - 0.016).abs() < 1e-9);
    host.run(&Audio::new(64));
    host.rest();
    assert_eq!(host.heard(), []);
    assert_eq!(super::au::host::<Hum>(&[]).global::<f64>(abi::TAIL_TIME), 3600.0); // goes on forever
    let late = super::au::host::<Late>(&[]);
    assert_eq!((late.global::<f64>(abi::LATENCY), late.global::<f64>(abi::TAIL_TIME)), (100.0 / 48000.0, 0.0));
}

// ---- Saving --------------------------------------------------------------------

/// Builds the saved data a host holds, looking only at the specification. `change` is where it differs from the proper one
fn saved(data: &[u8], change: &[(&str, Option<Thing>)]) -> Ref {
    let number = |x: &[u8]| Thing::Number(abi::four(x));
    let mut rows = BTreeMap::from([
        ("version", Thing::Number(0)), ("type", number(b"aufx")), ("subtype", number(b"Unit")), ("manufacturer", number(b"Exmp")),
        ("data", Thing::Data(data.to_vec())), ("name", Thing::Text("My sound".into())),
    ]);
    for (key, value) in change {
        match value {
            None => rows.remove(key),
            Some(Thing::Number(x)) => rows.insert(key, Thing::Number(*x)),
            Some(Thing::Text(x)) => rows.insert(key, Thing::Text(x.clone())),
            Some(_) => panic!(),
        };
    }
    fake::new(Thing::Table(rows.into_iter().map(|(key, value)| (text(key), fake::new(value))).collect()))
}

#[test]
fn au_state_is_the_same_as_clap_inside_the_prescribed_table() {
    let clap = rig::<Gain>(&[(GAIN, 0.5), (MODE, 2.0)]);
    let host = host::<Gain>(&[]);
    host.listen(&[abi::PRESENT_PRESET]);
    let table = saved(&clap.save(), &[]);
    assert_eq!(host.load(table), Answer::OK);
    release(table);
    assert_eq!(host.heard(), [Heard::Property(abi::PRESENT_PRESET, abi::GLOBAL, 0)]);
    assert_eq!([host.value(GAIN), host.value(MODE)], [0.5, 2.0]);
    assert_eq!(host.data(), clap.save());
    let preset: abi::Preset = host.global(abi::PRESENT_PRESET);
    assert_eq!((preset.number, read(preset.name)), (-1, "My sound".into()));

    let table = host.save();
    let Thing::Table(rows) = fake::thing(table) else { panic!() };
    let mut rows: Vec<_> = rows.iter().map(|(key, value)| match (fake::thing(*key), fake::thing(*value)) {
        (Thing::Text(key), Thing::Number(x)) => format!("{key} {x:x}"),
        (Thing::Text(key), Thing::Text(x)) => format!("{key} {x}"),
        (Thing::Text(key), Thing::Data(_)) => key.clone(),
        _ => panic!(),
    }).collect();
    rows.sort();
    assert_eq!(rows, ["data", "manufacturer 45786d70", "name My sound", "subtype 556e6974", "type 61756678", "version 0"]);
    release(table);
}

#[test]
fn au_state_broken_or_of_another_product_changes_no_settings() {
    let host = host::<Gain>(&[(GAIN, 0.3)]);
    let (good, before) = (rig::<Gain>(&[(GAIN, 0.5)]).save(), host.data());
    let refuse = |table: Ref| {
        assert_eq!(host.load(table), Answer::INVALID_VALUE);
        release(table);
        assert_eq!(host.data(), before);
    };
    for (key, wrong) in [
        ("version", None), ("version", Some(Thing::Number(1))), ("subtype", Some(Thing::Number(5))), ("subtype", None), ("manufacturer", Some(Thing::Number(5))),
        ("data", None), ("data", Some(Thing::Text("音".into()))), ("part", Some(Thing::Number(0))),
    ] {
        refuse(saved(&good, &[(key, wrong)]));
    }
    refuse(saved(&good[..good.len() - 1], &[]));
    refuse(saved(b"", &[]));
    refuse(text("not a table"));
    assert_eq!(host.load(null()), Answer::INVALID_VALUE);
    let nameless = saved(&good, &[("name", None), ("type", Some(Thing::Number(abi::four(b"aumf"))))]);
    assert_eq!(host.load(nameless), Answer::OK);
    release(nameless);
    assert_eq!(read(host.global::<abi::Preset>(abi::PRESENT_PRESET).name), "Untitled");
}

#[test]
fn au_knob_moved_before_loading_does_not_override_the_load() {
    let mut host = host::<Scope>(&[]);
    let table = saved(&rig::<Scope>(&[(LEVEL, 0.75)]).save(), &[]);
    host.turn(LEVEL, 0.25, 0);
    host.turn(LEVEL, 0.3, 10);
    assert_eq!(host.load(table), Answer::OK);
    release(table);
    host.turn(GAIN, 0.5, 0); // even if another knob moves, what was forgotten does not come back
    assert_eq!(host.run(&Audio::new(6400)).0[1][6399], 0.75);
    assert_eq!(host.value(LEVEL), 0.75);
}

#[test]
fn au_preset_name_is_kept_but_there_are_no_factory_presets() {
    let host = host::<Gain>(&[]);
    let mine = abi::Preset { number: -1, name: text("Mine") };
    assert_eq!(host.set(abi::PRESENT_PRESET, abi::GLOBAL, 0, &mine), Answer::OK);
    assert_eq!(host.set(abi::PRESENT_PRESET, abi::GLOBAL, 0, &abi::Preset { number: 0, ..mine }), Answer::INVALID_VALUE);
    assert_eq!(host.set(abi::PRESENT_PRESET, abi::GLOBAL, 0, &abi::Preset { number: -1, name: null() }), Answer::INVALID_VALUE);
    release(mine.name);
    let now: abi::Preset = host.global(abi::PRESENT_PRESET);
    assert_eq!((now.number, read(now.name)), (-1, "Mine".into()));
}

// ---- Requests to the host ------------------------------------------------------

#[test]
fn au_knob_needing_a_restart_restarts_on_main_and_tells_latency() {
    let mut host = host::<Late>(&[]);
    host.listen(&[abi::LATENCY]);
    let input = Audio::noise(3200);
    host.run(&input);
    assert_eq!(host.turn(SIZE, 1.0, 0), Answer::OK);
    assert_eq!(host.global::<f64>(abi::LATENCY), 100.0 / 48000.0); // it still plays as before
    host.run(&input);
    assert_eq!(host.heard(), []);
    host.rest();
    assert_eq!(host.heard(), [Heard::Property(abi::LATENCY, abi::GLOBAL, 0)]);
    assert_eq!(host.global::<f64>(abi::LATENCY), 1000.0 / 48000.0);
    assert_eq!(host.run(&input).differs_at(&input.late(1000)), None);
    host.rest(); // it does not restart twice
    assert_eq!(host.heard(), []);
    assert_eq!(host.turn(SIZE, 0.0, 0), Answer::OK); // the next request arrives too
    host.rest();
    assert_eq!(host.heard(), [Heard::Property(abi::LATENCY, abi::GLOBAL, 0)]);
}

#[test]
fn au_restart_from_an_offline_mark_or_a_load_is_done_on_the_spot() {
    let mut host = host::<Late>(&[]);
    host.listen(&[abi::LATENCY, abi::OFFLINE_RENDER]);
    let starts = || host.face.global::<*const Inspector>(abi::INSPECTOR);
    assert!(!starts().is_null());
    assert_eq!(host.set(abi::OFFLINE_RENDER, abi::GLOBAL, 0, &1_u32), Answer::OK);
    assert_eq!(host.global::<u32>(abi::OFFLINE_RENDER), 1);
    let table = saved(&rig::<Late>(&[(SIZE, 1.0)]).save(), &[]);
    assert_eq!(host.load(table), Answer::OK);
    release(table);
    assert_eq!(host.heard(), [Heard::Property(abi::OFFLINE_RENDER, abi::GLOBAL, 0), Heard::Property(abi::LATENCY, abi::GLOBAL, 0)]);
    let input = Audio::noise(3200);
    assert_eq!(host.run(&input).differs_at(&input.late(1000)), None); // it does not wait for the main thread to be free
}

#[test]
fn au_value_the_product_decides_reaches_the_host_once_from_main() {
    PLAN.set(vec![(1, 0.25), (9, 0.5), (20, 0.75)]);
    let mut host = host::<Pen>(&[]);
    host.run(&Audio::new(6400));
    assert_eq!(host.heard(), []); // it is not told from the audio thread
    assert_eq!([host.value(LEVEL), host.value(MODE)], [0.75, 2.0]);
    host.rest();
    let gesture = |param| [abi::BEGIN_GESTURE, abi::VALUE_CHANGE, abi::END_GESTURE].map(|kind| Heard::Param(kind, param));
    assert_eq!(host.heard(), [gesture(LEVEL), gesture(MODE)].concat());
    host.run(&Audio::new(64));
    host.rest();
    assert_eq!(host.heard(), []);
}

#[test]
fn au_listener_may_remove_itself_and_hears_nothing_after_that() {
    unsafe extern "C" fn once(user: *mut c_void, _: *mut c_void, id: u32, _: u32, _: u32) {
        // SAFETY: user is the Face passed below
        let face = unsafe { *user.cast::<Face>() };
        face.handle().log.lock().unwrap().push(Heard::Property(id, 9, 9));
        assert_eq!(call!(face, RemoveListener REMOVE_LISTENER(id, once)), Answer::OK);
    }
    let host = host::<Gain>(&[]);
    let mut face = host.face;
    assert_eq!(call!(host, AddListener ADD_LISTENER(abi::BYPASS, once, (&raw mut face).cast())), Answer::OK);
    host.listen(&[abi::BYPASS]);
    host.set(abi::BYPASS, abi::GLOBAL, 0, &1_u32);
    let (param, told) = (Heard::Param(abi::VALUE_CHANGE, BYPASS), Heard::Property(abi::BYPASS, abi::GLOBAL, 0));
    assert_eq!(host.heard(), [param, Heard::Property(abi::BYPASS, 9, 9), told]);
    // Trying to remove it with something other than what it was added with does not remove it
    assert_eq!(call!(host, AddListener REMOVE_LISTENER_WITH_USER(abi::BYPASS, hear, null_mut())), Answer::OK);
    host.set(abi::BYPASS, abi::GLOBAL, 0, &0_u32);
    assert_eq!(host.heard(), [param, told]);
    assert_eq!(call!(host, AddListener REMOVE_LISTENER_WITH_USER(abi::BYPASS, hear, host.instance())), Answer::OK);
    host.set(abi::BYPASS, abi::GLOBAL, 0, &1_u32);
    assert_eq!(host.heard(), [param]);
}

// ---- Making and closing --------------------------------------------------------

#[test]
fn au_null_when_it_cannot_be_made_and_for_missing_functions() {
    let alive = ALIVE.get();
    assert!(make(Product::of::<Refuses>(), Some(mac())).is_null());
    assert!(make(Product::of::<Gain>(), None).is_null()); // a Mac without a function it needs
    // SAFETY: the answer that it was not found
    assert!(unsafe { Mac::new(|name| if name == c"CFDataCreate" { null_mut() } else { fake::find(name) }) }.is_none());
    assert_eq!(ALIVE.get(), alive);
    let host = host::<Gain>(&[]);
    // SAFETY: it lives until host is gone
    let lookup = unsafe { (*host.handle().plugin.cast::<abi::Interface>()).lookup };
    for selector in [0, 0x13, 0x14, 0x15, 0x101, -1] {
        // SAFETY: the same
        assert!(unsafe { lookup(selector) }.is_null(), "{selector}");
    }
}

#[test]
fn au_closing_while_the_bell_is_ringing_does_not_crash() {
    let mut host = host::<Late>(&[]);
    host.turn(SIZE, 1.0, 0);
    host.run(&Audio::new(64));
    // SAFETY: it lives until the AU is gone
    assert!(unsafe { &*host.bell }.waiting.load(Ordering::Relaxed) > 0);
    drop(host); // still started, with a request left
}

#[test]
fn au_state_and_knobs_on_the_main_thread_while_sound_is_processed() {
    let states = [rig::<Late>(&[(GAIN, 0.2)]).save(), rig::<Late>(&[(MIX, 0.2), (MODE, 2.0), (SIZE, 1.0)]).save()];
    let tables = states.map(|state| saved(&state, &[]));
    let mut host = host::<Late>(&[]);
    host.listen(&[abi::LATENCY, abi::PRESENT_PRESET]);
    let (face, stop, rounds) = (host.face, AtomicBool::new(false), AtomicUsize::new(0));
    // SAFETY: it lives until the AU is gone
    let bell = unsafe { &*host.bell };
    let user = AtomicPtr::new((&raw mut *host.feed).cast::<c_void>());
    struct Sent<'a>(&'a mut Host);
    // SAFETY: from here on only this thread uses it
    unsafe impl Send for Sent<'_> {}
    let sent = Sent(&mut host);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let sent = sent;
            let input = Audio::bursts(4800, 900, 900, 64);
            let events = moves(4800, 100, &[BYPASS, MIX, AUTO, GAIN, MODE, SIZE], 65);
            while !stop.load(Ordering::Relaxed) {
                sent.0.play(&input, &events, -1);
                rounds.fetch_add(1, Ordering::Relaxed);
            }
        });
        let mut k = 0;
        while k < 200 || rounds.load(Ordering::Relaxed) < 5 {
            assert_eq!(face.load(tables[k % 2]), Answer::OK);
            assert!(!face.data().is_empty());
            let param = 1 + k as u32 % SIZE;
            assert_eq!(face.turn(param, (k % 11) as f64 / 10.0, k % 3), Answer::OK);
            let from = abi::Callback { pull: Some(feed), user: user.load(Ordering::Relaxed) };
            assert_eq!(face.set(abi::SET_RENDER_CALLBACK, abi::INPUT, 0, &from), Answer::OK);
            assert_eq!(face.erase(abi::HOST_CALLBACKS, abi::GLOBAL, 0), Answer::OK);
            call!(face, Reset RESET(abi::GLOBAL, 0));
            assert!(face.global::<f64>(abi::LATENCY) > 0.0);
            bell.answer();
            k += 1;
        }
        stop.store(true, Ordering::Relaxed);
    });
    assert!(host.heard().contains(&Heard::Property(abi::LATENCY, abi::GLOBAL, 0)));
    drop(host);
    tables.into_iter().for_each(release);
}

#[test]
fn au_audio_thread_neither_allocates_nor_frees_memory() {
    let mut host = host::<Echo>(&[]);
    let (input, events) = (Audio::bursts(48000, 900, 3000, 66), moves(48000, 50, &ALL_KNOBS, 67));
    let before = alloc::calls();
    host.play(&input, &events, -3);
    assert_eq!(alloc::calls(), before);
}

// ---- Notes ---------------------------------------------------------------------

fn synth() -> Host {
    Host::new(product_of::<notes::Chimes>(&notes::SYNTH), &[])
}
/// The bytes just as they arrive
fn midi(message: Message) -> [u32; 3] {
    let seven = |x: f32| (x * 127.0).round() as u32;
    match message {
        Message::On { key, force, .. } => [0x90, key.into(), seven(force)],
        Message::Off { key, force, .. } => [0x80, key.unwrap().into(), seven(force)],
        Message::Pedal { to, .. } => [0xb0, 64, to.into()],
        Message::Bend { to: x, .. } => {
            let x = 8192 + (x * 8192.0) as i32;
            [0xe0, x as u32 & 127, x as u32 >> 7]
        }
        Message::Wheel { channel, to } => [0xb0 | u32::from(channel), 1, seven(to)],
        Message::Cut { .. } => [0xb0, 120, 0],
        Message::Calm { .. } => [0xb0, 121, 0],
        Message::Select { .. } | Message::Lean { .. } | Message::Move { .. } | Message::Set { .. } => unreachable!(),
    }
}
fn strike(face: Face, message: Message, time: usize) -> Answer {
    let [status, a, b] = midi(message);
    call!(face, Midi MIDI(status, a, b, time as u32))
}

/// What a product sends arrives at the host as MIDI, at the same times whatever the blocks
#[test]
fn au_notes_are_sent() {
    unsafe extern "C" fn hear(user: *mut c_void, time: *const abi::Time, output: u32, list: *const abi::Packets) -> Answer {
        assert!(!time.is_null() && output == 0);
        // SAFETY: user is the list passed below, and the packets follow each other the way macOS prescribes
        unsafe {
            let all = &mut *user.cast::<Vec<(usize, Message)>>();
            let mut from = list.cast::<u8>().add(4);
            for _ in 0..list.cast::<u32>().read() {
                let (time, length) = (from.cast::<u64>().read_unaligned(), from.add(8).cast::<u16>().read_unaligned() as usize);
                let bytes: [u8; 3] = std::array::from_fn(|i| if i < length { from.add(10 + i).read() } else { 0 });
                assert_eq!(length, if bytes[0] >> 4 == 13 { 2 } else { 3 });
                all.push((time as usize, Message::from_midi(bytes).unwrap()));
                from = from.add(10 + length);
                if cfg!(target_arch = "aarch64") {
                    from = from.add(from.align_offset(4));
                }
            }
        }
        Answer::OK
    }
    // MIDI has 7 bits for how hard a key was pressed
    let whole: Vec<_> = notes::sending::plain_run().into_iter().map(|(time, message)| (time, Message::from_midi(message.to_midi().unwrap()).unwrap())).collect();
    for length in [1, 64, 511, 4096] {
        let mut host = Host::new(product_of::<notes::sending::Runner>(&notes::sending::RUNNING), &[]);
        let mut all: Vec<(usize, Message)> = Vec::with_capacity(4096);
        let listener = abi::MidiListener { hear: Some(hear), user: (&raw mut all).cast() };
        assert_eq!(host.set(abi::MIDI_LISTENER, abi::GLOBAL, 0, &listener), Answer::OK);
        assert_eq!(host.start(), Answer::OK);
        let mut out = Audio::noise(notes::sending::FRAMES);
        for at in (0..notes::sending::FRAMES).step_by(length) {
            let (frames, first) = (length.min(notes::sending::FRAMES - at), all.len());
            for (when, message) in notes::SONG.iter().filter(|x| (at..at + frames).contains(&x.0)) {
                assert_eq!(strike(host.face, *message, when - at), Answer::OK);
            }
            host.block(at, frames, &mut out.0.each_mut().map(|c| c[at..].as_mut_ptr()));
            all[first..].iter_mut().for_each(|x| x.0 += at);
        }
        assert_eq!(all, whole, "{length}");
        assert!(out.is_quiet(0..out.len()), "this bus never has any sound");
    }
}

#[test]
fn au_notes_arrive() {
    let whole = notes::plain_song();
    for length in [1, 64, 511, 4096] {
        let mut host = synth();
        assert_eq!(host.start(), Answer::OK);
        let mut out = Audio::new(whole.len());
        for at in (0..whole.len()).step_by(length) {
            let frames = length.min(whole.len() - at);
            for (when, message) in notes::SONG.iter().filter(|x| (at..at + frames).contains(&x.0)) {
                assert_eq!(strike(host.face, *message, when - at), Answer::OK);
            }
            host.block(at, frames, &mut out.0.each_mut().map(|c| c[at..].as_mut_ptr()));
        }
        assert_eq!(notes::first_difference(&out.0[0], &whole), None, "{length}");
        assert_eq!(host.feed.pulls.get(), 0);
    }
}

/// What a finger does to a single note, in the bytes of MIDI
#[test]
fn au_every_note_has_a_pitch_of_its_own() {
    let whole = fingers::plain();
    for length in [64, 511, 4096] {
        let mut host = Host::new(product_of::<fingers::Bows>(&fingers::BOWED), &[]);
        assert_eq!(host.start(), Answer::OK);
        let mut out = Audio::new(whole.len());
        for at in (0..whole.len()).step_by(length) {
            let frames = length.min(whole.len() - at);
            for (when, data) in fingers::bytes().iter().filter(|x| (at..at + frames).contains(&x.0)) {
                let [status, a, b] = data.map(u32::from);
                assert_eq!(call!(host.face, Midi MIDI(status, a, b, (when - at) as u32)), Answer::OK);
            }
            host.block(at, frames, &mut out.0.each_mut().map(|c| c[at..].as_mut_ptr()));
        }
        assert_eq!(notes::first_difference(&out.0[0], &whole), None, "{length}");
    }
}

#[test]
fn au_instrument_interface() {
    let host = synth();
    assert_eq!([abi::INPUT, abi::OUTPUT].map(|scope| host.get::<u32>(abi::ELEMENT_COUNT, scope, 0)), [Ok(0), Ok(1)]);
    assert_eq!(host.global::<u32>(abi::INSTRUMENT_COUNT), 0);
    let channels: Vec<abi::Channels> = host.list(abi::SUPPORTED_CHANNELS);
    assert!(!channels.is_empty() && channels.iter().all(|x| x.input == 0 && x.output > 0));
    assert_eq!(strike(host.face, Message::Bend { channel: 0, to: 0.0 }, 0), Answer::NOT_STARTED);
    assert_eq!(host.start(), Answer::OK);
    // Program changes and long messages
    assert_eq!(call!(host, Midi MIDI(0xc0, 5, 0, 0)), Answer::OK);
    assert_eq!(call!(host, MidiLong MIDI_LONG([0xf0_u8, 0xf7].as_ptr(), 2)), Answer::OK);

    // A product that takes no notes has no entry for them
    let plain = self::host::<Gain>(&[]);
    let lookup = |selector| {
        // SAFETY: what the entry returned
        unsafe { ((*plain.handle().plugin.cast::<abi::Interface>()).lookup)(selector) }
    };
    assert!(lookup(abi::MIDI).is_null() && lookup(abi::MIDI_LONG).is_null() && !lookup(abi::RENDER).is_null());
    assert_eq!(plain.get::<u32>(abi::INSTRUMENT_COUNT, abi::GLOBAL, 0), Err(Answer::INVALID_PROPERTY));
}

/// Even when played from another thread, as by an on-screen keyboard, no note is left sounding
#[test]
fn au_notes_played_from_another_thread_are_not_left_sounding() {
    let mut host = synth();
    assert_eq!(host.start(), Answer::OK);
    let (face, ended) = (host.face, &AtomicBool::new(false));
    let frames = 256;
    let mut out = Audio::new(frames);
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let face = face; // takes the whole thing along, not only the pointer inside
            for i in 0..20_000 {
                let key = 40 + (i % 40) as u8;
                strike(face, Message::On { channel: 0, key, force: 1.0, id: -1 }, 0);
                strike(face, Message::Off { channel: Some(0), key: Some(key), force: 0.0 }, 0);
            }
            ended.store(true, Ordering::Release);
        });
        while !ended.load(Ordering::Acquire) {
            host.block(0, frames, &mut out.0.each_mut().map(|c| c.as_mut_ptr()));
        }
    });
    for _ in 0..200 {
        host.block(0, frames, &mut out.0.each_mut().map(|c| c.as_mut_ptr()));
    }
    assert!(host.silent && out.0[0].iter().all(|x| *x == 0.0));
}

/// When more arrive than the buffer holds, some may not be played, but none is left sounding
#[test]
fn au_note_overflow_releases_every_note() {
    let mut host = synth();
    assert_eq!(host.start(), Answer::OK);
    let mut out = Audio::new(512);
    strike(host.face, Message::sustain(0, true), 0);
    for i in 0..1500 {
        strike(host.face, Message::On { channel: (i / 128) as u8, key: (i % 128) as u8, force: 1.0, id: -1 }, 0);
    }
    for _ in 0..100 {
        host.block(0, 512, &mut out.0.each_mut().map(|c| c.as_mut_ptr()));
    }
    assert!(host.silent);
    strike(host.face, Message::On { channel: 0, key: 60, force: 1.0, id: -1 }, 0);
    host.block(0, 512, &mut out.0.each_mut().map(|c| c.as_mut_ptr()));
    assert!(!host.silent);
    strike(host.face, Message::Off { channel: Some(0), key: Some(60), force: 0.0 }, 0);
    for _ in 0..100 {
        host.block(0, 512, &mut out.0.each_mut().map(|c| c.as_mut_ptr()));
    }
    assert!(host.silent, "the pedal is still down");
}

/// The replay memory, turned off by the program that runs the plugin
#[test]
fn au_replay_memory_can_be_turned_off_from_outside() {
    let host = Host::new(super::replay::kept(), &[]);
    // SAFETY: both live as long as the plugin
    let (inspector, switch) = unsafe { (&*host.global::<*const Inspector>(abi::INSPECTOR), &*host.global::<*const ReplaySwitch>(abi::REPLAY_SWITCH)) };
    super::replay::switch_works(inspector, switch, || {
        host.stop();
        assert_eq!(host.start(), Answer::OK);
    });
}

#[test]
fn au_tells_how_far_back_to_start() {
    let host = Host::new(super::history::told(), &[]);
    host.stop();
    // SAFETY: it lives as long as the plugin
    let history = unsafe { &*host.global::<*const History>(abi::HISTORY) };
    super::history::history_is_told(history, || assert_eq!(host.start(), Answer::OK), || host.stop());
}

// ---- Several outputs and side-chains ---------------------------------------------

/// Takes the outputs in this order, each with a call of its own. With `lend`, the place is left to the AU
fn take(host: &mut Host, order: &[u32], outs: &mut [Audio; 3], at: usize, frames: usize, lend: bool) {
    for &bus in order {
        let to = outs[bus as usize].0.each_mut().map(|c| c[at..].as_mut_ptr());
        let list = to.map(|x| abi::Buffer { channels: 1, bytes: 4 * frames as u32, data: if lend { null_mut() } else { x.cast() } });
        let mut buffers = abi::Buffers { count: 2, list };
        assert_eq!(host.bus_block(bus, at, frames, (&raw mut buffers).cast()), Answer::OK);
        if lend {
            // SAFETY: the AU handed over places of this length, which last until the next render of this output
            to.iter().zip(&buffers.list).for_each(|(to, from)| unsafe { to.copy_from_nonoverlapping(from.data.cast(), frames) });
        }
    }
}
fn kit() -> Host {
    let host = Host::new(product_of::<ports::Kit>(&ports::KIT), &[]);
    for bus in 1..3 {
        assert_eq!(host.set(abi::STREAM_FORMAT, abi::OUTPUT, bus, &abi::Format::usual(48000.0, 2)), Answer::OK);
    }
    assert_eq!(host.start(), Answer::OK);
    host
}

#[test]
fn au_every_output_gets_its_own_sound_in_any_order() {
    let want = ports::expected([true; 2], 6000);
    for cut in ports::CUTS {
        for (order, lend) in [([0, 1, 2], false), ([2, 0, 1], false), ([1, 2, 0], true)] {
            let (mut host, mut outs) = (kit(), [0; 3].map(|_| Audio::noise(6000)));
            for at in (0..6000).step_by(cut) {
                take(&mut host, &order, &mut outs, at, cut.min(6000 - at), lend);
            }
            // In the first block it is not known yet which of them the host takes
            assert_eq!([0, 1, 2].map(|k| outs[k].part(cut..).differs_at(&want[k].part(cut..))), [None; 3], "{order:?}, {cut} at a time");
        }
    }
}

/// An AU is not told which outputs are in use. What the host leaves out goes to the main one from the next block on
#[test]
fn au_what_the_host_does_not_take_goes_to_the_main_output() {
    let (both, none) = (ports::expected([true; 2], 640), ports::expected([false; 2], 640));
    // A host that only knows one output never loses anything
    let host = Host::new(product_of::<ports::Kit>(&ports::KIT), &[]);
    assert_eq!(host.start(), Answer::OK);
    let mut host = host;
    assert_eq!(host.run(&Audio::new(640)).differs_at(&none[0]), None);
    // To prepare them all and then take only the main one loses nothing either
    let (mut host, mut outs) = (kit(), [0; 3].map(|_| Audio::new(640)));
    for at in (0..640).step_by(64) {
        take(&mut host, &[0], &mut outs, at, 64, false);
    }
    assert_eq!(outs[0].differs_at(&none[0]), None);
    // When it begins to take them, they are silent in the first block, where their sound had already gone to the main one
    for at in (0..640).step_by(64) {
        take(&mut host, &[0, 1, 2], &mut outs, at, 64, false);
    }
    assert!(outs[1].is_quiet(0..64) && outs[2].is_quiet(0..64) && !outs[1].is_quiet(64..128) && !outs[2].is_quiet(64..128));
    // The same after stopping, so that a song starts right
    host.stop();
    assert_eq!(host.start(), Answer::OK);
    take(&mut host, &[0, 1, 2], &mut outs, 0, 64, false);
    assert_eq!([0, 1, 2].map(|k| outs[k].part(..64).differs_at(&both[k].part(..64))), [None; 3]);
}

#[test]
fn au_further_outputs_are_listed_and_follow_the_main_one() {
    let host = Host::new(product_of::<ports::Kit>(&ports::KIT), &[]);
    let names = |host: &Host, scope| {
        let count: u32 = host.get(abi::ELEMENT_COUNT, scope, 0).unwrap();
        assert_eq!(host.info(abi::ELEMENT_NAME, scope, count), Err(Answer::INVALID_ELEMENT));
        (0..count).map(|i| read(host.get(abi::ELEMENT_NAME, scope, i).unwrap())).collect::<Vec<_>>()
    };
    assert_eq!(names(&host, abi::OUTPUT), ["Output", "Snare", "Hat"]);
    assert_eq!(names(&Host::new(product_of::<ports::Keys>(&ports::KEYS), &[]), abi::INPUT), ["Input", "Sidechain", "Bass", "Voice"]);
    // In mono they all become mono. One that differs cannot start
    let format = |bus: u32, channels| host.set(abi::STREAM_FORMAT, abi::OUTPUT, bus, &abi::Format::usual(44100.0, channels));
    assert_eq!(format(0, 1), Answer::OK);
    let now = |bus| host.get::<abi::Format>(abi::STREAM_FORMAT, abi::OUTPUT, bus).map(|x| (x.rate, x.channels));
    assert_eq!([now(1), now(2)], [Ok((44100.0, 1)); 2]);
    assert_eq!((format(2, 2), host.start()), (Answer::OK, Answer::FORMAT_NOT_SUPPORTED));
    assert_eq!((format(2, 1), host.start()), (Answer::OK, Answer::OK));
}

#[test]
fn au_every_sidechain_arrives() {
    let all = [1, 2, 3, 4].map(|seed| Audio::noise_of(3000, 0.1, seed));
    for on in [[true, true], [false, true], [true, false], [false, false]] {
        let mut host = Host::new(product_of::<ports::Keys>(&ports::KEYS), &[]);
        for bus in (0..4).filter(|&bus| bus < 2 || on[bus as usize - 2]) {
            host.feed.audio[bus as usize].set(&all[bus as usize]);
            host.connect(bus);
        }
        assert_eq!(host.start(), Answer::OK);
        let out = host.play(&all[0], &[], 511);
        assert_eq!((ports::PLUGGED.get(), out.differs_at(&ports::keyed(&all, on))), (on, None));
    }
}
