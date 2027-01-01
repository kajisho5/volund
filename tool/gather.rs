//! volund gather: the reports that `temper` wrote on several computers, as one table for each product (docs/spec.md 16.4).
//! Whatever cannot be decided stays undecided. Nothing that was skipped, is missing or cannot be told apart counts as the same

use crate::cli::{Args, Opt};
use crate::files::from;
use crate::json;
use crate::report::{Done, FAILED, Problem, Report, Stop, USAGE};
use crate::text::{pick, say};
use crate::value::{Value, table};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn options() -> Vec<Opt> {
    vec![
        Opt::flag("REPORT", pick("temper が書いた report.json。フォルダなら、その中の全部", "a report.json that temper wrote, or a folder with some of them")).many(),
        Opt::value("--expect", "linux-x86_64", pick("そろっているはずの環境（OS-CPU）。並べて書ける", "the systems that have to be there (system-cpu); more than one is fine")).many(),
    ]
}

/// The result of one check
#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Passed,
    Failed,
    Skipped,
}
#[derive(Clone, Debug)]
struct Check {
    code: String,
    state: State,
    reason: String, // why it was skipped, or what was found
    same: Option<bool>, // S14: to the last bit, or only within the limit. None if the report does not say
}
/// What one computer found out about one format at one sample rate
#[derive(Clone, Debug)]
struct Row {
    place: String,
    format: String,
    rate: i64, // 0 for the official checkers
    checks: Vec<Check>,
}
/// One product in one report
#[derive(Clone, Debug)]
struct Entry {
    id: String,
    version: String,
    engine: String, // empty if it is not known
    songs: String,  // the same
    place: String,
    formats: Vec<String>, // those that this system has to have
    rows: Vec<Row>,
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let words = args.texts("REPORT");
    if words.is_empty() {
        let fix = "volund gather reports/";
        return report.stop(USAGE, Problem::new("usage", pick("どの報告を集めるかが書かれていない", "no reports are named")).fix(fix));
    }
    let (mut paths, mut found) = (Vec::new(), Vec::new());
    for word in &words {
        let path = args.root.join(word);
        if path.is_dir() {
            find(&path, &mut found).or_else(|why| report.stop(USAGE, Problem::new("usage", say!("{word} を読めない", "{word} cannot be read")).why(why.to_string())))?;
        } else {
            paths.push(path);
        }
    }
    // In a folder there can be other files too, such as the records next to the plug-ins. What is broken is told even so
    found.retain(|path| fs::read_to_string(path).ok().and_then(|text| json::read(&text)).is_none_or(|top| top.at("command").text() == Some("temper")));
    paths.extend(found);
    paths.sort();
    paths.dedup();
    let (mut entries, mut lost) = (Vec::new(), 0);
    for path in &paths {
        let read = fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|text| entries_of(&text));
        match read {
            Ok(more) => entries.extend(more),
            Err(why) => {
                lost += 1;
                let title = pick("報告を読めないので、数に入れていない", "this report cannot be read, so it is not counted");
                report.problem(Problem::new("gather", title).at(from(&args.root, path), None).why(why));
            }
        }
    }
    if entries.is_empty() {
        let title = pick("集める報告が 1 つもない", "there is no report to gather");
        report.problem(Problem::new("gather", title).expected("build/temper/report.json"));
        report.summary = title.to_string();
        return Err(Stop(FAILED));
    }
    let places = args.texts("--expect").into_iter().chain(entries.iter().map(|one| one.place.clone())).collect::<BTreeSet<_>>();
    let ids: BTreeSet<_> = entries.iter().map(|one| one.id.clone()).collect();
    let (mut data, mut text, mut counts) = (Vec::new(), Vec::new(), [0; 4]);
    for id in ids {
        let mine: Vec<&Entry> = entries.iter().filter(|one| one.id == id).collect();
        let result = judge(&mine, &places, lost);
        counts[result.verdict as usize] += 1;
        text.push(result.text(&id));
        for (key, what) in &result.reasons {
            let problem = Problem::new("gather", format!("{id}: {what}"));
            // a check that nobody could run is told, but it is not a mistake
            report.problem(if *key == "skipped" { problem.warning() } else { problem });
        }
        data.push(result.data(&id));
    }
    let [same, limit, failed, open] = counts;
    report.summary = say!(
        "{} 製品、{} 環境：1 ビットも違わない {same}、許した差の中 {limit}、不合格 {failed}、決められない {open}",
        "{} products on {} systems: {same} bit-identical, {limit} within the limit, {failed} failed, {open} undecided",
        data.len(),
        places.len()
    );
    report.text = text.join("\n");
    report.extra = vec![("systems", places.into_iter().collect::<Vec<_>>().into()), ("products", Value::List(data)), ("unreadable", lost.into())];
    Ok(())
}

