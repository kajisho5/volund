//! volund listen (docs/spec.md 16.1). How each fault is found is tested in tool/tests/sound.rs, and what is measured of a product in tool/tests/probe.rs

use crate::scene::Scene;
use crate::temper::{product, sample};
use crate::value::Value;
use crate::{has_japanese, only, summary, text, wav};
use std::f64::consts::TAU;
use std::fs;
use std::time::{Duration, Instant};

const RATE: u32 = 48000;

/// Two notes, slightly different on the two sides, for `seconds`
fn notes(seconds: f64) -> Vec<Vec<f32>> {
    let one = |t: f64, side: f64| 0.2 * (TAU * 220.0 * side * t).sin() + 0.15 * (TAU * 331.0 * t).sin();
    let count = (seconds * f64::from(RATE)) as usize;
    [1.0, 1.002].map(|side| (0..count).map(|i| one(i as f64 / f64::from(RATE), side) as f32).collect()).into()
}
fn at(list: &Value, i: usize, key: &str) -> i64 {
    list.at("list").list()[i].at(key).whole().unwrap()
}
fn count(data: &Value, key: &str) -> i64 {
    data.at(key).at("count").whole().unwrap()
}

/// In a folder without a project, with a name that is not in English
#[test]
fn a_finished_sound() {
    let scene = Scene::new();
    scene.put("音 1.wav", wav::bytes(RATE, &notes(4.0), 24));
    let said = scene.json(&["listen", "--file", "音 1.wav"], 0);
    assert_eq!(summary(&said), "no sudden steps, gaps, clipping or DC");
    let file = said.at("file");
    assert_eq!((text(file, "path"), text(file, "format")), ("音 1.wav", "24-bit"));
    assert_eq!(["rate", "channels", "samples"].map(|key| file.at(key).whole()), [Some(48000), Some(2), Some(192_000)]);
    assert_eq!(file.at("seconds").number(), Some(4.0));
    assert!((said.at("level").at("rms_dbfs").number().unwrap() + 15.05).abs() < 0.1);
    for key in ["steps", "edges", "gaps", "silences", "clips", "not_numbers"] {
        assert_eq!(count(&said, key), 0, "{key}");
    }
    assert_eq!((said.at("parts").list().len(), said.at("octaves_db").list().len(), said.at("dc").list().len()), (32, 10, 2));
    let image = text(said.at("files"), "image");
    assert_eq!(image, "build/listen/音 1.png");
    let image = fs::read(scene.path(image)).unwrap();
    assert_eq!(image[..8], *b"\x89PNG\r\n\x1a\n");
    // The same again, and nothing that depends on the clock or on what was there before
    scene.json(&["listen", "--file", "音 1.wav", "--out", "絵"], 0);
    assert!(fs::read(scene.path("絵/音 1.png")).unwrap() == image);
}

