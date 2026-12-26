//! The row below the window of a program that runs without a DAW: where the sound goes, where it comes from, and how fast it runs
//! (docs/spec.md, chapter 25). A plugin does not have it. What to do in which situation is all written in [`next`]
#![cfg_attr(not(any(test, volund_app)), allow(dead_code, reason = "only a program without a DAW has a foot"))]

use crate::view::font;
use crate::view::line::{Area, Point, at};
use crate::view::motion::mix;
use crate::view::parts::MARGIN;
use crate::view::sheet::{ALARM, FAINT, HINT, INK, NAME, SOFT, Sheet, Side, THIN, UNIT};

// ---- What to do in which situation ----

/// How it stands now
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Stand {
    Shut,
    /// The list of one column is open, or has been asked for
    Open,
}
/// What happens
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Turn {
    /// A column was pressed whose list is not open
    Column,
    /// The column was pressed whose list is open
    Same,
    /// A row of the list was chosen
    Row,
    /// Escape, or something else was pressed
    Away,
}
/// What to do
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Do {
    Nothing,
    /// Ask for the rows, and open the list
    Unfold,
    /// Close the list. Nothing changes
    Fold,
    /// Close the list, and go over to what was chosen
    Take,
}

/// Every cell of the table. If a state or an event is added, it does not build until all of its cells are decided
pub(crate) const fn next(stand: Stand, turn: Turn) -> (Stand, Do) {
    use Stand::{Open, Shut};
    match (turn, stand) {
        (Turn::Column, Shut | Open) => (Open, Do::Unfold), // from one list straight to another
        (Turn::Same | Turn::Away, Open) => (Shut, Do::Fold),
        (Turn::Row, Open) => (Shut, Do::Take),
        (Turn::Same | Turn::Row | Turn::Away, Shut) => (Shut, Do::Nothing),
    }
}

// ---- What it looks like ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Column {
    Output,
    Input,
    /// Where the notes come from. Only for a product that takes notes
    Midi,
    Rate,
    /// How long the sound waits in the output device. Can only be read
    Delay,
}
impl Column {
    const fn title(self) -> &'static str {
        match self {
            Column::Output => "Output",
            Column::Input => "Input",
            Column::Midi => "MIDI",
            Column::Rate => "Rate",
            Column::Delay => "Delay",
        }
    }
}

/// What stands in a column
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Entry {
    pub text: String,
    pub unit: &'static str,
    /// It was chosen, and is not plugged in
    pub gone: bool,
}

/// What the program has to do
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Want {
    /// Hand over the rows of the list
    Rows(Column),
    /// Go over to that row of the list
    Take(Column, usize),
}

const HIGH: f32 = 74.0;
const LINE: f32 = 54.0; // from one line of columns to the next, where one is not enough
const GAP: f32 = 20.0;
const RATE: f32 = 82.0;
const DELAY: f32 = 50.0;
const LEAST: f32 = 110.0; // narrower than this, the name of a device cannot be told
const STAY: f32 = 4.0; // how many seconds a message stays

/// Holds nothing in a program without a DAW. In a plugin there is no value of this type, so there can be no `Foot` either, and the compiler
/// leaves out all that needs one
#[cfg(any(test, volund_app))]
type Alone = ();
#[cfg(not(any(test, volund_app)))]
type Alone = std::convert::Infallible;

struct Cell {
    column: Column,
    area: Area,
    entry: Entry,
}

pub(crate) struct Foot {
    _alone: Alone,
    pub high: f32,
    /// It has to be drawn again
    pub stale: bool,
    stand: Stand,
    last: Column, // whose list is open, or was the last time
    top: f32,
    right: f32,
    cells: Vec<Cell>,
    refused: Option<(Column, &'static str, String, f32)>, // in the place of a column: why, what, and how many seconds it still stays
    wants: Vec<Want>, // has not been handed over yet
}

impl Foot {
    /// Below a window of this size
    #[cfg(any(test, volund_app))]
    pub(crate) fn new((width, top): (f32, f32), input: bool, midi: bool) -> Self {
        let devices = [Some(Column::Output), input.then_some(Column::Input), midi.then_some(Column::Midi)].into_iter().flatten();
        let count = devices.clone().count() as f32;
        let room = width - 2.0 * MARGIN;
        let beside = (room - RATE - DELAY - GAP * (count + 1.0)) / count;
        let (wide, high) = if beside >= LEAST { (beside, HIGH) } else { ((room - GAP * (count - 1.0)) / count, HIGH + LINE) };
        let mut cells: Vec<Cell> = Vec::new();
        let (mut x, mut y) = (MARGIN, top + 8.0);
        for (column, wide) in devices.map(|column| (column, wide)).chain([(Column::Rate, RATE), (Column::Delay, DELAY)]) {
            if column == Column::Rate && high > HIGH {
                (x, y) = (MARGIN, y + LINE);
            }
            cells.push(Cell { column, area: Area::of(x, y, wide, LINE), entry: Entry::default() });
            x += wide + GAP;
        }
        Foot { _alone: (), high, stale: true, stand: Stand::Shut, last: Column::Output, top, right: width - MARGIN, cells, refused: None, wants: Vec::new() }
    }

    // ---- What it says ----

