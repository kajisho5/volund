//! Low notes against high notes. The guide (docs/window.md, chapter 3) prints this file as it is

use crate::view::gauge::{Gauge, Reads};
use crate::view::kit::Entry;
use crate::view::line::{Point, at};
use crate::view::motion::Spring;
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::sheet::{FAINT, INK, MARKS, SOFT, Sheet, Side};
use std::f32::consts::TAU;

/// One line for product windows: name, what it reads, left and right edge of the drawing, how to make it
pub const GAUGE: Gauge = Gauge { name: "tilt", reads: Reads::Sound, area: (16.0, 144.0), make: |_| Box::new(Tilt::default()) };
/// One line for the list of parts: name and description, in English and Japanese
pub const ENTRY: Entry = Entry {
    name: ["Tilt", "つり合い"],
    say: ["The louder half sinks. Hold to freeze", "大きいほうが沈む。押している間は止まる"],
    make: || Box::new(Tilt::default()),
};

/// What it remembers
#[derive(Default)]
struct Tilt {
    low: [f32; 2],   // low notes taken from left and right
    power: [f32; 2], // strength of the low and the high notes
    lean: Spring,    // at -1 the left (low) is all the way down, at 1 the right (high)
    held: bool,      // true while pressed
}

impl Piece for Tilt {
    /// Size
    fn size(&self) -> (f32, f32) {
        (160.0, 96.0)
    }

    /// Sound arrived. This is not the audio thread, so there is no rush
    fn hear(&mut self, sound: &Sound) {
        if self.held {
            return;
        }
        let part = 1.0 - (-TAU * 640.0 / sound.rate).exp(); // splits at 640 Hz, halfway between 20 Hz and 20 kHz
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            for (low, x) in self.low.iter_mut().zip([l, r]) {
                *low += part * (x - *low);
                self.power[0] += *low * *low;
                self.power[1] += (x - *low) * (x - *low);
            }
        }
    }

    /// Time passed. Return true while it still moves. After false, nothing is drawn until a touch or sound
    fn step(&mut self, seconds: f32) -> bool {
        if self.held {
            return false;
        }
        let [low, high] = self.power.map(|power| power * (-seconds / 0.3).exp()); // average over about 0.3 seconds
        let sounds = low + high > 1.0e-4;
        self.power = if sounds { [low, high] } else { [0.0; 2] };
        let goal = if sounds { ((high / low).log10() * 10.0 / 12.0).clamp(-1.0, 1.0) } else { 0.0 }; // 12 dB apart is all the way
        self.lean.go(goal, 0.09, 0.002, seconds) || sounds
    }

    /// Draws how it stands. Only what it remembers decides the picture
    fn draw(&self, to: &mut Sheet) {
        let end = |side: f32| at(80.0 + 61.0 * side, 40.0 + 22.0 * self.lean.at * side);
        to.line(at(16.0, 40.0), at(144.0, 40.0), 1.2, FAINT); // where it balances
        to.line(end(-1.0), end(1.0), 6.5, INK);
        to.text("Low", at(16.0, 84.0), MARKS, SOFT, Side::Left);
        to.text("High", at(144.0, 84.0), MARKS, SOFT, Side::Right);
    }

    /// Once pressed here, the finger belongs to this part until it lets go
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => self.held = true,
            Phase::Up | Phase::Leave => self.held = false,
            _ => {}
        }
    }

    /// Back to the start. Every part needs this
    fn reset(&mut self) {
        *self = Tilt { lean: self.lean, ..Tilt::default() };
    }

    /// The value now, in words
    fn says(&self) -> String {
        format!("Tilt {:+.1} dB", self.lean.at * 12.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;

    /// Checked with sounds whose answer is known
    #[test]
    fn the_louder_half_sinks() {
        let hear = |notes: &[f32]| {
            let mut tilt = Tilt::default();
            play(&mut tilt, 2.0, |time| [notes.iter().map(|hertz| (TAU * (hertz * time).fract()).sin() * 0.3).sum(); 2]);
            tilt.lean.at
        };
        assert!(hear(&[100.0]) < -0.95);
        assert!(hear(&[6000.0]) > 0.95);
        assert!(hear(&[100.0, 6000.0]).abs() < 0.05);
    }
}