#[test]
fn every_fault_with_its_place() {
    let mut sound = notes(6.0);
    for channel in &mut sound {
        channel[50_000..50_480].fill(0.0);
        channel.drain(100_000..100_100);
        channel[240_000..].fill(0.0);
    }
    let top = sound[0][150_000..152_000].iter().fold(0.0_f32, |top, x| top.max(x.abs()));
    sound[0][150_000..152_000].iter_mut().for_each(|x| *x = (*x * 1.6 / top).clamp(-1.0, 1.0));
    sound[1].iter_mut().for_each(|x| *x += 0.02);
    sound[1][200_000] = f32::NAN;
    let scene = Scene::new();
    scene.put("bad.wav", wav::bytes(RATE, &sound, 32));
    let said = scene.json(&["listen", "--file", "bad.wav"], 0);
    assert!(said.at("steps").at("list").list().iter().any(|step| step.at("at_sample").whole() == Some(100_000) && text(step, "channel") == "both"), "{}", said.at("steps").pretty());
    // on the right it is not silent: the DC is still there
    assert_eq!((count(&said, "gaps"), at(said.at("gaps"), 0, "at_sample"), at(said.at("gaps"), 0, "samples")), (1, 50_000, 480));
    assert_eq!((text(&said.at("gaps").at("list").list()[0], "channel"), said.at("gaps").at("list").list()[0].at("ms").number()), ("left", Some(10.0)));
    assert!((150_000..152_000).contains(&at(said.at("clips"), 0, "at_sample")));
    assert_eq!(text(&said.at("clips").at("list").list()[0], "channel"), "left");
    assert_eq!((count(&said, "not_numbers"), at(said.at("not_numbers"), 0, "at_sample")), (1, 200_000));
    assert!((said.at("dc").list()[1].number().unwrap() - 0.02).abs() < 0.002);
    for word in ["sudden steps: ", "gaps: 1", "places cut flat: ", "values that are not numbers: 1", "channels with DC: 1"] {
        assert!(summary(&said).contains(word), "{}", summary(&said));
    }
    // For people, in both languages, with the same places
    for lang in ["en", "ja"] {
        let said = scene.run(&["listen", "--file", "bad.wav", "--lang", lang]);
        assert_eq!((said.code, has_japanese(&said.out)), (Some(0), lang == "ja"), "{}", said.out);
        for place in ["100,000", "50,000", "200,000", "LUFS", "bad.wav"] {
            assert!(said.out.contains(place), "{place}\n{}", said.out);
        }
    }
}

#[test]
fn against_another_file() {
    let scene = Scene::new();
    let sound = notes(4.0);
    let mut late = sound.clone();
    late.iter_mut().for_each(|channel| channel.splice(..0, [0.0; 3]).for_each(drop));
    scene.put("a.wav", wav::bytes(RATE, &sound, 16));
    scene.put("late.wav", wav::bytes(RATE, &late, 16));
    scene.put("mono.wav", wav::bytes(RATE, &sound[..1], 16));
    let said = scene.json(&["listen", "--file", "a.wav", "--compare", "a.wav"], 0);
    assert_eq!((said.at("difference").at("same").flag(), said.at("difference").at("largest_dbfs")), (Some(true), &Value::Null));
    assert!(summary(&said).ends_with("a.wav is the same in every sample"), "{}", summary(&said));
    let said = scene.json(&["listen", "--file", "a.wav", "--compare", "late.wav"], 0);
    let difference = said.at("difference");
    assert_eq!((difference.at("same").flag(), difference.at("shift_samples").whole(), difference.at("largest_dbfs")), (Some(false), Some(3), &Value::Null));
    assert!(summary(&said).contains("late.wav is 3 samples (0.062 ms) later, and otherwise the same"), "{}", summary(&said));
    let said = scene.json(&["listen", "--file", "a.wav", "--compare", "mono.wav"], 2);
    assert!(text(only(&said), "found").contains("1 channel") && text(only(&said), "expected").contains("2 channel"));
}

#[test]
fn what_cannot_be_measured() {
    let scene = Scene::new();
    scene.put("text.wav", "not a sound");
    let good = wav::bytes(RATE, &notes(0.5), 16);
    let changed = |at: usize, value: u8| {
        let mut data = good.clone();
        data[at] = value;
        data
    };
    scene.put("six.wav", changed(22, 6));
    scene.put("eight.wav", changed(34, 8));
    for (file, why) in [("none.wav", ""), ("text.wav", "cannot be read as WAV"), ("six.wav", "6 channels"), ("eight.wav", "8 bits")] {
        let said = scene.json(&["listen", "--file", file], 2);
        assert!(summary(&said).contains(file) && text(only(&said), "why").contains(why), "{}", said.pretty());
    }
    // Nothing in it, or nearly nothing
    for count in [0, 1, 5] {
        scene.put("short.wav", wav::bytes(RATE, &[vec![0.5; count]], 16));
        assert_eq!(scene.json(&["listen", "--file", "short.wav", "--compare", "short.wav"], 0).at("file").at("samples").whole(), Some(count as i64));
    }
}

