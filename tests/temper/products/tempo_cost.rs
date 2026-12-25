//! S11: rebuilds a heavy table every time the tempo changes

use volund::prelude::*;

volund::params!();

struct Sample {
    last: f64,
    table: [f32; 4096],
}

impl Default for Sample {
    fn default() -> Self {
        Sample { last: 0.0, table: [0.0; 4096] }
    }
}

impl Effect for Sample {
    type Params = Params;

    fn control(&mut self, _: &Params, cx: &Context) {
        if cx.transport().tempo == self.last {
            return;
        }
        self.last = cx.transport().tempo;
        for (i, x) in self.table.iter_mut().enumerate() {
            *x = ((i as f64 * self.last) as f32).sin();
        }
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] + 0.0 * self.table[i];
            }
        }
    }
}

volund::plugin!(Sample);
