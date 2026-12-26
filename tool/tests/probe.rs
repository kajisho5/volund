//! What volund listen measures of a product, with products so simple that the answer can be worked out by hand (docs/spec.md 16.1)

use crate::probe::{Probe, STEPS, Way, from_db, note, to_db};
use crate::through::changes;
use crate::value::table;
use std::convert::Infallible;
use std::f64::consts::{PI, TAU};

const RATE: u32 = 48000;

/// Each sample of each channel through `one`, which gets a memory that starts empty
fn probe_with(rate: u32, late: usize, tail: f64, mut make: impl FnMut() -> Box<dyn FnMut(f64) -> f64>) -> Probe {
    let mut send = |sound: Vec<Vec<f32>>| -> Result<_, Infallible> {
        Ok(sound.iter().map(|x| {
            let mut one = make();
            x.iter().map(|x| one(f64::from(*x)) as f32).collect()
        }).collect())
    };
    let Ok(probe) = Way { rate, channels: 2, late, tail, send: &mut send }.probe();
    probe
}
fn simple(one: fn(f64) -> f64) -> Probe {
    probe_with(RATE, 0, 0.0, || Box::new(one))
}
#[track_caller]
fn near(found: f64, wanted: f64, by: f64) {
    assert!((found - wanted).abs() <= by, "{found} and not {wanted}");
}

#[test]
fn a_gain() {
    for rate in [44100, 48000, 96000, 192_000] {
        let probe = probe_with(rate, 0, 0.0, || Box::new(|x| x * 0.5));
        let half = to_db(0.5); // −6.02 dB
        near(probe.level[0], -18.0, 0.01);
        near(probe.level[1] - probe.level[0], half, 0.01);
        for tone in &probe.tones {
            near(tone.out - tone.sent, half, 0.001);
            near(tone.spectrum.iter().copied().fold(-200.0, f64::max), tone.out, 1.5); // the image shows it as loud as it is
            assert_eq!((tone.thd, tone.rest), (0.0, 0.0), "{rate} {tone:?}");
        }
        let steps: Vec<u32> = probe.response.iter().map(|one| one.0).collect();
        assert!(steps.len() > 120 && STEPS.iter().all(|hz| steps.contains(hz)), "{rate}: {steps:?}");
        probe.response.iter().for_each(|(_, gain)| near(to_db(*gain), half, 0.01));
        assert_eq!((probe.alias, probe.intermod, probe.noise), (None, None, 0.0));
        assert_eq!((probe.pulse.first, probe.pulse.largest, probe.pulse.falls), (Some(0), Some(0), Some(0.0)));
        assert_eq!(probe.pulse.arrivals, [(0, 0.5)]);
        near(probe.swing.quiet, half, 0.01);
        near(probe.swing.loud, half, 0.01);
        assert_eq!((probe.swing.attack, probe.swing.release), (None, None));
        let [before, after] = probe.alike.map(Option::unwrap);
        near(before, after, 1e-6);
        assert!((0.3..0.9).contains(&before), "left and right are neither the same nor strangers: {before}");
    }
}

#[test]
fn a_filter() {
    // Half the way to the new value in each step: at every frequency its gain can be written down
    let probe = probe_with(RATE, 0, 0.0, || {
        let mut last = 0.0;
        Box::new(move |x| {
            last += 0.5 * (x - last);
            last
        })
    });
    for (hz, gain) in &probe.response {
        let turn = TAU * f64::from(*hz) / f64::from(RATE);
        let wanted = 0.5 / (1.0 - turn.cos() + 0.25).sqrt();
        near(to_db(*gain), to_db(wanted), 0.01);
    }
    assert_eq!(probe.tones[0].thd, 0.0);
}

