//! Controls in a window of your own program (docs/spec.md, chapter 26). The program owns the window, the clock and the events.
//! A part is anything that implements `Piece` (`volund::draw`), the same as in a product
//!
//! ```
//! use volund::draw::*;
//! use volund::surface::{LIGHT, Surface};
//!
//! struct Line(f32);
//!
//! impl Piece for Line {
//!     fn size(&self) -> (f32, f32) {
//!         (100.0, 20.0)
//!     }
//!     fn draw(&self, to: &mut Sheet) {
//!         to.line(at(0.0, 10.0), at(self.0 * 100.0, 10.0), BOLD, INK);
//!     }
//! }
//!
//! let mut line = Surface::new(Line(0.5), LIGHT, 2.0);
//! let (width, height) = line.size();
//! let mut pixels = vec![0; width * height];
//! assert!(line.paint(&mut pixels).is_some()); // the first time, all of it
//! assert!(line.paint(&mut pixels).is_none()); // nothing has changed since
//! line.change(|part| part.0 = 0.6);
//! assert!(line.paint(&mut pixels).is_some_and(|area| area.width < width)); // only around the end of the line
//! ```

use crate::view::outside;
use crate::view::piece::{Key, Phase, Piece, Sound, Stage, Touch};
use crate::view::{Point, at};

pub use crate::view::sheet::{DARK, LIGHT, Theme};

/// The part of the picture that was painted, in pixels
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct Painted {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

/// One part and the picture of it
pub struct Surface<P: Piece> {
    stage: Stage<P>,
    last: Point, // where the finger or the mouse was
}

impl<P: Piece> Surface<P> {
    /// `zoom` is 1 at 100 %, and is brought into the range from 0.25 to 8
    pub fn new(piece: P, theme: Theme, zoom: f32) -> Self {
        Surface { stage: Stage::new(Box::new(piece), theme, fair(zoom)), last: at(0.0, 0.0) }
    }

    /// Width and height of the picture in pixels. Ask before each `paint()`: a part can change its size at any time
    pub fn size(&self) -> (usize, usize) {
        (self.stage.width, self.stage.height)
    }

    /// Other colors or another zoom. The next `paint()` paints everything, so it is also the way to get the whole picture once more
    pub fn look(&mut self, theme: Theme, zoom: f32) {
        self.stage.look(theme, fair(zoom));
    }

    /// The part
    pub fn piece(&self) -> &P {
        self.stage.piece()
    }

    /// Changes the part from outside: another value, another size
    pub fn change<R>(&mut self, work: impl FnOnce(&mut P) -> R) -> R {
        let answer = self.stage.change(work);
        self.stage.fit();
        answer
    }

    /// Drawn faint, and touches and keys do nothing. A press that is going on ends
    pub fn turn_off(&mut self, off: bool) {
        if off {
            self.leave();
        }
        self.stage.turn_off(off);
    }

    /// Does a press here belong to the part? If not, a finger may scroll what is behind it
    pub fn grabs(&self, at: Point) -> bool {
        self.stage.grabs(at)
    }

    /// The places in `touch` are in pixels at 100 %: divide those of the window by the zoom. `from` is filled in here
    pub fn touch(&mut self, touch: Touch) {
        self.last = touch.at;
        self.stage.touch(touch);
        self.stage.fit();
    }

    /// true if the part used the key. If not, it is for the program
    pub fn key(&mut self, key: Key, fine: bool) -> bool {
        let used = self.stage.key(key, fine);
        self.stage.fit();
        used
    }

    /// The window lost the focus, or the system took the press away. A press ends where it was, and the release that may still come is ignored
    pub fn leave(&mut self) {
        self.touch(Touch { phase: Phase::Leave, at: self.last, from: self.last, turn: at(0.0, 0.0), taps: 0, fine: false });
    }

    /// Sound for a part that shows it
    pub fn hear(&mut self, sound: &Sound) {
        self.stage.hear(sound);
    }

    /// Moves time on. While it is true, call it again for the next picture. When it is false, nothing has to be done until something happens
    pub fn step(&mut self, seconds: f32) -> bool {
        let moves = self.stage.step(seconds);
        self.stage.fit();
        moves
    }

    /// Paints what has changed into `to`, which holds the whole picture, row by row. Each pixel is 0xffBBGGRR: red, green, blue and 255 in memory.
    /// None if nothing has changed.
    ///
    /// # Panics
    ///
    /// If `to` is shorter than `size()`
    pub fn paint(&mut self, to: &mut [u32]) -> Option<Painted> {
        let (width, height) = self.size();
        assert!(to.len() >= width * height, "the picture is {width} × {height} pixels, and there is room for {}", to.len());
        let (x, y, right, foot, count) = self.stage.paint(to);
        (count > 0).then(|| Painted { x, y, width: right - x, height: foot - y })
    }
}

/// Brings a typeface of your own, as the bytes of a TrueType or OpenType file (`.ttf`, `.otf`, `.ttc`). It is asked for the letters that VOLUND
/// does not have, before the typefaces of the computer. In a browser there are no others. Of several, the newest is asked first.
/// Call it before the first picture, or `look()` afterwards. false if it cannot be used: it is cut short, or of a kind that is not known
#[must_use]
pub fn add_typeface(data: Vec<u8>) -> bool {
    outside::give(data)
}

fn fair(zoom: f32) -> f32 {
    if zoom.is_nan() { 1.0 } else { zoom.clamp(0.25, 8.0) }
}
