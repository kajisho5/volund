//! {{波の形を変えずに、3 か所を上げ下げする EQ|An EQ that lifts or lowers three places and leaves the shape of the sound alone}}

#![forbid(unsafe_code)]

use volund::dsp::{Convolution, Filter, Impulse, Part};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

const LONG: f64 = 0.17; // {{秒。長いほど低い音を細かく直せるが、遅延（この半分）も増える|seconds. Longer is finer in the lows, but half of it is latency}}

/// {{EQ の曲線を決めるもの。変わると、裏で設計し直される|What decides the curve. When it changes, the EQ is designed again in the background}}
#[derive(Clone, Copy, PartialEq)]
struct Curve {
    low: [f32; 2],
    mid: [f32; 3],
    high: [f32; 2],
}
impl Curve {
    fn of(p: &Params) -> Self {
        Curve {
            low: [p.low_hz.target(), p.low_gain.target()],
            mid: [p.mid_hz.target(), p.mid_q.target(), p.mid_gain.target()],
            high: [p.high_hz.target(), p.high_gain.target()],
        }
    }

    fn design(self, s: &Setup) -> Impulse {
        let mut bands = [Filter::default(), Filter::default(), Filter::default()];
        bands.iter_mut().for_each(|band| band.prepare(s));
        bands[0].low_shelf(self.low[0], 0.7, self.low[1]);
        bands[1].bell(self.mid[0], self.mid[1], self.mid[2]);
        bands[2].high_shelf(self.high[0], 0.7, self.high[1]);
        let gain = |hz: f64| bands.iter().map(|band| f64::from(band.response(hz as f32))).product();
        let size = (LONG * s.rate) as usize;
        // {{録音中は、遅延のない設計にする|while recording, the one without latency}}
        if s.live { Impulse::quick(s.rate, size, gain) } else { Impulse::even(s.rate, size, gain) }
    }
}

#[derive(Default)]
struct @CLASS@ {
    eq: Convolution<Curve>,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, p: &Params, s: &Setup) {
        let setup = s.clone();
        self.eq.prepare(s, LONG, Curve::of(p), move |curve| curve.design(&setup));
    }
    fn reset(&mut self) {
        self.eq.reset();
    }

    /// {{32 サンプルごとに 1 回。いまほしい曲線を渡す|Once every 32 samples. Says which curve is wanted now}}
    fn control(&mut self, p: &Params, cx: &Context) {
        self.eq.ask(cx, Curve::of(p));
    }

    fn process(&mut self, _: &Params, b: &mut Block) {
        self.eq.run(b);
    }

    fn latency(&self, _: &Params) -> usize {
        self.eq.latency()
    }
    fn tail(&self, _: &Params) -> f64 {
        self.eq.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.eq.memory()
    }
}

volund::plugin!(@CLASS@);
