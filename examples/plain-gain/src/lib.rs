//! The smallest example: it only changes the volume

#![forbid(unsafe_code)]

use volund::prelude::*;

volund::params!(); // made from volund.toml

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