/// 3 minutes in stereo in 5 seconds (docs/spec.md 16.1). This is the program without optimisation, on a computer that does other things as well: so there is a lot of room here
#[test]
fn a_whole_song_takes_seconds() {
    let scene = Scene::new();
    let sound = notes(180.0);
    scene.put("song.wav", wav::bytes(RATE, &sound, 24));
    let start = Instant::now();
    scene.json(&["listen", "--file", "song.wav"], 0);
    assert!(start.elapsed() < Duration::from_secs(120), "{:?}", start.elapsed());
}

// ---- The sound of the product ----

fn number(data: &Value, keys: &[&str]) -> f64 {
    let found = keys.iter().fold(data, |data, key| data.at(key));
    found.number().unwrap_or_else(|| panic!("{keys:?} in {}", data.pretty()))
}
#[track_caller]
fn near(found: f64, wanted: f64, by: f64) {
    assert!((found - wanted).abs() <= by, "{found} and not {wanted}");
}

/// The sample "known" is a gain, and comes later by Size
#[test]
fn a_product_whose_sound_is_known() {
    let scene = product("known");
    let said = scene.json(&["listen", "--set", "drive=-6", "size=2"], 0);
    let settings = said.at("settings");
    assert_eq!(["drive", "size", "shape", "volund.mix"].map(|id| text(settings, id)), ["-6.0 dB", "2.00 ms", "Soft", "100%"]);
    assert_eq!(summary(&said), "−6.0 dB at 1 kHz, no distortion");
    near(number(&said, &["level", "in_lufs"]), -18.0, 0.0);
    near(number(&said, &["level", "out_lufs"]), -24.0, 0.01);
    near(number(&said, &["sine_1k_-18", "out_dbfs"]), -24.0, 0.0);
    near(number(&said, &["sine_1k_-6", "out_dbfs"]), -12.0, 0.0);
    let Value::Table(response) = said.at("response_db") else { panic!() };
    assert!(response.items.len() == 31 && response.items.iter().all(|one| one.value.number() == Some(-6.0)), "{}", said.pretty());
    assert_eq!([said.at("alias_db"), said.at("intermod_db"), said.at("noise_dbfs")], [&Value::Null; 3]);
    let late = Some(96); // 2 ms
    assert_eq!((said.at("latency_samples").whole(), said.at("pulse").at("first_sample").whole(), said.at("pulse").at("largest_sample").whole()), (late, late, late));
    near(number(&said, &["swing", "loud_db"]), -6.0, 0.0);
    // Nothing that is only there for the images, and those are there
    assert!(!said.pretty().contains("spectrum\": [") && said.at("curve") == &Value::Null);
    for file in ["spectrum", "response"] {
        let image = fs::read(scene.path(text(said.at("files"), file))).unwrap();
        assert_eq!(image[..8], *b"\x89PNG\r\n\x1a\n");
    }
    // The same again
    assert_eq!(scene.json(&["listen", "--set", "drive=-6", "size=2"], 0).pretty(), said.pretty());
}

/// With Hard it is cut flat at 0.25
#[test]
fn a_product_that_distorts() {
    let scene = product("known");
    let said = scene.json(&["listen", "--set", "shape=Hard"], 0);
    assert_eq!(said.at("sine_1k_-18").at("thd_percent").number(), Some(0.0)); // 0.126 passes
    let size = 10.0_f64.powf(-6.0 / 20.0);
    let part = |k: f64| (0..48).map(|i| f64::from(i) * TAU / 48.0).map(|x| (size * x.sin()).clamp(-0.25, 0.25) * (k * x).sin()).sum::<f64>() / 24.0;
    near(number(&said, &["sine_1k_-6", "out_dbfs"]), 20.0 * part(1.0).log10(), 0.01);
    near(number(&said, &["sine_1k_-6", "harmonics_db", "3"]), 20.0 * (part(3.0) / part(1.0)).abs().log10(), 0.02);
    assert_eq!(said.at("sine_1k_-6").at("harmonics_db").at("2"), &Value::Null);
    near(number(&said, &["swing", "quiet_db"]), 0.0, 0.0);
    assert!(number(&said, &["swing", "loud_db"]) < -3.0 && number(&said, &["alias_db"]) < -20.0);
}

