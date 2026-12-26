//! Sends test sounds through something and measures what comes out (docs/spec.md 16.1).
//! All it knows of the product is a function that takes a sound and gives one back. So the tests can use functions whose answers can be worked out by hand

use crate::sound::{Ear, likeness, loudness, rms};
use std::f64::consts::TAU;

/// One row for each channel
pub type Sound = Vec<Vec<f32>>;

/// What the sound goes through. Each time it starts from the beginning, as after stopping and starting the song
pub struct Way<'a, E> {
    pub rate: u32,
    pub channels: usize,
    pub late: usize, // the latency it reports, in samples
    pub tail: f64,   // the seconds it says that the sound goes on
    pub send: &'a mut dyn FnMut(Sound) -> Result<Sound, E>,
}

/// Which harmonics are looked at one by one
const HARMONICS: usize = 10;
/// How long it waits for a pulse to die away, in seconds
const LONGEST: f64 = 20.0;
/// Below this share of the tone, it is the rounding of 32-bit numbers and not the product
const LEAST: f64 = 1e-6; // −120 dB

#[derive(Clone, Debug, PartialEq)]
pub struct Tone {
    pub sent: f64,           // dBFS, of the peak
    pub out: f64,            // dBFS of the tone alone
    pub harmonics: Vec<f64>, // from the 2nd on, as shares of the tone
    pub thd: f64,            // all of them together
    pub rest: f64,           // everything else, as a share of the tone
    pub spectrum: Vec<f64>,  // dBFS, from 20 Hz to 20 kHz in equal steps of pitch
}

/// How it answers when a sound suddenly gets loud and then quiet again
#[derive(Clone, Debug, PartialEq)]
pub struct Swing {
    pub quiet: f64,           // dB that are added to the quiet sound
    pub loud: f64,            // dB that are added to the loud one
    pub attack: Option<f64>,  // seconds until 63 % of the way in dB. None if the two are the same
    pub release: Option<f64>, // the same on the way back
}

/// What becomes of a single sample
#[derive(Clone, Debug, PartialEq)]
pub struct Pulse {
    pub first: Option<usize>,       // samples until something comes out. None if nothing does
    pub largest: Option<usize>,     // and until the largest
    pub falls: Option<f64>,         // seconds until all that is still to come is 60 dB weaker than the whole. None if that takes longer than LONGEST
    pub arrivals: Vec<(usize, f64)>, // the strongest ones that are at least 5 ms apart: samples, and size as a share of what was sent
}

#[derive(Debug)]
pub struct Probe {
    pub level: [f64; 2],       // LUFS of pink noise, going in and coming out
    pub true_peak: f64,        // of what came out
    pub alike: [Option<f64>; 2], // left and right, going in and coming out. None if one is silent
    pub tones: Vec<Tone>,      // 1 kHz at −18 and −6 dBFS
    pub response: Vec<(u32, f64)>, // Hz, and the factor of the tone at −18 dBFS. At STEPS, and closer together if the sound soon ends
    pub alias: Option<f64>,    // as a share of the tone. None if there is none
    pub intermod: Option<f64>, // the difference of two high tones, as a share of them
    pub pulse: Pulse,
    pub swing: Swing,
    pub noise: f64,            // RMS of what comes out of silence
}

pub fn from_db(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}
pub fn to_db(size: f64) -> f64 {
    20.0 * size.log10()
}

