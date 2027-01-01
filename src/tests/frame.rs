//! The common frame (docs/spec.md, chapter 8), and how broken values are handled (7.1)

use super::*;
use crate::effect::GRID;
use crate::runtime::frame::Loudness;
use std::f64::consts::TAU;

/// The host value of gain
fn at_db(db: f64) -> f64 {
    (db + 60.0) / 72.0
}
fn largest_step(a: &Audio) -> f64 {
    a.0.iter().flat_map(|c| c.windows(2)).map(|w| (f64::from(w[1]) - f64::from(w[0])).abs()).fold(0.0, f64::max)
}
/// Switches Bypass on and off at random times
fn toggles(frames: usize, every: usize, seed: u64) -> Vec<Event> {
    let moves = moves(frames, every, &[BYPASS], seed);
    moves.into_iter().enumerate().map(|(k, (at, param, _))| (at, param, if k % 2 == 0 { 1.0 } else { 0.0 })).collect()
}

/// Makes it 40 dB louder
#[derive(Default)]
struct Loud;
impl Effect for Loud {
    type Params = Params;
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            y.iter_mut().zip(x).for_each(|(y, x)| *y = x * 100.0);
        }
    }
}

/// Gives broken values only while mode is B or C. The broken value also stays inside
#[derive(Default)]
struct Broken {
    sum: f32,
}
impl Effect for Broken {
    type Params = Params;
    fn reset(&mut self) {
        self.sum = 0.0;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            self.sum += match p.mode.now() {
                Mode::A => 0.0,
                Mode::B => f32::NAN,
                Mode::C => f32::INFINITY,
            };
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                y[i] = x[i] + self.sum;
            }
        }
    }
}

#[test]
fn frame_mix_0_and_bypass_equal_the_delayed_dry_signal_bit_for_bit() {
    let input = Audio::noise(8000);
    let all = [(BYPASS, 1.0), (MODE, 1.0), (MIX, 0.5), (OUTPUT, 0.9), (AUTO, 1.0), (DELTA, 1.0)];
    assert_eq!(rig::<Gain>(&all).run(&input).differs_at(&input), None);
    for dry in [(MIX, 0.0), (BYPASS, 1.0)] {
        assert_eq!(rig::<Gain>(&[dry, (MODE, 2.0), (AUTO, 1.0)]).run(&input).differs_at(&input), None);
        assert_eq!(rig::<Echo>(&[dry]).run(&input).differs_at(&input), None);
        for (size, latency) in [(0.0, 100), (1.0, 1000)] {
            let mut rig = rig::<Late>(&[dry, (SIZE, size)]);
            assert_eq!(rig.latency(), latency as u32);
            assert_eq!(rig.run(&input).differs_at(&input.late(latency)), None);
        }
    }
}

#[test]
fn frame_bypass_switches_in_a_line_over_10ms_at_the_same_latency() {
    let one = Audio::make(4000, |_, _| 1.0);
    let out = rig::<Gain>(&[(MODE, 1.0)]).play(&one, &[(1000, BYPASS, 1.0), (2900, BYPASS, 0.0)], 64); // between -1 and 1
    let fade = |i: usize, from: f64| ((i as f64 - from) / 480.0).clamp(0.0, 1.0);
    assert!(out.worst_db(&Audio::make(4000, |_, i| -1.0 + 2.0 * (fade(i, 1024.0) - fade(i, 2912.0)))) < -100.0);

    let mut rig = rig::<Late>(&[]);
    rig.play(&Audio::noise(4000), &[(1000, BYPASS, 1.0)], 64);
    assert_eq!(rig.latency(), 100);
}

#[test]
fn frame_bypass_never_makes_the_sound_jump_however_often_switched() {
    let input = Audio::make(96000, |c, i| 0.5 * (TAU * (c + 1) as f64 * 50.0 * i as f64 / 48000.0).sin());
    let toggles = toggles(96000, 700, 31); // switches again even in the middle of a switch
    let sine = 0.5 * TAU * 100.0 / 48000.0;
    // Moves over in 10 ms to the sound turned upside down
    assert!(largest_step(&rig::<Gain>(&[(MODE, 1.0)]).play(&input, &toggles, 64)) < 1.05 * (sine + 1.0 / 480.0));
    // Moves over to near silence
    assert!(largest_step(&rig::<Late>(&[(GAIN, 0.0)]).play(&input, &toggles, 64)) < 1.05 * (sine + 0.5 / 480.0));
}

