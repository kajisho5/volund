//! 音を測る部品。画面に出す数字や、音で決まる動きに使う

use super::over::kaiser;
use super::{FIRST_RATE, Part, pull, within};
use crate::effect::{Context, GRID, MAX_CHANNELS, Setup};
use crate::memory::Buffer;
use std::f64::consts::PI;

/// 音を、高さごとの強さに分ける（高速フーリエ変換）。実部と虚部を別々に渡すので、左右の音を 1 回で変換できる
#[derive(Default)]
pub struct Fft {
    turns: Buffer<[f32; 2]>, // cos と −sin。長さごとに、小さい順に並べる
    order: Buffer<u32>,
    size: usize,
}
impl Fft {
    /// 音を始める前に呼ぶ。`size` は点の数。2 の累乗でなければ、その上の 2 の累乗にする（2〜65536）
    pub fn prepare(&mut self, s: &Setup, size: usize) {
        let size = size.clamp(2, 65536).next_power_of_two();
        self.size = size;
        self.turns = s.buffer(size);
        self.order = s.buffer(size);
        let mut half = 1;
        while half < size {
            for i in 0..half {
                let (sin, cos) = (PI * i as f64 / half as f64).sin_cos();
                self.turns[half + i] = [cos as f32, -sin as f32];
            }
            half *= 2;
        }
        let bits = size.trailing_zeros();
        for (i, order) in self.order.iter_mut().enumerate() {
            *order = (i as u32).reverse_bits() >> (32 - bits);
        }
    }
    /// 点の数
    pub fn size(&self) -> usize {
        self.size
    }
    /// 音から、高さごとの値へ。`re` と `im` の長さは `size()`
    pub fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        if re.len() != self.size || im.len() != self.size {
            return;
        }
        for (i, j) in self.order.iter().map(|j| *j as usize).enumerate() {
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < self.size {
            let turns = &self.turns[half..2 * half];
            for (re, im) in re.chunks_exact_mut(2 * half).zip(im.chunks_exact_mut(2 * half)) {
                let ((ar, br), (ai, bi)) = (re.split_at_mut(half), im.split_at_mut(half));
                for ((((ar, br), ai), bi), [c, s]) in ar.iter_mut().zip(br).zip(ai).zip(bi).zip(turns) {
                    let (r, i) = (*br * c - *bi * s, *br * s + *bi * c);
                    (*br, *bi) = (*ar - r, *ai - i);
                    (*ar, *ai) = (*ar + r, *ai + i);
                }
            }
            half *= 2;
        }
    }
    /// 高さごとの値から、音へ。`forward` のあとに呼ぶと、元に戻る
    pub fn back(&self, re: &mut [f32], im: &mut [f32]) {
        self.forward(im, re); // 実部と虚部を入れ替えると、逆向きになる
        let scale = 1.0 / self.size.max(1) as f32;
        re.iter_mut().chain(im).for_each(|x| *x *= scale);
    }
}

