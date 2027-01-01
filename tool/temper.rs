//! volund temper: checks the finished plug-in (docs/spec.md, chapter 15)
//!
//! The checks themselves are done by the small host in host/. This runs it in a separate process for each item and puts the results together

use crate::cli::{Args, Opt};
use crate::files::{self, Trouble};
use crate::git::{self, git};
use crate::json;
use crate::kit::Target;
use crate::lock::Lock;
use crate::process::{self, Said};
use crate::project::{self, Project};
use crate::report::{Done, FAILED, PERSON, Problem, Report, STOPPED, Stop, USAGE};
use crate::songs::{self, Record};
use crate::suite::{self, Package, Part};
use crate::text::{is_english, pick, say};
use crate::value::{Value, table};
use crate::{AS_HOST, check, engine, forge, install};
use std::env;
use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, Read as _};
use std::path::{self, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const CODES: [&str; 52] = [
    "C01", "C02", "C03", "C04", "C05", "C06", "C07", //
    "S01", "S02", "S03", "S04", "S05", "S06", "S07", "S08", "S09", "S10", "S11", "S12", "S13", "S14", "S15", "S16", "S17", "S18", "S19", "S20", "S21", "S23", "S24", //
    "P01", "P02", "P03", "P04", "P05", "P06", "R01", "R02", "R03", "R04", "R05", //
    "U01", "U02", "U03", "U04", "U05", "U06", "F01", "F02", "F03", "F04", "F05",
];
/// What --quick looks at, besides all of C
const QUICK: [&str; 18] = ["S01", "S03", "S06", "S14", "S15", "S16", "S19", "S20", "S21", "S23", "S24", "P02", "P03", "P04", "R01", "U01", "U02", "F01"];

/// Items other than S02 are looked at with the first rate. S02 compares the sound at the last rate with the sound at half that rate
const RATES: [u32; 6] = [48000, 44100, 88200, 96000, 176_400, 192_000];
/// Of the items the host looks at, those that S02 also looks at with every rate
const SOUND: [&str; 24] = [
    "S01", "S03", "S04", "S05", "S06", "S07", "S08", "S09", "S10", "S11", "S12", "S13", "S16", "S17", "S18", "S19", "S20", "S21", "S23", "S24", "P01", "P02",
    "P03", "P06",
];
/// These measure time, so they do not run at the same time as other items
const TIMED: [&str; 2] = ["S07", "S11"];
/// The items whose limit is a single number
const NUMERIC: [&str; 23] = [
    "S01", "S02", "S03", "S04", "S05", "S07", "S08", "S09", "S10", "S11", "S13", "S14", "S16", "S17", "S18", "S19", "P01", "P02", "R01", "R05",
    "F01", "F02", "F03",
];
/// What must pass before recording: the same song always sounds the same, the values are finite, and earlier songs can be opened
const BEFORE_RECORD: [&str; 3] = ["S10", "P01", "P04"];
const VALIDATORS: [(&str, &str); 3] = [("F01", "clap"), ("F02", "vst3"), ("F03", "au")];
const PATIENCE: u64 = 600; // if one item does not end within this many seconds, it is cut off

/// When Bypass is the only knob, clap-validator always sends the same value as now and says "it does not change". Every product would fail, so these are not counted
const NEEDS_KNOBS: [&str; 2] = ["param-set-events", "param-set-no-cookies"];

pub fn is_code(text: &str) -> bool {
    CODES.contains(&text)
}
fn is_by_host(code: &str) -> bool {
    SOUND.contains(&code) || matches!(code, "S14" | "P04" | "R01" | "R05" | "U02" | "U04")
}
fn validator(code: &str) -> Option<&'static str> {
    VALIDATORS.iter().find(|one| one.0 == code).map(|one| one.1)
}

/// The reason why it cannot be checked yet
pub fn not_yet(code: &str) -> Option<&'static str> {
    Some(match code {
        "S15" => pick("録音スイッチを、まだ作っていない", "the recording switch is not implemented yet"),
        "F03" if !cfg!(target_os = "macos") => pick("auval は macOS にしかない", "auval exists only on macOS"),
        "P05" | "R02" | "R03" | "R04" => pick("この検査を、まだ作っていない", "this check is not implemented yet"),
        "F04" | "F05" => pick("AAX を作る部分は、まだない", "building AAX is not implemented yet"),
        "U01" | "U06" => pick("HTML で作る自由な窓を、まだ作っていない", "the free window in HTML is not implemented yet"),
        "U03" | "U05" => pick("この検査を、まだ作っていない", "this check is not implemented yet"),
        _ => return None,
    })
}

