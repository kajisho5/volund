//! S22: has another output, and never writes to it

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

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