    /// What stands in that column from now on
    pub(crate) fn show(&mut self, column: Column, entry: Entry) {
        if let Some(cell) = self.cells.iter_mut().find(|cell| cell.column == column && cell.entry != entry) {
            (cell.entry, self.stale) = (entry, true);
        }
    }
    /// What was chosen there cannot be, and why. Stays for a while. Then the column shows again what it is still set to
    pub(crate) fn refuse(&mut self, column: Column, what: String, why: &'static str) {
        (self.refused, self.stale) = (Some((column, why, what, STAY)), true);
    }
    /// Moves time on. true while a message is waiting to go away
    pub(crate) fn step(&mut self, seconds: f32) -> bool {
        let Some((.., left)) = &mut self.refused else { return false };
        *left -= seconds;
        if *left > 0.0 {
            return true;
        }
        (self.refused, self.stale) = (None, true);
        false
    }

    /// For a screen reader, every column from the left: its title, what it says, whether something can be chosen there, and its place
    pub(crate) fn says(&self) -> impl Iterator<Item = (&'static str, String, bool, Area)> + '_ {
        self.cells.iter().map(|Cell { column, area, entry }| {
            let refused = self.refused.as_ref().filter(|(about, ..)| about == column);
            let says = match refused {
                Some((_, why, what, _)) => format!("{what}, {}", why.to_lowercase()),
                None if entry.gone => format!("{}, not plugged in", entry.text),
                None => [entry.text.as_str(), entry.unit].join(" ").trim().into(),
            };
            (column.title(), says, *column != Column::Delay, *area)
        })
    }

    // ---- Touching ----

    pub(crate) fn is_open(&self) -> bool {
        self.stand == Stand::Open
    }
    /// The columns where something can be chosen, from the left
    pub(crate) fn choices(&self) -> impl Iterator<Item = Column> + '_ {
        self.cells.iter().map(|cell| cell.column).filter(|column| *column != Column::Delay)
    }
    /// The one at that place where something can be chosen
    pub(crate) fn spot(&self, p: Point) -> Option<Column> {
        self.cells.iter().find(|cell| cell.column != Column::Delay && cell.area.has(p)).map(|cell| cell.column)
    }
    /// The place from which its list opens
    pub(crate) fn area(&self, column: Column) -> Option<Area> {
        self.cells.iter().find(|cell| cell.column == column).map(|cell| cell.area)
    }
    /// A column was pressed. Returns what is left to do
    pub(crate) fn press(&mut self, column: Column) -> Do {
        let is_same = self.is_open() && self.last == column;
        let act = self.turn(if is_same { Turn::Same } else { Turn::Column });
        if act == Do::Unfold {
            self.last = column;
            self.wants.push(Want::Rows(column));
        }
        act
    }
    /// A row of the open list was chosen
    pub(crate) fn choose(&mut self, row: usize) {
        if self.turn(Turn::Row) == Do::Take {
            self.wants.push(Want::Take(self.last, row));
        }
    }
    pub(crate) fn turn(&mut self, turn: Turn) -> Do {
        let (stand, act) = next(self.stand, turn);
        self.stand = stand;
        act
    }
    /// Is the list of this column still wanted?
    pub(crate) fn waits_for(&self, column: Column) -> bool {
        self.is_open() && self.last == column
    }
    /// Hands over what was asked for, in order
    pub(crate) fn wants(&mut self) -> Vec<Want> {
        std::mem::take(&mut self.wants)
    }

    // ---- Drawing ----

    /// `open` is the column whose list is open and how far it is (0 to 1), and `focus` the one that the keys choose
    pub(crate) fn draw(&self, to: &mut Sheet, open: Option<(Column, f32)>, focus: Option<Column>) {
        to.line(at(MARGIN, self.top), at(self.right, self.top), THIN, HINT);
        for Cell { column, area, entry } in &self.cells {
            let refused = self.refused.as_ref().filter(|(about, ..)| about == column).map(|(_, why, what, _)| (*why, Entry { text: what.clone(), ..Entry::default() }));
            let entry = refused.as_ref().map_or(entry, |(_, what)| what);
            let (Area { x0, x1, y0, .. }, shade) = (*area, if entry.gone { ALARM } else { INK });
            let (y, line) = (y0 + 39.0, y0 + 49.0);
            let title = match &refused {
                Some((why, _)) => why,
                None if entry.gone => "Not plugged in",
                None => column.title(),
            };
            to.fitted(title, at(x0, y0 + 18.0), UNIT, SOFT, Side::Left, x1 - x0);
            let choice = *column != Column::Delay;
            let room = x1 - x0 - if choice { 18.0 } else { 0.0 } - if entry.unit.is_empty() { 0.0 } else { 4.0 + font::width(entry.unit, UNIT) };
            to.fitted(&entry.text, at(x0, y), NAME, shade, Side::Left, room);
            to.text(entry.unit, at(x0 + font::width(&entry.text, NAME).min(room) + 4.0, y), UNIT, SOFT, Side::Left);
            if !choice {
                continue;
            }
            let mid = at(x1 - 6.0, y - 4.0);
            to.path([at(mid.x - 4.2, mid.y - 2.0), at(mid.x, mid.y + 2.2), at(mid.x + 4.2, mid.y - 2.0)], 1.4, shade);
            let bold = match open {
                _ if entry.gone => 1.0,
                Some((own, by)) if own == *column => by.clamp(0.0, 1.0),
                _ => 0.0,
            };
            to.line(at(x0, line), at(x1, line), THIN, FAINT);
            if bold > 0.0 {
                to.line(at(x0, line), at(x1, line), mix(THIN, 3.0, bold), shade.times(bold));
            }
            if focus == Some(*column) {
                to.line(at(x0 - 9.0, y - 12.0), at(x0 - 9.0, y + 2.0), 3.0, INK);
            }
        }
    }
}
