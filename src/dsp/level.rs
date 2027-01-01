//! Parts that work by level. Every time (in milliseconds) is a time constant: the time it takes to cover 63 % of a change

use super::{FIRST_RATE, MEMORY, Part, pull, within};
use crate::effect::{MAX_CHANNELS, Setup};
use crate::memory::Buffer;
use crate::params::gain;

/// Follows the level of a sound. The speed can differ between going up and going down
#[derive(Clone, Debug)]
pub struct Follower {
    rate: f64,
    up: f64,
    down: f64,
    fall: f64,
    level: [f64; MAX_CHANNELS],
}
impl Default for Follower {
    fn default() -> Self {
        let mut follower = Follower { rate: FIRST_RATE, up: 1.0, down: 1.0, fall: 0.0, level: [0.0; MAX_CHANNELS] };
        follower.set(1.0, 100.0);
        follower
    }
}
impl Follower {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// The speed going up and the speed going down (milliseconds)
    pub fn set(&mut self, attack: f32, release: f32) {
        let [attack, release] = [attack, release].map(|ms| within(ms, 0.0, 60_000.0));
        (self.up, self.down, self.fall) = (pull(attack, self.rate), pull(release, self.rate), attack.max(release) * 0.001);
    }
    /// Advances by 1 sample. Returns the level of the sound (from 0)
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let (x, level) = (f64::from(x.abs()), &mut self.level[c]);
        *level += (x - *level) * if x > *level { self.up } else { self.down };
        *level as f32
    }
}
impl Part for Follower {
    fn reset(&mut self) {
        self.level = [0.0; MAX_CHANNELS];
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        MEMORY * self.fall + 0.001
    }
}

/// The level of a sound over a window of fixed length: the square root of the mean of the squares. A single peak moves it little, sound that lasts
/// moves it fully. Only the window decides, so a sound that has left it has no effect at all, not even a rounding error
///
/// ```ignore
/// let level = self.rms.next([l, r]);          // in process(), once per sample
/// let down = self.comp.next(level);           // or self.gate.next(level)
/// ```
#[derive(Default)]
pub struct Rms {
    rate: f64,
    line: Buffer<f64>, // the squares in the window
    at: usize,
    sum: u128, // of whole numbers, so what goes in comes out again exactly
}
/// The sum counts in steps of this. A sound below −190 dB counts as silence
const STEPS: f64 = (1_u128 << 64) as f64;
impl Rms {
    /// Call before the sound starts. `window` is its length (milliseconds, up to 10 000)
    pub fn prepare(&mut self, s: &Setup, window: f32) {
        self.rate = s.rate;
        self.line = s.buffer(((within(window, 0.0, 10_000.0) * 0.001 * s.rate).round() as usize).max(1));
        self.reset();
    }
    /// Advances by 1 sample. Returns the level of left and right together (from 0): the mean of both squares, so opposite sides do not cancel.
    /// After `reset()` the window is full of silence, and the level rises from 0
    #[inline]
    pub fn next(&mut self, x: [f32; MAX_CHANNELS]) -> f32 {
        let Some(old) = self.line.get_mut(self.at) else { return 0.0 }; // before prepare()
        let [l, r] = x.map(f64::from);
        // Up to +120 dB. What is not a number counts as silence
        let new = (0.5 * (l * l + r * r)).clamp(0.0, 1e12);
        let new = if new.is_nan() { 0.0 } else { new };
        self.sum = self.sum + (new * STEPS) as u128 - (*old * STEPS) as u128;
        *old = new;
        self.at = if self.at + 1 == self.line.len() { 0 } else { self.at + 1 };
        (self.sum as f64 / (STEPS * self.line.len() as f64)).sqrt() as f32
    }
}
impl Part for Rms {
    fn reset(&mut self) {
        self.line.fill(0.0);
        (self.at, self.sum) = (0, 0);
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        self.line.len() as f64 / self.rate.max(1.0)
    }
}

