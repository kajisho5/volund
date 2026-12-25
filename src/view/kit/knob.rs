//! Knobs. A ring is a straight line, bent

use super::{Entry, Grip, SMALL, digits, hertz, hertz_text};
use crate::view::Type;
use crate::view::dial::{self, Dial, Fit, Form, Turn};
use crate::view::line::{Point, at};
use crate::view::motion::{Spring, mix};
use crate::view::piece::{Key, Phase, Piece, Sound, Touch, around, far, turn_of};
use crate::view::sheet::{FAINT, INK, MARKS, NAME, SOFT, Sheet, Side, UNIT, VALUE};
use std::f32::consts::TAU;

pub const ALL: &[Entry] = &[
    Entry { name: ["Ring", "輪"], say: ["Hold it and the ring uncurls into a ruler", "つかむと、輪がほどけて物差しになる"], make: || Box::new(uncurl()) },
    Entry { name: ["Swell", "太る輪"], say: ["It swells when you press, then the ends chase", "押すと太り、2 つの端が追いかける"], make: || Box::new(swell()) },
    Entry { name: ["Centre", "まんなか"], say: ["Plus and minus from the top. It clicks at zero", "上が 0。0 で少し引っかかる"], make: || Box::new(centre()) },
    Entry { name: ["Notch", "段"], say: ["Steps. The chosen one grows, its neighbours lean in", "段で選ぶ。選んだ段がふくらむ"], make: || Box::new(notch()) },
    Entry { name: ["Span", "はば"], say: ["Two ends on one ring. Drag an end, or the middle", "両端を別々に。まんなかで両方"], make: || Box::new(Span::new()) },
    Entry { name: ["Depth", "ゆれ幅"], say: ["Outside sets the value, inside sets how far it moves", "外側で値、内側でゆれ幅"], make: || Box::new(Depth::new()) },
    Entry { name: ["Endless", "終わりなし"], say: ["Spin it round and round. Flick and let it coast", "何周でも回る。はじくと惰性で回る"], make: || Box::new(Endless::new()) },
    Entry { name: ["Coil", "うずまき"], say: ["Three turns for one range, three times finer", "3 周で 1 つの範囲。その分だけ細かい"], make: || Box::new(coil()) },
    Entry { name: ["Nest", "入れ子"], say: ["Three values in one knob. Pick a ring", "1 つに 3 つの値。輪を選んで回す"], make: || Box::new(Nest::new()) },
    Entry { name: ["Hand", "時計の針"], say: ["The marks grow where the hand points", "針の先の目盛りが大きくなる"], make: || Box::new(hand()) },
    Entry { name: ["Threshold", "しきい値"], say: ["Thick where the sound has been. Set the line in it", "太い所が、音のいた大きさ。そこに線を引く"], make: || Box::new(Threshold::new()) },
    Entry { name: ["Vernier", "拡大鏡"], say: ["Pull away from the centre for a ten times finer scale", "中心から離すほど、10 倍まで細かくなる"], make: || Box::new(vernier()) },
];

const MID: Point = at(80.0, 62.0);
const R: f32 = 48.0;
const THIN: f32 = 1.2;
const BOLD: f32 = 6.5;
const TURN: Point = at(0.707, -0.707); // goes up to the right and upward
const LONG: f32 = 150.0;

/// A place on the ring, not in degrees. 0 is straight up, and it reaches 135 degrees to each side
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

/// What knobs with one number answer in common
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

// ---- Looks that also work in the window of a product (`view::dial`)

/// A part for one value. `dial` decides how it is drawn and how it moves
pub(super) struct Dialed {
    dial: Dial,
    turn: Turn,
    name: &'static str,
    /// Turns the value (the number of the step, if it has steps) into a number and a unit
    show: fn(f32) -> (String, &'static str),
    exact: f64, // 0 to 1, before it is pulled to a step or to 0
    usual: f64,
    last: Option<Point>,
}

impl Dialed {
    /// `zero` is where the bold line starts to grow. `count` is how many steps there are
    pub(super) fn new(dial: Dial, (usual, zero): (f32, f32), count: usize, name: &'static str, show: fn(f32) -> (String, &'static str)) -> Self {
        let value = if count > 0 { (usual * (count as f32 - 1.0)).round() } else { usual };
        Dialed { dial, turn: Turn::new(value, zero, count), name, show, exact: usual.into(), usual: usual.into(), last: None }
    }
    /// The size, and where (0, 0) is
    fn fit(&self) -> (Fit, Point) {
        match self.dial.form {
            Form::Flat => (Fit { size: 128.0, long: 128.0, low: false }, at(16.0, 52.0)),
            Form::Round | Form::Tight => (Fit { size: R, long: 136.0, low: false }, MID),
        }
    }
    fn top(&self) -> f64 {
        self.turn.count as f64 - 1.0
    }
    fn value(&self, exact: f64) -> f32 {
        if self.dial.steps { (exact * self.top()).round() as f32 } else { self.dial.snapped(&self.turn, exact) as f32 }
    }
    fn add(&mut self, by: f64) {
        // If it has steps, one step at a time
        let to = if self.dial.steps { ((self.exact * self.top()).round() + by.signum()) / self.top() } else { self.exact + by };
        self.exact = to.clamp(0.0, 1.0);
    }
}

