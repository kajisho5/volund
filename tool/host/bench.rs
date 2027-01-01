//! The workbench of the checks: puts the same sound and the same knob movements through the plug-in under many conditions

use super::look;
use super::plugin::{Block, CHANNELS, Done, Face, Finger, Key, Module, Param, Plugin, Point, Stop, Transport, lend};
use crate::text::say;
use super::watch::thread_time;
use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

/// The same seed gives the same numbers on every system (splitmix64)
pub struct Random(u64);
impl Random {
    pub fn new(seed: u64) -> Self {
        Random(seed)
    }
    /// At least 0 and below 1
    pub fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = self.0;
        let z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.unit() * n as f64) as usize
    }
}

#[derive(Clone, Default)]
pub struct Sound {
    pub channels: Vec<Vec<f32>>,
}
impl Sound {
    pub fn silence(channels: usize, frames: usize) -> Self {
        Sound { channels: vec![vec![0.0; frames]; channels] }
    }
    /// Noise of −20 dBFS on average (−15 dBFS at most)
    pub fn noise(channels: usize, frames: usize, seed: u64) -> Self {
        let mut r = Random::new(seed);
        let mut channel = || -> Vec<f32> { (0..frames).map(|_| ((r.unit() * 2.0 - 1.0) * 0.173_205_08) as f32).collect() };
        Sound { channels: (0..channels).map(|_| channel()).collect() }
    }
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }
    /// Joins it to the end
    pub fn add(&mut self, next: &Sound) {
        self.channels.iter_mut().zip(&next.channels).for_each(|(x, next)| x.extend(next));
    }
    /// ∞ if there is a value that is not finite
    pub fn peak(&self, part: Range<usize>) -> f32 {
        let part = part.start.min(self.frames())..part.end.min(self.frames());
        let all = self.channels.iter().flat_map(|x| &x[part.clone()]);
        all.fold(0.0, |top, x| if x.is_finite() { top.max(x.abs()) } else { f32::INFINITY })
    }
    pub fn top(&self) -> f32 {
        self.peak(0..self.frames())
    }
    fn part(&self, at: usize, frames: usize) -> [&[f32]; CHANNELS] {
        self.part_from(0, at, frames)
    }
    /// The channels from number `first` on
    fn part_from(&self, first: usize, at: usize, frames: usize) -> [&[f32]; CHANNELS] {
        std::array::from_fn(|c| self.channels.get(first + c).map_or(&[][..], |x| &x[at..at + frames]))
    }
}

/// The shortest and the longest note (in seconds)
const NOTE: (f64, f64) = (0.06, 0.56);

/// The notes to play. Where there is sound, they are pressed on top of each other to form chords, and where the sound ends, all of them are released.
/// The times line up with neither blocks nor the grid. They are decided in seconds and then turned into samples, so it is the same song at every rate.
/// With `moves`, the finger on every key moves as well. The notes stay the same
pub fn phrase(sound: &Sound, rate: f64, moves: bool) -> Vec<Key> {
    const QUIET: usize = 64; // this many 0s in a row are silence
    const NOTES: [u8; 7] = [0, 3, 5, 7, 10, 12, 15];
    let (mut r, mut all, mut at, mut hand) = (Random::new(77), Vec::new(), 0, Random::new(78));
    // keys held to the end of the sound are released at its last sample too. Otherwise they would go on sounding in the checks that continue with silence
    let last = sound.frames().saturating_sub(1);
    let is_loud = |i: usize| sound.channels.iter().any(|x| x[i] != 0.0);
    while let Some(start) = (at..sound.frames()).find(|&i| is_loud(i)) {
        let mut end = start + 1;
        while let Some(next) = (end..sound.frames().min(end + QUIET)).find(|&i| is_loud(i)) {
            end = next + 1;
        }
        let sample = |seconds: f64| start + (seconds * rate).round() as usize;
        let mut time = 0.0; // seconds counted from start
        let mut held: Vec<(f64, u8)> = Vec::new(); // the time of the release, and the key
        while sample(time) < end {
            // uses the same number of random numbers even in a round that does not play
            let key = 41 + NOTES[r.below(NOTES.len())] + 12 * r.below(3) as u8;
            let [force, long, wait] = [0.25 + 0.75 * r.unit(), NOTE.0 + (NOTE.1 - NOTE.0) * r.unit(), 0.03 + 0.12 * r.unit()];
            if sample(time) < last && !held.iter().any(|one| one.1 == key) {
                all.push(Key::press(sample(time), key, force as f32));
                held.push((time + long, key));
                // some fingers are not at rest when the note begins, and some move while it is held or rings out
                for part in [0.0, 0.0, 0.2, 0.5, 0.8, 1.05].into_iter().filter(|_| moves) {
                    let (which, x, moved) = (hand.below(3), hand.unit(), sample(time + part * long));
                    let (finger, to) = [(Finger::Bend, x * 14.0 - 7.0), (Finger::Press, x), (Finger::Slide, x * 2.0 - 1.0)][which];
                    if moved < last {
                        all.push(Key { time: moved, key, force: to as f32, finger: Some(finger) });
                    }
                }
            }
            time += wait;
            held.retain(|&(off, key)| {
                let over = off <= time;
                if over {
                    all.push(Key::release(sample(off).min(end).min(last), key));
                }
                !over
            });
        }
        all.extend(held.into_iter().map(|(_, key)| Key::release(end.min(last), key)));
        at = end;
    }
    all.sort_by_key(|key| (key.time, key.finger.is_some(), key.finger.is_none() && key.force > 0.0)); // at the same time, releases come first, and movements last
    all
}

