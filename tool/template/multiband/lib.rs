//! {{低・中・高に分けて、別々に音をそろえる|Splits the sound into low, mid and high, and evens out each}}

#![forbid(unsafe_code)]

use volund::dsp::{Compressor, Part, Split, memory, tail};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    split: Split<3>,
    squeeze: [Compressor; 3],
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.split.prepare(s);
        self.squeeze.iter_mut().for_each(|one| one.prepare(s));
    }
    fn reset(&mut self) {
        self.split.reset();
        self.squeeze.iter_mut().for_each(|one| one.reset());
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, _: &Context) {
        self.split.set(&[p.low_hz.now(), p.high_hz.now()]);
        let thresholds = [p.low_threshold.now(), p.mid_threshold.now(), p.high_threshold.now()];
        for (one, threshold) in self.squeeze.iter_mut().zip(thresholds) {
            one.set(threshold, p.ratio.now(), 6.0);
            one.speed(p.attack.now(), p.release.now());
        }
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let x = b.both(i);
            let [l, r] = [0, 1].map(|c| self.split.next(c, x[c])); // {{左右それぞれ、[低, 中, 高]|[low, mid, high] for each side}}
            let volume = [p.low_gain.gain(i), p.mid_gain.gain(i), p.high_gain.gain(i)];
            let mut y = [0.0; 2];
            for n in 0..3 {
                let gain = self.squeeze[n].next(l[n].abs().max(r[n].abs())) * volume[n];
                y = [y[0] + l[n] * gain, y[1] + r[n] * gain];
            }
            b.put(i, y);
        }
        for (meter, one) in [&p.low_gr, &p.mid_gr, &p.high_gr].into_iter().zip(&self.squeeze) {
            b.show(meter, one.reduction()); // {{窓のメーターへ|for the meter in the window}}
        }
    }

    // {{3 つとも同じ速さなので、長さは 1 つ分|all three share one speed, so one of them tells the length}}
    fn tail(&self, _: &Params) -> f64 {
        tail(&[&self.split, &self.squeeze[0]])
    }
    fn memory(&self, _: &Params) -> f64 {
        memory(&[&self.split, &self.squeeze[0]])
    }
}

volund::plugin!(@CLASS@);
