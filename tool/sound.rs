//! Measures a finished sound: levels, faults with their places, and what differs between two (docs/spec.md 16.1)

use crate::songs::Print;
use crate::wav::Wave;
use std::borrow::Cow;
use std::f64::consts::{PI, SQRT_2};
use volund::dsp::{Fft, Loudness, TruePeak};
use volund::glue::setup;

const QUIET: f32 = 4e-5; // about −88 dBFS. Quieter than this is silence: 16 bits with noise added to hide the steps stay below it
const NEAR: usize = 2; // the samples that a step itself touches

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Left,
    Right,
    Both,
}
impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Both => "both",
        }
    }
}

/// The sound does not join between the sample before `at` and `at`
#[derive(Clone, Debug)]
pub struct Step {
    pub at: usize,
    pub side: Side,
    pub size: f64,
    pub times: f64, // how many times larger than the largest around it
}
#[derive(Clone, Debug)]
pub struct Gap {
    pub at: usize,
    pub side: Side,
    pub long: usize,
}
#[derive(Clone, Debug)]
pub struct Clip {
    pub at: usize,
    pub side: Side,
    pub long: usize,
    pub level: f64,
}
/// Steps that repeat, and their usual distance in samples
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub count: usize,
    pub every: usize,
}

/// Everything that was measured. Sizes are from 0 to 1 (1 is 0 dBFS)
#[derive(Debug)]
pub struct Heard {
    pub lufs: f64,
    pub loudest: f64, // LUFS of the loudest 3 seconds
    pub true_peak: f64,
    pub peak: f64,
    pub rms: f64,
    pub parts: Vec<(usize, f64, f64)>, // from which sample, RMS, peak
    pub octaves: Vec<(f64, f64)>,      // Hz, and the square of the RMS
    pub sides: Vec<f64>,               // the RMS of each channel
    pub alike: Option<f64>,            // of the two sides. None if there is one, or if one is silent
    pub steps: Vec<Step>,
    pub edges: Edges,
    pub gaps: Vec<Gap>,
    pub silences: Vec<(usize, usize)>, // from where, how long
    pub clips: Vec<Clip>,
    pub over: usize,
    pub dc: Vec<f64>,
    pub wrong: Sided, // values that are not numbers
    pub print: String,
}

