//! Convolution: the same as multiplying everything as it is, without latency, and without a gap when the sound changes (docs/design.md 7.9)

use super::*;
use crate::dsp::convolution::{FADE, PIECES, Stage, fades, next};

/// A sound that fades away
fn ring(seed: u32, count: usize) -> Vec<f32> {
    noise(seed, count).iter().enumerate().map(|(i, x)| x[0] * (-6.0 * i as f32 / count as f32).exp()).collect()
}
/// Goes through the sound in blocks of the given lengths. `ask` gives the question for each grid cell
fn play(part: &mut Convolution<u32>, x: &[[f32; 2]], blocks: &[usize], ask: impl Fn(usize) -> u32) -> Vec<[f32; 2]> {
    let mut cx = context(FS);
    let (mut y, mut at_block) = (vec![[0.0; 2]; x.len()], blocks.iter().cycle());
    let (mut at, mut left) = (0, 0);
    while at < x.len() {
        if at % GRID == 0 {
            part.ask(&cx, ask(at / GRID));
            super::at(&mut cx, (at / GRID) as i64 + 1);
        }
        if left == 0 {
            left = *at_block.next().unwrap();
        }
        let count = left.min(GRID - at % GRID).min(x.len() - at);
        for c in 0..2 {
            let side: Vec<f32> = x[at..at + count].iter().map(|x| x[c]).collect();
            let mut out = vec![9.0; count];
            part.pass(c, at % GRID, &side, &mut out);
            y[at..at + count].iter_mut().zip(out).for_each(|(y, out)| y[c] = out);
        }
        (at, left) = (at + count, left - count);
    }
    y
}
/// Sample `i` of the sound through the filter, as it is defined
fn exact(h: &[f32], x: &[[f32; 2]], c: usize, i: usize) -> f64 {
    h.iter().take(i + 1).enumerate().map(|(k, h)| f64::from(*h) * f64::from(x[i - k][c])).sum()
}
/// Patient: every answer is there when it is due
fn part(seconds: f64, first: u32, design: impl FnMut(u32) -> Impulse + Send + 'static) -> Convolution<u32> {
    let mut part = Convolution::default();
    part.prepare(&Setup::new(FS, 2, true), seconds, first, design);
    part
}

#[test]
fn convolution_is_the_same_as_multiplying_everything() {
    // around the borders of every piece
    for count in [1, 31, 32, 33, 64, 511, 512, 513, 700, 4095, 4097, 6200, 16384, 16385, 26000] {
        let (left, right) = (ring(1, count), ring(2, count));
        let x = noise(3, 40000);
        let mut part = part(1.0, 0, { let (left, right) = (left.clone(), right.clone()); move |_| Impulse::stereo(left.clone(), right.clone()) });
        let y = play(&mut part, &x, &[64], |_| 0);
        let (mut gap, mut top) = (0.0_f64, 0.0_f64);
        for i in (0..x.len()).step_by(if count > 4000 { 401 } else { 53 }) {
            for (c, h) in [&left, &right].into_iter().enumerate() {
                let want = exact(h, &x, c, i);
                (gap, top) = (gap.max((want - f64::from(y[i][c])).abs()), top.max(want.abs()));
            }
        }
        println!("{count} samples: {:.1} dB", db(gap / top));
        assert!(db(gap / top) < -125.0, "{count} samples: {:.1} dB", db(gap / top));
    }
}

