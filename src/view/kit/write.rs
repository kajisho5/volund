//! Numbers and words. Not only to be read: they can be changed on the spot

use super::{Entry, Grip, LARGE, Push, digits, enters};
use crate::view::Type;
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Pose, Spring, mix, span};
use crate::view::piece::{Key, Phase, Piece, Touch};
use crate::view::sheet::{ALARM, FAINT, INK, MARKS, NAME, SOFT, Sheet, Side, UNIT, VALUE, wide};

pub const ALL: &[Entry] = &[
    Entry { name: ["Number", "数"], say: ["Drag it, or type. The line shows where you are", "引いても、打ってもいい"], make: || Box::new(Number::new()) },
    Entry { name: ["Counter", "回る数字"], say: ["Each digit rolls on its own. Drag any of them", "1 桁ずつ回る。どの桁も引ける"], make: || Box::new(Counter::new()) },
    Entry { name: ["Stepper", "ひとつずつ"], say: ["Tap for one, hold to run", "1 回で 1 つ、押し続けると走る"], make: || Box::new(Stepper::new()) },
    Entry { name: ["Units", "単位"], say: ["One value, three ways to say it", "同じ値を、3 通りの言い方で"], make: || Box::new(Units::new()) },
    Entry { name: ["Beat length", "拍の長さ"], say: ["The line is as long as the note", "線の長さが、音の長さ"], make: || Box::new(Beat::new()) },
    Entry { name: ["Name", "名前"], say: ["The caret slides and the line follows the words", "書いた分だけ、下の線が伸びる"], make: || Box::new(Field::new(Kind::Name)) },
    Entry { name: ["Search", "さがす"], say: ["Type and the list closes in", "打つほど、一覧が絞られる"], make: || Box::new(Search::new()) },
    Entry { name: ["Licence key", "番号"], say: ["A wrong one shakes its head. Try VOLUNDDEMOKEY123", "違うと首を振る。見本は VOLUNDDEMOKEY123"], make: || Box::new(Licence::new()) },
    Entry { name: ["Note", "メモ"], say: ["Several lines that wrap and grow", "何行でも。折り返して伸びる"], make: || Box::new(Field::new(Kind::Note)) },
];

const LOW: (f32, f32) = (160.0, 84.0);

// ---- Number

struct Number {
    grip: Grip,
    line: Spring,
    typed: Option<String>,
    blink: f32,
}

impl Number {
    fn new() -> Self {
        Number { grip: Grip::new(0.64), line: Spring::new(0.64), typed: None, blink: 0.0 }
    }
    fn hertz(&self) -> f32 {
        super::hertz(self.grip.value)
    }
    fn settle(&mut self) {
        // Also takes a form such as "1.5k"
        if let Some(text) = self.typed.take() {
            let kilo = text.ends_with(['k', 'K']);
            if let Ok(v) = text.trim_end_matches(['k', 'K']).parse::<f32>() {
                let hz = (v * if kilo { 1000.0 } else { 1.0 }).clamp(20.0, 20000.0);
                self.grip.set((hz / 20.0).ln() / 1000.0_f32.ln());
            }
        }
    }
}

impl Piece for Number {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn grabs(&self, _: Point) -> bool {
        self.typed.is_none()
    }
    fn draw(&self, to: &mut Sheet) {
        let big = Type { size: 30.0, weight: 460.0, gap: -1.0 };
        let (n, unit) = super::hertz_text(self.hertz());
        let shown = self.typed.clone().unwrap_or(n);
        to.text(&shown, at(16.0, 46.0), big, INK, Side::Left);
        let end = 16.0 + wide(&shown, big);
        if self.typed.is_some() {
            if self.blink % 1.0 < 0.55 {
                to.line(at(end + 3.0, 22.0), at(end + 3.0, 49.0), 2.0, INK);
            }
        } else {
            to.text(unit, at(end + 6.0, 46.0), Type { size: 13.0, ..UNIT }, SOFT, Side::Left);
        }
        to.line(at(16.0, 62.0), at(144.0, 62.0), 1.2, FAINT);
        let x = mix(16.0, 144.0, self.line.at);
        let speed = (self.line.speed.abs() * 5.0).min(22.0);
        to.line(at((x - 9.0 - speed).max(16.0), 62.0), at((x + 9.0 + speed).min(144.0), 62.0), if self.grip.held() { 7.0 } else { 4.0 }, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.blink += seconds;
        self.line.go(self.grip.value, 0.03, 0.0005, seconds) || self.typed.is_some()
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 1 => self.settle(),
            // If it is let go without being moved, type into it
            Phase::Up if touch.taps == 1 && super::super::piece::far(touch.at, touch.from) < 3.0 => (self.typed, self.blink) = (Some(String::new()), 0.0),
            _ => {}
        }
        self.grip.drag(touch, at(0.707, -0.707), 170.0);
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        match (key, &mut self.typed) {
            (Key::Char(c), typed) if c.is_ascii_digit() || ".kK".contains(c) => {
                let text = typed.get_or_insert_default();
                if text.len() < 7 {
                    text.push(c);
                }
                self.blink = 0.0;
            }
            (Key::Backspace, Some(text)) => {
                text.pop();
            }
            (Key::Enter, _) => self.settle(),
            (Key::Escape, _) => self.typed = None,
            _ => {
                self.settle();
                return self.grip.key(key, fine);
            }
        }
        true
    }
    fn writes(&self) -> bool {
        self.typed.is_some()
    }
    fn changed(&self) -> bool {
        self.grip.changed()
    }
    fn reset(&mut self) {
        self.typed = None;
        self.grip.reset();
    }
    fn says(&self) -> String {
        format!("{:.0} Hz", self.hertz())
    }
}

