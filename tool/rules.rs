//! Reads a TOML file and checks it, with line numbers. Used for volund.toml and volund.lock

use crate::report::{Done, Problem, Report, Stop, USAGE};
use crate::text::{is_visible, nearest, pick, say};
use crate::toml::{self, Wrong};
use crate::value::{Item, Made, Table, Value, quoted};

// ---- The rule of one item ----

pub struct Rule {
    pub key: &'static str,
    pub expected: String, // the correct value
    example: String,      // an example of how to write it
    test: Box<dyn Fn(&Value) -> bool>,
    default: Value, // if Null, there is none
    need: bool,
    code: &'static str,                 // the code when the value is wrong. If empty, the code of the file
    missing: &'static str,              // the code when the item is missing
    lines: bool,                        // a text that may have line breaks
    repair: Option<fn(&str) -> String>, // corrects a common mistake in writing
}

impl Rule {
    pub fn new(key: &'static str, expected: impl Into<String>, example: impl Into<String>, test: impl Fn(&Value) -> bool + 'static) -> Rule {
        let (expected, example, test) = (expected.into(), example.into(), Box::new(test));
        Rule { key, expected, example, test, default: Value::Null, need: false, code: "", missing: "", lines: false, repair: None }
    }
    pub fn need(self) -> Rule {
        Rule { need: true, ..self }
    }
    pub fn or(self, default: impl Into<Value>) -> Rule {
        Rule { default: default.into(), ..self }
    }
    pub fn code(self, code: &'static str) -> Rule {
        Rule { code, ..self }
    }
    pub fn missing(self, missing: &'static str) -> Rule {
        Rule { missing, ..self }
    }
    pub fn lines(self) -> Rule {
        Rule { lines: true, ..self }
    }
    pub fn repair(self, repair: fn(&str) -> String) -> Rule {
        Rule { repair: Some(repair), ..self }
    }
    pub fn allows(&self, value: &Value) -> bool {
        (self.test)(value)
    }
}

pub fn is_text(value: &Value, limit: usize) -> bool {
    value.text().is_some_and(|text| !text.is_empty() && text.chars().count() <= limit && text.trim() == text)
}

pub fn text(key: &'static str, limit: usize, example: &str) -> Rule {
    let expected = say!("1〜{limit} 文字。前後に空白を置かない", "1 to {limit} characters, no spaces around it");
    Rule::new(key, expected, quoted(example), move |value| is_text(value, limit))
}

pub fn flag(key: &'static str, default: bool) -> Rule {
    Rule::new(key, pick("true か false", "true or false"), "true", |value| value.flag().is_some()).or(default)
}

pub fn choice(key: &'static str, options: &'static [&'static str]) -> Rule {
    let expected = options.join(pick("・", " or "));
    Rule::new(key, expected, quoted(options[0]), move |value| value.text().is_some_and(|text| options.contains(&text)))
}

/// The value that was found, written much like TOML
pub fn shown(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() <= 80 { text } else { text.chars().take(77).collect::<String>() + "..." }
}
/// The text as it is. Shortened if it is long
fn plain(text: &str) -> String {
    shown(&text.into()).trim_matches('"').to_string()
}

/// Characters that must not be in a name or description: control characters, line breaks, marks that change the direction of text, the mark that stands for unreadable characters
pub fn odd(text: &str, lines: bool) -> Option<char> {
    let is_odd = |c: char| c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | char::REPLACEMENT_CHARACTER);
    text.chars().find(|&c| is_odd(c) && !(lines && c == '\n'))
}

// ---- Tables ----

/// The table being read
pub struct Section<'a> {
    pub data: &'a Table,
    name: String, // the names joined with ".". Empty for the outermost
    listed: bool, // one of [[...]]?
}

impl Section<'_> {
    pub fn label(&self, key: &str) -> String {
        if self.name.is_empty() { key.to_string() } else { format!("{}.{key}", self.name) }
    }
    /// The line of key. If it is not written, the start of the table. None if there is no table either
    pub fn line(&self, key: &str) -> Option<usize> {
        self.data.line_of(key).or((self.data.line > 0).then_some(self.data.line))
    }
    /// If it is one of a list, a name that tells which one
    fn owner(&self) -> Option<&str> {
        let owner = [self.data.get("id"), self.data.get("name")].into_iter().flatten().next()?.text()?;
        (self.listed && !owner.is_empty()).then_some(owner)
    }
}

/// Items that may be written but do not work yet: name, Japanese, English
pub type Later = (&'static str, &'static str, &'static str);

/// One TOML file. Problems that are found go into report
pub struct Source<'r> {
    pub report: &'r mut Report,
    pub errors: usize,
    pub later: Vec<Later>,
    pub homes: Vec<(&'static str, Vec<&'static str>)>, // the names of the tables, and the items that can be written in each
    file: &'static str,
    code: &'static str,
    pub fix: Option<String>, // for giving every problem the same fix
}

