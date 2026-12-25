//! 値 1 つを回す・引く部品の見た目。輪は、まっすぐな線を曲げたもの。`volund.toml` の `look` で選ぶ

use crate::view::line::{Point, at};
use crate::view::motion::{Pose, Spring, ease, mix, span};
use crate::view::piece::{around, far, turn_of};
use crate::view::sheet::{BOLD, FAINT, INK, SOFT, Sheet, THIN};
use std::f32::consts::PI;

const O: Point = at(0.0, 0.0);
const LEAST: f32 = 0.012; // 0 の所でも、どこにあるかが見えるだけの長さ

/// 見た目 1 つ
#[derive(Clone, Copy, Debug)]
pub struct Dial {
    draw: fn(&Turn, &Fit, &mut Sheet),
    step: fn(&mut Turn, f32) -> bool,
    pull: Pull,
    pub form: Form,
    /// 段階のあるつまみのもの
    pub steps: bool,
    /// 0 の所で引っかかる幅（全体を 1 として）
    snap: f32,
}

/// 置き方
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// 輪。まんなかに数
    Round,
    /// 輪。まんなかが狭いので、数は小さく
    Tight,
    /// まっすぐ。左に名前、右に数
    Flat,
}

/// 引き方
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pull {
    /// 上か右で増える
    Free,
    /// 中心から離れるほど細かい
    Far,
    /// 中心のまわりを、この数だけ回ると端から端まで
    Around(f32),
    /// 線に沿って。押した所へ飛ぶなら true
    Along(bool),
    /// 押した所にあるもの
    Place,
}

/// 置く場所に合わせた大きさ
#[derive(Clone, Copy)]
pub struct Fit {
    /// 輪の半径か、線の長さ
    pub size: f32,
    /// まっすぐにほどいたときの長さ
    pub long: f32,
    /// 下に名前が近い
    pub low: bool,
}

/// 動いている様子
pub struct Turn {
    /// 値。0〜1 か、段階の番号
    pub value: f32,
    /// 太い線が伸び始める所
    pub zero: f32,
    /// 段階の数。連続する値なら 0
    pub count: usize,
    pub held: bool,
    away: f32, // 何倍細かく引いているか
    over: f32, // 指のある段
    end: Spring,
    slow: Spring,
    more: Spring, // つかんでいる度合い
    line: Pose,
    shake: f32,
    time: f32,
}

