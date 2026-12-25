//! 共通の枠（docs/spec.md 8 章）と、壊れた値の扱い（7.1）

use super::*;
use crate::effect::GRID;
use crate::runtime::frame::Loudness;
use std::f64::consts::TAU;

/// gain のホスト値
fn at_db(db: f64) -> f64 {
    (db + 60.0) / 72.0
}
fn largest_step(a: &Audio) -> f64 {
    a.0.iter().flat_map(|c| c.windows(2)).map(|w| (f64::from(w[1]) - f64::from(w[0])).abs()).fold(0.0, f64::max)
}
/// でたらめな時刻に、Bypass を入れたり切ったりする
fn toggles(frames: usize, every: usize, seed: u64) -> Vec<Event> {
    let moves = moves(frames, every, &[BYPASS], seed);
    moves.into_iter().enumerate().map(|(k, (at, param, _))| (at, param, if k % 2 == 0 { 1.0 } else { 0.0 })).collect()
}

/// 40 dB 大きくする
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

/// mode が B と C の間だけ、壊れた値を出す。壊れた値は中にも残る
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
fn 枠_mix_0_と_bypass_は遅延をそろえた原音とビット単位で同じ() {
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
fn 枠_bypass_は_10ms_かけて直線で切り替わり遅延は変わらない() {
    let one = Audio::make(4000, |_, _| 1.0);
    let out = rig::<Gain>(&[(MODE, 1.0)]).play(&one, &[(1000, BYPASS, 1.0), (2900, BYPASS, 0.0)], 64); // -1 と 1 のあいだ
    let fade = |i: usize, from: f64| ((i as f64 - from) / 480.0).clamp(0.0, 1.0);
    assert!(out.worst_db(&Audio::make(4000, |_, i| -1.0 + 2.0 * (fade(i, 1024.0) - fade(i, 2912.0)))) < -100.0);

    let mut rig = rig::<Late>(&[]);
    rig.play(&Audio::noise(4000), &[(1000, BYPASS, 1.0)], 64);
    assert_eq!(rig.latency(), 100);
}

#[test]
fn 枠_bypass_を何度切り替えても音が跳ばない() {
    let input = Audio::make(96000, |c, i| 0.5 * (TAU * (c + 1) as f64 * 50.0 * i as f64 / 48000.0).sin());
    let toggles = toggles(96000, 700, 31); // 切り替えの途中でも、また切り替える
    let sine = 0.5 * TAU * 100.0 / 48000.0;
    // 上下が逆の音へ 10 ms で移る
    assert!(largest_step(&rig::<Gain>(&[(MODE, 1.0)]).play(&input, &toggles, 64)) < 1.05 * (sine + 1.0 / 480.0));
    // ほとんど無音へ移る
    assert!(largest_step(&rig::<Late>(&[(GAIN, 0.0)]).play(&input, &toggles, 64)) < 1.05 * (sine + 0.5 / 480.0));
}

#[test]
fn 枠_遅延のある製品で_bypass_から戻るとき中身がそろうまで原音が出る() {
    let (input, toggles) = (Audio::noise(60000), toggles(60000, 900, 32));
    for size in [0.0, 1.0] {
        // 0 dB なら、製品の音も原音も同じ。どこか 1 つでも中身が欠けていれば、差が出る
        let mut rig = rig::<Late>(&[(GAIN, at_db(0.0)), (SIZE, size)]);
        let late = input.late(rig.latency() as usize);
        assert!(rig.play(&input, &toggles, 64).worst_db(&late) < -120.0);
    }
    // 戻りきったあとは、一度も切り替えなかったときと同じ
    let settings = [(GAIN, at_db(-6.0))];
    let out = rig::<Late>(&settings).play(&input, &[(1000, BYPASS, 1.0), (30000, BYPASS, 0.0)], 64);
    let back = 30000 + 100 + 480 + 3 * GRID..;
    assert_eq!(out.part(back.clone()).differs_at(&rig::<Late>(&settings).run(&input).part(back)), None);
}

#[test]
fn 枠_bypass_から戻ったとき入れる前の音が出てこない() {
    let key = Audio::noise(8000);
    let mut input = key.clone();
    input.0.iter_mut().for_each(|c| c[2000..].fill(0.0));
    let mut rig = side_rig::<Echo>(&[]);
    rig.side = Some(key); // 休ませない
    let out = rig.play(&input, &[(2000, BYPASS, 1.0), (4000, BYPASS, 0.0)], 64);
    assert!(out.part(4000..).worst_db(&Audio::new(4000)) < -120.0);
}

#[test]
fn 枠_mix_と_output_の計算() {
    let input = Audio::noise(4000);
    let expected = Audio::make(4000, |c, i| {
        let dry = f64::from(input.0[c][i]);
        10_f64.powf(6.0 / 20.0) * (dry + 0.25 * (-dry - dry))
    });
    let out = rig::<Gain>(&[(MODE, 1.0), (MIX, 0.25), (OUTPUT, 0.625)]).run(&input); // 25 %、+6 dB
    assert!(out.worst_db(&expected) < -120.0);
}

#[test]
fn 枠_mix_output_delta_を動かしても音が跳ばない() {
    let one = Audio::make(20000, |_, _| 1.0);
    for (knob, from, to) in [(MIX, 1.0, 0.0), (MIX, 0.0, 1.0), (OUTPUT, 0.5, 0.0), (OUTPUT, 0.5, 1.0), (DELTA, 0.0, 1.0), (DELTA, 1.0, 0.0)] {
        let out = rig::<Gain>(&[(MODE, 1.0), (knob, from)]).play(&one, &[(5000, knob, to)], 64);
        let last = f64::from(*out.0[0].last().unwrap()).abs(); // Output は +24 dB まで上がる
        assert!(largest_step(&out) < 0.01 * last.max(1.0), "{knob} を {to} へ");
    }
}

#[test]
fn 枠_delta_は製品が変えた分だけを出す() {
    let input = Audio::noise(8000);
    let half = Audio::make(8000, |c, i| -0.5 * f64::from(input.0[c][i]));
    assert!(rig::<Gain>(&[(DELTA, 1.0), (MODE, 2.0)]).run(&input).worst_db(&half) < -120.0);
    assert!(rig::<Late>(&[(DELTA, 1.0)]).run(&input).worst_db(&Audio::new(8000)) < -120.0);
}

#[test]
fn 枠_順番は_output_から_delta() {
    let (input, up) = (Audio::noise(8000), 10_f64.powf(6.0 / 20.0));
    let expected = Audio::make(8000, |c, i| (up - 1.0) * f64::from(input.0[c][i]));
    assert!(rig::<Gain>(&[(DELTA, 1.0), (OUTPUT, 0.625)]).run(&input).worst_db(&expected) < -120.0);
}

#[test]
fn 枠_auto_gain_は_18db_の中で同じ大きさに近づける() {
    let input = Audio::noise_of(12 * 48000, 0.05, 1);
    fn change<E: Effect>(input: &Audio, gain_db: f64, from: f64, to: f64) -> f64 {
        let out = rig::<E>(&[(GAIN, at_db(gain_db)), (AUTO, 1.0)]).run(input);
        let part = (from * 48000.0) as usize..(to * 48000.0) as usize;
        out.level_db(part.clone()) - input.level_db(part)
    }
    assert!(change::<Gain>(&input, -12.0, 11.0, 12.0).abs() < 0.2);
    assert!(change::<Gain>(&input, 12.0, 11.0, 12.0).abs() < 0.2);
    assert!((change::<Gain>(&input, -12.0, 1.95, 2.05) + 12.0 * (-1.0_f64).exp()).abs() < 0.3); // 時定数 2 秒
    assert!((change::<Gain>(&input, -40.0, 11.0, 12.0) + 22.0).abs() < 0.2); // 上げるのは 18 dB まで
    assert!((change::<Loud>(&input, 0.0, 11.0, 12.0) - 22.0).abs() < 0.2); // 下げるのも 18 dB まで
}

#[test]
fn 枠_auto_gain_は受け付けたどのレートでも音を壊さない() {
    let input = Audio::noise(50000);
    for rate in [1000.0, 2000.0, 8000.0, 22050.0, 384000.0] {
        let mut rig = rig::<Gain>(&[(AUTO, 1.0), (GAIN, at_db(0.0))]);
        rig.stop();
        assert!(rig.start(rate));
        assert!(rig.run(&input).worst_db(&input) < -60.0, "{rate} Hz"); // 0 dB なので、Auto gain も 0 dB のまま
        assert_eq!(rig.callbacks(), 0);
    }
}

#[test]
fn 枠_auto_gain_は_60lufs_以下では動かない() {
    let faint = Audio::noise_of(5 * 48000, 0.0005, 1); // 約 -70 LUFS
    assert_eq!(rig::<Gain>(&[(AUTO, 1.0), (GAIN, 0.5)]).run(&faint).differs_at(&rig::<Gain>(&[(GAIN, 0.5)]).run(&faint)), None);
}

#[test]
fn 枠_音の大きさは_bs1770_の表と合う() {
    // 片側だけの 0 dBFS のサイン波を、48 kHz の表の係数で計算した値
    for (hz, lufs) in [(38.135, -9.67), (997.0, -3.01), (10000.0, 0.34)] {
        for rate in [44100.0, 48000.0, 96000.0, 192000.0] {
            let (mut meter, block) = (Loudness::new(rate), (rate / 10.0) as usize);
            for n in 0..60 {
                let sine: Vec<f32> = (0..block).map(|i| (TAU * hz * (n * block + i) as f64 / rate).sin() as f32).collect();
                meter.add(&[&sine, &vec![0.0; block]]);
                meter.close_block();
            }
            assert!((meter.lufs() - lufs).abs() < 0.05, "{rate} Hz で {hz} Hz が {}", meter.lufs());
        }
    }
}

#[test]
fn 壊れた値_入力の_nan_と無限大は_0_になる() {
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
fn 壊れた値_製品が出したらその区切りを無音にしてやり直し記録に残す() {
    let input = Audio::noise(3000);
    for mode in [1.0, 2.0] {
        let mut rig = rig::<Broken>(&[(AUTO, 1.0)]);
        let out = rig.play(&input, &[(640, MODE, mode), (1280, MODE, 0.0)], 64);
        let expected = Audio::make(3000, |c, i| if (640..1280).contains(&i) { 0.0 } else { input.0[c][i].into() });
        assert_eq!(out.differs_at(&expected), None);
        assert!(rig.callbacks() > 0);
        rig.on_main_thread();
        let log = rig.take_log();
        assert!(log.contains("20 回"), "{log}");
    }
}

#[test]
fn 壊れた値_共通の枠で無限大になったときもその区切りを無音にする() {
    let mut rig = rig::<Gain>(&[(OUTPUT, 1.0)]); // +24 dB
    let out = rig.run(&Audio::make(640, |_, i| if i < 320 { 1e38 } else { 0.01 }));
    let expected = Audio::make(640, |_, i| if i < 320 { 0.0 } else { 0.01 * 10_f64.powf(24.0 / 20.0) });
    assert!(out.worst_db(&expected) < -120.0);
    assert!(rig.callbacks() > 0);
}

/// Auto gain は、ここで測った大きさから決まる。ブロックの長さで丸めが違うと、音も違ってしまう
#[test]
fn 枠_大きさの測定は音の渡し方で_1_ビットも変わらない() {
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
        assert_eq!(measure(cut), measure(4800), "{cut} サンプルずつ");
    }
}
