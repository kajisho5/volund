//! A full set of parts. All of them are made only of how thick, how long and how bent "one line" is

pub mod change;
pub mod ear;
pub mod field;
pub mod fire;
pub mod form;
pub mod grain;
pub mod graph;
pub mod knob;
pub mod light;
pub mod list;
pub mod meter;
pub mod more;
pub mod nature;
pub mod own;
pub mod pick;
pub mod plot;
pub mod press;
pub mod show;
pub mod slide;
pub mod solid;
pub mod switch;
pub mod tell;
pub mod water;
pub mod write;

use crate::view::line::{Area, Point, at};
use crate::view::piece::{Key, Phase, Piece, Touch};
use crate::view::sheet::{GROUND, INK, Shade, Sheet};

/// One part on the list. The words are in English and Japanese
pub struct Entry {
    pub name: [&'static str; 2],
    pub say: [&'static str; 2],
    pub make: fn() -> Box<dyn Piece>,
}

/// One group
pub struct Group {
    pub name: [&'static str; 2],
    pub entries: &'static [Entry],
}

/// All the groups
pub const ALL: &[Group] = &[
    Group { name: ["Choosers", "選ぶ"], entries: pick::ALL },
    Group { name: ["Knobs", "つまみ"], entries: knob::ALL },
    Group { name: ["Sliders", "スライダー"], entries: slide::ALL },
    Group { name: ["Buttons", "ボタン"], entries: press::ALL },
    Group { name: ["Switches", "切り替え"], entries: switch::ALL },
    Group { name: ["Numbers and words", "数と文字"], entries: write::ALL },
    Group { name: ["Lists and menus", "一覧とメニュー"], entries: list::ALL },
    Group { name: ["Meters", "メーター"], entries: meter::ALL },
    Group { name: ["More", "もっと"], entries: more::ENTRIES },
    Group { name: ["Before and after", "前と後"], entries: change::CHANGE },
    Group { name: ["Graphs", "グラフ"], entries: show::GRAPH },
    Group { name: ["Solids", "立体"], entries: show::SOLID },
    Group { name: ["Water, fire and light", "水・火・光"], entries: show::NATURE },
    Group { name: ["Draw it", "描いて決める"], entries: plot::ALL },
    Group { name: ["Tell and arrange", "知らせる・組み立てる"], entries: tell::ALL },
    Group { name: ["Made for one synth", "1 台のための絵"], entries: show::OWN },
];

/// Size of a small part
pub const SMALL: (f32, f32) = (160.0, 150.0);
/// Width of a wide part
pub const LARGE: f32 = 344.0;

/// One value from 0 to 1, and the hand that holds it
#[derive(Clone, Copy, Debug)]
pub struct Grip {
    pub value: f32,
    pub usual: f32,
    /// The last place, while it is held
    last: Option<Point>,
}

impl Grip {
    pub const fn new(usual: f32) -> Self {
        Grip { value: usual, usual, last: None }
    }
    pub fn held(&self) -> bool {
        self.last.is_some()
    }
    pub fn changed(&self) -> bool {
        (self.value - self.usual).abs() > 1.0e-4
    }
    pub fn reset(&mut self) {
        self.value = self.usual;
    }
    pub fn set(&mut self, value: f32) {
        self.value = value.clamp(0.0, 1.0);
    }
    pub fn add(&mut self, by: f32) {
        self.set(self.value + by);
    }

    /// Moving `long` pixels along `way` goes from end to end. Fine (Shift) is an eighth of that. Two presses in a row go back to the default
    pub fn drag(&mut self, touch: &Touch, way: Point, long: f32) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => self.last = Some(touch.at),
            Phase::Move => {
                let Some(last) = self.last.replace(touch.at) else {
                    self.last = None;
                    return;
                };
                let moved = (touch.at.x - last.x) * way.x + (touch.at.y - last.y) * way.y;
                self.add(moved / long * if touch.fine { 0.125 } else { 1.0 });
            }
            Phase::Up | Phase::Leave => self.last = None,
            Phase::Wheel => self.add((touch.turn.x - touch.turn.y) * if touch.fine { 0.002 } else { 0.01 }),
            Phase::Over => {}
        }
    }

    /// Arrows move 1 % (0.1 % with Shift), Home and End go to the ends, Delete to the default
    pub fn key(&mut self, key: Key, fine: bool) -> bool {
        let step = if fine { 0.001 } else { 0.01 };
        match key {
            Key::Left | Key::Down => self.add(-step),
            Key::Right | Key::Up => self.add(step),
            Key::Home => self.set(0.0),
            Key::End => self.set(1.0),
            Key::Delete | Key::Backspace => self.reset(),
            _ => return false,
        }
        true
    }
}

/// Turns 0 to 1 into 20 Hz to 20 kHz
pub fn hertz(value: f32) -> f32 {
    20.0 * 1000.0_f32.powf(value)
}

/// Evens out the digits. No decimals from 100 up, 1 from 10 up, 2 below that
pub fn digits(v: f32) -> String {
    let size = v.abs();
    let text = format!("{:.*}", if size >= 99.95 { 0 } else if size >= 9.995 { 1 } else { 2 }, v);
    if text.trim_matches(|c| "-0.".contains(c)).is_empty() { text.trim_start_matches('-').into() } else { text }
}

/// Turns a frequency into a number and a unit
pub fn hertz_text(hz: f32) -> (String, &'static str) {
    if hz >= 999.5 { (digits(hz / 1000.0), "kHz") } else { (digits(hz), "Hz") }
}

/// A place that acts when you press it and let go on the same spot
#[derive(Clone, Copy, Debug)]
pub struct Push {
    pub area: Area,
    pub down: bool,
}

impl Push {
    pub const fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Push { area: Area { x0, y0, x1, y1 }, down: false }
    }
    pub fn mid(&self) -> Point {
        at((self.area.x0 + self.area.x1) * 0.5, (self.area.y0 + self.area.y1) * 0.5)
    }
    /// true if letting go settled it. Moving outside while pressed calls it off
    pub fn touch(&mut self, touch: &Touch) -> bool {
        let on = self.area.grown(6.0).has(touch.at);
        match touch.phase {
            Phase::Down => self.down = on,
            Phase::Move => self.down &= self.area.grown(24.0).has(touch.at),
            Phase::Up => return std::mem::take(&mut self.down) && self.area.grown(24.0).has(touch.at),
            Phase::Leave => self.down = false,
            _ => {}
        }
        false
    }
}

