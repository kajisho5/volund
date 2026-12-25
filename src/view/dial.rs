//! The looks of the parts that turn or drag one value. A ring is a straight line, bent. Chosen with `look` in `volund.toml`

use crate::view::line::{Point, at};
use crate::view::motion::{Pose, Spring, ease, mix, span};
use crate::view::piece::{around, far, turn_of};
use crate::view::sheet::{BOLD, FAINT, INK, SOFT, Sheet, THIN};
use std::f32::consts::PI;

const O: Point = at(0.0, 0.0);
const LEAST: f32 = 0.012; // just long enough to see where it is, even at 0

/// One look
#[derive(Clone, Copy, Debug)]
pub struct Dial {
    draw: fn(&Turn, &Fit, &mut Sheet),
    step: fn(&mut Turn, f32) -> bool,
    pull: Pull,
    pub form: Form,
    /// For knobs with steps
    pub steps: bool,
    /// How wide it catches at 0 (with the whole as 1)
    snap: f32,
}

/// How it is placed
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// A ring. The number is in the middle
    Round,
    /// A ring. The middle is narrow, so the number is small
    Tight,
    /// Straight. The name on the left, the number on the right
    Flat,
}

/// How it is dragged
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pull {
    /// Up or right makes it larger
    Free,
    /// The farther from the center, the finer
    Far,
    /// Around the center; this many turns go from end to end
    Around(f32),
    /// Along the line. true if it jumps to where it is pressed
    Along(bool),
    /// Whatever is where it is pressed
    Place,
}

/// The size that fits the place it is put in
#[derive(Clone, Copy)]
pub struct Fit {
    /// The radius of the ring, or the length of the line
    pub size: f32,
    /// The length when it is uncurled into a straight line
    pub long: f32,
    /// The name is close below
    pub low: bool,
}

/// How it is moving
pub struct Turn {
    /// The value. 0 to 1, or the number of the step
    pub value: f32,
    /// Where the thick line starts to grow
    pub zero: f32,
    /// How many steps. 0 for a continuous value
    pub count: usize,
    pub held: bool,
    away: f32, // how many times finer it is being dragged
    over: f32, // the step the finger is on
    end: Spring,
    slow: Spring,
    more: Spring, // how far it is held
    line: Pose,
    shake: f32,
    time: f32,
}

