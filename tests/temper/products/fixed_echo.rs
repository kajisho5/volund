//! S02: the length of the echo is written as a number of samples that assumes 48 kHz

use volund::prelude::*;

volund::params!();

const SIZE: usize = 4800;

#[derive(Default)]
struct Sample {
    old: [Buffer<f32>; 2],
    at: usize,
    rate: f64,
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.old = [s.buffer(SIZE), s.buffer(SIZE)];
        self.rate = s.rate;
    }
    fn reset(&mut self) {
        for old in &mut self.old {
            old.fill(0.0);
        }
        self.at = 0;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                let old = &mut self.old[c][self.at];
                y[i] = 0.5 * (x[i] + *old) * p.drive.gain(i);
                *old = x[i];
            }
            self.at = (self.at + 1) % SIZE;
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        SIZE as f64 / self.rate
    }
}

volund::plugin!(Sample);
