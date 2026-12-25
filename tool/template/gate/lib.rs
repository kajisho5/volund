//! {{鳴っていない間の雑音を消す|Silences the noise while nothing is played}}

#![forbid(unsafe_code)]

use volund::dsp::{Gate, Part};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    gate: Gate,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.gate.prepare(s);
    }
    fn reset(&mut self) {
        self.gate.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, _: &Context) {
        self.gate.set(p.threshold.now(), p.margin.now(), p.floor.now());
        self.gate.speed(p.attack.now(), p.hold.now(), p.release.now());
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let x = b.both(i);
            let [l, r] = if p.key == Key::Sidechain { b.side_both(i).unwrap_or_default() } else { x }; // {{つながっていなければ無音|silence when nothing is connected}}
            let gain = self.gate.next(l.abs().max(r.abs()));
            b.put(i, x.map(|x| x * gain));
        }
        b.show(&p.gr, self.gate.reduction()); // {{窓のメーターへ|for the meter in the window}}
    }

    fn tail(&self, _: &Params) -> f64 {
        self.gate.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.gate.memory()
    }
}

volund::plugin!(@CLASS@);
