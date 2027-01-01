//! What the templates for a compressor, an EQ and a de-esser do to the sound, seen from outside. They are what other products start from.
//! The products themselves are made in tests/guide.rs

use crate::host;
use crate::scene::Scene;
use crate::wav;
use std::f64::consts::PI;
use std::fs;

const PLUGIN: &str = "build/Worn Blade.clap";
type Sound = Vec<Vec<f32>>;

/// What comes out of the product. `side` is what is connected to the side-chain
fn through(product: &Scene, rate: u32, input: &Sound, side: Option<&Sound>, set: &[&str]) -> Sound {
    let scene = Scene::new();
    let put = |name: &str, sound: &Sound| {
        scene.put(name, wav::bytes(rate, sound, 32));
        scene.path(name).to_str().unwrap().to_string()
    };
    let (kept, input) = (scene.path("kept").to_str().unwrap().to_string(), put("in.wav", input));
    let side = side.map(|side| put("key.wav", side));
    let mut words = vec!["repeat", &kept, "--record", "--input", &input];
    words.extend(side.iter().flat_map(|side| ["--side", side]));
    words.extend(set.iter().flat_map(|set| ["--set", set]));
    product.json(&words, 0);
    let data = fs::read(scene.path("kept/output.wav")).unwrap();
    let start = data.windows(4).position(|four| four == b"data").unwrap() + 8; // 2 channels of 32 bits floating point
    let all: Vec<f32> = data[start..].as_chunks::<4>().0.iter().map(|x| f32::from_le_bytes(*x)).collect();
    (0..2).map(|c| all.iter().skip(c).step_by(2).copied().collect()).collect()
}
fn sine(rate: u32, hz: f64, level: f32, count: usize) -> Vec<f32> {
    (0..count).map(|i| (2.0 * PI * (hz / f64::from(rate) * i as f64).fract()).sin() as f32 * level).collect()
}
fn both(x: Vec<f32>) -> Sound {
    vec![x.clone(), x]
}
/// How loud this part is, in dB
fn level(x: &[f32]) -> f64 {
    10.0 * (x.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / x.len() as f64).log10()
}
/// By how much this part of the sound was turned down (dB)
fn cut(from: &[f32], to: &[f32], part: std::ops::Range<usize>) -> f64 {
    level(&from[part.clone()]) - level(&to[part])
}

/// With nothing at the side-chain or silence on it, it leaves the sound alone. A key that comes later turns the sound down from there on, and is never heard itself
pub fn compressor(product: &Scene) {
    let (rate, long, late) = (48000, 24000, 12000);
    // the right side is half as loud, and is turned down by just as much
    let input = vec![sine(rate, 440.0, 0.5, long), sine(rate, 440.0, 0.25, long)];
    let set = ["key=Sidechain", "threshold=-30", "ratio=8", "attack=1"];
    let absent = through(product, rate, &input, None, &set);
    let silent = through(product, rate, &input, Some(&both(vec![0.0; long])), &set);
    assert!(absent == silent, "nothing and silence are the same to this product");
    for (x, y) in input.iter().zip(&silent) {
        assert!(x.iter().zip(y).all(|(x, y)| (x - y).abs() < 1e-6));
    }

    let key: Sound = both((0..long).map(|i| if i < late { 0.0 } else { sine(rate, 3000.0, 0.9, 1000)[i % 16] }).collect());
    let pulse = through(product, rate, &input, Some(&key), &set);
    for c in 0..2 {
        assert!(pulse[c][..late] == silent[c][..late], "nothing happens before the key");
        let down = cut(&input[c], &pulse[c], late + 4800..long);
        assert!((15.0..30.0).contains(&down), "{down}");
    }
    assert!(pulse[0].iter().zip(&pulse[1]).all(|(l, r)| (l * 0.5 - r).abs() < 1e-6), "the two sides move together");
    let nothing = through(product, rate, &both(vec![0.0; long]), Some(&key), &set);
    assert!(nothing.iter().flatten().all(|x| *x == 0.0), "the key is not heard");

    host::plays(product, PLUGIN, &["--set", "threshold=-30", "--set", "ratio=8", "--set", "makeup=6"]);
}

