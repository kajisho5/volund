//! Rest: when silence goes on, the processing of the product is not called and silence is returned (src/runtime/engine.rs)

use super::*;
use crate::effect::GRID;
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io};
use crate::runtime::rest::{Do, State, Turn, next};

fn rests_after<E: Effect>(samples: usize) {
    let mut rig = rig::<E>(&[]);
    rig.play(&Audio::gapped(1000, 4000, 0), &[], 1);
    let first = rig.parts.iter().find(|x| x.resting).expect("it never rested").at - 1000;
    assert!((samples..=samples + 3 * GRID).contains(&first), "rested after {first} samples"); // a part of a cell is rounded up to a whole one
}

/// The difference between resting and never resting. To keep it from resting, sound goes into a side-chain the product does not use
fn gap_db<E: Effect>(input: &Audio, events: &[Event], settings: &[(u32, f64)]) -> f64 {
    let [mut rests, mut awake] = [side_rig::<E>(settings), side_rig::<E>(settings)];
    awake.side = Some(Audio::noise(input.len()));
    let worst = rests.play(input, events, 64).worst_db(&awake.play(input, events, 64));
    assert!(rests.ever_rested());
    assert!(!awake.ever_rested());
    worst
}

// ---- The table of the design ----

pub(super) const STATES: [State; 3] = [State::Running, State::Bypassed, State::Silent];
pub(super) const TURNS: [Turn; 4] = [Turn::Start, Turn::Grid, Turn::Over, Turn::Sound];

#[test]
fn rest_rules_of_the_table() {
    for (state, bypass, turn) in STATES.iter().flat_map(|s| [false, true].map(|b| (*s, b))).flat_map(|(s, b)| TURNS.map(|t| (s, b, t))) {
        let (to, act) = next(state, bypass, turn);
        let what = format!("{state:?}, Bypass {bypass}, {turn:?} → {to:?}, {act:?}");
        assert_eq!(to == State::Silent && state != State::Silent, turn == Turn::Over && state != State::Silent, "it goes to rest only when nothing is left: {what}");
        assert!(turn != Turn::Sound || to != State::Silent, "when sound comes, it does not stay at rest: {what}");
        assert_eq!(matches!(act, Do::Empty | Do::CatchUp) && to == State::Running, to == State::Running && (state != State::Running || turn == Turn::Start), "going back to computing always starts from empty: {what}");
        assert!(state == State::Running || to != State::Running || !bypass, "during Bypass it does not go back to computing: {what}");
        assert!(turn != Turn::Grid || state == State::Silent || (to == State::Bypassed) == bypass, "at the start of a cell it follows Bypass: {what}");
        assert_eq!(next(to, bypass, turn).0, to, "the same thing happening twice changes nothing: {what}");
    }
}

/// Adds the sound from a little earlier and the sound taken in at the start of the cell. control() decides the size
struct Trail {
    past: [[f32; 64]; 2],
    held: [f32; 2],
    at: usize,
    size: f32,
}
impl Default for Trail {
    fn default() -> Self {
        Trail { past: [[0.0; 64]; 2], held: [0.0; 2], at: 0, size: 0.0 }
    }
}
impl Effect for Trail {
    type Params = Params;
    fn reset(&mut self) {
        *self = Self::default();
    }
    fn control(&mut self, _: &Params, _: &Context) {
        self.size = 0.5;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                let x = x[i] * p.gain.gain(i) * self.size;
                if self.at.is_multiple_of(GRID) {
                    self.held[c] = x;
                }
                y[i] = x + 0.5 * std::mem::replace(&mut self.past[c][self.at], x) + 0.25 * self.held[c];
            }
            self.at = (self.at + 1) % 64;
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        64.0 / 48000.0
    }
}

/// What is made to happen
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    Loud,
    Quiet,
    On,
    Off,
    Stop,
    Knob,
}
const ACTS: [Act; 6] = [Act::Loud, Act::Quiet, Act::On, Act::Off, Act::Stop, Act::Knob];

/// A row in which every order of `long` items appears exactly once (it is circular; the first `long − 1` items are added again at the end)
pub(super) fn every_order<T: Copy>(of: &[T], long: usize) -> Vec<T> {
    let count = of.len();
    let mut seen = vec![false; count.pow(long as u32)];
    let mut order = vec![0; long - 1];
    // adds what has not yet followed the last ones, from the largest number down
    while let Some(next) = (0..count).rev().find(|next| {
        let code = order[order.len() + 1 - long..].iter().chain([next]).fold(0, |code, i| code * count + i);
        !std::mem::replace(&mut seen[code], true)
    }) {
        order.push(next);
    }
    assert!(seen.iter().all(|seen| *seen));
    order.into_iter().map(|i| of[i]).collect()
}

