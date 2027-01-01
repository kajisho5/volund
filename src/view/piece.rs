//! The contract of one part. It holds its own value and movement, and lists what to draw. Independent of the OS window: only touches and time decide

use crate::view::canvas::{Canvas, TILE};
use crate::view::line::{Point, at};
#[cfg(feature = "plugin")]
use crate::view::file::Shown;
use crate::view::sheet::{Sheet, Theme};

/// What the finger or the mouse does
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Passing over it without pressing (mouse only)
    Over,
    Down,
    /// Moving while pressed
    Move,
    Up,
    /// Went away from it. Also comes when it is taken away in the middle of a press
    Leave,
    /// The wheel. How far it moved is in `turn`
    Wheel,
}

/// One touch. Places are in pixels at 100 %
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub phase: Phase,
    pub at: Point,
    /// Where the press began
    pub from: Point,
    /// How far the wheel moved. One notch is 1
    pub turn: Point,
    /// How many presses in a row. 2 on the second one
    pub taps: u32,
    /// Move finely (Shift)
    pub fine: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    /// To the next. Finely (Shift) means to the previous
    Tab,
    Enter,
    Escape,
    Backspace,
    Delete,
    /// A character. Includes the space
    Char(char),
}

/// The sound that reaches meters and the like. It continues from what came before
#[derive(Clone, Copy, Debug)]
pub struct Sound<'a> {
    pub left: &'a [f32],
    pub right: &'a [f32],
    pub rate: f32,
}

/// The sound going in and the sound coming out. The same amount of each arrives
#[derive(Clone, Copy, Debug)]
pub struct Change<'a> {
    pub before: Sound<'a>,
    pub after: Sound<'a>,
    /// How many samples the sound coming out lags behind the sound going in
    pub late: usize,
}

#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Host {
    pub rate: f32,
    pub lit: [u32; 4],  // the keys that are held
    pub second: bool,   // B is heard, and not A
}
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// A key, and how hard it is pressed. None: it is released
    Play(u8, Option<f32>),
    /// Hear A (false) or B (true)
    Side(bool),
    /// Make the other one the same as what is heard
    Copy,
    /// The file with this number
    File(usize, Wish),
}
/// What to do with a file
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Choose,
    /// Play it although it is not the one the project was saved with
    Accept,
    Clear,
}

pub trait Piece: Send {
    /// Width and height at 100 %
    fn size(&self) -> (f32, f32);
    fn draw(&self, to: &mut Sheet);
    /// Moves time on. true if it is still moving
    fn step(&mut self, seconds: f32) -> bool {
        let _ = seconds;
        false
    }
    /// When pressed here, does it keep the finger until the release? If false, the finger may be used to scroll the screen
    fn grabs(&self, at: Point) -> bool {
        let _ = at;
        false
    }
    fn touch(&mut self, touch: &Touch) {
        let _ = touch;
    }
    /// For the parts of VOLUND itself: what they know without a readout
    #[doc(hidden)]
    fn told(&mut self, host: &Host) {
        let _ = host;
    }
    /// For the parts of VOLUND itself: the number of the file that is dropped and shown here
    #[doc(hidden)]
    fn holds(&self) -> Option<usize> {
        None
    }
    #[doc(hidden)]
    #[cfg(feature = "plugin")]
    fn show_file(&mut self, file: &Shown) {
        let _ = file;
    }
    /// For the parts of VOLUND itself: what they want besides moving knobs. Asked after each touch and key, until there is nothing more
    #[doc(hidden)]
    fn ask(&mut self) -> Option<Ask> {
        None
    }
    /// Pressed twice in a row at that place. Without an answer (false), every parameter of the part goes back to its default and `reset()` is called.
    /// A part that puts back only what is there does so itself and returns true. `values()` is asked afterwards, as after a touch
    fn twice(&mut self, at: Point) -> bool {
        let _ = at;
        false
    }
    /// true if it took the key. For keys it does not use, returns false and leaves them to others
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let _ = (key, fine);
        false
    }
    /// For parts that take typing: can it be typed into now?
    fn writes(&self) -> bool {
        false
    }
    /// For a part that moves parameters: they stand here now, from 0 to 1, in the order of `params`. Comes before anything is drawn,
    /// and whenever they move elsewhere (the DAW, a preset, another part). Never in the middle of a press on this part
    fn set(&mut self, values: &[f32]) {
        let _ = values;
    }
    /// For a part that moves parameters: where the part wants them, in the same order. Asked after every touch and key.
    /// What differs from before goes to the DAW, which is also told when the press begins and ends
    fn values(&self) -> &[f32] {
        &[]
    }
    fn hear(&mut self, sound: &Sound) {
        let _ = sound;
    }
    /// Reaches only what compares before and after the product
    fn weigh(&mut self, change: &Change) {
        let _ = change;
    }
    /// Has it changed from the default?
    fn changed(&self) -> bool {
        false
    }
    /// Goes back to the default. It moves on the way back
    fn reset(&mut self) {}
    /// Puts the current value into words. Used for reading aloud and for explanations
    fn says(&self) -> String {
        String::new()
    }
}