pub fn decibels(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

#[derive(Clone, Copy)]
pub struct Knot {
    pub time: usize,
    pub value: f64,
}
/// The movement of a knob. Between points it is a straight line. For a jump, points are put on 2 samples next to each other
#[derive(Clone)]
pub struct Curve {
    pub param: usize,
    pub knots: Vec<Knot>,
}
impl Curve {
    pub fn new<const N: usize>(param: usize, knots: [(usize, f64); N]) -> Self {
        Curve { param, knots: knots.map(|(time, value)| Knot { time, value }).into() }
    }
    /// `next` is the first corner after `time`
    fn between(&self, next: usize, time: usize) -> f64 {
        let Some(before) = next.checked_sub(1) else { return self.knots[0].value };
        let a = self.knots[before];
        let Some(b) = self.knots.get(next) else { return a.value };
        a.value + (b.value - a.value) * (time - a.time) as f64 / (b.time - a.time) as f64
    }
    fn at(&self, time: usize) -> f64 {
        self.between(self.knots.partition_point(|knot| knot.time <= time), time)
    }
}

pub type Values = Vec<f64>;

#[derive(Clone)]
pub struct Take {
    pub input: Sound,
    pub side: Sound, // if empty, no sidechain is connected. The channels of the first one, then those of the others. One without channels here is not connected
    pub keys: Vec<Key>, // the notes to play, in the order of time
    pub curves: Vec<Curve>,
    pub exact: bool, // knobs that jump do so at their own sample, also in CLAP. For curves that only jump
    pub from: i64,                             // where in the song it starts (in samples)
    pub transport: Rc<dyn Fn(i64) -> Transport>, // position in the song → the values the host gives
}
impl Take {
    /// One part. The knobs jump from their values at the start of the whole to their values at that place
    pub fn part(&self, part: Range<usize>) -> Take {
        let start = part.start;
        let part = start..part.end.min(self.input.frames());
        let cut = |sound: &Sound| Sound { channels: sound.channels.iter().map(|x| x[part.clone()].to_vec()).collect() };
        let curves = self.curves.iter().map(|whole| {
            let mut curve = Curve::new(whole.param, [(0, whole.knots[0].value), (1, whole.at(start + 1))]);
            let rest = whole.knots.iter().filter(|knot| knot.time > start + 1);
            curve.knots.extend(rest.map(|knot| Knot { time: knot.time - start, value: knot.value }));
            curve
        });
        // keys that were held at the start are pressed again there, with the finger where it was
        let mut keys: Vec<Key> = Vec::new();
        for key in self.keys.iter().filter(|key| key.time < part.end) {
            if key.time >= start {
                keys.push(Key { time: key.time - start, ..*key });
            } else if key.finger.is_some() {
                keys.retain(|held| (held.key, held.finger) != (key.key, key.finger));
                if keys.iter().any(|held| held.key == key.key) {
                    keys.push(Key { time: 0, ..*key });
                }
            } else if key.force > 0.0 {
                keys.push(Key { time: 0, ..*key });
            } else {
                keys.retain(|held| held.key != key.key);
            }
        }
        Take { input: cut(&self.input), side: cut(&self.side), keys, curves: curves.collect(), exact: self.exact, from: self.from + start as i64, transport: self.transport.clone() }
    }
    /// Keeps a knob at `value` during `part`. `normal` is the usual value of a knob without movement
    pub fn hold(&mut self, param: usize, normal: f64, part: Range<usize>, value: f64) {
        let place = self.curves.iter().position(|curve| curve.param == param).unwrap_or_else(|| {
            self.curves.push(Curve::new(param, [(0, normal)]));
            self.curves.len() - 1
        });
        let curve = &mut self.curves[place];
        let (start, end) = (part.start, part.end.max(part.start + 2));
        let held = [(start, curve.at(start)), (start + 1, value), (end, value), (end + 1, curve.at(end + 1))];
        let mut after = curve.knots.clone();
        after.retain(|knot| knot.time > end + 1);
        curve.knots.retain(|knot| knot.time < start);
        curve.knots.extend(held.map(|(time, value)| Knot { time, value }));
        curve.knots.append(&mut after);
    }
}

#[derive(Clone)]
pub struct Setting {
    pub name: String,
    pub values: Values,
}

/// Which product in the file to open. If the file holds only one, that one, whatever it is called
#[derive(Clone, Default)]
pub struct Which {
    pub id: String,      // for CLAP
    pub class: [u8; 16], // for VST3, in the order of volund.lock
}

#[derive(Clone)]
pub struct Options {
    pub which: Which,
    pub rate: f64,
    pub mix: Option<u32>,   // the number of the Mix knob
    pub frame: Vec<u32>,    // the numbers of the knobs of the common frame
    pub limit: Option<f64>, // the relaxed limit (temper.allow)
    pub songs: PathBuf,       // the folder with the records of songs from earlier versions
    pub out: PathBuf,         // the folder to write new records to
    pub new: Option<String>,  // the version to record newly
    pub actions: Vec<String>, // the ids of the buttons in the window, in the same order as in the window
    pub hidden: Vec<u32>,     // knobs that are not in the window on purpose
    pub saves: bool,          // the product has [[saved]]
    pub mpe: bool,            // the product receives the movements of each finger
    pub silent: bool,         // the product only sends notes
    pub look: look::Wish,     // the window to draw
}

// ---- Delivering the movement of the knobs, by the rules of each format ------

const GRID: usize = 32;
const PHASE: i64 = 3; // deliberately not the start of a cell of the product

struct Track<'a> {
    curve: &'a Curve,
    next: usize, // the first corner not passed yet
    sent: f64,
}
impl Track<'_> {
    fn send(&mut self, time: usize, value: f64, block: &Range<usize>, out: &mut Vec<Point>) {
        out.push(Point { time: time - block.start, param: self.curve.param, value });
        self.sent = value;
    }
    /// VST3: the points at the corners, and the value at the last sample of the block
    fn lines(&mut self, block: &Range<usize>, out: &mut Vec<Point>) {
        while let Some(knot) = self.curve.knots.get(self.next).filter(|knot| knot.time < block.end) {
            self.next += 1;
            self.send(knot.time, knot.value, block, out);
        }
        if !block.is_empty() {
            let last = self.curve.between(self.next, block.end - 1);
            if last != self.sent {
                self.send(block.end - 1, last, block, out);
            }
        }
    }
    /// CLAP: a value every 32 samples. Even in a block of length 0, it is delivered if the time is exactly that one
    fn steps(&mut self, block: &Range<usize>, shift: usize, out: &mut Vec<Point>) {
        let mut grid = (block.start + shift).next_multiple_of(GRID) - shift;
        while grid < block.end || grid == block.start {
            while self.curve.knots.get(self.next).is_some_and(|knot| knot.time <= grid) {
                self.next += 1;
            }
            let now = self.curve.between(self.next, grid);
            if now != self.sent {
                self.send(grid, now, block, out);
            }
            grid += GRID;
        }
    }
}

