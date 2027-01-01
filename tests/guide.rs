//! Does the guide for AI agents (docs/ai.md) match the current tool (docs/spec.md 17.1)? Makes its example and the samples in examples/ by its steps, and checks them

use crate::new::kinds;
use crate::bench::Bench;
use crate::scene::{SPEC, Scene, between, chapter, ticked};
use crate::temper::{UNCOUNTED, has_validator};
use crate::{host, json, reference, text, texts};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

type Codes = BTreeSet<String>;

/// The codes of the checks that do not run yet, as written in chapter 8
fn later() -> Codes {
    let all: Codes = between(SPEC, "\n## 15. ", "\n## 16. ").split('|').map(str::trim).filter(|word| is_code(word)).map(str::to_string).collect();
    let mut found = Codes::new();
    for part in between(chapter(8), "The checks ", ".").split(", ") {
        let part = part.trim_start_matches("and ");
        let (first, last) = part.split_once(" to ").unwrap_or((part, part));
        let kind = part.strip_prefix("all of ");
        let named = all.iter().filter(|code| kind.map_or((first..=last).contains(&&***code), |kind| code.starts_with(kind)));
        let before = found.len();
        found.extend(named.cloned());
        assert!(found.len() > before, "{part}");
    }
    found
}
fn is_code(word: &str) -> bool {
    word.len() == 3 && word.starts_with(|c: char| c.is_ascii_uppercase()) && word[1..].bytes().all(|c| c.is_ascii_digit())
}

#[test]
fn the_length() {
    assert!(include_str!("../docs/ai.md").lines().count() <= 300);
    assert!((1..=8).all(|n| chapter(n).starts_with(&format!("{n}. ")))); // the other tests look chapters up by number
}

/// Commands that work are in chapter 1, those still to come in chapter 8
#[test]
fn every_command() {
    let scene = Scene::new();
    let help = scene.run(&["--help"]).out;
    let names: Vec<_> = between(&help, "commands:\n", "\n\n").lines().map(|line| line.split_whitespace().next().unwrap()).collect();
    let (made, planned): (Vec<_>, Vec<_>) = names.into_iter().partition(|name| scene.run(&[name, "--help"]).code == Some(0));
    let mut first: Vec<_> = ticked(1).iter().flat_map(|text| text.split(' ')).collect();
    first.extend(between(chapter(1), "```bash\n", "```").split_whitespace());
    assert!(made.iter().all(|name| first.contains(name)), "{made:?}");
    assert_eq!(ticked(8).into_iter().filter(|name| planned.contains(name) || made.contains(name)).collect::<Vec<_>>(), planned);
}

/// The checks named in chapter 6 already run
#[test]
fn named_checks() {
    let later = later();
    let named = chapter(6).split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| is_code(word));
    assert_eq!(named.filter(|code| later.contains(*code)).collect::<Vec<_>>(), [""; 0]);
}

#[test]
fn exit_codes() {
    let line = between(chapter(1), "- Exit codes: ", "\n");
    let shown = line.split(", ").map(|one| one.split(' ').next().unwrap());
    let table = between(SPEC, "| Exit code | Meaning |\n| --- | --- |\n", "\n\n").lines().map(|row| row.split('|').nth(1).unwrap().trim());
    assert_eq!(shown.collect::<Vec<_>>(), table.collect::<Vec<_>>());
}

