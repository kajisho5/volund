//! 音を遅らせて作る部品

use super::*;

/// 格子の頭ごとに `control`、1 サンプルごとに `next`
fn run<P>(part: &mut P, rate: f64, x: &[f32], control: impl Fn(&mut P, &Context, usize), next: impl Fn(&mut P, f32) -> f32) -> Vec<f32> {
    let mut cx = context(rate);
    let mut y = Vec::new();
    for (n, x) in x.chunks(GRID).enumerate() {
        at(&mut cx, n as i64);
        control(part, &cx, n);
        y.extend(x.iter().map(|x| next(part, *x)));
    }
    y
}

#[test]
fn delay_は_サンプルの間も正しく読む() {
    let mut part = Delay::default();
    part.prepare(&setup(FS), 0.1);
    let x = noise(1, 9600);
    for (i, now) in x.iter().enumerate() {
        part.write(0, now[0]);
        for late in [0, 1, 777, 4800] {
            assert_eq!(part.read(0, late as f64), if i >= late { x[i - late][0] } else { 0.0 });
        }
    }
    for (hz, by, turned) in [(1000.0, 0.001, 0.01), (5000.0, 0.05, 0.3)] {
        for late in [10.25, 10.5, 333.7] {
            part.reset();
            let x = sine(hz, FS, 24000);
            let y: Vec<f32> = x.iter().map(|x| part.next(0, *x, late)).collect();
            let (level, turn) = tone(&y[4800..], hz, FS);
            let was = tone(&x[4800..], hz, FS).1;
            let slip = (was - turn - late * hz / FS * 360.0 + 180.0).rem_euclid(360.0) - 180.0;
            assert!(db(level).abs() < by && slip.abs() < turned, "{hz} Hz {late}：{} dB {slip} 度", db(level));
        }
    }
}

#[test]
fn echo_は_決めた間隔と量で繰り返す() {
    let mut part = Echo::default();
    part.prepare(&setup(FS), 1.0);
    part.set(0.1, 0.5, 0.0);
    part.reset();
    let play = |part: &mut Echo| -> Vec<[f32; 2]> { (0..24000).map(|i| part.next(if i == 0 { [1.0, 0.0] } else { [0.0; 2] })).collect() };
    let y = play(&mut part);
    assert_eq!(y[4800], [1.0, 0.0]);
    assert_eq!((y[9600], y[14400], y[9601]), ([0.5, 0.0], [0.25, 0.0], [0.0; 2]));
    // 左右に跳ね返り、繰り返すたびに高い所が減る
    part.tone(200.0, 5000.0);
    part.set(0.1, 0.5, 1.0);
    part.reset();
    let y = play(&mut part);
    let level = |n: usize, c: usize| peak_of(&y[n * 4800 - 20..n * 4800 + 300], c);
    assert!(level(1, 0) > 0.4 && level(1, 1) < 1e-6 && level(2, 1) > 0.05 && level(2, 0) < 1e-6 && level(3, 0) > 0.01);
}
fn peak_of(y: &[[f32; 2]], c: usize) -> f32 {
    y.iter().fold(0.0, |most, y| most.max(y[c].abs()))
}

#[test]
fn echo_は_間隔を変えても_音が途切れず高さも揺れない() {
    let mut part = Echo::default();
    part.prepare(&setup(FS), 1.0);
    let y = run(&mut part, FS, &sine(441.0, FS, 48000), |p, _, n| p.set(if n < 700 { 0.31 } else { 0.1734 }, 0.0, 0.0), |p, x| p.next([x; 2])[0]);
    let step = 2.0 * PI * 441.0 / FS;
    let jump = y[15200..].windows(2).map(|w| f64::from((w[1] - w[0]).abs())).fold(0.0, f64::max);
    assert!(jump < 1.05 * step, "{jump} {step}");
}

