//! 入り切りの見た目。`volund.toml` の `look` で選ぶ

use crate::view::line::{Area, Point, at};
use crate::view::motion::{Pose, Spring, mix, span};
use crate::view::piece::around;
use crate::view::sheet::{FAINT, INK, Sheet};
use std::f32::consts::TAU;

/// 見た目 1 つ
#[derive(Clone, Copy, Debug)]
pub struct Latch {
    draw: fn(&Flip, f32, &mut Sheet),
    step: fn(&mut Flip, f32) -> bool,
    rest: [(f32, f32); 2], // 切と入で、止まっているときの線の両端
}

/// 動いている様子
pub struct Flip {
    pub on: bool,
    /// 押している途中
    pub down: bool,
    line: Pose,
    turn: Spring, // 切が −1、入が 1
    press: Spring,
    lit: Spring,
    time: f32,
}

macro_rules! latches {
    ($($constant:ident $name:literal $draw:ident $step:ident $off:expr, $on:expr;)*) => {
        $(#[allow(missing_docs)] pub const $constant: Latch = Latch { draw: $draw, step: $step, rest: [$off, $on] };)*
        /// `look` に書ける名前と、その見た目
        pub const ALL: &[(&str, Latch)] = &[$(($name, $constant)),*];
    };
}
latches! {
    SLIDE "slide" slide slide_step (0.0, 0.22), (0.0, 1.0);
    CHECK "check" check check_step (0.0, 0.0), (0.0, 1.0);
    POWER "power" power power_step (0.12, 0.88), (0.0, 1.0);
    LEVER "lever" lever lever_step (0.0, 0.0), (0.0, 0.0);
    POLARITY "polarity" polarity polarity_step (0.0, 0.0), (0.0, 0.0);
}

impl Flip {
    /// 入っている度合い。0 が切、1 が入。名前の濃さに使う
    pub fn lit(&self) -> f32 {
        self.lit.at.clamp(0.0, 1.0)
    }
}

impl Latch {
    pub fn start(&self, on: bool) -> Flip {
        let turn = if on { 1.0 } else { -1.0 };
        Flip { on, down: false, line: Pose::at(self.rest[usize::from(on)]), turn: Spring::new(turn), press: Spring::new(0.0), lit: Spring::new(f32::from(on)), time: 9.0 }
    }
    /// 幅 `wide` の中に描く。(0, 0) は、左の端の、高さのまんなか
    pub fn draw(&self, flip: &Flip, wide: f32, to: &mut Sheet) {
        (self.draw)(flip, wide, to);
    }
    /// 絵が変わるなら true
    pub fn step(&self, flip: &mut Flip, seconds: f32) -> bool {
        let lit = flip.lit.go(f32::from(flip.on), 0.03, 0.004, seconds);
        (self.step)(flip, seconds) || lit
    }
}

/// 小さく描くときの太さ。長さと同じだけ細くすると、見えなくなる
fn thin(thick: f32, wide: f32, usual: f32) -> f32 {
    thick * (0.35 + 0.65 * (wide / usual).min(1.0))
}

// ---- スイッチ：太い所が、線の上を滑る

fn slide(f: &Flip, wide: f32, to: &mut Sheet) {
    to.line(at(0.0, 0.0), at(wide, 0.0), 1.2, FAINT);
    let (a, b) = f.line.ends();
    to.line(at(a * wide, 0.0), at(b * wide, 0.0), thin(9.0 + 4.0 * f.press.at, wide, 36.0), INK);
}
fn slide_step(f: &mut Flip, seconds: f32) -> bool {
    let a = f.press.go(f32::from(f.down), 0.015, 0.01, seconds);
    let b = f.line.step_at(if f.on { SLIDE.rest[1] } else { SLIDE.rest[0] }, (0.028, 0.062), 0.0006, seconds);
    a || b
}

// ---- チェック：ひと筆で書いて、ひと筆で消える

fn check(f: &Flip, _: f32, to: &mut Sheet) {
    to.frame(Area { x0: 0.0, y0: -11.0, x1: 22.0, y1: 11.0 }, mix(1.2, 4.0, f.press.at).max(1.0), INK);
    let points = [at(4.5, -0.5), at(9.5, 5.0), at(25.0, -13.0)];
    let along = |a: Point, b: Point, s: f32| at(mix(a.x, b.x, s), mix(a.y, b.y, s));
    let on = |s: f32| if s < 0.28 { along(points[0], points[1], s / 0.28) } else { along(points[1], points[2], (s - 0.28) / 0.72) };
    let (a, b) = f.line.ends();
    if b - a > 0.01 {
        let mut path = vec![on(a)];
        if a < 0.28 && b > 0.28 {
            path.push(points[1]);
        }
        path.push(on(b));
        to.path(path, 4.4, INK);
    }
}
fn check_step(f: &mut Flip, seconds: f32) -> bool {
    // 消えるときは、書き始めの側から消える
    let (a, b) = f.line.ends();
    let wiped = (!f.on && a > 0.985) || (f.on && a > 0.01);
    if wiped {
        f.line = Pose::at((0.0, 0.0));
    }
    let goal = if f.on { (0.0, 1.0) } else if b > 0.01 && a <= 0.985 { (1.0, 1.0) } else { (0.0, 0.0) };
    let x = f.line.step_at(goal, (0.045, 0.045), 0.002, seconds);
    f.press.go(f32::from(f.down), 0.03, 0.008, seconds) || x || wiped
}

// ---- 電源：電気が通ると、輪が閉じる

fn power(f: &Flip, wide: f32, to: &mut Sheet) {
    let r = wide * 0.5 - 1.5;
    let (mid, q) = (at(wide * 0.5, 0.0), r / 26.0);
    let (a, b) = f.line.ends();
    let on = 1.0 - ((0.38 - (b - a - 0.76).abs()) / 0.38).clamp(0.0, 1.0);
    to.arc(mid, r, a, b, thin(mix(3.4, 7.5, on), r, 26.0), INK);
    to.line(at(mid.x, mix(-30.0, -22.8, on) * q), at(mid.x, mix(-2.0, 2.0, on) * q), thin(mix(3.4, 6.0, on), r, 26.0), INK);
    // 入った瞬間だけ、外へ輪が 1 つ広がる
    if f.time < 0.5 {
        let t = f.time / 0.5;
        to.arc(mid, r + 20.0 * q * (1.0 - (1.0 - t) * (1.0 - t)), 0.0, 1.0, 3.0 * (1.0 - t), INK.times(1.0 - t));
    }
}
fn power_step(f: &mut Flip, seconds: f32) -> bool {
    let before = f.line.ends().0;
    let moving = f.line.step_at(if f.on { POWER.rest[1] } else { POWER.rest[0] }, (0.05, 0.05), 0.0008, seconds);
    if f.on && before > 0.02 && f.line.ends().0 <= 0.02 {
        f.time = 0.0;
    }
    f.time += seconds;
    moving || f.time < 0.5 + seconds
}

// ---- レバー：山を越えて、ぱたんと倒れる

fn lever(f: &Flip, wide: f32, to: &mut Sheet) {
    let q = wide / 64.0;
    let foot = at(wide * 0.5, 20.0 * q);
    let turn = f.turn.at * 0.125;
    to.arc(foot, 11.0 * q, -0.25, 0.25, 1.2, FAINT);
    to.taper([(foot, thin(6.0, wide, 64.0)), (around(foot, 46.0 * q, turn), thin(11.0, wide, 64.0))], INK);
    to.dot(foot, thin(5.0, wide, 64.0), INK);
    to.line(at(0.0, foot.y + 6.0 * q), at(wide, foot.y + 6.0 * q), 1.6, INK);
}
fn lever_step(f: &mut Flip, seconds: f32) -> bool {
    let goal = if f.on { 1.0 } else { -1.0 } * if f.down { 0.82 } else { 1.0 };
    // 山を越えるまでは重く、越えたら軽い
    let moving = f.turn.swing(goal, 2.8, 0.13, 0.004, seconds * mix(0.55, 1.5, span(f.turn.at * goal.signum(), -1.0, 0.4)));
    if f.turn.at.abs() > 1.0 && f.turn.at.signum() == goal.signum() {
        // 台にぶつかって、はね返る
        (f.turn.at, f.turn.speed) = (f.turn.at.signum(), -f.turn.speed * 0.42);
    }
    moving
}

// ---- 極性：波が、自分でひっくり返る

fn polarity(f: &Flip, wide: f32, to: &mut Sheet) {
    let form = |x: f32| (x * TAU).sin() * 0.72 + (x * TAU * 2.0).sin() * 0.36;
    let (t, high, thick) = (-f.turn.at, (wide * 0.35).min(30.0), thin(4.0, wide, 128.0).max(2.4));
    to.line(at(0.0, 0.0), at(wide, 0.0), 1.2, FAINT);
    // 紙をめくるように、軸のまわりで裏返る。太さは奥行き
    let point = |x: f32| (at(wide * x, -high * form(x) * t), thick * (1.0 + 0.45 * form(x) * (1.0 - t * t).max(0.0).sqrt()));
    to.taper((0..=64).map(|i| point(i as f32 / 64.0)), INK);
}
fn polarity_step(f: &mut Flip, seconds: f32) -> bool {
    f.turn.swing(if f.on { 1.0 } else { -1.0 }, 1.9, 0.13, 0.003, seconds)
}