/// The size (peak) of the sine with `turns` whole periods in x
fn part_of(x: &[f32], turns: usize) -> f64 {
    const EXACT: usize = 64; // so often the angle is worked out anew. In between it only turns
    let count = x.len();
    let (mut re, mut im) = (0.0, 0.0);
    let angle = |i: usize| (TAU * (turns * i % count) as f64 / count as f64).sin_cos();
    let (s, c) = angle(1);
    for (k, x) in x.chunks(EXACT).enumerate() {
        let (mut sin, mut cos) = angle(k * EXACT);
        for x in x {
            re += f64::from(*x) * cos;
            im += f64::from(*x) * sin;
            (sin, cos) = (sin * c + cos * s, cos * c - sin * s);
        }
    }
    (re * re + im * im).sqrt() * if turns == 0 { 1.0 } else { 2.0 } / count as f64
}
/// Of all channels together, as if they were one
fn part(sound: &[Vec<f32>], from: usize, long: usize, turns: usize) -> f64 {
    (sound.iter().map(|x| part_of(&x[from..from + long], turns).powi(2)).sum::<f64>() / sound.len().max(1) as f64).sqrt()
}
/// The same, but 0 if it does not stand out from what is 1 and 2 periods next to it. A reverb that moves or a hiss is everywhere, and a harmonic in one place
fn alone(sound: &[Vec<f32>], from: usize, long: usize, turns: usize) -> f64 {
    let get = |turns: usize| part(sound, from, long, turns).powi(2);
    let (here, around) = (get(turns), [-2_isize, -1, 1, 2].into_iter().map(|by| get(turns.saturating_add_signed(by).min(long / 2))).sum::<f64>() / 4.0);
    if here > 10.0 * around { here.sqrt() } else { 0.0 }
}
/// Where a frequency above half the rate ends up
fn folded(hz: u64, rate: u64) -> usize {
    let hz = hz % rate;
    hz.min(rate - hz) as usize
}

/// The frequencies whose level is told: 3 in each octave
pub const STEPS: [u32; 31] =
    [20, 25, 32, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500, 630, 800, 1000, 1250, 1600, 2000, 2500, 3150, 4000, 5000, 6300, 8000, 10000, 12500, 16000, 20000];

