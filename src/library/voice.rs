//! What a voice of an instrument is made of

use super::held::{Held, look, run, tell};
use super::{shown, volund_setup};
use crate::dsp::{Envelope, Osc, Part};

/// The parts of a voice, which a product resets by itself
pub struct Level(Envelope);
impl Part for Level {
    fn reset(&mut self) {
        self.0.reset();
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        f64::INFINITY // it goes on for as long as the key is held
    }
}
pub struct Tone {
    osc: Osc,
    from: f32,
}
impl Part for Tone {
    fn reset(&mut self) {
        self.osc = Osc::new(self.from);
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        f64::INFINITY // where it is now depends on every pitch it has had
    }
}

/// How far it turns in 1 sample. Half a turn is the highest pitch there is
fn sane(step: f32) -> f32 {
    if step >= 0.0 { step.min(0.5) } else { 0.0 }
}

shown! {
    #![doc = " For the voices of an instrument. These have one channel"]

    parts {
        /// How a note comes and goes (ADSR)
        type volund_envelope = Held<Level>;
        /// A wave that keeps turning at its pitch
        type volund_osc = Held<Tone>;
    }

    fn volund_envelope_new(setup: *const volund_setup) -> *mut volund_envelope {
        Held::make(setup, (), None, |s| {
            let mut part = Envelope::default();
            part.prepare(s);
            part.set(5.0, 200.0, 0.7, 200.0);
            Level(part)
        })
    }
    /// The attack, the decay and the length after the release are in milliseconds. hold is the level while the key is down (0 to 1).
    /// Starts with 5, 200, 0.7 and 200
    fn volund_envelope_set(it: *mut volund_envelope, attack: f32, decay: f32, hold: f32, release: f32) {
        tell(it, |p| p.0.set(attack, decay, if hold >= 0.0 { hold.min(1.0) } else { 0.0 }, release))
    }
    /// The key was pressed
    fn volund_envelope_start(it: *mut volund_envelope) {
        tell(it, |p| p.0.start())
    }
    /// The key was released
    fn volund_envelope_release(it: *mut volund_envelope) {
        tell(it, |p| p.0.release())
    }
    /// Nothing is left to hear
    fn volund_envelope_done(it: *const volund_envelope) -> bool {
        look(it, true, |p| p.0.done())
    }
    /// out receives 0 to 1
    fn volund_envelope_run(it: *mut volund_envelope, out: *mut f32, frames: u32) {
        run(it, [], [out], frames, |it, [], [y], count| y[..count].fill_with(|| it.part.0.next()))
    }

    /// turn is where it starts (0 to 1)
    fn volund_osc_new(turn: f32) -> *mut volund_osc {
        let from = if turn.is_finite() { turn - turn.floor() } else { 0.0 };
        Held::make(&volund_setup { rate: 48000.0, channels: 1, offline: false, live: false }, (), None, |_| Tone { osc: Osc::new(from), from })
    }
    /// step is the pitch divided by the sample rate. bend shifts the place at each sample (1 is one turn), or is NULL
    fn volund_osc_sine(it: *mut volund_osc, step: f32, bend: *const f32, out: *mut f32, frames: u32) {
        let step = sane(step);
        run(it, [bend], [out], frames, |it, [x], [y], count| {
            for (x, y) in x.iter().zip(y).take(count) {
                *y = it.part.osc.sine(step, *x);
            }
        })
    }
    /// The corners are rounded, which holds down the aliasing
    fn volund_osc_saw(it: *mut volund_osc, step: f32, out: *mut f32, frames: u32) {
        let step = sane(step);
        run(it, [], [out], frames, |it, [], [y], count| y[..count].fill_with(|| it.part.osc.saw(step)))
    }
    fn volund_osc_square(it: *mut volund_osc, step: f32, out: *mut f32, frames: u32) {
        let step = sane(step);
        run(it, [], [out], frames, |it, [], [y], count| y[..count].fill_with(|| it.part.osc.square(step)))
    }
}
