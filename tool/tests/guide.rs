//! AI 用の説明書（docs/ai.md）の 2 章と 8 章が、道具の持っている一覧と同じか（docs/spec.md 17.1）。例を作って検査する試験は tests/guide.rs

use super::scene::{between, chapter, ticked};
use crate::project::{FEATURES, NOT_YET, action, param, readout, tables};
use volund::glue::{beat, gauge, look};

/// まだ動かない項目か
fn is_later(name: &str) -> bool {
    NOT_YET.iter().any(|one| one.0 == name)
}

/// 使える項目は 2 章に、まだ使えない項目は 8 章に、全部ある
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
    for (table, rules) in [("readout", readout()), ("action", action())] {
        let names = rules.iter().map(|rule| format!("{table}.{}", rule.key));
        missing.extend(names.filter(|name| !usable.contains(&&**name)));
    }
    missing.extend(["[sign]", "[ship]", "[license]"].into_iter().filter(|name| !later.contains(name)).map(str::to_string));
    assert_eq!(missing, Vec::<String>::new());
}

#[test]
fn every_feature() {
    let listed: Vec<_> = between(chapter(2), "次から 1 つ以上：", "\n").split('`').skip(1).step_by(2).collect();
    let own = ["audio-effect", "mono", "stereo"]; // この 3 つは、道具が足す
    assert_eq!(listed, FEATURES.split(' ').filter(|name| !own.contains(name)).collect::<Vec<_>>());
}

/// 窓の部品の説明書にあるコードは、本当に使っているファイルと同じ。選べる数も合っている
#[test]
fn the_window_guide() {
    let guide = include_str!("../../docs/window.md");
    assert_eq!(between(guide, "```rust\n", "```"), include_str!("../../src/view/kit/more/tilt.rs"));
    let show = between(guide, "```rust\nshow! {", "```");
    assert!(include_str!("../../src/view/kit/more/pendulums.rs").contains(show), "{show}");
    for (item, count) in [("[[param]]", look::NAMES.len()), ("[[readout]]", gauge::BASE.len()), ("[[action]]", beat::NAMES.len())] {
        let row = guide.lines().find(|line| line.starts_with(&format!("| `{item}` |"))).unwrap();
        assert_eq!(row.trim_end_matches(" |").rsplit(' ').next(), Some(&*count.to_string()), "{row}");
    }
}

/// `look` に書ける名前は、仕様書の表に 1 回ずつ、日本語でも英語でも、同じ並びで載っている。足したのに書き忘れたら落ちる
#[test]
fn every_look() {
    for (spec, next) in [(include_str!("../../docs/spec.md"), "\n### 11.2"), (include_str!("../../docs/en/spec.md"), "\n### 11.2")] {
        let part = between(spec, "\n### 11.1", next);
        let mut listed: Vec<_> = part.lines().filter_map(|line| line.strip_prefix("| `")).filter_map(|line| line.split('`').next()).filter(|name| !name.starts_with("v-") && *name != "look").collect();
        let base: Vec<_> = gauge::BASE.iter().map(|gauge| gauge.name).collect(); // 増やしていくものは docs/looks.md に、コードから書く
        let mut names = [look::NAMES, &base, beat::NAMES].concat();
        listed.sort_unstable();
        names.sort_unstable();
        assert_eq!(listed, names);
    }
}
