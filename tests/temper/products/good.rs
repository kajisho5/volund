//! A correct sample: uses lookahead latency, an echo, the side-chain, a knob with steps, and noise

use volund::prelude::*;

volund::params!();

const ECHO: f64 = 0.05; // seconds

#[derive(Default)]
struct Sample {
    ahead: [Buffer<f32>; 2],
    echo: [Buffer<f32>; 2],
    at: usize,
    echo_at: usize,
    follow: f32,
    level: f32,
    seed: u32,
    hard: bool,
}

impl Effect for Sample {
    type Params = Params;

    fn prepare(&mut self, p: &Params, s: &Setup) {
        for c in 0..s.channels {
            self.ahead[c] = s.buffer((f64::from(p.size.target()) * 0.001 * s.rate).round() as usize);
            self.echo[c] = s.buffer((ECHO * s.rate).round() as usize);
        }
        self.follow = (1.0 - (-1.0 / (0.01 * s.rate)).exp()) as f32;
    }
    fn reset(&mut self) {
        for line in self.ahead.iter_mut().chain(&mut self.echo) {
            line.fill(0.0);
        }
        (self.at, self.echo_at, self.level, self.seed) = (0, 0, 0.0, 1);
    }
    fn control(&mut self, p: &Params, _: &Context) {
        self.hard = p.shape == Shape::Hard;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let key = b.side(0).map_or(0.0, |side| side[i].abs());
            self.level += (key - self.level) * self.follow;
            self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = self.seed as i32 as f32 * 1e-16; // around −130 dBFS
            let duck = gain(p.drive.at(i)) / (1.0 + 4.0 * self.level);
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                let late = std::mem::replace(&mut self.ahead[c][self.at], x[i]);
                let wet = late + 0.5 * self.echo[c][self.echo_at];
                self.echo[c][self.echo_at] = wet;
                let loud = wet * duck;
                y[i] = hiss + if self.hard { loud.clamp(-1.0, 1.0) } else { loud / (1.0 + loud.abs()) };
            }
            self.at = (self.at + 1) % self.ahead[0].len();
            self.echo_at = (self.echo_at + 1) % self.echo[0].len();
        }
    }
    fn latency(&self, _: &Params) -> usize {
        self.ahead[0].len()
    }
    fn tail(&self, _: &Params) -> f64 {
        15.0 * ECHO // halving 14 times brings it down by 80 dB
    }
}

volund::plugin!(Sample);
