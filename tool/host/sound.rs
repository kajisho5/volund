//! S: the checks of sound

use super::bench::{Bench, Curve, Random, Sound, Take, Values, play, play_in, timed};
use super::check::{
    Items, Verdict, dbfs, difference, difference_in, failed, first_change, gap_text, identical_text, is_quiet, moving, not_finite, passed, quiet_text, skipped,
    stopped,
};
use super::plugin::{CHANNELS, Done, ENDLESS, Plugin, Stop, Transport};
use crate::text::{count, pick, say};
use std::cell::RefCell;
use std::f64::consts::TAU;
use std::rc::Rc;
use std::time::Instant;

pub const ITEMS: Items = &[
    ("S01", block_lengths),
    ("S02", same_at_any_rate),
    ("S03", latency),
    ("S04", tail),
    ("S05", after_reset),
    ("S06", broken_input),
    ("S07", silence_cost),
    ("S08", odd_blocks),
    ("S09", restarted),
    ("S10", bounce_twice),
    ("S11", transport_cost),
    ("S12", layouts),
    ("S13", untouched),
];

// ---- S01 block lengths ------------------------------------------------------

fn block_lengths(b: &Bench) -> Done<Verdict> {
    let mut input = b.noise(0.6, 1);
    input.add(&b.silence(0.4)); // some products rest from computing in silence, so the places where the rest begins and ends are compared too
    input.add(&b.noise(0.5, 2));
    let mut top = 0.0_f64;
    for (n, s) in b.settings(2).iter().enumerate() {
        let take = moving(b, input.clone(), s, n > 0)?;
        let mut runs: Vec<(usize, Sound)> = Vec::new();
        for length in [1, 7, 32, 64, 480, 1024, 4096] {
            let now = play_in(&mut *b.ready(&s.values)?, &take, &[length])?;
            for (old, before) in &runs {
                let gap = difference(before, &now);
                top = top.max(gap.level);
                if !is_quiet(b, gap) {
                    let place = say!("{old} と {length} サンプル、{}", "{old} and {length} samples, {}", s.name);
                    return Ok(failed(say!("ブロックの長さで音が変わる", "The sound depends on the block length"), gap_text(b, gap, &place), quiet_text(b)));
                }
            }
            runs.push((length, now));
        }
    }
    Ok(passed(dbfs(top)))
}

// ---- S02 sample rates -------------------------------------------------------

const LOWEST: i32 = -13; // pitches of 2^(k/3) times 1 kHz (50 Hz to 8 kHz)
const PITCHES: usize = 23;
const EDGES: [f64; 9] = [0.0, 5.0, 10.0, 20.0, 40.0, 80.0, 160.0, 320.0, 640.0]; // the borders after the sound starts, and after it stops (in milliseconds)
const PERIOD: f64 = 0.1; // how long the sound going in takes to repeat, and how long it plays (in seconds)
const SOUNDING: f64 = 0.8;
const TONES: std::ops::RangeInclusive<usize> = 4..=1000; // the sound going in is a stack of sine waves at multiples of 10 Hz (40 Hz to 10 kHz)
const LEVEL: f64 = -15.0; // its average (dBFS)
/// An instrument plays many times with different songs, and the average is taken. With few pitches sounding, the level would seem to change just by where the peaks and dips of the reverb fall
const TIMES: usize = 8;

/// The level for each pitch, and the level for each moment (both as energy, with the sound going in as 1)
struct Portrait {
    pitches: Vec<f64>,
    moments: Vec<f64>,
}

/// A point that turns by step each time. Faster than computing sin and cos every time
struct Turning {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
}
impl Turning {
    fn new(start: f64, step: f64) -> Self {
        Turning { x: start.cos(), y: start.sin(), dx: step.cos(), dy: step.sin() }
    }
    fn turn(&mut self) {
        (self.x, self.y) = (self.x * self.dx - self.y * self.dy, self.x * self.dy + self.y * self.dx);
    }
}

/// A sound with the same wave at every rate
fn chord(b: &Bench, period: usize, frames: usize) -> Sound {
    let level = 10_f64.powf(LEVEL / 20.0) * (2.0 / TONES.count() as f64).sqrt();
    let mut sound = Sound::silence(b.channels, frames);
    let mut r = Random::new(11);
    for channel in &mut sound.channels {
        let mut wave = vec![0.0; period];
        for k in TONES {
            let mut t = Turning::new(TAU * r.unit(), TAU * k as f64 / period as f64);
            for x in &mut wave {
                *x += t.x;
                t.turn();
            }
        }
        channel.iter_mut().take(b.samples(SOUNDING)).zip(wave.iter().cycle()).for_each(|(to, x)| *to = (level * x) as f32);
    }
    sound
}

