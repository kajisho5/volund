//! つまみ。輪は、まっすぐな線を曲げたもの

use super::{Entry, Grip, SMALL, digits, hertz, hertz_text};
use crate::view::line::{Point, at};
use crate::view::motion::{Pose, Spring, ease, mix, span};
use crate::view::piece::{Key, Phase, Piece, Sound, Touch, around, far, turn_of};
use crate::view::sheet::{FAINT, INK, MARKS, NAME, SOFT, Sheet, Side, UNIT, VALUE};
use std::f32::consts::{PI, TAU};

pub const ALL: &[Entry] = &[
    Entry { name: ["Ring", "輪"], say: ["Hold it and the ring uncurls into a ruler", "つかむと、輪がほどけて物差しになる"], make: || Box::new(Ring::new()) },
    Entry { name: ["Swell", "太る輪"], say: ["It swells when you press, then the ends chase", "押すと太り、2 つの端が追いかける"], make: || Box::new(Swell::new()) },
    Entry { name: ["Centre", "まんなか"], say: ["Plus and minus from the top. It clicks at zero", "上が 0。0 で少し引っかかる"], make: || Box::new(Centre::new()) },
    Entry { name: ["Notch", "段"], say: ["Steps. The chosen one grows, its neighbours lean in", "段で選ぶ。選んだ段がふくらむ"], make: || Box::new(Notch::new()) },
    Entry { name: ["Span", "はば"], say: ["Two ends on one ring. Drag an end, or the middle", "両端を別々に。まんなかで両方"], make: || Box::new(Span::new()) },
    Entry { name: ["Depth", "ゆれ幅"], say: ["Outside sets the value, inside sets how far it moves", "外側で値、内側でゆれ幅"], make: || Box::new(Depth::new()) },
    Entry { name: ["Endless", "終わりなし"], say: ["Spin it round and round. Flick and let it coast", "何周でも回る。はじくと惰性で回る"], make: || Box::new(Endless::new()) },
    Entry { name: ["Coil", "うずまき"], say: ["Three turns for one range, three times finer", "3 周で 1 つの範囲。その分だけ細かい"], make: || Box::new(Coil::new()) },
    Entry { name: ["Nest", "入れ子"], say: ["Three values in one knob. Pick a ring", "1 つに 3 つの値。輪を選んで回す"], make: || Box::new(Nest::new()) },
    Entry { name: ["Hand", "時計の針"], say: ["The marks grow where the hand points", "針の先の目盛りが大きくなる"], make: || Box::new(Hand::new()) },
    Entry { name: ["Threshold", "しきい値"], say: ["Thick where the sound has been. Set the line in it", "太い所が、音のいた大きさ。そこに線を引く"], make: || Box::new(Threshold::new()) },
    Entry { name: ["Vernier", "拡大鏡"], say: ["Pull away from the centre for a ten times finer scale", "中心から離すほど、10 倍まで細かくなる"], make: || Box::new(Vernier::new()) },
];

const MID: Point = at(80.0, 62.0);
const R: f32 = 48.0;
const THIN: f32 = 1.2;
const BOLD: f32 = 6.5;
const TURN: Point = at(0.707, -0.707); // 右と上で増える
const LONG: f32 = 150.0;

/// 角度のない輪の上の場所。真上を 0 として、左右に 135 度まで
fn place(value: f32) -> f32 {
    (value - 0.5) * 0.75
}

fn on_knob(p: Point) -> bool {
    far(p, MID) < 62.0
}

fn label(to: &mut Sheet, number: &str, unit: &str, name: &str) {
    to.fitted(number, at(MID.x, MID.y + if unit.is_empty() { 9.5 } else { 8.0 }), VALUE, INK, Side::Middle, 74.0);
    to.text(unit, at(MID.x, MID.y + 25.0), UNIT, SOFT, Side::Middle);
    to.text(name, at(MID.x, 130.0), NAME, INK, Side::Middle);
}

/// 数 1 つのつまみに共通の受け答え
macro_rules! one_grip {
    () => {
        fn size(&self) -> (f32, f32) {
            SMALL
        }
        fn grabs(&self, at: Point) -> bool {
            on_knob(at)
        }
        fn key(&mut self, key: Key, fine: bool) -> bool {
            self.grip.key(key, fine)
        }
        fn changed(&self) -> bool {
            self.grip.changed()
        }
        fn reset(&mut self) {
            self.grip.reset();
        }
    };
}

// ---- 輪：つかむと、ほどける

