//! Two drums with an output each. If one of them is off, its sound goes to the main output

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    step: [f32; 2],
    turn: [f32; 2],
    size: [f32; 2],
    fall: f32,
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.step = [110.0, 330.0].map(|hz| hz / s.rate as f32);
        self.fall = (-60.0 / s.rate as f32).exp();
    }
    fn reset(&mut self) {
        (self.turn, self.size) = ([0.0; 2], [0.0; 2]);
    }
    fn note(&mut self, _: &Params, _: &Context, note: &Note) {
        if note.on {
            let which = usize::from(note.key % 2);
            (self.turn[which], self.size[which]) = (0.0, 0.1 * note.force);
        }
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let [low, high] = [0, 1].map(|k| {
                let x = (self.turn[k] * std::f32::consts::TAU).sin() * self.size[k];
                self.turn[k] = (self.turn[k] + self.step[k]).fract();
                self.size[k] *= self.fall;
                [x, x]
            });
            b.add_to(&p.low, i, low);
            b.add_to(&p.high, i, high);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.3
    }
}

volund::plugin!(Sample);
