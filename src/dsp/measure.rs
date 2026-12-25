//! Parts that measure sound. For numbers shown on screen and for movement decided by the sound

use super::over::kaiser;
use super::{FIRST_RATE, Part, pull, within};
use crate::effect::{Context, GRID, MAX_CHANNELS, Setup};
use crate::memory::Buffer;
use std::f64::consts::PI;

/// Splits sound into the strength of each frequency (fast Fourier transform). The real and imaginary parts are passed separately, so left and right can be transformed in one go
#[derive(Default)]
pub struct Fft {
    turns: Buffer<[f32; 2]>, // cos and −sin. For each length, from the smallest up
    order: Buffer<u32>,
    size: usize,
}
impl Fft {
    /// Call before the sound starts. `size` is the number of points. If it is not a power of 2, the next power of 2 is used (2 to 65536)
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
    /// The number of points
    pub fn size(&self) -> usize {
        self.size
    }
    /// From sound to the values of each frequency. `re` and `im` are `size()` long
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
    /// From the values of each frequency to sound. Called after `forward`, it gives back the original
    pub fn back(&self, re: &mut [f32], im: &mut [f32]) {
        self.forward(im, re); // swapping the real and imaginary parts reverses the direction
        let scale = 1.0 / self.size.max(1) as f32;
        re.iter_mut().chain(im).for_each(|x| *x *= scale);
    }
}

/// Measures loudness as the ear hears it (ITU-R BS.1770, EBU R 128). The unit is LUFS. No sound at all is −∞
pub struct Loudness {
    rate: f64,
    first: [f64; 5],
    second: [f64; 5],
    z: [[[f64; 2]; 2]; MAX_CHANNELS],
    long: usize, // samples in 0.1 seconds, as a whole number of grid cells
    count: usize,
    heard: usize, // how many of them really went through
    sum: f64,
    parts: [f64; PARTS], // the strength of every 0.1 seconds. The newest comes first
    ready: usize,
    rows: Buffer<Row>, // for every 0.1 LU, the number and the strength of the 0.4-second stretches so far
}
type Row = [f64; 2];
const PARTS: usize = 30;
const LOWEST: f64 = -70.0; // LUFS. Anything quieter than this is not counted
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
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        self.long = (0.1 * s.rate / GRID as f64).round().max(1.0) as usize * GRID;
        self.rows = s.buffer(ROWS);
        // The coefficients of the standard (48 kHz), made again so that the shape is the same at every sample rate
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
    /// Call it in `control()` every time. Lines up the 0.1-second divisions with the song position. Wherever playback starts, the same place gives the same value
    pub fn follow(&mut self, cx: &Context) {
        self.count = cx.grid().rem_euclid((self.long / GRID) as i64) as usize * GRID + self.count % GRID;
    }
    /// Advances by 1 sample. Pass left and right together. With one channel, pass 0 for the other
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
    /// The loudness now (the last 0.4 seconds)
    pub fn momentary(&self) -> f32 {
        lufs(self.mean(4)) as f32
    }
    /// A slightly smoothed loudness (the last 3 seconds)
    pub fn short_term(&self) -> f32 {
        lufs(self.mean(PARTS)) as f32
    }
    /// The loudness of everything since `reset()`. Quiet places are left out, as the standard says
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
    /// For `momentary` and `short_term`. `integrated` remembers everything from the beginning, so do not use it to change the sound
    fn memory(&self) -> f64 {
        3.3
    }
}

/// Measures the real peak between the samples (the true peak of ITU-R BS.1770). Even if no sample goes over 1, the sound can go over it inside a device
#[derive(Clone, Debug, Default)]
pub struct TruePeak {
    taps: [[f32; LONG]; 3],
    line: [[f32; 2 * LONG]; MAX_CHANNELS],
    at: [usize; MAX_CHANNELS],
    rate: f64,
}
const LONG: usize = 16;
impl TruePeak {
    /// Call before the sound starts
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
    /// Advances by 1 sample. Returns the largest level around here (from 0). It looks at the sound of about 8 samples ago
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

/// How alike left and right are. 1 is the same sound, 0 is unrelated sound, −1 is opposite sound (it disappears when played on one speaker)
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
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        self.set((self.fall * 1000.0) as f32);
    }
    /// The length of the smoothing (milliseconds)
    pub fn set(&mut self, milliseconds: f32) {
        let ms = within(milliseconds, 1.0, 60_000.0);
        (self.pull, self.fall) = (pull(ms, self.rate), ms * 0.001);
    }
    /// Advances by 1 sample
    #[inline]
    pub fn next(&mut self, x: [f32; MAX_CHANNELS]) {
        let [l, r] = x.map(f64::from);
        for (sum, v) in self.sums.iter_mut().zip([l * l, r * r, l * r]) {
            *sum += (v - *sum) * self.pull;
        }
    }
    /// The value now. −1 to 1. 0 if either side is silent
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
