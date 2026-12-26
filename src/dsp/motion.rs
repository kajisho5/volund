//! Movement and random numbers. They depend on the position in the song, so the same place is the same wherever playback starts

use super::{FIRST_RATE, MEMORY, Moving, Part, TAIL, within};
use crate::effect::{Context, GRID, MAX_CHANNELS, Setup};
use std::f64::consts::PI;

/// How far a movement has turned. 1 is one turn, and it keeps counting from the start of the song.
///
/// While the speed is moving, it goes on from where it is. Once the speed settles, it moves in a short time to the place decided by the song position.
/// So with a settled speed only 0.2 seconds need to be remembered. While the speed moves, everything since the movement began
#[derive(Clone, Debug)]
pub(super) struct Turn {
    at: [f64; MAX_CHANNELS],
    goal: [f64; MAX_CHANNELS], // the place decided by the song position
    head: f64,                 // goal at the start of the cell
    step: f64,
    still: f64, // seconds since the speed settled
    moving: Moving,
    mix: [f64; MAX_CHANNELS], // how far it has moved from at to goal
    mix_step: f64,
    fresh: bool,
}
impl Default for Turn {
    fn default() -> Self {
        Turn { at: [0.0; MAX_CHANNELS], goal: [0.0; MAX_CHANNELS], head: 0.0, step: 0.0, still: 0.0, moving: Moving::default(), mix: [0.0; MAX_CHANNELS], mix_step: 0.0, fresh: true }
    }
}
const SETTLE: f64 = 0.1; // seconds. If the speed has not moved for this long, it counts as settled
const MOVE: f64 = 0.05; // seconds. The time taken to move over

/// How far it has turned at one sample. There are two while it moves over
#[derive(Clone, Copy)]
pub(super) struct Look {
    at: f64,
    goal: f64,
    mix: f64,
}
impl Look {
    /// How far it has turned, before moving over
    #[inline]
    pub(super) fn now(self) -> f64 {
        self.at
    }
    /// How far it has turned now, and in the place it moves to
    pub(super) fn places(self) -> (f64, f64) {
        (self.at, self.goal)
    }
    /// Mixes the two by how far it has moved over
    #[inline]
    pub(super) fn between(self, now: f64, goal: f64) -> f64 {
        now + (goal - now) * self.mix
    }
    #[inline]
    pub(super) fn of(self, wave: impl Fn(f64) -> f64) -> f64 {
        let now = wave(self.at);
        if self.mix > 0.0 { now + (wave(self.goal) - now) * self.mix } else { now }
    }
}

impl Turn {
    const MEMORY: f64 = 0.2;
    /// Seconds back to the oldest time that decides where it is now
    pub(super) fn memory(&self, rate: f64) -> f64 {
        Self::MEMORY + self.moving.seconds(rate)
    }

    /// Once at the start of a cell. `goal` is the place decided by the song position, `step` is how far it goes in 1 sample
    pub(super) fn head(&mut self, goal: f64, step: f64, rate: f64) {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-5;
        let grid = GRID as f64;
        if self.fresh || near(self.at[0], goal) {
            (self.fresh, self.still, self.at) = (false, 0.0, [goal; MAX_CHANNELS]);
        } else if near(self.head + self.step * grid, goal) && self.step == step {
            self.still += grid / rate;
            if self.still >= SETTLE + MOVE {
                (self.still, self.at) = (0.0, [goal; MAX_CHANNELS]);
            }
        } else {
            self.still = 0.0;
        }
        self.moving.note(self.at[0] != goal);
        (self.goal, self.head, self.step) = ([goal; MAX_CHANNELS], goal, step);
        let [now, then] = [0.0, grid / rate].map(|on| ((self.still + on - SETTLE) / MOVE).clamp(0.0, 1.0));
        (self.mix, self.mix_step) = ([now; MAX_CHANNELS], (then - now) / grid);
    }
    /// Advances by 1 sample
    #[inline]
    pub(super) fn next(&mut self, c: usize) -> Look {
        let look = Look { at: self.at[c], goal: self.goal[c], mix: self.mix[c] };
        self.at[c] += self.step;
        self.goal[c] += self.step;
        self.mix[c] += self.mix_step;
        look
    }
    /// How far it has turned at the start and at the end of this cell
    pub(super) fn ends(&self) -> [Look; 2] {
        [0.0, GRID as f64].map(|on| Look { at: self.at[0] + self.step * on, goal: self.goal[0] + self.step * on, mix: self.mix[0] + self.mix_step * on })
    }
    /// How far it goes in 1 sample
    pub(super) fn step(&self) -> f64 {
        self.step
    }
    /// `hz` turns per second
    pub(super) fn run(&mut self, cx: &Context, hz: f64, rate: f64) {
        let step = hz / rate;
        self.head(cx.grid() as f64 * GRID as f64 * step, step, rate);
    }
}

