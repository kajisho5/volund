//! A short probe for the restart settings fits. Playing a test signal does not.
//! Used with a note input and, separately, a note output.

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    frames: usize,
}

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, _: &Params, b: &mut Block) {
        self.frames += b.frames();
        assert!(self.frames <= 4096, "played the test signal");
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            y.copy_from_slice(x);
        }
    }
}

volund::plugin!(Sample);
