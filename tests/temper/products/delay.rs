//! A part for the samples that delays the sound by a fixed number of samples

use volund::prelude::*;

#[derive(Default)]
pub struct Delay {
    lines: [Buffer<f32>; 2],
    size: usize,
    at: usize,
}

impl Delay {
    pub fn new(s: &Setup, size: usize) -> Self {
        let mut lines = <[Buffer<f32>; 2]>::default();
        for line in &mut lines[..s.channels] {
            *line = s.buffer(size);
        }
        Delay { lines, size, at: 0 }
    }
    pub fn clear(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.at = 0;
    }
    /// `y = x[-size]`
    pub fn late(&mut self, b: &mut Block) {
        self.run(b, |x, old| (x, old));
    }
    /// `y = x + 0.5 * y[-size]`
    pub fn echo(&mut self, b: &mut Block) {
        self.run(b, |x, old| (x + 0.5 * old, x + 0.5 * old));
    }
    /// `y = x + 0.5 * x[-size]`. Comes back once, and then it is over
    pub fn once(&mut self, b: &mut Block) {
        self.run(b, |x, old| (x, x + 0.5 * old));
    }
    /// `f(input, previous value)` is (value to store, value to output)
    fn run(&mut self, b: &mut Block, f: impl Fn(f32, f32) -> (f32, f32)) {
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                (self.lines[c][self.at], y[i]) = f(x[i], self.lines[c][self.at]);
            }
            self.at = (self.at + 1) % self.size;
        }
    }
}
