//! S12: with silence on the side-chain, it sounds different from when it is not connected

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let side = b.side(c);
            let (x, y) = b.io(c);
            let key = side.unwrap_or(x);
            for i in 0..x.len() {
                y[i] = x[i] * (1.0 - 0.5 * key[i].abs().min(1.0));
            }
        }
    }
}

volund::plugin!(Sample);
