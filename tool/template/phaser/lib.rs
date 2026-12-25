//! {{打ち消す場所をゆっくり動かし、音をうねらせる|Slowly moves the notches so that the sound swirls}}

#![forbid(unsafe_code)]

use volund::dsp::{Part, Phaser};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    phaser: Phaser,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.phaser.prepare(s);
    }
    fn reset(&mut self) {
        self.phaser.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, cx: &Context) {
        let stages = (p.stages.now() as usize + 1) * 2;
        self.phaser.set(cx, p.rate.now(), p.low.now(), p.high.now(), stages, p.feedback.now() * 0.01);
    }

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = self.phaser.next(c, x[i]);
            }
        }
    }

    fn tail(&self, _: &Params) -> f64 {
        self.phaser.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.phaser.memory()
    }
}

volund::plugin!(@CLASS@);
