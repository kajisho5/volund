//! A screen reader on Windows, as another program sees the window: through UI Automation, from a thread of its own

use super::super::view::SAMPLE;
use super::{Found, Peer, wait_for_clock};
use crate::view::screen::Screen;
use crate::view::screen::aloud::{Aloud, Is, Who, Wish};
use crate::view::sheet::LIGHT;
use crate::window::uia::Reader as Provider;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};

type Object = *mut c_void;
type Id = [u32; 4];
#[repr(C)]
#[derive(Clone, Copy)]
struct Variant {
    kind: u16,
    nothing: [u16; 3],
    what: [u64; 2],
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(nothing: *const c_void, how: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const Id, outer: Object, context: u32, id: *const Id, to: *mut Object) -> i32;
}
#[link(name = "oleaut32")]
unsafe extern "system" {
    fn SysAllocStringLen(text: *const u16, count: u32) -> *mut u16;
    fn SysStringLen(text: *const u16) -> u32;
    fn SysFreeString(text: *mut u16);
}
#[link(name = "user32")]
unsafe extern "system" {
    fn ClientToScreen(window: Object, point: *mut [i32; 2]) -> i32;
    fn WindowFromPoint(point: Point) -> Object;
}

fn on_screen(window: usize, x: f32, y: f32) -> Point {
    let mut at = [x as i32, y as i32];
    // SAFETY: the window is alive
    unsafe { ClientToScreen(std::ptr::without_provenance_mut(window), &raw mut at) };
    Point { x: at[0], y: at[1] }
}

// As they lie in memory
const CLASS: Id = [0xff48_dba4, 0x4201_60ef, 0x1054_87aa, 0x4e59_ef3e];
const AUTOMATION: Id = [0x30cb_e57d, 0x452a_d9d0, 0xc57a_13ab, 0xee25_48ac];

const RANGE: i32 = 10003;
const TEXT: i32 = 10002;
const INVOKE: i32 = 10000;
const TOGGLE: i32 = 10015;

/// Calls the function at that place in the table of an object
macro_rules! call {
    ($object:expr, $place:literal $(, $arg:expr => $t:ty)*) => {
        // With `let`, an object that was only just asked for would be given back before the call
        match $object {
            object => {
                let object: Object = object;
                // SAFETY: the object is alive, and the place and the types are those in the header of Windows
                unsafe {
                    let at = *(*object.cast::<*const *const c_void>()).add($place);
                    std::mem::transmute::<*const c_void, unsafe extern "system" fn(Object $(, $t)*) -> i32>(at)(object $(, $arg)*)
                }
            }
        }
    };
}
/// The object that a function gave, or None
macro_rules! given {
    ($object:expr, $place:literal $(, $arg:expr => $t:ty)*) => {{
        let mut to: Object = null_mut();
        let answer = call!($object, $place $(, $arg => $t)*, &raw mut to => *mut Object);
        (answer == 0 && !to.is_null()).then(|| Kept(to))
    }};
}
struct Kept(Object);
impl Drop for Kept {
    fn drop(&mut self) {
        call!(self.0, 2);
    }
}
fn text(from: *mut u16) -> String {
    if from.is_null() {
        return String::new();
    }
    // SAFETY: a text of the OS, with its length. Given back after it was copied
    unsafe {
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(from, SysStringLen(from) as usize));
        SysFreeString(from);
        text
    }
}