/// The shape of a movement
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wave {
    /// A smooth wave
    #[default]
    Sine,
    /// Straight up, then straight down
    Triangle,
    /// Straight up, then back at once
    Rise,
    /// Up at once, then straight down
    Fall,
    /// Only up and down
    Square,
    /// Jumps to a random height every turn
    Steps,
    /// Moves smoothly between random heights
    Drift,
}
impl Wave {
    /// The value at `turn` turns. −1 to 1
    #[inline]
    fn at(self, turn: f64) -> f64 {
        let whole = turn.floor();
        let x = turn - whole;
        let random = |n: f64| unit(scatter(n as i64 as u64 ^ 0x5EED));
        match self {
            Wave::Sine => (x * 2.0 * PI).sin(),
            Wave::Triangle => 1.0 - 4.0 * ((x + 0.75) % 1.0 - 0.5).abs(),
            Wave::Rise => 2.0 * x - 1.0,
            Wave::Fall => 1.0 - 2.0 * x,
            Wave::Square => if x < 0.5 { 1.0 } else { -1.0 },
            Wave::Steps => random(whole),
            Wave::Drift => {
                let (a, b) = (random(whole), random(whole + 1.0));
                a + (b - a) * (x * x * (3.0 - 2.0 * x))
            }
        }
    }
}

/// A slow movement (LFO). Moves a knob or the sound over time
#[derive(Clone, Debug)]
pub struct Lfo {
    /// The shape of the movement
    pub wave: Wave,
    /// How far right runs ahead of left. 0.25 is a quarter turn
    pub spread: f32,
    turn: Turn,
    rate: f64,
}
impl Default for Lfo {
    fn default() -> Self {
        Lfo { wave: Wave::Sine, spread: 0.0, turn: Turn::default(), rate: FIRST_RATE }
    }
}
impl Lfo {
    /// Makes one with the given shape
    pub fn new(wave: Wave) -> Self {
        Lfo { wave, ..Lfo::default() }
    }
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// Moves at `hz` turns per second. Call it in `control()` every time
    pub fn run(&mut self, cx: &Context, hz: f32) {
        self.turn.run(cx, within(hz, 0.0, 1000.0), self.rate);
    }
    /// Moves along with the beats of the song, one turn every `beats` beats. Call it in `control()` every time. If the tempo is not known, it is taken as 120
    pub fn run_beats(&mut self, cx: &Context, beats: f32) {
        let (t, beats) = (cx.transport(), within(beats, 1.0 / 64.0, 4096.0));
        let step = if t.tempo > 0.0 { t.tempo } else { 120.0 } / 60.0 / self.rate / beats;
        // drop the tiny jitter in the fraction of the beat
        let goal = if t.playing && t.tempo > 0.0 { (t.beat * 1_048_576.0).round() / 1_048_576.0 / beats } else { cx.grid() as f64 * GRID as f64 * step };
        self.turn.head(goal, step, self.rate);
    }
    /// Advances by 1 sample. −1 to 1
    #[inline]
    pub fn next(&mut self, c: usize) -> f32 {
        let (wave, ahead) = (self.wave, f64::from(self.spread) * c as f64);
        self.turn.next(c).of(|turn| wave.at(turn + ahead)) as f32
    }
}
impl Part for Lfo {
    fn reset(&mut self) {
        self.turn = Turn::default();
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        self.turn.memory(self.rate)
    }
}