struct Ring {
    grip: Grip,
    end: Spring,
    curl: Spring, // 1 が輪、0 がまっすぐ
}

impl Ring {
    fn new() -> Self {
        Ring { grip: Grip::new(0.62), end: Spring::new(0.62), curl: Spring::new(1.0) }
    }
    /// 線の上の場所（0〜1）。曲がり具合だけを変えて、輪からまっすぐまで
    fn on(&self, s: f32) -> Point {
        let k = self.curl.at.clamp(0.0, 1.0);
        let long = mix(136.0, 1.5 * PI * R, k);
        let (s, bend) = ((s - 0.5) * long, k / R);
        let turn = s * bend;
        let (x, y) = if turn.abs() < 1.0e-3 { (s, 0.5 * s * turn) } else { (turn.sin() / bend, (1.0 - turn.cos()) / bend) };
        at(MID.x + x, MID.y - R + y + 8.0 * (1.0 - k))
    }
}

impl Piece for Ring {
    one_grip!();
    fn draw(&self, to: &mut Sheet) {
        to.path((0..=48).map(|i| self.on(i as f32 / 48.0)), THIN, FAINT);
        let end = self.end.at.max(0.012);
        // 動いている間は、先が細く長く伸びる
        let tip = (self.end.speed * 0.02).clamp(-0.12, 0.12).abs();
        let n = (end * 60.0).ceil().max(2.0);
        to.taper((0..=n as u32).map(|i| i as f32 / n * end).map(|s| (self.on(s), BOLD * (1.0 - (span(s, end - tip, end) * if tip > 0.004 { 1.0 } else { 0.0 }).powi(2) * 0.85))), INK);
        let open = 1.0 - self.curl.at.clamp(0.0, 1.0);
        for i in 0..=10 {
            let p = self.on(i as f32 / 10.0);
            to.line(at(p.x, p.y + 8.0), at(p.x, p.y + if i % 5 == 0 { 15.0 } else { 12.0 }), 1.0, FAINT.times(open * open));
        }
        label(to, &digits(self.grip.value * 24.0), "dB", "Drive");
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.end.go(self.grip.value, 0.022, 0.0004, seconds);
        let b = self.curl.go(if self.grip.held() { 0.0 } else { 1.0 }, if self.grip.held() { 0.05 } else { 0.07 }, 0.001, seconds);
        a || b
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.drag(touch, TURN, LONG);
    }
    fn says(&self) -> String {
        format!("Drive {} dB", digits(self.grip.value * 24.0))
    }
}

// ---- 太る輪：押すと太り、2 つの端が追いかける

struct Swell {
    grip: Grip,
    end: Spring,
    thick: Spring,
}

impl Swell {
    fn new() -> Self {
        Swell { grip: Grip::new(0.4), end: Spring::new(0.4), thick: Spring::new(BOLD) }
    }
}

impl Piece for Swell {
    one_grip!();
    fn draw(&self, to: &mut Sheet) {
        to.arc(MID, R, place(self.end.at.clamp(0.0, 1.0)), place(1.0), THIN, FAINT);
        to.arc(MID, R - (self.thick.at - BOLD) * 0.5, place(0.0), place(self.end.at.max(0.012)), self.thick.at.max(1.0), INK);
        label(to, &format!("{:.0}%", self.grip.value * 100.0), "", "Mix");
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.end.swing(self.grip.value, 3.2, 0.09, 0.0006, seconds);
        let b = self.thick.swing(if self.grip.held() { 14.0 } else { BOLD }, 4.0, 0.08, 0.03, seconds);
        a || b
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.drag(touch, TURN, LONG);
    }
    fn says(&self) -> String {
        format!("Mix {:.0}%", self.grip.value * 100.0)
    }
}

// ---- まんなか：上が 0

struct Centre {
    grip: Grip,
    raw: f32,
    line: Pose,
    click: Spring,
}

impl Centre {
    fn new() -> Self {
        Centre { grip: Grip::new(0.5), raw: 0.5, line: Pose::at((0.5, 0.5)), click: Spring::new(0.0) }
    }
    fn goal(&self) -> (f32, f32) {
        let v = self.grip.value;
        (v.min(0.5) - 0.006, v.max(0.5) + 0.006)
    }
}

