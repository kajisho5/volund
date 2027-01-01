//! The name of the sound in the top row, with an arrow on each side (docs/spec.md 10.3).
//! What to do in which situation is all written in [`next`]

use crate::runtime::sounds::{self, Origin, Sound};
use crate::view::piece::Wish;
use crate::view::font;
use crate::view::line::{Area, Point, at};
use crate::view::sheet::{ALARM, FAINT, HINT, INK, NAME, PLAIN, SOFT, Sheet, Side, THIN};

// ---- What to do in which situation ----

/// How it stands now
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Stand {
    /// Only the name
    Shut,
    /// The list is open
    Open,
    /// A name is being written
    Write,
    /// It asks whether to replace the sound that already has the name
    Ask,
}
/// What happens
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Turn {
    /// The name was pressed
    Name,
    /// An arrow was pressed
    Arrow,
    /// In the list, a sound was chosen
    Sound,
    /// In the list, "Back to …" was chosen
    Back,
    /// In the list, "Save as…" was chosen
    Save,
    /// A character was typed or erased
    Type,
    /// The name is finished, and it is a new one
    New,
    /// The name is finished, and the user already has a sound with it
    Taken,
    /// The name is finished, but a file cannot have it
    Unfit,
    Escape,
    /// Something else was pressed, or the keys went to another window
    Away,
}
/// What to do
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Do {
    Nothing,
    /// Open the list
    Unfold,
    /// Close the list
    Fold,
    /// To the previous or the next sound
    Step,
    /// To the chosen sound
    Load,
    /// To how it was before
    Back,
    /// Begin to write a name
    Begin,
    /// Change what is written
    Edit,
    /// Ask whether to replace it
    Ask,
    /// Do not replace it, and go on with the name
    Resume,
    /// Show that the name cannot be used
    Refuse,
    Save,
    /// Give up writing. Nothing is saved
    Drop,
}

/// Every cell of the table. If a state or an event is added, it does not build until all of its cells are decided
pub(crate) const fn next(stand: Stand, turn: Turn) -> (Stand, Do) {
    use Stand::{Ask, Open, Shut, Write};
    match (turn, stand) {
        (Turn::Name, Shut) => (Open, Do::Unfold),
        (Turn::Name | Turn::Arrow, Open) => (Shut, Do::Fold), // the list lies over everything, so any press outside its rows closes it
        (Turn::Arrow, Shut) => (Shut, Do::Step),
        (Turn::Name | Turn::Arrow, Write | Ask) => (stand, Do::Nothing), // the name and the arrows are not there while a name is written

        (Turn::Sound, Open) => (Shut, Do::Load),
        (Turn::Back, Open) => (Shut, Do::Back),
        (Turn::Save, Open) => (Write, Do::Begin),
        (Turn::Sound | Turn::Back | Turn::Save, Shut | Write | Ask) => (stand, Do::Nothing),

        (Turn::Type, Write | Ask) => (Write, Do::Edit),
        (Turn::New, Write | Ask) => (Shut, Do::Save),
        (Turn::Taken, Write) => (Ask, Do::Ask),
        (Turn::Taken, Ask) => (Shut, Do::Save),
        (Turn::Unfit, Write | Ask) => (Write, Do::Refuse),
        (Turn::Type | Turn::New | Turn::Taken | Turn::Unfit, Shut | Open) => (stand, Do::Nothing),

        (Turn::Escape | Turn::Away, Shut) => (Shut, Do::Nothing),
        (Turn::Escape | Turn::Away, Open) => (Shut, Do::Fold),
        (Turn::Escape, Ask) => (Write, Do::Resume),
        (Turn::Escape, Write) | (Turn::Away, Write | Ask) => (Shut, Do::Drop),
    }
}

// ---- What it looks like ----

/// What the window has to do about the sounds
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Want {
    /// Hand over the names for the list
    Names,
    Step(isize),
    Load(Sound),
    Back,
    Save(String),
    /// A (false) or B (true)
    Side(bool),
    /// Makes the other one the same
    Copy,
    /// Something about the file with this number
    File(usize, Wish),
}