/// Every .json in the folder and in those inside it. Artifacts of a CI each have a folder of their own
fn find(folder: &Path, into: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for path in crate::files::list(folder)? {
        if path.is_dir() {
            find(&path, into)?;
        } else if path.extension().is_some_and(|end| end == "json") {
            into.push(path);
        }
    }
    Ok(())
}

// ---- Reading one ----

fn entries_of(text: &str) -> Result<Vec<Entry>, String> {
    let top = json::read(text).ok_or_else(|| pick("JSON ではない", "it is not JSON").to_string())?;
    if top.at("command").text() != Some("temper") || !matches!(top.at("results"), Value::List(_)) {
        return Err(pick("volund temper の report.json ではない", "it is not a report.json of volund temper").into());
    }
    let (Some(system), Some(cpu)) = (top.at("system").text(), top.at("cpu").text()) else {
        return Err(pick("どの OS と CPU の結果かが書かれていない。新しい VOLUND で temper をやり直す", "it does not say which system and CPU it is from; run temper again with a newer VOLUND").into());
    };
    let place = format!("{system}-{cpu}");
    let products = top.at("products").list();
    let formats: Vec<String> = top.at("formats").list().iter().filter_map(|one| one.text().map(str::to_string)).collect();
    let word = |one: &Value, key: &str| one.at(key).text().unwrap_or_default().to_string();
    let mut out = Vec::new();
    for product in products {
        let folder = word(product, "folder");
        let id = product.at("id").text().ok_or("products.id")?.to_string();
        let mut rows: Vec<Row> = Vec::new();
        for one in top.at("results").list().iter().filter(|one| word(one, "product") == folder) {
            let state = match one.at("state").text() {
                Some("passed") => State::Passed,
                Some("failed") => State::Failed,
                Some("skipped") => State::Skipped,
                _ => return Err(say!("知らない結果がある：{}", "unknown result: {}", one.line())),
            };
            let (format, rate) = (word(one, "format"), one.at("rate").whole().unwrap_or(0));
            let same = one.at("same").text().map(|how| how == "bits");
            let reason = if state == State::Failed { format!("{}: {}", word(one, "title"), word(one, "found")) } else { word(one, "title") };
            let check = Check { code: word(one, "code"), state, reason, same };
            match rows.iter_mut().find(|row| row.format == format && row.rate == rate) {
                Some(row) => row.checks.push(check),
                None => rows.push(Row { place: place.clone(), format, rate, checks: vec![check] }),
            }
        }
        // The settings are not checked in any format. What was wrong there is only in the list of problems
        let seen: BTreeSet<String> = rows.iter().flat_map(|row| &row.checks).filter(|one| one.state == State::Failed).map(|one| one.code.clone()).collect();
        let wrong = top.at("problems").list().iter().filter(|one| one.at("severity").text() == Some("error"));
        let belongs = |one: &Value| {
            let file = word(one.at("where"), "file");
            let is_in = |folder: &str| file == folder || file.starts_with(&format!("{folder}/")); // without a file, it is only the folder
            folder.is_empty() || is_in(&folder) || !products.iter().any(|other| is_in(&word(other, "folder")))
        };
        let more = wrong.filter(|one| !seen.contains(&word(one, "code")) && belongs(one));
        let more: Vec<Check> = more.map(|one| Check { code: word(one, "code"), state: State::Failed, reason: word(one, "title"), same: None }).collect();
        if !more.is_empty() {
            rows.push(Row { place: place.clone(), format: String::new(), rate: 0, checks: more });
        }
        out.push(Entry { id, version: word(product, "version"), engine: word(product, "engine"), songs: word(product, "songs"), place: place.clone(), formats: formats.clone(), rows });
    }
    if out.is_empty() {
        return Err(pick("どの製品の結果かが書かれていない", "it does not say which product it is about").into());
    }
    Ok(out)
}

// ---- Deciding ----

#[derive(Clone, Copy, Debug, PartialEq)]
enum Verdict {
    Same,
    WithinLimit,
    Failed,
    Undecided,
}
struct Judged {
    verdict: Verdict,
    reasons: Vec<(&'static str, String)>,
    versions: Vec<String>,
    rows: Vec<Row>,
}

fn unique<'a>(all: impl Iterator<Item = &'a str>) -> Vec<String> {
    all.collect::<BTreeSet<_>>().into_iter().map(str::to_string).collect()
}

