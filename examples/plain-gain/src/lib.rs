//! 音量を変えるだけの、いちばん小さい見本

#![forbid(unsafe_code)]

use volund::prelude::*;

volund::params!(); // volund.toml から作られる

#[derive(Default)]
struct PlainGain;

impl Effect for PlainGain {
    type Params = Params;

    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] * p.gain.gain(i);
            }
        }
    }
}

volund::plugin!(PlainGain);
