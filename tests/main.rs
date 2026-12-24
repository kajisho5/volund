//! volund コマンドを、使う人と同じように動かす試験。中の部品だけの試験は tool/tests/ にある

mod check;
mod cli;
mod code;
mod english;
#[cfg(target_os = "linux")]
mod forge;
#[cfg(target_os = "linux")]
mod guide;
mod new;
mod project;
mod scene;
#[cfg(target_os = "linux")]
mod temper;
#[cfg(target_os = "linux")]
mod terminal;

#[allow(dead_code)]
#[path = "../tool/json.rs"]
mod json;
#[allow(dead_code)]
#[path = "../tool/value.rs"]
mod value;

use scene::Scene;
use std::process::Command;
use value::Value;

/// 動かした結果
struct Said {
    code: Option<i32>,
    out: String,
    err: String,
}

fn finish(command: &mut Command) -> Said {
    let done = command.output().unwrap_or_else(|e| panic!("{command:?}: {e}"));
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("出すのは、いつも UTF-8");
    Said { code: done.status.code(), out: text(done.stdout), err: text(done.stderr) }
}

impl Scene {
    /// volund.toml の、1 か所だけを変える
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
    /// --json で動かす。終了コードが code で、標準出力が JSON だけであることも確かめる
    pub fn json(&self, words: &[&str], code: i32) -> Value {
        told(self.volund(words).arg("--json"), code)
    }
}

fn told(command: &mut Command, code: i32) -> Value {
    let said = finish(command);
    assert_eq!(said.code, Some(code), "{command:?}\n{}{}", said.out, said.err);
    let data = json::read(&said.out).unwrap_or_else(|| panic!("JSON ではない：{}", said.out));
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
/// ただ 1 つの問題
fn only(data: &Value) -> &Value {
    let [problem] = data.at("problems").list() else { panic!("1 つではない：{}", data.pretty()) };
    problem
}
/// 問題の番号と、そのファイル
fn places(problems: &[&Value]) -> Vec<String> {
    problems.iter().map(|problem| format!("{} {}", text(problem, "code"), text(problem.at("where"), "file"))).collect()
}
fn texts<'a>(list: &'a [Value], key: &str) -> Vec<&'a str> {
    list.iter().map(|one| text(one, key)).collect()
}

/// 英語の文に混ざっていてはいけない文字があるか
fn has_japanese(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '、'..='〜' | '\u{3040}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}' | '\u{ff00}'..='\u{ff60}'))
}