/// What is where it was pressed
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Spot {
    Previous,
    Name,
    Next,
    /// The word on the right while a name is written
    Finish,
}

const ARROW: f32 = 26.0; // how wide the place of an arrow is
const STAY: f32 = 4.0; // how many seconds a message stays

pub(crate) struct Bar {
    pub area: Area,
    pub stand: Stand,
    name: String,
    changed: bool,
    text: String, // what is being written
    whole: bool, // the name that was there from the start. The first character takes its place
    wrong: bool,
    pub all: Vec<Sound>, // what is in the list
    pub back: Option<String>, // the row that goes back
    message: Option<(String, f32)>, // and how many seconds it still stays
}

impl Bar {
    pub(crate) fn new(area: Area) -> Self {
        let name = Sound::start().name;
        Bar { area, stand: Stand::Shut, name, changed: false, text: String::new(), whole: false, wrong: false, all: Vec::new(), back: None, message: None }
    }

    /// Which sound it is. true if it has to be drawn again
    pub(crate) fn show(&mut self, name: &str, changed: bool) -> bool {
        let same = self.name == name && self.changed == changed;
        if !same {
            (self.name, self.changed) = (name.into(), changed);
        }
        !same
    }
    /// Something the user has to know. In the place of the name, for a while
    pub(crate) fn say(&mut self, message: String) {
        self.message = Some((message, STAY));
    }
    /// Moves time on. While a message is there, nothing else has to be drawn until it goes away: (is it waiting, draw again)
    pub(crate) fn step(&mut self, seconds: f32) -> (bool, bool) {
        let Some((_, left)) = &mut self.message else { return (false, false) };
        *left -= seconds;
        let gone = *left <= 0.0;
        if gone {
            self.message = None;
        }
        (!gone, gone)
    }

    pub(crate) fn writes(&self) -> bool {
        matches!(self.stand, Stand::Write | Stand::Ask)
    }

    /// The rows of the list. First what can be done, then the sounds
    pub(crate) fn rows(&self) -> Vec<String> {
        let back = self.back.iter().map(|name| format!("Back to {name}"));
        std::iter::once("Save as…".into()).chain(back).chain(self.all.iter().map(|sound| sound.name.clone())).collect()
    }
    /// How many rows come before the sounds
    pub(crate) fn lead(&self) -> usize {
        1 + usize::from(self.back.is_some())
    }
    /// What it means to choose that row
    pub(crate) fn chosen(&self, row: usize) -> Turn {
        match row {
            0 => Turn::Save,
            _ if row < self.lead() => Turn::Back,
            _ => Turn::Sound,
        }
    }

    /// Begins to write. If it is the user's own sound now, with its name in it
    pub(crate) fn begin(&mut self) {
        let is_own = self.all.iter().any(|sound| sound.from == Origin::User && sound.name == self.name);
        self.text = if is_own { self.name.clone() } else { String::new() };
        (self.whole, self.wrong, self.message) = (is_own, false, None);
    }
    /// None erases one
    pub(crate) fn edit(&mut self, c: Option<char>) {
        if c.is_some() && std::mem::take(&mut self.whole) {
            self.text.clear();
        }
        self.whole = false;
        match c {
            Some(c) if self.text.chars().count() < sounds::LONGEST && sounds::fits(c) && font::unexpected(c.encode_utf8(&mut [0; 4])).is_none() => self.text.push(c),
            Some(_) => {}
            None => _ = self.text.pop(),
        }
        self.wrong = false;
    }
    /// What a screen reader needs to know
    #[cfg(any(windows, target_os = "macos", test))]
    pub(crate) fn message(&self) -> Option<&str> {
        self.message.as_ref().map(|(message, _)| &**message)
    }
    #[cfg(any(windows, target_os = "macos", test))]
    pub(crate) fn name(&self) -> &str {
        &self.name
    }
    #[cfg(any(windows, target_os = "macos", test))]
    pub(crate) fn is_changed(&self) -> bool {
        self.changed
    }
    #[cfg(any(windows, target_os = "macos", test))]
    pub(crate) fn text(&self) -> &str {
        &self.text
    }
    #[cfg(any(windows, target_os = "macos", test))]
    pub(crate) fn is_wrong(&self) -> bool {
        self.wrong
    }
    pub(crate) fn refuse(&mut self) {
        self.wrong = true;
    }
    /// The user's own sound that already has the name. Some OSes do not tell upper case from lower case
    fn taken(&self) -> Option<&str> {
        let name = self.text.trim().to_lowercase();
        self.all.iter().find(|sound| sound.from == Origin::User && sound.name.to_lowercase() == name).map(|sound| &*sound.name)
    }
    /// What it means to finish now
    pub(crate) fn finished(&self) -> Turn {
        if !sounds::is_name(self.text.trim()) {
            Turn::Unfit
        } else if self.taken().is_some() {
            Turn::Taken
        } else {
            Turn::New
        }
    }
    /// The name to save under. When it replaces one, it is written like that one
    pub(crate) fn to_save(&self) -> String {
        self.taken().unwrap_or(self.text.trim()).into()
    }