/// Whether this is a key that accepts
pub fn enters(key: Key) -> bool {
    matches!(key, Key::Enter | Key::Char(' '))
}

/// Paints the area `ink` black, and turns only the drawing on top of it into the ground color
pub fn poured(to: &mut Sheet, ink: Area, draw: impl Fn(&mut Sheet, Shade)) {
    draw(to, INK);
    if ink.x1 - ink.x0 > 0.3 && ink.y1 - ink.y0 > 0.3 {
        to.block(ink, INK);
        to.within(ink, |to| draw(to, GROUND));
    }
}

/// A place on the edge of a rectangle, measured clockwise from the middle of the top (0 to 1 is one turn)
pub fn rim(area: Area, from: f32, to: f32) -> Vec<Point> {
    let (w, h) = (area.x1 - area.x0, area.y1 - area.y0);
    let long = 2.0 * (w + h);
    let corners = [w * 0.5, w * 0.5 + h, w * 1.5 + h, w * 1.5 + 2.0 * h].map(|s| s / long);
    let on = |s: f32| {
        let s = s.rem_euclid(1.0) * long;
        if s < w * 0.5 {
            at(area.x0 + w * 0.5 + s, area.y0)
        } else if s < w * 0.5 + h {
            at(area.x1, area.y0 + s - w * 0.5)
        } else if s < w * 1.5 + h {
            at(area.x1 - (s - w * 0.5 - h), area.y1)
        } else if s < w * 1.5 + 2.0 * h {
            at(area.x0, area.y1 - (s - w * 1.5 - h))
        } else {
            at(area.x0 + s - w * 1.5 - 2.0 * h, area.y0)
        }
    };
    let mut points = vec![on(from)];
    let mut turn = from.floor();
    while turn < to {
        points.extend(corners.iter().map(|c| turn + c).filter(|&s| s > from && s < to).map(on));
        turn += 1.0;
    }
    points.push(on(to));
    points
}
