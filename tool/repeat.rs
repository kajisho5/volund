//! volund repeat: keeps one render of a product with everything that decides it, and plays it again in a new process, also on another computer (docs/spec.md 16.3).
//! The product runs in a process of its own (tool/host/repeat.rs)

use crate::cli::{Args, Opt};
use crate::files::{self, Trouble, from};
use crate::hash::{hex, sha256};
use crate::json;
use crate::listen::{self, Places};
use crate::lock::{Lock, vst3_id};
use crate::look::settings;
use crate::report::{Done, FAILED, Problem, Report, USAGE};
use crate::songs::{Move, decode, encode};
use crate::sound::compare;
use crate::suite::Part;
use crate::temper::{ask_host, built, load, which};
use crate::text::{pick, say};
use crate::toml;
use crate::value::{Table, Value, table};
use crate::wav::{self, Wave};
use crate::engine;
use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// The file in the folder that says how it is played
pub const FILE: &str = "repeat.toml";
const FORMAT: i64 = 1;
const LONGEST: usize = 768_000 * 600; // samples

pub fn options() -> Vec<Opt> {
    vec![
        Opt::flag("FOLDER", pick("再生の記録が入ったフォルダ", "the folder with the render")),
        Opt::flag("--record", pick("このフォルダを新しく作る。製品で鳴らし、状態と音を入れる", "make this folder: play the product, and keep its state and its sound")),
        Opt::value("--input", "a.wav", pick("--record：製品に通す音", "with --record: the sound that goes through the product")),
        Opt::value("--side", "b.wav", pick("--record：サイドチェインにつなぐ音", "with --record: the sound at the side-chain")),
        Opt::value("--events", "a.toml", pick("--record：つまみの動き、音符、テンポ、ブロックの長さ", "with --record: moves of the knobs, notes, tempo, lengths of the blocks")),
        Opt::value("--set", "drive=12", pick("--record：つまみの値。並べて書ける", "with --record: parameter values; more than one is fine")).many().not_with("--plugin"),
        Opt::value("--plugin", "PLUGIN", pick("build/ にあるものでなく、この .clap か .vst3 で鳴らす。製品のフォルダは要らない", "play this .clap or .vst3 and not the one in build/; no project is needed")),
        Opt::value("--id", "com.example.blade", pick("--record --plugin：ファイルに製品が 2 つ以上あるとき、どれか", "with --record --plugin: which one, if the file holds several products")),
        Opt::value("--out", "DIR", pick("いま出た音を、このフォルダに残す", "keep the sound that came out now in this folder")).not_with("--record"),
    ]
}

/// A note. With force 0, the key goes up
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub time: usize,
    pub key: u8,
    pub force: f32,
}

/// Everything that decides one render, except the plug-in itself
#[derive(Clone, Debug)]
pub struct Render {
    pub id: String,
    pub version: String,
    pub engine: String, // empty if it is not known
    pub plugin: String, // clap or vst3
    pub rate: u32,
    pub blocks: Vec<usize>,
    pub from: i64, // where in the song it starts, in samples
    pub tempo: f64,
    pub meter: [i32; 2],
    pub length: usize, // for a product without an input
    pub lead: usize,   // that many samples at the start are played and not compared
    pub tail: Option<usize>, // how long it goes on after the input has ended. None for as long as the product says
    pub input: Option<String>,
    pub side: Option<String>,
    pub output: Option<String>,
    pub state: Vec<u8>,
    pub moves: Vec<Move>,
    pub notes: Vec<Note>,
}
impl Default for Render {
    fn default() -> Self {
        let [id, version, engine, plugin] = [(); 4].map(|()| String::new());
        let (state, moves, notes) = (Vec::new(), Vec::new(), Vec::new());
        Render { id, version, engine, plugin, rate: 48000, blocks: vec![512], from: 0, tempo: 120.0, meter: [4, 4], length: 0, lead: 0, tail: None, input: None, side: None, output: None, state, moves, notes }
    }
}