#[test]
fn an_earlier_build() {
    let scene = product("known");
    let file = scene.files("build").into_iter().find(|file| file.starts_with("Temper Test.clap")).unwrap(); // a folder on macOS
    let copy = |from: &Scene, to: &str| {
        let place = scene.path(&file.replacen("Temper Test.clap", to, 1));
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::copy(from.path(&format!("build/{file}")), place).unwrap();
        if cfg!(target_os = "macos") {
            fs::copy(from.path("build/Temper Test.clap/Contents/Info.plist"), scene.path(&format!("{to}/Contents/Info.plist"))).unwrap();
        }
    };
    copy(&scene, "same.clap");
    let said = scene.json(&["listen", "--compare", "same.clap"], 0);
    assert_eq!((summary(&said), said.at("differences").list().len(), text(&said, "compared_with")), ("the same as before", 0, "same.clap"));
    copy(&sample("latency"), "other.clap"); // the same knobs, 64 samples late, and it says 32
    let said = scene.json(&["listen", "--compare", "other.clap"], 0);
    let all = said.at("differences").list();
    let latency = all.iter().find(|one| text(one, "what") == "latency_samples").unwrap();
    assert_eq!((latency.at("before").whole(), latency.at("now").whole()), (Some(32), Some(480)));
    assert!(summary(&said).contains("differences from before"), "{}", summary(&said));
    let plain = scene.run(&["listen", "--compare", "other.clap", "--lang", "ja"]).out;
    assert!(plain.contains("latency_samples: 32 → 480") && plain.contains("大きい順"), "{plain}");

    for wrong in ["none.clap", "volund.toml"] {
        let said = scene.json(&["listen", "--compare", wrong], 2);
        assert!(summary(&said).contains(wrong), "{}", said.pretty());
    }
}

/// A sound of one's own, at another rate and with 1 channel
#[test]
fn a_file_through_the_product() {
    let scene = product("known");
    let mono: Vec<f32> = notes(2.0)[0].clone();
    scene.put("in/song.wav", wav::bytes(44100, std::slice::from_ref(&mono), 32));
    let said = scene.json(&["listen", "--input", "in/song.wav", "--set", "drive=-6", "size=1"], 0);
    assert_eq!((text(&said, "input"), text(said.at("file"), "path"), text(said.at("files"), "sound")), ("in/song.wav", "build/listen/song.wav", "build/listen/song.wav"));
    assert_eq!((said.at("latency_samples").whole(), said.at("file").at("rate").whole(), said.at("file").at("channels").whole()), (Some(44), Some(44100), Some(2)));
    // The latency is taken off, and the length stays
    let difference = said.at("difference");
    assert_eq!((difference.at("shift_samples").whole(), said.at("file").at("samples").whole()), (Some(0), Some(mono.len() as i64)));
    near(number(difference, &["louder_db"]), -6.0, 0.0);
    near(number(difference, &["alike"]), 1.0, 1e-6);
    assert_eq!(scene.json(&["listen", "--file", "build/listen/song.wav"], 0).at("print"), said.at("print"));
    assert!(fs::read(scene.path(text(said.at("files"), "image"))).unwrap().starts_with(b"\x89PNG"));

    // It does not write over the sound it was given
    let said = scene.json(&["listen", "--input", "in/song.wav", "--out", "in"], 2);
    assert!(text(only(&said), "fix").contains("--out"));
}

#[test]
fn what_cannot_be_asked() {
    let scene = product("known");
    for (words, part) in [
        (&["listen", "--set", "driv=3"][..], "driv=3"),
        (&["listen", "--set", "drive=3", "--file", "a.wav"], "--file"),
        (&["listen", "--input", "a.wav", "--compare", "b.clap"], "--input"),
        (&["listen", "--input", "none.wav"], "none.wav"),
    ] {
        let said = scene.json(words, 2);
        assert!(said.pretty().contains(part), "{}", said.pretty());
    }
    assert_eq!(text(only(&scene.json(&["listen", "--set", "drive=loud"], 1)), "found"), "loud");
    assert_eq!(Scene::new().run(&["listen"]).code, Some(2)); // no project
}