    /// The word that finishes
    fn word(&self) -> &'static str {
        if self.stand == Stand::Ask { "Replace" } else { "Save" }
    }
    pub(crate) fn spot(&self, p: Point) -> Option<Spot> {
        if !self.area.has(p) {
            return None;
        }
        if self.writes() {
            return Some(if p.x > self.area.x1 - font::width(self.word(), NAME) - 10.0 { Spot::Finish } else { Spot::Name });
        }
        Some(match p.x {
            x if x < self.area.x0 + ARROW => Spot::Previous,
            x if x > self.area.x1 - ARROW => Spot::Next,
            _ => Spot::Name,
        })
    }

    pub(crate) fn draw(&self, to: &mut Sheet, focus: bool) {
        let Area { x0, x1, y0, .. } = self.area;
        let (y, line) = (y0 + 22.0, y0 + 32.0); // in one row with the names of the product and of Bypass
        if self.writes() {
            let shade = if self.wrong || self.stand == Stand::Ask { ALARM } else { INK };
            let word = self.word();
            to.text(word, at(x1, y), NAME, if self.stand == Stand::Ask { ALARM } else { INK }, Side::Right);
            let room = x1 - x0 - font::width(word, NAME) - 14.0;
            if self.text.is_empty() {
                to.text("Name", at(x0 + 4.0, y), PLAIN, HINT.times(2.4), Side::Left);
            }
            // If it is too long, its end is what can be seen
            let mut from = 0;
            while font::width(&self.text[from..], NAME) > room {
                from += self.text[from..].chars().next().map_or(1, char::len_utf8);
            }
            let text = &self.text[from..];
            to.text(text, at(x0, y), NAME, if self.whole { SOFT } else { INK }, Side::Left);
            let end = x0 + font::width(text, NAME) + 1.5;
            to.line(at(end, y - 12.0), at(end, y + 3.0), 1.6, shade);
            return to.line(at(x0, line), at(x1, line), 2.4, shade);
        }
        let mid = 0.5 * (x0 + x1);
        for (x, way) in [(x0 + 5.0, -1.0), (x1 - 5.0, 1.0)] {
            to.path([at(x - 2.2 * way, y - 9.2), at(x + 2.2 * way, y - 5.0), at(x - 2.2 * way, y - 0.8)], 1.4, INK);
        }
        to.line(at(x0, line), at(x1, line), THIN, FAINT);
        let room = x1 - x0 - 2.0 * ARROW;
        if let Some((message, _)) = &self.message {
            to.fitted(message, at(mid, y), NAME, ALARM, Side::Middle, x1 - x0 - ARROW);
        } else {
            let mark = if self.changed { 9.0 } else { 0.0 };
            let wide = font::width(&self.name, NAME).min(room - mark);
            to.fitted(&self.name, at(mid - 0.5 * mark, y), NAME, INK, Side::Middle, room - mark);
            if self.changed {
                to.dot(at(mid + 0.5 * wide + 3.5, y - 4.8), 2.0, SOFT);
            }
        }
        if focus {
            to.line(at(x0 - 9.0, y - 12.0), at(x0 - 9.0, y + 2.0), 3.0, INK);
        }
    }
}