macro_rules! dials {
    ($($constant:ident $name:literal $draw:ident $step:ident $pull:expr, $form:ident $steps:literal $snap:literal)*) => {
        $(#[allow(missing_docs)] pub const $constant: Dial = Dial { draw: $draw, step: $step, pull: $pull, form: Form::$form, steps: $steps, snap: $snap };)*
        /// The names that can be written in `look`, and their looks
        pub const ALL: &[(&str, Dial)] = &[$(($name, $constant)),*];
    };
}
dials! {
    UNCURL "uncurl" uncurl uncurl_step Pull::Free, Round false 0.0
    SWELL "swell" swell swell_step Pull::Free, Round false 0.0
    CENTRE "centre" centre centre_step Pull::Free, Round false 0.022
    HAND "hand" hand hand_step Pull::Free, Tight false 0.0
    COIL "coil" coil coil_step Pull::Around(COILS), Tight false 0.0
    VERNIER "vernier" vernier vernier_step Pull::Far, Round false 0.0
    LINE "line" line line_step Pull::Along(true), Flat false 0.0
    STRING "string" string string_step Pull::Along(false), Flat false 0.012
    NOTCH "notch" notch notch_step Pull::Free, Round true 0.0
    DOCK "dock" dock dock_step Pull::Place, Flat true 0.0
}

impl Turn {
    pub fn new(value: f32, zero: f32, count: usize) -> Self {
        let mut turn = Turn {
            value, zero, count, held: false, away: 1.0, over: value, end: Spring::new(value), slow: Spring::new(value), more: Spring::new(0.0),
            line: Pose::at((value, value)), shake: 0.0, time: 0.0,
        };
        turn.line = Pose::at(turn.ends());
        turn
    }
    /// Held, or let go
    pub fn hold(&mut self, on: bool) {
        if self.held && !on {
            (self.shake, self.time, self.away) = (((self.value - self.zero).abs() * 2.0).min(1.0), 0.0, 1.0);
        }
        self.held = on;
    }

    /// The two ends of the thick line, never too short
    fn between(&self, end: f32) -> (f32, f32) {
        let (a, b) = (self.zero.min(end), self.zero.max(end));
        let (mid, half) = (((a + b) * 0.5).clamp(LEAST * 0.5, 1.0 - LEAST * 0.5), ((b - a) * 0.5).max(LEAST * 0.5));
        ((mid - half).max(0.0), (mid + half).min(1.0))
    }
    fn ends(&self) -> (f32, f32) {
        self.between(self.value)
    }
}

impl Dial {
    /// Draws with (0, 0) at the center of a ring, or at the left end of a line. The caller draws the number and the name
    pub fn draw(&self, turn: &Turn, fit: &Fit, to: &mut Sheet) {
        (self.draw)(turn, fit, to);
    }
    /// Heads for a new value
    pub fn go(&self, turn: &mut Turn, value: f32) {
        if self.snap > 0.0 && turn.held && value == turn.zero && turn.value != value {
            turn.more = Spring { at: 1.0, speed: 0.0 }; // caught at 0
        }
        turn.value = value;
    }
    /// true if the picture changes
    pub fn step(&self, turn: &mut Turn, seconds: f32) -> bool {
        (self.step)(turn, seconds)
    }

    /// The value when pressed (0 to 1). `p` is the place from (0, 0). None for those that do not move just by being pressed
    pub fn press(&self, turn: &mut Turn, fit: &Fit, p: Point) -> Option<f64> {
        turn.away = 1.0;
        match self.pull {
            Pull::Along(true) if p.y.abs() < 18.0 => Some(f64::from(p.x / fit.size).clamp(0.0, 1.0)),
            Pull::Place => Some(self.at_step(turn, fit, p)),
            _ => None,
        }
    }
    /// The value after dragging from `from` to `to` (0 to 1). `now` is the current value before rounding
    pub fn pull(&self, turn: &mut Turn, fit: &Fit, (from, to): (Point, Point), now: f64, long: f32, fine: bool) -> f64 {
        let (x, y) = (to.x - from.x, to.y - from.y);
        let by = match self.pull {
            Pull::Free => (x - y) / long,
            Pull::Far => {
                turn.away = 1.0 + 9.0 * ease(span(far(to, O), 60.0, 150.0));
                (x - y) / (long * turn.away)
            }
            Pull::Around(turns) => ((turn_of(O, to) - turn_of(O, from) + 0.5).rem_euclid(1.0) - 0.5) / turns,
            Pull::Along(_) => x / fit.size,
            Pull::Place => return self.at_step(turn, fit, to),
        };
        (now + f64::from(by) * if fine { 0.125 } else { 1.0 }).clamp(0.0, 1.0)
    }
    fn at_step(&self, turn: &mut Turn, fit: &Fit, p: Point) -> f64 {
        let count = turn.count as f32;
        turn.over = (p.x / fit.size * count - 0.5).clamp(0.0, count - 1.0);
        f64::from(turn.over.round() / (count - 1.0).max(1.0))
    }
    /// The value, drawn to 0 if it is close to 0
    pub fn snapped(&self, turn: &Turn, exact: f64) -> f64 {
        let zero = f64::from(turn.zero);
        if (exact - zero).abs() < f64::from(self.snap) { zero } else { exact }
    }
}

/// A place on the ring. Up to 135 degrees to the left and right, with straight up as 0
fn place(value: f32) -> f32 {
    (value - 0.5) * 0.75
}

// ---- Ring: held, it uncurls into a ruler

fn uncurl(t: &Turn, fit: &Fit, to: &mut Sheet) {
    let (r, open) = (fit.size, t.more.at.clamp(0.0, 1.0));
    let k = 1.0 - open;
    // A place on the line (0 to 1). From ring to straight by changing nothing but the bend
    let on = |s: f32| {
        let (s, bend) = ((s - 0.5) * mix(fit.long, 1.5 * PI * r, k), k / r);
        let turn = s * bend;
        let (x, y) = if turn.abs() < 1.0e-3 { (s, 0.5 * s * turn) } else { (turn.sin() / bend, (1.0 - turn.cos()) / bend) };
        at(x, y - r + 8.0 * open)
    };
    to.path((0..=48).map(|i| on(i as f32 / 48.0)), THIN, FAINT);
    // While it moves, the tip stretches long and thin
    let (low, high) = t.between(t.end.at);
    let (base, end) = if t.end.at < t.zero { (high, low) } else { (low, high) };
    let long = (end - base).abs();
    let tip = (t.end.speed * 0.02).abs().min(0.12);
    let n = (long * 60.0).ceil().max(2.0);
    let thick = |s: f32| BOLD * (1.0 - if tip > 0.004 { span(s, long - tip, long).powi(2) * 0.85 } else { 0.0 });
    to.taper((0..=n as u32).map(|i| i as f32 / n).map(|s| (on(mix(base, end, s)), thick(s * long))), INK);
    for i in 0..=10 {
        let p = on(i as f32 / 10.0);
        to.line(at(p.x, p.y + 8.0), at(p.x, p.y + if i % 5 == 0 { 15.0 } else { 12.0 }), 1.0, FAINT.times(open * open));
    }
}
fn uncurl_step(t: &mut Turn, seconds: f32) -> bool {
    let a = t.end.go(t.value, 0.022, 0.0004, seconds);
    let b = t.more.go(f32::from(t.held), if t.held { 0.05 } else { 0.07 }, 0.001, seconds);
    a || b
}

// ---- Swelling ring: swells when pressed, and the two ends chase

fn swell(t: &Turn, fit: &Fit, to: &mut Sheet) {
    let (a, b) = t.between(t.end.at.clamp(0.0, 1.0));
    let thick = mix(BOLD, 14.0, t.more.at);
    for (from, end) in [(0.0, a), (b, 1.0)] {
        if end - from > 0.001 {
            to.arc(O, fit.size, place(from), place(end), THIN, FAINT);
        }
    }
    to.arc(O, fit.size - (thick - BOLD) * 0.5, place(a), place(b), thick.max(1.0), INK);
}
fn swell_step(t: &mut Turn, seconds: f32) -> bool {
    let a = t.end.swing(t.value, 3.2, 0.09, 0.0006, seconds);
    let b = t.more.swing(f32::from(t.held), 4.0, 0.08, 0.004, seconds);
    a || b
}

// ---- Center: a mark at 0, where it catches slightly

fn centre(t: &Turn, fit: &Fit, to: &mut Sheet) {
    to.arc(O, fit.size, place(0.0), place(1.0), THIN, FAINT);
    let (a, b) = t.line.ends();
    to.arc(O, fit.size, place(a), place(b), BOLD, INK);
    // a length that does not reach the part or the name above
    let (r, long) = if fit.low { (fit.size + 5.0, 4.0 + 6.0 * t.more.at) } else { (fit.size + 6.0, 5.0 + 9.0 * t.more.at) };
    to.line(around(O, r, place(t.zero)), around(O, r + long, place(t.zero)), 1.6, INK);
}
fn centre_step(t: &mut Turn, seconds: f32) -> bool {
    let a = t.line.step_at(t.ends(), (0.02, 0.05), 0.0004, seconds);
    let b = t.more.swing(0.0, 5.0, 0.07, 0.004, seconds);
    a || b
}

// ---- Clock hand: the marks at the tip of the hand grow

fn hand(t: &Turn, fit: &Fit, to: &mut Sheet) {
    let (v, r) = (t.end.at, if fit.low { fit.size - 3.0 } else { fit.size });
    for i in 0..=40 {
        let s = i as f32 / 40.0;
        let near = (-((s - v) * 9.0).powi(2)).exp();
        let main = i % 10 == 0;
        let long = if main { 9.0 } else { 5.0 } + 9.0 * near;
        to.line(around(O, r - 1.0, place(s)), around(O, r - 1.0 + long, place(s)), 1.1 + 2.2 * near, INK.times(0.4 + 0.6 * near.max(if main { 0.5 } else { 0.0 })));
    }
    let turn = place(v);
    to.taper([(around(O, 20.0, turn), 7.0), (around(O, r - 6.0, turn), 1.6)], INK);
}
fn hand_step(t: &mut Turn, seconds: f32) -> bool {
    t.end.swing(t.value, 3.6, 0.11, 0.0006, seconds)
}

// ---- Spiral: three turns cover one range

const COILS: f32 = 3.0;

fn coil(t: &Turn, fit: &Fit, to: &mut Sheet) {
    // If the name is close below, it is wound so that it ends at the top
    let (inner, outer, start) = if fit.low { (23.0, 45.0, 0.0) } else { (27.0, 55.0, 0.5) };
    let on = |s: f32| around(O, mix(inner, outer, s), s * COILS + start);
    to.path((0..=150).map(|i| on(i as f32 / 150.0)), 1.0, FAINT);
    let (a, b) = t.between(t.end.at.clamp(0.0, 1.0));
    let n = ((b - a) * 150.0).ceil().max(1.0);
    to.path((0..=n as u32).map(|i| on(mix(a, b, i as f32 / n))), mix(4.6, 6.4, t.more.at) * outer.min(55.0) / 55.0, INK);
}
fn coil_step(t: &mut Turn, seconds: f32) -> bool {
    let a = t.end.go(t.value, 0.03, 0.0002, seconds);
    let b = t.more.go(f32::from(t.held), 0.04, 0.01, seconds);
    a || b
}

// ---- Magnifier: the farther from the center, the more the marks open up and the finer it gets

fn vernier(t: &Turn, fit: &Fit, to: &mut Sheet) {
    let (v, zoom, r) = (t.end.at, 1.0 + t.more.at.max(0.0), fit.size);
    let (a, b) = t.between(v);
    to.arc(O, r - 6.0, place(0.0), place(1.0), THIN, FAINT);
    to.arc(O, r - 6.0, place(a), place(b), BOLD, INK);
    // The marks outside are magnified around the current value. Once the gap to the next mark opens, finer marks grow in it
    let open = ease((zoom - 1.0) / 3.0);
    let mid = place(v);
    let (coarse, fine) = (20, 200);
    for i in 0..=fine {
        let turn = mid + (place(i as f32 / fine as f32) - mid) * zoom;
        let main = i % (fine / coarse) == 0;
        if turn.abs() > 0.375 || !(main || open > 0.0) {
            continue;
        }
        let dense = if main { 1.0 } else { open };
        let long = if main { 7.0 } else { 4.0 };
        to.line(around(O, r + 3.0, turn), around(O, r + 3.0 + long, turn), if main { 1.6 } else { 1.0 }, FAINT.times(dense * (0.6 + 0.8 * open)));
    }
    to.line(around(O, r - 1.0, mid), around(O, r + 12.0, mid), 2.4, INK);
}
fn vernier_step(t: &mut Turn, seconds: f32) -> bool {
    let a = t.end.go(t.value, 0.025, 0.0002, seconds);
    let b = t.more.go(if t.held { t.away - 1.0 } else { 0.0 }, 0.06, 0.004, seconds);
    a || b
}

// ---- Line: the tip is sharp only while it moves

fn line(t: &Turn, fit: &Fit, to: &mut Sheet) {
    to.line(O, at(fit.size, 0.0), THIN, FAINT);
    let x = |v: f32| at(fit.size * v, 0.0);
    let thick = mix(BOLD, 9.0, t.more.at);
    // The difference to a point that follows behind becomes the sharp tip
    let (end, slow) = (t.end.at, t.slow.at);
    let sharp = (end - t.zero).abs() > LEAST && (end - slow).abs() > 0.004 && (end - t.zero) * (slow - t.zero) >= 0.0;
    if !sharp {
        let (a, b) = t.between(end);
        return to.line(x(a), x(b), thick, INK);
    }
    // It gets thinner in the direction away from 0
    let (near, away) = if (end - t.zero).abs() < (slow - t.zero).abs() { (end, slow) } else { (slow, end) };
    to.line(x(t.zero.min(near)), x(t.zero.max(near)), thick, INK);
    to.taper((0..=16).map(|i| i as f32 / 16.0).map(|s| (x(mix(near, away, s)), thick * (1.0 - s * s) + 0.01)), INK);
}
fn line_step(t: &mut Turn, seconds: f32) -> bool {
    let a = t.end.go(t.value, 0.016, 0.0004, seconds);
    let b = t.slow.go(t.value, 0.085, 0.0004, seconds);
    let c = t.more.go(f32::from(t.held), 0.04, 0.008, seconds);
    a || b || c
}

// ---- String: pulled from 0, it rings after it is let go

fn string(t: &Turn, fit: &Fit, to: &mut Sheet) {
    let wave = |x: f32| t.shake * (7.0 * (PI * x).sin() * (t.time * 58.0).cos() + 2.4 * (PI * 3.0 * x).sin() * (t.time * 141.0).cos());
    let on = |x: f32| at(fit.size * x, wave(x));
    let (a, b) = t.between(t.end.at);
    to.path((0..=64).map(|i| on(i as f32 / 64.0)), THIN, FAINT);
    to.path((0..=32).map(|i| on(mix(a, b, i as f32 / 32.0))), BOLD, INK);
    if t.zero > 0.0 {
        to.line(at(fit.size * t.zero, -10.0), at(fit.size * t.zero, -6.0), 1.4, INK);
    }
}
fn string_step(t: &mut Turn, seconds: f32) -> bool {
    let shaking = !t.held && t.shake > 0.0;
    if shaking {
        t.time += seconds;
        t.shake *= (-seconds / 0.22).exp();
    }
    if t.held || t.shake < 0.01 {
        (t.shake, t.time) = (0.0, 0.0);
    }
    t.end.go(t.value, 0.02, 0.0004, seconds) || shaking
}

// ---- Steps: the chosen step swells and its neighbors move closer

fn notch(t: &Turn, fit: &Fit, to: &mut Sheet) {
    // The width of each step is shared out by how close it is to the chosen place
    let near = |i: usize| (-(i as f32 - t.end.at).powi(2) / 0.45).exp();
    let total: f32 = (0..t.count).map(|i| 1.0 + 1.6 * near(i)).sum();
    let gap = (0.1 / t.count as f32).min(0.008);
    let mut from = 0.0;
    for i in 0..t.count {
        let (n, wide) = (near(i), (1.0 + 1.6 * near(i)) / total);
        to.arc(O, fit.size, place(from + gap), place(from + wide - gap), mix(1.6, 9.0, n), if n > 0.5 { INK } else { SOFT.times(0.85 + n) });
        from += wide;
    }
}
fn notch_step(t: &mut Turn, seconds: f32) -> bool {
    t.end.go(t.value, 0.04, 0.003, seconds)
}

// ---- Rise: the steps around the finger rise

fn dock(t: &Turn, fit: &Fit, to: &mut Sheet) {
    let wide = fit.size / t.count as f32;
    // With many steps, they are made thinner
    let thick = (wide * 0.62).min(9.0);
    for i in 0..t.count {
        let away = i as f32 - t.end.at;
        let (near, on) = ((-away.powi(2) / 1.4).exp(), (1.0 - away.abs()).clamp(0.0, 1.0));
        let x = (i as f32 + 0.5) * wide;
        let high = 7.0 + 22.0 * near * t.more.at + 6.0 * on;
        to.line(at(x, 16.0), at(x, 16.0 - high), mix(1.6, thick, on), INK.times(0.5 + 0.5 * on));
    }
}
fn dock_step(t: &mut Turn, seconds: f32) -> bool {
    let a = t.end.go(if t.held { t.over } else { t.value }, 0.03, 0.003, seconds);
    let b = t.more.swing(f32::from(t.held), 3.4, 0.09, 0.004, seconds);
    a || b
}
