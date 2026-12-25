//! 音の高さで分ける部品

use super::{FIRST_RATE, MEMORY, Part, TAIL, decay, within};
use super::motion::Turn;
use super::over::ellipse;
use crate::effect::{Context, MAX_CHANNELS, Setup};
use std::f64::consts::PI;

/// 2 次のフィルター。設定を動かしても、音が跳ねない形（TPT）で計算する
#[derive(Clone, Debug)]
pub struct Filter {
    rate: f64,
    g: f64, // tan(π f / rate)
    k: f64, // 1 / Q
    a: [f64; 3],
    m: [f64; 3],
    z: [[f64; 2]; MAX_CHANNELS],
    now: (Shape, [f32; 3]), // 今の係数を、何から計算したか。同じなら、計算し直さない
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Through,
    Low,
    High,
    Band,
    Notch,
    Turn,
    Bell,
    LowShelf,
    HighShelf,
    Tilt,
}

impl Default for Filter {
    /// 何もしない
    fn default() -> Self {
        Filter { rate: FIRST_RATE, g: 0.0, k: 1.0, a: [1.0, 0.0, 0.0], m: [1.0, 0.0, 0.0], z: [[0.0; 2]; MAX_CHANNELS], now: (Shape::Through, [0.0; 3]) }
    }
}

/// 動かせる高さの上限。サンプルレートの半分の、少し手前
fn warp(hz: f32, rate: f64) -> f64 {
    (PI * within(hz, 1.0, f32::MAX).min(rate * 0.49) / rate).tan()
}
fn sharpness(q: f32) -> f64 {
    within(q, 0.025, 1000.0)
}

