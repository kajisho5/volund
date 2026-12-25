//! A part that computes at a higher rate

use super::{FIRST_RATE, MEMORY, Part, TAIL, decay};
use crate::effect::{MAX_CHANNELS, Setup};
use crate::memory::Buffer;
use std::f64::consts::PI;

/// Computes at 2, 4 or 8 times the rate. Reduces the aliasing of strong bending. Sound up to 20 kHz does not change.
///
/// Normally every frequency is delayed by the same amount, so the shape of the sound stays intact. That delay is what `latency()` answers.
/// While the recording switch is on, it changes to another design with latency 0 (the higher the sound, the slightly later it is)
///
/// ```ignore
/// y[i] = self.over.next(c, x[i], |v| (v * drive).clamp(-1.0, 1.0));
/// ```
#[derive(Default)]
pub struct Oversample {
    rate: f64,
    count: usize, // the number of stages. One stage doubles the rate
    quick: bool,
    even: [Even; 3],
    swift: [Swift; 3],
    pad: [[f32; 8]; MAX_CHANNELS], // makes the latency a length that is a whole number of samples at the original rate
    gap: usize,
    late: usize,
}
impl Oversample {
    /// Call before the sound starts. `times` is 1, 2, 4 or 8. With 1, it computes as is
    pub fn prepare(&mut self, s: &Setup, times: usize) {
        self.rate = s.rate;
        self.count = times.clamp(1, 8).ilog2() as usize;
        self.quick = s.live;
        self.late = 0;
        let pass = 20000.0_f64.min(0.45 * s.rate);
        for i in 0..self.count {
            let high = s.rate * f64::from(2 << i);
            let gap = 0.5 - 2.0 * pass / high; // the gap between what passes and what is stopped. 1 is high
            if self.quick {
                self.swift[i] = Swift::new(gap);
            } else {
                self.even[i].prepare(s, gap);
                self.late += (2 * self.even[i].half - 1) << (self.count - i);
            }
        }
        // Up to here, the delay is counted at the finest rate
        let times = 1 << self.count;
        self.gap = self.late.wrapping_neg() % times;
        self.late = (self.late + self.gap) / times;
        self.pad = Default::default();
    }
    /// Advances by 1 sample. `each` is called for every point at the higher rate
    #[inline]
    pub fn next(&mut self, c: usize, x: f32, mut each: impl FnMut(f32) -> f32) -> f32 {
        let mut v = [0.0_f32; 8];
        v[0] = x;
        for i in 0..self.count {
            let old = v;
            for (j, x) in old[..1 << i].iter().enumerate() {
                let pair = if self.quick { self.swift[i].up(c, *x) } else { self.even[i].up(c, *x) };
                v[2 * j..2 * j + 2].copy_from_slice(&pair);
            }
        }
        let times = 1 << self.count;
        v[..times].iter_mut().for_each(|v| *v = each(*v));
        if self.gap > 0 {
            let (old, gap) = (self.pad[c], self.gap);
            self.pad[c] = v;
            v = std::array::from_fn(|i| if i < gap { old[(times + i - gap) & 7] } else { self.pad[c][i - gap] });
        }
        for i in (0..self.count).rev() {
            for j in 0..1 << i {
                let pair = [v[2 * j], v[2 * j + 1]];
                v[j] = if self.quick { self.swift[i].down(c, pair) } else { self.even[i].down(c, pair) };
            }
        }
        v[0]
    }
}
impl Part for Oversample {
    fn reset(&mut self) {
        self.even.iter_mut().for_each(Even::reset);
        self.swift.iter_mut().for_each(Swift::reset);
        self.pad = Default::default();
    }
    fn latency(&self) -> usize {
        self.late
    }
    fn tail(&self) -> f64 {
        self.long(TAIL)
    }
    fn memory(&self) -> f64 {
        self.long(MEMORY)
    }
}
impl Oversample {
    fn long(&self, fall: f64) -> f64 {
        let rate = if self.rate > 0.0 { self.rate } else { FIRST_RATE };
        if self.count == 0 {
            0.0
        } else if self.quick {
            self.swift[..self.count].iter().map(|part| 2.0 * decay(part.slowest(), fall, rate)).sum()
        } else {
            (2 * self.late + 2) as f64 / rate
        }
    }
}

