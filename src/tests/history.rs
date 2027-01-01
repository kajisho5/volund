//! Starting in the middle of a song with the sound of one that played from the start, to the last bit (docs/spec.md 8.4)

use super::*;
use crate::formats::{HISTORY, History};
use crate::{GRID, Job};
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io, Place};
use std::cell::RefCell;
use std::ffi::CString;

const RATE: f64 = 48000.0;
/// Without Auto Gain, which follows what was heard so far
static INFO: PluginInfo = PluginInfo { params: &const { let [a, b, c, _, d, e, f, g, h] = params(); [a, b, c, d, e, f, g, h] }, ..info(false) };
fn place_of(n: u32) -> usize {
    INFO.params.iter().position(|p| p.n == n).unwrap()
}

/// Late, but it knows how far back it looks. Small is 100 samples, Large 1000
#[derive(Default)]
struct Told(Late);
impl Effect for Told {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.0.prepare(p, s);
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        self.0.process(p, b);
    }
    fn latency(&self, p: &Params) -> usize {
        self.0.latency(p)
    }
    fn history(&self, p: &Params) -> Option<usize> {
        Some(self.latency(p))
    }
}
/// Looks at nothing but the sample itself
#[derive(Default)]
struct Plain(Gain);
impl Effect for Plain {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        self.0.process(p, b);
    }
    fn history(&self, _: &Params) -> Option<usize> {
        Some(0)
    }
}

/// Takes its loudness from the position in the song, which it is told once in a cell
#[derive(Default)]
struct Sway(f32);
impl Effect for Sway {
    type Params = Params;
    fn control(&mut self, _: &Params, cx: &Context) {
        self.0 = (cx.grid() % 7) as f32 * 0.125;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            (0..x.len()).for_each(|i| y[i] = x[i] * self.0 * p.gain.gain(i));
        }
    }
    fn history(&self, _: &Params) -> Option<usize> {
        Some(0)
    }
}
/// Says "for ever" with a number, and computes in the background if `JOB`
#[derive(Default)]
struct Odd<const JOB: bool>(Job<f32, f32>);
impl<const JOB: bool> Effect for Odd<JOB> {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        if JOB {
            self.0.start(s, 0.0, |x| x);
        }
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            y.copy_from_slice(x);
        }
    }
    fn history(&self, _: &Params) -> Option<usize> {
        Some(if JOB { 0 } else { usize::MAX })
    }
}

/// Small whole numbers that follow from `seed` alone
struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }
    /// A place on the way of this knob
    fn value(&mut self, param: usize) -> f64 {
        let steps = INFO.params[param].steps.len();
        if steps > 0 { self.roll(steps) as f64 } else { self.roll(101) as f64 / 100.0 }
    }
}
/// A knob of the whole, turned at a sample
type Move = (usize, usize, f64);

/// Plays the samples from `start` on. The knobs begin where the song has them there
fn play<E: Effect>(song: &Audio, first: &[f64], moves: &[Move], start: usize, blocks: &[usize]) -> (Audio, [Option<usize>; 2]) {
    let mut values = first.to_vec();
    moves.iter().filter(|one| one.0 <= start).for_each(|one| values[one.1] = one.2);
    let mut engine = Engine::new(&INFO, make::<E>());
    engine.prepare(RATE, 2, true, &values).unwrap();
    let history = [false, true].map(|moving| engine.history(moving));
    let (mut out, mut at, mut sizes) = (Audio::new(song.len()), start, blocks.iter().cycle());
    while at < song.len() {
        moves.iter().filter(|one| one.0 == at && at > start).for_each(|one| engine.set(one.1, one.2));
        let next = moves.iter().map(|one| one.0).filter(|time| *time > at).min().unwrap_or(song.len());
        let frames = sizes.next().unwrap().min(&(next.min(song.len()) - at)).to_owned();
        let transport = Transport { playing: true, tempo: 97.0, beat: at as f64 * 97.0 / 60.0 / RATE, ..Transport::default() };
        engine.place(&Place { transport, sample: Some(at as i64), has_bar: false });
        engine.begin_block(frames);
        let input = song.0.each_ref().map(|x| x[at..].as_ptr());
        let to = out.0.each_mut().map(|x| x[at..].as_mut_ptr());
        // SAFETY: each has `frames` values from here on and does not move while it is used
        let io = unsafe { Io::new(&input, &[], &to) };
        let mut done = 0;
        while done < frames {
            done = engine.run(&io, done, frames);
        }
        at += frames;
    }
    (out, history)
}

