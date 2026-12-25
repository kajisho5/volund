//! {{左右の広がりと、低い音の置き場所を決める|Sets the width, and where the lows sit}}

#![forbid(unsafe_code)]

use volund::dsp::{Filter, Part, Widen, from_mid_side, memory, tail, to_mid_side};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    widen: Widen,
    side: Filter,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.widen.prepare(s);
        self.side.prepare(s);
    }
    fn reset(&mut self) {
        self.widen.reset();
        self.side.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, _: &Context) {
        self.widen.set(p.widen.now() * 0.01);
        self.side.high_pass(p.mono.now(), 0.7);
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let [mid, side] = to_mid_side(self.widen.next(b.both(i)));
            let side = self.side.next(0, side) * p.width.at(i) * 0.01; // {{左右の差から低い音を取ると、低い音はまん中に集まる|without lows in the difference, the lows sit in the middle}}
            let ([l, r], to) = (from_mid_side([mid, side]), p.balance.at(i) * 0.01);
            b.put(i, [l * (1.0 - to).min(1.0), r * (1.0 + to).min(1.0)]);
        }
    }

    fn tail(&self, _: &Params) -> f64 {
        tail(&[&self.widen, &self.side])
    }
    fn memory(&self, _: &Params) -> f64 {
        memory(&[&self.widen, &self.side])
    }
}

volund::plugin!(@CLASS@);
