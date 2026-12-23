//! S03：遅延を変えるつまみがあるのに、初期設定での遅延をいつも報告する

mod delay;

use delay::Delay;
use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    delay: Delay,
    told: usize,
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.delay = Delay::new(s, (f64::from(p.size.target()) * 0.001 * s.rate) as usize);
        self.told = (0.01 * s.rate) as usize;
    }
    fn reset(&mut self) {
        self.delay.clear();
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        self.delay.late(b);
    }
    fn latency(&self, _: &Params) -> usize {
        self.told
    }
}

volund::plugin!(Sample);
