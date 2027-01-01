//! The record of numbers (volund.lock). The rules are in docs/spec.md, chapter 4

use crate::files;
use crate::git::{self, git};
use crate::hash::{hex, sha256, uuid};
use crate::project::{self, Param, Project};
use crate::report::{Done, FAILED, Problem, Report, Stop};
use crate::rules::{Rule, Source, choice, flag, is_text, outside, shown, text};
use crate::text::{pick, say};
use crate::value::Value;
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub const FILE: &str = "volund.lock";
const FORMAT: i64 = 1;

pub struct Lock {
    pub numbers: HashMap<String, i64>, // id of the knob → number
    ids: Ids,
}

/// The numbers of the product: name and value
type Ids = Vec<(&'static str, String)>;

impl Lock {
    /// A number of the product: vst3, au_type, au_subtype, aax_product
    pub fn id(&self, name: &str) -> &str {
        find(&self.ids, name).unwrap_or_default()
    }
}

fn find<'a>(ids: &'a Ids, name: &str) -> Option<&'a str> {
    ids.iter().find(|id| id.0 == name).map(|id| id.1.as_str())
}

// ---- The numbers of the product ----
// They are decided by plugin.id alone. Changing the formulas would change the numbers of products already released, so they never change

/// A 4-character code. The first character is a capital, to fit the rule of AU (at least one capital)
pub fn code(seed: &str) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut n = sha256(seed.as_bytes())[..8].iter().fold(0_u64, |n, &byte| n << 8 | u64::from(byte));
    let mut next = |count: usize| {
        let letter = LETTERS[(n % count as u64) as usize];
        n /= count as u64;
        char::from(letter)
    };
    [26, LETTERS.len(), LETTERS.len(), LETTERS.len()].map(&mut next).iter().collect()
}

/// The kind of the AU: effect, effect that also takes notes, instrument, notes only
fn au_type(project: &Project) -> &'static str {
    match (project.instrument, project.notes) {
        _ if project.silent => "aumi",
        (true, _) => "aumu",
        (false, true) => "aumf",
        _ => "aufx",
    }
}

/// The number that VST3 knows a product by
pub fn vst3_id(id: &str) -> String {
    hex(&uuid(&format!("volund:{id}")))
}

fn product_ids(project: &Project) -> Ids {
    let id = &project.id;
    let [product, mono, mut stereo] = ["", ":mono", ":stereo"].map(|part| code(&format!("{id}{part}")));
    if stereo == mono {
        stereo = code(&format!("{id}:stereo2")); // if they were the same, AAX could not tell mono from stereo
    }
    vec![
        ("plugin", id.to_string()),
        ("maker", project.maker_code.clone()),
        ("vst3", vst3_id(id)),
        ("au_type", au_type(project).to_string()),
        ("au_subtype", product.clone()),
        ("aax_product", product),
        ("mono", mono),
        ("stereo", stereo),
    ]
}

// ---- The file ----

/// The contents of volund.lock
#[derive(Default)]
struct Record {
    ids: Ids,
    params: Vec<Entry>,
    saved: Vec<Row>,
    ports: Ports,
}

/// The ids of the `[[output]]` and the `[[sidechain]]` tables, in their order. Songs of VST3 and AU know them only by their place in the list
type Ports = [Vec<String>; 2];
const PORTS: [&str; 2] = ["output", "sidechain"];
/// The ids of the product now
fn ports(project: &Project) -> Ports {
    [&project.outputs, &project.sidechains].map(|list| list.iter().map(|port| port.id.clone()).collect())
}

impl Record {
    fn row(&self, id: &str) -> Option<&Row> {
        self.saved.iter().find(|row| row.id == id)
    }
    fn param(&self, id: &str) -> Option<&Entry> {
        self.params.iter().find(|entry| entry.id == id)
    }
    /// Does other have every row of this one?
    fn has_rows_of(&self, other: &Record) -> bool {
        self.saved.iter().all(|row| other.row(&row.id).is_some_and(|there| there.count == row.count))
    }
    /// Does this one begin with the outputs and the side-chains of other?
    fn has_ports_of(&self, other: &Record) -> bool {
        self.ports.iter().zip(&other.ports).all(|(here, there)| here.starts_with(there))
    }
    /// Of the knobs here, those that are not in other or have another number there
    fn moved(&self, other: &Record) -> Vec<&str> {
        let differs = |entry: &&Entry| other.param(&entry.id).is_none_or(|here| here.n != entry.n);
        self.params.iter().filter(differs).map(|entry| entry.id.as_str()).collect()
    }
}