fn portrait(b: &Bench, values: &[f64]) -> Done<Portrait> {
    let edge = |k: usize| b.samples(EDGES[k] / 1000.0);
    let (period, stop) = (b.samples(PERIOD), b.samples(SOUNDING));
    let mut p = b.ready(values)?;
    let late = p.latency();
    let (times, once) = (if b.inputs == 0 { TIMES } else { 1 }, stop + edge(8) + late + 1);
    let one = chord(b, period, once);
    let mut input = one.clone();
    (1..times).for_each(|_| input.add(&one));
    let main = input.channels[0].clone();
    let mut take = b.take(input);
    take.side.channels.iter_mut().for_each(|side| side.clone_from(&main));
    let sound = play(&mut *p, &take)?;

    let full = 10_f64.powf(LEVEL / 10.0) * sound.channels.len() as f64;
    let mut moments = Vec::new();
    for from in [0, stop] {
        for k in 0..8 {
            let (from, long) = (late + from + edge(k), edge(k + 1) - edge(k));
            let parts = (0..times).flat_map(|n| sound.channels.iter().map(move |x| &x[n * once + from..][..long]));
            let sum: f64 = parts.flatten().map(|x| f64::from(*x) * f64::from(*x)).sum();
            moments.push(sum / (times * long) as f64 / full);
        }
    }
    let (mut sum, mut tones) = ([0.0; PITCHES], [0.0; PITCHES]);
    let steady = late + stop - 2 * period;
    for k in TONES {
        let band = (3.0 * (k as f64 * 10.0 / 1000.0).log2()).round() as i32 - LOWEST;
        let Some(band) = usize::try_from(band).ok().filter(|band| *band < PITCHES) else { continue };
        tones[band] += 1.0;
        for (n, channel) in (0..times).flat_map(|n| sound.channels.iter().map(move |x| (n, x))) {
            let mut t = Turning::new(0.0, TAU * k as f64 / period as f64);
            let (mut re, mut im) = (0.0, 0.0);
            for x in &channel[n * once + steady..][..2 * period] {
                re += f64::from(*x) * t.x;
                im += f64::from(*x) * t.y;
                t.turn();
            }
            sum[band] += (re * re + im * im) / (period as f64).powi(2) * 0.5;
        }
    }
    let pitches = sum.iter().zip(tones).map(|(sum, tones)| sum / tones / times as f64 * TONES.count() as f64 / full).collect();
    Ok(Portrait { pitches, moments })
}

/// The place that changed the most, and by how much (in dB)
fn largest_change(from: &[f64], to: &[f64]) -> (usize, f64) {
    let floor = 1e-3 * from.iter().chain(to).fold(1.0, |top: f64, x| top.max(*x));
    let changes = from.iter().zip(to).map(|(from, to)| 10.0 * (to.max(floor) / from.max(floor)).log10());
    changes.enumerate().fold((0, 0.0), |worst: (usize, f64), next| if next.1.abs() > worst.1.abs() { next } else { worst })
}

/// Compares the sound at 192 kHz with the sound at 96 kHz. If it is made correctly, the difference shrinks as the rate goes up. With a coefficient or length meant for 48 kHz, it stays off by a factor of 2
fn same_at_any_rate(b: &Bench) -> Done<Verdict> {
    let half = b.at(b.rate() / 2.0);
    let limit = b.limit(3.0);
    let mut top = 0.0_f64;
    for s in b.settings(2) {
        let (x, y) = (portrait(&half, &s.values)?, portrait(b, &s.values)?);
        let ((pitch, tone), (moment, time)) = (largest_change(&x.pitches, &y.pitches), largest_change(&x.moments, &y.moments));
        top = top.max(tone.abs()).max(time.abs());
        if top <= limit {
            continue;
        }
        let (place, change) = if time.abs() > tone.abs() {
            let when = if moment < 8 { pick("始まって", "after the sound starts") } else { pick("止まって", "after the sound stops") };
            (say!("音が{when}から {}〜{} ミリ秒", "{when}, {} to {} ms in", EDGES[moment % 8], EDGES[moment % 8 + 1]), time)
        } else {
            let pitch = 1000.0 * 2_f64.powf(f64::from(pitch as i32 + LOWEST) / 3.0);
            (say!("{pitch:.0} Hz の高さ", "at {pitch:.0} Hz"), tone)
        };
        let title = say!("サンプルレートを変えると、違う音になる", "The sound changes with the sample rate");
        let found = say!(
            "{place} の大きさが {change:+.1} dB 変わる（{} Hz と {} Hz、{}）",
            "{place}: {change:+.1} dB ({} Hz against {} Hz, {})",
            half.rate(),
            b.rate(),
            s.name
        );
        return Ok(failed(title, found, say!("差が {limit} dB まで", "at most {limit} dB apart")));
    }
    Ok(passed(say!("差は最大 {top:.1} dB", "at most {top:.1} dB apart")))
}

// ---- S03 latency ------------------------------------------------------------