impl<'r> Source<'r> {
    /// If it cannot be read, puts the reason into report and stops
    pub fn open(file: &'static str, raw: &[u8], report: &'r mut Report, code: &'static str, fix: Option<String>) -> Done<(Source<'r>, Table)> {
        let source = Source { report, errors: 0, later: Vec::new(), homes: Vec::new(), file, code, fix };
        let content = match str::from_utf8(raw) {
            Ok(content) => content.trim_start_matches('\u{feff}').replace("\r\n", "\n"),
            Err(e) => {
                let line = 1 + raw[..e.valid_up_to()].iter().filter(|&&b| b == b'\n').count();
                let fix = pick("エディターで、文字コードを UTF-8 にして保存し直す", "save the file as UTF-8");
                return source.unreadable(line, Problem::new("", pick("UTF-8 ではない文字がある", "not UTF-8")).fix(fix));
            }
        };
        match toml::read(&content) {
            Ok(top) => Ok((source, top)),
            Err(Wrong { line, why }) => {
                let row = content.split('\n').nth(line - 1).unwrap_or_default().trim_matches([' ', '\t']);
                let one = |c: char| if is_visible(c) { c.to_string() } else { format!("<U+{:04X}>", u32::from(c)) };
                let fix = pick("この行か、その前の行の書き方を直す", "fix this line or the one before it");
                let mut problem = Problem::new("", pick("TOML として読めない", "not valid TOML")).why(pick(why.0, why.1)).fix(fix);
                problem.found = Some(row.chars().take(80).map(one).collect()).filter(|found: &String| !found.is_empty());
                source.unreadable(line, problem)
            }
        }
    }

    fn unreadable<T>(mut self, line: usize, problem: Problem) -> Done<T> {
        let file = self.file;
        self.problem(problem.at(file, line));
        self.report.summary = say!("{file} を読めなかった", "could not read {file}");
        Err(Stop(USAGE))
    }

    fn problem(&mut self, mut problem: Problem) {
        if problem.code.is_empty() {
            problem.code = self.code;
        }
        if self.fix.is_some() {
            problem.fix.clone_from(&self.fix);
        }
        self.errors += usize::from(!problem.warning);
        self.report.problem(problem);
    }

    /// Reports a problem, pointing at the line of key. A problem without a code gets the code of the file
    pub fn bad(&mut self, at: &Section, key: &str, mut problem: Problem) {
        if let Some(owner) = at.owner()
            && !(key == "id" && at.data.has("id"))
        {
            let owner = plain(owner);
            problem.title += &say!("（{owner}）", " ({owner})");
        }
        let file = self.file;
        self.problem(problem.at(file, at.line(key)));
    }

    /// Reports once that an item is written but does not work yet
    pub fn wait(&mut self, at: &Section, key: &str) {
        let label = at.label(key);
        // false means "not used". What does not exist yet is not used, so it is just as written
        if matches!(at.data.get(key), None | Some(Value::Flag(false))) {
            return;
        }
        let Some(found) = self.later.iter().position(|later| later.0 == label) else { return };
        let (_, ja, en) = self.later.swap_remove(found);
        let problem = Problem::new("", say!("{label} はまだ使えない", "{label} does not work yet"))
            .warning()
            .why(say!("{}が、まだできていない", "{} is not implemented yet", pick(ja, en)))
            .fix(pick("書いたままでよい。今は何も変わらない", "you can keep it; it has no effect for now"));
        self.bad(at, key, problem);
    }

    /// Collects only the values that fit the rules. Those that do not fit are reported. Those not written get their initial value
    pub fn read(&mut self, at: &Section, rules: &[Rule]) -> Value {
        self.unknown(at, &rules.iter().map(|rule| rule.key).collect::<Vec<_>>());
        let mut good = Table::default();
        for rule in rules {
            let mut value = at.data.get(rule.key).cloned().unwrap_or(Value::Null);
            if let Value::Text(text) = &mut value {
                if rule.lines {
                    *text = text.trim().to_string();
                }
                if rule.need && text.is_empty() {
                    value = Value::Null;
                }
            }
            if value == Value::Null {
                if rule.need {
                    self.lack(at, rule, "");
                }
                value = rule.default.clone();
            } else {
                if !self.good(at, rule, &value) {
                    value = Value::Null;
                }
                self.wait(at, rule.key);
            }
            if value != Value::Null {
                good.items.push(Item { key: rule.key.to_string(), line: 0, value });
            }
        }
        Value::Table(good)
    }

    /// Reports that an item is missing. more is the rest of the fix
    pub fn lack(&mut self, at: &Section, rule: &Rule, more: &str) {
        let (key, label, example) = (rule.key, at.label(rule.key), &rule.example);
        let head = if at.listed { format!("[[{}]]", at.name) } else { format!("[{}]", at.name) };
        let fix = say!("{head} に {key} = {example} のように書く", "add a line such as {key} = {example} to {head}") + more;
        let problem = Problem::new(rule.missing, say!("{label} がない", "{label} is missing")).expected(&rule.expected).fix(fix);
        self.bad(at, key, problem);
    }