#[test]
fn frame_dry_signal_plays_after_bypass_until_a_late_product_fills() {
    let (input, toggles) = (Audio::noise(60000), toggles(60000, 900, 32));
    for size in [0.0, 1.0] {
        // At 0 dB the sound of the product and the dry signal are the same. If anything inside were missing anywhere, there would be a difference
        let mut rig = rig::<Late>(&[(GAIN, at_db(0.0)), (SIZE, size)]);
        let late = input.late(rig.latency() as usize);
        assert!(rig.play(&input, &toggles, 64).worst_db(&late) < -120.0);
    }
    // Once it is fully back, it is the same as if it had never been switched
    let settings = [(GAIN, at_db(-6.0))];
    let out = rig::<Late>(&settings).play(&input, &[(1000, BYPASS, 1.0), (30000, BYPASS, 0.0)], 64);
    let back = 30000 + 100 + 480 + 3 * GRID..;
    assert_eq!(out.part(back.clone()).differs_at(&rig::<Late>(&settings).run(&input).part(back)), None);
}

/// Without Auto Gain the frame may skip whole cells when the knobs stand still.
/// Silence from the product makes the dry share directly audible on a constant input.
#[test]
fn frame_bypass_fades_back_without_another_knob_move() {
    #[derive(Default)]
    struct Mute<const DELAY: usize>;
    impl<const DELAY: usize> Effect for Mute<DELAY> {
        type Params = Params;
        fn latency(&self, _: &Params) -> usize {
            DELAY
        }
        fn process(&mut self, _: &Params, b: &mut Block) {
            for c in 0..b.channels() {
                b.io(c).1.fill(0.0);
            }
        }
    }

    static MINIMAL: PluginInfo = PluginInfo { params: &const {
        let [bypass, _, _, _, _, gain, level, mode, size] = params();
        [bypass, gain, level, mode, size]
    }, ..info(false) };

    fn check<const DELAY: usize>(cells: usize) {
        let input = Audio::make(3072, |_, _| 1.0);
        let start = 2048 + cells * GRID;
        for block in [17, 64, 3072] {
            let mut rig = Rig::new(product_of::<Mute<DELAY>>(&MINIMAL), &[], 48000.0, 2);
            let out = rig.play(&input, &[(1024, BYPASS, 1.0), (2048, BYPASS, 0.0)], block);
            for i in 1792_usize..3072 {
                let dry = (1.0 - i.saturating_sub(start) as f32 / 480.0).max(0.0);
                assert!((out.0[0][i] - dry).abs() < 1e-6, "latency {DELAY}, block {block}, sample {i}: expected {dry}, got {}", out.0[0][i]);
            }
        }
    }
    check::<0>(0);
    check::<1>(1);
    check::<32>(1);
    check::<33>(2);

    // Switch again at every point in the refill. A frame with Auto Gain visits every cell.
    let mut events = Vec::new();
    let mut at = 0;
    for bypass in super::rest::every_order(&[false, true], 4) {
        events.push((at, BYPASS, f64::from(bypass)));
        at += if bypass { 1024 } else { GRID };
    }
    events.push((at, BYPASS, 0.0));
    let input = Audio::make(at + 1024, |_, _| 1.0);
    let mut minimal = Rig::new(product_of::<Mute<33>>(&MINIMAL), &[], 48000.0, 2);
    let reference = rig::<Mute<33>>(&[]).play(&input, &events, 64);
    assert_eq!(minimal.play(&input, &events, 17).differs_at(&reference), None);
}

#[test]
fn frame_sound_from_before_bypass_does_not_come_out_on_return() {
    let key = Audio::noise(8000);
    let mut input = key.clone();
    input.0.iter_mut().for_each(|c| c[2000..].fill(0.0));
    let mut rig = side_rig::<Echo>(&[]);
    rig.side = Some(key); // keeps it from resting
    let out = rig.play(&input, &[(2000, BYPASS, 1.0), (4000, BYPASS, 0.0)], 64);
    assert!(out.part(4000..).worst_db(&Audio::new(4000)) < -120.0);
}

