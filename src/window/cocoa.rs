//! The window on macOS. Puts an NSView inside the parent. The functions of AppKit are looked up on the spot when the window opens

mod ax;
mod pick;

use super::brought::{Basket, Brought};
use super::{BEAT, Beat, Event, pixels};
use crate::runtime::borrowed::borrowed;
use crate::runtime::instance::shielded;
use crate::view::canvas::{TILE, Tile};
use crate::view::piece::Key;
use crate::view::screen::aloud::Aloud;
use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::{CStr, CString, c_char, c_void};
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock};

/// An object, a class or a selector of Objective-C
pub(crate) type Id = *mut c_void;
type Name = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Spot {
    pub x: f64,
    pub y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Area {
    pub at: Spot,
    pub width: f64,
    pub height: f64,
}

borrowed! {
    Cocoa:
    fn objc_getClass(*const c_char) -> Id;
    fn sel_registerName(*const c_char) -> Name;
    fn objc_allocateClassPair(Id, *const c_char, usize) -> Id;
    fn objc_registerClassPair(Id);
    fn class_addIvar(Id, *const c_char, usize, u8, *const c_char) -> i8;
    fn class_addMethod(Id, Name, *const c_void, *const c_char) -> i8;
    fn object_setInstanceVariable(Id, *const c_char, *mut c_void) -> *mut c_void;
    fn object_getInstanceVariable(Id, *const c_char, *mut *mut c_void) -> *mut c_void;
    fn CFDataCreate(*const c_void, *const u8, isize) -> *const c_void;
    fn CFRelease(*const c_void);
    fn CGColorSpaceCreateDeviceRGB() -> *const c_void;
    fn CGDataProviderCreateWithCFData(*const c_void) -> *const c_void;
    fn CGImageCreate(usize, usize, usize, usize, usize, *const c_void, u32, *const c_void, *const f64, bool, i32) -> *const c_void;
    fn CGContextDrawImage(*mut c_void, Area, *const c_void);

    fn objc_getProtocol(*const c_char) -> *const c_void;
    fn class_getName(Id) -> *const c_char;
    fn class_addProtocol(Id, *const c_void) -> i8;

    static objc_msgSend;
    static objc_msgSendSuper;
    static NSRunLoopCommonModes;
    static _NSConcreteStackBlock;
}
// SAFETY: it holds only the places of functions and values that never go away
unsafe impl Send for Cocoa {}
// SAFETY: the same
unsafe impl Sync for Cocoa {}

/// Asks an object. `send!(mac, object, c"selector", value => type, … ; type of the answer)`. The caller matches the types to the rules of macOS
macro_rules! send {
    ($mac:expr, $to:expr, $name:expr $(, $arg:expr => $t:ty)* ; $r:ty) => {{
        let mac = $mac;
        let call: unsafe extern "C" fn($crate::window::cocoa::Id, *const ::std::ffi::c_void $(, $t)*) -> $r = ::std::mem::transmute(mac.objc_msgSend);
        call($to, mac.name($name) $(, $arg)*)
    }};
}
pub(crate) use send;

/// Calls the function of the same name in the superclass (NSView)
macro_rules! send_up {
    ($mac:expr, $to:expr, $name:expr $(, $arg:expr => $t:ty)*) => {{
        let mac = $mac;
        let up = [$to, mac.class(c"NSView")];
        let call: unsafe extern "C" fn(*const [$crate::window::cocoa::Id; 2], *const ::std::ffi::c_void $(, $t)*) = ::std::mem::transmute(mac.objc_msgSendSuper);
        call(&raw const up, $name $(, $arg)*)
    }};
}
pub(crate) use send_up;

impl Cocoa {
    pub(crate) fn here() -> Result<&'static Self> {
        static HERE: OnceLock<Option<Cocoa>> = OnceLock::new();
        // SAFETY: the functions and values have the forms in the headers of macOS
        HERE.get_or_init(|| unsafe { Cocoa::new(Self::find) })
        .as_ref()
        .ok_or_else(|| Error::other("the functions of AppKit were not found"))
    }
    /// Where a function or a value of AppKit is. null if there is none of that name
    fn find(name: &CStr) -> *mut c_void {
        unsafe extern "C" {
            fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
            fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        // SAFETY: text that ends in 0 is passed. A host with a window has already loaded it. CoreGraphics and others are found from here too
        unsafe {
            let library = dlopen(c"/System/Library/Frameworks/AppKit.framework/AppKit".as_ptr(), 1);
            if library.is_null() { null_mut() } else { dlsym(library, name.as_ptr()) }
        }
    }
    pub(crate) fn name(&self, name: &CStr) -> Name {
        // SAFETY: text that ends in 0 is passed. The same below
        unsafe { (self.sel_registerName)(name.as_ptr()) }
    }
    pub(crate) fn class(&self, name: &CStr) -> Id {
        // SAFETY: the same
        unsafe { (self.objc_getClass)(name.as_ptr()) }
    }

    /// Makes a class of our own. Once made, it stays until the app ends. null if it cannot be made.
    /// `mark` is the place of a function or value in this file. An app can have only one class of a name, so it goes into the name to keep files apart
    ///
    /// # Safety
    /// The functions and forms in `methods` follow the rules of macOS for each selector
    pub(crate) unsafe fn make_class(&self, parent: &CStr, title: &str, mark: *const c_void, methods: &[Method]) -> Id {
        keep_this_file();
        let name = CString::new(format!("{title}_{:x}", mark.addr())).unwrap_or_default();
        // SAFETY: as the caller promised. Thanks to keep_this_file(), the functions never go away
        unsafe {
            let class = (self.objc_allocateClassPair)(self.class(parent), name.as_ptr(), 0);
            if !class.is_null() {
                (self.class_addIvar)(class, INSIDE.as_ptr(), 8, 3, c"^v".as_ptr());
                for (name, call, shape) in methods {
                    (self.class_addMethod)(class, self.name(name), *call, shape.as_ptr());
                }
            }
            class
        }
    }
    /// Gives one value to an object of our own class
    ///
    /// # Safety
    /// `to` is an object of a class from make_class(). The same below
    pub(crate) unsafe fn put_inside(&self, to: Id, inside: *mut c_void) {
        // SAFETY: as the caller promised
        unsafe { (self.object_setInstanceVariable)(to, INSIDE.as_ptr(), inside) };
    }
    pub(crate) unsafe fn inside(&self, of: Id) -> *mut c_void {
        let mut inside = null_mut();
        // SAFETY: as the caller promised
        unsafe { (self.object_getInstanceVariable)(of, INSIDE.as_ptr(), &raw mut inside) };
        inside
    }
}

/// The selector, the function, and the types of the arguments and the answer
pub(crate) type Method<'a> = (&'a CStr, *const c_void, &'a CStr);

const INSIDE: &CStr = c"volund";

pub(crate) struct Surface {
    mac: &'static Cocoa,
    view: Id,
    timer: Id,
    before: Id, // the previous first responder
    size: (u32, u32),
    dots: f32,
    changed: Option<[usize; 4]>, // the area that was drawn (left, top, right, bottom). Pixels
    asking: Option<pick::Asking>, // the window for choosing a file is open
    inside: Box<Inside>,
}
// SAFETY: only the thread that opened the window (the main thread) uses it. Every format prescribes that the window interface is called on the main thread
unsafe impl Send for Surface {}

/// What the functions of the window use. Its place does not change until the window goes away
struct Inside {
    mac: &'static Cocoa,
    events: RefCell<Vec<Event>>,
    picture: RefCell<Picture>,
    dots: Cell<f32>,   // the number of pixels in one point
    height: Cell<u32>, // points. On macOS, the vertical axis has 0 at the bottom
    keys: Cell<bool>,  // wants the keyboard focus
    beat: Beat,
    reader: OnceCell<ax::Reader>,
    basket: Basket,
}
#[derive(Default)]
struct Picture {
    width: usize,
    pixels: Vec<u32>,
}

impl Surface {
    /// Makes it inside the parent NSView. Not visible yet
    pub(crate) fn open(parent: usize, width: u32, height: u32, beat: Beat) -> Result<Self> {
        let mac = Cocoa::here()?;
        let parent: Id = std::ptr::with_exposed_provenance_mut(parent);
        if parent.is_null() {
            return Err(Error::other("there is no parent window"));
        }
        let inside = Box::new(Inside {
            mac, events: RefCell::default(), picture: RefCell::default(), dots: Cell::new(1.0), height: Cell::new(height), keys: Cell::new(false), beat, reader: OnceCell::new(),
            basket: Basket::default(),
        });
        let area = Area { at: Spot::default(), width: width.into(), height: height.into() };
        // SAFETY: the selectors and forms follow the rules of AppKit. inside lives longer than the window
        unsafe {
            let view = send!(mac, view_class(mac)?, c"alloc"; Id);
            let view = send!(mac, view, c"initWithFrame:", area => Area; Id);
            if view.is_null() {
                return Err(Error::other("the NSView cannot be made"));
            }
            mac.put_inside(view, (&raw const *inside).cast_mut().cast());
            let mut surface = Surface { mac, view, timer: null_mut(), before: null_mut(), size: (width, height), dots: 1.0, changed: None, asking: None, inside };
            surface.show(false);

            // Receives movement without a pressed button too: entering and leaving, moving, in the active app, over all of the visible part
            const WATCH: usize = 1 | 2 | 0x40 | 0x200;
            let watch = send!(mac, mac.class(c"NSTrackingArea"), c"alloc"; Id);
            let watch = send!(mac, watch, c"initWithRect:options:owner:userInfo:", area => Area, WATCH => usize, view => Id, null_mut() => Id; Id);
            send!(mac, view, c"addTrackingArea:", watch => Id; ());
            send!(mac, watch, c"release"; ());

            // A clock that also runs while a knob is dragged or a menu is open. The clock retains view, so it is stopped when closing
            let every = f64::from(BEAT) / 1000.0;
            surface.timer = send!(
                mac, mac.class(c"NSTimer"), c"timerWithTimeInterval:target:selector:userInfo:repeats:",
                every => f64, view => Id, mac.name(c"volundBeat:") => Name, null_mut() => Id, true => bool; Id
            );
            let clock = send!(mac, mac.class(c"NSRunLoop"), c"currentRunLoop"; Id);
            send!(mac, clock, c"addTimer:forMode:", surface.timer => Id, *mac.NSRunLoopCommonModes.cast::<Id>() => Id; ());

            send!(mac, parent, c"addSubview:", view => Id; ());
            Ok(surface)
        }
    }
    /// The scale is always read from the screen the window is on
    pub(crate) fn scale() -> Option<f32> {
        None
    }
    /// The number of pixels in one point. Changes when the window is moved to another screen
    pub(crate) fn dots(&mut self) -> f32 {
        // SAFETY: view is alive. If it is not in a window, the answer is 0
        let dots = unsafe {
            let window = send!(self.mac, self.view, c"window"; Id);
            if window.is_null() { 0.0 } else { send!(self.mac, window, c"backingScaleFactor"; f64) }
        };
        if dots >= 1.0 {
            self.dots = dots as f32;
        }
        self.dots
    }

    /// Are apps set to dark? (System Settings > Appearance)
    pub(crate) fn dark() -> bool {
        let Ok(mac) = Cocoa::here() else { return false };
        // SAFETY: the names and forms follow the rules of macOS. The answer is only compared with null. It is there only while it is dark
        unsafe {
            let key = send!(mac, mac.class(c"NSString"), c"stringWithUTF8String:", c"AppleInterfaceStyle".as_ptr() => *const c_char; Id);
            let all = send!(mac, mac.class(c"NSUserDefaults"), c"standardUserDefaults"; Id);
            !send!(mac, all, c"stringForKey:", key => Id; Id).is_null()
        }
    }

    /// What a screen reader is to find in this window
    pub(crate) fn lend(&self, aloud: Arc<Aloud>) {
        let _ = self.inside.reader.set(ax::Reader::new(self.mac, aloud, self.view));
    }
    pub(crate) fn show(&mut self, on: bool) {
        // SAFETY: view lives until drop(). The same below
        unsafe { send!(self.mac, self.view, c"setHidden:", !on => bool; ()) };
    }
    /// The size is in points
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        self.size = (width, height);
        self.inside.height.set(height);
        // SAFETY: the same
        unsafe { send!(self.mac, self.view, c"setFrameSize:", Spot { x: width.into(), y: height.into() } => Spot; ()) };
    }
    /// Brings the keys to this window. When done, gives them back to the previous first responder (a part of the DAW)
    /// Whether the keys go to this window now
    pub(crate) fn has_keys(&mut self) -> bool {
        let mac = self.mac;
        // SAFETY: the same. Asked of null, the answer is 0
        unsafe {
            let window = send!(mac, self.view, c"window"; Id);
            send!(mac, window, c"firstResponder"; Id) == self.view
        }
    }
    pub(crate) fn take_keys(&mut self, on: bool) {
        let mac = self.mac;
        self.inside.keys.set(on);
        // SAFETY: the same. before is retained for as long as it is remembered
        unsafe {
            let window = send!(mac, self.view, c"window"; Id);
            if window.is_null() {
                return;
            }
            let now = send!(mac, window, c"firstResponder"; Id);
            if on {
                self.before = send!(mac, now, c"retain"; Id);
                send!(mac, window, c"makeFirstResponder:", self.view => Id; i8);
                return;
            }
            let before = std::mem::replace(&mut self.before, null_mut());
            if now == self.view {
                // If it was removed from the window while it was remembered, they go to the window itself
                let is_there = !before.is_null()
                    && send!(mac, before, c"respondsToSelector:", mac.name(c"window") => Name; i8) != 0
                    && send!(mac, before, c"window"; Id) == window;
                send!(mac, window, c"makeFirstResponder:", if is_there { before } else { null_mut() } => Id; i8);
            }
            send!(mac, before, c"release"; ());
        }
    }

    pub(crate) fn put(&mut self, tile: &Tile) {
        let mut picture = self.inside.picture.borrow_mut();
        let (width, height) = pixels(self.size, self.dots);
        if picture.width != width || picture.pixels.len() != width * height {
            *picture = Picture { width, pixels: vec![0; width * height] };
        }
        self.inside.dots.set(self.dots);
        for (row, line) in picture.pixels.chunks_exact_mut(width).skip(tile.y).take(tile.height).enumerate() {
            line[tile.x..tile.x + tile.width].copy_from_slice(&tile.pixels[row * TILE..][..tile.width]);
        }
        let [left, top, right, bottom] = self.changed.unwrap_or([usize::MAX, usize::MAX, 0, 0]);
        self.changed = Some([left.min(tile.x), top.min(tile.y), right.max(tile.x + tile.width), bottom.max(tile.y + tile.height)]);
    }
    pub(crate) fn flush(&mut self) -> Result<()> {
        if let Some([left, top, right, bottom]) = self.changed.take() {
            let [left, top, right, bottom] = [left, top, right, bottom].map(|x| x as f64 / f64::from(self.dots));
            let area = Area { at: Spot { x: left, y: f64::from(self.size.1) - bottom }, width: right - left, height: bottom - top };
            // SAFETY: the same
            unsafe { send!(self.mac, self.view, c"setNeedsDisplayInRect:", area => Area; ()) };
        }
        Ok(())
    }

    /// From now on, files can be dropped on it
    #[expect(clippy::unnecessary_wraps, reason = "keeps the same form as on other systems")]
    pub(crate) fn welcome_files(&mut self) -> Result<()> {
        pick::welcome(self.mac, self.view);
        Ok(())
    }
    /// Opens the window of macOS for choosing a file. Does nothing while one is open
    pub(crate) fn choose_file(&mut self, who: usize, title: &str) {
        if self.asking.as_ref().is_none_or(pick::Asking::is_over) {
            self.asking = pick::Asking::new(self.mac, who, title, self.inside.basket.clone());
            if self.asking.is_none() {
                self.inside.basket.put(Brought::Failed);
            }
        }
    }
    pub(crate) fn brought(&mut self) -> Vec<Brought> {
        self.inside.basket.empty()
    }

    #[expect(clippy::unnecessary_wraps, reason = "keeps the same form as on other systems")]
    pub(crate) fn poll(&mut self, give: impl FnMut(Event)) -> Result<()> {
        self.inside.events.take().into_iter().for_each(give);
        Ok(())
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        let mac = self.mac;
        self.take_keys(false);
        self.asking = None;
        self.inside.reader.get().inspect(|reader| reader.close());
        // SAFETY: the functions of the window are first kept from looking at inside, then it is released. Others may still retain view
        unsafe {
            mac.put_inside(self.view, null_mut());
            send!(mac, self.timer, c"invalidate"; ());
            send!(mac, self.view, c"removeFromSuperview"; ());
            send!(mac, self.view, c"release"; ());
        }
    }
}

