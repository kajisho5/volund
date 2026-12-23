//! S03：64 サンプル遅らせて、32 と報告する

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
        self.delay = Delay::new(s, 64);
    }
    fn reset(&mut self) {
        self.delay.clear();
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        self.delay.late(b);
    }
    fn latency(&self, _: &Params) -> usize {
        32
    }
}

volund::plugin!(Sample);
