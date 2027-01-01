//! The place for a file the user chooses (`look = "file"` in a `[[place]]`, docs/spec.md 11.2): drop it there or choose one, its waveform, and what is wrong with it.
//! Nothing is hidden: a file that is missing or is not the same any more is named, and the product says that it is silent

use crate::runtime::files::State;
use crate::view::line::{Area, Point, at};
use crate::view::piece::{Ask, Key, Phase, Piece, Sound, Touch, Wish};
use crate::view::sheet::{ALARM, FAINT, GROUND, INK, NAME, SOFT, Sheet, Side, THIN, TITLE, fit, wide};
use crate::wave::Wave;

/// How wide it is by itself, and at the least
pub const WIDTHS: (f32, f32) = (728.0, 420.0);

/// How it is with the file. The window tells it whenever that changes
#[derive(Debug)]
pub struct Shown<'a> {
    pub(crate) state: State,
    pub(crate) name: String,
    pub(crate) wave: Option<&'a Wave>,
    /// The OS could not open its window for choosing
    pub(crate) no_window: bool,
}

/// `which` is the place of the file among those of the product
pub fn file(which: usize, wide: f32) -> Box<dyn Piece> {
    Box::new(Shelf { which, wide, state: State::Empty, name: String::new(), about: String::new(), shape: Vec::new(), play: None, no_window: false, over: None, asks: Vec::new() })
}

struct Shelf {
    which: usize,
    wide: f32,
    state: State,
    name: String,
    about: String,         // how long, the sample rate, and how many channels
    shape: Vec<[f32; 2]>,  // the lowest and the highest value in each column
    play: Option<f32>,     // where it plays now, 0 to 1
    no_window: bool,
    over: Option<Wish>, // the word the mouse is over
    asks: Vec<Ask>,
}

const TOP: f32 = 30.0;
const FOOT: f32 = 150.0;
const MID: f32 = (TOP + FOOT) * 0.5;
const COLUMN: f32 = 2.0;

/// A word to press
struct Word {
    text: &'static str,
    at: Point,
    side: Side,
    wish: Wish,
}
impl Word {
    fn area(&self) -> Area {
        let long = wide(self.text, NAME);
        let left = match self.side {
            Side::Left => self.at.x,
            Side::Middle => self.at.x - long * 0.5,
            Side::Right => self.at.x - long,
        };
        Area { x0: left, y0: self.at.y - 14.0, x1: left + long, y1: self.at.y + 8.0 }
    }
}

impl Shelf {
    fn words(&self) -> Vec<Word> {
        let low = |text, x: f32, wish| Word { text, at: at(self.wide * 0.5 + x, MID + 34.0), side: Side::Middle, wish };
        let high = |text| Word { text, at: at(self.wide, 14.0), side: Side::Right, wish: Wish::Choose };
        match self.state {
            State::Empty => vec![Word { text: "Choose a file", at: at(self.wide * 0.5, MID + 22.0), side: Side::Middle, wish: Wish::Choose }],
            State::Reading | State::Ready => vec![high("Choose")],
            State::Missing => vec![low("Find the file", 0.0, Wish::Choose)],
            State::Changed => vec![low("Use it anyway", -74.0, Wish::Accept), low("Find the other", 74.0, Wish::Choose)],
            State::Broken(_) => vec![low("Choose another", 0.0, Wish::Choose)],
        }
    }
    fn word(&self, p: Point) -> Option<Wish> {
        self.words().into_iter().find(|word| word.area().grown(6.0).has(p)).map(|word| word.wish)
    }
    /// What follows the name, in two lines below it, and in a word for a screen reader
    fn trouble(&self) -> Option<(&'static str, &'static str, &'static str)> {
        match self.state {
            State::Empty | State::Reading | State::Ready => None,
            State::Missing => Some(("not found", "This sound needs a file that is not on this computer", "Silent until it is found. Nothing else is played in its place")),
            State::Changed => Some(("has changed", "This file is not the same as when the project was saved", "Silent until you decide. Nothing else is played in its place")),
            State::Broken(why) => Some((why, "This file cannot be played", "WAV with 16, 24 or 32 bits and up to 2 channels works")),
        }
    }
}

/// The lowest and the highest value in each of `count` columns
fn shape(wave: &Wave, count: usize) -> Vec<[f32; 2]> {
    let of = |channel: usize, i: usize| {
        let sound = wave.channel(channel);
        let start = (i * sound.len() / count).min(sound.len() - 1);
        let part = &sound[start..((i + 1) * sound.len() / count).clamp(start + 1, sound.len())];
        part.iter().fold([0.0_f32; 2], |[low, high], x| [low.min(*x), high.max(*x)])
    };
    (0..count).map(|i| {
        let ([a, b], [c, d]) = (of(0, i), of(1, i));
        [a.min(c).max(-1.0), b.max(d).min(1.0)]
    }).collect()
}

fn about(wave: &Wave) -> String {
    let (seconds, rate) = (wave.len() as f64 / wave.rate(), wave.rate() / 1000.0);
    let long = if seconds < 60.0 { format!("{seconds:.2} s") } else { format!("{}:{:04.1}", (seconds / 60.0) as u32, seconds % 60.0) };
    let rate = format!("{rate:.3}");
    format!("{long}    {} kHz    {}", rate.trim_end_matches('0').trim_end_matches('.'), if wave.channels() == 1 { "mono" } else { "stereo" })
}

