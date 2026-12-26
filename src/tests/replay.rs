//! From the second time on, nothing is computed (docs/spec.md 8.3).
//! Has one that always computes and one that returns the remembered sound do the same things, and compares the sound

use super::*;
use crate::dsp::{Echo, Part};
use crate::formats::{REPLAY_SWITCH, ReplaySwitch};
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io, Place};
use crate::runtime::inspect::{INSPECTOR, Inspector};
use crate::runtime::replay::{Plan, Replay, Use, WORTH};
use std::cell::RefCell;
use std::f64::consts::TAU;
use std::ffi::CString;
use std::sync::LazyLock;
use std::time::Duration;

const RATE: f64 = 48000.0;
static KEEP: PluginInfo = PluginInfo { replay: true, ..info(false) };
static KEEP_SIDE: PluginInfo = PluginInfo { replay: true, ..info(true) };

/// Settings with which the sound of the product comes out as it is
fn defaults() -> Vec<f64> {
    let zero_db = |p: &ParamInfo| if p.unit == "dB" { p.to_host(0.0) } else { 0.5 };
    let mut values: Vec<_> = INFO.params.iter().map(|p| if p.steps.is_empty() { zero_db(p) } else { 0.0 }).collect();
    values[MIX as usize - 1] = 1.0;
    values
}

// ---- Products ----------------------------------------------------------------

thread_local! { static CALLS: Cell<usize> = const { Cell::new(0) }; } // how many grid cells the product was called for (one that was cut short counts as 1 too)

/// A reverb whose brightness a knob changes. It repeats every EVERY samples. With 83, the audio state lasts about 30 ms
#[derive(Default)]
struct Room<const EVERY: usize = 83> {
    line: [Buffer<f32>; 2],
    dull: [f32; 2],
    bright: f32,
    back: f32,
    at: usize,
    rate: f64,
}
impl<const EVERY: usize> Effect for Room<EVERY> {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.line = [0; 2].map(|_| s.buffer(EVERY));
        self.rate = s.rate;
    }
    fn reset(&mut self) {
        self.line.iter_mut().for_each(|line| line.fill(0.0));
        self.dull = [0.0; 2];
        self.at = 0;
    }
    fn control(&mut self, p: &Params, _: &Context) {
        self.bright = 0.4 + 0.6 * p.level.now();
        self.back = if p.mode == Mode::B { -0.4 } else { 0.4 };
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        CALLS.set(CALLS.get() + 1);
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                let old = &mut self.line[c][self.at];
                self.dull[c] += self.bright * (*old - self.dull[c]);
                *old = (x[i] * p.gain.gain(i) + self.back * self.dull[c]).tanh();
                y[i] = *old;
            }
            self.at = (self.at + 1) % EVERY;
        }
    }
    fn tail(&self, p: &Params) -> f64 {
        self.memory(p)
    }
    fn memory(&self, _: &Params) -> f64 {
        18.0 * EVERY as f64 / self.rate // 8 dB each time round. 143 dB in 18
    }
}

/// What is added to the reverb
trait Twist: Default + Send + 'static {
    const TIMES: usize = 1; // how many times the same computation is done
    const LATENCY: usize = 0;
    const MEMORY: Option<f64> = None;
    fn prepare(&mut self, _: &Setup) {}
    fn reset(&mut self) {}
    fn control(&mut self, _: &Params, _: &Context) {}
    /// The sound of the reverb is already in b.output()
    fn process(&mut self, _: &Params, _: &mut Block) {}
}
#[derive(Default)]
struct With<T, const EVERY: usize = 83>(Room<EVERY>, T);
impl<T: Twist, const EVERY: usize> Effect for With<T, EVERY> {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.0.prepare(p, s);
        self.1.prepare(s);
    }
    fn reset(&mut self) {
        self.0.reset();
        self.1.reset();
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        self.0.control(p, cx);
        self.1.control(p, cx);
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        (0..T::TIMES).for_each(|_| self.0.process(p, b));
        self.1.process(p, b);
    }
    fn latency(&self, _: &Params) -> usize {
        T::LATENCY
    }
    fn tail(&self, p: &Params) -> f64 {
        self.memory(p)
    }
    fn memory(&self, p: &Params) -> f64 {
        T::MEMORY.unwrap_or_else(|| self.0.memory(p))
    }
}

