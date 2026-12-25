//! 残響

use super::*;

/// 1 回たたいたあとの響き
fn hit(rate: f64, seconds: f64, set: impl Fn(&mut Reverb, &Context)) -> Vec<[f32; 2]> {
    let mut part = Reverb::default();
    part.prepare(&setup(rate));
    let mut cx = context(rate);
    let mut y = Vec::new();
    for n in 0..(seconds * rate) as usize / GRID {
        at(&mut cx, n as i64);
        set(&mut part, &cx);
        y.extend((0..GRID).map(|i| part.next(if n == 0 && i == 0 { [1.0, 1.0] } else { [0.0; 2] })));
    }
    y
}
/// 帯だけを取り出して、−5 dB から −35 dB までの傾きから、60 dB 下がる秒数を出す
fn length(y: &[[f32; 2]], rate: f64, hz: f32) -> f64 {
    let mut cut = [Filter::default(), Filter::default()];
    cut.iter_mut().for_each(|part| {
        part.prepare(&setup(rate));
        part.band_pass(hz, 1.4);
    });
    let power: Vec<f64> = y.iter().map(|y| {
        let v = cut[0].next(0, y[0]);
        f64::from(cut[1].next(0, v)).powi(2)
    }).collect();
    let mut rest: Vec<f64> = power.iter().rev().scan(0.0, |sum, p| { *sum += p; Some(*sum) }).collect();
    rest.reverse();
    let when = |down: f64| rest.iter().position(|p| 10.0 * (p / rest[0]).log10() < down).unwrap() as f64 / rate;
    (when(-35.0) - when(-5.0)) * 2.0
}

#[test]
fn reverb_の長さは_決めた秒数で_高さごとにも変えられる() {
    for rate in [44100.0, 96000.0] {
        for (seconds, size, motion) in [(0.5, 0.5, 0.0), (2.0, 1.0, 0.5), (4.0, 1.6, 1.0)] {
            let y = hit(rate, seconds * 1.3 + 0.3, |p, cx| {
                p.tone(1.5, 200.0, 0.4, 5000.0);
                p.set(cx, seconds as f32, size, motion);
            });
            let [low, mid, high] = [60.0, 1000.0, 13000.0].map(|hz| length(&y, rate, hz) / seconds);
            println!("{rate} Hz、{seconds} 秒、大きさ {size}：低い {low:.2} 倍、まん中 {mid:.2} 倍、高い {high:.2} 倍");
            assert!((mid - 1.0).abs() < 0.12 && (1.25..1.65).contains(&low) && (0.33..0.65).contains(&high));
        }
    }
}

#[test]
fn reverb_は_長さを変えても響きの大きさが変わらず_左右が違う() {
    let levels: Vec<f64> = [0.3, 1.0, 3.0, 12.0].into_iter().map(|seconds| {
        let mut part = Reverb::default();
        part.prepare(&setup(FS));
        let mut cx = context(FS);
        let mut y = Vec::new();
        for (n, x) in noise(1, (FS * (1.0 + seconds)) as usize).as_chunks::<GRID>().0.iter().enumerate() {
            at(&mut cx, n as i64);
            part.tone(1.0, 250.0, 1.0, 5000.0);
            part.set(&cx, seconds as f32, 1.0, 0.3);
            y.extend(x.iter().map(|x| part.next(*x)));
        }
        let end = &y[y.len() - 24000..];
        let mut together = Together::default();
        together.prepare(&setup(FS));
        end.iter().for_each(|y| together.next(*y));
        assert!(together.now().abs() < 0.35, "左右のそろい方 {}", together.now());
        let was = 1.0 / 3.0_f64.sqrt();
        db(end.iter().map(|y| rms(*y).powi(2)).sum::<f64>().div_euclid(1e-12) * 1e-12 / end.len() as f64) / 2.0 - db(was)
    }).collect();
    println!("入力に対する響きの大きさ {levels:.1?} dB");
    let (low, high) = levels.iter().fold((99.0, -99.0), |(low, high): (f64, f64), x| (low.min(*x), high.max(*x)));
    assert!(high - low < 2.0 && low > -6.0 && high < 3.0, "{levels:?}");
}

/// すぐに密になり、決まった高さだけが鳴り続けない
#[test]
fn reverb_は_密で_金属のように鳴らない() {
    let y = hit(FS, 3.0, |p, cx| {
        p.tone(1.0, 250.0, 1.0, 5000.0);
        p.set(cx, 3.0, 1.0, 0.5);
    });
    // 密さ：20 ミリ秒の中で、標準偏差を超える点の割合が、でたらめな音（31.7 %）と同じくらいか
    let dense = |at: f64| {
        let from = (at * FS) as usize;
        let part: Vec<f32> = y[from..from + 960].iter().map(|y| y[0]).collect();
        let level = rms(part.iter().copied());
        part.iter().filter(|x| f64::from(x.abs()) > level).count() as f64 / 960.0 / 0.317
    };
    let early: Vec<f64> = [0.03, 0.05, 0.08, 0.12, 0.2, 1.0].into_iter().map(dense).collect();
    println!("密さ（1 で、でたらめな音と同じ） {early:.2?}");
    assert!(early[3] > 0.8 && early[5] > 0.85);
    // 高さの偏り：1 秒後からの音で、いちばん強い目盛りが、周りの平均よりどれだけ強いか
    let power = spectrum(&y[48000..48000 + (1 << 15)].iter().map(|y| y[0]).collect::<Vec<_>>());
    let worst = (400..12000).map(|i| power[i] / (power[i - 100..i + 100].iter().sum::<f64>() / 200.0)).fold(0.0, f64::max);
    println!("飛び出した高さ {:.1} dB", 10.0 * worst.log10());
    assert!(10.0 * worst.log10() < 14.0); // でたらめな音でも、10 dB くらいは飛び出す
}

#[test]
fn reverb_は_大きさを動かしても音が跳ねない() {
    let y = {
        let mut part = Reverb::default();
        part.prepare(&setup(FS));
        let mut cx = context(FS);
        let mut y = Vec::new();
        for (n, x) in sine(200.0, FS, 96000).as_chunks::<GRID>().0.iter().enumerate() {
            at(&mut cx, n as i64);
            part.set(&cx, 1.0, 0.5 + ((n / 40) % 5) as f32 * 0.3, 0.0);
            part.wait((n / 100 % 3) as f32 * 40.0);
            y.extend(x.iter().map(|x| part.next([*x; 2])[0]));
        }
        y
    };
    let most = y.iter().fold(0.0_f32, |most, y| most.max(y.abs()));
    let jump = y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    let step = 2.0 * std::f32::consts::PI * 200.0 / 48000.0;
    assert!(jump < 1.5 * step * most, "{jump} {most}");
}
