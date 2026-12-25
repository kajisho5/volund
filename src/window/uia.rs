//! What a screen reader finds on Windows: UI Automation asks, on its own threads, and the answers come from what the window has written down
//! ([`Aloud`]). The two libraries it takes are loaded when the first reader asks, so a window without one pays nothing

use crate::runtime::instance::shielded;
use crate::view::screen::aloud::{Aloud, Is, Item, Who, Wish};
use std::cell::OnceCell;
use std::ffi::{c_char, c_void};
use std::mem::offset_of;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

type Handle = *mut c_void;
type Id = [u32; 4]; // a GUID, as it lies in memory

#[link(name = "user32")]
unsafe extern "system" {
    fn ClientToScreen(window: Handle, point: *mut [i32; 2]) -> i32;
    fn ScreenToClient(window: Handle, point: *mut [i32; 2]) -> i32;
    fn GetClientRect(window: Handle, area: *mut [i32; 4]) -> i32;
    fn LogicalToPhysicalPointForPerMonitorDPI(window: Handle, point: *mut [i32; 2]) -> i32;
    fn PhysicalToLogicalPointForPerMonitorDPI(window: Handle, point: *mut [i32; 2]) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, nothing: Handle, flags: u32) -> Handle;
    fn GetProcAddress(module: Handle, name: *const c_char) -> *const c_void;
    fn GetModuleHandleExW(flags: u32, name: *const c_void, module: *mut Handle) -> i32;
}

