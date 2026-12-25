//! The settings of instruments, and of effects that receive notes (docs/spec.md 5.6)

use super::scene::{Scene, changed, example, replaced};
use super::{good, read};
use crate::code;
use crate::host::bench::{Sound, phrase};
use crate::lock::{self, Lock};
use crate::report::Report;

/// The sample, turned into an instrument
fn synth(kind: &str) -> String {
    let text = changed("[\"distortion\"]", &format!("[\"{kind}\"]"));
    replaced(&replaced(&text, "mix    = true", "mix    = false"), "\"volund.mix\", ", "")
}
fn made(text: &str) -> (String, Lock) {
    let scene = Scene::with(text);
    let (project, _) = read(&scene);
    let project = project.expect("the settings are correct");
    let lock = lock::update(&project, &mut Report::new("forge"), false).unwrap_or_else(|_| panic!("it gets no numbers"));
    (code::code(&project, &lock), lock)
}

#[test]
fn instrument_categories() {
    for (kind, vst3) in [("synthesizer", "Instrument|Synth"), ("sampler", "Instrument|Sampler"), ("drum", "Instrument|Drum"), ("drum-machine", "Instrument|Drum")] {
        let project = good(&synth(kind));
        assert!(project.instrument && project.notes, "{kind}");
        assert_eq!(project.params.iter().filter(|p| p.frame).map(|p| p.id.as_str()).collect::<Vec<_>>(), ["volund.bypass", "volund.output"]);
        let (code, lock) = made(&synth(kind));
        assert!(code.contains(&format!("features: &[c\"instrument\", c\"{kind}\", c\"stereo\"")), "{code}");
        assert!(code.contains(&format!("vst3_features: \"{vst3}\"")), "{code}");
        assert!(code.contains("notes: true,") && code.contains("instrument: true,"));
        assert_eq!(lock.id("au_type"), "aumu");
    }
}

#[test]
fn instrument_or_not() {
    let (code, lock) = made(example());
    assert!(code.contains("notes: false,") && code.contains("instrument: false,") && code.contains("features: &[c\"audio-effect\""));
    assert_eq!(lock.id("au_type"), "aufx");

    // an effect that receives both sound and notes
    let (code, lock) = made(&changed("sidechain = false", "midi_in = true"));
    assert!(code.contains("notes: true,") && code.contains("instrument: false,") && code.contains("vst3_features: \"Fx|Distortion"));
    assert_eq!(lock.id("au_type"), "aumf");
}

/// An instrument has no audio input, so whatever mixes with the input or compares with it cannot be written
#[test]
fn instrument_what_cannot_be_written() {
    let plain = synth("synthesizer");
    for (from, to, key) in [
        ("mix    = false", "mix    = true", "frame.mix"),
        ("mix    = false", "mix    = 40", "frame.mix"),
        ("mix    = false", "mix = false\nautogain = true", "frame.autogain"),
        ("mix    = false", "mix = false\ndelta = true", "frame.delta"),
        ("sidechain = false", "sidechain = true", "audio.sidechain"),
        ("[\"synthesizer\"]", "[\"synthesizer\", \"audio-effect\"]", "audio-effect"),
    ] {
        let (project, report) = read(&Scene::with(&replaced(&plain, from, to)));
        assert!(project.is_none() && report.errors() == 1 && report.problems[0].title.contains(key), "{to}: {:?}", report.problems.iter().map(|p| &p.title).collect::<Vec<_>>());
    }
}

/// The song played in the checks always releases each pressed key exactly once. If it did not, the checks that go on with silence would see a sound that never ends
#[test]
fn key_released_in_the_song_of_the_checks() {
    let rate = 48_000.0;
    let whole = Sound::noise(2, 30_000, 1);
    let mut twice = Sound::noise(2, 60_000, 1);
    twice.channels.iter_mut().for_each(|x| x[20_000..40_000].fill(0.0));
    for (sound, quiet) in [(whole, 30_000..30_000), (twice, 20_001..40_000)] {
        let keys = phrase(&sound, rate);
        assert!(keys.len() > 6 && keys.is_sorted_by_key(|key| key.time));
        let mut held = Vec::new();
        for key in &keys {
            assert!(key.time < sound.frames() && !quiet.contains(&key.time));
            if key.force > 0.0 {
                assert!(!held.contains(&key.key), "presses a key again that is still held");
                held.push(key.key);
            } else {
                let there = held.iter().position(|held| *held == key.key).expect("releases a key that is not held");
                held.swap_remove(there);
            }
        }
        assert!(held.is_empty(), "keys not released: {held:?}");
        assert!(keys.iter().filter(|key| key.force == 0.0).count() * 2 == keys.len());
    }
}