struct Automation<'a> {
    draws_lines: bool,
    shift: usize,
    tracks: Vec<Track<'a>>,
}
impl<'a> Automation<'a> {
    /// `from` is the position in the song. The values of CLAP are delivered at fixed positions of the song. Even when played from the middle, the movement is the same at the same place
    fn new(curves: &'a [Curve], draws_lines: bool, from: i64) -> Self {
        let tracks = curves.iter().map(|curve| Track { curve, next: 0, sent: curve.knots[0].value }).collect();
        Automation { draws_lines, shift: (from - PHASE).rem_euclid(GRID as i64) as usize, tracks }
    }
    fn collect(&mut self, block: &Range<usize>, out: &mut Vec<Point>) {
        out.clear();
        for track in &mut self.tracks {
            if self.draws_lines { track.lines(block, out) } else { track.steps(block, self.shift, out) }
        }
        out.sort_by_key(|point| point.time); // at the same time, they stay in the order they were put in
    }
}

// ---- Playing ----------------------------------------------------------------

pub fn play(p: &mut dyn Plugin, take: &Take) -> Done<Sound> {
    play_in(p, take, &[512])
}
/// Plays it, going through the lengths in `blocks` in order, again and again
pub fn play_in(p: &mut dyn Plugin, take: &Take, blocks: &[usize]) -> Done<Sound> {
    timed(p, take, blocks).map(|(sound, _)| sound)
}
/// The sound that came out, and the time spent in process() alone
pub fn timed(p: &mut dyn Plugin, take: &Take, blocks: &[usize]) -> Done<(Sound, u64)> {
    let total = take.input.frames();
    let &Face { channels, side_channels, more_outs, more_sides, plugged: [outs_on, sides_on], .. } = p.face();
    // the outputs after the main one come after its channels. When all of them are off, only the main one is there
    let mut out = Sound::silence(channels * if outs_on == 0 { 1 } else { 1 + more_outs }, total);
    let mut automation = Automation::new(&take.curves, p.draws_lines() || take.exact, take.from);
    let (mut points, mut keys, mut spent, mut at) = (Vec::new(), Vec::new(), 0, 0);
    let mut left = &take.keys[..];
    for length in blocks.iter().cycle() {
        if at >= total {
            break;
        }
        let frames = (*length).min(total - at);
        automation.collect(&(at..at + frames), &mut points);
        let (now, later) = left.split_at(left.partition_point(|key| key.time < at + frames));
        keys.clear();
        keys.extend(now.iter().map(|key| Key { time: key.time - at, ..*key }));
        left = later;
        let mut output = <[&mut [f32]; CHANNELS]>::default();
        let mut lanes = out.channels.iter_mut().map(|x| &mut x[at..at + frames]);
        output.iter_mut().zip(lanes.by_ref().take(channels)).for_each(|(to, x)| *to = x);
        let outs = (0..more_outs).map(|i| {
            let mut out = <[&mut [f32]; CHANNELS]>::default();
            out.iter_mut().zip(lanes.by_ref().take(channels)).for_each(|(to, x)| *to = x);
            (outs_on >> i & 1 != 0).then_some(out)
        });
        let sides = (0..more_sides).map(|i| {
            let first = side_channels + i * channels;
            (sides_on >> i & 1 != 0 && take.side.channels.len() >= first + channels).then(|| take.side.part_from(first, at, frames))
        });
        let block = Block {
            frames,
            input: take.input.part(at, frames),
            side: (!take.side.channels.is_empty()).then(|| take.side.part(at, frames)),
            output,
            more_sides: sides.collect(),
            more_outs: outs.collect(),
            points: &points,
            keys: &keys,
            transport: (take.transport)(take.from + at as i64),
        };
        let began = thread_time();
        p.process(block)?;
        spent += thread_time() - began;
        at += frames;
    }
    Ok((out, spent))
}