pub fn options() -> Vec<Opt> {
    let record = pick("今のバージョンの曲と音を tests/states/ に記録する。公開するときに使う", "keep songs of this version and their sound in tests/states/; for releases");
    vec![
        Opt::flag("--quick", pick("60 秒以内で終わる項目だけ", "only the checks that finish within 60 seconds")).not_with("--record"),
        Opt::value("--only", "S01,R03", pick("この番号の項目だけ", "only these checks")).not_with("--quick"),
        Opt::flag("--record", record).not_with("--only"),
    ]
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    if args.has("--record") {
        return record(args, report);
    }
    let codes = match args.text("--only") {
        Some(text) => only(&text, report)?,
        None if args.has("--quick") => CODES.into_iter().filter(|code| code.starts_with('C') || QUICK.contains(code)).collect(),
        None => CODES.to_vec(),
    };
    forget(&args.root, report);
    let package = suite::load(&args.root, report).inspect_err(|_| not_tested(report))?;
    if !package.is_suite {
        let more = pick("ほかの製品との重なりは、volund check --all <フォルダ> で調べる", "use volund check --all <folder> to look for clashes with other products");
        report.skip("C04", more);
    }
    report.skipped.retain(|skipped| codes.contains(&skipped.0));
    let earlier = std::mem::take(&mut report.skipped); // from the settings
    let mut parts = Vec::new();
    for part in &package.parts {
        let mut own = Report::new(&report.command);
        match limits(&part.project, &mut own) {
            Ok(limits) => parts.push((part, limits, own)),
            Err(stop) => {
                name_product(&package, part, &mut own.problems);
                report.problems.append(&mut own.problems);
                return Err(stop);
            }
        }
    }
    let mut files = Vec::new();
    if codes.iter().any(|code| !code.starts_with('C')) {
        files = built(&package, report)?;
        files.extend(built_au(&package).filter(|_| codes.contains(&"F03")));
    }
    let missing = std::mem::take(&mut report.skipped); // formats

    let (mut results, mut summaries) = (Vec::new(), Vec::new());
    let mut skipped: Vec<(&'static str, String, Vec<&str>)> = Vec::new(); // the check, the reason, and the products
    for (index, (part, limits, mut own)) in parts.into_iter().enumerate() {
        let Part { project, lock, folder } = part;
        own.skipped = [&earlier[..], &missing].concat();
        if !files.is_empty() {
            let (hints, au, only_bypass) = (hints(project, lock), au(lock), project.params.len() == 1);
            let mut session = Session { files: files.clone(), codes: &codes, limits, hints, only_bypass, au, part: (&package, index), report: &mut own };
            results.extend(session.inspect().into_iter().map(|one| Outcome { product: folder.clone(), ..one }));
        }
        if codes.contains(&"S14") {
            own.problems.extend(touched(&project.root));
        }
        if process::is_stopped() {
            return Ok(()); // results from only half of the way are not kept
        }
        let summary = summary(&codes, &own);
        summaries.push(if package.is_suite { format!("{folder}: {summary}") } else { summary });
        name_product(&package, part, &mut own.problems);
        report.problems.append(&mut own.problems);
        report.relaxed.append(&mut own.relaxed);
        for (code, reason) in own.skipped {
            match skipped.iter_mut().find(|one| one.0 == code && one.1 == reason) {
                Some(same) => same.2.push(folder),
                None => skipped.push((code, reason, vec![folder])),
            }
        }
    }
    for (code, reason, folders) in skipped {
        let is_all = folders.len() == package.parts.len();
        report.skip(code, if is_all { reason } else { format!("{}: {reason}", folders.join(", ")) });
    }
    report.summary = summaries.join(" / ");
    report.extra = identity(&package, &files, &codes);
    write(&package.root, &results, report);
    Ok(())
}
/// Whose results these are and from where, so that `gather` can put those of several computers side by side
fn identity(package: &Package, files: &Files, codes: &[&str]) -> Vec<(&'static str, Value)> {
    // also those that were not built here, so that nobody takes the results for complete
    let has = |format: &str| matches!(format, "clap" | "vst3") || (format == "au" && cfg!(target_os = "macos") && codes.contains(&"F03"));
    let formats: Vec<String> = package.formats.iter().filter(|format| has(format)).map(|format| format.to_string()).collect();
    let products = package.parts.iter().map(|Part { project, folder, .. }| {
        let mut one = table([("id", project.id.as_str().into()), ("version", project.version.as_str().into())]);
        if package.is_suite {
            one.set("folder", folder.as_str().into());
        }
        // Only if all the formats have the same sound in them
        let mut engines = files.iter().map(|(_, file)| engine::of_file(file, &project.id));
        if let Some(Some(first)) = engines.next()
            && engines.all(|other| other.as_ref() == Some(&first))
        {
            one.set("engine", first.into());
        }
        if let Some(songs) = songs::digest(&project.root.join(songs::FOLDER)) {
            one.set("songs", songs.into());
        }
        one
    });
    vec![("system", env::consts::OS.into()), ("cpu", env::consts::ARCH.into()), ("formats", formats.into()), ("products", Value::List(products.collect()))]
}
/// In a suite, the place of a problem begins with the folder of the product
fn name_product(package: &Package, part: &Part, problems: &mut [Problem]) {
    for problem in problems.iter_mut().filter(|_| package.is_suite) {
        problem.file = Some(problem.file.take().map_or(part.folder.clone(), |file| format!("{}/{file}", part.folder)));
    }
}

pub fn load(args: &Args, report: &mut Report) -> Done<Package> {
    let done = check::inspect(&args.root, report, false).inspect_err(|_| not_tested(report));
    done.map(|(project, lock)| Package::single(project, lock))
}
fn not_tested(report: &mut Report) {
    report.summary += pick("。直すまで、プラグインの検査はしない", "; the plug-in is not tested until they are fixed");
}

// ---- What to check ----

fn only(text: &str, report: &mut Report) -> Done<Vec<&'static str>> {
    let asked: Vec<String> = text.split(',').map(|word| word.trim().to_uppercase()).collect();
    let unknown: Vec<&str> = asked.iter().map(String::as_str).filter(|word| !is_code(word)).collect();
    if !unknown.is_empty() {
        let title = say!("知らない番号：{}", "unknown check: {}", unknown.join(pick("、", ", ")));
        let expected = pick("C01〜C07、S01〜S21、S23、S24、P01〜P06、R01〜R05、U01〜U06、F01〜F05", "C01-C07, S01-S21, S23, S24, P01-P06, R01-R05, U01-U06, F01-F05");
        return report.stop(USAGE, Problem::new("usage", title).expected(expected));
    }
    Ok(CODES.into_iter().filter(|code| asked.iter().any(|word| word == code)).collect())
}

/// The limits the product relaxed (temper.allow). They are always shown in the result
fn limits(project: &Project, report: &mut Report) -> Done<Vec<(&'static str, f64)>> {
    let mut limits = Vec::new();
    for allow in &project.allows {
        let Some(code) = CODES.into_iter().find(|code| *code == allow.check) else { continue };
        report.relaxed.push((code, allow.value.clone(), allow.reason.clone()));
        let Some(value) = allow.value.number().filter(|_| NUMERIC.contains(&code)) else {
            let title = say!("{code} の基準は、{0} にゆるめられない", "the limit of {code} cannot be relaxed to {0}", allow.value);
            let expected = say!("{} のどれかに、数を書く", "a number, for one of {}", NUMERIC.join(pick("・", ", ")));
            return report.stop(USAGE, Problem::new("usage", title).at(project::FILE, None).expected(expected));
        };
        limits.push((code, value));
    }
    Ok(limits)
}

