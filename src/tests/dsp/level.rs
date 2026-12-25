//! 音量で動く部品

use super::*;

#[test]
fn compressor_は_決めた割合で下げる() {
    let mut part = Compressor::default();
    part.prepare(&setup(FS));
    part.set(-20.0, 4.0, 0.0);
    part.speed(1.0, 50.0);
    for (level, want) in [(-40.0_f32, 0.0), (-20.0, 0.0), (-8.0, 9.0), (0.0, 15.0), (12.0, 24.0)] {
        part.reset();
        let key = 10.0_f32.powf(level / 20.0);
        let gain = (0..48000).fold(1.0, |_, _| part.next(key));
        assert!((-db(gain.into()) - want).abs() < 0.01, "{level} dB：{}（{want} のはず）", -db(gain.into()));
        assert!((f64::from(part.reduction()) - want).abs() < 0.01);
    }
    // 効き始めの幅では、傾きがなめらかに変わる
    part.set(-20.0, 4.0, 12.0);
    let line: Vec<f32> = (0..=400).map(|i| part.curve(-40.0 + i as f32 * 0.1)).collect();
    assert!(line.windows(2).all(|w| w[1] >= w[0]));
    let bends: Vec<f32> = line.windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect();
    assert!(bends.iter().all(|b| (-1e-4..0.0012).contains(b)), "角がない");
    assert!((part.curve(-20.0) - 0.75 * 12.0 / 8.0).abs() < 1e-4);
}

#[test]
fn compressor_の速さは_63_パーセントまでの時間() {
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
fn gate_は_小さい音で閉じ_境目でばたつかない() {
    let mut part = Gate::default();
    part.prepare(&setup(FS));
    part.set(-30.0, 6.0, -60.0);
    part.speed(0.5, 10.0, 20.0);
    let level = |db: f32| 10.0_f32.powf(db / 20.0);
    let run = |part: &mut Gate, key: f32, count: usize| (0..count).fold(0.0, |_, _| part.next(key));
    assert!(db(run(&mut part, level(-31.0), 9600).into()) < -59.9 && !part.is_open());
    assert!(db(run(&mut part, level(-29.0), 960).into()) > -0.1 && part.is_open());
    assert!(db(run(&mut part, level(-34.0), 48000).into()) > -0.01, "開いたあとは、6 dB 下がるまで閉じない");
    assert!(db(run(&mut part, level(-37.0), 470).into()) > -0.01, "10 ミリ秒は待つ");
    assert!(db(run(&mut part, level(-37.0), 48000).into()) < -59.9 && !part.is_open());
}

#[test]
fn limiter_は_1_サンプルも超えさせない() {
    for rate in [44100.0, 192000.0] {
        for look in [0.0, 0.2, 5.0] {
            let mut part = Limiter::default();
            part.prepare(&setup(rate), look);
            assert_eq!(part.latency(), (f64::from(look) * 0.001 * rate).round() as usize);
            let top = 10.0_f32.powf(-1.0 / 20.0);
            let mut most = 0.0_f32;
            for (n, x) in noise(9, 40000).as_chunks::<GRID>().0.iter().enumerate() {
                part.set(-1.0, [0.1, 20.0, 1000.0][n % 3]);
                // 大きさを、急に変える
                let gain = [0.1, 40.0, 1.0, 0.0, 8.0][n / 7 % 5];
                x.iter().for_each(|x| part.next(x.map(|x| x * gain)).iter().for_each(|y| most = most.max(y.abs())));
            }
            assert!(most <= top * 1.000_001 && most > top * 0.95, "{rate} {look}：{most} {top}");
        }
    }
}

#[test]
fn limiter_は_超えない音を変えず_下げるときもなめらか() {
    let mut part = Limiter::default();
    part.prepare(&setup(FS), 2.0);
    part.set(-1.0, 100.0);
    let x = noise(10, 4800);
    let y: Vec<[f32; 2]> = x.iter().map(|x| part.next(x.map(|x| x * 0.8))).collect();
    for i in 96..x.len() {
        assert_eq!(y[i], x[i - 96].map(|x| x * 0.8));
    }
    // 100 Hz の音を 12 dB 押し込んだときの、ひずみ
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
    println!("ひずみ：先読み 2 ミリ秒 {soft:.1} dB、先読みなし {hard:.1} dB");
    assert!(soft < -55.0, "{soft}");
}

#[test]
fn transient_は_頭と伸びを別々に動かす() {
    // 鳴り始めて、ゆっくり消える音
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
fn follower_と_smooth_は_同じ値に落ち着く() {
    for rate in [44100.0, 192000.0] {
        let (mut follower, mut smooth) = (Follower::default(), Smooth::default());
        follower.prepare(&setup(rate));
        smooth.prepare(&setup(rate));
        follower.set(10.0, 300.0);
        smooth.set(50.0);
        smooth.to(0.3);
        assert_eq!(smooth.next(), 0.3, "はじめは、すぐ着く");
        smooth.to(0.7);
        let long = (rate * 1.5) as usize;
        let (a, b) = (0..long).fold((0.0, 0.0), |_, _| (follower.next(0, -0.7), smooth.next()));
        assert!((a - 0.7).abs() < 1e-6 && (b - 0.7).abs() < 1e-6, "{a} {b}");
        let low = (0..(rate * 0.3) as usize).fold(0.0, |_, _| follower.next(0, 0.0));
        assert!((low - 0.7 * 0.367_88).abs() < 0.001, "{low}");
    }
}
