//! A long sound as a filter (docs/design.md 7.9)

use super::spin::{Spin, gather, meet};
use super::four::{Four, V};
use super::over::kaiser;
use super::Part;
use crate::effect::{Block, Context, GRID, MAX_CHANNELS, Setup};
use crate::job::Job;
use crate::memory::Buffer;
use std::f64::consts::PI;
use std::sync::Arc;

/// The long sound is cut into pieces: (the first sample, the length of a stretch). What comes before is multiplied as it is.
/// The first one is computed at once. The others have the time of a whole stretch for it, so they begin after 2 stretches
pub(crate) const PIECES: [(usize, usize); 4] = [(GRID, 32), (512, 256), (4096, 2048), (16384, 8192)];
/// A piece takes at least this many samples to go over to a new sound
pub(crate) const FADE: usize = 512;

/// The sound that [`Convolution`] uses as a filter, and the design of equalizers
#[derive(Clone, Debug, PartialEq)]
pub struct Impulse {
    left: Vec<f32>,
    right: Option<Vec<f32>>, // None: the same as the left
    late: usize,
}
impl Impulse {
    /// One sound for all channels, such as a recording of a room, at the sample rate of the host
    pub fn new(sound: Vec<f32>) -> Self {
        Impulse { left: sound, right: None, late: 0 }
    }
    /// One sound for the left and one for the right
    pub fn stereo(left: Vec<f32>, right: Vec<f32>) -> Self {
        Impulse { left, right: Some(right), late: 0 }
    }
    /// An equalizer that delays every frequency by the same time, so the shape of the sound stays (linear phase). `gain` tells for each frequency
    /// in Hz how many times as loud it becomes. The latency is half of `size`. The larger `size`, the finer the curve can be in the low frequencies
    pub fn even(rate: f64, size: usize, gain: impl Fn(f64) -> f64) -> Self {
        let size = size.next_multiple_of(2).max(2);
        let (mut re, mut im) = curve(rate, size, 4, &gain);
        turn(&mut re, &mut im);
        let (n, half) = (re.len(), size / 2);
        // the first one has no partner on the other side of the middle, so it stays 0
        let sound = (0..size).map(|i| if i == 0 { 0.0 } else { (re[(n + i - half) % n] / n as f64 * window(i as f64 / half as f64 - 1.0)) as f32 }).collect();
        Impulse { left: sound, right: None, late: half }
    }
    /// The same equalizer without latency. Like a filter made of coils and capacitors, it delays the frequencies around a bend in the curve a little (minimum phase)
    pub fn quick(rate: f64, size: usize, gain: impl Fn(f64) -> f64) -> Self {
        let size = size.max(2);
        let (mut re, mut im) = curve(rate, size, 8, &|hz| gain(hz).max(1e-6).ln());
        let n = re.len();
        // The part of the logarithm that lies before 0 is folded over to after it. What comes out begins at 0, with the same strength at every frequency
        turn(&mut re, &mut im);
        for (i, (re, im)) in re.iter_mut().zip(&mut im).enumerate() {
            let times = if i == 0 || i == n / 2 { 1.0 } else if i < n / 2 { 2.0 } else { 0.0 };
            (*re, *im) = (*re * times / n as f64, 0.0);
        }
        turn(&mut re, &mut im);
        for (re, im) in re.iter_mut().zip(&mut im) {
            let ((sin, cos), size) = (im.sin_cos(), re.exp());
            (*re, *im) = (size * cos, -size * sin); // the other way round, for the way back
        }
        turn(&mut re, &mut im);
        let sound = (0..size).map(|i| (re[i] / n as f64 * window((4.0 * i as f64 / size as f64 - 3.0).max(0.0))) as f32).collect();
        Impulse { left: sound, right: None, late: 0 }
    }
    /// The same sound at another sample rate, such as a room recorded at 48000 Hz for a host at 96000 Hz: `resample(48000.0, s.rate)`
    pub fn resample(self, from: f64, to: f64) -> Self {
        let times = to / from;
        if from == to || !(1e-3..=1e3).contains(&times) {
            return self;
        }
        // Between the samples of the old rate, the sound is the sum of a sinc for each. Its width goes by the lower of the two rates
        let narrow = times.min(1.0);
        let wide = (SIDE as f64 / narrow).ceil() as usize;
        let count = (2 * wide).next_multiple_of(4);
        let sinc = |x: f64| match x.abs() * narrow {
            x if x >= SIDE as f64 => 0.0,
            0.0 => narrow / times,
            // fewer samples at the new rate have to add up to the same strength
            x => (PI * x).sin() / (PI * x) * kaiser(x / SIDE as f64, 90.0) * narrow / times,
        };
        // one row for each of FINE places between two samples. In between, two rows are joined with a straight line
        let rows: Vec<f32> = (0..=FINE).flat_map(|row| (0..count).map(move |i| (i + 1) as f64 - wide as f64 - row as f64 / FINE as f64)).map(|x| sinc(x) as f32).collect();
        let one = |sound: Vec<f32>| -> Vec<f32> {
            let room = [vec![0.0; wide - 1], sound, vec![0.0; count]].concat();
            let long = room.len() - (wide - 1) - count;
            (0..(long as f64 * times).ceil() as usize).map(|i| {
                let at = i as f64 / times;
                let place = at.fract() * FINE as f64;
                let rows = &rows[place as usize * count..][..2 * count];
                let near = room[at as usize..][..count].as_chunks::<4>().0;
                let (mut low, mut high) = (V::all(0.0), V::all(0.0));
                for ((x, a), b) in near.iter().zip(rows[..count].as_chunks::<4>().0).zip(rows[count..].as_chunks::<4>().0) {
                    let x = V::of(x);
                    (low, high) = (low + x * V::of(a), high + x * V::of(b));
                }
                let [low, high] = [low, high].map(|sum| {
                    let mut four = [0.0; 4];
                    sum.to(&mut four);
                    (four[0] + four[1]) + (four[2] + four[3])
                });
                low + (high - low) * place.fract() as f32
            }).collect()
        };
        Impulse { left: one(self.left), right: self.right.map(one), late: (self.late as f64 * times).round() as usize }
    }
    /// The latency in samples
    pub fn latency(&self) -> usize {
        self.late
    }
    /// The number of samples
    pub fn len(&self) -> usize {
        self.left.len().max(self.right.as_ref().map_or(0, Vec::len))
    }
    /// Whether there is not a single sample
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The seconds until what is left is 90 dB below the whole
    fn tail(&self, rate: f64) -> f64 {
        let one = |sound: &[f32]| {
            let all: f64 = sound.iter().map(|x| f64::from(*x).powi(2)).sum();
            let mut left = 0.0;
            sound.iter().rposition(|x| {
                left += f64::from(*x).powi(2);
                left > 1e-9 * all
            })
        };
        let last = [Some(&self.left), self.right.as_ref()].into_iter().flatten().filter_map(|sound| one(sound)).max();
        last.map_or(0.0, |last| (last + 1) as f64 / rate)
    }
}
/// For [`Impulse::resample`]: how many zeros of the sinc are used on each side, and into how many places the way from one sample to the next is divided
const SIDE: usize = 32;
const FINE: usize = 512;
/// From 1 in the middle to nearly 0 at −1 and 1
fn window(x: f64) -> f64 {
    kaiser(x, 80.0)
}
/// The values of a curve for a transform of `times` as many points as `size`
fn curve(rate: f64, size: usize, times: usize, gain: &dyn Fn(f64) -> f64) -> (Vec<f64>, Vec<f64>) {
    let n = (size * times).next_power_of_two();
    let at = |k: usize| {
        let y = gain(k.min(n - k) as f64 * rate / n as f64);
        if y.is_finite() { y } else { 0.0 }
    };
    ((0..n).map(at).collect(), vec![0.0; n])
}
/// The frequencies of a row of numbers. Only for designing, so exact rather than fast
fn turn(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        for j in 0..half {
            let (s, c) = (-PI * j as f64 / half as f64).sin_cos();
            for a in (j..n).step_by(2 * half) {
                let b = a + half;
                let (r, i) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - r, im[a] - i);
                (re[a], im[a]) = (re[a] + r, im[a] + i);
            }
        }
        half *= 2;
    }
}