impl Filter {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        self.now.0 = Shape::Through;
    }

    /// 設定が変わったか
    #[inline]
    fn turns(&mut self, shape: Shape, hz: f32, q: f32, db: f32) -> bool {
        let next = (shape, [hz, q, db]);
        std::mem::replace(&mut self.now, next) != next
    }
    fn set(&mut self, g: f64, k: f64, m: [f64; 3]) {
        let a = 1.0 / (1.0 + g * (g + k));
        (self.g, self.k, self.a, self.m) = (g, k, [a, g * a, g * g * a], m);
    }
    /// `hz` より低い音を通す。`q` は 0.7 で平ら、上げると `hz` のところが盛り上がる
    pub fn low_pass(&mut self, hz: f32, q: f32) {
        if self.turns(Shape::Low, hz, q, 0.0) {
            self.set(warp(hz, self.rate), 1.0 / sharpness(q), [0.0, 0.0, 1.0]);
        }
    }
    /// `hz` より高い音を通す
    pub fn high_pass(&mut self, hz: f32, q: f32) {
        if self.turns(Shape::High, hz, q, 0.0) {
            let k = 1.0 / sharpness(q);
            self.set(warp(hz, self.rate), k, [1.0, -k, -1.0]);
        }
    }
    /// `hz` のまわりだけを通す。`hz` の音の大きさは変わらない
    pub fn band_pass(&mut self, hz: f32, q: f32) {
        if self.turns(Shape::Band, hz, q, 0.0) {
            let k = 1.0 / sharpness(q);
            self.set(warp(hz, self.rate), k, [0.0, k, 0.0]);
        }
    }
    /// `hz` の音だけを消す
    pub fn notch(&mut self, hz: f32, q: f32) {
        if self.turns(Shape::Notch, hz, q, 0.0) {
            let k = 1.0 / sharpness(q);
            self.set(warp(hz, self.rate), k, [1.0, -k, 0.0]);
        }
    }
    /// 大きさは変えず、`hz` を境に、波のずれ方だけを変える
    pub fn all_pass(&mut self, hz: f32, q: f32) {
        if self.turns(Shape::Turn, hz, q, 0.0) {
            let k = 1.0 / sharpness(q);
            self.set(warp(hz, self.rate), k, [1.0, -2.0 * k, 0.0]);
        }
    }
    /// `hz` のまわりを `db` だけ上げ下げする
    pub fn bell(&mut self, hz: f32, q: f32, db: f32) {
        if self.turns(Shape::Bell, hz, q, db) {
            let a = lift(db);
            let k = 1.0 / (sharpness(q) * a);
            self.set(warp(hz, self.rate), k, [1.0, k * (a * a - 1.0), 0.0]);
        }
    }
    /// `hz` より低い音を `db` だけ上げ下げする
    pub fn low_shelf(&mut self, hz: f32, q: f32, db: f32) {
        if self.turns(Shape::LowShelf, hz, q, db) {
            let (a, k) = (lift(db), 1.0 / sharpness(q));
            self.set(warp(hz, self.rate) / a.sqrt(), k, [1.0, k * (a - 1.0), a * a - 1.0]);
        }
    }
    /// `hz` より高い音を `db` だけ上げ下げする
    pub fn high_shelf(&mut self, hz: f32, q: f32, db: f32) {
        if self.turns(Shape::HighShelf, hz, q, db) {
            let (a, k) = (lift(db), 1.0 / sharpness(q));
            self.set(warp(hz, self.rate) * a.sqrt(), k, [a * a, k * (1.0 - a) * a, 1.0 - a * a]);
        }
    }
    /// `hz` を支点に、高い音を `db` 上げて、低い音を同じだけ下げる
    pub fn tilt(&mut self, hz: f32, db: f32) {
        if self.turns(Shape::Tilt, hz, 0.0, db) {
            self.high_shelf(hz, 0.5, 2.0 * db);
            let down = 1.0 / (lift(db) * lift(db));
            self.m = self.m.map(|m| m * down);
            self.now = (Shape::Tilt, [hz, 0.0, db]);
        }
    }

    /// 1 サンプル進める。`c` はチャンネルの番号
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let ([m0, m1, m2], x) = (self.m, f64::from(x));
        let (v1, v2) = self.step(c, x);
        (m0 * x + m1 * v1 + m2 * v2) as f32
    }
    /// 帯を通したもの（k 分の 1 の大きさ）と、低い音を通したもの
    #[inline]
    fn step(&mut self, c: usize, x: f64) -> (f64, f64) {
        let [a1, a2, a3] = self.a;
        let [z1, z2] = &mut self.z[c];
        let v3 = x - *z2;
        let v1 = a1 * *z1 + a2 * v3;
        let v2 = *z2 + a2 * *z1 + a3 * v3;
        *z1 = 2.0 * v1 - *z1;
        *z2 = 2.0 * v2 - *z2;
        (v1, v2)
    }

    /// `hz` の音が何倍になるか。画面に曲線を描くときに使う
    pub fn response(&self, hz: f32) -> f32 {
        let w = (PI * within(hz, 0.0, f32::MAX).min(self.rate * 0.5) / self.rate).tan() / self.g.max(1e-12);
        if !w.is_finite() || w > 1e12 {
            return self.m[0].abs() as f32;
        }
        // (m1 s + m2) / (s² + k s + 1) + m0、s = jw
        let ([m0, m1, m2], below) = (self.m, (1.0 - w * w, self.k * w));
        let up = (m0 * below.0 + m2, m0 * below.1 + m1 * w);
        (up.0.hypot(up.1) / below.0.hypot(below.1)) as f32
    }

    /// 1 サンプルで何倍に減るか
    fn pole(&self) -> f64 {
        let (g, half) = (self.g, self.k * 0.5);
        if g == 0.0 {
            0.0
        } else if half < 1.0 {
            ((1.0 - 2.0 * g * half + g * g) / (1.0 + 2.0 * g * half + g * g)).sqrt()
        } else {
            let p = half + (half * half - 1.0).sqrt();
            [p, 1.0 / p].map(|p| ((1.0 - g * p) / (1.0 + g * p)).abs()).into_iter().fold(0.0, f64::max)
        }
    }
}
fn lift(db: f32) -> f64 {
    10.0_f64.powf(within(db, -120.0, 120.0) / 40.0)
}

impl Part for Filter {
    fn reset(&mut self) {
        self.z = [[0.0; 2]; MAX_CHANNELS];
    }
    fn tail(&self) -> f64 {
        decay(self.pole(), TAIL, self.rate)
    }
    fn memory(&self) -> f64 {
        decay(self.pole(), MEMORY, self.rate)
    }
}

/// いちばん軽い、1 次のフィルター（1 オクターブで 6 dB）
#[derive(Clone, Debug)]
pub struct Pole {
    rate: f64,
    g: f64,
    a: f64,
    m: [f64; 2],
    z: [f64; MAX_CHANNELS],
}

impl Default for Pole {
    /// 何もしない
    fn default() -> Self {
        Pole { rate: FIRST_RATE, g: 0.0, a: 0.0, m: [1.0, 0.0], z: [0.0; MAX_CHANNELS] }
    }
}

