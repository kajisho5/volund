//! 正しい見本：音があればいつも ±1 を出すので、Output を最大にすると、ちょうど +24 dBFS になる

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