/// An impulse, ready to be multiplied
pub(crate) struct Kernel {
    sides: [Option<Side>; MAX_CHANNELS],
    tail: f64,
    end: usize, // from here on there is nothing
    late: usize,
}
struct Side {
    head: [f32; GRID],
    counts: [usize; PIECES.len()], // stretches of each piece
    re: [Buffer<Four>; PIECES.len()],
    im: [Buffer<Four>; PIECES.len()],
}
type Spins = [Option<Spin>; PIECES.len()];
impl Kernel {
    fn new(s: &Setup, spins: &Spins, sound: &Impulse, longest: usize) -> Self {
        let side = |sound: &Vec<f32>| {
            let sound = &sound[..sound.len().min(longest)];
            let mut side = Side { head: [0.0; GRID], counts: [0; PIECES.len()], re: Default::default(), im: Default::default() };
            side.head.iter_mut().zip(sound).for_each(|(to, x)| *to = clean(*x));
            for (n, spin) in spins.iter().enumerate() {
                let (from, size) = PIECES[n];
                let to = PIECES.get(n + 1).map_or(usize::MAX, |next| next.0).min(sound.len());
                let Some((spin, sound)) = spin.as_ref().zip(sound.get(from..to)) else { break };
                side.counts[n] = sound.len().div_ceil(size);
                (side.re[n], side.im[n]) = (s.buffer(side.counts[n] * size / 4), s.buffer(side.counts[n] * size / 4));
                let mut x = vec![0.0; size];
                for ((part, re), im) in sound.chunks(size).zip(side.re[n].chunks_mut(size / 4)).zip(side.im[n].chunks_mut(size / 4)) {
                    x.fill(0.0);
                    x.iter_mut().zip(part).for_each(|(to, x)| *to = clean(*x) / size as f32);
                    (0..spin.steps()).for_each(|step| spin.there(step, 0..spin.cells(), &x, re, im));
                }
            }
            side
        };
        let end = |side: &Side| (0..PIECES.len()).filter(|n| side.counts[*n] > 0).map(|n| PIECES[n].0 + (side.counts[n] + 1) * PIECES[n].1).max().unwrap_or(GRID);
        let sides = [Some(side(&sound.left)), sound.right.as_ref().map(side)];
        Kernel { tail: sound.tail(s.rate).min(longest as f64 / s.rate), end: sides.iter().flatten().map(end).max().unwrap_or(0), late: sound.late, sides }
    }
    fn side(&self, c: usize) -> &Side {
        self.sides[c].as_ref().or(self.sides[0].as_ref()).expect("the left is always there")
    }
}
fn clean(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

/// Which sound a piece uses while the long sound changes. Every piece goes over by itself, whenever a stretch of its own begins
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Stage {
    /// Only the old one
    Old,
    /// Both. Only the old one is heard, and the second half of what the new one computes is kept for the next stretch
    Warm,
    /// Both. Goes over from the old one to the new one. The number of stretches that are left
    Fade(u16),
    /// Only the new one
    New,
}
/// The stage of the next stretch. `has_new` tells whether there is a new sound, and `fades` is the number of stretches it takes to go over
pub(crate) const fn next(stage: Stage, has_new: bool, fades: u16) -> Stage {
    match (stage, has_new) {
        (Stage::Old, false) => Stage::Old,
        (Stage::Old, true) => Stage::Warm,
        (Stage::Warm, true) => Stage::Fade(fades),
        (Stage::Fade(0 | 1), true) => Stage::New,
        (Stage::Fade(n), true) => Stage::Fade(n - 1),
        (Stage::New, true) => Stage::New,
        // The change is over for every piece, so the new sound is the old one from here on
        (Stage::New, false) => Stage::Old,
        // The new sound does not go away in the middle of a change
        (Stage::Warm | Stage::Fade(_), false) => Stage::Old,
    }
}
impl Stage {
    fn uses(self, which: usize) -> bool {
        matches!((self, which), (Stage::Old | Stage::Warm | Stage::Fade(_), 0) | (Stage::Warm | Stage::Fade(_) | Stage::New, 1))
    }
}
/// The number of stretches of this size that it takes to go over
pub(crate) const fn fades(size: usize) -> u16 {
    if size < FADE { (FADE / size) as u16 } else { 1 }
}

/// The sounds to compute with: the old one, and the new one. Outside of a change, both are the same
type Pair<'a> = [&'a Side; 2];

