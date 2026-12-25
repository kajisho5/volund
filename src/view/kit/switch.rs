//! 切り替え。2 つか 3 つの、決まった状態の間を動く

use super::{Entry, Push, enters};
use crate::view::line::{Point, at};
use crate::view::motion::{Pose, Spring, mix, span};
use crate::view::piece::{Key, Phase, Piece, Touch, around};
use crate::view::sheet::{FAINT, INK, NAME, Sheet, Side};
use std::f32::consts::TAU;

pub const ALL: &[Entry] = &[
    Entry { name: ["Switch", "スイッチ"], say: ["The weight slides across the line", "太い所が、線の上を滑る"], make: || Box::new(Switch::new()) },
    Entry { name: ["Check", "チェック"], say: ["Drawn in one stroke, wiped in one", "ひと筆で書いて、ひと筆で消える"], make: || Box::new(Check::new()) },
    Entry { name: ["Radio", "1 つだけ"], say: ["The dot travels, the rings make room", "点が移動し、輪が場所を空ける"], make: || Box::new(Radio::new()) },
    Entry { name: ["Power", "電源"], say: ["The ring closes when the current flows", "電気が通ると、輪が閉じる"], make: || Box::new(Power::new()) },
    Entry { name: ["Three way", "3 段"], say: ["Low, off, high", "低い・切・高い"], make: || Box::new(Three::new()) },
    Entry { name: ["Lever", "レバー"], say: ["It tips over the top with a snap", "山を越えて、ぱたんと倒れる"], make: || Box::new(Lever::new()) },
    Entry { name: ["Polarity", "極性"], say: ["The wave turns itself over", "波が、自分でひっくり返る"], make: || Box::new(Polarity::new()) },
    Entry { name: ["Link", "つなぐ"], say: ["Two rings lock, two values move as one", "2 つの輪がつながり、値もそろう"], make: || Box::new(Link::new()) },
];

const LOW: (f32, f32) = (160.0, 72.0);
const Y: f32 = 38.0;

/// 入り切り 1 つの受け答え
macro_rules! latch {
    ($name:literal, $size:expr) => {
        fn size(&self) -> (f32, f32) {
            $size
        }
        fn touch(&mut self, touch: &Touch) {
            self.on ^= self.push.touch(touch);
        }
        fn key(&mut self, key: Key, _: bool) -> bool {
            self.on ^= enters(key);
            enters(key)
        }
        fn changed(&self) -> bool {
            self.on
        }
        fn reset(&mut self) {
            self.on = false;
        }
        fn says(&self) -> String {
            format!(concat!($name, " {}"), if self.on { "on" } else { "off" })
        }
    };
}

// ---- スイッチ

struct Switch {
    push: Push,
    on: bool,
    line: Pose,
}

impl Switch {
    fn new() -> Self {
        Switch { push: Push::new(10.0, 12.0, 150.0, 62.0), on: false, line: Pose::at((24.0, 38.0)) }
    }
}

impl Piece for Switch {
    latch!("Limiter", LOW);
    fn draw(&self, to: &mut Sheet) {
        to.line(at(24.0, Y), at(60.0, Y), 1.2, FAINT);
        let (a, b) = self.line.ends();
        to.line(at(a, Y), at(b, Y), if self.push.down { 13.0 } else { 9.0 }, INK);
        to.text("Limiter", at(72.0, Y + 5.0), NAME, INK, Side::Left);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.line.step(if self.on { (24.0, 60.0) } else { (24.0, 32.0) }, seconds)
    }
}

// ---- チェック

struct Check {
    push: Push,
    on: bool,
    line: Pose, // 書いた所の、始まりと終わり
    thick: Spring,
}

impl Check {
    fn new() -> Self {
        Check { push: Push::new(10.0, 12.0, 150.0, 62.0), on: false, line: Pose::at((0.0, 0.0)), thick: Spring::new(1.2) }
    }
}