/// The record of one `[[saved]]`. Its numbers are saved under the id, and with another count they cannot be read
#[derive(Clone)]
struct Row {
    id: String,
    count: usize,
    retired: bool,
}

/// The record of one knob
#[derive(Clone)]
struct Entry {
    n: i64,
    id: String,
    kind: Kind,
    retired: bool,
}

/// What changes the meaning of saved automation when it changes
#[derive(Clone)]
enum Kind {
    Step { count: usize, steps: Vec<String> },
    Range { min: f64, max: f64, curve: String, k: Option<f64> },
}

impl Kind {
    fn of(p: &Param) -> Kind {
        if !p.steps.is_empty() {
            return Kind::Step { count: p.steps.len(), steps: p.steps.clone() };
        }
        let bent = matches!(p.curve.as_str(), "skew" | "symlog");
        Kind::Range { min: p.min, max: p.max, curve: p.curve.clone(), k: bent.then_some(p.k) }
    }

    /// The items written into the record
    fn items(&self) -> Vec<(&'static str, Value)> {
        match self {
            Kind::Step { count, steps } if steps.is_empty() => vec![("kind", "step".into()), ("count", (*count).into())],
            Kind::Step { count, steps } => vec![("kind", "step".into()), ("count", (*count).into()), ("steps", steps.clone().into())],
            Kind::Range { min, max, curve, k } => {
                let mut items = vec![("kind", "range".into()), ("min", (*min).into()), ("max", (*max).into()), ("curve", curve.as_str().into())];
                items.extend(k.map(|k| ("k", k.into())));
                items
            }
        }
    }

    /// When self, the record, has changed to now: (the value now, the recorded value). None if the meaning has not changed.
    /// For steps, only correcting a name and adding at the end are accepted
    fn changes(&self, now: &Kind) -> Option<(String, String)> {
        if let (Kind::Step { count: before, steps: old }, Kind::Step { count, steps: new }) = (self, now)
            && before <= count
        {
            let place = |steps: &[String], step| steps.iter().position(|other| other == step);
            let (from, to, step) = old.iter().enumerate().find_map(|(i, step)| Some((i, place(new, step).filter(|&at| at != i)?, step)))?;
            let nth = |i: usize| say!("{step} が {} 番目", "{step} is number {}", i + 1);
            return Some((nth(to), nth(from)));
        }
        let (old, new) = (self.items(), now.items());
        let find = |items: &[(&str, Value)], key: &str| items.iter().find(|item| item.0 == key).map(|item| item.1.clone());
        let mut keys = vec!["kind", "min", "max", "curve", "k", "count"];
        keys.retain(|key| find(&old, key) != find(&new, key));
        let list = |items: &[(&str, Value)]| {
            keys.iter().filter_map(|key| find(items, key).map(|value| format!("{key} = {value}"))).collect::<Vec<_>>().join(", ")
        };
        (!keys.is_empty()).then(|| (list(&new), list(&old)))
    }
}

