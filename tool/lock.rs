//! The record of numbers (volund.lock). The rules are in docs/spec.md, chapter 4

use crate::files;
use crate::git::{self, git};
use crate::hash::{sha256, uuid};
use crate::project::{self, Param, Port, Project};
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
    pub outputs: Vec<Seat>, // in the order the host sees them
    pub inputs: Vec<Seat>,
    ids: Ids,
}

/// The place of an output or an input beyond the main one
#[derive(Clone, PartialEq)]
pub struct Seat {
    pub n: i64,
    pub id: String,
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

fn product_ids(project: &Project) -> Ids {
    let id = &project.id;
    let [product, mono, mut stereo] = ["", ":mono", ":stereo"].map(|part| code(&format!("{id}{part}")));
    if stereo == mono {
        stereo = code(&format!("{id}:stereo2")); // if they were the same, AAX could not tell mono from stereo
    }
    vec![
        ("plugin", id.to_string()),
        ("maker", project.maker_code.clone()),
        ("vst3", uuid(&format!("volund:{id}")).iter().map(|byte| format!("{byte:02x}")).collect()),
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
    outputs: Vec<Seat>,
    inputs: Vec<Seat>,
}

impl Record {
    fn param(&self, id: &str) -> Option<&Entry> {
        self.params.iter().find(|entry| entry.id == id)
    }
    /// Of the knobs here, those that are not in other or have another number there
    fn moved(&self, other: &Record) -> Vec<&str> {
        let differs = |entry: &&Entry| other.param(&entry.id).is_none_or(|here| here.n != entry.n);
        self.params.iter().filter(differs).map(|entry| entry.id.as_str()).collect()
    }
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

fn seat() -> Vec<Rule> {
    param().into_iter().filter(|rule| matches!(rule.key, "n" | "id")).collect()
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
    source.unknown(&top, &["format", "ids", "param", "output", "input"]);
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
    for (kind, seats) in [("output", &mut record.outputs), ("input", &mut record.inputs)] {
        for table in source.tables(&top, kind) {
            let v = source.read(&table, &seat());
            let (Some(n), Some(id)) = (v.at("n").whole(), v.at("id").text()) else { continue };
            if seats.iter().any(|seat| seat.n == n || seat.id == id) {
                let title = say!("{FILE} に、同じ番号か id が 2 つある", "repeated number or id in {FILE}");
                source.bad(&table, "n", Problem::new("", title).found(format!("n = {n}, id = {id}")));
            }
            seats.push(Seat { n, id: id.to_string() });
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
    let chosen = sides.iter().position(|side| side.moved(here).is_empty()).unwrap_or(0);
    Some(if sides.is_empty() { Record::default() } else { sides.swap_remove(chosen) })
}

fn content(ids: &Ids, params: &[Entry], outputs: &[Seat], inputs: &[Seat]) -> String {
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
    for (kind, seats) in [("output", outputs), ("input", inputs)] {
        seats.iter().for_each(|Seat { n, id }| out += &format!("\n[[{kind}]]\nn     = {n}\nid    = {}\n", Value::from(id.as_str())));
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

/// The numbers of the outputs or the inputs, in their order. The host knows them by their place, so one that was committed cannot go away, and a new one comes last
fn seat_all(ports: &[Port], kind: &str, kept: &[Seat], here: &[Seat], breaks: &Breaks, report: &mut Report) -> Vec<Seat> {
    let is_live = |seat: &&Seat| ports.iter().any(|port| port.id == seat.id);
    for gone in kept.iter().filter(|seat| !is_live(seat)) {
        let problem = Problem::new("C03", say!("記録にある [[{kind}]] がない：{0}", "a recorded [[{kind}]] is gone: {0}", gone.id))
            .at(project::FILE, None)
            .expected(format!("[[{kind}]] id = \"{}\"", gone.id))
            .why(pick(
                "DAW は順番で覚えているので、保存した曲で、後ろにあるものの行き先が 1 つずつずれる",
                "the host remembers them by their place, so in saved songs everything after it would move up by one",
            ));
        let undo = say!("[[{kind}]] を元に戻す。使わないなら、書き込まないで残す", "restore [[{kind}]]. If it is not used any more, keep it and write nothing to it");
        breaks.tell(report, problem, &undo, !here.contains(gone));
    }
    let mut all: Vec<Seat> = kept.iter().filter(is_live).cloned().collect();
    let is_free = |seat: &&Seat| !kept.iter().any(|other| other.id == seat.id || other.n == seat.n);
    all.extend(here.iter().filter(is_free).filter(is_live).cloned());
    all.sort_by_key(|seat| seat.n);
    let mut last = kept.iter().chain(&all).map(|seat| seat.n).max().unwrap_or(0);
    for port in ports {
        if !all.iter().any(|seat| seat.id == port.id) {
            last += 1;
            all.push(Seat { n: last, id: port.id.clone() });
        }
    }
    all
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
    for (kept, here) in [(&kept.outputs, &here.outputs), (&kept.inputs, &here.inputs)] {
        edited.extend(kept.iter().filter(|seat| here.iter().any(|other| (other.id == seat.id) != (other.n == seat.n))).map(|seat| seat.id.as_str()));
    }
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
    let outputs = seat_all(&project.outputs, "output", &kept.outputs, &here.outputs, &breaks, report);
    let inputs = seat_all(&project.inputs, "input", &kept.inputs, &here.inputs, &breaks, report);
    if report.errors() == before {
        write(&project.root, &content(&ids, &known, &outputs, &inputs), report)?;
    }
    let numbers = known.into_iter().filter(|entry| !entry.retired).map(|entry| (entry.id, entry.n)).collect();
    Ok(Lock { numbers, outputs, inputs, ids })
}