/// The plug-ins that are built: format and place
type Files = Vec<(&'static str, PathBuf)>;

/// build/, or if it has nothing for this computer, build/<the name of this computer>/ (when it was made on another computer with forge --target)
pub fn built(package: &Package, report: &mut Report) -> Done<Files> {
    let wanted = ["clap", "vst3"].into_iter().filter(|format| package.formats.iter().any(|one| one == format));
    let wanted: Vec<_> = wanted.map(|format| (format, format!("{}{}", package.name, forge::suffix(format).unwrap_or_default()))).collect();
    let own = Target::here().map(|target| format!("build/{}", target.name));
    let is_here = |folder: &str, format: &str, name: &str| is_for_here(&package.root.join(folder), name, &package.name, format);
    let has_any = |folder: &String| wanted.iter().any(|(format, name)| is_here(folder, format, name));
    let folder = ["build".to_string()].into_iter().chain(own).find(has_any).unwrap_or("build".to_string());
    let (made, lost): (Vec<_>, Vec<_>) = wanted.iter().partition(|(format, name)| is_here(&folder, format, name));
    let places = |all: Vec<&(&'static str, String)>| -> Vec<_> { all.into_iter().map(|(format, name)| (*format, format!("{folder}/{name}"))).collect() };
    let (made, lost) = (places(made), places(lost));
    if made.is_empty() {
        let expected: Vec<_> = lost.iter().map(|(_, place)| place.as_str()).collect();
        let problem = Problem::new("usage", pick("この PC で開けるプラグインが、build/ にない", "build/ has no plug-in that this computer can open"));
        let problem = problem.expected(if lost.is_empty() { "clap / vst3".to_string() } else { expected.join(" ") });
        return report.stop(USAGE, problem.fix("volund forge"));
    }
    for (format, place) in lost {
        let why = say!("この PC 用の {place} がないので、この形式は検査していない", "this format was not tested because there is no {place} for this computer");
        report.skip(format, why);
    }
    Ok(made.into_iter().map(|(format, place)| (format, package.root.join(place))).collect())
}
/// The AU, if there is one. The small host does not open it: only the official checker of macOS (F03) looks at it
fn built_au(package: &Package) -> Option<(&'static str, PathBuf)> {
    let name = format!("{}{}", package.name, forge::suffix("au")?);
    let folders = ["build".to_string()].into_iter().chain(Target::here().map(|target| format!("build/{}", target.name)));
    let is_wanted = cfg!(target_os = "macos") && package.formats.iter().any(|one| one == "au");
    let folder = folders.map(|folder| package.root.join(folder)).find(|folder| is_wanted && is_for_here(folder, &name, &package.name, "au"))?;
    Some(("au", folder.join(name)))
}
/// Is file in folder for this computer? false if it is for another system or CPU. Whether it is broken shows when it is opened (F01 and F02)
fn is_for_here(folder: &Path, file: &str, name: &str, format: &str) -> bool {
    let place = folder.join(file);
    let Some(here) = Target::here() else { return place.exists() };
    let program = if place.is_dir() { folder.join(forge::program(here, name, format)) } else { place };
    let mut head = Vec::new();
    let _ = File::open(&program).and_then(|file| file.take(1 << 16).read_to_end(&mut head)); // the reason why it cannot be read shows when it is opened, too
    program.is_file() && !here.is_foreign(&head)
}

/// What to tell the host: the numbers of the knobs of the common frame, and the place of the records of songs from earlier versions
fn hints(project: &Project, lock: &Lock) -> Vec<OsString> {
    let numbers = project.params.iter().filter(|p| p.frame).filter_map(|p| lock.numbers.get(&p.id));
    let numbers = numbers.map(i64::to_string).collect::<Vec<_>>().join(",");
    let mut hints: Vec<OsString> = vec!["--frame".into(), numbers.into(), "--songs".into(), project.root.join(songs::FOLDER).into()];
    hints.extend(which(project, lock));
    if let Some(mix) = lock.numbers.get("volund.mix") {
        hints.extend(["--mix".into(), mix.to_string().into()]);
    }
    if !project.saved.is_empty() {
        hints.push("--saves".into());
    }
    if project.mpe {
        hints.push("--mpe".into());
    }
    if project.silent {
        hints.push("--silent".into());
    }
    if !project.actions.is_empty() {
        let ids = project.actions.iter().map(|action| action.id.as_str()).collect::<Vec<_>>().join(",");
        hints.extend(["--actions".into(), ids.into()]);
    }
    let hidden: Vec<String> = project.hidden.iter().filter_map(|id| lock.numbers.get(id)).map(i64::to_string).collect();
    if !hidden.is_empty() {
        hints.extend(["--hidden".into(), hidden.join(",").into()]);
    }
    hints
}

/// Which product in the file to open: the id for CLAP, and the number for VST3
pub fn which(project: &Project, lock: &Lock) -> [OsString; 2] {
    ["--plugin".into(), format!("{},{}", project.id, lock.id("vst3")).into()]
}

/// How auval is told which AU to look at: the kind, the code of the product and the code of the maker
fn au(lock: &Lock) -> [String; 3] {
    ["au_type", "au_subtype", "maker"].map(|name| lock.id(name).to_string())
}

// ---- Checking ----

/// The result of looking at one item with one format and rate
#[derive(Clone)]
struct Outcome {
    product: String, // its folder in a suite. Empty for a product on its own
    code: &'static str,
    format: &'static str,
    rate: Option<u32>, // None for the official checkers
    said: Value,       // state, and the other words (title, found, expected, why, measured)
}

impl Outcome {
    fn is(&self, state: &str) -> bool {
        self.said.at("state").text() == Some(state)
    }
    fn text(&self, key: &str) -> &str {
        self.said.at(key).text().unwrap_or_default()
    }
    /// Is it the result for the rate that was asked for?
    fn is_plain(&self) -> bool {
        self.rate.is_none_or(|rate| rate == RATES[0])
    }
    fn data(&self) -> Value {
        let mut out = table([("code", self.code.into()), ("format", self.format.into())]);
        if !self.product.is_empty() {
            out.set("product", self.product.as_str().into());
        }
        if let Some(rate) = self.rate {
            out.set("rate", (rate as usize).into());
        }
        for key in ["state", "title", "found", "expected", "why", "measured", "same"] {
            if let Some(text) = self.said.at(key).text() {
                out.set(key, text.into());
            }
        }
        out
    }
}

fn failed(title: String, found: String, expected: String) -> Value {
    table([("state", "failed".into()), ("title", title.into()), ("found", found.into()), ("expected", expected.into())])
}

/// The answers in the same order. At most half of the CPUs work at the same time
fn at_once<T: Sync, R: Send>(jobs: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let many = thread::available_parallelism().map_or(1, |cpus| cpus.get().div_ceil(2));
    let worker = || {
        let mine = std::iter::from_fn(|| {
            let i = next.fetch_add(1, Ordering::Relaxed);
            Some((i, work(jobs.get(i)?)))
        });
        mine.collect::<Vec<_>>()
    };
    let mut done: Vec<(usize, R)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..many).map(|_| scope.spawn(worker)).collect();
        workers.into_iter().flat_map(|one| one.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    });
    done.sort_by_key(|one| one.0);
    done.into_iter().map(|one| one.1).collect()
}