/// One piece for one channel
struct Piece {
    size: usize,
    most: usize, // stretches it can hold
    used: usize, // stretches that have come in since reset(). What lies after them is left over from before
    newest: usize,
    at: usize, // the place in the stretch that is coming in
    now: (Stage, usize),   // of the stretch being computed. The number tells which of the two rows belongs to the old sound
    heard: (Stage, usize), // of the stretch being heard
    coming: Buffer<f32>,
    doing: Buffer<f32>,
    re: Buffer<Four>, // the frequencies of the stretches that came in
    im: Buffer<Four>,
    sum: [Buffer<Four>; 2],
    rows: [[Buffer<f32>; 3]; 2], // for each sound: what is heard, what is heard next, and what rings into the stretch after that. The first piece has nothing in between
}
impl Piece {
    fn new(s: &Setup, n: usize, longest: usize) -> Self {
        let (from, size) = PIECES[n];
        let most = PIECES.get(n + 1).map_or(usize::MAX, |next| next.0).min(longest).saturating_sub(from).div_ceil(size);
        let wait = if n > 0 { size } else { 0 };
        Piece {
            size, most, used: 0, newest: 0, at: 0, now: (Stage::Old, 0), heard: (Stage::Old, 0), coming: s.buffer(size), doing: s.buffer(wait),
            re: s.buffer(most * size / 4), im: s.buffer(most * size / 4), sum: std::array::from_fn(|_| s.buffer(size / 4)),
            rows: std::array::from_fn(|_| [s.buffer(size), s.buffer(size), s.buffer(wait)]),
        }
    }
    fn reset(&mut self) {
        (self.used, self.newest, self.at, self.now, self.heard) = (0, 0, 0, (Stage::Old, 0), (Stage::Old, 0));
        // The next stretch can begin in the middle of a grid cell, and what lies before must be silent
        [&mut self.coming, &mut self.doing].into_iter().for_each(|x| x.fill(0.0));
        self.rows.iter_mut().flatten().for_each(|x| x.fill(0.0));
    }
    /// Computed at once, not during the next stretch
    fn is_first(&self) -> bool {
        self.doing.is_empty()
    }