/// What can be written in the file, in the order in which it is there. The events file has those from `blocks` to `notes`
const KEYS: [&str; 19] = [
    "format", "id", "version", "engine", "plugin", "rate", "blocks", "from", "tempo", "meter", "length", "lead", "tail", "moves", "notes", "input", "side", "output", "state",
];
const EVENTS: [&str; 9] = ["blocks", "from", "tempo", "meter", "length", "lead", "tail", "moves", "notes"];

type Wrong = (Option<usize>, String);

impl Render {
    /// Reads the keys that are there. `number` turns the id of a knob into its number
    fn take(&mut self, top: &Table, keys: &[&str], number: &dyn Fn(&str) -> Option<u32>) -> Result<(), Wrong> {
        if let Some(item) = top.items.iter().find(|item| !keys.contains(&item.key.as_str())) {
            return Err((Some(item.line), say!("知らない項目：{}", "unknown key: {}", item.key)));
        }
        let wrong = |key: &str, what: &str| (top.line_of(key), format!("{key}: {what}"));
        let whole = |key: &str, most: usize, into: &mut usize| match top.get(key).map(Value::whole) {
            None => Ok(()),
            Some(Some(x)) if (0..=most as i64).contains(&x) => {
                *into = x as usize;
                Ok(())
            }
            Some(_) => Err(wrong(key, &say!("0〜{most} の整数", "a whole number from 0 to {most}"))),
        };
        whole("length", LONGEST, &mut self.length)?;
        whole("lead", LONGEST, &mut self.lead)?;
        if top.get("tail").is_some() {
            whole("tail", LONGEST, self.tail.insert(0))?;
        }
        if let Some(rate) = top.get("rate") {
            self.rate = rate.whole().filter(|x| (8000..=768_000).contains(x)).ok_or_else(|| wrong("rate", "8000-768000"))? as u32;
        }
        if let Some(from) = top.get("from") {
            self.from = from.whole().filter(|x| x.unsigned_abs() < 1 << 50).ok_or_else(|| wrong("from", pick("整数", "a whole number")))?;
        }
        if let Some(tempo) = top.get("tempo") {
            self.tempo = tempo.number().filter(|x| (1.0..=999.0).contains(x)).ok_or_else(|| wrong("tempo", "1-999"))?;
        }
        if let Some(blocks) = top.get("blocks") {
            let all: Option<Vec<usize>> = blocks.list().iter().map(|x| x.whole().filter(|x| (1..=4096).contains(x)).map(|x| x as usize)).collect();
            self.blocks = all.filter(|all| (1..=1000).contains(&all.len())).ok_or_else(|| wrong("blocks", pick("1〜4096 の整数を並べたもの", "a list of whole numbers from 1 to 4096")))?;
        }
        if let Some(meter) = top.get("meter") {
            let all: Option<Vec<i32>> = meter.list().iter().map(|x| x.whole().filter(|x| (1..=64).contains(x)).map(|x| x as i32)).collect();
            self.meter = all.and_then(|all| all.try_into().ok()).ok_or_else(|| wrong("meter", "[4, 4]"))?;
        }
        let time = |x: &Value| x.whole().filter(|x| (0..=LONGEST as i64).contains(x)).map(|x| x as usize);
        if let Some(moves) = top.get("moves") {
            let one = |one: &Value| {
                let [at, knob, value] = one.list() else { return None };
                let n = if let Some(id) = knob.text() { number(id)? } else { u32::try_from(knob.whole()?).ok()? };
                Some(Move { time: time(at).filter(|at| *at > 0)?, n, value: value.number().filter(|x| x.is_finite() && *x >= 0.0)? })
            };
            for it in moves.list() {
                let line = || say!("読めない動き {it}。[サンプル（1 から）, つまみの番号か id, 値] と書く", "a move that cannot be read: {it}. It is [sample from 1, number or id of the knob, value]");
                self.moves.push(one(it).ok_or_else(|| wrong("moves", &line()))?);
            }
            if let Some(two) = self.moves.iter().enumerate().find_map(|(i, one)| self.moves[..i].iter().rfind(|old| old.n == one.n && old.time >= one.time)) {
                return Err(wrong("moves", &say!("つまみ {} の動きが、時刻の順になっていない（{}）", "the moves of knob {} are not in the order of time ({})", two.n, two.time)));
            }
        }
        if let Some(notes) = top.get("notes") {
            let one = |one: &Value| {
                let [at, key, force] = one.list() else { return None };
                let key = key.whole().filter(|x| (0..=127).contains(x))? as u8;
                Some(Note { time: time(at)?, key, force: force.number().filter(|x| (0.0..=1.0).contains(x))? as f32 })
            };
            for it in notes.list() {
                let line = || say!("読めない音符 {it}。[サンプル, 鍵（0〜127）, 強さ（0〜1。0 は離す）] と書く", "a note that cannot be read: {it}. It is [sample, key from 0 to 127, force from 0 to 1, 0 to let go]");
                self.notes.push(one(it).ok_or_else(|| wrong("notes", &line()))?);
            }
            if self.notes.windows(2).any(|two| two[1].time < two[0].time) {
                return Err(wrong("notes", pick("時刻の順になっていない", "not in the order of time")));
            }
        }
        let text = |key: &str, into: &mut String| match top.get(key).map(Value::text) {
            None => Ok(()),
            Some(Some(text)) => {
                *into = text.to_string();
                Ok(())
            }
            Some(None) => Err(wrong(key, pick("文字列", "a text"))),
        };
        text("id", &mut self.id)?;
        text("version", &mut self.version)?;
        text("engine", &mut self.engine)?;
        text("plugin", &mut self.plugin)?;
        let mut state = String::new();
        text("state", &mut state)?;
        self.state = decode(&state).ok_or_else(|| wrong("state", "Base64"))?;
        for (key, into) in [("input", &mut self.input), ("side", &mut self.side), ("output", &mut self.output)] {
            let Some(value) = top.get(key) else { continue };
            // The folder can come from anyone, so it must not be able to point out of itself
            let is_inside = |name: &&str| !name.is_empty() && !name.contains(['\\', ':']) && Path::new(name).components().all(|part| matches!(part, Component::Normal(_)));
            *into = Some(value.text().filter(is_inside).ok_or_else(|| wrong(key, pick("このフォルダの中のファイル名", "the name of a file in this folder")))?.to_string());
        }
        Ok(())
    }

