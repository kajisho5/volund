//! S11: never ends if no tempo arrives (0)

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

    fn control(&mut self, _: &Params, cx: &Context) {
        let mut beat = 0.0;
        while beat < 1.0 {
            beat = std::hint::black_box(beat + cx.transport().tempo * 0.001);
        }
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            y.copy_from_slice(x);
        }
    }
}

volund::plugin!(Sample);