#[test]
fn chorus_と_phaser_は_揺れの幅と打ち消しが決めたとおり() {
    let mut part = Chorus::default();
    part.prepare(&setup(FS));
    // 揺れなし、1 声なら、ただの遅れ
    let x: Vec<f32> = noise(2, 9600).iter().map(|x| x[0]).collect();
    let y = run(&mut part, FS, &x, |p, cx, _| p.set(cx, 1.0, 5.0, 0.0, 0.0, 1), |p, x| p.next(0, x));
    assert_eq!(y[1000], x[1000 - 241]);
    // フェイザー：止めておくと、2 段ごとに 1 か所を打ち消す
    let mut part = Phaser::default();
    part.prepare(&setup(FS));
    let mut click = vec![0.0; 48000];
    click[0] = 1.0;
    let y = run(&mut part, FS, &click, |p, cx, _| p.set(cx, 0.0, 800.0, 800.0, 4, 0.0), |p, x| p.next(0, x));
    let half: Vec<f32> = y.iter().zip(&click).map(|(y, x)| 0.5 * (x + y)).collect();
    let power = spectrum(&half[..32768]);
    let deep: Vec<usize> = (14..13600).filter(|i| power[*i] < 0.001).collect();
    let places = 1 + deep.windows(2).filter(|w| w[1] - w[0] > 60).count();
    assert!(places == 2, "{places} か所");
}

#[test]
fn pitch_は_半音の数だけ高さを変える() {
    for semitones in [-12, -5, 0, 7, 12] {
        let mut part = Pitch::default();
        part.prepare(&setup(FS));
        let y = run(&mut part, FS, &sine(300.0, FS, 44800), |p, cx, _| p.set(cx, semitones as f32), |p, x| p.next(0, x));
        let y = &y[12032..];
        let want = 300.0 * 2.0_f64.powf(f64::from(semitones) / 12.0);
        // いちばん強い所を探す
        let power = spectrum(y);
        let best = (1..power.len()).max_by(|a, b| power[*a].total_cmp(&power[*b])).unwrap() as f64 * FS / y.len() as f64;
        assert!((best / want - 1.0).abs() < 0.03, "{semitones} 半音：{best:.1} Hz（{want:.1} のはず）");
        let level = db(rms(y.iter().copied()) * 2.0_f64.sqrt());
        assert!((-4.0..0.5).contains(&level), "{semitones} 半音の大きさ {level}");
    }
}

#[test]
fn widen_は_左右を足した音を変えない() {
    let mut part = Widen::default();
    part.prepare(&setup(FS));
    part.set(1.0);
    let x = noise(3, 48000);
    let (mut mid, mut side) = (Vec::new(), Vec::new());
    for x in &x {
        let one = [x[0]; 2];
        let y = part.next(one);
        assert!((y[0] + y[1] - 2.0 * one[0]).abs() < 3e-7);
        let [m, s] = to_mid_side(y);
        mid.push(m);
        side.push(s);
    }
    let [mid, side] = [mid, side].map(|x| db(rms(x)));
    assert!((side - mid).abs() < 1.0, "左右が同じ音から、同じ強さの横の音ができる：{mid} {side}");
}

#[test]
fn 左右の計算() {
    let x = [0.3, -0.7];
    let back = from_mid_side(to_mid_side(x));
    assert!((back[0] - x[0]).abs() < 1e-7 && (back[1] - x[1]).abs() < 1e-7);
    assert_eq!(width([0.5, 0.25], 1.0), [0.5, 0.25]);
    assert_eq!(width([0.5, 0.25], 0.0), [0.375; 2]);
    for i in 0..=20 {
        let [l, r] = pan(i as f32 * 0.1 - 1.0);
        assert!((l * l + r * r - 1.0).abs() < 1e-6 && l >= -1e-7 && r >= 0.0);
    }
    assert!(pan(-1.0)[1] == 0.0 && pan(1.0)[0].abs() < 1e-7 && pan(f32::NAN) == pan(-1.0));
}