/// A delay whose length a knob changes. Old sound is kept even while the delay is short
#[derive(Default)]
struct Tape {
    line: [Buffer<f32>; 2],
    bright: f32,
    every: usize,
    at: usize,
    rate: f64,
}
impl Tape {
    const LONG: usize = 1000;
}
impl Effect for Tape {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.line = [0; 2].map(|_| s.buffer(Self::LONG));
        self.rate = s.rate;
        self.every = if p.mode == Mode::B { 700 } else { 83 };
    }
    fn reset(&mut self) {
        self.line.iter_mut().for_each(|line| line.fill(0.0));
        self.at = 0;
    }
    fn control(&mut self, p: &Params, _: &Context) {
        self.bright = 0.4 + 0.6 * p.level.now();
        self.every = if p.mode == Mode::B { 700 } else { 83 };
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        CALLS.set(CALLS.get() + 1);
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                self.line[c][self.at] = x[i] * p.gain.gain(i);
                y[i] = self.line[c][self.at] + self.bright * self.line[c][(self.at + Self::LONG - self.every) % Self::LONG];
            }
            self.at = (self.at + 1) % Self::LONG;
        }
    }
    fn tail(&self, p: &Params) -> f64 {
        self.memory(p)
    }
    fn memory(&self, _: &Params) -> f64 {
        self.every as f64 / self.rate
    }
}

/// Comes out 700 samples late
#[derive(Default)]
struct Later {
    wait: [Buffer<f32>; 2],
    next: usize,
}
impl Twist for Later {
    const LATENCY: usize = 700;
    fn prepare(&mut self, s: &Setup) {
        self.wait = [0; 2].map(|_| s.buffer(Self::LATENCY));
    }
    fn reset(&mut self) {
        self.wait.iter_mut().for_each(|wait| wait.fill(0.0));
        self.next = 0;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                std::mem::swap(&mut b.output(c)[i], &mut self.wait[c][self.next]);
            }
            self.next = (self.next + 1) % Self::LATENCY;
        }
    }
}

/// Gets quieter when the side-chain sounds
#[derive(Default)]
struct Ducked {
    key: f32,
}
impl Twist for Ducked {
    fn reset(&mut self) {
        self.key = 0.0;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let now = [0, 1].iter().filter_map(|c| b.side(*c)).map(|side| side[i].abs()).sum::<f32>();
            self.key += if now > self.key { 0.2 } else { 0.02 } * (now - self.key);
            for c in 0..b.channels() {
                b.output(c)[i] /= 1.0 + 4.0 * self.key;
            }
        }
    }
}

/// Changes the volume, cell by cell
fn turn(volume: f32, b: &mut Block) {
    for c in 0..b.channels() {
        b.output(c).iter_mut().for_each(|y| *y *= volume);
    }
}

/// Sways with the beat of the song
#[derive(Default)]
struct Swung(f32);
impl Twist for Swung {
    fn control(&mut self, _: &Params, cx: &Context) {
        let t = cx.transport();
        self.0 = if t.playing { 0.6 + 0.4 * (TAU * t.beat).sin() as f32 } else { 1.0 };
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        turn(self.0, b);
    }
}

/// The sound changes with the tempo of the song
#[derive(Default)]
struct Synced(f32);
impl Twist for Synced {
    fn control(&mut self, _: &Params, cx: &Context) {
        self.0 = if cx.transport().tempo > 100.0 { 1.0 } else { 0.5 };
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        turn(self.0, b);
    }
}

/// Sways no matter what the input is
#[derive(Default)]
struct Wobble(f64);
impl Twist for Wobble {
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            self.0 += 0.0002;
            for c in 0..b.channels() {
                b.output(c)[i] *= (1.0 + 0.3 * self.0.sin()) as f32;
            }
        }
    }
}

/// Answers a memory() shorter than the audio state really lasts
#[derive(Default)]
struct Liar;
impl Twist for Liar {
    const MEMORY: Option<f64> = Some(0.0005);
}

/// Moves a knob by itself
#[derive(Default)]
struct Writer(usize);
impl Twist for Writer {
    fn process(&mut self, p: &Params, b: &mut Block) {
        self.0 += 1;
        if self.0 == 300 {
            b.write(&p.level, 0.25);
        }
    }
}

/// Puts out a broken value now and then
#[derive(Default)]
struct Broken;
impl Twist for Broken {
    fn process(&mut self, _: &Params, b: &mut Block) {
        if b.input(0)[0] > 0.39 {
            b.output(0)[0] = f32::NAN;
        }
    }
}

