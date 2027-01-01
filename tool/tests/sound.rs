//! Measuring a finished sound (docs/spec.md 16.1): every fault made on purpose is found where it was put, and good sounds bring up nothing

use crate::listen::{Places, told};
use crate::sound::{Ends, FirstBit, Heard, Side, compare, hear};
use crate::wav::{Wave, read};
use std::f64::consts::TAU;

#[path = "../../tests/wav.rs"]
mod file;
fn write(wave: &Wave, bits: u16) -> Vec<u8> {
    file::bytes(wave.rate, &wave.sound, bits)
}

const RATE: u32 = 48000;

/// Numbers in a fixed order, from −1 to 1
struct Dice(u32);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0 as i32) / f64::from(i32::MAX)
    }
}

/// `seconds` of sound, with `make(time, left or right)` for each sample
fn made(rate: u32, seconds: f64, mut make: impl FnMut(f64, usize) -> f64) -> Wave {
    let count = (f64::from(rate) * seconds) as usize;
    let mut sound = vec![Vec::with_capacity(count), Vec::with_capacity(count)];
    for i in 0..count {
        for (c, channel) in sound.iter_mut().enumerate() {
            channel.push(make(i as f64 / f64::from(rate), c) as f32);
        }
    }
    Wave::new(rate, sound)
}
/// The time since the last start, when something starts every `every` seconds, `late` seconds after the beginning
fn since(t: f64, every: f64, late: f64) -> Option<f64> {
    (t >= late).then(|| (t - late) % every)
}
fn drums(t: f64, c: usize, dice: &mut Dice) -> f64 {
    let kick = since(t, 0.5, 0.0).map_or(0.0, |t| 0.7 * (TAU * (48.0 * t + 4.0 * (1.0 - (-30.0 * t).exp()))).sin() * (-7.0 * t).exp());
    let snare = since(t, 1.0, 0.5).map_or(0.0, |t| (0.3 * dice.roll() + 0.2 * (TAU * 190.0 * t).sin()) * (-18.0 * t).exp());
    let hat = since(t, 0.125, 0.0625).map_or(0.0, |t| 0.12 * dice.roll() * (-70.0 * t).exp() * [1.0, 0.7][c]);
    kick + snare + hat
}
/// A saw with rounded corners: only the overtones up to 6 kHz
fn bass(t: f64) -> f64 {
    let note = [55.0, 65.4, 49.0, 73.4][(t * 2.0) as usize % 4];
    let shape = since(t, 0.5, 0.0).map_or(0.0, |t| (t * 200.0).min(1.0) * (-3.0 * t).exp() * ((0.5 - t) * 100.0).clamp(0.0, 1.0));
    (1..=(6000.0 / note) as usize).map(|k| (TAU * note * k as f64 * t).sin() / k as f64).sum::<f64>() * 0.2 * shape
}
fn chord(t: f64, c: usize) -> f64 {
    let swell = 0.6 + 0.4 * (TAU * 0.21 * t).sin();
    [220.0, 277.2, 329.6, 440.0].iter().map(|hz| (TAU * hz * [1.0, 1.003][c] * t).sin()).sum::<f64>() * 0.1 * swell
}
/// A struck string or bar: it starts at full strength
fn struck(t: f64, c: usize) -> f64 {
    let hz = [660.0, 880.0, 990.0][(t * 4.0) as usize % 3];
    since(t, 0.25, 0.0).map_or(0.0, |s| (1..5).map(|k| (TAU * hz * f64::from(k * k) * s).sin() * (-9.0 * f64::from(k) * s).exp() / f64::from(k)).sum::<f64>() * [0.3, 0.2][c])
}