fn judge(entries: &[&Entry], places: &BTreeSet<String>, lost: usize) -> Judged {
    let mut reasons: Vec<(&'static str, String)> = Vec::new();
    let mut add = |key: &'static str, what: String| {
        if !reasons.iter().any(|one| one.1 == what) {
            reasons.push((key, what));
        }
    };
    let rows: Vec<Row> = entries.iter().flat_map(|one| one.rows.clone()).collect();
    for row in &rows {
        for one in row.checks.iter().filter(|one| one.state == State::Failed) {
            add("failed", format!("{} {} {}", row.name(), one.code, one.reason));
        }
    }
    // Is it the same product everywhere, with the same songs?
    for (name, get) in [("engine", (|one| &one.engine) as fn(&Entry) -> &String), ("songs", |one| &one.songs)] {
        let without = unique(entries.iter().filter(|one| get(one).is_empty()).map(|one| one.place.as_str()));
        // Where nothing is on record there is no number either. That S14 was skipped is told below
        let is_new = name == "songs" && entries.iter().all(|one| one.songs.is_empty()) && !rows.iter().any(|row| row.songs().is_some_and(|songs| songs != "skipped"));
        if !without.is_empty() && !is_new {
            let what = if name == "engine" { pick("音の番号（engine）", "the number of the sound (engine)") } else { pick("基準の曲の番号（songs）", "the number of the songs on record (songs)") };
            add("unidentified", say!("{} の報告に{what}がないので、同じものか分からない", "the report from {} does not have {what}, so nobody can say whether it is the same thing", without.join(", ")));
        }
        let all = unique(entries.iter().map(|one| get(one).as_str()).filter(|text| !text.is_empty()));
        if all.len() > 1 && name == "engine" {
            add("other_source", pick("環境によって、音の番号（engine）が違う。別のソースの結果を比べることになる", "the number of the sound (engine) is not the same on every system, so these are results of different sources").into());
        } else if all.len() > 1 {
            add("other_songs", pick("環境によって、基準の曲が違う", "the songs on record are not the same on every system").into());
        }
    }
    // Is anything missing?
    if lost > 0 {
        add("missing", say!("読めない報告が {lost} 個ある", "{lost} reports cannot be read"));
    }
    let named = entries.iter().flat_map(|one| &one.formats).map(String::as_str);
    let formats = unique(rows.iter().map(|row| row.format.as_str()).filter(|format| !format.is_empty()).chain(named));
    // An AU exists only on macOS
    let has = |place: &str, format: &str| format != "au" || place.starts_with("macos-");
    for place in places {
        let count = entries.iter().filter(|one| one.place == *place).count();
        if count == 0 {
            add("missing", say!("{place} の報告がない", "there is no report from {place}"));
            continue;
        }
        if count > 1 {
            add("twice", say!("{place} の報告が {count} 個ある", "there are {count} reports from {place}"));
        }
        for format in formats.iter().filter(|format| has(place, format)) {
            let here = |row: &&Row| row.place == *place && row.format == *format;
            if !rows.iter().any(|row| here(&row)) {
                add("missing", say!("{place} に {format} の結果がない", "there is no result for {format} from {place}"));
                continue;
            }
            // what another computer looked at, and this one did not
            let of = |row: &Row| row.checks.iter().map(|one| (one.code.clone(), row.rate)).collect::<Vec<_>>();
            let all: BTreeSet<_> = rows.iter().filter(|row| row.format == *format).flat_map(of).collect();
            let mine: BTreeSet<_> = rows.iter().filter(here).flat_map(of).collect();
            let gone = all.difference(&mine).map(|(code, _)| code.as_str());
            let gone = unique(gone);
            // after a failure the other rates are not tested, so they say nothing new
            if !gone.is_empty() && !rows.iter().filter(here).flat_map(|row| &row.checks).any(|one| one.state == State::Failed) {
                add("missing", say!("{place} の {format} に、{} の結果がない", "{} is missing for {format} from {place}", gone.join(", ")));
            }
        }
    }
    // The songs
    let songs: Vec<(&Row, &Check)> = rows.iter().flat_map(|row| row.checks.iter().filter(|one| one.code == "S14").map(move |one| (row, one))).collect();
    if songs.is_empty() {
        add("skipped", pick("S14（前のバージョンの曲）の結果がない", "there is no result for S14 (songs from previous versions)").into());
    }
    let mut within = false;
    for (row, one) in songs {
        match (one.state, one.same) {
            (State::Passed, Some(true)) | (State::Failed, _) => {}
            (State::Passed, Some(false)) => within = true,
            (State::Passed, None) => add("unidentified", say!("{} の S14 に、1 ビットも違わないかどうかが書かれていない", "S14 from {} does not say whether it was the same to the last bit", row.name())),
            (State::Skipped, _) => add("skipped", say!("S14 を見ていない（{}）：{}", "S14 was skipped ({}): {}", row.name(), one.reason)),
        }
    }
    let verdict = match () {
        () if reasons.iter().any(|one| one.0 == "failed") => Verdict::Failed,
        () if !reasons.is_empty() => Verdict::Undecided,
        () if within => Verdict::WithinLimit,
        () => Verdict::Same,
    };
    Judged { verdict, reasons, versions: unique(entries.iter().map(|one| one.version.as_str())), rows }
}

