//! P01：Drive がいちばん上のときだけ、0 で割る（枠が無音にする）

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, p: &Params, b: &mut Block) {
        let room = 12.0 - p.drive.now();
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] * (room / room);
            }
        }
    }
}

volund::plugin!(Sample);