fn good(name: &str, rate: u32) -> Wave {
    let mut dice = Dice(7);
    made(rate, 6.0, |t, c| match name {
        "drums" => 0.8 * drums(t, c, &mut dice),
        "bass" => bass(t),
        "chord" => chord(t, c),
        "struck" => struck(t, c),
        "band" => 0.45 * drums(t, c, &mut dice) + 0.6 * bass(t) + 0.5 * chord(t, c) + 0.3 * struck(t, c),
        "low" => 0.8 * (TAU * 28.0 * t).sin(),
        "noise" => 0.2 * dice.roll(),
        _ => panic!("{name}"),
    })
}
const GOOD: [&str; 7] = ["drums", "bass", "chord", "struck", "band", "low", "noise"];

/// How many were found: steps, gaps, clips, values that are not numbers
fn counts(heard: &Heard) -> [usize; 4] {
    [heard.steps.len(), heard.gaps.len(), heard.clips.len(), heard.wrong.len()]
}
fn close(a: f64, b: f64, room: f64) {
    assert!((a - b).abs() <= room, "{a} is not {b}");
}

#[test]
fn good_sounds_bring_up_nothing() {
    for name in GOOD {
        for rate in [44100, 48000, 96000] {
            let wave = good(name, rate);
            for format in [None, Some(16), Some(24)] {
                // written and read again, as a file with that many bits
                let wave = format.map_or(wave.clone(), |bits| read(&write(&wave, bits)).unwrap());
                let heard = hear(&wave);
                assert_eq!((counts(&heard), heard.over, heard.edges.count), ([0; 4], 0, 0), "{name} {rate} {format:?} {:?} {:?} {:?}", heard.steps, heard.gaps, heard.clips);
                assert!(heard.dc.iter().all(|dc| dc.abs() < 0.002), "{name} {:?}", heard.dc);
            }
        }
    }
}

/// Places where the sound is loud enough for the fault to matter
fn places(wave: &Wave) -> impl Iterator<Item = usize> + '_ {
    let mut dice = Dice(3);
    let one = move || ((dice.roll() * 0.5 + 0.5) * (wave.len() - 40_000) as f64) as usize + 20_000;
    std::iter::repeat_with(one)
}

#[test]
fn a_step() {
    // The least share that has to be found. The noise of the drums hides many of them, and that is said in the specification
    for (name, share) in [("bass", 0.95), ("chord", 1.0), ("band", 0.4)] {
        let wave = good(name, RATE);
        let (mut tried, mut found) = (0.0, 0.0);
        for at in places(&wave).take(200) {
            // a piece is missing, as after a careless cut
            let mut cut = wave.clone();
            for channel in &mut cut.sound {
                channel.drain(at..at + 331);
            }
            let jump = |c: usize| f64::from(cut.sound[c][at] - cut.sound[c][at - 1]).abs();
            if jump(0).min(jump(1)) < 0.12 {
                continue; // the two ends happen to join
            }
            tried += 1.0;
            let heard = hear(&cut);
            // Whatever is reported is in the right place
            assert!(heard.steps.iter().all(|step| step.at == at && step.side == Side::Both), "{name} {at} {:?}", heard.steps);
            assert_eq!((heard.gaps.len(), heard.clips.len(), heard.edges.count), (0, 0, 0), "{name} {at}");
            found += heard.steps.len() as f64;
        }
        assert!(tried > 20.0 && found >= share * tried, "{name}: {found} of {tried}");
    }
    // Only on the right, and the level of a knob that jumps
    let mut wave = good("chord", RATE);
    let at = (100_000..).find(|&i| wave.sound[1][i].abs() > 0.2).unwrap();
    wave.sound[1][at..].iter_mut().for_each(|x| *x *= 0.4);
    let heard = hear(&wave);
    assert_eq!((counts(&heard), heard.steps[0].at, heard.steps[0].side), ([1, 0, 0, 0], at, Side::Right));
    close(heard.steps[0].size, f64::from(wave.sound[1][at] - wave.sound[1][at - 1]).abs(), 0.02);
    // The sound stops dead
    let mut wave = good("chord", RATE);
    let at = (100_000..).find(|&i| wave.sound[0][i].abs() > 0.1 && wave.sound[1][i].abs() > 0.1).unwrap();
    wave.sound.iter_mut().for_each(|channel| channel[at..].fill(0.0));
    let heard = hear(&wave);
    assert_eq!((counts(&heard), heard.steps[0].at), ([1, 0, 0, 0], at));
    assert_eq!(heard.silences, [(at, wave.len() - at)]);
}

