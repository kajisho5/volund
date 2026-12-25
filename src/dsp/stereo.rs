//! 左右の広がりを扱う部品

use super::time::Delay;
use super::{Part, Pole, within};
use crate::effect::{MAX_CHANNELS, Setup};

/// 左右の音を、まん中（和の半分）と横（差の半分）に分ける
#[inline]
pub fn to_mid_side([l, r]: [f32; 2]) -> [f32; 2] {
    [0.5 * (l + r), 0.5 * (l - r)]
}
/// まん中と横を、左右の音に戻す
#[inline]
pub fn from_mid_side([m, s]: [f32; 2]) -> [f32; 2] {
    [m + s, m - s]
}
/// 広がりを変える。0 で左右が同じ、1 でそのまま、2 で横の音が 2 倍
#[inline]
pub fn width(x: [f32; 2], amount: f32) -> [f32; 2] {
    let [m, s] = to_mid_side(x);
    from_mid_side([m, s * amount])
}
/// 音を置く場所から、左右の倍率を出す。−1 が左、1 が右。どこに置いても、左右を合わせた強さは同じ（まん中では −3 dB ずつ）
#[inline]
pub fn pan(position: f32) -> [f32; 2] {
    let turn = (within(position, -1.0, 1.0) as f32 + 1.0) * std::f32::consts::FRAC_PI_4;
    [turn.cos(), turn.sin()]
}

/// 左右の差が小さい音を広げる。左右を足した音は、少しも変わらない（スマートフォンのように 1 つのスピーカーで鳴らしても、音が痩せない）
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
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.line.prepare(&Setup { channels: 1, ..s.clone() }, 0.012);
        [&mut self.first, &mut self.second, &mut self.low].into_iter().for_each(|part| part.prepare(s));
        self.first.all_pass(350.0);
        self.second.all_pass(2200.0);
        self.low.high_pass(160.0); // 低い音は、まん中に残す
        self.delay = (0.0113 * s.rate).round();
    }
    /// 広げる量。0〜1
    pub fn set(&mut self, amount: f32) {
        self.amount = within(amount, 0.0, 1.0) as f32;
    }
    /// 1 サンプル進める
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