// ---- The workbench ----------------------------------------------------------

#[derive(Clone)]
pub struct Bench<'a> {
    module: &'a dyn Module,
    pub options: Options,
    pub params: Vec<Param>,
    pub channels: usize,
    pub side_channels: usize,
    pub more_outs: usize,  // outputs after the main one
    pub more_sides: usize, // side-chains after the first one
    /// Whether everything after the main output and the first side-chain is off, as in most hosts at first. Then the product puts all its sound on the main output
    pub folded: bool,
    pub inputs: usize, // audio inputs. 0 for an instrument
    pub notes: bool,
    pub sends: bool,  // it sends notes
    pub silent: bool, // it only sends notes. There is no sound to look at
    /// Whether a Job of the product waits for its answer, as in a bounce. The checks run much faster than the sound plays, so without it the sound would depend on the speed of the PC.
    /// Off for the checks that measure time or look at the audio thread itself
    pub patient: bool,
    /// Whether it stays as it is when it is new, without a file the user chose. Only for a picture of the window
    pub empty: bool,
    pub mix: Option<usize>,
    pub bypass: Option<usize>,
    pub framed: Vec<bool>,   // is it a knob of the common frame?
    pub restarts: Vec<bool>, // is it a knob that asks for a restart when it changes?
    written: RefCell<Vec<bool>>, // if empty, not examined yet
}
impl<'a> Bench<'a> {
    pub fn new(module: &'a dyn Module, options: Options) -> Done<Self> {
        let mut p = module.create()?;
        let (params, channels, side_channels) = (p.face().params.clone(), p.face().channels, p.face().side_channels);
        let (inputs, notes, sends) = (p.face().inputs, p.face().notes, p.face().sends);
        let mut bench = Bench {
            module,
            channels,
            side_channels,
            more_outs: p.face().more_outs,
            more_sides: p.face().more_sides,
            folded: false,
            inputs,
            notes,
            sends,
            silent: options.silent || p.face().outputs == 0,
            patient: false,
            empty: false,
            mix: params.iter().rposition(|p| Some(p.id) == options.mix),
            bypass: params.iter().rposition(|p| p.bypass),
            framed: params.iter().map(|p| options.frame.contains(&p.id)).collect(),
            restarts: vec![false; params.len()],
            written: RefCell::default(),
            options,
            params,
        };

        // moves them one at a time and finds the knobs that ask for a restart
        let values: Values = bench.params.iter().map(|p| p.initial).collect();
        p.set(&values);
        bench.start(&mut *p, bench.rate(), 64, false)?;
        for (i, &value) in values.iter().enumerate() {
            if bench.params[i].read_only {
                continue;
            }
            let mut take = bench.take(Sound::silence(channels, 64));
            take.curves = vec![Curve::new(i, [(0, value), (1, value), (2, if value < 0.5 { 1.0 } else { 0.0 })])];
            play(&mut *p, &take)?;
            if p.take_restart() {
                bench.restarts[i] = true;
                p.stop();
                p.set(&values);
                bench.start(&mut *p, bench.rate(), 64, false)?;
            }
        }
        drop(p);
        Ok(bench)
    }