impl<E> Way<'_, E> {
    fn samples(&self, seconds: f64) -> usize {
        (seconds * f64::from(self.rate)).round() as usize
    }
    /// Until a tone sounds the way it goes on sounding
    fn settled(&self) -> usize {
        self.late + self.samples(self.tail.clamp(0.1, 3.0) + 0.1)
    }
    fn send(&mut self, sound: Sound) -> Result<Sound, E> {
        (self.send)(sound)
    }
    fn same(&self, x: Vec<f32>) -> Sound {
        vec![x; self.channels]
    }
    fn sine(&self, hz: f64, size: f64, count: usize) -> impl Iterator<Item = f32> + use<E> {
        let step = hz / f64::from(self.rate);
        (0..count).map(move |i| ((TAU * (step * i as f64).fract()).sin() * size) as f32)
    }

    /// One second of a tone, once it has settled. With whole periods, nothing of it leaks into its neighbours
    fn tone(&mut self, hz: u32, db: f64) -> Result<(Sound, usize), E> {
        let from = self.settled();
        let x = self.sine(f64::from(hz), from_db(db), from + self.rate as usize).collect();
        Ok((self.send(self.same(x))?, from))
    }

    fn harmonics(&mut self, hz: u32, db: f64) -> Result<Tone, E> {
        let (out, from) = self.tone(hz, db)?;
        let (long, rate) = (self.rate as usize, u64::from(self.rate));
        let get = |hz: usize| part(&out, from, long, hz);
        let first = get(hz as usize);
        let below = (2..=HARMONICS as u64).take_while(|k| k * u64::from(hz) * 2 < rate).map(|k| alone(&out, from, long, (k * u64::from(hz)) as usize));
        let share = |x: f64| if first > 0.0 && x > first * LEAST { x / first } else { 0.0 };
        let harmonics: Vec<f64> = below.map(share).collect();
        let thd = harmonics.iter().map(|x| x * x).sum::<f64>().sqrt();
        // The square of the RMS of everything, without the tone and its harmonics
        let all = out.iter().map(|x| rms(&x[from..from + long]).powi(2)).sum::<f64>() / out.len().max(1) as f64;
        let rest = (2.0 * all - first * first * (1.0 + thd * thd)).max(0.0).sqrt();
        Ok(Tone { sent: db, out: to_db(first), harmonics, thd, rest: share(rest), spectrum: spectrum(&out, from, self.rate) })
    }

    fn response(&mut self) -> Result<Vec<(u32, f64)>, E> {
        let size = from_db(-18.0);
        let settled = self.settled();
        // 12 in each octave, in whole Hz, and from 100 Hz on in steps of 5 Hz. With a long reverb it would take minutes to wait before each
        let close = (0..=120).map(|k| 20.0 * (f64::from(k) / 12.0).exp2()).map(|hz| if hz < 100.0 { hz.round() } else { (hz / 5.0).round() * 5.0 } as u32);
        let mut steps: Vec<u32> = STEPS.into_iter().chain(close.filter(|hz| self.tail <= 0.5 && *hz <= 20_000)).filter(|hz| f64::from(*hz) < 0.48 * f64::from(self.rate)).collect();
        steps.sort_unstable();
        steps.dedup();
        // From 100 Hz on, a fifth of a second holds whole periods too
        let long = |hz: u32| if hz < 100 { self.rate as usize } else { self.rate as usize / 5 };
        let mut x: Vec<f32> = Vec::new();
        let mut places = Vec::new();
        for &hz in &steps {
            places.push(x.len() + settled);
            x.extend(self.sine(f64::from(hz), size, settled + long(hz)));
        }
        let out = {
            let x = self.same(x);
            (self.send)(x)?
        };
        let one = |(&hz, &from): (&u32, &usize)| {
            let long = if hz < 100 { self.rate as usize } else { self.rate as usize / 5 };
            (hz, part(&out, from, long, hz as usize * long / self.rate as usize) / size)
        };
        Ok(steps.iter().zip(&places).map(one).collect())
    }

    /// A high tone whose harmonics fall on other frequencies when they do not fit below half the rate: there is nothing else there
    fn alias(&mut self) -> Result<Option<f64>, E> {
        const MOST: u64 = 60;
        let gcd = |mut a: u64, mut b: u64| {
            while b > 0 {
                (a, b) = (b, a % b);
            }
            a
        };
        let rate = u64::from(self.rate);
        let hz = (0..).map(|i| rate * 7 / 48 - 3 - i).find(|hz| gcd(*hz, rate) == 1).unwrap_or(1);
        let (out, from) = self.tone(hz as u32, -6.0)?;
        let first = part(&out, from, rate as usize, hz as usize);
        let sum = (2..=MOST).filter(|k| 2 * k * hz > rate).map(|k| alone(&out, from, rate as usize, folded(k * hz, rate)).powi(2)).sum::<f64>().sqrt();
        Ok((sum > first * LEAST).then(|| sum / first))
    }

    /// Two tones that are 1 kHz apart: if they get in each other's way, 1 kHz can be heard
    fn intermod(&mut self) -> Result<Option<f64>, E> {
        let high = if self.rate >= 44100 { 20_000 } else { self.rate / 5 * 2 / 1000 * 1000 };
        let (from, long) = (self.settled(), self.rate as usize);
        let one: Vec<f32> = self.sine(f64::from(high), from_db(-12.0), from + long).collect();
        let two = self.sine(f64::from(high - 1000), from_db(-12.0), from + long);
        let out = self.send(self.same(one.iter().zip(two).map(|(a, b)| a + b).collect()))?;
        let get = |hz: u32| part(&out, from, long, hz as usize);
        let tones = get(high).hypot(get(high - 1000));
        let between = alone(&out, from, long, 1000);
        Ok((between > tones * LEAST).then(|| between / tones))
    }

    /// As long as it says that it goes on, and longer if it does
    fn pulse(&mut self) -> Result<Pulse, E> {
        let mut seconds = (self.tail * 1.5).clamp(0.5, LONGEST);
        loop {
            let pulse = self.pulse_for(seconds)?;
            if pulse.falls.is_some() || pulse.first.is_none() || seconds >= LONGEST {
                return Ok(pulse);
            }
            seconds = (seconds * 4.0).min(LONGEST);
        }
    }
    fn pulse_for(&mut self, seconds: f64) -> Result<Pulse, E> {
        const SIZE: f64 = 0.5;
        const BEFORE: usize = 64;
        let long = BEFORE + self.late + self.samples(seconds);
        let mut x = vec![0.0; long];
        x[BEFORE] = SIZE as f32;
        let quiet = self.send(self.same(vec![0.0; long]))?;
        let mut out = self.send(self.same(x))?;
        // What comes out of silence is not an answer
        out.iter_mut().zip(&quiet).for_each(|(out, quiet)| out.iter_mut().zip(quiet).for_each(|(x, quiet)| *x -= quiet));
        let size: Vec<f64> = (0..long).map(|i| out.iter().map(|x| f64::from(x[i].abs())).fold(0.0, f64::max)).collect();
        let after = |i: usize| i.saturating_sub(BEFORE);
        let first = size.iter().position(|x| *x > 1e-6);
        if first.is_none() {
            return Ok(Pulse { first: None, largest: None, falls: None, arrivals: Vec::new() });
        }
        let highest = |from: usize, to: usize| (from..to).fold((0, 0.0), |best, i| if size[i] > best.1 { (i, size[i]) } else { best });
        let largest = highest(0, long).0;

        let whole: f64 = size.iter().map(|x| x * x).sum();
        let mut left = whole;
        let end = size.iter().position(|x| {
            left -= x * x;
            left <= whole * 1e-6
        });
        // The last tenth has to be quieter still, and the silence at the end longer than any before it, or else there could be more to come
        let is_quiet = size[long - long / 10..].iter().map(|x| x * x).sum::<f64>() < whole * 1e-7;
        let sounds = (0..long).filter(|i| size[*i] > 1e-4 * size[largest]);
        let (last, longest) = sounds.fold((BEFORE, 0), |(last, longest), i| (i, longest.max(i.saturating_sub(last))));
        let is_over = is_quiet && long - last > longest;
        let falls = end.filter(|_| is_over).map(|end| after(end) as f64 / f64::from(self.rate));

        // From the strongest on, those that are 5 ms away from all that were taken before, and not just the slope of one of them
        let (gap, mut arrivals) = (self.samples(0.005).max(1), Vec::new());
        let mut free = vec![true; long];
        while arrivals.len() < 8 {
            let best = (0..long).filter(|i| free[*i]).fold((0, 0.0), |best, i| if size[i] > best.1 { (i, size[i]) } else { best });
            if best.1 < 0.01 * size[largest] {
                break;
            }
            let around = best.0.saturating_sub(gap)..(best.0 + gap + 1).min(long);
            if highest(around.start, around.end).0 == best.0 {
                arrivals.push((after(best.0), best.1 / SIZE));
            }
            free[around].fill(false);
        }
        arrivals.sort_unstable_by_key(|one| one.0);
        Ok(Pulse { first: first.map(after), largest: Some(after(largest)), falls, arrivals })
    }

    fn swing(&mut self) -> Result<Swing, E> {
        const PERIOD: usize = 48; // samples. 1 kHz at 48 kHz
        let hz = f64::from(self.rate) / PERIOD as f64;
        let [quiet, loud] = [-30.0, -6.0].map(from_db);
        let long = (self.settled() + self.samples(1.0)).next_multiple_of(PERIOD);
        let ends = [long, 2 * long, 3 * long];
        let sent = |i: usize| if (ends[0]..ends[1]).contains(&i) { loud } else { quiet };
        // One more period and the latency, so that the end arrives too
        let x = self.sine(hz, 1.0, ends[2] + self.late + PERIOD).enumerate().map(|(i, x)| (f64::from(x) * sent(i)) as f32).collect();
        let out = self.send(self.same(x))?;
        // The gain in every quarter of a period, in dB, looked at over a whole one
        let hop = PERIOD / 4;
        let gain = |i: usize| to_db((part(&out, i + self.late, PERIOD, 1) / sent(i)).max(1e-9));
        let settled = |end: usize| (1..=32).map(|k| gain(end - k * PERIOD)).sum::<f64>() / 32.0;
        let [before, during, after] = ends.map(settled);
        // Counted from the first whole period that is on the other side
        let time = |start: usize, end: usize, from: f64, to: f64| {
            let goal = from + (to - from) * (1.0 - (-1.0_f64).exp());
            let is_there = |i: &usize| if to > from { gain(*i) >= goal } else { gain(*i) <= goal };
            let found = (start..end - PERIOD).step_by(hop).find(is_there)?;
            ((to - from).abs() >= 0.5).then(|| (found - start) as f64 / f64::from(self.rate))
        };
        let attack = time(ends[0], ends[1], before, during);
        let release = time(ends[1], ends[2], during, after);
        Ok(Swing { quiet: before, loud: during, attack, release })
    }

    /// Pink noise at −18 LUFS, not quite the same on the left and on the right. What goes in, and what comes out
    fn noise(&mut self) -> Result<[Sound; 2], E> {
        let count = self.samples(6.0);
        let mut dice = Dice(1);
        let [mid, side] = [(); 2].map(|()| pink(count, &mut dice));
        let mut sound: Sound = [0.5, -0.5].into_iter().take(self.channels).map(|by| mid.iter().zip(&side).map(|(mid, side)| mid + by * side).collect()).collect();
        let gain = from_db(-18.0 - loudness(&sound, self.rate).0) as f32;
        sound.iter_mut().flatten().for_each(|x| *x *= gain);
        // The same length after the latency
        let mut longer = sound.clone();
        longer.iter_mut().for_each(|x| x.resize(count + self.late, 0.0));
        let mut out = self.send(longer)?;
        out.iter_mut().for_each(|x| drop(x.drain(..self.late)));
        Ok([sound, out])
    }

    pub fn probe(&mut self) -> Result<Probe, E> {
        let [one, two] = self.noise()?;
        let (lufs, _, true_peak) = loudness(&two, self.rate);
        let alike = |sound: &Sound| if let [left, right] = &sound[..] { likeness(left, right) } else { None };
        let from = self.settled();
        let silence = self.send(self.same(vec![0.0; from + self.rate as usize]))?;
        Ok(Probe {
            level: [loudness(&one, self.rate).0, lufs],
            true_peak,
            alike: [alike(&one), alike(&two)],
            tones: [-18.0, -6.0].into_iter().map(|db| self.harmonics(1000, db)).collect::<Result<_, E>>()?,
            response: self.response()?,
            alias: self.alias()?,
            intermod: self.intermod()?,
            pulse: self.pulse()?,
            swing: self.swing()?,
            noise: silence.iter().map(|x| rms(&x[from..])).fold(0.0, f64::max),
        })
    }
}