#[test]
fn convolution_does_not_depend_on_the_block_size() {
    let x = noise(3, 30000);
    let design = |n: u32| Impulse::new(ring(n, 9000));
    let ask = |grid: usize| u32::from(grid > 200);
    let once = play(&mut part(0.5, 0, design), &x, &[4096], ask);
    for blocks in [&[1][..], &[7, 480, 33], &[64]] {
        assert!(play(&mut part(0.5, 0, design), &x, blocks, ask) == once, "{blocks:?}");
    }
    // and after reset() it is like new
    let mut used = part(0.5, 0, design);
    play(&mut used, &x[..13333 / GRID * GRID], &[64], |_| 0);
    used.reset();
    assert!(play(&mut used, &x, &[64], ask) == once);
}
/// The host can start anywhere, so the first grid cell can begin in its middle
#[test]
fn convolution_starts_in_the_middle_of_a_grid_cell_like_a_new_one() {
    let from = |part: &mut Convolution<u32>| {
        let (x, mut y) = (vec![0.5; GRID], vec![0.0; 9000]);
        part.pass(0, 7, &x[7..], &mut y[7..GRID]);
        y[GRID..].chunks_mut(GRID).for_each(|y| part.pass(0, 0, &x[..y.len()], y));
        y
    };
    let design = |n: u32| Impulse::new(ring(n, 9000));
    let mut used = part(0.5, 0, design);
    play(&mut used, &noise(3, 13333 / GRID * GRID), &[64], |_| 0);
    used.reset();
    assert!(from(&mut used) == from(&mut part(0.5, 0, design)));
}

/// The fingerprint of a sound that changes, and of the two equalizers. It was the same on Linux x86-64 and Linux ARM64, which computes with other instructions
#[test]
fn convolution_is_the_same_on_every_cpu() {
    let gain = |hz: f64| 1.0 + 3.0 / (1.0 + (hz / 400.0).powi(2));
    let design = move |n: u32| match n {
        0 => Impulse::new(ring(5, 20000)),
        1 => Impulse::even(FS, 8192, gain),
        _ => Impulse::quick(FS, 8192, gain),
    };
    let y = play(&mut part(1.0, 0, design), &noise(3, 160_000), &[64], |grid| (grid / 1500) as u32);
    let mut print = 7_u64;
    for x in y.iter().flatten() {
        // the sign of 0, and extremely small numbers (neither shows in the sound), may differ between CPUs
        let x = if x.abs() < 1e-30 { 0.0 } else { *x };
        print = (print ^ u64::from(x.to_bits())).wrapping_mul(0x0000_0100_0000_01B3);
        print ^= print >> 29;
    }
    assert_eq!(print, 0xe0ed_0744_047c_3837, "{print:#018x}");
}

#[test]
fn convolution_goes_over_to_a_new_sound() {
    let sounds = [ring(5, 26000), ring(6, 26000), ring(7, 3000)];
    let x = noise(3, 160_000);
    let mut part = part(1.0, 0, { let sounds = sounds.clone(); move |n| Impulse::new(sounds[n as usize].clone()) });
    // Every answer arrives after 20 ms. 2 is asked for while the change to 1 is going on, so it has to wait until that is over
    let turn = 30 * GRID;
    let y = play(&mut part, &x, &[64], |grid| match grid { 0..1000 => 0, 1000..1100 => 1, _ => 2 });
    let level = db(rms(y.iter().map(|y| y[0])));
    let same = |n: usize, i: usize| db(exact(&sounds[n], &x, 0, i) - f64::from(y[i][0])) - level;
    for i in (0..1000 * GRID + turn).step_by(997) {
        assert!(same(0, i) < -120.0, "before the change, {i}: {:.1} dB", same(0, i));
    }
    // A piece waits for its stretch to end, is warm for one, computes the next one, and goes over
    let longest = PIECES.map(|(_, size)| 3 * size + usize::from(fades(size)) * size).into_iter().max().unwrap();
    let last = 1000 * GRID + turn + 2 * (longest + 8192);
    for i in (last..x.len()).step_by(997) {
        assert!(same(2, i) < -120.0, "after both changes, {i}: {:.1} dB", same(2, i));
    }
}