/// The latency measured with one setting
struct Lateness {
    told: usize,         // the latency it reported
    offset: Option<i64>, // how many samples later than reported it came out (earlier if negative). None if it cannot be read from the sound
    heard: bool,         // did sound come out?
}
/// `shift` is how many samples later the sound goes in
fn lateness(b: &Bench, values: &[f64], shift: usize) -> Done<Lateness> {
    let mut p = b.ready(values)?;
    let told = p.latency();
    let hit = b.samples(0.25) + 5 + shift;
    let due = hit + told;
    let still = Sound::silence(b.channels, due + b.samples(0.5));
    let mut click = still.clone();
    // if the key of an instrument is released after 1 sample, the note is gone before it rises
    let long = if b.inputs == 0 { b.samples(0.05) } else { 1 };
    click.channels.iter_mut().for_each(|x| x[hit..hit + long].fill(0.5));
    let (without, with) = (play(&mut *p, &b.take(still))?, play(&mut *b.ready(values)?, &b.take(click))?);

    // looks at the difference between putting in a sound of 1 sample and not, so that it can be read even in a product that adds noise
    let both = || with.channels.iter().zip(&without.channels);
    let energy: Vec<f64> = (0..with.frames()).map(|i| both().map(|(x, y)| (f64::from(x[i]) - f64::from(y[i])).powi(2)).sum()).collect();
    Ok(Lateness { told, offset: offset_of(b, &energy, due), heard: with.top() > 0.0 })
}
fn offset_of(b: &Bench, energy: &[f64], due: usize) -> Option<i64> {
    let sum: Vec<f64> = energy.iter().scan(0.0, |total, x| { *total += x; Some(*total) }).collect();
    let total = sum[sum.len() - 1];
    if total.is_nan() || total <= 1e-12 {
        return None;
    }
    let when = |share: f64| sum.partition_point(|x| *x < share * total);
    let after = |at: usize| Some(at as i64 - due as i64);
    if b.inputs == 0 {
        // the sound of an instrument rises from 0. If it has begun to sound within 1 millisecond, however quietly, it is not late
        let first = energy.iter().position(|x| *x > 0.0)?;
        return if (due..=due + b.samples(0.001)).contains(&first) { Some(0) } else { after(first) };
    }

    let peak = (0..energy.len()).fold(0, |top, i| if energy[i] > energy[top] { i } else { top });
    if energy[peak] >= 0.5 * total {
        return after(peak);
    }
    if when(0.95) - when(0.05) > b.samples(0.005) {
        return None; // the latency cannot be read from sound that is spread out, as with a reverb
    }
    let first = energy.iter().position(|x| *x > energy[peak] * 1e-12)?;
    if first > due {
        return after(first);
    }
    if sum[due - 1] > 0.5 * total { after(when(0.5)) } else { Some(0) }
}

fn latency(b: &Bench) -> Done<Verdict> {
    let mut settings = b.settings(3);
    for s in &mut settings {
        // Mix and Delta in the frame add the dry signal, delayed by exactly the reported latency. Measuring that would mean nothing, so they stay at their initial values
        s.values.iter_mut().enumerate().filter(|(i, _)| b.framed[*i]).for_each(|(i, x)| *x = b.params[i].initial);
    }
    let limit = b.limit(0.0);
    let (mut note, mut heard) = (None, false);
    let restarting: Vec<usize> = (0..b.params.len()).filter(|i| b.restarts[*i]).collect();
    for (n, group) in settings.iter().enumerate() {
        // the latency can only change with the knobs that ask for a restart
        if n > 0 && restarting.iter().all(|i| group.values[*i] == settings[0].values[*i]) {
            continue;
        }
        let (mut offsets, mut told, mut read) = (Vec::new(), 0, None);
        for s in &settings {
            let mut values = s.values.clone();
            restarting.iter().for_each(|i| values[*i] = group.values[*i]);
            let it = lateness(b, &values, 0)?;
            told = it.told;
            heard |= it.heard;
            if it.offset.is_some() {
                offsets.extend(it.offset);
                read = Some(values);
            }
        }
        // some products delay the sound as an effect. If it fits with even one setting, it is right. If it is off by the same amount with every setting, or too early, the report is wrong
        let Some(read) = read else { continue };
        // in a product that takes samples and holds them, it changes by 1 sample with the time the sound goes in. If the report is really wrong, it is off by the same amount whenever the sound goes in
        for shift in 1..=32 {
            if offsets.iter().any(|offset| offset.abs() as f64 <= limit) {
                break;
            }
            offsets.extend(lateness(b, &read, shift)?.offset);
        }
        let (Some(low), Some(high)) = (offsets.iter().min(), offsets.iter().max()) else { continue };
        if offsets.iter().any(|offset| offset.abs() as f64 <= limit) {
            note.get_or_insert_with(|| say!("{} サンプル", "{} samples", count(told as f64)));
        } else if low == high || *high < 0 {
            let found = say!(
                "報告 {}、測定 {} サンプル（{}）",
                "reported {}, measured {} samples ({})",
                count(told as f64),
                count(told as f64 + *high as f64),
                group.name
            );
            let more = if limit > 0.0 { pick("まで", " at most") } else { "" };
            let expected = say!("差が {limit} サンプル{more}", "a difference of {limit} samples{more}");
            return Ok(failed(say!("報告した遅延が、実際と違う", "The reported latency is wrong"), found, expected));
        }
    }
    if !heard && play(&mut *b.ready(&settings[0].values)?, &b.take(b.noise(1.0, 1)))?.top() == 0.0 {
        let title = say!("音がまったく出ない", "There is no sound at all");
        let name = &settings[0].name;
        let (found, expected) = if b.inputs == 0 {
            (say!("鍵を 1 秒弾いても、出力は全部 0（{name}）", "playing notes for one second gives only zeros ({name})"), say!("弾いた鍵が鳴る", "the notes sound"))
        } else {
            (say!("雑音を 1 秒入れても、出力は全部 0（{name}）", "one second of noise gives only zeros ({name})"), say!("入れた音が、出力に現れる", "the input reaches the output"))
        };
        return Ok(failed(title, found, expected));
    }
    Ok(note.map_or_else(|| skipped(say!("どの設定でも、遅延を読み取れる音が出なかった", "No setting gave a sound from which the latency can be read")), passed))
}

