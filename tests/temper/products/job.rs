//! A correct product: a filter whose kernel takes long to design. The background does it, and the sound changes over to the new kernel (docs/spec.md 6.6)

use std::f64::consts::PI;
use std::time::Duration;
use volund::prelude::*;

volund::params!();

const TAPS: usize = 64;

/// What the kernel depends on
#[derive(Clone, Copy, PartialEq)]
struct Wish {
    cut: f32, // relative to the rate
    steep: bool,
}
impl Wish {
    fn of(p: &Params) -> Self {
        Wish { cut: 0.1 * gain(p.drive.target()), steep: p.shape == Shape::Hard }
    }
    fn design(self) -> [f32; TAPS] {
        std::thread::sleep(Duration::from_millis(1)); // much longer than one grid cell of the checks
        let mut taps = std::array::from_fn(|i| {
            let x = 2.0 * PI * f64::from(self.cut) * (i as f64 - (TAPS - 1) as f64 / 2.0);
            let turn = 2.0 * PI * (i as f64 + 0.5) / TAPS as f64;
            x.sin() / x * if self.steep { 0.5 - 0.5 * turn.cos() } else { 0.42 - 0.5 * turn.cos() + 0.08 * (2.0 * turn).cos() }
        });
        let sum: f64 = taps.iter().sum();
        taps.iter_mut().for_each(|x| *x /= sum);
        taps.map(|x| x as f32)
    }
}

#[derive(Default)]
struct Sample {
    kernel: Job<Wish, [f32; TAPS]>,
    past: [Buffer<f32>; 2], // twice in a row, so the last TAPS samples are always together
    at: usize,
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.past = [s.buffer(2 * TAPS), s.buffer(2 * TAPS)];
        self.kernel.start(s, Wish::of(p), Wish::design);
    }
    fn reset(&mut self) {
        self.past.iter_mut().for_each(|past| past.fill(0.0));
        self.at = 0;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        self.kernel.ask(cx, Wish::of(p));
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        let (new, old, mix) = (self.kernel.now(), self.kernel.before(), self.kernel.mix(b));
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                let past = &mut self.past[c];
                (past[self.at], past[self.at + TAPS]) = (x[i], x[i]);
                let past = &past[self.at + 1..=self.at + TAPS];
                let through = |taps: &[f32; TAPS]| past.iter().zip(taps).map(|(x, tap)| x * tap).sum::<f32>();
                let sound = through(new);
                y[i] = old.map_or(sound, |old| {
                    let old = through(old);
                    old + (sound - old) * mix.at(i)
                });
            }
            self.at = (self.at + 1) % TAPS;
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        TAPS as f64 / 8000.0 // at the lowest rate
    }
}

volund::plugin!(Sample);