struct Session<'a> {
    files: Files,
    codes: &'a [&'static str],
    limits: Vec<(&'static str, f64)>, // the relaxed limits
    hints: Vec<OsString>,
    only_bypass: bool, // is Bypass the only knob?
    au: [String; 3],
    part: (&'a Package, usize), // the file, and which product in it
    report: &'a mut Report,
}

type Job = (&'static str, &'static str, u32); // code, format, rate

impl Session<'_> {
    fn asks(&self, code: &str) -> bool {
        self.codes.contains(&code)
    }
    fn limit(&self, code: &str) -> Option<f64> {
        let code = if code == "record" { "S14" } else { code }; // whether the sound changed is decided with the same limit
        self.limits.iter().find(|limit| limit.0 == code).map(|limit| limit.1)
    }
    /// If something failed, or it was told to stop, it ends here
    fn passes(&mut self, summary: &str) -> Done<()> {
        if process::is_stopped() {
            return Err(Stop(STOPPED));
        }
        if self.report.errors() == 0 {
            return Ok(());
        }
        self.report.summary = summary.to_string();
        Err(Stop(FAILED))
    }

    /// Checks everything and puts what does not fit into report. Returns the results of all the checks that ran
    fn inspect(&mut self) -> Vec<Outcome> {
        let mut results = self.measure();
        let closed: Vec<Outcome> = results.iter().filter(|one| one.code == "open" && one.is("failed")).cloned().collect();
        for (code, format) in VALIDATORS {
            if self.asks(code)
                && let Some((_, file)) = self.files.iter().find(|file| file.0 == format)
                && !closed.iter().any(|one| one.format == format)
            {
                results.push(Outcome { product: String::new(), code, format, rate: None, said: self.validate(code, format, file) });
            }
        }
        for code in CODES {
            let format = validator(code);
            let shut = closed.iter().find(|one| Some(one.format) == format);
            if let Some(shut) = shut {
                self.tell(code, &[shut], &[]); // the other items cannot be looked at in this format. Reported even if it was not asked for
            } else if !self.asks(code) {
            } else if let Some(reason) = not_yet(code) {
                self.report.skip(code, reason);
            } else if code == "S02" {
                self.tell_rates(&results, &closed);
            } else if let Some(format) = format.filter(|format| !self.files.iter().any(|file| file.0 == *format)) {
                self.report.skip(code, say!("{0} のプラグインがない", "there is no {0} plug-in", format.to_uppercase()));
            } else if format.is_some() || is_by_host(code) {
                self.tell(code, &results.iter().filter(|one| one.code == code && one.is_plain()).collect::<Vec<_>>(), &closed);
            }
        }
        results
    }

    /// The answers of the host. First looks at whether it opens, and measures nothing in a format that does not open
    fn measure(&self) -> Vec<Outcome> {
        let every_rate = self.asks("S02");
        let needed: Vec<&str> = CODES.into_iter().filter(|code| is_by_host(code) && (self.asks(code) || (every_rate && SOUND.contains(code)))).collect();
        if needed.is_empty() {
            return Vec::new();
        }
        let formats = self.files.iter().map(|file| file.0).filter(|format| *format != "au");
        let mut results = self.ask_all(&formats.map(|format| ("open", format, RATES[0])).collect::<Vec<_>>());
        let opened: Vec<&str> = results.iter().filter(|one| !one.is("failed")).map(|one| one.format).collect();
        let jobs: Vec<Job> = needed.into_iter().flat_map(|code| opened.iter().map(move |format| (code, *format, RATES[0]))).collect();
        results.extend(self.ask_all(&jobs));
        if every_rate {
            // what is bad at the first rate would only show the same thing at the other rates
            let (bad, good): (Vec<&Outcome>, Vec<&Outcome>) = results.iter().filter(|one| SOUND.contains(&one.code)).partition(|one| one.is("failed"));
            let mut jobs: Vec<Job> = RATES[1..].iter().flat_map(|rate| good.iter().map(|one| (one.code, one.format, *rate))).collect();
            let sound = opened.iter().filter(|format| !bad.iter().any(|one| one.format == **format));
            jobs.extend(sound.map(|format| ("S02", *format, RATES[RATES.len() - 1])));
            results.extend(self.ask_all(&jobs));
        }
        results
    }

    fn ask_all(&self, jobs: &[Job]) -> Vec<Outcome> {
        let (timed, others): (Vec<Job>, Vec<Job>) = jobs.iter().partition(|job| TIMED.contains(&job.0));
        let mut results = at_once(&others, |job| self.ask(*job));
        results.extend(timed.into_iter().map(|job| self.ask(job)));
        results
    }

    /// Asks the host about one item
    fn ask(&self, (code, format, rate): Job) -> Outcome {
        let file = self.files.iter().find(|file| file.0 == format).map(|file| file.1.as_os_str()).unwrap_or_default();
        let mut args: Vec<OsString> = vec![file.into(), code.into(), "--rate".into(), rate.to_string().into()];
        args.extend(self.hints.iter().cloned());
        args.extend(self.limit(code).into_iter().flat_map(|limit| ["--limit".into(), limit.to_string().into()]));
        Outcome { product: String::new(), code, format, rate: Some(rate), said: ask_host(args) }
    }

    /// F01 to F03: the official checkers
    fn validate(&self, code: &str, format: &str, file: &Path) -> Value {
        let (package, index) = self.part;
        if format == "vst3" && index > 0 {
            // the official checker always looks at everything in the file
            let title = say!("ファイル全体を 1 度に見るので、{} で調べた", "it looks at the whole file at once, which was done with {}", package.parts[0].folder);
            return table([("state", "skipped".into()), ("title", title.into())]);
        }
        let (variable, name) = (format!("VOLUND_{}_VALIDATOR", format.to_uppercase()), if format == "au" { "auval".into() } else { format!("{format}-validator") });
        // the folder it runs in changes below, so if the place of the tool is given from the current folder, it is resolved first
        let program = env::var_os(&variable).map_or(PathBuf::from(&name), PathBuf::from);
        let program = if program.components().count() > 1 { path::absolute(&program).unwrap_or(program) } else { program };
        // vst3-validator on Windows can only open places written in plain letters and digits. So it runs from right next to the file and gets only the name
        let folder = file.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let name_only = file.file_name().unwrap_or(file.as_os_str());
        let mut tool = Command::new(&program);
        tool.current_dir(folder);
        let ran = match format {
            "clap" => {
                if package.is_suite {
                    tool.args(["validate", "--plugin-id", &package.parts[index].project.id, "--json"]);
                } else {
                    tool.args(["validate", "--json"]);
                }
                run_tool(tool.arg(name_only))
            }
            "vst3" => run_tool(tool.arg(name_only)),
            // whether there is such a tool is looked at before anything is put into the folder of macOS
            _ => run_tool(Command::new(&program).arg("-h")).and_then(|_| run_auval(tool.arg("-v").args(&self.au), file)),
        };
        let (out, failure) = match ran {
            Ok(said) => said,
            Err(e) if e.kind() == ErrorKind::ResourceBusy => return table([("state", "skipped".into()), ("title", e.to_string().into())]),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let title = say!("{name} がない。環境変数 {variable} で場所を指定できる", "{name} not found; {variable} can point to it");
                return table([("state", "skipped".into()), ("title", title.into())]);
            }
            Err(e) => (String::new(), e.to_string()),
        };
        let failures = match format {
            "clap" => clap_failures(&out),
            "vst3" => vst3_failures(&out),
            _ => au_failures(&out),
        };
        let Some(mut failures) = failures.filter(|failures| failure.is_empty() || !failures.is_empty()) else {
            let found = if failure.is_empty() { say!("知らない形の結果", "an unknown form of result") } else { failure };
            return failed(say!("{name} の結果を読み取れない", "cannot read the result of {name}"), found, say!("最後まで動く", "a run to the end"));
        };
        let every = failures.len();
        failures.retain(|(name, _)| !(self.only_bypass && NEEDS_KNOBS.contains(&name.as_str())));
        let (count, missed) = (failures.len(), every - failures.len());
        let mut found = say!("不合格 {count}", "{count} failed");
        if missed > 0 {
            found += &say!("、数えないもの {missed}（つまみが Bypass だけなので）", ", {missed} not counted (Bypass is the only parameter)");
        }
        let limit = self.limit(code).unwrap_or(0.0);
        if count as f64 <= limit {
            return table([("state", "passed".into()), ("measured", found.into())]);
        }
        let listed: Vec<&str> = failures.iter().take(5).map(|failure| failure.0.as_str()).collect();
        let listed = listed.join(", ") + if count > 5 { ", …" } else { "" };
        let found = say!("{found}（{listed}）", "{found} ({listed})");
        let mut said = failed(say!("{name} に合格しない", "{name} does not pass"), found, say!("不合格 {limit}", "{limit} failed"));
        said.set("why", shortened(&failures[0].1, 300).into());
        said
    }

    // ---- Putting the results together ----

    /// Makes one result out of the results of one item for each format. Failed if even one is bad, skipped if there was a format that could not be looked at
    fn tell(&mut self, code: &'static str, results: &[&Outcome], closed: &[Outcome]) {
        let bad: Vec<&Outcome> = results.iter().copied().filter(|one| one.is("failed")).collect();
        for title in unique(bad.iter().map(|one| one.text("title"))) {
            let rows: Vec<&Outcome> = bad.iter().copied().filter(|one| one.text("title") == title).collect();
            let found = unique(rows.iter().map(|one| one.text("found"))).into_iter().map(|found| {
                let names: Vec<_> = rows.iter().filter(|one| one.text("found") == found).map(|one| one.format.to_uppercase()).collect();
                format!("{}: {found}", names.join(pick("・", ", ")))
            });
            let mut problem = Problem::new(code, title).found(found.collect::<Vec<_>>().join(" / ")).expected(rows[0].text("expected"));
            problem.why = rows[0].said.at("why").text().map(str::to_string);
            self.report.problem(problem);
        }
        let skipped = results.iter().filter(|one| one.is("skipped")).map(|one| one.text("title").to_string());
        let shut = closed.iter().map(|one| say!("{0} のプラグインを開けない", "the {0} plug-in cannot be opened", one.format.to_uppercase()));
        let reasons: Vec<String> = skipped.chain(shut).collect();
        if !reasons.is_empty() && bad.is_empty() {
            self.report.skip(code, unique(reasons.iter().map(String::as_str)).join(" / "));
        }
    }

    /// S02. Items that are bad at the first rate are reported under their own code, so they are not counted here (an item that was not asked for is reported here)
    fn tell_rates(&mut self, results: &[Outcome], closed: &[Outcome]) {
        let is_sound = |one: &&Outcome| (one.code == "S02" || SOUND.contains(&one.code)) && one.is("failed");
        let bad: Vec<&Outcome> = results.iter().filter(is_sound).collect();
        let mine: Vec<&Outcome> = bad.iter().copied().filter(|one| !one.is_plain() || !self.asks(one.code)).collect();
        if !mine.is_empty() {
            let texts = unique(mine.iter().map(|one| one.code)).into_iter().map(|code| {
                let rows: Vec<&Outcome> = mine.iter().copied().filter(|one| one.code == code).collect();
                let rates: Vec<String> = rows.iter().filter_map(|one| one.rate).map(|rate| rate.to_string()).collect();
                let rates = unique(rates.iter().map(String::as_str)).join(pick("・", ", "));
                let place = if code == "S02" { String::new() } else { say!("{code}（{rates} Hz）: ", "{code} ({rates} Hz): ") };
                place + rows[0].text("found")
            });
            let found = texts.collect::<Vec<_>>().join(" / ");
            let title = pick("サンプルレートによって、音が変わるか、検査に落ちる", "The sound changes or a check fails at some sample rates");
            let expected = say!(
                "{0} つのレートの全部で S と P に合格し、同じ音になる",
                "S and P pass at all {0} rates, with the same sound",
                RATES.len()
            );
            self.report.problem(Problem::new("S02", title).found(found).expected(expected));
        } else if !bad.is_empty() {
            let first = unique(bad.iter().map(|one| one.code)).join(pick("・", ", "));
            let reason = say!(
                "先に {first} を直す。{0} Hz で不合格なので、ほかのレートで見ていない",
                "fix {first} first; they fail at {0} Hz, so the other rates were not tested",
                RATES[0]
            );
            self.report.skip("S02", reason);
        } else {
            self.tell("S02", &[], closed);
        }
    }
}