/// 4 times larger than any other within 1.5 ms, and a tenth of the level around it: just inside and just outside of both
#[test]
fn how_large_a_step_has_to_be() {
    let with = |steps: &[(usize, f32)], level: f64| {
        let mut wave = made(RATE, 2.0, |t, _| level * (TAU * 100.0 * t).sin());
        for channel in &mut wave.sound {
            for (at, size) in steps {
                channel[*at..].iter_mut().for_each(|x| *x += size);
            }
        }
        hear(&wave).steps.iter().map(|step| step.at).collect::<Vec<_>>()
    };
    let (at, near, far) = (50_000, 50_060, 50_100);
    assert_eq!(with(&[(at, 0.1), (near, 0.02)], 0.2), [at]);
    assert_eq!(with(&[(at, 0.1), (near, 0.03)], 0.2), [0; 0]);
    assert_eq!(with(&[(at, 0.1), (far, 0.03)], 0.2), [at]); // more than 1.5 ms away
    assert_eq!(with(&[(at, 0.02)], 0.2), [at]);
    assert_eq!(with(&[(at, 0.01)], 0.2), [0; 0]);
    assert_eq!(with(&[(at, 0.0035)], 0.01), [at]);
    assert_eq!(with(&[(at, 0.0028)], 0.01), [0; 0]); // below −50 dBFS
    // Two within 50 ms are two clicks. Three of about the same size repeat, and three that are further apart do not
    assert_eq!(with(&[(at, 0.1), (at + 1000, 0.1)], 0.2), [at, at + 1000]);
    assert_eq!(with(&[(at, 0.1), (at + 1000, 0.1), (at + 2000, 0.1)], 0.2), [0; 0]);
    assert_eq!(with(&[(at, 0.1), (at + 3000, 0.1), (at + 6000, 0.1)], 0.2), [at, at + 3000, at + 6000]);
}

#[test]
fn edges_that_come_back() {
    // A fault at every block is not lost, and neither is it taken for 500 separate clicks
    let mut wave = good("chord", RATE);
    for channel in &mut wave.sound {
        for (i, x) in channel.iter_mut().enumerate() {
            *x += if (i / 512).is_multiple_of(2) { 0.05 } else { -0.05 };
        }
    }
    let heard = hear(&wave);
    assert_eq!(counts(&heard), [0; 4]);
    assert_eq!(heard.edges.every, 512);
    assert!(heard.edges.count > 500, "{}", heard.edges.count);
    // The edges of a plain saw
    let heard = hear(&made(RATE, 4.0, |t, _| (t * 60.0).fract() - 0.5));
    assert_eq!((counts(&heard), heard.edges.every), ([0; 4], 800));
}