fn square(x: &f32) -> f64 {
    f64::from(*x) * f64::from(*x)
}
pub fn rms(x: &[f32]) -> f64 {
    (x.iter().map(square).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
pub fn top(x: &[f32]) -> f64 {
    f64::from(x.iter().fold(0.0_f32, |top, x| top.max(x.abs())))
}
/// Seconds as samples
fn span(rate: u32, seconds: f64) -> usize {
    ((f64::from(rate) * seconds).round() as usize).max(1)
}

/// Samples, and on which side each is
type Sided = Vec<(usize, Side)>;

/// The places of the values that are not numbers, and the sound with 0 there. All that is measured is measured of this
fn finite(wave: &Wave) -> (Sided, Cow<'_, [Vec<f32>]>) {
    let wrong = join(wave.sound.iter().map(|x| x.iter().enumerate().filter(|(_, x)| !x.is_finite()).map(|(i, _)| i).collect()).collect(), |i| *i, |a, b| a == b);
    if wrong.is_empty() {
        return (wrong, Cow::Borrowed(&wave.sound));
    }
    let clean = wave.sound.iter().map(|x| x.iter().map(|x| if x.is_finite() { *x } else { 0.0 }).collect()).collect();
    (wrong, Cow::Owned(clean))
}

pub fn hear(wave: &Wave) -> Heard {
    let (rate, count) = (wave.rate, wave.len());
    let (wrong, sound) = finite(wave);
    let sound = &sound[..];

    let gaps = join(sound.iter().map(|x| gaps(x, rate)).collect(), |gap: &(usize, usize)| gap.0, |a, b| a.0.abs_diff(b.0) <= NEAR && a.1.abs_diff(b.1) <= 2 * NEAR);
    let gaps: Vec<Gap> = gaps.into_iter().map(|((at, long), side)| Gap { at, side, long }).collect();
    let (mut steps, mut edges) = (Vec::new(), Vec::new());
    for x in sound {
        let (one, more) = breaks(x, rate);
        steps.push(one);
        edges.push(more);
    }
    let mut steps: Vec<Step> = join(steps, |step| step.at, |a, b| a.at.abs_diff(b.at) <= 1)
        .into_iter()
        .map(|(step, side)| Step { side, ..step })
        .collect();
    // On the other side it may be hidden by what plays there
    for step in steps.iter_mut().filter(|step| step.side != Side::Both) {
        let other = sound.get(usize::from(step.side == Side::Left));
        if other.is_some_and(|x| f64::from(open(x, step.at)) >= 0.25 * step.size) {
            step.side = Side::Both;
        }
    }
    // The ends of a gap, and a value that is not a number, are told once
    let is_told = |at: usize| {
        let near = |place: usize| place.abs_diff(at) <= 2 * NEAR;
        gaps.iter().any(|gap| near(gap.at) || near(gap.at + gap.long)) || wrong.iter().any(|one| near(one.0))
    };
    steps.retain(|step| !is_told(step.at));

    let (lufs, loudest, true_peak) = loudness(sound, rate);
    let clips = join(sound.iter().map(|x| clips(x)).collect(), |clip: &(usize, usize, f64)| clip.0, |a, b| a.0 == b.0 && a.1 == b.1);
    let part = |i: usize| i * count / 32;
    let of_all = |measure: fn(&[f32]) -> f64, from: usize, to: usize| -> Vec<f64> { sound.iter().map(|x| measure(&x[from..to])).collect() };
    let mean = |all: Vec<f64>| (all.iter().map(|x| x * x).sum::<f64>() / all.len().max(1) as f64).sqrt();
    let largest = |all: Vec<f64>| all.into_iter().fold(0.0, f64::max);
    Heard {
        lufs, loudest, true_peak,
        peak: largest(of_all(top, 0, count)),
        rms: mean(of_all(rms, 0, count)),
        parts: (0..32).map(|i| (part(i), mean(of_all(rms, part(i), part(i + 1))), largest(of_all(top, part(i), part(i + 1))))).collect(),
        octaves: octaves(sound, rate),
        sides: of_all(rms, 0, count),
        alike: if let [left, right] = sound { likeness(left, right) } else { None },
        steps,
        edges: usual(&edges),
        gaps,
        silences: silences(sound, rate),
        clips: clips.into_iter().map(|((at, long, level), side)| Clip { at, side, long, level }).collect(),
        over: sound.iter().flatten().filter(|x| x.abs() > 1.0).count(),
        dc: sound.iter().map(|x| direct(x, rate)).collect(),
        wrong,
        print: Print::of(&wave.sound).bits,
    }
}

/// Puts what was found on the left and on the right into one row, in the order of time. What is the same on both is there once
fn join<T>(sides: Vec<Vec<T>>, at: impl Fn(&T) -> usize, is_same: impl Fn(&T, &T) -> bool) -> Vec<(T, Side)> {
    let mut sides = sides.into_iter();
    let mut all: Vec<(T, Side)> = sides.next().unwrap_or_default().into_iter().map(|one| (one, Side::Left)).collect();
    let mut from = 0;
    for one in sides.next().unwrap_or_default() {
        while from < all.len() && at(&all[from].0) + 2 * NEAR < at(&one) {
            from += 1;
        }
        let twin = (from..all.len()).take_while(|&i| at(&all[i].0) <= at(&one) + 2 * NEAR).find(|&i| all[i].1 == Side::Left && is_same(&all[i].0, &one));
        match twin {
            Some(i) => all[i].1 = Side::Both,
            None => {
                let place = (from..all.len()).find(|&i| at(&all[i].0) > at(&one)).unwrap_or(all.len());
                all.insert(place, (one, Side::Right));
            }
        }
    }
    all
}

// ---- Faults ----

/// How far apart the two sides are between i − 1 and i, when each goes on as straight as it came
fn open(x: &[f32], i: usize) -> f32 {
    ((x[i] - 0.5 * (x[i + 1] - x[i])) - (x[i - 1] + 0.5 * (x[i - 1] - x[i - 2]))).abs()
}

/// Steps, and the places of those that repeat
fn breaks(x: &[f32], rate: u32) -> (Vec<Step>, Vec<usize>) {
    const LEAST: f32 = 0.003; // −50 dBFS
    let (close, before, far) = (span(rate, 0.0015), span(rate, 0.005), span(rate, 0.05));
    if x.len() < 4 {
        return Default::default();
    }
    let wide: Vec<f32> = [0.0; 2].into_iter().chain((2..x.len() - 1).map(|i| open(x, i))).chain([0.0]).collect();
    let largest = |from: usize, to: usize| wide[from.min(wide.len())..to.min(wide.len())].iter().fold(0.0_f32, |top, x| top.max(*x));
    let mut all: Vec<(Step, bool)> = Vec::new(); // and whether a sound starts there
    for (i, &size) in wide.iter().enumerate().filter(|(_, size)| **size >= LEAST) {
        // First what rules out nearly all of them
        if [i + NEAR + 1, i.saturating_sub(NEAR + 1)].iter().any(|&k| wide.get(k).is_some_and(|other| other * 4.0 >= size)) {
            continue;
        }
        let bend = ((x[i + 1] - x[i]) - (x[i - 1] - x[i - 2])).abs();
        if size <= bend || all.last().is_some_and(|last| i - last.0.at < before) {
            continue;
        }
        let around = largest(i.saturating_sub(NEAR + close), i.saturating_sub(NEAR)).max(largest(i + NEAR + 1, i + NEAR + 1 + close));
        let (old, new) = (rms(&x[i.saturating_sub(before)..i]), rms(&x[i..(i + before).min(x.len())]));
        if around * 4.0 < size && f64::from(size) > 0.1 * old.max(new) {
            let step = Step { at: i, side: Side::Left, size: f64::from(size), times: f64::from(size / around.max(1e-6)) };
            let (old_long, new_long) = (rms(&x[i.saturating_sub(4 * before)..i]), rms(&x[i..(i + 4 * before).min(x.len())]));
            all.push((step, new > 1.5 * old && new_long > 1.5 * old_long));
        }
    }
    // Two more of about this size close by: they repeat
    let repeats = |k: usize| {
        let (at, size) = (all[k].0.at, all[k].0.size);
        let past = all[..k].iter().rev().take_while(|one| at - one.0.at <= far);
        let next = all[k + 1..].iter().take_while(|one| one.0.at - at <= far);
        past.chain(next).filter(|one| one.0.size * 2.0 >= size).take(2).count() == 2
    };
    // Sounds that are about as sharp close by, such as a cymbal: then nobody can tell
    let is_hidden = |k: usize| {
        let (at, size) = (all[k].0.at, all[k].0.size);
        let from = at.saturating_sub(far);
        let sharp = wide[from..(at + far).min(wide.len())].iter().enumerate().filter(|(_, other)| f64::from(**other) * 2.0 >= size).map(|(i, _)| from + i);
        let known = |i: usize| all[k.saturating_sub(64)..(k + 64).min(all.len())].iter().any(|one| one.0.at.abs_diff(i) <= NEAR);
        sharp.filter(|i| !known(*i)).take(2).count() == 2
    };
    let kinds: Vec<(bool, bool)> = (0..all.len()).map(|k| (is_hidden(k), repeats(k))).collect();
    let (mut steps, mut edges) = (Vec::new(), Vec::new());
    for ((step, is_start), kind) in all.into_iter().zip(kinds) {
        match kind {
            (true, _) => {}
            (_, true) => edges.push(step.at),
            _ if is_start => {}
            _ => steps.push(step),
        }
    }
    (steps, edges)
}
/// How many repeat on the side with more of them, and the distance that is in the middle of all distances
fn usual(sides: &[Vec<usize>]) -> Edges {
    let Some(most) = sides.iter().max_by_key(|side| side.len()) else { return Edges::default() };
    let mut every: Vec<usize> = most.windows(2).map(|two| two[1] - two[0]).collect();
    every.sort_unstable();
    Edges { count: most.len(), every: every.get(every.len() / 2).copied().unwrap_or(0) }
}

/// The stretches where all the channels are silent for `least` samples or more
fn quiet(channels: &[&[f32]], least: usize) -> Vec<(usize, usize)> {
    let (mut all, mut from) = (Vec::new(), None);
    let count = channels.first().map_or(0, |x| x.len());
    for i in 0..=count {
        let is_quiet = i < count && channels.iter().all(|x| x[i].abs() <= QUIET);
        match (is_quiet, from) {
            (true, None) => from = Some(i),
            (false, Some(start)) => {
                if i - start >= least {
                    all.push((start, i - start));
                }
                from = None;
            }
            _ => {}
        }
    }
    all
}
fn silences(sound: &[Vec<f32>], rate: u32) -> Vec<(usize, usize)> {
    quiet(&sound.iter().map(Vec::as_slice).collect::<Vec<_>>(), span(rate, 1.0))
}
/// Silence in the middle of a sound: it was still loud 1 ms before
fn gaps(x: &[f32], rate: u32) -> Vec<(usize, usize)> {
    let (short, past, long) = (span(rate, 0.001), span(rate, 0.5), span(rate, 1.0));
    let mut all = quiet(&[x], short.saturating_sub(1).max(2));
    all.retain(|&(at, count)| {
        let last = rms(&x[at.saturating_sub(short)..at]);
        count < long && at > 0 && at + count < x.len() && last >= 0.001 && last >= 0.05 * top(&x[at.saturating_sub(past)..at])
    });
    all
}

/// Runs of 3 or more at exactly the highest or lowest value, which the wave runs into instead of turning around: from where, how long, the level
fn clips(x: &[f32]) -> Vec<(usize, usize, f64)> {
    const LEAST: f32 = 0.1;
    const CORNER: f32 = 2.5e-4; // 8 steps of 16 bits. A slow wave of 16 bits also stays on its top for a while, but it comes there more slowly
    let (high, low) = x.iter().fold((0.0_f32, 0.0_f32), |(high, low), x| (high.max(*x), low.min(*x)));
    let (mut all, mut i) = (Vec::new(), 0);
    while i < x.len() {
        let level = x[i];
        let is_end = (level == high && high >= LEAST) || (level == low && low <= -LEAST);
        let long = if is_end { x[i..].iter().take_while(|x| **x == level).count() } else { 1 };
        let drop = |k: Option<usize>| k.and_then(|k| x.get(k)).map_or(0.0, |x| (level - x).abs());
        if long >= 3 && drop(i.checked_sub(1)).max(drop(Some(i + long))) > CORNER {
            all.push((i, long, f64::from(level.abs())));
        }
        i += long;
    }
    all
}

/// How far the middle is from 0, if it is on the same side in every second that is not silent
fn direct(x: &[f32], rate: u32) -> f64 {
    let long = span(rate, 1.0).min((x.len() / 4).max(1));
    let means = x.chunks_exact(long).filter(|x| rms(x) > 1e-4).map(|x| x.iter().map(|x| f64::from(*x)).sum::<f64>() / x.len() as f64);
    let all: Vec<f64> = means.collect();
    let is_one_side = all.iter().all(|mean| *mean > 0.0) || all.iter().all(|mean| *mean < 0.0);
    if is_one_side { all.into_iter().min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0) } else { 0.0 }
}

// ---- Levels and pitch ----

/// LUFS of the whole, LUFS of the loudest 3 seconds, and the peak between the samples
pub fn loudness(sound: &[Vec<f32>], rate: u32) -> (f64, f64, f64) {
    let setup = setup(f64::from(rate), sound.len());
    let (mut loudness, mut peak) = (Loudness::default(), TruePeak::default());
    loudness.prepare(&setup);
    peak.prepare(&setup);
    let (mut loudest, mut high) = (f32::NEG_INFINITY, 0.0_f32);
    let (count, tenth) = (sound.first().map_or(0, Vec::len), span(rate, 0.1));
    for i in 0..count {
        let mut both = [0.0; 2];
        for (c, x) in sound.iter().enumerate() {
            both[c] = x[i];
            high = high.max(peak.next(c, x[i]));
        }
        loudness.next(both);
        if i % tenth == tenth - 1 {
            loudest = loudest.max(loudness.short_term());
        }
    }
    for c in 0..sound.len() {
        for _ in 0..16 {
            high = high.max(peak.next(c, 0.0)); // it looks a few samples back
        }
    }
    (f64::from(loudness.integrated()), f64::from(loudest), f64::from(high).max(sound.iter().map(|x| top(x)).fold(0.0, f64::max)))
}

/// The strength of each frequency around `at`: `size / 2` numbers. The sum over all of them is the mean square of the sound
pub struct Ear {
    fft: Fft,
    window: Vec<f32>,
    scale: f64,
    re: Vec<f32>,
    im: Vec<f32>,
}
impl Ear {
    pub fn new(size: usize) -> Ear {
        let mut fft = Fft::default();
        fft.prepare(&setup(48000.0, 2), size);
        let window: Vec<f32> = (0..size).map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / size as f64).cos()) as f32).collect();
        let scale = 1.0 / (size as f64 * window.iter().map(square).sum::<f64>());
        Ear { fft, window, scale, re: vec![0.0; size], im: vec![0.0; size] }
    }
    /// Two channels at a time, one as the real and one as the imaginary part
    pub fn hear(&mut self, sound: &[Vec<f32>], from: isize, out: &mut [f64]) {
        let size = self.window.len();
        let at = |x: Option<&Vec<f32>>, i: usize| x.and_then(|x| x.get(usize::try_from(from + i as isize).ok()?)).copied().unwrap_or(0.0);
        for i in 0..size {
            (self.re[i], self.im[i]) = (at(sound.first(), i) * self.window[i], at(sound.get(1), i) * self.window[i]);
        }
        self.fft.forward(&mut self.re, &mut self.im);
        for (k, out) in out.iter_mut().enumerate().take(size / 2) {
            let power = |k: usize| square(&self.re[k]) + square(&self.im[k]);
            *out = (power(k) + if k == 0 { 0.0 } else { power(size - k) }) * self.scale / sound.len().max(1) as f64;
        }
    }
}
/// How many samples to hear at a time, for a step of 6 Hz or less from one frequency to the next (12 Hz at 768 kHz). 8192 at 48 kHz
pub fn fine(rate: u32) -> usize {
    (rate as usize / 6).next_power_of_two().min(65536) // the most that Fft takes
}
fn octaves(sound: &[Vec<f32>], rate: u32) -> Vec<(f64, f64)> {
    let size = fine(rate);
    let (mut ear, mut one, mut sum) = (Ear::new(size), vec![0.0; size / 2], vec![0.0; size / 2]);
    let count = sound.first().map_or(0, Vec::len);
    let mut heard = 0;
    for from in (0..count).step_by(size / 2) {
        ear.hear(sound, from as isize - (size / 4) as isize, &mut one);
        sum.iter_mut().zip(&one).for_each(|(sum, one)| *sum += one);
        heard += 1;
    }
    let step = f64::from(rate) / size as f64;
    let bands = [31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0].into_iter().filter(|hz| hz / SQRT_2 < f64::from(rate) / 2.0);
    let strength = |hz: f64| {
        let inside = |k: usize| (hz / SQRT_2..hz * SQRT_2).contains(&(k as f64 * step));
        sum.iter().enumerate().filter(|(k, _)| inside(*k)).map(|(_, x)| x).sum::<f64>() / f64::from(heard.max(1))
    };
    bands.map(|hz| (hz, strength(hz))).collect()
}
/// 1 the same shape, 0 unrelated, −1 opposite. None if one of them is silent: that is like nothing, and not unlike it either
pub fn likeness(a: &[f32], b: &[f32]) -> Option<f64> {
    likeness_of(&[(a, b)])
}
/// The same for the pairs one after another, as if each side were one sound
fn likeness_of(pairs: &[(&[f32], &[f32])]) -> Option<f64> {
    let sum = |one: fn(f64, f64) -> f64| pairs.iter().flat_map(|(a, b)| a.iter().zip(*b)).map(|(a, b)| one(f64::from(*a), f64::from(*b))).sum::<f64>();
    let size = (sum(|a, _| a * a) * sum(|_, b| b * b)).sqrt();
    (size > 0.0).then(|| (sum(|a, b| a * b) / size).clamp(-1.0, 1.0))
}

