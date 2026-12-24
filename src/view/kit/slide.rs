//! スライダー。まっすぐな線の上を、2 つの端が動く

use super::{Entry, Grip, LARGE, digits, hertz, hertz_text};
use crate::view::line::{Point, at};
use crate::view::motion::{Pose, Spring, mix, span};
use crate::view::piece::{Key, Phase, Piece, Sound, Touch};
use crate::view::sheet::{ALARM, FAINT, HINT, INK, MARKS, NAME, Sheet, Side, UNIT};
use std::f32::consts::PI;

pub const ALL: &[Entry] = &[
    Entry { name: ["Line", "線"], say: ["The end sharpens while it moves", "動いている間だけ、先が尖る"], make: || Box::new(Line::new()) },
    Entry { name: ["Fader", "フェーダー"], say: ["The cap spreads under your finger", "持つと、つまみが広がる"], make: || Box::new(Fader::new()) },
    Entry { name: ["String", "弦"], say: ["Pull it off centre and let it ring", "まんなかから引っぱると、離したあと鳴る"], make: || Box::new(Bow::new()) },
    Entry { name: ["Range", "はんい"], say: ["Both ends move, and the middle carries both", "両端と、まんなか"], make: || Box::new(Range::new()) },
    Entry { name: ["Crossfade", "まぜる"], say: ["Each side is as thick as it is loud", "太さが、そのまま大きさ"], make: || Box::new(Cross::new()) },
    Entry { name: ["Ruler", "物差し"], say: ["The scale moves, the needle stays. Flick it", "目盛りのほうが動く。はじくと流れる"], make: || Box::new(Ruler::new()) },
    Entry { name: ["Dock", "せり上がり"], say: ["Steps rise around your finger", "指のまわりの段が、せり上がる"], make: || Box::new(Dock::new()) },
    Entry { name: ["Wheel", "ホイール"], say: ["Springs home when you let go", "離すと、まんなかへ戻る"], make: || Box::new(Bend::new()) },
    Entry { name: ["Live fader", "生きたフェーダー"], say: ["The sound runs inside the fader", "線の中を、いまの音が走る"], make: || Box::new(Live::new()) },
    Entry { name: ["Wire", "針金"], say: ["Along for the place, down for the amount", "横で場所、下へ引いて深さ"], make: || Box::new(Wire::new()) },
    Entry { name: ["Curve", "反り"], say: ["Bend the line itself. That is the value", "線の反り方が、そのまま値"], make: || Box::new(Curve::new()) },
    Entry { name: ["Bank", "16 本"], say: ["Sweep across. Neighbours feel the pull", "なでて描く。となりも少し引かれる"], make: || Box::new(Bank::new()) },
];

const LEFT: f32 = 16.0;
const RIGHT: f32 = 144.0;
const LONG: f32 = RIGHT - LEFT;
const LOW: (f32, f32) = (160.0, 84.0);
const Y: f32 = 52.0;
const BOLD: f32 = 6.5;
const THIN: f32 = 1.2;
const ACROSS: Point = at(1.0, 0.0);

fn x_of(v: f32) -> f32 {
    LEFT + LONG * v
}
fn title(to: &mut Sheet, name: &str, value: &str) {
    to.text(name, at(LEFT, 28.0), NAME, INK, Side::Left);
    to.text(value, at(RIGHT, 28.0), NAME, INK, Side::Right);
}
/// 線の上で押したら、まずそこへ飛ぶ
fn jump(grip: &mut Grip, touch: &Touch) {
    if touch.phase == Phase::Down && touch.taps == 1 {
        grip.set((touch.at.x - LEFT) / LONG);
    }
}