/// A heavy product that repeats each computation 40 times
#[derive(Default)]
struct Heavy;
impl Twist for Heavy {
    const TIMES: usize = 40;
}

// ---- The engine --------------------------------------------------------------

fn always() -> Plan {
    Plan { usage: Use::Always, pace: 24, direct: true, ..Plan::default() }
}
fn never() -> Plan {
    Plan { usage: Use::Never, ..Plan::default() }
}

struct Deck {
    engine: Engine,
    calls: usize,
}
impl Deck {
    fn new<E: Effect>(plan: Plan, info: &'static PluginInfo) -> Self {
        let mut engine = Engine::new(info, make::<E>());
        engine.plan(plan);
        engine.prepare(RATE, 2, false, &defaults()).unwrap();
        Deck { engine, calls: 0 }
    }
    fn spared(&self) -> u64 {
        self.engine.replay().map_or(0, Replay::spared)
    }
    fn is_working(&self) -> bool {
        self.engine.replay().is_some_and(Replay::is_working)
    }
    fn run(&mut self, place: &Place, input: [&[f32]; 2], side: Option<[&[f32]; 2]>, mut out: [&mut [f32]; 2]) {
        let frames = input[0].len();
        let (input, side) = (input.map(<[f32]>::as_ptr), side.map(|x| x.map(<[f32]>::as_ptr)));
        let out = out.each_mut().map(|x| x.as_mut_ptr());
        // SAFETY: each of them has `frames` values and does not move until this function ends
        let io = unsafe { Io::new(&input, side.as_ref().map_or(&[], |x| &x[..]), &out) };
        CALLS.set(0);
        self.engine.place(place);
        self.engine.begin_block(frames);
        let mut at = 0;
        while at < frames {
            at = self.engine.run(&io, at, frames);
            while self.engine.next_write().is_some() {}
        }
        self.calls += CALLS.take();
    }
    /// Plays from the start of the song, 128 at a time
    fn play(&mut self, tempo: f64, input: &Audio, out: &mut Audio) {
        for at in (0..input.len()).step_by(128) {
            let range = at..input.len().min(at + 128);
            let transport = Transport { playing: true, tempo, beat: at as f64 / 24000.0, ..Transport::default() };
            let part = |c: usize| &input.0[c][range.clone()];
            self.run(&Place { transport, sample: Some(at as i64), has_bar: false }, [part(0), part(1)], None, out.0.each_mut().map(|x| &mut x[range.clone()]));
        }
    }
}

/// A song. The position decides the sound, so it is the same however often it is played. Another take is another performance. Each one goes round in 1 second
fn song(at: i64, frames: usize, take: usize) -> Audio {
    static TAKES: LazyLock<[Audio; 4]> = LazyLock::new(|| {
        [0, 1, 2, 3].map(|take| {
            Audio::make(48000, |c, i| {
                let t = i as f64 / RATE;
                let tone = (TAU * (180 + 40 * c + 25 * take) as f64 * t).sin() * (-(t % 0.25) * 12.0).exp();
                0.4 * tone + 0.05 * (TAU * 3000.0 * t).sin()
            })
        })
    });
    Audio(TAKES[take].0.each_ref().map(|x| (0..frames).map(|i| x[(at as usize + i) % 48000]).collect()))
}

/// Has two of them do the same thing and compares the sound
struct Pair {
    calc: Deck,
    keep: Deck,
    forks: Vec<i64>, // where the input or a knob was changed before. The next time through, expecting it to go on as before can be wrong there
    turned: bool,
    take: Option<usize>,
    key: Option<usize>, // the take that goes into the side-chain
    tempo: f64,
    total: i64,
    changed: i64,
    worst: f64, // the largest difference, leaving out the time right after a change, and where it was
    worst_at: i64,
    all: f64, // the difference, the time right after a change included
}
impl Pair {
    const GRACE: i64 = 1200; // 25 ms: 20 ms until it has moved over, and 5 ms that stay in the reverb

    fn new<E: Effect>(plan: Plan) -> Self {
        Self::of::<E>(plan, &KEEP)
    }
    fn of<E: Effect>(plan: Plan, info: &'static PluginInfo) -> Self {
        Pair {
            calc: Deck::new::<E>(never(), info), keep: Deck::new::<E>(plan, info), forks: Vec::new(), turned: false, take: Some(0), key: None,
            tempo: 120.0, total: 0, changed: -100_000, worst: 0.0, worst_at: -1, all: 0.0,
        }
    }

