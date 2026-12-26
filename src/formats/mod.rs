//! The interface for each host format. All of them run the same `Instance`

#[cfg(any(test, target_os = "macos"))]
pub(crate) mod au;
pub(crate) mod clap;
pub(crate) mod vst3;

use crate::effect::Effect;
use crate::glue::{Knobs, PluginInfo, WINDOW};
use crate::runtime::inspect::{Inspector, Look, Place, Word};
use crate::runtime::more::Places;
use crate::runtime::instance::{Instance, Product, Stage, last_panic, shielded};
use crate::runtime::room::Room;
use crate::runtime::text::copy_text;
use crate::view::parts::Face;
use crate::view::line::Area;
use crate::view::screen::Screen;
use std::ffi::{c_char, c_int, c_void};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};

/// The name under which a program that runs the plugin finds `ReplaySwitch` (docs/spec.md 8.3): the name of an extension in CLAP, and a 16-byte number
/// in VST3. When its form changes, it gets another name, also of 16 characters
pub(crate) const REPLAY_SWITCH: &[u8; 16] = b"volund.replay.01";

/// Lets the program that runs the plugin turn off the replay memory
#[repr(C)]
#[allow(missing_docs)]
pub struct ReplaySwitch {
    pub this: *mut c_void,
    /// From the next start on. 0 turns it off, and anything else back on. Any thread may call it
    pub set: unsafe extern "C" fn(this: *mut c_void, on: c_int),
}

/// One product, as the list of what is in a file holds it
pub struct Member {
    pub(crate) product: Product,
    pub(crate) clap: clap::Listed,
}

impl Member {
    /// From the type of the product
    pub(crate) const fn of<E: Effect>() -> Self {
        const { assert!(E::Params::INFO.params.len() <= 4096, "too many knobs") };
        Member { product: Product::of::<E>(), clap: clap::Listed::of::<E>() }
    }
    /// For tests. A list with one, made from another description of the product
    #[cfg(test)]
    pub(crate) fn only(product: Product) -> &'static [Self] {
        Box::leak(Box::new([Self::from(product)]))
    }
    #[cfg(test)]
    pub(crate) fn from(product: Product) -> Self {
        Member { product, clap: clap::Listed::from(product) }
    }
}

/// All products in a file. `volund::plugin!` lists one, and `volund::suite!` those of a whole suite
pub trait Members {
    /// At least one. Hosts show them in this order
    const ALL: &'static [Member];
}

/// The contents of one plugin. `T` is what the interface of that format uses on the audio thread
pub(crate) struct Unit<T> {
    pub it: Instance,
    pub room: Room<Sound<T>>,
}

/// The part the audio thread uses
pub(crate) struct Sound<T> {
    pub stage: Stage,
    pub own: T,
}

impl<T> Sound<T> {
    #[inline]
    pub(crate) fn both(&mut self) -> (&mut Stage, &mut T) {
        (&mut self.stage, &mut self.own)
    }
}

impl<T> Unit<T> {
    pub(crate) fn new(product: Product, own: impl FnOnce(&Instance) -> T) -> Self {
        let (it, stage) = Instance::new(product);
        let own = own(&it);
        Unit { it, room: Room::new(Sound { stage, own }) }
    }

    /// Stops the sound, from the main thread. Waits for the audio thread to finish its current block
    pub(crate) fn stop(&self) {
        if let Some(mut sound) = self.room.enter() {
            self.it.deactivate(&mut sound.stage);
        }
    }

    /// What is handed to a program that wants to decide about the replay memory
    ///
    /// # Safety
    /// While what is returned is in use, `this` must not move or go away
    pub(crate) unsafe fn replay_switch(this: *const Self) -> ReplaySwitch {
        unsafe extern "C" fn set<T>(this: *mut c_void, on: c_int) {
            // SAFETY: as promised to replay_switch()
            let unit = unsafe { &*this.cast::<Unit<T>>() };
            unit.it.remember(on != 0);
        }
        ReplaySwitch { this: this.cast_mut().cast(), set: set::<T> }
    }