#[test]
fn a_clipper() {
    let probe = simple(|x| x.clamp(-0.25, 0.25));
    // −18 dBFS is 0.126 and passes. −6 dBFS is 0.501 and is cut at 0.25: every period is the same 48 samples
    assert_eq!(probe.tones[0].thd, 0.0);
    let size = from_db(-6.0);
    let part = |k: f64| (0..48).map(|i| f64::from(i) * TAU / 48.0).map(|x| (size * x.sin()).clamp(-0.25, 0.25) * (k * x).sin()).sum::<f64>() / 24.0;
    let first = part(1.0);
    let edge = (0.25 / size).asin();
    near(first, 2.0 * size / PI * (edge + edge.sin() * edge.cos()), 0.001); // that of a sine that is not in samples
    let tone = &probe.tones[1];
    near(tone.out, to_db(first), 0.001);
    let harmonics: Vec<f64> = (2..=10).map(|k| if k % 2 == 0 { 0.0 } else { (part(f64::from(k)) / first).abs() }).collect();
    assert_eq!(tone.harmonics.len(), harmonics.len());
    tone.harmonics.iter().zip(&harmonics).for_each(|(found, wanted)| near(*found, *wanted, 1e-4));
    near(tone.thd, harmonics.iter().map(|x| x * x).sum::<f64>().sqrt(), 1e-4);
    // The harmonics above the 10th, and those that did not fit below half the rate
    assert!((0.005..0.05).contains(&tone.rest), "{}", tone.rest);
    assert!(probe.intermod.is_some_and(|share| share > 1e-4));
}

#[test]
fn aliasing_is_what_does_not_fit() {
    // The third harmonic of 7 kHz is 21 kHz and fits at 48 kHz: no aliasing. The 5th is 35 kHz and comes back as 13 kHz
    let third = simple(|x| x - 0.2 * x * x * x);
    assert_eq!(third.alias, None, "{third:?}");
    // cos 5a = 16 cos⁵a − 20 cos³a + 5 cos a, so size⁵/16 of the 5th harmonic comes out of x⁵
    let fifth = simple(|x| x + 0.5 * x.powi(5));
    let size = from_db(-6.0);
    let first = size + 0.5 * size.powi(5) * 10.0 / 16.0;
    near(to_db(fifth.alias.unwrap()), to_db(0.5 * size.powi(5) / 16.0 / first), 0.05);
    // cos 9a, as a polynomial of cos a: only the 9th harmonic, 63 kHz, which comes back as 15 kHz
    let ninth = simple(|x| {
        let x = x / 0.5011872336272722; // −6 dB
        let nine = x * (9.0 + x * x * (-120.0 + x * x * (432.0 + x * x * (-576.0 + x * x * 256.0))));
        0.5 * (x + 0.01 * nine)
    });
    near(to_db(ninth.alias.unwrap()), -40.0, 0.05);
}

#[test]
fn a_product_that_takes_time() {
    // Half as loud for the first 0.15 s. By then, a product that says that nothing goes on has to sound as it goes on sounding
    let probe = probe_with(RATE, 0, 0.0, || {
        let mut at = 0;
        Box::new(move |x| {
            at += 1;
            if at < 7200 { x * 0.5 } else { x }
        })
    });
    probe.tones.iter().for_each(|tone| near(tone.out, tone.sent, 0.001));
    near(probe.response[0].1, 1.0, 0.001);
}

#[test]
fn what_moves_is_not_a_harmonic() {
    // The level goes up and down 3.3 times a second and at random: that is everywhere next to the tone, but it is no distortion
    let probe = probe_with(RATE, 0, 0.0, || {
        let (mut at, mut dice, mut slow) = (0.0, 1_u32, 0.0);
        Box::new(move |x| {
            at += 1.0;
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            slow += 0.01 * (f64::from(dice as i32) / 2_147_483_648.0 - slow);
            x * (1.0 + 0.3 * (TAU * 3.3 * at / 48000.0).sin() + slow)
        })
    });
    let tone = &probe.tones[1];
    assert!(tone.thd < 1e-4 && tone.rest > 0.1, "{} {}", tone.thd, tone.rest);
    assert_eq!((probe.alias, probe.intermod), (None, None));
}

#[test]
fn two_tones_that_mix() {
    // (a sin x + a sin y)² has a² cos(x − y) in it: at 1 kHz, the distance of the two
    let probe = simple(|x| x + 0.1 * x * x);
    let size = from_db(-12.0);
    near(to_db(probe.intermod.unwrap()), to_db(0.1 * size * size / (size * 2.0_f64.sqrt())), 0.02);
    let plain = simple(|x| x);
    assert_eq!(plain.intermod, None);
}

/// Repeats what comes in after `long` samples, and what it repeated again, each time by `back`
fn echo(long: usize, dry: f64, back: f64) -> Box<dyn FnMut(f64) -> f64> {
    let (mut line, mut at) = (vec![0.0; long], 0);
    Box::new(move |x| {
        let old = line[at];
        line[at] = x + old * back;
        at = (at + 1) % long;
        dry * x + old
    })
}

