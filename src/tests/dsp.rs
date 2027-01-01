//! DSP parts. The promises every part keeps, and how well each part does

mod convolution;
mod level;
mod measure;
mod motion;
mod over;
mod room;
mod shape;
mod speed;
mod time;
mod tone;
mod voice;

use super::alloc;
use crate::dsp::*;
use crate::effect::{Context, GRID, Setup};
use std::f64::consts::PI;

pub(super) const FS: f64 = 48000.0;

pub(super) fn setup(rate: f64) -> Setup {
    Setup::new(rate, 2, false)
}
pub(super) fn db(x: f64) -> f64 {
    20.0 * x.abs().max(1e-30).log10()
}
/// At cell `grid`, with the song stopped
pub(super) fn at(cx: &mut Context, grid: i64) {
    cx.grid = grid;
}
pub(super) fn context(rate: f64) -> Context {
    let mut cx = Context::new(0, 0, &[]);
    cx.rate = rate as f32;
    cx
}
/// Random sound. −1 to 1
pub(super) fn noise(seed: u32, count: usize) -> Vec<[f32; 2]> {
    let mut random = Random::new(seed);
    let mut cx = context(FS);
    (0..count)
        .map(|i| {
            if i % GRID == 0 {
                at(&mut cx, (i / GRID) as i64);
                random.follow(&cx);
            }
            [random.next(0), random.next(1)]
        })
        .collect()
}
pub(super) fn sine(hz: f64, rate: f64, count: usize) -> Vec<f32> {
    (0..count).map(|i| (2.0 * PI * (hz / rate * i as f64).fract()).sin() as f32).collect()
}
/// The size of `hz` in the sound, and its phase (degrees; 0 if it begins as a sin). Windowed, so what leaks from more than 7 bins away is below −150 dB
pub(super) fn tone(x: &[f32], hz: f64, rate: f64) -> (f64, f64) {
    const TERMS: [f64; 7] = [0.271_051_400_693_42, -0.433_297_939_234_48, 0.218_122_999_543_11, -0.065_925_446_388_03, 0.010_811_742_098_37, -0.000_776_584_825_22, 0.000_013_887_217_35];
    let long = x.len() as f64;
    let (mut re, mut im, mut all) = (0.0, 0.0, 0.0);
    for (i, x) in x.iter().enumerate() {
        let place = 2.0 * PI * i as f64 / long;
        let w: f64 = TERMS.iter().enumerate().map(|(k, a)| a * (place * k as f64).cos()).sum();
        let (sin, cos) = (2.0 * PI * (hz / rate * i as f64).fract()).sin_cos();
        (re, im, all) = (re + w * f64::from(*x) * sin, im + w * f64::from(*x) * cos, all + w);
    }
    (2.0 * re.hypot(im) / all, im.atan2(re).to_degrees())
}
/// The strength at each pitch. The length is a power of 2, and there is a bin every `sample rate / length`
pub(super) fn spectrum(x: &[f32]) -> Vec<f64> {
    let mut fft = Fft::default();
    fft.prepare(&setup(FS), x.len());
    assert_eq!(fft.size(), x.len());
    let (mut re, mut im) = (x.to_vec(), vec![0.0; x.len()]);
    fft.forward(&mut re, &mut im);
    re.iter().zip(&im).take(x.len() / 2).map(|(r, i)| f64::from(r * r + i * i)).collect()
}
/// The strength of the sound (the square root of the mean square)
pub(super) fn rms(x: impl IntoIterator<Item = f32>) -> f64 {
    let (sum, count) = x.into_iter().fold((0.0, 0.0), |(sum, count), x| (sum + f64::from(x) * f64::from(x), count + 1.0));
    (sum / f64::max(count, 1.0)).sqrt()
}

