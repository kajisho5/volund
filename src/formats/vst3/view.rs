//! The window interface of VST3

use super::{Component, Handler, abi, complain, lock, release, to_normal};
use crate::runtime::instance::shielded;
use crate::runtime::room::Room;
use crate::view::screen::Act;
#[cfg(target_os = "linux")]
use crate::window::BEAT;
use crate::window::{Beat, KIND, Window};
use abi::{Answer, Object, Rect};
use std::ffi::{CStr, c_char, c_void};
use std::mem::offset_of;
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};

/// The tables of functions, one per interface, are lined up at the head
#[repr(C)]
pub(super) struct View {
    view: *const abi::View,
    scaling: *const abi::Scaling,
    #[cfg(target_os = "linux")]
    timer: *const abi::Timer,
    references: AtomicU32,
    owner: *const Component, // its reference count has been raised by one
    inside: Room<Inside>,    // only the main thread uses it
}

struct Inside {
    window: Window,
    frame: Option<Held<abi::Frame>>,
    #[cfg(target_os = "linux")]
    clock: Option<Held<abi::RunLoop>>, // on Linux, the clock is borrowed from the host
}

const VIEW: usize = offset_of!(View, view);
const SCALING: usize = offset_of!(View, scaling);
#[cfg(target_os = "linux")]
const TIMER: usize = offset_of!(View, timer);

/// An object of the host. The reference count goes up when this is made and down when it goes away
struct Held<T>(NonNull<Object<T>>);

impl<T> Held<T> {
    /// # Safety
    /// `raw` is null or a correct one that the host prepared
    unsafe fn new(raw: *mut Object<T>) -> Option<Self> {
        let raw = NonNull::new(raw)?;
        // SAFETY: every table has Unknown at its head
        unsafe { ((*raw.cast::<Object<abi::Unknown>>().as_ref().table).add_ref)(raw.as_ptr().cast()) };
        Some(Held(raw))
    }
    fn table(&self) -> &T {
        // SAFETY: the reference count was raised, so it is alive
        unsafe { &*self.0.as_ref().table }
    }
    fn this(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }
    /// Another interface of the same object
    fn query<U>(&self, id: &abi::Id) -> Option<Held<U>> {
        let mut to = null_mut();
        // SAFETY: the same as table(). The interface received already has its reference count raised
        let answer = unsafe { ((*self.0.cast::<Object<abi::Unknown>>().as_ref().table).query)(self.this(), id, &raw mut to) };
        NonNull::new(to.cast()).filter(|_| answer == Answer::OK).map(Held)
    }
}
impl<T> Drop for Held<T> {
    fn drop(&mut self) {
        // SAFETY: gives back what was added when it was made
        unsafe { ((*self.0.cast::<Object<abi::Unknown>>().as_ref().table).release)(self.this()) };
    }
}

impl View {
    /// The reference count is 1
    pub(super) fn make(owner: &Component) -> *mut View {
        owner.references.fetch_add(1, Ordering::Relaxed);
        let inside = Inside {
            window: Window::new(&owner.unit.it),
            frame: None,
            #[cfg(target_os = "linux")]
            clock: None,
        };
        Box::into_raw(Box::new(View {
            view: &raw const VIEW_TABLE,
            scaling: &raw const SCALING_TABLE,
            #[cfg(target_os = "linux")]
            timer: &raw const TIMER_TABLE,
            references: AtomicU32::new(1),
            owner,
            inside: Room::new(inside),
        }))
    }

    fn owner(&self) -> &Component {
        // SAFETY: make() raised the reference count, so it is alive
        unsafe { &*self.owner }
    }
    fn with<R>(&self, f: impl FnOnce(&mut Inside) -> R) -> Option<R> {
        self.inside.try_enter().map(|mut inside| f(&mut inside))
    }

    fn attach(&self, parent: *mut c_void) -> Answer {
        let owner = self.owner();
        let Some(mut inside) = self.inside.try_enter() else { return Answer::NO };
        #[cfg(target_os = "linux")]
        let Some(clock) = inside.frame.as_ref().and_then(|frame| frame.query::<abi::RunLoop>(&abi::RUN_LOOP)) else {
            complain(&format!("{}: the window could not be opened (the host has no IRunLoop)", owner.unit.it.info().name.to_string_lossy()));
            return Answer::NO;
        };
        // SAFETY: the window closes before View goes away
        let beat = Beat { call: |to| unsafe { &*to.cast::<View>() }.beat(), to: std::ptr::from_ref(self).cast() };
        if let Err(why) = inside.window.attach(parent.addr(), beat) {
            complain(&format!("{}: the window could not be opened ({why})", owner.unit.it.info().name.to_string_lossy()));
            return Answer::NO;
        }
        inside.window.show();
        #[cfg(target_os = "linux")]
        {
            // SAFETY: the clock is alive. This lives until removed() takes it off
            let answer = unsafe { (clock.table().register_timer)(clock.this(), self.as_timer(), BEAT.into()) };
            inside.clock = Some(clock);
            if answer != Answer::OK {
                return answer;
            }
        }
        Answer::OK
    }
    #[cfg(target_os = "linux")]
    fn as_timer(&self) -> *mut Object<abi::Timer> {
        (&raw const self.timer).cast_mut().cast()
    }

