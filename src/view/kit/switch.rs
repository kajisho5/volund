//! Switches. They move between two or three fixed states

use super::{Entry, Push, enters};
use crate::view::latch::{self, Flip, Latch};
use crate::view::line::{Point, at};
use crate::view::motion::{Pose, Spring, mix};
use crate::view::piece::{Key, Phase, Piece, Touch};
use crate::view::sheet::{FAINT, INK, NAME, Sheet, Side};
use std::f32::consts::TAU;

pub const ALL: &[Entry] = &[
    Entry { name: ["Switch", "スイッチ"], say: ["The weight slides across the line", "太い所が、線の上を滑る"], make: || Box::new(slide()) },
    Entry { name: ["Check", "チェック"], say: ["Drawn in one stroke, wiped in one", "ひと筆で書いて、ひと筆で消える"], make: || Box::new(check()) },
    Entry { name: ["Radio", "1 つだけ"], say: ["The dot travels, the rings make room", "点が移動し、輪が場所を空ける"], make: || Box::new(Radio::new()) },
    Entry { name: ["Power", "電源"], say: ["The ring closes when the current flows", "電気が通ると、輪が閉じる"], make: || Box::new(power()) },
    Entry { name: ["Three way", "3 段"], say: ["Low, off, high", "低い・切・高い"], make: || Box::new(Three::new()) },
    Entry { name: ["Lever", "レバー"], say: ["It tips over the top with a snap", "山を越えて、ぱたんと倒れる"], make: || Box::new(lever()) },
    Entry { name: ["Polarity", "極性"], say: ["The wave turns itself over", "波が、自分でひっくり返る"], make: || Box::new(polarity()) },
    Entry { name: ["Link", "つなぐ"], say: ["Two rings lock, two values move as one", "2 つの輪がつながり、値もそろう"], make: || Box::new(Link::new()) },
];

const LOW: (f32, f32) = (160.0, 72.0);
const Y: f32 = 38.0;

/// How one on/off switch answers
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

// ---- Looks that also work in the window of a product (`view::latch`)

/// A part for one on/off switch. `latch` decides how it is drawn and how it moves
struct Latched {
    latch: Latch,
    flip: Flip,
    push: Push,
    size: (f32, f32),
    /// The left end, at the middle of the height, and the width
    from: (Point, f32),
    name: &'static str,
    words: fn(&Flip, &mut Sheet),
}

impl Latched {
    /// The low form, with the name on the right
    fn low(latch: Latch, x: f32, wide: f32, name: &'static str, words: fn(&Flip, &mut Sheet)) -> Self {
        Latched { latch, flip: latch.start(false), push: Push::new(10.0, 12.0, 150.0, 62.0), size: LOW, from: (at(x, Y), wide), name, words }
    }
    /// The form that shows it large
    fn tall(latch: Latch, from: Point, wide: f32, name: &'static str, words: fn(&Flip, &mut Sheet)) -> Self {
        Latched { latch, flip: latch.start(false), push: Push::new(10.0, 8.0, 150.0, 104.0), size: (160.0, 112.0), from: (from, wide), name, words }
    }
}

impl Piece for Latched {
    fn size(&self) -> (f32, f32) {
        self.size
    }
    fn draw(&self, to: &mut Sheet) {
        let (from, wide) = self.from;
        to.shifted(from.x, from.y, |to| self.latch.draw(&self.flip, wide, to));
        (self.words)(&self.flip, to);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.flip.down = self.push.down;
        self.latch.step(&mut self.flip, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        self.flip.on ^= self.push.touch(touch);
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.flip.on ^= enters(key);
        enters(key)
    }
    fn changed(&self) -> bool {
        self.flip.on
    }
    fn reset(&mut self) {
        self.flip.on = false;
    }
    fn says(&self) -> String {
        format!("{} {}", self.name, if self.flip.on { "on" } else { "off" })
    }
}

fn slide() -> Latched {
    Latched::low(latch::SLIDE, 24.0, 36.0, "Limiter", |_, to| to.text("Limiter", at(72.0, Y + 5.0), NAME, INK, Side::Left))
}
fn check() -> Latched {
    Latched::low(latch::CHECK, 22.0, 22.0, "Snap to beat", |_, to| to.text("Snap to beat", at(56.0, Y + 5.0), NAME, INK, Side::Left))
}
fn power() -> Latched {
    Latched::tall(latch::POWER, at(52.5, 58.0), 55.0, "Power", |_, _| {})
}
fn lever() -> Latched {
    Latched::tall(latch::LEVER, at(48.0, 54.0), 64.0, "Boost", |flip, to| {
        to.text("Off", at(40.0, 98.0), NAME, INK.times(1.0 - 0.4 * flip.lit()), Side::Middle);
        to.text("On", at(120.0, 98.0), NAME, INK.times(0.6 + 0.4 * flip.lit()), Side::Middle);
    })
}
fn polarity() -> Latched {
    Latched::tall(latch::POLARITY, at(16.0, 48.0), 128.0, "Polarity inverted", |flip, to| {
        to.text(if flip.on { "Inverted" } else { "Normal" }, at(80.0, 98.0), NAME, INK, Side::Middle);
    })
}

// ---- Radio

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
        // The dot stretches upright only while it moves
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

// ---- Three way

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
        // How far from the middle, and to which side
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
                // Close to a step, it is pulled to the step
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

// ---- Link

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
        // One ring goes over, the other goes under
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