/// A holder that lets every part run in the same form
struct Rig<P> {
    part: P,
    prepare: fn(&mut P, &Setup),
    control: fn(&mut P, &Context, f32), // the last number is the position of the knob (0 to 1)
    next: fn(&mut P, [f32; 2]) -> [f32; 2],
}
trait Run {
    fn prepare(&mut self, s: &Setup);
    fn control(&mut self, cx: &Context, knob: f32);
    fn next(&mut self, x: [f32; 2]) -> [f32; 2];
    fn part(&mut self) -> &mut dyn Part;
}
impl<P: Part> Run for Rig<P> {
    fn prepare(&mut self, s: &Setup) {
        (self.prepare)(&mut self.part, s);
    }
    fn control(&mut self, cx: &Context, knob: f32) {
        (self.control)(&mut self.part, cx, knob);
    }
    fn next(&mut self, x: [f32; 2]) -> [f32; 2] {
        (self.next)(&mut self.part, x)
    }
    fn part(&mut self) -> &mut dyn Part {
        &mut self.part
    }
}
fn rig<P: Part + Default + 'static>(prepare: fn(&mut P, &Setup), control: fn(&mut P, &Context, f32), next: fn(&mut P, [f32; 2]) -> [f32; 2]) -> Box<dyn Run> {
    Box::new(Rig { part: P::default(), prepare, control, next })
}
/// Parts that sound goes through separately on the left and right
macro_rules! each {
    ($part:ty, $name:ident) => {
        |p: &mut $part, x| [p.$name(0, x[0]), p.$name(1, x[1])]
    };
}
/// Parts that return the gain for the sound
macro_rules! gains {
    ($part:ty) => {
        |p: &mut $part, x| {
            let g = p.next(x[0].abs().max(x[1].abs()));
            [x[0] * g, x[1] * g]
        }
    };
}
fn mix(knob: f32, low: f32, high: f32) -> f32 {
    low * (high / low).powf(knob)
}

