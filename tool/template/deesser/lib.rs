//! {{声の「サ行」の刺さりだけを下げる|Turns down only the harsh S sounds of a voice}}

#![forbid(unsafe_code)]

use volund::dsp::{Compressor, Part, Split, memory, tail};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    split: Split<2>,
    squeeze: Compressor,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.split.prepare(s);
        self.squeeze.prepare(s);
    }
    fn reset(&mut self) {
        self.split.reset();
        self.squeeze.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, _: &Context) {
        self.split.set(&[p.hz.now()]);
        self.squeeze.set(p.threshold.now(), p.amount.now(), 6.0);
        self.squeeze.speed(0.5, 60.0); // {{「サ行」は短いので、速く効かせて、すぐ戻す|an "s" is short, so grab fast and let go soon}}
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        let keep = if p.listen == Listen::On { 0.0 } else { 1.0 }; // {{Listen の間は、低いほうを鳴らさない|the lower part is silent while listening}}
        for i in 0..b.frames() {
            let x = b.both(i);
            let [l, r] = [0, 1].map(|c| self.split.next(c, x[c])); // {{左右それぞれ、[低い, 高い]|[low, high] for each side}}
            let gain = self.squeeze.next(l[1].abs().max(r[1].abs()));
            b.put(i, [l, r].map(|[low, high]| low * keep + high * gain));
        }
        b.show(&p.gr, self.squeeze.reduction()); // {{窓のメーターへ|for the meter in the window}}
    }

    fn tail(&self, _: &Params) -> f64 {
        tail(&[&self.split, &self.squeeze])
    }
    fn memory(&self, _: &Params) -> f64 {
        memory(&[&self.split, &self.squeeze])
    }
}

volund::plugin!(@CLASS@);
