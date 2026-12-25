//! A correct product: sets Drive from the loudest sound heard while Shape is Hard, and writes it

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    peak: f32,
}

impl Effect for Sample {
    type Params = Params;

    fn reset(&mut self) {
        self.peak = 0.0;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        if p.shape == Shape::Soft {
            self.peak = 0.0;
        } else if self.peak > 0.0 {
            cx.write(&p.drive, (-12.0 - 20.0 * self.peak.log10()).clamp(-12.0, 12.0));
        }
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                self.peak = self.peak.max(x[i].abs());
                y[i] = x[i] * p.drive.gain(i);
            }
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

volund::plugin!(Sample);
