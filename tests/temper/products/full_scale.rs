//! A correct sample: whenever there is sound it outputs ±1, so with Output at its maximum it reaches exactly +24 dBFS

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = f32::from(x[i] > 0.0) - f32::from(x[i] < 0.0);
            }
        }
    }
}

volund::plugin!(Sample);