impl Piece for Dialed {
    fn size(&self) -> (f32, f32) {
        if self.dial.form == Form::Flat { (160.0, 84.0) } else { SMALL }
    }
    fn grabs(&self, at: Point) -> bool {
        if self.dial.form == Form::Flat { (26.0..80.0).contains(&at.y) } else { on_knob(at) }
    }
    fn draw(&self, to: &mut Sheet) {
        let (fit, from) = self.fit();
        to.shifted(from.x, from.y, |to| self.dial.draw(&self.turn, &fit, to));
        let (number, unit) = (self.show)(self.value(self.exact));
        match self.dial.form {
            Form::Round => label(to, &number, unit, self.name),
            Form::Tight => {
                to.fitted(&number, at(MID.x, MID.y + 6.0), Type { size: 18.0, ..VALUE }, INK, Side::Middle, 44.0);
                to.text(unit, at(MID.x, MID.y + 19.0), MARKS, SOFT, Side::Middle);
                to.text(self.name, at(MID.x, 134.0), NAME, INK, Side::Middle);
            }
            Form::Flat => {
                to.text(self.name, at(16.0, 28.0), NAME, INK, Side::Left);
                to.text(&format!("{number}{unit}"), at(144.0, 28.0), NAME, INK, Side::Right);
            }
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let value = self.value(self.exact);
        self.turn.hold(self.last.is_some());
        self.dial.go(&mut self.turn, value);
        self.dial.step(&mut self.turn, seconds)
    }
    fn touch(&mut self, touch: &Touch) {
        let (fit, from) = self.fit();
        let near = |p: Point| at(p.x - from.x, p.y - from.y);
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => {
                self.last = Some(touch.at);
                self.exact = self.dial.press(&mut self.turn, &fit, near(touch.at)).unwrap_or(self.exact);
            }
            Phase::Move => {
                if let Some(last) = self.last {
                    self.exact = self.dial.pull(&mut self.turn, &fit, (near(last), near(touch.at)), self.exact, LONG, touch.fine);
                    self.last = Some(touch.at);
                }
            }
            Phase::Up | Phase::Leave => self.last = None,
            Phase::Wheel => self.add(f64::from(touch.turn.x - touch.turn.y) * if touch.fine { 0.002 } else { 0.01 }),
            Phase::Over => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let step = if fine { 0.001 } else { 0.01 };
        match key {
            Key::Left | Key::Down => self.add(-step),
            Key::Right | Key::Up => self.add(step),
            Key::Home => self.exact = 0.0,
            Key::End => self.exact = 1.0,
            Key::Delete | Key::Backspace => self.reset(),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        (self.value(self.exact) - self.value(self.usual)).abs() > 1.0e-4
    }
    fn reset(&mut self) {
        self.exact = self.usual;
    }
    fn says(&self) -> String {
        let (number, unit) = (self.show)(self.value(self.exact));
        format!("{} {number} {unit}", self.name).trim_end().into()
    }
}

fn signed(v: f32) -> String {
    if v.abs() < 0.005 { "0".into() } else { format!("{}{}", if v > 0.0 { "+" } else { "" }, digits(v)) }
}
fn uncurl() -> Dialed {
    Dialed::new(dial::UNCURL, (0.62, 0.0), 0, "Drive", |v| (digits(v * 24.0), "dB"))
}
fn swell() -> Dialed {
    Dialed::new(dial::SWELL, (0.4, 0.0), 0, "Mix", |v| (format!("{:.0}%", v * 100.0), ""))
}
fn centre() -> Dialed {
    Dialed::new(dial::CENTRE, (0.5, 0.5), 0, "Gain", |v| (signed((v - 0.5) * 24.0), "dB"))
}
fn notch() -> Dialed {
    const RATIOS: [&str; 7] = ["1.5", "2", "3", "4", "6", "10", "20"];
    Dialed::new(dial::NOTCH, (0.5, 0.0), 7, "Ratio", |i| (RATIOS[i as usize].into(), ": 1"))
}
fn coil() -> Dialed {
    Dialed::new(dial::COIL, (0.66, 0.0), 0, "Cutoff", |v| hertz_text(hertz(v)))
}
fn hand() -> Dialed {
    Dialed::new(dial::HAND, (0.35, 0.0), 0, "Attack", |v| (digits(10.0_f32.powf(v * 3.0 - 1.0)), "ms"))
}
fn vernier() -> Dialed {
    Dialed::new(dial::VERNIER, (0.5, 0.0), 0, "Fine", |v| (signed(((v - 0.5) * 2000.0).round() / 10.0), "cents"))
}

// ---- Span: two ends, each on its own

struct Span {
    low: Grip,
    high: Grip,
    ends: [Spring; 2],
    part: usize, // 0 is the lower one, 1 the higher one, 2 both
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
            // When both move, the span is kept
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

// ---- Depth: the value outside, how far it moves inside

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
        // The thin ring inside is the range it moves over. The thick spot is where it is now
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

// ---- Endless: goes round and round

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
        // The marks turn with the ring, and only the ones that reach the top grow thick and long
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
            // A finger that rests gives it no momentum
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

// ---- Nest: three values in one

struct Nest {
    grips: [Grip; 3],
    ends: [Spring; 3],
    thick: [Spring; 3],
    part: usize,
    shown: f32, // seconds left to show the value of the ring that was touched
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

// ---- Threshold: the thickness is the share of time that the sound was above that level

const LEVELS: usize = 60;

struct Threshold {
    grip: Grip,
    end: Spring,
    seen: [f32; LEVELS], // how long the sound was at each 1 dB (old time is forgotten)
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

