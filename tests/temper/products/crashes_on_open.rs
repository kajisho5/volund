//! Crashes just by being opened

use volund::prelude::*;

volund::params!();

struct Sample;

impl Default for Sample {
    fn default() -> Self {
        std::process::abort()
    }
}

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, _: &Params, _: &mut Block) {}
}

volund::plugin!(Sample);