    /// Reads the file in `folder`
    pub fn read(folder: &Path) -> Result<Render, Wrong> {
        let text = fs::read_to_string(folder.join(FILE)).map_err(|e| (None, e.to_string()))?;
        let top = toml::read(&text.replace("\r\n", "\n")).map_err(|wrong| (Some(wrong.line), pick(wrong.why.0, wrong.why.1).to_string()))?;
        if top.get("format").and_then(Value::whole) != Some(FORMAT) {
            return Err((top.line_of("format"), say!("format = {FORMAT} ではない。新しい VOLUND が書いたのかもしれない", "not format = {FORMAT}; a newer VOLUND may have written it")));
        }
        let mut render = Render::default();
        render.take(&top, &KEYS, &|_| None)?;
        if render.id.is_empty() || render.state.is_empty() {
            return Err((None, pick("id か state がない", "there is no id or no state").into()));
        }
        Ok(render)
    }

    fn content(&self) -> String {
        let text = |x: &str| Value::from(x).to_string();
        let mut out = String::from("# Written by volund repeat --record\n");
        let mut add = |key: &str, value: String| out += &format!("{key} = {value}\n");
        add("format", FORMAT.to_string());
        for (key, value) in [("id", &self.id), ("version", &self.version), ("engine", &self.engine), ("plugin", &self.plugin)] {
            add(key, text(value));
        }
        add("rate", self.rate.to_string());
        add("blocks", format!("{:?}", self.blocks));
        add("from", self.from.to_string());
        add("tempo", format!("{:?}", self.tempo));
        add("meter", format!("{:?}", self.meter));
        for (key, value) in [("length", Some(self.length)), ("lead", Some(self.lead)), ("tail", self.tail)] {
            if let Some(value) = value {
                add(key, value.to_string());
            }
        }
        add("moves", format!("[{}]", self.moves.iter().map(|one| format!("[{}, {}, {:?}]", one.time, one.n, one.value)).collect::<Vec<_>>().join(", ")));
        add("notes", format!("[{}]", self.notes.iter().map(|one| format!("[{}, {}, {:?}]", one.time, one.key, one.force)).collect::<Vec<_>>().join(", ")));
        for (key, value) in [("input", &self.input), ("side", &self.side), ("output", &self.output)] {
            if let Some(value) = value {
                add(key, text(value));
            }
        }
        add("state", format!("\"{}\"", encode(&self.state)));
        out
    }
}

