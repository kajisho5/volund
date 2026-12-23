//! S07：音が小さいと、答えが決まるまで長く計算する

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample;

impl Effect for Sample {
    type Params = Params;

    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                let mut guess = 1.0_f32;
                for _ in 0..200 {
                    if guess <= x[i].abs() {
                        break;
                    }
                    guess *= 0.8;
                }
                y[i] = x[i] + 0.0 * guess;
            }
        }
    }
}

volund::plugin!(Sample);
