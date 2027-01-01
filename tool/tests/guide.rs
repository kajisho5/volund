//! Are chapters 2 and 8 of the guide for AI (docs/ai.md) the same as the lists the tool has (docs/spec.md 17.1)? The tests that make the examples and check them are in tests/guide.rs

use super::scene::{between, chapter, ticked};
use crate::project::{FEATURES, NOT_YET, action, param, port, readout, saved, tables};
use volund::glue::{beat, gauge, look};

/// Is it an item that does not work yet?
fn is_later(name: &str) -> bool {
    NOT_YET.iter().any(|one| one.0 == name)
}

/// All the items that can be used are in chapter 2, and all those that cannot be used yet are in chapter 8
#[test]
fn every_setting() {
    let (usable, later) = (ticked(2), ticked(8));
    let mut missing = Vec::new();
    for (table, rules) in tables() {
        for name in rules.iter().map(|rule| format!("{table}.{}", rule.key)) {
            let whole = format!("[{table}]");
            let has = |words: &[&str]| words.contains(&&*name);
            let is_there = if is_later(table) || is_later(&name) { has(&later) || later.contains(&&*whole) } else { has(&usable) };
            missing.extend((!is_there).then_some(name));
        }
    }
    for rule in param() {
        let name = format!("param.{}", rule.key);
        let is_there = if is_later(&name) { later.contains(&&*name) } else { usable.contains(&rule.key) };
        missing.extend((!is_there).then_some(name));
    }
    for (table, rules) in [("readout", readout()), ("action", action()), ("saved", saved()), ("output", port()), ("sidechain", port())] {
        let names = rules.iter().map(|rule| format!("{table}.{}", rule.key));
        missing.extend(names.filter(|name| !usable.contains(&&**name)));
    }
    missing.extend(["[sign]", "[ship]", "[license]"].into_iter().filter(|name| !later.contains(name)).map(str::to_string));
    assert_eq!(missing, Vec::<String>::new());
}

#[test]
fn every_feature() {
    let listed: Vec<_> = between(chapter(2), "One or more of:", "\n").split('`').skip(1).step_by(2).collect();
    let own = ["audio-effect", "mono", "stereo"]; // the tool adds these 3
    assert_eq!(listed, FEATURES.split(' ').filter(|name| !own.contains(name)).collect::<Vec<_>>());
}

/// In the English guide, Japanese strings are written as …
fn without_japanese(code: &str) -> String {
    code.split('"').enumerate().map(|(i, part)| if i % 2 == 1 && !part.is_ascii() { "…" } else { part }).collect::<Vec<_>>().join("\"")
}

/// The code in the guide to window parts is the same as the files really in use. The numbers of choices are right too
#[test]
fn the_window_guide() {
    let guide = include_str!("../../docs/window.md");
    let mut code = guide.split("```rust\n").skip(1).map(|rest| rest.split("```").next().unwrap());
    assert_eq!(code.next().unwrap(), include_str!("../../tests/temper/parts.rs"));
    assert_eq!(code.next().unwrap(), without_japanese(include_str!("../../src/view/kit/more/tilt.rs")));
    let show = between(guide, "```rust\nshow! {", "```");
    assert!(without_japanese(include_str!("../../src/view/kit/more/pendulums.rs")).contains(show), "{show}");
    for (item, count) in [("[[param]]", look::NAMES.len()), ("[[readout]]", gauge::BASE.len()), ("[[action]]", beat::NAMES.len())] {
        let row = guide.lines().find(|line| line.starts_with(&format!("| `{item}` |"))).unwrap();
        assert_eq!(row.trim_end_matches(" |").rsplit(' ').next(), Some(&*count.to_string()), "{row}");
    }
}

/// The names that can be written in `look` are in the tables of the specification once each, in the same order in Japanese and in English. If one was added but not written there, this fails
#[test]
fn every_look() {
    for (spec, next) in [(include_str!("../../docs/spec.md"), "\n### 11.2"), (include_str!("../../docs/ja/spec.md"), "\n### 11.2")] {
        let part = between(spec, "\n### 11.1", next);
        let mut listed: Vec<_> = part.lines().filter_map(|line| line.strip_prefix("| `")).filter_map(|line| line.split('`').next()).filter(|name| !name.starts_with("v-") && *name != "look").collect();
        let base: Vec<_> = gauge::BASE.iter().map(|gauge| gauge.name).collect(); // the ones that keep growing in number are written into docs/looks.md from the code
        let mut names = [look::NAMES, &base, beat::NAMES].concat();
        listed.sort_unstable();
        names.sort_unstable();
        assert_eq!(listed, names);
    }
}
