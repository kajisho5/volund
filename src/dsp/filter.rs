//! Parts that split sound by frequency

use super::{FIRST_RATE, MEMORY, Part, TAIL, decay, within};
use super::motion::Turn;
use super::over::ellipse;
use crate::effect::{Context, MAX_CHANNELS, Setup};
use std::f64::consts::PI;

/// A second-order filter. Computed in a form (TPT) that does not make the sound jump when the settings move
#[derive(Clone, Debug)]
pub struct Filter {
    rate: f64,
    g: f64, // tan(π f / rate)
    k: f64, // 1 / Q
    a: [f64; 3],
    m: [f64; 3],
    z: [[f64; 2]; MAX_CHANNELS],
    now: (Shape, [f32; 3]), // what the current coefficients were computed from. If it is the same, they are not computed again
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
    /// Does nothing
    fn default() -> Self {
        Filter { rate: FIRST_RATE, g: 0.0, k: 1.0, a: [1.0, 0.0, 0.0], m: [1.0, 0.0, 0.0], z: [[0.0; 2]; MAX_CHANNELS], now: (Shape::Through, [0.0; 3]) }
    }
}

/// The highest frequency it can be set to: a little below half the sample rate
fn warp(hz: f32, rate: f64) -> f64 {
    (PI * within(hz, 1.0, f32::MAX).min(rate * 0.49) / rate).tan()
}
fn sharpness(q: f32) -> f64 {
    within(q, 0.025, 1000.0)
}

impl Filter {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        self.now.0 = Shape::Through;
    }

    /// Whether the settings changed
    #[inline]
    fn turns(&mut self, shape: Shape, hz: f32, q: f32, db: f32) -> bool {
        let next = (shape, [hz, q, db]);
        std::mem::replace(&mut self.now, next) != next
    }
    fn set(&mut self, g: f64, k: f64, m: [f64; 3]) {
        let a = 1.0 / (1.0 + g * (g + k));
        (self.g, self.k, self.a, self.m) = (g, k, [a, g * a, g * g * a], m);
    }
    /// Lets sound below `hz` through. `q` of 0.7 is flat; higher values raise the area around `hz`
    pub fn low_pass(&mut self, hz: f32, q: f32) {
        if self.turns(Shape::Low, hz, q, 0.0) {
            self.set(warp(hz, self.rate), 1.0 / sharpness(q), [0.0, 0.0, 1.0]);
        }
    }
    /// Lets sound above `hz` through
    pub fn high_pass(&mut self, hz: f32, q: f32) {
        if self.turns(Shape::High, hz, q, 0.0) {
            let k = 1.0 / sharpness(q);
            self.set(warp(hz, self.rate), k, [1.0, -k, -1.0]);
        }
    }
    /// Lets only the area around `hz` through. The level at `hz` does not change
    pub fn band_pass(&mut self, hz: f32, q: f32) {
        if self.turns(Shape::Band, hz, q, 0.0) {
            let k = 1.0 / sharpness(q);
            self.set(warp(hz, self.rate), k, [0.0, k, 0.0]);
        }
    }
    /// Removes only the sound at `hz`
    pub fn notch(&mut self, hz: f32, q: f32) {
        if self.turns(Shape::Notch, hz, q, 0.0) {
            let k = 1.0 / sharpness(q);
            self.set(warp(hz, self.rate), k, [1.0, -k, 0.0]);
        }
    }
    /// Leaves the level alone and changes only how the wave is shifted, with `hz` as the border
    pub fn all_pass(&mut self, hz: f32, q: f32) {
        if self.turns(Shape::Turn, hz, q, 0.0) {
            let k = 1.0 / sharpness(q);
            self.set(warp(hz, self.rate), k, [1.0, -2.0 * k, 0.0]);
        }
    }
    /// Raises or lowers the area around `hz` by `db`
    pub fn bell(&mut self, hz: f32, q: f32, db: f32) {
        if self.turns(Shape::Bell, hz, q, db) {
            let a = lift(db);
            let k = 1.0 / (sharpness(q) * a);
            self.set(warp(hz, self.rate), k, [1.0, k * (a * a - 1.0), 0.0]);
        }
    }
    /// Raises or lowers sound below `hz` by `db`
    pub fn low_shelf(&mut self, hz: f32, q: f32, db: f32) {
        if self.turns(Shape::LowShelf, hz, q, db) {
            let (a, k) = (lift(db), 1.0 / sharpness(q));
            self.set(warp(hz, self.rate) / a.sqrt(), k, [1.0, k * (a - 1.0), a * a - 1.0]);
        }
    }
    /// Raises or lowers sound above `hz` by `db`
    pub fn high_shelf(&mut self, hz: f32, q: f32, db: f32) {
        if self.turns(Shape::HighShelf, hz, q, db) {
            let (a, k) = (lift(db), 1.0 / sharpness(q));
            self.set(warp(hz, self.rate) * a.sqrt(), k, [a * a, k * (1.0 - a) * a, 1.0 - a * a]);
        }
    }
    /// With `hz` as the pivot, raises high sound by `db` and lowers low sound by the same amount
    pub fn tilt(&mut self, hz: f32, db: f32) {
        if self.turns(Shape::Tilt, hz, 0.0, db) {
            self.high_shelf(hz, 0.5, 2.0 * db);
            let down = 1.0 / (lift(db) * lift(db));
            self.m = self.m.map(|m| m * down);
            self.now = (Shape::Tilt, [hz, 0.0, db]);
        }
    }

    /// Advances by 1 sample. `c` is the channel number
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let ([m0, m1, m2], x) = (self.m, f64::from(x));
        let (v1, v2) = self.step(c, x);
        (m0 * x + m1 * v1 + m2 * v2) as f32
    }
    /// The band-passed sound (at 1/k of its level) and the low-passed sound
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

    /// The gain at `hz`. Use it to draw the curve on screen
    pub fn response(&self, hz: f32) -> f32 {
        let w = (PI * within(hz, 0.0, f32::MAX).min(self.rate * 0.5) / self.rate).tan() / self.g.max(1e-12);
        if !w.is_finite() || w > 1e12 {
            return self.m[0].abs() as f32;
        }
        // (m1 s + m2) / (s² + k s + 1) + m0, s = jw
        let ([m0, m1, m2], below) = (self.m, (1.0 - w * w, self.k * w));
        let up = (m0 * below.0 + m2, m0 * below.1 + m1 * w);
        (up.0.hypot(up.1) / below.0.hypot(below.1)) as f32
    }

    /// By what factor it shrinks in 1 sample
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