    /// Plays `frames` samples of the song from `at`, `block` at a time
    fn play(&mut self, at: i64, frames: usize, block: usize) {
        self.play_take(at, frames, block, 0);
    }
    fn play_take(&mut self, at: i64, frames: usize, block: usize, take: usize) {
        for done in (0..frames).step_by(block) {
            self.step(at + done as i64, block.min(frames - done), Some(take), true);
        }
    }
    fn stopped(&mut self, frames: usize, block: usize) {
        for done in (0..frames).step_by(block) {
            self.step(0, block.min(frames - done), None, false);
        }
    }
    fn set(&mut self, param: u32, x: f64) {
        self.move_to(param, x);
        self.turn();
    }
    fn move_to(&mut self, param: u32, x: f64) {
        self.calc.engine.set(param as usize - 1, x);
        self.keep.engine.set(param as usize - 1, x);
    }
    /// The host sent it as a line
    fn line(&mut self, param: u32, from: f64, to: f64, samples: f64) {
        for deck in [&mut self.calc, &mut self.keep] {
            deck.engine.along(param as usize - 1, to - from, samples);
        }
        self.move_to(param, to);
    }
    /// Did something other than before
    fn turn(&mut self) {
        self.note();
        self.turned = true;
    }
    fn note(&mut self) {
        self.changed = self.total;
    }

    fn step(&mut self, at: i64, frames: usize, take: Option<usize>, playing: bool) {
        if playing {
            if self.turned || take != self.take {
                self.forks.push(at);
            }
            (self.turned, self.take) = (false, take);
            for fork in &self.forks {
                if (at..at + frames as i64).contains(fork) {
                    self.changed = self.changed.max(self.total + fork - at);
                }
            }
        }
        let part = |which| if take.is_some() { song(at, frames, which) } else { Audio::new(frames) };
        let (input, side) = (part(take.unwrap_or(0)), self.key.map(part));
        fn slices(x: &Audio) -> [&[f32]; 2] {
            x.0.each_ref().map(|x| &x[..])
        }
        let transport = Transport { playing, tempo: self.tempo, beat: at as f64 / RATE * self.tempo / 60.0, ..Transport::default() };
        let place = Place { transport, sample: Some(at), has_bar: false };
        let [a, b] = [&mut self.calc, &mut self.keep].map(|deck| {
            let mut out = Audio::new(frames);
            deck.run(&place, slices(&input), side.as_ref().map(slices), out.0.each_mut().map(|x| &mut x[..]));
            out
        });
        for i in 0..frames {
            let d = [0, 1].map(|c| f64::from((a.0[c][i] - b.0[c][i]).abs())).into_iter().fold(0.0, f64::max);
            self.all = self.all.max(d);
            if self.total - self.changed > Self::GRACE && d > self.worst {
                (self.worst, self.worst_at) = (d, self.total);
            }
            self.total += 1;
        }
    }
    fn worst_db(&self) -> f64 {
        20.0 * (self.worst + 1e-12).log10()
    }
    fn all_db(&self) -> f64 {
        20.0 * (self.all + 1e-12).log10()
    }
}

// ---- Tests -------------------------------------------------------------------

#[test]
fn replay_second_pass_barely_computes_and_is_bit_identical() {
    let mut t = Pair::new::<Room>(always());
    for pass in 0..3 {
        t.stopped(9600, 256);
        (t.keep.calls, t.all) = (0, 0.0);
        t.play(1010, 80128, 256);
        assert_eq!(t.all, 0.0, "pass {pass}");
        t.play(1010 + 80128, 15872, 256); // just before the remembered sound ends, it catches up so that it can compute what follows
        assert!(t.all_db() < -140.0, "pass {pass}: {} dB", t.all_db());
        if pass == 0 {
            assert!(t.keep.calls >= 3000);
        } else {
            assert!(t.keep.calls < 200, "computed as many as {} cells", t.keep.calls); // the 8 cells at the beginning, and the part that catches up before the end
        }
    }
    assert!(t.keep.spared() > 5900);
}

#[test]
fn replay_loop_computes_nothing_from_the_third_round_on() {
    for block in [64, 100, 480, 1024] {
        for (from, length) in [(48000, 48000), (1010, 50001), (77, 12345)] {
            let mut t = Pair::new::<Room>(always());
            t.play(from, length, block);
            t.note();
            t.play(from, length, block);
            t.keep.calls = 0;
            (0..3).for_each(|_| t.play(from, length, block));
            assert_eq!(t.keep.calls, 0, "{length} samples, {block} at a time");
            assert!(t.worst_db() < -120.0, "{length} samples, {block} at a time: {} dB", t.worst_db());
        }
    }
}