#[test]
fn frame_mix_and_output_math() {
    let input = Audio::noise(4000);
    let expected = Audio::make(4000, |c, i| {
        let dry = f64::from(input.0[c][i]);
        10_f64.powf(6.0 / 20.0) * (dry + 0.25 * (-dry - dry))
    });
    let out = rig::<Gain>(&[(MODE, 1.0), (MIX, 0.25), (OUTPUT, 0.625)]).run(&input); // 25 %, +6 dB
    assert!(out.worst_db(&expected) < -120.0);
}

#[test]
fn frame_moving_mix_output_or_delta_does_not_make_the_sound_jump() {
    let one = Audio::make(20000, |_, _| 1.0);
    for (knob, from, to) in [(MIX, 1.0, 0.0), (MIX, 0.0, 1.0), (OUTPUT, 0.5, 0.0), (OUTPUT, 0.5, 1.0), (DELTA, 0.0, 1.0), (DELTA, 1.0, 0.0)] {
        let out = rig::<Gain>(&[(MODE, 1.0), (knob, from)]).play(&one, &[(5000, knob, to)], 64);
        let last = f64::from(*out.0[0].last().unwrap()).abs(); // Output goes up to +24 dB
        assert!(largest_step(&out) < 0.01 * last.max(1.0), "{knob} to {to}");
    }
}

#[test]
fn frame_delta_gives_only_what_the_product_changed() {
    let input = Audio::noise(8000);
    let half = Audio::make(8000, |c, i| -0.5 * f64::from(input.0[c][i]));
    assert!(rig::<Gain>(&[(DELTA, 1.0), (MODE, 2.0)]).run(&input).worst_db(&half) < -120.0);
    assert!(rig::<Late>(&[(DELTA, 1.0)]).run(&input).worst_db(&Audio::new(8000)) < -120.0);
}

#[test]
fn frame_order_is_output_then_delta() {
    let (input, up) = (Audio::noise(8000), 10_f64.powf(6.0 / 20.0));
    let expected = Audio::make(8000, |c, i| (up - 1.0) * f64::from(input.0[c][i]));
    assert!(rig::<Gain>(&[(DELTA, 1.0), (OUTPUT, 0.625)]).run(&input).worst_db(&expected) < -120.0);
}

#[test]
fn frame_auto_gain_comes_close_to_the_same_loudness_within_18db() {
    let input = Audio::noise_of(12 * 48000, 0.05, 1);
    fn change<E: Effect>(input: &Audio, gain_db: f64, from: f64, to: f64) -> f64 {
        let out = rig::<E>(&[(GAIN, at_db(gain_db)), (AUTO, 1.0)]).run(input);
        let part = (from * 48000.0) as usize..(to * 48000.0) as usize;
        out.level_db(part.clone()) - input.level_db(part)
    }
    assert!(change::<Gain>(&input, -12.0, 11.0, 12.0).abs() < 0.2);
    assert!(change::<Gain>(&input, 12.0, 11.0, 12.0).abs() < 0.2);
    assert!((change::<Gain>(&input, -12.0, 1.95, 2.05) + 12.0 * (-1.0_f64).exp()).abs() < 0.3); // time constant of 2 seconds
    assert!((change::<Gain>(&input, -40.0, 11.0, 12.0) + 22.0).abs() < 0.2); // it turns up by at most 18 dB
    assert!((change::<Loud>(&input, 0.0, 11.0, 12.0) - 22.0).abs() < 0.2); // it turns down by at most 18 dB too
}

#[test]
fn frame_auto_gain_does_not_break_the_sound_at_any_accepted_rate() {
    let input = Audio::noise(50000);
    for rate in [1000.0, 2000.0, 8000.0, 22050.0, 384000.0] {
        let mut rig = rig::<Gain>(&[(AUTO, 1.0), (GAIN, at_db(0.0))]);
        rig.stop();
        assert!(rig.start(rate));
        assert!(rig.run(&input).worst_db(&input) < -60.0, "{rate} Hz"); // at 0 dB, so Auto gain stays at 0 dB too
        assert_eq!(rig.callbacks(), 0);
    }
}

