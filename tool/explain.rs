//! volund explain: shows the cause, the fix and a corrected example for a check code. The text is in explain.toml

use crate::cli::{Args, Opt};
use crate::report::{Done, Problem, Report, USAGE};
use crate::temper::not_yet;
use crate::text::{pick, say};
use crate::toml;
use crate::value::{Table, Value, table};

pub fn options() -> Vec<Opt> {
    vec![Opt::flag("CODE", pick("S01 のような検査の番号", "a check code such as S01"))]
}

/// The explanation of each code
pub fn entries() -> Table {
    toml::read(include_str!("explain.toml")).expect("explain.toml is checked by a test")
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let entries = entries();
    let asked = args.text("CODE").unwrap_or_default();
    let code = asked.to_uppercase();
    let Some(entry) = entries.get(&code) else {
        let known: Vec<_> = entries.items.iter().map(|item| item.key.as_str()).collect();
        let problem = Problem::new("usage", say!("知らない番号：{asked}", "unknown code: {asked}")).expected(known.join(" "));
        return report.stop(USAGE, problem.fix(pick("結果に出た番号を、そのまま書く", "use a code from a result")));
    };
    let text = |key: &str| match entry.at(key) {
        Value::List(both) => both.get(usize::from(!pick("", "en").is_empty())).and_then(Value::text).unwrap_or_default(),
        one => one.text().unwrap_or_default(),
    };
    let (title, why, fix, example) = (text("title"), text("why"), text("fix"), text("example").trim_matches('\n'));
    let indented: Vec<_> = example.lines().map(|line| if line.is_empty() { String::new() } else { format!("  {line}") }).collect();
    report.summary = format!("{code} {title}");
    report.text = say!("原因: {why}\n直し方: {fix}\n例:\n{}", "Cause: {why}\nFix: {fix}\nExample:\n{}", indented.join("\n"));
    let mut data = table([("code", code.as_str().into()), ("title", title.into()), ("why", why.into()), ("fix", fix.into()), ("example", example.into())]);
    if let Some(reason) = not_yet(&code) {
        report.text = say!("今は動かない: {reason}\n{}", "Does not run now: {reason}\n{}", report.text);
        data.set("not_yet", reason.into());
    }
    report.extra.push(("check", data));
    Ok(())
}