/// The lightest one, a first-order filter (6 dB per octave)
#[derive(Clone, Debug)]
pub struct Pole {
    rate: f64,
    g: f64,
    a: f64,
    m: [f64; 2],
    z: [f64; MAX_CHANNELS],
}

impl Default for Pole {
    /// Does nothing
    fn default() -> Self {
        Pole { rate: FIRST_RATE, g: 0.0, a: 0.0, m: [1.0, 0.0], z: [0.0; MAX_CHANNELS] }
    }
}

impl Pole {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    fn set(&mut self, hz: f32, m: [f64; 2]) {
        self.g = warp(hz, self.rate);
        (self.a, self.m) = (self.g / (1.0 + self.g), m);
    }
    /// Lets sound below `hz` through
    pub fn low_pass(&mut self, hz: f32) {
        self.set(hz, [0.0, 1.0]);
    }
    /// Lets sound above `hz` through
    pub fn high_pass(&mut self, hz: f32) {
        self.set(hz, [1.0, -1.0]);
    }
    /// Leaves the level alone and changes only how the wave is shifted, with `hz` as the border
    pub fn all_pass(&mut self, hz: f32) {
        self.set(hz, [-1.0, 2.0]);
    }
    /// Advances by 1 sample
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

/// Removes the offset of the waveform (when it leans up or down). Cuts below 5 Hz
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
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.0.prepare(s);
        self.0.high_pass(5.0);
    }
    /// Advances by 1 sample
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

