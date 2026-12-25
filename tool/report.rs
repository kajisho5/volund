//! The result, the same for all commands: what people see, and the form of --json (docs/spec.md, chapters 13 and 14)

use crate::files::from;
use crate::text::{pick, say};
use crate::value::{Value, table};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

// The exit codes (docs/spec.md, chapter 13)
pub const OK: u8 = 0;
pub const FAILED: u8 = 1;
pub const USAGE: u8 = 2;
pub const MISSING: u8 = 3;
pub const BUILD: u8 = 4;
pub const PERSON: u8 = 5;
pub const STOPPED: u8 = 130;

const MAX_LINES: usize = 60; // the most lines printed to the terminal

/// Ends here. It holds the exit code. Put the reason into the Report before returning
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop(pub u8);
pub type Done<T> = Result<T, Stop>;

/// A problem that was found. What is not known stays None. It is never filled in by guessing
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Problem {
    pub code: &'static str,
    pub warning: bool, // passes even if it is not fixed
    pub title: String,
    pub file: Option<String>,
    pub line: Option<usize>,
    pub found: Option<String>,
    pub expected: Option<String>,
    pub why: Option<String>,
    pub fix: Option<String>,
}

impl Problem {
    pub fn new(code: &'static str, title: impl Into<String>) -> Problem {
        Problem { code, title: title.into(), ..Problem::default() }
    }
    pub fn warning(mut self) -> Problem {
        self.warning = true;
        self
    }
    pub fn at(mut self, file: impl Into<String>, line: impl Into<Option<usize>>) -> Problem {
        (self.file, self.line) = (Some(file.into()), line.into());
        self
    }
    pub fn found(mut self, text: impl Into<String>) -> Problem {
        self.found = Some(text.into());
        self
    }
    pub fn expected(mut self, text: impl Into<String>) -> Problem {
        self.expected = Some(text.into());
        self
    }
    pub fn why(mut self, text: impl Into<String>) -> Problem {
        self.why = Some(text.into());
        self
    }
    pub fn fix(mut self, text: impl Into<String>) -> Problem {
        self.fix = Some(text.into());
        self
    }

    fn data(&self) -> Value {
        let severity = if self.warning { "warning" } else { "error" };
        let mut items = vec![("code", self.code.into()), ("severity", severity.into()), ("title", self.title.as_str().into())];
        if let Some(file) = &self.file {
            let place = [("file", Some(file.as_str().into())), ("line", self.line.map(Value::from))];
            items.push(("where", present(place)));
        }
        for (key, text) in [("found", &self.found), ("expected", &self.expected), ("why", &self.why), ("fix", &self.fix)] {
            if let Some(text) = text {
                items.push((key, text.as_str().into()));
            }
        }
        if is_check(self.code) {
            items.push(("explain", format!("volund explain {}", self.code).into()));
        }
        present(items.into_iter().map(|(key, value)| (key, Some(value))))
    }

    fn lines(&self) -> Vec<String> {
        let place = match (&self.file, self.line) {
            (Some(file), Some(line)) => format!("{file}:{line}: "),
            (Some(file), None) => format!("{file}: "),
            _ => String::new(),
        };
        let mark = if self.warning { pick("注意", "warning") } else { pick("エラー", "error") };
        let mut out = vec![format!("{place}{mark} {}: {}", self.code, self.title)];
        for (label, text) in [
            (pick("見つかった値", "found"), &self.found),
            (pick("正しい値", "expected"), &self.expected),
            (pick("原因", "why"), &self.why),
            (pick("直し方", "fix"), &self.fix),
        ] {
            out.extend(text.iter().map(|text| format!("  {label}: {text}")));
        }
        out
    }
}

/// Is it the code of a check? Others (such as wrong usage) have no explanation
fn is_check(code: &str) -> bool {
    code.starts_with(|c: char| c.is_ascii_uppercase())
}

/// A table of only those that are not None
fn present<'a>(items: impl IntoIterator<Item = (&'a str, Option<Value>)>) -> Value {
    let mut out = table([]);
    if let Value::Table(table) = &mut out {
        for (key, value) in items {
            table.items.extend(value.map(|value| crate::value::Item { key: key.to_string(), line: 0, value }));
        }
    }
    out
}