/// Builds and checks by the steps of chapter 1. No problems, no relaxed limits? words are for temper, unread are the checks that this kind of product makes unreadable
fn make(product: &Scene, words: &[&str], unread: &[&str]) {
    let mut skipped = Codes::new();
    for words in [&["check"], &["forge"], &*[&["temper"], words].concat()] {
        let data = product.json(words, 0);
        assert_eq!((data.at("problems").list().len(), data.at("relaxed").list().len()), (0, 0), "{}", data.pretty());
        skipped = texts(data.at("skipped").list(), "code").into_iter().map(str::to_string).collect();
    }
    let mut expected = later();
    expected.extend(["C04", "C05"].map(str::to_string)); // with only one product there is nothing to compare it with. There is no AAX SDK either
    expected.extend([("clap", "F01"), ("vst3", "F02")].into_iter().filter(|one| !has_validator(one.0)).map(|one| one.1.to_string()));
    if !cfg!(target_os = "macos") {
        expected.insert("F03".to_string()); // auval
    }
    expected.extend(UNCOUNTED.iter().chain(unread).map(|code| code.to_string()));
    if !product.text("volund.toml").contains("[[action]]") {
        expected.insert("S19".to_string()); // there are no buttons
    }
    if !product.text("src/lib.rs").contains("fn history(") {
        expected.insert("S23".to_string()); // it does not promise how far back it looks
    }
    if !["[[output]]", "[[sidechain]]"].iter().any(|table| product.text("volund.toml").contains(table)) {
        expected.insert("S24".to_string()); // nothing to switch on and off
    }
    if !product.text("volund.toml").contains("mpe = true") {
        expected.insert("S20".to_string()); // the fingers cannot move
    }
    if product.text("volund.toml").contains("\"note-effect\"") {
        expected.extend(["S01", "S03", "S04", "S05", "S06", "S08", "S09", "S10", "S12", "S13", "S17", "S18"].map(str::to_string)); // there is no sound
    } else if !product.text("volund.toml").contains("midi_out = true") {
        expected.insert("S21".to_string()); // no notes are sent
    }
    if words.is_empty() {
        expected.extend(["S14", "P04"].map(str::to_string)); // just made, so there is no previous version
        assert_eq!(skipped, expected);
    } else {
        assert!(skipped.is_subset(&expected), "{skipped:?}");
    }
}

/// The example in chapter 5
#[test]
fn the_example() {
    a_new_product(between(chapter(1), "volund new ", " "), chapter(5), &[]);
}
/// The example in the guide to the DSP parts
#[test]
fn every_kind_of_product() {
    let kinds = kinds();
    let next = AtomicUsize::new(1); // number 0, drive, is the same as First Blade in examples/
    let work = || {
        while let Some(kind) = kinds.get(next.fetch_add(1, Ordering::Relaxed)) {
            let bench = Bench::borrow();
            let product = bench.new_product(&["worn-blade", "--template", kind]);
            let mut unread = vec!["S03", "S14", "P04"]; // the latency cannot be read from a sound that spreads out. There is no previous version either
            if ["synth", "sampler", "drums", "arpeggiator", "convolution", "linear-eq"].contains(kind) {
                unread.push("S16"); // products that receive notes, or have a Job or a file, do not use replay
            }
            make(&product, &["--quick"], &unread);
            if cfg!(target_os = "macos") {
                assert_eq!(product.json(&["temper", "--only", "F03"], 0).at("skipped").list(), [], "{kind}");
            }
            listen(&product, kind);
            match *kind {
                "synth" => host::plays_notes(&product, "build/Worn Blade.clap"),
                "compressor" => reference::compressor(&product),
                "eq" => reference::eq(&product),
                "deesser" => reference::deesser(&product),
                _ => {}
            }
        }
    };
    thread::scope(|all| (0..3).for_each(|_| drop(all.spawn(work))));
}
/// What volund listen says of a template. The numbers themselves are checked in tests/listen.rs
fn listen(product: &Scene, kind: &str) {
    let said = product.json(&["listen"], 0);
    if kind == "arpeggiator" {
        // 1/16 at tempo 120 is 125 ms, of which 60 % rings. C, E and G over 2 octaves, from the bottom, for 2 seconds
        let sent = said.at("sent").list();
        let all: Vec<_> = sent.iter().map(|note| ["at_ms", "key", "long_ms"].map(|key| note.at(key).number().unwrap())).collect();
        let keys = [60.0, 64.0, 67.0, 72.0, 76.0, 79.0];
        let wanted: Vec<_> = (0..16_u8).map(|n| [125.0 * f64::from(n), keys[usize::from(n) % 6], 75.0]).collect();
        assert_eq!(all, wanted);
        return;
    }
    let level = said.at("level").at("out_lufs").number().unwrap_or_else(|| panic!("{}", said.pretty()));
    assert!((-40.0..0.0).contains(&level), "{level}");
    if kind == "drums" {
        return; // most of the keys it plays have no pitch to read
    }
    if ["synth", "sampler"].contains(&kind) {
        let notes = said.at("notes").list();
        assert_eq!(notes.len(), 4);
        assert!(notes.iter().all(|note| note.at("cents").number().is_some_and(|cents| cents.abs() < 10.0)), "{}", said.pretty());
        return;
    }
    assert!(said.at("sine_1k_-18").at("out_dbfs").number().is_some(), "{}", said.pretty());
    let first = said.at("pulse").at("first_sample").whole();
    let is_right = match kind {
        "crusher" => first.is_none(), // it keeps only some of the samples, and not the one that was sent
        "pitch" => first > Some(0),   // it plays pieces from a little earlier
        _ => first.is_some() && first == said.at("latency_samples").whole(),
    };
    assert!(is_right, "{kind}: {}", said.pretty());
}
#[test]
fn the_example_with_parts() {
    a_new_product(between(PARTS, "volund new ", "`"), PARTS, &["S03"]); // it returns only the echoes, so the latency cannot be read
}
/// Makes it with `volund new`, then overwrites the 2 files shown in the guide
fn a_new_product(name: &str, from: &str, unread: &[&str]) {
    let parent = Scene::new();
    parent.json(&["new", name], 0);
    let product = Scene { root: parent.path(name) };
    assert_eq!(product.files("src"), ["lib.rs"]);
    let [settings, source] = ["toml", "rust"].map(|kind| between(from, &format!("```{kind}\n"), "```"));
    let made = product.text("volund.toml");
    assert!(settings.contains(made.lines().find(|line| line.starts_with("id ")).unwrap())); // matches the name made by following the guide
    product.put("volund.toml", settings);
    product.put("src/lib.rs", source);
    make(&product, &[], unread);
}