/// All the parts that sound goes through. Moving `knob` from 0 to 1 moves the settings from end to end
fn all() -> Vec<(&'static str, Box<dyn Run>)> {
    vec![
        ("Filter", rig::<Filter>(Filter::prepare, |p, _, k| p.low_pass(mix(k, 30.0, 18000.0), 4.0), each!(Filter, next))),
        ("Filter bell", rig::<Filter>(Filter::prepare, |p, _, k| p.bell(mix(k, 30.0, 18000.0), 6.0, 18.0), each!(Filter, next))),
        ("Pole", rig::<Pole>(Pole::prepare, |p, _, k| p.high_pass(mix(k, 20.0, 15000.0)), each!(Pole, next))),
        ("Dc", rig::<Dc>(Dc::prepare, |_, _, _| (), each!(Dc, next))),
        ("Slope", rig::<Slope>(Slope::prepare, |p, _, k| p.high_pass(mix(k, 30.0, 15000.0), 96), each!(Slope, next))),
        (
            "Split",
            rig::<Split<4>>(Split::prepare, |p, _, k| p.set(&[mix(k, 40.0, 400.0), mix(k, 300.0, 2000.0), mix(k, 2000.0, 15000.0)]), |p, x| {
                [0, 1].map(|c| p.next(c, x[c]).iter().sum())
            }),
        ),
        ("Ladder", rig::<Ladder>(Ladder::prepare, |p, _, k| p.set(mix(k, 60.0, 16000.0), 0.8 - 0.4 * k), each!(Ladder, next))),
        ("Quadrature", rig::<Quadrature>(Quadrature::prepare, |_, _, _| (), |p, x| [0, 1].map(|c| p.next(c, x[c]).1))),
        ("Shift", rig::<Shift>(Shift::prepare, |p, cx, k| p.set(cx, k * 900.0 - 300.0), each!(Shift, next))),
        ("Bend", rig::<Bend>(Bend::prepare, |_, _, _| (), |p, x| [0, 1].map(|c| p.next(c, x[c] * 4.0, f32::tanh)))),
        (
            "Bend live",
            rig::<Bend>(|p, s| p.prepare(&Setup { live: true, ..s.clone() }), |_, _, _| (), |p, x| [0, 1].map(|c| p.next(c, x[c] * 4.0, f32::tanh))),
        ),
        ("Crush", rig::<Crush>(Crush::prepare, |p, cx, k| p.set(cx, 6.0, mix(k, 400.0, 40000.0)), each!(Crush, next))),
        ("Oversample", rig::<Oversample>(|p, s| p.prepare(s, 8), |_, _, _| (), |p, x| [0, 1].map(|c| p.next(c, x[c], |v| (4.0 * v).tanh())))),
        (
            "Oversample live",
            rig::<Oversample>(|p, s| p.prepare(&Setup { live: true, ..s.clone() }, 8), |_, _, _| (), |p, x| [0, 1].map(|c| p.next(c, x[c], |v| (4.0 * v).tanh()))),
        ),
        (
            "Follower",
            rig::<Follower>(Follower::prepare, |p, _, k| p.set(mix(k, 0.1, 50.0), mix(k, 5.0, 300.0)), |p, x| [0, 1].map(|c| p.next(c, x[c]) * x[c])),
        ),
        (
            "Rms",
            rig::<Rms>(|p, s| p.prepare(s, 30.0), |_, _, _| (), |p, x| {
                let level = p.next(x);
                x.map(|x| x * level)
            }),
        ),
        (
            "Compressor",
            rig::<Compressor>(
                Compressor::prepare,
                |p, _, k| {
                    p.set(-30.0 * k - 6.0, 8.0, 6.0);
                    p.speed(mix(k, 0.05, 50.0), mix(k, 5.0, 400.0));
                },
                gains!(Compressor),
            ),
        ),
        (
            "Gate",
            rig::<Gate>(
                Gate::prepare,
                |p, _, k| {
                    p.set(-40.0 + 20.0 * k, 6.0, -60.0 + 40.0 * k);
                    p.speed(0.2, mix(k, 1.0, 100.0), mix(k, 5.0, 300.0));
                },
                gains!(Gate),
            ),
        ),
        ("Transient", rig::<Transient>(Transient::prepare, |p, _, k| p.set(12.0 * k, 6.0 - 18.0 * k), gains!(Transient))),
        ("Limiter", rig::<Limiter>(|p, s| p.prepare(s, 3.0), |p, _, k| p.set(-3.0, mix(k, 5.0, 400.0)), |p, x| p.next(x.map(|x| 3.0 * x)))),
        (
            "Smooth",
            rig::<Smooth>(Smooth::prepare, |p, _, k| p.to(k), |p, x| {
                let g = p.next();
                x.map(|x| x * g)
            }),
        ),
        ("Delay", rig::<Delay>(|p, s| p.prepare(s, 0.25), |_, _, _| (), |p, x| [p.next(0, x[0], 1234.5), p.next(1, x[1], 11.0)])),
        (
            "Echo",
            rig::<Echo>(
                |p, s| p.prepare(s, 0.5),
                |p, _, k| {
                    p.set(mix(k, 0.02, 0.4), 0.7, k);
                    p.tone(mix(k, 20.0, 300.0), 6000.0);
                },
                Echo::next,
            ),
        ),
        ("Chorus", rig::<Chorus>(Chorus::prepare, |p, cx, k| p.set(cx, mix(k, 0.1, 8.0), 7.0 + 5.0 * k, 5.0, 0.6 * k, 4 - (3.9 * k) as usize), each!(Chorus, next))),
        ("Phaser", rig::<Phaser>(Phaser::prepare, |p, cx, k| p.set(cx, mix(k, 0.1, 6.0), 200.0, 3000.0 + 2000.0 * k, 2 + (10.0 * k) as usize, 0.7), each!(Phaser, next))),
        ("Pitch", rig::<Pitch>(Pitch::prepare, |p, cx, k| p.set(cx, (24.0 * k).round() - 12.0), each!(Pitch, next))),
        (
            "Reverb",
            rig::<Reverb>(
                Reverb::prepare,
                |p, cx, k| {
                    p.wait(mix(k, 1.0, 100.0));
                    p.tone(1.3 - k, 300.0 + 100.0 * k, 0.4, 4000.0);
                    p.set(cx, mix(k, 0.3, 2.5), 0.5 + k, 0.7);
                },
                Reverb::next,
            ),
        ),
        ("Convolution", rig::<Room>(Room::prepare, |p, cx, _| _ = p.part.ask(cx, 0), Room::next)),
        ("Widen", rig::<Widen>(Widen::prepare, |p, _, k| p.set(k), Widen::next)),
        (
            "Lfo",
            rig::<Lfo>(Lfo::prepare, |p, cx, k| p.run(cx, mix(k, 0.05, 30.0)), |p, x| [0, 1].map(|c| x[c] * p.next(c))),
        ),
        ("Noise", rig::<Noise>(Noise::prepare, |p, cx, _| p.follow(cx), |p, x| [0, 1].map(|c| x[c] * p.pink(c)))),
        (
            "Together",
            rig::<Together>(Together::prepare, |_, _, _| (), |p, x| {
                p.next(x);
                x.map(|x| x * p.now())
            }),
        ),
        ("TruePeak", rig::<TruePeak>(TruePeak::prepare, |_, _, _| (), |p, x| [0, 1].map(|c| x[c] * p.next(c, x[c])))),
        (
            "Loudness",
            rig::<Loudness>(Loudness::prepare, |p, cx, _| p.follow(cx), |p, x| {
                p.next(x);
                x.map(|x| x * (p.short_term().max(-60.0) + p.momentary().max(-60.0)) * 0.01)
            }),
        ),
    ]
}