// ---- Counter

struct Counter {
    value: i32, // the number, in steps of 0.01
    wheels: [Spring; 5],
    hold: Option<(usize, f32)>, // the digit that is held, and the movement left over
}

const DIGITS: Type = Type { size: 34.0, weight: 460.0, gap: 0.0 };
const COLUMN: f32 = 22.0;

impl Counter {
    fn new() -> Self {
        let mut c = Counter { value: 12000, wheels: [Spring::default(); 5], hold: None };
        c.wheels = std::array::from_fn(|i| Spring::new(c.goal(i)));
        c
    }
    /// How many marks the wheel of a digit has turned. A higher digit turns only while the digit below goes from 9 to 0
    fn goal(&self, i: usize) -> f32 {
        (self.value / 10_i32.pow(4 - i as u32)) as f32
    }
    fn x(i: usize) -> f32 {
        27.0 + COLUMN * i as f32 + if i > 2 { 9.0 } else { 0.0 }
    }
    fn set(&mut self, value: i32) {
        self.value = value.clamp(2000, 30000);
    }
}

impl Piece for Counter {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        to.within(Area { x0: 10.0, y0: 14.0, x1: 150.0, y1: 62.0 }, |to| {
            for (i, wheel) in self.wheels.iter().enumerate() {
                let (low, part) = (wheel.at.floor(), wheel.at - wheel.at.floor());
                for (n, y) in [(low, 0.0), (low + 1.0, 1.0)] {
                    let y = (y - part) * 40.0;
                    let digit = (n as i32).rem_euclid(10);
                    // The highest digit is not shown when it is 0
                    if i == 0 && n < 0.5 {
                        continue;
                    }
                    let near = 1.0 - (y / 40.0).abs();
                    to.text(&digit.to_string(), at(Self::x(i), 50.0 + y), DIGITS, INK.times(near.max(0.0)), Side::Middle);
                }
            }
        });
        to.text(".", at(Self::x(2) + 15.5, 50.0), DIGITS, INK, Side::Middle);
        if let Some((i, _)) = self.hold {
            to.line(at(Self::x(i) - 9.0, 66.0), at(Self::x(i) + 9.0, 66.0), 4.0, INK);
        } else {
            to.text("BPM", at(80.0, 74.0), MARKS, SOFT, Side::Middle);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        (0..5).fold(false, |moving, i| {
            let goal = self.goal(i);
            // If it is far away, turn it close in one go
            if (self.wheels[i].at - goal).abs() > 12.0 {
                self.wheels[i].at = goal - 12.0 * (goal - self.wheels[i].at).signum();
            }
            self.wheels[i].go(goal, 0.045 + 0.012 * (4 - i) as f32, 0.004, seconds) | moving
        })
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => {
                let i = (0..5).min_by(|&a, &b| (Self::x(a) - touch.at.x).abs().total_cmp(&(Self::x(b) - touch.at.x).abs())).unwrap_or(2);
                self.hold = Some((i, touch.at.y));
            }
            Phase::Move => {
                if let Some((i, y)) = self.hold {
                    let steps = ((y - touch.at.y) / 14.0) as i32;
                    self.hold = Some((i, y - steps as f32 * 14.0));
                    self.set(self.value + steps * 10_i32.pow(4 - i as u32));
                }
            }
            Phase::Up | Phase::Leave => self.hold = None,
            Phase::Wheel => self.set(self.value - (touch.turn.y - touch.turn.x).round() as i32 * if touch.fine { 1 } else { 100 }),
            Phase::Over => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 1 } else { 100 };
        match key {
            Key::Up | Key::Right => self.set(self.value + by),
            Key::Down | Key::Left => self.set(self.value - by),
            Key::Delete => self.reset(),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.value != 12000
    }
    fn reset(&mut self) {
        (self.value, self.hold) = (12000, None);
    }
    fn says(&self) -> String {
        format!("{}.{:02} BPM", self.value / 100, self.value % 100)
    }
}