// ---- S04 the length of the tail ---------------------------------------------

fn tail(b: &Bench) -> Done<Verdict> {
    let mut note = String::new();
    for s in b.settings(3) {
        let mut p = b.ready(&s.values)?;
        let step = b.samples(0.1);
        let idle = play(&mut *p, &b.take(b.silence(0.5)))?;
        let loud = play(&mut *p, &b.take_from(b.noise(1.0, 1), idle.frames() as i64))?;
        let told = p.tail();
        let last_part = |sound: &Sound| f64::from(sound.peak(sound.frames() - step..sound.frames()));
        let top = last_part(&loud);
        if told == ENDLESS || top == 0.0 {
            continue;
        }
        let told = told as usize;
        // in a product that always adds noise, that noise does not count as tail
        let limit = (top * 1e-4).max(2.0 * last_part(&idle));

        let enough = b.samples(120.0);
        let (mut last, mut at) = (0, 0); // from when the input stops to the last place that went over limit
        while at < told.max(last) + b.samples(3.0) && at < enough {
            // some products mute when the position jumps, so the song goes on
            let y = play(&mut *p, &b.take_from(b.silence(0.1), (idle.frames() + loud.frames() + at) as i64))?;
            for x in &y.channels {
                if let Some(i) = x.iter().rposition(|x| x.is_nan() || f64::from(x.abs()) > limit) {
                    last = last.max(at + i + 1);
                }
            }
            at += y.frames();
        }
        let (told, last) = (b.seconds(told), b.seconds(last));
        if last > told + b.limit(0.0) {
            let more = if at >= enough { pick("以上", " or more") } else { "" };
            let found = say!("報告 {told:.3} 秒、測定 {last:.3} 秒{more}（{}）", "reported {told:.3} s, measured {last:.3} s{more} ({})", s.name);
            let expected = if b.is_relaxed() {
                say!("不足が {} 秒まで", "at most {} s too short", b.limit(0.0))
            } else {
                say!("測った長さ以上を報告する", "report at least the measured length")
            };
            return Ok(failed(say!("報告した残響が、実際より短い", "The reported tail is too short"), found, expected));
        }
        if note.is_empty() {
            note = say!("報告 {told:.3} 秒、測定 {last:.3} 秒", "reported {told:.3} s, measured {last:.3} s");
        }
    }
    Ok(passed(note))
}

// ---- S05 reset() ------------------------------------------------------------

fn after_reset(b: &Bench) -> Done<Verdict> {
    let settings = b.settings(3);
    for (n, s) in settings.iter().enumerate() {
        let before = &s.values;
        let mut after = settings[(n + 1) % settings.len()].values.clone();
        let mut dirty = b.take(b.noise(0.5, 1));
        let jump = dirty.input.frames() - 64;
        for i in 0..after.len() {
            if b.restarts[i] || !b.params[i].automate {
                after[i] = before[i];
            }
            if after[i] != before[i] {
                dirty.curves.push(Curve::new(i, [(0, before[i]), (jump, before[i]), (jump + 1, after[i])])); // stops while the knob is moving
            }
        }
        let mut p = b.ready(before)?;
        for input in [b.silence(0.5), b.noise(0.5, 2)] {
            let is_still = input.top() == 0.0;
            let next = b.take(input);
            play(&mut *p, &dirty)?;
            p.reset();
            let mut now = after.clone();
            let mine = b.written()?;
            now.iter_mut().enumerate().filter(|(i, _)| mine[*i]).for_each(|(i, x)| *x = p.value(i)); // values the product decided by itself stay after reset()
            let (y, fresh) = (play(&mut *p, &next)?, play(&mut *b.ready(&now)?, &next)?);
            if let Some(gap) = first_change(b, &y, &fresh) {
                let title = if is_still {
                    say!("reset() のあとに、前の音が残る", "Old sound remains after reset()")
                } else {
                    say!("reset() のあとの音が、新しく作ったときと違う", "The sound after reset() differs from a new instance")
                };
                return Ok(failed(title, gap_text(b, gap, &s.name), identical_text(b)));
            }
        }
    }
    Ok(passed(""))
}

// ---- S06 broken input -------------------------------------------------------

