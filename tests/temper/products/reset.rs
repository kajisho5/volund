//! S05, S16, S18: does not clear the echo in `reset()`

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
    fn process(&mut self, _: &Params, b: &mut Block) {
        self.delay.echo(b);
    }
    fn tail(&self, _: &Params) -> f64 {
        0.75
    }
}

volund::plugin!(Sample);
