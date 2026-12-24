//! つまみのつなぎ方（docs/spec.md 7.2）

use super::*;
use crate::effect::GRID;
use crate::runtime::board::Board;
use crate::runtime::knobs::{Inbox, Knobs};

/// 0〜1 のつまみ 1 つ。48 kHz で 20 ms（格子 30 個）
static ONE: ParamInfo = ParamInfo { smooth_ms: 20.0, slot: Some(0), ..knob(1, "x", "X", 0.0, 1.0, 0.0) };
const SPAN: usize = 30;

struct Turner {
    x: Board<Range>,
    inbox: Inbox,
    knobs: Knobs,
}
impl Turner {
    fn new(start: f64) -> Self {
        Self::at_rate(start, 48000.0)
    }
    fn at_rate(start: f64, rate: f64) -> Self {
        let (x, sockets) = Board::new(Range::new(0), |x, visit| visit(x.seat()));
        let mut t = Turner { x, inbox: Inbox::default(), knobs: Knobs::default() };
        t.inbox.add(&ONE);
        // SAFETY: x は t といっしょに生きている。貸し出すのは、knobs を動かしていないときだけ
        unsafe { t.knobs.add(&ONE, sockets[0]) };
        t.start(start, rate);
        t
    }
    fn start(&mut self, at: f64, rate: f64) {
        self.knobs.prepare(rate);
        self.inbox.jump(0, at);
        self.inbox.clear();
        let goal = self.inbox.wanted(0);
        self.knobs.settle(|_| goal);
        self.next();
    }
    /// 格子 1 つぶん進めて、格子の頭と終わりの値を返す
    fn next(&mut self) -> (f64, f64) {
        self.knobs.take(&mut self.inbox);
        (self.x.get().at(0).into(), self.end())
    }
    fn end(&self) -> f64 {
        self.knobs.end(0)
    }
    fn set(&mut self, x: f64) {
        self.inbox.set(0, x);
    }
    /// ホストが線で送ってきた
    fn line(&mut self, from: f64, to: f64, samples: usize) {
        self.inbox.along(0, to - from, samples as f64);
        self.set(to);
    }
}

#[test]
fn つなぎ方_線には格子_1_つの遅れでそのまま付いていく() {
    for slope in [0.001, -0.001, 0.01, 1.0 / SPAN as f64] {
        let mut x: f64 = if slope > 0.0 { 0.0 } else { 1.0 };
        let mut t = Turner::new(x);
        for _ in 0..(1.0 / slope.abs()) as usize - 1 {
            t.line(x, x + slope, GRID);
            let (from, to) = t.next(); // 線が x まで来たときの格子。終わりに、いま指されている値に着く
            assert!((from - x).abs() < 1e-6 && (to - (x + slope)).abs() < 1e-6, "傾き {slope} の {x} で {from}→{to}");
            x += slope;
        }
    }
}

/// 折れ目のある格子の途中に、ブロックの切れ目も来ると、線は細切れで届く
#[test]
fn つなぎ方_線が細切れで届いてもつながって届いたときと同じに動く() {
    let play = |cut: usize| {
        let (mut t, mut x) = (Turner::new(0.5), 0.502);
        let mut fall = |t: &mut Turner, samples: usize| {
            let from = x;
            x -= 0.0005 * samples as f64;
            t.line(from, x, samples);
        };
        // 初めの格子は、上りが 12 サンプル、下りが 20 サンプル。下りは、cut の所で切れて届く
        t.line(0.5, 0.502, 12);
        fall(&mut t, cut);
        fall(&mut t, 20 - cut);
        let first = t.next();
        std::iter::once(first).chain((0..SPAN).map(|_| (fall(&mut t, GRID), t.next()).1)).collect::<Vec<_>>()
    };
    let whole = play(0);
    for cut in 1..20 {
        let gap = whole.iter().zip(play(cut)).map(|(a, b)| (a.1 - b.1).abs()).fold(0.0, f64::max);
        assert!(gap < 1e-9, "{cut}: {gap}");
    }
}

#[test]
fn つなぎ方_線でも全範囲を_20ms_で動くより速い分はなめらかにする() {
    let mut t = Turner::new(0.0);
    t.line(0.0, 0.5, GRID);
    let (mut before, mut fastest) = (0.0, 0.0_f64);
    for _ in 0..2 * SPAN {
        let now = t.next().1;
        fastest = fastest.max(now - before);
        before = now;
    }
    assert_eq!(before, 0.5);
    assert!(fastest <= 1.5 / SPAN as f64 + 1e-9);
}

