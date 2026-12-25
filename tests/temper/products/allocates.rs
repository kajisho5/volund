//! R01: makes a `Vec` during the audio processing

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let copy = std::hint::black_box(b.input(c).to_vec());
            b.output(c).copy_from_slice(&copy);
        }
    }
}

volund::plugin!(Sample);