/// Does the same to one that can rest and one that cannot (sound keeps going into a side-chain the product does not use), and compares the sound.
/// Each thing takes `frames` samples. With `settled`, how it rests is checked too, after what happened has settled
fn every_order_of<E: Effect>(frames: usize, long: usize, settled: bool) {
    let info = &SIDE_INFO;
    let at = |n: u32| info.params.iter().position(|p| p.n == n).unwrap();
    let mut pair = [(); 2].map(|()| {
        let mut engine = Engine::new(info, make::<E>());
        engine.prepare(48000.0, 2, false, &info.params.iter().map(|p| p.default_host()).collect::<Vec<_>>()).unwrap();
        engine
    });
    let noise = Audio::noise(frames.max(1024));
    let (mut loud, mut bypass, mut turns, mut rested) = (false, false, 0, 0);
    for (n, act) in every_order(&ACTS, long).into_iter().enumerate() {
        match act {
            Act::Loud | Act::Quiet => loud = act == Act::Loud,
            Act::On | Act::Off => bypass = act == Act::On,
            Act::Stop => pair.iter_mut().for_each(Engine::reset),
            Act::Knob => turns += 1,
        }
        for engine in &mut pair {
            engine.set(at(BYPASS), f64::from(u8::from(bypass)));
            engine.set(at(GAIN), [0.5, 0.25, 1.0][turns % 3]);
        }
        let outs = [0, 1].map(|i| {
            let mut out = Audio::new(frames);
            let to = out.0.each_mut().map(|x| x.as_mut_ptr());
            let from = noise.0.each_ref().map(|x| x.as_ptr());
            // SAFETY: all are at least frames long and do not move in here
            let io = unsafe { Io::new(if loud { &from } else { &[] }, if i == 1 { &from } else { &[] }, &to) };
            pair[i].begin_block(frames);
            let mut done = 0;
            while done < frames {
                done = pair[i].run(&io, done, frames);
            }
            out
        });
        let what = || format!("{frames} samples each, number {n}, {act:?} (sound {loud}, Bypass {bypass})");
        assert!(outs[0].worst_db(&outs[1]) < -120.0, "resting changed the sound: {}", what());
        assert!(!pair[1].is_resting(), "{}", what());
        rested += usize::from(pair[0].is_resting());
        if settled {
            let state = match (loud, bypass) {
                (false, _) => State::Silent,
                (true, false) => State::Running,
                (true, true) => State::Bypassed,
            };
            assert_eq!(pair[0].state(), state, "{}", what());
        }
    }
    assert!(rested > 0);
}

/// In every order, even where the next thing happens before the last one has settled, resting does not change the sound
#[test]
fn rest_in_every_order_sounds_the_same_as_never_resting() {
    std::thread::scope(|s| {
        s.spawn(|| every_order_of::<Gain>(2048, 4, true));
        s.spawn(|| every_order_of::<Trail>(2048, 4, true));
        s.spawn(|| [19, 32, 100].map(|frames| every_order_of::<Trail>(frames, 5, false)));
        s.spawn(|| [19, 32, 100].map(|frames| every_order_of::<Late>(frames, 5, false)));
    });
}

/// How long the sound lasts changes with a knob
#[derive(Default)]
struct Long(Gain);
impl Effect for Long {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        self.0.process(p, b);
    }
    fn tail(&self, p: &Params) -> f64 {
        p.level.now().into()
    }
}

#[test]
fn rest_begins_after_silence_for_memory_seconds_and_the_latency() {
    rests_after::<Gain>(0);
    rests_after::<Late>(100);
    rests_after::<Echo>(16 * Echo::EVERY * 3 / 2); // by default, memory() is 1.5 times tail()
}

#[test]
fn rest_differs_from_never_resting_by_less_than_minus_120dbfs() {
    let input = Audio::bursts(200_000, 900, 6000, 21);
    assert!(gap_db::<Gain>(&input, &[], &[]) < -120.0);
    assert!(gap_db::<Late>(&input, &[], &[]) < -120.0);
    assert!(gap_db::<Echo>(&input, &[], &[]) < -120.0);
}

#[test]
fn rest_with_auto_gain_on_also_differs_by_less_than_minus_120dbfs() {
    let input = Audio::gapped(48000, 240_000, 48000);
    let settings = [(AUTO, 1.0), (GAIN, 0.75), (LEVEL, 0.5)];
    assert!(gap_db::<Gain>(&input, &[], &settings) < -120.0);
    assert!(gap_db::<Echo>(&input, &[], &settings) < -120.0);
    assert!(gap_db::<Gain>(&input, &[(260_000, AUTO, 0.0)], &settings) < -120.0); // switched off while resting
}