fn ids() -> Vec<Rule> {
    let four = |key| {
        let test = |value: &Value| value.text().is_some_and(|text| text.len() == 4 && text.bytes().all(|b| b.is_ascii_alphanumeric()));
        Rule::new(key, pick("4 文字のコード", "a 4-character code"), "\"FiBl\"", test)
    };
    let hex = |value: &Value| value.text().is_some_and(|text| text.len() == 32 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    let vst3 = Rule::new("vst3", pick("16 進の 32 桁", "32 hexadecimal digits"), "\"0123456789abcdef0123456789abcdef\"", hex);
    vec![text("plugin", 128, "com.example.first-blade"), four("maker"), vst3, four("au_type"), four("au_subtype"), four("aax_product"), four("mono"), four("stereo")]
}
fn param() -> Vec<Rule> {
    let number = |key| Rule::new(key, pick("有限の数", "a finite number"), "0.0", |value| value.number().is_some_and(f64::is_finite));
    let whole = |value: &Value| value.whole().unwrap_or_default();
    let names = |value: &Value| !value.list().is_empty() && value.list().iter().all(|one| is_text(one, 64));
    vec![
        Rule::new("n", pick("1 以上の整数", "a whole number from 1"), "1", move |value| (1..1 << 31).contains(&whole(value))).need(),
        text("id", 64, "drive").need(),
        choice("kind", &["step", "range"]).need(),
        Rule::new("count", pick("段階の数", "the number of steps"), "2", move |value| (2..1 << 31).contains(&whole(value))),
        Rule::new("steps", pick("段階の名前", "the names of the steps"), "[\"Off\", \"On\"]", names),
        number("min"),
        number("max"),
        choice("curve", &["lin", "log", "skew", "symlog", "fader"]),
        number("k"),
        flag("retired", false),
    ]
}

fn saved() -> Vec<Rule> {
    let count = Rule::new("count", pick("1 以上の整数", "a whole number from 1"), "64", |value| value.whole().is_some_and(|n| (1..1 << 31).contains(&n)));
    vec![text("id", 64, "profile").need(), count.need(), flag("retired", false)]
}

fn parse(raw: &[u8], report: &mut Report) -> Done<Record> {
    let fix = say!(
        "手で直さず、コミットしてあるものに戻す：git checkout HEAD -- {FILE}。コミットしたことがなく、まだ誰にも配っていないなら、消してもう一度実行する",
        "do not edit it; restore the committed one: git checkout HEAD -- {FILE}. \
         If it was never committed and you never handed out the product, delete it and run this again"
    );
    // when 2 branches have both added a knob
    if let Some(row) = raw.split(|&b| b == b'\n').position(|row| row.starts_with(b"<<<<<<<")) {
        let fix = say!(
            "公開しているほうの記録を残して、もう一度実行する。main へ取り込むときと rebase は git checkout --ours {FILE}、\
             main を取り込むときは --ours でなく --theirs。足りない番号は volund が付ける",
            "keep the record of the released branch, then run this again: git checkout --ours {FILE} when merging into main or rebasing, \
             --theirs instead of --ours when merging main into a branch; volund adds the missing numbers"
        );
        report.problem(Problem::new("C03", say!("{FILE} に、マージの衝突が残っている", "{FILE} has unresolved merge conflicts")).at(FILE, row + 1).fix(fix));
        return Err(Stop(FAILED));
    }
    let (mut source, top) = Source::open(FILE, raw, report, "C03", Some(fix)).map_err(|_| Stop(FAILED))?;
    let top = outside(&top);
    let version = top.data.get("format");
    if version != Some(&Value::Whole(FORMAT)) {
        if version.and_then(Value::whole) > Some(FORMAT) {
            source.fix = Some(say!("volund を新しいバージョンにする", "update volund"));
        }
        let mut problem = Problem::new("", say!("{FILE} の形式を読めない", "unknown format of {FILE}")).expected(format!("format = {FORMAT}"));
        problem.found = version.map(shown);
        source.bad(&top, "format", problem);
        return Err(Stop(FAILED));
    }
    source.unknown(&top, &["format", "ids", "param", "saved", "output", "sidechain"]);
    let table = source.table(&top, "ids");
    let native = source.table(&table, "aax_native");
    let (mut plain, codes) = (ids(), ids().split_off(6));
    plain.truncate(6);
    plain.push(Rule::new("aax_native", "", "", |_| true));
    let read = [source.read(&table, &plain), source.read(&native, &codes)];
    let mut record = Record::default();
    for Rule { key, .. } in ids() {
        record.ids.extend(read.iter().find_map(|read| read.at(key).text()).map(|value| (key, value.to_string())));
    }
    let rules = param();
    for table in source.tables(&top, "param") {
        let v = source.read(&table, &rules);
        let step = v.at("kind").text() == Some("step");
        for rule in rules.iter().filter(|rule| if step { rule.key == "count" } else { matches!(rule.key, "min" | "max" | "curve") }) {
            if !table.data.has(rule.key) {
                source.lack(&table, rule, "");
            }
        }
        let (Some(n), Some(id)) = (v.at("n").whole(), v.at("id").text()) else { continue };
        if record.params.iter().any(|entry| entry.n == n || entry.id == id) {
            let title = say!("{FILE} に、同じ番号か id が 2 つある", "repeated number or id in {FILE}");
            source.bad(&table, "n", Problem::new("", title).found(format!("n = {n}, id = {id}")));
        }
        let number = |key| v.at(key).number();
        let kind = if step {
            let steps = v.at("steps").list().iter().filter_map(Value::text).map(str::to_string).collect();
            Kind::Step { count: v.at("count").whole().unwrap_or_default() as usize, steps }
        } else {
            let curve = v.at("curve").text().unwrap_or_default().to_string();
            Kind::Range { min: number("min").unwrap_or_default(), max: number("max").unwrap_or_default(), curve, k: number("k") }
        };
        record.params.push(Entry { n, id: id.to_string(), kind, retired: v.at("retired").flag() == Some(true) });
    }
    let rules = saved();
    for table in source.tables(&top, "saved") {
        let v = source.read(&table, &rules);
        let (Some(id), Some(count)) = (v.at("id").text(), v.at("count").whole()) else { continue };
        if record.row(id).is_some() {
            let title = say!("{FILE} に、同じ番号か id が 2 つある", "repeated number or id in {FILE}");
            source.bad(&table, "id", Problem::new("", title).found(format!("id = {id}")));
        }
        record.saved.push(Row { id: id.to_string(), count: count as usize, retired: v.at("retired").flag() == Some(true) });
    }
    for (name, list) in PORTS.iter().zip(&mut record.ports) {
        for table in source.tables(&top, name) {
            let v = source.read(&table, &[text("id", 64, "snare").need()]);
            let Some(id) = v.at("id").text() else { continue };
            if list.iter().any(|other| other == id) {
                let title = say!("{FILE} に、同じ番号か id が 2 つある", "repeated number or id in {FILE}");
                source.bad(&table, "id", Problem::new("", title).found(format!("id = {id}")));
            }
            list.push(id.to_string());
        }
    }
    if source.errors > 0 { Err(Stop(FAILED)) } else { Ok(record) }
}

/// The record at hand. Empty if there is none yet
fn read(root: &Path, report: &mut Report) -> Done<Record> {
    match fs::read(root.join(FILE)) {
        Ok(raw) => parse(&raw, report),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Record::default()),
        Err(e) => {
            report.problem(Problem::new("C03", say!("{FILE} を読めない", "cannot read {FILE}")).at(FILE, None).why(e.to_string()));
            Err(Stop(FAILED))
        }
    }
}