impl Piece for Check {
    latch!("Snap to beat", LOW);
    fn draw(&self, to: &mut Sheet) {
        let area = crate::view::Area { x0: 22.0, y0: Y - 11.0, x1: 44.0, y1: Y + 11.0 };
        to.frame(area, self.thick.at.max(1.0), INK);
        let points = [at(26.5, Y - 0.5), at(31.5, Y + 5.0), at(47.0, Y - 13.0)];
        let on = |s: f32| if s < 0.28 { mix_point(points[0], points[1], s / 0.28) } else { mix_point(points[1], points[2], (s - 0.28) / 0.72) };
        let (a, b) = self.line.ends();
        if b - a > 0.01 {
            let mut path = vec![on(a)];
            if a < 0.28 && b > 0.28 {
                path.push(points[1]);
            }
            path.push(on(b));
            to.path(path, 4.4, INK);
        }
        to.text("Snap to beat", at(56.0, Y + 5.0), NAME, INK, Side::Left);
    }
    fn step(&mut self, seconds: f32) -> bool {
        // 消えるときは、書き始めの側から消える
        let (a, b) = self.line.ends();
        if !self.on && a > 0.985 {
            self.line = Pose::at((0.0, 0.0));
        }
        let goal = if self.on { (0.0, 1.0) } else if b > 0.01 { (1.0, 1.0) } else { (0.0, 0.0) };
        if self.on && a > 0.01 {
            self.line = Pose::at((0.0, 0.0));
        }
        let x = self.line.step_at(goal, (0.045, 0.045), 0.002, seconds);
        self.thick.go(if self.push.down { 4.0 } else { 1.2 }, 0.03, 0.02, seconds) || x
    }
}

fn mix_point(a: Point, b: Point, t: f32) -> Point {
    at(mix(a.x, b.x, t), mix(a.y, b.y, t))
}

// ---- 1 つだけ

struct Radio {
    index: usize,
    spot: Pose,
    rings: [Spring; 3],
}

const MODES: [&str; 3] = ["Stereo", "Mid", "Side"];

impl Radio {
    fn new() -> Self {
        Radio { index: 0, spot: Pose::at((21.0, 33.0)), rings: [Spring::new(1.0), Spring::new(0.0), Spring::new(0.0)] }
    }
}