// ---- Two files ----

/// What one of the two has before the stretch that is there in both, and after it, in samples
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ends {
    pub before: usize,
    pub after: usize,
}

/// How the second differs from the first. Places are those in the first
#[derive(Debug)]
pub struct Difference {
    pub same: bool,
    pub long: [usize; 2],                 // how many samples each of them has
    pub both: usize,                      // how many are there in both once the second is moved back. What follows is measured of these
    pub missing: Ends,                    // only in the first
    pub extra: Ends,                      // only in the second
    pub wrong: [Sided; 2],                // the values of each that are not numbers. They are taken as 0, as in Heard
    pub shift: Option<i64>,               // None if they are different sounds, if one is silent, or if there is nothing in both
    pub inverted: bool,                   // the second is upside down. What is measured is measured after turning it back
    pub silent: [bool; 2],
    pub alike: Option<f64>,               // None if one is silent, or if there is nothing in both
    pub largest: f64,
    pub at: usize,
    pub side: Side,
    pub first: Option<usize>,
    pub rms: f64,
    pub louder: Option<f64>, // dB
}

/// How far apart two samples are. Only at the largest numbers there are does f32 not reach
fn apart(a: f32, b: f32) -> f64 {
    let gap = (a - b).abs();
    if gap.is_finite() { f64::from(gap) } else { (f64::from(a) - f64::from(b)).abs() }
}