#[test]
fn a_gap() {
    for name in ["bass", "chord", "band", "noise"] {
        let wave = good(name, RATE);
        for (at, long) in places(&wave).zip([480, 48, 960, 4800, 24_000, 480]) {
            let at = (at..).find(|&i| wave.sound.iter().all(|x| x[i - 48..i].iter().map(|x| x * x).sum::<f32>() > 48.0 * 0.005)).unwrap();
            let mut broken = wave.clone();
            broken.sound.iter_mut().for_each(|channel| channel[at..at + long].fill(0.0));
            let heard = hear(&broken);
            assert_eq!(counts(&heard), [0, 1, 0, 0], "{name} {at} {long} {:?} {:?}", heard.steps, heard.gaps);
            let gap = &heard.gaps[0];
            assert!(gap.at.abs_diff(at) <= 1 && gap.long.abs_diff(long) <= 2 && gap.side == Side::Both, "{name} {at} {long} {gap:?}");
        }
    }
    let mut wave = good("chord", RATE);
    wave.sound[0][100_000..100_480].fill(0.0);
    assert_eq!(hear(&wave).gaps.iter().map(|gap| gap.side).collect::<Vec<_>>(), [Side::Left]);
    // From 1 second on it is a rest and not a gap. Only that it stops dead is told
    let mut wave = good("chord", RATE);
    let at = (100_000..).find(|&i| wave.sound.iter().all(|x| x[i].abs() > 0.1)).unwrap();
    wave.sound.iter_mut().for_each(|channel| channel[at..at + 48_000].fill(0.0));
    let heard = hear(&wave);
    assert_eq!((heard.steps[0].at, heard.gaps.len(), heard.silences), (at, 0, vec![(at, 48_000)]));
    // A gate that closes once a drum has died away, where the wave passes 0, leaves silence too, and that is as it should be
    let gated = made(RATE, 4.0, |t, _| {
        let t = t % 0.5;
        if t < 0.34 { 0.7 * (-12.0 * t).exp() * (TAU * 200.0 * t).sin() } else { 0.0 }
    });
    assert_eq!(counts(&hear(&gated)), [0; 4]);
}

#[test]
fn clipping() {
    for (name, shares) in [("chord", [0.5, 0.9]), ("band", [0.4, 0.7]), ("low", [0.5, 0.99])] {
        let loud = good(name, RATE);
        let top = loud.sound.iter().flatten().fold(0.0_f32, |top, x| top.max(x.abs()));
        for share in shares {
            let mut wave = loud.clone();
            wave.sound.iter_mut().flatten().for_each(|x| *x = (*x / top / share).clamp(-1.0, 1.0));
            for wave in [&wave, &read(&write(&wave, 16)).unwrap()] {
                let heard = hear(wave);
                assert!(!heard.clips.is_empty() && heard.steps.is_empty() && heard.gaps.is_empty() && heard.over == 0, "{name} {share} {:?}", heard.steps);
                let first = wave.sound.iter().filter_map(|x| x.windows(3).position(|x| x[0].abs() > 0.99 && x[0] == x[1] && x[1] == x[2])).min().unwrap();
                assert_eq!(heard.clips[0].at, first, "{name} {share}");
            }
        }
        // Too loud, but not cut: nothing is flat
        let mut wave = loud;
        wave.sound.iter_mut().flatten().for_each(|x| *x *= 1.5 / top);
        let heard = hear(&wave);
        assert!(heard.clips.is_empty() && heard.over > 0, "{name}");
    }
}

#[test]
fn direct_current() {
    for name in GOOD {
        let mut wave = good(name, RATE);
        wave.sound[1].iter_mut().for_each(|x| *x += 0.01);
        let [left, right] = hear(&wave).dc[..] else { panic!() };
        assert!(left.abs() < 0.002 && (0.004..0.012).contains(&right), "{name} {left} {right}");
    }
    // Up for a second and down for a second: that moves, and is not a constant offset
    assert_eq!(hear(&made(RATE, 6.0, |t, _| 0.5 * (TAU * 0.5 * t).sin())).dc, [0.0, 0.0]);
}

#[test]
fn values_that_are_not_numbers() {
    let mut wave = good("chord", RATE);
    (wave.sound[0][100_000], wave.sound[1][200_000]) = (f32::NAN, f32::INFINITY);
    let heard = hear(&read(&write(&wave, 32)).unwrap());
    assert_eq!(heard.wrong, [(100_000, Side::Left), (200_000, Side::Right)]);
    assert_eq!(counts(&heard), [0, 0, 0, 2]);
}

