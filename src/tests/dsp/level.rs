//! Parts that work by loudness

use super::*;

#[test]
fn compressor_turns_down_by_the_chosen_ratio() {
    let mut part = Compressor::default();
    part.prepare(&setup(FS));
    part.set(-20.0, 4.0, 0.0);
    part.speed(1.0, 50.0);
    for (level, want) in [(-40.0_f32, 0.0), (-20.0, 0.0), (-8.0, 9.0), (0.0, 15.0), (12.0, 24.0)] {
        part.reset();
        let key = 10.0_f32.powf(level / 20.0);
        let gain = (0..48000).fold(1.0, |_, _| part.next(key));
        assert!((-db(gain.into()) - want).abs() < 0.01, "{level} dB: {} (should be {want})", -db(gain.into()));
        assert!((f64::from(part.reduction()) - want).abs() < 0.01);
    }
    // within the knee, the slope changes smoothly
    part.set(-20.0, 4.0, 12.0);
    let line: Vec<f32> = (0..=400).map(|i| part.curve(-40.0 + i as f32 * 0.1)).collect();
    assert!(line.windows(2).all(|w| w[1] >= w[0]));
    let bends: Vec<f32> = line.windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect();
    assert!(bends.iter().all(|b| (-1e-4..0.0012).contains(b)), "there is no corner");
    assert!((part.curve(-20.0) - 0.75 * 12.0 / 8.0).abs() < 1e-4);
}

#[test]
fn compressor_speed_is_the_time_to_63_percent() {
    for rate in [44100.0, 96000.0] {
        let mut part = Compressor::default();
        part.prepare(&setup(rate));
        part.set(-20.0, 1000.0, 0.0);
        part.speed(10.0, 80.0);
        let when = |part: &mut Compressor, key: f32, until: &dyn Fn(f32) -> bool| (1..).find(|_| {
            part.next(key);
            until(part.reduction())
        });
        let full = 20.0 * 0.999;
        let up = when(&mut part, 1.0, &|down| down >= full * 0.632_12).unwrap();
        (0..rate as usize).for_each(|_| {
            part.next(1.0);
        });
        let down = when(&mut part, 0.0, &|down| down <= full * 0.367_88).unwrap();
        assert!((f64::from(up) / rate - 0.010).abs() < 0.0001 && (f64::from(down) / rate - 0.080).abs() < 0.0001, "{up} {down}");
    }
}

#[test]
fn gate_closes_on_a_quiet_sound_and_does_not_flutter_at_the_edge() {
    let mut part = Gate::default();
    part.prepare(&setup(FS));
    part.set(-30.0, 6.0, -60.0);
    part.speed(0.5, 10.0, 20.0);
    let level = |db: f32| 10.0_f32.powf(db / 20.0);
    let run = |part: &mut Gate, key: f32, count: usize| (0..count).fold(0.0, |_, _| part.next(key));
    assert!(db(run(&mut part, level(-31.0), 9600).into()) < -59.9 && !part.is_open());
    assert!(db(run(&mut part, level(-29.0), 960).into()) > -0.1 && part.is_open());
    assert!(db(run(&mut part, level(-34.0), 48000).into()) > -0.01, "once open, it does not close until 6 dB lower");
    assert!(db(run(&mut part, level(-37.0), 470).into()) > -0.01, "it waits for 10 ms");
    assert!(db(run(&mut part, level(-37.0), 48000).into()) < -59.9 && !part.is_open());
}