/// Written as in the documents of Microsoft: 8-4-4 digits, then the 8 bytes
const fn id(a: u32, b: u16, c: u16, d: [u8; 8]) -> Id {
    [a, b as u32 | (c as u32) << 16, u32::from_le_bytes([d[0], d[1], d[2], d[3]]), u32::from_le_bytes([d[4], d[5], d[6], d[7]])]
}
const UNKNOWN: Id = id(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const IS_SIMPLE: Id = id(0xd6dd_68d1, 0x86fd, 0x4332, [0x86, 0x66, 0x9a, 0xbe, 0xde, 0xa2, 0xd2, 0x4c]);
const IS_FRAGMENT: Id = id(0xf706_3da8, 0x8359, 0x439c, [0x92, 0x97, 0xbb, 0xc5, 0x29, 0x9a, 0x7d, 0x87]);
const IS_ROOT: Id = id(0x620c_e2a5, 0xab8f, 0x40a9, [0x86, 0xcb, 0xde, 0x3c, 0x75, 0x59, 0x9b, 0x58]);
const IS_INVOKE: Id = id(0x54fc_b24b, 0xe18e, 0x47a2, [0xb4, 0xd3, 0xec, 0xcb, 0xe7, 0x75, 0x99, 0xa2]);
const IS_RANGE: Id = id(0x36dc_7aef, 0x33e6, 0x4691, [0xaf, 0xe1, 0x2b, 0xe7, 0x27, 0x4b, 0x3d, 0x33]);
const IS_TOGGLE: Id = id(0x56d0_0bd0, 0xc4f4, 0x433c, [0xa8, 0x36, 0x1a, 0x52, 0xa5, 0x7e, 0x08, 0x92]);
const IS_VALUE: Id = id(0xc793_5180, 0x6fb3, 0x4201, [0xb1, 0x74, 0x7d, 0xf7, 0x3a, 0xdb, 0xf6, 0x4a]);
const IS_CHOICE: Id = id(0x2aca_d808, 0xb2d4, 0x452d, [0xa4, 0x07, 0x91, 0xff, 0x1a, 0xd1, 0x67, 0xb2]);

const OK: i32 = 0;
const NO_INTERFACE: i32 = 0x8000_4002_u32 as i32;
const FAILED: i32 = 0x8000_4005_u32 as i32;
const NOT_THERE: i32 = 0x8004_0201_u32 as i32; // UIA_E_ELEMENTNOTAVAILABLE
const NOT_POSSIBLE: i32 = 0x8013_1509_u32 as i32; // UIA_E_INVALIDOPERATION

pub(super) const ROOT: i32 = -25; // UiaRootObjectId

/// VARIANT. 24 bytes where a pointer has 8
#[repr(C)]
#[derive(Clone, Copy)]
struct Variant {
    kind: u16,
    nothing: [u16; 3],
    what: [u64; 2],
}
const _: () = assert!(size_of::<Variant>() == 24);
impl Variant {
    const EMPTY: Self = Variant::new(0, 0);
    const fn new(kind: u16, what: u64) -> Self {
        Variant { kind, nothing: [0; 3], what: [what, 0] }
    }
    fn number(x: i32) -> Self {
        Self::new(3, u64::from(x as u32))
    }
    fn real(x: f64) -> Self {
        Self::new(5, x.to_bits())
    }
    fn flag(on: bool) -> Self {
        Self::new(11, if on { 0xffff } else { 0 })
    }
    /// Whoever receives it gives it back
    fn text(uia: &Uia, text: &str) -> Self {
        Self::new(8, uia.letters(text).expose_provenance() as u64)
    }
}

// ---- The two libraries ----

macro_rules! library {
    ($($name:ident: $real:literal($($arg:ty),*) -> $r:ty,)*) => {
        /// The functions of uiautomationcore.dll and oleaut32.dll
        struct Uia { $($name: unsafe extern "system" fn($($arg),*) -> $r),* }
        impl Uia {
            fn load(files: [Handle; 2]) -> Option<Self> {
                Some(Uia { $($name: {
                    // SAFETY: both are open libraries. The name ends in 0
                    let at = files.iter().map(|file| unsafe { GetProcAddress(*file, $real.as_ptr()) }).find(|at| !at.is_null())?;
                    // SAFETY: the types are those in the documents of Microsoft
                    unsafe { std::mem::transmute::<*const c_void, unsafe extern "system" fn($($arg),*) -> $r>(at) }
                }),* })
            }
        }
    };
}
library! {
    answer: c"UiaReturnRawElementProvider"(Handle, usize, isize, *mut c_void) -> isize,
    host_of: c"UiaHostProviderFromHwnd"(Handle, *mut *mut c_void) -> i32,
    is_heard: c"UiaClientsAreListening"() -> i32,
    happened: c"UiaRaiseAutomationEvent"(*mut c_void, i32) -> i32,
    changed: c"UiaRaiseAutomationPropertyChangedEvent"(*mut c_void, i32, Variant, Variant) -> i32,
    rebuilt: c"UiaRaiseStructureChangedEvent"(*mut c_void, i32, *const i32, i32) -> i32,
    let_go: c"UiaDisconnectProvider"(*mut c_void) -> i32,
    clear: c"VariantClear"(*mut Variant) -> i32,
    new_text: c"SysAllocStringLen"(*const u16, u32) -> *mut u16,
    new_list: c"SafeArrayCreateVector"(u16, i32, u32) -> *mut c_void,
    put: c"SafeArrayPutElement"(*mut c_void, *const i32, *const c_void) -> i32,
}
impl Uia {
    fn get() -> Option<&'static Self> {
        static ONE: OnceLock<Option<Uia>> = OnceLock::new();
        ONE.get_or_init(|| {
            const SYSTEM_ONLY: u32 = 0x800; // from the folder of Windows, and from nowhere else
            const FOR_GOOD: u32 = 4 | 1; // looks it up by address, and it is never unloaded
            let open = |name: &str| {
                let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
                // SAFETY: the name ends in 0
                unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), SYSTEM_ONLY) }
            };
            let files = [open("uiautomationcore.dll"), open("oleaut32.dll")];
            let uia = files.iter().all(|file| !file.is_null()).then(|| Uia::load(files)).flatten()?;
            let mut this = null_mut();
            // A reader may hold on to what it was given for longer than the host keeps this file loaded
            // SAFETY: the address is in this file
            (unsafe { GetModuleHandleExW(FOR_GOOD, query::<SIMPLE> as *const c_void, &raw mut this) } != 0).then_some(uia)
        }).as_ref()
    }
    fn letters(&self, text: &str) -> *mut u16 {
        let text: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: it copies that many letters
        unsafe { (self.new_text)(text.as_ptr(), text.len() as u32) }
    }
}