/// 60 songs for each, with knobs that stand still and with knobs that move. Each is entered at 4 places
fn holds<E: Effect>(cell: usize, still: impl Fn(&[f64]) -> usize) {
    const LENGTH: usize = 24_000;
    for seed in 0..60 {
        let mut dice = Dice(seed);
        let level = |i: usize| [0.9, 1e-4, 0.0, 0.2][i / 3000 % 4]; // loud just before quiet, and silence in which it can go to rest
        let song = Audio::make(LENGTH, |_, i| (dice.roll(20001) as f64 / 10000.0 - 1.0) * level(i));
        let first: Vec<f64> = (0..INFO.params.len()).map(|i| dice.value(i)).collect();
        let moves = |dice: &mut Dice| {
            let mut all: Vec<Move> = (0..12).map(|_| {
                let param = place_of([BYPASS, MIX, OUTPUT, DELTA, GAIN, LEVEL, MODE][dice.roll(7)]);
                (1 + dice.roll(LENGTH - 1), param, dice.value(param))
            }).collect();
            all.sort_by_key(|one| one.0);
            all
        };
        for is_moving in [false, true] {
            let moves = if is_moving { moves(&mut dice) } else { Vec::new() };
            let (whole, history) = play::<E>(&song, &first, &moves, 0, &[480]);
            assert_eq!(history[0], Some(still(&first)), "{seed}");
            let back = history[usize::from(is_moving)].unwrap();
            for _ in 0..4 {
                let place = back + dice.roll(LENGTH - back);
                let (part, _) = play::<E>(&song, &first, &moves, (place - back) / cell * cell, [&[480][..], &[1], &[333, 64, 7]][dice.roll(3)]);
                for c in 0..2 {
                    // While it rests, 0 comes out, and not -0. Where a rest ends within a cell depends on the blocks
                    let wrong = (place..LENGTH).find(|&i| whole.0[c][i] != part.0[c][i] || part.0[c][i].is_nan());
                    assert_eq!(wrong, None, "song {seed}, moving {is_moving}, entered at {place} with {back} before it");
                }
            }
        }
    }
}

#[test]
fn history_of_a_gain() {
    holds::<Plain>(1, |_| 0);
}
/// What the product is told once in a cell is the same only from the start of a cell on
#[test]
fn history_of_what_follows_the_song() {
    holds::<Sway>(GRID, |_| 0);
}
#[test]
fn history_of_a_delay() {
    holds::<Told>(1, |values| if values[place_of(SIZE)] == 0.0 { 100 } else { 1000 });
}

/// One sample less is not enough: the number is the real one and not a guess on the safe side
#[test]
fn history_is_not_longer_than_it_has_to_be() {
    let song = Audio::make(4000, |_, i| 0.5 - (i % 97) as f64 / 100.0);
    let first: Vec<f64> = INFO.params.iter().map(|p| p.to_host(p.default)).collect();
    let whole = play::<Told>(&song, &first, &[], 0, &[480]).0;
    let same = |back: usize| play::<Told>(&song, &first, &[], 2000 - back, &[480]).0.0[0][2000] == whole.0[0][2000];
    assert_eq!([100, 99].map(same), [true, false]);
}

/// Nobody can say: a reverb, the loudness that Auto Gain follows, notes that are held, and a sound that is not started
#[test]
fn history_that_nobody_knows() {
    let ask = |info: &'static PluginInfo, create: fn() -> Engine, auto: f64| {
        let mut engine = create();
        let values: Vec<f64> = info.params.iter().map(|p| if p.n == AUTO { auto } else { 0.0 }).collect();
        engine.prepare(RATE, 2, false, &values).unwrap();
        [false, true].map(|moving| engine.history(moving))
    };
    static NOTES: PluginInfo = PluginInfo { notes: true, ..super::info(false) };
    static AUTO_GAIN: PluginInfo = super::info(false);
    assert_eq!(ask(&INFO, || Engine::new(&INFO, make::<Echo>()), 0.0), [None; 2]);
    assert_eq!(ask(&NOTES, || Engine::new(&NOTES, make::<Plain>()), 0.0), [None; 2]);
    // A number that is meant as "for ever" does not become a small one
    assert_eq!(ask(&INFO, || Engine::new(&INFO, make::<Odd<false>>()), 0.0)[1], None);
    // When the answer from the background comes is known only if the sound waits for it
    for (offline, known) in [(false, false), (true, true)] {
        let mut engine = Engine::new(&INFO, make::<Odd<true>>());
        engine.prepare(RATE, 2, offline, &[0.0; 8]).unwrap();
        assert_eq!(engine.history(false).is_some(), known);
    }
    // Auto Gain: known while it is off and stays off
    assert_eq!(ask(&AUTO_GAIN, || Engine::new(&AUTO_GAIN, make::<Plain>()), 0.0), [Some(0), None]);
    assert_eq!(ask(&AUTO_GAIN, || Engine::new(&AUTO_GAIN, make::<Plain>()), 1.0), [None; 2]);
}

/// What a host sees, in any format. `start` starts the sound and `stop` stops it
pub(super) fn history_is_told(history: &History, start: impl FnOnce(), stop: impl FnOnce()) {
    // SAFETY: the plugin lives until the end of the test
    let ask = || [0, 1].map(|moving| unsafe { (history.frames)(history.this, moving) });
    assert_eq!(ask(), [-1; 2]);
    start();
    let [still, moving] = ask();
    assert!(still == 100 && moving > still, "{still} {moving}");
    stop();
    assert_eq!(ask(), [-1; 2]);
}
pub(super) fn told() -> Product {
    Product { info: &INFO, create: make::<Told> }
}

#[test]
fn history_through_clap() {
    let rig = RefCell::new(Rig::new(told(), &[], RATE, 2));
    rig.borrow().stop();
    let history = rig.borrow().find(&CString::new(HISTORY).unwrap());
    history_is_told(history, || assert!(rig.borrow_mut().start(RATE)), || rig.borrow().stop());
}