    /// Every output after the main one, for [`Plugin::plug`]
    pub fn all_outs(&self) -> u32 {
        (1 << self.more_outs) - 1
    }
    /// The same for the side-chains after the first one
    pub fn all_sides(&self) -> u32 {
        (1 << self.more_sides) - 1
    }
    pub fn rate(&self) -> f64 {
        self.options.rate
    }
    /// The limit for this item
    pub fn limit(&self, normal: f64) -> f64 {
        self.options.limit.unwrap_or(normal)
    }
    pub fn is_relaxed(&self) -> bool {
        self.options.limit.is_some()
    }
    pub fn samples(&self, seconds: f64) -> usize {
        (seconds * self.rate()) as usize
    }
    /// The longest length of the notes to play, in seconds. 0 for a product that takes sound in
    pub fn longest_note(&self) -> f64 {
        if self.inputs == 0 { NOTE.1 } else { 0.0 }
    }
    pub fn seconds(&self, frames: usize) -> f64 {
        frames as f64 / self.rate()
    }
    /// Looks at the same product at another rate
    pub fn at(&self, rate: f64) -> Self {
        let mut other = self.clone();
        other.options.rate = rate;
        other
    }

    pub fn create(&self) -> Done<Box<dyn Plugin + 'a>> {
        let mut p = self.module.create()?;
        if self.more_outs + self.more_sides > 0 {
            if self.folded { p.plug(0, 0) } else { p.plug(self.all_outs(), self.all_sides()) }
        }
        if let Some(it) = p.face().inspector {
            // SAFETY: the interface exists until the plug-in is gone
            unsafe { (it.as_ref().patient)(it.as_ref().this, self.patient.into()) };
        }
        if !self.empty {
            lend(p.face(), true);
        }
        Ok(p)
    }
    pub fn start(&self, p: &mut dyn Plugin, rate: f64, max_frames: usize, offline: bool) -> Done<()> {
        if !p.start(rate, max_frames, offline) {
            return Err(Stop::Refused(format!("start({rate})")));
        }
        p.take_restart();
        p.take_complaint();
        Ok(())
    }
    /// Makes a new one, puts in the settings and starts it
    pub fn ready(&self, values: &[f64]) -> Done<Box<dyn Plugin + 'a>> {
        self.ready_for(values, 4096, false)
    }
    pub fn ready_for(&self, values: &[f64], max_frames: usize, offline: bool) -> Done<Box<dyn Plugin + 'a>> {
        let mut p = self.create()?;
        p.set(values);
        self.start(&mut *p, self.rate(), max_frames, offline)?;
        Ok(p)
    }

    pub fn random(&self, r: &mut Random) -> Values {
        let one = |p: &Param| {
            let (dice, x) = (r.unit(), r.unit());
            match dice {
                _ if p.read_only || p.bypass => p.initial,
                _ if p.steps > 1 => (x * p.steps as f64).floor() / (p.steps - 1) as f64,
                ..0.1 => 0.0, // mix in the values at the ends too
                ..0.2 => 1.0,
                _ => x,
            }
        };
        self.params.iter().map(one).collect()
    }
    /// The default settings, and `count` random settings. Bypass stays off
    pub fn settings(&self, count: u64) -> Vec<Setting> {
        let first = Setting { name: say!("初期設定", "default settings"), values: self.params.iter().map(|p| p.initial).collect() };
        let count = if self.params.is_empty() { 0 } else { count };
        let others = (1..=count).map(|i| Setting { name: say!("乱数の設定 {i}", "random settings {i}"), values: self.random(&mut Random::new(i)) });
        std::iter::once(first).chain(others).collect()
    }

    pub fn noise(&self, seconds: f64, seed: u64) -> Sound {
        Sound::noise(self.channels, self.samples(seconds), seed)
    }
    pub fn silence(&self, seconds: f64) -> Sound {
        Sound::silence(self.channels, self.samples(seconds))
    }
    pub fn take(&self, input: Sound) -> Take {
        self.take_from(input, 0)
    }
    /// Plays from sample `from` of the song, at tempo 120. If there is a sidechain input, other noise is connected to it (silent wherever the input is silent).
    /// For a product that receives notes, plays where the input sounds, and releases all of them where it becomes silent
    pub fn take_from(&self, input: Sound, from: i64) -> Take {
        let mut side = Sound::noise(self.side_channels + self.more_sides * self.channels, input.frames(), 1000);
        for i in (0..side.frames()).filter(|i| input.channels.iter().all(|x| x[*i] == 0.0)) {
            side.channels.iter_mut().for_each(|x| x[i] = 0.0);
        }
        let rate = self.rate();
        let transport = move |at: i64| {
            let now = Transport { sample: at, ..Transport::default() };
            let (beat, meter) = (at as f64 / rate * now.tempo / 60.0, f64::from(now.numerator));
            Transport { beat, bar: (beat / meter).floor() * meter, ..now }
        };
        let keys = if self.notes { phrase(&input, rate, self.options.mpe) } else { Vec::new() };
        Take { input, side, keys, curves: Vec::new(), exact: false, from, transport: Rc::new(transport) }
    }

    /// The knobs whose values the product sets by itself. The first time this is asked, it plays something and finds out
    pub fn written(&self) -> Done<Vec<bool>> {
        if self.written.borrow().is_empty() && !self.params.is_empty() {
            *self.written.borrow_mut() = vec![false; self.params.len()];
            let mut found = vec![false; self.params.len()];
            for s in self.settings(3) {
                let mut take = self.take(self.noise(0.5, 1));
                take.curves = self.moves(&mut Random::new(7), &s.values, take.input.frames())?;
                let mut p = self.ready(&s.values)?;
                play(&mut *p, &take)?;
                found.iter_mut().zip(&self.params).enumerate().for_each(|(i, (found, param))| *found |= p.wrote(i) && !param.read_only);
            }
            *self.written.borrow_mut() = found;
        }
        Ok(self.written.borrow().clone())
    }
    /// Moves all the knobs, a little at a time. Those the product sets by itself are not moved (which one wins, the host or the product, depends on the block length)
    pub fn moves(&self, r: &mut Random, from: &[f64], frames: usize) -> Done<Vec<Curve>> {
        const LEGS: usize = 6;
        let mine = self.written()?;
        let mut all = Vec::new();
        for (i, param) in self.params.iter().enumerate() {
            if param.read_only || !param.automate || self.restarts[i] || mine[i] {
                continue;
            }
            let mut curve = Curve::new(i, [(0, from[i])]);
            let mut old = from[i];
            for leg in 0..LEGS {
                let start = frames * leg / LEGS + 2 + r.below(frames / LEGS / 2);
                let end = start + 1 + r.below(frames / LEGS / 2 - 2);
                let next = match param.steps {
                    _ if param.bypass => f64::from(leg == 3),
                    0 => r.unit(),
                    steps => r.below(steps) as f64 / (steps - 1).max(1) as f64,
                };
                let end = if param.steps > 0 || leg % 2 == 1 { start + 1 } else { end }; // jumps and straight lines take turns
                curve.knots.extend([Knot { time: start, value: old }, Knot { time: end, value: next }]);
                old = next;
            }
            all.push(curve);
        }
        Ok(all)
    }
}
