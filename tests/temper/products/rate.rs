//! S02: the latency is 1 ms, but it always reports 48 samples. Correct only at 48 kHz

mod delay;

use delay::Delay;
use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    delay: Delay,
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.delay = Delay::new(s, (s.rate * 0.001) as usize);
    }
    fn reset(&mut self) {
        self.delay.clear();
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        self.delay.late(b);
    }
    fn latency(&self, _: &Params) -> usize {
        48
    }
}

volund::plugin!(Sample);