/// Turns down loud sound and narrows the differences in level. Left and right are multiplied by the same amount, so the position does not move
///
/// ```ignore
/// self.comp.set(-24.0, 4.0, 6.0);  // in control()
/// self.comp.speed(10.0, 120.0);
/// let down = self.comp.next(l.abs().max(r.abs())); // in process(), once per sample
/// ```
#[derive(Clone, Debug)]
pub struct Compressor {
    rate: f64,
    threshold: f32,
    slope: f32,
    knee: f32,
    floor: f32, // does nothing to sound quieter than this
    up: f64,
    down: f64,
    fall: f64,
    drop: f64, // the reduction now (dB)
}
impl Default for Compressor {
    fn default() -> Self {
        let mut comp = Compressor { rate: FIRST_RATE, threshold: 0.0, slope: 0.0, knee: 0.0, floor: 0.0, up: 1.0, down: 1.0, fall: 0.0, drop: 0.0 };
        comp.set(-18.0, 4.0, 6.0);
        comp.speed(10.0, 100.0);
        comp
    }
}
const DB: f32 = 8.685_89; // 20 / ln 10
impl Compressor {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// Divides what goes over `threshold` (dB) by `ratio`. `knee` (dB) is the width over which it sets in gently
    pub fn set(&mut self, threshold: f32, ratio: f32, knee: f32) {
        self.threshold = within(threshold, -120.0, 60.0) as f32;
        self.slope = 1.0 - 1.0 / within(ratio, 1.0, f32::MAX) as f32;
        self.knee = within(knee, 0.0, 60.0) as f32;
        self.floor = gain(self.threshold - 0.5 * self.knee);
    }
    /// How fast it sets in and how fast it goes back (milliseconds)
    pub fn speed(&mut self, attack: f32, release: f32) {
        let [attack, release] = [attack, release].map(|ms| within(ms, 0.0, 60_000.0));
        (self.up, self.down, self.fall) = (pull(attack, self.rate), pull(release, self.rate), attack.max(release) * 0.001);
    }
    /// By how many dB it lowers a sound at `level` (dB) once settled. Use it to draw the curve on screen, too
    #[inline]
    pub fn curve(&self, level: f32) -> f32 {
        let over = level - self.threshold;
        let half = 0.5 * self.knee;
        self.slope * if over <= -half { 0.0 } else if over < half { (over + half) * (over + half) / (2.0 * self.knee) } else { over }
    }
    /// Advances by 1 sample. `key` is the level of the sound to react to. Returns the gain to multiply the sound by
    #[inline]
    pub fn next(&mut self, key: f32) -> f32 {
        let goal = if key > self.floor { f64::from(self.curve(key.ln() * DB)) } else { 0.0 };
        self.drop += (goal - self.drop) * if goal > self.drop { self.up } else { self.down };
        if self.drop < 1e-5 { 1.0 } else { (self.drop as f32 * (-1.0 / DB)).exp() }
    }
    /// By how many dB it is lowering now. Use it to draw a needle
    pub fn reduction(&self) -> f32 {
        self.drop as f32
    }
}
impl Part for Compressor {
    fn reset(&mut self) {
        self.drop = 0.0;
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        // From 60 dB down, back to 0.000 01 dB
        16.0 * self.fall + 0.001
    }
}

/// Removes quiet sound. The level at which it closes can be set lower than the one at which it opens, so it does not flutter at the border
#[derive(Clone, Debug)]
pub struct Gate {
    rate: f64,
    open_at: f32,
    close_at: f32,
    shut: f64, // the gain when closed
    hold: u32,
    up: f64,
    down: f64,
    long: f64,
    left: u32,
    open: bool,
    now: f64,
    fresh: bool, // no sound has gone through yet
}
impl Default for Gate {
    fn default() -> Self {
        let mut gate = Gate { rate: FIRST_RATE, open_at: 0.0, close_at: 0.0, shut: 0.0, hold: 0, up: 1.0, down: 1.0, long: 0.0, left: 0, open: false, now: 0.0, fresh: true };
        gate.set(-50.0, 6.0, -80.0);
        gate.speed(0.5, 50.0, 100.0);
        gate.reset();
        gate
    }
}
impl Gate {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// Opens above `threshold` (dB) and closes once the level is `margin` (dB) below that. When closed, it lowers the sound to `floor` (dB)
    pub fn set(&mut self, threshold: f32, margin: f32, floor: f32) {
        let threshold = within(threshold, -120.0, 60.0) as f32;
        self.open_at = gain(threshold);
        self.close_at = gain(threshold - within(margin, 0.0, 60.0) as f32);
        self.shut = gain(within(floor, -120.0, 0.0) as f32).into();
        if self.fresh {
            self.now = self.shut; // start from closed
        }
    }
    /// How fast it opens, how long it waits after the sound gets quiet, and how fast it closes (milliseconds)
    pub fn speed(&mut self, attack: f32, hold: f32, release: f32) {
        let [attack, hold, release] = [attack, hold, release].map(|ms| within(ms, 0.0, 60_000.0));
        (self.up, self.down) = (pull(attack, self.rate), pull(release, self.rate));
        self.hold = (hold * 0.001 * self.rate) as u32;
        self.long = (hold + MEMORY * attack.max(release)) * 0.001;
    }
    /// Advances by 1 sample. `key` is the level of the sound to react to. Returns the gain to multiply the sound by
    #[inline]
    pub fn next(&mut self, key: f32) -> f32 {
        if key >= if self.open { self.close_at } else { self.open_at } {
            (self.open, self.left) = (true, self.hold);
        } else if self.left > 0 {
            self.left -= 1;
        } else {
            self.open = false;
        }
        self.fresh = false;
        let goal = if self.open { 1.0 } else { self.shut };
        self.now += (goal - self.now) * if goal > self.now { self.up } else { self.down };
        self.now as f32
    }
    /// Whether it is open
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// By how many dB it is lowering now
    pub fn reduction(&self) -> f32 {
        -(self.now.max(1e-6) as f32).ln() * DB
    }
}
impl Part for Gate {
    fn reset(&mut self) {
        (self.left, self.open, self.now, self.fresh) = (0, false, self.shut, true);
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        self.long + 0.001
    }
}