#[test]
fn limiter_does_not_let_a_single_sample_over() {
    for rate in [44100.0, 192000.0] {
        for look in [0.0, 0.2, 5.0] {
            let mut part = Limiter::default();
            part.prepare(&setup(rate), look);
            assert_eq!(part.latency(), (f64::from(look) * 0.001 * rate).round() as usize);
            let top = 10.0_f32.powf(-1.0 / 20.0);
            let mut most = 0.0_f32;
            for (n, x) in noise(9, 40000).as_chunks::<GRID>().0.iter().enumerate() {
                part.set(-1.0, [0.1, 20.0, 1000.0][n % 3]);
                // the size changes suddenly
                let gain = [0.1, 40.0, 1.0, 0.0, 8.0][n / 7 % 5];
                x.iter().for_each(|x| part.next(x.map(|x| x * gain)).iter().for_each(|y| most = most.max(y.abs())));
            }
            assert!(most <= top * 1.000_001 && most > top * 0.95, "{rate} {look}: {most} {top}");
        }
    }
}

#[test]
fn limiter_leaves_sound_below_the_limit_and_turns_down_smoothly() {
    let mut part = Limiter::default();
    part.prepare(&setup(FS), 2.0);
    part.set(-1.0, 100.0);
    let x = noise(10, 4800);
    let y: Vec<[f32; 2]> = x.iter().map(|x| part.next(x.map(|x| x * 0.8))).collect();
    for i in 96..x.len() {
        assert_eq!(y[i], x[i - 96].map(|x| x * 0.8));
    }
    // The distortion when a 1000 Hz sound is pushed in by 12 dB
    let clean = |look: f32| {
        let mut part = Limiter::default();
        part.prepare(&setup(FS), look);
        part.set(-1.0, 200.0);
        let y: Vec<f32> = sine(1000.0, FS, 96000).iter().map(|x| part.next([4.0 * x; 2])[0]).collect();
        let y = &y[48000..];
        let first = tone(y, 1000.0, FS).0;
        db((2..12).map(|k| tone(y, 1000.0 * f64::from(k), FS).0.powi(2)).sum::<f64>().sqrt() / first)
    };
    let (soft, hard) = (clean(2.0), clean(0.0));
    println!("distortion: with 2 ms of lookahead {soft:.1} dB, without lookahead {hard:.1} dB");
    assert!(soft < -55.0, "{soft}");
}

#[test]
fn transient_moves_the_attack_and_the_sustain_separately() {
    // a sound that starts and slowly dies away
    let hit = |i: usize| if i < 4800 { 0.0 } else { (-((i - 4800) as f32) / 9600.0).exp() };
    let run = |attack: f32, sustain: f32| {
        let mut part = Transient::default();
        part.prepare(&setup(FS));
        part.set(attack, sustain);
        let gains: Vec<f64> = (0..48000).map(|i| db(part.next(hit(i)).into())).collect();
        (gains[4800..5000].iter().copied().fold(0.0, |a: f64, b| if b.abs() > a.abs() { b } else { a }), gains[12000])
    };
    let (head, body) = run(12.0, 0.0);
    assert!(head > 8.0 && body.abs() < 1.5, "{head} {body}");
    let (head, body) = run(0.0, -12.0);
    assert!(head.abs() < 3.0 && body < -9.0, "{head} {body}");
    assert_eq!(run(0.0, 0.0), (0.0, 0.0));
}

#[test]
fn follower_and_smooth_settle_at_the_same_value() {
    for rate in [44100.0, 192000.0] {
        let (mut follower, mut smooth) = (Follower::default(), Smooth::default());
        follower.prepare(&setup(rate));
        smooth.prepare(&setup(rate));
        follower.set(10.0, 300.0);
        smooth.set(50.0);
        smooth.to(0.3);
        assert_eq!(smooth.next(), 0.3, "at first, it is there right away");
        smooth.to(0.7);
        let long = (rate * 1.5) as usize;
        let (a, b) = (0..long).fold((0.0, 0.0), |_, _| (follower.next(0, -0.7), smooth.next()));
        assert!((a - 0.7).abs() < 1e-6 && (b - 0.7).abs() < 1e-6, "{a} {b}");
        let low = (0..(rate * 0.3) as usize).fold(0.0, |_, _| follower.next(0, 0.0));
        assert!((low - 0.7 * 0.367_88).abs() < 0.001, "{low}");
    }
}

