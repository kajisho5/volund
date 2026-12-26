//! Parts that measure

use super::held::{Held, each, from, look, run, set};
use super::{shown, volund_setup};
use crate::dsp::{Fft, Loudness, Part, Together, TruePeak};

/// Has no sound of its own to forget
pub struct Turned(Fft);
impl Part for Turned {
    fn reset(&mut self) {}
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        0.0
    }
}
const PLAIN: volund_setup = volund_setup { rate: 48000.0, channels: 1, offline: false, live: false };

shown! {
    #![doc = " Measuring"]

    parts {
        /// Measures loudness as the ear hears it (LUFS, ITU-R BS.1770). No sound at all is minus infinity. It moves with the song
        type volund_loudness = Held<Loudness>;
        /// Measures the real peak between the samples
        type volund_true_peak = Held<TruePeak>;
        /// Measures how alike left and right are
        type volund_together = Held<Together>;
        /// Splits sound into the strength of each frequency (fast Fourier transform)
        type volund_fft = Held<Turned>;
    }

    fn volund_loudness_new(setup: *const volund_setup) -> *mut volund_loudness {
        Held::make(setup, (), Some(|p, cx, ()| p.follow(cx)), |s| {
            let mut part = Loudness::default();
            part.prepare(s);
            part
        })
    }
    fn volund_loudness_run(it: *mut volund_loudness, in_: *const *const f32, frames: u32) {
        run(it, from(it, in_), [], frames, |it, [l, r], [], count| l.iter().zip(r).take(count).for_each(|(l, r)| it.part.next([*l, *r])))
    }
    /// The last 0.4 seconds
    fn volund_loudness_momentary(it: *const volund_loudness) -> f32 {
        look(it, f32::NEG_INFINITY, Loudness::momentary)
    }
    /// The last 3 seconds
    fn volund_loudness_short_term(it: *const volund_loudness) -> f32 {
        look(it, f32::NEG_INFINITY, Loudness::short_term)
    }
    /// Everything since the start or since volund_reset(). Quiet places are left out, as the standard says
    fn volund_loudness_integrated(it: *const volund_loudness) -> f32 {
        look(it, f32::NEG_INFINITY, Loudness::integrated)
    }

    fn volund_true_peak_new(setup: *const volund_setup) -> *mut volund_true_peak {
        Held::make(setup, (), None, |s| {
            let mut part = TruePeak::default();
            part.prepare(s);
            part
        })
    }
    /// out receives the largest level around each sample (from 0), about 8 samples late
    fn volund_true_peak_run(it: *mut volund_true_peak, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }

    /// Starts with 300 ms
    fn volund_together_new(setup: *const volund_setup) -> *mut volund_together {
        Held::make(setup, (), None, |s| {
            let mut part = Together::default();
            part.prepare(s);
            part
        })
    }
    fn volund_together_set(it: *mut volund_together, milliseconds: f32) {
        set(it, |p| p.set(milliseconds))
    }
    fn volund_together_run(it: *mut volund_together, in_: *const *const f32, frames: u32) {
        run(it, from(it, in_), [], frames, |it, x: &[_; 2], [], count| {
            let right = it.channels - 1;
            x[0].iter().zip(&x[right]).take(count).for_each(|(l, r)| it.part.next([*l, *r]))
        })
    }
    /// 1 is the same sound, 0 is unrelated sound or silence, -1 is opposite sound
    fn volund_together_now(it: *const volund_together) -> f32 {
        look(it, 0.0, Together::now)
    }

    /// size is the number of points, 2 to 65536. If it is not a power of 2, the next one is used
    fn volund_fft_new(size: u32) -> *mut volund_fft {
        Held::make(&PLAIN, (), None, |s| {
            let mut part = Fft::default();
            part.prepare(s, size as usize);
            Turned(part)
        })
    }
    fn volund_fft_size(it: *const volund_fft) -> u32 {
        look(it, 0, |p| p.0.size() as u32)
    }
    /// From sound to the values of each frequency. re and im are different places with volund_fft_size() numbers each
    fn volund_fft_forward(it: *const volund_fft, re: *mut f32, im: *mut f32) {
        turn(it, re, im, Fft::forward)
    }
    /// From the values of each frequency to sound. After volund_fft_forward(), it gives back the original
    fn volund_fft_back(it: *const volund_fft, re: *mut f32, im: *mut f32) {
        turn(it, re, im, Fft::back)
    }
}

/// # Safety
/// `it` as everywhere, and `re` and `im` are NULL or different places with room for size() numbers each
unsafe fn turn(it: *const volund_fft, re: *mut f32, im: *mut f32, go: fn(&Fft, &mut [f32], &mut [f32])) {
    if re.is_null() || im.is_null() {
        return;
    }
    // SAFETY: the promise of this function
    unsafe {
        look(it, (), |p| go(&p.0, std::slice::from_raw_parts_mut(re, p.0.size()), std::slice::from_raw_parts_mut(im, p.0.size())));
    }
}