/// Asks the host in a separate process. If it crashes, that too becomes a failed result
pub fn ask_host(words: Vec<OsString>) -> Value {
    let lang = ["--lang", if is_english() { "en" } else { "ja" }];
    let (out, failure) = match env::current_exe() {
        Ok(host) => run_tool(Command::new(host).arg(AS_HOST).args(words).args(lang)).unwrap_or_else(|e| (String::new(), e.to_string())),
        Err(e) => (String::new(), e.to_string()),
    };
    // the plug-in may have written something before that
    let said = out.rfind("{\"code\": ").and_then(|at| json::read(out[at..].lines().next()?));
    match said {
        Some(said) if failure.is_empty() => said,
        said => {
            let failure = if failure.is_empty() { say!("結果を出さずに終わった", "it ended without a result") } else { failure };
            let found = if said.is_none() { failure } else { say!("{failure}。検査のあと、閉じるとき", "{failure}, while closing after the check") };
            failed(say!("検査が最後まで動かない", "The check does not run to the end"), found, say!("落ちない", "no crash"))
        }
    }
}

fn unique<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut out = Vec::new();
    for text in texts {
        if !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

/// Joins runs of spaces, and if it is long, shortens it at the end of a word
fn shortened(text: &str, limit: usize) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if out.chars().count() + word.chars().count() + 3 > limit {
            return out + " …";
        }
        out += if out.is_empty() { "" } else { " " };
        out += word;
    }
    out
}

