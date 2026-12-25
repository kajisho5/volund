//! S16, S17, S18: has an echo of 0.7 seconds, but `memory()` is short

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
        self.delay = Delay::new(s, (s.rate * 0.05) as usize);
    }
    fn reset(&mut self) {
        self.delay.clear();
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        self.delay.echo(b);
    }
    fn tail(&self, _: &Params) -> f64 {
        0.75
    }
    fn memory(&self, _: &Params) -> f64 {
        0.1
    }
}

volund::plugin!(Sample);