/// 音の大きさを、耳の感じ方に合わせて測る（ITU-R BS.1770、EBU R 128）。単位は LUFS。何もない音は −∞
pub struct Loudness {
    rate: f64,
    first: [f64; 5],
    second: [f64; 5],
    z: [[[f64; 2]; 2]; MAX_CHANNELS],
    long: usize, // 0.1 秒のサンプル数。格子のちょうど何倍か
    count: usize,
    heard: usize, // そのうち、本当に通した数
    sum: f64,
    parts: [f64; PARTS], // 0.1 秒ごとの強さ。新しいものが前
    ready: usize,
    rows: Buffer<Row>, // 0.1 LU ごとの、これまでの 0.4 秒の数と強さ
}
type Row = [f64; 2];
const PARTS: usize = 30;
const LOWEST: f64 = -70.0; // LUFS。これより小さい所は数えない
const ROWS: usize = 900;
impl Default for Loudness {
    fn default() -> Self {
        Loudness {
            rate: FIRST_RATE, first: [0.0; 5], second: [0.0; 5], z: Default::default(), long: 4800, count: 0, heard: 0, sum: 0.0,
            parts: [0.0; PARTS], ready: 0, rows: Buffer::default(),
        }
    }
}
fn lufs(power: f64) -> f64 {
    if power > 0.0 { 10.0 * power.log10() - 0.691 } else { f64::NEG_INFINITY }
}
impl Loudness {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        self.long = (0.1 * s.rate / GRID as f64).round().max(1.0) as usize * GRID;
        self.rows = s.buffer(ROWS);
        // 規格の係数（48 kHz）を、どのサンプルレートでも同じ形になるように作り直したもの
        let k = (PI * 1_681.974_450_955_533 / s.rate).tan();
        let (vh, q) = (10.0_f64.powf(3.999_843_853_973_347 / 20.0), 0.707_175_236_955_419_6);
        let vb = vh.powf(0.499_666_774_154_541_6);
        let a0 = 1.0 + k / q + k * k;
        self.first = [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
        let (k, q) = ((PI * 38.135_470_876_024_44 / s.rate).tan(), 0.500_327_037_323_877_3);
        let a0 = 1.0 + k / q + k * k;
        self.second = [1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
        self.reset();
    }
    /// `control()` で毎回呼ぶ。0.1 秒ごとの区切りを、曲の位置に合わせる。どこから再生しても、同じ所で同じ値になる
    pub fn follow(&mut self, cx: &Context) {
        self.count = cx.grid().rem_euclid((self.long / GRID) as i64) as usize * GRID + self.count % GRID;
    }
    /// 1 サンプル進める。左右の音を一緒に渡す。1 チャンネルなら、もう片方は 0
    #[inline]
    pub fn next(&mut self, x: [f32; MAX_CHANNELS]) {
        for (x, z) in x.into_iter().zip(&mut self.z) {
            let mut v = f64::from(x);
            for ([b0, b1, b2, a1, a2], z) in [&self.first, &self.second].into_iter().zip(z) {
                let y = b0 * v + z[0];
                *z = [b1 * v - a1 * y + z[1], b2 * v - a2 * y];
                v = y;
            }
            self.sum += v * v;
        }
        (self.count, self.heard) = (self.count + 1, self.heard + 1);
        if self.count >= self.long {
            self.part();
        }
    }
    fn part(&mut self) {
        let power = std::mem::take(&mut self.sum) / self.heard as f64;
        (self.count, self.heard) = (0, 0);
        self.parts.copy_within(..PARTS - 1, 1);
        self.parts[0] = power;
        self.ready = (self.ready + 1).min(PARTS);
        if self.ready >= 4 {
            let power = self.mean(4);
            let row = (lufs(power) - LOWEST) * 10.0;
            if row > 0.0 && !self.rows.is_empty() {
                let row = &mut self.rows[(row as usize).min(ROWS - 1)];
                *row = [row[0] + 1.0, row[1] + power];
            }
        }
    }
    fn mean(&self, count: usize) -> f64 {
        self.parts[..count].iter().sum::<f64>() / count as f64
    }
    /// 今の大きさ（この 0.4 秒）
    pub fn momentary(&self) -> f32 {
        lufs(self.mean(4)) as f32
    }
    /// 少しならした大きさ（この 3 秒）
    pub fn short_term(&self) -> f32 {
        lufs(self.mean(PARTS)) as f32
    }
    /// `reset()` してからの全体の大きさ。静かな所は、規格のとおりに除く
    pub fn integrated(&self) -> f32 {
        let mean = |rows: &[Row]| {
            let [count, power] = rows.iter().fold([0.0, 0.0], |sum, row| [sum[0] + row[0], sum[1] + row[1]]);
            lufs(if count > 0.0 { power / count } else { 0.0 })
        };
        let gate = mean(&self.rows) - 10.0;
        let from = if gate > LOWEST { (((gate - LOWEST) * 10.0) as usize).min(ROWS) } else { 0 };
        mean(self.rows.get(from..).unwrap_or(&[])) as f32
    }
}
impl Part for Loudness {
    fn reset(&mut self) {
        (self.z, self.count, self.heard, self.sum, self.parts, self.ready) = (Default::default(), 0, 0, 0.0, [0.0; PARTS], 0);
        self.rows.fill([0.0; 2]);
    }
    fn tail(&self) -> f64 {
        0.0
    }
    /// `momentary` と `short_term` の分。`integrated` は初めからの全部を覚えるので、音を変えるのには使わない
    fn memory(&self) -> f64 {
        3.3
    }
}

/// サンプルの間にある、本当の頂点を測る（ITU-R BS.1770 のトゥルーピーク）。サンプルの値が 1 を超えなくても、機器の中では超えることがある
#[derive(Clone, Debug, Default)]
pub struct TruePeak {
    taps: [[f32; LONG]; 3],
    line: [[f32; 2 * LONG]; MAX_CHANNELS],
    at: [usize; MAX_CHANNELS],
    rate: f64,
}
const LONG: usize = 16;
impl TruePeak {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        for (way, taps) in self.taps.iter_mut().enumerate() {
            let raw: [f64; LONG] = std::array::from_fn(|i| {
                let x = i as f64 - (LONG / 2 - 1) as f64 - 0.25 * (way + 1) as f64;
                (PI * x).sin() / (PI * x) * kaiser(x / (LONG / 2) as f64, 60.0)
            });
            let all: f64 = raw.iter().sum();
            *taps = raw.map(|x| (x / all) as f32);
        }
    }
    /// 1 サンプル進める。この辺りの、いちばん大きい所（0 から）が返る。8 サンプル前の音を見ている
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let at = if self.at[c] == 0 { LONG - 1 } else { self.at[c] - 1 };
        self.at[c] = at;
        (self.line[c][at], self.line[c][at + LONG]) = (x, x);
        let past = &self.line[c][at..at + LONG];
        let sums = self.taps.iter().map(|taps| taps.iter().zip(past).map(|(a, b)| a * b).sum::<f32>().abs());
        sums.fold(past[LONG / 2 - 1].abs(), f32::max)
    }
}
impl Part for TruePeak {
    fn reset(&mut self) {
        (self.line, self.at) = ([[0.0; 2 * LONG]; MAX_CHANNELS], [0; MAX_CHANNELS]);
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        LONG as f64 / self.rate.max(8000.0)
    }
}