#[test]
fn frame_auto_gain_does_not_move_at_60lufs_or_below() {
    let faint = Audio::noise_of(5 * 48000, 0.0005, 1); // about -70 LUFS
    assert_eq!(rig::<Gain>(&[(AUTO, 1.0), (GAIN, 0.5)]).run(&faint).differs_at(&rig::<Gain>(&[(GAIN, 0.5)]).run(&faint)), None);
}

#[test]
fn frame_loudness_matches_the_table_of_bs1770() {
    // The value for a 0 dBFS sine on one side only, computed with the coefficients of the table for 48 kHz
    for (hz, lufs) in [(38.135, -9.67), (997.0, -3.01), (10000.0, 0.34)] {
        for rate in [44100.0, 48000.0, 96000.0, 192000.0] {
            let (mut meter, block) = (Loudness::new(rate), (rate / 10.0) as usize);
            for n in 0..60 {
                let sine: Vec<f32> = (0..block).map(|i| (TAU * hz * (n * block + i) as f64 / rate).sin() as f32).collect();
                meter.add(&[&sine, &vec![0.0; block]]);
                meter.close_block();
            }
            assert!((meter.lufs() - lufs).abs() < 0.05, "at {rate} Hz, {hz} Hz is {}", meter.lufs());
        }
    }
}

#[test]
fn broken_value_nan_and_infinity_in_the_input_become_0() {
    let mut input = Audio::noise(20000);
    let (mut clean, mut dice) = (input.clone(), Dice(33));
    for k in 0..300 {
        let (c, i) = (dice.below(2), dice.below(20000));
        input.0[c][i] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY][k % 3];
        clean.0[c][i] = 0.0;
    }
    assert_eq!(rig::<Echo>(&[]).run(&input).differs_at(&rig::<Echo>(&[]).run(&clean)), None);
    let mut rig = side_rig::<Key>(&[]);
    rig.side = Some(input);
    assert_eq!(rig.run(&Audio::new(20000)).differs_at(&clean), None);
}

#[test]
fn broken_value_from_the_product_silences_the_cell_and_is_logged() {
    let input = Audio::noise(3000);
    for mode in [1.0, 2.0] {
        let mut rig = rig::<Broken>(&[(AUTO, 1.0)]);
        let out = rig.play(&input, &[(640, MODE, mode), (1280, MODE, 0.0)], 64);
        let expected = Audio::make(3000, |c, i| if (640..1280).contains(&i) { 0.0 } else { input.0[c][i].into() });
        assert_eq!(out.differs_at(&expected), None);
        assert!(rig.callbacks() > 0);
        rig.on_main_thread();
        let log = rig.take_log();
        assert!(log.contains(" 20 times"), "{log}");
    }
}

#[test]
fn broken_value_infinity_in_the_common_frame_silences_the_cell() {
    let mut rig = rig::<Gain>(&[(OUTPUT, 1.0)]); // +24 dB
    let out = rig.run(&Audio::make(640, |_, i| if i < 320 { 1e38 } else { 0.01 }));
    let expected = Audio::make(640, |_, i| if i < 320 { 0.0 } else { 0.01 * 10_f64.powf(24.0 / 20.0) });
    assert!(out.worst_db(&expected) < -120.0);
    assert!(rig.callbacks() > 0);
}

/// Auto gain follows from the loudness measured here. If the rounding depended on the length of a block, the sound would differ too
#[test]
fn frame_loudness_does_not_differ_by_one_bit_however_it_is_passed() {
    let sound = Audio::noise(48000);
    let measure = |cut: usize| {
        let mut loud = Loudness::new(48000.0);
        for block in (0..48000).step_by(4800) {
            for at in (block..block + 4800).step_by(cut) {
                loud.add(&sound.0.each_ref().map(|x| &x[at..(at + cut).min(block + 4800)]));
            }
            loud.close_block();
        }
        loud.lufs().to_bits()
    };
    for cut in [1, 7, 32] {
        assert_eq!(measure(cut), measure(4800), "{cut} samples at a time");
    }
}