// ---- The functions of the window. AppKit calls them on the main thread ---------

/// The class of the window. Made only once and then kept
fn view_class(mac: &'static Cocoa) -> Result<Id> {
    static MADE: OnceLock<usize> = OnceLock::new();
    let class = *MADE.get_or_init(|| {
        const ONE: &CStr = c"v@:@";
        const YES: &CStr = c"c@:";
        let methods: [Method; 16] = [
            (c"drawRect:", draw as *const c_void, c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}"),
            (c"volundBeat:", beat as *const c_void, ONE),
            (c"mouseDown:", down as *const c_void, ONE),
            (c"mouseUp:", up as *const c_void, ONE),
            (c"mouseDragged:", moved as *const c_void, ONE),
            (c"mouseMoved:", moved as *const c_void, ONE),
            (c"mouseEntered:", moved as *const c_void, ONE),
            (c"mouseExited:", moved as *const c_void, ONE),
            (c"scrollWheel:", wheel as *const c_void, ONE),
            (c"keyDown:", key as *const c_void, ONE),
            (c"keyUp:", nothing as *const c_void, ONE),
            (c"isOpaque", yes as *const c_void, YES),
            (c"acceptsFirstMouse:", yes_to as *const c_void, c"c@:@"),
            (c"mouseDownCanMoveWindow", no as *const c_void, YES),
            (c"acceptsFirstResponder", wants_keys as *const c_void, YES),
            (c"resignFirstResponder", keys_gone as *const c_void, YES),
        ];
        // SAFETY: the names and forms follow the rules of AppKit
        unsafe {
            let class = mac.make_class(c"NSView", "VolundView", draw as *const c_void, &[&methods[..], &ax::OF_WINDOW, &pick::OF_WINDOW].concat());
            if !class.is_null() {
                (mac.objc_registerClassPair)(class);
            }
            class.expose_provenance()
        }
    });
    if class == 0 { Err(Error::other("the window class cannot be registered")) } else { Ok(std::ptr::with_exposed_provenance_mut(class)) }
}