/// 左右の音の、そろい方。1 なら同じ音、0 なら関係のない音、−1 なら逆向き（1 つのスピーカーで鳴らすと消える）
#[derive(Clone, Debug)]
pub struct Together {
    rate: f64,
    pull: f64,
    fall: f64,
    sums: [f64; 3],
}
impl Default for Together {
    fn default() -> Self {
        let mut part = Together { rate: FIRST_RATE, pull: 1.0, fall: 0.0, sums: [0.0; 3] };
        part.set(300.0);
        part
    }
}
impl Together {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        self.set((self.fall * 1000.0) as f32);
    }
    /// ならす長さ（ミリ秒）
    pub fn set(&mut self, milliseconds: f32) {
        let ms = within(milliseconds, 1.0, 60_000.0);
        (self.pull, self.fall) = (pull(ms, self.rate), ms * 0.001);
    }
    /// 1 サンプル進める
    #[inline]
    pub fn next(&mut self, x: [f32; MAX_CHANNELS]) {
        let [l, r] = x.map(f64::from);
        for (sum, v) in self.sums.iter_mut().zip([l * l, r * r, l * r]) {
            *sum += (v - *sum) * self.pull;
        }
    }
    /// 今の値。−1〜1。どちらかが無音なら 0
    pub fn now(&self) -> f32 {
        let [l, r, both] = self.sums;
        let size = (l * r).sqrt();
        if size > 1e-12 { (both / size).clamp(-1.0, 1.0) as f32 } else { 0.0 }
    }
}
impl Part for Together {
    fn reset(&mut self) {
        self.sums = [0.0; 3];
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        super::MEMORY * self.fall
    }
}