/// Runs a tool. Returns (standard output, how it failed). If it did not fail, the second is empty
fn run_tool(command: &mut Command) -> io::Result<(String, String)> {
    let Said { status, out, err } = match process::run(command, Duration::from_secs(PATIENCE)) {
        Err(e) if e.kind() == ErrorKind::TimedOut => {
            return Ok((String::new(), say!("{PATIENCE} 秒たっても終わらない", "no end after {PATIENCE} seconds")));
        }
        said => said?,
    };
    let out = String::from_utf8_lossy(&out).into_owned();
    if status.success() {
        return Ok((out, String::new()));
    }
    let err = String::from_utf8_lossy(&err); // such as the text of an assert
    Ok((out, err.trim().lines().next_back().map_or_else(|| status.to_string(), |last| say!("{status}（{last}）", "{status} ({last})"))))
}

/// Puts the AU where macOS finds it, and lets auval look at it. ResourceBusy if another build is in the way
fn run_auval(tool: &mut Command, au: &Path) -> io::Result<(String, String)> {
    const LOST: &str = "didn't find the component";
    // The list of AUs belongs to the whole computer, so only one is looked at at a time
    let key = File::create(env::temp_dir().join("volund-auval.lock"))?;
    process::wait_for(|| match key.try_lock() {
        Ok(()) => Ok(Some(())),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    })?;
    let ask = || {
        let start = Instant::now();
        loop {
            // The program that keeps the list still knows the build that was here before, and auval would pass that one. It reads the folders again
            // when it starts, which it does by itself. If it is not running there is nothing to stop, so how this ends does not matter
            process::run(Command::new("killall").args(["-9", "AudioComponentRegistrar"]), Duration::from_secs(10))?;
            let said = run_tool(tool)?;
            if !said.0.contains(LOST) || start.elapsed() > Duration::from_secs(30) {
                return Ok(said);
            }
            thread::sleep(Duration::from_secs(1)); // it has not read them yet
        }
    };
    install::lend(au, &install::var, ask).map_err(|why| io::Error::new(ErrorKind::ResourceBusy, why))?
}