    /// What is handed to the tool for the checks
    ///
    /// # Safety
    /// While what is returned is in use, `this` must not move or go away
    pub(crate) unsafe fn inspector(this: *const Self) -> Inspector {
        unsafe extern "C" fn force<T>(this: *mut c_void, pace: c_int) {
            // SAFETY: as promised to inspector(). The same for the ones below
            let unit = unsafe { &*this.cast::<Unit<T>>() };
            unit.it.force(pace.into());
        }
        unsafe extern "C" fn patient<T>(this: *mut c_void, on: c_int) {
            // SAFETY: the same
            let unit = unsafe { &*this.cast::<Unit<T>>() };
            unit.it.patient(on != 0);
        }
        unsafe extern "C" fn memory<T>(this: *mut c_void) -> f64 {
            // SAFETY: the same
            let unit = unsafe { &*this.cast::<Unit<T>>() };
            shielded(|| unit.room.enter().map_or(0.0, |sound| sound.stage.engine().memory())).unwrap_or(0.0)
        }
        unsafe extern "C" fn spared<T>(this: *mut c_void) -> i64 {
            // SAFETY: the same
            let unit = unsafe { &*this.cast::<Unit<T>>() };
            let count = || unit.room.enter()?.stage.engine().replay().map(|r| r.spared() as i64);
            shielded(count).ok().flatten().unwrap_or(-1)
        }
        unsafe extern "C" fn trouble(_: *mut c_void, to: *mut c_char, size: usize) {
            let text = shielded(last_panic).unwrap_or_default();
            // SAFETY: to has a place of size bytes
            copy_text(unsafe { std::slice::from_raw_parts_mut(to, size) }, &text);
        }
        unsafe extern "C" fn look<T>(this: *mut c_void, look: *mut Look, to: *mut u32) {
            // SAFETY: the same. look can be read and written during the call
            let (it, look) = unsafe { (&(*this.cast::<Unit<T>>()).it, &mut *look) };
            if !WINDOW {
                (look.width, look.height) = (0, 0); // this is how the tool sees that there is none
                return;
            }
            let _ = shielded(|| {
                let values: Vec<f64> = (0..it.info().params.len()).map(|i| it.value(i)).collect();
                let mut screen = screen_of(it, look, &values);
                (look.width, look.height) = (screen.width as c_int, screen.height as c_int);
                if !to.is_null() {
                    screen.settle(look, &values, || it.taste(), |hear| it.play(&values, hear));
                    // SAFETY: to has a place as large as the size says
                    screen.paint_into(unsafe { std::slice::from_raw_parts_mut(to, screen.width * screen.height) });
                }
            });
        }
        unsafe extern "C" fn words<T>(this: *mut c_void, look: *const Look, to: *mut Word, room: c_int) -> c_int {
            // SAFETY: the same. look can be read, and room items can be written to to
            let (it, look) = unsafe { (&(*this.cast::<Unit<T>>()).it, &*look) };
            if !WINDOW {
                return 0;
            }
            let words = shielded(|| {
                let values: Vec<f64> = (0..it.info().params.len()).map(|i| it.value(i)).collect();
                let mut screen = screen_of(it, look, &values);
                screen.settle(look, &values, || it.taste(), |hear| it.play(&values, hear));
                screen.words()
            });
            let words = words.unwrap_or_default();
            for (i, (part, said)) in words.iter().enumerate().take(usize::try_from(room).unwrap_or(0)) {
                let Area { x0, y0, x1, y1 } = said.area;
                let part = part.map_or(-1, |part| part as c_int);
                let mut word = Word { part, cut: said.cut.into(), lost: said.lost as c_int, x: x0, y: y0, width: x1 - x0, height: y1 - y0, text: [0; 160] };
                copy_text(&mut word.text, &said.text);
                // SAFETY: the same
                unsafe { to.add(i).write(word) };
            }
            words.len() as c_int
        }
        unsafe extern "C" fn part<T>(this: *mut c_void, index: c_int, to: *mut Place) -> c_int {
            // SAFETY: the same. One can be written to to
            let (it, to) = unsafe { (&(*this.cast::<Unit<T>>()).it, &mut *to) };
            if !WINDOW {
                return 0;
            }
            let place = shielded(|| Face::standard(it.info()).place(usize::try_from(index).ok()?));
            place.ok().flatten().map(|place| *to = place).is_some().into()
        }
        unsafe extern "C" fn press<T>(this: *mut c_void, index: c_int) {
            // SAFETY: the same
            let it = unsafe { &(*this.cast::<Unit<T>>()).it };
            if let Some(i) = usize::try_from(index).ok().filter(|i| *i < it.info().actions.len()) {
                it.press(i);
            }
        }
        unsafe extern "C" fn heeded<T>(this: *mut c_void) -> u32 {
            // SAFETY: the same
            let unit = unsafe { &*this.cast::<Unit<T>>() };
            shielded(|| unit.room.enter().map_or(0, |sound| sound.stage.engine().heeded())).unwrap_or(0)
        }
        Inspector {
            this: this.cast_mut().cast(), force: force::<T>, patient: patient::<T>, memory: memory::<T>, spared: spared::<T>, trouble, look: look::<T>, part: part::<T>, words: words::<T>,
            press: press::<T>, heeded: heeded::<T>,
        }
    }
}

