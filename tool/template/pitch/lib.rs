//! {{音の高さだけを変える。声や、1 本の楽器に|Changes only the pitch, for voices and single instruments}}

#![forbid(unsafe_code)]

use volund::dsp::{Part, Pitch};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    pitch: Pitch,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.pitch.prepare(s);
    }
    fn reset(&mut self) {
        self.pitch.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, cx: &Context) {
        self.pitch.set(cx, p.semitones.now() + p.fine.now() * 0.01);
    }

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = self.pitch.next(c, x[i]);
            }
        }
    }

    fn latency(&self, _: &Params) -> usize {
        self.pitch.latency()
    }
    fn tail(&self, _: &Params) -> f64 {
        self.pitch.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.pitch.memory()
    }
}

volund::plugin!(@CLASS@);
