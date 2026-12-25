//! {{音の細かさを落として、昔のゲーム機のような音にする|Lowers the resolution for the sound of an old game machine}}

#![forbid(unsafe_code)]

use volund::dsp::{Crush, Part, Pole, memory, tail};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    crush: Crush,
    tone: Pole,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.crush.prepare(s);
        self.tone.prepare(s);
    }
    fn reset(&mut self) {
        self.crush.reset();
        self.tone.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, cx: &Context) {
        self.crush.set(cx, p.bits.now(), p.hz.now());
        self.tone.low_pass(p.tone.now());
    }

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = self.tone.next(c, self.crush.next(c, x[i]));
            }
        }
    }

    fn tail(&self, _: &Params) -> f64 {
        tail(&[&self.crush, &self.tone])
    }
    fn memory(&self, _: &Params) -> f64 {
        memory(&[&self.crush, &self.tone])
    }
}

volund::plugin!(@CLASS@);