/// What is known of the sound in this plug-in, from the record next to it (chapter 13). None if there is no record, or if the file is not the one in it
fn engine_of(plugin: &Path, id: &str) -> Option<String> {
    let record = json::read(&fs::read_to_string(engine::place(plugin)).ok()?)?;
    let file = record.at("file");
    let binary = fs::read(plugin.parent()?.join(file.at("path").text()?)).ok()?;
    if file.at("sha256").text() != Some(&hex(&sha256(&binary))) {
        return None;
    }
    record.at("products").list().iter().find(|one| one.at("id").text() == Some(id))?.at("engine").text().map(str::to_string)
}

/// A folder for what goes between the two processes. It is gone afterwards
struct Work(PathBuf);
impl Work {
    fn new() -> std::io::Result<Work> {
        let path = std::env::temp_dir().join(format!("volund-repeat-{}", std::process::id()));
        fs::create_dir(&path).map(|()| Work(path))
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0); // it lies in the folder that the system clears
    }
}

/// The plug-in to play, its format, how the host finds the product in it, the lock if there is a project, and its settings
struct Player {
    file: PathBuf,
    which: Vec<OsString>,
    lock: Option<Lock>,
    shared: Vec<OsString>,
}
fn player(args: &Args, report: &mut Report, id: &str) -> Done<Player> {
    if let Some(word) = args.value("--plugin") {
        let file = args.root.join(PathBuf::from(word));
        if !file.exists() || !["clap", "vst3"].iter().any(|ending| file.extension().is_some_and(|x| x == *ending)) {
            let title = say!("プラグインがない：{0}", "no such plug-in: {0}", from(&args.root, &file));
            return report.stop(USAGE, Problem::new("usage", title).expected(".clap / .vst3"));
        }
        // the number that VST3 knows it by comes from the id (tool/lock.rs)
        let which = if id.is_empty() { Vec::new() } else { vec!["--plugin".into(), format!("{id},{}", vst3_id(id)).into()] };
        return Ok(Player { file, which, lock: None, shared: Vec::new() });
    }
    let mut package = load(args, report)?;
    let file = built(&package, report)?.into_iter().next().map(|(_, file)| file);
    report.skipped.clear(); // which formats are not there matters to the checks and not here
    let Part { project, lock, .. } = package.parts.swap_remove(0);
    let shared = settings(args, &project, &lock, report)?;
    Ok(Player { file: file.unwrap_or_default(), which: which(&project, &lock).into(), lock: Some(lock), shared })
}

fn cannot<T>(report: &mut Report, title: String, why: impl ToString) -> Done<T> {
    report.stop(USAGE, Problem::new("usage", title).why(why.to_string()))
}

/// Asks the host, in a process of its own
fn ask(words: Vec<OsString>, report: &mut Report) -> Done<Value> {
    let said = ask_host(words);
    if said.at("state").text() == Some("passed") {
        return Ok(said);
    }
    let text = |key: &str| said.at(key).text().unwrap_or_default().to_string();
    let problem = Problem::new("repeat", text("title")).found(text("found")).expected(text("expected"));
    report.extra.push(("result", "cannot_play".into()));
    report.stop(FAILED, problem)
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let folder = args.root.join(PathBuf::from(args.value("FOLDER").unwrap_or_default()));
    if args.has("--record") { record(args, &folder, report) } else { repeat(args, &folder, report) }
}