    fn detach(&self) {
        #[cfg(target_os = "linux")]
        if let Some(clock) = self.with(|inside| inside.clock.take()).flatten() {
            // SAFETY: the same as attach()
            unsafe { (clock.table().unregister_timer)(clock.this(), self.as_timer()) };
        }
        let acts = self.with(|inside| {
            let acts = inside.window.lost();
            inside.window.detach();
            acts
        });
        self.act(&acts.unwrap_or_default());
    }

    /// Moves the window on by one frame
    fn beat(&self) {
        let owner = self.owner();
        let acts = self.with(|inside| inside.window.tick(&owner.unit.it)).unwrap_or_default();
        self.act(&acts);
        owner.serve();
    }

    /// Tells the host what the user did. It reaches the sound from the host, through process()
    fn act(&self, acts: &[Act]) {
        if acts.is_empty() {
            return;
        }
        let owner = self.owner();
        let it = &owner.unit.it;
        let handler: Option<Handler> = lock(&owner.handler).clone();
        for act in acts {
            match *act {
                Act::Turn(i, x) => it.show(i, x),
                Act::Press(i) => it.press(i),
                Act::Play(key, force) => it.finger(key, force),
                Act::Fill => it.fill(),
                Act::Grab(_) | Act::Free(_) => {}
            }
            let Some(handler) = &handler else { continue };
            // SAFETY: the reference count was raised, so it is alive
            unsafe {
                match *act {
                    Act::Grab(i) => (handler.table().begin_edit)(handler.this(), it.param(i).n),
                    Act::Turn(i, x) => (handler.table().perform_edit)(handler.this(), it.param(i).n, to_normal(it.param(i), x)),
                    Act::Free(i) => (handler.table().end_edit)(handler.this(), it.param(i).n),
                    Act::Press(_) | Act::Play(..) | Act::Fill => continue, // it is not a knob, so the host is not told
                }
            };
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.detach();
        // SAFETY: gives back what make() added
        unsafe { release::<{ super::COMPONENT }>(self.owner.cast_mut().cast()) };
    }
}

fn rect((width, height): (u32, u32)) -> Rect {
    Rect { left: 0, top: 0, right: width as i32, bottom: height as i32 }
}
fn size_of(rect: &Rect) -> (u32, u32) {
    let long = |from: i32, to: i32| to.saturating_sub(from).max(1) as u32;
    (long(rect.left, rect.right), long(rect.top, rect.bottom))
}

/// `this` points FACE bytes from the head of View. Even if it panics halfway, nothing leaks to the host
macro_rules! methods {
    ($(fn $name:ident($me:ident $(, $arg:ident: $t:ty)*) -> $r:ty $body:block)*) => { $(
        unsafe extern "system" fn $name<const FACE: usize>(this: *mut c_void $(, $arg: $t)*) -> $r {
            // SAFETY: the host passes what create_view() or query() returned, and only until the last release()
            let $me = unsafe { &*this.byte_sub(FACE).cast::<View>() };
            shielded(|| $body).unwrap_or_default()
        }
    )* };
}

unsafe extern "system" fn query<const FACE: usize>(this: *mut c_void, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
    // SAFETY: the same as in methods!. id and to are correct ones that the host prepared
    unsafe {
        let face = match id.read_unaligned() {
            abi::UNKNOWN | abi::VIEW => VIEW,
            abi::SCALING => SCALING,
            #[cfg(target_os = "linux")]
            abi::TIMER => TIMER,
            _ => {
                to.write(null_mut());
                return Answer::NO_INTERFACE;
            }
        };
        let me = this.byte_sub(FACE).cast::<View>();
        (*me).references.fetch_add(1, Ordering::Relaxed);
        to.write(me.byte_add(face).cast());
    }
    Answer::OK
}
unsafe extern "system" fn let_go<const FACE: usize>(this: *mut c_void) -> u32 {
    // SAFETY: the same as in methods!
    unsafe {
        let me = this.byte_sub(FACE).cast::<View>();
        let left = (*me).references.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            // Turns it back into the Box from make(). Nobody uses it any more
            let _ = shielded(|| drop(Box::from_raw(me)));
        }
        left
    }
}