/// The record committed to git. This is the one to protect. Outside git it is None, and everything at hand is protected
fn committed(root: &Path, here: &Record) -> Option<Record> {
    if !git::is_inside(root) {
        return None;
    }
    let mut sides = Vec::new();
    for side in ["HEAD", "MERGE_HEAD"] {
        // MERGE_HEAD exists only while another branch is being merged
        if let Some(raw) = git(root, &["show", &format!("{side}:./{FILE}")]) {
            sides.push(parse(&raw, &mut Report::new("check")).ok()?); // if a broken one was committed, protects the one at hand
        }
    }
    // if numbers clash during a merge, protects the side that a person chose to keep at hand
    let fits: Vec<usize> = (0..sides.len()).filter(|i| sides[*i].moved(here).is_empty()).collect();
    // The knobs fit both sides? Then the rows, the outputs and the side-chains tell, if nobody has changed them since
    let others = |i: &usize| u8::from(sides[*i].has_rows_of(here)) + u8::from(here.has_ports_of(&sides[*i]));
    let chosen = fits.iter().copied().rev().max_by_key(others).unwrap_or(0); // of two that fit as well, the first
    if sides.is_empty() {
        return Some(Record::default());
    }
    let mut kept = sides.swap_remove(chosen);
    for side in sides {
        // the rows that only the other side has. They have no number that could clash
        for row in side.saved {
            if kept.row(&row.id).is_none() {
                kept.saved.push(row);
            }
        }
        // what the other side added after the same ones
        for (kept, other) in kept.ports.iter_mut().zip(side.ports) {
            if other.starts_with(kept) {
                *kept = other;
            }
        }
    }
    Some(kept)
}