#[derive(Default)]
pub struct Report {
    pub command: String,
    pub code: u8, // the exit code
    pub summary: String,
    pub text: String,                       // the text that was asked for (usage, the explanation of a code). Only for the terminal
    pub extra: Vec<(&'static str, Value)>,  // items of this command only. Only for --json
    pub problems: Vec<Problem>,
    pub skipped: Vec<(&'static str, String)>, // what was not looked at, and why
    pub relaxed: Vec<(&'static str, Value, String)>, // the code whose limit was relaxed, the limit, the reason
    pub files: Vec<(String, String)>, // the name, and the path from the product folder
}

impl Report {
    pub fn new(command: &str) -> Report {
        Report { command: command.to_string(), ..Report::default() }
    }
    pub fn problem(&mut self, problem: Problem) {
        self.problems.push(problem);
    }
    /// Puts in a problem and ends here. The summary uses the same text
    pub fn stop<T>(&mut self, code: u8, problem: Problem) -> Done<T> {
        self.summary.clone_from(&problem.title);
        self.problem(problem);
        Err(Stop(code))
    }
    pub fn skip(&mut self, code: &'static str, reason: impl Into<String>) {
        self.skipped.push((code, reason.into()));
    }
    /// The number of problems that have to be fixed to pass
    pub fn errors(&self) -> usize {
        self.problems.iter().filter(|problem| !problem.warning).count()
    }
    pub fn ok(&self) -> bool {
        self.code == OK && self.errors() == 0
    }

    pub fn data(&self) -> Value {
        let title = self.problems.first().map_or(self.text.lines().next().unwrap_or_default(), |problem| &problem.title);
        let summary = if self.summary.is_empty() { title } else { &self.summary };
        let relaxed = self.relaxed.iter().map(|(code, value, reason)| {
            table([("code", (*code).into()), ("value", value.clone()), ("reason", reason.as_str().into())])
        });
        let skipped = self.skipped.iter().map(|(code, reason)| table([("code", (*code).into()), ("reason", reason.as_str().into())]));
        let files = self.files.iter().map(|(name, path)| (name.as_str(), Some(path.as_str().into())));
        let items = [
            ("volund", crate::VERSION.into()),
            ("command", self.command.as_str().into()),
            ("ok", self.ok().into()),
            ("summary", summary.into()),
            ("relaxed", Value::List(relaxed.collect())),
            ("problems", Value::List(self.problems.iter().map(Problem::data).collect())),
            ("skipped", Value::List(skipped.collect())),
            ("files", present(files)),
        ];
        present(items.into_iter().chain(self.extra.clone()).map(|(key, value)| (key, Some(value))))
    }

    /// The lines printed to the terminal
    pub fn lines(&self) -> Vec<String> {
        let relaxed = self.relaxed.iter().map(|(code, value, reason)| {
            let value = value.text().map_or(value.to_string(), str::to_string);
            say!("基準をゆるめている {code}: {value}（{reason}）", "relaxed {code}: {value} ({reason})")
        });
        let problems = self.problems.iter().flat_map(Problem::lines);
        let skipped = self.skipped.iter().map(|(code, reason)| say!("未実施 {code}: {reason}", "skipped {code}: {reason}"));
        relaxed.chain(problems).chain(skipped).collect()
    }

    /// Shows the result. With quiet, the summary and what need not be fixed are not shown. log is the file for what does not fit in the terminal
    pub fn show(&self, json: bool, quiet: bool, log: &Path) -> io::Result<()> {
        let mut out = io::stdout().lock();
        if json {
            writeln!(out, "{}", self.data().pretty())?;
            return out.flush();
        }
        let text = if quiet && self.ok() { String::new() } else { self.lines().join("\n") };
        let mut lines: Vec<&str> = text.lines().collect();
        let room = MAX_LINES - 2; // for "N more lines" and the summary
        let more;
        if lines.len() > room {
            let rest = lines.len() - room;
            let name = from(Path::new(""), log);
            let saved = log.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(log, format!("{text}\n")));
            more = match saved {
                Ok(()) => say!("ほか {rest} 行。全部は {name}", "{rest} more lines; all of them are in {name}"),
                Err(e) => say!("ほか {rest} 行。{name} に書けない（{e}）", "{rest} more lines; cannot write {name} ({e})"),
            };
            lines.truncate(room);
            lines.push(&more);
        }
        if !lines.is_empty() {
            writeln!(io::stderr(), "{}", lines.join("\n"))?;
        }
        if !self.summary.is_empty() && !quiet && !self.problems.iter().any(|problem| problem.title == self.summary) {
            writeln!(out, "{}", self.summary)?; // the same text as in a problem is not printed twice
        }
        if !self.text.is_empty() {
            writeln!(out, "{}", self.text)?;
        }
        out.flush()
    }
}
