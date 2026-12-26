//! Movement, noise and random numbers

use super::held::{Held, keep, make_each, tell};
use super::{shown, volund_setup};
use crate::dsp::{Lfo, Noise, Random, Wave};

/// How fast a movement goes
#[derive(Clone, Copy)]
pub enum Pace {
    Hz(f32),
    Beats(f32),
}
/// In the order of the enum in the header
const WAVES: [Wave; 7] = [Wave::Sine, Wave::Triangle, Wave::Rise, Wave::Fall, Wave::Square, Wave::Steps, Wave::Drift];

shown! {
    #![doc = " Movement, noise and random numbers. All of these move with the song"]

    parts {
        /// A slow movement (LFO)
        type volund_lfo = Held<Lfo, Pace>;
        /// Random numbers. The same place in the song always gives the same ones
        type volund_random = Held<Random>;
        /// Noise. The same place in the song always sounds the same
        type volund_noise = Held<Noise>;
    }

    /// Starts as a smooth wave with 1 Hz
    fn volund_lfo_new(setup: *const volund_setup) -> *mut volund_lfo {
        let pace: fn(&mut Lfo, &crate::Context, Pace) = |p, cx, pace| match pace {
            Pace::Hz(hz) => p.run(cx, hz),
            Pace::Beats(beats) => p.run_beats(cx, beats),
        };
        Held::make(setup, Pace::Hz(1.0), Some(pace), |s| {
            let mut part = Lfo::default();
            part.prepare(s);
            part
        })
    }
    /// wave is one of volund_wave. spread is how far right runs ahead of left (0.25 is a quarter turn)
    fn volund_lfo_shape(it: *mut volund_lfo, wave: u32, spread: f32) {
        tell(it, |p| (p.wave, p.spread) = (WAVES.get(wave as usize).copied().unwrap_or_default(), if spread.is_finite() { spread } else { 0.0 }))
    }
    /// Turns per second
    fn volund_lfo_hz(it: *mut volund_lfo, hz: f32) {
        keep(it, Pace::Hz(hz))
    }
    /// One turn every so many beats. The tempo comes from volund_play(), and is 120 without it
    fn volund_lfo_beats(it: *mut volund_lfo, beats: f32) {
        keep(it, Pace::Beats(beats))
    }
    /// out receives -1 to 1
    fn volund_lfo_run(it: *mut volund_lfo, out: *const *mut f32, frames: u32) {
        make_each(it, out, frames, Lfo::next)
    }

    /// A different seed gives different numbers
    fn volund_random_new(setup: *const volund_setup, seed: u32) -> *mut volund_random {
        Held::make(setup, (), Some(|p, cx, ()| p.follow(cx)), |_| Random::new(seed))
    }
    /// out receives -1 to 1
    fn volund_random_run(it: *mut volund_random, out: *const *mut f32, frames: u32) {
        make_each(it, out, frames, Random::next)
    }

    /// A different seed gives different noise
    fn volund_noise_new(setup: *const volund_setup, seed: u32) -> *mut volund_noise {
        Held::make(setup, (), Some(|p, cx, ()| p.follow(cx)), |s| {
            let mut part = Noise::new(seed);
            part.prepare(s);
            part
        })
    }
    /// The same strength at every frequency
    fn volund_noise_white(it: *mut volund_noise, out: *const *mut f32, frames: u32) {
        make_each(it, out, frames, Noise::white)
    }
    /// The same strength in every octave
    fn volund_noise_pink(it: *mut volund_noise, out: *const *mut f32, frames: u32) {
        make_each(it, out, frames, Noise::pink)
    }
}