/// Keeps this file from being unloaded until the app ends. AppKit may retain a closed window for a while, and unloading the file in that time crashes
fn keep_this_file() {
    unsafe extern "C" {
        fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    }
    const LOADED: i32 = 1 | 0x10 | 0x80; // makes what is already loaded impossible to unload
    if let Some(path) = this_file() {
        // SAFETY: path is text that ends in 0
        unsafe { dlopen(path.as_ptr(), LOADED) };
    }
}

/// The file this code is in
pub(crate) fn this_file() -> Option<CString> {
    #[repr(C)]
    struct Found {
        path: *const c_char,
        base: *const c_void,
        name: *const c_char,
        address: *const c_void,
    }
    unsafe extern "C" {
        fn dladdr(address: *const c_void, to: *mut Found) -> i32;
    }
    let mut found = Found { path: null(), base: null(), name: null(), address: null() };
    // SAFETY: found can be written. If it is found, path is text that ends in 0
    unsafe { (dladdr(draw as *const c_void, &raw mut found) != 0 && !found.path.is_null()).then(|| CStr::from_ptr(found.path).to_owned()) }
}

/// Calls the contents of a function of the window. Does nothing after closing. Even if it panics halfway, nothing leaks to AppKit
fn with<R: Default>(view: Id, f: impl FnOnce(&Inside) -> R) -> R {
    let Ok(mac) = Cocoa::here() else { return R::default() };
    // SAFETY: view is an object of the class from view_class(). The value is an Inside that is alive, or 0
    let inside = unsafe { mac.inside(view).cast::<Inside>().as_ref() };
    inside.map_or_else(R::default, |inside| shielded(|| f(inside)).unwrap_or_default())
}

