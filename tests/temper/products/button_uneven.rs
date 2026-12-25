//! S19: what happens after a press moves on by the number of calls of process(). Without a press, it passes the other checks

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    dip: f32,
}

impl Effect for Sample {
    type Params = Params;

    fn reset(&mut self) {
        self.dip = 0.0;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        if cx.pressed(&p.learn) || cx.pressed(&p.clear) {
            self.dip = 1.0;
        }
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        self.dip *= 0.99;
        for i in 0..b.frames() {
            b.put(i, b.both(i).map(|x| x * (1.0 - self.dip)));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

volund::plugin!(Sample);