#[test]
fn replay_leaving_a_loop_straight_ahead_has_no_break() {
    for length in [48000, 50001, 12345] {
        let mut t = Pair::new::<Room>(always());
        for _ in 0..2 {
            t.play(1010, length, 128);
            t.note();
        }
        (0..3).for_each(|_| t.play(1010, length, 128));
        t.keep.calls = 0;
        t.play(1010, length, 128);
        assert_eq!(t.keep.calls, 0);
        t.play(1010 + length as i64, 20000, 128);
        assert!(t.worst_db() < -120.0, "{length} samples: {} dB", t.worst_db());
    }
}

#[test]
fn replay_computes_again_before_remembered_sound_runs_out() {
    for more in [64, 77, 320] {
        let mut t = Pair::new::<Room>(Plan { pace: 12, ..always() });
        let mut pass = |to: usize| {
            t.play(0, to, 128);
            t.note();
            t.play(24000, 8000, 128);
            t.note();
        };
        pass(12000 + more); // beyond 12000, it remembers only this far
        (0..6).for_each(|_| pass(12000));
        t.play(0, 16000, 128);
        assert!(t.keep.spared() > 1000);
        assert!(t.worst_db() < -110.0, "{more}: at sample {}, {} dB", t.worst_at, t.worst_db());
    }
}

#[test]
fn replay_that_fails_right_away_goes_on_from_the_paused_product() {
    // Computing again takes 28 cells. Only 10 cells after moving over, computing onward is faster, and leaves no trace of the earlier sound either
    let mut t = Pair::new::<Room>(always());
    t.play(0, 48000, 32);
    t.keep.calls = 0;
    let mut at = 0;
    while t.keep.spared() < 10 {
        t.play(at, 32, 32); // 10 cells of remembered sound
        at += 32;
    }
    let before = t.keep.calls;
    t.set(LEVEL, 0.9);
    t.play(at, 32, 32);
    assert!(t.keep.calls - before <= 11, "{}", t.keep.calls - before); // the 10 cells that were left out, and the current one
    t.play(at + 32, 256, 32);
    t.all = 0.0;
    t.play(at + 288, 9600, 32); // after the crossfade (5 ms), not a single bit differs
    assert_eq!(t.all, 0.0);
}

#[test]
fn replay_knob_moves_to_new_sound_in_20ms_and_is_learned_again() {
    let mut t = Pair::new::<Room>(always());
    (0..3).for_each(|_| t.play(0, 48000, 128));
    t.play(0, 20000, 128);
    t.set(LEVEL, 0.9);
    t.play(20000, 28000, 128);
    assert!(t.worst_db() < -120.0);
    assert!(t.all_db() < 0.0);
    t.keep.calls = 0;
    (0..3).for_each(|_| t.play(0, 48000, 128));
    assert!(t.worst_db() < -120.0);
    assert!(t.keep.calls < 2000);
    t.keep.calls = 0;
    t.play(0, 48000, 128);
    assert_eq!(t.keep.calls, 0);
}

#[test]
fn replay_changed_input_moves_to_the_new_sound_in_20ms() {
    let mut t = Pair::new::<Room>(always());
    (0..3).for_each(|_| t.play(0, 48000, 128));
    assert!(t.keep.spared() > 1000);
    t.play(0, 20000, 128);
    t.note();
    t.play_take(20000, 28000, 128, 1);
    t.note();
    t.play(0, 48000, 128);
    assert!(t.worst_db() < -120.0, "{} dB", t.worst_db());
}

#[test]
fn replay_remembers_places_with_automation_lines_too() {
    let mut t = Pair::new::<Room>(always());
    for pass in 0..5 {
        match pass {
            1 => t.note(),
            3 => t.keep.calls = 0,
            _ => {}
        }
        let mut before = 0.2;
        for at in (0..48000).step_by(480) {
            let now = 0.2 + 0.6 * (f64::from(at) / 9000.0).sin().abs();
            if at == 0 { t.set(LEVEL, now) } else { t.line(LEVEL, before, now, 480.0) }
            before = now;
            t.play(at.into(), 480, 480);
        }
    }
    assert_eq!(t.keep.calls, 0);
    assert!(t.worst_db() < -120.0, "{} dB", t.worst_db());
}