impl Piece for Centre {
    fn size(&self) -> (f32, f32) {
        SMALL
    }
    fn grabs(&self, at: Point) -> bool {
        on_knob(at)
    }
    fn draw(&self, to: &mut Sheet) {
        to.arc(MID, R, place(0.0), place(1.0), THIN, FAINT);
        let (a, b) = self.line.ends();
        to.arc(MID, R, place(a), place(b), BOLD, INK);
        let long = 5.0 + 9.0 * self.click.at;
        to.line(at(MID.x, MID.y - R - 6.0 - long), at(MID.x, MID.y - R - 6.0), 1.6, INK);
        let v = (self.grip.value - 0.5) * 24.0;
        label(to, &if v.abs() < 0.005 { "0".into() } else { format!("{}{}", if v > 0.0 { "+" } else { "" }, digits(v)) }, "dB", "Gain");
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.line.step_at(self.goal(), (0.02, 0.05), 0.0004, seconds);
        let b = self.click.swing(0.0, 5.0, 0.07, 0.004, seconds);
        a || b
    }
    fn touch(&mut self, touch: &Touch) {
        // 手の動きは別に覚えて、0 の近くだけ 0 に引き寄せる
        let shown = self.grip.value;
        self.grip.value = self.raw;
        self.grip.drag(touch, TURN, LONG);
        self.raw = self.grip.value;
        if (self.raw - 0.5).abs() < 0.022 {
            self.grip.value = 0.5;
        }
        if shown != 0.5 && self.grip.value == 0.5 {
            self.click = Spring { at: 1.0, speed: 0.0 };
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let used = self.grip.key(key, fine);
        self.raw = self.grip.value;
        used
    }
    fn changed(&self) -> bool {
        self.grip.changed()
    }
    fn reset(&mut self) {
        self.grip.reset();
        self.raw = 0.5;
    }
    fn says(&self) -> String {
        format!("Gain {} dB", digits((self.grip.value - 0.5) * 24.0))
    }
}

// ---- 段：選んだ段がふくらむ

struct Notch {
    grip: Grip,
    spot: Spring,
}

const RATIOS: [&str; 7] = ["1.5", "2", "3", "4", "6", "10", "20"];

impl Notch {
    fn new() -> Self {
        Notch { grip: Grip::new(0.5), spot: Spring::new(3.0) }
    }
    fn index(&self) -> usize {
        (self.grip.value * 6.0).round() as usize
    }
}

impl Piece for Notch {
    fn size(&self) -> (f32, f32) {
        SMALL
    }
    fn grabs(&self, at: Point) -> bool {
        on_knob(at)
    }
    fn draw(&self, to: &mut Sheet) {
        // 段ごとの幅を、選んだ所からの近さで分け合う
        let near = |i: usize| (-(i as f32 - self.spot.at).powi(2) / 0.45).exp();
        let total: f32 = (0..7).map(|i| 1.0 + 1.6 * near(i)).sum();
        let mut from = 0.0;
        for i in 0..7 {
            let (n, wide) = (near(i), (1.0 + 1.6 * near(i)) / total);
            to.arc(MID, R, place(from + 0.008), place(from + wide - 0.008), mix(1.6, 9.0, n), if n > 0.5 { INK } else { SOFT.times(0.85 + n) });
            from += wide;
        }
        label(to, RATIOS[self.index()], ": 1", "Ratio");
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.spot.go(self.index() as f32, 0.04, 0.003, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.drag(touch, TURN, LONG);
        if touch.phase == Phase::Wheel {
            self.grip.set((self.index() as f32 + (touch.turn.x - touch.turn.y).signum()) / 6.0);
        }
        if matches!(touch.phase, Phase::Up) {
            self.grip.set(self.index() as f32 / 6.0);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        let to = match key {
            Key::Left | Key::Down => self.index().saturating_sub(1),
            Key::Right | Key::Up => self.index() + 1,
            Key::Home => 0,
            Key::End => 6,
            Key::Delete => 3,
            _ => return false,
        };
        self.grip.set(to as f32 / 6.0);
        true
    }
    fn changed(&self) -> bool {
        self.index() != 3
    }
    fn reset(&mut self) {
        self.grip.reset();
    }
    fn says(&self) -> String {
        format!("Ratio {} to 1", RATIOS[self.index()])
    }
}

// ---- はば：両端を別々に

struct Span {
    low: Grip,
    high: Grip,
    ends: [Spring; 2],
    part: usize, // 0 が低いほう、1 が高いほう、2 が両方
    grow: [Spring; 2],
}

impl Span {
    fn new() -> Self {
        Span { low: Grip::new(0.3), high: Grip::new(0.72), ends: [Spring::new(0.3), Spring::new(0.72)], part: 2, grow: [Spring::new(0.0); 2] }
    }
    fn held(&self) -> bool {
        self.low.held() || self.high.held()
    }
}

impl Piece for Span {
    fn size(&self) -> (f32, f32) {
        SMALL
    }
    fn grabs(&self, at: Point) -> bool {
        on_knob(at)
    }
    fn draw(&self, to: &mut Sheet) {
        to.arc(MID, R, place(0.0), place(1.0), THIN, FAINT);
        let [a, b] = self.ends.map(|e| e.at);
        to.arc(MID, R, place(a), place(b), BOLD, INK);
        for (e, g) in [a, b].into_iter().zip(self.grow) {
            let (r0, r1) = (R - 6.0 - 3.0 * g.at, R + 6.0 + 5.0 * g.at);
            to.line(around(MID, r0, place(e)), around(MID, r1, place(e)), 2.0 + 1.5 * g.at, INK);
        }
        for (v, y) in [(self.high.value, -4.0), (self.low.value, 17.0)] {
            let (n, unit) = hertz_text(hertz(v));
            to.text(&format!("{n} {unit}"), at(MID.x, MID.y + y), NAME, INK, Side::Middle);
        }
        to.text("Band", at(MID.x, 130.0), NAME, INK, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let held = self.held();
        let mut moving = false;
        for (i, goal) in [self.low.value, self.high.value].into_iter().enumerate() {
            moving |= self.ends[i].go(goal, 0.025, 0.0004, seconds);
            moving |= self.grow[i].go(if held && (self.part == i || self.part == 2) { 1.0 } else { 0.0 }, 0.04, 0.004, seconds);
        }
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Down {
            let turn = (turn_of(MID, touch.at) + 0.5).rem_euclid(1.0) - 0.5;
            let v = (turn / 0.75 + 0.5).clamp(0.0, 1.0);
            let (a, b) = ((v - self.low.value).abs(), (v - self.high.value).abs());
            self.part = if far(touch.at, MID) < 26.0 || a.min(b) > 0.12 { 2 } else { usize::from(b < a) };
        }
        let (low, high) = (self.low.value, self.high.value);
        if self.part != 1 || touch.taps == 2 {
            self.low.drag(touch, TURN, LONG);
        }
        if self.part != 0 || touch.taps == 2 {
            self.high.drag(touch, TURN, LONG);
        }
        if self.part == 2 && touch.phase == Phase::Move {
            // 両方を動かすときは、はばを保つ
            let by = [self.low.value - low, self.high.value - high].into_iter().min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0);
            (self.low.value, self.high.value) = (low + by, high + by);
        }
        self.low.value = self.low.value.min(if self.part == 0 { self.high.value - 0.03 } else { 1.0 });
        self.high.value = self.high.value.max(self.low.value + 0.03).min(1.0);
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let used = self.low.key(key, fine) | self.high.key(key, fine);
        self.high.value = self.high.value.max(self.low.value + 0.03).min(1.0);
        self.low.value = self.low.value.min(self.high.value - 0.03);
        used
    }
    fn changed(&self) -> bool {
        self.low.changed() || self.high.changed()
    }
    fn reset(&mut self) {
        self.low.reset();
        self.high.reset();
    }
    fn says(&self) -> String {
        format!("Band {:.0} to {:.0} Hz", hertz(self.low.value), hertz(self.high.value))
    }
}

// ---- ゆれ幅：外側で値、内側でゆれ幅

struct Depth {
    grip: Grip,
    depth: Grip,
    end: Spring,
    wide: Spring,
    time: f32,
    inside: bool,
    grow: Spring,
}

impl Depth {
    fn new() -> Self {
        Depth { grip: Grip::new(0.5), depth: Grip::new(0.22), end: Spring::new(0.5), wide: Spring::new(0.22), time: 0.0, inside: false, grow: Spring::new(0.0) }
    }
}

impl Piece for Depth {
    fn size(&self) -> (f32, f32) {
        SMALL
    }
    fn grabs(&self, at: Point) -> bool {
        on_knob(at)
    }
    fn draw(&self, to: &mut Sheet) {
        let (v, d) = (self.end.at, self.wide.at);
        to.arc(MID, R, place(0.0), place(1.0), THIN, FAINT);
        to.arc(MID, R, place(0.0), place(v.max(0.012)), BOLD, INK);
        // 内側の細い輪が、ゆれる範囲。太い所が、いまいる場所
        let r = R - 10.0;
        let (a, b) = ((v - d).max(0.0), (v + d).min(1.0));
        to.arc(MID, r, place(a), place(b.max(a + 0.004)), 1.6 + 1.6 * self.grow.at, INK);
        let now = (v + d * (self.time * TAU * 0.6).sin()).clamp(0.0, 1.0);
        let speed = (self.time * TAU * 0.6).cos().abs() * d * 0.35;
        to.arc(MID, r, place((now - 0.012 - speed * 0.5).max(a.min(0.98))), place((now + 0.012 + speed * 0.5).min(b.max(0.02))), 6.0, INK);
        if self.depth.held() {
            label(to, &format!("±{:.0}", self.depth.value * 100.0), "%", "Depth");
        } else {
            label(to, &format!("{:.0}", self.grip.value * 100.0), "%", "Position");
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time = (self.time + seconds) % 100.0;
        self.end.go(self.grip.value, 0.025, 0.0004, seconds);
        self.wide.go(self.depth.value, 0.035, 0.0004, seconds);
        self.grow.go(if self.depth.held() { 1.0 } else { 0.0 }, 0.04, 0.004, seconds);
        true
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Down {
            self.inside = far(touch.at, MID) < R - 9.0;
        }
        if self.inside {
            self.depth.drag(touch, TURN, LONG);
        } else {
            self.grip.drag(touch, TURN, LONG);
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        self.grip.key(key, fine)
    }
    fn changed(&self) -> bool {
        self.grip.changed() || self.depth.changed()
    }
    fn reset(&mut self) {
        self.grip.reset();
        self.depth.reset();
    }
    fn says(&self) -> String {
        format!("Position {:.0}%, depth {:.0}%", self.grip.value * 100.0, self.depth.value * 100.0)
    }
}

// ---- 終わりなし：何周でも回る

struct Endless {
    turns: f32,
    speed: f32,
    last: Option<f32>,
    calm: Option<f32>,
}

impl Endless {
    fn new() -> Self {
        Endless { turns: 0.0, speed: 0.0, last: None, calm: None }
    }
}

impl Piece for Endless {
    fn size(&self) -> (f32, f32) {
        SMALL
    }
    fn grabs(&self, at: Point) -> bool {
        on_knob(at)
    }
    fn draw(&self, to: &mut Sheet) {
        // 目盛りは輪といっしょに回り、真上に来た所だけ太く長くなる
        for i in 0..48 {
            let turn = (i as f32 / 48.0 + self.turns + 0.5).rem_euclid(1.0) - 0.5;
            let near = (-(turn * 11.0).powi(2)).exp();
            let main = i % 12 == 0;
            let long = 5.0 + if main { 4.0 } else { 0.0 } + 10.0 * near;
            to.line(around(MID, R + 4.0 - long, turn), around(MID, R + 4.0, turn), 1.2 + 3.4 * near + if main { 0.8 } else { 0.0 }, INK.times(0.45 + 0.55 * near.max(if main { 0.6 } else { 0.0 })));
        }
        to.fill([at(MID.x - 5.0, MID.y - R - 14.0), at(MID.x + 5.0, MID.y - R - 14.0), at(MID.x, MID.y - R - 7.5)], INK);
        label(to, &digits(self.turns * 16.0), "bars", "Position");
    }
    fn step(&mut self, seconds: f32) -> bool {
        if let Some(goal) = self.calm {
            let mut s = Spring { at: self.turns, speed: self.speed };
            s.go(goal, 0.07, 0.0005, seconds);
            (self.turns, self.speed) = (s.at, s.speed);
            if s == Spring::new(goal) {
                self.calm = None;
            }
            return true;
        }
        if self.last.is_some() {
            // 止まっている指は、惰性をつけない
            self.speed *= (-seconds / 0.05).exp();
            return true;
        }
        if self.speed.abs() < 0.004 {
            self.speed = 0.0;
            return false;
        }
        self.turns += self.speed * seconds;
        self.speed *= (-seconds / 0.9).exp();
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => (self.last, self.speed, self.calm) = (Some(turn_of(MID, touch.at)), 0.0, None),
            Phase::Move => {
                let now = turn_of(MID, touch.at);
                if let Some(last) = self.last.replace(now) {
                    let by = (now - last + 0.5).rem_euclid(1.0) - 0.5;
                    self.turns += by;
                    self.speed = mix(self.speed, by * 60.0, 0.35).clamp(-6.0, 6.0);
                }
            }
            Phase::Up | Phase::Leave => self.last = None,
            Phase::Wheel => self.speed += (touch.turn.x - touch.turn.y) * 0.12,
            Phase::Over => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 1.0 / 480.0 } else { 1.0 / 48.0 };
        match key {
            Key::Left | Key::Down => self.calm = Some(self.calm.unwrap_or(self.turns) - by),
            Key::Right | Key::Up => self.calm = Some(self.calm.unwrap_or(self.turns) + by),
            Key::Delete | Key::Home => self.reset(),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.turns.abs() > 0.001 && self.calm != Some(0.0)
    }
    fn reset(&mut self) {
        (self.calm, self.last) = (Some(0.0), None);
    }
    fn says(&self) -> String {
        format!("Position {} bars", digits(self.turns * 16.0))
    }
}

// ---- うずまき：3 周で 1 つの範囲

struct Coil {
    grip: Grip,
    end: Spring,
    last: Option<f32>,
    thick: Spring,
}

const COILS: f32 = 3.0;

impl Coil {
    fn new() -> Self {
        Coil { grip: Grip::new(0.66), end: Spring::new(0.66), last: None, thick: Spring::new(4.6) }
    }
    fn on(s: f32) -> Point {
        around(MID, mix(27.0, 55.0, s), s * COILS + 0.5)
    }
}

impl Piece for Coil {
    fn size(&self) -> (f32, f32) {
        SMALL
    }
    fn grabs(&self, at: Point) -> bool {
        on_knob(at)
    }
    fn draw(&self, to: &mut Sheet) {
        to.path((0..=150).map(|i| Self::on(i as f32 / 150.0)), 1.0, FAINT);
        let end = self.end.at.clamp(0.004, 1.0);
        let n = (end * 150.0).ceil();
        to.path((0..=n as u32).map(|i| Self::on(i as f32 / n * end)), self.thick.at, INK);
        let (number, unit) = hertz_text(hertz(self.grip.value));
        to.fitted(&number, at(MID.x, MID.y + 4.0), crate::view::Type { size: 17.0, ..VALUE }, INK, Side::Middle, 44.0);
        to.text(unit, at(MID.x, MID.y + 16.0), MARKS, SOFT, Side::Middle);
        to.text("Cutoff", at(MID.x, 134.0), NAME, INK, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.end.go(self.grip.value, 0.03, 0.0002, seconds);
        let b = self.thick.go(if self.last.is_some() { 6.4 } else { 4.6 }, 0.04, 0.02, seconds);
        a || b
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.grip.reset(),
            Phase::Down => self.last = Some(turn_of(MID, touch.at)),
            Phase::Move => {
                let now = turn_of(MID, touch.at);
                if let Some(last) = self.last.replace(now) {
                    self.grip.add(((now - last + 0.5).rem_euclid(1.0) - 0.5) / COILS * if touch.fine { 0.125 } else { 1.0 });
                }
            }
            Phase::Up | Phase::Leave => self.last = None,
            _ => self.grip.drag(touch, TURN, LONG),
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        self.grip.key(key, fine)
    }
    fn changed(&self) -> bool {
        self.grip.changed()
    }
    fn reset(&mut self) {
        self.grip.reset();
    }
    fn says(&self) -> String {
        let (number, unit) = hertz_text(hertz(self.grip.value));
        format!("Cutoff {number} {unit}")
    }
}

// ---- 入れ子：1 つに 3 つの値

struct Nest {
    grips: [Grip; 3],
    ends: [Spring; 3],
    thick: [Spring; 3],
    part: usize,
    shown: f32, // 触った輪の値を、出しておく残りの秒数
}

const RADII: [f32; 3] = [52.0, 40.0, 28.0];
const BANDS: [&str; 3] = ["High", "Mid", "Low"];

impl Nest {
    fn new() -> Self {
        let usual = [0.7, 0.5, 0.6];
        Nest { grips: usual.map(Grip::new), ends: usual.map(Spring::new), thick: [Spring::new(5.0); 3], part: 1, shown: 0.0 }
    }
}

impl Piece for Nest {
    fn size(&self) -> (f32, f32) {
        SMALL
    }
    fn grabs(&self, at: Point) -> bool {
        on_knob(at)
    }
    fn draw(&self, to: &mut Sheet) {
        for i in 0..3 {
            to.arc(MID, RADII[i], place(0.0), place(1.0), 1.0, FAINT);
            to.arc(MID, RADII[i], place(0.0), place(self.ends[i].at.max(0.012)), self.thick[i].at, INK);
        }
        let on = self.shown > 0.0;
        let value = if on { format!("{:.0}", self.grips[self.part].value * 100.0) } else { "EQ".into() };
        to.text(&value, at(MID.x, MID.y + 6.5), crate::view::Type { size: 18.0, ..VALUE }, INK, Side::Middle);
        to.text(if on { BANDS[self.part] } else { "Three" }, at(MID.x, 134.0), NAME, INK, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let mut moving = false;
        let held = self.grips.iter().any(Grip::held);
        for i in 0..3 {
            moving |= self.ends[i].go(self.grips[i].value, 0.025, 0.0004, seconds);
            let thick = if !held { 5.0 } else if i == self.part { 9.5 } else { 2.0 };
            moving |= self.thick[i].go(thick, 0.045, 0.02, seconds);
        }
        if !held && self.shown > 0.0 {
            self.shown -= seconds;
            moving = true;
        }
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Down {
            let r = far(touch.at, MID);
            self.part = (0..3).min_by(|&a, &b| (RADII[a] - r).abs().total_cmp(&(RADII[b] - r).abs())).unwrap_or(0);
        }
        self.shown = 1.2;
        self.grips[self.part].drag(touch, TURN, LONG);
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        self.shown = 1.2;
        match key {
            Key::Enter => self.part = (self.part + 1) % 3,
            _ => return self.grips[self.part].key(key, fine),
        }
        true
    }
    fn changed(&self) -> bool {
        self.grips.iter().any(Grip::changed)
    }
    fn reset(&mut self) {
        self.grips.iter_mut().for_each(Grip::reset);
    }
    fn says(&self) -> String {
        (0..3).map(|i| format!("{} {:.0}%", BANDS[i], self.grips[i].value * 100.0)).collect::<Vec<_>>().join(", ")
    }
}

// ---- 針：先の目盛りが大きくなる

struct Hand {
    grip: Grip,
    end: Spring,
}

impl Hand {
    fn new() -> Self {
        Hand { grip: Grip::new(0.35), end: Spring::new(0.35) }
    }
}

impl Piece for Hand {
    one_grip!();
    fn draw(&self, to: &mut Sheet) {
        let v = self.end.at;
        for i in 0..=40 {
            let s = i as f32 / 40.0;
            let near = (-((s - v) * 9.0).powi(2)).exp();
            let main = i % 10 == 0;
            let long = if main { 9.0 } else { 5.0 } + 9.0 * near;
            to.line(around(MID, R - 1.0, place(s)), around(MID, R - 1.0 + long, place(s)), 1.1 + 2.2 * near, INK.times(0.4 + 0.6 * near.max(if main { 0.5 } else { 0.0 })));
        }
        let turn = place(v);
        to.taper([(around(MID, 20.0, turn), 7.0), (around(MID, R - 6.0, turn), 1.6)], INK);
        let ms = 10.0_f32.powf(self.grip.value * 3.0 - 1.0);
        to.text(&digits(ms), at(MID.x, MID.y + 7.0), crate::view::Type { size: 18.0, ..VALUE }, INK, Side::Middle);
        to.text("ms", at(MID.x, MID.y + 20.0), MARKS, SOFT, Side::Middle);
        to.text("Attack", at(MID.x, 134.0), NAME, INK, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.end.swing(self.grip.value, 3.6, 0.11, 0.0006, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.drag(touch, TURN, LONG);
    }
    fn says(&self) -> String {
        format!("Attack {} ms", digits(10.0_f32.powf(self.grip.value * 3.0 - 1.0)))
    }
}

// ---- しきい値：太さは、その大きさより上に音がいた時間の割合

const LEVELS: usize = 60;

struct Threshold {
    grip: Grip,
    end: Spring,
    seen: [f32; LEVELS], // 1 dB ごとの、音がいた時間（古いものは忘れる）
    grow: Spring,
}

impl Threshold {
    fn new() -> Self {
        Threshold { grip: Grip::new(0.7), end: Spring::new(0.7), seen: [0.0; LEVELS], grow: Spring::new(0.0) }
    }
}

impl Piece for Threshold {
    one_grip!();
    fn draw(&self, to: &mut Sheet) {
        to.arc(MID, R, place(0.0), place(1.0), THIN, FAINT);
        let total: f32 = self.seen.iter().sum::<f32>().max(1.0e-6);
        let mut above = total;
        let mut points = Vec::with_capacity(LEVELS + 1);
        for (i, &t) in self.seen.iter().enumerate() {
            points.push((around(MID, R, place(i as f32 / LEVELS as f32)), 13.0 * (above / total).sqrt()));
            above -= t;
        }
        let cut = (self.end.at * LEVELS as f32) as usize;
        let cut = cut.min(points.len() - 2);
        to.taper(points[..=cut + 1].iter().copied(), INK.times(0.28));
        to.taper(points[cut..].iter().copied().take_while(|&(_, w)| w > 0.15), INK);
        let turn = place(self.end.at);
        to.line(around(MID, R - 11.0 - 2.0 * self.grow.at, turn), around(MID, R + 11.0 + 3.0 * self.grow.at, turn), 2.2 + 1.2 * self.grow.at, INK);
        label(to, &digits(self.grip.value * 60.0 - 60.0), "dB", "Threshold");
    }
    fn step(&mut self, seconds: f32) -> bool {
        let fall = (-seconds / 0.35).exp();
        self.seen.iter_mut().for_each(|t| *t *= fall);
        self.end.go(self.grip.value, 0.025, 0.0004, seconds);
        self.grow.go(if self.grip.held() { 1.0 } else { 0.0 }, 0.04, 0.004, seconds);
        true
    }
    fn hear(&mut self, sound: &Sound) {
        let one = 1.0 / sound.rate;
        for (l, r) in sound.left.iter().zip(sound.right) {
            let db = 20.0 * l.abs().max(r.abs()).max(1.0e-6).log10();
            self.seen[(db + LEVELS as f32).clamp(0.0, LEVELS as f32 - 1.0) as usize] += one;
        }
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.drag(touch, TURN, LONG);
    }
    fn says(&self) -> String {
        format!("Threshold {} dB", digits(self.grip.value * 60.0 - 60.0))
    }
}

// ---- 拡大鏡：中心から離すほど細かい

struct Vernier {
    grip: Grip,
    end: Spring,
    zoom: Spring, // 1〜10 倍
    far: f32,
}

impl Vernier {
    fn new() -> Self {
        Vernier { grip: Grip::new(0.5), end: Spring::new(0.5), zoom: Spring::new(1.0), far: 1.0 }
    }
}

impl Piece for Vernier {
    one_grip!();
    fn draw(&self, to: &mut Sheet) {
        let (v, zoom) = (self.end.at, self.zoom.at.max(1.0));
        to.arc(MID, R - 6.0, place(0.0), place(1.0), THIN, FAINT);
        to.arc(MID, R - 6.0, place(0.0), place(v.max(0.012)), BOLD, INK);
        // 外側の目盛りは、今の値を中心に拡大される。隣の目盛りとの間が開いたら、細かい目盛りが生える
        let open = ease((zoom - 1.0) / 3.0);
        let mid = place(v);
        let (coarse, fine) = (20, 200);
        for i in 0..=fine {
            let s = i as f32 / fine as f32;
            let turn = mid + (place(s) - mid) * zoom;
            if turn.abs() > 0.375 {
                continue;
            }
            let main = i % (fine / coarse) == 0;
            let dense = if main { 1.0 } else { open };
            let long = if main { 7.0 } else { 4.0 };
            to.line(around(MID, R + 3.0, turn), around(MID, R + 3.0 + long, turn), if main { 1.6 } else { 1.0 }, FAINT.times(dense * (0.6 + 0.8 * open)));
        }
        to.line(around(MID, R - 1.0, mid), around(MID, R + 12.0, mid), 2.4, INK);
        let hz = self.grip.value * 200.0 - 100.0;
        let sign = if hz > 0.0 { "+" } else { "" };
        label(to, &format!("{sign}{hz:.*}", if zoom > 2.5 { 1 } else { 0 }), "cents", "Fine");
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.end.go(self.grip.value, 0.025, 0.0002, seconds);
        let b = self.zoom.go(if self.grip.held() { self.far } else { 1.0 }, 0.06, 0.004, seconds);
        a || b
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Move {
            self.far = 1.0 + 9.0 * ease(span(far(touch.at, MID), 60.0, 150.0));
        } else {
            self.far = 1.0;
        }
        self.grip.drag(touch, TURN, LONG * self.far);
    }
    fn says(&self) -> String {
        format!("Fine {:.1} cents", self.grip.value * 200.0 - 100.0)
    }
}