fn broken_input(b: &Bench) -> Done<Verdict> {
    const BLOCK: usize = 64;
    const BAD: usize = 8 * BLOCK;
    let recovery = || say!("次のブロックまでに有限の値へ戻る", "finite values by the next block");
    for s in b.settings(2) {
        let mut p = b.ready_for(&s.values, BLOCK, false)?;
        for (name, value) in [("NaN", f32::NAN), ("∞", f32::INFINITY), ("-∞", f32::NEG_INFINITY), ("3.4e38", f32::MAX)] {
            for many in [1, BLOCK] {
                for side in [false, true] {
                    if side && b.side_channels == 0 {
                        continue;
                    }
                    let mut take = b.take(Sound::noise(b.channels, 2 * BAD, 1));
                    let start = if many == 1 { BAD + 5 } else { BAD };
                    for x in &mut if side { &mut take.side } else { &mut take.input }.channels {
                        x[start..start + many].iter_mut().enumerate().for_each(|(i, x)| *x = if i % 2 == 0 { value } else { -value });
                    }
                    if play_in(&mut *p, &take, &[BLOCK])?.peak(BAD + BLOCK..2 * BAD).is_finite() {
                        continue;
                    }
                    let place = if side { pick("サイドチェーン", "the sidechain") } else { pick("原音", "the main input") };
                    let found = say!(
                        "次のブロックにも有限でない値（入力 {name} を {place} に {many} サンプル、{}）",
                        "values that are not finite in the next block (input {name} on {place} for {many} samples, {})",
                        s.name
                    );
                    return Ok(failed(say!("壊れた入力のあと、壊れた値を出し続ける", "Broken input leaves a broken output"), found, recovery()));
                }
            }
        }
        // even if the frame hides it by muting, it fails if it never recovers
        play(&mut *p, &b.take(b.noise(1.0, 2)))?;
        p.take_complaint();
        play(&mut *p, &b.take(b.noise(0.1, 3)))?;
        if p.take_complaint() {
            let title = say!("壊れた入力のあと、立ち直らない", "Broken input breaks the product for good");
            let found = say!("1 秒たっても壊れた値を出し、枠が無音にしている（{}）", "still broken after 1 second, so the frame mutes it ({})", s.name);
            let why = say!("製品の reset() で、壊れた値の入った記憶が消えていない", "reset() does not clear the memory that holds the broken value");
            return Ok(Verdict { why, ..failed(title, found, recovery()) });
        }
    }
    Ok(passed(""))
}

// ---- Cost (S07 and S11) -----------------------------------------------------

enum Kind {
    Warm, // a stretch that is not compared
    Usual,
    Unusual(String),
}
struct Lap {
    take: usize,
    kind: Kind,
    best: f64,
}
/// Goes through a row of stretches many times, and keeps only the shortest time for each stretch.
/// A round disturbed by other programs only takes longer, so the more rounds, the closer it gets to the real cost
struct Laps {
    block: usize,
    song: i64,
    takes: Vec<Take>,
    laps: Vec<Lap>,
}
impl Laps {
    fn new(block: usize, takes: Vec<Take>) -> Self {
        Laps { block, song: 0, takes, laps: Vec::new() }
    }
    /// `take` is its number in the row that was passed
    fn add(&mut self, take: usize, kind: Kind) {
        self.laps.push(Lap { take, kind, best: f64::INFINITY });
    }
    /// true if all the sound that came out is finite
    fn round(&mut self, p: &mut dyn Plugin) -> Done<bool> {
        let mut is_finite = true;
        for lap in &mut self.laps {
            let take = &mut self.takes[lap.take];
            take.from = self.song;
            self.song += take.input.frames() as i64;
            let (y, spent) = timed(p, take, &[self.block])?;
            is_finite &= y.top().is_finite();
            lap.best = lap.best.min(spent as f64);
        }
        Ok(is_finite)
    }
    /// How many times the usual stretches the most expensive one costs. None where the clock does not move
    fn worst(&self) -> Option<(f64, &str)> {
        let usual: Vec<f64> = self.laps.iter().filter(|lap| matches!(lap.kind, Kind::Usual)).map(|lap| lap.best).collect();
        let normal = usual.iter().sum::<f64>() / usual.len() as f64;
        let mut top = (0.0, "");
        for lap in &self.laps {
            if let Kind::Unusual(name) = &lap.kind
                && lap.best > top.0
            {
                top = (lap.best, name);
            }
        }
        (normal > 0.0).then_some((top.0 / normal, top.1))
    }
    /// Ok(how many times) if within the limit. Err if it is not, or if it cannot be measured
    fn weigh(&mut self, p: &mut dyn Plugin, limit: f64, setting: &str, title: String) -> Done<Result<f64, Verdict>> {
        let (began, mut doubt) = (Instant::now(), Doubt::new(limit));
        loop {
            if !self.round(p)? {
                return Ok(Err(not_finite(setting)));
            }
            let Some((ratio, name)) = self.worst() else {
                return Ok(Err(skipped(say!("ここでは、CPU を使った時間を測れない", "CPU time cannot be measured here"))));
            };
            match doubt.next(ratio, began.elapsed().as_secs_f64()) {
                Answer::Again => {}
                Answer::Within => return Ok(Ok(ratio)),
                Answer::Over => {
                    let found = say!("普段の {ratio:.1} 倍（{name}、{setting}）", "{ratio:.1} times the usual ({name}, {setting})");
                    return Ok(Err(failed(title, found, say!("{limit} 倍以内", "at most {limit} times"))));
                }
            }
        }
    }
}

