//! The grid and the knobs (docs/spec.md, chapter 7)

use super::*;
use crate::effect::GRID;
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io, Place};
use std::cell::RefCell;

const ALL: &[u32] = &[BYPASS, MIX, OUTPUT, AUTO, DELTA, GAIN, LEVEL, MODE];

/// However the blocks are cut, is it bit-identical to passing everything 1024 at a time?
fn same_for_any_cut<E: Effect>(input: &Audio, events: &[Event], settings: &[(u32, f64)], channels: usize) {
    let run = |cut| Rig::new(Product::of::<E>(), settings, 48000.0, channels).play(input, events, cut);
    let whole = run(1024);
    for cut in [1, 7, 32, 37, 64, 5000, -1, -2, -3] {
        // 5000 is longer than the length promised at the start
        let other = run(cut);
        assert_eq!(other.differs_at(&whole), None, "{cut} at a time. The difference is {} dB", other.worst_db(&whole));
    }
}

/// A product that checks for itself the rules of how it is called
#[derive(Default)]
struct Strict {
    left: usize,
    mode: Option<Mode>,
    level: f32,
    gain: (f32, f32),
}
thread_local! { static TOLD: Cell<usize> = const { Cell::new(0) }; } // how many times it was told that gain "changed"
impl Effect for Strict {
    type Params = Params;
    fn reset(&mut self) {
        self.left = 0;
    }
    fn control(&mut self, p: &Params, _: &Context) {
        assert_eq!(self.left, 0, "control() was called in the middle of a grid cell");
        self.left = GRID;
        let gain = (p.gain.now(), p.gain.target());
        assert!(p.gain.changed() || gain == self.gain, "gain changed without being told");
        assert!(p.mode.changed() || Some(p.mode.now()) == self.mode, "mode changed without being told");
        TOLD.set(TOLD.get() + usize::from(p.gain.changed()));
        (self.gain, self.mode, self.level) = (gain, Some(p.mode.now()), p.level.now());
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        let n = b.frames();
        assert!((1..=self.left).contains(&n), "it crossed into the next grid cell");
        assert_eq!(b.offset(), GRID - self.left);
        self.left -= n;
        assert!(Some(p.mode.now()) == self.mode && p.level.at(0) == self.level && p.level.at(n - 1) == self.level, "a value changed in the middle of a grid cell");
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            assert_eq!((x.len(), y.len()), (n, n));
            y.copy_from_slice(x);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// Sets level by itself, in the cells decided beforehand
#[derive(Default)]
struct Writer {
    grid: usize,
}
thread_local! { static PLAN: RefCell<Vec<(usize, f32)>> = const { RefCell::new(Vec::new()) }; } // in which cell, and to what
impl Effect for Writer {
    type Params = Params;
    fn reset(&mut self) {
        self.grid = 0;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        PLAN.with_borrow(|plan| plan.iter().filter(|x| x.0 == self.grid).for_each(|x| cx.write(&p.level, x.1)));
        self.grid += 1;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            b.output(c).iter_mut().enumerate().for_each(|(i, y)| *y = p.level.at(i));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// Turns the current size into the sound as it is. With WRITES, it changes itself to Large in the 4th cell
#[derive(Default)]
struct Sizes {
    grid: usize,
}
thread_local! { static WRITES: Cell<bool> = const { Cell::new(false) }; }
impl Effect for Sizes {
    type Params = Params;
    fn control(&mut self, p: &Params, cx: &Context) {
        self.grid += 1;
        if self.grid == 4 && WRITES.get() {
            cx.write(&p.size, Size::Large);
        }
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            b.output(c).fill(p.size.now().index() as f32);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// gain(i), and at(i) turned into a gain
#[derive(Default)]
struct Both;
impl Effect for Both {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.output(0)[i] = p.gain.gain(i);
            b.output(1)[i] = crate::gain(p.gain.at(i));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// How far the position in the song is off from the real position of the start of the cell (in samples)
#[derive(Default)]
struct Beat {
    at: usize,
    off: f32,
}
impl Effect for Beat {
    type Params = Params;
    fn reset(&mut self) {
        self.at = 0;
    }
    fn control(&mut self, _: &Params, cx: &Context) {
        let t = cx.transport();
        self.off = if t.tempo > 0.0 { (t.beat * 60.0 / t.tempo * f64::from(cx.rate()) - self.at as f64) as f32 } else { 0.0 };
        self.at += GRID;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            b.output(c).fill(self.off);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// Listens all the time
#[derive(Default)]
struct Listener;
impl Effect for Listener {
    type Params = Params;
    fn control(&mut self, _: &Params, cx: &Context) {
        HEARD.set(Some(*cx.transport()));
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// Runs without being given places for the sound
fn empty<'a>() -> Io<'a> {
    // SAFETY: there is not a single pointer
    unsafe { Io::new(&[], &[], &[]) }
}
fn engine_of<E: Effect>() -> Engine {
    let mut engine = Engine::new(&INFO, make::<E>());
    engine.prepare(48000.0, 2, false, &[0.0; 9]).unwrap();
    engine
}

#[test]
fn grid_same_sound_bit_for_bit_however_the_blocks_are_cut() {
    let sound = Audio::noise(20000);
    same_for_any_cut::<Gain>(&sound, &moves(20000, 300, &[GAIN, MODE, MIX, OUTPUT, DELTA], 1), &[], 2);
    same_for_any_cut::<Gain>(&sound, &moves(20000, 400, &[BYPASS, GAIN], 2), &[(MODE, 1.0)], 2);
    same_for_any_cut::<Late>(&sound, &moves(20000, 400, &[BYPASS, GAIN, MIX, DELTA], 3), &[], 2);
    same_for_any_cut::<Echo>(&sound, &moves(20000, 300, &[BYPASS, GAIN, LEVEL, MIX], 4), &[], 2);
    same_for_any_cut::<Echo>(&sound, &moves(20000, 900, &[AUTO, GAIN], 5), &[(AUTO, 1.0)], 2);
    same_for_any_cut::<Echo>(&sound, &moves(20000, 300, ALL, 6), &[], 1);
}

#[test]
fn grid_rest_and_return_do_not_depend_on_the_cut() {
    let input = Audio::bursts(60000, 900, 4000, 7);
    same_for_any_cut::<Gain>(&input, &[], &[], 2);
    same_for_any_cut::<Late>(&input, &[], &[(GAIN, 0.5)], 2);
    same_for_any_cut::<Echo>(&input, &[], &[], 2);
    same_for_any_cut::<Late>(&input, &[], &[(BYPASS, 1.0)], 2);
}

#[test]
fn grid_rest_and_knobs_together_do_not_depend_on_the_cut() {
    let input = Audio::bursts(60000, 900, 900, 8);
    same_for_any_cut::<Gain>(&input, &moves(60000, 100, &[GAIN, MODE, BYPASS, MIX], 9), &[], 2);
    same_for_any_cut::<Echo>(&input, &moves(60000, 100, &[GAIN, LEVEL, BYPASS], 10), &[], 2);
    // Switching Auto gain off allows it to rest, and it may be switched on again while resting
    let input = Audio::bursts(120_000, 5000, 9000, 9);
    same_for_any_cut::<Gain>(&input, &moves(120_000, 7000, &[AUTO, GAIN], 11), &[], 2);
    same_for_any_cut::<Gain>(&input, &moves(120_000, 2500, &[BYPASS, GAIN], 12), &[(AUTO, 1.0)], 2);
}

#[test]
fn grid_return_from_rest_with_auto_gain_does_not_depend_on_the_cut() {
    same_for_any_cut::<Echo>(&Audio::bursts(60000, 3000, 4000, 11), &[], &[(AUTO, 1.0)], 2);
    // After a silence longer than the 3 seconds over which loudness is measured, sound returns in the middle of a cell
    same_for_any_cut::<Echo>(&Audio::gapped(5000, 180011, 12000), &[], &[(AUTO, 1.0)], 2);
}

#[test]
fn grid_control_once_per_cell_and_process_inside_with_steady_values() {
    for cut in [1, 7, 32, 37, 1024, -1] {
        rig::<Strict>(&[]).play(&Audio::bursts(30000, 500, 500, 12), &moves(30000, 60, ALL, 13), cut);
    }
    TOLD.set(0);
    rig::<Strict>(&[]).play(&Audio::noise(48000), &[(32, GAIN, 0.0)], 64);
    assert!((1..500).contains(&TOLD.get())); // false once it has arrived (of 1500 cells, true only for the 20 ms of the approach)
}

#[test]
fn grid_loading_settings_in_playback_changes_no_value_inside_a_cell() {
    let other = rig::<Strict>(&[(MODE, 2.0), (LEVEL, 1.0)]).save();
    let mut rig = rig::<Strict>(&[]);
    rig.run(&Audio::noise(40));
    assert!(rig.load(&other));
    rig.run(&Audio::noise(100));
    assert_eq!(rig.value(MODE), 2.0);
}

#[test]
fn grid_next_head_is_the_first_start_of_a_cell_from_that_time_on() {
    let mut engine = engine_of::<Gain>();
    for phase in 0..GRID {
        for at in [0, 5] {
            for time in 0..100 {
                let head = (at..).find(|&head| head >= time && (phase + head - at).is_multiple_of(GRID)).unwrap();
                assert_eq!(engine.next_head(at, time), head, "at {phase} in the cell, from {at} to {time}");
            }
        }
        engine.run(&empty(), 0, 1);
    }
}

#[test]
fn knob_takes_effect_at_the_first_cell_from_that_time_on() {
    for cut in [1, 7, 32, 64, 1024, -4] {
        for at in [0, 1, 31, 32, 33, 63, 64, 100, 991] {
            let out = rig::<Digits>(&[]).play(&Audio::new(1100), &[(at, MODE, 2.0)], cut);
            let head = at.next_multiple_of(GRID);
            let expected = Audio::make(1100, |c, i| {
                let on = if c == 0 { i >= head } else { i / GRID == 0 || i / GRID == head / GRID }; // changed() only at the beginning and in the cell where it changed
                f64::from(u8::from(on)) * if c == 0 { 2.0 } else { 1.0 }
            });
            assert_eq!(out.differs_at(&expected), None, "{cut} at a time, at {at}");
        }
    }
}

#[test]
fn knob_sudden_change_is_a_straight_line_of_exactly_the_set_length() {
    for ms in [20.0, 100.0] {
        let info = other_gain(|p| p.smooth_ms = ms);
        for rate in [44100.0, 48000.0, 96000.0, 192000.0] {
            let length = rate * 0.001 * f64::from(ms); // samples
            let frames = (length * 1.5) as usize;
            // +12 → -60 dB
            let out = Rig::new(product_of::<Scope>(info), &[(GAIN, 1.0)], rate, 2).play(&Audio::new(frames), &[(GRID, GAIN, 0.0)], 64);
            let x = &out.0[0];
            // Joins the values at the start of each cell. Only the last cell spreads out the part that arrives before its end
            let at = |grid: f64| 12.0 - 72.0 * (grid * GRID as f64 / length).clamp(0.0, 1.0);
            for (i, x) in x.iter().enumerate() {
                let (grid, inside) = ((i / GRID) as f64 - 1.0, (i % GRID) as f64 / GRID as f64);
                let wanted = at(grid) + (at(grid + 1.0) - at(grid)) * inside;
                assert!((f64::from(*x) - wanted).abs() < 1e-3, "{rate} Hz, {ms} ms: number {i} is {x} (should be {wanted})");
            }
            assert_eq!(x[length as usize + 2 * GRID], -60.0);
            assert!(x[length as usize - GRID] > -60.0);
        }
    }
}

#[test]
fn knob_gain_is_at_turned_into_a_gain() {
    let out = rig::<Both>(&[]).play(&Audio::new(48000), &moves(48000, 2000, &[GAIN], 14), 64);
    for i in 0..48000 {
        let off = (f64::from(out.0[0][i]) / f64::from(out.0[1][i]) - 1.0).abs();
        // Inside a cell it is a straight line of the gain, not of dB, so it differs a little
        assert!(off < if i % GRID == 0 { 1e-5 } else { 0.02 }, "number {i}: {off}");
    }
}

#[test]
fn knob_is_at_its_target_right_after_a_load_and_after_reset() {
    let low = rig::<Scope>(&[(GAIN, 0.0)]).save();
    let mut rig = rig::<Scope>(&[(GAIN, 1.0)]);
    assert_eq!(rig.run(&Audio::new(64)).0[0][63], 12.0);
    assert!(rig.load(&low));
    assert_eq!(rig.run(&Audio::new(64)).0[0][0], -60.0);
    rig.play(&Audio::new(64), &[(0, GAIN, 1.0)], 64);
    rig.reset();
    assert_eq!(rig.run(&Audio::new(64)).0[0][0], 12.0);
}

#[test]
fn knob_write_works_from_the_next_cell_and_reaches_the_host_once() {
    PLAN.set(vec![(3, 0.25), (10, 0.5), (11, 0.75)]);
    for cut in [1, 7, 32, 37, 64, 1024, -5] {
        let mut rig = rig::<Writer>(&[]);
        // When another knob moves, it arrives in the middle of a block too
        let out = rig.play(&Audio::new(640), &[(70, MODE, 1.0), (330, MODE, 2.0), (370, MODE, 0.0)], cut);
        let steps = |i: usize| [0.0, 0.25, 0.5, 0.75][[4, 11, 12].iter().filter(|x| i / GRID >= **x).count()];
        assert_eq!(out.differs_at(&Audio::make(640, |_, i| steps(i))), None, "{cut} at a time");
        assert_eq!(rig.value(LEVEL), 0.75);

        assert_eq!(rig.told.len(), 9);
        for (told, (grid, value)) in rig.told.chunks(3).zip([(4, 0.25), (11, 0.5), (12, 0.75)]) {
            assert_eq!([told[0].kind, told[1].kind, told[2].kind], [abi::GESTURE_BEGIN, abi::PARAM_VALUE, abi::GESTURE_END]);
            assert!(told.iter().all(|x| x.param == LEVEL));
            assert_eq!(told[1].value, value);
            // The first cell from that time on. Played again with the recorded automation, it takes effect in the same cell
            assert_eq!(told[1].at.div_ceil(GRID), grid, "{cut} at a time");
        }
        assert!(rig.told.is_sorted_by_key(|x| x.at));
    }

    PLAN.set((0..100).map(|grid| (grid, grid as f32 / 128.0)).collect());
    let mut rig = rig::<Writer>(&[]);
    rig.play(&Audio::new(3200), &[], 3200);
    assert_eq!(rig.told.len(), 3 * 99); // the first 0 is already the value, so it is not told
    assert_eq!(rig.value(LEVEL), 99.0 / 128.0);
}

#[test]
fn knob_needing_a_restart_plays_with_the_old_setting_until_then() {
    let (mut one, input) = (rig::<Late>(&[]), Audio::noise(4000));
    let before = one.play(&input, &[(100, SIZE, 1.0), (500, SIZE, 0.0), (900, SIZE, 1.0)], 64);
    assert_eq!(one.restarts(), 1);
    assert_eq!(one.latency(), 100);
    assert_eq!(one.value(SIZE), 1.0);
    assert_eq!(before.differs_at(&rig::<Late>(&[]).run(&input)), None);
    one.stop();
    assert!(one.start(48000.0));
    assert_eq!(one.latency(), 1000);
    assert_eq!(one.run(&input).differs_at(&rig::<Late>(&[(SIZE, 1.0)]).run(&input)), None);
}

#[test]
fn knob_load_in_playback_keeps_only_what_needs_a_restart() {
    let large = rig::<Sizes>(&[(SIZE, 1.0), (MIX, 0.5)]).save();
    let mut rig = rig::<Sizes>(&[]);
    assert!(rig.load(&large));
    assert_eq!(rig.restarts(), 1);
    let (one, half) = (Audio::make(640, |_, _| 1.0), Audio::make(640, |_, _| 0.5));
    assert_eq!(rig.run(&one).differs_at(&half), None); // size is still 0, Mix is 50 %
    rig.stop();
    assert!(rig.start(48000.0));
    assert_eq!(rig.run(&one).differs_at(&one), None);
}

#[test]
fn knob_loading_the_same_settings_asks_for_no_restart() {
    let (info, mut dice) = (other_gain(|p| p.restart = true), Dice(15));
    for _ in 0..200 {
        let rig = Rig::new(product_of::<Gain>(info), &[(GAIN, dice.unit())], 48000.0, 2);
        assert!(rig.load(&rig.save()));
        assert_eq!(rig.restarts(), 0);
    }
}

#[test]
fn knob_needing_a_restart_keeps_its_setting_when_the_product_writes() {
    WRITES.set(true);
    let mut rig = rig::<Sizes>(&[]);
    assert_eq!(rig.run(&Audio::new(640)).differs_at(&Audio::new(640)), None);
    assert_eq!(rig.restarts(), 1);
    assert_eq!(rig.value(SIZE), 1.0);
    rig.stop();
    assert!(rig.start(48000.0));
    assert_eq!(rig.run(&Audio::new(640)).differs_at(&Audio::make(640, |_, _| 1.0)), None);
}

#[test]
fn song_position_is_that_of_the_start_of_the_cell_however_cut() {
    let off = |cut, tempo_at| {
        let mut rig = rig::<Beat>(&[]);
        (rig.tempo, rig.tempo_at) = (120.0, tempo_at);
        rig.play(&Audio::new(4410), &[], cut).worst_db(&Audio::new(4410))
    };
    for cut in [1, 7, 32, 37, 64, 441, -6] {
        assert!(off(cut, 0) < -60.0, "{cut} at a time"); // less than 0.001 samples
    }
    for tempo_at in [1, 31, 32, 50] {
        assert!(off(441, tempo_at) < -60.0, "told at {tempo_at} in the block");
    }
}

#[test]
fn song_position_strange_values_do_not_reach_the_product() {
    let mut engine = engine_of::<Listener>();
    for odd in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -120.0, 1e9] {
        HEARD.set(None);
        let transport = Transport { playing: true, tempo: odd, beat: odd, bar: odd, numerator: 0, denominator: 65 };
        engine.place(&Place { transport, sample: Some(0), has_bar: false });
        engine.run(&empty(), 0, GRID);
        let heard = HEARD.get().expect("control() was not called");
        assert!(heard.playing);
        assert_eq!((heard.tempo, heard.numerator, heard.denominator), (0.0, 4, 4), "given {odd}");
        assert!(heard.beat.is_finite() && heard.bar.is_finite());
    }
}