// ---- One thing in the window ----

/// The tables of functions, one per interface, are lined up at the head, as in the VST3 interface
#[repr(C)]
struct Node {
    simple: &'static Simple,
    fragment: &'static Fragment,
    root: &'static Root,
    invoke: &'static Invoke,
    range: &'static Range,
    toggle: &'static Toggle,
    value: &'static Value,
    choice: &'static Choice,
    references: AtomicU32,
    who: Option<Who>, // None is the window
    link: Arc<Link>,
}
/// What all of them share
struct Link {
    aloud: Arc<Aloud>,
    window: usize,
    uia: &'static Uia,
}
const SIMPLE: usize = offset_of!(Node, simple);
const FRAGMENT: usize = offset_of!(Node, fragment);
const WHOLE: usize = offset_of!(Node, root);
const INVOKE: usize = offset_of!(Node, invoke);
const RANGE: usize = offset_of!(Node, range);
const TOGGLE: usize = offset_of!(Node, toggle);
const VALUE: usize = offset_of!(Node, value);
const CHOICE: usize = offset_of!(Node, choice);

impl Node {
    /// The reference count is 1. The pointer is to its first interface
    fn make(link: &Arc<Link>, who: Option<Who>) -> *mut c_void {
        Box::into_raw(Box::new(Node {
            simple: &SIMPLE_TABLE, fragment: &FRAGMENT_TABLE, root: &ROOT_TABLE, invoke: &INVOKE_TABLE, range: &RANGE_TABLE, toggle: &TOGGLE_TABLE,
            value: &VALUE_TABLE, choice: &CHOICE_TABLE, references: AtomicU32::new(1), who, link: link.clone(),
        })).cast()
    }
    fn window(&self) -> Handle {
        std::ptr::without_provenance_mut(self.link.window)
    }
    /// What is there now. Err if it is not there any more
    fn item(&self) -> Result<Item, i32> {
        self.who.and_then(|who| self.link.aloud.find(who)).ok_or(NOT_THERE)
    }
    fn wish(&self, wish: Wish) -> Result<(), i32> {
        self.item()?;
        if let Some(who) = self.who {
            self.link.aloud.wish(who, wish);
        }
        Ok(())
    }
    /// Another one, by its FRAGMENT
    fn other(&self, who: Option<Who>) -> *mut c_void {
        Node::make(&self.link, who).wrapping_byte_add(FRAGMENT)
    }
    /// Which interface has what that kind of thing can do?
    fn can(&self, face: usize) -> bool {
        let Ok(item) = self.item() else { return false };
        match face {
            INVOKE => matches!(item.is, Is::Button | Is::Row | Is::Page),
            RANGE => item.is == Is::Value && item.way.is_some(),
            TOGGLE => item.is == Is::Switch,
            VALUE => matches!(item.is, Is::Value | Is::Field),
            CHOICE => matches!(item.is, Is::Row | Is::Page),
            _ => false,
        }
    }
    fn property(&self, what: i32) -> Result<Variant, i32> {
        let uia = self.link.uia;
        let Some(who) = self.who else {
            let told = self.link.aloud.told();
            return Ok(match what {
                30003 => Variant::number(50033), // a pane
                30005 => Variant::text(uia, told.title),
                30016 | 30017 => Variant::flag(true),
                _ => Variant::EMPTY,
            });
        };
        let item = self.item()?;
        // Which one it is among those of its kind, and how many of them there are
        let place = |one: bool| {
            let told = self.link.aloud.told();
            let same = told.items.iter().filter(|other| other.is == item.is);
            if one { same.take_while(|other| other.who != who).count() + 1 } else { same.count() }
        };
        Ok(match what {
            30003 => Variant::number(match item.is {
                Is::Value => 50015,
                Is::Switch => 50002,
                Is::Button => 50000,
                Is::Page => 50019,
                Is::Row => 50007,
                Is::Field => 50004,
                Is::Meter => 50020,
            }),
            30005 => Variant::text(uia, &item.title()),
            30008 => Variant::flag(self.link.aloud.told().focus == Some(who)),
            30009 => Variant::flag(item.keys),
            30010 | 30016 | 30017 => Variant::flag(true),
            30011 => Variant::text(uia, &format!("{who:?}")),
            30013 if !item.help.is_empty() => Variant::text(uia, &item.help),
            30022 => Variant::flag(false),
            30152 if self.can(CHOICE) => Variant::number(place(true) as i32),
            30153 if self.can(CHOICE) => Variant::number(place(false) as i32),
            _ => Variant::EMPTY,
        })
    }
    /// From the pixels of the window to those of the screen
    fn on_screen(&self, [left, top, right, bottom]: [f32; 4]) -> [f64; 4] {
        let corner = |x: f32, y: f32| {
            let mut at = [x.round() as i32, y.round() as i32];
            // SAFETY: at can be written. If the window is gone, it is just refused. The same below
            unsafe {
                ClientToScreen(self.window(), &raw mut at);
                LogicalToPhysicalPointForPerMonitorDPI(self.window(), &raw mut at);
            }
            at.map(f64::from)
        };
        let ([left, top], [right, bottom]) = (corner(left, top), corner(right, bottom));
        [left, top, right - left, bottom - top]
    }
}

