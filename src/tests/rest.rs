//! 休み：無音が続いたら製品の処理を呼ばず、無音を返す（src/runtime/engine.rs）

use super::*;
use crate::effect::GRID;

fn rests_after<E: Effect>(samples: usize) {
    let mut rig = rig::<E>(&[]);
    rig.play(&Audio::gapped(1000, 4000, 0), &[], 1);
    let first = rig.parts.iter().find(|x| x.resting).expect("休まなかった").at - 1000;
    assert!((samples..=samples + 3 * GRID).contains(&first), "{first} サンプルで休んだ"); // 端数は格子に切り上げる
}

/// 休んだときと、休まなかったときの差。休ませないために、製品が使わないサイドチェーンに音を入れておく
fn gap_db<E: Effect>(input: &Audio, events: &[Event], settings: &[(u32, f64)]) -> f64 {
    let [mut rests, mut awake] = [side_rig::<E>(settings), side_rig::<E>(settings)];
    awake.side = Some(Audio::noise(input.len()));
    let worst = rests.play(input, events, 64).worst_db(&awake.play(input, events, 64));
    assert!(rests.ever_rested());
    assert!(!awake.ever_rested());
    worst
}

/// 残りの長さが、つまみで変わる
#[derive(Default)]
struct Long(Gain);
impl Effect for Long {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        self.0.process(p, b);
    }
    fn tail(&self, p: &Params) -> f64 {
        p.level.now().into()
    }
}

#[test]
fn 休み_無音が_memory_秒と遅延のぶん続いたら休む() {
    rests_after::<Gain>(0);
    rests_after::<Late>(100);
    rests_after::<Echo>(16 * Echo::EVERY * 3 / 2); // memory() の既定は、tail() の 1.5 倍
}

#[test]
fn 休み_音が戻ると休まなかったときとの差は_120dbfs_未満() {
    let input = Audio::bursts(200_000, 900, 6000, 21);
    assert!(gap_db::<Gain>(&input, &[], &[]) < -120.0);
    assert!(gap_db::<Late>(&input, &[], &[]) < -120.0);
    assert!(gap_db::<Echo>(&input, &[], &[]) < -120.0);
}

#[test]
fn 休み_auto_gain_が入っていても差は_120dbfs_未満() {
    let input = Audio::gapped(48000, 240_000, 48000);
    let settings = [(AUTO, 1.0), (GAIN, 0.75), (LEVEL, 0.5)];
    assert!(gap_db::<Gain>(&input, &[], &settings) < -120.0);
    assert!(gap_db::<Echo>(&input, &[], &settings) < -120.0);
    assert!(gap_db::<Gain>(&input, &[(260_000, AUTO, 0.0)], &settings) < -120.0); // 休んでいる間に切る
}

#[test]
fn 休み_短い無音の間に動かしたつまみも休まなかったときと同じ速さで近づく() {
    assert!(gap_db::<Gain>(&Audio::gapped(4000, 2000, 9600), &[(4100, GAIN, 0.25)], &[(GAIN, 0.5)]) < -120.0);
    assert!(gap_db::<Gain>(&Audio::gapped(4000, 200, 9600), &[(3990, BYPASS, 1.0)], &[(MODE, 1.0)]) < -120.0);
    let input = Audio::bursts(200_000, 2000, 2000, 25);
    assert!(gap_db::<Gain>(&input, &moves(200_000, 900, &[BYPASS, MIX, OUTPUT, DELTA, GAIN, MODE], 26), &[]) < -120.0);
    assert!(gap_db::<Late>(&input, &moves(200_000, 900, &[BYPASS, MIX, OUTPUT, DELTA, GAIN], 27), &[]) < -120.0);
}

#[test]
fn 休み_休んでいる間に動かしたつまみは音が戻った時に効いている() {
    let input = Audio::gapped(2000, 28000, 5000);
    assert!(gap_db::<Echo>(&input, &[(5000, GAIN, 0.5), (5001, LEVEL, 0.25), (5002, MIX, 0.5)], &[]) < -120.0);
    assert!(gap_db::<Late>(&input, &[(5000, DELTA, 1.0), (9000, GAIN, 0.25)], &[]) < -120.0);

    let back = |events: &[Event]| rig::<Late>(&[(GAIN, 0.5)]).play(&input, events, 64).part(30000..);
    assert_eq!(back(&[(5000, BYPASS, 1.0)]).differs_at(&input.late(100).part(30000..)), None);
    assert_eq!(back(&[(5000, BYPASS, 1.0), (9000, BYPASS, 0.0)]).differs_at(&back(&[])), None);
}

#[test]
fn 休み_bypass_の間も休み戻った音はそのまま通る() {
    let (mut rig, input) = (rig::<Late>(&[(BYPASS, 1.0)]), Audio::bursts(60000, 900, 3000, 22));
    let out = rig.run(&input);
    assert!(rig.ever_rested());
    assert_eq!(out.differs_at(&input.late(100)), None);
}

#[test]
fn 休み_ずっと続く製品は休まない() {
    let mut rig = rig::<Hum>(&[]);
    let out = rig.run(&Audio::new(200_000));
    assert!(!rig.ever_rested());
    assert!(rig.parts.iter().all(|x| !x.silent));
    assert!(out.0[0].iter().all(|x| *x != 0.0));
    assert_eq!(rig.tail(), u32::MAX);
}

#[test]
fn 休み_ホストへの無音の知らせは音の入ったブロックに付かない() {
    fn check<E: Effect>(input: &Audio) {
        for cut in [1, 40, 64, -1] {
            let mut rig = rig::<E>(&[]);
            let out = rig.play(input, &[], cut);
            let mut before = false; // 前のブロックの終わりで休んでいた
            for part in &rig.parts {
                let range = part.at..part.at + part.frames;
                assert!(!part.silent || out.is_quiet(range.clone()), "{part:?}");
                assert!(!(before && input.is_quiet(range)) || (part.silent && part.resting), "{part:?}");
                before = part.resting;
            }
            assert!(rig.parts.iter().any(|x| x.silent));
        }
    }
    let input = Audio::bursts(60000, 300, 3000, 23);
    check::<Gain>(&input);
    check::<Late>(&input);
    check::<Echo>(&input);
}

#[test]
fn 休み_サイドチェーンだけに音があるときは休まない() {
    let key = Audio::bursts(30000, 900, 3000, 24);
    let mut rig = side_rig::<Key>(&[]);
    rig.side = Some(key.clone());
    assert_eq!(rig.run(&Audio::new(30000)).differs_at(&key), None);
    assert!(CONNECTED.get());
    assert!(rig.ever_rested());

    side_rig::<Key>(&[]).run(&Audio::noise(100));
    assert!(!CONNECTED.get());
}

#[test]
fn 休み_残りの長さがつまみで変わったらホストに答える長さも変わる() {
    let mut rig = rig::<Long>(&[]);
    rig.run(&Audio::noise(64));
    assert_eq!(rig.tail(), 0);
    rig.play(&Audio::noise(64), &[(0, LEVEL, 0.5)], 64);
    assert_eq!(rig.tail(), 24000);
}