fn content(ids: &Ids, params: &[Entry], saved: &[Row], ports: &Ports) -> String {
    let mut out = format!("# Written by volund. Do not edit it; commit it together with volund.toml\nformat = {FORMAT}\n\n[ids]\n");
    for (i, (key, value)) in ids.iter().enumerate() {
        if i == 6 {
            out += "\n[ids.aax_native]\n";
        }
        let width = if i < 6 { 11 } else { 6 };
        out += &format!("{key:<width$} = {}\n", Value::from(value.as_str()));
    }
    for Entry { n, id, kind, retired } in params {
        out += "\n[[param]]\n";
        let mut items = vec![("n", Value::Whole(*n)), ("id", id.as_str().into())];
        items.extend(kind.items());
        items.extend(retired.then_some(("retired", true.into())));
        for (key, value) in items {
            out += &format!("{key:<5} = {value}\n");
        }
    }
    for Row { id, count, retired } in saved {
        out += &format!("\n[[saved]]\nid    = {}\ncount = {count}\n", Value::from(id.as_str()));
        if *retired {
            out += "retired = true\n";
        }
    }
    for (name, list) in PORTS.iter().zip(ports) {
        list.iter().for_each(|id| out += &format!("\n[[{name}]]\nid = {}\n", Value::from(id.as_str())));
    }
    out
}

fn write(root: &Path, content: &str, report: &mut Report) -> Done<()> {
    let path = root.join(FILE);
    let path = fs::canonicalize(&path).unwrap_or(path); // if it is a link, the link stays and what it points to is written
    let same = |now: String| now.replace("\r\n", "\n") == content; // git may change the line endings when it checks a file out
    if fs::read_to_string(&path).is_ok_and(same) {
        return Ok(());
    }
    files::put(&path, content.as_bytes(), false).map(|_| ()).map_err(|trouble| {
        report.problem(Problem::new("C03", say!("{FILE} を書けない", "cannot write {FILE}")).at(FILE, None).why(trouble.why.to_string()));
        Stop(FAILED)
    })
}

// ---- Giving numbers ----

/// How to report changes that break compatibility
struct Breaks {
    force: bool, // a person accepted it with volund check --break
    in_git: bool,
}

impl Breaks {
    /// undo is how to put it back. accepted is whether the volund.lock at hand already matches this change
    fn tell(&self, report: &mut Report, problem: Problem, undo: &str, accepted: bool) {
        if self.force {
            let fix = pick("人が認めたので、記録を書き直した。volund.toml と一緒にコミットする", "accepted by a person and recorded; commit it together with volund.toml");
            return report.problem(problem.fix(fix).warning());
        }
        let mut fix = undo.to_string();
        if accepted {
            fix += pick("。人が volund check --break で認めたものなら、コミットする", ". If a person accepted it with volund check --break, commit it");
        } else {
            if !self.in_git {
                fix += &say!(
                    "。まだ誰にも配っていないなら、{FILE} を消してもう一度実行する",
                    ". If you never handed out the product, delete {FILE} and run this again"
                );
            }
            fix += pick("。どうしても変えるなら、人が volund check --break を実行する", ". To change it anyway, a person must run volund check --break");
        }
        report.problem(problem.fix(fix));
    }
}

