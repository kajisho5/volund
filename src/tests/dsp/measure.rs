//! 音を測る部品

use super::*;

#[test]
fn fft_は_定義どおりの計算と同じで_元に戻せる() {
    for size in [2, 4, 64, 1024] {
        let mut fft = Fft::default();
        fft.prepare(&setup(FS), size);
        assert_eq!(fft.size(), size);
        let x = noise(1, size);
        let (mut re, mut im): (Vec<f32>, Vec<f32>) = x.iter().map(|x| (x[0], x[1])).unzip();
        fft.forward(&mut re, &mut im);
        for k in [0, 1, size / 3, size - 1] {
            let (mut r, mut i) = (0.0, 0.0);
            for (n, x) in x.iter().enumerate() {
                let (sin, cos) = (-2.0 * PI * ((k * n) % size) as f64 / size as f64).sin_cos();
                let [a, b] = x.map(f64::from);
                (r, i) = (r + a * cos - b * sin, i + a * sin + b * cos);
            }
            assert!((r - f64::from(re[k])).hypot(i - f64::from(im[k])) < 1e-4, "{size} {k}");
        }
        fft.back(&mut re, &mut im);
        for (x, (re, im)) in x.iter().zip(re.iter().zip(&im)) {
            assert!((x[0] - re).abs() < 1e-6 && (x[1] - im).abs() < 1e-6, "{size}");
        }
    }
}

fn play(part: &mut Loudness, rate: f64, level: f64, seconds: f64) {
    let gain = 10.0_f64.powf(level / 20.0) as f32;
    sine(1000.0, rate, (seconds * rate) as usize).into_iter().for_each(|x| part.next([x * gain; 2]));
}

/// 規格の試験の音（EBU Tech 3341 の 1〜5）。答えは、どれも −23 か −33 から 0.1 以内
#[test]
fn loudness_は_規格の試験に合う() {
    type Case = (&'static str, &'static [(f64, f64)], f64);
    let cases: [Case; 5] = [
        ("1", &[(-23.0, 20.0)], -23.0),
        ("2", &[(-33.0, 20.0)], -33.0),
        ("3", &[(-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0)], -23.0),
        ("4", &[(-72.0, 10.0), (-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0), (-72.0, 10.0)], -23.0),
        ("5", &[(-26.0, 20.0), (-20.0, 20.1), (-26.0, 20.0)], -23.0),
    ];
    for (rate, count) in [(48000.0, 5), (44100.0, 1), (96000.0, 1)] {
        for (name, sounds, want) in &cases[..count] {
            let mut part = Loudness::default();
            part.prepare(&setup(rate));
            sounds.iter().for_each(|(level, seconds)| play(&mut part, rate, *level, *seconds));
            assert!((f64::from(part.integrated()) - *want).abs() <= 0.1, "{rate} Hz 試験 {name}：{}", part.integrated());
            if sounds.len() == 1 {
                assert!((f64::from(part.momentary()) - *want).abs() <= 0.1 && (f64::from(part.short_term()) - *want).abs() <= 0.1);
            }
        }
    }
    let mut part = Loudness::default();
    part.prepare(&setup(FS));
    assert_eq!(part.integrated(), f32::NEG_INFINITY);
    play(&mut part, FS, -200.0, 1.0);
    assert_eq!(part.integrated(), f32::NEG_INFINITY);
}

/// サンプルの間に頂点が来る音（EBU Tech 3341 の 15〜18 と同じ考え方）
#[test]
fn true_peak_は_サンプルの間の頂点を測る() {
    let mut part = TruePeak::default();
    part.prepare(&setup(FS));
    for (hz, turn) in [(12000.0, 45.0_f64), (8000.0, 60.0), (6000.0, 22.5), (997.0, 0.0), (18000.0, 10.0), (20000.0, 0.0)] {
        part.reset();
        let x: Vec<f32> = (0..9600).map(|i| (0.5 * (2.0 * PI * hz / FS * f64::from(i) + turn.to_radians()).sin()) as f32).collect();
        let most = x.iter().map(|x| part.next(0, *x)).skip(64).fold(0.0, f32::max);
        let plain = x.iter().fold(0.0_f32, |most, x| most.max(x.abs()));
        let off = db(f64::from(most) / 0.5);
        println!("{hz} Hz：サンプルだけ {:.2} dB、部品 {off:.2} dB", db(f64::from(plain) / 0.5));
        assert!((-0.4..0.2).contains(&off), "{hz} Hz {off}");
    }
}

#[test]
fn together_は_そろい方を答える() {
    let mut part = Together::default();
    part.prepare(&setup(FS));
    for (name, make, want) in [
        ("同じ", (|x| [x[0], x[0]]) as fn([f32; 2]) -> [f32; 2], 1.0),
        ("逆", |x| [x[0], -x[0]], -1.0),
        ("別", |x| x, 0.0),
        ("片方だけ", |x| [x[0], 0.0], 0.0),
    ] {
        part.reset();
        noise(5, 96000).into_iter().for_each(|x| part.next(make(x)));
        assert!((part.now() - want).abs() < 0.03, "{name} {}", part.now());
    }
}