impl Pole {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    fn set(&mut self, hz: f32, m: [f64; 2]) {
        self.g = warp(hz, self.rate);
        (self.a, self.m) = (self.g / (1.0 + self.g), m);
    }
    /// `hz` より低い音を通す
    pub fn low_pass(&mut self, hz: f32) {
        self.set(hz, [0.0, 1.0]);
    }
    /// `hz` より高い音を通す
    pub fn high_pass(&mut self, hz: f32) {
        self.set(hz, [1.0, -1.0]);
    }
    /// 大きさは変えず、`hz` を境に、波のずれ方だけを変える
    pub fn all_pass(&mut self, hz: f32) {
        self.set(hz, [-1.0, 2.0]);
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let x = f64::from(x);
        let v = (x - self.z[c]) * self.a;
        let low = v + self.z[c];
        self.z[c] = low + v;
        (self.m[0] * x + self.m[1] * low) as f32
    }
    fn pole(&self) -> f64 {
        if self.g == 0.0 { 0.0 } else { ((1.0 - self.g) / (1.0 + self.g)).abs() }
    }
}
impl Part for Pole {
    fn reset(&mut self) {
        self.z = [0.0; MAX_CHANNELS];
    }
    fn tail(&self) -> f64 {
        decay(self.pole(), TAIL, self.rate)
    }
    fn memory(&self) -> f64 {
        decay(self.pole(), MEMORY, self.rate)
    }
}

/// 直流（波の、上下への片寄り）を取り除く。5 Hz より下を切る
#[derive(Clone, Debug)]
pub struct Dc(Pole);
impl Default for Dc {
    fn default() -> Self {
        let mut pole = Pole::default();
        pole.high_pass(5.0);
        Dc(pole)
    }
}
impl Dc {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.0.prepare(s);
        self.0.high_pass(5.0);
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        self.0.next(c, x)
    }
}
impl Part for Dc {
    fn reset(&mut self) {
        self.0.reset();
    }
    fn tail(&self) -> f64 {
        self.0.tail()
    }
    fn memory(&self) -> f64 {
        self.0.memory()
    }
}

/// 急な傾きのフィルター。1 オクターブで 6〜96 dB。通す側は平ら（バターワース）
#[derive(Clone, Debug, Default)]
pub struct Slope {
    one: Pole,
    two: [Filter; 8],
    count: usize,
    odd: bool,
}
impl Slope {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.one.prepare(s);
        self.two.iter_mut().for_each(|part| part.prepare(s));
    }
    fn set(&mut self, db_per_octave: u32, one: impl Fn(&mut Pole), two: impl Fn(&mut Filter, f32)) {
        let order = (db_per_octave / 6).clamp(1, 16) as usize;
        (self.count, self.odd) = (order / 2, order % 2 == 1);
        one(&mut self.one);
        for (i, part) in self.two[..self.count].iter_mut().enumerate() {
            let turn = if self.odd { i + 1 } else { i } as f64 + if self.odd { 0.0 } else { 0.5 };
            two(part, (0.5 / (PI * turn / order as f64).cos()) as f32);
        }
    }
    /// `hz` より低い音を通す。`hz` のところで −3 dB
    pub fn low_pass(&mut self, hz: f32, db_per_octave: u32) {
        self.set(db_per_octave, |part| part.low_pass(hz), |part, q| part.low_pass(hz, q));
    }
    /// `hz` より高い音を通す
    pub fn high_pass(&mut self, hz: f32, db_per_octave: u32) {
        self.set(db_per_octave, |part| part.high_pass(hz), |part, q| part.high_pass(hz, q));
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let x = if self.odd { self.one.next(c, x) } else { x };
        self.two[..self.count].iter_mut().fold(x, |x, part| part.next(c, x))
    }
    fn sum(&self, of: impl Fn(&dyn Part) -> f64) -> f64 {
        let slowest = self.two[..self.count].iter().map(|part| of(part)).fold(if self.odd { of(&self.one) } else { 0.0 }, f64::max);
        slowest * 1.5 // 段が重なると、いちばん長いものより少し延びる
    }
}
impl Part for Slope {
    fn reset(&mut self) {
        self.one.reset();
        self.two.iter_mut().for_each(Part::reset);
    }
    fn tail(&self) -> f64 {
        self.sum(|part| part.tail())
    }
    fn memory(&self) -> f64 {
        self.sum(|part| part.memory())
    }
}