/// Gives numbers to new knobs and writes them to volund.lock. Changes that break compatibility are reported as C03, and nothing is written.
///
/// A record that is not committed yet is not used by anyone, so it is rewritten freely.
/// force is for when a person accepted it with volund check --break. Breaking changes are written too, and stay as a warning
pub fn update(project: &Project, report: &mut Report, force: bool) -> Done<Lock> {
    let here = read(&project.root, report)?;
    let saved = committed(&project.root, &here);
    let breaks = Breaks { force, in_git: saved.is_some() };
    let kept = saved.as_ref().unwrap_or(&here);
    let before = report.errors();

    let mut ids = if kept.ids.is_empty() { &here.ids } else { &kept.ids }.clone();
    if let Some(recorded) = find(&ids, "plugin").filter(|id| *id != project.id) {
        if !kept.ids.is_empty() {
            let problem = Problem::new("C03", say!("{FILE} は、別の plugin.id の記録", "{FILE} belongs to another plugin.id"))
                .at(FILE, None)
                .found(&project.id)
                .expected(recorded)
                .why(pick(
                    "製品の番号が変わり、曲に入っているプラグインが見つからなくなる",
                    "the product ids would change, and songs would no longer find the plug-in",
                ));
            breaks.tell(report, problem, pick("plugin.id を元に戻す", "restore plugin.id"), find(&here.ids, "plugin") == Some(&project.id));
        }
        ids.clear();
    }
    let maker = find(&kept.ids, "maker").unwrap_or(&project.maker_code);
    if !ids.is_empty() && maker != project.maker_code {
        // AU and AAX tell plug-ins apart by the pair of maker code and product code
        let problem = Problem::new("C03", say!("maker.code が、{FILE} の記録と違う", "maker.code differs from the record in {FILE}"))
            .at(project::FILE, None)
            .found(&project.maker_code)
            .expected(maker)
            .why(pick(
                "AU と AAX の番号が変わり、曲に入っているプラグインが見つからなくなる",
                "the AU and AAX ids would change, and songs would no longer find the plug-in",
            ));
        breaks.tell(report, problem, pick("maker.code を元に戻す", "restore maker.code"), find(&here.ids, "maker") == Some(&project.maker_code));
    }
    let kind = au_type(project);
    if let Some(recorded) = find(&kept.ids, "au_type").filter(|recorded| !ids.is_empty() && *recorded != kind) {
        let problem = Problem::new("C03", say!("製品の種類（エフェクトか楽器か、音符を受け取るか）が、{FILE} の記録と違う", "the kind of the product (effect or instrument, with or without notes) differs from the record in {FILE}"))
            .at(project::FILE, None)
            .found(kind)
            .expected(recorded)
            .why(pick("AU は種類でも見分けるので、曲に入っているプラグインが見つからなくなる", "AU also tells plug-ins apart by kind, and songs would no longer find this one"));
        breaks.tell(report, problem, pick("plugin.features と audio.midi_in を元に戻す", "restore plugin.features and audio.midi_in"), find(&here.ids, "au_type") == Some(kind));
    }
    let now = |key: &str| match key {
        "plugin" => Some(project.id.as_str()),
        "maker" => Some(project.maker_code.as_str()),
        "au_type" => Some(kind),
        _ => None,
    };
    let fresh = product_ids(project);
    let ids: Ids = fresh.into_iter().map(|(key, new)| (key, now(key).or(find(&ids, key)).map_or(new, str::to_string))).collect();

    let mut edited = kept.moved(&here);
    if find(&here.ids, "plugin") == find(&kept.ids, "plugin") {
        let is_same = |key, value: &str| find(&here.ids, key).is_some_and(|here| here == value || Some(here) == now(key));
        edited.extend(kept.ids.iter().filter(|(key, value)| !is_same(key, value)).map(|id| id.0));
    }
    if !here.params.is_empty() && !edited.is_empty() {
        let title = say!("{FILE} が書き換えられていたので、コミットしてある番号に戻した", "{FILE} had been edited, so the committed numbers were restored");
        let problem = Problem::new("C03", title).at(FILE, None).found(edited.join(" "));
        report.problem(problem.fix(pick("手で直さない。番号は volund が付ける", "do not edit it; volund assigns the numbers")).warning());
    }
    let mut known = kept.params.clone();
    let is_free = |entry: &&Entry| !kept.params.iter().any(|other| other.id == entry.id || other.n == entry.n);
    known.extend(here.params.iter().filter(is_free).cloned());

    let mut last = known.iter().map(|entry| entry.n).max().unwrap_or(0);
    for p in &project.params {
        let kind = Kind::of(p);
        let Some(entry) = known.iter_mut().find(|entry| entry.id == p.id) else {
            last += 1;
            known.push(Entry { n: last, id: p.id.clone(), kind, retired: false });
            continue;
        };
        if let Some((found, expected)) = kept.param(&p.id).and_then(|kept| kept.kind.changes(&kind)) {
            let problem = Problem::new("C03", say!("パラメータの意味が、記録と変わっている：{0}", "the meaning of a recorded parameter changed: {0}", p.id))
                .at(project::FILE, p.line)
                .found(found)
                .expected(expected)
                .why(pick("保存した曲の自動化や設定が、違う音になる", "automation and settings saved in songs would sound different"));
            let accepted = here.param(&p.id).is_some_and(|here| here.kind.changes(&kind).is_none());
            breaks.tell(report, problem, pick("元に戻すか、新しい id で足す", "restore it, or add a parameter with a new id"), accepted);
        }
        (entry.kind, entry.retired) = (kind, false);
    }
    let is_live = |id: &str| project.params.iter().any(|p| p.id == id);
    for entry in &mut known {
        entry.retired |= !is_live(&entry.id);
    }
    known.sort_by_key(|entry| entry.n);

    // a row has no number, so one that was never committed leaves nothing behind
    let mut rows = kept.saved.clone();
    for s in &project.saved {
        let Some(row) = rows.iter_mut().find(|row| row.id == s.id) else {
            rows.push(Row { id: s.id.clone(), count: s.count, retired: false });
            continue;
        };
        if row.count != s.count {
            let problem = Problem::new("C03", say!("[[saved]] の個数が、記録と変わっている：{0}", "the count of a recorded [[saved]] changed: {0}", s.id))
                .at(project::FILE, s.line)
                .found(format!("count = {}", s.count))
                .expected(format!("count = {}", row.count))
                .why(pick("保存した曲や音色の数を読めず、黙って初めの値に戻る", "the numbers in saved songs and presets could not be read, and would silently become the default"));
            let accepted = here.row(&s.id).is_some_and(|here| here.count == s.count);
            breaks.tell(report, problem, pick("元に戻すか、新しい id で足す", "restore it, or add a row with a new id"), accepted);
        }
        (row.count, row.retired) = (s.count, false);
    }
    for row in &mut rows {
        row.retired |= !project.saved.iter().any(|s| s.id == row.id);
    }
    // Songs save the place in the list, so what is recorded stays at the front, and new ones go to the end
    let now = ports(project);
    for (i, (kept, new)) in kept.ports.iter().zip(&now).enumerate().filter(|(_, (kept, new))| !new.starts_with(kept)) {
        let (name, list) = (PORTS[i], [&project.outputs, &project.sidechains][i]);
        let at = (0..kept.len()).find(|&i| new.get(i) != kept.get(i)).unwrap_or_default();
        let problem = Problem::new("C03", say!("[[{name}]] の並びが、{FILE} の記録と違う", "the order of [[{name}]] differs from the record in {FILE}"))
            .at(project::FILE, list.get(at).and_then(|port| port.line))
            .found(if new.is_empty() { pick("なし", "none").to_string() } else { new.join(", ") })
            .expected(kept.join(", "))
            .why(pick("DAW は番号で保存するので、保存した曲のつなぎ先が、別の音に入れ替わる", "hosts save the number of each, so the routing in saved songs would get another sound"));
        let undo = pick("記録の順に戻し、新しいものは最後に足す。使わなくなったものも消さずに残し、音を送らない", "restore the recorded order and add new ones at the end. Keep those that are no longer used, and send no sound to them");
        breaks.tell(report, problem, undo, here.ports[i] == *new);
    }
    if report.errors() == before {
        write(&project.root, &content(&ids, &known, &rows, &now), report)?;
    }
    let numbers = known.into_iter().filter(|entry| !entry.retired).map(|entry| (entry.id, entry.n)).collect();
    Ok(Lock { numbers, ids })
}