#[test]
fn replay_values_stay_right_when_catching_up_with_a_moving_knob() {
    for lines in [false, true] {
        let mut t = Pair::new::<Gain>(Plan { pace: 12, ..always() }); // a product with no audio state
        for pass in 0..4 {
            let mut before = 0.0;
            for k in 0..1500 {
                // A point or a line arrives for every single cell
                let x = f64::from(k);
                let now = 0.55 + 0.4 * (x * 0.011).sin() * (x * 0.0037 + 1.0).sin();
                if lines && k > 0 { t.line(GAIN, before, now, 32.0) } else { t.move_to(GAIN, now) }
                before = now;
                if k % 400 == 200 {
                    t.note();
                }
                t.play_take((k * 32).into(), 32, 32, if k % 400 >= 200 { pass } else { 0 }); // halfway, it changes to another sound
            }
        }
        assert!(t.keep.spared() > 700, "{}", t.keep.spared());
        assert!(t.worst_db() < -140.0, "{} dB", t.worst_db());
    }
}

/// Touches it at random. Returns how many cells came from the remembered sound
fn shake<E: Effect>(seed: u64, info: &'static PluginInfo) -> u64 {
    let mut dice = Dice(seed);
    let plan = Plan { pace: 12 + dice.below(40) as i64, reels: if dice.below(3) == 0 { 6 } else { 0 }, ..always() };
    let (mut t, mut at) = (Pair::of::<E>(plan, info), 0);
    for _ in 0..90 {
        let block = [32, 64, 128, 480, 37, 1024, 1 + dice.below(300)][dice.below(7)];
        if info.sidechain && dice.below(4) == 0 {
            t.key = [None, Some(0), Some(1)][dice.below(3)];
            t.turn();
        }
        if dice.below(8) == 0 {
            t.tempo = [120.0, 97.0][dice.below(2)];
            t.turn();
        }
        match dice.below(12) {
            0 => t.set(LEVEL, dice.unit()),
            1 => t.set(GAIN, 0.7 + 0.2 * dice.unit()),
            2 => t.set(MODE, dice.below(2) as f64),
            3 => {
                t.note();
                t.stopped(1 + dice.below(9000), block);
                t.note();
            }
            4 => {
                t.set(BYPASS, 1.0);
                t.play(at, 3000, block);
                at += 3000;
                t.set(BYPASS, 0.0);
            }
            5 => {
                t.note();
                at = dice.below(40000) as i64;
            }
            6 => {
                t.note();
                t.play_take(at, 2000 + dice.below(4000), block, 1);
                t.note();
            }
            _ => {
                // Repeats the same place several times
                let (from, length) = (dice.below(4) * 8000 + 5, 8000 + dice.below(2) * 4000);
                t.note();
                for _ in 0..4 {
                    t.play(from as i64, length, block);
                    t.note();
                }
                at = (from + length) as i64;
            }
        }
        let more = 1000 + dice.below(4000);
        t.play(at, more, block);
        at += more as i64;
    }
    let which = format!("{}, seed {seed}", std::any::type_name::<E>());
    assert!(t.worst_db() < -110.0, "{which}: the largest difference is at sample {}, {} dB", t.worst_at, t.worst_db());
    assert!(!t.keep.engine.replay().unwrap().is_misled(), "{which}");
    t.keep.spared()
}

#[test]
fn replay_touched_at_random_sounds_like_always_computing() {
    // For a long run, pass the first seed of the random numbers as SEED and how many as SEEDS
    let number = |name, default| std::env::var(name).map_or(default, |x| x.parse().unwrap());
    let (from, count) = (number("SEED", 1), number("SEEDS", 4));
    let mut spared = [0; 5];
    for seed in from..from + count {
        let now = [
            shake::<Room>(seed, &KEEP),
            shake::<Tape>(seed, &KEEP),
            shake::<With<Later>>(seed, &KEEP),
            shake::<With<Ducked>>(seed, &KEEP_SIDE),
            shake::<With<Swung>>(seed, &KEEP),
        ];
        spared.iter_mut().zip(now).for_each(|(all, now)| *all += now);
    }
    assert!(spared.iter().all(|x| *x > 4000 * count), "the remembered sound is not used much: {spared:?}");
}