const PARTS: &str = include_str!("../docs/parts.md");

/// Every DSP part and every public function of theirs is in the guide
#[test]
fn every_part() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/dsp");
    let entry = fs::read_to_string(folder.join("mod.rs")).unwrap();
    let words: BTreeSet<_> = PARTS.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').collect();
    let mut missing = Vec::new();
    for line in entry.lines().filter_map(|line| line.strip_prefix("pub use ")) {
        let (file, names) = line.trim_end_matches(';').split_once("::").unwrap();
        missing.extend(names.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').filter(|name| !name.is_empty()).map(str::to_string));
        let source = fs::read_to_string(folder.join(file).with_extension("rs")).unwrap();
        missing.extend(source.lines().filter_map(|line| line.trim_start().strip_prefix("pub fn ")).map(|rest| rest.split(['(', '<']).next().unwrap().to_string()));
    }
    assert!(missing.len() > 100, "{missing:?}");
    missing.retain(|name| !words.contains(name.as_str()));
    assert_eq!(missing, Vec::<String>::new());
}

fn an_example(name: &str) -> Scene {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples").join(name);
    let product = Scene::new();
    for file in ["Cargo.toml", "Cargo.lock", "volund.toml", "volund.lock", "src/lib.rs", "tests/states/0.1.0.toml"] {
        product.put(file, fs::read(from.join(file)).unwrap());
    }
    make(&product, &["--quick"], &[]);
    assert_eq!(product.text("volund.lock"), fs::read_to_string(from.join("volund.lock")).unwrap()); // the record of numbers is not out of date
    // even when VOLUND is changed, the sound of the product does not change by 1 bit
    let report = json::read(&product.text("build/temper/report.json")).unwrap();
    let sounds: Vec<_> = report.at("results").list().iter().filter(|one| text(one, "code") == "S14").map(|one| text(one, "measured")).collect();
    assert_eq!(sounds, ["4 songs, bit-identical"; 2]);
    product
}
#[test]
fn first_blade() {
    an_example("first-blade");
}
#[test]
fn plain_gain() {
    let product = an_example("plain-gain");
    host::plays(&product, "build/Plain Gain.clap", &["--set", "gain=-6"]);
}