/// 音を、高さで `N` 個の帯に分ける（2〜6）。全部を足すと、どの高さでも元の大きさに戻る（リンクウィッツ・ライリー、24 dB）
#[derive(Clone, Debug)]
pub struct Split<const N: usize> {
    low: [[Filter; 2]; N],   // 1 つめは、低い音と、同じ分け目の波のずれの、両方を作る
    align: [[Filter; N]; N], // 低いほうの帯にも、上の分け目のずれを付ける
}
impl<const N: usize> Default for Split<N> {
    fn default() -> Self {
        const { assert!(N >= 2 && N <= 6, "Split の帯は 2〜6") };
        let two = |_| [Filter::default(), Filter::default()];
        let mut split = Split { low: std::array::from_fn(two), align: std::array::from_fn(|_| std::array::from_fn(|_| Filter::default())) };
        split.set(&std::array::from_fn::<f32, N, _>(|i| 200.0 * 4.0_f32.powi(i as i32)));
        split
    }
}
impl<const N: usize> Split<N> {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.low.iter_mut().flatten().chain(self.align.iter_mut().flatten()).for_each(|part| part.prepare(s));
    }
    /// 分け目の高さ（Hz）を、低い順に N − 1 個。足りなければ、前のまま。並びが逆なら、前の分け目と同じ高さにする
    pub fn set(&mut self, hz: &[f32]) {
        const FLAT: f32 = std::f32::consts::FRAC_1_SQRT_2;
        let mut before = 0.0_f32;
        for (i, &hz) in hz.iter().take(N - 1).enumerate() {
            before = before.max(hz);
            self.low[i].iter_mut().for_each(|part| part.low_pass(before, FLAT));
            self.align[..i].iter_mut().for_each(|row| row[i].all_pass(before, FLAT));
        }
    }
    /// 1 サンプル進める。低い帯から順に返る
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> [f32; N] {
        let mut out = [0.0; N];
        let mut rest = f64::from(x);
        for i in 0..N - 1 {
            let [one, two] = &mut self.low[i];
            let (band, low) = one.step(c, rest);
            let low = two.step(c, low).1;
            rest -= 2.0 * one.k * band + low; // 全域通過から、低い音を引いたもの
            let aligned = self.align[i][i + 1..N - 1].iter_mut().fold(low, |x, part| x - 2.0 * part.k * part.step(c, x).0);
            out[i] = aligned as f32;
        }
        out[N - 1] = rest as f32;
        out
    }
    fn sum(&self, of: impl Fn(&dyn Part) -> f64) -> f64 {
        self.low[..N - 1].iter().map(|[part, _]| 1.5 * of(part)).sum()
    }
}
impl<const N: usize> Part for Split<N> {
    fn reset(&mut self) {
        self.low.iter_mut().flatten().chain(self.align.iter_mut().flatten()).for_each(Part::reset);
    }
    fn tail(&self) -> f64 {
        self.sum(|part| part.tail())
    }
    fn memory(&self) -> f64 {
        self.sum(|part| part.memory())
    }
}

/// 1 オクターブで 24 dB 下がる、つまみを回して歌わせるフィルター。戻る音を丸めるので、上げきっても割れない
#[derive(Clone, Debug)]
pub struct Ladder {
    rate: f64,
    g: f64,
    k: f64,
    a: f64,     // g / (1 + g)
    solve: f64, // 1 / (1 + k a⁴)
    z: [[f64; 4]; MAX_CHANNELS],
}
impl Default for Ladder {
    fn default() -> Self {
        let mut ladder = Ladder { rate: FIRST_RATE, g: 0.0, k: 0.0, a: 0.0, solve: 1.0, z: [[0.0; 4]; MAX_CHANNELS] };
        ladder.set(20000.0, 0.0);
        ladder
    }
}
impl Ladder {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// `hz` より低い音を通す。`resonance` は 0〜1。0.91 から上では、`hz` の高さの音が鳴り続ける（`tail()` は無限になる）
    pub fn set(&mut self, hz: f32, resonance: f32) {
        self.g = warp(hz, self.rate);
        self.k = 4.4 * within(resonance, 0.0, 1.0);
        self.a = self.g / (1.0 + self.g);
        self.solve = 1.0 / (1.0 + self.k * self.a * self.a * self.a * self.a);
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let z = &mut self.z[c];
        let a = self.a;
        let b = 1.0 - a;
        // 戻る音を、1 サンプル遅らせずに求める：y = a⁴ u + s、u = x − k y
        let s = b * (z[3] + a * (z[2] + a * (z[1] + a * z[0])));
        let y = (a * a * a * a * f64::from(x) + s) * self.solve;
        let mut v = soft(f64::from(x) - self.k * y);
        for z in z {
            let step = (v - *z) * a;
            v = step + *z;
            *z = v + step;
        }
        (v * (1.0 + self.k * 0.5)) as f32
    }
    fn pole(&self) -> f64 {
        // 戻す前の 4 つの重なった極 −1 が、k の 4 乗根だけ、斜めに開く
        let open = self.k.sqrt().sqrt() * std::f64::consts::FRAC_1_SQRT_2;
        let (re, im, g) = (open - 1.0, open, self.g);
        ((1.0 + g * re).hypot(g * im)) / ((1.0 - g * re).hypot(g * im))
    }
}
/// なめらかに −1〜1 に収める
#[inline]
fn soft(x: f64) -> f64 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}
impl Part for Ladder {
    fn reset(&mut self) {
        self.z = [[0.0; 4]; MAX_CHANNELS];
    }
    fn tail(&self) -> f64 {
        if self.k >= 3.999 { f64::INFINITY } else { 2.0 * decay(self.pole(), TAIL, self.rate) }
    }
    fn memory(&self) -> f64 {
        if self.k >= 3.999 { f64::INFINITY } else { 2.0 * decay(self.pole(), MEMORY, self.rate) }
    }
}