/// A convolution takes blocks, so here is one that takes 1 sample at a time. It waits for its answers, because the test must not depend on how fast the computer is
#[derive(Default)]
struct Room {
    part: Convolution<u32>,
    at: usize,
}
impl Room {
    fn prepare(&mut self, s: &Setup) {
        let sound = |seed: u32| (0..15000).map(|i| 0.1 * (-(i as f32) / 2000.0).exp() * noise(seed, 1)[0][i % 2]).collect::<Vec<f32>>();
        let sound = Impulse::stereo(sound(3), sound(4));
        self.part.prepare(&Setup::new(s.rate, s.channels, true), 0.5, 0, move |_| sound.clone());
    }
    fn next(&mut self, x: [f32; 2]) -> [f32; 2] {
        let mut y = [0.0; 2];
        (0..2).for_each(|c| self.part.pass(c, self.at % GRID, &x[c..=c], &mut y[c..=c]));
        self.at += 1;
        y
    }
}
impl Part for Room {
    fn reset(&mut self) {
        self.at = 0;
        self.part.reset();
    }
    fn latency(&self) -> usize {
        self.part.latency()
    }
    fn tail(&self) -> f64 {
        self.part.tail()
    }
    fn memory(&self) -> f64 {
        self.part.memory()
    }
}

/// Sends sound through, from cell `from`
fn play(rig: &mut dyn Run, cx: &mut Context, from: i64, knob: impl Fn(i64) -> f32, x: impl IntoIterator<Item = [f32; 2]>) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    for (i, x) in x.into_iter().enumerate() {
        if i % GRID == 0 {
            let grid = from + (i / GRID) as i64;
            at(cx, grid);
            rig.control(cx, knob(grid));
        }
        out.push(rig.next(x));
    }
    out
}
fn peak(x: &[[f32; 2]]) -> f64 {
    x.iter().flatten().fold(0.0, |peak, x| f64::max(peak, f64::from(x.abs())))
}
fn grids(seconds: f64, rate: f64) -> usize {
    (seconds * rate / GRID as f64).ceil() as usize
}

#[test]
fn after_a_reset_it_is_bit_for_bit_the_same_as_a_new_one() {
    for ((name, mut used), (_, mut new)) in all().into_iter().zip(all()) {
        let (mut cx, x) = (context(FS), noise(1, 24000));
        used.prepare(&setup(FS));
        new.prepare(&setup(FS));
        play(&mut *used, &mut cx, 0, |n| (n % 200) as f32 / 200.0, noise(2, 40000));
        // at the first control() after the reset, the knob is at another place than before
        used.part().reset();
        new.part().reset();
        let [a, b] = [&mut used, &mut new].map(|rig| play(&mut **rig, &mut cx, 78, |_| 0.4, x.iter().copied()));
        assert!(a == b, "{name}");
    }
}