#[test]
fn levels_and_pitch() {
    // A sine of 1 kHz at −20 dBFS on both sides is −20 LUFS (the rule of BS.1770: −3.01 for one side at 0 dBFS)
    let heard = hear(&made(RATE, 6.0, |t, _| 0.1 * (TAU * 1000.0 * t).sin()));
    close(heard.lufs, -20.0, 0.1);
    close(heard.loudest, -20.0, 0.1);
    close(heard.true_peak, 0.1, 0.0005);
    close(heard.peak, 0.1, 0.0001);
    close(heard.rms, 0.1 / 2.0_f64.sqrt(), 0.0001);
    close(heard.alike, 1.0, 1e-6);
    assert_eq!(heard.octaves.len(), 10);
    for (hz, power) in &heard.octaves {
        let level = 10.0 * power.max(1e-20).log10();
        if *hz == 1000.0 { close(level, -23.0, 0.1) } else { assert!(level < -60.0, "{hz} {level}") }
    }
    // The peak is between the samples
    let heard = hear(&made(RATE, 1.0, |t, _| 0.5 * (TAU * 12000.0 * t + TAU / 8.0).sin()));
    close(heard.peak, 0.3536, 0.001);
    close(heard.true_peak, 0.5, 0.01);
    // and in the middle of the sound, not at its end
    let heard = hear(&made(RATE, 1.0, |t, _| 0.5 * (TAU * 12000.0 * t + TAU / 8.0).sin() * (TAU / 2.0 * t).sin()));
    close(heard.true_peak, 0.5, 0.01);
    // Left and right
    let heard = hear(&made(RATE, 2.0, |t, c| [0.2, -0.1][c] * (TAU * 300.0 * t).sin()));
    close(heard.alike, -1.0, 1e-6);
    close(heard.sides[0] / heard.sides[1], 2.0, 1e-6);
    assert_eq!(heard.parts.len(), 32);
    assert!(hear(&good("noise", RATE)).alike.abs() < 0.02);
    // At every rate that is read
    for rate in [8000, 11025, 22050, 88200, 192_000, 384_000, 768_000] {
        let heard = hear(&made(rate, 4.0, |t, _| 0.1 * (TAU * 200.0 * t).sin()));
        assert_eq!((counts(&heard), heard.edges.count), ([0; 4], 0), "{rate}");
        close(heard.true_peak, 0.1, 0.006); // where the sound stops, the wave between the samples goes a little further
        close(heard.octaves[3].1.log10() * 10.0, -23.0, 0.3);
        close(heard.lufs, -20.9, 0.2);
    }
    // Nothing at all, and shorter than anything it looks at
    let heard = hear(&made(RATE, 3.0, |_, _| 0.0));
    assert_eq!((counts(&heard), heard.lufs, heard.silences), ([0; 4], f64::NEG_INFINITY, vec![(0, 144_000)]));
    for count in 0..12 {
        hear(&Wave::new(RATE, vec![vec![0.5; count]]));
        compare(&Wave::new(RATE, vec![vec![0.5; count]]), &Wave::new(RATE, vec![vec![0.5; 5]]));
    }
}