#[test]
fn rest_knob_moved_in_a_short_silence_moves_on_at_the_same_speed() {
    assert!(gap_db::<Gain>(&Audio::gapped(4000, 2000, 9600), &[(4100, GAIN, 0.25)], &[(GAIN, 0.5)]) < -120.0);
    assert!(gap_db::<Gain>(&Audio::gapped(4000, 200, 9600), &[(3990, BYPASS, 1.0)], &[(MODE, 1.0)]) < -120.0);
    let input = Audio::bursts(200_000, 2000, 2000, 25);
    assert!(gap_db::<Gain>(&input, &moves(200_000, 900, &[BYPASS, MIX, OUTPUT, DELTA, GAIN, MODE], 26), &[]) < -120.0);
    assert!(gap_db::<Late>(&input, &moves(200_000, 900, &[BYPASS, MIX, OUTPUT, DELTA, GAIN], 27), &[]) < -120.0);
}

#[test]
fn rest_knob_moved_while_resting_is_in_effect_when_sound_returns() {
    let input = Audio::gapped(2000, 28000, 5000);
    assert!(gap_db::<Echo>(&input, &[(5000, GAIN, 0.5), (5001, LEVEL, 0.25), (5002, MIX, 0.5)], &[]) < -120.0);
    assert!(gap_db::<Late>(&input, &[(5000, DELTA, 1.0), (9000, GAIN, 0.25)], &[]) < -120.0);

    let back = |events: &[Event]| rig::<Late>(&[(GAIN, 0.5)]).play(&input, events, 64).part(30000..);
    assert_eq!(back(&[(5000, BYPASS, 1.0)]).differs_at(&input.late(100).part(30000..)), None);
    assert_eq!(back(&[(5000, BYPASS, 1.0), (9000, BYPASS, 0.0)]).differs_at(&back(&[])), None);
}

#[test]
fn rest_comes_in_bypass_too_and_returning_sound_passes_as_it_is() {
    let (mut rig, input) = (rig::<Late>(&[(BYPASS, 1.0)]), Audio::bursts(60000, 900, 3000, 22));
    let out = rig.run(&input);
    assert!(rig.ever_rested());
    assert_eq!(out.differs_at(&input.late(100)), None);
}

#[test]
fn rest_never_comes_for_a_product_that_sounds_forever() {
    let mut rig = rig::<Hum>(&[]);
    let out = rig.run(&Audio::new(200_000));
    assert!(!rig.ever_rested());
    assert!(rig.parts.iter().all(|x| !x.silent));
    assert!(out.0[0].iter().all(|x| *x != 0.0));
    assert_eq!(rig.tail(), u32::MAX);
}

#[test]
fn rest_silence_told_to_the_host_is_never_on_a_block_with_sound() {
    fn check<E: Effect>(input: &Audio) {
        for cut in [1, 40, 64, -1] {
            let mut rig = rig::<E>(&[]);
            let out = rig.play(input, &[], cut);
            let mut before = false; // was resting at the end of the block before
            for part in &rig.parts {
                let range = part.at..part.at + part.frames;
                assert!(!part.silent || out.is_quiet(range.clone()), "{part:?}");
                assert!(!(before && input.is_quiet(range)) || (part.silent && part.resting), "{part:?}");
                before = part.resting;
            }
            assert!(rig.parts.iter().any(|x| x.silent));
        }
    }
    let input = Audio::bursts(60000, 300, 3000, 23);
    check::<Gain>(&input);
    check::<Late>(&input);
    check::<Echo>(&input);
}

#[test]
fn rest_does_not_come_when_only_the_side_chain_has_sound() {
    let key = Audio::bursts(30000, 900, 3000, 24);
    let mut rig = side_rig::<Key>(&[]);
    rig.side = Some(key.clone());
    assert_eq!(rig.run(&Audio::new(30000)).differs_at(&key), None);
    assert!(CONNECTED.get());
    assert!(rig.ever_rested());

    side_rig::<Key>(&[]).run(&Audio::noise(100));
    assert!(!CONNECTED.get());
}

#[test]
fn rest_tail_told_to_the_host_changes_with_the_knob() {
    let mut rig = rig::<Long>(&[]);
    rig.run(&Audio::noise(64));
    assert_eq!(rig.tail(), 0);
    rig.play(&Audio::noise(64), &[(0, LEVEL, 0.5)], 64);
    assert_eq!(rig.tail(), 24000);
}