/// # Safety
/// `kind` is null or text that ends in 0
unsafe fn suits(kind: *const c_char) -> bool {
    // SAFETY: as the caller promised
    !kind.is_null() && unsafe { CStr::from_ptr(kind) } == KIND.1
}

// SAFETY (inside every methods! from here down): the pointers passed in are correct ones that the host prepared as VST3 prescribes
methods! {
    fn add_ref(me) -> u32 { me.references.fetch_add(1, Ordering::Relaxed) + 1 }

    // SAFETY: as written above
    fn is_supported(_me, kind: *const c_char) -> Answer { unsafe { suits(kind) }.into() }
    fn attached(me, parent: *mut c_void, kind: *const c_char) -> Answer {
        // SAFETY: as written above
        if unsafe { suits(kind) } { me.attach(parent) } else { Answer::INVALID }
    }
    fn removed(me) -> Answer {
        me.detach();
        Answer::OK
    }
    // The window receives both the mouse and the keys directly from the OS
    fn on_wheel(_me, _distance: f32) -> Answer { Answer::NO }
    fn on_key(_me, _key: u16, _code: i16, _modifiers: i16) -> Answer { Answer::NO }
    fn on_focus(_me, _on: u8) -> Answer { Answer::NO }
    fn size(me, to: *mut Rect) -> Answer {
        let size = me.with(|inside| rect(inside.window.size()));
        // SAFETY: as written above
        unsafe { super::give(to, size) }
    }
    fn on_size(me, new: *mut Rect) -> Answer {
        // SAFETY: as written above
        let Some(new) = (unsafe { new.as_ref() }) else { return Answer::INVALID };
        let (width, height) = size_of(new);
        me.with(|inside| inside.window.resize(&me.owner().unit.it, width, height)).is_some().into()
    }
    fn set_frame(me, frame: *mut Object<abi::Frame>) -> Answer {
        // SAFETY: as written above
        let frame = unsafe { Held::new(frame) };
        // The previous one is released after leaving the room. The host may call again inside this
        let before = me.with(|inside| std::mem::replace(&mut inside.frame, frame));
        before.is_some().into()
    }
    fn can_resize(_me) -> Answer { Answer::OK }
    fn check_size(me, wanted: *mut Rect) -> Answer {
        // SAFETY: as written above
        let Some(wanted) = (unsafe { wanted.as_mut() }) else { return Answer::INVALID };
        let (width, height) = size_of(wanted);
        let Some((width, height)) = me.with(|inside| inside.window.fit(width, height)) else { return Answer::NO };
        (wanted.right, wanted.bottom) = (wanted.left + width as i32, wanted.top + height as i32);
        Answer::OK
    }

    fn set_scale(me, factor: f32) -> Answer {
        let Some((true, open, frame)) = me.with(|inside| {
            // Once open, the host's frame decides the size
            let frame = inside.frame.as_ref().and_then(|frame| frame.query::<abi::Frame>(&abi::FRAME));
            (inside.window.scale(factor), inside.window.is_open(), frame)
        }) else {
            return Answer::NO;
        };
        if let Some(frame) = frame.filter(|_| open) {
            let mut wanted = me.with(|inside| rect(inside.window.size())).unwrap_or_default();
            // SAFETY: the frame is alive. At the head of this is the table of the window
            unsafe { (frame.table().resize)(frame.this(), std::ptr::from_ref(me).cast_mut().cast(), &raw mut wanted) };
        }
        Answer::OK
    }
}
#[cfg(target_os = "linux")]
methods! {
    fn on_timer(me) -> () { me.beat() }
}

const fn unknown<const FACE: usize>() -> abi::Unknown {
    abi::Unknown { query: query::<FACE>, add_ref: add_ref::<FACE>, release: let_go::<FACE> }
}
static VIEW_TABLE: abi::View = abi::View {
    unknown: unknown::<VIEW>(),
    is_supported: is_supported::<VIEW>,
    attached: attached::<VIEW>,
    removed: removed::<VIEW>,
    on_wheel: on_wheel::<VIEW>,
    on_key_down: on_key::<VIEW>,
    on_key_up: on_key::<VIEW>,
    size: size::<VIEW>,
    on_size: on_size::<VIEW>,
    on_focus: on_focus::<VIEW>,
    set_frame: set_frame::<VIEW>,
    can_resize: can_resize::<VIEW>,
    check_size: check_size::<VIEW>,
};
static SCALING_TABLE: abi::Scaling = abi::Scaling { unknown: unknown::<SCALING>(), set: set_scale::<SCALING> };
#[cfg(target_os = "linux")]
static TIMER_TABLE: abi::Timer = abi::Timer { unknown: unknown::<TIMER>(), on_timer: on_timer::<TIMER> };