    /// `offset` is the place in the grid cell
    fn run(&mut self, offset: usize, x: &[f32], y: &mut [f32]) {
        let place = self.at + offset..self.at + offset + x.len();
        self.coming[place.clone()].copy_from_slice(x);
        let (stage, flip) = self.heard;
        let [old, new] = [flip, 1 - flip].map(|row| &self.rows[row][0][place.clone()]);
        match stage {
            Stage::Old | Stage::Warm => y.iter_mut().zip(old).for_each(|(y, x)| *y += x),
            Stage::New => y.iter_mut().zip(new).for_each(|(y, x)| *y += x),
            Stage::Fade(left) => {
                let all = fades(self.size);
                let (from, step) = ((usize::from(all - left) * self.size + place.start) as f32, 1.0 / (usize::from(all) * self.size) as f32);
                for (i, (y, (old, new))) in y.iter_mut().zip(old.iter().zip(new)).enumerate() {
                    *y += old + (new - old) * ((from + i as f32) * step);
                }
            }
        }
    }
    /// At the end of a grid cell
    fn turn(&mut self, n: usize, spin: &Spin, sounds: Pair, has_new: bool) {
        if !self.is_first() {
            self.share(n, spin, sounds);
        }
        self.at += GRID;
        if self.at < self.size {
            return;
        }
        self.at = 0;
        let (stage, flip) = self.now;
        let over = stage == Stage::New && !has_new; // the new sound is the old one from here on
        self.heard = self.now;
        self.now = (next(stage, has_new, fades(self.size)), if over { 1 - flip } else { flip });
        self.newest = (self.newest + self.most - 1) % self.most;
        self.used = self.most.min(self.used + 1);
        let last = if self.is_first() { 2 } else { 3 };
        for which in 0..2 {
            let row = &mut self.rows[self.now.1 ^ which][..last];
            row.rotate_left(1);
            if self.now.0.uses(which) {
                row[last - 1].fill(0.0);
            }
        }
        if self.is_first() {
            self.heard = self.now;
            self.at_once(n, spin, sounds);
        } else {
            std::mem::swap(&mut self.coming, &mut self.doing);
        }
    }

