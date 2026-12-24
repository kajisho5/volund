//! volund temper：できあがったプラグインを検査する（docs/spec.md 15 章）
//!
//! 検査の中身は、host/ の小さなホスト。ここは、それを項目ごとに別のプロセスで動かして、結果をまとめる

use crate::cli::{Args, Opt};
use crate::files;
use crate::json;
use crate::kit::Target;
use crate::lock::Lock;
use crate::process::{self, Said};
use crate::project::{self, Project};
use crate::report::{Done, Problem, Report, USAGE};
use crate::text::{is_english, pick, say};
use crate::value::{Value, table};
use crate::{AS_HOST, check, forge};
use std::env;
use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

const CODES: [&str; 47] = [
    "C01", "C02", "C03", "C04", "C05", "C06", "C07", //
    "S01", "S02", "S03", "S04", "S05", "S06", "S07", "S08", "S09", "S10", "S11", "S12", "S13", "S14", "S15", "S16", "S17", "S18", //
    "P01", "P02", "P03", "P04", "P05", "P06", "R01", "R02", "R03", "R04", "R05", //
    "U01", "U02", "U03", "U04", "U05", "U06", "F01", "F02", "F03", "F04", "F05",
];
/// C 全部のほかに、--quick で見るもの
const QUICK: [&str; 11] = ["S01", "S03", "S06", "S15", "S16", "P02", "P03", "R01", "U01", "U02", "F01"];

/// S02 のほかの項目は、先頭のレートで見る。S02 は、いちばん後ろのレートの音を、その半分のレートの音と比べる
const RATES: [u32; 6] = [48000, 44100, 88200, 96000, 176_400, 192_000];
/// ホストが見る項目のうち、S02 で全部のレートでも見るもの
const SOUND: [&str; 19] = [
    "S01", "S03", "S04", "S05", "S06", "S07", "S08", "S09", "S10", "S11", "S12", "S13", "S16", "S17", "S18", "P01", "P02", "P03", "P06",
];
/// 時間を測るので、ほかの項目と同時に動かさない
const TIMED: [&str; 2] = ["S07", "S11"];
/// 基準が 1 つの数の項目
const NUMERIC: [&str; 20] = [
    "S01", "S02", "S03", "S04", "S05", "S07", "S08", "S09", "S10", "S11", "S13", "S16", "S17", "S18", "P01", "P02", "R01", "R05", "F01", "F02",
];
const VALIDATORS: [(&str, &str); 2] = [("F01", "clap"), ("F02", "vst3")];
const PATIENCE: u64 = 600; // 1 項目がこの秒数で終わらなければ打ち切る

/// つまみが Bypass だけだと、clap-validator はいつも今と同じ値を送り、「変わらない」と言う。どんな製品でも落ちるので、数えない
const NEEDS_KNOBS: [&str; 2] = ["param-set-events", "param-set-no-cookies"];

pub fn is_code(text: &str) -> bool {
    CODES.contains(&text)
}
fn is_by_host(code: &str) -> bool {
    SOUND.contains(&code) || matches!(code, "R01" | "R05")
}
fn validator(code: &str) -> Option<&'static str> {
    VALIDATORS.iter().find(|one| one.0 == code).map(|one| one.1)
}

/// まだ検査できない理由
pub fn not_yet(code: &str) -> Option<&'static str> {
    Some(match code {
        "S14" => pick(
            "前のバージョンの音を記録する --record を、まだ作っていない",
            "--record, which keeps the sound of the previous version, is not implemented yet",
        ),
        "S15" => pick("録音スイッチを、まだ作っていない", "the recording switch is not implemented yet"),
        "F03" if !cfg!(target_os = "macos") => pick("auval は macOS にしかない", "auval exists only on macOS"),
        "P04" | "P05" | "R02" | "R03" | "R04" | "F03" => pick("この検査を、まだ作っていない", "this check is not implemented yet"),
        "F04" | "F05" => pick("AAX を作る部分は、まだない", "building AAX is not implemented yet"),
        _ if code.starts_with('U') => pick("画面を、まだ作っていない", "the window is not implemented yet"),
        _ => return None,
    })
}