macro_rules! one_grip {
    ($size:expr) => {
        fn size(&self) -> (f32, f32) {
            $size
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

// ---- 線

struct Line {
    grip: Grip,
    end: Spring,
    slow: Spring,
    thick: Spring,
}

impl Line {
    fn new() -> Self {
        Line { grip: Grip::new(0.45), end: Spring::new(0.45), slow: Spring::new(0.45), thick: Spring::new(BOLD) }
    }
}

impl Piece for Line {
    one_grip!(LOW);
    fn grabs(&self, at: Point) -> bool {
        (30.0..74.0).contains(&at.y)
    }
    fn draw(&self, to: &mut Sheet) {
        title(to, "Tone", &format!("{:.0}%", self.grip.value * 100.0));
        to.line(at(LEFT, Y), at(RIGHT, Y), THIN, FAINT);
        // 遅れて付いてくる点との差が、先の尖りになる
        let (end, slow) = (self.end.at, self.slow.at);
        let (a, b) = (end.min(slow), end.max(slow));
        if b - a > 0.004 {
            let t = self.thick.at;
            to.line(at(LEFT, Y), at(x_of(a), Y), t, INK);
            to.taper((0..=16).map(|i| i as f32 / 16.0).map(|s| (at(mix(x_of(a), x_of(b), s), Y), t * (1.0 - s * s) + 0.01)), INK);
        } else {
            to.line(at(LEFT, Y), at(x_of(end.max(0.012)), Y), self.thick.at, INK);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.end.go(self.grip.value, 0.016, 0.0004, seconds);
        let b = self.slow.go(self.grip.value, 0.085, 0.0004, seconds);
        let c = self.thick.go(if self.grip.held() { 9.0 } else { BOLD }, 0.04, 0.02, seconds);
        a || b || c
    }
    fn touch(&mut self, touch: &Touch) {
        jump(&mut self.grip, touch);
        self.grip.drag(touch, ACROSS, LONG);
    }
    fn says(&self) -> String {
        format!("Tone {:.0}%", self.grip.value * 100.0)
    }
}

// ---- フェーダー

struct Fader {
    grip: Grip,
    end: Spring,
    cap: Spring,
}

const TOP: f32 = 24.0;
const TALL: f32 = 124.0;

/// 上ほど細かい、フェーダーの目盛り
fn fader_db(v: f32) -> f32 {
    if v <= 0.0 { f32::NEG_INFINITY } else if v > 0.7 { (v - 0.7) / 0.3 * 12.0 } else { -60.0 * (1.0 - v / 0.7).powf(1.5) }
}
fn fader_place(db: f32) -> f32 {
    if db >= 0.0 { 0.7 + db / 12.0 * 0.3 } else { 0.7 * (1.0 - (-db / 60.0).powf(1.0 / 1.5)) }
}

impl Fader {
    fn new() -> Self {
        Fader { grip: Grip::new(0.7), end: Spring::new(0.7), cap: Spring::new(0.0) }
    }
}

impl Piece for Fader {
    one_grip!((160.0, 190.0));
    fn grabs(&self, at: Point) -> bool {
        (30.0..130.0).contains(&at.x) && at.y < 160.0
    }
    fn draw(&self, to: &mut Sheet) {
        let y = |v: f32| TOP + TALL * (1.0 - v);
        for db in [12, 6, 0, -6, -18, -30, -48] {
            let v = fader_place(db as f32);
            let near = (-((v - self.end.at) * 14.0).powi(2)).exp();
            to.line(at(88.0, y(v)), at(94.0 + 4.0 * near, y(v)), 1.2, INK.times(0.4 + 0.6 * near));
            to.text(&format!("{db}").replace('-', "−"), at(102.0 + 3.0 * near, y(v) + 4.0), MARKS, INK.times(0.6 + 0.4 * near), Side::Left);
        }
        to.line(at(66.0, y(1.0)), at(66.0, y(0.0)), THIN, FAINT);
        let v = self.end.at;
        to.line(at(66.0, y(0.0)), at(66.0, y(v)), 4.0, INK);
        let half = 13.0 + 9.0 * self.cap.at;
        to.line(at(66.0 - half, y(v)), at(66.0 + half, y(v)), 8.0 + 3.0 * self.cap.at, INK);
        let db = fader_db(self.grip.value);
        to.text(&if db.is_finite() { format!("{}{} dB", if db > 0.004 { "+" } else { "" }, digits(db)).replace('-', "−") } else { "−∞ dB".into() }, at(80.0, 176.0), NAME, INK, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.end.go(self.grip.value, 0.018, 0.0004, seconds);
        self.cap.swing(f32::from(self.grip.held()), 4.0, 0.08, 0.004, seconds) || a
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.drag(touch, at(0.0, -1.0), TALL);
    }
    fn says(&self) -> String {
        format!("Level {} dB", digits(fader_db(self.grip.value)))
    }
}

// ---- 弦

struct Bow {
    grip: Grip,
    end: Spring,
    ring: f32, // 鳴っている揺れの大きさ
    time: f32,
}

impl Bow {
    fn new() -> Self {
        Bow { grip: Grip::new(0.5), end: Spring::new(0.5), ring: 0.0, time: 0.0 }
    }
}

impl Piece for Bow {
    one_grip!(LOW);
    fn grabs(&self, at: Point) -> bool {
        (30.0..74.0).contains(&at.y)
    }
    fn draw(&self, to: &mut Sheet) {
        let v = (self.grip.value * 200.0 - 100.0).round();
        title(to, "Pan", &if v == 0.0 { "Centre".into() } else { format!("{} {:.0}", if v < 0.0 { "L" } else { "R" }, v.abs()) });
        let (a, b) = (self.end.at.min(0.5), self.end.at.max(0.5));
        let wave = |x: f32| self.ring * 7.0 * (PI * x).sin() * (self.time * 58.0).cos() + self.ring * 2.4 * (PI * 3.0 * x).sin() * (self.time * 141.0).cos();
        to.path((0..=64).map(|i| i as f32 / 64.0).map(|x| at(x_of(x), Y + wave(x))), THIN, FAINT);
        let (a, b) = (a - 0.008, b + 0.008);
        to.path((0..=32).map(|i| mix(a, b, i as f32 / 32.0)).map(|x| at(x_of(x), Y + wave(x))), BOLD, INK);
        to.line(at(80.0, Y - 12.0), at(80.0, Y - 8.0), 1.4, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time += seconds;
        self.ring *= (-seconds / 0.22).exp();
        if self.ring < 0.01 {
            (self.ring, self.time) = (0.0, 0.0);
        }
        self.end.go(self.grip.value, 0.02, 0.0004, seconds) || self.ring > 0.0
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up && self.grip.held() {
            (self.ring, self.time) = ((self.grip.value - 0.5).abs() * 2.0, 0.0);
        }
        self.grip.drag(touch, ACROSS, LONG);
        if touch.phase == Phase::Move && (self.grip.value - 0.5).abs() < 0.012 {
            self.grip.value = 0.5;
        }
    }
    fn says(&self) -> String {
        format!("Pan {:.0}", self.grip.value * 200.0 - 100.0)
    }
}

// ---- はんい

struct Range {
    ends: [Grip; 2],
    line: Pose,
    part: usize,
    grow: [Spring; 2],
}

impl Range {
    fn new() -> Self {
        Range { ends: [Grip::new(0.25), Grip::new(0.75)], line: Pose::at((0.25, 0.75)), part: 2, grow: [Spring::new(0.0); 2] }
    }
    fn tidy(&mut self) {
        let [a, b] = &mut self.ends;
        if self.part == 0 {
            a.value = a.value.min(b.value - 0.04).max(0.0);
        } else {
            b.value = b.value.max(a.value + 0.04).min(1.0);
            a.value = a.value.min(b.value - 0.04);
        }
    }
}

impl Piece for Range {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn grabs(&self, at: Point) -> bool {
        (30.0..74.0).contains(&at.y)
    }
    fn draw(&self, to: &mut Sheet) {
        let text = |v: f32| {
            let (n, unit) = hertz_text(hertz(v));
            format!("{n} {unit}")
        };
        to.text(&text(self.ends[0].value), at(LEFT, 28.0), UNIT, INK, Side::Left);
        to.text(&text(self.ends[1].value), at(RIGHT, 28.0), UNIT, INK, Side::Right);
        to.line(at(LEFT, Y), at(RIGHT, Y), THIN, FAINT);
        let (a, b) = self.line.ends();
        to.line(at(x_of(a), Y), at(x_of(b), Y), BOLD, INK);
        for (e, g) in [a, b].into_iter().zip(self.grow) {
            let half = 7.0 + 4.0 * g.at;
            to.line(at(x_of(e), Y - half), at(x_of(e), Y + half), 2.6 + 2.0 * g.at, INK);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let held = self.ends.iter().any(Grip::held);
        let mut moving = self.line.step_at((self.ends[0].value, self.ends[1].value), (0.02, 0.03), 0.0004, seconds);
        for i in 0..2 {
            moving |= self.grow[i].swing(f32::from(held && (self.part == i || self.part == 2)), 4.0, 0.07, 0.004, seconds);
        }
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Down {
            let v = (touch.at.x - LEFT) / LONG;
            let (a, b) = (self.ends[0].value, self.ends[1].value);
            let edge = 0.14_f32.min((b - a) * 0.34 + 0.02);
            self.part = if v < a + edge { 0 } else if v > b - edge { 1 } else { 2 };
        }
        let before = [self.ends[0].value, self.ends[1].value];
        for i in 0..2 {
            if self.part == i || self.part == 2 || touch.taps == 2 {
                self.ends[i].drag(touch, ACROSS, LONG);
            }
        }
        if self.part == 2 && touch.phase == Phase::Move {
            let by = (0..2).map(|i| self.ends[i].value - before[i]).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0);
            (0..2).for_each(|i| self.ends[i].value = before[i] + by);
        }
        self.tidy();
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        self.part = 2;
        let used = self.ends[0].key(key, fine) | self.ends[1].key(key, fine);
        self.tidy();
        used
    }
    fn changed(&self) -> bool {
        self.ends.iter().any(Grip::changed)
    }
    fn reset(&mut self) {
        self.ends.iter_mut().for_each(Grip::reset);
    }
    fn says(&self) -> String {
        format!("{:.0} to {:.0} Hz", hertz(self.ends[0].value), hertz(self.ends[1].value))
    }
}

// ---- まぜる

struct Cross {
    grip: Grip,
    end: Spring,
}

impl Cross {
    fn new() -> Self {
        Cross { grip: Grip::new(0.5), end: Spring::new(0.5) }
    }
}

impl Piece for Cross {
    one_grip!(LOW);
    fn grabs(&self, at: Point) -> bool {
        (30.0..76.0).contains(&at.y)
    }
    fn draw(&self, to: &mut Sheet) {
        let v = self.end.at.clamp(0.0, 1.0);
        let (sin, cos) = (v * PI * 0.5).sin_cos();
        to.text("Dry", at(LEFT, 28.0), NAME, INK.times(0.45 + 0.55 * cos), Side::Left);
        to.text("Wet", at(RIGHT, 28.0), NAME, INK.times(0.45 + 0.55 * sin), Side::Right);
        // 2 つの音の大きさを、線の両端の太さで見せる。足した力はいつも同じ
        to.taper((0..=48).map(|i| i as f32 / 48.0).map(|x| (at(x_of(x), Y), 1.2 + 15.0 * (cos * cos * (1.0 - x).powi(2) + sin * sin * x * x))), INK);
        let x = x_of(v);
        to.line(at(x, Y - 13.0), at(x, Y + 13.0), 2.4, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.end.go(self.grip.value, 0.022, 0.0004, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.drag(touch, ACROSS, LONG);
    }
    fn says(&self) -> String {
        format!("Wet {:.0}%", self.grip.value * 100.0)
    }
}

// ---- 物差し

struct Ruler {
    at: Spring, // ms
    usual: f32,
    last: Option<Point>,
    calm: Option<f32>,
}

impl Ruler {
    fn new() -> Self {
        Ruler { at: Spring::new(120.0), usual: 120.0, last: None, calm: None }
    }
}

const PER: f32 = 2.8; // 1 ms の幅

impl Piece for Ruler {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        let now = self.at.at;
        to.text(&format!("{now:.1} ms"), at(80.0, 24.0), NAME, INK, Side::Middle);
        let first = (now - 72.0 / PER).ceil().max(0.0) as i32;
        let last = (now + 72.0 / PER).floor().min(999.0) as i32;
        for i in first..=last {
            let x = 80.0 + (i as f32 - now) * PER;
            let fade = 1.0 - ((x - 80.0) / 74.0).powi(2);
            if i % 10 == 0 {
                to.line(at(x, 36.0), at(x, 50.0), 1.6, INK.times(fade));
                to.text(&format!("{i}"), at(x, 66.0), MARKS, INK.times(0.6 * fade), Side::Middle);
            } else if i % 2 == 0 {
                to.line(at(x, 36.0), at(x, 42.0), 1.0, INK.times(0.4 * fade));
            }
        }
        to.line(at(80.0, 32.0), at(80.0, 54.0), 4.0, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        if let Some(goal) = self.calm {
            let moving = self.at.go(goal, 0.08, 0.02, seconds);
            if !moving {
                self.calm = None;
            }
            return moving;
        }
        if self.last.is_some() {
            self.at.speed *= (-seconds / 0.06).exp();
            return true;
        }
        if self.at.speed.abs() < 3.0 {
            // 止まるときは、いちばん近い目盛りに落ち着く
            let goal = self.at.at.round();
            return self.at.go(goal, 0.06, 0.005, seconds);
        }
        self.at.at = (self.at.at + self.at.speed * seconds).clamp(0.0, 999.0);
        self.at.speed *= (-seconds / 0.45).exp();
        if self.at.at <= 0.0 || self.at.at >= 999.0 {
            self.at.speed = 0.0;
        }
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => (self.last, self.at.speed, self.calm) = (Some(touch.at), 0.0, None),
            Phase::Move => {
                if let Some(last) = self.last.replace(touch.at) {
                    let by = (last.x - touch.at.x) / PER * if touch.fine { 0.125 } else { 1.0 };
                    self.at.at = (self.at.at + by).clamp(0.0, 999.0);
                    self.at.speed = mix(self.at.speed, by * 60.0, 0.4).clamp(-3000.0, 3000.0);
                }
            }
            Phase::Up | Phase::Leave => self.last = None,
            Phase::Wheel => self.calm = Some((self.calm.unwrap_or(self.at.at.round()) + (touch.turn.x - touch.turn.y).round()).clamp(0.0, 999.0)),
            Phase::Over => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let now = self.calm.unwrap_or(self.at.at);
        let by = if fine { 0.1 } else { 1.0 };
        self.calm = Some(match key {
            Key::Left | Key::Down => (now - by).max(0.0),
            Key::Right | Key::Up => (now + by).min(999.0),
            Key::Home => 0.0,
            Key::End => 999.0,
            Key::Delete => self.usual,
            _ => return false,
        });
        true
    }
    fn changed(&self) -> bool {
        (self.calm.unwrap_or(self.at.at) - self.usual).abs() > 0.01
    }
    fn reset(&mut self) {
        (self.calm, self.last) = (Some(self.usual), None);
    }
    fn says(&self) -> String {
        format!("Delay {:.1} ms", self.calm.unwrap_or(self.at.at))
    }
}

// ---- せり上がり

struct Dock {
    index: usize,
    spot: Spring,
    over: Option<f32>,
    rise: Spring,
}

const NOTES: [&str; 9] = ["1/64", "1/32", "1/16", "1/8", "1/4", "1/2", "1", "2", "4"];

impl Dock {
    fn new() -> Self {
        Dock { index: 4, spot: Spring::new(4.0), over: None, rise: Spring::new(0.0) }
    }
}

impl Piece for Dock {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn grabs(&self, at: Point) -> bool {
        at.y > 26.0
    }
    fn draw(&self, to: &mut Sheet) {
        title(to, "Rate", NOTES[self.index]);
        let place = |i: f32| x_of((i + 0.5) / 9.0);
        for i in 0..9 {
            let near = (-(i as f32 - self.spot.at).powi(2) / 1.4).exp();
            let on = (1.0 - (i as f32 - self.spot.at).abs()).clamp(0.0, 1.0);
            let high = 7.0 + 22.0 * near * self.rise.at + 6.0 * on;
            to.line(at(place(i as f32), 68.0), at(place(i as f32), 68.0 - high), mix(1.6, 9.0, on), INK.times(0.5 + 0.5 * on));
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let goal = self.over.unwrap_or(self.index as f32);
        let a = self.spot.go(goal, 0.03, 0.003, seconds);
        self.rise.swing(f32::from(self.over.is_some()), 3.4, 0.09, 0.004, seconds) || a
    }
    fn touch(&mut self, touch: &Touch) {
        let i = ((touch.at.x - LEFT) / LONG * 9.0 - 0.5).clamp(0.0, 8.0);
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down | Phase::Move => (self.over, self.index) = (Some(i), i.round() as usize),
            Phase::Up | Phase::Leave => self.over = None,
            Phase::Wheel => self.index = (self.index as f32 + (touch.turn.x - touch.turn.y).signum()).clamp(0.0, 8.0) as usize,
            Phase::Over => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.index = match key {
            Key::Left | Key::Down => self.index.saturating_sub(1),
            Key::Right | Key::Up => (self.index + 1).min(8),
            Key::Home => 0,
            Key::End => 8,
            Key::Delete => 4,
            _ => return false,
        };
        true
    }
    fn changed(&self) -> bool {
        self.index != 4
    }
    fn reset(&mut self) {
        (self.index, self.over) = (4, None);
    }
    fn says(&self) -> String {
        format!("Rate {}", NOTES[self.index])
    }
}

// ---- ホイール

struct Bend {
    grip: Grip,
    end: Spring,
}

impl Bend {
    fn new() -> Self {
        Bend { grip: Grip::new(0.5), end: Spring::new(0.5) }
    }
}

impl Piece for Bend {
    fn size(&self) -> (f32, f32) {
        (160.0, 190.0)
    }
    fn grabs(&self, at: Point) -> bool {
        (44.0..116.0).contains(&at.x) && at.y < 160.0
    }
    fn draw(&self, to: &mut Sheet) {
        let turn = (self.end.at - 0.5) * 1.9;
        let mid = TOP + TALL * 0.5;
        // 円筒の横の筋。端ほど詰まって薄い
        for i in -14..=14 {
            let a = i as f32 * 0.17 + turn;
            if a.abs() < 1.45 {
                let near = a.cos();
                let main = i == 0;
                let half = if main { 24.0 } else { 18.0 };
                to.line(at(80.0 - half, mid - a.sin() * TALL * 0.5), at(80.0 + half, mid - a.sin() * TALL * 0.5), (if main { 7.0 } else { 1.8 } * near).max(1.0), INK.times(if main { 1.0 } else { 0.15 + 0.5 * near * near }));
            }
        }
        to.line(at(48.0, mid), at(53.0, mid), 1.4, INK);
        to.line(at(107.0, mid), at(112.0, mid), 1.4, INK);
        let v = (self.end.at - 0.5) * 4.0;
        to.text(&format!("{}{:.2} st", if v >= 0.005 { "+" } else { "" }, if v.abs() < 0.005 { 0.0 } else { v }).replace('-', "−"), at(80.0, 176.0), NAME, INK, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        if self.grip.held() {
            self.end.go(self.grip.value, 0.012, 0.0004, seconds)
        } else {
            self.end.swing(self.grip.value, 4.2, 0.1, 0.0006, seconds)
        }
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.drag(touch, at(0.0, -1.0), TALL * 1.05);
        if matches!(touch.phase, Phase::Up | Phase::Leave | Phase::Wheel) {
            if touch.phase == Phase::Wheel {
                self.end = Spring::new((self.end.at - touch.turn.y * 0.1).clamp(0.0, 1.0));
            }
            self.grip.reset();
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        let push = match key {
            Key::Up | Key::Right => 6.0,
            Key::Down | Key::Left => -6.0,
            _ => return false,
        };
        self.end.speed += push;
        if self.end.at == self.grip.value {
            self.end.at += push * 0.001;
        }
        true
    }
    fn says(&self) -> String {
        format!("Bend {:.2} semitones", (self.end.at - 0.5) * 4.0)
    }
}

// ---- 生きたフェーダー

struct Live {
    grip: Grip,
    end: Spring,
    level: [f32; 2],
    peak: [f32; 2],
}

impl Live {
    fn new() -> Self {
        Live { grip: Grip::new(0.72), end: Spring::new(0.72), level: [0.0; 2], peak: [0.0; 2] }
    }
    fn gain(&self) -> f32 {
        10.0_f32.powf((self.grip.value * 60.0 - 48.0) / 20.0)
    }
}

impl Piece for Live {
    one_grip!(LOW);
    fn grabs(&self, at: Point) -> bool {
        (30.0..76.0).contains(&at.y)
    }
    fn draw(&self, to: &mut Sheet) {
        title(to, "Input", &format!("{} dB", digits(self.grip.value * 60.0 - 48.0)).replace('-', "−"));
        let end = x_of(self.end.at);
        to.line(at(LEFT, Y), at(RIGHT, Y), THIN, FAINT);
        // 線は 2 本の音の通り道。届いた所までが濃い
        for (i, level) in self.level.into_iter().enumerate() {
            let y = Y - 4.5 + 9.0 * i as f32;
            to.line(at(LEFT, y), at(end, y), 6.0, INK.times(0.18));
            // 入ってきた音の 0 dB が、ちょうど線の先になる
            let place = |v: f32| mix(LEFT, end, ((20.0 * v.max(1.0e-5).log10() + 54.0) / 54.0).clamp(0.0, 1.0));
            let hot = level * self.gain() > 1.0;
            to.line(at(LEFT, y), at(place(level), y), 6.0, if hot { ALARM } else { INK });
            let p = place(self.peak[i]);
            if p > LEFT + 3.0 {
                to.line(at(p - 1.2, y), at(p + 1.2, y), 6.0, INK);
            }
        }
        to.line(at(end, Y - 14.0), at(end, Y + 14.0), if self.grip.held() { 5.0 } else { 3.0 }, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        for i in 0..2 {
            self.level[i] *= (-seconds / 0.12).exp();
            self.peak[i] *= (-seconds / 1.2).exp();
        }
        self.end.go(self.grip.value, 0.02, 0.0004, seconds);
        true
    }
    fn hear(&mut self, sound: &Sound) {
        for (i, side) in [sound.left, sound.right].into_iter().enumerate() {
            let peak = side.iter().fold(0.0_f32, |p, x| p.max(x.abs()));
            self.level[i] = self.level[i].max(peak);
            self.peak[i] = self.peak[i].max(peak);
        }
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.drag(touch, ACROSS, LONG);
    }
    fn says(&self) -> String {
        format!("Input {} dB", digits(self.grip.value * 60.0 - 48.0))
    }
}

// ---- 針金

struct Wire {
    x: Grip,
    depth: Grip,
    spot: Spring,
    sag: Spring,
}

impl Wire {
    fn new() -> Self {
        Wire { x: Grip::new(0.6), depth: Grip::new(0.4), spot: Spring::new(0.6), sag: Spring::new(0.4) }
    }
}

impl Piece for Wire {
    fn size(&self) -> (f32, f32) {
        (160.0, 128.0)
    }
    fn grabs(&self, at: Point) -> bool {
        at.y > 30.0
    }
    fn draw(&self, to: &mut Sheet) {
        let (n, unit) = hertz_text(hertz(self.x.value));
        title(to, &format!("{n} {unit}"), &format!("−{:.1} dB", self.depth.value * 18.0));
        let (v, d) = (self.spot.at, self.sag.at);
        let sag = |x: f32| 52.0 + 60.0 * d * (-((x - v) / 0.13).powi(2)).exp();
        to.line(at(LEFT, 52.0), at(RIGHT, 52.0), THIN, FAINT);
        to.taper((0..=72).map(|i| i as f32 / 72.0).map(|x| (at(x_of(x), sag(x)), 2.2 + 4.6 * (-((x - v) / 0.1).powi(2)).exp())), INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.spot.go(self.x.value, 0.022, 0.0004, seconds);
        self.sag.swing(self.depth.value, 4.0, 0.1, 0.001, seconds) || a
    }
    fn touch(&mut self, touch: &Touch) {
        self.x.drag(touch, ACROSS, LONG);
        if touch.phase != Phase::Wheel {
            self.depth.drag(touch, at(0.0, 1.0), 62.0);
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        match key {
            Key::Up => self.depth.key(Key::Left, fine),
            Key::Down => self.depth.key(Key::Right, fine),
            Key::Delete => self.depth.key(key, fine) | self.x.key(key, fine),
            _ => self.x.key(key, fine),
        }
    }
    fn changed(&self) -> bool {
        self.x.changed() || self.depth.changed()
    }
    fn reset(&mut self) {
        self.x.reset();
        self.depth.reset();
    }
    fn says(&self) -> String {
        format!("{:.0} Hz, minus {:.1} dB", hertz(self.x.value), self.depth.value * 18.0)
    }
}

// ---- 反り

struct Curve {
    grip: Grip,
    bend: Spring,
}

impl Curve {
    fn new() -> Self {
        Curve { grip: Grip::new(0.5), bend: Spring::new(0.5) }
    }
}

impl Piece for Curve {
    one_grip!((160.0, 128.0));
    fn grabs(&self, at: Point) -> bool {
        at.y > 30.0
    }
    fn draw(&self, to: &mut Sheet) {
        title(to, "Shape", &format!("{:+.0}", self.grip.value * 200.0 - 100.0).replace("+0", "0").replace("-0", "0").replace('-', "−"));
        let k = (self.bend.at - 0.5) * 11.0;
        let y = |x: f32| if k.abs() < 0.02 { x } else { ((k * x).exp() - 1.0) / (k.exp() - 1.0) };
        to.line(at(LEFT, 114.0), at(RIGHT, 42.0), THIN, HINT.times(2.0));
        to.path((0..=48).map(|i| i as f32 / 48.0).map(|x| at(x_of(x), 114.0 - 72.0 * y(x))), 4.5, INK);
        let p = at(x_of(0.5), 114.0 - 72.0 * y(0.5));
        to.dot(p, if self.grip.held() { 9.0 } else { 7.0 }, INK);
        to.dot(p, 3.0, crate::view::sheet::GROUND);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.bend.swing(self.grip.value, 4.4, 0.09, 0.0008, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        self.grip.drag(touch, at(0.0, 1.0), 110.0);
    }
    fn says(&self) -> String {
        format!("Shape {:.0}", self.grip.value * 200.0 - 100.0)
    }
}

// ---- 16 本

struct Bank {
    bars: [f32; 16],
    shown: [Spring; 16],
    pull: [f32; 16], // となりに引かれる分
    last: Option<Point>,
    here: usize,
}

fn usual(i: usize) -> f32 {
    0.5 + 0.34 * (i as f32 * 0.72).sin()
}

impl Bank {
    fn new() -> Self {
        let bars = std::array::from_fn(usual);
        Bank { bars, shown: bars.map(Spring::new), pull: [0.0; 16], last: None, here: 0 }
    }
    fn place(p: Point) -> (f32, f32) {
        ((p.x - LEFT) / (LARGE - 32.0) * 16.0, ((124.0 - p.y) / 104.0).clamp(0.0, 1.0))
    }
}

impl Piece for Bank {
    fn size(&self) -> (f32, f32) {
        (LARGE, 140.0)
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        let wide = (LARGE - 32.0) / 16.0;
        for (i, bar) in self.shown.iter().enumerate() {
            let x = LEFT + wide * (i as f32 + 0.5);
            let speed = (bar.speed.abs() * 0.5).min(1.0);
            to.line(at(x, 124.0), at(x, 20.0), 1.0, HINT);
            to.line(at(x, 124.0), at(x, 124.0 - 104.0 * bar.at.clamp(0.012, 1.02)), mix(8.0, 13.0, speed), INK);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        (0..16).fold(false, |moving, i| {
            self.pull[i] *= (-seconds / 0.08).exp();
            if self.pull[i].abs() < 0.002 {
                self.pull[i] = 0.0;
            }
            self.shown[i].swing(self.bars[i] + self.pull[i], 4.2, 0.1, 0.002, seconds) | moving
        })
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down | Phase::Move => {
                if touch.phase == Phase::Move && self.last.is_none() {
                    return;
                }
                let (a, b) = (Self::place(self.last.unwrap_or(touch.at)), Self::place(touch.at));
                self.last = Some(touch.at);
                // 速くなでても、間の棒を飛ばさない
                let (i0, i1) = (a.0.min(b.0).max(0.0) as usize, (a.0.max(b.0).max(0.0) as usize).min(15));
                for i in i0..=i1 {
                    let t = span(i as f32 + 0.5, a.0.min(b.0), a.0.max(b.0));
                    let v = if i1 == i0 { b.1 } else if a.0 <= b.0 { mix(a.1, b.1, t) } else { mix(b.1, a.1, t) };
                    for (side, by) in [(i.wrapping_sub(1), 0.34), (i + 1, 0.34), (i.wrapping_sub(2), 0.12), (i + 2, 0.12)] {
                        if side < 16 {
                            self.pull[side] = (v - self.bars[side]) * by;
                        }
                    }
                    (self.bars[i], self.pull[i], self.here) = (v, 0.0, i);
                }
            }
            Phase::Up | Phase::Leave => self.last = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.002 } else { 0.02 };
        match key {
            Key::Left => self.here = self.here.saturating_sub(1),
            Key::Right => self.here = (self.here + 1).min(15),
            Key::Up => self.bars[self.here] = (self.bars[self.here] + by).min(1.0),
            Key::Down => self.bars[self.here] = (self.bars[self.here] - by).max(0.0),
            Key::Delete => self.reset(),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.bars.iter().enumerate().any(|(i, v)| (v - usual(i)).abs() > 1.0e-4)
    }
    fn reset(&mut self) {
        (self.bars, self.here) = (std::array::from_fn(usual), 0);
        self.last = None;
    }
    fn says(&self) -> String {
        format!("Bar {}, {:.0}%", self.here + 1, self.bars[self.here] * 100.0)
    }
}