/// What to do after each round. A busy computer makes stretches longer, so an answer over the limit may be the fault of the computer.
/// Then it goes through again until the answer has stood still for a while. This is counted in seconds and not in rounds:
/// 60 rounds of a very light product are over in less than 0.1 s, and whatever keeps the computer busy lasts longer
pub struct Doubt {
    limit: f64,
    rounds: usize,
    still: (f64, f64), // the answer that has stood still, and since when
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Again,
    Within,
    Over,
}
impl Doubt {
    pub fn new(limit: f64) -> Self {
        Doubt { limit, rounds: 0, still: (0.0, 0.0) }
    }
    /// `ratio` is the answer of all rounds so far, and `now` the seconds since the first one began
    pub fn next(&mut self, ratio: f64, now: f64) -> Answer {
        const ROUNDS: usize = 5;
        const STILL: f64 = 3.0;
        const PATIENCE: f64 = 20.0;
        self.rounds += 1;
        if (ratio - self.still.0).abs() > 0.01 * ratio {
            self.still = (ratio, now);
        }
        match () {
            () if self.rounds < ROUNDS => Answer::Again,
            () if ratio <= self.limit => Answer::Within,
            () if now - self.still.1 < STILL && now < PATIENCE => Answer::Again,
            () => Answer::Over,
        }
    }
}

fn silence_cost(b: &Bench) -> Done<Verdict> {
    let mut top = 0.0_f64;
    for s in b.settings(1) {
        let mut p = b.ready(&s.values)?;
        let (usual, still) = (b.take(b.noise(0.25, 1)), b.take(b.silence(0.25)));
        let began = Instant::now();
        play_in(&mut *p, &usual, &[4096])?;
        let lap = began.elapsed().as_secs_f64();

        const LEVELS: [f32; 3] = [1e-39, 1e-36, 1e-20]; // levels that become specially small numbers in the audio state or while being squared
        let tiny = |level: f32| {
            let mut take = usual.clone();
            take.input.channels.iter_mut().chain(&mut take.side.channels).flatten().for_each(|x| *x = *x * 5.0 * level);
            take
        };
        let mut laps = Laps::new(4096, vec![usual.clone(), still, tiny(LEVELS[0]), tiny(LEVELS[1]), tiny(LEVELS[2])]);
        const USUAL: usize = 0;
        const STILL: usize = 1;
        laps.add(USUAL, Kind::Warm);
        (0..4).for_each(|_| laps.add(USUAL, Kind::Usual));
        for (i, level) in LEVELS.iter().enumerate() {
            laps.add(2 + i, Kind::Warm);
            (0..2).for_each(|_| laps.add(2 + i, Kind::Unusual(say!("入力の大きさ {level:.0e}", "input level {level:.0e}"))));
            laps.add(USUAL, Kind::Warm);
        }
        // puts in silence for long, until the tail becomes tiny (30 seconds' worth for a light product)
        for i in 0..(0.5 / lap).clamp(4.0, 120.0) as usize {
            laps.add(STILL, Kind::Unusual(say!("無音にして {:.2} 秒後", "after {:.2} s of silence", 0.25 * i as f64)));
        }

        match laps.weigh(&mut *p, b.limit(2.0), &s.name, say!("無音か、ごく小さい音のときに重い", "Silence or tiny levels cost too much"))? {
            Ok(ratio) => top = top.max(ratio),
            Err(verdict) => return Ok(verdict),
        }
    }
    Ok(passed(say!("普段の {top:.2} 倍", "{top:.2} times the usual")))
}

/// Spoils only a part of values that otherwise move on as usual
type Spoil = fn(Transport, &mut Random) -> Transport;
const ODD: [(&str, &str, Spoil); 15] = [
    ("テンポ 0", "tempo 0", |t, _| Transport { tempo: 0.0, ..t }),
    ("テンポ -120", "tempo -120", |t, _| Transport { tempo: -120.0, ..t }),
    ("テンポ NaN", "tempo NaN", |t, _| Transport { tempo: f64::NAN, ..t }),
    ("テンポ ∞", "tempo infinity", |t, _| Transport { tempo: f64::INFINITY, ..t }),
    ("テンポ 1e-300", "tempo 1e-300", |t, _| Transport { tempo: 1e-300, ..t }),
    ("テンポ 1e300", "tempo 1e300", |t, _| Transport { tempo: 1e300, ..t }),
    ("テンポが毎回変わる", "tempo jumping", |t, r| Transport { tempo: 1.0 + r.unit() * 999.0, ..t }),
    ("拍子 0/0", "meter 0/0", |t, _| Transport { numerator: 0, denominator: 0, ..t }),
    ("拍子 -3/-4", "meter -3/-4", |t, _| Transport { numerator: -3, denominator: -4, ..t }),
    ("拍子 65535/1", "meter 65535/1", |t, _| Transport { numerator: 65535, denominator: 1, ..t }),
    ("位置 NaN", "position NaN", |t, _| Transport { sample: i64::MIN, beat: f64::NAN, bar: f64::NAN, ..t }),
    ("位置 1e300", "position 1e300", |t, _| Transport { sample: i64::MAX, beat: 1e300, bar: -1e300, ..t }),
    ("位置が進まない", "position standing still", |t, _| Transport { sample: 0, beat: 0.0, bar: 0.0, ..t }),
    ("位置が戻っていく", "position running backwards", |t, _| Transport { sample: -t.sample, beat: -t.beat, bar: -t.bar, ..t }),
    ("位置が毎回飛ぶ", "position jumping", |t, r| {
        let playing = r.unit() < 0.5;
        let (beat, bar) = (r.unit() * 2e6 - 1e6, r.unit() * 2e6 - 1e6);
        Transport { playing, sample: (beat * 24000.0) as i64, beat, bar, ..t }
    }),
];

