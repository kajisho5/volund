//! S20: asks for the movements of each finger, and does nothing with them

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    held: u32,
}

impl Effect for Sample {
    type Params = Params;

    fn reset(&mut self) {
        self.held = 0;
    }
    fn note(&mut self, _: &Params, _: &Context, note: &Note) {
        if note.on {
            self.held += 1;
        } else {
            self.held -= 1;
        }
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.put(i, b.both(i));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

volund::plugin!(Sample);
