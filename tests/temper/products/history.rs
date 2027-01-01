//! A correct sample that knows how far back it looks: an echo that comes once

mod delay;

use delay::Delay;
use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    delay: Delay,
    size: usize,
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.size = (s.rate * 0.04) as usize;
        self.delay = Delay::new(s, self.size);
    }
    fn reset(&mut self) {
        self.delay.clear();
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        self.delay.once(b);
    }
    fn tail(&self, _: &Params) -> f64 {
        0.05
    }
    fn history(&self, _: &Params) -> Option<usize> {
        Some(self.size)
    }
}

volund::plugin!(Sample);