#[test]
fn replay_is_not_used_when_stopped_or_without_a_position() {
    let (mut deck, input) = (Deck::new::<Room>(always(), &KEEP), Audio::noise(4096));
    for pass in 0..6 {
        let (mut out, [l, r]) = (Audio::new(4096), &input.0);
        let transport = Transport { playing: pass % 2 == 0, tempo: 120.0, ..Transport::default() };
        deck.run(&Place { transport, sample: None, has_bar: false }, [l, r], None, out.0.each_mut().map(|x| &mut x[..]));
    }
    assert_eq!(deck.spared(), 0);
}

#[test]
fn replay_is_not_used_unless_input_and_settings_decide_the_sound() {
    let mut t = Pair::new::<With<Wobble>>(always());
    (0..12).for_each(|_| t.play(0, 48000, 128));
    assert_eq!(t.keep.spared(), 0);
    assert_eq!(t.all, 0.0);
    assert!(!t.keep.is_working());
}

#[test]
fn replay_stops_once_it_notices_that_memory_is_too_short() {
    let mut t = Pair::new::<With<Liar, 830>>(always());
    (0..4).for_each(|_| t.play(0, 24000, 128));
    t.play(0, 12000, 128);
    t.set(LEVEL, 0.1);
    t.play(12000, 12000, 128);
    assert!(t.keep.engine.replay().unwrap().is_misled());
    assert!(!t.keep.is_working());
    t.play(0, 24000, 128);
    t.worst = 0.0; // until it notices, the sound may differ; that cannot be helped
    t.play(0, 48000, 128);
    assert!(t.worst_db() < -100.0, "{} dB", t.worst_db());
}

#[test]
fn replay_of_a_tempo_reader_is_computed_again_at_a_new_tempo() {
    let (mut deck, input) = (Deck::new::<With<Synced>>(always(), &KEEP), song(0, 24000, 0));
    let mut level = |tempo| {
        let mut out = Audio::new(input.len());
        deck.play(tempo, &input, &mut out);
        (out.level_db(4800..24000), deck.spared())
    };
    (0..4).for_each(|_| _ = level(120.0));
    let ((fast, spared), (slow, _)) = (level(120.0), level(90.0));
    assert!(spared > 1000);
    assert!((fast - slow - 6.0206).abs() < 0.007, "{fast} dB and {slow} dB");
}

#[test]
fn replay_is_not_used_for_products_that_move_their_own_knobs() {
    let mut t = Pair::new::<With<Writer>>(always());
    (0..4).for_each(|_| t.play(0, 24000, 128));
    assert!(!t.keep.is_working());
}

#[test]
fn replay_is_not_used_for_broken_values_which_are_still_silenced() {
    let mut t = Pair::new::<With<Broken>>(always());
    (0..3).for_each(|_| t.play(0, 24000, 128));
    assert!(t.calc.engine.take_faults() > 0);
    assert!(t.keep.engine.take_faults() > 0);
    assert!(!t.keep.is_working());
    assert_eq!(t.all, 0.0);
}

#[test]
fn replay_short_of_space_sounds_the_same_and_uses_what_fits() {
    let mut t = Pair::new::<Room>(Plan { reels: 5, ..always() }); // 5 reels. Enough for 0.43 seconds
    t.play(0, 48000, 128);
    t.note();
    t.play(0, 48000, 128);
    let before = t.keep.spared();
    (0..4).for_each(|_| t.play(0, 48000, 128));
    assert!(t.worst_db() < -120.0, "{} dB", t.worst_db());
    assert!(t.keep.spared() - before > 4 * 300, "{}", t.keep.spared() - before);
}

#[test]
fn replay_works_however_the_blocks_are_cut() {
    let mut t = Pair::new::<Room>(always());
    t.play(0, 48000, 128);
    t.note();
    t.play(0, 48000, 480);
    t.keep.calls = 0;
    for block in [37, 1, 1024, 333, 64] {
        t.play(0, 48000, block);
    }
    assert_eq!(t.keep.calls, 0);
    assert!(t.worst_db() < -120.0, "{} dB", t.worst_db());
}

#[test]
fn replay_is_used_for_heavy_products_only_and_not_in_a_bounce() {
    let light = Deck::new::<Gain>(never(), &KEEP).engine.weigh();
    if !cfg!(debug_assertions) {
        assert!(light < WORTH, "{light} seconds"); // without optimization, every product is many times slower
    }
    let when = |cost| Plan { cost, ..Plan::default() };
    assert!(Deck::new::<Gain>(when(light.min(WORTH * 0.99)), &KEEP).engine.replay().is_none());

    let cost = Deck::new::<With<Heavy>>(never(), &KEEP).engine.weigh();
    assert!(cost > WORTH, "{cost} seconds");
    let mut heavy = Deck::new::<With<Heavy>>(when(cost), &KEEP);
    assert!(heavy.engine.replay().is_some());
    heavy.engine.prepare(RATE, 2, true, &defaults()).unwrap();
    assert!(heavy.engine.replay().is_none());

    assert!(Deck::new::<With<Heavy>>(always(), &INFO).engine.replay().is_none()); // audio.replay = false
}

