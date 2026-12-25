//! 波の形を曲げる部品

use super::*;

/// `hz` の音を強く曲げたとき、倍音ではない所（折り返し）が `top` Hz までにどれだけ出るか。倍音の合計に対する dB
pub(super) fn dirt(y: &[f32], hz: f64, rate: f64, top: f64) -> f64 {
    let n = y.len();
    let power = spectrum(y);
    // hz は、ちょうど目盛りの上に置く。窓は要らない
    let step = (hz * n as f64 / rate).round() as usize;
    let (mut clean, mut dirty) = (0.0, 0.0);
    for (i, power) in power.iter().enumerate().skip(1) {
        if i % step == 0 { clean += power } else if (i as f64) < top * n as f64 / rate { dirty += power }
    }
    10.0 * (dirty / clean).log10()
}
/// 目盛りの上に乗る高さ。奇数の目盛りにして、折り返しが倍音の上に重ならないようにする
pub(super) fn on_grid(hz: f64, rate: f64, n: usize) -> f64 {
    let step = (hz * n as f64 / rate / 2.0).round() * 2.0 + 1.0;
    step * rate / n as f64
}

#[test]
fn bend_は_そのまま曲げるより_にごりが少ない() {
    const N: usize = 16384;
    type Curve = fn(f32) -> f32;
    let curves: [(&str, Curve); 5] = [("tanh", f32::tanh), ("clip", curve::clip), ("tube", curve::tube), ("fold", curve::fold), ("頭打ち", |x| x.clamp(-1.0, 1.0))];
    for (name, curve) in curves {
        for about in [220.0, 1244.5, 5000.0] {
            let hz = on_grid(about, FS, N);
            let x = sine(hz, FS, 2 * N);
            let plain: Vec<f32> = x.iter().map(|x| curve(4.0 * x)).collect();
            let mut part = Bend::default();
            let bent: Vec<f32> = x.iter().map(|x| part.next(0, 4.0 * x, curve)).collect();
            let [a, b] = [&plain, &bent].map(|y| [10000.0, 20000.0].map(|top| dirt(&y[N..], hz, FS, top)));
            println!("{name} {hz:.0} Hz（10 kHz まで／20 kHz まで）：そのまま {:.1}／{:.1} dB、bend {:.1}／{:.1} dB", a[0], a[1], b[0], b[1]);
            assert!(b[0] < -100.0 || a[0] - b[0] > 12.0, "{name} {hz}：10 kHz まで {a:?} {b:?}");
            assert!(b[1] < -100.0 || a[1] - b[1] > 4.0, "{name} {hz}：20 kHz まで {a:?} {b:?}");
        }
    }
}

#[test]
fn bend_は_録音中は遅延_0_で_それでもにごりが少ない() {
    const N: usize = 16384;
    let mut part = Bend::default();
    part.prepare(&Setup { live: true, ..setup(FS) });
    assert_eq!(part.latency(), 0);
    let hz = on_grid(1244.5, FS, N);
    let x = sine(hz, FS, 2 * N);
    let plain: Vec<f32> = x.iter().map(|x| curve::clip(4.0 * x)).collect();
    let bent: Vec<f32> = x.iter().map(|x| part.next(0, 4.0 * x, curve::clip)).collect();
    let [a, b] = [&plain, &bent].map(|y| dirt(&y[N..], hz, FS, 10000.0));
    println!("録音中の bend：そのまま {a:.1} dB、部品 {b:.1} dB");
    assert!(a - b > 9.0, "{a} {b}");
}

#[test]
fn bend_は_小さい音を変えない() {
    let mut part = Bend::default();
    for hz in [100.0, 1000.0, 5000.0, 10000.0, 20000.0] {
        part.reset();
        let y: Vec<f32> = sine(hz, FS, 24000).into_iter().map(|x| part.next(0, 0.001 * x, f32::tanh)).collect();
        let (level, turn) = tone(&y[4800..], hz, FS);
        let (_, was) = tone(&sine(hz, FS, 24000)[4800..], hz, FS);
        let late = (was - turn).rem_euclid(360.0) / 360.0 * FS / hz;
        println!("{hz} Hz：{:.4} dB、{late:.2} サンプル遅れ", db(level) + 60.0);
        assert!((db(level) + 60.0).abs() < 0.001 && (0.5..1.3).contains(&late), "{hz} Hz");
    }
}

#[test]
fn 曲げ方は_小さい音をそのまま通す() {
    for (name, curve) in [("tube", curve::tube as fn(f32) -> f32), ("clip", curve::clip), ("fold", curve::fold), ("tape", curve::tape)] {
        for x in [-0.01_f32, -0.001, 0.0, 0.001, 0.01] {
            assert!((curve(x) - x).abs() <= 1e-4 * 0.01_f32.max(x.abs()), "{name} {x}");
        }
        // つながっている
        let mut before = curve(-4.0);
        for i in 1..=8000 {
            let now = curve(-4.0 + i as f32 * 0.001);
            assert!((now - before).abs() < 0.002, "{name}");
            before = now;
        }
    }
    assert_eq!((curve::mirror(-0.5), curve::clip(9.0), curve::clip(-9.0)), (0.5, 1.0, -1.0));
}

#[test]
fn crush_は_決めた段と間隔になる() {
    let (mut part, mut cx) = (Crush::default(), context(FS));
    part.prepare(&setup(FS));
    // 何もしない設定では、1 ビットも変えない
    let x = noise(1, 3200);
    for (n, x) in x.as_chunks::<GRID>().0.iter().enumerate() {
        at(&mut cx, n as i64);
        part.set(&cx, 24.0, 96000.0);
        x.iter().for_each(|x| assert!((part.next(0, x[0]) - x[0]).abs() < 1e-6));
    }
    part.reset();
    let mut y = Vec::new();
    for (n, x) in sine(50.0, FS, 48000).as_chunks::<GRID>().0.iter().enumerate() {
        at(&mut cx, n as i64);
        part.set(&cx, 4.0, 1000.0);
        y.extend(x.iter().map(|x| part.next(0, *x)));
    }
    let y = &y[9600..];
    assert!(y.iter().all(|y| (y * 8.0).fract() == 0.0), "4 ビットなら、8 分の 1 ずつ");
    let changes: Vec<usize> = (1..y.len()).filter(|i| y[*i] != y[i - 1]).collect();
    assert!(changes.len() > 300 && changes.windows(2).all(|w| (w[1] - w[0]) % 48 == 0), "1000 Hz なら、48 サンプルごと");
}