    fn good(&mut self, at: &Section, rule: &Rule, value: &Value) -> bool {
        let (key, label) = (rule.key, at.label(rule.key));
        let all = if let Value::List(list) = value { list } else { std::slice::from_ref(value) };
        if let Some(hidden) = all.iter().filter_map(Value::text).find_map(|text| odd(text, rule.lines)) {
            let title = say!("{label} に使えない文字がある", "{label} contains a character that is not allowed");
            let problem = Problem::new(rule.code, title)
                .found(format!("U+{:04X}", u32::from(hidden)))
                .expected(pick("目に見える文字", "visible characters"))
                .fix(pick("その文字を消す", "remove it"));
            self.bad(at, key, problem);
            return false;
        }
        if rule.allows(value) {
            return true;
        }
        let better = rule.repair.zip(value.text()).map(|(repair, text)| Value::from(repair(text)));
        let example = better.filter(|better| rule.allows(better)).map_or(rule.example.clone(), |better| shown(&better));
        let problem = Problem::new(rule.code, say!("{label} の値が正しくない", "{label} has a wrong value"))
            .found(shown(value))
            .expected(&rule.expected)
            .fix(say!("{key} = {example} のように書く", "write it like {key} = {example}"));
        self.bad(at, key, problem);
        false
    }

    /// Reports items that are not in known
    pub fn unknown(&mut self, at: &Section, known: &[&str]) {
        for Item { key, .. } in &at.data.items {
            if known.contains(&key.as_str()) {
                continue;
            }
            let home = self.homes.iter().find(|(_, items)| items.contains(&key.as_str()));
            let fix = match (home, nearest(key, known.iter().copied())) {
                (Some((home, _)), _) => say!("[{home}] の中に書く", "move it to [{home}]"),
                (None, Some(near)) => say!("{near} の書き間違いなら直す", "did you mean {near}?"),
                (None, None) => say!("消す", "remove it"),
            };
            let name = at.label(&plain(key));
            let problem = Problem::new("", say!("知らない項目がある：{name}", "unknown item: {name}"))
                .expected(say!("使える項目：{}", "known items: {}", known.join(" ")))
                .fix(fix);
            self.bad(at, key, problem);
        }
    }

    /// The table [key]. An empty table if there is none
    pub fn table<'a>(&mut self, at: &Section<'a>, key: &str) -> Section<'a> {
        static EMPTY: Table = Table::new(0, Made::Closed);
        self.wait(at, key);
        let name = at.label(key);
        let head = format!("[{name}]");
        let data = match at.data.get(key) {
            None => &EMPTY,
            Some(Value::Table(table)) => table,
            Some(value) => {
                if let Some(Value::Table(first)) = value.list().first() {
                    let problem = Problem::new("", pick("括弧が多い", "too many brackets")).found(format!("[{head}]")).expected(&head);
                    self.bad(at, key, problem.fix(say!("{head} と書く", "write {head}")));
                    first
                } else {
                    let fix = say!("{head} の行を書き、その下に項目を並べる", "write the line {head} and put the items below it");
                    let problem = Problem::new("", say!("{name} は表で書く", "{name} must be a table")).found(shown(value));
                    self.bad(at, key, problem.expected(&head).fix(fix));
                    &EMPTY
                }
            }
        };
        Section { data, name, listed: false }
    }

    /// The list of [[key]]. Empty if there is none
    pub fn tables<'a>(&mut self, at: &Section<'a>, key: &str) -> Vec<Section<'a>> {
        self.wait(at, key);
        let name = at.label(key);
        let head = format!("[[{name}]]");
        let section = |data| Section { data, name: name.clone(), listed: true };
        let Some(value) = at.data.get(key) else { return Vec::new() };
        if let Value::Table(table) = value {
            let problem = Problem::new("", pick("括弧が足りない", "missing brackets")).found(format!("[{name}]")).expected(&head);
            self.bad(at, key, problem.fix(say!("{head} と書く", "write {head}")));
            return vec![section(table)];
        }
        if let Value::List(list) = value {
            let tables = list.iter().map(|one| if let Value::Table(table) = one { Some(section(table)) } else { None });
            if let Some(tables) = tables.collect() {
                return tables;
            }
        }
        let fix = say!("1 つごとに {head} の行を書き、その下に項目を並べる", "write the line {head} for each one and put its items below it");
        let problem = Problem::new("", say!("{name} は表の並びで書く", "{name} must be an array of tables")).found(shown(value));
        self.bad(at, key, problem.expected(&head).fix(fix));
        Vec::new()
    }
}

/// The outermost table
pub fn outside(top: &Table) -> Section<'_> {
    Section { data: top, name: String::new(), listed: false }
}
