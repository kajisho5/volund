//! AU の口。Mac の代わり（下の `fake`）を相手にするので、どの OS でも試せる

use super::host::{Crack, PLAN, Pen, Refuses, Trips};
use super::*;
use crate::effect::GRID;
use crate::formats::au::abi::{self, Answer};
use crate::formats::au::mac::{Mac, Ref};
use crate::formats::au::make;
use crate::glue::PageInfo;
use crate::runtime::inspect::Inspector;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicPtr};
use crate::runtime::keys::Message;

// ---- Mac の代わり -------------------------------------------------------------

/// macOS の関数の代わり。名前も、macOS のものと同じ
#[allow(non_snake_case, non_upper_case_globals)]
mod fake {
    use super::*;

    /// CoreFoundation の物の代わり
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
        pub static ALIVE: Cell<isize> = const { Cell::new(0) }; // まだ放されていない物の数
        pub static LAST_BELL: Cell<*mut Source> = const { Cell::new(null_mut()) };
    }

    pub fn new(thing: Thing) -> Ref {
        ALIVE.set(ALIVE.get() + 1);
        Box::into_raw(Box::new(Counted { count: Cell::new(1), thing })).cast_const().cast()
    }
    // SAFETY（この mod の中の全部）：渡されるのは、new() が作って、まだ放されていない物か、呼ぶ側が決まりのとおりに用意したもの
    pub fn thing<'a>(x: Ref) -> &'a Thing {
        assert!(!x.is_null());
        // SAFETY: 上に書いたとおり
        unsafe { &(*x.cast::<Counted>()).thing }
    }
    fn hold(x: Ref) -> Ref {
        // SAFETY: 上に書いたとおり
        let count = unsafe { &(*x.cast::<Counted>()).count };
        count.set(count.get() + 1);
        x
    }
    fn same(a: Ref, b: Ref) -> bool {
        matches!((thing(a), thing(b)), (Thing::Text(a), Thing::Text(b)) if a == b)
    }

    pub unsafe extern "C" fn CFRelease(x: Ref) {
        // SAFETY: 上に書いたとおり。この mod の unsafe の中は、どれも同じ
        let counted = unsafe { &*x.cast::<Counted>() };
        counted.count.set(counted.count.get() - 1);
        if counted.count.get() == 0 {
            ALIVE.set(ALIVE.get() - 1);
            // SAFETY: 同じ
            let gone = unsafe { Box::from_raw(x.cast::<Counted>().cast_mut()) };
            let inside: Vec<Ref> = match &gone.thing {
                Thing::List(list) => list.clone(),
                Thing::Table(rows) => rows.iter().flat_map(|row| [row.0, row.1]).collect(),
                _ => Vec::new(),
            };
            // SAFETY: 同じ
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
        // SAFETY: 同じ
        unsafe { std::slice::from_raw_parts(at, n as usize) }
    }
    pub unsafe extern "C" fn CFStringCreateWithBytes(_: Ref, at: *const u8, n: isize, code: u32, _: u8) -> Ref {
        assert_eq!(code, 0x0800_0100);
        // SAFETY: 同じ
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
        // SAFETY: 同じ
        unsafe {
            to.cast::<u8>().copy_from_nonoverlapping(text.as_ptr(), text.len());
            to.add(text.len()).write(0);
        }
        1
    }
    pub unsafe extern "C" fn CFDataCreate(_: Ref, at: *const u8, n: isize) -> Ref {
        // SAFETY: 同じ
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
        // SAFETY: 同じ
        new(Thing::Number(unsafe { at.cast::<u32>().read() }))
    }
    pub unsafe extern "C" fn CFNumberGetValue(x: Ref, kind: isize, to: *mut c_void) -> u8 {
        let (Thing::Number(number), 3) = (thing(x), kind) else { panic!() };
        // SAFETY: 同じ
        unsafe { to.cast::<u32>().write(*number) };
        1
    }
    pub unsafe extern "C" fn CFArrayCreate(_: Ref, at: *const Ref, n: isize, calls: *const c_void) -> Ref {
        assert_eq!(calls, (&raw const kCFTypeArrayCallBacks).cast());
        // SAFETY: 同じ
        new(Thing::List(unsafe { std::slice::from_raw_parts(at, n as usize) }.iter().map(|x| hold(*x)).collect()))
    }
    pub unsafe extern "C" fn CFDictionaryCreate(_: Ref, keys: *const Ref, values: *const Ref, n: isize, a: *const c_void, b: *const c_void) -> Ref {
        assert_eq!([a, b], [(&raw const kCFTypeDictionaryKeyCallBacks).cast(), (&raw const kCFTypeDictionaryValueCallBacks).cast()]);
        // SAFETY: 同じ
        let (keys, values) = unsafe { (std::slice::from_raw_parts(keys, n as usize), std::slice::from_raw_parts(values, n as usize)) };
        new(Thing::Table(keys.iter().zip(values).map(|(k, v)| (hold(*k), hold(*v))).collect()))
    }
    pub unsafe extern "C" fn CFDictionaryGetValue(x: Ref, key: Ref) -> Ref {
        let Thing::Table(rows) = thing(x) else { panic!() };
        rows.iter().find(|row| same(row.0, key)).map_or(null(), |row| row.1)
    }

    pub unsafe extern "C" fn AudioUnitRender(unit: *mut c_void, flags: *mut u32, time: *const abi::Time, bus: u32, frames: u32, to: *mut abi::Buffers) -> Answer {
        // SAFETY: 同じ
        unsafe { (Handle::of(unit).render)(Handle::of(unit).plugin, flags, time, bus, frames, to) }
    }
    pub unsafe extern "C" fn AudioUnitGetProperty(unit: *mut c_void, id: u32, scope: u32, element: u32, to: *mut c_void, size: *mut u32) -> Answer {
        // SAFETY: 同じ
        unsafe { (Handle::of(unit).get)(Handle::of(unit).plugin, id, scope, element, to, size) }
    }
    pub unsafe extern "C" fn AUEventListenerNotify(from: *mut c_void, object: *mut c_void, e: *const abi::Event) -> Answer {
        assert!(from.is_null() && object.is_null());
        // SAFETY: 同じ
        let e = unsafe { e.read() };
        assert_eq!((e.scope, e.element), (abi::GLOBAL, 0));
        Handle::of(e.instance).log.lock().unwrap().push(Heard::Param(e.kind, e.param));
        Answer::OK
    }

    /// メインスレッドへの呼び鈴の代わり
    pub struct Source {
        pub waiting: AtomicUsize,
        pub canceled: AtomicBool,
        context: AtomicPtr<c_void>,
        answer: Cell<Option<unsafe extern "C" fn(*mut c_void)>>,
        forget: Cell<Option<unsafe extern "C" fn(*mut c_void)>>,
        ready: Cell<bool>,
    }
    impl Source {
        /// メインスレッドが手空きになった
        pub fn answer(&self) {
            assert!(self.ready.get());
            if self.waiting.swap(0, Ordering::Relaxed) > 0 && !self.canceled.load(Ordering::Relaxed) {
                // SAFETY: 同じ
                unsafe { self.answer.get().unwrap()(self.context.load(Ordering::Relaxed)) };
            }
        }
    }
    fn source<'a>(x: *mut c_void) -> &'a Source {
        // SAFETY: 同じ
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
        // SAFETY: 同じ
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
                name => panic!("{name} は、用意していない"),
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
    // SAFETY: find() は、その名前の関数か、値の場所を返す
    MAC.get_or_init(|| unsafe { Mac::new(fake::find) }.unwrap())
}
fn text(x: &str) -> Ref {
    fake::new(Thing::Text(x.into()))
}
fn release(x: Ref) {
    // SAFETY: 受け取ったものを、1 回だけ放す
    unsafe { fake::CFRelease(x) };
}
/// 受け取った文字を読んで、放す
fn read(x: Ref) -> String {
    let Thing::Text(text) = fake::thing(x) else { panic!("文字ではない") };
    let text = text.clone();
    release(x);
    text
}

// ---- ホスト -----------------------------------------------------------------

/// ホストに届いた知らせ
#[derive(Clone, Copy, Debug, PartialEq)]
enum Heard {
    Param(u32, u32),         // 種類、つまみ
    Property(u32, u32, u32), // 性質、範囲、口
}

/// ホストの側から見た、AU 1 個
struct Handle {
    plugin: *mut c_void,
    get: abi::GetProperty,
    render: abi::Render,
    log: Mutex<Vec<Heard>>,
}
impl Handle {
    fn of<'a>(unit: *mut c_void) -> &'a Handle {
        // SAFETY: Host が作って、Host が消えるまで生きている
        unsafe { &*unit.cast::<Handle>() }
    }
}

/// 番号の関数を取り出す
fn method<F: Copy>(plugin: *mut c_void, selector: i16) -> F {
    // SAFETY: plugin は、入口が返したもの。番号ごとの関数の形は、決まりのとおり
    unsafe {
        let at = ((*plugin.cast::<abi::Interface>()).lookup)(selector);
        assert!(!at.is_null(), "{selector} 番の関数がない");
        std::mem::transmute_copy(&at)
    }
}
macro_rules! call {
    ($host:expr, $kind:ident $selector:ident ($($arg:expr),*)) => {{
        let plugin = $host.handle().plugin;
        // SAFETY: 渡すものは、どれも、呼び終わるまで生きている
        unsafe { method::<abi::$kind>(plugin, abi::$selector)(plugin $(, $arg)*) }
    }};
}

/// 入力の音の渡し方
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Copy,
    Lend,         // 自分の場所を指すように、書き換える
    Short(usize), // これだけ短く書いて、短いと言う
    LendShort,
    Fail(i32),
}
/// 入力の音を渡す側
struct Feed {
    audio: [Cell<*const Audio>; 2],
    at: Cell<usize>,
    way: Cell<Way>,
    pulls: Cell<usize>,
}
unsafe extern "C" fn feed(user: *mut c_void, _: *mut u32, time: *const abi::Time, bus: u32, frames: u32, to: *mut abi::Buffers) -> Answer {
    // SAFETY: user は、Host の Feed。ほかは、AU が決まりのとおりに渡したもの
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

/// メインスレッドから使う部分。音を処理している間も使える。Host が消えたあとは使わない
#[derive(Clone, Copy)]
struct Face(*const Handle);
// SAFETY: 音の処理のほかは、どのスレッドから呼んでもよい
unsafe impl Send for Face {}
impl Face {
    fn handle(&self) -> &Handle {
        // SAFETY: Host が消えるまでは生きている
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
    /// 性質を、`T` の大きさの場所に読む
    fn get<T: Copy>(&self, id: u32, scope: u32, element: u32) -> Result<T, Answer> {
        let mut x = std::mem::MaybeUninit::<T>::zeroed();
        // SAFETY: 試験で使う型は、全部が 0 でもよい
        self.ask(id, scope, element, unsafe { x.assume_init_mut() })?;
        // SAFETY: 同じ
        Ok(unsafe { x.assume_init() })
    }
    /// 問いを入れて、答えを受け取る
    fn ask<T: Copy>(&self, id: u32, scope: u32, element: u32, x: &mut T) -> Result<(), Answer> {
        let mut size = size_of::<T>() as u32;
        let answer = call!(self, GetProperty GET_PROPERTY(id, scope, element, std::ptr::from_mut(x).cast(), &mut size));
        if answer != Answer::OK {
            assert_eq!(size, 0);
            return Err(answer);
        }
        assert_eq!(size as usize, size_of::<T>(), "{id} の大きさ");
        Ok(())
    }
    fn global<T: Copy>(&self, id: u32) -> T {
        self.get(id, abi::GLOBAL, 0).unwrap()
    }
    fn list<T: Copy>(&self, id: u32) -> Vec<T> {
        let mut size = self.info(id, abi::GLOBAL, 0).unwrap().0;
        let mut list = Vec::<T>::with_capacity(size as usize / size_of::<T>());
        assert_eq!(call!(self, GetProperty GET_PROPERTY(id, abi::GLOBAL, 0, list.as_mut_ptr().cast(), &mut size)), Answer::OK);
        // SAFETY: size バイトが書かれた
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
    /// 保存の中の、どの形式でも同じ部分
    fn data(&self) -> Vec<u8> {
        let table = self.save();
        let key = text("data");
        // SAFETY: どちらも生きている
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
    silent: bool, // 最後のブロックに、無音の印が付いていたか
    alive: isize,
}
impl std::ops::Deref for Host {
    type Target = Face;
    fn deref(&self) -> &Face {
        &self.face
    }
}
/// 命令を数える試験（cost.rs）に貸す。形式の口を通して鳴らすだけ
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
    /// 作って、48 kHz のステレオにして、入力を渡す関数をつなぐ。まだ始めない
    fn new(product: Product, settings: &[(u32, f64)]) -> Host {
        let alive = ALIVE.get();
        let plugin = make(product, Some(mac()));
        assert!(!plugin.is_null());
        let handle = Handle { plugin, get: method(plugin, abi::GET_PROPERTY), render: method(plugin, abi::RENDER), log: Mutex::default() };
        let handle = Box::into_raw(Box::new(handle));
        // SAFETY: plugin は、今作ったもの
        unsafe { assert_eq!(((*plugin.cast::<abi::Interface>()).open)(plugin, handle.cast()), Answer::OK) };
        let feed = Feed { audio: [Cell::new(null()), Cell::new(null())], at: Cell::new(0), way: Cell::new(Way::Copy), pulls: Cell::new(0) };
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
    /// メインスレッドが手空きになった
    fn rest(&self) {
        // SAFETY: AU が消えるまでは生きている
        unsafe { &*self.bell }.answer();
    }

    /// 入力の `at` から 1 ブロックを描く。`to` が null の所は、AU に任せる
    fn block(&mut self, at: usize, frames: usize, to: &mut [*mut f32; 2]) -> Answer {
        self.feed.at.set(at);
        let list = to.map(|x| abi::Buffer { channels: 1, bytes: 4 * frames as u32, data: x.cast() });
        let mut buffers = abi::Buffers { count: 2, list };
        let answer = self.raw_block(at, frames, (&raw mut buffers).cast());
        *to = buffers.list.map(|b| b.data.cast());
        answer
    }
    fn raw_block(&mut self, at: usize, frames: usize, to: *mut abi::Buffers) -> Answer {
        let time = abi::Time { sample: at as f64, host: 0, scale: 1.0, word_clock: 0, smpte: [0; 6], flags: abi::HAS_SAMPLE, reserved: 0 };
        let mut flags = if self.silent { 0 } else { abi::IS_SILENCE }; // 前の答えと逆のものを入れておき、書いたことを確かめる
        let _guard = NoMemory::new();
        let answer = call!(self, Render RENDER(&mut flags, &time, 0, frames as u32, to));
        self.silent = flags & abi::IS_SILENCE != 0;
        self.failures += usize::from(answer != Answer::OK);
        answer
    }
    fn run(&mut self, input: &Audio) -> Audio {
        self.play(input, &[], 64)
    }
    /// `Rig::play()` と同じ
    fn play(&mut self, input: &Audio, events: &[Event], cut: isize) -> Audio {
        self.feed.audio[0].set(input);
        let (mut dice, mut out) = (Dice(cut.unsigned_abs() as u64), Audio::new(input.len()));
        let (mut at, mut events) = (0, events.iter().peekable());
        while at < input.len() {
            let frames = (input.len() - at).min(if cut > 0 { cut as usize } else { dice.below(200) });
            while let Some(&(when, param, x)) = events.next_if(|e| e.0 < at + frames) {
                // 時刻のある変化の届け方は 2 つある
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
        // SAFETY: どちらも、作ったものを 1 回だけ放す
        unsafe {
            assert_eq!(((*plugin.cast::<abi::Interface>()).close)(plugin), Answer::OK);
            drop(Box::from_raw(self.handle));
        }
        if !std::thread::panicking() {
            assert_eq!(self.failures, 0, "処理に失敗したブロックがある");
            assert_eq!(ALIVE.get(), self.alive, "放されていないものがある");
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
/// AU の値は 32 ビットなので、比べる相手にも、同じ値を送る
fn narrow(events: Vec<Event>) -> Vec<Event> {
    events.into_iter().map(|(at, param, x)| (at, param, f64::from(x as f32))).collect()
}

const ALL_KNOBS: [u32; 8] = [BYPASS, MIX, OUTPUT, AUTO, DELTA, GAIN, LEVEL, MODE];

// ---- 音 ---------------------------------------------------------------------

#[test]
fn au_どこで切っても_clap_と_1_ビットも違わない() {
    let (input, events) = (Audio::noise(20000), narrow(moves(20000, 200, &ALL_KNOBS, 62)));
    let clap = rig::<Echo>(&[]).play(&input, &events, 1024);
    for cut in [1, 7, 32, 37, 64, 1024, -1, -2] {
        assert_eq!(host::<Echo>(&[]).play(&input, &events, cut).differs_at(&clap), None, "{cut} ずつ");
    }
}

#[test]
fn au_モノラルでも同じ音() {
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
fn au_入力の音をどう渡されても出力をどこに書いても同じ音() {
    let input = Audio::noise(6400);
    let usual = host::<Echo>(&[]).run(&input);
    let mut lent = host::<Echo>(&[]);
    lent.feed.way.set(Way::Lend);
    assert_eq!(lent.run(&input).differs_at(&usual), None);
    // 出力の場所を任されたら、自分の場所を貸す
    for way in [Way::Copy, Way::Lend] {
        let mut host = host::<Echo>(&[]);
        host.feed.way.set(way);
        host.feed.audio[0].set(&input);
        for at in (0..6400).step_by(64) {
            let mut to = [null_mut(); 2];
            assert_eq!(host.block(at, 64, &mut to), Answer::OK);
            for c in 0..2 {
                // SAFETY: AU が、次の描画までの間貸している
                assert_eq!(unsafe { std::slice::from_raw_parts(to[c], 64) }, &usual.0[c][at..at + 64]);
            }
        }
        assert_eq!(input, Audio::noise(6400)); // 貸した側の場所には書かない
    }
    // 入力と同じ場所に書く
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
fn au_入力が短ければ足りない分は無音になる() {
    let input = Audio::noise(640);
    let good = Audio::make(640, |c, i| if i % 64 < 54 { input.0[c][i].into() } else { 0.0 });
    let mut host = host::<Gain>(&[]);
    host.run(&input); // 置き場に、前の音を残しておく
    host.feed.way.set(Way::Short(10));
    assert_eq!(host.run(&input).differs_at(&good), None);
    host.feed.way.set(Way::LendShort); // 自分の場所でないものは、足りない分を消せない
    assert_eq!(host.run(&input), Audio::new(640));
}

#[test]
fn au_入力が取れなければ無音にして理由を返す() {
    let mut host = host::<Gain>(&[]);
    host.feed.way.set(Way::Fail(-1234));
    assert_eq!(host.run(&Audio::noise(64)), Audio::new(64));
    assert!(host.silent);
    assert_eq!([(); 2].map(|_| host.global::<i32>(abi::LAST_RENDER_ERROR)), [-1234, 0]); // 読むと消える
    host.erase(abi::SET_RENDER_CALLBACK, abi::INPUT, 0);
    host.run(&Audio::noise(64));
    assert_eq!(host.global::<i32>(abi::LAST_RENDER_ERROR), Answer::NO_CONNECTION.0);
    assert_eq!(std::mem::take(&mut host.failures), 2);
    host.feed.way.set(Way::Copy);
    host.connect(0);
    assert_eq!(host.run(&Audio::noise(64)), Audio::noise(64));
}

#[test]
fn au_始め直している間の描画は無音で通す() {
    /// 描画の途中で、もう 1 回描く。始め直しの途中に呼ばれたときと同じで、中には入れない
    unsafe extern "C" fn again(user: *mut c_void, flags: *mut u32, time: *const abi::Time, _: u32, _: u32, _: *mut abi::Buffers) -> Answer {
        // SAFETY: user は、下で渡したもの。ほかは、AU が渡した正しいもの
        let ((face, seen), flags) = unsafe { (&*user.cast::<(Face, Cell<usize>)>(), *flags) };
        if flags & abi::PRE_RENDER != 0 {
            let mut out = Audio::make(64, |_, _| 1.0);
            let list = out.0.each_mut().map(|c| abi::Buffer { channels: 1, bytes: 256, data: c.as_mut_ptr().cast() });
            let (mut to, mut flags) = (abi::Buffers { count: 2, list }, 0);
            assert_eq!(call!(face, Render RENDER(&mut flags, time, 0, 64, (&raw mut to).cast())), Answer::OK);
            assert_eq!((&out, flags), (&Audio::new(64), abi::IS_SILENCE));
            let mut nowhere = abi::Buffers { count: 2, list: list.map(|b| abi::Buffer { data: null_mut(), ..b }) };
            assert_eq!(call!(face, Render RENDER(&mut flags, time, 0, 64, (&raw mut nowhere).cast())), Answer::NOT_NOW); // 貸せる場所がない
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
    assert_eq!((out, user.1.get()), (input.clone(), 1)); // 外側の描画には、影響しない
    assert_eq!(call!(host, ChangeNotify REMOVE_NOTIFY(again, to)), Answer::OK);
    assert_eq!(host.run(&input), input);
}

#[test]
fn au_失敗したことは描画のあとの知らせで分かる() {
    unsafe extern "C" fn notify(user: *mut c_void, flags: *mut u32, _: *const abi::Time, _: u32, _: u32, _: *mut abi::Buffers) -> Answer {
        // SAFETY: user は、下で渡した並び。flags は、AU が渡した正しいもの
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
fn au_おかしな描画は断る() {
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
    assert_eq!(large.list.map(|b| b.bytes), [256; 2]); // 大きすぎる場所を渡されても、書いた長さを教える
    let time: abi::Time = abi::Time { sample: 0.0, host: 0, scale: 1.0, word_clock: 0, smpte: [0; 6], flags: 0, reserved: 0 };
    let mut large = buffers(2, 256);
    assert_eq!(call!(host, Render RENDER(null_mut(), &time, 1, 64, (&raw mut large).cast())), Answer::INVALID_ELEMENT);
    assert_eq!(call!(host, Render RENDER(null_mut(), null(), 0, 64, (&raw mut large).cast())), Answer::BAD_ARGUMENT);
    assert_eq!(call!(host, Render RENDER(null_mut(), &time, 0, 64, (&raw mut large).cast())), Answer::OK); // flags はなくてもよい
    host.failures = 0;
}

#[test]
fn au_無音の印は音の入ったブロックに付かず休んでいる間は付く() {
    let mut host = host::<Echo>(&[]);
    host.run(&Audio::noise(64));
    assert!(!host.silent);
    host.run(&Audio::new(48000));
    assert!(host.silent);
    host.run(&Audio::noise(64));
    assert!(!host.silent);
}

#[test]
fn au_忘れるように言われたら新しく作ったときと_1_ビットも違わない() {
    let (mut host, input) = (host::<Echo>(&[(GAIN, 0.3)]), Audio::noise(3200));
    let first = host.run(&input);
    assert_eq!(call!(host, Reset RESET(abi::GLOBAL, 0)), Answer::OK);
    assert_eq!(host.run(&input).differs_at(&first), None);
    host.stop();
    assert_eq!(host.start(), Answer::OK);
    assert_eq!(host.run(&input).differs_at(&first), None);
}

#[test]
fn au_サイドチェーンの音と曲の速さと位置が製品に届く() {
    unsafe extern "C" fn beat(user: *mut c_void, beat: *mut f64, tempo: *mut f64) -> Answer {
        // SAFETY: AU が用意した場所。user は、下で渡した数。ほかの 2 つも同じ
        unsafe { (*beat, *tempo) = (*user.cast::<f64>(), 90.0) };
        Answer::OK
    }
    unsafe extern "C" fn bar(user: *mut c_void, next: *mut u32, upper: *mut f32, lower: *mut u32, bar: *mut f64) -> Answer {
        // SAFETY: 同じ
        unsafe { (*next, *upper, *lower, *bar) = (0, 6.0, 8, *user.cast::<f64>() - 1.0) };
        Answer::OK
    }
    unsafe extern "C" fn playing(_: *mut c_void, playing: *mut u8, changed: *mut u8, sample: *mut f64, cycling: *mut u8, start: *mut f64, end: *mut f64) -> Answer {
        // SAFETY: 同じ
        unsafe { (*playing, *changed, *sample, *cycling, *start, *end) = (1, 0, 320.0, 0, 0.0, 0.0) };
        Answer::OK
    }
    let (input, key) = (Audio::noise(GRID), Audio::noise_of(GRID, 0.5, 2));
    let mut host = side_host::<Key>();
    assert_eq!(host.start(), Answer::OK);
    assert_eq!(host.run(&input), input);
    assert!(!CONNECTED.get()); // つなぐまでは、ない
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
    // 短い決まりで渡す、古いホスト
    // SAFETY: song の頭の 16 バイト
    assert_eq!(host.set(abi::HOST_CALLBACKS, abi::GLOBAL, 0, unsafe { &*(&raw const song).cast::<[usize; 2]>() }), Answer::OK);
    host.run(&input);
    assert_eq!(HEARD.get(), Some(Transport { tempo: 90.0, beat: 6.0, ..Transport::default() }));
}

#[test]
fn au_録音中かどうかも教えるホストからも位置を受け取る() {
    #[allow(clippy::too_many_arguments)] // macOS の決まり
    unsafe extern "C" fn recording(_: *mut c_void, playing: *mut u8, _: *mut u8, _: *mut u8, sample: *mut f64, _: *mut u8, _: *mut f64, _: *mut f64) -> Answer {
        // SAFETY: AU が用意した場所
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
fn au_別の_au_の出力をつなげる() {
    let input = Audio::noise(6400);
    let once = host::<Echo>(&[]).run(&input);
    let twice = host::<Echo>(&[]).run(&once);
    let (first, mut second) = (host::<Echo>(&[]), Host::new(Product::of::<Echo>(), &[]));
    second.format(44100.0, 1);
    let from = abi::Connection { from: first.instance(), from_bus: 0, to_bus: 0 };
    assert_eq!(second.set(abi::MAKE_CONNECTION, abi::INPUT, 0, &from), Answer::OK);
    assert_eq!(second.get(abi::STREAM_FORMAT, abi::INPUT, 0), Ok(abi::Format::usual(48000.0, 2))); // つないだ先に合わせる
    assert_eq!(second.set(abi::STREAM_FORMAT, abi::OUTPUT, 0, &abi::Format::usual(48000.0, 2)), Answer::OK);
    assert_eq!(second.start(), Answer::OK);
    first.feed.audio[0].set(&input);
    let mut out = Audio::new(6400);
    for at in (0..6400).step_by(64) {
        first.feed.at.set(at);
        assert_eq!(second.block(at, 64, &mut out.0.each_mut().map(|c| c[at..].as_mut_ptr())), Answer::OK);
    }
    assert_eq!(out.differs_at(&twice), None);
    // 外す
    assert_eq!(second.set(abi::MAKE_CONNECTION, abi::INPUT, 0, &abi::Connection { from: null_mut(), ..from }), Answer::OK);
    assert_eq!(second.block(0, 64, &mut out.0.each_mut().map(|c| c.as_mut_ptr())), Answer::NO_CONNECTION);
    second.failures = 0;
    drop(second);
}

#[test]
fn au_音の計算の途中で_panic_が起きたら無音にしてエラーを返し入れ直すとまた鳴る() {
    let (mut trips, input, none) = (host::<Trips>(&[]), Audio::noise(64), Audio::new(64));
    assert_eq!(trips.run(&input), input);
    assert_eq!(trips.play(&input, &[(0, MODE, 1.0)], 64), none);
    trips.turn(MODE, 0.0, 0);
    trips.rest(); // 原因がなくなっても、知らせを片付けても、勝手には始めない
    assert_eq!(trips.run(&input), none);
    assert_eq!(std::mem::take(&mut trips.failures), 2);
    assert_eq!(trips.global::<i32>(abi::LAST_RENDER_ERROR), -1);
    trips.stop();
    assert_eq!(trips.start(), Answer::OK);
    assert_eq!(trips.run(&input), input);
}

#[test]
fn au_製品が壊れた値を出したらその格子の残りを無音にし次の格子の頭からやり直す() {
    let input = Audio::noise(640);
    let good = Audio::make(640, |c, i| if (128..320).contains(&i) { 0.0 } else { f64::from(input.0[c][i] * 0.5) });
    assert_eq!(host::<Crack>(&[(LEVEL, 0.5)]).play(&input, &[(100, MODE, 1.0), (300, MODE, 0.0)], 64).differs_at(&good), None);
}

// ---- つまみの動き -------------------------------------------------------------

/// `level` の線を、ブロックごとに届ける
fn drawn(cut: usize, frames: usize, lines: &[(i32, u32, f32, f32)]) -> Audio {
    let mut host = host::<Scope>(&[]);
    let input = Audio::new(frames);
    host.feed.audio[0].set(&input);
    let mut out = Audio::new(frames);
    for at in (0..frames).step_by(cut) {
        let n = cut.min(frames - at);
        // 決まりのとおり、かかっているブロックの全部で、同じ線を、そのブロックの頭から見た時刻で届ける
        let now = lines.iter().filter(|x| x.0 < (at + n) as i32 && x.0 + x.1 as i32 > at as i32);
        let now: Vec<_> = now.flat_map(|&(start, frames, from, to)| [LEVEL, GAIN].map(|p| line(p, start - at as i32, frames, from, to))).collect();
        assert_eq!(host.schedule(&now), Answer::OK);
        assert_eq!(host.block(at, n, &mut out.0.each_mut().map(|c| c[at..].as_mut_ptr())), Answer::OK);
    }
    out
}

#[test]
fn au_線で動くつまみは格子の頭ごとに線の上の値になる() {
    let lines = [(100, 1000, 0.0, 1.0), (1100, 500, 1.0, 0.25)];
    let whole = drawn(3200, 3200, &lines);
    for head in (0..3200).step_by(GRID) {
        let x = head as f64;
        let good = if x < 100.0 { 0.0 } else if x < 1100.0 { (x - 100.0) / 1000.0 } else { 1.0 - 0.75 * ((x - 1100.0) / 500.0).min(1.0) };
        let end = whole.0[1][head + GRID - 1]; // 格子の終わりで、目標に着く
        assert!((f64::from(end) - good).abs() < 1e-6, "{head}: {end}（{good} のはず）");
    }
    for cut in [32, 37, 64, 512] {
        assert!(drawn(cut, 3200, &lines).worst_db(&whole) < -100.0, "{cut} ずつ");
    }
}

#[test]
fn au_なめらかにつなぐつまみも線には格子_1_つの遅れで付いていく() {
    let line = |x: usize| 0.4 + 0.4 * (x as f64 / 9600.0);
    let out = drawn(480, 9600, &[(0, 9600, 0.4, 0.8)]);
    // 3200 までは、初めの値からの跳びをつないでいる
    for next in (3200..9600).step_by(GRID) {
        let (now, good) = (f64::from(out.0[0][next]), 72.0 * line(next - GRID) - 60.0); // dB
        assert!((now - good).abs() < 1e-4, "{next}: {now} dB（{good} のはず）");
    }
}

#[test]
fn au_線の折れ目がどこにあってもブロックの長さで動きが変わらない() {
    let mut dice = Dice(64);
    for song in 0..20 {
        let (mut lines, mut x, mut from) = (Vec::new(), 0, 0.5_f32);
        while x < 20000 {
            let most = [60, 900][dice.below(2)];
            let (frames, to) = (1 + dice.below(most) as u32, dice.below(1001) as f32 / 1000.0);
            lines.push((x, frames, from, to));
            (x, from) = (x + frames as i32, to);
        }
        // 1 ブロックは 4096 まで
        let whole = drawn(4096, 20000, &lines);
        for cut in [32, 37, 100, 480, 1024] {
            let worst = drawn(cut, 20000, &lines).worst_db(&whole);
            assert!(worst < -90.0, "{song} 曲目、{cut} ずつ：{worst} dB");
        }
    }
}

#[test]
fn au_段階のつまみは線で来ても途中の段階を通らない() {
    let mut host = host::<Digits>(&[]);
    assert_eq!(host.schedule(&[line(MODE, 10, 200, 0.0, 2.0)]), Answer::OK);
    let out = host.play(&Audio::new(640), &[], 640);
    assert!(out.0[0][..224].iter().all(|x| *x == 0.0) && out.0[0][224..].iter().all(|x| *x == 2.0));
}

#[test]
fn au_時刻の決まっている変化は届いた順でなく時刻の順に効く() {
    let mut host = host::<Digits>(&[]);
    // 同じ格子の頭（128）で効くものが 3 つ。同じ時刻なら、あとから届いたほう
    assert_eq!(host.schedule(&[jump(MODE, 1.0, 120), jump(MODE, 2.0, 120), jump(MODE, 0.0, 99), jump(MODE, 1.0, 300)]), Answer::OK);
    assert_eq!(host.value(MODE), 1.0); // いちばんあとに届いたもの
    let out = host.play(&Audio::new(640), &[], 640);
    let good = Audio::make(640, |c, i| if c == 1 { out.0[1][i].into() } else if i < 128 { 0.0 } else if i < 320 { 2.0 } else { 1.0 });
    assert_eq!(out.differs_at(&good), None);
}

#[test]
fn au_置き場があふれても最後の値に落ち着く() {
    let mut host = host::<Scope>(&[]);
    for k in 0..1000 {
        assert_eq!(host.schedule(&[jump(LEVEL, f64::from(k) / 1000.0, 1 + k as usize / 10), line(GAIN, k, 50, 0.0, k as f32 / 1000.0)]), Answer::OK);
    }
    host.play(&Audio::new(4096), &[], 4096);
    assert_eq!([LEVEL, GAIN].map(|p| host.value(p)), [0.999, 0.999]);
    assert_eq!(host.play(&Audio::new(4096), &[], 64).0[1][4095], 0.999);
    // 置き場に 1 つもないつまみも、失わない
    let mut host = self::host::<Digits>(&[]);
    for k in 0..1000 {
        assert_eq!(host.turn(LEVEL, f64::from(k) / 1000.0, 1), Answer::OK);
    }
    assert_eq!(host.turn(MODE, 2.0, 5), Answer::OK);
    assert_eq!(host.run(&Audio::new(64)).0[0][63], 2.0);
}

#[test]
fn au_ブロックより先の時刻の変化も失わない() {
    let mut host = host::<Digits>(&[]);
    assert_eq!(host.turn(MODE, 2.0, 100_000), Answer::OK);
    host.run(&Audio::new(64));
    assert_eq!(host.run(&Audio::new(64)).0[0][63], 2.0);
}

#[test]
fn au_描画の直前の知らせの中で動かしたつまみも同じブロックで効く() {
    unsafe extern "C" fn notify(user: *mut c_void, flags: *mut u32, _: *const abi::Time, _: u32, frames: u32, to: *mut abi::Buffers) -> Answer {
        // SAFETY: user は、下で渡した Face。ほかは、AU が渡した正しいもの
        let (face, flags, first) = unsafe { (*user.cast::<Face>(), *flags, (*to).list[0].data.cast::<f32>().read()) };
        if flags & abi::PRE_RENDER != 0 {
            assert_eq!(face.turn(MODE, 1.0, 0), Answer::OK);
            assert_eq!(face.schedule(&[jump(MODE, 2.0, 32)]), Answer::OK);
        } else {
            assert_eq!((flags & (abi::POST_RENDER | abi::RENDER_FAILED), frames, first), (abi::POST_RENDER, 64, 1.0));
            // 知らせの中で、自分を外す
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
    host.run(&input); // もう呼ばれない
}

#[test]
fn au_読んだ値をそのまま書き戻しても細かい値は変わらない() {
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
fn au_つまみでないものへの書き込みは断る() {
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
    assert_eq!(host.value(GAIN), 1.0); // 範囲の外は、端
    assert_eq!(call!(host, GetParameter GET_PARAMETER(GAIN, abi::GLOBAL, 0, null_mut())), Answer::BAD_ARGUMENT);
}

// ---- 性質 ---------------------------------------------------------------------

static PAGED: PluginInfo = PluginInfo { pages: &[PageInfo { name: "Tone", params: &[GAIN, LEVEL] }, PageInfo { name: "Setup", params: &[MODE] }], ..info(true) };

#[test]
fn au_つまみの一覧と表示の文字() {
    let host = Host::new(product_of::<Gain>(&PAGED), &[(GAIN, 0.5)]);
    assert_eq!(host.list::<u32>(abi::PARAMETER_LIST), (1..=9).collect::<Vec<_>>());
    assert_eq!(host.info(abi::PARAMETER_LIST, abi::INPUT, 0), Ok((0, false)));
    let about = |param| {
        let x: abi::ParamInfo = host.get(abi::PARAMETER_INFO, abi::GLOBAL, param).unwrap();
        // SAFETY: 終わりに 0 が付いている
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
    assert_eq!(show(GAIN, None).unwrap(), "-24.0 dB"); // 今の値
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
fn au_あとから足したつまみはいつも一覧の最後に来る() {
    let mut params = params();
    params.swap(0, 8); // volund.toml では、足したものを先頭に書くこともある
    let info = Box::leak(Box::new(PluginInfo { params: Box::leak(Box::new(params)), ..info(false) }));
    let host = Host::new(product_of::<Gain>(info), &[]);
    assert_eq!(host.list::<u32>(abi::PARAMETER_LIST), (1..=9).collect::<Vec<_>>());
}

/// 受け取った側が放すもの
const TAKEN: &[u32] = &[
    abi::CLASS_INFO, abi::VALUE_STRINGS, abi::ELEMENT_NAME, abi::PRESENT_PRESET, abi::PARAMETER_INFO,
    #[cfg(target_os = "macos")]
    abi::COCOA_UI,
];

#[test]
fn au_性質の大きさは答えと同じで場所が足りなくても入る分だけになる() {
    let host = Host::new(product_of::<Gain>(&PAGED), &[]);
    let mut found = BTreeMap::new();
    for id in (0..100).chain([abi::INSPECTOR]) {
        for (scope, element) in (0..10).flat_map(|scope| [0, 1, 2, MODE, 99].map(|element| (scope, element))) {
            let Ok((need, _)) = host.info(id, scope, element) else { continue };
            *found.entry(id).or_insert(0) += 1;
            let mut size = 0;
            assert_eq!(call!(host, GetProperty GET_PROPERTY(id, scope, element, null_mut(), &mut size)), Answer::OK);
            assert_eq!(size, need, "{id}");
            if need == 0 || [abi::STRING_FROM_VALUE, abi::VALUE_FROM_STRING, abi::CLUMP_NAME].contains(&id) {
                continue; // 問いが要るもの
            }
            // 多すぎる場所と、足りない場所
            let get = |room: u32| {
                let (mut to, mut size) = ([0xAA_u8; 256], room);
                let answer = call!(host, GetProperty GET_PROPERTY(id, scope, element, to.as_mut_ptr().cast(), &mut size));
                assert!(to[room.min(need) as usize..].iter().all(|x| *x == 0xAA), "{id}: 場所の外に書いた");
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
                // 窓の作り方の答えは、置き場所（NSURL）と、組の名前。名前は、下で放す
                let mac = crate::window::cocoa::Cocoa::here().unwrap();
                for x in [&whole, &part] {
                    let place = std::ptr::with_exposed_provenance_mut(usize::from_le_bytes(x[..8].try_into().unwrap()));
                    // SAFETY: 受け取った側が、1 回だけ放す
                    unsafe { crate::window::cocoa::send!(mac, place, c"release"; ()) };
                }
            }
            if TAKEN.contains(&id) {
                let at = if id == abi::PARAMETER_INFO { 72 } else { need as usize - 8 };
                let pointer = |x: &[u8; 256]| usize::from_le_bytes(x[at..at + 8].try_into().unwrap()) as Ref;
                release(pointer(&whole));
                let mut second = part;
                second[need as usize - 1] = if id == abi::PARAMETER_INFO { second[need as usize - 1] } else { whole[need as usize - 1] };
                release(pointer(&second)); // 番地のいちばん上の 1 バイトは、いつも 0
            }
        }
    }
    let known = [
        abi::CLASS_INFO, abi::MAKE_CONNECTION, abi::SAMPLE_RATE, abi::PARAMETER_LIST, abi::PARAMETER_INFO, abi::STREAM_FORMAT, abi::ELEMENT_COUNT, abi::LATENCY,
        abi::SUPPORTED_CHANNELS, abi::MAX_FRAMES, abi::VALUE_STRINGS, abi::TAIL_TIME, abi::BYPASS, abi::LAST_RENDER_ERROR, abi::SET_RENDER_CALLBACK,
        abi::HOST_CALLBACKS, abi::ELEMENT_NAME, abi::STRING_FROM_VALUE, abi::CLUMP_NAME, abi::PRESENT_PRESET, abi::OFFLINE_RENDER, abi::VALUE_FROM_STRING,
        abi::INSPECTOR,
    ];
    // 窓は、macOS だけ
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
fn au_口の数と名前と受けられるチャンネルの数() {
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
fn au_形式は決まりのものだけを受け音を始めたら変えられない() {
    let host = Host::new(Product::of::<Gain>(), &[]);
    host.listen(&[abi::STREAM_FORMAT, abi::SAMPLE_RATE, abi::MAX_FRAMES]);
    let usual = abi::Format::usual(96000.0, 2);
    let set = |f: abi::Format| host.set(abi::STREAM_FORMAT, abi::INPUT, 0, &f);
    let bad = [
        abi::Format { kind: abi::four(b"aac "), ..usual },
        abi::Format { flags: abi::IS_FLOAT | abi::IS_PACKED, frame_bytes: 8, packet_bytes: 8, ..usual }, // 左右が交互に並ぶ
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
    assert_eq!(set(abi::Format { flags: usual.flags & !abi::IS_SEPARATE, ..abi::Format::usual(96000.0, 1) }), Answer::OK); // 1 チャンネルなら、並べ方は同じ
    let told = |id| Heard::Property(id, abi::INPUT, 0);
    assert_eq!(host.heard(), [told(abi::STREAM_FORMAT), told(abi::SAMPLE_RATE), told(abi::STREAM_FORMAT)]);
    assert_eq!(host.start(), Answer::FORMAT_NOT_SUPPORTED); // 入力が 1、出力が 2
    assert_eq!(set(usual), Answer::OK);
    assert_eq!(host.set(abi::SAMPLE_RATE, abi::OUTPUT, 0, &96000.0), Answer::OK);
    assert_eq!(host.get(abi::STREAM_FORMAT, abi::GLOBAL, 0), Ok(usual)); // 全体への問いは、出力のこと
    assert_eq!(host.start(), Answer::OK);
    host.heard();

    assert_eq!(set(usual), Answer::OK); // 同じものなら、始めたあとでもよい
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
    assert_eq!(host.set(abi::STREAM_FORMAT, abi::INPUT, 0, &1_u32), Answer::INVALID_VALUE); // 短い
    assert_eq!(call!(host, SetProperty SET_PROPERTY(abi::MAX_FRAMES, abi::GLOBAL, 0, null(), 4)), Answer::BAD_ARGUMENT);
}

#[test]
fn au_場所が取れないほど長いブロックを頼まれたら始められないと答える() {
    let host = Host::new(Product::of::<Gain>(), &[]);
    assert_eq!(host.set(abi::MAX_FRAMES, abi::GLOBAL, 0, &u32::MAX), Answer::OK);
    let answer = host.start(); // 触るまでは割り当てない OS もあるので、始められてもよい。落ちなければよい
    assert!([Answer::OK, Answer::NOT_STARTABLE].contains(&answer));
}

#[test]
fn au_バイパスの性質はつまみと同じもの() {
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
fn au_残響の長さは遅延を除いた秒で答え変わったら伝える() {
    let mut host = host::<Echo>(&[]);
    host.listen(&[abi::TAIL_TIME, abi::LATENCY]);
    assert!((host.global::<f64>(abi::TAIL_TIME) - 0.016).abs() < 1e-9);
    host.run(&Audio::new(64));
    host.rest();
    assert_eq!(host.heard(), []);
    assert_eq!(super::au::host::<Hum>(&[]).global::<f64>(abi::TAIL_TIME), 3600.0); // ずっと続く
    let late = super::au::host::<Late>(&[]);
    assert_eq!((late.global::<f64>(abi::LATENCY), late.global::<f64>(abi::TAIL_TIME)), (100.0 / 48000.0, 0.0));
}

// ---- 保存 ---------------------------------------------------------------------

/// ホストが持っている保存を、仕様だけを見て組み立てる。`change` は、決まりのものと違える所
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
fn au_保存は_clap_と同じ中身で決まりの表に入っている() {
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
fn au_違う製品や壊れた保存は読まず設定も変えない() {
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
    refuse(text("表ではない"));
    assert_eq!(host.load(null()), Answer::INVALID_VALUE);
    let nameless = saved(&good, &[("name", None), ("type", Some(Thing::Number(abi::four(b"aumf"))))]);
    assert_eq!(host.load(nameless), Answer::OK);
    release(nameless);
    assert_eq!(read(host.global::<abi::Preset>(abi::PRESENT_PRESET).name), "Untitled");
}

#[test]
fn au_読み込みの前に動かしたつまみは読み込んだ値を上書きしない() {
    let mut host = host::<Scope>(&[]);
    let table = saved(&rig::<Scope>(&[(LEVEL, 0.75)]).save(), &[]);
    host.turn(LEVEL, 0.25, 0);
    host.turn(LEVEL, 0.3, 10);
    assert_eq!(host.load(table), Answer::OK);
    release(table);
    host.turn(GAIN, 0.5, 0); // ほかのつまみが動いても、忘れたものは戻らない
    assert_eq!(host.run(&Audio::new(6400)).0[1][6399], 0.75);
    assert_eq!(host.value(LEVEL), 0.75);
}

#[test]
fn au_プリセットの名前は覚えるが初めから入っているものはない() {
    let host = host::<Gain>(&[]);
    let mine = abi::Preset { number: -1, name: text("Mine") };
    assert_eq!(host.set(abi::PRESENT_PRESET, abi::GLOBAL, 0, &mine), Answer::OK);
    assert_eq!(host.set(abi::PRESENT_PRESET, abi::GLOBAL, 0, &abi::Preset { number: 0, ..mine }), Answer::INVALID_VALUE);
    assert_eq!(host.set(abi::PRESENT_PRESET, abi::GLOBAL, 0, &abi::Preset { number: -1, name: null() }), Answer::INVALID_VALUE);
    release(mine.name);
    let now: abi::Preset = host.global(abi::PRESENT_PRESET);
    assert_eq!((now.number, read(now.name)), (-1, "Mine".into()));
}

// ---- ホストへの頼みごと --------------------------------------------------------

#[test]
fn au_作り直しが要るつまみはメインスレッドで始め直して新しい遅延を伝える() {
    let mut host = host::<Late>(&[]);
    host.listen(&[abi::LATENCY]);
    let input = Audio::noise(3200);
    host.run(&input);
    assert_eq!(host.turn(SIZE, 1.0, 0), Answer::OK);
    assert_eq!(host.global::<f64>(abi::LATENCY), 100.0 / 48000.0); // まだ前のまま鳴っている
    host.run(&input);
    assert_eq!(host.heard(), []);
    host.rest();
    assert_eq!(host.heard(), [Heard::Property(abi::LATENCY, abi::GLOBAL, 0)]);
    assert_eq!(host.global::<f64>(abi::LATENCY), 1000.0 / 48000.0);
    assert_eq!(host.run(&input).differs_at(&input.late(1000)), None);
    host.rest(); // 2 度は始め直さない
    assert_eq!(host.heard(), []);
    assert_eq!(host.turn(SIZE, 0.0, 0), Answer::OK); // 次の頼みごとも届く
    host.rest();
    assert_eq!(host.heard(), [Heard::Property(abi::LATENCY, abi::GLOBAL, 0)]);
}

#[test]
fn au_書き出しの印や保存で作り直しが要るならその場で済ませる() {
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
    assert_eq!(host.run(&input).differs_at(&input.late(1000)), None); // メインスレッドの手空きを待たない
}

#[test]
fn au_製品が決めた値はメインスレッドから_1_回だけホストに届く() {
    PLAN.set(vec![(1, 0.25), (9, 0.5), (20, 0.75)]);
    let mut host = host::<Pen>(&[]);
    host.run(&Audio::new(6400));
    assert_eq!(host.heard(), []); // 音声スレッドからは、伝えない
    assert_eq!([host.value(LEVEL), host.value(MODE)], [0.75, 2.0]);
    host.rest();
    let gesture = |param| [abi::BEGIN_GESTURE, abi::VALUE_CHANGE, abi::END_GESTURE].map(|kind| Heard::Param(kind, param));
    assert_eq!(host.heard(), [gesture(LEVEL), gesture(MODE)].concat());
    host.run(&Audio::new(64));
    host.rest();
    assert_eq!(host.heard(), []);
}

#[test]
fn au_知らせの中で自分を外しても落ちず外したあとは届かない() {
    unsafe extern "C" fn once(user: *mut c_void, _: *mut c_void, id: u32, _: u32, _: u32) {
        // SAFETY: user は、下で渡した Face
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
    // 頼んだときと違うものを付けて外そうとしても、外れない
    assert_eq!(call!(host, AddListener REMOVE_LISTENER_WITH_USER(abi::BYPASS, hear, null_mut())), Answer::OK);
    host.set(abi::BYPASS, abi::GLOBAL, 0, &0_u32);
    assert_eq!(host.heard(), [param, told]);
    assert_eq!(call!(host, AddListener REMOVE_LISTENER_WITH_USER(abi::BYPASS, hear, host.instance())), Answer::OK);
    host.set(abi::BYPASS, abi::GLOBAL, 0, &1_u32);
    assert_eq!(host.heard(), [param]);
}

// ---- 作るときと消すとき --------------------------------------------------------

#[test]
fn au_作れなければ_null_を返しない関数も_null_と答える() {
    let alive = ALIVE.get();
    assert!(make(Product::of::<Refuses>(), Some(mac())).is_null());
    assert!(make(Product::of::<Gain>(), None).is_null()); // 要る関数がない Mac
    // SAFETY: 見つからなかった、という答え
    assert!(unsafe { Mac::new(|name| if name == c"CFDataCreate" { null_mut() } else { fake::find(name) }) }.is_none());
    assert_eq!(ALIVE.get(), alive);
    let host = host::<Gain>(&[]);
    // SAFETY: host が消えるまでは生きている
    let lookup = unsafe { (*host.handle().plugin.cast::<abi::Interface>()).lookup };
    for selector in [0, 0x13, 0x14, 0x15, 0x101, -1] {
        // SAFETY: 同じ
        assert!(unsafe { lookup(selector) }.is_null(), "{selector}");
    }
}

#[test]
fn au_呼び鈴が鳴ったまま閉じても落ちない() {
    let mut host = host::<Late>(&[]);
    host.turn(SIZE, 1.0, 0);
    host.run(&Audio::new(64));
    // SAFETY: AU が消えるまでは生きている
    assert!(unsafe { &*host.bell }.waiting.load(Ordering::Relaxed) > 0);
    drop(host); // 始めたまま、頼みごとも残っている
}

#[test]
fn au_音を処理しながらメインスレッドで保存と読み込みとつまみの操作を続ける() {
    let states = [rig::<Late>(&[(GAIN, 0.2)]).save(), rig::<Late>(&[(MIX, 0.2), (MODE, 2.0), (SIZE, 1.0)]).save()];
    let tables = states.map(|state| saved(&state, &[]));
    let mut host = host::<Late>(&[]);
    host.listen(&[abi::LATENCY, abi::PRESENT_PRESET]);
    let (face, stop, rounds) = (host.face, AtomicBool::new(false), AtomicUsize::new(0));
    // SAFETY: AU が消えるまでは生きている
    let bell = unsafe { &*host.bell };
    let user = AtomicPtr::new((&raw mut *host.feed).cast::<c_void>());
    struct Sent<'a>(&'a mut Host);
    // SAFETY: このあと使うのは、このスレッドだけ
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
fn au_音声スレッドでメモリを確保も解放もしない() {
    let mut host = host::<Echo>(&[]);
    let (input, events) = (Audio::bursts(48000, 900, 3000, 66), moves(48000, 50, &ALL_KNOBS, 67));
    let before = alloc::calls();
    host.play(&input, &events, -3);
    assert_eq!(alloc::calls(), before);
}

// ---- 音符 -------------------------------------------------------------------

fn synth() -> Host {
    Host::new(product_of::<notes::Chimes>(&notes::SYNTH), &[])
}
/// 届くままのバイトの並び
fn midi(message: Message) -> [u32; 3] {
    let seven = |x: f32| (x * 127.0).round() as u32;
    match message {
        Message::On { key, force, .. } => [0x90, key.into(), seven(force)],
        Message::Off { key, force, .. } => [0x80, key.unwrap().into(), seven(force)],
        Message::Pedal { down, .. } => [0xb0, 64, if down { 127 } else { 0 }],
        Message::Bend(x) => {
            let x = 8192 + (x * 8192.0) as i32;
            [0xe0, x as u32 & 127, x as u32 >> 7]
        }
        Message::Wheel(x) => [0xb0, 1, seven(x)],
        Message::Cut { .. } => [0xb0, 120, 0],
        Message::Calm { .. } => [0xb0, 121, 0],
    }
}
fn strike(face: Face, message: Message, time: usize) -> Answer {
    let [status, a, b] = midi(message);
    call!(face, Midi MIDI(status, a, b, time as u32))
}

#[test]
fn au_音符が届く() {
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

#[test]
fn au_楽器の口() {
    let host = synth();
    assert_eq!([abi::INPUT, abi::OUTPUT].map(|scope| host.get::<u32>(abi::ELEMENT_COUNT, scope, 0)), [Ok(0), Ok(1)]);
    assert_eq!(host.global::<u32>(abi::INSTRUMENT_COUNT), 0);
    let channels: Vec<abi::Channels> = host.list(abi::SUPPORTED_CHANNELS);
    assert!(!channels.is_empty() && channels.iter().all(|x| x.input == 0 && x.output > 0));
    assert_eq!(strike(host.face, Message::Bend(0.0), 0), Answer::NOT_STARTED);
    assert_eq!(host.start(), Answer::OK);
    // 使わないもの：プログラムの切り替え、長い知らせ
    assert_eq!(call!(host, Midi MIDI(0xc0, 5, 0, 0)), Answer::OK);
    assert_eq!(call!(host, MidiLong MIDI_LONG([0xf0_u8, 0xf7].as_ptr(), 2)), Answer::OK);

    // 音符を受け取らない製品には、入口がない
    let plain = self::host::<Gain>(&[]);
    let lookup = |selector| {
        // SAFETY: 入口が返したもの
        unsafe { ((*plain.handle().plugin.cast::<abi::Interface>()).lookup)(selector) }
    };
    assert!(lookup(abi::MIDI).is_null() && lookup(abi::MIDI_LONG).is_null() && !lookup(abi::RENDER).is_null());
    assert_eq!(plain.get::<u32>(abi::INSTRUMENT_COUNT, abi::GLOBAL, 0), Err(Answer::INVALID_PROPERTY));
}

/// 画面の鍵盤のように、別のスレッドから弾かれても、鳴りっぱなしにならない
#[test]
fn au_別のスレッドから弾いても残らない() {
    let mut host = synth();
    assert_eq!(host.start(), Answer::OK);
    let (face, ended) = (host.face, &AtomicBool::new(false));
    let frames = 256;
    let mut out = Audio::new(frames);
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let face = face; // 中のポインターだけでなく、全部を持っていく
            for i in 0..20_000 {
                let key = 40 + (i % 40) as u8;
                strike(face, Message::On { channel: 0, key, force: 1.0 }, 0);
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

/// 置き場より多く届いたら、弾けない分があっても、鳴りっぱなしにはしない
#[test]
fn au_音符があふれたら全部離す() {
    let mut host = synth();
    assert_eq!(host.start(), Answer::OK);
    let mut out = Audio::new(512);
    strike(host.face, Message::Pedal { channel: 0, down: true }, 0);
    for i in 0..1500 {
        strike(host.face, Message::On { channel: (i / 128) as u8, key: (i % 128) as u8, force: 1.0 }, 0);
    }
    for _ in 0..100 {
        host.block(0, 512, &mut out.0.each_mut().map(|c| c.as_mut_ptr()));
    }
    assert!(host.silent);
    strike(host.face, Message::On { channel: 0, key: 60, force: 1.0 }, 0);
    host.block(0, 512, &mut out.0.each_mut().map(|c| c.as_mut_ptr()));
    assert!(!host.silent);
    strike(host.face, Message::Off { channel: Some(0), key: Some(60), force: 0.0 }, 0);
    for _ in 0..100 {
        host.block(0, 512, &mut out.0.each_mut().map(|c| c.as_mut_ptr()));
    }
    assert!(host.silent, "ペダルが踏まれたままになっている");
}