// ---- Making one ----

fn record(args: &Args, folder: &Path, report: &mut Report) -> Done<()> {
    let shown = from(&args.root, folder);
    if fs::read_dir(folder).is_ok_and(|mut all| all.next().is_some()) || folder.is_file() {
        let title = say!("{shown} には、もう何かある", "there is something in {shown} already");
        return report.stop(USAGE, Problem::new("usage", title).expected(pick("空か、まだないフォルダ", "an empty folder, or one that does not exist yet")));
    }
    if args.has("--id") && !args.has("--plugin") {
        return report.stop(USAGE, Problem::new("usage", pick("--id は、--plugin と一緒に使う", "--id goes with --plugin")));
    }
    let player = player(args, report, args.value("--id").and_then(|id| id.to_str()).unwrap_or_default())?;
    let mut render = Render::default();
    if let Some(word) = args.value("--events") {
        let path = args.root.join(PathBuf::from(word));
        let number = |id: &str| player.lock.as_ref()?.numbers.get(id).and_then(|n| u32::try_from(*n).ok());
        let read = fs::read_to_string(&path).map_err(|e| (None, e.to_string())).and_then(|text| {
            let top = toml::read(&text.replace("\r\n", "\n")).map_err(|wrong| (Some(wrong.line), pick(wrong.why.0, wrong.why.1).to_string()))?;
            render.take(&top, &EVENTS, &number)
        });
        if let Err((line, why)) = read {
            let title = pick("操作のファイルを読めない", "the file with the events cannot be read");
            return report.stop(USAGE, Problem::new("usage", title).at(from(&args.root, &path), line).why(why));
        }
    }
    let mut copies = Vec::new();
    for (option, name) in [("--input", "input.wav"), ("--side", "side.wav")] {
        if !args.has(option) {
            continue;
        }
        let (wave, _) = listen::load(args, option, report)?;
        if option == "--input" {
            render.rate = wave.rate;
        } else if args.has("--input") && wave.rate != render.rate {
            return cannot(report, pick("2 つの音のサンプルレートが違う", "the two sounds have different sample rates").into(), format!("{} / {}", render.rate, wave.rate));
        } else {
            render.rate = wave.rate;
        }
        copies.push((name, wave));
        *(if option == "--input" { &mut render.input } else { &mut render.side }) = Some(name.to_string());
    }
    let parts = fs::create_dir_all(folder).and_then(|()| Work::new());
    let work = match parts {
        Ok(work) => work,
        Err(why) => return cannot(report, say!("{shown} を作れない", "{shown} cannot be made"), why),
    };
    // First everything goes into another folder, so that nothing half made is left where it was asked for
    for (name, wave) in &copies {
        put(&work.0.join(name), &wav::write(wave), report)?;
    }
    (render.id, render.state) = ("-".into(), vec![0]); // the host fills them in
    put(&work.0.join(FILE), render.content().as_bytes(), report)?;
    let words = vec![player.file.clone().into(), "keep".into(), "--songs".into(), work.0.clone().into(), "--out".into(), work.0.join("output.wav").into()];
    let said = ask([words, rate(&render), player.which.clone(), player.shared].concat(), report)?;
    let text = |key: &str| said.at(key).text().unwrap_or_default().to_string();
    (render.id, render.version, render.state) = (text("id"), text("version"), decode(&text("saved")).unwrap_or_default());
    render.plugin = player.file.extension().unwrap_or_default().to_string_lossy().into_owned();
    render.engine = engine_of(&player.file, &render.id).unwrap_or_default();
    render.tail = said.at("tail").whole().and_then(|tail| usize::try_from(tail).ok());
    render.output = Some("output.wav".into());
    for name in copies.iter().map(|(name, _)| *name).chain(["output.wav"]) {
        let data = match fs::read(work.0.join(name)) {
            Ok(data) => data,
            Err(why) => return cannot(report, say!("{name} を読めない", "{name} cannot be read"), why),
        };
        put(&folder.join(name), &data, report)?;
        report.files.push((name.trim_end_matches(".wav").into(), from(&args.root, &folder.join(name))));
    }
    put(&folder.join(FILE), render.content().as_bytes(), report)?;
    report.files.push(("repeat".into(), from(&args.root, &folder.join(FILE))));
    report.extra = vec![("result", "recorded".into()), ("id", render.id.as_str().into()), ("engine", known(&render.engine)), ("reloaded", said.at("reloaded").clone()), ("silent", said.at("silent").clone())];
    report.summary = say!("{shown} に残した（{} {}）。{}", "kept in {shown} ({} {}). {}", render.id, render.version, again(&said));
    if said.at("reloaded").text() == Some("different") {
        return steady(report);
    }
    Ok(())
}