    /// The part of the work that belongs to this grid cell. Every cell gets the same amount
    fn share(&mut self, n: usize, spin: &Spin, sounds: Pair) {
        let (cell, cells, parts) = (self.at / GRID, self.size / GRID, self.size / 256);
        let all = self.lines(n, spin, sounds) * parts;
        for part in all * cell / cells..all * (cell + 1) / cells {
            self.line(n, spin, sounds, part / parts, part % parts);
        }
    }
    /// All of the work for a stretch as short as a grid cell
    fn at_once(&mut self, n: usize, spin: &Spin, sounds: Pair) {
        let (long, cells) = (self.size / 4, spin.cells());
        let place = self.newest * long..(self.newest + 1) * long;
        let (re, im) = (&mut self.re[place.clone()], &mut self.im[place]);
        (0..spin.steps()).for_each(|step| spin.there(step, 0..cells, &self.coming, re, im));
        for which in (0..2).filter(|which| self.now.0.uses(*which)) {
            let (count, side) = (self.count(n, sounds[which]), sounds[which]);
            if count == 0 {
                continue;
            }
            let [re, im] = &mut self.sum;
            // the stretches lie in a ring, the newest first
            let until = count.min(self.most - self.newest);
            meet((re, im), (&self.re[self.newest * long..], &self.im[self.newest * long..]), (&side.re[n], &side.im[n]), until, true);
            meet((re, im), (&self.re, &self.im), (&side.re[n][until * long..], &side.im[n][until * long..]), count - until, false);
            let (low, high) = self.rows[self.now.1 ^ which].split_at_mut(1);
            (0..spin.steps()).for_each(|step| spin.back(step, 0..cells, re, im, &mut low[0], &mut high[0]));
        }
    }
    /// The stretches of the input that meet one of this sound
    fn count(&self, n: usize, side: &Side) -> usize {
        self.used.min(side.counts[n])
    }
    /// The number of lines of work for one stretch: there, and for each sound adding up the products and back
    fn lines(&self, n: usize, spin: &Spin, sounds: Pair) -> usize {
        let one = |which: usize| match self.count(n, sounds[which]) {
            count if count > 0 && self.now.0.uses(which) => count + spin.steps(),
            _ => 0,
        };
        spin.steps() + one(0) + one(1)
    }
    fn line(&mut self, n: usize, spin: &Spin, sounds: Pair, line: usize, part: usize) {
        let long = self.size / 4;
        // 256 samples have 16 cells of the transform and 64 values
        let (cells, fours) = (part * 16..part * 16 + 16, part * 64..part * 64 + 64);
        let Some(mut line) = line.checked_sub(spin.steps()) else {
            let place = self.newest * long..(self.newest + 1) * long;
            return spin.there(line, cells, &self.doing, &mut self.re[place.clone()], &mut self.im[place]);
        };
        for which in 0..2 {
            let count = self.count(n, sounds[which]);
            if count == 0 || !self.now.0.uses(which) {
                continue;
            }
            let [re, im] = &mut self.sum;
            if line < count {
                let of = |stretch: usize| stretch * long + fours.start..stretch * long + fours.end;
                let (x, h) = (of((self.newest + line) % self.most), of(line));
                let (re, im) = (&mut re[fours.clone()], &mut im[fours.clone()]);
                if line == 0 {
                    re.fill([0.0; 4]);
                    im.fill([0.0; 4]);
                }
                return gather((re, im), (&self.re[x.clone()], &self.im[x]), (&sounds[which].re[n][h.clone()], &sounds[which].im[n][h]));
            }
            line -= count;
            if line < spin.steps() {
                let [_, low, high] = &mut self.rows[self.now.1 ^ which];
                return spin.back(line, cells, re, im, low, high);
            }
            line -= spin.steps();
        }
        unreachable!("more lines than lines() counted");
    }
}