#[test]
fn convolution_changes_without_a_step() {
    // The second sound is the first one, upside down. A straight way from 1 to −1 over FADE samples has a slope of 2 / FADE, so it bends by that much at its ends.
    // No piece has more than half of the whole sound, which leaves 1 / FADE. A jump of 1/500 of the whole sound would bend it more than that
    let sound = |sign: f32| (0..20000).map(|i| sign * (-(i as f32) / 6000.0).exp() / 6000.0).collect::<Vec<f32>>();
    let x: Vec<[f32; 2]> = sine(50.0, FS, 120_000).iter().map(|x| [*x, 1.0]).collect();
    let y = play(&mut part(1.0, 0, move |n| Impulse::new(sound(1.0 - 2.0 * n as f32))), &x, &[64], |grid| u32::from(grid >= 1500));
    let bend = |range: std::ops::Range<usize>, c: usize| range.map(|i| (y[i + 1][c] - 2.0 * y[i][c] + y[i - 1][c]).abs()).fold(0.0, f32::max);
    for c in 0..2 {
        let (calm, change) = (bend(40000..48000, c), bend(48000..110_000, c));
        println!("channel {c}: the largest bend {calm:.2e} before, {change:.2e} during the change");
        assert!(change < calm + 1.0 / FADE as f32, "channel {c}: {calm:.2e} before, {change:.2e} during");
    }
    assert!((y[119_000][1] + y[47000][1]).abs() < 1e-3, "upside down in the end");
}

#[test]
fn convolution_what_the_stages_promise() {
    for (_, size) in [(0, GRID)].into_iter().chain(PIECES) {
        let all = fades(size);
        assert!(usize::from(all) * size >= FADE);
        // a change always ends, and passes through every stage in this order
        let mut stage = Stage::Old;
        let mut seen = vec![stage];
        while stage != Stage::New {
            stage = next(stage, true, all);
            seen.push(stage);
            assert!(seen.len() < 40);
        }
        let mut want = vec![Stage::Old, Stage::Warm];
        want.extend((1..=all).rev().map(Stage::Fade));
        want.push(Stage::New);
        assert_eq!(seen, want);
        // nothing moves on by itself, and the end of a change leads back to the start
        assert_eq!((next(Stage::Old, false, all), next(Stage::New, true, all), next(Stage::New, false, all)), (Stage::Old, Stage::New, Stage::Old));
    }
}

#[test]
fn equalizers_follow_their_curve() {
    // +12 dB at 1 kHz, −24 dB from 6 kHz up
    let gain = |hz: f64| 10.0_f64.powf((12.0 * (-((hz / 1000.0).max(1e-3).log2() * 1.5).powi(2)).exp() - 24.0 / (1.0 + (-(hz / 6000.0).max(1e-3).log2() * 6.0).exp())) / 20.0);
    for rate in [44100.0, 96000.0] {
        let (even, quick) = (Impulse::even(rate, 4096, gain), Impulse::quick(rate, 4096, gain));
        assert_eq!((even.latency(), quick.latency(), even.len(), quick.len()), (2048, 0, 4096, 4096));
        for (name, impulse) in [("even", even), ("quick", quick)] {
            let mut part = Convolution::<u32>::default();
            part.prepare(&Setup::new(rate, 2, true), 0.1, 0, { let impulse = impulse.clone(); move |_| impulse.clone() });
            assert_eq!(part.latency(), impulse.latency());
            let mut x = vec![[0.0; 2]; 8192];
            x[0] = [1.0; 2];
            let y: Vec<f32> = play(&mut part, &x, &[64], |_| 0).iter().map(|y| y[0]).collect();
            for hz in [40.0, 200.0, 700.0, 1000.0, 3000.0, 6000.0, 12000.0, 18000.0] {
                let (mut re, mut im) = (0.0, 0.0);
                for (i, y) in y.iter().enumerate() {
                    let (sin, cos) = (2.0 * PI * hz / rate * i as f64).sin_cos();
                    (re, im) = (re + f64::from(*y) * cos, im - f64::from(*y) * sin);
                }
                let gap = db(re.hypot(im)) - db(gain(hz));
                assert!(gap.abs() < 0.05, "{name}, {rate} Hz: {gap:.3} dB off at {hz} Hz");
            }
            if name == "even" {
                assert!((1..2048).all(|k| (y[2048 - k] - y[2048 + k]).abs() < 1e-6), "both sides are alike");
            } else {
                let strength = |y: &[f32]| y.iter().map(|y| f64::from(*y).powi(2)).sum::<f64>();
                let first = strength(&y[..256]) / strength(&y);
                assert!(first > 0.99, "nearly all of it comes within 256 samples: {first:.3}");
            }
        }
    }
}

