//! S03: no sound comes out at all

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            b.output(c).fill(0.0);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

volund::plugin!(Sample);
