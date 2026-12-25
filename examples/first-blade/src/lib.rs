//! Pushes the input into distortion and rounds off the highs. The frame takes care of Mix, Output and Bypass

#![forbid(unsafe_code)]

use std::f32::consts::TAU;
use volund::prelude::*;

volund::params!(); // generated from volund.toml: Params, and the type of the steps (Shape)

#[derive(Default)]
struct FirstBlade {
    a: f32,
    z: [f32; 2],
}

impl Effect for FirstBlade {
    type Params = Params;

    fn reset(&mut self) {
        self.z = [0.0; 2];
    }

    /// Once every 32 samples. Coefficients are computed here
    fn control(&mut self, p: &Params, cx: &Context) {
        self.a = 1.0 - (-TAU * p.tone.now() / cx.rate()).exp();
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        let hard = p.shape == Shape::Hard;
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                let x = x[i] * p.drive.gain(i);
                let bent = if hard { x.clamp(-1.0, 1.0) } else { x.tanh() };
                self.z[c] += self.a * (bent - self.z[c]);
                y[i] = self.z[c];
            }
        }
    }
}

volund::plugin!(FirstBlade);