/// Compares the time with that of doing the same work in other ways. Run it by itself: `cargo test --release --lib convolution_speed -- --ignored --nocapture`
#[test]
#[ignore = "measures time"]
fn convolution_speed() {
    for (seconds, count) in [(0.0107, 512), (0.0854, 4096), (0.3414, 16384), (1.0, 48000), (5.0, 240_000)] {
        let sound = ring(1, count);
        let mut part = part(seconds, 0, move |_| Impulse::new(sound.clone()));
        let x: Vec<f32> = noise(3, GRID).iter().map(|x| x[0]).collect();
        let mut y = vec![0.0; GRID];
        // the time of every grid cell, over 20 times the longest stretch
        let mut cells = vec![f64::INFINITY; 20 * 8192 / GRID];
        for _ in 0..6 {
            part.reset();
            (0..count.next_multiple_of(8192) / GRID).for_each(|_| part.pass(0, 0, &x, &mut y));
            for cell in &mut cells {
                let began = std::time::Instant::now();
                part.pass(0, 0, std::hint::black_box(&x), &mut y);
                std::hint::black_box(&y);
                *cell = cell.min(began.elapsed().as_secs_f64() * 1e9);
            }
        }
        // and of 5 seconds in one go, the best of 5
        let whole = (0..5).map(|_| {
            let began = std::time::Instant::now();
            for _ in 0..240_000 / GRID {
                part.pass(0, 0, std::hint::black_box(&x), &mut y);
                std::hint::black_box(&y);
            }
            began.elapsed().as_secs_f64() * 1e9 / 240_000.0
        }).fold(f64::INFINITY, f64::min);
        let mean = cells.iter().sum::<f64>() / cells.len() as f64;
        cells.sort_by(f64::total_cmp);
        println!("{count} samples: {whole:.1} ns for each sample. Cell by cell {:.1} ns, the heaviest grid cell {:.2} times the mean, 99 % below {:.2}", mean / GRID as f64, cells[cells.len() - 1] / mean, cells[cells.len() * 99 / 100] / mean);
    }
}

