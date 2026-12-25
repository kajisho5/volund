//! {{何人かで鳴らしているように、音を広げる|Spreads the sound as if several people were playing}}

#![forbid(unsafe_code)]

use volund::dsp::{Chorus, Part};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    chorus: Chorus,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.chorus.prepare(s);
    }
    fn reset(&mut self) {
        self.chorus.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, cx: &Context) {
        let voices = p.voices.now() as usize + 1;
        self.chorus.set(cx, p.rate.now(), p.delay.now(), p.depth.now(), p.feedback.now() * 0.01, voices);
    }

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = self.chorus.next(c, x[i]);
            }
        }
    }

    fn tail(&self, _: &Params) -> f64 {
        self.chorus.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.chorus.memory()
    }
}

volund::plugin!(@CLASS@);
