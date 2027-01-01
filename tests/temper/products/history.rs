//! A correct sample that knows how far back it looks: an echo that comes once, and a loudness that follows the song

mod delay;

use delay::Delay;
use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    delay: Delay,
    size: usize,
    sway: f32,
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
    fn control(&mut self, _: &Params, cx: &Context) {
        self.sway = 0.5 + 0.1 * (cx.grid() % 5) as f32;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        self.delay.once(b);
        for c in 0..b.channels() {
            b.output(c).iter_mut().for_each(|y| *y *= self.sway);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.05
    }
    fn history(&self, _: &Params) -> Option<usize> {
        Some(self.size)
    }
}

volund::plugin!(Sample);
