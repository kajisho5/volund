//! {{決めた大きさを、1 サンプルも超えさせずに、音を大きくする|Makes the sound louder without a single sample above the ceiling}}

#![forbid(unsafe_code)]

use volund::dsp::{Limiter, Part};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    limiter: Limiter,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.limiter.prepare(s, 2.0); // {{先読み（ミリ秒）。この分だけ遅れ、ホストがそろえる|look-ahead in ms; the host makes up for the delay}}
    }
    fn reset(&mut self) {
        self.limiter.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, _: &Context) {
        self.limiter.set(p.ceiling.now(), p.release.now());
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let push = p.push.gain(i);
            let y = self.limiter.next(b.both(i).map(|x| x * push));
            b.put(i, y);
        }
        b.show(&p.gr, self.limiter.reduction()); // {{窓のメーターへ|for the meter in the window}}
    }

    fn latency(&self, _: &Params) -> usize {
        self.limiter.latency()
    }
    fn tail(&self, _: &Params) -> f64 {
        self.limiter.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.limiter.memory()
    }
}

volund::plugin!(@CLASS@);