/// The sum of the squares in the window, added up anew for every sample
fn rms_by_hand(x: &[[f32; 2]], long: usize) -> Vec<f64> {
    let power = |x: &[f32; 2]| x.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / 2.0;
    (1..=x.len()).map(|end| (x[end.saturating_sub(long)..end].iter().map(power).sum::<f64>() / long as f64).sqrt()).collect()
}

#[test]
fn rms_is_the_root_of_the_mean_square_in_the_window() {
    for rate in [44100.0, 48000.0, 192000.0] {
        for window in [0.0, 1.0, 10.0] {
            let mut part = Rms::default();
            part.prepare(&setup(rate), window);
            let long = ((f64::from(window) * 0.001 * rate).round() as usize).max(1);
            assert_eq!((part.memory() * rate).round() as usize, long);
            // 120 dB between loud and quiet, and both sides different
            let x: Vec<[f32; 2]> = noise(11, 6000).iter().enumerate().map(|(i, [l, r])| [[1000.0, 1.0, 0.001][i / 700 % 3] * l, *r]).collect();
            for (i, (x, want)) in x.iter().zip(rms_by_hand(&x, long)).enumerate() {
                let got = f64::from(part.next(*x));
                assert!((got - want).abs() <= want * 1e-6, "{rate} {window} {i}: {got} {want}");
            }
        }
    }
}

#[test]
fn rms_of_plain_sounds() {
    let mut part = Rms::default();
    assert_eq!(part.next([1.0; 2]), 0.0, "before prepare()");
    part.prepare(&setup(FS), 10.0);
    let long = 480;
    let run = |part: &mut Rms, x: [f32; 2], count: usize| (0..count).map(|_| part.next(x)).collect::<Vec<f32>>();
    assert!(run(&mut part, [0.0; 2], 2 * long).iter().all(|y| *y == 0.0));
    // one click counts as long as it is in the window, and not a sample longer
    let click = part.next([1.0; 2]);
    assert!((f64::from(click) - (1.0 / long as f64).sqrt()).abs() < 1e-7);
    assert!(run(&mut part, [0.0; 2], long - 1).iter().all(|y| *y == click));
    assert_eq!(part.next([0.0; 2]), 0.0);
    // a steady sound. The window begins full of silence
    part.reset();
    let steady = run(&mut part, [0.5; 2], 2 * long);
    assert!((steady[long / 2 - 1] - 0.5 * 0.5_f32.sqrt()).abs() < 1e-6 && steady[long - 1..].iter().all(|y| *y == 0.5));
    // opposite sides do not cancel, and one side alone is 3 dB less
    assert!(run(&mut part, [0.5, -0.5], long)[long - 1] == 0.5 && (run(&mut part, [0.5, 0.0], long)[long - 1] - 0.5 * 0.5_f32.sqrt()).abs() < 1e-6);
    // a sine
    let sine = sine(1000.0, FS, 4800).iter().map(|x| part.next([*x; 2])).last().unwrap();
    assert!((sine - 0.5_f32.sqrt()).abs() < 1e-4, "{sine}");
}

/// Something broken, or very loud, leaves no trace once it is out of the window. After a long time nothing has added up either
#[test]
fn rms_forgets_what_has_left_the_window() {
    let (mut used, mut new) = (Rms::default(), Rms::default());
    [&mut used, &mut new].iter_mut().for_each(|part| part.prepare(&setup(FS), 7.0));
    for (i, x) in noise(12, 2_000_000).into_iter().enumerate() {
        used.next(x.map(|x| x * [1e-4, 1.0, 3e4, 1e-9][i / 1000 % 4]));
    }
    for broken in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX] {
        assert!(used.next([broken, 0.1]).is_finite());
    }
    let long = (0.007 * FS) as usize;
    for (i, x) in noise(13, 3 * long).into_iter().enumerate() {
        let (a, b) = (used.next(x), new.next(x));
        assert!(i + 1 < long || a.to_bits() == b.to_bits(), "{i}: {a} {b}");
    }
}
