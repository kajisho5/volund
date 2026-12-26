//! Parts that bend the wave

use super::held::{Held, each, keep};
use super::{shown, volund_setup};
use crate::dsp::{Bend, Crush, Oversample, curve};
use std::ffi::c_void;

/// A way to bend, written in the other language. NULL leaves the sound as it is
pub type volund_curve = Option<unsafe extern "C" fn(*mut c_void, f32) -> f32>;

shown! {
    #![doc = " Bending the wave"]
    #![doc = ""]
    #![doc = " A volund_curve is a function that says how to bend: it gets the level of one sample and returns another level. `with` is what you"]
    #![doc = " passed along, for example your own settings. It is called on the thread that calls _run, several times for every sample, and must not"]
    #![doc = " throw. If it calls math functions of the system, the last digits can differ between systems. Those of the functions volund_curve_..."]
    #![doc = " below do not, and they can be used as they are, with NULL for `with`"]

    parts {
        /// Bends with far less aliasing than when it is computed directly, 1 sample late
        type volund_bend = Held<Bend>;
        /// Computes at 2, 4 or 8 times the rate, for strong bending with hardly any aliasing
        type volund_oversample = Held<Oversample>;
        /// Lowers the resolution: fewer bits, and fewer points per second. It moves with the song
        type volund_crush = Held<Crush, [f32; 2]>;
    }

    fn volund_bend_new(setup: *const volund_setup) -> *mut volund_bend {
        Held::make(setup, (), None, |s| {
            let mut part = Bend::default();
            part.prepare(s);
            part
        })
    }
    fn volund_bend_run(it: *mut volund_bend, in_: *const *const f32, out: *const *mut f32, frames: u32, curve: volund_curve, with: *mut c_void) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x, |x| curve.map_or(x, |curve| curve(with, x))))
    }

    /// times is 1, 2, 4 or 8
    fn volund_oversample_new(setup: *const volund_setup, times: u32) -> *mut volund_oversample {
        Held::make(setup, (), None, |s| {
            let mut part = Oversample::default();
            part.prepare(s, times as usize);
            part
        })
    }
    fn volund_oversample_run(it: *mut volund_oversample, in_: *const *const f32, out: *const *mut f32, frames: u32, curve: volund_curve, with: *mut c_void) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x, |x| curve.map_or(x, |curve| curve(with, x))))
    }

    /// Bends smoothly, the same above and below
    fn volund_curve_tanh(_with: *mut c_void, x: f32) -> f32 {
        x.tanh()
    }
    /// Like a vacuum tube, differently above and below
    fn volund_curve_tube(_with: *mut c_void, x: f32) -> f32 {
        curve::tube(x)
    }
    /// Clips, with slightly rounded corners
    fn volund_curve_clip(_with: *mut c_void, x: f32) -> f32 {
        curve::clip(x)
    }
    /// Folds back instead of clipping
    fn volund_curve_fold(_with: *mut c_void, x: f32) -> f32 {
        curve::fold(x)
    }
    /// Saturates gently, like tape
    fn volund_curve_tape(_with: *mut c_void, x: f32) -> f32 {
        curve::tape(x)
    }
    /// Turns the lower half up, which gives a sound one octave up
    fn volund_curve_mirror(_with: *mut c_void, x: f32) -> f32 {
        curve::mirror(x)
    }

    fn volund_crush_new(setup: *const volund_setup) -> *mut volund_crush {
        Held::make(setup, [24.0, f32::MAX], Some(|p, cx, [bits, hz]| p.set(cx, bits, hz)), |s| {
            let mut part = Crush::default();
            part.prepare(s);
            part
        })
    }
    /// bits is 1 to 24, hz is from 100 up
    fn volund_crush_set(it: *mut volund_crush, bits: f32, hz: f32) {
        keep(it, [bits, hz])
    }
    fn volund_crush_run(it: *mut volund_crush, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }
}