pub fn options() -> Vec<Opt> {
    let record = pick("今の音と保存データを記録する（まだ使えない）", "record the current sound and saved data (not available yet)");
    vec![
        Opt::flag("--quick", pick("60 秒以内で終わる項目だけ", "only the checks that finish within 60 seconds")),
        Opt::value("--only", "S01,R03", pick("この番号の項目だけ", "only these checks")).not_with("--quick"),
        Opt::flag("--record", record),
    ]
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    if args.has("--record") {
        return report.stop(USAGE, Problem::new("usage", pick("--record は、まだ作っていない", "--record is not implemented yet")));
    }
    let codes = match args.text("--only") {
        Some(text) => only(&text, report)?,
        None if args.has("--quick") => CODES.into_iter().filter(|code| code.starts_with('C') || QUICK.contains(code)).collect(),
        None => CODES.to_vec(),
    };
    let (project, lock) = check::inspect(&args.root, report, false).inspect_err(|_| {
        report.summary += pick("。直すまで、プラグインの検査はしない", "; the plug-in is not tested until they are fixed");
    })?;
    let more = pick("ほかの製品との重なりは、volund check --all <フォルダ> で調べる", "use volund check --all <folder> to look for clashes with other products");
    report.skip("C04", more);
    report.skipped.retain(|skipped| codes.contains(&skipped.0));
    let limits = limits(&project, report)?;

    let mut results = Vec::new();
    if codes.iter().any(|code| !code.starts_with('C')) {
        let files = built(&project, report)?;
        let mut session = Session { files, codes: &codes, limits, knobs: knobs(&project, &lock), only_bypass: project.params.len() == 1, report };
        results = session.inspect();
    }
    if process::is_stopped() {
        return Ok(()); // 途中までの結果は、残さない
    }
    report.summary = summary(&codes, report);
    write(&project, &results, report);
    Ok(())
}

// ---- 何を検査するか ----

fn only(text: &str, report: &mut Report) -> Done<Vec<&'static str>> {
    let asked: Vec<String> = text.split(',').map(|word| word.trim().to_uppercase()).collect();
    let unknown: Vec<&str> = asked.iter().map(String::as_str).filter(|word| !is_code(word)).collect();
    if !unknown.is_empty() {
        let title = say!("知らない番号：{}", "unknown check: {}", unknown.join(pick("、", ", ")));
        let expected = pick("C01〜C07、S01〜S18、P01〜P06、R01〜R05、U01〜U06、F01〜F05", "C01-C07, S01-S18, P01-P06, R01-R05, U01-U06, F01-F05");
        return report.stop(USAGE, Problem::new("usage", title).expected(expected));
    }
    Ok(CODES.into_iter().filter(|code| asked.iter().any(|word| word == code)).collect())
}

/// 製品がゆるめた基準（temper.allow）。必ず結果に載せる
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

