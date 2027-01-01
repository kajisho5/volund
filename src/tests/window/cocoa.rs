//! What the person touching the window and the host do on macOS.
//! A real NSWindow can only be made on the main thread, so ordinary tests open it inside an NSView that is not in a window.
//! With `cargo test --lib -- --test-threads=1` the tests run on the main thread, so it is put in a real window

use super::super::{LEVEL, Rig, Scope, product_of};
use super::{Found, INFO, check, fresh_of, middle};
use crate::formats::au::mac::Mac;
use crate::runtime::borrowed::borrowed;
use crate::formats::au::{abi, make};
use crate::window::TICKS;
use crate::window::cocoa::{Area, Cocoa, Id, Spot, send};
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

borrowed! {
    More:
    fn pthread_main_np() -> i32;
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(*mut c_void);
    fn CGBitmapContextCreate(*mut c_void, usize, usize, usize, usize, *const c_void, u32) -> *mut c_void;
    fn CGEventCreateScrollWheelEvent2(*const c_void, u32, u32, i32, i32, i32) -> *mut c_void;
    fn CGEventSetFlags(*mut c_void, u64);
    fn CGEventSetLocation(*mut c_void, Spot);
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(u32) -> Area;
    fn CFRelease(*const c_void);
    fn AudioComponentRegister(*const [u32; 5], *const c_void, u32, unsafe extern "C" fn(*const [u32; 5]) -> *mut c_void) -> *mut c_void;
    fn AudioComponentInstanceNew(*mut c_void, *mut *mut c_void) -> i32;
    fn AudioComponentInstanceDispose(*mut c_void) -> i32;
    fn AudioUnitGetProperty(*mut c_void, u32, u32, u32, *mut c_void, *mut u32) -> i32;
    fn AudioUnitGetParameter(*mut c_void, u32, u32, u32, *mut f32) -> i32;

    static NSDefaultRunLoopMode;
}
fn more() -> More {
    unsafe extern "C" {
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    Cocoa::here().unwrap();
    // SAFETY: searches by name in everything that is already loaded
    unsafe { More::new(|name| dlsym(std::ptr::without_provenance_mut(usize::MAX - 1), name.as_ptr())) }.expect("a function of macOS was not found")
}

/// Releases the objects made along the way all together at the end
pub struct Server(*mut c_void);
impl Server {
    pub fn start() -> Self {
        // SAFETY: it may be called at any time
        Server(unsafe { (more().objc_autoreleasePoolPush)() })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        // SAFETY: made by start(). Once only, on the same thread
        unsafe { (more().objc_autoreleasePoolPop)(self.0) };
    }
}

/// The side of the host and the user
pub struct Peer {
    mac: &'static Cocoa,
    more: More,
    window: Id, // only on the main thread
    pub parent: usize,
}

// SAFETY (from here down): the selectors and their shapes are as the rules of AppKit say. The objects live until Peer is gone
impl Peer {
    pub fn new() -> Self {
        let (mac, more) = (Cocoa::here().unwrap(), more());
        let area = Area { at: Spot { x: 20.0, y: 20.0 }, width: 1300.0, height: 900.0 };
        // SAFETY: as written above
        unsafe {
            let mut window = null_mut();
            let parent = if (more.pthread_main_np)() == 1 {
                send!(mac, mac.class(c"NSApplication"), c"sharedApplication"; Id);
                let made = send!(mac, mac.class(c"NSWindow"), c"alloc"; Id);
                window = send!(mac, made, c"initWithContentRect:styleMask:backing:defer:", area => Area, 0 => usize, 2 => usize, false => bool; Id);
                send!(mac, window, c"setReleasedWhenClosed:", false => bool; ());
                send!(mac, window, c"orderFrontRegardless"; ());
                send!(mac, window, c"contentView"; Id)
            } else {
                let made = send!(mac, mac.class(c"NSView"), c"alloc"; Id);
                send!(mac, made, c"initWithFrame:", area => Area; Id)
            };
            assert!(!parent.is_null());
            Peer { mac, more, window, parent: parent.expose_provenance() }
        }
    }
    fn view(at: usize) -> Id {
        std::ptr::with_exposed_provenance_mut(at)
    }
    /// Whether it is in a real window and the keys have somewhere to go
    pub fn has_focus(&self) -> bool {
        !self.window.is_null()
    }
    /// The windows inside the parent
    pub fn children(&mut self) -> Vec<usize> {
        let mac = self.mac;
        // SAFETY: as written above
        unsafe {
            let all = send!(mac, Self::view(self.parent), c"subviews"; Id);
            (0..send!(mac, all, c"count"; usize)).map(|i| send!(mac, all, c"objectAtIndex:", i => usize; Id).expose_provenance()).collect()
        }
    }
    /// Has it draw the picture just as it looks into memory, and reads it. `width` and `height` are in points
    pub fn picture(&mut self, window: usize, width: u32, height: u32) -> Vec<u32> {
        let mac = self.mac;
        let mut pixels = vec![0_u32; (width * height) as usize];
        let area = Area { at: Spot::default(), width: width.into(), height: height.into() };
        // SAFETY: as written above. pixels lives until the drawing is done
        unsafe {
            let colors = (mac.CGColorSpaceCreateDeviceRGB)();
            let to = (self.more.CGBitmapContextCreate)(pixels.as_mut_ptr().cast(), width as usize, height as usize, 8, width as usize * 4, colors, 6 | 2 << 12);
            assert!(!to.is_null());
            let group = mac.class(c"NSGraphicsContext");
            let context = send!(mac, group, c"graphicsContextWithCGContext:flipped:", to => Id, false => bool; Id);
            let before = send!(mac, group, c"currentContext"; Id);
            send!(mac, group, c"setCurrentContext:", context => Id; ());
            send!(mac, Self::view(window), c"drawRect:", area => Area; ());
            send!(mac, group, c"setCurrentContext:", before => Id; ());
            (self.more.CFRelease)(to);
            (self.more.CFRelease)(colors);
        }
        pixels.iter().map(|x| x & 0xff_ffff).collect()
    }
    /// Turns a place counted from the top left of the window into a place in the NSWindow
    fn spot(&self, window: usize, x: f32, y: f32) -> Spot {
        let mac = self.mac;
        // SAFETY: as written above
        unsafe {
            let view = Self::view(window);
            let mut frame = Area::default();
            send!(mac, send!(mac, view, c"valueForKey:", self.text("frame") => Id; Id), c"getValue:", &raw mut frame => *mut Area; ());
            assert!(frame.height > 0.0);
            send!(mac, view, c"convertPoint:toView:", Spot { x: x.into(), y: frame.height - f64::from(y) } => Spot, null_mut() => Id; Spot)
        }
    }
    fn text(&self, text: &str) -> Id {
        let text = CString::new(text).unwrap();
        // SAFETY: as written above
        unsafe { send!(self.mac, self.mac.class(c"NSString"), c"stringWithUTF8String:", text.as_ptr() => *const c_char; Id) }
    }
    fn mouse(&self, window: usize, kind: usize, call: &std::ffi::CStr, x: f32, y: f32) {
        static START: OnceLock<Instant> = OnceLock::new();
        let now = START.get_or_init(Instant::now).elapsed().as_secs_f64();
        let (mac, at) = (self.mac, self.spot(window, x, y));
        // SAFETY: as written above
        unsafe {
            let e = send!(
                mac, mac.class(c"NSEvent"),
                c"mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:",
                kind => usize, at => Spot, 0 => usize, now => f64, 0 => isize, null_mut() => Id, 0 => isize, 1 => isize, 1.0 => f32; Id
            );
            assert!(!e.is_null());
            send!(mac, Self::view(window), call, e => Id; ());
        }
    }
    pub fn press(&mut self, window: usize, x: f32, y: f32) {
        self.mouse(window, 1, c"mouseDown:", x, y);
    }
    pub fn drag(&mut self, window: usize, x: f32, y: f32) {
        self.mouse(window, 6, c"mouseDragged:", x, y);
    }
    pub fn release(&mut self, window: usize, x: f32, y: f32) {
        self.mouse(window, 2, c"mouseUp:", x, y);
    }
    pub fn wheel(&mut self, window: usize, x: f32, y: f32, up: bool, fine: bool) {
        const LINES: u32 = 1;
        let (mac, more, at) = (self.mac, &self.more, self.spot(window, x, y));
        // SAFETY: as written above
        unsafe {
            let e = (more.CGEventCreateScrollWheelEvent2)(null(), LINES, 1, if up { 1 } else { -1 }, 0, 0);
            assert!(!e.is_null());
            (more.CGEventSetFlags)(e, if fine { 1 << 17 } else { 0 });
            // The place in an event without a window counts from the bottom left of the screen. Places in CoreGraphics count from the top left
            let screen = (more.CGDisplayBounds)((more.CGMainDisplayID)());
            (more.CGEventSetLocation)(e, Spot { x: at.x, y: screen.height - at.y });
            let event = send!(mac, mac.class(c"NSEvent"), c"eventWithCGEvent:", e => Id; Id);
            send!(mac, Self::view(window), c"scrollWheel:", event => Id; ());
            (more.CFRelease)(e);
        }
    }
    /// A line break is Enter
    pub fn type_in(&mut self, window: usize, text: &str) {
        for c in text.chars() {
            if c == '\n' { self.key(window, 36, "\r") } else { self.key(window, 0, &c.to_string()) }
        }
    }
    fn key(&self, window: usize, code: u16, text: &str) {
        let (mac, text) = (self.mac, self.text(text));
        // SAFETY: as written above
        unsafe {
            let e = send!(
                mac, mac.class(c"NSEvent"),
                c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:",
                10 => usize, Spot::default() => Spot, 0 => usize, 1.0 => f64, 0 => isize, null_mut() => Id, text => Id, text => Id, false => bool,
                code => u16; Id
            );
            assert!(!e.is_null());
            send!(mac, Self::view(window), c"keyDown:", e => Id; ());
        }
    }
    pub fn escape(&mut self, window: usize) {
        self.key(window, 53, "\u{1b}");
    }
    /// Where the keys go
    pub fn focus(&mut self) -> usize {
        // SAFETY: as written above. Asked of null, the answer is 0
        unsafe { send!(self.mac, self.window, c"firstResponder"; Id) }.addr()
    }
    /// Asks for it to be drawn again
    pub fn cover(&mut self, window: usize) {
        // SAFETY: as written above
        unsafe { send!(self.mac, Self::view(window), c"setNeedsDisplay:", true => bool; ()) };
    }
    pub fn close_parent(&mut self) {
        if self.parent == 0 {
            return;
        }
        let parent = Self::view(std::mem::take(&mut self.parent));
        // SAFETY: as written above. Released once only
        unsafe {
            if self.window.is_null() {
                send!(self.mac, parent, c"release"; ());
            } else {
                send!(self.mac, self.window, c"close"; ());
                send!(self.mac, std::mem::replace(&mut self.window, null_mut()), c"release"; ());
            }
        }
    }
    /// Until the clock of the window has moved once
    pub(in crate::tests) fn turn_clock(_rig: &Rig) {
        wait_for_clock();
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        self.close_parent();
    }
}

/// Hands out the events of the OS. Returns once the clock of the window has moved
pub fn wait_for_clock() {
    let before = TICKS.get();
    assert!(run_until(Duration::from_secs(5), || TICKS.get() != before), "the clock does not move");
}
/// Hands out the events of the OS until `done`. Returns whether it got there
fn run_until(long: Duration, done: impl Fn() -> bool) -> bool {
    let (mac, more, start) = (Cocoa::here().unwrap(), more(), Instant::now());
    // SAFETY: as written above
    unsafe {
        let clock = send!(mac, mac.class(c"NSRunLoop"), c"currentRunLoop"; Id);
        while !done() && start.elapsed() < long {
            let until = send!(mac, mac.class(c"NSDate"), c"dateWithTimeIntervalSinceNow:", 0.005 => f64; Id);
            send!(mac, clock, c"runMode:beforeDate:", *more.NSDefaultRunLoopMode.cast::<Id>() => Id, until => Id; i8);
        }
    }
    done()
}

/// On macOS there is no way to make it refuse
pub fn break_system() {}

// ---- The window of the AU. Registered with the real Audio Unit system of macOS, and opened with the same steps as a host ----

unsafe extern "C" fn one_more(_: *const [u32; 5]) -> *mut c_void {
    make(product_of::<Scope>(&INFO), Mac::here())
}
struct Unit {
    peer: Peer,
    instance: *mut c_void,
}
impl Unit {
    fn new() -> Self {
        static KIND: OnceLock<usize> = OnceLock::new();
        let peer = Peer::new();
        let mut instance = null_mut();
        // SAFETY: what is passed lives until the call is over. one_more is always there
        unsafe {
            let kind = *KIND.get_or_init(|| {
                let codes = [b"aufx", b"Unit", b"Exmp"].map(|code| u32::from_be_bytes(*code));
                let about = [codes[0], codes[1], codes[2], 0, 0];
                (peer.more.AudioComponentRegister)(&raw const about, peer.text("Example Audio: Unit").cast_const(), 0x1_0203, one_more).expose_provenance()
            });
            assert!(kind != 0);
            assert_eq!((peer.more.AudioComponentInstanceNew)(std::ptr::with_exposed_provenance_mut(kind), &raw mut instance), 0);
        }
        Unit { peer, instance }
    }
    /// The steps with which a host opens the window. Returns the NSView that holds it (with one count) and the window inside
    fn open(&mut self) -> (Id, usize) {
        let (mac, more) = (self.peer.mac, &self.peer.more);
        let mut ui = abi::CocoaUi { bundle: null(), class: null() };
        let mut size = size_of_val(&ui) as u32;
        // SAFETY: the selectors and their shapes are as the rules of macOS say
        unsafe {
            assert_eq!((more.AudioUnitGetProperty)(self.instance, abi::COCOA_UI, abi::GLOBAL, 0, (&raw mut ui).cast(), &raw mut size), 0);
            assert_eq!(size, 16);
            // A host opens the file from its location and looks for the class by name. The test looks in this file
            assert!(!send!(mac, ui.bundle.cast_mut(), c"path"; Id).is_null());
            let bundle = send!(mac, mac.class(c"NSBundle"), c"mainBundle"; Id);
            let class = send!(mac, bundle, c"classNamed:", ui.class.cast_mut() => Id; Id);
            assert!(!class.is_null(), "the class cannot be found by its name");
            (more.CFRelease)(ui.bundle);
            (more.CFRelease)(ui.class);
            let maker = send!(mac, send!(mac, class, c"alloc"; Id), c"init"; Id);
            assert_eq!(send!(mac, maker, c"interfaceVersion"; u32), 0);
            let holder = send!(mac, maker, c"uiViewForAudioUnit:withSize:", self.instance => Id, Spot::default() => Spot; Id);
            assert!(!holder.is_null());
            send!(mac, maker, c"release"; ());
            send!(mac, holder, c"retain"; Id);
            send!(mac, Peer::view(self.peer.parent), c"addSubview:", holder => Id; ());
            let outer = std::mem::replace(&mut self.peer.parent, holder.expose_provenance());
            let window = self.peer.children()[0];
            self.peer.parent = outer;
            wait_for_clock();
            (holder, window)
        }
    }
    fn close(&self, holder: Id) {
        // SAFETY: returned by open(). Released once only
        unsafe {
            send!(self.peer.mac, holder, c"removeFromSuperview"; ());
            send!(self.peer.mac, holder, c"release"; ());
        }
    }
    fn level(&self) -> f32 {
        let mut x = f32::NAN;
        // SAFETY: x can be written to
        assert_eq!(unsafe { (self.peer.more.AudioUnitGetParameter)(self.instance, LEVEL, abi::GLOBAL, 0, &raw mut x) }, 0);
        x
    }
}

#[test]
fn window_au_drag_moves_the_value_and_either_may_be_dropped_first() {
    let (width, height) = {
        let face = crate::view::parts::Face::standard(&INFO);
        (face.width.ceil() as u32, face.height.ceil() as u32)
    };
    let (x, y) = middle(LEVEL);
    for window_first in [true, false] {
        let pool = Server::start();
        let mut unit = Unit::new();
        let (holder, window) = unit.open();
        let first: Vec<f64> = INFO.params.iter().map(crate::glue::ParamInfo::default_host).collect();
        check(&unit.peer.picture(window, width, height), &fresh_of(&first, width, height), width, "the first picture");
        unit.peer.press(window, x, y);
        wait_for_clock();
        for i in 1..=10 {
            unit.peer.drag(window, x, y - 4.0 * i as f32);
            wait_for_clock();
            assert!((unit.level() - 0.02 * i as f32).abs() < 1e-6, "{}", unit.level());
        }
        unit.peer.release(window, x, y - 40.0);
        wait_for_clock();
        let instance = unit.instance;
        // SAFETY: made by Unit::new(). Disposed of once only
        let dispose = |unit: &Unit| assert_eq!(unsafe { (unit.peer.more.AudioComponentInstanceDispose)(instance) }, 0);
        if window_first {
            unit.close(holder);
            run_until(Duration::from_millis(100), || false);
            assert!((unit.level() - 0.2).abs() < 1e-6);
            let (again, _) = unit.open(); // it can be opened once more
            unit.close(again);
            dispose(&unit);
        } else {
            dispose(&unit);
            run_until(Duration::from_millis(100), || false); // if the clock were still there, it would crash here
            unit.close(holder);
        }
        run_until(Duration::from_millis(100), || false);
        drop(pool); // the NSView that was still remembered goes away here
    }
}

// ---- What a screen reader does. It asks AppKit, and AppKit asks the window ----

pub struct Reader {
    mac: &'static Cocoa,
    window: usize,
}
// SAFETY (from here down): the selectors and their shapes are as the rules of AppKit say. The window is alive
impl Reader {
    pub fn new(window: usize) -> Self {
        Reader { mac: Cocoa::here().unwrap(), window }
    }
    fn text(&self, of: Id, what: &CStr) -> Option<String> {
        // SAFETY: as written above
        unsafe {
            let text = send!(self.mac, of, what; Id);
            if text.is_null() {
                return None;
            }
            assert!(send!(self.mac, text, c"isKindOfClass:", self.mac.class(c"NSString") => Id; i8) != 0, "{what:?} is not a text");
            Some(CStr::from_ptr(send!(self.mac, text, c"UTF8String"; *const c_char)).to_str().unwrap().to_string())
        }
    }
    fn number(&self, of: Id, what: &CStr) -> f64 {
        // SAFETY: as written above
        unsafe { send!(self.mac, send!(self.mac, of, what; Id), c"doubleValue"; f64) }
    }
    fn allows(&self, item: Id, what: &CStr) -> bool {
        // SAFETY: as written above
        unsafe { send!(self.mac, item, c"isAccessibilitySelectorAllowed:", self.mac.name(what) => *const c_void; i8) != 0 }
    }
    fn items(&self) -> Vec<Id> {
        // SAFETY: as written above
        unsafe {
            let all = send!(self.mac, Peer::view(self.window), c"accessibilityChildren"; Id);
            (0..send!(self.mac, all, c"count"; usize)).map(|i| send!(self.mac, all, c"objectAtIndex:", i => usize; Id)).collect()
        }
    }
    /// The name, or for a text what it says
    fn name(&self, item: Id) -> String {
        self.text(item, c"accessibilityLabel").or_else(|| self.text(item, c"accessibilityValue")).unwrap_or_default()
    }
    fn find(&self, name: &str) -> Id {
        self.items().into_iter().find(|item| self.name(*item) == name).unwrap_or_else(|| panic!("there is no {name}"))
    }
    pub fn title(&self) -> String {
        self.text(Peer::view(self.window), c"accessibilityLabel").unwrap()
    }
    /// What is told goes to other apps, so from in here it cannot be heard
    pub fn hears(&self, what: impl FnOnce()) -> Option<Vec<String>> {
        what();
        None
    }
    /// The middle of an item, from the bottom left of the screen
    fn middle(&self, item: Id) -> Spot {
        let mut frame = Area::default();
        // SAFETY: as written above. The answer of a selector that returns an area comes in another way on each CPU, so NSValue is asked to do it
        unsafe {
            send!(self.mac, send!(self.mac, item, c"valueForKey:", self.words("accessibilityFrame") => Id; Id), c"getValue:", &raw mut frame => *mut Area; ());
        }
        Spot { x: frame.at.x + frame.width * 0.5, y: frame.at.y + frame.height * 0.5 }
    }
    fn words(&self, text: &str) -> Id {
        let text = CString::new(text).unwrap();
        // SAFETY: as written above
        unsafe { send!(self.mac, self.mac.class(c"NSString"), c"stringWithUTF8String:", text.as_ptr() => *const c_char; Id) }
    }
    /// From the screen (or, outside a window, from the outermost view) to the view
    fn off_screen(&self, at: Spot) -> Spot {
        let view = Peer::view(self.window);
        // SAFETY: as written above
        unsafe {
            let window = send!(self.mac, view, c"window"; Id);
            let at = if window.is_null() { at } else { send!(self.mac, window, c"convertPointFromScreen:", at => Spot; Spot) };
            send!(self.mac, view, c"convertPoint:fromView:", at => Spot, null_mut() => Id; Spot)
        }
    }
    fn height(&self) -> f64 {
        let mut frame = Area::default();
        // SAFETY: as written above
        unsafe { send!(self.mac, send!(self.mac, Peer::view(self.window), c"valueForKey:", self.words("frame") => Id; Id), c"getValue:", &raw mut frame => *mut Area; ()) };
        frame.height
    }
    pub(super) fn all(&self) -> Vec<Found> {
        let height = self.height();
        let one = |item: Id| {
            // SAFETY: as written above
            assert_eq!(unsafe { send!(self.mac, item, c"accessibilityParent"; Id) }, Peer::view(self.window));
            let mut frame = Area::default();
            // SAFETY: as in middle()
            unsafe { send!(self.mac, send!(self.mac, item, c"valueForKey:", self.words("accessibilityFrame") => Id; Id), c"getValue:", &raw mut frame => *mut Area; ()) };
            let corner = self.off_screen(frame.at);
            let area = [corner.x, height - corner.y - frame.height, corner.x + frame.width, height - corner.y].map(|x| x as f32);
            let role = self.text(item, c"accessibilityRole").unwrap();
            let is_value = role == "AXSlider";
            assert_eq!([c"accessibilityPerformIncrement", c"accessibilityMaxValue"].map(|what| self.allows(item, what)), [is_value; 2], "{role}");
            Found {
                name: self.name(item),
                help: self.text(item, c"accessibilityHelp").unwrap_or_default(),
                value: self.text(item, c"accessibilityValueDescription"),
                number: is_value.then(|| (self.number(item, c"accessibilityValue"), self.number(item, c"accessibilityMaxValue"))),
                on: (role == "AXCheckBox").then(|| self.number(item, c"accessibilityValue") != 0.0),
                area,
            }
        };
        self.items().into_iter().map(one).collect()
    }
    pub fn press(&self, name: &str) {
        // SAFETY: as written above
        assert!(unsafe { send!(self.mac, self.find(name), c"accessibilityPerformPress"; i8) } != 0);
        wait_for_clock();
    }
    pub fn put(&self, name: &str, to: f64) {
        // SAFETY: as written above
        unsafe {
            let to = send!(self.mac, self.mac.class(c"NSNumber"), c"numberWithDouble:", to => f64; Id);
            send!(self.mac, self.find(name), c"setAccessibilityValue:", to => Id; ());
        }
        wait_for_clock();
    }
    pub fn write(&self, name: &str, words: &str) {
        // SAFETY: as written above
        unsafe { send!(self.mac, self.find(name), c"setAccessibilityValue:", self.words(words) => Id; ()) };
        wait_for_clock();
    }
    pub fn focus(&self, name: &str) {
        // SAFETY: as written above
        unsafe { send!(self.mac, self.find(name), c"setAccessibilityFocused:", 1 => i8; ()) };
        wait_for_clock();
    }
    pub fn focused(&self) -> Option<String> {
        // SAFETY: as written above
        let now = unsafe { send!(self.mac, Peer::view(self.window), c"accessibilityFocusedUIElement"; Id) };
        // SAFETY: the same
        let has_keys = |item: &Id| unsafe { send!(self.mac, *item, c"isAccessibilityFocused"; i8) } != 0;
        let all: Vec<Id> = self.items().into_iter().filter(has_keys).collect();
        assert!(all.is_empty() && now == Peer::view(self.window) || all == [now]);
        all.first().map(|item| self.name(*item))
    }
    pub fn at(&self, x: f32, y: f32) -> Option<String> {
        let (view, height) = (Peer::view(self.window), self.height());
        // SAFETY: as written above
        unsafe {
            let at = send!(self.mac, view, c"convertPoint:toView:", Spot { x: x.into(), y: height - f64::from(y) } => Spot, null_mut() => Id; Spot);
            let window = send!(self.mac, view, c"window"; Id);
            let at = if window.is_null() { at } else { send!(self.mac, window, c"convertPointToScreen:", at => Spot; Spot) };
            let found = send!(self.mac, view, c"accessibilityHitTest:", at => Spot; Id);
            assert!({ let (a, b) = (self.middle(found), at); (a.x - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0 });
            Some(self.name(found))
        }
    }
}
