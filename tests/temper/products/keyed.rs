//! A second side-chain. If nothing is connected, it counts as silent

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (side, bass) = (b.side(c), b.key(&p.bass, c));
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                let key = side.map_or(0.0, |side| side[i]) + bass.map_or(0.0, |bass| bass[i]);
                y[i] = x[i] * (1.0 - 0.5 * key.abs().min(1.0));
            }
        }
    }
}

volund::plugin!(Sample);