/// A stage of 2 times that delays every frequency by the same amount. A symmetric window of length 4 × half − 1
#[derive(Default)]
struct Even {
    half: usize,
    side: usize, // the number of points without the middle one (2 × half), rounded up to a multiple of 8
    taps: Buffer<f32>,
    lines: [Line; MAX_CHANNELS],
}
#[derive(Default)]
struct Line {
    up: usize, // where it wrote last. It goes back one at a time, so that newer ones come first
    down: usize,
    ups: Buffer<f32>, // holds the same thing twice in a row, so that it can always be read without a break
    first: Buffer<f32>,
    second: Buffer<f32>,
}
const STOP: f64 = 100.0; // dB
const LANES: usize = 8;

/// The modified Bessel function of the first kind (order 0)
fn bessel(x: f64) -> f64 {
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    while term > sum * 1e-17 {
        term *= (0.5 * x / k) * (0.5 * x / k);
        sum += term;
        k += 1.0;
    }
    sum
}
/// The Kaiser window. x is −1 to 1
pub(super) fn kaiser(x: f64, stop: f64) -> f64 {
    let beta = 0.1102 * (stop - 8.7);
    bessel(beta * (1.0 - x * x).max(0.0).sqrt()) / bessel(beta)
}
#[inline]
fn sum(taps: &[f32], line: &[f32]) -> f32 {
    let mut lanes = [0.0_f32; LANES];
    for (a, b) in taps.as_chunks::<LANES>().0.iter().zip(line.as_chunks::<LANES>().0) {
        for i in 0..LANES {
            lanes[i] += a[i] * b[i];
        }
    }
    let [a, b, c, d, e, f, g, h] = lanes;
    ((a + e) + (b + f)) + ((c + g) + (d + h))
}

impl Even {
    fn prepare(&mut self, s: &Setup, gap: f64) {
        let long = (STOP - 7.95) / (2.285 * 2.0 * PI * gap);
        self.half = ((long + 2.0) / 4.0).ceil().clamp(2.0, 64.0) as usize;
        let half = self.half as f64;
        self.side = (2 * self.half).next_multiple_of(LANES);
        self.taps = s.buffer(self.side);
        // The middle point is exactly half. Of the others, every second one is 0
        let raw = |j: usize| {
            let x = 2.0 * j as f64 - (2.0 * half - 1.0);
            (0.5 * PI * x).sin() / (PI * x) * kaiser(x / (2.0 * half), STOP)
        };
        let all: f64 = (0..2 * self.half).map(raw).sum();
        for j in 0..2 * self.half {
            self.taps[j] = (raw(j) * 0.5 / all) as f32;
        }
        for line in &mut self.lines[..s.channels] {
            let long = 2 * self.side;
            *line = Line { up: 0, down: 0, ups: s.buffer(long), first: s.buffer(long), second: s.buffer(long) };
        }
    }
    fn reset(&mut self) {
        for line in &mut self.lines {
            (line.up, line.down) = (0, 0);
            [&mut line.ups, &mut line.first, &mut line.second].into_iter().for_each(|x| x.fill(0.0));
        }
    }
    #[inline]
    fn up(&mut self, c: usize, x: f32) -> [f32; 2] {
        let (line, side) = (&mut self.lines[c], self.side);
        let at = if line.up == 0 { side - 1 } else { line.up - 1 };
        line.up = at;
        (line.ups[at], line.ups[at + side]) = (x, x);
        let past = &line.ups[at..at + side];
        [2.0 * sum(&self.taps, past), past[self.half - 1]]
    }
    #[inline]
    fn down(&mut self, c: usize, x: [f32; 2]) -> f32 {
        let (line, side) = (&mut self.lines[c], self.side);
        let at = if line.down == 0 { side - 1 } else { line.down - 1 };
        line.down = at;
        (line.first[at], line.first[at + side]) = (x[0], x[0]);
        (line.second[at], line.second[at + side]) = (x[1], x[1]);
        sum(&self.taps, &line.first[at..at + side]) + 0.5 * line.second[at + self.half]
    }
}

