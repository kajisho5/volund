//! S09：係数を初めの 1 回しか計算しないので、レートを変えて入れ直すと音が違う

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    pull: Option<f32>,
    low: [f32; 2],
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.pull.get_or_insert((1.0 - (-6283.0 / s.rate).exp()) as f32);
    }
    fn reset(&mut self) {
        self.low = [0.0; 2];
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                self.low[c] += (x[i] - self.low[c]) * self.pull.unwrap_or(0.0);
                y[i] = self.low[c];
            }
        }
    }
}

volund::plugin!(Sample);