fn put(path: &Path, data: &[u8], report: &mut Report) -> Done<()> {
    match files::put(path, data, false) {
        Ok(_) => Ok(()),
        Err(Trouble { file, why }) => cannot(report, say!("書けない：{0}", "cannot write {0}", file.display()), why),
    }
}
fn rate(render: &Render) -> Vec<OsString> {
    vec!["--rate".into(), render.rate.to_string().into()]
}
fn known(engine: &str) -> Value {
    if engine.is_empty() { Value::Null } else { engine.into() }
}
/// Whether the sound is the same when the state is put back into a product that has been used
fn again(said: &Value) -> &'static str {
    if said.at("silent").flag() == Some(true) {
        pick("無音しか出なかったので、音については何も言えない", "There was only silence, so this says nothing about the sound")
    } else if said.at("reloaded").text() == Some("same") {
        pick("別の設定で鳴らしたあと、状態を読み直しても同じ音", "After other settings, with the state loaded again, it sounds the same")
    } else {
        pick("別の設定で鳴らしたあとに状態を読み直すと、音が違う", "After other settings, with the state loaded again, it sounds different")
    }
}
/// The state does not hold everything that decides the sound
fn steady(report: &mut Report) -> Done<()> {
    let title = pick("状態を読み直しても、同じ音に戻らない", "Loading the state again does not bring the same sound back");
    let fix = pick("音を決めるものを全部 [[param]] か [[saved]] に置き、reset() で音の状態を消す", "keep everything that decides the sound in [[param]] or [[saved]], and clear the audio state in reset()");
    report.stop(FAILED, Problem::new("repeat", title).fix(fix))
}

// ---- Playing it again ----

