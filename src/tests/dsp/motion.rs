//! Movement and random numbers

use super::*;
use crate::effect::Transport;

const WAVES: [Wave; 7] = [Wave::Sine, Wave::Triangle, Wave::Rise, Wave::Fall, Wave::Square, Wave::Steps, Wave::Drift];

fn sway(part: &mut Lfo, cx: &mut Context, from: i64, count: i64, hz: impl Fn(i64) -> f32) -> Vec<f32> {
    let mut y = Vec::new();
    for n in from..from + count {
        at(cx, n);
        part.run(cx, hz(n));
        y.extend((0..GRID).map(|_| part.next(0)));
    }
    y
}

#[test]
fn lfo_is_the_same_at_the_same_place_in_the_song_from_any_start() {
    for wave in WAVES {
        let mut cx = context(FS);
        let [mut a, mut b] = [0, 1].map(|_| {
            let mut part = Lfo::new(wave);
            part.prepare(&setup(FS));
            part
        });
        let from = 40_000_000; // about 7 hours in
        let far = sway(&mut a, &mut cx, from, 400, |_| 1.7);
        let near = sway(&mut b, &mut cx, from + 100, 300, |_| 1.7);
        assert!(far[100 * GRID..] == near[..], "{wave:?}");
        assert!(far.iter().all(|x| (-1.0..=1.0).contains(x)));
    }
}

#[test]
fn lfo_does_not_jump_with_its_speed_and_settles_on_the_song_position() {
    let mut cx = context(FS);
    let mut part = Lfo::default();
    part.prepare(&setup(FS));
    let hz = |n: i64| if n < 1500 { 1.0 + 5.0 * ((n as f32) * 0.02).sin().abs() } else { 3.0 };
    let y = sway(&mut part, &mut cx, 0, 2000, hz);
    // Movement at up to 6 Hz, and the 50 milliseconds of moving over
    let place = (1..y.len()).max_by(|a, b| (y[*a] - y[a - 1]).abs().total_cmp(&(y[*b] - y[b - 1]).abs())).unwrap();
    println!("the largest jump: cell {}, number {}, from {} to {}", place / GRID, place % GRID, y[place - 1], y[place]);
    let jump = y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(jump < 2.0 * std::f32::consts::PI * 6.0 / 48000.0 + 2.0 / 2400.0 + 1e-4, "{jump}");
    let mut new = Lfo::default();
    new.prepare(&setup(FS));
    let want = sway(&mut new, &mut cx, 1900, 100, hz);
    assert!(y[1900 * GRID..] == want[..]);
}

#[test]
fn lfo_keeps_to_the_beat() {
    let mut cx = context(FS);
    let mut part = Lfo::new(Wave::Rise);
    part.prepare(&setup(FS));
    for n in 0..3000 {
        at(&mut cx, n);
        let beat = 17.0 + n as f64 * GRID as f64 / FS * 140.0 / 60.0;
        cx.transport = Transport { playing: true, tempo: 140.0, beat, ..Transport::default() };
        part.run_beats(&cx, 0.5);
        for i in 0..GRID {
            let want = 2.0 * ((beat + i as f64 / FS * 140.0 / 60.0) / 0.5).fract() - 1.0;
            let far = (f64::from(part.next(0)) - want).abs();
            assert!(far < 1e-4 || far > 1.9999, "{n} {i} {far}");
        }
    }
}

#[test]
fn random_numbers_and_noise_follow_the_song_position_without_bias() {
    let x = noise(11, 480_000);
    for c in 0..2 {
        let mean = x.iter().map(|x| f64::from(x[c])).sum::<f64>() / x.len() as f64;
        assert!(mean.abs() < 0.005 && (rms(x.iter().map(|x| x[c])) - 1.0 / 3.0_f64.sqrt()).abs() < 0.003, "{mean}");
    }
    let both = x.iter().map(|x| f64::from(x[0]) * f64::from(x[1])).sum::<f64>() / x.len() as f64 * 3.0;
    assert!(both.abs() < 0.01, "left and right are different sequences: {both}");
    assert!(noise(12, 64) != noise(11, 64));

    // Pink noise falls by 3 dB per octave
    for rate in [44100.0, 96000.0] {
        const N: usize = 1 << 16;
        let (mut part, mut cx, mut fft) = (Noise::new(3), context(rate), Fft::default());
        part.prepare(&setup(rate));
        fft.prepare(&setup(rate), N);
        let mut power = vec![0.0; N / 2];
        let mut grid = 0;
        let mut level = 0.0;
        for _ in 0..3 {
            let mut re = Vec::new();
            while re.len() < N {
                at(&mut cx, grid);
                part.follow(&cx);
                re.extend((0..GRID).map(|_| part.pink(0)));
                grid += 1;
            }
            level = db(rms(re.iter().copied()));
            let mut im = vec![0.0; N];
            fft.forward(&mut re, &mut im);
            power.iter_mut().zip(re.iter().zip(&im)).for_each(|(p, (r, i))| *p += f64::from(r * r + i * i));
        }
        let band = |hz: f64| {
            let [a, b] = [hz / 2.0_f64.sqrt(), hz * 2.0_f64.sqrt()].map(|hz| (hz * N as f64 / rate) as usize);
            10.0 * power[a..b].iter().sum::<f64>().log10()
        };
        let bands: Vec<f64> = (0..9).map(|i| band(40.0 * 2.0_f64.powi(i))).collect();
        let mean = bands.iter().sum::<f64>() / 9.0;
        println!("pink {rate} Hz: {:?} level {level:.1} dB", bands.iter().map(|x| ((x - mean) * 10.0).round() / 10.0).collect::<Vec<_>>());
        assert!(bands.iter().all(|x| (x - mean).abs() < 1.0));
        assert!((-20.0..-6.0).contains(&level), "{level}");
    }
}

/// In a place without a song position, such as the design of a long sound
#[test]
fn random_numbers_without_a_song() {
    let row = |mut random: Random, c: usize| (0..64).map(|_| random.next(c)).collect::<Vec<_>>();
    let rows = [row(Random::new(1), 0), row(Random::new(1), 1), row(Random::new(2), 0), row(Random::default(), 0), row(Random::default(), 1)];
    for (i, one) in rows.iter().enumerate() {
        assert!(rows[..i].iter().all(|other| other != one), "row {i}");
    }
    let mut used = Random::new(1);
    used.next(0);
    used.reset();
    assert_eq!(row(used, 0), rows[0]);
}
