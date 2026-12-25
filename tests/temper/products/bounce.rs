//! S10: the level changes a little with every bounce

use std::sync::atomic::{AtomicU32, Ordering};
use volund::prelude::*;

volund::params!();

static BOUNCES: AtomicU32 = AtomicU32::new(1);

#[derive(Default)]
struct Sample {
    gain: f32,
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.gain = if s.offline { 1.0 + 0.001 * BOUNCES.fetch_add(1, Ordering::Relaxed) as f32 } else { 1.0 };
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] * self.gain;
            }
        }
    }
}

volund::plugin!(Sample);