fn repeat(args: &Args, folder: &Path, report: &mut Report) -> Done<()> {
    for option in ["--input", "--side", "--events", "--set", "--id"] {
        if args.has(option) {
            let title = say!("{option} は、--record と一緒に使う", "{option} goes with --record");
            return report.stop(USAGE, Problem::new("usage", title));
        }
    }
    let shown = from(&args.root, folder);
    let render = match Render::read(folder) {
        Ok(render) => render,
        Err((line, why)) => {
            let title = say!("{shown} は、再生の記録として読めない", "{shown} cannot be read as a render");
            return report.stop(USAGE, Problem::new("usage", title).at(from(&args.root, &folder.join(FILE)), line).why(why));
        }
    };
    let player = player(args, report, &render.id)?;
    let work = match Work::new() {
        Ok(work) => work,
        Err(why) => return cannot(report, pick("作業用のフォルダを作れない", "no folder to work in").into(), why),
    };
    let now = work.0.join("now.wav");
    let words = vec![player.file.clone().into(), "repeat".into(), "--songs".into(), folder.into(), "--out".into(), now.clone().into()];
    let said = ask([words, rate(&render), player.which].concat(), report)?;
    let read = |path: &Path| fs::read(path).map_err(|e| e.to_string()).and_then(|data| wav::read(&data));
    let played = match read(&now) {
        Ok(wave) => wave,
        Err(why) => return cannot(report, pick("出た音を読めない", "what came out cannot be read").into(), why),
    };
    if let Some(out) = args.value("--out") {
        let to = args.root.join(PathBuf::from(out)).join(format!("{}.wav", folder.file_name().unwrap_or("sound".as_ref()).to_string_lossy()));
        if to.exists() {
            return cannot(report, say!("{0} は、もうある", "{0} is there already", from(&args.root, &to)), pick("上書きはしない", "nothing is written over"));
        }
        put(&to, &wav::write(&played), report)?;
        report.files.push(("sound".into(), from(&args.root, &to)));
    }

    // What is not as it was when this was recorded
    let plugin = player.file.extension().unwrap_or_default().to_string_lossy().into_owned();
    let engine = engine_of(&player.file, &render.id);
    let sources = match &engine {
        Some(engine) if !render.engine.is_empty() => if *engine == render.engine { "same" } else { "different" },
        _ => "unknown",
    };
    report.extra = vec![
        ("id", render.id.as_str().into()),
        ("recorded", table([("version", render.version.as_str().into()), ("engine", known(&render.engine)), ("plugin", render.plugin.as_str().into())])),
        ("now", table([("version", said.at("version").clone()), ("engine", known(engine.as_deref().unwrap_or_default())), ("plugin", plugin.as_str().into())])),
        ("sources", sources.into()),
        ("reloaded", said.at("reloaded").clone()),
        ("silent", said.at("silent").clone()),
    ];
    let reference = match render.output.as_ref().map(|name| read(&folder.join(name))) {
        Some(Ok(wave)) => Some(wave),
        Some(Err(why)) => return cannot(report, pick("元の音を読めない", "the sound to compare with cannot be read").into(), why),
        None => None,
    };
    let mut result = "not_compared";
    report.summary = pick("鳴らせた。元の音がないので、同じかどうかは分からない", "it plays. There is no sound to compare with, so nobody can say whether it is the same").into();
    if let Some(mut before) = reference {
        let mut after = played;
        if (before.rate, before.sound.len()) != (after.rate, after.sound.len()) {
            let shape = |wave: &Wave| say!("{} Hz、{} チャンネル", "{} Hz, {} channel(s)", wave.rate, wave.sound.len());
            let title = pick("元の音と、比べられない", "it cannot be compared with the sound in the folder");
            return report.stop(USAGE, Problem::new("usage", title).found(shape(&after)).expected(shape(&before)));
        }
        // the places stay those in the files
        [&mut before, &mut after].into_iter().flat_map(|wave| &mut wave.sound).for_each(|x| {
            let lead = render.lead.min(x.len());
            x[..lead].fill(0.0);
        });
        let (difference, place) = (compare(&before, &after), Places { rate: f64::from(after.rate) });
        let is_silent = said.at("silent").flag() == Some(true);
        result = if !difference.same { "different" } else if is_silent { "not_compared" } else { "same" };
        report.extra.push(("difference", listen::difference_data(&difference, "now", &place)));
        report.summary = if difference.same && is_silent {
            pick("残した音も今の音も無音", "both the kept sound and the one now are silence").into()
        } else if difference.same {
            pick("1 ビットも違わない", "the same to the last bit").into()
        } else {
            listen::told(&difference, pick("今の音", "the sound now"), &place, false)
        };
    }
    report.extra.insert(0, ("result", result.into()));
    report.summary = format!("{}{}{}", report.summary, pick("。", ". "), again(&said));
    if result == "different" {
        let why = match sources {
            "same" => pick("音のソースは同じ。OS や CPU、形式（CLAP と VST3）、製品の中の乱数や時計を疑う", "the source of the sound is the same; look at the system, the CPU, the format (CLAP or VST3), or a clock or random numbers in the product"),
            "different" => pick("音のソースが、記録したときと違う", "the source of the sound is not the one that was recorded"),
            _ => pick("音のソースが同じかどうかは、分からない（記録がないか、ファイルに合わない）", "nobody can say whether the source of the sound is the same: there is no record, or it does not fit the file"),
        };
        let title = pick("残した音と違う", "It does not sound as it was kept");
        return report.stop(FAILED, Problem::new("repeat", title).found(report.summary.clone()).why(why));
    }
    if said.at("reloaded").text() == Some("different") { steady(report) } else { Ok(()) }
}