pub fn compare(a: &Wave, b: &Wave) -> Difference {
    // Whether they are the same is a matter of the samples as they are, and everything else of the sound
    let same = a.sound.len() == b.sound.len() && a.sound.iter().zip(&b.sound).all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits()));
    let long = [a.len(), b.len()];
    let ((wrong_a, a), (wrong_b, b)) = (finite(a), finite(b));
    let (shift, inverted) = if same { (0, false) } else { shift(&a, &b) };
    let silent = [&a, &b].map(|sound| sound.iter().flatten().all(|x| *x == 0.0));
    let b: Cow<[Vec<f32>]> = if inverted { b.iter().map(|x| x.iter().map(|x| -x).collect()).collect() } else { b };
    // The stretch that is there in both
    let (from, late) = ((-shift).max(0) as usize, shift.max(0) as usize);
    let count = long[0].saturating_sub(from).min(long[1].saturating_sub(late));
    let ends = |long: usize, before: usize| Ends { before: before.min(long), after: long.saturating_sub(before + count) };
    let pairs: Vec<(&[f32], &[f32])> = a.iter().zip(b.iter()).map(|(a, b)| (&a[a.len().min(from)..][..count], &b[b.len().min(late)..][..count])).collect();
    let (mut largest, mut at, mut first, mut power) = (0.0_f64, 0, None::<usize>, 0.0);
    let mut sizes = Vec::new();
    for (a, b) in &pairs {
        for (i, (a, b)) in a.iter().zip(*b).enumerate() {
            let gap = apart(*a, *b);
            if gap > largest {
                (largest, at) = (gap, i);
            }
            if gap > f64::from(1e-6_f32) && first.is_none_or(|first| i < first) {
                first = Some(i);
            }
            power += gap * gap;
        }
        sizes.push([rms(a), rms(b)]);
    }
    let [one, two] = [0, 1].map(|k| sizes.iter().map(|size| size[k] * size[k]).sum::<f64>().sqrt());
    let there: Vec<bool> = pairs.iter().map(|(a, b)| count > 0 && apart(a[at], b[at]) >= largest).collect();
    let alike = likeness_of(&pairs);
    Difference {
        same, long, inverted, silent, alike, largest,
        both: count,
        missing: ends(long[0], from),
        extra: ends(long[1], late),
        wrong: [wrong_a, wrong_b],
        shift: (count > 0 && (same || alike.is_some_and(|alike| alike >= 0.5))).then_some(shift),
        at: at + from,
        side: match there[..] {
            [true, true] => Side::Both,
            [false, true] => Side::Right,
            _ => Side::Left,
        },
        first: first.map(|first| first + from),
        rms: (power / (count * pairs.len()).max(1) as f64).sqrt(),
        louder: (one > 0.0 && two > 0.0).then(|| 20.0 * (two / one).log10()),
    }
}