/// One channel
struct Lane {
    past: Past, // the last grid cell and this one
    stage: Stage,          // of the samples that are multiplied as they are
    pieces: [Option<Piece>; PIECES.len()],
}
impl Lane {
    fn reset(&mut self) {
        (self.past, self.stage) = ([0.0; 2 * GRID + ROW], Stage::Old);
        self.pieces.iter_mut().flatten().for_each(Piece::reset);
    }
    fn run(&mut self, offset: usize, x: &[f32], y: &mut [f32], spins: &Spins, sounds: Pair, has_new: bool) {
        let end = offset + x.len();
        self.past[GRID + offset..GRID + end].copy_from_slice(x);
        let past = &self.past;
        match self.stage {
            Stage::Old | Stage::Warm => direct(&sounds[0].head, past, offset, y),
            Stage::New => direct(&sounds[1].head, past, offset, y),
            Stage::Fade(left) => {
                let mut new = [0.0; GRID];
                let new = &mut new[..x.len()];
                direct(&sounds[0].head, past, offset, y);
                direct(&sounds[1].head, past, offset, new);
                let from = (usize::from(fades(GRID) - left) * GRID + offset) as f32;
                y.iter_mut().zip(new).enumerate().for_each(|(i, (y, new))| *y += (*new - *y) * ((from + i as f32) / FADE as f32));
            }
        }
        self.pieces.iter_mut().flatten().for_each(|piece| piece.run(offset, x, y));
        if end == GRID {
            self.past.copy_within(GRID..2 * GRID, 0);
            self.stage = next(self.stage, has_new, fades(GRID));
            for (n, (piece, spin)) in self.pieces.iter_mut().zip(spins).enumerate() {
                if let Some((piece, spin)) = piece.as_mut().zip(spin.as_ref()) {
                    piece.turn(n, spin, sounds, has_new);
                }
            }
        }
    }
    fn is_at(&self, stage: Stage) -> bool {
        self.stage == stage && self.pieces.iter().flatten().all(|piece| piece.now.0 == stage)
    }
}
/// Multiplies as it is. `past` has the last grid cell and this one, and then room to read beyond the end of the block
fn direct(head: &[f32; GRID], past: &Past, offset: usize, y: &mut [f32]) {
    for (n, y) in y.chunks_mut(ROW).enumerate() {
        let end = GRID + offset + ROW * n;
        let (mut low, mut high) = (V::all(0.0), V::all(0.0));
        for (x, h) in past[end + 1 - GRID..end + ROW].windows(ROW).rev().zip(head) {
            let (x, h) = (x.as_chunks::<4>().0, V::all(*h));
            (low, high) = (low + V::of(&x[0]) * h, high + V::of(&x[1]) * h);
        }
        let mut sum = [[0.0; 4]; ROW / 4];
        low.to(&mut sum[0]);
        high.to(&mut sum[1]);
        y.copy_from_slice(&sum.as_flattened()[..y.len()]);
    }
}
const ROW: usize = 8;
type Past = [f32; 2 * GRID + ROW];

