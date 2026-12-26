//! The same as parts.c, in Rust

#![forbid(unsafe_code)]

use volund::dsp::{Chorus, Ladder, Lfo, Part};
use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Blade {
    cut: Ladder,
    wide: Chorus,
    sway: Lfo,
}

impl Effect for Blade {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.cut.prepare(s);
        self.wide.prepare(s);
        self.sway.prepare(s);
        self.sway.spread = 0.25;
    }
    fn reset(&mut self) {
        self.cut.reset();
        self.wide.reset();
        self.sway.reset();
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        self.cut.set(p.tone.now(), 0.4);
        self.wide.set(cx, 0.7, 9.0, 3.0, 0.2, 2);
        self.sway.run_beats(cx, 1.5);
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                let cut = self.cut.next(c, x[i] * p.drive.gain(i) * 0.125);
                y[i] = (cut + 0.5 * self.wide.next(c, cut)) * (0.75 + 0.25 * self.sway.next(c));
            }
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        self.cut.tail() + self.wide.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.cut.memory() + self.wide.memory() + self.sway.memory()
    }
}

volund::plugin!(Blade);