/// As it comes, it changes nothing. Each band does what its knobs say at every rate, on each side alone, and at the ends of the knobs it stays finite and dies away
pub fn eq(product: &Scene) {
    let bands = ["low.gain=6", "low.hz=100", "lowmid.gain=-9", "lowmid.hz=700", "lowmid.q=2", "highmid.gain=12", "highmid.hz=3000", "highmid.q=1", "high.gain=-6", "high.hz=12000"];
    for rate in [44100, 48000, 96000] {
        let mut click = vec![vec![0.0; rate as usize / 2]; 2];
        click[0][0] = 1.0;
        let plain = through(product, rate, &click, None, &["cut=10"]);
        let out = through(product, rate, &click, None, &bands);
        assert!(out[1].iter().chain(&plain[1]).all(|x| *x == 0.0), "the other side stays silent");
        for (hz, want) in [(700.0, -9.0), (3000.0, 12.0)] {
            assert!(gain_at(&plain[0], rate, hz).abs() < 0.01, "{rate} {hz}");
            let gain = gain_at(&out[0], rate, hz);
            assert!((gain - want).abs() < 1.0, "{rate} Hz, {hz} Hz: {gain}"); // the neighbours reach over a little
        }
        for (hz, want) in [(30.0, 6.0), (19000.0, -6.0)] {
            let gain = gain_at(&out[0], rate, hz);
            assert!((gain - want).abs() < 1.5, "{rate} Hz, {hz} Hz: {gain}");
        }
    }
    for end in [["15", "500", "100", "0.3", "600", "0.3", "2000"], ["15", "30", "2000", "10", "10000", "10", "18000"]] {
        let [gain, low, low_mid, low_q, high_mid, high_q, high] = end;
        let set = [
            format!("low.gain={gain}"), format!("lowmid.gain={gain}"), format!("highmid.gain={gain}"), format!("high.gain={gain}"), format!("low.hz={low}"),
            format!("lowmid.hz={low_mid}"), format!("lowmid.q={low_q}"), format!("highmid.hz={high_mid}"), format!("highmid.q={high_q}"), format!("high.hz={high}"),
        ];
        let mut click = both(vec![0.0; 48000]);
        click[0][0] = 1.0;
        let out = through(product, 48000, &click, None, &set.each_ref().map(String::as_str));
        assert!(out.iter().flatten().all(|x| x.is_finite()));
        assert!(out[0][47000..].iter().all(|x| x.abs() < 1e-5), "it dies away");
    }
    host::plays(product, PLUGIN, &bands.map(|set| ["--set", set]).concat());
}
fn gain_at(y: &[f32], rate: u32, hz: f64) -> f64 {
    let (re, im) = y.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, y)| {
        let (sin, cos) = (2.0 * PI * (hz / f64::from(rate) * i as f64).fract()).sin_cos();
        (re + f64::from(*y) * cos, im - f64::from(*y) * sin)
    });
    20.0 * re.hypot(im).log10()
}

/// A burst where the harsh sounds are is turned down, and one as loud below hardly at all. Both sides move together
pub fn deesser(product: &Scene) {
    let rate = 48000;
    let burst = |hz: f64| {
        let x: Vec<f32> = (0..24000).map(|i| if (6000..15000).contains(&i) { 1.0 } else { 0.0 }).zip(sine(rate, hz, 0.5, 24000)).map(|(on, x): (f32, f32)| on * x).collect();
        vec![x.clone(), x.iter().map(|x| x * 0.5).collect()]
    };
    let (harsh, low) = (burst(9000.0), burst(1000.0));
    let [down, beside] = [&harsh, &low].map(|input| {
        let out = through(product, rate, input, None, &["hz=6000", "threshold=-32"]);
        let [l, r] = [0, 1].map(|c| cut(&input[c], &out[c], 9000..15000));
        assert!((l - r).abs() < 0.01, "{l} {r}");
        l
    });
    assert!(down > 10.0 && beside < 1.0, "{down} {beside}");
    for hz in ["2000", "12000"] {
        let out = through(product, rate, &harsh, None, &[&format!("hz={hz}"), "threshold=-60", "amount=10"]);
        assert!(out.iter().flatten().all(|x| x.is_finite() && x.abs() < 1.0), "{hz}");
    }
    host::plays(product, PLUGIN, &["--set", "threshold=-50", "--set", "hz=4000"]);
}
