//! The window of the program on macOS: the frame with the title around the window of the product, and the menu

use super::Program;
use crate::runtime::instance::shielded;
use crate::window::Beat;
use crate::window::cocoa::{Area, Cocoa, Id, Method, Spot, send};
use std::ffi::{CStr, CString, c_void};
use std::io::{Error, Result};
use std::ptr::null_mut;

type Name = *const c_void;

/// Until the user quits. It returns only if there is no window: AppKit ends the program itself, after quit() has put everything away
pub(super) fn run(program: &mut Program) -> Result<()> {
    const ORDINARY: isize = 0; // an app with an icon in the Dock and a menu
    let mac = Cocoa::here()?;
    let info = program.player.it().info();
    let title = info.name;
    // From here on, the program is reached through this address only: by the clock and by AppKit, both on this thread
    let program: *mut Program = program;
    // SAFETY: the selectors and forms follow the rules of AppKit. The program lives until the end of the process, because the run loop below never returns
    unsafe {
        let pool = send!(mac, mac.class(c"NSAutoreleasePool"), c"alloc"; Id);
        let pool = send!(mac, pool, c"init"; Id);
        let app = send!(mac, mac.class(c"NSApplication"), c"sharedApplication"; Id);
        send!(mac, app, c"setActivationPolicy:", ORDINARY => isize; i8);
        let guide = send!(mac, guide_class(mac)?, c"alloc"; Id);
        let guide = send!(mac, guide, c"init"; Id);
        mac.put_inside(guide, program.cast());
        send!(mac, app, c"setDelegate:", guide => Id; ());
        send!(mac, app, c"setMainMenu:", menu(mac, title) => Id; ());
        let frame = open(mac, program, guide, title)?;
        send!(mac, frame, c"makeKeyAndOrderFront:", null_mut() => Id; ());
        send!(mac, app, c"activateIgnoringOtherApps:", true => bool; ());
        send!(mac, pool, c"drain"; ());
        send!(mac, app, c"run"; ());
    }
    Ok(())
}

/// The frame, with the window of the product in it, at the size of the last time
///
/// # Safety
/// `program` is alive, and `guide` is an object of guide_class()
unsafe fn open(mac: &'static Cocoa, program: *mut Program, guide: Id, title: &CStr) -> Result<Id> {
    const STYLE: usize = 1 | 2 | 4 | 8; // a title, and it can be closed, put into the Dock, and made larger
    const BUFFERED: usize = 2;
    const MOST: u32 = 1 << 14;
    let spot = |(x, y): (u32, u32)| Spot { x: x.into(), y: y.into() };
    // SAFETY: as the caller promised. A reference to the window of the product ends before AppKit is called
    unsafe {
        let Some((size, least, most, shape)) = (*program).window.as_ref().map(|it| (it.size(), it.fit(1, 1), it.fit(MOST, MOST), it.shape())) else {
            return Err(Error::other("the product has no window"));
        };
        let area = Area { at: Spot::default(), width: size.0.into(), height: size.1.into() };
        let frame = send!(mac, mac.class(c"NSWindow"), c"alloc"; Id);
        let frame = send!(mac, frame, c"initWithContentRect:styleMask:backing:defer:", area => Area, STYLE => usize, BUFFERED => usize, false => bool; Id);
        if frame.is_null() {
            return Err(Error::other("the NSWindow cannot be made"));
        }
        send!(mac, frame, c"setReleasedWhenClosed:", false => bool; ());
        send!(mac, frame, c"setTitle:", text(mac, title) => Id; ());
        send!(mac, frame, c"setContentAspectRatio:", spot(shape) => Spot; ());
        send!(mac, frame, c"setContentMinSize:", spot(least) => Spot; ());
        send!(mac, frame, c"setContentMaxSize:", spot(most) => Spot; ());
        send!(mac, frame, c"setBackgroundColor:", send!(mac, mac.class(c"NSColor"), c"blackColor"; Id) => Id; ());
        send!(mac, frame, c"setAcceptsMouseMovedEvents:", true => bool; ());
        let inner = send!(mac, frame, c"contentView"; Id);
        let beat = Beat { call: beat, to: program.cast_const().cast() };
        if let Some(window) = &mut (*program).window {
            // On macOS, the frame passes the keys on to its first responder by itself. So it counts as having them, and that is what the window becomes
            window.framed();
            window.attach(inner.expose_provenance(), beat).map_err(Error::other)?;
            window.show();
        }
        send!(mac, frame, c"setDelegate:", guide => Id; ());
        send!(mac, frame, c"center"; ());
        Ok(frame)
    }
}

/// The clock of the window
///
/// # Safety
/// `program` is what was given to `Beat`
unsafe fn beat(program: *const c_void) {
    // SAFETY: only the main thread is here, and nothing else holds the program while AppKit runs
    unsafe { &mut *program.cast_mut().cast::<Program>() }.beat();
}

