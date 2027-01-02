//! The window interface of CLAP

use super::{Plugin, abi};
use crate::runtime::instance::shielded;
use crate::view::screen::Act;
use crate::window::{Beat, KIND, Window};
use std::ffi::{CStr, c_char, c_void};

/// The open window, and the clock that moves it
pub(super) struct Opened {
    window: Window,
    #[cfg(target_os = "linux")]
    clock: clock::Clock,
}

#[cfg(target_os = "linux")]
mod clock {
    use super::{Plugin, abi};
    use crate::window::BEAT;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::JoinHandle;
    use std::time::Duration;

    pub enum Clock {
        None,
        /// The id of the host's timer
        Host(u32),
        /// In hosts without a timer, our own thread asks for a call on the main thread
        Own(Arc<AtomicBool>, Option<JoinHandle<()>>),
    }

    /// The place of the host, to hand to another thread
    struct Caller(*const abi::Host);
    // SAFETY: only request_callback() is called, and by the CLAP rules any thread may call it. Clock::Own ends before the plugin goes away
    unsafe impl Send for Caller {}

    impl Plugin {
        pub(super) fn start_clock(&self) -> Clock {
            // SAFETY: received from the host in init()
            let timer = unsafe { self.known().timer.as_ref() };
            let mut id = abi::NOTHING;
            if let Some(register) = timer.and_then(|timer| timer.register)
                // SAFETY: the same. id can be written
                && unsafe { register(self.host, BEAT, &raw mut id) }
            {
                return Clock::Host(id);
            }
            let (on, caller) = (Arc::new(AtomicBool::new(true)), Caller(self.host));
            let run = {
                let on = on.clone();
                move || {
                    let caller = caller;
                    // SAFETY: as written at Caller
                    let Some(call) = (unsafe { (*caller.0).request_callback }) else { return };
                    while on.load(Ordering::Relaxed) {
                        // SAFETY: the same
                        unsafe { call(caller.0) };
                        std::thread::sleep(Duration::from_millis(BEAT.into()));
                    }
                }
            };
            std::thread::Builder::new().name("volund window".into()).spawn(run).map_or(Clock::None, |thread| Clock::Own(on, Some(thread)))
        }

        pub(super) fn stop_clock(&self, clock: &mut Clock) {
            match std::mem::replace(clock, Clock::None) {
                Clock::None => {}
                Clock::Host(id) => {
                    // SAFETY: received from the host in init()
                    if let Some(unregister) = unsafe { self.known().timer.as_ref() }.and_then(|timer| timer.unregister) {
                        // SAFETY: the same
                        unsafe { unregister(self.host, id) };
                    }
                }
                Clock::Own(on, thread) => {
                    on.store(false, Ordering::Relaxed);
                    let _ = thread.map(JoinHandle::join);
                }
            }
        }
    }
}

impl Plugin {
    /// Moves the window on by one frame
    pub(super) fn beat(&self) {
        let acts = match self.window.try_enter() {
            Some(mut opened) => opened.as_mut().map_or(Vec::new(), |opened| opened.window.tick(&self.unit.it)),
            None => return, // the host called again while the window was being moved on
        };
        self.act(&acts);
        // A file that was chosen is not an act. While nothing plays, nobody else would tell the host about it
        self.serve();
        self.tell_dirty();
    }

    /// Delivers what the user did to the sound and to the host
    fn act(&self, acts: &[Act]) {
        if acts.is_empty() {
            return;
        }
        let it = &self.unit.it;
        for act in acts {
            match *act {
                Act::Grab(i) => it.hold(i, true),
                Act::Turn(i, x) => it.turn(i, x),
                Act::Free(i) => it.hold(i, false),
                Act::Press(i) => it.press(i),
                Act::Play(key, force) => it.finger(key, force),
                Act::Fill => it.fill(),
            }
        }
        self.serve();
        if acts.iter().any(|act| matches!(act, Act::Play(..))) {
            self.wake();
        }
        // SAFETY: received from the host in init()
        if let Some(flush) = unsafe { self.known().params.as_ref() }.and_then(|x| x.request_flush) {
            // SAFETY: the same
            unsafe { flush(self.host) };
        }
    }

    fn close(&self) {
        let Some(mut room) = self.window.enter() else { return };
        let Some(mut opened) = room.take() else { return };
        drop(room);
        #[cfg(target_os = "linux")]
        self.stop_clock(&mut opened.clock);
        self.act(&opened.window.lost());
    }

    /// Does something to the open window
    fn with<R>(&self, f: impl FnOnce(&mut Opened) -> R) -> Option<R> {
        self.window.enter()?.as_mut().map(f)
    }
}

