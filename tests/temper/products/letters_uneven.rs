//! S21: counts the calls of process() instead of the time, so the notes come at other times when the blocks have another length

use volund::prelude::*;

volund::params!();

#[derive(Default)]
struct Sample {
    calls: usize,
}

impl Effect for Sample {
    type Params = Params;

    fn reset(&mut self) {
        self.calls = 0;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        match self.calls % 200 {
            0 => b.send(0, &Note::on(60, 0.5)),
            100 => b.send(0, &Note::off(60)),
            _ => {}
        }
        self.calls += 1;
        for i in 0..b.frames() {
            b.put(i, b.both(i));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

volund::plugin!(Sample);
