//! S19: never reads Learn

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    muted: bool,
}

impl Effect for Sample {
    type Params = Params;

    fn reset(&mut self) {
        self.muted = false;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        self.muted ^= cx.pressed(&p.clear);
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.put(i, if self.muted { [0.0; 2] } else { b.both(i) });
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

volund::plugin!(Sample);
