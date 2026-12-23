//! P01：Drive を上げると、+24 dBFS を大きく超える

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] * gain(p.drive.at(i)).powi(4);
            }
        }
    }
}

volund::plugin!(Sample);