/// Everything but the long sound itself
#[derive(Default)]
struct Lanes {
    spins: Arc<Spins>,
    all: [Option<Lane>; MAX_CHANNELS],
}
impl Lanes {
    fn new(s: &Setup, longest: usize) -> Self {
        let has = |n: usize| longest > PIECES[n].0;
        let lane = || Lane { past: [0.0; 2 * GRID + ROW], stage: Stage::Old, pieces: std::array::from_fn(|n| has(n).then(|| Piece::new(s, n, longest))) };
        Lanes {
            spins: Arc::new(std::array::from_fn(|n| has(n).then(|| Spin::new(s, PIECES[n].1)))),
            all: std::array::from_fn(|c| (c < s.channels).then(lane)),
        }
    }
    fn reset(&mut self) {
        self.all.iter_mut().flatten().for_each(Lane::reset);
    }
    fn are_at(&self, stage: Stage) -> bool {
        self.all.iter().flatten().all(|lane| lane.is_at(stage))
    }
    fn pass(&mut self, c: usize, offset: usize, x: &[f32], y: &mut [f32], sounds: [&Kernel; 2], has_new: bool) {
        let Some(lane) = self.all.get_mut(c).and_then(Option::as_mut) else { return y.fill(0.0) };
        lane.run(offset, x, y, &self.spins, sounds.map(|sound| sound.side(c)), has_new);
    }
}

/// The filter of a sound that never changes, without a background. For programs that are not a product
#[cfg(any(test, volund_library, volund_parts))]
pub(crate) struct Still {
    sound: Kernel,
    lanes: Lanes,
    at: [usize; MAX_CHANNELS], // the place in the grid cell
    rate: f64,
}
#[cfg(any(test, volund_library, volund_parts))]
impl Still {
    pub(crate) fn new(s: &Setup, sound: &Impulse) -> Self {
        let longest = sound.len().min((LONGEST * s.rate) as usize);
        let lanes = Lanes::new(s, longest);
        Still { sound: Kernel::new(s, &lanes.spins, sound, longest), lanes, at: [0; MAX_CHANNELS], rate: s.rate }
    }
    pub(crate) fn pass(&mut self, c: usize, mut x: &[f32], mut y: &mut [f32]) {
        while !x.is_empty() {
            let count = x.len().min(GRID - self.at[c]);
            let (now, later) = y.split_at_mut(count);
            self.lanes.pass(c, self.at[c], &x[..count], now, [&self.sound; 2], false);
            self.at[c] = (self.at[c] + count) % GRID;
            (x, y) = (&x[count..], later);
        }
    }
}
#[cfg(any(test, volund_library, volund_parts))]
impl Part for Still {
    fn reset(&mut self) {
        self.lanes.reset();
        self.at = [0; MAX_CHANNELS];
    }
    fn tail(&self) -> f64 {
        self.sound.tail
    }
    fn memory(&self) -> f64 {
        self.sound.end as f64 / self.rate
    }
}
/// Seconds
const LONGEST: f64 = 60.0;

/// How far a change of the long sound has come
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    None,
    /// Every piece goes over to the new sound
    On,
    /// All of them have. Now the new sound becomes the old one for each of them
    Over,
}