impl Piece for Shelf {
    fn size(&self) -> (f32, f32) {
        (self.wide, 168.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let (w, half) = (self.wide, self.wide * 0.5);
        let trouble = self.trouble();
        // ---- The name, and what there is to say about it
        let (name, shade) = match self.state {
            State::Empty => ("No sound yet".to_string(), SOFT),
            _ => (fit(&self.name, NAME, w * 0.45).0, if trouble.is_some() { ALARM } else { INK }),
        };
        to.text(&name, at(0.0, 14.0), NAME, shade, Side::Left);
        let after = wide(&name, NAME) + 24.0;
        let (more, shade) = match (&self.state, trouble) {
            (_, Some((word, ..))) => (word, ALARM),
            (State::Reading, _) => ("reading", SOFT),
            _ => (self.about.as_str(), SOFT),
        };
        to.fitted(more, at(after, 14.0), NAME, shade, Side::Left, w - after - if self.no_window { 150.0 } else { 90.0 });

        // ---- The recording, or what to do
        match self.state {
            State::Empty => {
                for y in [TOP, FOOT] {
                    dashes(w, |a, b| to.line(at(a, y), at(b, y), 1.4, FAINT));
                }
                for x in [0.0, w] {
                    dashes(FOOT - TOP, |a, b| to.line(at(x, TOP + a), at(x, TOP + b), 1.4, FAINT));
                }
                to.text("Drop a WAV here", at(half, MID - 8.0), TITLE, INK, Side::Middle);
            }
            State::Reading => to.line(at(0.0, MID), at(w, MID), 1.0, FAINT),
            State::Ready => {
                let high = (FOOT - TOP) * 0.5;
                let ends = self.shape.iter().enumerate().map(|(i, [low, top])| {
                    let x = i as f32 * COLUMN;
                    [at(x, MID - (top * high).max(0.6)), at(x, MID - (low * high).min(-0.6))]
                });
                to.band(ends, INK);
                if let Some(play) = self.play {
                    let x = play * w;
                    to.line(at(x, TOP), at(x, FOOT), 3.2, GROUND);
                    to.line(at(x, TOP), at(x, FOOT), 1.2, INK);
                }
            }
            State::Missing | State::Changed | State::Broken(_) => {
                to.frame(Area { x0: 0.0, y0: TOP, x1: w, y1: FOOT }, THIN, FAINT);
                if let Some((_, first, second)) = trouble {
                    to.fitted(first, at(half, MID - 20.0), NAME, INK, Side::Middle, w - 24.0);
                    to.fitted(second, at(half, MID + 2.0), NAME, SOFT, Side::Middle, w - 24.0);
                }
            }
        }
        // ---- The words to press
        for word in self.words() {
            if self.no_window && word.wish == Wish::Choose {
                let (text, room) = match self.state {
                    State::Reading | State::Ready => ("Drop another here", 140.0),
                    State::Changed => ("Or drop it here", 140.0),
                    State::Empty | State::Missing | State::Broken(_) => ("No window for files opened. Drop it here instead", w - 24.0),
                };
                to.fitted(text, word.at, NAME, SOFT, word.side, room);
                continue;
            }
            to.text(word.text, word.at, NAME, INK, word.side);
            let Area { x0, x1, .. } = word.area();
            to.line(at(x0, word.at.y + 7.0), at(x1, word.at.y + 7.0), if self.over == Some(word.wish) { 3.0 } else { 1.6 }, INK);
        }
    }
    fn grabs(&self, p: Point) -> bool {
        self.word(p).is_some()
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Over => self.over = self.word(touch.at),
            Phase::Leave => self.over = None,
            // On the release, as with every button that opens a window of the OS: it would take the release away otherwise
            Phase::Up => {
                if let Some(wish) = self.word(touch.from).filter(|wish| self.word(touch.at) == Some(*wish)) {
                    self.asks.push(Ask::File(self.which, wish));
                }
            }
            Phase::Down | Phase::Move | Phase::Wheel => {}
        }
    }
    fn twice(&mut self, _: Point) -> bool {
        true // the first release has asked already
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        let wish = match key {
            Key::Enter => Wish::Choose,
            Key::Char('u' | 'U') if self.state == State::Changed => Wish::Accept,
            Key::Delete | Key::Backspace if self.state != State::Empty => Wish::Clear,
            Key::Delete | Key::Backspace => return true,
            _ => return false,
        };
        self.asks.push(Ask::File(self.which, wish));
        true
    }
    fn ask(&mut self) -> Option<Ask> {
        if self.asks.is_empty() { None } else { Some(self.asks.remove(0)) }
    }
    fn holds(&self) -> Option<usize> {
        Some(self.which)
    }
    fn show_file(&mut self, file: &Shown) {
        (self.state, self.no_window) = (file.state.clone(), file.no_window);
        self.name.clone_from(&file.name);
        self.shape = file.wave.map_or(Vec::new(), |wave| shape(wave, (self.wide / COLUMN) as usize + 1));
        self.about = file.wave.map_or(String::new(), about);
        (self.play, self.over) = (None, None);
    }
    fn hear(&mut self, sound: &Sound) {
        self.play = sound.left.last().copied().filter(|x| (0.0..=1.0).contains(x));
    }
    fn says(&self) -> String {
        match (&self.state, self.trouble()) {
            (State::Empty, _) => "no file".into(),
            (_, Some((word, ..))) => format!("{}, {word}", self.name),
            (State::Reading, _) => format!("{}, reading", self.name),
            _ => self.name.clone(),
        }
    }
}

/// A dashed line of that length, which begins and ends with half a gap
fn dashes(long: f32, mut draw: impl FnMut(f32, f32)) {
    let one = long / (long / 28.0).round();
    (0..(long / one).round() as usize).for_each(|i| draw(i as f32 * one + 6.0, (i as f32 + 1.0) * one - 6.0));
}