/// A steep filter. 6 to 96 dB per octave. The side that passes is flat (Butterworth)
#[derive(Clone, Debug, Default)]
pub struct Slope {
    one: Pole,
    two: [Filter; 8],
    count: usize,
    odd: bool,
}
impl Slope {
    /// Call before the sound starts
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
    /// Lets sound below `hz` through. −3 dB at `hz`
    pub fn low_pass(&mut self, hz: f32, db_per_octave: u32) {
        self.set(db_per_octave, |part| part.low_pass(hz), |part, q| part.low_pass(hz, q));
    }
    /// Lets sound above `hz` through
    pub fn high_pass(&mut self, hz: f32, db_per_octave: u32) {
        self.set(db_per_octave, |part| part.high_pass(hz), |part, q| part.high_pass(hz, q));
    }
    /// Advances by 1 sample
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let x = if self.odd { self.one.next(c, x) } else { x };
        self.two[..self.count].iter_mut().fold(x, |x, part| part.next(c, x))
    }
    fn sum(&self, of: impl Fn(&dyn Part) -> f64) -> f64 {
        let slowest = self.two[..self.count].iter().map(|part| of(part)).fold(if self.odd { of(&self.one) } else { 0.0 }, f64::max);
        slowest * 1.5 // with stages in a row, it lasts a little longer than the longest of them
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

/// Splits sound into `N` bands by frequency (2 to 6). Added together, every frequency is back at its original level (Linkwitz-Riley, 24 dB)
#[derive(Clone, Debug)]
pub struct Split<const N: usize> {
    low: [[Filter; 2]; N],   // the first makes both the low sound and the wave shift of the same split
    align: [[Filter; N]; N], // gives the lower bands the shift of the splits above them as well
}
impl<const N: usize> Default for Split<N> {
    fn default() -> Self {
        const { assert!(N >= 2 && N <= 6, "Split takes 2 to 6 bands") };
        let two = |_| [Filter::default(), Filter::default()];
        let mut split = Split { low: std::array::from_fn(two), align: std::array::from_fn(|_| std::array::from_fn(|_| Filter::default())) };
        split.set(&std::array::from_fn::<f32, N, _>(|i| 200.0 * 4.0_f32.powi(i as i32)));
        split
    }
}
impl<const N: usize> Split<N> {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.low.iter_mut().flatten().chain(self.align.iter_mut().flatten()).for_each(|part| part.prepare(s));
    }
    /// The split frequencies (Hz), N − 1 of them from low to high. Missing ones stay as they were. One that is out of order becomes the same as the split before it
    pub fn set(&mut self, hz: &[f32]) {
        const FLAT: f32 = std::f32::consts::FRAC_1_SQRT_2;
        let mut before = 0.0_f32;
        for (i, &hz) in hz.iter().take(N - 1).enumerate() {
            before = before.max(hz);
            self.low[i].iter_mut().for_each(|part| part.low_pass(before, FLAT));
            self.align[..i].iter_mut().for_each(|row| row[i].all_pass(before, FLAT));
        }
    }
    /// Advances by 1 sample. Returns the bands from the lowest up
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> [f32; N] {
        let mut out = [0.0; N];
        let mut rest = f64::from(x);
        for i in 0..N - 1 {
            let [one, two] = &mut self.low[i];
            let (band, low) = one.step(c, rest);
            let low = two.step(c, low).1;
            rest -= 2.0 * one.k * band + low; // the all-passed sound minus the low sound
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

/// A filter that falls 24 dB per octave, made to sing as you turn the knob. The sound that is fed back is rounded off, so it does not break up even when turned all the way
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
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// Lets sound below `hz` through. `resonance` is 0 to 1. From 0.91 up, it keeps sounding at `hz` by itself (`tail()` becomes infinite)
    pub fn set(&mut self, hz: f32, resonance: f32) {
        self.g = warp(hz, self.rate);
        self.k = 4.4 * within(resonance, 0.0, 1.0);
        self.a = self.g / (1.0 + self.g);
        self.solve = 1.0 / (1.0 + self.k * self.a * self.a * self.a * self.a);
    }
    /// Advances by 1 sample
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let z = &mut self.z[c];
        let a = self.a;
        let b = 1.0 - a;
        // Solves for the fed-back sound without delaying it by 1 sample: y = a⁴ u + s, u = x − k y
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
        // The 4 poles that lie on top of each other at −1 before the feedback open diagonally by the fourth root of k
        let open = self.k.sqrt().sqrt() * std::f64::consts::FRAC_1_SQRT_2;
        let (re, im, g) = (open - 1.0, open, self.g);
        ((1.0 + g * re).hypot(g * im)) / ((1.0 - g * re).hypot(g * im))
    }
}
/// Smoothly brings it into −1 to 1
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

/// Turns sound into two waves exactly 90 degrees apart at every frequency. Above 20 Hz the error is at most 0.3 degrees
#[derive(Clone, Debug, Default)]
pub struct Quadrature {
    a: [f64; QUARTERS],
    z: [[[f64; 4]; QUARTERS]; MAX_CHANNELS], // per stage: x one back and two back, y one back and two back
    late: [f64; MAX_CHANNELS],
    rate: f64,
}
const QUARTERS: usize = 12;
impl Quadrature {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        // The shape that cuts at half the frequency range, turned by a quarter. The places where it switches come to 0 Hz and to the very top
        self.a = ellipse(QUARTERS, 40.0 / s.rate);
    }
    /// Advances by 1 sample. Returns (the wave, the wave 90 degrees ahead of it). Both are shifted a little from the input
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

/// Moves every frequency by the same number of Hz. The harmonics fall out of line and it sounds like metal. With a small shift it turns slowly
#[derive(Clone, Debug, Default)]
pub struct Shift {
    pair: Quadrature,
    turn: Turn,
    now: [[[f64; 2]; 2]; MAX_CHANNELS], // the current direction and the one it moves to. Held as (cos, sin) and turned a little every sample
    step: [f64; 2],
}
impl Shift {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.pair.prepare(s);
    }
    /// How many Hz to go up. Negative values go down. Call it in `control()` every time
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
    /// Advances by 1 sample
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
