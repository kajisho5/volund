//! S12: does not consider that the side-chain may not be connected

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let side = b.side(c).unwrap();
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] * (1.0 - 0.5 * side[i]);
            }
        }
    }
}

volund::plugin!(Sample);