/// # Safety
/// It is called on the main thread, and the answer is used before the pool is drained. The same below
unsafe fn text(mac: &'static Cocoa, text: &CStr) -> Id {
    // SAFETY: the text ends in 0
    unsafe { send!(mac, mac.class(c"NSString"), c"stringWithUTF8String:", text.as_ptr() => *const std::ffi::c_char; Id) }
}

/// The menu at the top of the screen, with what every app on a Mac has. AppKit does all of it
unsafe fn menu(mac: &'static Cocoa, title: &CStr) -> Id {
    let named = |word: &str| CString::new(format!("{word} {}", title.to_string_lossy())).unwrap_or_default();
    let (hide, quit) = (named("Hide"), named("Quit"));
    let first: [(&CStr, &CStr, &CStr); 4] =
        [(&hide, c"hide:", c"h"), (c"Show All", c"unhideAllApplications:", c""), (c"", c"", c""), (&quit, c"terminate:", c"q")];
    let second: [(&CStr, &CStr, &CStr); 3] = [(c"Minimize", c"performMiniaturize:", c"m"), (c"Zoom", c"performZoom:", c""), (c"Close", c"performClose:", c"w")];
    // SAFETY: the selectors and forms follow the rules of AppKit. What is made here belongs to the menu in the end
    unsafe {
        let new = |title: &CStr| {
            let menu = send!(mac, mac.class(c"NSMenu"), c"alloc"; Id);
            send!(mac, menu, c"initWithTitle:", text(mac, title) => Id; Id)
        };
        let bar = new(c"");
        for (title, rows) in [(title, &first[..]), (c"Window", &second[..])] {
            let menu = new(title);
            for (word, what, key) in rows {
                if word.is_empty() {
                    let line = send!(mac, mac.class(c"NSMenuItem"), c"separatorItem"; Id);
                    send!(mac, menu, c"addItem:", line => Id; ());
                } else {
                    let (word, key) = (text(mac, word), text(mac, key));
                    send!(mac, menu, c"addItemWithTitle:action:keyEquivalent:", word => Id, mac.name(what) => Name, key => Id; Id);
                }
            }
            let place = send!(mac, bar, c"addItemWithTitle:action:keyEquivalent:", text(mac, title) => Id, std::ptr::null() => Name, text(mac, c"") => Id; Id);
            send!(mac, bar, c"setSubmenu:forItem:", menu => Id, place => Id; ());
        }
        bar
    }
}

// ---- What AppKit tells about the program and its window. It calls all of it on the main thread ----

/// The class of the object that is told
fn guide_class(mac: &'static Cocoa) -> Result<Id> {
    const ONE: &CStr = c"v@:@";
    let methods: [Method; 3] = [
        (c"windowDidResize:", resized as *const c_void, ONE),
        (c"applicationShouldTerminateAfterLastWindowClosed:", yes as *const c_void, c"c@:@"),
        (c"applicationWillTerminate:", quit as *const c_void, ONE),
    ];
    // SAFETY: the names and forms follow the rules of AppKit. It is made only once, because run() is called only once
    let class = unsafe { mac.make_class(c"NSObject", "VolundProgram", resized as *const c_void, &methods) };
    if class.is_null() {
        return Err(Error::other("the class cannot be registered"));
    }
    // SAFETY: made just now
    unsafe { (mac.objc_registerClassPair)(class) };
    Ok(class)
}

/// # Safety
/// `guide` is the object that run() made
unsafe fn with(guide: Id, f: impl FnOnce(&'static Cocoa, &mut Program)) {
    let Ok(mac) = Cocoa::here() else { return };
    // SAFETY: as the caller promised. The program lives until the end of the process, and only this thread uses it
    if let Some(program) = unsafe { mac.inside(guide).cast::<Program>().as_mut() } {
        let _ = shielded(|| f(mac, program));
    }
}

unsafe extern "C" fn resized(guide: Id, _: Name, what: Id) {
    // SAFETY: AppKit passes the object of run(), and a message that comes from the frame
    unsafe {
        with(guide, |mac, program| {
            let frame = send!(mac, what, c"object"; Id);
            let inner = send!(mac, frame, c"contentView"; Id);
            // asked for in this way, because a function that returns an area is called differently on the two kinds of Mac
            let mut area = Area::default();
            let value = send!(mac, inner, c"valueForKey:", text(mac, c"frame") => Id; Id);
            send!(mac, value, c"getValue:size:", &raw mut area => *mut Area, size_of::<Area>() => usize; ());
            if let Some(window) = &mut program.window {
                window.resize(program.player.it(), area.width.round() as u32, area.height.round() as u32);
            }
        });
    }
}
unsafe extern "C" fn yes(_: Id, _: Name, _: Id) -> i8 {
    1
}
/// The user quits or closed the window, or the computer is being shut down. When this returns, AppKit ends the process
unsafe extern "C" fn quit(guide: Id, _: Name, _: Id) {
    // SAFETY: AppKit passes the object of run()
    unsafe { with(guide, |_, program| _ = program.end()) };
}
