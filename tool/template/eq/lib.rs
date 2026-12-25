//! {{低い音を切り、4 か所を上げ下げする EQ|An EQ that cuts the lows and lifts or lowers four places}}

#![forbid(unsafe_code)]

use volund::dsp::{Filter, Part, memory, tail};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    cut: Filter,
    low: Filter,
    low_mid: Filter,
    high_mid: Filter,
    high: Filter,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.cut.prepare(s);
        self.low.prepare(s);
        self.low_mid.prepare(s);
        self.high_mid.prepare(s);
        self.high.prepare(s);
    }
    fn reset(&mut self) {
        self.cut.reset();
        self.low.reset();
        self.low_mid.reset();
        self.high_mid.reset();
        self.high.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, _: &Context) {
        self.cut.high_pass(p.cut.now(), 0.7);
        self.low.low_shelf(p.low_hz.now(), 0.7, p.low_gain.now());
        self.low_mid.bell(p.lowmid_hz.now(), p.lowmid_q.now(), p.lowmid_gain.now());
        self.high_mid.bell(p.highmid_hz.now(), p.highmid_q.now(), p.highmid_gain.now());
        self.high.high_shelf(p.high_hz.now(), 0.7, p.high_gain.now());
    }

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                let low = self.low.next(c, self.cut.next(c, x[i]));
                let mid = self.high_mid.next(c, self.low_mid.next(c, low));
                y[i] = self.high.next(c, mid);
            }
        }
    }

    fn tail(&self, _: &Params) -> f64 {
        tail(&[&self.cut, &self.low, &self.low_mid, &self.high_mid, &self.high])
    }
    fn memory(&self, _: &Params) -> f64 {
        memory(&[&self.cut, &self.low, &self.low_mid, &self.high_mid, &self.high])
    }
}

volund::plugin!(@CLASS@);