#[test]
fn a_delay() {
    let probe = probe_with(RATE, 0, 3.0, || echo(4800, 1.0, 0.5));
    // 100 ms apart, each half as loud as the one before
    let places: Vec<usize> = probe.pulse.arrivals.iter().map(|one| one.0).collect();
    assert_eq!(places, [0, 4800, 9600, 14400, 19200, 24000, 28800, 33600]);
    let sizes: Vec<f64> = probe.pulse.arrivals.iter().map(|one| one.1).collect();
    assert_eq!(sizes, [1.0, 1.0, 0.5, 0.25, 0.125, 0.0625, 0.03125, 0.015_625]);
    // What is left after the nth repeat, of 1 + 4/3 in all, is 4/3 of 4^-n: −60 dB after the 10th
    assert_eq!(probe.pulse.falls, Some(1.0));
    assert_eq!((probe.pulse.first, probe.pulse.largest), (Some(0), Some(0)));
    assert_eq!(probe.response.iter().map(|one| one.0).collect::<Vec<_>>(), STEPS); // not closer together, because it sounds for long

    // Only the repeat, and it says so
    let late = probe_with(RATE, 300, 0.0, || echo(300, 0.0, 0.0));
    assert_eq!((late.pulse.first, late.pulse.largest, late.pulse.falls), (Some(300), Some(300), Some(300.0 / 48000.0)));
    near(late.level[1], late.level[0], 0.001);
    near(late.swing.quiet, 0.0, 0.01);
    assert_eq!(late.swing.attack, None);
    // What goes in and what comes out are laid over each other, however late it is
    let later = probe_with(RATE, 24000, 0.0, || echo(24000, 0.0, 0.0));
    near(later.level[1], later.level[0], 1e-6);
}

#[test]
fn what_dies_away_without_repeats() {
    // A slope has one start, and the places further down are not new arrivals
    let slope = probe_with(RATE, 0, 0.0, || {
        let mut last = 0.0;
        Box::new(move |x| {
            last = 0.999 * last + x;
            last
        })
    });
    assert_eq!(slope.pulse.arrivals, [(0, 1.0)]);
    // 86 dB below the pulse, but it goes on for seconds. In all it is a² / (1 − g²) = 1.8e-4 of the pulse, and 1e-6 of it is left after n samples
    let (a, g) = (5e-5_f64, (-1.0_f64 / 144_000.0).exp());
    let long = probe_with(RATE, 0, 0.0, || {
        let mut last = 0.0;
        Box::new(move |x| {
            let now = x + last;
            last = g * last + a * x;
            now
        })
    });
    let all = a * a / (1.0 - g * g);
    let wanted = (all / (1e-6 * (1.0 + all))).ln() / 2.0 * 3.0;
    near(long.pulse.falls.unwrap(), wanted, 0.05);
}

#[test]
fn a_reverb_longer_than_it_says() {
    // It says that it ends at once. What is left after the nth repeat is 0.93^2n: −60 dB after the 96th, in 9.6 s
    let probe = probe_with(RATE, 0, 0.0, || echo(4800, 0.0, 0.93));
    assert_eq!(probe.pulse.falls, Some(9.6));
    // After 20 s this is only 17 dB down
    let probe = probe_with(RATE, 0, 0.0, || echo(4800, 0.0, 0.99));
    assert_eq!(probe.pulse.falls, None);
}

#[test]
fn nothing_comes_out() {
    let probe = simple(|_| 0.0);
    assert_eq!((probe.pulse.first, probe.pulse.falls), (None, None));
    assert!(probe.level[1] == f64::NEG_INFINITY && probe.tones[0].out == f64::NEG_INFINITY && probe.tones[0].thd == 0.0);
    assert_eq!((probe.alias, probe.intermod), (None, None));
}

#[test]
fn a_noise_of_its_own() {
    let probe = probe_with(RATE, 0, 0.0, || {
        let mut up = false;
        Box::new(move |x| {
            up = !up;
            x + if up { 0.001 } else { -0.001 }
        })
    });
    near(probe.noise, 0.001, 1e-6);
    // It is not taken for an answer to the pulse
    assert_eq!((probe.pulse.arrivals.len(), probe.pulse.falls), (1, Some(0.0)));
}

