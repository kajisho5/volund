//! From the input to the output, when they are two devices. Each has a clock of its own, and no two clocks run at the same speed: after some minutes,
//! one has given more samples than the other has played. So a small supply is kept in between, and now and then a few samples are left out or
//! played twice, faded into each other. In between, the sound goes through without a change.
//! With one device for both, this is not used

use super::player::Both;
use crate::runtime::wire::Ring;

const SIZE: usize = 1 << 15; // 0.7 seconds at 48 kHz
const PAST: usize = 1024; // what was played already is kept this long, to be able to play some of it twice
const FADE: usize = 128; // the length of a fade from one place to another. A whole block, if that is shorter

/// Written by the thread of the input, read by the thread of the output
pub(crate) struct Line(Ring);

impl Line {
    pub(crate) fn new() -> Self {
        Line(Ring::new(SIZE))
    }
    pub(crate) fn put(&self, frames: usize, of: impl Fn(usize) -> Both) {
        self.0.write(frames, |i| {
            let [left, right] = of(i).map(|x| u64::from(x.to_bits()));
            left << 32 | right
        });
    }
}

/// The end from which the output takes
pub(crate) struct End {
    from: u64,       // how far the ring has been read
    fresh: Vec<u64>, // what came out of it just now
    held: Vec<u64>,  // PAST samples that were played, and then those that were not
    at: usize,      // the next one to be played
    goal: usize,    // this much is left after a correction. By a whole block of the input more: if one that used to come just in time comes just too late, that much is missing at once
    every: usize,   // how many samples to watch before anything is corrected
    least: usize,   // the smallest rest in this time
    watched: usize,
    low: usize,   // with less than this, the next block that comes too late would leave a gap
    risen: usize, // how far it has faded in
    runs: bool,   // false until there is enough to begin
}

impl End {
    /// `longest` is the length of the blocks of the input, and `rate` that of both
    pub(crate) fn new(line: &Line, longest: usize, rate: f64) -> Self {
        let supply = (rate * 0.002) as usize;
        let (mut from, mut fresh) = (0, Vec::with_capacity(SIZE));
        line.0.read(&mut from, &mut fresh); // what was there before does not count
        End { from, fresh, held: Vec::with_capacity(2 * SIZE), at: 0, goal: longest + supply, low: longest / 2 + supply, every: rate as usize, least: usize::MAX, watched: 0, risen: 0, runs: false }
    }

    /// The next `frames` samples for the output. Silence while there is not enough
    pub(crate) fn take(&mut self, line: &Line, frames: usize, mut give: impl FnMut(usize, Both)) {
        let old = self.at.saturating_sub(PAST);
        self.held.drain(..old);
        self.at -= old;
        line.0.read(&mut self.from, &mut self.fresh);
        // If the output was stopped for a while, the old sound is not made up for. This also keeps what is held within its place in memory
        if self.held.len() + self.fresh.len() > SIZE {
            self.start_over();
        }
        self.held.extend(&self.fresh);

        let rest = |me: &Self| me.held.len() - me.at;
        if !self.runs && rest(self) >= frames + self.goal {
            self.at = self.held.len() - (frames + self.goal); // begins with the newest
            self.runs = true;
        }
        if !self.runs {
            return (0..frames).for_each(|i| give(i, [0.0; 2]));
        }
        if rest(self) < frames {
            // The input fell behind. It fades out, if need be with the last sample held, and then the supply is filled again
            let (last, fade) = (self.held.len() - 1, FADE.min(frames));
            for i in 0..frames {
                let left = fade.saturating_sub(i) as f32 / fade as f32 * self.volume();
                give(i, self.sample((self.at + i).min(last)).map(|x| x * left));
            }
            return self.start_over();
        }

        // Too much or too little has gathered over a whole second: move on or back by the difference
        let mut to = self.at;
        if self.watched >= self.every {
            let (least, goal) = (self.least, self.goal);
            if least > 2 * goal {
                to = (self.at + (least - goal)).min(self.held.len() - frames);
            } else if least < self.low {
                to = self.at - (goal - least).min(self.at);
            }
            (self.least, self.watched) = (usize::MAX, 0);
        }
        let fade = if to == self.at { 0 } else { FADE.min(frames) };
        for i in 0..frames {
            let mut new = self.sample(to + i);
            if i < fade {
                let (old, t) = (self.sample(self.at + i), i as f32 / fade as f32);
                new = [old[0] + (new[0] - old[0]) * t, old[1] + (new[1] - old[1]) * t];
            }
            if self.risen < FADE {
                let volume = self.volume();
                new = new.map(|x| x * volume);
                self.risen += 1;
            }
            give(i, new);
        }
        self.at = to + frames;
        self.least = self.least.min(rest(self));
        self.watched += frames;
    }

    fn sample(&self, at: usize) -> Both {
        let both = self.held[at];
        [f32::from_bits((both >> 32) as u32), f32::from_bits(both as u32)]
    }
    fn volume(&self) -> f32 {
        self.risen as f32 / FADE as f32
    }
    fn start_over(&mut self) {
        self.held.clear();
        self.risen = 0;
        (self.at, self.runs, self.least, self.watched) = (0, false, usize::MAX, 0);
    }
}
