//! 波の形を曲げる部品

use super::motion::Turn;
use super::{FIRST_RATE, Part, within};
use crate::effect::{Context, MAX_CHANNELS, Setup};

/// 波を曲げる。曲げてできる高すぎる倍音の折り返し（にごり）が、そのまま計算するより、ずっと少ない。遅延は 1 サンプル。
///
/// サンプルの間を線で結び、その線の上をずっと曲げた結果を、前後 1 サンプルの三角の重みで平均する。曲げ方は、どんな式でもよい。
/// 平均で減る高い音は、ちょうど逆の形で戻す。だから、曲がらない小さい音は、20 kHz まで大きさが変わらない。
/// 録音スイッチが入っているときは、遅延が 0 の別の平均に替わる（にごりの減り方は半分くらいで、10 kHz から上が少し下がる）
///
/// ```ignore
/// y[i] = self.bend.next(c, x[i] * drive, f32::tanh);
/// ```
#[derive(Clone, Debug, Default)]
pub struct Bend {
    last: [f64; MAX_CHANNELS],
    rise: [f64; MAX_CHANNELS], // 1 つ前の区間を、上がっていく重みで足したもの
    out: [[f64; 2]; MAX_CHANNELS],
    quick: bool,
}

/// 線の上の 4 つの点と重み（ガウス・ルジャンドル）。7 次の式までなら、平均がちょうど合う
const POINTS: [(f64, f64); 4] = [
    (0.069_431_844_202_973_71, 0.173_927_422_568_726_9),
    (0.330_009_478_207_571_9, 0.326_072_577_431_273_1),
    (0.669_990_521_792_428_1, 0.326_072_577_431_273_1),
    (0.930_568_155_797_026_3, 0.173_927_422_568_726_9),
];
/// 平均の形は (z + 4 + 1/z) / 6。これは、この数 p で (1 + p z)(1 + p / z) に分かれる（p = 2 − √3）
const BACK: f64 = 0.267_949_192_431_122_7;
/// 遅延 0 のときは、1 つの区間だけで平均する。減った高い音は、この割合だけ戻す（1 なら、ちょうど逆。大きいほど、にごりも戻る）
const QUICK: f64 = 0.6;

impl Bend {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.quick = s.live;
    }
    /// 1 サンプル進める。`curve` は曲げ方。`f32::tanh`、[`curve`] の中のもの、`|x| x.clamp(-1.0, 1.0)` など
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
        if self.quick { 20.0 / 8000.0 } else { 12.0 / 8000.0 } // 0.6 の 18 乗と、p の 7 乗が −80 dB
    }
    fn memory(&self) -> f64 {
        if self.quick { 32.0 / 8000.0 } else { 16.0 / 8000.0 }
    }
}

/// 曲げ方。どれも、小さい音はほとんど変えず、大きい音ほど曲げる
pub mod curve {
    /// 真空管のように、上と下で曲がり方が違う。偶数の倍音が増える
    #[inline]
    pub fn tube(x: f32) -> f32 {
        if x > 0.0 { x.tanh() } else { let x = 0.7 * x; x / (1.0 + x * x).sqrt() / 0.7 }
    }
    /// 角を少し丸めた頭打ち
    #[inline]
    pub fn clip(x: f32) -> f32 {
        let a = x.abs();
        if a < 0.75 { x } else if a > 1.25 { x.signum() } else { (a - (a - 0.75) * (a - 0.75)).copysign(x) }
    }
    /// 頭打ちの代わりに、折り返す。上げるほど、金属のような倍音が増える
    #[inline]
    pub fn fold(x: f32) -> f32 {
        x.sin()
    }
    /// テープのように、なだらかに詰まる
    #[inline]
    pub fn tape(x: f32) -> f32 {
        x.atan()
    }
    /// 下半分を上に返す。1 オクターブ上の音が出る
    #[inline]
    pub fn mirror(x: f32) -> f32 {
        x.abs()
    }
}

/// 音の細かさを落とす。段の数（ビット）と、1 秒の点の数（Hz）
#[derive(Clone, Debug)]
pub struct Crush {
    rate: f64,
    levels: f64,
    step: f64,
    turn: Turn, // 点を取る時刻。1 周で 1 つ。曲の位置で決まる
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
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// `control()` で毎回呼ぶ。`bits` は 1〜24（小数でもよい）。`hz` は 100 から。サンプルレートより高ければ、点は減らさない
    pub fn set(&mut self, cx: &Context, bits: f32, hz: f32) {
        self.levels = 2.0_f64.powf(within(bits, 1.0, 24.0) - 1.0);
        self.step = (within(hz, 100.0, f32::MAX) / self.rate).min(1.0);
        self.turn.run(cx, self.step * self.rate, self.rate);
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let (x, turn) = (f64::from(x), self.turn.next(c).now());
        let cell = (turn + 1e-9).floor(); // ちょうどの所が、計算の丸めで 1 つ遅れないように
        if cell != self.cell[c] {
            self.cell[c] = cell;
            // 取る時刻は、サンプルの間にも来る。線で結んだ波の、その時刻の値を取る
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
