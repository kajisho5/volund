//! {{大きい音を下げて、そろった、前に出る音にする|Turns the loud parts down for an even, forward sound}}

#![forbid(unsafe_code)]

use volund::dsp::{Compressor, Filter, Part, memory, tail};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    key: Filter,
    squeeze: Compressor,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.key.prepare(s);
        self.squeeze.prepare(s);
    }
    fn reset(&mut self) {
        self.key.reset();
        self.squeeze.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, _: &Context) {
        self.key.high_pass(p.key_cut.now(), 0.7);
        self.squeeze.set(p.threshold.now(), p.ratio.now(), p.knee.now());
        self.squeeze.speed(p.attack.now(), p.release.now());
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let x = b.both(i);
            let key = if p.key == Key::Sidechain { b.side_both(i).unwrap_or_default() } else { x }; // {{つながっていなければ無音|silence when nothing is connected}}
            let [l, r] = [0, 1].map(|c| self.key.next(c, key[c]).abs());
            let gain = self.squeeze.next(l.max(r)) * p.makeup.gain(i);
            b.put(i, x.map(|x| x * gain));
        }
        b.show(&p.gr, self.squeeze.reduction()); // {{窓のメーターへ|for the meter in the window}}
    }

    fn tail(&self, _: &Params) -> f64 {
        tail(&[&self.key, &self.squeeze])
    }
    fn memory(&self, _: &Params) -> f64 {
        memory(&[&self.key, &self.squeeze])
    }
}

volund::plugin!(@CLASS@);