#[test]
fn two_files() {
    for name in GOOD {
        let wave = good(name, RATE);
        let same = compare(&wave, &wave.clone());
        assert!(same.same && same.shift == Some(0) && same.largest == 0.0 && same.first.is_none(), "{name}");
        for shift in [1_i64, -1, 7, -333, 5000, -16_000] {
            if name == "low" && shift < -6000 {
                continue; // it repeats every 12,000 samples
            }
            let mut late = wave.clone();
            for channel in &mut late.sound {
                if shift > 0 {
                    channel.splice(..0, vec![0.0; shift as usize]);
                } else {
                    channel.drain(..(-shift) as usize);
                }
            }
            let found = compare(&wave, &late);
            assert_eq!((found.shift, found.same), (Some(shift), false), "{name}");
            assert!(found.largest == 0.0, "{name} {shift} {}", found.largest);
        }
    }
    // Quieter by 6 dB, 1 sample late, and with one sample changed
    let wave = good("band", RATE);
    let mut other = wave.clone();
    for channel in &mut other.sound {
        channel.insert(0, 0.0);
        channel.iter_mut().for_each(|x| *x *= 0.5);
    }
    let found = compare(&wave, &other);
    assert_eq!(found.shift, Some(1));
    close(found.louder.unwrap(), -6.02, 0.05);
    let mut other = wave.clone();
    other.sound[1][123_456] += 0.25;
    let found = compare(&wave, &other);
    assert_eq!((found.shift, found.first, found.at, found.side), (Some(0), Some(123_456), 123_456, Side::Right));
    close(found.largest, 0.25, 1e-6);
    other.sound[0][7_000] += 1.0e-4; // the first difference is not the largest one
    let found = compare(&wave, &other);
    assert_eq!((found.first, found.at), (Some(7_000), 123_456));
    // The second one ends before the loudest places of the first
    let swell = made(RATE, 6.0, |t, c| chord(t, c) * t / 6.0);
    let mut short = swell.clone();
    short.sound.iter_mut().for_each(|channel| channel.truncate(70_000));
    let found = compare(&swell, &short);
    assert_eq!((found.shift, found.largest), (Some(0), 0.0));
    // A low sound that swells fits one sample too late at first sight, when it goes on for a moment after the places that are looked at
    let end = (4 * 32_768 + 1500) as f64 / f64::from(RATE);
    let swell = made(RATE, 6.0, |t, _| if t < end { 0.8 * (0.5 * (t - end)).exp() * (TAU * 20.0 * t).sin() } else { 0.0 });
    let mut late = swell.clone();
    late.sound.iter_mut().for_each(|channel| drop(channel.splice(..0, [0.0; 333])));
    let found = compare(&swell, &late);
    assert_eq!((found.shift, found.largest), (Some(333), 0.0));
    // Something else altogether
    let found = compare(&good("chord", RATE), &good("noise", RATE));
    assert!(found.shift.is_none() && found.alike.unwrap() < 0.5, "{:?}", found.alike);
}

/// Both files are compared as they are measured: with 0 for what is not a number
#[test]
fn two_files_with_values_that_are_not_numbers() {
    let wave = good("band", RATE);
    let at = (100_000..).find(|&i| wave.sound[1][i].abs() > 0.2).unwrap();
    let with = |value: f32| {
        let mut other = wave.clone();
        other.sound[1][at] = value;
        other
    };
    let known = compare(&wave, &with(0.0));
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for (found, wrong) in [(compare(&wave, &with(value)), [vec![], vec![(at, Side::Right)]]), (compare(&with(value), &wave), [vec![(at, Side::Right)], vec![]])] {
            assert_eq!((found.same, found.shift, found.first, found.at, found.side), (false, Some(0), Some(at), at, Side::Right));
            assert_eq!((found.largest, found.rms, found.wrong), (known.largest, known.rms, wrong));
            close(found.alike.unwrap(), known.alike.unwrap(), 1e-9);
            close(found.louder.unwrap().abs(), known.louder.unwrap().abs(), 1e-9);
        }
        // The same value at the same place is no difference
        assert!(compare(&with(value), &with(value)).same);
    }
}

/// What each has that the other has not, for every way in which two can lie over each other
#[test]
fn two_files_of_different_lengths() {
    let wave = good("chord", RATE);
    let ends = |before, after| Ends { before, after };
    let cut = |from: usize, to: usize| Wave::new(RATE, wave.sound.iter().map(|x| x[from..to].to_vec()).collect());
    for ([a, b], [c, d], missing, extra) in [
        ([0, 90_000], [0, 90_000], ends(0, 0), ends(0, 0)),
        ([0, 90_000], [0, 60_000], ends(0, 30_000), ends(0, 0)),
        ([0, 60_000], [0, 90_000], ends(0, 0), ends(0, 30_000)),
        ([0, 90_000], [5_000, 90_000], ends(5_000, 0), ends(0, 0)),
        ([5_000, 90_000], [0, 90_000], ends(0, 0), ends(5_000, 0)),
        ([0, 90_000], [5_000, 60_000], ends(5_000, 30_000), ends(0, 0)),
        ([5_000, 60_000], [0, 90_000], ends(0, 0), ends(5_000, 30_000)),
        ([0, 60_000], [5_000, 90_000], ends(5_000, 0), ends(0, 30_000)),
        ([5_000, 90_000], [0, 60_000], ends(0, 30_000), ends(5_000, 0)),
    ] {
        let found = compare(&cut(a, b), &cut(c, d));
        assert_eq!((found.shift, found.largest, found.long), (Some(a as i64 - c as i64), 0.0, [b - a, d - c]), "{a} {b} {c} {d}");
        assert_eq!((found.missing, found.extra, found.both), (missing, extra, b.min(d) - a.max(c)), "{a} {b} {c} {d}");
        assert_eq!(found.same, [a, b] == [c, d]);
    }
}

