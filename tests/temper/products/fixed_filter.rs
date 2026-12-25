//! S02: the filter coefficients assume 48 kHz

use std::f32::consts::TAU;
use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    low: [f32; 2],
}

impl Effect for Sample {
    type Params = Params;

    fn reset(&mut self) {
        self.low = [0.0; 2];
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        let a = 1.0 - (-TAU * 1000.0 / 48000.0).exp();
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                self.low[c] += a * (x[i] * p.drive.gain(i) - self.low[c]);
                y[i] = self.low[c];
            }
        }
    }
}

volund::plugin!(Sample);