/// Raises or lowers the start of a sound and what follows it separately
#[derive(Clone, Debug)]
pub struct Transient {
    fast: Follower,
    slow: Follower,
    head: f32,
    body: f32,
}
impl Default for Transient {
    fn default() -> Self {
        let mut part = Transient { fast: Follower::default(), slow: Follower::default(), head: 0.0, body: 0.0 };
        part.speed();
        part
    }
}
impl Transient {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.fast.prepare(s);
        self.slow.prepare(s);
        self.speed();
    }
    fn speed(&mut self) {
        self.fast.set(0.5, 60.0);
        self.slow.set(20.0, 60.0);
    }
    /// Moves the start of a sound by up to `attack` (dB) and what follows it by up to `sustain` (dB)
    pub fn set(&mut self, attack: f32, sustain: f32) {
        [self.head, self.body] = [attack, sustain].map(|db| within(db, -48.0, 48.0) as f32);
    }
    /// Advances by 1 sample. `key` is the level of the sound to react to. Returns the gain to multiply the sound by
    #[inline]
    pub fn next(&mut self, key: f32) -> f32 {
        let (fast, slow) = (self.fast.next(0, key), self.slow.next(0, key));
        // While the fast one is larger, it is the start of a sound
        let head = if fast > slow { 1.0 - slow / fast } else { 0.0 };
        let body = if fast > 1e-5 { 1.0 - head } else { 0.0 };
        gain(self.head * head + self.body * body * body)
    }
}
impl Part for Transient {
    fn reset(&mut self) {
        self.fast.reset();
        self.slow.reset();
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        self.fast.memory() + self.slow.memory()
    }
}

/// Moves a value towards its goal little by little. Knobs are smooth already and do not need it. For when a value you computed jumps
#[derive(Clone, Debug)]
pub struct Smooth {
    rate: f64,
    pull: f64,
    fall: f64,
    now: f64,
    goal: f64,
    fresh: bool,
}
impl Default for Smooth {
    fn default() -> Self {
        let mut smooth = Smooth { rate: FIRST_RATE, pull: 1.0, fall: 0.0, now: 0.0, goal: 0.0, fresh: true };
        smooth.set(10.0);
        smooth
    }
}
impl Smooth {
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        self.set((self.fall * 1000.0) as f32);
    }
    /// How fast it gets there (milliseconds)
    pub fn set(&mut self, milliseconds: f32) {
        let ms = within(milliseconds, 0.0, 60_000.0);
        (self.pull, self.fall) = (pull(ms, self.rate), ms * 0.001);
    }
    /// Sets the goal. The first call after `reset()` arrives there at once
    pub fn to(&mut self, goal: f32) {
        let goal = f64::from(goal);
        self.goal = goal;
        if self.fresh {
            (self.now, self.fresh) = (goal, false);
        }
    }
    /// Advances by 1 sample and returns the value now
    #[inline]
    #[expect(clippy::should_implement_trait, reason = "called the same way as the other parts. It has no end")]
    pub fn next(&mut self) -> f32 {
        self.now += (self.goal - self.now) * self.pull;
        self.now as f32
    }
}
impl Part for Smooth {
    fn reset(&mut self) {
        (self.now, self.goal, self.fresh) = (0.0, 0.0, true);
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        MEMORY * self.fall
    }
}

