//! The help of a part. It comes up at the edge of the window while the mouse rests on the part, or after the keys came to it (docs/spec.md 11.1)

use crate::view::font::{Type, width};
use crate::view::line::{Area, at};
use crate::view::motion::{Spring, ease, mix};
use crate::view::parts::MARGIN as SIDE;
use crate::view::sheet::{GROUND, INK, PLAIN, SOFT, Sheet, Side, THIN};

/// How long the mouse has to rest
pub(crate) const WAIT: f32 = 0.7;
const LINE: f32 = 20.0;
/// Lines longer than this are hard to read
const MEASURE: f32 = 560.0;

/// What is explained. The number is that of the part in the face
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Topic {
    Part(usize),
    Button(usize),
}
/// What the note is doing
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    /// Nothing that can be explained is pointed at
    Away,
    /// Counting how long the mouse rests
    Waits,
    Shown,
    /// The part was used, so nobody needs the note any more. It does not come back before the mouse has been somewhere else
    Done,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Turn {
    /// The mouse moved on the part, or came to it
    On,
    /// It has rested long enough
    Rested,
    /// It left, or went to another part
    Off,
    /// The part was pressed, turned with the wheel, or moved with a key
    Used,
}

/// Every cell of the table
pub(crate) const fn next(state: State, turn: Turn) -> State {
    use State::{Away, Done, Shown, Waits};
    match (turn, state) {
        (Turn::On, Away | Waits) => Waits,
        (Turn::Rested, Waits) => Shown,
        (Turn::On | Turn::Rested, Shown) => Shown,
        (Turn::On | Turn::Rested, Done) => Done,
        (Turn::Rested, Away) => Away,
        (Turn::Off, Away | Waits | Shown | Done) => Away,
        (Turn::Used, Away) => Away,
        (Turn::Used, Waits | Shown | Done) => Done,
    }
}

/// What must not be at the start of a line, and at the end of one
const NOT_FIRST: &str = "、。，．・：；！？）」』】〕］｝〉》ーぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮ々…‥%％℃°";
const NOT_LAST: &str = "（「『【〔［｛〈《";
/// Letters between which a line may end without a space: kana, Chinese characters and the marks that go with them. Korean has spaces
fn is_loose(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}')
}

/// Divides a text into lines no wider than `wide`. A word that does not fit on a line of its own is left longer
pub(crate) fn wrap(text: &str, how: Type, wide: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for part in text.lines() {
        let (mut line, mut piece) = (String::new(), String::new());
        let mut letters = part.chars().peekable();
        while let Some(c) = letters.next() {
            piece.push(c);
            let may_end = letters.peek().is_none_or(|&after| {
                let spaced = c.is_whitespace() && !after.is_whitespace();
                spaced || (is_loose(c) || is_loose(after)) && !c.is_whitespace() && !after.is_whitespace() && !NOT_FIRST.contains(after) && !NOT_LAST.contains(c)
            });
            if may_end {
                if !line.is_empty() && width(&format!("{line}{}", piece.trim_end()), how) > wide {
                    lines.push(std::mem::take(&mut line));
                }
                line += &std::mem::take(&mut piece);
            }
        }
        lines.push(line);
    }
    lines.iter_mut().for_each(|line| line.truncate(line.trim_end().len()));
    lines
}

pub(crate) struct Note {
    state: State,
    topic: Option<Topic>,
    rest: f32,
    way: Spring, // away at 0, there at 1
    lines: Vec<String>,
    from: Area, // the part it belongs to
    at_top: bool,
}

impl Note {
    pub(crate) fn new() -> Self {
        Note { state: State::Away, topic: None, rest: 0.0, way: Spring::new(0.0), lines: Vec::new(), from: Area::of(0.0, 0.0, 0.0, 0.0), at_top: false }
    }
    fn turn(&mut self, turn: Turn) {
        self.state = next(self.state, turn);
    }
    /// The mouse moved, or the keys went to another part. `None` where there is nothing to explain
    pub(crate) fn point(&mut self, topic: Option<Topic>) {
        if topic != self.topic {
            self.turn(Turn::Off);
            self.topic = topic;
        }
        if topic.is_some() {
            self.turn(Turn::On);
            self.rest = 0.0;
        }
    }
    pub(crate) fn used(&mut self) {
        self.turn(Turn::Used);
    }

    /// Returns whether to draw it again, and what to explain from now on
    pub(crate) fn step(&mut self, seconds: f32) -> (bool, Option<Topic>) {
        let mut opens = None;
        if self.state == State::Waits {
            self.rest += seconds;
            if self.rest >= WAIT {
                self.turn(Turn::Rested);
                opens = self.topic;
            }
        }
        (self.way.go(f32::from(self.state == State::Shown), 0.05, 0.002, seconds) || opens.is_some(), opens)
    }
    /// Sets the text. It goes to the edge at the bottom, or to the top if it would cover its part there
    pub(crate) fn tell(&mut self, help: &str, from: Area, window: (f32, f32)) {
        self.lines = wrap(help, PLAIN, (window.0 - SIDE * 2.0).min(MEASURE));
        let tall = self.tall();
        self.at_top = from.y1 > window.1 - tall && from.y0 > window.1 - from.y1;
        self.from = from;
    }
    fn tall(&self) -> f32 {
        LINE * self.lines.len() as f32 + 22.0
    }
    pub(crate) fn is_seen(&self) -> bool {
        self.way.at > 0.0
    }

    /// The line grows from the width of the part to that of the window, and the text comes with it
    pub(crate) fn draw(&self, to: &mut Sheet, (wide, high): (f32, f32)) {
        let (t, tall) = (ease(self.way.at.clamp(0.0, 1.0)), self.tall());
        let (y0, edge, late) = if self.at_top { (0.0, tall, -6.0) } else { (high - tall, high - tall, 6.0) };
        to.faded(t, |to| {
            to.block(Area { x0: 0.0, y0, x1: wide, y1: y0 + tall }, GROUND);
            to.line(at(mix(self.from.x0, 0.0, t), edge), at(mix(self.from.x1, wide, t), edge), THIN, SOFT);
            for (i, line) in self.lines.iter().enumerate() {
                to.fitted(line, at(SIDE, y0 + 25.0 + LINE * i as f32 + late * (1.0 - t)), PLAIN, INK, Side::Left, wide - SIDE * 2.0);
            }
        });
    }
}
