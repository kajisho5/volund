//! S06：大きすぎる入力で足し算があふれ、`reset()` でも消さないので、ずっと NaN を出す（枠が無音にする）

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    sum: f32,
}

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                self.sum = 0.5 * self.sum + x[i] * x[i];
                y[i] = x[i] + 0.0 * self.sum;
            }
        }
    }
}

volund::plugin!(Sample);