impl Drop for Plugin {
    /// Even in a host that drops the plugin without closing the window, no clock is left behind
    fn drop(&mut self) {
        let _ = shielded(|| self.close());
    }
}

/// Whether it is a kind of window that can be used. No floating windows are made
///
/// # Safety
/// `kind` is null or text that ends in 0
unsafe fn suits(kind: *const c_char, floating: bool) -> bool {
    // SAFETY: as the caller promised
    !floating && !kind.is_null() && unsafe { CStr::from_ptr(kind) } == KIND.0
}

// SAFETY (inside every answer! from here down): the pointers passed in are correct ones that the host prepared as CLAP prescribes

static GUI: abi::Gui = abi::Gui {
    is_supported: answer!(|_me, kind: *const c_char, floating: bool| -> bool {
        // SAFETY: as written above
        unsafe { suits(kind, floating) }
    }),
    preferred: answer!(|_me, kind: *mut *const c_char, floating: *mut bool| -> bool {
        // SAFETY: as written above
        unsafe {
            kind.write(KIND.0.as_ptr());
            floating.write(false);
        }
        true
    }),
    create: answer!(|me, kind: *const c_char, floating: bool| -> bool {
        // SAFETY: as written above
        if !unsafe { suits(kind, floating) } {
            return false;
        }
        let Some(mut room) = me.window.enter() else { return false };
        if room.is_none() {
            *room = Some(Opened {
                window: Window::new(&me.unit.it),
                #[cfg(target_os = "linux")]
                clock: clock::Clock::None,
            });
        }
        true
    }),
    destroy: answer!(|me| -> () { me.close() }),
    set_scale: answer!(|me, scale: f64| -> bool { me.with(|opened| opened.window.scale(scale as f32)).unwrap_or(false) }),
    size: answer!(|me, width: *mut u32, height: *mut u32| -> bool {
        let Some(size) = me.with(|opened| opened.window.size()) else { return false };
        // SAFETY: as written above
        unsafe {
            width.write(size.0);
            height.write(size.1);
        }
        true
    }),
    can_resize: answer!(|_me| -> bool { true }),
    resize_hints: answer!(|me, to: *mut abi::ResizeHints| -> bool {
        let hints = me.with(|opened| opened.window.shape()).map(|(width, height)| abi::ResizeHints { across: true, down: true, keep_shape: true, width, height });
        // SAFETY: as written above
        unsafe { super::give(to, hints) }
    }),
    adjust_size: answer!(|me, width: *mut u32, height: *mut u32| -> bool {
        // SAFETY: as written above. width and height can be read and written
        unsafe {
            let Some(size) = me.with(|opened| opened.window.fit(width.read(), height.read())) else { return false };
            width.write(size.0);
            height.write(size.1);
        }
        true
    }),
    set_size: answer!(|me, width: u32, height: u32| -> bool { me.with(|opened| opened.window.resize(&me.unit.it, width, height)).is_some() }),
    set_parent: answer!(|me, parent: *const abi::Window| -> bool {
        // SAFETY: as written above
        let parent = unsafe { parent.read() };
        // SAFETY: the same
        if !unsafe { suits(parent.kind, false) } {
            return false;
        }
        // Lets go of the knob that was held inside the previous parent
        let Some(acts) = me.with(|opened| opened.window.lost()) else { return false };
        me.act(&acts);
        let Some(mut room) = me.window.enter() else { return false };
        let Some(opened) = room.as_mut() else { return false };
        // SAFETY: the window closes before the plugin goes away
        let beat = Beat { call: |to| unsafe { &*to.cast::<Plugin>() }.beat(), to: std::ptr::from_ref(me).cast() };
        if let Err(why) = opened.window.attach(parent.handle.addr(), beat) {
            super::complain(&format!("{}: the window could not be opened ({why})", me.unit.it.info().name.to_string_lossy()));
            return false;
        }
        #[cfg(target_os = "linux")]
        if matches!(opened.clock, clock::Clock::None) {
            opened.clock = me.start_clock();
        }
        true
    }),
    set_transient: answer!(|_me, _window: *const abi::Window| -> bool { false }),
    suggest_title: answer!(|_me, _title: *const c_char| -> () {}),
    show: answer!(|me| -> bool { me.with(|opened| opened.window.show()).is_some() }),
    hide: answer!(|me| -> bool {
        let Some(acts) = me.with(|opened| opened.window.hide()) else { return false };
        me.act(&acts);
        true
    }),
};

static TIMER: abi::Timer = abi::Timer { on_timer: answer!(|me, _id: u32| -> () { me.beat() }) };

pub(super) fn tables() -> [(&'static CStr, *const c_void); 2] {
    [(abi::GUI, (&raw const GUI).cast()), (abi::TIMER, (&raw const TIMER).cast())]
}
