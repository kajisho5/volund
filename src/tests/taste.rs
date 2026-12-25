//! 選んだ音の形（窓の線）は、製品を本当に通した音か

use super::*;
use crate::runtime::taste::{CYCLE, Taste, Wave};
use std::cell::RefCell;

/// A はそのまま、B は半分の高さで切る、C は無音。遅れて出るし、大きな値が来ると panic する
#[derive(Default)]
struct Clip {
    late: Vec<Vec<f32>>,
}
const LATE: usize = 77; // 1 周期の途中まで遅れる
thread_local! { static MADE: RefCell<Vec<(usize, bool)>> = const { RefCell::new(Vec::new()) }; } // prepare() のときの、大きさと録音中か

impl Effect for Clip {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.late = vec![vec![0.0; LATE]; s.channels];
        MADE.with_borrow_mut(|made| made.push((p.size.now().index(), s.offline)));
    }
    fn reset(&mut self) {
        self.late.iter_mut().for_each(|late| late.fill(0.0));
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        assert!(p.level.now() < 0.9, "わざと落ちる");
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for (y, x) in y.iter_mut().zip(x) {
                let x = x * crate::params::gain(p.gain.now());
                let wet = match p.mode.now() {
                    Mode::A => x,
                    Mode::B => x.clamp(-0.5, 0.5),
                    Mode::C => 0.0,
                };
                *y = std::mem::replace(&mut self.late[c][0], wet);
                self.late[c].rotate_left(1);
            }
        }
    }
    fn latency(&self, _: &Params) -> usize {
        LATE
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

fn settings(set: &[(u32, f64)]) -> Vec<f64> {
    let value = |p: &ParamInfo| set.iter().find(|one| one.0 == p.n).map_or(p.default_host(), |one| one.1);
    INFO.params.iter().map(value).collect()
}
fn sine(i: usize) -> f32 {
    (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin()
}
fn worst(wave: &Wave, wanted: impl Fn(f32) -> f32) -> f32 {
    wave.iter().enumerate().map(|(i, x)| (x - wanted(sine(i))).abs()).fold(0.0, f32::max)
}

#[test]
fn 音の形は本当に通した音() {
    MADE.take();
    let mut taste = Taste::new(Product::of::<Clip>());
    let plain = taste.wave(&settings(&[])).unwrap();
    assert!(worst(&plain, |x| x) < 0.002, "{}", worst(&plain, |x| x));
    // 遅れて出る製品でも、頭がそろう。共通の枠の設定（Bypass・Mix・Output・Auto Gain・Delta）では変わらない
    let frame = [(MODE, 1.0), (BYPASS, 1.0), (MIX, 0.0), (OUTPUT, 1.0), (AUTO, 1.0), (DELTA, 1.0)];
    for set in [&frame[..1], &frame] {
        let clipped = taste.wave(&settings(set)).unwrap();
        assert!(worst(&clipped, |x| (x * 2.0).clamp(-1.0, 1.0)) < 0.05, "{}", worst(&clipped, |x| (x * 2.0).clamp(-1.0, 1.0)));
    }
    assert_eq!(taste.wave(&settings(&[(MODE, 2.0)])).unwrap(), [0.0; CYCLE], "無音なのに、線が曲がっている");
    // ほかのつまみも効く。小さくして入れれば、B でも切れない
    let quiet = taste.wave(&settings(&[(MODE, 1.0), (GAIN, 0.6)])).unwrap();
    assert!(worst(&quiet, |x| x) < 0.002);
    // 前の設定の音が残っていない
    assert_eq!(taste.wave(&settings(&[])).unwrap(), plain);
    // 作り直すのは、始め直しの要るつまみが変わったときだけ
    assert_eq!(MADE.with_borrow(Vec::len), 1);
    taste.wave(&settings(&[(SIZE, 1.0)])).unwrap();
    assert_eq!(MADE.take(), [(0, false), (1, false)]);
}

/// 途中で panic する製品は、1 度でやめる。DAW も落とさない
#[test]
fn 音の形を聞けない製品() {
    let mut taste = Taste::new(Product::of::<Clip>());
    assert!(taste.wave(&settings(&[(LEVEL, 1.0)])).is_none());
    MADE.take();
    assert!(taste.wave(&settings(&[])).is_none() && MADE.take().is_empty(), "落ちた製品を、また鳴らした");
}