macro_rules! dials {
    ($($constant:ident $name:literal $draw:ident $step:ident $pull:expr, $form:ident $steps:literal $snap:literal)*) => {
        $(#[allow(missing_docs)] pub const $constant: Dial = Dial { draw: $draw, step: $step, pull: $pull, form: Form::$form, steps: $steps, snap: $snap };)*
        /// `look` に書ける名前と、その見た目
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
    /// つかんだ、離した
    pub fn hold(&mut self, on: bool) {
        if self.held && !on {
            (self.shake, self.time, self.away) = (((self.value - self.zero).abs() * 2.0).min(1.0), 0.0, 1.0);
        }
        self.held = on;
    }

    /// 太い線の、短すぎない両端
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
    /// 輪なら中心、線なら左の端を (0, 0) にして描く。数と名前は、呼ぶ側が描く
    pub fn draw(&self, turn: &Turn, fit: &Fit, to: &mut Sheet) {
        (self.draw)(turn, fit, to);
    }
    /// 新しい値へ向かう
    pub fn go(&self, turn: &mut Turn, value: f32) {
        if self.snap > 0.0 && turn.held && value == turn.zero && turn.value != value {
            turn.more = Spring { at: 1.0, speed: 0.0 }; // 0 で引っかかった
        }
        turn.value = value;
    }
    /// 絵が変わるなら true
    pub fn step(&self, turn: &mut Turn, seconds: f32) -> bool {
        (self.step)(turn, seconds)
    }

    /// 押したときの値（0〜1）。`p` は (0, 0) からの場所。押しただけでは動かないものは None
    pub fn press(&self, turn: &mut Turn, fit: &Fit, p: Point) -> Option<f64> {
        turn.away = 1.0;
        match self.pull {
            Pull::Along(true) if p.y.abs() < 18.0 => Some(f64::from(p.x / fit.size).clamp(0.0, 1.0)),
            Pull::Place => Some(self.at_step(turn, fit, p)),
            _ => None,
        }
    }
    /// `from` から `to` へ引いたあとの値（0〜1）。`now` は、丸める前の今の値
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
    /// 0 の近くなら、0 に引き寄せた値
    pub fn snapped(&self, turn: &Turn, exact: f64) -> f64 {
        let zero = f64::from(turn.zero);
        if (exact - zero).abs() < f64::from(self.snap) { zero } else { exact }
    }
}

/// 輪の上の場所。真上を 0 として、左右に 135 度まで
fn place(value: f32) -> f32 {
    (value - 0.5) * 0.75
}

// ---- 輪：つかむと、ほどけて物差しになる

fn uncurl(t: &Turn, fit: &Fit, to: &mut Sheet) {
    let (r, open) = (fit.size, t.more.at.clamp(0.0, 1.0));
    let k = 1.0 - open;
    // 線の上の場所（0〜1）。曲がり具合だけを変えて、輪からまっすぐまで
    let on = |s: f32| {
        let (s, bend) = ((s - 0.5) * mix(fit.long, 1.5 * PI * r, k), k / r);
        let turn = s * bend;
        let (x, y) = if turn.abs() < 1.0e-3 { (s, 0.5 * s * turn) } else { (turn.sin() / bend, (1.0 - turn.cos()) / bend) };
        at(x, y - r + 8.0 * open)
    };
    to.path((0..=48).map(|i| on(i as f32 / 48.0)), THIN, FAINT);
    // 動いている間は、先が細く長く伸びる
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

// ---- 太る輪：押すと太り、2 つの端が追いかける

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

// ---- まんなか：0 の所に目盛りがあり、少し引っかかる

fn centre(t: &Turn, fit: &Fit, to: &mut Sheet) {
    to.arc(O, fit.size, place(0.0), place(1.0), THIN, FAINT);
    let (a, b) = t.line.ends();
    to.arc(O, fit.size, place(a), place(b), BOLD, INK);
    // 上の部品や名前に届かない長さ
    let (r, long) = if fit.low { (fit.size + 5.0, 4.0 + 6.0 * t.more.at) } else { (fit.size + 6.0, 5.0 + 9.0 * t.more.at) };
    to.line(around(O, r, place(t.zero)), around(O, r + long, place(t.zero)), 1.6, INK);
}
fn centre_step(t: &mut Turn, seconds: f32) -> bool {
    let a = t.line.step_at(t.ends(), (0.02, 0.05), 0.0004, seconds);
    let b = t.more.swing(0.0, 5.0, 0.07, 0.004, seconds);
    a || b
}

// ---- 時計の針：針の先の目盛りが大きくなる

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

// ---- うずまき：3 周で 1 つの範囲

const COILS: f32 = 3.0;

fn coil(t: &Turn, fit: &Fit, to: &mut Sheet) {
    // 下に名前が近ければ、上で終わるように巻く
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

// ---- 拡大鏡：中心から離すほど、目盛りが開いて細かくなる

fn vernier(t: &Turn, fit: &Fit, to: &mut Sheet) {
    let (v, zoom, r) = (t.end.at, 1.0 + t.more.at.max(0.0), fit.size);
    let (a, b) = t.between(v);
    to.arc(O, r - 6.0, place(0.0), place(1.0), THIN, FAINT);
    to.arc(O, r - 6.0, place(a), place(b), BOLD, INK);
    // 外側の目盛りは、今の値を中心に拡大される。隣の目盛りとの間が開いたら、細かい目盛りが生える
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

// ---- 線：動いている間だけ、先が尖る

fn line(t: &Turn, fit: &Fit, to: &mut Sheet) {
    to.line(O, at(fit.size, 0.0), THIN, FAINT);
    let x = |v: f32| at(fit.size * v, 0.0);
    let thick = mix(BOLD, 9.0, t.more.at);
    // 遅れて付いてくる点との差が、先の尖りになる
    let (end, slow) = (t.end.at, t.slow.at);
    let sharp = (end - t.zero).abs() > LEAST && (end - slow).abs() > 0.004 && (end - t.zero) * (slow - t.zero) >= 0.0;
    if !sharp {
        let (a, b) = t.between(end);
        return to.line(x(a), x(b), thick, INK);
    }
    // 0 から遠いほうへ向かって細くなる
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

// ---- 弦：0 から引っぱると、離したあと鳴る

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

// ---- 段：選んだ段がふくらみ、隣が寄る

fn notch(t: &Turn, fit: &Fit, to: &mut Sheet) {
    // 段ごとの幅を、選んだ所からの近さで分け合う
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

// ---- せり上がり：指のまわりの段が上がる

fn dock(t: &Turn, fit: &Fit, to: &mut Sheet) {
    let wide = fit.size / t.count as f32;
    // 段が多ければ、細くする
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
