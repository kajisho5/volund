//! Tests that run the volund command the way its users do. The tests of single parts inside it are in tool/tests/

mod app;
mod assets;
mod bench;
mod check;
mod cli;
mod code;
mod core;
mod docs;
mod doctor;
mod engine;
mod english;
#[cfg(target_os = "linux")]
mod forge;
#[path = "../examples/gm/verify.rs"]
mod gm;
mod guide;
mod host;
mod library;
mod listen;
mod look;
mod new;
mod project;
mod reference;
mod gather;
mod repeat;
mod scene;
mod strict;
mod suite;
mod surface;
mod temper;
#[cfg(target_os = "linux")]
mod terminal;
mod wav;

#[allow(dead_code)]
#[path = "../tool/json.rs"]
mod json;
#[allow(dead_code)]
#[path = "../tool/value.rs"]
mod value;

use scene::Scene;
use std::process::Command;
use value::Value;

/// The result of a run
struct Said {
    code: Option<i32>,
    out: String,
    err: String,
}

fn finish(command: &mut Command) -> Said {
    let done = command.output().unwrap_or_else(|e| panic!("{command:?}: {e}"));
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("the output is always UTF-8");
    Said { code: done.status.code(), out: text(done.stdout), err: text(done.stderr) }
}

impl Scene {
    /// Changes just one place in volund.toml
    pub fn edit(&self, old: &str, new: &str) {
        self.put("volund.toml", scene::replaced(&self.text("volund.toml"), old, new));
    }
    pub fn volund(&self, words: &[&str]) -> Command {
        let mut command = self.command(env!("CARGO_BIN_EXE_volund"));
        command.args(words);
        command
    }
    pub fn run(&self, words: &[&str]) -> Said {
        finish(&mut self.volund(words))
    }
    /// Runs with --json. Also makes sure that the exit code is code and that standard output is JSON and nothing else
    pub fn json(&self, words: &[&str], code: i32) -> Value {
        told(self.volund(words).arg("--json"), code)
    }
}

fn told(command: &mut Command, code: i32) -> Value {
    let said = finish(command);
    assert_eq!(said.code, Some(code), "{command:?}\n{}{}", said.out, said.err);
    strict::check(&said.out).unwrap_or_else(|rest| panic!("{command:?}\nnot JSON from here on: {rest}"));
    let data = json::read(&said.out).unwrap_or_else(|| panic!("not JSON: {}", said.out));
    assert_eq!(data.at("ok").flag(), Some(code == 0));
    data
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.at(key).text().unwrap_or_default()
}
fn summary(data: &Value) -> &str {
    text(data, "summary")
}
fn errors(data: &Value) -> Vec<&Value> {
    data.at("problems").list().iter().filter(|problem| text(problem, "severity") == "error").collect()
}
/// The only problem
fn only(data: &Value) -> &Value {
    let [problem] = data.at("problems").list() else { panic!("not exactly 1: {}", data.pretty()) };
    problem
}
/// The codes of the problems, with their files
fn places(problems: &[&Value]) -> Vec<String> {
    problems.iter().map(|problem| format!("{} {}", text(problem, "code"), text(problem.at("where"), "file"))).collect()
}
fn texts<'a>(list: &'a [Value], key: &str) -> Vec<&'a str> {
    list.iter().map(|one| text(one, key)).collect()
}

/// Are there characters that must not be mixed into English text?
fn has_japanese(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '、'..='〜' | '\u{3040}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}' | '\u{ff00}'..='\u{ff60}'))
}