/// The window, as UI Automation gives it
struct Client {
    root: Kept,
    all: Kept, // the condition that everything meets
    automation: Kept,
}
impl Client {
    fn new(window: usize) -> Self {
        let mut to = null_mut();
        // SAFETY: everything that is passed lives until the call ends. 0: the threads are free. 1: in this program
        unsafe {
            assert!(CoInitializeEx(null_mut(), 0) >= 0);
            assert_eq!(CoCreateInstance(&CLASS, null_mut(), 1, &AUTOMATION, &raw mut to), 0);
        }
        let automation = Kept(to);
        let root = given!(automation.0, 6, std::ptr::without_provenance_mut(window) => Object).expect("the window is not found");
        Client { root, all: given!(automation.0, 21).unwrap(), automation }
    }
    fn property(item: &Kept, what: i32) -> Variant {
        let mut to = Variant { kind: 0, nothing: [0; 3], what: [0; 2] };
        assert_eq!(call!(item.0, 11, what => i32, 0 => i32, &raw mut to => *mut Variant), 0, "property {what}");
        to
    }
    fn text(item: &Kept, what: i32) -> String {
        let found = Self::property(item, what);
        if found.kind == 8 { text(std::ptr::with_exposed_provenance_mut(found.what[0] as usize)) } else { String::new() }
    }
    fn items(&self) -> Vec<Kept> {
        let list = given!(self.root.0, 6, 2 => i32, self.all.0 => Object).expect("there is nothing in the window");
        let mut count = 0;
        assert_eq!(call!(list.0, 3, &raw mut count => *mut i32), 0);
        (0..count).map(|i| given!(list.0, 4, i => i32).unwrap()).collect()
    }
    fn find(&self, name: &str) -> Kept {
        self.items().into_iter().find(|item| Self::text(item, 30005) == name).unwrap_or_else(|| panic!("there is no {name}"))
    }
    /// What it can do. UI Automation gives an object that only knows its own kind; the functions are behind the interface with this name
    fn pattern(item: &Kept, what: i32) -> Option<Kept> {
        let id = match what {
            RANGE => [0x5921_3f4f, 0x49e5_7346, 0x5580_20b1, 0x48a1_8759],
            TEXT => [0xa94c_d8b1, 0x4cd6_0844, 0x0564_2d9d, 0xe939_ab37],
            INVOKE => [0xfb37_7fbe, 0x46d5_8ea6, 0x9964_739c, 0x5930_2d64],
            _ => [0x94cf_8058, 0x4ab9_9b8d, 0xd04c_fd8b, 0x708c_3ca3],
        };
        given!(item.0, 16, what => i32).map(|pattern| interface(&pattern, id).expect("a pattern without its functions"))
    }
}

/// Runs it on a thread of its own, while this one hands out the messages, as a DAW does
fn ask<T: Send>(window: usize, what: impl FnOnce(&Client) -> T + Send) -> T {
    std::thread::scope(|scope| {
        let asks = scope.spawn(move || {
            let answer = what(&Client::new(window));
            // SAFETY: goes with the call in new(). Everything that was given has been given back
            unsafe { CoUninitialize() };
            answer
        });
        while !asks.is_finished() {
            wait_for_clock();
        }
        asks.join().unwrap_or_else(|why| std::panic::resume_unwind(why))
    })
}