// ---- Stepper

struct Stepper {
    value: i32,
    keys: [Push; 2],
    held: f32,
    shift: Spring,
    kick: [Spring; 2],
}

impl Stepper {
    fn new() -> Self {
        Stepper { value: 8, keys: [Push::new(10.0, 16.0, 58.0, 68.0), Push::new(102.0, 16.0, 150.0, 68.0)], held: 0.0, shift: Spring::new(0.0), kick: [Spring::new(0.0); 2] }
    }
    fn go(&mut self, i: usize) {
        let next = (self.value + if i == 0 { -1 } else { 1 }).clamp(1, 32);
        self.kick[i] = Spring::new(1.0);
        // At the end, it starts to go and comes back
        self.shift = Spring::new(if next == self.value { if i == 0 { 0.25 } else { -0.25 } } else if i == 0 { -1.0 } else { 1.0 });
        self.value = next;
    }
}

impl Piece for Stepper {
    fn size(&self) -> (f32, f32) {
        LOW
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, key) in self.keys.iter().enumerate() {
            let mid = key.mid();
            let long = 8.0 + 5.0 * self.kick[i].at;
            let live = if i == 0 { self.value > 1 } else { self.value < 32 };
            let shade = if live { INK } else { INK.times(0.28) };
            to.line(at(mid.x - long, mid.y), at(mid.x + long, mid.y), 3.0, shade);
            if i == 1 {
                to.line(at(mid.x, mid.y - long), at(mid.x, mid.y + long), 3.0, shade);
            }
        }
        to.within(Area { x0: 58.0, y0: 14.0, x1: 102.0, y1: 70.0 }, |to| {
            let s = self.shift.at;
            for (v, x) in [(self.value, s), (self.value - s.signum() as i32, s - s.signum())] {
                let near = (1.0 - x.abs()).max(0.0);
                if near > 0.01 && (1..=32).contains(&v) {
                    to.text(&v.to_string(), at(80.0, 52.0 + x * 34.0), Type { size: 28.0, ..VALUE }, INK.times(near), Side::Middle);
                }
            }
        });
    }
    fn step(&mut self, seconds: f32) -> bool {
        let mut moving = self.shift.go(0.0, 0.032, 0.004, seconds);
        for i in 0..2 {
            moving |= self.kick[i].go(0.0, 0.05, 0.004, seconds);
            if self.keys[i].down {
                // Kept pressed, it gets faster and faster
                let before = self.held;
                self.held += seconds;
                let beat = |t: f32| ((t - 0.4).max(0.0) * mix(6.0, 22.0, span(t, 0.4, 2.4))) as i32;
                if beat(self.held) != beat(before) {
                    self.go(i);
                }
                moving = true;
            }
        }
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        for i in 0..2 {
            self.keys[i].touch(touch);
            if touch.phase == Phase::Down && self.keys[i].down {
                self.held = 0.0;
                self.go(i);
            }
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left | Key::Down => self.go(0),
            Key::Right | Key::Up => self.go(1),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.value != 8
    }
    fn reset(&mut self) {
        self.shift = Spring::new(if self.value > 8 { -1.0 } else { 1.0 });
        self.value = 8;
    }
    fn says(&self) -> String {
        format!("{} voices", self.value)
    }
}

// ---- Units

struct Units {
    grip: Grip,
    unit: usize,
    turn: Spring,
    line: Pose,
}

const UNITS: [&str; 3] = ["ms", "Hz", "note"];