/// The elliptic modulus k, and its nome q
fn nome(gap: f64) -> (f64, f64) {
    let k = ((1.0 - 2.0 * gap) * PI / 4.0).tan().powi(2);
    let root = (1.0 - k * k).sqrt().sqrt();
    let e = 0.5 * (1.0 - root) / (1.0 + root);
    let e4 = e.powi(4);
    (k, e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4))))
}
/// By how many dB the stopped part gets quieter
fn edge(count: usize, gap: f64) -> f64 {
    -10.0 * (4.0 * nome(gap).1.powf(count as f64 + 0.5)).log10()
}
/// The coefficients for cutting at half the frequency range with two rows of all-pass filters (an elliptic filter, computed by series). `gap` is the gap between what passes and what is stopped
pub(super) fn ellipse<const N: usize>(count: usize, gap: f64) -> [f64; N] {
    let (k, q) = nome(gap);
    let order = (2 * count + 1) as f64;
    let sign = |m: i32| if m % 2 == 0 { 1.0 } else { -1.0 };
    std::array::from_fn(|i| {
        if i >= count {
            return 0.0;
        }
        let turn = (i + 1) as f64 * PI / order;
        let top: f64 = (0..20).map(|m| sign(m) * q.powi(m * (m + 1)) * (f64::from(2 * m + 1) * turn).sin()).sum();
        let low: f64 = (1..20).map(|m| sign(m) * q.powi(m * m) * (f64::from(2 * m) * turn).cos()).sum();
        let w = (q.sqrt().sqrt() * top / (0.5 + low)).powi(2);
        let x = ((1.0 - w * k) * (1.0 - w / k)).sqrt() / (1.0 + w);
        (1.0 - x) / (1.0 + x)
    })
}

/// A stage of 2 times with latency 0. An elliptic half-band filter made of two rows of all-pass filters
#[derive(Clone, Copy, Debug, Default)]
struct Swift {
    count: usize,         // the number of stages in one row
    a: [[f64; 2]; MOST],  // the two rows side by side, computed at once
    ups: [Rows; MAX_CHANNELS],
    downs: [Rows; MAX_CHANNELS],
}
/// The value that went into each stage one sample ago. Number i + 1 is also the value that came out of stage i one sample ago
type Rows = [[f64; 2]; MOST + 1];
const MOST: usize = 5;
impl Swift {
    fn new(gap: f64) -> Self {
        // The fewest stages for which the stopped part gets about as quiet as in the normal stage (100 dB)
        let count = (1..MOST).find(|count| edge(2 * count, gap) > STOP - 4.0).unwrap_or(MOST);
        let a: [f64; 2 * MOST] = ellipse(2 * count, gap);
        Swift { count, a: std::array::from_fn(|i| [a[2 * i], a[2 * i + 1]]), ..Swift::default() }
    }
    #[inline]
    fn rows(a: &[[f64; 2]], z: &mut Rows, mut v: [f64; 2]) -> [f64; 2] {
        for (i, a) in a.iter().enumerate() {
            let (old, out) = (z[i], z[i + 1]);
            z[i] = v;
            v = [old[0] + (v[0] - out[0]) * a[0], old[1] + (v[1] - out[1]) * a[1]];
        }
        z[a.len()] = v;
        v
    }
    #[inline]
    fn up(&mut self, c: usize, x: f32) -> [f32; 2] {
        Self::rows(&self.a[..self.count], &mut self.ups[c], [x.into(); 2]).map(|v| v as f32)
    }
    #[inline]
    fn down(&mut self, c: usize, x: [f32; 2]) -> f32 {
        let [a, b] = Self::rows(&self.a[..self.count], &mut self.downs[c], [x[1].into(), x[0].into()]);
        (0.5 * (a + b)) as f32
    }
    fn reset(&mut self) {
        (self.ups, self.downs) = Default::default();
    }
    fn slowest(&self) -> f64 {
        self.a.iter().flatten().copied().fold(0.0, f64::max)
    }
}