pub struct Reader(usize);
impl Reader {
    pub fn new(window: usize) -> Self {
        Reader(window)
    }
    /// The name of the window
    pub fn title(&self) -> String {
        ask(self.0, |client| Client::text(&client.root, 30005))
    }
    /// Everything in the window, in order
    pub(super) fn all(&self) -> Vec<Found> {
        let corner = on_screen(self.0, 0.0, 0.0);
        ask(self.0, |client| {
            let one = |item: Kept| {
                let mut area = [0_i32; 4];
                assert_eq!(call!(item.0, 43, &raw mut area => *mut [i32; 4]), 0);
                let value = Client::pattern(&item, TEXT).map(|value| {
                    let mut to = null_mut();
                    assert_eq!(call!(value.0, 4, &raw mut to => *mut *mut u16), 0);
                    text(to)
                });
                let number = Client::pattern(&item, RANGE).map(|range| {
                    let mut all = [0.0; 3];
                    let [now, end, start] = &mut all;
                    assert_eq!((call!(range.0, 4, now => *mut f64), call!(range.0, 6, end => *mut f64), call!(range.0, 7, start => *mut f64)), (0, 0, 0));
                    assert_eq!(all[2].to_bits(), 0);
                    (all[0], all[1])
                });
                let on = Client::pattern(&item, TOGGLE).map(|toggle| {
                    let mut on = -1;
                    assert_eq!(call!(toggle.0, 4, &raw mut on => *mut i32), 0);
                    on == 1
                });
                let area = [area[0] - corner.x, area[1] - corner.y, area[2] - corner.x, area[3] - corner.y].map(|x| x as f32);
                Found { name: Client::text(&item, 30005), help: Client::text(&item, 30013), value, number, on, area }
            };
            client.items().into_iter().map(one).collect()
        })
    }
    pub fn press(&self, name: &str) {
        ask(self.0, |client| {
            let item = client.find(name);
            let pattern = Client::pattern(&item, INVOKE).or_else(|| Client::pattern(&item, TOGGLE)).expect("it cannot be pressed");
            assert_eq!(call!(pattern.0, 3), 0);
        });
        wait_for_clock();
    }
    pub fn put(&self, name: &str, to: f64) {
        ask(self.0, |client| assert_eq!(call!(Client::pattern(&client.find(name), RANGE).unwrap().0, 3, to => f64), 0));
        wait_for_clock();
    }
    pub fn write(&self, name: &str, words: &str) {
        ask(self.0, |client| {
            let words: Vec<u16> = words.encode_utf16().collect();
            // SAFETY: that many letters are there
            let words = unsafe { SysAllocStringLen(words.as_ptr(), words.len() as u32) };
            assert_eq!(call!(Client::pattern(&client.find(name), TEXT).unwrap().0, 3, words => *mut u16), 0);
            // SAFETY: made above
            unsafe { SysFreeString(words) };
        });
        wait_for_clock();
    }
    pub fn focus(&self, name: &str) {
        ask(self.0, |client| assert_eq!(call!(client.find(name).0, 3), 0));
        wait_for_clock();
    }
    /// The name of what has the keys
    pub fn focused(&self) -> Option<String> {
        ask(self.0, |client| client.items().iter().find(|item| Client::property(item, 30008).what[0] as u16 != 0).map(|item| Client::text(item, 30005)))
    }
    /// What is at that pixel of the window. None if a window of another program lies over it
    pub fn at(&self, x: f32, y: f32) -> Option<String> {
        let at = on_screen(self.0, x, y);
        // SAFETY: it may be asked at any time
        let on_top = unsafe { WindowFromPoint(at) };
        let ask = || ask(self.0, |client| given!(client.automation.0, 7, at => Point).map(|item| Client::text(&item, 30005)).unwrap_or_default());
        (on_top.addr() == self.0).then(ask)
    }
    /// What the reader is told while that happens: what the keys went to, and what changed
    pub fn hears(&self, what: impl FnOnce()) -> Option<Vec<String>> {
        HEARD.lock().unwrap().clear();
        let window = self.0;
        // The one who listens stays until everything has been said
        let (ready, is_ready) = std::sync::mpsc::channel();
        let (done, is_done) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|scope| {
            let listens = scope.spawn(move || {
                let client = Client::new(window);
                let what = [30047_i32, 30045, 30086, 30005];
                let ear = |i: usize| (&raw const EARS[i]).cast_mut().cast::<c_void>();
                assert_eq!(call!(client.automation.0, 39, null_mut() => Object, ear(0) => Object), 0);
                assert_eq!(call!(client.automation.0, 34, client.root.0 => Object, 7 => i32, null_mut() => Object, ear(1) => Object, what.as_ptr() => *const i32, 4 => i32), 0);
                ready.send(()).unwrap();
                let _ = is_done.recv();
                call!(client.automation.0, 41);
                drop(client);
                // SAFETY: goes with the call in new()
                unsafe { CoUninitialize() };
            });
            while is_ready.try_recv().is_err() {
                assert!(!listens.is_finished(), "it cannot listen");
                wait_for_clock();
            }
            what();
            (0..30).for_each(|_| wait_for_clock());
            drop(done);
            while !listens.is_finished() {
                wait_for_clock();
            }
        });
        Some(HEARD.lock().unwrap().clone())
    }
}