impl Units {
    fn new() -> Self {
        Units { grip: Grip::new(0.5), unit: 0, turn: Spring::new(0.0), line: Pose::at((18.0, 40.0)) }
    }
    fn text(&self, unit: usize) -> String {
        let ms = 10.0_f32.powf(self.grip.value * 3.0);
        match unit {
            0 => digits(ms),
            1 => digits(1000.0 / ms),
            _ => {
                let key = (69.0 + 12.0 * (1000.0 / ms * 8.0 / 440.0).log2()).round() as i32;
                format!("{}{}", ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"][key.rem_euclid(12) as usize], key.div_euclid(12) - 1)
            }
        }
    }
    fn pick(&mut self, unit: usize) {
        if unit != self.unit {
            self.turn = Spring::new(if unit > self.unit { 1.0 } else { -1.0 });
            self.unit = unit;
        }
    }
}

impl Piece for Units {
    fn size(&self) -> (f32, f32) {
        (160.0, 100.0)
    }
    fn grabs(&self, at: Point) -> bool {
        at.y < 58.0
    }
    fn draw(&self, to: &mut Sheet) {
        to.within(Area { x0: 10.0, y0: 10.0, x1: 150.0, y1: 58.0 }, |to| {
            let t = self.turn.at;
            to.text(&self.text(self.unit), at(80.0 + 46.0 * t, 45.0), Type { size: 32.0, ..VALUE }, INK.times(1.0 - t.abs()), Side::Middle);
        });
        for (i, unit) in UNITS.into_iter().enumerate() {
            to.text(unit, at(29.0 + 51.0 * i as f32, 78.0), NAME, INK.times(if i == self.unit { 1.0 } else { 0.6 }), Side::Middle);
        }
        let (a, b) = self.line.ends();
        to.line(at(14.0, 88.0), at(146.0, 88.0), 1.2, FAINT);
        to.line(at(a, 88.0), at(b, 88.0), 4.0, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let mid = 29.0 + 51.0 * self.unit as f32;
        let half = [11.0, 9.0, 15.0][self.unit];
        let a = self.line.step((mid - half, mid + half), seconds);
        self.turn.go(0.0, 0.045, 0.004, seconds) || a
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.from.y > 58.0 {
            if touch.phase == Phase::Up {
                self.pick(((touch.at.x - 4.0) / 51.0).clamp(0.0, 2.0) as usize);
            }
        } else {
            self.grip.drag(touch, at(0.707, -0.707), 190.0);
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        if enters(key) {
            self.pick((self.unit + 1) % 3);
            return true;
        }
        self.grip.key(key, fine)
    }
    fn changed(&self) -> bool {
        self.grip.changed() || self.unit != 0
    }
    fn reset(&mut self) {
        self.grip.reset();
        self.pick(0);
    }
    fn says(&self) -> String {
        format!("{} {}", self.text(self.unit), UNITS[self.unit])
    }
}

// ---- Beat length

struct Beat {
    base: usize,
    form: usize, // 0 is plain, 1 is dotted, 2 is a triplet
    long: Spring,
    time: f32,
    line: Pose,
    drag: Option<f32>,
}

const BASES: [&str; 6] = ["1/32", "1/16", "1/8", "1/4", "1/2", "1/1"];

impl Beat {
    fn new() -> Self {
        Beat { base: 2, form: 0, long: Spring::new(0.5), time: 0.0, line: Pose::at((16.0, 44.0)), drag: None }
    }
    fn beats(&self) -> f32 {
        0.125 * 2.0_f32.powi(self.base as i32) * [1.0, 1.5, 2.0 / 3.0][self.form]
    }
}

impl Piece for Beat {
    fn size(&self) -> (f32, f32) {
        (LARGE, 112.0)
    }
    fn grabs(&self, at: Point) -> bool {
        at.y < 66.0
    }
    fn draw(&self, to: &mut Sheet) {
        to.text(BASES[self.base], at(16.0, 36.0), Type { size: 24.0, ..VALUE }, INK, Side::Left);
        to.text(&format!("{} ms at 120 BPM", digits(self.beats() * 500.0)), at(LARGE - 16.0, 34.0), UNIT, SOFT, Side::Right);
        // Lines of that length, side by side within one bar. The one that plays now is thick
        let full = LARGE - 32.0;
        let one = (self.long.at / 4.0 * full).max(3.0);
        let now = (self.time * 2.0 / 4.0) % 1.0 * full;
        let mut x = 0.0;
        while x < full - 0.5 {
            let end = (x + one).min(full);
            let on = if now >= x && now < end { (-((now - x) / one) * 1.6).exp() } else { 0.0 };
            to.line(at(16.0 + x, 54.0), at(16.0 + end - 1.6, 54.0), 3.0 + 9.0 * on, INK);
            x += one;
        }
        for (i, form) in ["Straight", "Dotted", "Triplet"].into_iter().enumerate() {
            to.text(form, at([44.0, 172.0, 300.0][i], 90.0), NAME, INK.times(if i == self.form { 1.0 } else { 0.6 }), Side::Middle);
        }
        to.line(at(16.0, 101.0), at(LARGE - 16.0, 101.0), 1.2, FAINT);
        let (a, b) = self.line.ends();
        to.line(at(a, 101.0), at(b, 101.0), 4.0, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time = (self.time + seconds) % 2.0;
        self.long.go(self.beats(), 0.05, 0.001, seconds);
        let mid = [44.0, 172.0, 300.0][self.form];
        self.line.step((mid - 28.0, mid + 28.0), seconds);
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 && touch.at.y < 66.0 => self.reset(),
            Phase::Down if touch.at.y < 66.0 => self.drag = Some(touch.at.x),
            Phase::Move => {
                if let Some(x) = self.drag {
                    let steps = ((touch.at.x - x) / 34.0) as i32;
                    self.drag = Some(x + steps as f32 * 34.0);
                    self.base = (self.base as i32 + steps).clamp(0, 5) as usize;
                }
            }
            Phase::Up if self.drag.take().is_none() => self.form = (touch.at.x / LARGE * 3.0).clamp(0.0, 2.0) as usize,
            Phase::Leave => self.drag = None,
            Phase::Wheel => self.base = (self.base as f32 + (touch.turn.x - touch.turn.y).signum()).clamp(0.0, 5.0) as usize,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left | Key::Down => self.base = self.base.saturating_sub(1),
            Key::Right | Key::Up => self.base = (self.base + 1).min(5),
            _ if enters(key) => self.form = (self.form + 1) % 3,
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        (self.base, self.form) != (2, 0)
    }
    fn reset(&mut self) {
        (self.base, self.form, self.drag) = (2, 0, None);
    }
    fn says(&self) -> String {
        format!("{}{}", BASES[self.base], ["", " dotted", " triplet"][self.form])
    }
}

// ---- Name and note

/// Text of one line or several, and the place where it is being written
#[derive(Clone, Debug, Default)]
pub(super) struct Line {
    pub text: Vec<char>,
    pub place: usize,
}

impl Line {
    pub(super) fn new(text: &str) -> Self {
        let text: Vec<char> = text.chars().collect();
        Line { place: text.len(), text }
    }
    pub(super) fn string(&self) -> String {
        self.text.iter().collect()
    }
    /// true if it used the key
    pub(super) fn key(&mut self, key: Key, most: usize) -> bool {
        match key {
            Key::Char(c) if !c.is_control() => {
                if self.text.len() < most {
                    self.text.insert(self.place, c);
                    self.place += 1;
                }
            }
            Key::Backspace if self.place > 0 => {
                self.place -= 1;
                self.text.remove(self.place);
            }
            Key::Delete if self.place < self.text.len() => {
                self.text.remove(self.place);
            }
            Key::Backspace | Key::Delete => {}
            Key::Left => self.place = self.place.saturating_sub(1),
            Key::Right => self.place = (self.place + 1).min(self.text.len()),
            Key::Home => self.place = 0,
            Key::End => self.place = self.text.len(),
            _ => return false,
        }
        true
    }
    /// The gap between two characters that is closest to where it was pressed
    pub(super) fn point(&mut self, x: f32, how: Type) {
        let far = |i: usize| (wide(&self.text[..i].iter().collect::<String>(), how) - x).abs();
        self.place = (0..=self.text.len()).min_by(|&a, &b| far(a).total_cmp(&far(b))).unwrap_or(0);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Name,
    Note,
}

struct Field {
    kind: Kind,
    line: Line,
    open: bool,
    caret: [Spring; 2],
    under: Spring,
    blink: f32,
}

const NOTE: Type = Type { size: 15.0, weight: 460.0, gap: 0.0 };

impl Field {
    fn new(kind: Kind) -> Self {
        let line = Line::new(Self::usual(kind));
        let mut f = Field { kind, line, open: false, caret: [Spring::default(); 2], under: Spring::default(), blink: 0.0 };
        let (x, y) = f.goal();
        f.caret = [Spring::new(x), Spring::new(y)];
        f.under = Spring::new(f.long());
        f
    }
    fn usual(kind: Kind) -> &'static str {
        if kind == Kind::Name { "Warm bus" } else { "Two passes on the drums, then back off the drive until the room comes back." }
    }
    fn wide(&self) -> f32 {
        if self.kind == Kind::Name { 128.0 } else { LARGE - 32.0 }
    }
    /// Start and end of each wrapped row
    fn rows(&self) -> Vec<(usize, usize)> {
        if self.kind == Kind::Name {
            return vec![(0, self.line.text.len())];
        }
        let (mut rows, mut from, mut space) = (vec![], 0, None);
        let mut long = 0.0;
        for (i, &c) in self.line.text.iter().enumerate() {
            let mut buffer = [0; 4];
            long += wide(c.encode_utf8(&mut buffer), NOTE);
            if long > self.wide() && i > from {
                let cut = space.filter(|&s| s > from).map_or(i, |s: usize| s + 1);
                rows.push((from, cut));
                from = cut;
                long = wide(&self.line.text[from..=i].iter().collect::<String>(), NOTE);
            }
            if c == ' ' {
                space = Some(i);
            }
        }
        rows.push((from, self.line.text.len()));
        rows
    }
    fn text(&self, a: usize, b: usize) -> String {
        self.line.text[a..b].iter().collect()
    }
    /// x and row of the place where it is being written
    fn goal(&self) -> (f32, f32) {
        let rows = self.rows();
        let row = rows.iter().rposition(|r| r.0 <= self.line.place).unwrap_or(0);
        let text = self.text(rows[row].0, self.line.place);
        (if text.is_empty() { 0.0 } else { wide(&text, self.how()) }, row as f32)
    }
    fn how(&self) -> Type {
        if self.kind == Kind::Name { Type { size: 18.0, weight: 500.0, gap: 0.0 } } else { NOTE }
    }
    fn long(&self) -> f32 {
        if self.line.text.is_empty() { 0.0 } else { wide(&self.line.string(), self.how()).min(self.wide()) }
    }
}

impl Piece for Field {
    fn size(&self) -> (f32, f32) {
        if self.kind == Kind::Name { (160.0, 84.0) } else { (LARGE, 128.0) }
    }
    fn draw(&self, to: &mut Sheet) {
        let (how, name) = (self.how(), self.kind == Kind::Name);
        let base = if name { 44.0 } else { 32.0 };
        let slip = if name { (self.caret[0].at - self.wide() + 2.0).max(0.0) } else { 0.0 };
        to.within(Area { x0: 14.0, y0: 0.0, x1: 18.0 + self.wide(), y1: 124.0 }, |to| {
            for (i, (a, b)) in self.rows().into_iter().enumerate() {
                to.text(self.text(a, b).trim_end(), at(16.0 - slip, base + 22.0 * i as f32), how, INK, Side::Left);
            }
            if self.line.text.is_empty() {
                to.text("Untitled", at(16.0, base), how, INK.times(0.5), Side::Left);
            }
            if self.open && self.blink % 1.0 < 0.55 {
                let (x, y) = (16.0 - slip + self.caret[0].at + 1.0, base + 22.0 * self.caret[1].at);
                // While it moves, it gets fatter sideways
                to.line(at(x, y - 15.0), at(x, y + 4.0), 2.0 + (self.caret[0].speed.abs() * 0.012).min(6.0), INK);
            }
        });
        let y = if name { 58.0 } else { 114.0 };
        to.line(at(16.0, y), at(16.0 + self.wide(), y), 1.2, FAINT);
        let part = if name { self.under.at } else { self.wide() * (self.line.text.len() as f32 / 120.0).min(1.0) };
        if self.open {
            to.line(at(16.0, y), at(16.0 + part.max(2.0), y), 4.0, INK);
        }
        if !name {
            to.text(&format!("{} / 120", self.line.text.len()), at(16.0 + self.wide(), 106.0), MARKS, SOFT, Side::Right);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.blink += seconds;
        let (x, y) = self.goal();
        let a = self.caret[0].go(x, 0.022, 0.02, seconds);
        let b = self.caret[1].go(y, 0.022, 0.002, seconds);
        let c = self.under.go(self.long(), 0.04, 0.02, seconds);
        a || b || c || self.open
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up {
            (self.open, self.blink) = (true, 0.0);
            let how = self.how();
            if self.kind == Kind::Name {
                self.line.point(touch.at.x - 16.0, how);
            } else {
                let rows = self.rows();
                let (a, b) = rows[(((touch.at.y - 16.0) / 22.0).max(0.0) as usize).min(rows.len() - 1)];
                let mut row = Line { text: self.line.text[a..b].to_vec(), place: 0 };
                row.point(touch.at.x - 16.0, how);
                self.line.place = a + row.place;
            }
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Enter | Key::Escape => {
                let was = self.open;
                self.open = key == Key::Enter && !was;
                return was || self.open;
            }
            _ if !self.open => return false,
            _ => {}
        }
        self.blink = 0.0;
        self.line.key(key, if self.kind == Kind::Name { 24 } else { 120 })
    }
    fn writes(&self) -> bool {
        self.open
    }
    fn changed(&self) -> bool {
        self.line.string() != Self::usual(self.kind)
    }
    fn reset(&mut self) {
        (self.line, self.open) = (Line::new(Self::usual(self.kind)), false);
    }
    fn says(&self) -> String {
        self.line.string()
    }
}

// ---- Search

struct Search {
    line: Line,
    open: bool,
    rows: Vec<Spring>, // how visible each name is
    places: Vec<Spring>,
    caret: Spring,
    blink: f32,
    cross: Push,
}

const SOUNDS: [&str; 8] = ["Air shelf", "Bass glue", "Drum bus", "Dub plate", "Glass room", "Tape warmth", "Vocal air", "Wide pad"];

impl Search {
    fn new() -> Self {
        Search { line: Line::default(), open: false, rows: vec![Spring::new(1.0); 8], places: (0..8).map(|i| Spring::new(i as f32)).collect(), caret: Spring::new(0.0), blink: 0.0, cross: Push::new(LARGE - 48.0, 8.0, LARGE - 8.0, 44.0) }
    }
    fn hits(&self) -> impl Iterator<Item = bool> + '_ {
        let want = self.line.string().to_lowercase();
        SOUNDS.iter().map(move |s| s.to_lowercase().contains(want.trim()))
    }
}

impl Piece for Search {
    fn size(&self) -> (f32, f32) {
        (LARGE, 156.0)
    }
    fn draw(&self, to: &mut Sheet) {
        to.arc(at(24.0, 24.0), 6.5, 0.0, 1.0, 2.2, INK);
        to.line(at(28.6, 28.6), at(34.0, 34.0), 2.6, INK);
        let how = Type { size: 16.0, ..NAME };
        if self.line.text.is_empty() {
            to.text("Search sounds", at(44.0, 31.0), how, INK.times(0.5), Side::Left);
        } else {
            to.text(&self.line.string(), at(44.0, 31.0), how, INK, Side::Left);
            for way in [-1.0, 1.0] {
                to.line(at(LARGE - 32.0, 25.0 - 5.0 * way), at(LARGE - 22.0, 25.0 + 5.0 * way), 2.0, INK);
            }
        }
        if self.open && self.blink % 1.0 < 0.55 {
            to.line(at(45.0 + self.caret.at, 17.0), at(45.0 + self.caret.at, 35.0), 2.0, INK);
        }
        to.line(at(16.0, 44.0), at(LARGE - 16.0, 44.0), 1.2, FAINT);
        // As much of the line is thick as there are names left
        let found = self.rows.iter().map(|r| r.at).sum::<f32>() / 8.0;
        to.line(at(16.0, 44.0), at(16.0 + (LARGE - 32.0) * found.clamp(0.0, 1.0), 44.0), 4.0, INK);
        let want = self.line.string().trim().to_lowercase();
        for (i, sound) in SOUNDS.into_iter().enumerate() {
            let place = self.places[i].at;
            let (x, y) = (16.0 + if place > 3.5 { 164.0 } else { 0.0 }, 68.0 + 23.0 * (place % 4.0));
            to.faded(self.rows[i].at, |to| {
                to.text(sound, at(x, y), NAME, INK, Side::Left);
                // Underline the letters that match
                if let (Some(a), false) = (sound.to_lowercase().find(&want), want.is_empty()) {
                    let from = if a == 0 { 0.0 } else { wide(&sound[..a], NAME) };
                    to.line(at(x + from, y + 4.5), at(x + wide(&sound[..a + want.len()], NAME), y + 4.5), 2.4, INK);
                }
            });
        }
        let empty = 1.0 - self.rows.iter().map(|r| r.at).fold(0.0, f32::max);
        to.faded(empty * empty, |to| to.text("Nothing by that name", at(16.0, 72.0), NAME, SOFT, Side::Left));
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.blink += seconds;
        let hits: Vec<bool> = self.hits().collect();
        let mut next = 0.0;
        let mut moving = self.open;
        for (i, hit) in hits.into_iter().enumerate() {
            moving |= self.rows[i].go(f32::from(hit), 0.035, 0.004, seconds);
            if hit {
                // It jumps when it moves to the other column
                if (self.places[i].at < 3.5) != (next < 3.5) {
                    self.places[i] = Spring::new(next);
                }
                moving |= self.places[i].go(next, 0.04, 0.004, seconds);
                next += 1.0;
            }
        }
        let before: String = self.line.text[..self.line.place].iter().collect();
        let x = if before.is_empty() { 0.0 } else { wide(&before, Type { size: 16.0, ..NAME }) };
        self.caret.go(x, 0.022, 0.02, seconds) || moving
    }
    fn touch(&mut self, touch: &Touch) {
        if self.cross.touch(touch) && !self.line.text.is_empty() {
            self.line = Line::default();
        } else if touch.phase == Phase::Up && touch.at.y < 50.0 {
            (self.open, self.blink) = (true, 0.0);
        } else if touch.phase == Phase::Up {
            let place = ((touch.at.y - 52.0) / 23.0).clamp(0.0, 3.0).floor() + if touch.at.x > 180.0 { 4.0 } else { 0.0 };
            if let Some(i) = (0..8).find(|&i| self.rows[i].at > 0.5 && (self.places[i].at - place).abs() < 0.5) {
                self.line = Line::new(SOUNDS[i]);
            }
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.blink = 0.0;
        match key {
            Key::Escape if self.line.text.is_empty() => std::mem::take(&mut self.open),
            Key::Escape => {
                self.line = Line::default();
                true
            }
            Key::Enter => {
                self.open ^= true;
                true
            }
            _ if self.open || matches!(key, Key::Char(_)) => {
                self.open = true;
                self.line.key(key, 20)
            }
            _ => false,
        }
    }
    fn writes(&self) -> bool {
        self.open
    }
    fn changed(&self) -> bool {
        !self.line.text.is_empty()
    }
    fn reset(&mut self) {
        (self.line, self.open) = (Line::default(), false);
    }
    fn says(&self) -> String {
        format!("{} found", self.hits().filter(|&h| h).count())
    }
}

// ---- Licence key

struct Licence {
    text: Vec<char>,
    open: bool,
    pops: [Spring; 16],
    shake: f32,
    right: Spring,
    good: bool,
    bad: bool,
    blink: f32,
}

const SAMPLE: &str = "VOLUNDDEMOKEY123";

impl Licence {
    fn new() -> Self {
        Licence { text: vec![], open: false, pops: [Spring::new(0.0); 16], shake: 0.0, right: Spring::new(0.0), good: false, bad: false, blink: 0.0 }
    }
    fn x(i: usize) -> f32 {
        27.0 + 17.6 * i as f32 + 9.0 * (i / 4) as f32
    }
    fn check(&mut self) {
        // The rule for sample keys: the sum of the character codes can be divided by 7
        let sum: u32 = self.text.iter().map(|&c| c as u32).sum();
        let want: u32 = SAMPLE.chars().map(|c| c as u32).sum();
        self.good = sum % 7 == want % 7;
        self.bad = !self.good;
        self.shake = if self.good { 0.0 } else { 1.0 };
        self.open = !self.good;
    }
}

impl Piece for Licence {
    fn size(&self) -> (f32, f32) {
        (LARGE, 100.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let off = self.shake * 9.0 * (self.shake * 26.0).sin();
        let shade = if self.bad { ALARM } else { INK };
        to.shifted(off, 0.0, |to| {
            for i in 0..16 {
                let x = Self::x(i);
                let filled = i < self.text.len();
                let next = i == self.text.len() && self.open;
                to.line(at(x - 6.6, 52.0), at(x + 6.6, 52.0), if filled || next && self.blink % 1.0 < 0.55 { 4.0 } else { 1.2 }, if filled || next { shade } else { FAINT });
                if let Some(c) = self.text.get(i) {
                    to.text(&c.to_string(), at(x, 42.0 - 8.0 * self.pops[i].at), Type { size: 17.0, weight: 540.0, gap: 0.0 }, INK, Side::Middle);
                }
            }
        });
        // If it is right, it becomes one line and closes
        let on = self.right.at.clamp(0.0, 1.0);
        if on > 0.0 {
            to.line(at(20.0, 52.0), at(20.0 + (LARGE - 40.0) * on, 52.0), 4.0, INK);
        }
        let say = if self.good { "Licensed to this computer" } else if self.bad { "That key does not match. Check the last characters" } else if self.text.is_empty() && !self.open { "Enter your 16 characters" } else { "" };
        to.text(say, at(20.0, 82.0), UNIT, if self.bad { ALARM } else { SOFT }, Side::Left);
        if say.is_empty() {
            to.text(&format!("{} to go", 16 - self.text.len()), at(20.0, 82.0), UNIT, SOFT, Side::Left);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.blink += seconds;
        self.shake = (self.shake - seconds * 2.0).max(0.0);
        let mut moving = self.right.go(f32::from(self.good), 0.09, 0.002, seconds) || self.shake > 0.0 || self.open;
        for pop in &mut self.pops {
            moving |= pop.go(0.0, 0.04, 0.01, seconds);
        }
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up && !self.good {
            (self.open, self.blink) = (true, 0.0);
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Char(c) if c.is_ascii_alphanumeric() && self.text.len() < 16 && !self.good => {
                self.open = true;
                self.pops[self.text.len()] = Spring::new(1.0);
                self.text.push(c.to_ascii_uppercase());
                self.bad = false;
                if self.text.len() == 16 {
                    self.check();
                }
            }
            Key::Char(_) => {}
            Key::Backspace if !self.good => {
                self.text.pop();
                self.bad = false;
            }
            Key::Escape => self.open = false,
            Key::Enter if !self.good => self.open ^= true,
            _ => return false,
        }
        self.blink = 0.0;
        true
    }
    fn writes(&self) -> bool {
        self.open
    }
    fn changed(&self) -> bool {
        !self.text.is_empty()
    }
    fn reset(&mut self) {
        (self.text, self.open, self.good, self.bad) = (vec![], false, false, false);
    }
    fn says(&self) -> String {
        if self.good { "Licensed".into() } else if self.bad { "That key does not match".into() } else { format!("{} of 16 characters", self.text.len()) }
    }
}