/// Uses a long sound as a filter (convolution): a recording of a room, the cabinet of an amplifier, an equalizer that leaves the shape of the sound alone.
/// It has no latency of its own, at any length and any block size, and the work is spread evenly.
///
/// The long sound is the answer to a question, such as the values of the knobs it depends on. When the question changes, the answer is computed in the background,
/// and the sound goes over to it without a gap. What is still ringing keeps ringing.
///
/// ```ignore
/// fn prepare(&mut self, p: &Params, s: &Setup) {
///     self.hall.prepare(s, 4.0, Shape::of(p), |shape| shape.design()); // at most 4 seconds. design() returns an Impulse
/// }
/// fn reset(&mut self) {
///     self.hall.reset();
/// }
/// fn control(&mut self, p: &Params, cx: &Context) {
///     self.hall.ask(cx, Shape::of(p)); // every time. The same question again costs nothing
/// }
/// fn process(&mut self, _: &Params, b: &mut Block) {
///     self.hall.run(b);
/// }
/// ```
pub struct Convolution<In> {
    job: Job<In, Kernel>,
    lanes: Lanes,
    change: Change,
    rate: f64,
}
impl<In> Default for Convolution<In> {
    /// Does nothing until [`Convolution::prepare`]
    fn default() -> Self {
        Convolution { job: Job::default(), lanes: Lanes::default(), change: Change::None, rate: super::FIRST_RATE }
    }
}
impl<In: Copy + PartialEq + Send + 'static> Convolution<In> {
    /// Call it in `prepare`. `seconds` is the longest the sound can be; anything after that is left out. The answer to `first` is computed right there.
    /// `design` must give the same answer to the same question
    pub fn prepare(&mut self, s: &Setup, seconds: f64, first: In, mut design: impl FnMut(In) -> Impulse + Send + 'static) {
        let longest = (seconds.clamp(0.0, LONGEST) * s.rate).ceil() as usize;
        self.lanes = Lanes::new(s, longest);
        (self.change, self.rate) = (Change::None, s.rate);
        let (spins, rate, channels, offline) = (self.lanes.spins.clone(), s.rate, s.channels, s.offline);
        self.job.start(s, first, move |question| Kernel::new(&Setup::new(rate, channels, offline), &spins, &design(question), longest));
    }
    /// Call it once in every `control`, with what is wanted now. True when the sound has just begun to go over to a new answer
    pub fn ask(&mut self, cx: &Context, question: In) -> bool {
        self.change = match self.change {
            Change::On if self.lanes.are_at(Stage::New) => Change::Over,
            Change::Over if self.lanes.are_at(Stage::Old) => Change::None,
            same => same,
        };
        let arrived = self.job.ask_unless(cx, question, self.change != Change::None);
        // While everything is being forgotten, the answer is simply there
        if arrived && self.job.before().is_some() {
            self.change = Change::On;
        }
        arrived
    }
}
impl<In> Convolution<In> {
    /// Replaces the sound of the block with the filtered one
    pub fn run(&mut self, b: &mut Block) {
        let offset = b.offset();
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            self.pass(c, offset, x, y);
        }
    }
    /// The same for one channel, from `x` to `y`. `offset` is [`Block::offset`]. Every channel has to go through once in every block
    pub fn pass(&mut self, c: usize, offset: usize, x: &[f32], y: &mut [f32]) {
        let now = self.job.now();
        let has_new = self.change == Change::On;
        let old = if has_new { self.job.before().unwrap_or(now) } else { now };
        self.lanes.pass(c, offset, x, y, [old, now], has_new);
    }
}
impl<In> Part for Convolution<In> {
    fn reset(&mut self) {
        self.lanes.reset();
        self.change = Change::None;
    }
    /// That of the sound itself ([`Impulse::even`]), as it was in `prepare`
    fn latency(&self) -> usize {
        self.job.now().late
    }
    fn tail(&self) -> f64 {
        let now = self.job.now().tail;
        self.job.before().map_or(now, |old| old.tail.max(now))
    }
    fn memory(&self) -> f64 {
        let now = self.job.now().end;
        self.job.before().map_or(now, |old| old.end.max(now)) as f64 / self.rate
    }
}
