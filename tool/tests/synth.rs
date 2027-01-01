//! The settings of instruments, and of effects that receive notes (docs/spec.md 5.6)

use super::scene::{Scene, changed, example, replaced};
use super::{good, read};
use crate::code;
use crate::host::bench::{Sound, phrase};
use crate::host::plugin::Key;
use crate::lock::{self, Lock};
use crate::report::Report;

/// The sample, turned into an instrument
pub(super) fn synth(kind: &str) -> String {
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

/// A product that sends notes, and one that does nothing else
#[test]
fn notes_that_are_sent() {
    let effect = changed("sidechain = false", "midi_out = true");
    let only = replaced(&synth("note-effect"), "output = true", "output = false");
    let only = replaced(&only, "\"volund.output\"", "\"volund.bypass\"");
    for (text, notes, silent, kind, vst3) in [(&effect, false, false, "aufx", "Fx|Distortion"), (&only, true, true, "aumi", "Instrument")] {
        let project = good(text);
        assert!(project.sends && project.notes == notes && project.silent == silent);
        let (code, lock) = made(text);
        for (name, is) in [("notes", notes), ("sends", true), ("silent", silent), ("instrument", silent)] {
            assert!(code.contains(&format!("            {name}: {is},")), "{name}: {code}");
        }
        assert!(code.contains(&format!("vst3_features: \"{vst3}")), "{code}");
        assert_eq!(lock.id("au_type"), kind);
    }
    assert!(!good(example()).sends);
    for (from, to, key) in [
        ("output = false", "output = true", "frame.output"),
        ("mix    = false", "mix    = true", "frame.mix"),
        ("sidechain = false", "sidechain = true", "audio.sidechain"),
        ("[\"note-effect\"]", "[\"note-effect\", \"synthesizer\"]", "note-effect"),
        ("[\"note-effect\"]", "[\"note-effect\", \"audio-effect\"]", "note-effect"),
        ("build = [\"clap\", \"vst3\", \"au\", \"aax\"]", "build = [\"clap\", \"app\"]", "app"),
    ] {
        let (project, report) = read(&Scene::with(&replaced(&only, from, to)));
        assert!(project.is_none() && report.problems.iter().any(|p| p.title.contains(key)), "{to}: {:?}", report.problems.iter().map(|p| &p.title).collect::<Vec<_>>());
    }
}

/// The pedals themselves. Only where there are notes, and not yet where notes are sent
#[test]
fn pedals_of_the_product() {
    let plain = synth("synthesizer");
    for (text, pedals) in [
        (replaced(&plain, "sidechain = false", "pedals = true"), true),
        (plain.clone(), false),
        (changed("sidechain = false", "midi_in = true\npedals = true"), true),
    ] {
        assert_eq!(good(&text).pedals, pedals);
        assert!(made(&text).0.contains(&format!("            pedals: {pedals},")));
    }
    for text in [changed("sidechain = false", "pedals = true"), replaced(&plain, "sidechain = false", "midi_out = true\npedals = true")] {
        let (project, report) = read(&Scene::with(&text));
        assert!(project.is_none() && report.errors() == 1 && report.problems[0].title.contains("audio.pedals"), "{:?}", report.problems.iter().map(|p| &p.title).collect::<Vec<_>>());
    }
}

/// What a finger does to a single note. Only where there are notes
#[test]
fn movements_of_each_finger() {
    let plain = synth("synthesizer");
    for (text, notes) in [
        (replaced(&plain, "sidechain = false", "mpe = true"), true),
        (plain, false),
        (changed("sidechain = false", "midi_in = true\nmpe = true"), true),
        (changed("sidechain = false", "midi_in = true"), false),
    ] {
        assert_eq!(good(&text).mpe, notes);
        assert!(made(&text).0.contains(&format!("            mpe: {notes},")));
    }
    let (project, report) = read(&Scene::with(&changed("sidechain = false", "mpe = true")));
    assert!(project.is_none() && report.errors() == 1 && report.problems[0].title.contains("audio.mpe"), "{:?}", report.problems.iter().map(|p| &p.title).collect::<Vec<_>>());
}

/// The song played in the checks always releases each pressed key exactly once. If it did not, the checks that go on with silence would see a sound that never ends
#[test]
fn key_released_in_the_song_of_the_checks() {
    let rate = 48_000.0;
    let whole = Sound::noise(2, 30_000, 1);
    let mut twice = Sound::noise(2, 60_000, 1);
    twice.channels.iter_mut().for_each(|x| x[20_000..40_000].fill(0.0));
    for (sound, quiet) in [(whole, 30_000..30_000), (twice, 20_001..40_000)] {
        let keys = phrase(&sound, rate, false);
        // The movements of the fingers come on top. The notes stay the same, and only keys that were pressed are moved
        let moved = phrase(&sound, rate, true);
        assert!(moved.len() > 3 * keys.len() && moved.is_sorted_by_key(|key| key.time) && moved.iter().all(|key| key.time < sound.frames()));
        let plain = |key: &Key| (key.time, key.key, key.force.to_bits());
        assert_eq!(moved.iter().filter(|key| key.finger.is_none()).map(plain).collect::<Vec<_>>(), keys.iter().map(plain).collect::<Vec<_>>());
        for (i, key) in moved.iter().enumerate().filter(|(_, key)| key.finger.is_some()) {
            assert!(moved[..i].iter().any(|one| one.finger.is_none() && one.key == key.key && one.force > 0.0));
        }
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

/// More outputs for an instrument, and more side-chains for an effect that has the first one
#[test]
fn further_outputs_and_sidechains() {
    let rows = |kind: &str, count: usize| (0..count).map(|i| format!("\n[[{kind}]]\nid = \"{kind}.{i}\"\nname = \"No. {i}\"\n")).collect::<String>();
    let drums = synth("drum");
    let keys = changed("sidechain = false", "sidechain = true");
    let (code, _) = made(&(drums.clone() + &rows("output", 15)));
    assert!(code.contains("pub output_14: volund::Output,") && code.contains("output_14: volund::Output::new(14),") && code.contains("outputs: &[volund::glue::PortInfo { id: \"output.0\", name: \"No. 0\" }, "));
    let (code, _) = made(&(keys.clone() + &rows("sidechain", 3)));
    assert!(code.contains("pub sidechain_2: volund::Sidechain,") && code.contains("sidechain_2: volund::Sidechain::new(2),") && code.contains("outputs: &[],"));

    let wrong = [
        (example().to_string() + &rows("output", 1), "[[output]]"),
        (example().to_string() + &rows("sidechain", 1), "[[sidechain]]"), // without the first one
        (drums.clone() + &rows("sidechain", 1), "[[sidechain]]"),
        (drums.clone() + &rows("output", 16), "[[output]]"),
        (keys + &rows("sidechain", 4), "[[sidechain]]"),
        (drums.clone() + "\n[[output]]\nid = \"drive\"\nname = \"Drive\"\n", "output.id"), // the name of a knob
        (drums + &rows("output", 1).repeat(2), "output.0"),
    ];
    for (text, key) in wrong {
        let (project, report) = read(&Scene::with(&text));
        assert!(project.is_none() && report.errors() == 1 && report.problems[0].title.contains(key), "{key}: {:?}", report.problems.iter().map(|p| &p.title).collect::<Vec<_>>());
    }
}
