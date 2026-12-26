//! {{式で作った部屋の響き。録音した響きを使うときは、design() を差し替える|A room made by a formula. To use a recorded one, change design()}}

#![forbid(unsafe_code)]

use volund::dsp::{Convolution, Impulse, Part, Random};
use volund::prelude::*;

volund::params!(); // {{volund.toml から作られる|generated from volund.toml}}

const LONGEST: f64 = 8.0; // {{秒。いちばん長い響き|seconds. The longest room}}
const RATE: f32 = 48000.0; // {{響きはこのレートで作り、ホストのレートに直す。どのレートでも同じ部屋になる|the room is made at this rate and then brought to that of the host, so it is the same room at every rate}}

/// {{響きの形を決めるもの。変わると、裏で作り直される|What decides the sound of the room. When it changes, the room is made again in the background}}
#[derive(Clone, Copy, PartialEq)]
struct Shape {
    decay: f32,
    bright: f32,
    wait: f32,
}
impl Shape {
    fn of(p: &Params) -> Self {
        Shape { decay: p.decay.target(), bright: p.bright.target(), wait: p.wait.target() }
    }

    /// {{だんだん消える雑音。高い音ほど早く消える。同じ形なら、いつも同じ響き|Noise that fades, the highs first. The same shape always gives the same room}}
    fn design(self, rate: f64) -> Impulse {
        let wait = (self.wait * 0.001 * RATE) as usize;
        let count = (self.decay * 1.2 * RATE) as usize;
        let mut random = Random::new(1);
        let [left, right] = [0, 1].map(|c| {
            let mut dull = 0.0;
            let mut sound: Vec<f32> = (0..count).map(|i| {
                let gone = i as f32 / (self.decay * RATE); // {{1 で −60 dB|1 is −60 dB}}
                let pull = (self.bright * (1.0 - 0.8 * gone.min(1.0)) / RATE * 6.0).min(1.0);
                dull += pull * (random.next(c) - dull);
                dull * 0.001_f32.powf(gone)
            }).collect();
            // {{長さや明るさを変えても、音量は同じ|as loud at every length and brightness}}
            let loud = sound.iter().map(|x| x * x).sum::<f32>().sqrt();
            sound.iter_mut().for_each(|x| *x /= loud.max(1e-9));
            [vec![0.0; wait], sound].concat()
        });
        Impulse::stereo(left, right).resample(RATE.into(), rate)
    }
}

#[derive(Default)]
struct @CLASS@ {
    room: Convolution<Shape>,
}

impl Effect for @CLASS@ {
    type Params = Params;

    fn prepare(&mut self, p: &Params, s: &Setup) {
        let rate = s.rate;
        self.room.prepare(s, LONGEST, Shape::of(p), move |shape| shape.design(rate));
    }
    fn reset(&mut self) {
        self.room.reset();
    }

    /// {{32 サンプルごとに 1 回。いまほしい形を渡す|Once every 32 samples. Says which shape is wanted now}}
    fn control(&mut self, p: &Params, cx: &Context) {
        self.room.ask(cx, Shape::of(p));
    }

    fn process(&mut self, _: &Params, b: &mut Block) {
        self.room.run(b);
    }

    fn tail(&self, _: &Params) -> f64 {
        self.room.tail()
    }
    fn memory(&self, _: &Params) -> f64 {
        self.room.memory()
    }
}

volund::plugin!(@CLASS@);
