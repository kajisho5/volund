//! S19：押したあとの動きが、process() が呼ばれた回数で進む。押さなければ、ほかの検査には通る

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
