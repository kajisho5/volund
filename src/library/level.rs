//! Parts that work by level

use super::held::{Held, both, each, from, look, one, run, set, tell};
use super::{shown, volund_setup};
use crate::dsp::{Compressor, Follower, Gate, Limiter, Rms, Smooth, Transient};

shown! {
    #![doc = " Level"]
    #![doc = ""]
    #![doc = " Every time is in milliseconds: the time it takes to cover 63 % of a change. `key` is the level of the sound to react to, one number"]
    #![doc = " for each sample (from 0; for stereo, usually the larger of left and right). `gain` receives what to multiply the sound by. The two may"]
    #![doc = " be the same place"]

    parts {
        /// Follows the level of a sound
        type volund_follower = Held<Follower>;
        /// The level of a sound over a window of fixed length
        type volund_rms = Held<Rms>;
        /// Turns down loud sound
        type volund_compressor = Held<Compressor>;
        /// Removes quiet sound
        type volund_gate = Held<Gate>;
        /// Raises or lowers the start of a sound and what follows it separately
        type volund_transient = Held<Transient>;
        /// Moves a value towards its goal little by little
        type volund_smooth = Held<Smooth>;
        /// Never lets a single sample past the level you set
        type volund_limiter = Held<Limiter>;
    }

    /// Starts with 1 and 100 ms
    fn volund_follower_new(setup: *const volund_setup) -> *mut volund_follower {
        Held::make(setup, (), None, |s| {
            let mut part = Follower::default();
            part.prepare(s);
            part.set(1.0, 100.0);
            part
        })
    }
    fn volund_follower_set(it: *mut volund_follower, attack: f32, release: f32) {
        set(it, |p| p.set(attack, release))
    }
    /// out receives the level (from 0)
    fn volund_follower_run(it: *mut volund_follower, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }

    /// window is its length (up to 10 000)
    fn volund_rms_new(setup: *const volund_setup, window: f32) -> *mut volund_rms {
        Held::make(setup, (), None, |s| {
            let mut part = Rms::default();
            part.prepare(s, window);
            part
        })
    }
    /// level receives one number for each sample, for left and right together (from 0). It can be the key of a compressor or a gate
    fn volund_rms_run(it: *mut volund_rms, in_: *const *const f32, level: *mut f32, frames: u32) {
        run(it, from(it, in_), [level], frames, |it, x: &[_; 2], [y], count| {
            let right = it.channels - 1;
            x[0].iter().zip(&x[right]).zip(y).take(count).for_each(|((l, r), y)| *y = it.part.next([*l, *r]))
        })
    }

    /// Starts with -18 dB, a ratio of 4, a knee of 6 dB, 10 and 100 ms
    fn volund_compressor_new(setup: *const volund_setup) -> *mut volund_compressor {
        Held::make(setup, (), None, |s| {
            let mut part = Compressor::default();
            part.prepare(s);
            part.speed(10.0, 100.0);
            part
        })
    }
    /// Divides what goes over threshold (dB) by ratio. knee (dB) is the width over which it sets in gently
    fn volund_compressor_set(it: *mut volund_compressor, threshold: f32, ratio: f32, knee: f32) {
        set(it, |p| p.set(threshold, ratio, knee))
    }
    fn volund_compressor_speed(it: *mut volund_compressor, attack: f32, release: f32) {
        set(it, |p| p.speed(attack, release))
    }
    /// By how many dB it lowers a sound at level (dB) once settled. For drawing the curve
    fn volund_compressor_curve(it: *const volund_compressor, level: f32) -> f32 {
        look(it, 0.0, |p| p.curve(level))
    }
    /// By how many dB it is lowering now
    fn volund_compressor_reduction(it: *const volund_compressor) -> f32 {
        look(it, 0.0, Compressor::reduction)
    }
    fn volund_compressor_run(it: *mut volund_compressor, key: *const f32, gain: *mut f32, frames: u32) {
        one(it, key, gain, frames, Compressor::next)
    }

    /// Starts with -50 dB, a margin of 6 dB, down to -80 dB, 0.5, 50 and 100 ms
    fn volund_gate_new(setup: *const volund_setup) -> *mut volund_gate {
        Held::make(setup, (), None, |s| {
            let mut part = Gate::default();
            part.prepare(s);
            part.speed(0.5, 50.0, 100.0);
            part
        })
    }
    /// Opens above threshold (dB) and closes once the level is margin (dB) below that. Closed, it lowers the sound to floor (dB)
    fn volund_gate_set(it: *mut volund_gate, threshold: f32, margin: f32, floor: f32) {
        set(it, |p| p.set(threshold, margin, floor))
    }
    /// How fast it opens, how long it waits after the sound gets quiet, and how fast it closes
    fn volund_gate_speed(it: *mut volund_gate, attack: f32, hold: f32, release: f32) {
        set(it, |p| p.speed(attack, hold, release))
    }
    fn volund_gate_is_open(it: *const volund_gate) -> bool {
        look(it, false, Gate::is_open)
    }
    /// By how many dB it is lowering now
    fn volund_gate_reduction(it: *const volund_gate) -> f32 {
        look(it, 0.0, Gate::reduction)
    }
    fn volund_gate_run(it: *mut volund_gate, key: *const f32, gain: *mut f32, frames: u32) {
        one(it, key, gain, frames, Gate::next)
    }

    fn volund_transient_new(setup: *const volund_setup) -> *mut volund_transient {
        Held::make(setup, (), None, |s| {
            let mut part = Transient::default();
            part.prepare(s);
            part
        })
    }
    /// Both in dB, up to 48 either way
    fn volund_transient_set(it: *mut volund_transient, attack: f32, sustain: f32) {
        set(it, |p| p.set(attack, sustain))
    }
    fn volund_transient_run(it: *mut volund_transient, key: *const f32, gain: *mut f32, frames: u32) {
        one(it, key, gain, frames, Transient::next)
    }

    /// Starts with 10 ms
    fn volund_smooth_new(setup: *const volund_setup) -> *mut volund_smooth {
        Held::make(setup, (), None, |s| {
            let mut part = Smooth::default();
            part.prepare(s);
            part
        })
    }
    fn volund_smooth_set(it: *mut volund_smooth, milliseconds: f32) {
        tell(it, |p| p.set(milliseconds))
    }
    /// Sets the goal. The first one after the start or after volund_reset() is reached at once
    fn volund_smooth_to(it: *mut volund_smooth, goal: f32) {
        tell(it, |p| p.to(if goal.is_finite() { goal } else { 0.0 }))
    }
    /// out receives the value at each sample
    fn volund_smooth_run(it: *mut volund_smooth, out: *mut f32, frames: u32) {
        run(it, [], [out], frames, |it, [], [y], count| y[..count].fill_with(|| it.part.next()))
    }

    /// Looks ahead by look_ahead (ms, up to 100). That much becomes latency. Starts with -0.3 dB and 100 ms
    fn volund_limiter_new(setup: *const volund_setup, look_ahead: f32) -> *mut volund_limiter {
        Held::make(setup, (), None, |s| {
            let mut part = Limiter::default();
            part.prepare(s, look_ahead);
            part
        })
    }
    /// The level never to pass (dB), and how fast it goes back
    fn volund_limiter_set(it: *mut volund_limiter, ceiling: f32, release: f32) {
        set(it, |p| p.set(ceiling, release))
    }
    /// By how many dB it is lowering now
    fn volund_limiter_reduction(it: *const volund_limiter) -> f32 {
        look(it, 0.0, Limiter::reduction)
    }
    fn volund_limiter_run(it: *mut volund_limiter, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        both(it, in_, out, frames, Limiter::next)
    }
}