#[test]
fn a_compressor() {
    // Turns down by 12 dB while it is loud, with 10 ms on the way down and 100 ms on the way back. The gain in dB moves
    // like the charge of a capacitor, so after one of these times it is 63 % there. It says that it is 480 samples late
    let probe = probe_with(RATE, 480, 0.0, || {
        let (mut top, mut gain, mut line) = (0.0_f64, 0.0_f64, echo(480, 0.0, 0.0));
        Box::new(move |x| {
            let x = line(x);
            top = x.abs().max(top * 0.99); // follows the peaks and lets go within a few ms
            let goal = if top > 0.15 { -12.0 } else { 0.0 };
            let ms = if goal < gain { 10.0 } else { 100.0 };
            gain += (goal - gain) * (1.0 - (-1.0_f64 / (ms * 48.0)).exp());
            x * from_db(gain)
        })
    });
    near(probe.swing.quiet, 0.0, 0.05);
    near(probe.swing.loud, -12.0, 0.05);
    near(probe.swing.attack.unwrap(), 0.010, 0.001);
    near(probe.swing.release.unwrap(), 0.100, 0.005);
}

#[test]
fn one_note() {
    for (hz, rate) in [(110.0, 48000), (110.0, 44100), (445.0, 48000), (1761.0, 96000), (3521.0, 44100)] {
        let up = rate as usize;
        let wanted = if hz == 445.0 { 440.0 } else { hz };
        // 20 ms until it is there, and after the key goes up 60 dB down in 0.3 s. The second harmonic is a quarter
        let one = |i: usize| {
            let t = i as f64 / f64::from(rate);
            let size = 0.5 * (1.0 - (-t / 0.02).exp()) * if i < up { 1.0 } else { 0.001_f64.powf((t - 1.0) / 0.3) };
            let turn = TAU * hz * t;
            (size * (turn.sin() + 0.25 * (2.0 * turn + 0.4).sin())) as f32
        };
        let sound = vec![(0..2 * up).map(one).collect::<Vec<f32>>()];
        let found = note(&sound, rate, wanted, up);
        near(1200.0 * (found.hz.unwrap() / hz).log2(), 0.0, 0.5); // cents
        near(to_db(found.out), to_db(0.5 / 2.0_f64.sqrt() * (1.0_f64 + 0.0625).sqrt()), 0.2); // 50 ms are not whole periods
        near(found.attack.unwrap(), 0.02, 0.006);
        near(found.release.unwrap(), 0.3, 0.012);
        near(to_db(found.harmonics[0]), to_db(0.25), 0.1);
        assert!(found.harmonics[1] < 0.003, "{:?}", found.harmonics);
    }
    // A key that goes up and changes nothing
    let forever: Vec<f32> = (0..96000).map(|i| (TAU * 440.0 * f64::from(i) / 48000.0).sin() as f32).collect();
    assert_eq!(note(&[forever], RATE, 440.0, 48000).release, None);
    // Neither silence nor noise has a pitch
    assert_eq!(note(&[vec![0.0; 96000]], RATE, 440.0, 48000).hz, None);
    let mut dice = 1_u32;
    let noise = (0..96000).map(|_| {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        dice as i32 as f32 / 4_294_967_296.0
    });
    assert_eq!(note(&[noise.collect()], RATE, 440.0, 48000).hz, None);
}

#[test]
fn what_changed_between_two_builds() {
    let one = |db: f64, ms: f64, alias: Option<f64>| {
        table([
            ("response_db", table([("100", 0.0.into()), ("1000", db.into())])), ("alias_db", alias.map_or(crate::value::Value::Null, Into::into)),
            ("swing", table([("attack_ms", ms.into())])), ("settings", crate::value::Value::List(vec![db.into()])),
        ])
    };
    assert!(changes(&one(1.0, 10.0, None), &one(1.0, 10.0, None)).is_empty());
    let all = changes(&one(1.5, 40.0, Some(-70.0)), &one(1.0, 10.0, None));
    let names: Vec<&str> = all.iter().map(|change| change.what.as_str()).collect();
    // What was not there before comes first. 4 times as long is 12 dB, more than the half dB
    assert_eq!(names, ["alias_db", "swing.attack_ms", "response_db.1000"]);
    near(all[1].size, 12.04, 0.01);
}