// ---- What UI Automation calls when something happened ----

static HEARD: Mutex<Vec<String>> = Mutex::new(Vec::new());
#[repr(C)]
struct Ear {
    query: unsafe extern "system" fn(Object, *const Id, *mut Object) -> i32,
    count: [unsafe extern "system" fn(Object) -> u32; 2],
    hear: *const c_void,
}
// SAFETY: it is only read
unsafe impl Sync for Ear {}
static FOCUSED: Ear = Ear { query, count: [count; 2], hear: focused as *const c_void };
static CHANGED: Ear = Ear { query, count: [count; 2], hear: changed as *const c_void };
static EARS: [&Ear; 2] = [&FOCUSED, &CHANGED];

unsafe extern "system" fn query(this: Object, id: *const Id, to: *mut Object) -> i32 {
    const UNKNOWN: Id = [0, 0, 0xc0, 0x4600_0000];
    const FOCUS: Id = [0xc270_f6b5, 0x4290_5c69, 0x7f7a_4597, 0x6894_1697];
    const CHANGE: Id = [0x40cd_37d4, 0x4b0c_c756, 0xdfbd_6f8c, 0x503b_b1ee];
    // SAFETY: the OS passes correct pointers, and this is one of EARS
    unsafe {
        let own = if std::ptr::eq(*this.cast::<*const Ear>(), &raw const FOCUSED) { FOCUS } else { CHANGE };
        let id = id.read_unaligned();
        let is_known = id == UNKNOWN || id == own;
        to.write(if is_known { this } else { null_mut() });
        if is_known { 0 } else { 0x8000_4002_u32 as i32 }
    }
}
unsafe extern "system" fn count(_this: Object) -> u32 {
    1
}
unsafe extern "system" fn focused(_this: Object, item: Object) -> i32 {
    let item = std::mem::ManuallyDrop::new(Kept(item));
    // The keys of the whole computer are told here, also those of other programs
    if Client::property(&item, 30002).what[0] as u32 == std::process::id() {
        HEARD.lock().unwrap().push(format!("focus {}", Client::text(&item, 30005)));
    }
    0
}
unsafe extern "system" fn changed(_this: Object, item: Object, what: i32, now: Variant) -> i32 {
    let item = std::mem::ManuallyDrop::new(Kept(item));
    let now = match now.kind {
        3 => (now.what[0] as i32).to_string(),
        5 => format!("{:.1}", f64::from_bits(now.what[0])),
        // SAFETY: a text of the OS. It stays the OS's
        8 => unsafe {
            let from = std::ptr::with_exposed_provenance::<u16>(now.what[0] as usize);
            String::from_utf16_lossy(std::slice::from_raw_parts(from, SysStringLen(from) as usize))
        },
        _ => String::new(),
    };
    HEARD.lock().unwrap().push(format!("{} {} {now}", Client::text(&item, 30005), match what { 30047 => "number", 30045 => "value", 30086 => "on", _ => "name" }));
    0
}

// ---- Without a client in between: every function of every interface ----

const FAILURE: [i32; 3] = [0x8000_4002_u32 as i32, 0x8004_0201_u32 as i32, 0x8013_1509_u32 as i32]; // no such interface, not there any more, not possible

fn interface(of: &Kept, id: Id) -> Option<Kept> {
    given!(of.0, 0, &raw const id => *const Id)
}
const SIMPLE: Id = [0xd6dd_68d1, 0x4332_86fd, 0xbe9a_6686, 0x4cd2_a2de];
const FRAGMENT: Id = [0xf706_3da8, 0x439c_8359, 0xc5bb_9792, 0x877d_9a29];
const ROOT: Id = [0x620c_e2a5, 0x40a9_ab8f, 0x3cde_cb86, 0x589b_5975];

