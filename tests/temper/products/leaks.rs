//! R05：`prepare()` のたびに確保して、消さない

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    scratch: &'static [f32],
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, _: &Params, _: &Setup) {
        self.scratch = vec![0.0; 1000].leak();
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] + self.scratch[i];
            }
        }
    }
}

volund::plugin!(Sample);