/// The first sample that is not the same to the last bit. Nothing is moved for it, and what is measured after moving stays as it was
#[test]
fn first_different_bit() {
    let wave = Wave::new(RATE, good("chord", RATE).sound.iter().map(|x| x[..30_000].to_vec()).collect());
    let one = Wave::new(RATE, vec![wave.sound[0].clone()]);
    let bit = |at, side, ended| Some(FirstBit { at, side, ended });
    let changed = |wave: &Wave, places: &[(usize, usize, f32)]| {
        let mut sound = wave.sound.clone();
        places.iter().for_each(|&(side, at, more)| sound[side][at] += more);
        Wave::new(RATE, sound)
    };
    // A difference that nobody hears, with a larger one later. One channel, the other, both
    for (wave, places, wanted) in [
        (&one, &[(0, 4_800, 1e-6)][..], bit(4_800, Side::Left, None)), (&one, &[(0, 29_999, 1e-6), (0, 0, 1e-6)], bit(0, Side::Left, None)),
        (&wave, &[(0, 4_800, 1e-6), (0, 20_000, 0.5)], bit(4_800, Side::Left, None)), (&wave, &[(1, 4_800, 1e-6), (0, 4_801, 0.5)], bit(4_800, Side::Right, None)),
        (&wave, &[(0, 4_800, 1e-6), (1, 4_800, 1e-6)], bit(4_800, Side::Both, None)), (&wave, &[], None),
    ] {
        let other = changed(wave, places);
        for (a, b) in [(wave, &other), (&other, wave)] {
            let found = compare(a, b);
            assert_eq!((found.bit, found.same, found.shift), (wanted, wanted.is_none(), Some(0)), "{places:?}");
            let is_loud = places.iter().any(|place| place.2 > 0.1);
            assert_eq!((found.first.is_some(), found.largest > 0.1), (is_loud, is_loud), "{places:?}");
        }
    }
    // One is longer: where the shorter one ends, and which one that is. Also with nothing in it
    for long in [0, 20_000, 29_999] {
        for (wave, side) in [(&one, Side::Left), (&wave, Side::Both)] {
            let short = Wave::new(RATE, wave.sound.iter().map(|x| x[..long].to_vec()).collect());
            assert_eq!([compare(wave, &short).bit, compare(&short, wave).bit], [bit(long, side, Some(1)), bit(long, side, Some(0))]);
        }
    }
    // One sample later: different from where the sound begins, although it is the same once it is moved back
    let late = Wave::new(RATE, wave.sound.iter().map(|x| [&[0.0], &x[..29_999]].concat()).collect());
    let begins = (0..30_000).find(|&i| wave.sound.iter().zip(&late.sound).any(|(a, b)| a[i].to_bits() != b[i].to_bits())).unwrap();
    let found = compare(&wave, &late);
    assert_eq!((found.bit.unwrap().at, found.bit.unwrap().ended, found.shift, found.largest), (begins, None, Some(1), 0.0));
    // The sign of 0, and values that are not numbers, are bits too
    let with = |value: f32| { let mut all = wave.sound.clone(); all[1][77] = value; Wave::new(RATE, all) };
    for (a, b) in [(0.0, -0.0), (0.0, f32::NAN), (f32::INFINITY, f32::NEG_INFINITY)] {
        let found = compare(&with(a), &with(b));
        assert_eq!((found.bit, found.largest), (bit(77, Side::Right, None), 0.0));
    }
}

