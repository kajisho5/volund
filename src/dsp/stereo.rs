//! Parts for the width between left and right

use super::time::Delay;
use super::{Part, Pole, within};
use crate::effect::{MAX_CHANNELS, Setup};

/// Splits left and right into the middle (half the sum) and the sides (half the difference)
#[inline]
pub fn to_mid_side([l, r]: [f32; 2]) -> [f32; 2] {
    [0.5 * (l + r), 0.5 * (l - r)]
}
/// Turns middle and sides back into left and right
#[inline]
pub fn from_mid_side([m, s]: [f32; 2]) -> [f32; 2] {
    [m + s, m - s]
}
/// Changes the width. 0 makes left and right the same, 1 leaves them as they are, 2 doubles the sides
#[inline]
pub fn width(x: [f32; 2], amount: f32) -> [f32; 2] {
    let [m, s] = to_mid_side(x);
    from_mid_side([m, s * amount])
}
/// From where to place a sound, the gains for left and right. −1 is left, 1 is right. Wherever it is, the strength of both together is the same (−3 dB each in the middle)
#[inline]
pub fn pan(position: f32) -> [f32; 2] {
    let turn = (within(position, -1.0, 1.0) as f32 + 1.0) * std::f32::consts::FRAC_PI_4;
    [turn.cos(), turn.sin()]
}

/// Widens sound with little difference between left and right. Their sum does not change at all (on a single speaker, as on a smartphone, the sound does not get thin)
#[derive(Default)]
pub struct Widen {
    line: Delay,
    first: Pole,
    second: Pole,
    low: Pole,
    amount: f32,
    delay: f64,
}
impl Widen {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.line.prepare(&Setup { channels: 1, ..s.clone() }, 0.012);
        [&mut self.first, &mut self.second, &mut self.low].into_iter().for_each(|part| part.prepare(s));
        self.first.all_pass(350.0);
        self.second.all_pass(2200.0);
        self.low.high_pass(160.0); // low sound stays in the middle
        self.delay = (0.0113 * s.rate).round();
    }
    /// How much to widen. 0 to 1
    pub fn set(&mut self, amount: f32) {
        self.amount = within(amount, 0.0, 1.0) as f32;
    }
    /// Advances by 1 sample
    #[inline]
    pub fn next(&mut self, x: [f32; MAX_CHANNELS]) -> [f32; MAX_CHANNELS] {
        let mid = 0.5 * (x[0] + x[1]);
        let v = self.low.next(0, mid);
        let v = self.second.next(0, self.first.next(0, v));
        let side = self.line.next(0, v, self.delay) * self.amount;
        [x[0] + side, x[1] - side]
    }
}
impl Part for Widen {
    fn reset(&mut self) {
        self.line.reset();
        [&mut self.first, &mut self.second, &mut self.low].into_iter().for_each(Part::reset);
    }
    fn tail(&self) -> f64 {
        super::tail(&[&self.line, &self.first, &self.second, &self.low])
    }
    fn memory(&self) -> f64 {
        super::memory(&[&self.line, &self.first, &self.second, &self.low])
    }
}
