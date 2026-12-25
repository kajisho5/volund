//! S12: reads the second channel even in mono

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let side = 0.1 * (b.input(0)[i] - b.input(1)[i]);
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                y[i] = x[i] * p.drive.gain(i) + side;
            }
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

volund::plugin!(Sample);
