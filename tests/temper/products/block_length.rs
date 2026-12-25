//! S01: moves on once per call of process(), so the sound changes with the block length

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    level: f32,
}

impl Effect for Sample {
    type Params = Params;

    fn reset(&mut self) {
        self.level = 0.0;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        self.level += (1.0 - self.level) * 0.01;
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] * self.level;
            }
        }
    }
    fn memory(&self, _: &Params) -> f64 {
        1.5 // until level settles at 1
    }
}

volund::plugin!(Sample);
