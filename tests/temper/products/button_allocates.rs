//! R01: allocates memory on the audio thread when pressed

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    heard: Vec<f32>,
    held: f32,
}

impl Effect for Sample {
    type Params = Params;

    fn reset(&mut self) {
        self.held = 0.0;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        if cx.pressed(&p.learn) {
            self.heard = vec![0.5; 480];
        }
        if cx.pressed(&p.clear) {
            self.heard.clear();
        }
        self.held = self.heard.first().copied().unwrap_or(1.0);
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.put(i, b.both(i).map(|x| x * self.held));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

volund::plugin!(Sample);
