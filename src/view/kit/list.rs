//! Lists and menus. The mark for the choice is always the same bold line

use super::{Entry, LARGE, Push, enters};
use crate::view::Type;
use crate::view::line::{Area, Point, at};
use crate::view::motion::{Pose, Spring, ease, mix, span};
use crate::view::piece::{Key, Phase, Piece, Touch, around, far, turn_of};
use crate::view::sheet::{FAINT, GROUND, HINT, INK, MARKS, NAME, SOFT, Sheet, Side, UNIT, wide};

pub const ALL: &[Entry] = &[
    Entry { name: ["Dropdown", "開いて選ぶ"], say: ["The line drops and the names unroll", "線が降りて、名前が並ぶ"], make: || Box::new(Dropdown::new()) },
    Entry { name: ["Wheel picker", "回して選ぶ"], say: ["Spin the drum. The middle one is chosen", "回して、まんなかに来たもの"], make: || Box::new(Drum::new()) },
    Entry { name: ["Around", "まわりに出す"], say: ["Hold, lean towards one, let go", "押したまま傾けて、離す"], make: || Box::new(Around::new()) },
    Entry { name: ["Context menu", "その場のメニュー"], say: ["Tap anywhere. It opens from your finger", "押した所から開く"], make: || Box::new(Context::new()) },
    Entry { name: ["Presets", "音色送り"], say: ["Step through sounds. Star the good ones", "前後に送る。気に入ったら星"], make: || Box::new(Presets::new()) },
    Entry { name: ["Browser", "音色の一覧"], say: ["Flick to scroll. The end stretches", "はじくと流れ、端では伸びる"], make: || Box::new(Browser::new()) },
    Entry { name: ["Folders", "フォルダ"], say: ["Branches grow and fold away", "枝が伸びて、たたまれる"], make: || Box::new(Tree::new()) },
    Entry { name: ["Table", "表"], say: ["Tap a heading and the rows fly into order", "見出しを押すと、行が並び替わる"], make: || Box::new(Table::new()) },
    Entry { name: ["Tabs", "タブ"], say: ["The page slides the way you went", "行った向きに、中身が滑る"], make: || Box::new(Tabs::new()) },
    Entry { name: ["Signal chain", "音の道"], say: ["Drag a block. The wire makes room", "引いて並べ替え。線が道を空ける"], make: || Box::new(Chain::new()) },
    Entry { name: ["Filters", "しぼりこみ"], say: ["Switch words on. The count rolls", "言葉を入り切り。数が変わる"], make: || Box::new(Filters::new()) },
];

const BOLD: f32 = 4.0;

/// Whether the row that was pressed stays the same until it is let go
fn row(touch: &Touch, from: f32, high: f32, count: usize) -> Option<usize> {
    let of = |p: Point| ((p.y - from) / high).floor();
    (of(touch.at) == of(touch.from) && (0.0..count as f32).contains(&of(touch.at))).then(|| of(touch.at) as usize)
}

// ---- Dropdown

struct Dropdown {
    open: bool,
    index: usize,
    over: usize,
    way: Spring,
    mark: Spring,
}

const SHAPES: [&str; 5] = ["Sine", "Triangle", "Saw", "Square", "Noise"];

impl Dropdown {
    fn new() -> Self {
        Dropdown { open: false, index: 0, over: 0, way: Spring::new(0.0), mark: Spring::new(0.0) }
    }
}

