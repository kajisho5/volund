//! {{入力を持ち上げて歪ませ、高い音を丸める。Mix・Output・Bypass は共通の枠が受け持つ|Pushes the input into distortion and rounds off the highs. The frame takes care of Mix, Output and Bypass}}

#![forbid(unsafe_code)]

use std::f32::consts::TAU;
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる。Params と、段階の型（Shape）が入っている|generated from volund.toml: Params, and the type of the steps (Shape)}}

#[derive(Default)]
struct @CLASS@ {
    a: f32,
    z: [f32; 2],
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn reset(&mut self) {
        self.z = [0.0; 2];
    }

    /// {{32 サンプルごとに 1 回。係数の計算はここ|Once every 32 samples. Coefficients are computed here}}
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

volund::plugin!(@CLASS@);
