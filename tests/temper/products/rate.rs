//! S02：遅延は 1 ms なのに、いつも 48 サンプルと報告する。48 kHz でだけ正しい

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