// ---- Functions called by UI Automation, on any thread ----

/// `this` points FACE bytes from the head of Node
macro_rules! methods {
    ($(fn $name:ident($me:ident $(, $arg:ident: $t:ty)*) $body:block)*) => { $(
        #[allow(unused_unsafe, reason = "some of them only use what is written down")]
        unsafe extern "system" fn $name<const FACE: usize>(this: *mut c_void $(, $arg: $t)*) -> i32 {
            // SAFETY: whoever calls passes what make() or query() returned, and only until the last release()
            let $me = unsafe { &*this.byte_sub(FACE).cast::<Node>() };
            #[cfg(test)]
            eprintln!("    > {} face {FACE} {:?}", stringify!($name), $me.who);
            // A window that is closed has nothing in it any more
            if $me.link.aloud.is_closed() {
                return NOT_THERE;
            }
            // SAFETY: the pointers passed in are correct ones, prepared as the documents say. The functions of the library take what they are given here
            match shielded(|| -> Result<(), i32> { unsafe { $body } }) {
                Ok(Ok(())) => OK,
                Ok(Err(why)) => { #[cfg(test)] eprintln!("    < {} refused {why:#x}", stringify!($name)); why }
                Err(_) => { #[cfg(test)] eprintln!("    < {} panicked", stringify!($name)); FAILED }
            }
        }
    )* };
}

unsafe extern "system" fn query<const FACE: usize>(this: *mut c_void, id: *const Id, to: *mut *mut c_void) -> i32 {
    // SAFETY: the same as in methods!
    unsafe {
        let me = this.byte_sub(FACE);
        let node = &*me.cast::<Node>();
        let face = match id.read_unaligned() {
            UNKNOWN | IS_SIMPLE => SIMPLE,
            IS_FRAGMENT => FRAGMENT,
            IS_ROOT if node.who.is_none() => WHOLE,
            IS_INVOKE => INVOKE,
            IS_RANGE => RANGE,
            IS_TOGGLE => TOGGLE,
            IS_VALUE => VALUE,
            IS_CHOICE => CHOICE,
            other => {
                #[cfg(test)]
                eprintln!("    ? face {FACE} has no {other:08x?}");
                let _ = other;
                to.write(null_mut());
                return NO_INTERFACE;
            }
        };
        if face >= INVOKE && !shielded(|| node.can(face)).unwrap_or(false) {
            to.write(null_mut());
            return NO_INTERFACE;
        }
        node.references.fetch_add(1, Ordering::Relaxed);
        to.write(me.byte_add(face));
    }
    OK
}
unsafe extern "system" fn add_ref<const FACE: usize>(this: *mut c_void) -> u32 {
    // SAFETY: the same as in methods!
    unsafe { &*this.byte_sub(FACE).cast::<Node>() }.references.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "system" fn release<const FACE: usize>(this: *mut c_void) -> u32 {
    // SAFETY: the same as in methods!
    unsafe {
        let me = this.byte_sub(FACE).cast::<Node>();
        let left = (*me).references.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            // Turns it back into the Box from make(). Nobody uses it any more
            let _ = shielded(|| drop(Box::from_raw(me)));
        }
        left
    }
}

methods! {
    fn options(_me, to: *mut i32) { to.write(2); Ok(()) } // on the side of the window. Any thread may ask
    fn pattern(me, what: i32, to: *mut *mut c_void) {
        let face = match what {
            10000 => INVOKE,
            10002 => VALUE,
            10003 => RANGE,
            10010 => CHOICE,
            10015 => TOGGLE,
            _ => 0,
        };
        let there = face != 0 && me.can(face);
        if there {
            me.references.fetch_add(1, Ordering::Relaxed);
        }
        to.write(if there { (&raw const *me).cast_mut().byte_add(face).cast() } else { null_mut() });
        Ok(())
    }
    fn property(me, what: i32, to: *mut Variant) {
        to.write(Variant::EMPTY);
        to.write(me.property(what)?);
        Ok(())
    }
    fn host(me, to: *mut *mut c_void) {
        to.write(null_mut());
        match if me.who.is_none() { (me.link.uia.host_of)(me.window(), to) } else { OK } {
            OK => Ok(()),
            why => Err(why),
        }
    }

    fn navigate(me, way: i32, to: *mut *mut c_void) {
        to.write(null_mut());
        let told = me.link.aloud.told();
        let next = match (me.who, way) {
            (None, 3) => told.items.first(),
            (None, 4) => told.items.last(),
            (Some(_), 0) => {
                to.write(me.other(None));
                None
            }
            (Some(who), 1 | 2) => {
                let i = told.items.iter().position(|item| item.who == who).ok_or(NOT_THERE)?;
                if way == 1 { told.items.get(i + 1) } else { i.checked_sub(1).map(|i| &told.items[i]) }
            }
            _ => None,
        };
        if let Some(item) = next {
            to.write(me.other(Some(item.who)));
        }
        Ok(())
    }
    fn number(me, to: *mut *mut c_void) {
        to.write(null_mut()); // for the window, the OS has one
        if let Some(who) = me.who {
            let list = (me.link.uia.new_list)(3, 0, 2);
            for (i, x) in (0..).zip([3, who.number()]) {
                (me.link.uia.put)(list, &raw const i, (&raw const x).cast());
            }
            to.write(list);
        }
        Ok(())
    }
    fn area(me, to: *mut [f64; 4]) {
        to.write([0.0; 4]);
        let area = if me.who.is_some() { me.item()?.area } else {
            let mut whole = [0; 4];
            GetClientRect(me.window(), &raw mut whole);
            whole.map(|x| x as f32)
        };
        to.write(me.on_screen(area));
        Ok(())
    }
    fn nothing(_me, to: *mut *mut c_void) { to.write(null_mut()); Ok(()) }
    fn focus(me) { if me.who.is_some() { me.wish(Wish::Focus) } else { Ok(()) } }
    fn whole(me, to: *mut *mut c_void) { to.write(Node::make(&me.link, None).byte_add(WHOLE)); Ok(()) }

    fn at_point(me, x: f64, y: f64, to: *mut *mut c_void) {
        let mut at = [x as i32, y as i32];
        PhysicalToLogicalPointForPerMonitorDPI(me.window(), &raw mut at);
        ScreenToClient(me.window(), &raw mut at);
        let who = me.link.aloud.told().at(at[0] as f32 + 0.5, at[1] as f32 + 0.5).map(|item| item.who);
        to.write(me.other(who));
        Ok(())
    }
    fn focused(me, to: *mut *mut c_void) {
        let who = me.link.aloud.told().focus;
        to.write(if who.is_some() { me.other(who) } else { null_mut() });
        Ok(())
    }

    fn press(me) { me.wish(Wish::Press) }

    fn set_number(me, x: f64) { me.wish(Wish::Put(x)) }
    fn now(me, to: *mut f64) { to.write(me.item()?.way.ok_or(NOT_THERE)?.now); Ok(()) }
    fn end(me, to: *mut f64) { to.write(me.item()?.way.ok_or(NOT_THERE)?.end); Ok(()) }
    fn start(_me, to: *mut f64) { to.write(0.0); Ok(()) }
    fn leap(me, to: *mut f64) { to.write(me.item()?.way.ok_or(NOT_THERE)?.leap()); Ok(()) }
    fn step(_me, to: *mut f64) { to.write(1.0); Ok(()) }
    fn is_fixed(_me, to: *mut i32) { to.write(0); Ok(()) }

    fn is_on(me, to: *mut i32) { to.write(i32::from(me.item()?.on)); Ok(()) }

    fn set_text(me, text: *const u16) {
        if text.is_null() {
            return Err(0x8007_0057_u32 as i32); // E_INVALIDARG
        }
        let text = std::slice::from_raw_parts(text, (0..).take_while(|&i| *text.add(i) != 0).count());
        me.wish(Wish::Write(String::from_utf16_lossy(text)))
    }
    fn text(me, to: *mut *mut u16) { to.write(me.link.uia.letters(&me.item()?.value)); Ok(()) }

    fn select(me) { me.wish(if me.item()?.is == Is::Row { Wish::Focus } else { Wish::Press }) }
    // One of them is always chosen, and only one
    fn also(_me) { Err(NOT_POSSIBLE) }
    fn unselect(_me) { Err(NOT_POSSIBLE) }
}

/// The tables. The order is that of the interfaces
macro_rules! table {
    ($type:ident, $table:ident, $face:ident: $($field:ident: ($($arg:ty),*),)*) => {
        #[repr(C)]
        struct $type {
            query: unsafe extern "system" fn(*mut c_void, *const Id, *mut *mut c_void) -> i32,
            add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
            release: unsafe extern "system" fn(*mut c_void) -> u32,
            $($field: unsafe extern "system" fn(*mut c_void $(, $arg)*) -> i32),*
        }
        static $table: $type = $type { query: query::<$face>, add_ref: add_ref::<$face>, release: release::<$face>, $($field: $field::<$face>),* };
    };
}
table! { Simple, SIMPLE_TABLE, SIMPLE:
    options: (*mut i32), pattern: (i32, *mut *mut c_void), property: (i32, *mut Variant), host: (*mut *mut c_void),
}
table! { Fragment, FRAGMENT_TABLE, FRAGMENT:
    navigate: (i32, *mut *mut c_void), number: (*mut *mut c_void), area: (*mut [f64; 4]), nothing: (*mut *mut c_void), focus: (), whole: (*mut *mut c_void),
}
table! { Root, ROOT_TABLE, WHOLE: at_point: (f64, f64, *mut *mut c_void), focused: (*mut *mut c_void), }
table! { Invoke, INVOKE_TABLE, INVOKE: press: (), }
table! { Toggle, TOGGLE_TABLE, TOGGLE: press: (), is_on: (*mut i32), }
table! { Value, VALUE_TABLE, VALUE: set_text: (*const u16), text: (*mut *mut u16), is_fixed: (*mut i32), }
table! { Range, RANGE_TABLE, RANGE:
    set_number: (f64), now: (*mut f64), is_fixed: (*mut i32), end: (*mut f64), start: (*mut f64), leap: (*mut f64), step: (*mut f64),
}
table! { Choice, CHOICE_TABLE, CHOICE: select: (), also: (), unselect: (), is_on: (*mut i32), nothing: (*mut *mut c_void), }

// ---- The side of the window ----

/// Goes with one window. Only the thread of the window uses it
pub(crate) struct Reader {
    aloud: Arc<Aloud>,
    window: usize,
    root: OnceCell<Option<Kept>>, // made when the first reader asks
}
/// The node of the window. UI Automation is given the same one each time
struct Kept(*mut c_void);
impl Kept {
    fn node(&self) -> &Node {
        // SAFETY: made with make(), and given back only in drop()
        unsafe { &*self.0.cast::<Node>() }
    }
}
impl Drop for Kept {
    fn drop(&mut self) {
        // SAFETY: gives back what make() counted
        unsafe { release::<SIMPLE>(self.0) };
    }
}

impl Reader {
    pub(crate) fn new(aloud: Arc<Aloud>, window: Handle) -> Self {
        Reader { aloud, window: window.addr(), root: OnceCell::new() }
    }
    /// None if there is no UI Automation
    fn root(&self) -> Option<&Kept> {
        let make = || Uia::get().map(|uia| Kept(Node::make(&Arc::new(Link { aloud: self.aloud.clone(), window: self.window, uia }), None)));
        self.root.get_or_init(make).as_ref()
    }
    /// The node of the window, with one more count
    #[cfg(test)]
    pub(crate) fn node(&self) -> *mut c_void {
        let root = self.root().expect("there is no UI Automation");
        root.node().references.fetch_add(1, Ordering::Relaxed);
        root.0
    }
    /// A reader asks for what is in the window
    pub(super) fn answer(&self, a: usize, b: isize) -> Option<isize> {
        let root = self.root()?;
        // SAFETY: the window is alive, and so is the node. UI Automation counts for itself
        Some(unsafe { (root.node().link.uia.answer)(root.node().window(), a, b, root.0) })
    }
    /// Tells what has happened since the last time
    pub(super) fn tell(&self) {
        let Some(Some(root)) = self.root.get() else { return };
        let (news, link) = (self.aloud.news(), &root.node().link);
        // SAFETY: it may be called at any time
        if news.is_empty() || unsafe { (link.uia.is_heard)() } == 0 {
            return;
        }
        #[cfg(test)]
        eprintln!("== tells changed {} focus {:?} values {:?}", news.changed, news.focus, news.values);
        if news.changed {
            // SAFETY: the node is alive. 2: everything in it is to be asked again. The same below
            unsafe { (link.uia.rebuilt)(root.0, 2, null(), 0) };
        }
        let changed = |node: &Kept, what: i32, now: Variant| {
            let mut now = now;
            // SAFETY: the text in it is ours again after the call
            unsafe {
                (link.uia.changed)(node.0, what, Variant::EMPTY, now);
                (link.uia.clear)(&raw mut now);
            }
        };
        for who in news.values {
            let (node, Some(item)) = (Kept(Node::make(link, Some(who))), self.aloud.find(who)) else { continue };
            match item.is {
                Is::Value | Is::Field => {
                    if let Some(way) = item.way {
                        changed(&node, 30047, Variant::real(way.now));
                    }
                    changed(&node, 30045, Variant::text(link.uia, &item.value));
                }
                Is::Switch => changed(&node, 30086, Variant::number(i32::from(item.on))),
                Is::Button | Is::Meter => changed(&node, 30005, Variant::text(link.uia, &item.title())),
                // SAFETY: as above
                Is::Row | Is::Page if item.on => _ = unsafe { (link.uia.happened)(node.0, 20012) }, // it was chosen
                Is::Row | Is::Page => {}
            }
        }
        if let Some(who) = news.focus {
            // SAFETY: as above
            unsafe { (link.uia.happened)(Kept(Node::make(link, Some(who))).0, 20005) };
        }
    }
    /// The window goes away. Everything a reader still holds answers from now on that it is not there
    pub(crate) fn close(&self) {
        if let (false, Some(Some(root))) = (self.aloud.is_closed(), self.root.get()) {
            let uia = root.node().link.uia;
            // SAFETY: as above. With a null node, UI Automation lets go of the window
            unsafe {
                (uia.let_go)(root.0);
                (uia.answer)(root.node().window(), 0, 0, null_mut());
            }
        }
        self.aloud.close();
    }
}
