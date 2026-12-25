//! 格子とつまみ（docs/spec.md 7 章）

use super::*;
use crate::effect::GRID;
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io, Place};
use std::cell::RefCell;

const ALL: &[u32] = &[BYPASS, MIX, OUTPUT, AUTO, DELTA, GAIN, LEVEL, MODE];

/// ブロックの切り方を変えても、全部を 1024 ずつ通したときとビット単位で同じか
fn same_for_any_cut<E: Effect>(input: &Audio, events: &[Event], settings: &[(u32, f64)], channels: usize) {
    let run = |cut| Rig::new(Product::of::<E>(), settings, 48000.0, channels).play(input, events, cut);
    let whole = run(1024);
    for cut in [1, 7, 32, 37, 64, 5000, -1, -2, -3] {
        // 5000 は、始めに約束した長さより長い
        let other = run(cut);
        assert_eq!(other.differs_at(&whole), None, "{cut} ずつ。差は {} dB", other.worst_db(&whole));
    }
}

/// 呼ばれ方の決まりを、自分で確かめる製品
#[derive(Default)]
struct Strict {
    left: usize,
    mode: Option<Mode>,
    level: f32,
    gain: (f32, f32),
}
thread_local! { static TOLD: Cell<usize> = const { Cell::new(0) }; } // gain が「変わった」と知らされた回数
impl Effect for Strict {
    type Params = Params;
    fn reset(&mut self) {
        self.left = 0;
    }
    fn control(&mut self, p: &Params, _: &Context) {
        assert_eq!(self.left, 0, "格子の途中で control() が呼ばれた");
        self.left = GRID;
        let gain = (p.gain.now(), p.gain.target());
        assert!(p.gain.changed() || gain == self.gain, "gain が、知らされずに変わった");
        assert!(p.mode.changed() || Some(p.mode.now()) == self.mode, "mode が、知らされずに変わった");
        TOLD.set(TOLD.get() + usize::from(p.gain.changed()));
        (self.gain, self.mode, self.level) = (gain, Some(p.mode.now()), p.level.now());
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        let n = b.frames();
        assert!((1..=self.left).contains(&n), "格子をまたいだ");
        assert_eq!(b.offset(), GRID - self.left);
        self.left -= n;
        assert!(Some(p.mode.now()) == self.mode && p.level.at(0) == self.level && p.level.at(n - 1) == self.level, "格子の途中で値が変わった");
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            assert_eq!((x.len(), y.len()), (n, n));
            y.copy_from_slice(x);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// 決まった格子で、自分で level を決める
#[derive(Default)]
struct Writer {
    grid: usize,
}
thread_local! { static PLAN: RefCell<Vec<(usize, f32)>> = const { RefCell::new(Vec::new()) }; } // 何番目の格子で、いくつにするか
impl Effect for Writer {
    type Params = Params;
    fn reset(&mut self) {
        self.grid = 0;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        PLAN.with_borrow(|plan| plan.iter().filter(|x| x.0 == self.grid).for_each(|x| cx.write(&p.level, x.1)));
        self.grid += 1;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            b.output(c).iter_mut().enumerate().for_each(|(i, y)| *y = p.level.at(i));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// 今の size をそのまま音にする。WRITES なら、4 番目の格子で自分で Large に変える
#[derive(Default)]
struct Sizes {
    grid: usize,
}
thread_local! { static WRITES: Cell<bool> = const { Cell::new(false) }; }
impl Effect for Sizes {
    type Params = Params;
    fn control(&mut self, p: &Params, cx: &Context) {
        self.grid += 1;
        if self.grid == 4 && WRITES.get() {
            cx.write(&p.size, Size::Large);
        }
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            b.output(c).fill(p.size.now().index() as f32);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// gain(i) と、at(i) をゲインに直した値
#[derive(Default)]
struct Both;
impl Effect for Both {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.output(0)[i] = p.gain.gain(i);
            b.output(1)[i] = crate::gain(p.gain.at(i));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// 曲の位置が、格子の頭の本当の位置からどれだけずれているか（サンプル数）
#[derive(Default)]
struct Beat {
    at: usize,
    off: f32,
}
impl Effect for Beat {
    type Params = Params;
    fn reset(&mut self) {
        self.at = 0;
    }
    fn control(&mut self, _: &Params, cx: &Context) {
        let t = cx.transport();
        self.off = if t.tempo > 0.0 { (t.beat * 60.0 / t.tempo * f64::from(cx.rate()) - self.at as f64) as f32 } else { 0.0 };
        self.at += GRID;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            b.output(c).fill(self.off);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// ずっと聞いている
#[derive(Default)]
struct Listener;
impl Effect for Listener {
    type Params = Params;
    fn control(&mut self, _: &Params, cx: &Context) {
        HEARD.set(Some(*cx.transport()));
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// 音の場所を渡さずに動かす
fn empty<'a>() -> Io<'a> {
    // SAFETY: ポインターが 1 つもない
    unsafe { Io::new(&[], &[], &[]) }
}
fn engine_of<E: Effect>() -> Engine {
    let mut engine = Engine::new(&INFO, make::<E>());
    engine.prepare(48000.0, 2, false, &[0.0; 9]).unwrap();
    engine
}

#[test]
fn 格子_ブロックの切り方を変えてもビット単位で同じ音() {
    let sound = Audio::noise(20000);
    same_for_any_cut::<Gain>(&sound, &moves(20000, 300, &[GAIN, MODE, MIX, OUTPUT, DELTA], 1), &[], 2);
    same_for_any_cut::<Gain>(&sound, &moves(20000, 400, &[BYPASS, GAIN], 2), &[(MODE, 1.0)], 2);
    same_for_any_cut::<Late>(&sound, &moves(20000, 400, &[BYPASS, GAIN, MIX, DELTA], 3), &[], 2);
    same_for_any_cut::<Echo>(&sound, &moves(20000, 300, &[BYPASS, GAIN, LEVEL, MIX], 4), &[], 2);
    same_for_any_cut::<Echo>(&sound, &moves(20000, 900, &[AUTO, GAIN], 5), &[(AUTO, 1.0)], 2);
    same_for_any_cut::<Echo>(&sound, &moves(20000, 300, ALL, 6), &[], 1);
}

#[test]
fn 格子_休みと休みからの復帰もブロックの切り方で変わらない() {
    let input = Audio::bursts(60000, 900, 4000, 7);
    same_for_any_cut::<Gain>(&input, &[], &[], 2);
    same_for_any_cut::<Late>(&input, &[], &[(GAIN, 0.5)], 2);
    same_for_any_cut::<Echo>(&input, &[], &[], 2);
    same_for_any_cut::<Late>(&input, &[], &[(BYPASS, 1.0)], 2);
}

#[test]
fn 格子_休みとつまみが重なっても切り方で音が変わらない() {
    let input = Audio::bursts(60000, 900, 900, 8);
    same_for_any_cut::<Gain>(&input, &moves(60000, 100, &[GAIN, MODE, BYPASS, MIX], 9), &[], 2);
    same_for_any_cut::<Echo>(&input, &moves(60000, 100, &[GAIN, LEVEL, BYPASS], 10), &[], 2);
    // Auto gain を切ると休めるようになり、休んでいる間に入れ直すこともある
    let input = Audio::bursts(120_000, 5000, 9000, 9);
    same_for_any_cut::<Gain>(&input, &moves(120_000, 7000, &[AUTO, GAIN], 11), &[], 2);
    same_for_any_cut::<Gain>(&input, &moves(120_000, 2500, &[BYPASS, GAIN], 12), &[(AUTO, 1.0)], 2);
}

#[test]
fn 格子_auto_gain_が入っていても休みからの復帰が切り方で変わらない() {
    same_for_any_cut::<Echo>(&Audio::bursts(60000, 3000, 4000, 11), &[], &[(AUTO, 1.0)], 2);
    // 大きさを測る 3 秒より長い無音のあと、格子の途中で戻る
    same_for_any_cut::<Echo>(&Audio::gapped(5000, 180011, 12000), &[], &[(AUTO, 1.0)], 2);
}

#[test]
fn 格子_control_は格子の頭で_1_回_process_は格子の中だけで値は途中で変わらない() {
    for cut in [1, 7, 32, 37, 1024, -1] {
        rig::<Strict>(&[]).play(&Audio::bursts(30000, 500, 500, 12), &moves(30000, 60, ALL, 13), cut);
    }
    TOLD.set(0);
    rig::<Strict>(&[]).play(&Audio::noise(48000), &[(32, GAIN, 0.0)], 64);
    assert!((1..500).contains(&TOLD.get())); // 着いたあとは false（1500 格子のうち、20 ms で近づく間だけ true）
}

#[test]
fn 格子_再生中に設定を読み込んでも値は格子の途中で変わらない() {
    let other = rig::<Strict>(&[(MODE, 2.0), (LEVEL, 1.0)]).save();
    let mut rig = rig::<Strict>(&[]);
    rig.run(&Audio::noise(40));
    assert!(rig.load(&other));
    rig.run(&Audio::noise(100));
    assert_eq!(rig.value(MODE), 2.0);
}

#[test]
fn 格子_next_head_はその時刻以降の最初の格子の頭() {
    let mut engine = engine_of::<Gain>();
    for phase in 0..GRID {
        for at in [0, 5] {
            for time in 0..100 {
                let head = (at..).find(|&head| head >= time && (phase + head - at).is_multiple_of(GRID)).unwrap();
                assert_eq!(engine.next_head(at, time), head, "格子の {phase} 番目で、{at} から {time}");
            }
        }
        engine.run(&empty(), 0, 1);
    }
}

#[test]
fn つまみ_その時刻以降の最初の格子で効く() {
    for cut in [1, 7, 32, 64, 1024, -4] {
        for at in [0, 1, 31, 32, 33, 63, 64, 100, 991] {
            let out = rig::<Digits>(&[]).play(&Audio::new(1100), &[(at, MODE, 2.0)], cut);
            let head = at.next_multiple_of(GRID);
            let expected = Audio::make(1100, |c, i| {
                let on = if c == 0 { i >= head } else { i / GRID == 0 || i / GRID == head / GRID }; // 始まりと、変わった格子だけ changed()
                f64::from(u8::from(on)) * if c == 0 { 2.0 } else { 1.0 }
            });
            assert_eq!(out.differs_at(&expected), None, "{cut} ずつ、{at} で");
        }
    }
}

#[test]
fn つまみ_急に変わったら決めた長さちょうどで着く直線でつなぐ() {
    for ms in [20.0, 100.0] {
        let info = other_gain(|p| p.smooth_ms = ms);
        for rate in [44100.0, 48000.0, 96000.0, 192000.0] {
            let length = rate * 0.001 * f64::from(ms); // サンプル
            let frames = (length * 1.5) as usize;
            // +12 → -60 dB
            let out = Rig::new(product_of::<Scope>(info), &[(GAIN, 1.0)], rate, 2).play(&Audio::new(frames), &[(GRID, GAIN, 0.0)], 64);
            let x = &out.0[0];
            // 格子の頭の値を結ぶ。最後の格子だけは、途中で着く分をならす
            let at = |grid: f64| 12.0 - 72.0 * (grid * GRID as f64 / length).clamp(0.0, 1.0);
            for (i, x) in x.iter().enumerate() {
                let (grid, inside) = ((i / GRID) as f64 - 1.0, (i % GRID) as f64 / GRID as f64);
                let wanted = at(grid) + (at(grid + 1.0) - at(grid)) * inside;
                assert!((f64::from(*x) - wanted).abs() < 1e-3, "{rate} Hz、{ms} ms の {i} 番目が {x}（{wanted} のはず）");
            }
            assert_eq!(x[length as usize + 2 * GRID], -60.0);
            assert!(x[length as usize - GRID] > -60.0);
        }
    }
}

#[test]
fn つまみ_gain_は_at_をゲインに直した値() {
    let out = rig::<Both>(&[]).play(&Audio::new(48000), &moves(48000, 2000, &[GAIN], 14), 64);
    for i in 0..48000 {
        let off = (f64::from(out.0[0][i]) / f64::from(out.0[1][i]) - 1.0).abs();
        // 格子の中は、dB ではなくゲインの直線なので、少し違う
        assert!(off < if i % GRID == 0 { 1e-5 } else { 0.02 }, "{i} 番目で {off}");
    }
}

#[test]
fn つまみ_読み込みと_reset_のあとはすぐ目標の値になる() {
    let low = rig::<Scope>(&[(GAIN, 0.0)]).save();
    let mut rig = rig::<Scope>(&[(GAIN, 1.0)]);
    assert_eq!(rig.run(&Audio::new(64)).0[0][63], 12.0);
    assert!(rig.load(&low));
    assert_eq!(rig.run(&Audio::new(64)).0[0][0], -60.0);
    rig.play(&Audio::new(64), &[(0, GAIN, 1.0)], 64);
    rig.reset();
    assert_eq!(rig.run(&Audio::new(64)).0[0][0], 12.0);
}

#[test]
fn つまみ_write_は次の格子から効きホストには効く時刻で_1_回ずつ届く() {
    PLAN.set(vec![(3, 0.25), (10, 0.5), (11, 0.75)]);
    for cut in [1, 7, 32, 37, 64, 1024, -5] {
        let mut rig = rig::<Writer>(&[]);
        // ほかのつまみが動くと、ブロックの途中でも届く
        let out = rig.play(&Audio::new(640), &[(70, MODE, 1.0), (330, MODE, 2.0), (370, MODE, 0.0)], cut);
        let steps = |i: usize| [0.0, 0.25, 0.5, 0.75][[4, 11, 12].iter().filter(|x| i / GRID >= **x).count()];
        assert_eq!(out.differs_at(&Audio::make(640, |_, i| steps(i))), None, "{cut} ずつ");
        assert_eq!(rig.value(LEVEL), 0.75);

        assert_eq!(rig.told.len(), 9);
        for (told, (grid, value)) in rig.told.chunks(3).zip([(4, 0.25), (11, 0.5), (12, 0.75)]) {
            assert_eq!([told[0].kind, told[1].kind, told[2].kind], [abi::GESTURE_BEGIN, abi::PARAM_VALUE, abi::GESTURE_END]);
            assert!(told.iter().all(|x| x.param == LEVEL));
            assert_eq!(told[1].value, value);
            // その時刻以降の、最初の格子。記録された自動化で鳴らし直しても、同じ格子で効く
            assert_eq!(told[1].at.div_ceil(GRID), grid, "{cut} ずつ");
        }
        assert!(rig.told.is_sorted_by_key(|x| x.at));
    }

    PLAN.set((0..100).map(|grid| (grid, grid as f32 / 128.0)).collect());
    let mut rig = rig::<Writer>(&[]);
    rig.play(&Audio::new(3200), &[], 3200);
    assert_eq!(rig.told.len(), 3 * 99); // 最初の 0 は、もうその値なので伝えない
    assert_eq!(rig.value(LEVEL), 99.0 / 128.0);
}

#[test]
fn つまみ_作り直しが要るものは作り直すまで前の設定で鳴る() {
    let (mut one, input) = (rig::<Late>(&[]), Audio::noise(4000));
    let before = one.play(&input, &[(100, SIZE, 1.0), (500, SIZE, 0.0), (900, SIZE, 1.0)], 64);
    assert_eq!(one.restarts(), 1);
    assert_eq!(one.latency(), 100);
    assert_eq!(one.value(SIZE), 1.0);
    assert_eq!(before.differs_at(&rig::<Late>(&[]).run(&input)), None);
    one.stop();
    assert!(one.start(48000.0));
    assert_eq!(one.latency(), 1000);
    assert_eq!(one.run(&input).differs_at(&rig::<Late>(&[(SIZE, 1.0)]).run(&input)), None);
}

#[test]
fn つまみ_再生中の読み込みでも作り直しが要るものだけは前のまま鳴る() {
    let large = rig::<Sizes>(&[(SIZE, 1.0), (MIX, 0.5)]).save();
    let mut rig = rig::<Sizes>(&[]);
    assert!(rig.load(&large));
    assert_eq!(rig.restarts(), 1);
    let (one, half) = (Audio::make(640, |_, _| 1.0), Audio::make(640, |_, _| 0.5));
    assert_eq!(rig.run(&one).differs_at(&half), None); // size は 0 のまま、Mix は 50 %
    rig.stop();
    assert!(rig.start(48000.0));
    assert_eq!(rig.run(&one).differs_at(&one), None);
}

#[test]
fn つまみ_同じ設定を読み込み直しても作り直しを頼まない() {
    let (info, mut dice) = (other_gain(|p| p.restart = true), Dice(15));
    for _ in 0..200 {
        let rig = Rig::new(product_of::<Gain>(info), &[(GAIN, dice.unit())], 48000.0, 2);
        assert!(rig.load(&rig.save()));
        assert_eq!(rig.restarts(), 0);
    }
}

#[test]
fn つまみ_作り直しの要るものを製品が変えたときも作り直すまで前の設定で鳴る() {
    WRITES.set(true);
    let mut rig = rig::<Sizes>(&[]);
    assert_eq!(rig.run(&Audio::new(640)).differs_at(&Audio::new(640)), None);
    assert_eq!(rig.restarts(), 1);
    assert_eq!(rig.value(SIZE), 1.0);
    rig.stop();
    assert!(rig.start(48000.0));
    assert_eq!(rig.run(&Audio::new(640)).differs_at(&Audio::make(640, |_, _| 1.0)), None);
}

#[test]
fn 曲の位置_どこで切っても格子の頭での値() {
    let off = |cut, tempo_at| {
        let mut rig = rig::<Beat>(&[]);
        (rig.tempo, rig.tempo_at) = (120.0, tempo_at);
        rig.play(&Audio::new(4410), &[], cut).worst_db(&Audio::new(4410))
    };
    for cut in [1, 7, 32, 37, 64, 441, -6] {
        assert!(off(cut, 0) < -60.0, "{cut} ずつ"); // 0.001 サンプル未満
    }
    for tempo_at in [1, 31, 32, 50] {
        assert!(off(441, tempo_at) < -60.0, "ブロックの {tempo_at} 番目で知らせる");
    }
}

#[test]
fn 曲の位置_ホストが変な値を渡しても製品には届かない() {
    let mut engine = engine_of::<Listener>();
    for odd in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -120.0, 1e9] {
        HEARD.set(None);
        let transport = Transport { playing: true, tempo: odd, beat: odd, bar: odd, numerator: 0, denominator: 65 };
        engine.place(&Place { transport, sample: Some(0), has_bar: false });
        engine.run(&empty(), 0, GRID);
        let heard = HEARD.get().expect("control() が呼ばれなかった");
        assert!(heard.playing);
        assert_eq!((heard.tempo, heard.numerator, heard.denominator), (0.0, 4, 4), "{odd} を渡した");
        assert!(heard.beat.is_finite() && heard.bar.is_finite());
    }
}
