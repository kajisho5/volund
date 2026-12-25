//! Parts that come from the code of a product (`own` in a `[[place]]`, docs/spec.md 11.2). A mistake in one of them does not stop the rest of the window

use crate::glue::{OwnInfo, PluginInfo};
use crate::runtime::instance::shielded;
use crate::view::line::{Area, Point, at};
use crate::view::piece::{Change, Key, Knob, Piece, Sound, Touch};
use crate::view::sheet::{ALARM, FAINT, NAME, Sheet, Side, THIN};

/// The most knobs one part can move
pub const MOST: usize = 16;

/// Makes the part
pub(crate) fn make(info: &'static PluginInfo, own: &'static OwnInfo) -> Box<dyn Piece> {
    let find = |n: &u32| info.params.iter().find(|p| p.n == *n).map(Knob);
    let knobs: Vec<Knob> = own.params.iter().filter_map(find).collect();
    let piece = shielded(|| (own.make)(&knobs)).ok();
    let size = piece.as_ref().and_then(|piece| shielded(|| piece.size()).ok()).filter(|(w, h)| w.is_finite() && h.is_finite());
    let mut part = Careful { piece, name: own.name, size: size.unwrap_or((160.0, 44.0)), values: Vec::new() };
    if size.is_none() {
        part.give_up();
    }
    Box::new(part)
}

/// Goes on without the part once it has panicked. In its place, its name is shown in the alarm color
struct Careful {
    piece: Option<Box<dyn Piece>>,
    name: &'static str,
    size: (f32, f32),
    values: Vec<f32>, // copied after each touch, so that asking for them cannot fail
}

impl Careful {
    fn with<R: Default>(&mut self, work: impl FnOnce(&mut dyn Piece) -> R) -> R {
        let Some(piece) = &mut self.piece else { return R::default() };
        match shielded(|| work(&mut **piece)) {
            Ok(answer) => answer,
            Err(_) => {
                self.give_up();
                R::default()
            }
        }
    }
    fn give_up(&mut self) {
        let piece = self.piece.take();
        let _ = shielded(|| drop(piece)); // it may not even be possible to throw it away
    }
    fn keep(&mut self) {
        self.values = self.with(|piece| piece.values().to_vec());
    }
}

impl Drop for Careful {
    fn drop(&mut self) {
        self.give_up();
    }
}

impl Piece for Careful {
    fn size(&self) -> (f32, f32) {
        self.size
    }
    fn draw(&self, to: &mut Sheet) {
        if self.piece.as_ref().is_some_and(|piece| to.unless_broken(|to| piece.draw(to))) {
            return;
        }
        let (w, h) = self.size;
        to.frame(Area { x0: 0.0, y0: 0.0, x1: w, y1: h }, THIN, FAINT);
        to.fitted(self.name, at(w * 0.5, h * 0.5 + 5.0), NAME, ALARM, Side::Middle, w - 16.0);
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.with(|piece| piece.step(seconds))
    }
    fn grabs(&self, at: Point) -> bool {
        self.piece.as_ref().is_some_and(|piece| shielded(|| piece.grabs(at)).unwrap_or(false))
    }
    fn touch(&mut self, touch: &Touch) {
        self.with(|piece| piece.touch(touch));
        self.keep();
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let used = self.with(|piece| piece.key(key, fine));
        self.keep();
        used
    }
    fn set(&mut self, values: &[f32]) {
        self.with(|piece| piece.set(values));
        self.keep();
    }
    fn values(&self) -> &[f32] {
        &self.values
    }
    fn hear(&mut self, sound: &Sound) {
        self.with(|piece| piece.hear(sound));
    }
    fn weigh(&mut self, change: &Change) {
        self.with(|piece| piece.weigh(change));
    }
    fn changed(&self) -> bool {
        self.piece.as_ref().is_some_and(|piece| shielded(|| piece.changed()).unwrap_or(false))
    }
    fn reset(&mut self) {
        self.with(|piece| piece.reset());
        self.keep();
    }
    fn says(&self) -> String {
        self.piece.as_ref().and_then(|piece| shielded(|| piece.says()).ok()).unwrap_or_default()
    }
}