/// (name, reason) of what failed. None if it cannot be read
pub(crate) type Failures = Option<Vec<(String, String)>>;

fn clap_failures(out: &str) -> Failures {
    let said = json::read(out)?;
    let Value::List(results) = said.at("results") else { return None };
    let mut failures = Vec::new();
    for result in results {
        let status = result.at("status");
        if !matches!(status.at("code").text()?, "success" | "skipped" | "warning") {
            let Value::Table(test) = result.at("test") else { return None };
            let details = status.at("details");
            failures.push((test.items.first()?.value.at("test").text()?.to_string(), details.text().map_or(details.to_string(), str::to_string)));
        }
    }
    Some(failures)
}

/// Each part has a title below a line of ----, then the text with lines of ERROR:, then * * PASS or * * FAIL. A FATAL ERROR: ends it at once
pub(crate) fn au_failures(out: &str) -> Failures {
    let (mut failures, mut name, mut why, mut is_title) = (Vec::new(), "auval", "", false);
    for line in out.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if line.starts_with("-----") {
            is_title = true;
            continue;
        }
        if line == "* * FAIL" {
            failures.push((name.to_string(), why.to_string()));
        } else if let Some(text) = line.strip_prefix("FATAL ERROR:") {
            failures.push((name.to_string(), text.trim().to_string()));
        } else if let Some(text) = line.strip_prefix("ERROR:").filter(|_| why.is_empty()) {
            why = text.trim();
        } else if is_title {
            (name, why) = (line.trim_end_matches(':'), "");
        }
        is_title = false;
    }
    let (good, bad) = (out.contains("AU VALIDATION SUCCEEDED"), out.contains("AU VALIDATION FAILED"));
    if bad && failures.is_empty() {
        failures.push((name.to_string(), why.to_string()));
    }
    (good || !failures.is_empty()).then_some(failures)
}

/// They come in this order: [name], text, then [Succeeded] or [XXXXXXX Failed]
fn vst3_failures(out: &str) -> Failures {
    let (mut failures, mut name, mut why, mut count) = (Vec::new(), "", "", None);
    for line in out.lines() {
        if line == "[XXXXXXX Failed]" {
            failures.push((name.to_string(), why.to_string()));
        } else if let Some(title) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            (name, why) = (title, "");
        } else if let Some(text) = line.strip_prefix("ERROR:").filter(|_| why.is_empty()) {
            why = text.trim();
        } else if let Some(result) = line.strip_prefix("Result: ") {
            count = result.split_once(" tests passed, ")?.1.split(' ').next()?.parse::<usize>().ok();
        }
    }
    (count == Some(failures.len())).then_some(failures)
}

// ---- The records of songs from earlier versions (docs/spec.md, chapter 15) ----

/// If a committed record has changed or is gone, the problem that says so. What a person accepted also stops here until it is committed
fn touched(root: &Path) -> Option<Problem> {
    let words = ["diff", "--name-only", "--diff-filter=DMT", "--no-renames", "--relative", "-z", "HEAD", "--", songs::FOLDER];
    let names = git(root, &words)?; // None if it is outside git, or nothing is committed yet
    let names = String::from_utf8_lossy(&names);
    let names: Vec<&str> = names.split('\0').filter(|name| name.ends_with(".toml")).collect();
    let names = names.join(pick("・", ", "));
    let title = say!("コミットした記録が、変わっているか、消えている：{names}", "a committed record was changed or removed: {names}");
    let fix = say!(
        "git checkout HEAD -- {0} で戻す。人が volund temper --record で認めたものなら、コミットする",
        "run git checkout HEAD -- {0}. If a person accepted it with volund temper --record, commit it",
        songs::FOLDER
    );
    (!names.is_empty()).then(|| Problem::new("S14", title).fix(fix))
}

/// A committed record? If git is not used, everything at hand is protected
fn is_kept(root: &Path, name: &str) -> bool {
    if git::is_inside(root) { git(root, &["cat-file", "-e", &format!("HEAD:./{name}")]).is_some() } else { root.join(name).exists() }
}

fn place(version: &str) -> String {
    format!("{}/{version}.toml", songs::FOLDER)
}

/// --record: keeps the songs of the current version together with their sound. If the sound of songs from earlier versions changes, a person has to accept it
fn record(args: &Args, report: &mut Report) -> Done<()> {
    let package = load(args, report)?;
    let Part { project, lock, .. } = &package.parts[0];
    report.skipped.clear();
    if let Some(problem) = touched(&project.root) {
        return report.stop(FAILED, problem);
    }
    let limits = limits(project, report)?;
    let files = built(&package, report)?;
    let (version, out) = (&project.version, project.root.join("build/temper/states"));
    let is_new = !is_kept(&project.root, &place(version));
    let mut hints = hints(project, lock);
    hints.extend(["--out".into(), out.clone().into()]);
    if is_new {
        hints.extend(["--new".into(), version.into()]);
    }

    let mut session = Session { files, codes: &BEFORE_RECORD, limits, hints, only_bypass: project.params.len() == 1, au: au(lock), part: (&package, 0), report };
    session.inspect();
    session.report.skipped.retain(|skipped| !BEFORE_RECORD.contains(&skipped.0)); // for example, there is no record yet
    session.passes(pick("直すまで、記録しない", "nothing is recorded until this is fixed"))?;
    files::remove(&out).or_else(|trouble| cannot_write(&trouble, session.report))?;
    let said = session.ask(("record", session.files[0].0, RATES[0]));
    session.tell("S14", &[&said], &[]);
    session.passes(pick("記録できない", "cannot record"))?;

    let made = songs::read(&out).unwrap_or_default();
    let (new, old): (Vec<&Record>, Vec<&Record>) = made.iter().partition(|one| is_new && one.version == *version);
    if let Some(built) = new.iter().flat_map(|one| &one.songs).find_map(|song| songs::made_by(&song.state)).map(|(_, built)| built).filter(|built| built != version) {
        let title = pick("build/ にあるのは、ほかのバージョンのプラグイン", "the plug-in in build/ has another version");
        return session.report.stop(USAGE, Problem::new("usage", title).found(built).expected(version).fix("volund forge"));
    }
    let changes: Vec<&str> = said.text("measured").lines().collect();
    accept(project, is_new, &old, &changes, session.report)?;
    for one in &made {
        let done = files::put(&project.root.join(place(&one.version)), one.content().as_bytes(), false);
        done.map(|_| ()).or_else(|trouble| cannot_write(&trouble, session.report))?;
    }
    session.codes = &["S14", "P04"];
    session.inspect(); // plays them once more in every format
    session.passes(pick("記録したが、もう一度鳴らすと、同じ音にならない", "recorded, but the songs do not sound the same when played again"))?;

    let Some(songs) = new.first().map(|one| one.songs.len()) else {
        report.summary = say!("{version} の曲は、もう記録してある。音も変わっていない", "{version} is already recorded, and its sound has not changed");
        return Ok(());
    };
    report.files.push(("record".to_string(), place(version)));
    report.summary = say!("{version} の {songs} 曲を記録した", "recorded {songs} songs of {version}");
    if !old.is_empty() {
        let (count, versions) = (changes.len(), old.iter().map(|one| one.version.as_str()).collect::<Vec<_>>().join(pick("・", ", ")));
        report.summary += &say!("。音を変えた曲 {count}（{versions}）", "; {count} songs have a new sound ({versions})");
    }
    report.summary += pick("。コミットする", "; commit them");
    Ok(())
}