/// How many places the spectrum has
const PLACES: usize = 360;
/// The strongest in each place. A sine shows at its own level (peak)
pub fn spectrum(sound: &[Vec<f32>], from: usize, rate: u32) -> Vec<f64> {
    let size = (rate as usize / 2).next_power_of_two().min(65536); // a second at most
    let mut ear = Ear::new(size);
    let mut power = vec![0.0; size / 2];
    ear.hear(sound, from as isize, &mut power);
    let step = f64::from(rate) / size as f64;
    let edge = |place: usize| 20.0 * 1000.0_f64.powf(place as f64 / PLACES as f64) / step;
    // The window spreads a sine over 3 places; the middle one has 2/3 of its power, and the power is that of the mean, not of the peak
    let level = |k: usize| 10.0 * (power.get(k).copied().unwrap_or(0.0) * 3.0).max(1e-20).log10();
    (0..PLACES).map(|place| (edge(place).round() as usize..=(edge(place + 1).round() as usize).max(edge(place).round() as usize)).map(level).fold(-200.0, f64::max)).collect()
}

/// Numbers in a fixed order, from −1 to 1
struct Dice(u32);
impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 as i32 as f32 / 2_147_483_648.0
    }
}
/// The sum of 16 rows of numbers, each of which changes half as often as the one before: equally strong in every octave
fn pink(count: usize, dice: &mut Dice) -> Vec<f32> {
    let mut rows = [0.0_f32; 16];
    let next = |i: usize| {
        let row = (i + 1).trailing_zeros() as usize;
        if let Some(row) = rows.get_mut(row) {
            *row = dice.roll();
        }
        (rows.iter().sum::<f32>() + dice.roll()) / 17.0
    };
    (0..count).map(next).collect()
}