impl Piece for Radio {
    fn size(&self) -> (f32, f32) {
        (160.0, 112.0)
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, mode) in MODES.into_iter().enumerate() {
            let (y, on) = (27.0 + 30.0 * i as f32, self.rings[i].at);
            to.arc(at(34.0, y), 7.0 + 3.5 * on, 0.0, 1.0, 1.2 + 0.5 * on, INK.times(0.6 + 0.4 * on));
            to.text(mode, at(56.0, y + 5.0), NAME, INK.times(0.6 + 0.4 * on), Side::Left);
        }
        // 点は、動いている間だけ縦に伸びる
        let (a, b) = self.spot.ends();
        let thick = 12.0 * (12.0 / (b - a).max(12.0)).sqrt();
        to.line(at(34.0, a + thick * 0.5), at(34.0, b - thick * 0.5), thick, INK);
        to.dot(at(34.0, a + thick * 0.5), thick * 0.5, INK);
        to.dot(at(34.0, b - thick * 0.5), thick * 0.5, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let y = 27.0 + 30.0 * self.index as f32;
        let mut moving = self.spot.step((y - 6.0, y + 6.0), seconds);
        for (i, ring) in self.rings.iter_mut().enumerate() {
            moving |= ring.swing(f32::from(i == self.index), 3.6, 0.09, 0.004, seconds);
        }
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up {
            self.index = ((touch.at.y - 12.0) / 30.0).clamp(0.0, 2.0) as usize;
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.index = match key {
            Key::Up | Key::Left => self.index.saturating_sub(1),
            Key::Down | Key::Right => (self.index + 1).min(2),
            _ if enters(key) => (self.index + 1) % 3,
            _ => return false,
        };
        true
    }
    fn changed(&self) -> bool {
        self.index != 0
    }
    fn reset(&mut self) {
        self.index = 0;
    }
    fn says(&self) -> String {
        MODES[self.index].into()
    }
}

// ---- 電源

struct Power {
    push: Push,
    on: bool,
    ring: Pose,
    time: f32,
}

impl Power {
    fn new() -> Self {
        Power { push: Push::new(40.0, 10.0, 120.0, 102.0), on: false, ring: Pose::at((0.12, 0.88)), time: 9.0 }
    }
}

impl Piece for Power {
    latch!("Power", (160.0, 112.0));
    fn draw(&self, to: &mut Sheet) {
        let mid = at(80.0, 58.0);
        let (a, b) = self.ring.ends();
        let lit = ((0.38 - (b - a - 0.76).abs()) / 0.38).clamp(0.0, 1.0);
        let on = 1.0 - lit;
        to.arc(mid, 26.0, a, b, mix(3.4, 7.5, on), INK);
        let top = mix(30.0, 48.0, on);
        to.line(at(80.0, 28.0 + (top - 30.0) * 0.4), at(80.0, top + mix(26.0, 12.0, on)), mix(3.4, 6.0, on), INK);
        // 入った瞬間だけ、外へ輪が 1 つ広がる
        if self.time < 0.5 {
            let t = self.time / 0.5;
            to.arc(mid, 26.0 + 20.0 * (1.0 - (1.0 - t) * (1.0 - t)), 0.0, 1.0, 3.0 * (1.0 - t), INK.times(1.0 - t));
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let before = self.ring.ends().0;
        let moving = self.ring.step_at(if self.on { (0.0, 1.0) } else { (0.12, 0.88) }, (0.05, 0.05), 0.0008, seconds);
        if self.on && before > 0.02 && self.ring.ends().0 <= 0.02 {
            self.time = 0.0;
        }
        self.time += seconds;
        moving || self.time < 0.5 + seconds
    }
}

// ---- 3 段

struct Three {
    index: usize,
    knob: Spring,
    held: bool,
    drag: f32,
}

impl Three {
    fn new() -> Self {
        Three { index: 1, knob: Spring::new(1.0), held: false, drag: 1.0 }
    }
}

impl Piece for Three {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, name) in ["Low", "Off", "High"].into_iter().enumerate() {
            let near = (1.0 - (self.knob.at - i as f32).abs()).clamp(0.0, 1.0);
            to.text(name, at(28.0 + 52.0 * i as f32, 28.0), NAME, INK.times(0.6 + 0.4 * near), Side::Middle);
        }
        let x = 28.0 + 52.0 * self.knob.at;
        to.line(at(16.0, 48.0), at(144.0, 48.0), 1.2, FAINT);
        for i in 0..3 {
            to.line(at(28.0 + 52.0 * i as f32, 44.0), at(28.0 + 52.0 * i as f32, 52.0), 1.2, FAINT);
        }
        // まんなかから、どちらへどれだけか
        to.line(at(x.min(80.0), 48.0), at(x.max(80.0), 48.0), 4.0, INK);
        let speed = (self.knob.speed.abs() * 0.9).min(9.0);
        to.line(at(x - 9.0 - speed, 48.0), at(x + 9.0 + speed, 48.0), if self.held { 15.0 } else { 12.0 }, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let goal = if self.held { self.drag } else { self.index as f32 };
        self.knob.go(goal, 0.03, 0.003, seconds) || self.held
    }
    fn touch(&mut self, touch: &Touch) {
        let v = ((touch.at.x - 28.0) / 52.0).clamp(0.0, 2.0);
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down | Phase::Move => {
                (self.held, self.index) = (true, v.round() as usize);
                // 段の近くでは、段に引き寄せる
                let off = v - v.round();
                self.drag = v.round() + off * (off.abs() * 2.0).powf(1.4);
            }
            Phase::Up | Phase::Leave => self.held = false,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.index = match key {
            Key::Left | Key::Down => self.index.saturating_sub(1),
            Key::Right | Key::Up => (self.index + 1).min(2),
            _ if enters(key) => (self.index + 1) % 3,
            _ => return false,
        };
        true
    }
    fn changed(&self) -> bool {
        self.index != 1
    }
    fn reset(&mut self) {
        (self.index, self.held) = (1, false);
    }
    fn says(&self) -> String {
        ["Low", "Off", "High"][self.index].into()
    }
}

// ---- レバー

struct Lever {
    push: Push,
    on: bool,
    turn: Spring,
}

impl Lever {
    fn new() -> Self {
        Lever { push: Push::new(30.0, 8.0, 130.0, 104.0), on: false, turn: Spring::new(-1.0) }
    }
}

impl Piece for Lever {
    latch!("Boost", (160.0, 112.0));
    fn draw(&self, to: &mut Sheet) {
        let turn = self.turn.at * 0.125;
        let foot = at(80.0, 74.0);
        to.arc(foot, 11.0, -0.25, 0.25, 1.2, FAINT);
        let tip = around(foot, 46.0, turn);
        to.taper([(foot, 6.0), (tip, 11.0)], INK);
        to.dot(foot, 5.0, INK);
        to.line(at(48.0, 80.0), at(112.0, 80.0), 1.6, INK);
        let on = (self.turn.at * 0.5 + 0.5).clamp(0.0, 1.0);
        to.text("Off", at(40.0, 98.0), NAME, INK.times(1.0 - 0.4 * on), Side::Middle);
        to.text("On", at(120.0, 98.0), NAME, INK.times(0.6 + 0.4 * on), Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let goal = if self.on { 1.0 } else { -1.0 } * if self.push.down { 0.82 } else { 1.0 };
        // 山を越えるまでは重く、越えたら軽い
        let before = self.turn.at;
        let moving = self.turn.swing(goal, 2.8, 0.13, 0.004, seconds * mix(0.55, 1.5, span(before * goal.signum(), -1.0, 0.4)));
        if self.turn.at.abs() > 1.0 && self.turn.at.signum() == goal.signum() {
            // 台にぶつかって、はね返る
            (self.turn.at, self.turn.speed) = (self.turn.at.signum(), -self.turn.speed * 0.42);
        }
        moving
    }
}

// ---- 極性

struct Polarity {
    push: Push,
    on: bool,
    turn: Spring,
}

impl Polarity {
    fn new() -> Self {
        Polarity { push: Push::new(10.0, 10.0, 150.0, 102.0), on: false, turn: Spring::new(1.0) }
    }
}

impl Piece for Polarity {
    latch!("Polarity inverted", (160.0, 112.0));
    fn draw(&self, to: &mut Sheet) {
        let form = |x: f32| (x * TAU).sin() * 0.72 + (x * TAU * 2.0).sin() * 0.36;
        to.line(at(16.0, 48.0), at(144.0, 48.0), 1.2, FAINT);
        let t = self.turn.at;
        // 紙をめくるように、軸のまわりで裏返る。太さは奥行き
        to.taper((0..=64).map(|i| i as f32 / 64.0).map(|x| (at(16.0 + 128.0 * x, 48.0 - 30.0 * form(x) * t), 4.0 * (1.0 + 0.45 * form(x) * (1.0 - t * t).max(0.0).sqrt()))), INK);
        to.text(if self.on { "Inverted" } else { "Normal" }, at(80.0, 98.0), NAME, INK, Side::Middle);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.turn.swing(if self.on { -1.0 } else { 1.0 }, 1.9, 0.13, 0.003, seconds)
    }
}

// ---- つなぐ

struct Link {
    push: Push,
    on: bool,
    near: Spring,
    values: [f32; 2],
    shown: [Spring; 2],
}

impl Link {
    fn new() -> Self {
        Link { push: Push::new(10.0, 8.0, 150.0, 104.0), on: false, near: Spring::new(0.0), values: [0.3, 0.78], shown: [Spring::new(0.3), Spring::new(0.78)] }
    }
}

impl Piece for Link {
    latch!("Link", (160.0, 112.0));
    fn draw(&self, to: &mut Sheet) {
        let gap = mix(19.0, 8.5, self.near.at);
        let r = 13.0;
        // 輪は、片方が上、もう片方が下をくぐる
        to.arc(at(80.0 - gap, 38.0), r, 0.0, 1.0, 4.0, INK);
        to.arc(at(80.0 + gap, 38.0), r, 0.0, 1.0, 4.0, INK);
        if self.near.at > 0.3 {
            let turn = (gap / r).clamp(-1.0, 1.0).acos() / TAU;
            to.arc(at(80.0 - gap, 38.0), r, 0.25 - turn - 0.045, 0.25 - turn + 0.045, 8.5, crate::view::sheet::GROUND);
            to.arc(at(80.0 - gap, 38.0), r, 0.25 - turn - 0.06, 0.25 - turn + 0.06, 4.0, INK);
            to.arc(at(80.0 + gap, 38.0), r, 0.75 - turn - 0.045, 0.75 - turn + 0.045, 8.5, crate::view::sheet::GROUND);
            to.arc(at(80.0 + gap, 38.0), r, 0.75 - turn - 0.06, 0.75 - turn + 0.06, 4.0, INK);
        }
        for (i, shown) in self.shown.iter().enumerate() {
            let y = 74.0 + 14.0 * i as f32;
            to.line(at(30.0, y), at(130.0, y), 1.2, FAINT);
            to.line(at(30.0, y), at(30.0 + 100.0 * shown.at, y), 5.0, INK);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let both = (self.values[0] + self.values[1]) * 0.5;
        let mut moving = self.near.swing(f32::from(self.on), 3.0, 0.1, 0.004, seconds);
        for i in 0..2 {
            moving |= self.shown[i].swing(if self.on { both } else { self.values[i] }, 3.0, 0.1, 0.002, seconds);
        }
        moving
    }
}