fn transport_cost(b: &Bench) -> Done<Verdict> {
    let mut top = 0.0_f64;
    for s in b.settings(1) {
        let mut p = b.ready(&s.values)?;
        let usual = b.take(b.noise(0.1, 1));
        let r = Rc::new(RefCell::new(Random::new(1)));
        let odd = ODD.map(|(_, _, spoil)| {
            let (r, normal) = (r.clone(), usual.transport.clone());
            Take { transport: Rc::new(move |at| spoil(normal(at), &mut r.borrow_mut())), ..usual.clone() }
        });
        let mut laps = Laps::new(512, std::iter::once(usual).chain(odd).collect());
        laps.add(0, Kind::Warm);
        (0..4).for_each(|_| laps.add(0, Kind::Usual));
        for (i, (ja, en, _)) in ODD.iter().enumerate() {
            laps.add(1 + i, Kind::Unusual(pick(ja, en).into()));
        }
        match laps.weigh(&mut *p, b.limit(5.0), &s.name, say!("テンポや位置が異常なときに重い", "An abnormal transport costs too much"))? {
            Ok(ratio) => top = top.max(ratio),
            Err(verdict) => return Ok(verdict),
        }
    }
    Ok(passed(say!("普段の {top:.2} 倍", "{top:.2} times the usual")))
}

// ---- S08, S09 and S10 ways to start and ways to divide ----------------------

fn odd_blocks(b: &Bench) -> Done<Verdict> {
    let mut top = 0.0_f64;
    for (n, s) in b.settings(2).iter().enumerate() {
        let take = moving(b, b.noise(0.5, 1), s, n > 0)?;
        let run = |blocks: &[usize]| play_in(&mut *b.ready_for(&s.values, 64, false)?, &take, blocks);
        let gap = difference(&run(&[64])?, &run(&[0, 1, 64, 0, 1, 1, 4096, 333, 0, 8192])?);
        top = top.max(gap.level);
        if !is_quiet(b, gap) {
            let title = say!("0・1 フレームか、約束より長いブロックで音が変わる", "Blocks of 0 or 1 frames, or longer than promised, change the sound");
            return Ok(failed(title, gap_text(b, gap, &s.name), quiet_text(b)));
        }
    }
    Ok(passed(dbfs(top)))
}

fn restarted(b: &Bench) -> Done<Verdict> {
    let mut top = 0.0_f64;
    for s in b.settings(1) {
        let take = b.take(b.noise(0.5, 1));
        let fresh = play(&mut *b.ready(&s.values)?, &take)?;
        let mut p = b.create()?;
        p.set(&s.values);
        for (rate, frames) in [(if b.rate() == 96000.0 { 44100.0 } else { 96000.0 }, 64), (b.rate(), 1024)] {
            b.start(&mut *p, rate, frames, false)?;
            play_in(&mut *p, &take, &[frames])?;
            p.stop();
            if b.written()?.contains(&true) {
                p.set(&s.values); // puts back the values the product decided by itself
            }
            b.start(&mut *p, b.rate(), 4096, false)?;
            let gap = difference(&fresh, &play(&mut *p, &take)?);
            p.stop();
            top = top.max(gap.level);
            if !is_quiet(b, gap) {
                let title = say!("入れ直すと、新しく作ったときと音が違う", "Restarting gives a different sound from a new instance");
                let place = say!("{rate} Hz から入れ直し、{}", "restarted from {rate} Hz, {}", s.name);
                return Ok(failed(title, gap_text(b, gap, &place), quiet_text(b)));
            }
        }
    }
    Ok(passed(dbfs(top)))
}

fn bounce_twice(b: &Bench) -> Done<Verdict> {
    for (n, s) in b.settings(2).iter().enumerate() {
        let take = moving(b, b.noise(1.0, 1), s, n > 0)?;
        let mut p = b.ready_for(&s.values, 1024, true)?;
        let first = play_in(&mut *p, &take, &[1024])?;
        p.stop();
        p.set(&s.values);
        b.start(&mut *p, b.rate(), 1024, true)?;
        for mut p in [p, b.ready_for(&s.values, 1024, true)?] {
            if let Some(gap) = first_change(b, &first, &play_in(&mut *p, &take, &[1024])?) {
                let title = say!("同じ書き出しなのに、2 回目の音が違う", "Two identical bounces differ");
                return Ok(failed(title, gap_text(b, gap, &s.name), identical_text(b)));
            }
        }
    }
    Ok(passed(""))
}

// ---- S12 and S13 connections and passing through ----------------------------