impl Inside {
    fn give(&self, e: Event) {
        self.events.borrow_mut().push(e);
    }
    /// The place where it happened (pixels, with 0 at the top left), and whether Shift is pressed
    ///
    /// # Safety
    /// `view` and `e` came from AppKit
    unsafe fn place(&self, view: Id, e: Id) -> (f32, f32, bool) {
        let mac = self.mac;
        // SAFETY: as the caller promised
        let (at, fine) = unsafe {
            let at = send!(mac, e, c"locationInWindow"; Spot);
            (send!(mac, view, c"convertPoint:fromView:", at => Spot, null_mut() => Id; Spot), send!(mac, e, c"modifierFlags"; usize) & SHIFT != 0)
        };
        let dots = f64::from(self.dots.get());
        ((at.x * dots) as f32, ((f64::from(self.height.get()) - at.y) * dots) as f32, fine)
    }
}
const SHIFT: usize = 1 << 17;
const COMMAND: usize = 1 << 20;
const CONTROL: usize = 1 << 18;

// SAFETY (from here down): the arguments came from AppKit. The selectors and forms follow the rules of AppKit

unsafe extern "C" fn draw(view: Id, _: Name, area: Area) {
    with(view, |inside| {
        let (mac, picture) = (inside.mac, inside.picture.borrow());
        let Picture { width, pixels } = &*picture;
        let (dots, height) = (f64::from(inside.dots.get()), pixels.len() / (*width).max(1));
        // Hands over only the rows that contain the requested area. On macOS, the vertical axis has 0 at the bottom
        let row = |y: f64| ((f64::from(inside.height.get()) - y) * dots).clamp(0.0, height as f64);
        let (top, bottom) = (row(area.at.y + area.height).floor() as usize, row(area.at.y).ceil() as usize);
        if top >= bottom {
            return;
        }
        let part = &pixels[top * width..bottom * width];
        let place = Area {
            at: Spot { x: 0.0, y: f64::from(inside.height.get()) - bottom as f64 / dots }, width: *width as f64 / dots, height: (bottom - top) as f64 / dots,
        };
        const BYTES: u32 = 6 | 2 << 12; // in the order blue, green, red, unused
        // SAFETY: as written above. Everything that is made is released. CFDataCreate() copies the contents
        unsafe {
            let context = send!(mac, mac.class(c"NSGraphicsContext"), c"currentContext"; Id);
            let context = send!(mac, context, c"CGContext"; Id);
            let data = (mac.CFDataCreate)(null(), part.as_ptr().cast(), size_of_val(part) as isize);
            let source = (mac.CGDataProviderCreateWithCFData)(data);
            let colors = (mac.CGColorSpaceCreateDeviceRGB)();
            let image = (mac.CGImageCreate)(*width, bottom - top, 8, 32, width * 4, colors, BYTES, source, null(), false, 0);
            if !context.is_null() && !image.is_null() {
                (mac.CGContextDrawImage)(context, place, image);
            }
            [image, colors, source, data].into_iter().filter(|x| !x.is_null()).for_each(|x| (mac.CFRelease)(x));
        }
    });
}
unsafe extern "C" fn beat(view: Id, _: Name, _timer: Id) {
    with(view, |inside| inside.reader.get().map_or((), |reader| reader.tell()));
    // inside is not used after this. The window may close in what is called
    // SAFETY: whoever opened the window passed something that lives longer than the window
    with(view, |inside| unsafe { (inside.beat.call)(inside.beat.to) });
}
unsafe extern "C" fn down(view: Id, _: Name, e: Id) {
    with(view, |inside| {
        // SAFETY: as written above. The same below
        let ((x, y, fine), seconds) = unsafe { (inside.place(view, e), send!(inside.mac, e, c"timestamp"; f64)) };
        inside.give(Event::Down { x, y, fine, time: (seconds * 1000.0) as u64 as u32 });
    });
}
unsafe extern "C" fn up(view: Id, _: Name, e: Id) {
    with(view, |inside| {
        // SAFETY: the same
        let (x, y, fine) = unsafe { inside.place(view, e) };
        inside.give(Event::Up { x, y, fine });
    });
}
unsafe extern "C" fn moved(view: Id, _: Name, e: Id) {
    with(view, |inside| {
        // SAFETY: the same
        let (x, y, fine) = unsafe { inside.place(view, e) };
        inside.give(Event::Move { x, y, fine });
    });
}
unsafe extern "C" fn wheel(view: Id, _: Name, e: Id) {
    with(view, |inside| {
        let mac = inside.mac;
        // SAFETY: the same
        let ((x, y, fine), right, up, is_smooth, is_turned) = unsafe {
            (
                inside.place(view, e), send!(mac, e, c"scrollingDeltaX"; f64), send!(mac, e, c"scrollingDeltaY"; f64),
                send!(mac, e, c"hasPreciseScrollingDeltas"; i8) != 0, send!(mac, e, c"isDirectionInvertedFromDevice"; i8) != 0,
            )
        };
        // While Shift is pressed, macOS delivers vertical scrolling as horizontal
        let (right, up) = if fine && up == 0.0 { (0.0, right) } else { (right, up) };
        // For smooth scrolling, 10 pixels count as one notch. Makes the value move the way the finger goes
        let by = if is_smooth { 0.1 } else { 1.0 } * if is_turned { -1.0 } else { 1.0 };
        inside.give(Event::Wheel { x, y, right: (-right * by) as f32, down: (-up * by) as f32, fine });
    });
}
unsafe extern "C" fn key(view: Id, _: Name, e: Id) {
    let used = with(view, |inside| {
        let mac = inside.mac;
        // SAFETY: the same. The text lives until this function ends
        let (code, held, text) = unsafe {
            let text = send!(mac, e, c"characters"; Id);
            let text = if text.is_null() { null() } else { send!(mac, text, c"UTF8String"; *const c_char) };
            let text = if text.is_null() { "" } else { CStr::from_ptr(text).to_str().unwrap_or_default() };
            (send!(mac, e, c"keyCode"; u16), send!(mac, e, c"modifierFlags"; usize), text)
        };
        if held & (COMMAND | CONTROL) != 0 {
            return false;
        }
        let (fine, known) = (held & SHIFT != 0, key_of(code));
        if let Some(key) = known {
            inside.give(Event::Key { key, fine });
        }
        // The "characters" of the arrows and the like are in an unused part of Unicode
        for c in text.chars().filter(|c| known.is_none() && !c.is_control() && !('\u{f700}'..='\u{f8ff}').contains(c)) {
            inside.give(Event::Key { key: Key::Char(c), fine });
        }
        true
    });
    if let (false, Ok(mac)) = (used, Cocoa::here()) {
        // SAFETY: the same. A key that was not used goes to the next responder
        unsafe { send!(mac, send!(mac, view, c"nextResponder"; Id), c"keyDown:", e => Id; ()) };
    }
}
unsafe extern "C" fn keys_gone(view: Id, _: Name) -> i8 {
    with(view, |inside| inside.give(Event::KeysGone));
    1
}
/// Usually it does not take the focus. Taking it at every press would stop the play key of the DAW and others from working
unsafe extern "C" fn wants_keys(view: Id, _: Name) -> i8 {
    with(view, |inside| inside.keys.get()).into()
}
unsafe extern "C" fn nothing(_view: Id, _: Name, _: Id) {}
unsafe extern "C" fn yes(_view: Id, _: Name) -> i8 {
    1
}
unsafe extern "C" fn yes_to(_view: Id, _: Name, _: Id) -> i8 {
    1
}
unsafe extern "C" fn no(_view: Id, _: Name) -> i8 {
    0
}

/// The keys that are not characters
fn key_of(code: u16) -> Option<Key> {
    Some(match code {
        51 => Key::Backspace,
        48 => Key::Tab,
        36 | 76 => Key::Enter,
        53 => Key::Escape,
        119 => Key::End,
        115 => Key::Home,
        123 => Key::Left,
        126 => Key::Up,
        124 => Key::Right,
        125 => Key::Down,
        117 => Key::Delete,
        _ => return None,
    })
}