/// Turns a number into another one that looks random
#[inline]
fn scatter(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}
/// −1 to 1
#[inline]
fn unit(x: u64) -> f64 {
    (x >> 11) as f64 * (2.0 / (1_u64 << 53) as f64) - 1.0
}

/// Random numbers. They depend on the position in the song, so the same place always gives the same value
#[derive(Clone, Debug)]
pub struct Random {
    seed: u64,
    state: [u64; MAX_CHANNELS],
}
impl Default for Random {
    fn default() -> Self {
        Random { seed: 0, state: Random::start(0, 0) }
    }
}
impl Random {
    /// A different `seed` gives a different sequence
    pub fn new(seed: u32) -> Self {
        let seed = scatter(seed.into());
        Random { seed, state: Random::start(seed, 0) }
    }
    fn start(seed: u64, grid: i64) -> [u64; MAX_CHANNELS] {
        let start = scatter(seed ^ grid as u64);
        [start, scatter(start ^ 1)]
    }
    /// Lines up with the song position. Call it in `control()` every time. Where there is no song, such as in the design of an
    /// [`Impulse`](crate::dsp::Impulse), leave it out: then it is the same row every time
    pub fn follow(&mut self, cx: &Context) {
        self.state = Random::start(self.seed, cx.grid());
    }
    /// The next value. −1 to 1. Left and right are different sequences
    #[inline]
    pub fn next(&mut self, c: usize) -> f32 {
        self.state[c] = self.state[c].wrapping_add(0x9E37_79B9_7F4A_7C15);
        unit(scatter(self.state[c])) as f32
    }
}
impl Part for Random {
    fn reset(&mut self) {
        self.state = Random::start(self.seed, 0);
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        0.0
    }
}

/// Noise. It depends on the position in the song, so it sounds the same however often you bounce
#[derive(Clone, Debug, Default)]
pub struct Noise {
    random: Random,
    pull: [f64; STEPS],
    gain: [f64; STEPS],
    z: [[f64; STEPS]; MAX_CHANNELS],
}
const STEPS: usize = 8;
const LOWEST: f64 = 4.0; // Hz
impl Noise {
    /// A different `seed` gives different noise
    pub fn new(seed: u32) -> Self {
        Noise { random: Random::new(seed), ..Noise::default() }
    }
    /// Call before the sound starts
    pub fn prepare(&mut self, s: &Setup) {
        for (i, (pull, gain)) in self.pull.iter_mut().zip(&mut self.gain).enumerate() {
            let hz = LOWEST * 4.0_f64.powi(i as i32);
            *pull = 1.0 - (-2.0 * PI * hz / s.rate).exp();
            *gain = (s.rate / hz).sqrt() * 0.05; // a row in which the strength is a quarter each time the frequency is 4 times higher
        }
    }
    /// Lines up with the song position. Call it in `control()` every time
    pub fn follow(&mut self, cx: &Context) {
        self.random.follow(cx);
    }
    /// The same strength at every frequency (white). −1 to 1
    #[inline]
    pub fn white(&mut self, c: usize) -> f32 {
        self.random.next(c)
    }
    /// The same strength in every octave (pink). To the ear, high and low sound are about equally loud
    #[inline]
    pub fn pink(&mut self, c: usize) -> f32 {
        let x = f64::from(self.random.next(c));
        let mut sum = 0.0;
        for ((z, pull), gain) in self.z[c].iter_mut().zip(&self.pull).zip(&self.gain) {
            *z += (x - *z) * pull;
            sum += *z * gain;
        }
        sum as f32
    }
}
impl Part for Noise {
    fn reset(&mut self) {
        self.random.reset();
        self.z = [[0.0; STEPS]; MAX_CHANNELS];
    }
    fn tail(&self) -> f64 {
        TAIL / (2.0 * PI * LOWEST)
    }
    fn memory(&self) -> f64 {
        MEMORY / (2.0 * PI * LOWEST)
    }
}