/// What an instrument does with one note
#[derive(Debug, PartialEq)]
pub struct Note {
    pub hz: Option<f64>, // None if no pitch can be made out
    pub out: f64,        // the largest RMS over 50 ms while the key is held
    pub attack: Option<f64>,  // seconds until 63 % of that
    pub release: Option<f64>, // seconds after the key goes up until it is 60 dB below. None if it goes on for longer
    pub harmonics: Vec<f64>,
}

/// `sound` is a note of `wanted` Hz from sample 0, whose key goes up at `up`
pub fn note(sound: &[Vec<f32>], rate: u32, wanted: f64, up: usize) -> Note {
    let count = sound.first().map_or(0, Vec::len);
    let long = rate as usize / 20;
    let level = |from: usize, long: usize| (sound.iter().map(|x| rms(&x[from..(from + long).min(count)]).powi(2)).sum::<f64>() / sound.len().max(1) as f64).sqrt();
    let hop = (rate as usize / 1000).max(1);
    let best = (0..up.saturating_sub(long)).step_by(hop).map(|at| (at, level(at, long))).fold((0, 0.0), |best, one| if one.1 > best.1 { one } else { best });
    if best.1 <= 1e-7 {
        return Note { hz: None, out: 0.0, attack: None, release: None, harmonics: Vec::new() };
    }
    let short = rate as usize / 200; // 5 ms
    let attack = (0..up).step_by(hop).find(|&at| level(at, short) >= best.1 * (1.0 - (-1.0_f64).exp())).map(|at| at as f64 / f64::from(rate));
    let last = (up..count.saturating_sub(short)).step_by(hop).rev().find(|&at| level(at, short) > best.1 * 1e-3).unwrap_or(up);
    let release = (last + 2 * short < count).then(|| (last - up) as f64 / f64::from(rate));

    // The distance at which the sound is most like itself, close to the period that was asked for
    let mono: Vec<f32> = (0..count).map(|i| sound.iter().map(|x| x[i]).sum()).collect();
    let window = (rate as usize / 4).min(up.saturating_sub(best.0) / 2).max(1);
    let period = f64::from(rate) / wanted;
    let alike = |by: usize| if best.0 + by + window <= count { likeness(&mono[best.0..best.0 + window], &mono[best.0 + by..best.0 + by + window]).unwrap_or(1.0) } else { -1.0 };
    // Over many periods the place is found more exactly. First the single period, then the largest number of them that fits
    let peak = |near: f64, room: f64| {
        let (from, to) = (((near - room).floor() as usize).max(1), (near + room).ceil() as usize);
        let top = (from..=to).map(|by| (by, alike(by))).fold((from, -1.0), |best, one| if one.1 > best.1 { one } else { best });
        let (a, b, c) = (alike(top.0 - 1), top.1, alike(top.0 + 1));
        let curve = a - 2.0 * b + c;
        (top.0 as f64 + if curve < 0.0 { 0.5 * (a - c) / curve } else { 0.0 }, top.1)
    };
    let (one, how) = peak(period, period * 0.06 + 1.0);
    let mut found = one;
    let mut many = 2.0;
    while many * found < window as f64 && how > 0.5 {
        let (next, alike) = peak(many * found, found * 0.2 + 1.0);
        if alike < 0.5 * how {
            break;
        }
        found = next / many;
        many *= 2.0;
    }
    let hz = (how > 0.5).then(|| f64::from(rate) / found);
    // With whole periods of the pitch that was found
    let harmonics = hz.map_or(Vec::new(), |hz| {
        let turns = (window as f64 / found).floor().max(1.0);
        let long = (turns * found).round() as usize;
        let get = |k: usize| part(sound, best.0, long.min(count - best.0), k * turns as usize);
        let first = get(1).max(1e-12);
        (2..=HARMONICS).take_while(|k| *k as f64 * hz < 0.48 * f64::from(rate)).map(|k| get(k) / first).collect()
    });
    Note { hz, out: best.1, attack, release, harmonics }
}
