//! S06: with input that is too large, a sum overflows, and `reset()` does not clear it, so it outputs NaN forever (the frame makes it silent)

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