#[test]
fn つなぎ方_急な変化が続いても遅れは平均で_20ms_の半分() {
    let mut t = Turner::new(0.0);
    for k in 1..=400 {
        t.set(f64::from(k) * 0.002); // 1 格子ごとに、点だけが届く
        t.next();
    }
    let late = (400.0 * 0.002 - t.end()) / 0.002 / SPAN as f64;
    assert!((0.4..0.6).contains(&late), "{late}");
}

#[test]
fn つなぎ方_指された値の範囲から出ず止まれば目標にぴったり着く() {
    let mut dice = Dice(7);
    for round in 0..400 {
        let mut x = dice.unit();
        let (mut t, mut low, mut high) = (Turner::new(x), x, x);
        let mut before = t.end();
        for k in 0..200 {
            let kind = dice.below(6);
            if kind < 3 {
                let to = if kind == 0 { dice.unit() } else { x + (dice.unit() - 0.5) * if kind == 1 { 0.02 } else { 0.2 } }.clamp(0.0, 1.0);
                if dice.below(2) == 0 { t.line(x, to, 1 + dice.below(GRID)) } else { t.set(to) }
                x = to;
                (low, high) = (low.min(x), high.max(x));
            }
            let (from, to) = t.next();
            assert!((from - before).abs() < 1e-6, "{round} 回目の {k}：格子の境目で {before} から {from} へ飛んだ");
            assert!((low - 1e-9..=high + 1e-9).contains(&to), "{round} 回目の {k}：{to} は {low}〜{high} の外");
            before = to;
        }
        for _ in 0..SPAN + 2 {
            t.next();
        }
        assert_eq!(t.x.get().now(), t.inbox.wanted(0) as f32, "{round} 回目");
    }
}

#[test]
fn つなぎ方_20ms_の_3_倍より前の動きは今の値に少しも影響しない() {
    let mut dice = Dice(11);
    for round in 0..600 {
        let (start, rate) = (dice.unit(), [22050.0, 44100.0, 48000.0, 96000.0][dice.below(4)]);
        let [mut busy, mut calm] = [Turner::at_rate(0.0, rate), Turner::at_rate(0.0, rate)]; // busy だけ、直前まで大きく動いていた
        let span = (rate * 0.02 / GRID as f64).ceil() as usize;
        assert_eq!(busy.knobs.reach(), 3 * span);
        for _ in 0..80 {
            busy.set(dice.unit());
            busy.next();
        }
        busy.set(start);
        busy.next();
        calm.inbox.jump(0, start);
        calm.next();
        let (kind, gap, speed) = (dice.below(4), 1 + dice.below(20), 10_f64.powf(-4.0 + 3.0 * dice.unit()));
        let (mut x, mut way) = (start, 1.0);
        for k in 1..=6 * span {
            let before = x;
            if dice.below(40) == 0 {
                way = -way;
            }
            x = (x + way * speed * (0.5 + dice.unit())).clamp(0.0, 1.0);
            let line = kind == 2 || (kind == 3 && dice.below(2) == 0);
            for t in [&mut busy, &mut calm] {
                if line {
                    t.line(before, x, GRID);
                } else if kind != 0 || k % gap == 0 {
                    t.set(x);
                }
            }
            let (a, b) = (busy.next(), calm.next());
            assert!(a == b || k <= 3 * span, "{round} 回目の {k}：{a:?} と {b:?}");
        }
    }
}

#[test]
fn つなぎ方_動いている途中で始め直しても新しく作ったときと同じに動く() {
    for (before, after) in [(96000.0, 48000.0), (192000.0, 22050.0), (48000.0, 96000.0), (48000.0, 48000.0)] {
        for played in 1..=70 {
            let [mut old, mut fresh] = [Turner::at_rate(0.0, before), Turner::at_rate(0.25, after)];
            for k in 0..played {
                old.set(if k % 2 == 0 { 1.0 } else { 0.0 });
                old.next();
            }
            old.start(0.25, after);
            for k in 0..200 {
                if k % 7 == 3 {
                    let to = if k % 2 == 0 { 0.9 } else { 0.1 };
                    old.set(to);
                    fresh.set(to);
                }
                assert_eq!(old.next(), fresh.next(), "{before} Hz で {played} 格子動かしてから {after} Hz、{k}");
            }
        }
    }
}

#[test]
fn つなぎ方_jump_はつながずに次の格子の頭でその値にする() {
    let mut t = Turner::new(0.0);
    t.set(1.0);
    t.next();
    t.inbox.jump(0, 0.25);
    assert_eq!(t.x.get().target(), 1.0); // 格子の頭までは変わらない
    assert_eq!(t.next(), (0.25, 0.25));
    assert!(t.x.get().changed());
    t.next();
    assert!(!t.x.get().changed());
}