/// できているプラグイン。形式と場所
type Files = Vec<(&'static str, PathBuf)>;

/// build/ か、なければ build/<この PC の名前>/（forge --target で、ほかの PC で作ったとき）
fn built(project: &Project, report: &mut Report) -> Done<Files> {
    let wanted = VALIDATORS.map(|one| one.1).into_iter().filter(|format| project.formats.iter().any(|one| one == format));
    let wanted: Vec<_> = wanted.map(|format| (format, format!("{}{}", project.name, forge::suffix(format).unwrap_or_default()))).collect();
    let own = Target::here().map(|target| format!("build/{}", target.name));
    let has_any = |folder: &String| wanted.iter().any(|(_, name)| project.root.join(folder).join(name).exists());
    let folder = ["build".to_string()].into_iter().chain(own).find(has_any).unwrap_or("build".to_string());
    let places = wanted.into_iter().map(|(format, name)| (format, format!("{folder}/{name}")));
    let (made, lost): (Vec<_>, Vec<_>) = places.partition(|(_, place)| project.root.join(place).exists());
    if made.is_empty() {
        let expected: Vec<_> = lost.iter().map(|(_, place)| place.as_str()).collect();
        let problem = Problem::new("usage", pick("検査するプラグインが、build/ にない", "there is no plug-in to test in build/"));
        let problem = problem.expected(if lost.is_empty() { "clap / vst3".to_string() } else { expected.join(" ") });
        return report.stop(USAGE, problem.fix("volund forge"));
    }
    for (format, place) in lost {
        report.skip(format, say!("{place} がないので、この形式は検査していない", "this format was not tested because {place} does not exist"));
    }
    Ok(made.into_iter().map(|(format, place)| (format, project.root.join(place))).collect())
}

/// ホストに教える、共通の枠のつまみの番号
fn knobs(project: &Project, lock: &Lock) -> Vec<String> {
    let numbers = project.params.iter().filter(|p| p.frame).filter_map(|p| lock.numbers.get(&p.id));
    let mut knobs = vec!["--frame".to_string(), numbers.map(i64::to_string).collect::<Vec<_>>().join(",")];
    if let Some(mix) = lock.numbers.get("volund.mix") {
        knobs.extend(["--mix".to_string(), mix.to_string()]);
    }
    knobs
}

// ---- 検査する ----

/// 1 項目を、1 つの形式とレートで見た結果
#[derive(Clone)]
struct Outcome {
    code: &'static str,
    format: &'static str,
    rate: Option<u32>, // 公式の検査道具では None
    said: Value,       // state と、ほかの言葉（title・found・expected・why・measured）
}

impl Outcome {
    fn is(&self, state: &str) -> bool {
        self.said.at("state").text() == Some(state)
    }
    fn text(&self, key: &str) -> &str {
        self.said.at(key).text().unwrap_or_default()
    }
    /// 頼まれたレートの結果か
    fn is_plain(&self) -> bool {
        self.rate.is_none_or(|rate| rate == RATES[0])
    }
    fn data(&self) -> Value {
        let mut out = table([("code", self.code.into()), ("format", self.format.into())]);
        if let Some(rate) = self.rate {
            out.set("rate", (rate as usize).into());
        }
        for key in ["state", "title", "found", "expected", "why", "measured"] {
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

/// 同じ順番の答え。同時に動かすのは、CPU の半分まで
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
    limits: Vec<(&'static str, f64)>, // ゆるめた基準
    knobs: Vec<String>,
    only_bypass: bool, // つまみが Bypass だけか
    report: &'a mut Report,
}

type Job = (&'static str, &'static str, u32); // 番号、形式、レート

impl Session<'_> {
    fn asks(&self, code: &str) -> bool {
        self.codes.contains(&code)
    }
    fn limit(&self, code: &str) -> Option<f64> {
        self.limits.iter().find(|limit| limit.0 == code).map(|limit| limit.1)
    }

    /// 全部を検査し、合わない所を report に入れる。戻り値は、動かした検査の結果の全部
    fn inspect(&mut self) -> Vec<Outcome> {
        let mut results = self.measure();
        let closed: Vec<Outcome> = results.iter().filter(|one| one.code == "open" && one.is("failed")).cloned().collect();
        for (code, format) in VALIDATORS {
            if self.asks(code)
                && let Some((_, file)) = self.files.iter().find(|file| file.0 == format)
                && !closed.iter().any(|one| one.format == format)
            {
                results.push(Outcome { code, format, rate: None, said: self.validate(code, format, file) });
            }
        }
        for code in CODES {
            let format = validator(code);
            let shut = closed.iter().find(|one| Some(one.format) == format);
            if let Some(shut) = shut {
                self.tell(code, &[shut], &[]); // この形式では、ほかの項目を見られない。頼まれていなくても知らせる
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

    /// ホストの答え。先に開けるかを見て、開けない形式では何も測らない
    fn measure(&self) -> Vec<Outcome> {
        let every_rate = self.asks("S02");
        let needed: Vec<&str> = CODES.into_iter().filter(|code| is_by_host(code) && (self.asks(code) || (every_rate && SOUND.contains(code)))).collect();
        if needed.is_empty() {
            return Vec::new();
        }
        let mut results = self.ask_all(&self.files.iter().map(|file| ("open", file.0, RATES[0])).collect::<Vec<_>>());
        let opened: Vec<&str> = results.iter().filter(|one| !one.is("failed")).map(|one| one.format).collect();
        let jobs: Vec<Job> = needed.into_iter().flat_map(|code| opened.iter().map(move |format| (code, *format, RATES[0]))).collect();
        results.extend(self.ask_all(&jobs));
        if every_rate {
            // 先頭のレートでだめなものは、ほかのレートで見ても同じことしか分からない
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

    /// ホストに 1 項目を聞く。落ちたら、それも不合格の結果にする
    fn ask(&self, (code, format, rate): Job) -> Outcome {
        let file = self.files.iter().find(|file| file.0 == format).map(|file| file.1.as_os_str()).unwrap_or_default();
        let mut args: Vec<OsString> = vec![AS_HOST.into(), file.into(), code.into(), "--rate".into(), rate.to_string().into()];
        args.extend(["--lang", if is_english() { "en" } else { "ja" }].map(OsString::from));
        args.extend(self.knobs.iter().map(OsString::from));
        args.extend(self.limit(code).into_iter().flat_map(|limit| ["--limit".into(), limit.to_string().into()]));
        let (out, failure) = match env::current_exe() {
            Ok(host) => run_tool(Command::new(host).args(args)).unwrap_or_else(|e| (String::new(), e.to_string())),
            Err(e) => (String::new(), e.to_string()),
        };
        // その前に、プラグインが何か書いていることがある
        let said = out.rfind("{\"code\": ").and_then(|at| json::read(out[at..].lines().next()?));
        let said = match said {
            Some(said) if failure.is_empty() => said,
            said => {
                let failure = if failure.is_empty() { say!("結果を出さずに終わった", "it ended without a result") } else { failure };
                let found = if said.is_none() { failure } else { say!("{failure}。検査のあと、閉じるとき", "{failure}, while closing after the check") };
                failed(say!("検査が最後まで動かない", "The check does not run to the end"), found, say!("落ちない", "no crash"))
            }
        };
        Outcome { code, format, rate: Some(rate), said }
    }

    /// F01・F02：公式の検査道具
    fn validate(&self, code: &str, format: &str, file: &PathBuf) -> Value {
        let (variable, name) = (format!("VOLUND_{}_VALIDATOR", format.to_uppercase()), format!("{format}-validator"));
        let mut tool = Command::new(env::var_os(&variable).unwrap_or(OsString::from(&name)));
        if format == "clap" {
            tool.args(["validate", "--json"]);
        }
        let (out, failure) = match run_tool(tool.arg(file)) {
            Ok(said) => said,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let title = say!("{name} がない。環境変数 {variable} で場所を指定できる", "{name} not found; {variable} can point to it");
                return table([("state", "skipped".into()), ("title", title.into())]);
            }
            Err(e) => (String::new(), e.to_string()),
        };
        let failures = if format == "clap" { clap_failures(&out) } else { vst3_failures(&out) };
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

    // ---- 結果をまとめる ----

    /// 1 項目の、形式ごとの結果を 1 つにする。1 つでもだめなら不合格、見られなかった形式があれば未実施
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

    /// S02。先頭のレートでだめな項目は、その番号のほうで知らせるので、ここでは数えない（頼まれていない項目なら、ここで知らせる）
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

fn unique<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut out = Vec::new();
    for text in texts {
        if !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

/// 空白をまとめて、長ければ単語の切れ目で縮める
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

/// 道具を動かす。戻り値は（標準出力, 失敗のしかた）。失敗がなければ、後ろは空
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
    let err = String::from_utf8_lossy(&err); // assert の文など
    Ok((out, err.trim().lines().next_back().map_or_else(|| status.to_string(), |last| say!("{status}（{last}）", "{status} ({last})"))))
}

/// 不合格の（名前, 理由）。読み取れなければ None
type Failures = Option<Vec<(String, String)>>;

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

/// [名前]、文、[Succeeded] か [XXXXXXX Failed]、の順に並んでいる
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

// ---- まとめ ----

fn summary(codes: &[&str], report: &Report) -> String {
    let is_failed = |code: &str| report.problems.iter().any(|problem| problem.code == code && !problem.warning);
    let is_skipped = |code: &str| report.skipped.iter().any(|skipped| skipped.0 == code);
    // 頼まれていなくても、開けない形式は知らせてある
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

/// 合格した項目で測った値も残す
fn write(project: &Project, results: &[Outcome], report: &mut Report) {
    const NAME: &str = "build/temper/report.json";
    report.files.push(("report".to_string(), NAME.to_string()));
    let mut data = report.data();
    data.set("results", Value::List(results.iter().map(Outcome::data).collect()));
    if let Err(trouble) = files::put(&project.root.join(NAME), format!("{}\n", data.pretty()).as_bytes(), false) {
        report.files.pop();
        let problem = Problem::new("file", pick("結果のファイルを書けない", "cannot write the result file")).at(NAME, None);
        report.problem(problem.why(trouble.why.to_string()).warning());
    }
}