fn said(node: &Kept, what: i32) -> Variant {
    let mut to = Variant { kind: 99, nothing: [0; 3], what: [0; 2] };
    assert_eq!(call!(node.0, 5, what => i32, &raw mut to => *mut Variant), 0, "property {what}");
    to
}
fn said_text(node: &Kept, what: i32) -> String {
    let found = said(node, what);
    assert_eq!(found.kind, 8, "property {what}");
    text(std::ptr::with_exposed_provenance_mut(found.what[0] as usize))
}
fn step(from: &Kept, way: i32) -> Option<Kept> {
    given!(interface(from, FRAGMENT).unwrap().0, 3, way => i32).map(|to| interface(&to, SIMPLE).unwrap())
}

/// The window answers to the letter, whatever is asked, and what is asked for reaches it. After it is closed, everything still held says that it is not there
#[test]
fn window_every_interface_for_screen_readers_answers() {
    let values: Vec<f64> = SAMPLE.params.iter().map(crate::glue::ParamInfo::default_host).collect();
    let screen = Screen::new(&SAMPLE, LIGHT, 1.0, &values);
    let (aloud, peer) = (Arc::new(Aloud::default()), Peer::new());
    aloud.tell(screen.aloud());
    let reader = Provider::new(aloud.clone(), std::ptr::without_provenance_mut(peer.parent));
    let root = Kept(reader.node());
    let told = screen.aloud();

    let mut options = 0;
    assert_eq!((call!(root.0, 3, &raw mut options => *mut i32), options), (0, 2));
    assert!(given!(root.0, 6).is_some(), "the window has nobody behind it");
    assert_eq!((said_text(&root, 30005), said(&root, 30003).what[0]), (told.title.to_string(), 50033));
    assert!(step(&root, 0).is_none() && step(&root, 1).is_none());

    // What lies at a place of the screen
    let whole = interface(&root, ROOT).unwrap();
    for item in &told.items {
        let [left, top, right, bottom] = item.area;
        let at = on_screen(peer.parent, (left + right) * 0.5, (top + bottom) * 0.5);
        let found = given!(whole.0, 3, at.x.into() => f64, at.y.into() => f64).unwrap();
        assert_eq!(said_text(&interface(&found, SIMPLE).unwrap(), 30005), item.title());
    }

    // Forward and backward it is the same row
    let forward: Vec<Kept> = std::iter::successors(step(&root, 3), |item| step(item, 1)).collect();
    let mut backward: Vec<String> = std::iter::successors(step(&root, 4), |item| step(item, 2)).map(|item| said_text(&item, 30011)).collect();
    backward.reverse();
    assert_eq!(forward.iter().map(|item| said_text(item, 30011)).collect::<Vec<_>>(), backward);
    assert_eq!(forward.len(), told.items.len());

    for (node, item) in forward.iter().zip(&told.items) {
        assert_eq!(said_text(node, 30005), item.title());
        assert_eq!((said(node, 30009).what[0] as u16 != 0, said(node, 30008).what[0]), (item.keys, 0));
        assert_eq!(said_text(&step(node, 0).unwrap(), 30005), told.title);
        assert!(interface(node, ROOT).is_none(), "only the window is the root");
        let fragment = interface(node, FRAGMENT).unwrap();
        assert!(given!(fragment.0, 8).is_some());
        assert_eq!(call!(fragment.0, 7), 0);
        assert_eq!(aloud.wishes(), [(item.who, Wish::Focus)]);

        let (is_value, is_switch) = (item.is == Is::Value, item.is == Is::Switch);
        let there = [(INVOKE, item.is == Is::Button), (RANGE, is_value), (TEXT, is_value), (TOGGLE, is_switch), (10010, false), (10004, false)];
        for (what, want) in there {
            let pattern = given!(node.0, 4, what => i32);
            assert_eq!(pattern.is_some(), want, "{} {what}", item.name);
            let Some(pattern) = pattern else { continue };
            // From there back to the node, and to another of its interfaces
            assert_eq!(said_text(&interface(&pattern, SIMPLE).unwrap(), 30005), item.title());
            match what {
                INVOKE | TOGGLE => {
                    assert_eq!(call!(pattern.0, 3), 0);
                    assert_eq!(aloud.wishes(), [(item.who, Wish::Press)]);
                }
                TEXT => {
                    let (mut words, mut fixed) = (null_mut(), 9);
                    assert_eq!((call!(pattern.0, 4, &raw mut words => *mut *mut u16), call!(pattern.0, 5, &raw mut fixed => *mut i32)), (0, 0));
                    assert_eq!((text(words), fixed), (item.value.clone(), 0));
                    let words: Vec<u16> = "3 dB\0".encode_utf16().collect();
                    assert_eq!(call!(pattern.0, 3, words.as_ptr() => *const u16), 0);
                    assert_eq!(aloud.wishes(), [(item.who, Wish::Write("3 dB".into()))]);
                    assert_ne!(call!(pattern.0, 3, null() => *const u16), 0);
                }
                _ => {
                    let mut all = [f64::NAN; 5];
                    let [now, end, start, leap, little] = &mut all;
                    for (answer, to) in [(call!(pattern.0, 4, now => *mut f64), 0), (call!(pattern.0, 6, end => *mut f64), 0), (call!(pattern.0, 7, start => *mut f64), 0), (call!(pattern.0, 8, leap => *mut f64), 0), (call!(pattern.0, 9, little => *mut f64), 0)] {
                        assert_eq!(answer, to);
                    }
                    let way = item.way.unwrap();
                    assert_eq!(all, [way.now, way.end, 0.0, if way.is_step { 1.0 } else { 10.0 }, 1.0]);
                    assert_eq!(call!(pattern.0, 3, 12.5 => f64), 0);
                    assert_eq!(aloud.wishes(), [(item.who, Wish::Put(12.5))]);
                }
            }
        }
    }
    let mut on = 9;
    let i = told.items.iter().position(|item| item.is == Is::Switch).unwrap();
    let toggle = given!(forward[i].0, 4, TOGGLE => i32).unwrap();
    assert_eq!((call!(toggle.0, 4, &raw mut on => *mut i32), on), (0, i32::from(told.items[i].on)));

    // A list is open: its rows are told as one of so many, and what was there before is not there now
    let mut open = Screen::new(&SAMPLE, LIGHT, 1.0, &values);
    open.grant(told.items.iter().find(|item| item.name == "Room").unwrap().who, Wish::Press, &mut Vec::new());
    aloud.tell(open.aloud());
    assert!(FAILURE.contains(&call!(toggle.0, 3)));
    let rows: Vec<Kept> = std::iter::successors(step(&root, 3), |item| step(item, 1)).collect();
    assert_eq!(rows.len(), 4);
    for (i, row) in rows.into_iter().enumerate() {
        assert_eq!((said(&row, 30152).what[0], said(&row, 30153).what[0]), (i as u64 + 1, 4));
        let choice = given!(row.0, 4, 10010 => i32).unwrap();
        assert_eq!((call!(choice.0, 6, &raw mut on => *mut i32), on == 1), (0, open.aloud().items[i].on));
        assert_eq!(call!(choice.0, 3), 0);
        assert_eq!(aloud.wishes(), [(Who::Row(i), Wish::Focus)]);
        assert!(FAILURE.contains(&call!(choice.0, 4)) && FAILURE.contains(&call!(choice.0, 5)));
    }
    aloud.tell(told.clone());

    reader.close();
    let mut to = Variant { kind: 0, nothing: [0; 3], what: [0; 2] };
    for node in forward.iter().chain([&root]) {
        assert!(FAILURE.contains(&call!(node.0, 5, 30005 => i32, &raw mut to => *mut Variant)));
        assert!(given!(node.0, 4, RANGE => i32).is_none());
    }
    assert!(FAILURE.contains(&call!(toggle.0, 3)) && aloud.wishes().is_empty());
    // Every count was given back, so nothing of it stays in memory
    drop((toggle, forward, whole, root, reader));
    assert_eq!(Arc::strong_count(&aloud), 1);
}