#[test]
fn replay_weighs_a_product_with_the_sidechain_connected() {
    for (info, connected) in [(&KEEP, false), (&KEEP_SIDE, true)] {
        Deck::new::<Key>(never(), info).engine.weigh();
        assert_eq!(CONNECTED.get(), connected);
    }
}

#[test]
fn replay_allocates_no_memory_on_the_audio_thread() {
    let mut deck = Deck::new::<Room>(Plan { usage: Use::Always, ..Plan::default() }, &KEEP);
    let (input, mut out, before) = (song(0, 24000, 0), Audio::new(24000), alloc::calls());
    for _ in 0..12 {
        std::thread::sleep(Duration::from_millis(60)); // the keeper gets the buffers ready
        let _guard = NoMemory::new();
        deck.play(120.0, &input, &mut out);
    }
    assert_eq!(alloc::calls(), before);
    assert!(deck.spared() >= 2000, "{}", deck.spared());
}

/// An echo that takes more than 5 seconds to die away
#[derive(Default)]
struct Canyon(Echo);
impl Effect for Canyon {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.0.prepare(s, 0.5);
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn control(&mut self, _: &Params, _: &Context) {
        self.0.set(0.32, 0.45, 1.0);
        self.0.tone(120.0, 5000.0);
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let y = self.0.next([b.input(0)[i], b.input(1)[i]]);
            (0..2).for_each(|c| b.output(c)[i] = y[c]);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        self.0.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.0.memory()
    }
}

#[test]
fn replay_saves_work_in_long_songs_for_tails_over_5_seconds() {
    const GRIDS: u64 = 20 * 1500;
    let mut t = Pair::new::<Canyon>(always());
    let saved = [0; 3].map(|_| {
        let before = t.keep.spared();
        [&mut t.calc, &mut t.keep].into_iter().for_each(|deck| deck.engine.reset()); // if the earlier reverberation is still there, it has to compute for that long
        t.play(0, GRIDS as usize * 32, 480);
        t.keep.spared() - before
    });
    assert!(saved[0] == 0 && saved[1..].iter().all(|n| *n > GRIDS * 97 / 100), "{saved:?}");
    assert!(t.all_db() < -140.0, "{} dB", t.all_db());
}

#[test]
fn tail_answers_for_the_current_settings_before_any_sound() {
    let mut deck = Deck::new::<Canyon>(never(), &KEEP);
    assert!(deck.engine.tail() > 3.0, "{} seconds", deck.engine.tail());
    deck.engine.reset();
    assert!(deck.engine.tail() > 3.0, "{} seconds", deck.engine.tail());
}

/// The program that runs the plugin turns the memory off and on again, from one start to the next. `find` gives the two interfaces, and `again` stops and starts
pub(super) fn switch_works(inspector: &Inspector, switch: &ReplaySwitch, mut again: impl FnMut()) {
    // SAFETY: the plugin lives until the end of the test
    let (spared, set) = (|| unsafe { (inspector.spared)(inspector.this) }, |on| unsafe { (switch.set)(switch.this, on) });
    // SAFETY: the same
    unsafe { (inspector.force)(inspector.this, 1000) };
    again();
    assert_eq!(spared(), 0); // it is there, and nothing was remembered yet
    set(0);
    assert_eq!(spared(), 0); // not in the middle of the sound
    again();
    assert_eq!(spared(), -1); // there is none
    set(1);
    again();
    assert_eq!(spared(), 0);
}
pub(super) fn kept() -> Product {
    Product { info: &KEEP, create: make::<Gain> }
}

#[test]
fn replay_memory_can_be_turned_off_from_outside() {
    let rig = RefCell::new(Rig::new(kept(), &[], 48000.0, 2));
    let name = |name: &[u8]| CString::new(name).unwrap();
    let (inspector, switch) = (rig.borrow().find(&name(INSPECTOR)), rig.borrow().find(&name(REPLAY_SWITCH)));
    switch_works(inspector, switch, || {
        rig.borrow().stop();
        assert!(rig.borrow_mut().start(48000.0));
    });
}