// ---- Telling ----

impl Row {
    fn name(&self) -> String {
        [self.place.clone(), self.format.clone()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" ")
    }
    fn of(&self, state: State) -> impl Iterator<Item = &Check> {
        self.checks.iter().filter(move |one| one.state == state)
    }
    fn songs(&self) -> Option<&'static str> {
        let one = self.checks.iter().find(|one| one.code == "S14")?;
        Some(match (one.state, one.same) {
            (State::Failed, _) => "failed",
            (State::Skipped, _) => "skipped",
            (State::Passed, Some(true)) => "bit_identical",
            (State::Passed, Some(false)) => "within_limit",
            (State::Passed, None) => "unknown",
        })
    }
    fn data(&self) -> Value {
        let list = |state| Value::List(self.of(state).map(|one| table([("code", one.code.as_str().into()), ("reason", one.reason.as_str().into())])).collect());
        let mut out = table([("system", self.place.as_str().into()), ("format", self.format.as_str().into())]);
        if self.rate > 0 {
            out.set("rate", (self.rate as usize).into());
        }
        out.set("passed", self.of(State::Passed).count().into());
        out.set("failed", list(State::Failed));
        out.set("skipped", list(State::Skipped));
        if let Some(songs) = self.songs() {
            out.set("songs", songs.into());
        }
        out
    }
}
impl Judged {
    fn data(&self, id: &str) -> Value {
        let result = match self.verdict {
            Verdict::Same => "bit_identical",
            Verdict::WithinLimit => "within_limit",
            Verdict::Failed => "failed",
            Verdict::Undecided => "undecided",
        };
        let reasons = self.reasons.iter().map(|(key, what)| table([("kind", (*key).into()), ("text", what.as_str().into())])).collect();
        let rows = self.rows.iter().map(Row::data).collect();
        table([("id", id.into()), ("versions", self.versions.clone().into()), ("result", result.into()), ("reasons", Value::List(reasons)), ("runs", Value::List(rows))])
    }
    /// One line for the product, and one for each system and format. The other sample rates are only in the JSON, unless something failed there
    fn text(&self, id: &str) -> String {
        let what = match self.verdict {
            Verdict::Same => pick("1 ビットも違わない", "bit-identical"),
            Verdict::WithinLimit => pick("許した差の中", "within the limit"),
            Verdict::Failed => pick("不合格", "failed"),
            Verdict::Undecided => pick("決められない", "undecided"),
        };
        let mut out = vec![format!("{id} {}: {what}", self.versions.join(", "))];
        let shown = |row: &&Row| row.songs().is_some() || row.of(State::Failed).count() > 0;
        let wide = self.rows.iter().map(|row| row.name().len()).max().unwrap_or(0);
        for row in self.rows.iter().filter(shown) {
            let count = |state| row.of(state).count();
            let songs = match row.songs() {
                Some("bit_identical") => pick("曲は 1 ビットも違わない", "songs bit-identical"),
                Some("within_limit") => pick("曲は許した差の中", "songs within the limit"),
                Some("failed") => pick("曲の音が違う", "songs differ"),
                Some("skipped") => pick("曲は見ていない", "songs skipped"),
                _ => pick("曲は分からない", "songs unknown"),
            };
            let rate = if row.rate > 0 { format!("{} Hz", row.rate) } else { String::new() };
            let (passed, failed, skipped) = (count(State::Passed), count(State::Failed), count(State::Skipped));
            out.push(say!("  {:wide$}  {rate:>9}  合格 {passed}、不合格 {failed}、未実施 {skipped}、{songs}", "  {:wide$}  {rate:>9}  {passed} passed, {failed} failed, {skipped} skipped, {songs}", row.name()));
        }
        out.join("\n")
    }
}
