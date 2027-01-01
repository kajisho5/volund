//! DSP parts. Put them in your product's struct and pass the sound through one sample at a time.
//!
//! They are all used the same way: `part.prepare(s)` in `prepare()`, `part.reset()` in `reset()`, the settings in `control()`, `next()` in `process()`.
//! The parts work out their latency, their tail and how long they remember from their current settings ([`Part`]).
//!
//! ```ignore
//! #[derive(Default)]
//! struct Warm {
//!     bend: Bend,
//!     cut: Filter,
//! }
//!
//! impl Effect for Warm {
//!     type Params = Params;
//!     fn prepare(&mut self, _: &Params, s: &Setup) {
//!         self.bend.prepare(s);
//!         self.cut.prepare(s);
//!     }
//!     fn reset(&mut self) {
//!         self.bend.reset();
//!         self.cut.reset();
//!     }
//!     fn control(&mut self, p: &Params, _: &Context) {
//!         self.cut.low_pass(p.tone.now(), 0.7);
//!     }
//!     fn process(&mut self, p: &Params, b: &mut Block) {
//!         for c in 0..b.channels() {
//!             let (x, y) = b.io(c);
//!             for i in 0..x.len() {
//!                 let bent = self.bend.next(c, x[i] * p.drive.gain(i), f32::tanh);
//!                 y[i] = self.cut.next(c, bent);
//!             }
//!         }
//!     }
//!     fn tail(&self, _: &Params) -> f64 {
//!         tail(&[&self.bend, &self.cut])
//!     }
//!     fn memory(&self, _: &Params) -> f64 {
//!         memory(&[&self.bend, &self.cut])
//!     }
//! }
//! ```

pub(crate) mod convolution;
mod filter;
mod four;
mod level;
mod measure;
mod motion;
mod over;
mod room;
mod shape;
mod spin;
mod stereo;
mod time;
mod voice;

use crate::effect::GRID;

pub use convolution::{Convolution, Impulse};
pub use filter::{Dc, Filter, Ladder, Pole, Quadrature, Shift, Slope, Split};
pub use level::{Compressor, Follower, Gate, Limiter, Rms, Smooth, Transient};
pub use measure::{Fft, Loudness, Together, TruePeak};
pub use motion::{Lfo, Noise, Random, Wave};
pub use over::Oversample;
pub use room::Reverb;
pub use shape::{Bend, Crush, curve};
pub use stereo::{Widen, from_mid_side, pan, to_mid_side, width};
pub use time::{Chorus, Delay, Echo, Phaser, Pitch};
pub use voice::{Envelope, Osc, Voice, Voices};

/// What every part has
pub trait Part {
    /// Clears the audio state. The sound after this is bit-identical to that of a new one
    fn reset(&mut self);
    /// The latency in samples
    fn latency(&self) -> usize {
        0
    }
    /// Seconds until the sound has fallen by 80 dB after the input stops, with the current settings
    fn tail(&self) -> f64;
    /// Seconds back to the oldest sound that still affects the sound now (until it has fallen by 120 dB)
    fn memory(&self) -> f64;
}

/// The total latency of parts the sound goes through in a row
pub fn latency(parts: &[&dyn Part]) -> usize {
    parts.iter().map(|part| part.latency()).sum()
}
/// The total tail of parts the sound goes through in a row (seconds). Return it from [`Effect::tail`](crate::Effect::tail)
pub fn tail(parts: &[&dyn Part]) -> f64 {
    parts.iter().map(|part| part.tail()).sum()
}
/// The total time that parts the sound goes through in a row remember (seconds). Return it from [`Effect::memory`](crate::Effect::memory)
pub fn memory(parts: &[&dyn Part]) -> f64 {
    parts.iter().map(|part| part.memory()).sum()
}

const FIRST_RATE: f64 = 48000.0; // before prepare()
const TAIL: f64 = 9.210_340_371_976_184; // 80 dB: the natural logarithm of 10000
const MEMORY: f64 = 13.815_510_557_964_274; // 120 dB

/// Brings it into the range. NaN becomes the lowest value
#[inline]
fn within(x: f32, low: f32, high: f32) -> f64 {
    f64::from(if x >= low { x.min(high) } else { low })
}
/// Seconds until something that is multiplied by r every sample (at most r to the power of n times a linear expression in n) has fallen by `fall`
fn decay(r: f64, fall: f64, rate: f64) -> f64 {
    if r >= 1.0 {
        return f64::INFINITY;
    }
    if r <= 0.0 { 2.0 / rate } else { ((fall + (1.0 + 2.0 * fall).ln()) / -r.ln() + 2.0) / rate }
}
/// How far it moves in 1 sample when it approaches with a time constant (milliseconds)
fn pull(milliseconds: f64, rate: f64) -> f64 {
    if milliseconds <= 0.0 { 1.0 } else { 1.0 - (-1000.0 / (milliseconds * rate)).exp() }
}

/// For how long a movement that does not turn until it arrives has been going on (a read head moving over, movements being joined).
/// While it goes on, everything since its beginning decides the sound now, so `memory()` grows by that much
#[derive(Clone, Copy, Debug, Default)]
struct Moving {
    grids: u32,
}
impl Moving {
    /// Once at the start of a cell
    fn note(&mut self, moving: bool) {
        self.grids = if moving { self.grids.saturating_add(1) } else { 0 };
    }
    fn seconds(self, rate: f64) -> f64 {
        f64::from(self.grids) * GRID as f64 / rate.max(1.0)
    }
}
