//! {{小さな部屋から大聖堂までの響き|Reverberation, from a small room to a cathedral}}

#![forbid(unsafe_code)]

use volund::dsp::{Filter, Part, Reverb, memory, tail, width};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

#[derive(Default)]
struct @CLASS@ {
    cut: Filter,
    room: Reverb,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.cut.prepare(s);
        self.room.prepare(s);
    }
    fn reset(&mut self) {
        self.cut.reset();
        self.room.reset();
    }

    /// {{32 サンプルごとに 1 回。設定を渡す|Once every 32 samples. Hands over the settings}}
    fn control(&mut self, p: &Params, cx: &Context) {
        self.cut.high_pass(p.cut.now(), 0.7);
        self.room.wait(p.wait.now());
        self.room.tone(p.bass.now(), 250.0, p.treble.now(), 4000.0);
        self.room.set(cx, p.decay.now(), p.size.now() * 0.01, p.motion.now() * 0.01);
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let x = b.both(i);
            let y = self.room.next([0, 1].map(|c| self.cut.next(c, x[c])));
            b.put(i, width(y, p.width.at(i) * 0.01));
        }
    }

    fn tail(&self, _: &Params) -> f64 {
        tail(&[&self.cut, &self.room])
    }
    fn memory(&self, _: &Params) -> f64 {
        memory(&[&self.cut, &self.room])
    }
}

volund::plugin!(@CLASS@);
