//! One control, and what happens to it in the story. The program and the page share this file

use volund::draw::*;
use volund::surface::{DARK, LIGHT, Painted, Surface};

/// A level from −60 to 0 dB. Drag it, or use the arrow keys
pub struct Level {
    pub name: &'static str,
    pub wide: f32,
    pub value: f32, // 0 to 1
    seen: Spring,   // what is drawn follows the value
    held: Option<f32>,
}

impl Level {
    pub fn new(name: &'static str) -> Self {
        Level { name, wide: 200.0, value: 0.5, seen: Spring::new(0.5), held: None }
    }
    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }
}

impl Piece for Level {
    fn size(&self) -> (f32, f32) {
        (self.wide, 48.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let (left, right) = (8.0, self.wide - 8.0);
        let x = left + (right - left) * self.seen.at;
        to.text(self.name, at(left, 18.0), NAME, INK, Side::Left);
        to.text(&format!("{:.1} dB", self.value * 60.0 - 60.0), at(right, 18.0), UNIT, SOFT, Side::Right);
        to.line(at(left, 34.0), at(right, 34.0), THIN, FAINT);
        to.line(at(left, 34.0), at(x, 34.0), BOLD, INK);
        if self.is_held() {
            to.dot(at(x, 34.0), 7.0, INK);
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.seen.go(self.value, 0.03, 0.0005, seconds)
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => self.held = Some(touch.at.x),
            Phase::Move => {
                if let Some(last) = self.held.replace(touch.at.x) {
                    self.value = (self.value + (touch.at.x - last) / (self.wide - 16.0)).clamp(0.0, 1.0);
                }
            }
            Phase::Up | Phase::Leave => self.held = None,
            Phase::Over | Phase::Wheel => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.001 } else { 0.01 };
        match key {
            Key::Right | Key::Up => self.value = (self.value + by).min(1.0),
            Key::Left | Key::Down => self.value = (self.value - by).max(0.0),
            _ => return false, // for the program
        }
        true
    }
    fn says(&self) -> String {
        format!("{}, {:.1} dB", self.name, self.value * 60.0 - 60.0)
    }
}

fn touch(panel: &mut Surface<Level>, phase: Phase, x: f32) {
    panel.touch(Touch { phase, at: at(x, 34.0), from: at(x, 34.0), turn: at(0.0, 0.0), taps: 1, fine: false });
}

/// Does step `n`. What is checked along the way is what a program can rely on
pub fn tell(panel: &mut Surface<Level>, n: usize) {
    match n {
        1 => {
            touch(panel, Phase::Down, 100.0);
            touch(panel, Phase::Move, 140.0);
        }
        2 => {
            panel.leave();
            assert!(!panel.piece().is_held());
            let before = panel.piece().value;
            touch(panel, Phase::Move, 20.0); // the mouse goes on, but nothing is held any more
            assert_eq!(panel.piece().value, before);
        }
        3 => assert!(!panel.key(Key::Enter, false)),
        4 => panel.look(DARK, 1.0),
        5 => panel.look(LIGHT, 2.0),
        6 => panel.change(|level| level.wide = 260.0),
        7 => panel.change(|level| level.name = "しきい値"),
        _ => {}
    }
}

/// Goes on until nothing moves any more, as a window does from picture to picture. Returns what was painted in all
pub fn settle(panel: &mut Surface<Level>, pixels: &mut Vec<u32>) -> Option<Painted> {
    let (width, height) = panel.size();
    pixels.resize(width * height, 0);
    let mut all: Option<Painted> = None;
    loop {
        let moves = panel.step(1.0 / 60.0);
        if let Some(new) = panel.paint(pixels) {
            let old = all.unwrap_or(new);
            let (x, y) = (old.x.min(new.x), old.y.min(new.y));
            let (right, foot) = ((old.x + old.width).max(new.x + new.width), (old.y + old.height).max(new.y + new.height));
            all = Some(Painted { x, y, width: right - x, height: foot - y });
        }
        if !moves {
            return all;
        }
    }
}