/// How much later b comes, and whether it is upside down. Looks at the 3 loudest places, first for where the two fit best, and then exactly
fn shift(a: &[Vec<f32>], b: &[Vec<f32>]) -> (i64, bool) {
    const LONG: usize = 32768; // from the first
    const SIZE: usize = 65536; // from the second: half of LONG more on either side
    const FAR: i64 = 16384;
    let count = a.first().map_or(0, Vec::len);
    let power = |from: usize| a.iter().map(|x| x[from..(from + LONG).min(count)].iter().map(square).sum::<f64>()).sum::<f64>();
    let mut places: Vec<(f64, usize)> = (0..count).step_by(LONG).map(|from| (power(from), from)).collect();
    places.sort_by(|a, b| b.0.total_cmp(&a.0));
    places.truncate(3);
    let mut fft = Fft::default();
    fft.prepare(&setup(48000.0, 2), SIZE);
    let get = |x: &[f32], i: i64| usize::try_from(i).ok().and_then(|i| x.get(i)).copied().unwrap_or(0.0);
    let mut fits = vec![0.0_f64; SIZE];
    for &(_, from) in &places {
        for (a, b) in a.iter().zip(b) {
            // a in the real part, b in the imaginary part. Then the spectrum of each is taken out of the sum
            let mut re: Vec<f32> = (0..SIZE).map(|i| if i < LONG { get(a, (from + i) as i64) } else { 0.0 }).collect();
            let mut im: Vec<f32> = (0..SIZE).map(|i| get(b, from as i64 + i as i64 - FAR)).collect();
            fft.forward(&mut re, &mut im);
            let (mut both, mut turned) = (vec![0.0_f32; SIZE], vec![0.0_f32; SIZE]);
            for k in 0..SIZE {
                let n = (SIZE - k) % SIZE;
                let (ar, ai) = (0.5 * (re[k] + re[n]), 0.5 * (im[k] - im[n]));
                let (br, bi) = (0.5 * (im[k] + im[n]), -0.5 * (re[k] - re[n]));
                (both[k], turned[k]) = (br * ar + bi * ai, bi * ar - br * ai);
            }
            fft.back(&mut both, &mut turned);
            fits.iter_mut().zip(&both).for_each(|(fit, x)| *fit += f64::from(*x));
        }
    }
    // The shape decides and not the level: how much of b is left over after taking out as much of a as fits. Only where both are there
    let long = b.first().map_or(0, Vec::len) as i64;
    let left = |shift: i64, way: f64| {
        let (mut aa, mut ab, mut bb) = (0.0, 0.0, 0.0);
        for &(_, from) in &places {
            for (a, b) in a.iter().zip(b) {
                let first = (from as i64).max(-shift);
                let last = ((from + LONG).min(count) as i64).min(long - shift);
                if first < last {
                    for (x, y) in a[first as usize..last as usize].iter().zip(&b[(first + shift) as usize..]) {
                        let (x, y) = (f64::from(*x), f64::from(*y));
                        (aa, ab, bb) = (aa + x * x, ab + x * y, bb + y * y);
                    }
                }
            }
        }
        if aa * bb > 0.0 && way * ab > 0.0 { 1.0 - ab * ab / (aa * bb) } else { 1.0 }
    };
    // From each top on to where it fits best, sample by sample
    let climb = |from: i64, turn: f64| {
        let mut here = (left(from, turn), from);
        for way in [-1, 1] {
            while let next = (left(here.1 + way, turn), here.1 + way)
                && next.0 < here.0
                && next.1.abs() <= FAR
            {
                here = next;
            }
        }
        here
    };
    // The best place with b as it is (turn 1) or upside down (−1), and what is left over there
    let best = |turn: f64| {
        // The tops of the 16 highest hills. With a beat that repeats there are several, and in a low sound they are wide
        let fit = |k: usize| turn * fits[k];
        let mut tops: Vec<usize> = (0..=2 * FAR as usize).filter(|&k| fit(k) >= fit(k.saturating_sub(1)) && fit(k) >= fit(k + 1)).collect();
        tops.sort_by(|&a, &b| fit(b).total_cmp(&fit(a)));
        tops.truncate(16);
        // Of those that fit equally well, the smallest shift
        let all: Vec<(f64, i64)> = tops.into_iter().map(|top| top as i64 - FAR).chain([0]).map(|from| climb(from, turn)).collect();
        let least = all.iter().map(|one| one.0).fold(1.0, f64::min);
        (least, all.into_iter().filter(|one| one.0 <= least + 1e-12).map(|one| one.1).min_by_key(|shift| shift.abs()).unwrap_or(0))
    };
    // A steady tone upside down is also a shifted one, and an effect that bends the wave can look a little like either. So it is only upside down if that fits much better,
    // and with 3/4 of the shorter one in both. A small part of a steady tone fits somewhere by chance
    const MUCH: f64 = 4.0;
    let up = best(1.0);
    if up.0 < 1e-9 {
        return (up.1, false);
    }
    let down = best(-1.0);
    let (count, late) = (count as i64, down.1);
    let both = (count - (-late).max(0)).min(long - late.max(0));
    if MUCH * down.0 < up.0 && 4 * both >= 3 * count.min(long) { (late, true) } else { (up.1, false) }
}