/// The heaviest block of every length, with one long sound and while it goes over to another. Both sides. Run it by itself: `cargo test --release --lib convolution_blocks -- --ignored --nocapture`
#[test]
#[ignore = "measures the time"]
fn convolution_blocks() {
    const ROUND: usize = 65_536; // 8 of the longest stretches. A change is over long before that
    const ROUNDS: usize = 12;
    for count in [4096, 48_000, 240_000] {
        let sounds = [1, 2].map(|seed| ring(seed, count));
        let mut part = Convolution::default();
        part.prepare(&Setup::new(FS, 2, false), count as f64 / FS, 0_u32, move |n| Impulse::new(sounds[n as usize % 2].clone()));
        let sides = [3, 4].map(|seed| noise(seed, ROUND).iter().map(|x| x[0]).collect::<Vec<f32>>());
        let (mut cx, mut cell, mut out) = (context(FS), 0, vec![0.0; GRID]);
        for size in [32, 64, 128, 256, 512, 1024, 2048] {
            let found = [false, true].map(|changes| {
                // The same block of every round does the same work. The shortest of its times is that of the work, the longest has whatever else the computer did
                let (mut blocks, mut longest) = (vec![f64::INFINITY; ROUND / size], 0.0_f64);
                let mut went = 0;
                for round in 0..ROUNDS {
                    for (block, least) in blocks.iter_mut().enumerate() {
                        let mut time = 0.0;
                        for at in (block * size..(block + 1) * size).step_by(GRID) {
                            let began = std::time::Instant::now();
                            went += usize::from(part.ask(&cx, if changes { round as u32 % 2 } else { 0 }));
                            for (c, x) in sides.iter().enumerate() {
                                part.pass(c, 0, std::hint::black_box(&x[at..at + GRID]), &mut out);
                                std::hint::black_box(&out);
                            }
                            time += began.elapsed().as_secs_f64() * 1e6;
                            cell += 1;
                            super::at(&mut cx, cell);
                            if at == 0 {
                                std::thread::sleep(std::time::Duration::from_millis(60)); // the new sound is designed in the background
                            }
                        }
                        // The first two rounds are for warming up, and for the change back to the first sound
                        if round >= 2 {
                            (*least, longest) = (least.min(time), longest.max(time));
                        }
                    }
                }
                assert!(if changes { went >= ROUNDS - 1 } else { went <= 1 }, "{went}");
                let room = size as f64 / FS * 1e6;
                let (heaviest, mean) = (blocks.iter().copied().fold(0.0, f64::max), blocks.iter().sum::<f64>() / blocks.len() as f64);
                format!("mean {mean:7.2} µs, heaviest {heaviest:7.2} µs ({:.2} % of its time), longest seen {longest:7.1} µs", 100.0 * heaviest / room)
            });
            println!("{count} samples, blocks of {size:4}: {}\n{:>33}: {}", found[0], "while it changes", found[1]);
        }
    }
}

/// A room that was recorded at one rate sounds the same at every other
#[test]
fn a_recording_at_another_rate_sounds_the_same() {
    let strength = |sound: &[f32], rate: f64, hz: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, x) in sound.iter().enumerate() {
            let (sin, cos) = (2.0 * PI * (hz / rate * i as f64).fract()).sin_cos();
            (re, im) = (re + f64::from(*x) * cos, im + f64::from(*x) * sin);
        }
        (re, im)
    };
    // it begins softly, because what begins at once has no exact answer
    let sound: Vec<f32> = ring(8, 6000).iter().enumerate().map(|(i, x)| x * (i as f32 / 200.0).min(1.0)).collect();
    for (from, to) in [(48000.0, 44100.0), (44100.0, 48000.0), (48000.0, 192_000.0), (192_000.0, 44100.0), (96000.0, 88200.0)] {
        let new = Impulse::new(sound.clone()).resample(from, to);
        assert!((new.len() as f64 - 6000.0 * to / from).abs() <= 1.0);
        let mut x = vec![[0.0; 2]; new.len().next_multiple_of(GRID)];
        x[0] = [1.0; 2];
        let after: Vec<f32> = play(&mut part(1.0, 0, move |_| new.clone()), &x, &[64], |_| 0).iter().map(|y| y[0]).collect();
        for hz in [50.0, 440.0, 3000.0, 9000.0, 16000.0, 19000.0] {
            let (a, b) = (strength(&sound, from, hz), strength(&after, to, hz));
            let gap = db((a.0 - b.0).hypot(a.1 - b.1)) - db(a.0.hypot(a.1));
            assert!(gap < -53.0, "{from} to {to}, {hz} Hz: {gap:.1} dB"); // 0.02 dB, as docs/parts.md says
        }
    }
    let same = Impulse::stereo(sound.clone(), sound.clone());
    assert_eq!(same.clone().resample(48000.0, 48000.0), same);
    assert_eq!(Impulse::even(48000.0, 4096, |_| 1.0).resample(48000.0, 96000.0).latency(), 4096);
    // what cannot be is left as it is
    assert_eq!(same.clone().resample(0.0, 48000.0), same);
    assert_eq!(same.clone().resample(48000.0, f64::NAN), same);
}