impl Piece for Dropdown {
    fn size(&self) -> (f32, f32) {
        (160.0, 190.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let t = self.way.at;
        to.text(SHAPES[self.index], at(16.0, 32.0), NAME, INK, Side::Left);
        // The arrow points up once it is open
        let (y, d) = (27.0, 3.2 * (1.0 - 2.0 * t));
        to.path([at(130.0, y - d), at(136.0, y + d), at(142.0, y - d)], 1.8, INK);
        let bottom = 42.0 + 140.0 * t;
        to.line(at(16.0, 42.0), at(144.0, 42.0), 1.2, FAINT);
        to.within(Area { x0: 0.0, y0: 44.0, x1: 160.0, y1: bottom.max(44.0) }, |to| {
            for (i, name) in SHAPES.into_iter().enumerate() {
                let come = span(t, 0.12 * i as f32, 0.4 + 0.12 * i as f32);
                let on = (1.0 - (self.mark.at - i as f32).abs()).clamp(0.0, 1.0);
                to.text(name, at(16.0 + 14.0 * on, 67.0 + 26.0 * i as f32 - 10.0 * (1.0 - ease(come))), NAME, INK.times((0.6 + 0.4 * on) * come), Side::Left);
            }
            let y = 62.0 + 26.0 * self.mark.at;
            to.line(at(16.0, y - 8.0), at(16.0, y + 8.0), BOLD, INK.times(span(t, 0.4, 0.8)));
        });
        // The bold line below is as wide as the name when closed, and as wide as the list when open
        let long = mix(wide(SHAPES[self.index], NAME), 128.0, t.clamp(0.0, 1.0));
        to.line(at(16.0, bottom), at(16.0 + long, bottom), BOLD, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.way.go(f32::from(self.open), 0.05, 0.002, seconds);
        self.mark.go(self.over as f32, 0.03, 0.004, seconds) || a
    }
    fn touch(&mut self, touch: &Touch) {
        let hit = row(touch, 49.0, 26.0, 5).filter(|_| self.open);
        match touch.phase {
            Phase::Over | Phase::Down => self.over = hit.unwrap_or(self.over),
            Phase::Up => {
                if let Some(i) = hit {
                    (self.index, self.over, self.open) = (i, i, false);
                } else {
                    self.open = !self.open && touch.at.y < 50.0;
                    self.over = self.index;
                }
            }
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            _ if enters(key) => {
                self.open ^= true;
                self.index = self.over;
            }
            Key::Escape if self.open => (self.open, self.over) = (false, self.index),
            Key::Up => self.over = self.over.saturating_sub(1),
            Key::Down => self.over = (self.over + 1).min(4),
            _ => return false,
        }
        if !self.open {
            self.index = self.over;
        }
        true
    }
    fn changed(&self) -> bool {
        self.index != 0 || self.open
    }
    fn reset(&mut self) {
        (self.index, self.over, self.open) = (0, 0, false);
    }
    fn says(&self) -> String {
        SHAPES[self.index].into()
    }
}

// ---- Wheel picker

struct Drum {
    at: Spring,
    last: Option<f32>,
    goal: Option<f32>,
}

const ROOMS: [&str; 9] = ["Booth", "Studio", "Club", "Church", "Hall", "Plate", "Spring", "Cave", "Canyon"];

impl Drum {
    fn new() -> Self {
        Drum { at: Spring::new(4.0), last: None, goal: Some(4.0) }
    }
    fn index(&self) -> usize {
        self.goal.unwrap_or(self.at.at).round().clamp(0.0, 8.0) as usize
    }
}

impl Piece for Drum {
    fn size(&self) -> (f32, f32) {
        (160.0, 150.0)
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, name) in ROOMS.into_iter().enumerate() {
            let a = (i as f32 - self.at.at) * 0.5;
            if a.abs() < 1.5 {
                // Names wound around a drum. Smaller and lighter toward the back
                let near = a.cos();
                let size = 21.0 * (0.45 + 0.55 * near);
                to.text(name, at(80.0, 75.0 + 60.0 * a.sin() + size * 0.34), Type { size, weight: mix(440.0, 560.0, near), gap: 0.0 }, INK.times(near * near * near), Side::Middle);
            }
        }
        let half = wide(ROOMS[self.index()], Type { size: 21.0, ..NAME }) * 0.5 + 6.0;
        for x in [80.0 - half - 12.0, 80.0 + half + 2.0] {
            // While it runs, the mark for the choice is lighter
            let still = 1.0 - ((self.at.at - self.at.at.round()).abs() * 2.0 + self.at.speed.abs() * 0.1).min(1.0);
            to.line(at(x, 75.0), at(x + 10.0, 75.0), BOLD, INK.times(still));
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        if self.last.is_some() {
            self.at.speed *= (-seconds / 0.06).exp();
            return true;
        }
        if let Some(goal) = self.goal {
            return self.at.go(goal, 0.06, 0.002, seconds);
        }
        self.at.at += self.at.speed * seconds;
        self.at.speed *= (-seconds / 0.35).exp();
        if self.at.speed.abs() < 2.5 || !(-0.4..=8.4).contains(&self.at.at) {
            self.goal = Some((self.at.at + self.at.speed * 0.08).round().clamp(0.0, 8.0));
        }
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => (self.last, self.goal, self.at.speed) = (Some(touch.at.y), None, 0.0),
            Phase::Move => {
                if let Some(last) = self.last.replace(touch.at.y) {
                    let by = (last - touch.at.y) / 30.0;
                    let edge = if (0.0..=8.0).contains(&self.at.at) { 1.0 } else { 0.35 };
                    self.at.at += by * edge;
                    self.at.speed = mix(self.at.speed, by * 60.0, 0.4).clamp(-40.0, 40.0);
                }
            }
            Phase::Up if far(touch.at, touch.from) < 3.0 => {
                // If it was only pressed, go to the name that was pressed
                self.goal = Some((self.at.at + ((touch.at.y - 75.0) / 60.0).clamp(-1.0, 1.0).asin() / 0.5).round().clamp(0.0, 8.0));
                self.last = None;
            }
            Phase::Up | Phase::Leave => self.last = None,
            Phase::Wheel => self.goal = Some((self.index() as f32 + touch.turn.y.signum()).clamp(0.0, 8.0)),
            Phase::Over => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.goal = Some(match key {
            Key::Up | Key::Left => self.index().saturating_sub(1),
            Key::Down | Key::Right => (self.index() + 1).min(8),
            Key::Home => 0,
            Key::End => 8,
            _ => return false,
        } as f32);
        true
    }
    fn changed(&self) -> bool {
        self.index() != 4
    }
    fn reset(&mut self) {
        (self.goal, self.last) = (Some(4.0), None);
    }
    fn says(&self) -> String {
        ROOMS[self.index()].into()
    }
}

// ---- Around

struct Around {
    chosen: usize,
    lean: Option<usize>,
    held: bool,
    open: Spring,
    grow: [Spring; 5],
}

const TOOLS: [&str; 5] = ["Draw", "Cut", "Glue", "Mute", "Erase"];

impl Around {
    fn new() -> Self {
        Around { chosen: 0, lean: None, held: false, open: Spring::new(0.0), grow: [Spring::new(0.0); 5] }
    }
}

impl Piece for Around {
    fn size(&self) -> (f32, f32) {
        (160.0, 150.0)
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        let (mid, t) = (at(80.0, 75.0), self.open.at.clamp(0.0, 1.2));
        for i in 0..5 {
            let (turn, g) = (i as f32 / 5.0, self.grow[i].at);
            let r = 28.0 + 4.0 * t;
            to.arc(mid, r + g * 3.0, turn - 0.1 * t + 0.008, turn + 0.1 * t - 0.008, mix(1.6, 9.0, g), INK.times(t));
            let p = around(mid, 54.0 * mix(0.75, 1.0, t) + 3.0 * g, turn);
            to.text(TOOLS[i], at(p.x, p.y + 5.0), Type { weight: mix(480.0, 580.0, g), ..NAME }, INK.times(t * (0.6 + 0.4 * g)), Side::Middle);
        }
        let name = TOOLS[self.lean.unwrap_or(self.chosen)];
        to.text(name, at(80.0, 80.0), NAME, INK, Side::Middle);
        to.arc(mid, 28.0, 0.0, 1.0, 1.2, FAINT.times(1.0 - t));
    }
    fn step(&mut self, seconds: f32) -> bool {
        let mut moving = self.open.swing(f32::from(self.held), 3.6, 0.1, 0.004, seconds);
        for i in 0..5 {
            moving |= self.grow[i].go(f32::from(self.held && self.lean == Some(i)), 0.03, 0.004, seconds);
        }
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down | Phase::Move => {
                self.held = true;
                let mid = at(80.0, 75.0);
                self.lean = (far(touch.at, mid) > 18.0).then(|| (turn_of(mid, touch.at) * 5.0 + 0.5) as usize % 5);
            }
            Phase::Up => {
                self.chosen = self.lean.take().unwrap_or(self.chosen);
                self.held = false;
            }
            Phase::Leave => (self.lean, self.held) = (None, false),
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.chosen = match key {
            Key::Left | Key::Up => (self.chosen + 4) % 5,
            Key::Right | Key::Down => (self.chosen + 1) % 5,
            _ => return false,
        };
        true
    }
    fn changed(&self) -> bool {
        self.chosen != 0
    }
    fn reset(&mut self) {
        (self.chosen, self.lean, self.held) = (0, None, false);
    }
    fn says(&self) -> String {
        TOOLS[self.chosen].into()
    }
}

// ---- Context menu

struct Context {
    from: Point,
    open: bool,
    way: Spring,
    over: Option<usize>,
    mark: Spring,
    did: Option<usize>,
}

const ACTS: [(&str, &str); 5] = [("Copy value", "C"), ("Paste value", "V"), ("Set to default", ""), ("Learn MIDI", "L"), ("Show in lane", "")];
const MENU: (f32, f32) = (168.0, 142.0);

impl Context {
    fn new() -> Self {
        Context { from: at(172.0, 95.0), open: false, way: Spring::new(0.0), over: None, mark: Spring::new(0.0), did: None }
    }
    /// A place where it does not spill out of the window
    fn place(&self) -> Point {
        at(self.from.x.min(LARGE - MENU.0 - 6.0).max(6.0), self.from.y.min(190.0 - MENU.1 - 6.0).max(6.0))
    }
}

impl Piece for Context {
    fn size(&self) -> (f32, f32) {
        (LARGE, 190.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let t = self.way.at.clamp(0.0, 1.0);
        let say = self.did.map_or("Tap anywhere", |i| ACTS[i].0);
        to.text(say, at(LARGE * 0.5, 100.0), NAME, INK.times(1.0 - 0.75 * t), Side::Middle);
        if t < 0.01 {
            return;
        }
        let p = self.place();
        // Opens from where it was pressed, first across, then down
        let (across, down) = (ease(span(t, 0.0, 0.55)), ease(span(t, 0.25, 1.0)));
        let area = Area {
            x0: mix(self.from.x, p.x, across),
            x1: mix(self.from.x, p.x + MENU.0, across),
            y0: mix(self.from.y, p.y, down) - 2.0 * (1.0 - down),
            y1: mix(self.from.y, p.y + MENU.1, down) + 2.0 * (1.0 - down),
        };
        to.block(area, if down > 0.02 { GROUND } else { INK });
        to.frame(area, mix(4.0, 1.4, down), INK);
        to.within(area, |to| {
            if self.over.is_some() {
                let y = p.y + 20.0 + 25.5 * self.mark.at;
                to.line(at(p.x + 8.0, y - 8.0), at(p.x + 8.0, y + 8.0), BOLD, INK);
            }
            for (i, (name, key)) in ACTS.into_iter().enumerate() {
                let y = p.y + 25.0 + 25.5 * i as f32;
                let on = self.over == Some(i);
                to.text(name, at(p.x + 18.0, y), NAME, INK.times(if on { 1.0 } else { 0.8 } * span(t, 0.4 + 0.08 * i as f32, 0.6 + 0.08 * i as f32)), Side::Left);
                to.text(key, at(p.x + MENU.0 - 14.0, y), UNIT, SOFT.times(span(t, 0.6, 1.0)), Side::Right);
            }
        });
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.way.go(f32::from(self.open), 0.055, 0.003, seconds);
        self.mark.go(self.over.unwrap_or(0) as f32, 0.025, 0.004, seconds) || a
    }
    fn touch(&mut self, touch: &Touch) {
        let p = self.place();
        let inside = Area { x0: p.x, x1: p.x + MENU.0, y0: p.y, y1: p.y + MENU.1 }.has(touch.at);
        let hit = (self.open && inside).then(|| (((touch.at.y - p.y - 7.0) / 25.5).max(0.0) as usize).min(4));
        match touch.phase {
            Phase::Over | Phase::Down => {
                if hit.is_some() && self.over.is_none() {
                    self.mark = Spring::new(hit.unwrap_or(0) as f32);
                }
                self.over = hit;
            }
            Phase::Up => {
                if let Some(i) = hit {
                    (self.did, self.open) = (Some(i), false);
                } else if self.open {
                    self.open = false;
                } else {
                    (self.from, self.open, self.over) = (touch.at, true, None);
                }
            }
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            _ if enters(key) && self.open => {
                self.did = self.over.or(self.did);
                self.open = false;
            }
            _ if enters(key) => (self.open, self.over) = (true, Some(0)),
            Key::Escape if self.open => self.open = false,
            Key::Up if self.open => self.over = Some(self.over.unwrap_or(0).saturating_sub(1)),
            Key::Down if self.open => self.over = Some((self.over.map_or(0, |i| i + 1)).min(4)),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.did.is_some() || self.open
    }
    fn reset(&mut self) {
        (self.did, self.open, self.over) = (None, false, None);
    }
    fn says(&self) -> String {
        self.did.map_or("Nothing chosen", |i| ACTS[i].0).into()
    }
}

// ---- Presets

struct Presets {
    index: usize,
    shift: Spring,
    keys: [Push; 3], // previous, next, star
    stars: [bool; 8],
    fill: Spring,
}

const NAMES: [&str; 8] = ["Init", "Warm bus", "Tape at midnight", "Glass room", "Heavy hands", "Dub plate", "Vocal air", "Broken radio"];

impl Presets {
    fn new() -> Self {
        Presets { index: 1, shift: Spring::new(0.0), keys: [Push::new(6.0, 10.0, 52.0, 58.0), Push::new(246.0, 10.0, 292.0, 58.0), Push::new(294.0, 10.0, 340.0, 58.0)], stars: [false; 8], fill: Spring::new(0.0) }
    }
    fn go(&mut self, by: i32) {
        self.index = (self.index as i32 + by).rem_euclid(8) as usize;
        self.shift = Spring::new(by.signum() as f32);
    }
}

fn star(mid: Point, r: f32) -> impl Iterator<Item = Point> {
    (0..10).map(move |i| around(mid, if i % 2 == 0 { r } else { r * 0.44 }, i as f32 / 10.0))
}

impl Piece for Presets {
    fn size(&self) -> (f32, f32) {
        (LARGE, 78.0)
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, way) in [(0, -1.0), (1, 1.0)] {
            let mid = self.keys[i].mid();
            let push = if self.keys[i].down { 3.0 * way } else { 0.0 } + 5.0 * way * (self.shift.at * way).max(0.0);
            to.path([at(mid.x - 3.5 * way + push, mid.y - 7.0), at(mid.x + 3.5 * way + push, mid.y), at(mid.x - 3.5 * way + push, mid.y + 7.0)], 2.4, INK);
        }
        to.within(Area { x0: 54.0, y0: 8.0, x1: 246.0, y1: 58.0 }, |to| {
            let s = self.shift.at;
            let old = (self.index as i32 - s.signum() as i32).rem_euclid(8) as usize;
            for (i, x) in [(self.index, s), (old, s - s.signum())] {
                if x.abs() < 0.99 {
                    to.fitted(NAMES[i], at(150.0 + 110.0 * x, 40.0), Type { size: 18.0, weight: 520.0, gap: -0.1 }, INK.times(1.0 - x.abs()), Side::Middle, 180.0);
                }
            }
        });
        let mid = self.keys[2].mid();
        let f = self.fill.at;
        to.fill(star(mid, 10.5), INK);
        if f < 0.98 {
            to.fill(star(at(mid.x, mid.y), 7.6 * (1.0 - f.max(0.0))), GROUND);
        }
        // Where this one is among all of them
        let one = (LARGE - 32.0) / 8.0;
        to.line(at(16.0, 66.0), at(LARGE - 16.0, 66.0), 1.2, FAINT);
        let x = 16.0 + one * (self.index as f32 - self.shift.at).clamp(0.0, 7.0);
        to.line(at(x, 66.0), at(x + one, 66.0), BOLD, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let a = self.shift.go(0.0, 0.04, 0.003, seconds);
        self.fill.swing(f32::from(self.stars[self.index]), 3.4, 0.09, 0.004, seconds) || a
    }
    fn touch(&mut self, touch: &Touch) {
        for i in 0..3 {
            if self.keys[i].touch(touch) {
                match i {
                    0 => self.go(-1),
                    1 => self.go(1),
                    _ => self.stars[self.index] ^= true,
                }
            }
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left | Key::Up => self.go(-1),
            Key::Right | Key::Down => self.go(1),
            _ if enters(key) => self.stars[self.index] ^= true,
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.index != 1 || self.stars != [false; 8]
    }
    fn reset(&mut self) {
        (self.index, self.stars) = (1, [false; 8]);
    }
    fn says(&self) -> String {
        format!("{}{}", NAMES[self.index], if self.stars[self.index] { ", starred" } else { "" })
    }
}

// ---- Browser

const KINDS: [&str; 4] = ["All", "Drums", "Voice", "Space"];
const SOUNDS: [(&str, usize); 18] = [
    ("Air shelf", 2), ("Bass glue", 1), ("Big wood", 3), ("Broken radio", 2), ("Church stone", 3), ("Close kick", 1), ("Drum bus", 1), ("Dub plate", 3), ("Glass room", 3),
    ("Hat polish", 1), ("Heavy hands", 1), ("Night talk", 2), ("Parallel punch", 1), ("Plate long", 3), ("Snare crack", 1), ("Tape at midnight", 2), ("Vocal air", 2), ("Whisper", 2),
];

struct Browser {
    kind: usize,
    chosen: usize,
    stars: [bool; 18],
    scroll: Spring,
    last: Option<f32>,
    moved: bool,
    line: Pose,
    mark: Spring,
    show: Spring, // the scroll bar
}

const ROW: f32 = 27.0;
const VIEW: Area = Area { x0: 0.0, y0: 46.0, x1: LARGE, y1: 206.0 };

impl Browser {
    fn new() -> Self {
        Browser { kind: 0, chosen: 3, stars: std::array::from_fn(|i| i == 7), scroll: Spring::new(0.0), last: None, moved: false, line: Pose::at((16.0, 32.0)), mark: Spring::new(3.0), show: Spring::new(0.0) }
    }
    fn rows(&self) -> Vec<usize> {
        (0..18).filter(|&i| self.kind == 0 || SOUNDS[i].1 == self.kind).collect()
    }
    fn most(&self) -> f32 {
        (self.rows().len() as f32 * ROW + 8.0 - (VIEW.y1 - VIEW.y0)).max(0.0)
    }
    fn kind(&mut self, kind: usize) {
        self.kind = kind;
        self.scroll = Spring::new(0.0);
        if let Some(i) = self.rows().iter().position(|&i| i == self.chosen) {
            self.mark = Spring::new(i as f32);
        }
    }
}

impl Piece for Browser {
    fn size(&self) -> (f32, f32) {
        (LARGE, 214.0)
    }
    fn grabs(&self, at: Point) -> bool {
        VIEW.has(at)
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, kind) in KINDS.into_iter().enumerate() {
            to.text(kind, at(16.0 + 72.0 * i as f32, 27.0), NAME, INK.times(if i == self.kind { 1.0 } else { 0.6 }), Side::Left);
        }
        to.line(at(16.0, 40.0), at(LARGE - 16.0, 40.0), 1.2, FAINT);
        let (a, b) = self.line.ends();
        to.line(at(a, 40.0), at(b, 40.0), BOLD, INK);
        let rows = self.rows();
        // Pulled past the end, the space between the rows stretches
        let over = (-self.scroll.at).max(0.0) - (self.scroll.at - self.most()).max(0.0);
        let stretch = 1.0 + over.abs() * 0.0035;
        to.within(VIEW, |to| {
            let place = |n: f32| if over >= 0.0 { VIEW.y0 + 20.0 + n * ROW * stretch - self.scroll.at.max(0.0) } else { VIEW.y1 - 12.0 - (rows.len() as f32 - 1.0 - n) * ROW * stretch - (self.most() - self.scroll.at).max(0.0) };
            for (n, &i) in rows.iter().enumerate() {
                let y = place(n as f32);
                if y > VIEW.y0 - 8.0 && y < VIEW.y1 + 20.0 {
                    let on = if i == self.chosen { (1.0 - (self.mark.at - n as f32).abs()).clamp(0.0, 1.0) } else { 0.0 };
                    to.text(SOUNDS[i].0, at(28.0, y), NAME, INK.times(0.75 + 0.25 * on), Side::Left);
                    let p = at(LARGE - 32.0, y - 5.0);
                    to.fill(star(p, 7.5), if self.stars[i] { INK } else { INK.times(0.22) });
                }
            }
            if rows.contains(&self.chosen) {
                let y = place(self.mark.at) - 5.0;
                let long = 8.0 + (self.mark.speed.abs() * 0.6).min(12.0);
                to.line(at(17.0, y - long), at(17.0, y + long), BOLD, INK);
            }
        });
        let (all, high) = (self.most() + VIEW.y1 - VIEW.y0, VIEW.y1 - VIEW.y0 - 8.0);
        if self.most() > 0.0 {
            let long = high * (VIEW.y1 - VIEW.y0) / all / (1.0 + over.abs() * 0.02);
            let y = VIEW.y0 + 4.0 + (high - long) * (self.scroll.at / self.most()).clamp(0.0, 1.0);
            to.line(at(LARGE - 9.0, y), at(LARGE - 9.0, y + long), mix(1.4, 4.0, self.show.at), INK.times(mix(0.4, 1.0, self.show.at)));
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let x = 16.0 + 72.0 * self.kind as f32;
        let mut moving = self.line.step((x, x + wide(KINDS[self.kind], NAME)), seconds);
        if let Some(i) = self.rows().iter().position(|&i| i == self.chosen) {
            moving |= self.mark.go(i as f32, 0.035, 0.004, seconds);
        }
        let running = self.last.is_some() || self.scroll.speed.abs() > 8.0;
        moving |= self.show.go(f32::from(running), if running { 0.03 } else { 0.12 }, 0.004, seconds);
        if self.last.is_some() {
            self.scroll.speed *= (-seconds / 0.06).exp();
            return true;
        }
        let most = self.most();
        let inside = self.scroll.at.clamp(0.0, most);
        if self.scroll.at != inside {
            return self.scroll.go(inside, 0.075, 0.05, seconds) || moving;
        }
        if self.scroll.speed.abs() > 4.0 {
            self.scroll.at += self.scroll.speed * seconds;
            self.scroll.speed *= (-seconds / 0.42).exp();
            return true;
        }
        self.scroll.speed = 0.0;
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => {
                self.moved = self.scroll.speed.abs() > 40.0;
                if VIEW.has(touch.at) {
                    (self.last, self.scroll.speed) = (Some(touch.at.y), 0.0);
                }
            }
            Phase::Move => {
                if let Some(last) = self.last {
                    self.moved |= (touch.at.y - touch.from.y).abs() > 6.0;
                    if self.moved {
                        self.last = Some(touch.at.y);
                        let by = last - touch.at.y;
                        let out = !(0.0..=self.most()).contains(&self.scroll.at);
                        self.scroll.at += by * if out { 0.4 } else { 1.0 };
                        self.scroll.speed = mix(self.scroll.speed, by * 60.0, 0.4);
                    }
                }
            }
            Phase::Up => {
                let held = self.last.take().is_some();
                if !held && touch.at.y < VIEW.y0 {
                    self.kind((((touch.at.x - 6.0) / 72.0).max(0.0) as usize).min(3));
                } else if held && !self.moved {
                    let n = ((touch.at.y - VIEW.y0 - 2.0 + self.scroll.at) / ROW) as usize;
                    if let Some(&i) = self.rows().get(n) {
                        if touch.at.x > LARGE - 56.0 { self.stars[i] ^= true } else { self.chosen = i }
                    }
                }
            }
            Phase::Leave => self.last = None,
            Phase::Wheel => {
                self.scroll.at = (self.scroll.at + touch.turn.y * 24.0).clamp(0.0, self.most());
                self.show = Spring::new(1.0);
            }
            Phase::Over => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        let rows = self.rows();
        let now = rows.iter().position(|&i| i == self.chosen);
        let next = match key {
            Key::Up => now.map_or(0, |n| n.saturating_sub(1)),
            Key::Down => now.map_or(0, |n| (n + 1).min(rows.len() - 1)),
            Key::Left => return { self.kind(self.kind.saturating_sub(1)); true },
            Key::Right => return { self.kind((self.kind + 1).min(3)); true },
            _ if enters(key) => return { self.stars[self.chosen] ^= true; true },
            _ => return false,
        };
        self.chosen = rows[next];
        // Scroll until the chosen row can be seen
        let y = next as f32 * ROW;
        self.scroll = Spring::new(self.scroll.at.clamp((y + ROW + 8.0 - (VIEW.y1 - VIEW.y0)).max(0.0), y.max(0.0)).clamp(0.0, self.most()));
        true
    }
    fn changed(&self) -> bool {
        self.kind != 0 || self.chosen != 3 || self.stars.iter().enumerate().any(|(i, &s)| s != (i == 7)) || self.scroll.at > 1.0
    }
    fn reset(&mut self) {
        *self = Browser { line: self.line, mark: self.mark, ..Browser::new() };
    }
    fn says(&self) -> String {
        SOUNDS[self.chosen].0.into()
    }
}

// ---- Folders

struct Node {
    name: &'static str,
    deep: usize,
    folder: bool,
}
const fn node(name: &'static str, deep: usize, folder: bool) -> Node {
    Node { name, deep, folder }
}
const NODES: [Node; 9] = [
    node("Studio", 0, true),
    node("Drums", 1, true),
    node("Kick in", 2, false),
    node("Snare top", 2, false),
    node("Voices", 1, true),
    node("Lead", 2, false),
    node("Double", 2, false),
    node("Live", 0, true),
    node("Front of house", 1, false),
];

struct Tree {
    open: [bool; 9],
    way: [Spring; 9],
    chosen: usize,
    mark: Spring,
}

impl Tree {
    fn new() -> Self {
        let open = [true, true, false, false, false, false, false, false, false];
        Tree { open, way: open.map(|o| Spring::new(f32::from(o))), chosen: 2, mark: Spring::new(2.0) }
    }
    /// How visible each row is. The product of how far its parents are open
    fn seen(&self) -> [f32; 9] {
        let mut seen = [1.0; 9];
        for i in 0..9 {
            let parent = (0..i).rev().find(|&j| NODES[j].deep < NODES[i].deep);
            seen[i] = parent.map_or(1.0, |p| seen[p] * self.way[p].at.clamp(0.0, 1.0));
        }
        seen
    }
    fn place(&self, i: usize) -> f32 {
        self.seen()[..i].iter().sum::<f32>()
    }
    fn shown(&self, i: usize) -> bool {
        let mut deep = NODES[i].deep;
        (0..i).rev().all(|j| if NODES[j].deep < deep { deep = NODES[j].deep; self.open[j] } else { true })
    }
    fn press(&mut self, i: usize) {
        if NODES[i].folder { self.open[i] ^= true } else { self.chosen = i }
    }
}

impl Piece for Tree {
    fn size(&self) -> (f32, f32) {
        (LARGE, 206.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let seen = self.seen();
        let mut y = 14.0;
        for (i, node) in NODES.iter().enumerate() {
            let high = 21.0 * seen[i];
            let (x, mid) = (20.0 + 24.0 * node.deep as f32, y + high * 0.5);
            if seen[i] > 0.02 {
                to.within(Area { x0: 0.0, y0: y, x1: LARGE, y1: y + high }, |to| {
                    if node.folder {
                        // Points right when closed, down when open
                        let turn = 0.25 + 0.25 * self.way[i].at;
                        let p = |a: f32| around(at(x + 4.0, mid), 5.4, turn + a);
                        to.path([p(-0.33), p(0.0), p(0.33)], 2.0, INK);
                    } else {
                        to.line(at(x, mid), at(x + 8.0, mid), 1.4, FAINT);
                    }
                    let on = if i == self.chosen { 1.0 } else { 0.0 };
                    to.text(node.name, at(x + 18.0, mid + 5.0), NAME, INK.times((if node.folder { 1.0 } else { 0.7 + 0.3 * on }) * seen[i]), Side::Left);
                });
            }
            // The branch: from the parent to its last child
            if node.folder {
                let inside: f32 = (i + 1..9).take_while(|&j| NODES[j].deep > node.deep).map(|j| 21.0 * seen[j]).sum();
                if inside > 2.0 {
                    to.line(at(x + 4.0, y + high - 1.0), at(x + 4.0, y + high + inside - 8.0), 1.2, FAINT);
                }
            }
            y += high;
        }
        if seen[self.chosen] > 0.3 {
            let mid = 14.0 + 21.0 * self.mark.at + 10.5;
            to.line(at(LARGE - 40.0, mid), at(LARGE - 16.0, mid), BOLD, INK.times(seen[self.chosen]));
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let moving = (0..9).fold(false, |moving, i| self.way[i].go(f32::from(self.open[i]), 0.05, 0.003, seconds) | moving);
        self.mark.go(self.place(self.chosen), 0.03, 0.004, seconds) || moving
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up {
            let want = (touch.at.y - 14.0) / 21.0;
            if let Some(i) = (0..9).find(|&i| self.shown(i) && (self.place(i)..self.place(i) + 1.0).contains(&want)) {
                self.press(i);
            }
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        let files: Vec<usize> = (0..9).filter(|&i| !NODES[i].folder && self.shown(i)).collect();
        let now = files.iter().position(|&i| i == self.chosen);
        match key {
            Key::Up => self.chosen = files.get(now.unwrap_or(1).saturating_sub(1)).copied().unwrap_or(self.chosen),
            Key::Down => self.chosen = files.get(now.map_or(0, |n| n + 1)).copied().unwrap_or(self.chosen),
            _ if enters(key) => {
                if let Some(p) = (0..self.chosen).rev().find(|&j| NODES[j].deep < NODES[self.chosen].deep) {
                    self.open[p] ^= true;
                }
            }
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.open != Tree::new().open || self.chosen != 2
    }
    fn reset(&mut self) {
        (self.open, self.chosen) = (Tree::new().open, 2);
    }
    fn says(&self) -> String {
        NODES[self.chosen].name.into()
    }
}

// ---- Table

const TRACKS: [(&str, i32, &str); 6] = [("Night drive", 118, "Am"), ("Paper planes", 96, "F"), ("Low tide", 72, "Dm"), ("Copper wire", 128, "G"), ("Slow glass", 84, "Bb"), ("Red clock", 140, "E")];

struct Table {
    by: usize,
    back: bool,
    places: [Spring; 6],
    line: Pose,
    arrow: Spring,
    chosen: usize,
}

const HEADS: [(&str, f32, f32); 3] = [("Name", 28.0, 40.0), ("BPM", 208.0, 32.0), ("Key", 286.0, 28.0)];

impl Table {
    fn new() -> Self {
        let mut t = Table { by: 0, back: false, places: [Spring::default(); 6], line: Pose::at((28.0, 68.0)), arrow: Spring::new(1.0), chosen: 0 };
        let order = t.order();
        order.iter().enumerate().for_each(|(n, &i)| t.places[i] = Spring::new(n as f32));
        t
    }
    fn order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..6).collect();
        order.sort_by(|&a, &b| {
            let way = match self.by {
                0 => TRACKS[a].0.cmp(TRACKS[b].0),
                1 => TRACKS[a].1.cmp(&TRACKS[b].1),
                _ => TRACKS[a].2.cmp(TRACKS[b].2),
            };
            if self.back { way.reverse() } else { way }
        });
        order
    }
    fn sort(&mut self, by: usize) {
        self.back = self.by == by && !self.back;
        self.by = by;
    }
}

impl Piece for Table {
    fn size(&self) -> (f32, f32) {
        (LARGE, 206.0)
    }
    fn draw(&self, to: &mut Sheet) {
        for (i, (head, x, _)) in HEADS.into_iter().enumerate() {
            to.text(head, at(x, 28.0), NAME, INK.times(if i == self.by { 1.0 } else { 0.6 }), Side::Left);
        }
        let (a, b) = self.line.ends();
        let (x, d) = (b + 10.0, 2.6 * self.arrow.at);
        to.path([at(x, 23.0 + d), at(x + 5.0, 23.0 - d), at(x + 10.0, 23.0 + d)], 1.8, INK);
        to.line(at(16.0, 38.0), at(LARGE - 16.0, 38.0), 1.2, FAINT);
        to.line(at(a, 38.0), at(b, 38.0), BOLD, INK);
        for (i, (name, bpm, key)) in TRACKS.into_iter().enumerate() {
            // A row on the move steps aside a little, turns lighter, and passes the others. Only the chosen row stays dark
            let speed = (self.places[i].speed * 0.35).clamp(-7.0, 7.0);
            let pass = if i == self.chosen { 1.0 } else { 1.0 - 0.8 * (self.places[i].speed.abs() * 0.09).min(1.0) };
            let y = 61.0 + 25.0 * self.places[i].at;
            to.shifted(speed, 0.0, |to| {
                let shade = INK.times(if i == self.chosen { 1.0 } else { 0.78 } * pass);
                to.text(name, at(28.0, y), NAME, shade, Side::Left);
                to.text(&bpm.to_string(), at(208.0 + 28.0, y), NAME, shade, Side::Right);
                to.text(key, at(286.0, y), NAME, shade, Side::Left);
                if i == self.chosen {
                    to.line(at(17.0, y - 13.0), at(17.0, y + 3.0), BOLD, INK);
                }
            });
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let (_, x, long) = HEADS[self.by];
        let mut moving = self.line.step((x, x + long), seconds);
        moving |= self.arrow.go(if self.back { -1.0 } else { 1.0 }, 0.04, 0.004, seconds);
        for (n, i) in self.order().into_iter().enumerate() {
            // They arrive in order, the top row first
            moving |= self.places[i].go(n as f32, 0.045 + 0.008 * n as f32, 0.003, seconds);
        }
        moving
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up {
            if touch.at.y < 44.0 {
                self.sort(if touch.at.x < 196.0 { 0 } else if touch.at.x < 274.0 { 1 } else { 2 });
            } else if let Some(n) = row(touch, 44.0, 25.0, 6) {
                self.chosen = self.order()[n];
            }
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        let order = self.order();
        let now = order.iter().position(|&i| i == self.chosen).unwrap_or(0);
        match key {
            Key::Up => self.chosen = order[now.saturating_sub(1)],
            Key::Down => self.chosen = order[(now + 1).min(5)],
            Key::Left => self.sort((self.by + 2) % 3),
            Key::Right => self.sort((self.by + 1) % 3),
            _ if enters(key) => self.sort(self.by),
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.by != 0 || self.back || self.chosen != 0
    }
    fn reset(&mut self) {
        (self.by, self.back, self.chosen) = (0, false, 0);
    }
    fn says(&self) -> String {
        format!("{}, sorted by {}", TRACKS[self.chosen].0, HEADS[self.by].0)
    }
}

// ---- Tabs

struct Tabs {
    index: usize,
    page: Spring,
    line: Pose,
    drag: Option<f32>,
}

const PAGES: [&str; 4] = ["Tone", "Drive", "Space", "Out"];

impl Tabs {
    fn new() -> Self {
        Tabs { index: 0, page: Spring::new(0.0), line: Pose::at((16.0, 94.0)), drag: None }
    }
}

impl Piece for Tabs {
    fn size(&self) -> (f32, f32) {
        (LARGE, 156.0)
    }
    fn grabs(&self, at: Point) -> bool {
        at.y > 50.0
    }
    fn draw(&self, to: &mut Sheet) {
        let one = (LARGE - 32.0) / 4.0;
        for (i, page) in PAGES.into_iter().enumerate() {
            let on = (1.0 - (self.page.at - i as f32).abs()).clamp(0.0, 1.0);
            to.text(page, at(16.0 + one * (i as f32 + 0.5), 28.0), NAME, INK.times(0.6 + 0.4 * on), Side::Middle);
        }
        to.line(at(16.0, 41.0), at(LARGE - 16.0, 41.0), 1.2, FAINT);
        let (a, b) = self.line.ends();
        to.line(at(a, 41.0), at(b, 41.0), BOLD, INK);
        to.within(Area { x0: 0.0, y0: 44.0, x1: LARGE, y1: 156.0 }, |to| {
            for i in 0..4 {
                let off = (i as f32 - self.page.at) * LARGE;
                if off.abs() < LARGE {
                    to.shifted(off, 0.0, |to| page(to, i));
                }
            }
        });
    }
    fn step(&mut self, seconds: f32) -> bool {
        let one = (LARGE - 32.0) / 4.0;
        let x = 16.0 + one * self.index as f32;
        let a = self.line.step((x, x + one), seconds);
        if self.drag.is_some() {
            return true;
        }
        self.page.go(self.index as f32, 0.06, 0.0015, seconds) || a
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.at.y > 50.0 => self.drag = Some(touch.at.x),
            Phase::Move => {
                if let Some(x) = self.drag.replace(touch.at.x) {
                    let by = (x - touch.at.x) / LARGE;
                    let edge = if (0.0..=3.0).contains(&self.page.at) { 1.0 } else { 0.3 };
                    self.page = Spring { at: self.page.at + by * edge, speed: mix(self.page.speed, by * 60.0, 0.4) };
                } else {
                    self.drag = None;
                }
            }
            Phase::Up => {
                if self.drag.take().is_some() {
                    self.index = (self.page.at + self.page.speed.clamp(-4.0, 4.0) * 0.12).round().clamp(0.0, 3.0) as usize;
                } else {
                    self.index = ((touch.at.x - 16.0) / (LARGE - 32.0) * 4.0).clamp(0.0, 3.0) as usize;
                }
            }
            Phase::Leave => self.drag = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.index = match key {
            Key::Left => self.index.saturating_sub(1),
            Key::Right => (self.index + 1).min(3),
            Key::Home => 0,
            Key::End => 3,
            _ => return false,
        };
        true
    }
    fn changed(&self) -> bool {
        self.index != 0
    }
    fn reset(&mut self) {
        (self.index, self.drag) = (0, None);
    }
    fn says(&self) -> String {
        PAGES[self.index].into()
    }
}

fn page(to: &mut Sheet, i: usize) {
    let (x0, x1, y) = (24.0, LARGE - 24.0, 102.0);
    let curve = |to: &mut Sheet, f: &dyn Fn(f32) -> f32| to.path((0..=72).map(|i| i as f32 / 72.0).map(|x| at(mix(x0, x1, x), y - 38.0 * f(x))), 4.0, INK);
    to.line(at(x0, y), at(x1, y), 1.2, HINT);
    match i {
        0 => curve(to, &|x| 0.8 * (-((x - 0.3) / 0.1).powi(2)).exp() - 0.7 * (-((x - 0.72) / 0.12).powi(2)).exp()),
        1 => curve(to, &|x| ((x - 0.5) * 7.0).tanh()),
        2 => (0..26).for_each(|i| {
            let t = i as f32 / 26.0;
            let high = 40.0 * (-t * 3.4).exp() * (0.7 + 0.3 * (i as f32 * 2.4).sin());
            to.line(at(mix(x0, x1, t) + 4.0, y - high), at(mix(x0, x1, t) + 4.0, y + high), 4.0, INK);
        }),
        _ => (0..2).for_each(|i| {
            let y = y - 9.0 + 18.0 * i as f32;
            to.line(at(x0, y), at(x1, y), 1.2, FAINT);
            to.line(at(x0, y), at(x0 + 210.0 + 24.0 * i as f32, y), 9.0, INK);
        }),
    }
}

// ---- Signal chain

struct Chain {
    order: [usize; 5],
    places: [Spring; 5],
    off: [bool; 5],
    held: Option<(usize, f32)>, // what is held, and how far from its place it was gripped
    x: f32,
    lift: Spring,
    moved: bool,
    time: f32,
}

const UNITS: [&str; 5] = ["Gate", "EQ", "Comp", "Tape", "Room"];
const CELL: f32 = (LARGE - 24.0) / 5.0;

impl Chain {
    fn new() -> Self {
        Chain { order: [0, 1, 2, 3, 4], places: std::array::from_fn(|i| Spring::new(i as f32)), off: [false; 5], held: None, x: 0.0, lift: Spring::new(0.0), moved: false, time: 0.0 }
    }
    fn x(place: f32) -> f32 {
        12.0 + CELL * (place + 0.5)
    }
}

impl Piece for Chain {
    fn size(&self) -> (f32, f32) {
        (LARGE, 112.0)
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn draw(&self, to: &mut Sheet) {
        let y = 52.0;
        let held = self.held.map(|h| h.0);
        // The line of the sound goes around what is switched off and what is lifted
        let dodge = |x: f32| -> f32 {
            (0..5).map(|i| {
                let deep = if held == Some(i) { 0.0 } else if self.off[i] { 26.0 } else { 0.0 };
                deep * (1.0 - ease(((x - Self::x(self.places[i].at)).abs() - 14.0) / 20.0))
            }).sum()
        };
        let hum = |x: f32| 1.6 * (x * 0.16 - self.time * 7.0).sin();
        to.path((0..=140).map(|i| i as f32 / 140.0 * LARGE).map(|x| at(x, y + dodge(x) + hum(x))), 2.0, INK);
        let mut draw = |i: usize| {
            let up = if held == Some(i) { self.lift.at } else { 0.0 };
            let mid = at(Self::x(self.places[i].at), y - 14.0 * up);
            let (w, h) = (25.0 + 3.0 * up, 17.0 + 2.0 * up);
            let area = Area { x0: mid.x - w, y0: mid.y - h, x1: mid.x + w, y1: mid.y + h };
            if self.off[i] {
                to.block(area, GROUND);
                to.frame(area, 1.2, FAINT);
                to.text(UNITS[i], at(mid.x, mid.y + 5.0), NAME, SOFT, Side::Middle);
            } else {
                to.block(area, INK);
                to.text(UNITS[i], at(mid.x, mid.y + 5.0), NAME, GROUND, Side::Middle);
            }
        };
        (0..5).filter(|&i| held != Some(i)).for_each(&mut draw);
        held.into_iter().for_each(&mut draw);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.time = (self.time + seconds) % 100.0;
        self.lift.swing(f32::from(self.held.is_some() && self.moved), 3.6, 0.09, 0.004, seconds);
        for (n, i) in self.order.into_iter().enumerate() {
            if self.held.is_some_and(|h| h.0 == i) {
                self.places[i] = Spring::new((self.x - 12.0) / CELL - 0.5);
            } else {
                self.places[i].go(n as f32, 0.045, 0.002, seconds);
            }
        }
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => {
                let n = (((touch.at.x - 12.0) / CELL).max(0.0) as usize).min(4);
                let i = self.order[n];
                self.x = Self::x(self.places[i].at);
                (self.held, self.moved) = (Some((i, self.x - touch.at.x)), false);
            }
            Phase::Move => {
                if let Some((i, off)) = self.held {
                    self.moved |= (touch.at.x - touch.from.x).abs() > 5.0;
                    self.x = (touch.at.x + off).clamp(Self::x(0.0) - 6.0, Self::x(4.0) + 6.0);
                    let to = (((self.x - 12.0) / CELL).max(0.0) as usize).min(4);
                    let from = self.order.iter().position(|&o| o == i).unwrap_or(0);
                    if from < to { self.order[from..=to].rotate_left(1) } else { self.order[to..=from].rotate_right(1) }
                }
            }
            Phase::Up => {
                if let Some((i, _)) = self.held.take() {
                    self.off[i] ^= !self.moved;
                }
            }
            Phase::Leave => self.held = None,
            _ => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Left => self.order.rotate_left(1),
            Key::Right => self.order.rotate_right(1),
            Key::Char(c @ '1'..='5') => self.off[self.order[c as usize - '1' as usize]] ^= true,
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.order != [0, 1, 2, 3, 4] || self.off != [false; 5]
    }
    fn reset(&mut self) {
        (self.order, self.off, self.held) = ([0, 1, 2, 3, 4], [false; 5], None);
    }
    fn says(&self) -> String {
        self.order.iter().map(|&i| format!("{}{}", UNITS[i], if self.off[i] { " off" } else { "" })).collect::<Vec<_>>().join(", ")
    }
}

// ---- Filters

struct Filters {
    on: [bool; 7],
    fill: [Spring; 7],
    count: Spring,
}

const TAGS: [(&str, f32, f32); 7] = [("Warm", 16.0, 0.0), ("Bright", 78.0, 0.0), ("Dark", 144.0, 0.0), ("Wide", 201.0, 0.0), ("Clean", 16.0, 1.0), ("Broken", 77.0, 1.0), ("Slow", 149.0, 1.0)];

impl Filters {
    fn new() -> Self {
        Filters { on: [false; 7], fill: [Spring::new(0.0); 7], count: Spring::new(128.0) }
    }
    fn count(&self) -> f32 {
        // The more conditions, the fewer are left. With none, all of them
        self.on.iter().enumerate().filter(|(_, on)| **on).fold(128.0, |n, (i, _)| (n * [0.42, 0.36, 0.3, 0.5, 0.45, 0.22, 0.34][i]).round())
    }
    fn area(i: usize) -> Area {
        let (name, x, y) = TAGS[i];
        Area { x0: x, x1: x + wide(name, NAME) + 16.0, y0: 14.0 + 42.0 * y, y1: 46.0 + 42.0 * y }
    }
}

impl Piece for Filters {
    fn size(&self) -> (f32, f32) {
        (LARGE, 104.0)
    }
    fn draw(&self, to: &mut Sheet) {
        for i in 0..7 {
            let area = Self::area(i);
            let ink = Area { y0: mix(area.y1 - 2.0, area.y0, self.fill[i].at), ..area };
            super::poured(to, ink, |to, shade| to.text(TAGS[i].0, at(area.x0 + 8.0, area.y0 + 21.0), NAME, shade, Side::Left));
        }
        to.text(&format!("{:.0}", self.count.at), at(LARGE - 16.0, 70.0), Type { size: 30.0, weight: 460.0, gap: -1.0 }, INK, Side::Right);
        to.text("sounds", at(LARGE - 16.0, 88.0), MARKS, SOFT, Side::Right);
    }
    fn step(&mut self, seconds: f32) -> bool {
        let moving = (0..7).fold(false, |moving, i| self.fill[i].swing(f32::from(self.on[i]), 4.0, 0.075, 0.004, seconds) | moving);
        self.count.go(self.count(), 0.08, 0.2, seconds) || moving
    }
    fn touch(&mut self, touch: &Touch) {
        if touch.phase == Phase::Up
            && let Some(i) = (0..7).find(|&i| Self::area(i).grown(3.0).has(touch.at))
        {
            self.on[i] ^= true;
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        match key {
            Key::Char(c @ '1'..='7') => self.on[c as usize - '1' as usize] ^= true,
            _ => return false,
        }
        true
    }
    fn changed(&self) -> bool {
        self.on != [false; 7]
    }
    fn reset(&mut self) {
        self.on = [false; 7];
    }
    fn says(&self) -> String {
        format!("{:.0} sounds", self.count())
    }
}