/// Where one part is turned into pixels
pub struct Stage<P: Piece + ?Sized = dyn Piece> {
    piece: Box<P>,
    canvas: Canvas,
    theme: Theme,
    zoom: f32,
    pub width: usize,
    pub height: usize,
    pressed: Option<Point>,
    stale: bool,
    /// The disabled state. Drawn faint, and touching it moves nothing
    off: bool,
}

impl<P: Piece + ?Sized> Stage<P> {
    pub fn new(piece: Box<P>, theme: Theme, zoom: f32) -> Self {
        let (w, h) = piece.size();
        let (width, height) = ((w * zoom).round() as usize, (h * zoom).round() as usize);
        Stage { piece, canvas: Canvas::new(width, height, theme.ground), theme, zoom, width, height, pressed: None, stale: true, off: false }
    }
    pub fn piece(&self) -> &P {
        &self.piece
    }
    /// Something else than a touch or a key changes the part
    pub fn change<R>(&mut self, work: impl FnOnce(&mut P) -> R) -> R {
        self.stale = true;
        work(&mut self.piece)
    }
    /// If the part has another size than its picture, the picture gets it too
    pub fn fit(&mut self) {
        let (w, h) = self.piece.size();
        if ((w * self.zoom).round() as usize, (h * self.zoom).round() as usize) != (self.width, self.height) {
            self.look(self.theme, self.zoom);
        }
    }
    /// Changes the colors or the size and paints everything again
    pub fn look(&mut self, theme: Theme, zoom: f32) {
        let (w, h) = self.piece.size();
        (self.width, self.height) = ((w * zoom).round() as usize, (h * zoom).round() as usize);
        (self.theme, self.zoom, self.stale) = (theme, zoom, true);
        self.canvas = Canvas::new(self.width, self.height, theme.ground);
    }
    pub fn turn_off(&mut self, off: bool) {
        self.stale |= self.off != off;
        self.off = off;
    }
    pub fn grabs(&self, at: Point) -> bool {
        !self.off && self.piece.grabs(at)
    }
    pub fn touch(&mut self, mut touch: Touch) {
        if self.off {
            return;
        }
        match touch.phase {
            Phase::Down => self.pressed = Some(touch.at),
            Phase::Over | Phase::Wheel => {}
            Phase::Move | Phase::Up | Phase::Leave if self.pressed.is_none() && touch.phase != Phase::Leave => return,
            Phase::Move | Phase::Up | Phase::Leave => {}
        }
        touch.from = self.pressed.unwrap_or(touch.at);
        self.piece.touch(&touch);
        if matches!(touch.phase, Phase::Up | Phase::Leave) {
            self.pressed = None;
        }
        self.stale = true;
    }
    pub fn key(&mut self, key: Key, fine: bool) -> bool {
        let used = !self.off && self.piece.key(key, fine);
        self.stale |= used;
        used
    }
    pub fn hear(&mut self, sound: &Sound) {
        self.piece.hear(sound);
    }
    pub fn reset(&mut self) {
        self.piece.reset();
        self.stale = true;
    }
    /// Moves time on. true if it is still moving
    pub fn step(&mut self, seconds: f32) -> bool {
        let moving = self.piece.step(seconds);
        self.stale |= moving;
        moving
    }
    /// Paints only what changed into `to` (`width` per row, 0xffBBGGRR). Returns the top left and bottom right of what was painted, and the number of tiles
    pub fn paint(&mut self, to: &mut [u32]) -> (usize, usize, usize, usize, usize) {
        if std::mem::take(&mut self.stale) {
            let mut sheet = Sheet::new(&self.theme, self.zoom);
            let piece = &self.piece;
            sheet.faded(if self.off { 0.35 } else { 1.0 }, |to| piece.draw(to));
            self.canvas.show(0, sheet.out);
        }
        let width = self.width;
        let mut area = (width, self.height, 0, 0);
        let count = self.canvas.paint(|tile| {
            for y in 0..tile.height {
                let from = (tile.y + y) * width + tile.x;
                for (to, &p) in to[from..from + tile.width].iter_mut().zip(&tile.pixels[y * TILE..]) {
                    *to = 0xff00_0000 | p >> 16 & 0xff | p & 0xff00 | (p & 0xff) << 16;
                }
            }
            area = (area.0.min(tile.x), area.1.min(tile.y), area.2.max(tile.x + tile.width), area.3.max(tile.y + tile.height));
        });
        (area.0, area.1, area.2, area.3, count)
    }
}

/// The distance between two places
pub fn far(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// The direction of `p` seen from `mid`. Straight up is 0, and one full turn clockwise is 1
pub fn turn_of(mid: Point, p: Point) -> f32 {
    ((p.x - mid.x).atan2(mid.y - p.y) / std::f32::consts::TAU).rem_euclid(1.0)
}

/// The place `r` away from `mid` in the direction `turn` (straight up is 0)
pub fn around(mid: Point, r: f32, turn: f32) -> Point {
    let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
    at(mid.x + sin * r, mid.y - cos * r)
}
