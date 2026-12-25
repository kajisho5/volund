//! How a knob is smoothed (docs/spec.md 7.2)

use super::*;
use crate::effect::GRID;
use crate::runtime::board::Board;
use crate::runtime::knobs::{Inbox, Knobs};

/// One knob from 0 to 1. 20 ms at 48 kHz (30 cells of the grid)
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
        // SAFETY: x lives together with t. It is lent out only while knobs is not being moved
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
    /// Moves on by one cell of the grid, and returns the values at its start and at its end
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
    /// The host sent a line
    fn line(&mut self, from: f64, to: f64, samples: usize) {
        self.inbox.along(0, to - from, samples as f64);
        self.set(to);
    }
}

#[test]
fn smoothing_follows_a_line_as_it_is_one_cell_late() {
    for slope in [0.001, -0.001, 0.01, 1.0 / SPAN as f64] {
        let mut x: f64 = if slope > 0.0 { 0.0 } else { 1.0 };
        let mut t = Turner::new(x);
        for _ in 0..(1.0 / slope.abs()) as usize - 1 {
            t.line(x, x + slope, GRID);
            let (from, to) = t.next(); // the cell at the time when the line has come to x. At its end it reaches the value pointed at now
            assert!((from - x).abs() < 1e-6 && (to - (x + slope)).abs() < 1e-6, "slope {slope} at {x}: {from}→{to}");
            x += slope;
        }
    }
}

/// When a block also ends in the middle of the cell with the bend, the line arrives in pieces
#[test]
fn smoothing_a_line_in_pieces_moves_the_same_as_in_one() {
    let play = |cut: usize| {
        let (mut t, mut x) = (Turner::new(0.5), 0.502);
        let mut fall = |t: &mut Turner, samples: usize| {
            let from = x;
            x -= 0.0005 * samples as f64;
            t.line(from, x, samples);
        };
        // The first cell has 12 samples up and 20 samples down. The way down arrives cut in two at `cut`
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
fn smoothing_also_evens_out_lines_faster_than_the_range_in_20ms() {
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
fn smoothing_of_jump_after_jump_is_half_of_20ms_late_on_average() {
    let mut t = Turner::new(0.0);
    for k in 1..=400 {
        t.set(f64::from(k) * 0.002); // only a point arrives, once per cell
        t.next();
    }
    let late = (400.0 * 0.002 - t.end()) / 0.002 / SPAN as f64;
    assert!((0.4..0.6).contains(&late), "{late}");
}

#[test]
fn smoothing_stays_within_the_values_given_and_lands_on_the_target() {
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
            assert!((from - before).abs() < 1e-6, "round {round}, {k}: jumped from {before} to {from} where two cells meet");
            assert!((low - 1e-9..=high + 1e-9).contains(&to), "round {round}, {k}: {to} is outside {low} to {high}");
            before = to;
        }
        for _ in 0..SPAN + 2 {
            t.next();
        }
        assert_eq!(t.x.get().now(), t.inbox.wanted(0) as f32, "round {round}");
    }
}

#[test]
fn smoothing_is_untouched_by_movement_older_than_3_times_20ms() {
    let mut dice = Dice(11);
    for round in 0..600 {
        let (start, rate) = (dice.unit(), [22050.0, 44100.0, 48000.0, 96000.0][dice.below(4)]);
        let [mut busy, mut calm] = [Turner::at_rate(0.0, rate), Turner::at_rate(0.0, rate)]; // only busy was moving a lot until just before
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
            assert!(a == b || k <= 3 * span, "round {round}, {k}: {a:?} and {b:?}");
        }
    }
}

#[test]
fn smoothing_started_again_in_mid_movement_acts_like_a_new_one() {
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
                assert_eq!(old.next(), fresh.next(), "{before} Hz for {played} cells and then {after} Hz, {k}");
            }
        }
    }
}

#[test]
fn smoothing_is_skipped_by_jump_at_the_start_of_the_next_cell() {
    let mut t = Turner::new(0.0);
    t.set(1.0);
    t.next();
    t.inbox.jump(0, 0.25);
    assert_eq!(t.x.get().target(), 1.0); // it does not change until the start of the cell
    assert_eq!(t.next(), (0.25, 0.25));
    assert!(t.x.get().changed());
    t.next();
    assert!(!t.x.get().changed());
}