fn layouts(b: &Bench) -> Done<Verdict> {
    let channels_name = |n: usize| if n == 2 { pick("ステレオ", "stereo") } else { pick("モノ", "mono") };
    let mut accepted = Vec::new();
    for s in b.settings(1) {
        // of the sidechain: (number of channels, is it connected?)
        let sides: &[_] = if b.side_channels > 0 { &[(1, true), (1, false), (2, true), (2, false)] } else { &[(0, false)] };
        for (channels, &(lanes, connected)) in (1..=CHANNELS).flat_map(|channels| sides.iter().map(move |side| (channels, side))) {
            let mut take = b.take(Sound::noise(channels, b.samples(0.3), 1));
            take.side = if connected { Sound::noise(lanes, take.input.frames(), 2) } else { Sound::default() }; // S24 looks at the side-chains after this one
            let mut p = b.create()?;
            p.plug(b.all_outs(), 0);
            if !p.layout(channels, lanes, connected)? {
                continue;
            }
            let side = if connected { channels_name(lanes) } else { pick("なし", "off") };
            let name = say!("{}、サイドチェーン{side}", "{}, sidechain {side}", channels_name(channels));
            let place = say!("{name}、{}", "{name}, {}", s.name);
            if !accepted.contains(&name) {
                accepted.push(name);
            }
            p.set(&s.values);
            b.start(&mut *p, b.rate(), 512, false)?;
            let sound = match play(&mut *p, &take) {
                Ok(y) if y.top().is_finite() => y,
                Ok(_) => return Ok(not_finite(&place)),
                Err(Stop::Broken(why)) => return Ok(stopped(&why, &place)), // a product that reads a channel that does not exist stops here
                Err(other) => return Err(other),
            };
            if connected || lanes == 0 {
                continue;
            }
            // when nothing is connected, some hosts turn the input off, and some keep passing silence. Is the sound the same with both?
            take.side = Sound::silence(lanes, take.input.frames());
            let mut p = b.create()?;
            p.plug(b.all_outs(), 0);
            if !p.layout(channels, lanes, true)? {
                continue;
            }
            p.set(&s.values);
            b.start(&mut *p, b.rate(), 512, false)?;
            let gap = difference(&sound, &play(&mut *p, &take)?);
            if !is_quiet(b, gap) {
                let title = say!("サイドチェーンに何もつないでいないとき、ホストによって音が変わる", "With nothing on the side-chain, the sound depends on the host");
                let place = say!("口を切ったときと、無音が来たとき、{}、{}", "switched off and silent, {}, {}", channels_name(channels), s.name);
                return Ok(failed(title, gap_text(b, gap, &place), quiet_text(b)));
            }
        }
    }
    if accepted.is_empty() {
        let title = say!("モノもステレオも受け付けない", "Neither mono nor stereo is accepted");
        return Ok(failed(title, say!("0 通り", "none"), say!("どちらかを受け付ける", "at least one of them")));
    }
    Ok(passed(accepted.join(" / ")))
}

fn untouched(b: &Bench) -> Done<Verdict> {
    if b.bypass.is_none() && b.mix.is_none() {
        return Ok(skipped(say!("Bypass も Mix もない", "There is no Bypass and no Mix")));
    }
    let take = b.take(b.noise(0.5, 1));
    let settings = b.settings(2);
    let mut cases: Vec<(Values, Vec<Curve>, usize, String)> = Vec::new(); // the settings, the movement of the knobs, where to start comparing, the name
    if let Some(bypass) = b.bypass {
        let pressed = b.samples(0.2) + 5;
        for s in &settings {
            let press = Curve::new(bypass, [(0, 0.0), (pressed, 0.0), (pressed + 1, 1.0)]);
            let name = say!("途中で Bypass、{}", "Bypass pressed while playing, {}", s.name);
            cases.push((s.values.clone(), vec![press], pressed + b.samples(0.02), name));
            let mut values = s.values.clone();
            values[bypass] = 1.0;
            cases.push((values, Vec::new(), 0, say!("Bypass、{}", "Bypass, {}", s.name)));
        }
    }
    if let Some(mix) = b.mix {
        let mut values = settings[0].values.clone();
        values[mix] = 0.0;
        cases.push((values, Vec::new(), 0, "Mix 0 %".into()));
    }
    let mut top = 0.0_f64;
    for (values, curves, from, name) in cases {
        let mut p = b.ready(&values)?;
        let y = play(&mut *p, &Take { curves, ..take.clone() })?;
        let late = p.latency();
        let mut dry = Sound::silence(y.channels.len(), take.input.frames());
        if b.inputs > 0 {
            for (dry, x) in dry.channels.iter_mut().zip(&take.input.channels) {
                dry.iter_mut().skip(late).zip(x).for_each(|(dry, x)| *dry = *x);
            }
        }
        let gap = difference_in(&y, &dry, from..y.frames());
        top = top.max(gap.level);
        if !is_quiet(b, gap) {
            let title = if b.inputs > 0 {
                say!("原音のままにならない", "The dry sound is not left untouched")
            } else {
                say!("Bypass にしても無音にならない", "Bypass does not silence the instrument")
            };
            return Ok(failed(title, gap_text(b, gap, &name), quiet_text(b)));
        }
    }
    Ok(passed(dbfs(top)))
}
