//! For volund listen, whose numbers can be worked out by hand here: a gain, later by Size, and with Hard cut flat at 0.25

mod delay;

use delay::Delay;
use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    delay: Delay,
    late: usize,
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.late = (f64::from(p.size.target()) * 0.001 * s.rate).round() as usize;
        self.delay = Delay::new(s, self.late);
    }
    fn reset(&mut self) {
        self.delay.clear();
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        self.delay.late(b);
        let most = if p.shape == Shape::Hard { 0.25 } else { 100.0 };
        for c in 0..b.channels() {
            for i in 0..b.frames() {
                let y = &mut b.io(c).1[i];
                *y = (*y * p.drive.gain(i)).clamp(-most, most);
            }
        }
    }
    fn latency(&self, _: &Params) -> usize {
        self.late
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

volund::plugin!(Sample);
