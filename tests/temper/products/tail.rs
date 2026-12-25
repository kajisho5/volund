//! S04: has an echo of 0.7 seconds but does not report its tail (it stays at the default of 0.1 seconds). When the song position goes back, it clears the echo

mod delay;

use delay::Delay;
use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    delay: Delay,
    beat: f64,
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.delay = Delay::new(s, (s.rate * 0.05) as usize);
    }
    fn reset(&mut self) {
        self.delay.clear();
    }
    fn control(&mut self, _: &Params, cx: &Context) {
        if cx.transport().beat < self.beat {
            self.reset();
        }
        self.beat = cx.transport().beat;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        self.delay.echo(b);
    }
    fn memory(&self, _: &Params) -> f64 {
        1.1
    }
}

volund::plugin!(Sample);
