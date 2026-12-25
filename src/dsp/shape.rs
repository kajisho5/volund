//! Parts that bend the shape of the wave

use super::motion::Turn;
use super::{FIRST_RATE, Part, within};
use crate::effect::{Context, MAX_CHANNELS, Setup};

/// Bends the wave. There is far less aliasing (from harmonics that get too high when bending) than when it is computed directly. The latency is 1 sample.
///
/// It joins the samples with a line, bends all along that line, and averages the result with a triangular weight over 1 sample before and after. Any formula will do.
/// The high sound lost in the average is put back with exactly the opposite shape. So quiet sound that is not bent keeps its level up to 20 kHz.
/// While the recording switch is on, it changes to another average with latency 0 (it reduces aliasing about half as much, and above 10 kHz the level drops a little)
///
/// ```ignore
/// y[i] = self.bend.next(c, x[i] * drive, f32::tanh);
/// ```
#[derive(Clone, Debug, Default)]
pub struct Bend {
    last: [f64; MAX_CHANNELS],
    rise: [f64; MAX_CHANNELS], // the stretch before this one, added up with a rising weight
    out: [[f64; 2]; MAX_CHANNELS],
    quick: bool,
}

/// 4 points on the line and their weights (Gauss-Legendre). For formulas up to degree 7, the average is exact
const POINTS: [(f64, f64); 4] = [
    (0.069_431_844_202_973_71, 0.173_927_422_568_726_9),
    (0.330_009_478_207_571_9, 0.326_072_577_431_273_1),
    (0.669_990_521_792_428_1, 0.326_072_577_431_273_1),
    (0.930_568_155_797_026_3, 0.173_927_422_568_726_9),
];
/// The shape of the average is (z + 4 + 1/z) / 6. With this number p it splits into (1 + p z)(1 + p / z) (p = 2 − √3)
const BACK: f64 = 0.267_949_192_431_122_7;
/// With latency 0, it averages over a single stretch. The high sound that is lost is put back by this share (1 is the exact opposite; the larger, the more aliasing comes back too)
const QUICK: f64 = 0.6;

impl Bend {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.quick = s.live;
    }
    /// Advances by 1 sample. `curve` is how to bend: `f32::tanh`, one of those in [`curve`], `|x| x.clamp(-1.0, 1.0)` and so on
    #[inline]
    pub fn next(&mut self, c: usize, x: f32, curve: impl Fn(f32) -> f32) -> f32 {
        let (from, to) = (self.last[c], f64::from(x));
        self.last[c] = to;
        let (mut all, mut rise) = (0.0, 0.0);
        for (at, weight) in POINTS {
            let v = weight * f64::from(curve((from + (to - from) * at) as f32));
            (all, rise) = (all + v, rise + v * at);
        }
        if self.quick {
            self.out[c][0] = (1.0 + QUICK) * all - QUICK * self.out[c][0];
            return self.out[c][0] as f32;
        }
        let mean = self.rise[c] + (all - rise);
        self.rise[c] = rise;
        let [one, two] = self.out[c];
        let y = (1.0 + BACK) * (1.0 + BACK) * mean - BACK * (2.0 * one + BACK * two);
        self.out[c] = [y, one];
        y as f32
    }
}
impl Part for Bend {
    fn reset(&mut self) {
        *self = Bend { quick: self.quick, ..Bend::default() };
    }
    fn latency(&self) -> usize {
        usize::from(!self.quick)
    }
    fn tail(&self) -> f64 {
        if self.quick { 20.0 / 8000.0 } else { 12.0 / 8000.0 } // 0.6 to the power of 18, and p to the power of 7, are −80 dB
    }
    fn memory(&self) -> f64 {
        if self.quick { 32.0 / 8000.0 } else { 16.0 / 8000.0 }
    }
}

/// Ways to bend. All of them leave quiet sound almost unchanged and bend it more the louder it is
pub mod curve {
    /// Like a vacuum tube, bends differently above and below. Adds even harmonics
    #[inline]
    pub fn tube(x: f32) -> f32 {
        if x > 0.0 { x.tanh() } else { let x = 0.7 * x; x / (1.0 + x * x).sqrt() / 0.7 }
    }
    /// Clipping with slightly rounded corners
    #[inline]
    pub fn clip(x: f32) -> f32 {
        let a = x.abs();
        if a < 0.75 { x } else if a > 1.25 { x.signum() } else { (a - (a - 0.75) * (a - 0.75)).copysign(x) }
    }
    /// Folds back instead of clipping. The more you turn it up, the more metallic harmonics it adds
    #[inline]
    pub fn fold(x: f32) -> f32 {
        x.sin()
    }
    /// Saturates gently, like tape
    #[inline]
    pub fn tape(x: f32) -> f32 {
        x.atan()
    }
    /// Turns the lower half up. A sound one octave up comes out
    #[inline]
    pub fn mirror(x: f32) -> f32 {
        x.abs()
    }
}

/// Lowers the resolution of the sound: the number of steps (bits) and the number of points per second (Hz)
#[derive(Clone, Debug)]
pub struct Crush {
    rate: f64,
    levels: f64,
    step: f64,
    turn: Turn, // when to take a point. One per turn, decided by the song position
    cell: [f64; MAX_CHANNELS],
    last: [f64; MAX_CHANNELS],
    held: [f32; MAX_CHANNELS],
}
impl Default for Crush {
    fn default() -> Self {
        Crush { rate: FIRST_RATE, levels: f64::INFINITY, step: 1.0, turn: Turn::default(), cell: [f64::NAN; MAX_CHANNELS], last: [0.0; MAX_CHANNELS], held: [0.0; MAX_CHANNELS] }
    }
}
impl Crush {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// Call it in `control()` every time. `bits` is 1 to 24 (fractions are fine). `hz` starts at 100. Above the sample rate, no points are dropped
    pub fn set(&mut self, cx: &Context, bits: f32, hz: f32) {
        self.levels = 2.0_f64.powf(within(bits, 1.0, 24.0) - 1.0);
        self.step = (within(hz, 100.0, f32::MAX) / self.rate).min(1.0);
        self.turn.run(cx, self.step * self.rate, self.rate);
    }
    /// Advances by 1 sample
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let (x, turn) = (f64::from(x), self.turn.next(c).now());
        let cell = (turn + 1e-9).floor(); // so that rounding does not make a point that falls exactly here one late
        if cell != self.cell[c] {
            self.cell[c] = cell;
            // The time to take a point can also fall between samples. Take the value of the wave joined by lines at that time
            let late = ((turn - cell) / self.step).clamp(0.0, 1.0);
            let v = x + (self.last[c] - x) * late;
            self.held[c] = if self.levels.is_finite() { (v * self.levels).round() / self.levels } else { v } as f32;
        }
        self.last[c] = x;
        self.held[c]
    }
}
impl Part for Crush {
    fn reset(&mut self) {
        (self.turn, self.cell, self.last, self.held) = (Turn::default(), [f64::NAN; MAX_CHANNELS], [0.0; MAX_CHANNELS], [0.0; MAX_CHANNELS]);
    }
    fn tail(&self) -> f64 {
        2.0 / (self.step * self.rate)
    }
    fn memory(&self) -> f64 {
        2.0 / (self.step * self.rate) + self.turn.memory(self.rate)
    }
}