/// If the sound of earlier songs changes, makes sure that it may change. changes is the list of the songs that change
fn accept(project: &Project, is_new: bool, old: &[&Record], changes: &[&str], report: &mut Report) -> Done<()> {
    let found = changes.join(" / ");
    if old.is_empty() {
        return Ok(());
    }
    if !is_new {
        let title = say!("{0} は、もう記録してある。音を変えるなら、バージョンを上げる", "{0} is already recorded; a new sound needs a new version", project.version);
        let fix = pick(
            "変えたつもりがなければ、最近の変更を見直す。変えたつもりなら、volund.toml の version を上げ、volund forge のあとで、もう一度実行する",
            "if you did not mean to change it, look at the latest edits; if you did, raise version in volund.toml, run volund forge and run this again",
        );
        return report.stop(FAILED, Problem::new("S14", title).found(found).fix(fix));
    }
    if !old.iter().any(|one| is_kept(&project.root, &place(&one.version))) {
        return Ok(());
    }
    let title = pick(
        "前のバージョンの曲の音が変わる。その曲を開いた人には、これから新しい音で聞こえる",
        "songs from previous versions will sound different to everyone who opens them",
    );
    if check::has_person() {
        return check::ask_person(&format!("{title}\n  {}", changes.join("\n  ")), &project.name, report);
    }
    let fix = pick(
        "変えたつもりがなければ、最近の変更を見直す。変えたつもりなら、人が端末で volund temper --record を実行して認める",
        "if you did not mean to change it, look at the latest edits; if you did, a person accepts it by running volund temper --record in a terminal",
    );
    report.stop(PERSON, Problem::new("person", title).found(found).fix(fix))
}

fn cannot_write(trouble: &Trouble, report: &mut Report) -> Done<()> {
    let problem = Problem::new("file", pick("記録のファイルを書けない", "cannot write the record")).at(trouble.file.display().to_string(), None);
    report.stop(FAILED, problem.why(trouble.why.to_string()))
}

// ---- Summary ----

fn summary(codes: &[&str], report: &Report) -> String {
    let is_failed = |code: &str| report.problems.iter().any(|problem| problem.code == code && !problem.warning);
    let is_skipped = |code: &str| report.skipped.iter().any(|skipped| skipped.0 == code);
    // formats that do not open were reported even if they were not asked for
    let every: Vec<&str> = CODES.into_iter().filter(|code| codes.contains(code) || is_failed(code)).collect();
    let count = |test: &dyn Fn(&str) -> bool| every.iter().filter(|code| test(code)).count();
    let (all, failed, skipped) = (every.len(), count(&is_failed), count(&|code| is_skipped(code) && !is_failed(code)));
    let passed = all - failed - skipped;
    let mut summary = say!(
        "{all} 項目中 {passed} 合格、{failed} 不合格、{skipped} 未実施",
        "{all} checks: {passed} passed, {failed} failed, {skipped} skipped"
    );
    if !report.relaxed.is_empty() {
        let (count, codes) = (report.relaxed.len(), report.relaxed.iter().map(|one| one.0).collect::<Vec<_>>().join(pick("・", ", ")));
        summary += &say!("。基準をゆるめた項目 {count}（{codes}）", "; {count} with a relaxed limit ({codes})");
    }
    summary
}

const NAME: &str = "build/temper/report.json";
/// The results of the last time go away first. If this run ends early, they would look like its own
fn forget(root: &Path, report: &mut Report) {
    if let Err(why) = fs::remove_file(root.join(NAME))
        && !matches!(why.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
    {
        let problem = Problem::new("file", pick("前の結果のファイルを消せない", "cannot remove the result file of the last time")).at(NAME, None);
        report.problem(problem.why(why.to_string()));
    }
}
/// The values measured in items that passed are kept too
fn write(root: &Path, results: &[Outcome], report: &mut Report) {
    report.files.push(("report".to_string(), NAME.to_string()));
    let mut data = report.data();
    data.set("results", Value::List(results.iter().map(Outcome::data).collect()));
    if let Err(trouble) = files::put(&root.join(NAME), format!("{}\n", data.pretty()).as_bytes(), false) {
        report.files.pop();
        let problem = Problem::new("file", pick("結果のファイルを書けない", "cannot write the result file")).at(NAME, None);
        report.problem(problem.why(trouble.why.to_string()).warning());
    }
}
