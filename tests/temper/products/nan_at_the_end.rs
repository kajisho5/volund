//! P01: divides by 0 only when Drive is at the very top (the frame makes it silent)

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