/// The window as it would be now, without opening it
fn screen_of(it: &Instance, look: &Look, values: &[f64]) -> Screen {
    let mut screen = Screen::of(it.info(), look, values);
    let now = it.sounds();
    screen.name(&now.sound.name, now.is_changed(it.info(), |i| values[i]));
    screen
}

/// The output buffers the host passed. If left and right overlap, right counts as not there (two sounds cannot be written to the same place)
fn apart<'a>(list: &'a [*mut f32], frames: usize, left: &'a mut [*mut f32; 2]) -> &'a [*mut f32] {
    match *list {
        [l, r, ..] if !l.is_null() && l.addr().abs_diff(r.addr()) < frames * size_of::<f32>() => {
            *left = [l, null_mut()];
            left
        }
        _ => list,
    }
}

/// Which of the inputs and outputs beyond the main ones the host has switched on, one bit each
struct Ports {
    inputs: AtomicU32,
    outputs: AtomicU32,
}

impl Ports {
    fn new(on: bool) -> Self {
        let all = if on { u32::MAX } else { 0 };
        Ports { inputs: AtomicU32::new(all), outputs: AtomicU32::new(all) }
    }
    fn turn(&self, input: bool, i: usize, on: bool) {
        let ports = if input { &self.inputs } else { &self.outputs };
        if on { ports.fetch_or(1 << i, Ordering::Relaxed) } else { ports.fetch_and(!(1 << i), Ordering::Relaxed) };
    }
    /// The places of one block. `input` and `output` give the channels the host passed for the one with that number, empty if it passed none
    #[inline(never)]
    fn places<'a>(&self, info: &PluginInfo, frames: usize, input: impl Fn(usize) -> &'a [*const f32], output: impl Fn(usize) -> &'a [*mut f32]) -> Places {
        let (inputs, outputs, mut places) = (self.inputs.load(Ordering::Relaxed), self.outputs.load(Ordering::Relaxed), Places::NONE);
        for i in (0..info.inputs.len()).filter(|i| inputs >> i & 1 != 0) {
            places.inputs[i].iter_mut().zip(input(i)).for_each(|(to, from)| *to = *from);
        }
        for i in 0..info.outputs.len() {
            let (mut left, mut pair) = ([null_mut(); 2], [null_mut(); 2]);
            pair.iter_mut().zip(apart(output(i), frames, &mut left)).for_each(|(to, from)| *to = *from);
            if outputs >> i & 1 != 0 { places.take(i, pair) } else { places.outputs[i] = pair }
        }
        places
    }
}

/// Whether the product has inputs or outputs beyond the main ones
#[inline]
fn is_wide(info: &PluginInfo) -> bool {
    info.inputs.len() + info.outputs.len() != 0
}

/// Makes the output buffers silent when no sound can be output
///
/// # Safety
/// `frames` samples can be written to every pointer that is not null
unsafe fn hush(outputs: &[*mut f32], frames: usize) {
    for &to in outputs.iter().filter(|to| !to.is_null()) {
        // SAFETY: as the caller promised
        unsafe { to.write_bytes(0, frames) };
    }
}

/// A list the host passed. Empty if null
///
/// # Safety
/// If not null, `count` items can be read, and they do not change while what is returned is in use
unsafe fn list<'a, T>(at: *const T, count: usize) -> &'a [T] {
    if at.is_null() || count == 0 {
        return &[];
    }
    // SAFETY: as the caller promised
    unsafe { std::slice::from_raw_parts(at, count) }
}

/// Writes a fault that happened to standard error. It does not matter if that fails
fn complain(text: &str) {
    let _ = std::io::Write::write_all(&mut std::io::stderr(), format!("{text}\n").as_bytes());
}

/// Checks the size of a struct and the positions of its fields
#[cfg(test)]
macro_rules! layout {
    ($($kind:ident { $size:literal $(, $field:ident $at:literal)* })*) => { $(
        assert_eq!(size_of::<$kind>(), $size, stringify!($kind));
        $( assert_eq!(std::mem::offset_of!($kind, $field), $at, concat!(stringify!($kind), ".", stringify!($field))); )*
    )* };
}
#[cfg(test)]
pub(crate) use layout;