/// How the end differs is told in words, unless the first was given silence up to the same length: that says nothing about the sound
#[test]
fn the_end_in_words() {
    let wave = good("chord", RATE);
    let part = |from: usize, to: usize| Wave::new(RATE, wave.sound.iter().map(|x| x[from..to].to_vec()).collect());
    let words = |a: &Wave, b: &Wave, is_filled| told(&compare(a, b), "b.wav", &Places { rate: f64::from(RATE) }, is_filled);
    // both as long as each other, and one of them later
    let (early, late) = (part(5_000, 85_000), part(0, 80_000));
    for (a, b, start, end) in [
        (&early, &late, "b.wav is 5000 samples (104.167 ms) later", "the last 5,000 samples (104.167 ms) of the first file are not in it"),
        (&late, &early, "b.wav is 5000 samples (104.167 ms) earlier", "after the end of the first file it goes on for 5,000 samples (104.167 ms)"),
    ] {
        assert_eq!(words(a, b, false), format!("{start}, and the 75,000 samples that both have are the same; {end}"));
        assert_eq!(words(a, b, true), format!("{start}, and otherwise the same"));
    }
}

/// Every form of file gives the same sound, up to its own steps
#[test]
fn forms_of_wav() {
    let wave = good("band", 44100);
    for (bits, room) in [(16, 1.6e-5), (24, 6.1e-8), (32, 0.0), (64, 0.0)] {
        let back = read(&write(&wave, bits)).unwrap();
        assert_eq!((back.rate, back.len(), back.sound.len()), (44100, wave.len(), 2));
        for (a, b) in wave.sound.iter().flatten().zip(back.sound.iter().flatten()) {
            assert!((a - b).abs() <= room, "{bits}: {a} {b}");
        }
    }
    let data = write(&wave, 24);
    // Cut off while it was being written: what is there is read, and what is not is known
    let part = read(&data[..data.len() / 2]).unwrap();
    assert!(part.len() > wave.len() / 2 - 100 && part.len() < wave.len());
    assert_eq!((part.said, part.rest), (Some(wave.len()), (data.len() / 2 - 44) % 6));
    // A header that does not say how long it is, and one that says there is nothing, which is so
    for (long, there, said) in [(0, wave.len(), None), (u32::MAX, wave.len(), None), (0, 0, Some(0)), (12, 2, Some(2))] {
        let mut data = data[..if there == 0 { 44 } else { data.len() }].to_vec();
        data[40..44].copy_from_slice(&u32::to_le_bytes(long));
        let back = read(&data).unwrap();
        assert_eq!((back.len(), back.said, back.rest), (there, said, 0));
    }
    // Something else in between, and an odd length
    let mut more = data[..12].to_vec();
    more.extend(b"LIST\x05\x00\x00\x00abcde\x00");
    more.extend(&data[12..]);
    assert_eq!(read(&more).unwrap().len(), wave.len());
    // The longer header that many programs write for 24 bits: the kind is further back
    let mut long = data[..16].to_vec();
    long.extend(40_u32.to_le_bytes());
    long.extend(0xfffe_u16.to_le_bytes());
    long.extend(&data[22..36]);
    long.extend(b"\x16\x00\x18\x00\x03\x00\x00\x00\x01\x00\x00\x00\x00\x00\x10\x00\x80\x00\x00\xaa\x00\x38\x9b\x71");
    long.extend(&data[36..]);
    assert_eq!(read(&long).unwrap().sound, read(&data).unwrap().sound);
    for bad in [&b""[..], b"RIFF", b"not a sound at all, just some text", &data[..30]] {
        assert!(read(bad).is_err());
    }
    // 3 channels, 8 bits, and 48,896 kHz
    for (at, value) in [(22, 3), (34, 8), (27, 3)] {
        let mut data = write(&wave, 16);
        data[at] = value;
        assert!(read(&data).is_err(), "{at}");
    }
}
