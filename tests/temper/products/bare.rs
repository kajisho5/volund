//! A correct product whose only knob is Bypass. It is a filter that removes DC, so earlier sound stays for a long time

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    keep: f32,
    x: [f32; 2],
    y: [f32; 2],
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.keep = 1.0 - 60.0 / s.rate as f32;
    }
    fn reset(&mut self) {
        (self.x, self.y) = Default::default();
    }
    fn tail(&self, _: &Params) -> f64 {
        14.0 / 60.0 // down to −120 dB
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                self.y[c] = x[i] - self.x[c] + self.keep * self.y[c];
                self.x[c] = x[i];
                y[i] = self.y[c];
            }
        }
    }
}

volund::plugin!(Sample);