/// While a knob keeps moving, everything since it began decides the sound of some parts (a movement that changes speed, an echo that changes interval).
/// For that time `memory()` answers longer, and goes back once settled. Using the longer one for a while after it gets shorter is the same as the engine
#[test]
fn memory_is_as_stated_even_while_a_knob_moves() {
    let at = |seconds: f64| grids(seconds, FS) as i64;
    let (from, to, end) = (at(3.0), at(5.0), at(6.8));
    let knob = |grid: i64| 0.15 - 0.15 * (0.013 * (grid.clamp(from, to) - from) as f32).cos();
    let x = noise(8, end as usize * GRID);
    let mut wrong = Vec::new();
    for (i, (name, mut long)) in all().into_iter().enumerate() {
        let mut cx = context(FS);
        long.prepare(&setup(FS));
        let (mut want, mut needs, mut need) = (Vec::new(), Vec::new(), 0.0);
        for grid in 0..end {
            want.extend(play(&mut *long, &mut cx, grid, knob, x[grid as usize * GRID..][..GRID].iter().copied()));
            need = long.part().memory().max(need);
            needs.push(need);
        }
        let mut still = all().swap_remove(i).1;
        still.prepare(&setup(FS));
        play(&mut *still, &mut cx, 0, |_| knob(end), noise(9, GRID));
        if long.part().memory() > still.part().memory() + 1e-9 {
            wrong.push(format!("{name}: settled, but still {:.3} seconds (should be {:.3} seconds)", long.part().memory(), still.part().memory()));
        }
        for moment in [from + at(0.9), to + at(0.1)] {
            let start = moment - at(needs[moment as usize]) - 1;
            if start < 0 {
                assert!(["Together", "Loudness"].contains(&name), "{name}"); // it remembers for longer than this test lasts
                continue;
            }
            let mut late = all().swap_remove(i).1;
            late.prepare(&setup(FS));
            let y = play(&mut *late, &mut cx, start, knob, x[start as usize * GRID..].iter().copied());
            let pairs = y.iter().flatten().zip(want[start as usize * GRID..].iter().flatten()).skip((moment - start) as usize * GRID * 2);
            let left = db(pairs.fold(0.0, |far, (a, b)| f64::max(far, f64::from((a - b).abs()))) / peak(&want).max(1.0));
            if left >= -110.0 {
                wrong.push(format!("{name}: started {:.3} seconds before, {left:.1} dB", needs[moment as usize]));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The settings stay after `reset()` without being passed in `control()` every time. Parts that take `cx` are left out, as by rule they are called every time.
/// The target of `Smooth` is cleared, because it is not a setting but a value computed from the sound
#[test]
fn settings_stay_after_a_reset() {
    const EVERY_TIME: [&str; 10] = ["Convolution", "Smooth", "Shift", "Crush", "Chorus", "Phaser", "Pitch", "Reverb", "Lfo", "Noise"];
    for ((name, mut before), (_, mut after)) in all().into_iter().zip(all()).filter(|(one, _)| !EVERY_TIME.contains(&one.0)) {
        let (cx, x) = (context(FS), noise(1, 24000));
        for (rig, first) in [(&mut before, true), (&mut after, false)] {
            rig.prepare(&setup(FS));
            if first {
                rig.control(&cx, 0.7);
            }
            rig.part().reset();
            if !first {
                rig.control(&cx, 0.7);
            }
        }
        let [a, b] = [&mut before, &mut after].map(|rig| x.iter().map(|x| rig.next(*x)).collect::<Vec<_>>());
        assert!(a == b, "{name}");
    }
}

/// With silence after the sound, whether it falls by the stated amount in the stated number of seconds
#[test]
fn tail_is_as_stated() {
    let mut wrong = Vec::new();
    for rate in [44100.0, 96000.0] {
        for knob in [0.0, 0.5, 1.0] {
            for (name, mut rig) in all() {
                let mut cx = context(rate);
                rig.prepare(&setup(rate));
                let sound = grids(0.7, rate) * GRID;
                let loud = play(&mut *rig, &mut cx, 0, |_| knob, noise(3, sound));
                let tail = rig.part().tail() + rig.part().latency() as f64 / rate;
                assert!(tail < 30.0, "{name} {tail}");
                let wait = grids(tail, rate) * GRID;
                let from = (sound / GRID) as i64;
                let rest = play(&mut *rig, &mut cx, from, |_| knob, std::iter::repeat_n([0.0; 2], wait + 4800));
                let left = db(peak(&rest[wait..]) / peak(&loud).max(1.0));
                if left >= -80.0 {
                    wrong.push(format!("{name} {rate} Hz knob {knob}: after {tail:.3} seconds, {left:.1} dB"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Even if the sound before was different, once the same sound has gone through for the stated number of seconds, the result is the same
#[test]
fn memory_is_as_stated() {
    let mut wrong = Vec::new();
    for rate in [44100.0, 96000.0] {
        for knob in [0.0, 0.5, 1.0] {
            for ((name, mut a), (_, mut b)) in all().into_iter().zip(all()) {
                let mut cx = context(rate);
                a.prepare(&setup(rate));
                b.prepare(&setup(rate));
                // one comes after a loud sound with moving knobs, the other after a quiet sound
                let before = grids(0.6, rate);
                play(&mut *a, &mut cx, 0, |n| (n % 90) as f32 / 90.0, noise(4, before * GRID));
                play(&mut *b, &mut cx, 500, |_| 0.2, noise(5, before * GRID).into_iter().map(|x| x.map(|x| x * 0.01)));
                let from = 100_000;
                for rig in [&mut a, &mut b] {
                    at(&mut cx, from);
                    rig.control(&cx, knob);
                }
                let memory = a.part().memory().max(b.part().memory());
                assert!(memory < 40.0, "{name} {memory}");
                let wait = grids(memory, rate) * GRID;
                let same = noise(6, wait + 4800);
                let [a, b] = [&mut a, &mut b].map(|rig| play(&mut **rig, &mut cx, from, |_| knob, same.iter().copied()));
                let far = a[wait..].iter().flatten().zip(b[wait..].iter().flatten()).fold(0.0, |far, (a, b)| f64::max(far, f64::from((a - b).abs())));
                let left = db(far / peak(&a).max(1.0));
                if left >= -119.0 {
                    wrong.push(format!("{name} {rate} Hz knob {knob}: after {memory:.3} seconds, {left:.1} dB"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn no_memory_is_allocated_while_sound_goes_through() {
    for (name, mut rig) in all() {
        let (mut cx, x) = (context(FS), noise(7, 20 * GRID));
        rig.prepare(&setup(FS));
        let before = alloc::calls();
        {
            let _watch = alloc::NoMemory::new();
            for (n, x) in x.as_chunks::<GRID>().0.iter().enumerate() {
                at(&mut cx, n as i64);
                rig.control(&cx, n as f32 / 20.0);
                x.iter().for_each(|x| {
                    std::hint::black_box(rig.next(*x));
                });
            }
            rig.part().reset();
            std::hint::black_box((rig.part().tail(), rig.part().memory(), rig.part().latency()));
        }
        assert_eq!(alloc::calls(), before, "{name}");
    }
}

/// At any sample rate, however fast the settings move, and even with a very loud sound, the values do not break
#[test]
fn values_do_not_break_with_any_sound_or_setting() {
    for rate in [8000.0, 44100.0, 192000.0, 768000.0] {
        for (name, mut rig) in all() {
            let mut cx = context(rate);
            rig.prepare(&setup(rate));
            let knob = |n: i64| if n % 3 == 0 { 0.0 } else { ((n * 37) % 101) as f32 / 100.0 };
            let y = play(&mut *rig, &mut cx, -100, knob, noise(8, 20000).into_iter().map(|x| x.map(|x| x * 30.0)));
            let most = peak(&y);
            assert!(y.iter().flatten().all(|y| y.is_finite()) && most < 30000.0, "{name} {rate} Hz: {most}");
        }
    }
}
