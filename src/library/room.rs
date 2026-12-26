//! Parts that delay sound, and the place between left and right

use super::held::{Held, both, each, from, keep, run, set, to};
use super::{shown, volund_setup};
use crate::dsp::convolution::Still;
use crate::dsp::{Chorus, Delay, Echo, Impulse, Phaser, Pitch, Reverb, Widen, pan};

shown! {
    #![doc = " Space and time"]
    #![doc = ""]
    #![doc = " volund_echo, volund_reverb and volund_phaser return only what they add. Mix it with the original yourself"]

    parts {
        /// Delays sound. Lengths between samples are read smoothly too
        type volund_delay = Held<Delay>;
        /// Echoes that can get darker each time
        type volund_echo = Held<Echo>;
        /// A reverb. It moves with the song
        type volund_reverb = Held<Reverb, [f32; 3]>;
        /// Uses a long sound as a filter: a recording of a room, the cabinet of an amplifier. It has no latency at any length
        type volund_convolution = Held<Still>;
        /// Widens sound as if several people were playing. It moves with the song
        type volund_chorus = Held<Chorus, ([f32; 4], u32)>;
        /// Cancels out a few frequencies and slowly moves them. It moves with the song
        type volund_phaser = Held<Phaser, ([f32; 4], u32)>;
        /// Changes the pitch but not the length. It moves with the song
        type volund_pitch = Held<Pitch, f32>;
        /// Widens sound that has little difference between left and right. The sum of the two does not change
        type volund_widen = Held<Widen>;
    }

    /// longest is the longest delay (seconds)
    fn volund_delay_new(setup: *const volund_setup, longest: f64) -> *mut volund_delay {
        Held::make(setup, (), None, |s| {
            let mut part = Delay::default();
            part.prepare(s, longest);
            part
        })
    }
    /// Delays by the same number of samples all the time
    fn volund_delay_run(it: *mut volund_delay, in_: *const *const f32, out: *const *mut f32, frames: u32, samples: f64) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x, samples))
    }
    /// The delay moves: samples has one number for each sample, for all the channels
    fn volund_delay_move(it: *mut volund_delay, in_: *const *const f32, out: *const *mut f32, frames: u32, samples: *const f32) {
        let [l, r] = from(it, in_);
        run(it, [l, r, samples], to(it, out), frames, |it, x, y: &mut [_; 2], count| {
            for (c, y) in y.iter_mut().take(it.channels).enumerate() {
                for (i, y) in y.iter_mut().take(count).enumerate() {
                    *y = it.part.next(c, x[c][i], x[2][i].into());
                }
            }
        })
    }

    /// longest is the longest time between echoes (seconds)
    fn volund_echo_new(setup: *const volund_setup, longest: f64) -> *mut volund_echo {
        Held::make(setup, (), None, |s| {
            let mut part = Echo::default();
            part.prepare(s, longest);
            part.set(0.25, 0.0, 0.0);
            part
        })
    }
    /// The time between echoes (seconds) and how much is fed back (0 to 1). With cross at 0 they go straight, at 1 they bounce between left and right
    fn volund_echo_set(it: *mut volund_echo, seconds: f32, feedback: f32, cross: f32) {
        set(it, |p| p.set(seconds, feedback, cross))
    }
    /// Where every repeat is cut (Hz). With 20 and 20000, nothing is cut
    fn volund_echo_tone(it: *mut volund_echo, low: f32, high: f32) {
        set(it, |p| p.tone(low, high))
    }
    fn volund_echo_run(it: *mut volund_echo, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        both(it, in_, out, frames, Echo::next)
    }

    /// Starts with 2 seconds, size 1 and motion 0.5
    fn volund_reverb_new(setup: *const volund_setup) -> *mut volund_reverb {
        Held::make(setup, [2.0, 1.0, 0.5], Some(|p, cx, [seconds, size, motion]| p.set(cx, seconds, size, motion)), |s| {
            let mut part = Reverb::default();
            part.prepare(s);
            part
        })
    }
    /// How long it lasts until it has fallen by 60 dB (0.1 to 60 seconds), how large the room is (0.2 to 2), and how much it moves (0 to 1)
    fn volund_reverb_set(it: *mut volund_reverb, seconds: f32, size: f32, motion: f32) {
        keep(it, [seconds, size, motion])
    }
    /// The wait before it begins (ms, 0 to 500)
    fn volund_reverb_wait(it: *mut volund_reverb, milliseconds: f32) {
        set(it, |p| p.wait(milliseconds))
    }
    /// How many times as long it lasts below low_hz and above high_hz (0.1 to 2)
    fn volund_reverb_tone(it: *mut volund_reverb, low: f32, low_hz: f32, high: f32, high_hz: f32) {
        set(it, |p| p.tone(low, low_hz, high, high_hz))
    }
    fn volund_reverb_run(it: *mut volund_reverb, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        both(it, in_, out, frames, Reverb::next)
    }

    /// left and right have count samples each, at the sample rate of setup, and are copied. With right at NULL, left is used for both sides.
    /// Anything after 60 seconds is left out. To change the sound, make a new part
    fn volund_convolution_new(setup: *const volund_setup, left: *const f32, right: *const f32, count: u32) -> *mut volund_convolution {
        let side = |from: *const f32| if from.is_null() { Vec::new() } else { std::slice::from_raw_parts(from, count as usize).to_vec() };
        Held::make(setup, (), None, |s| {
            let sound = if right.is_null() { Impulse::new(side(left)) } else { Impulse::stereo(side(left), side(right)) };
            Still::new(s, &sound)
        })
    }
    fn volund_convolution_run(it: *mut volund_convolution, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        run(it, from(it, in_), to(it, out), frames, |it, x, y: &mut [_; 2], count| {
            for (c, y) in y.iter_mut().take(it.channels).enumerate() {
                it.part.pass(c, &x[c][..count], &mut y[..count]);
            }
        })
    }

    /// Starts with 0.5 Hz, 10 and 4 ms, no feedback and 2 voices
    fn volund_chorus_new(setup: *const volund_setup) -> *mut volund_chorus {
        let tell: fn(&mut Chorus, &crate::Context, _) = |p, cx, ([hz, delay, depth, feedback], voices): ([f32; 4], u32)| p.set(cx, hz, delay, depth, feedback, voices as usize);
        Held::make(setup, ([0.5, 10.0, 4.0, 0.0], 2), Some(tell), |s| {
            let mut part = Chorus::default();
            part.prepare(s);
            part
        })
    }
    /// How fast it moves (Hz), the delay and its depth (ms), the feedback (-1 to 1) and the number of voices (1 to 4)
    fn volund_chorus_set(it: *mut volund_chorus, hz: f32, delay: f32, depth: f32, feedback: f32, voices: u32) {
        keep(it, ([hz, delay, depth, feedback], voices))
    }
    fn volund_chorus_run(it: *mut volund_chorus, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }

    /// Starts with 0.3 Hz, 200 to 2000 Hz, 6 stages and no feedback
    fn volund_phaser_new(setup: *const volund_setup) -> *mut volund_phaser {
        let tell: fn(&mut Phaser, &crate::Context, _) = |p, cx, ([hz, low, high, feedback], stages): ([f32; 4], u32)| p.set(cx, hz, low, high, stages as usize, feedback);
        Held::make(setup, ([0.3, 200.0, 2000.0, 0.0], 6), Some(tell), |s| {
            let mut part = Phaser::default();
            part.prepare(s);
            part
        })
    }
    /// How fast it moves (Hz), the range it moves in (Hz), the number of stages (2 to 12; every 2 cancel out one place) and the feedback (-1 to 1)
    fn volund_phaser_set(it: *mut volund_phaser, hz: f32, low: f32, high: f32, stages: u32, feedback: f32) {
        keep(it, ([hz, low, high, feedback], stages))
    }
    fn volund_phaser_run(it: *mut volund_phaser, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }

    fn volund_pitch_new(setup: *const volund_setup) -> *mut volund_pitch {
        Held::make(setup, 0.0, Some(|p, cx, semitones| p.set(cx, semitones)), |s| {
            let mut part = Pitch::default();
            part.prepare(s);
            part
        })
    }
    /// How many semitones to go up. Negative values go down. The sound is late by 0 to 60 ms, and that keeps moving
    fn volund_pitch_set(it: *mut volund_pitch, semitones: f32) {
        keep(it, semitones)
    }
    fn volund_pitch_run(it: *mut volund_pitch, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        each(it, in_, out, frames, |p, c, x| p.next(c, x))
    }

    fn volund_widen_new(setup: *const volund_setup) -> *mut volund_widen {
        Held::make(setup, (), None, |s| {
            let mut part = Widen::default();
            part.prepare(s);
            part
        })
    }
    /// How much to widen, 0 to 1
    fn volund_widen_set(it: *mut volund_widen, amount: f32) {
        set(it, |p| p.set(amount))
    }
    fn volund_widen_run(it: *mut volund_widen, in_: *const *const f32, out: *const *mut f32, frames: u32) {
        both(it, in_, out, frames, Widen::next)
    }

    /// From where to place a sound (-1 is left, 1 is right), the gains for left and right. Wherever it is, it is equally loud
    fn volund_pan(position: f32, left: *mut f32, right: *mut f32) {
        crate::math::choose();
        let gains = pan(position);
        for (to, gain) in [left, right].into_iter().zip(gains) {
            if !to.is_null() {
                to.write(gain);
            }
        }
    }
}