/// どの高さの音も、ちょうど 90 度ずれた 2 本の波にする。20 Hz より上で、ずれの誤りは 0.3 度まで
#[derive(Clone, Debug, Default)]
pub struct Quadrature {
    a: [f64; QUARTERS],
    z: [[[f64; 4]; QUARTERS]; MAX_CHANNELS], // 段ごとに、x の 1 つ前と 2 つ前、y の 1 つ前と 2 つ前
    late: [f64; MAX_CHANNELS],
    rate: f64,
}
const QUARTERS: usize = 12;
impl Quadrature {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        // 半分の高さで切る形を、4 分の 1 周まわしたもの。切り替わる所が、0 Hz といちばん上に来る
        self.a = ellipse(QUARTERS, 40.0 / s.rate);
    }
    /// 1 サンプル進める。返すのは（波、それより 90 度進んだ波）。どちらも、入力とは少しずれている
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> (f32, f32) {
        let mut v = [f64::from(x); 2];
        for (i, (a, z)) in self.a.iter().zip(&mut self.z[c]).enumerate() {
            let v = &mut v[i % 2];
            let y = a * (*v + z[3]) - z[1];
            *z = [*v, z[0], y, z[2]];
            *v = y;
        }
        (std::mem::replace(&mut self.late[c], v[1]) as f32, v[0] as f32)
    }
}
impl Part for Quadrature {
    fn reset(&mut self) {
        (self.z, self.late) = ([[[0.0; 4]; QUARTERS]; MAX_CHANNELS], [0.0; MAX_CHANNELS]);
    }
    fn tail(&self) -> f64 {
        2.6 * decay(self.a[QUARTERS - 1], TAIL, self.rate.max(8000.0))
    }
    fn memory(&self) -> f64 {
        2.6 * decay(self.a[QUARTERS - 1], MEMORY, self.rate.max(8000.0))
    }
}

/// 全部の高さを、同じ Hz だけずらす。倍音の並びが崩れて、金属のような音になる。小さくずらすと、ゆっくり回る
#[derive(Clone, Debug, Default)]
pub struct Shift {
    pair: Quadrature,
    turn: Turn,
    now: [[[f64; 2]; 2]; MAX_CHANNELS], // 今の向きと、移る先の向き。(cos, sin) で持って、1 サンプルごとに少し回す
    step: [f64; 2],
}
impl Shift {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.pair.prepare(s);
    }
    /// 上げる Hz。マイナスなら下げる。`control()` で毎回呼ぶ
    pub fn set(&mut self, cx: &Context, hz: f32) {
        self.turn.run(cx, within(hz, -20000.0, 20000.0), self.pair.rate);
        let point = |turn: f64| {
            let (sin, cos) = ((turn - turn.floor()) * 2.0 * PI).sin_cos();
            [cos, sin]
        };
        let [start, _] = self.turn.ends();
        let (now, goal) = start.places();
        self.now = [[point(now), point(goal)]; MAX_CHANNELS];
        self.step = point(self.turn.step());
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let (re, im) = self.pair.next(c, x);
        let [now, goal] = self.now[c].map(|[cos, sin]| f64::from(re) * cos + f64::from(im) * sin);
        for v in &mut self.now[c] {
            *v = [v[0] * self.step[0] - v[1] * self.step[1], v[0] * self.step[1] + v[1] * self.step[0]];
        }
        self.turn.next(c).between(now, goal) as f32
    }
}
impl Part for Shift {
    fn reset(&mut self) {
        self.pair.reset();
        (self.turn, self.now) = (Turn::default(), Default::default());
    }
    fn tail(&self) -> f64 {
        self.pair.tail()
    }
    fn memory(&self) -> f64 {
        self.pair.memory() + self.turn.memory(self.pair.rate)
    }
}