/// Never lets a single sample past the level you set. It looks at the sound ahead and lowers it smoothly before it would go over
#[derive(Default)]
pub struct Limiter {
    rate: f64,
    ceiling: f32,
    down: f64,
    fall: f64,
    ahead: usize, // samples to look ahead. The same as the latency
    line: Buffer<[f32; MAX_CHANNELS]>,
    lows: Buffer<[u64; 2]>, // the candidates in the range it looks at, from the lowest up (time, gain)
    first: usize,
    count: usize,
    box_line: Buffer<u32>,
    sum: u64,
    at: u64,
    eased: f64,
    now: f32,
}
const ONE: f64 = (1_u32 << 30) as f64;
impl Limiter {
    /// Call before the sound starts. Looks ahead by `look_ahead` (milliseconds). That much becomes latency. While the recording switch is on, it is 0
    pub fn prepare(&mut self, s: &Setup, look_ahead: f32) {
        let ahead = if s.live { 0.0 } else { within(look_ahead, 0.0, 100.0) };
        self.rate = s.rate;
        self.ahead = (ahead * 0.001 * s.rate).round() as usize;
        self.line = s.buffer(self.ahead + 1);
        self.lows = s.buffer(self.ahead + 1);
        self.box_line = s.buffer(self.ahead + 1);
        self.set(-0.3, 100.0);
        self.reset();
    }
    /// The level never to pass (dB), and how fast it goes back (milliseconds)
    pub fn set(&mut self, ceiling: f32, release: f32) {
        self.ceiling = gain(within(ceiling, -60.0, 24.0) as f32);
        let release = within(release, 0.1, 60_000.0);
        (self.down, self.fall) = (pull(release, self.rate), release * 0.001);
    }
    /// Advances by 1 sample. Left and right are multiplied by the same gain. Returns the sound of `latency()` samples ago
    #[inline]
    pub fn next(&mut self, x: [f32; MAX_CHANNELS]) -> [f32; MAX_CHANNELS] {
        let long = self.ahead + 1;
        if self.line.len() != long {
            return x; // before prepare()
        }
        let peak = x[0].abs().max(x[1].abs());
        let need = if peak > self.ceiling { f64::from(self.ceiling) / f64::from(peak) } else { 1.0 };
        // The lowest gain in the range it looks at
        let (now, need) = (self.at, (need * ONE) as u64);
        while self.count > 0 && self.lows[(self.first + self.count - 1) % long][1] >= need {
            self.count -= 1;
        }
        if self.count > 0 && now - self.lows[self.first][0] >= long as u64 {
            (self.first, self.count) = ((self.first + 1) % long, self.count - 1);
        }
        self.lows[(self.first + self.count) % long] = [now, need];
        self.count += 1;
        let low = f64::from(self.lows[self.first][1] as u32);
        // It goes down at once and comes back slowly. Then an average of the same length rounds the corners. Everything in the average is a gain that does not go over
        self.eased = if low < self.eased { low } else { self.eased + (low - self.eased) * self.down };
        let place = (now % long as u64) as usize;
        let eased = self.eased as u32;
        self.sum = self.sum + u64::from(eased) - u64::from(self.box_line[place]);
        self.box_line[place] = eased;
        self.now = (self.sum as f64 / (long as f64 * ONE)) as f32;
        self.line[place] = x;
        self.at = now + 1;
        let old = self.line[(place + 1) % long];
        old.map(|x| (x * self.now).clamp(-self.ceiling, self.ceiling)) // only for the rounding of the multiplication
    }
    /// By how many dB it is lowering now
    pub fn reduction(&self) -> f32 {
        -self.now.max(1e-6).ln() * DB
    }
}
impl Part for Limiter {
    fn reset(&mut self) {
        self.line.fill([0.0; MAX_CHANNELS]);
        self.box_line.fill(ONE as u32);
        (self.first, self.count, self.at, self.eased, self.now) = (0, 0, 0, ONE, 1.0);
        self.sum = self.box_line.len() as u64 * ONE as u64;
    }
    fn latency(&self) -> usize {
        self.ahead
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        MEMORY * self.fall + 2.0 * self.ahead as f64 / self.rate.max(1.0) + 0.001
    }
}
