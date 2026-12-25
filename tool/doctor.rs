//! volund doctor: what this computer needs to make plugins, what it lacks, and how to install each (docs/spec.md, chapter 13).
//! It does not guess from names. It asks each tool, and really builds an empty library the way forge does. It installs nothing

use crate::cli::{Args, Opt};
use crate::forge::{check_age, linker, lld, rustup, sysroot, tool};
use crate::kit::{self, TARGETS, Target};
use crate::process;
use crate::project::{self, FORMATS};
use crate::report::{Done, MISSING, Problem, Report, Stop};
use crate::text::{pick, say};
use crate::toml;
use crate::value::{Value, table};
use std::env::{self, consts};
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// The version of clap-validator that VOLUND itself is tested with
pub const CLAP_VALIDATOR: &str = "0.4.1";
/// The library that is built to see whether it works. On Windows and Linux, VOLUND itself has the parts that a C compiler would add
const EMPTY: &str = "\
#[cfg(all(volund_kit, target_os = \"linux\"))] mod linux;
#[cfg(all(volund_kit, windows))] mod windows;
#[unsafe(no_mangle)] pub extern \"C\" fn volund_empty(n: usize) -> usize { vec![1_u8; n].len() }
";
const PATIENCE: Duration = Duration::from_secs(120); // the first start after installing can be slow

pub fn options() -> Vec<Opt> {
    Vec::new()
}

/// One thing that was looked for
struct Found {
    name: String,
    needed: bool,          // without it, no plugin can be made on this computer for this computer
    used: String,          // what it is for. Empty if it is needed
    said: Option<String>,  // the version, or what it can do. None if it is missing
    lost: Option<Problem>, // why it does not work
    fix: String,           // how to install it
}

impl Found {
    fn data(&self) -> Value {
        let state = if self.said.is_some() { "ready" } else { "missing" };
        let mut data = table([("name", self.name.as_str().into()), ("state", state.into()), ("needed", self.needed.into())]);
        if !self.used.is_empty() {
            data.set("use", self.used.as_str().into());
        }
        if let Some(said) = &self.said {
            data.set("found", said.as_str().into());
        } else {
            data.set("fix", self.fix.as_str().into());
        }
        data
    }
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let root = &args.root;
    let mut all = rust(root);
    if all.iter().all(|one| one.said.is_some()) {
        all.push(builds(root, Target::here(), uses_system_linker(root)));
        let place = sysroot(root);
        all.extend(TARGETS.iter().filter(|target| Some(*target) != Target::here()).map(|target| other(target, place.as_deref())));
    }
    all.push(git());
    all.extend(FORMATS.iter().filter_map(|format| validator(format)));

    let is_lost = |one: &&mut Found| one.needed && one.said.is_none();
    let lost: Vec<String> = all.iter_mut().filter(is_lost).map(|one| one.name.clone()).collect();
    report.extra.push(("tools", Value::List(all.iter().map(|one| one.data()).collect())));
    report.text = listed(&all);
    if lost.is_empty() {
        report.summary = pick("この PC で、プラグインを作れる", "this computer can build plugins").to_string();
        return Ok(());
    }
    for one in &mut all {
        if let Some(problem) = one.lost.take().filter(|_| one.needed) {
            report.problem(problem.fix(one.fix.clone()));
        }
    }
    let names = lost.join(", ");
    report.summary = say!("まだプラグインを作れない。足りないもの: {names}", "this computer cannot build plugins yet; missing: {names}");
    Err(Stop(MISSING))
}

/// What is there, then what can be added
fn listed(all: &[Found]) -> String {
    let mut lines = Vec::new();
    let width = all.iter().map(|one| one.name.chars().count()).max().unwrap_or(0);
    for one in all {
        if let Some(said) = &one.said {
            lines.push(format!("  {:width$}  {said}", one.name));
        }
    }
    if !lines.is_empty() {
        lines.insert(0, pick("あるもの:", "Ready:").to_string());
    }
    let more: Vec<&Found> = all.iter().filter(|one| !one.needed && one.said.is_none()).collect();
    if !more.is_empty() {
        lines.push(pick("なくても作れる。要るときに入れるもの:", "Not needed to start. Add them when you want them:").to_string());
        // the command is on a line of its own, so that it can be copied
        lines.extend(more.iter().flat_map(|one| [format!("  {}: {}", one.name, one.used), format!("      {}", one.fix)]));
    }
    lines.join("\n")
}

/// Something that is needed and does not work
fn lost(name: &str, problem: Problem, fix: impl Into<String>) -> Found {
    Found { name: name.to_string(), needed: true, used: String::new(), said: None, lost: Some(problem), fix: fix.into() }
}
fn ready(name: &str, said: String) -> Found {
    Found { name: name.to_string(), needed: true, used: String::new(), said: Some(said), lost: None, fix: String::new() }
}

/// cargo and rustc. If neither is there, that is one problem and not two
fn rust(root: &Path) -> Vec<Found> {
    let mut absent = 0;
    let ask = |(variable, name): (&str, &str)| {
        match process::run(tool(variable, name).arg("--version").current_dir(root), PATIENCE) {
            Ok(said) if said.status.success() => {
                let told = String::from_utf8_lossy(&said.out).trim().to_string();
                match check_age(&told) {
                    None => ready(name, told),
                    Some((problem, fix)) => lost(name, problem, fix),
                }
            }
            Ok(said) => {
                let why = String::from_utf8_lossy(&said.err).trim().to_string();
                lost(name, Problem::new("tool", say!("{name} が動かない", "{name} does not run")).why(why), rustup())
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                absent += 1;
                lost(name, Problem::new("tool", say!("{name} がない", "{name} is not installed")), rustup())
            }
            Err(e) => lost(name, Problem::new("tool", say!("{name} を動かせない", "cannot run {name}")).why(e.to_string()), rustup()),
        }
    };
    let both = [("CARGO", "cargo"), ("RUSTC", "rustc")].map(ask);
    if absent == both.len() { vec![lost("Rust", Problem::new("tool", pick("Rust がない", "Rust is not installed")), rustup())] } else { both.into() }
}

/// Whether the product here links with the tools of this computer. Outside a product, no
fn uses_system_linker(root: &Path) -> bool {
    let read = fs::read_to_string(root.join(project::FILE)).ok().and_then(|text| toml::read(&text).ok());
    read.is_some_and(|table| table.get("build").is_some_and(|build| build.at("linker").text() == Some("system")))
}

/// Builds an empty library for this computer, the way forge does
fn builds(root: &Path, here: Option<&'static Target>, system: bool) -> Found {
    let name = pick("この PC 用の組み立て", "build for this computer");
    let lost = |problem: Problem, fix: String| lost(name, problem, fix);
    let Some(here) = here else {
        let problem = Problem::new("tool", say!("この PC（{0} {1}）用は作れない", "cannot build for this computer ({0} {1})", consts::OS, consts::ARCH));
        return lost(problem, say!("別の OS 用に作る：volund forge --target {}", "build for another system: volund forge --target {}", kit::NAMES.join(" ")));
    };
    let work = Work::new();
    let mut absent = Vec::new();
    for triple in here.triples {
        let said = match work.build(root, triple, here.suffix(), system) {
            Ok(None) => continue,
            Ok(Some(said)) => said,
            Err(why) => return lost(Problem::new("tool", pick("試しに組み立てられない", "cannot try to build")).why(why), rustup().to_string()),
        };
        if said.contains("E0463") {
            absent.push(*triple);
            continue;
        }
        let first = said.lines().find(|line| line.starts_with("error")).unwrap_or_default().to_string();
        if first.contains("linker `") && first.contains("` not found") {
            let problem = Problem::new("tool", pick("プログラムをつなぐ道具（リンカー）がない", "no linker found")).found(first);
            return lost(problem, if system { linker() } else { lld() }.to_string());
        }
        // The line that says why is far from the one that says it failed: "= note: rust-lld: error: …"
        let why = said.lines().rfind(|line| line.contains("error:")).unwrap_or_default().trim().to_string();
        let problem = Problem::new("tool", pick("空のライブラリを組み立てられない", "cannot build an empty library")).found(first);
        return lost(problem.why(why), if system { linker() } else { rustup() }.to_string());
    }
    if !absent.is_empty() {
        let absent = absent.join(" ");
        let problem = Problem::new("tool", pick("標準ライブラリが足りない", "a standard library is missing")).found(&absent);
        return lost(problem, target_add(&absent));
    }
    let with = if system { pick("この PC のリンカーで", "with the linker of this computer") } else { pick("Rust に付いてくる道具だけで", "with only what comes with Rust") };
    ready(name, say!("{0} 用を試した。{with}", "tried for {0}, {with}", here.name))
}

/// How to get the standard library for another system
fn target_add(triples: &str) -> String {
    if asked(tool("RUSTUP", "rustup")).is_some() {
        return format!("rustup target add {triples}");
    }
    // the Rust of a Linux distribution, for example, has only its own system
    say!("https://rustup.rs の Rust を入れてから: rustup target add {triples}", "with Rust from https://rustup.rs: rustup target add {triples}")
}

/// A folder to try in. It disappears after use
pub struct Work(PathBuf);
impl Work {
    pub fn new() -> Work {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        Work(env::temp_dir().join(format!("volund-doctor-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))))
    }
    /// None if it worked. Otherwise what the compiler said. Err if it could not even be tried
    pub fn build(&self, root: &Path, triple: &str, suffix: &str, system: bool) -> Result<Option<String>, String> {
        let folder = self.0.join(triple);
        fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let source = folder.join("empty.rs");
        for (name, text) in [("empty.rs", EMPTY), ("windows.rs", include_str!("../src/platform/windows.rs")), ("linux.rs", include_str!("../src/platform/linux.rs"))] {
            fs::write(folder.join(name), text).map_err(|e| format!("{name}: {e}"))?;
        }
        let mut command = tool("RUSTC", "rustc");
        command.args(["--edition", "2024", "--crate-type", "cdylib", "-Copt-level=3", "-Clto=fat", "-Cpanic=abort", "--target", triple, "-o"]);
        command.arg(folder.join(format!("empty{suffix}"))).arg(&source).current_dir(root).env_remove("RUSTFLAGS");
        if system {
            if triple.contains("windows") {
                command.arg("-Ctarget-feature=+crt-static");
            }
        } else {
            command.args(kit::prepare(&folder.join("kit"), triple).map_err(|e| format!("{}: {}", e.file.display(), e.why))?.flags);
        }
        let said = process::run(&mut command, PATIENCE).map_err(|e| e.to_string())?;
        Ok((!said.status.success()).then(|| String::from_utf8_lossy(&said.err).into_owned()))
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The standard library for another system
fn other(target: &Target, place: Option<&Path>) -> Found {
    let has = |triple: &&&str| place.is_some_and(|place| place.join("lib").join("rustlib").join(triple).join("lib").exists());
    let lost: Vec<&str> = target.triples.iter().filter(|triple| !has(triple)).copied().collect();
    let name = format!("--target {}", target.name);
    let said = lost.is_empty().then(|| pick("この OS 用も作れる", "can build for it too").to_string());
    let used = pick("この PC で、その OS 用も作る", "to build for it on this computer").to_string();
    let fix = if lost.is_empty() { String::new() } else { target_add(&lost.join(" ")) };
    Found { name, needed: false, used, said, lost: None, fix }
}

/// Asks for a version only to see whether it is there
fn asked(mut command: Command) -> Option<String> {
    let said = process::run(command.arg("--version"), PATIENCE).ok()?;
    let text = String::from_utf8_lossy(if said.out.is_empty() { &said.err } else { &said.out }).into_owned();
    Some(text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default().trim().chars().take(60).collect())
}

fn git() -> Found {
    // On macOS without the command line tools, /usr/bin/git is there but only opens a window that offers to install them
    let is_real = consts::OS != "macos" || asked_ok("xcode-select", "-p");
    let fix = match consts::OS {
        "windows" => pick("https://git-scm.com/download/win から入れる", "install it from https://git-scm.com/download/win"),
        "macos" => "xcode-select --install",
        _ => pick("Ubuntu と Debian なら: sudo apt install git", "on Ubuntu or Debian: sudo apt install git"),
    };
    let used = pick("番号や曲が、前のコミットから変わっていないかを確かめる", "to check that ids and songs have not changed since the last commit").to_string();
    Found { name: "git".to_string(), needed: false, used, said: is_real.then(|| asked(Command::new("git"))).flatten(), lost: None, fix: fix.to_string() }
}
fn asked_ok(program: &str, word: &str) -> bool {
    process::run(Command::new(program).arg(word), PATIENCE).is_ok_and(|said| said.status.success())
}

/// The official validator of a format, if temper uses one
fn validator(format: &str) -> Option<Found> {
    let (code, fix) = match format {
        "clap" => ("F01", format!("cargo install --locked --git https://github.com/free-audio/clap-validator --tag {CLAP_VALIDATOR}")),
        "vst3" => (
            "F02",
            say!(
                "https://github.com/steinbergmedia/vst3sdk の validator を CMake で作り、場所を VOLUND_VST3_VALIDATOR に入れる",
                "build \"validator\" in https://github.com/steinbergmedia/vst3sdk with CMake, and set VOLUND_VST3_VALIDATOR to its place"
            ),
        ),
        _ => return None,
    };
    let name = format!("{format}-validator");
    let set = env::var_os(format!("VOLUND_{}_VALIDATOR", format.to_uppercase()));
    // whatever it answers, it is there if it can be started
    let said = asked(Command::new(set.as_deref().unwrap_or(OsStr::new(&name)))).map(|_| say!("volund temper が {code} で使う", "volund temper uses it for {code}"));
    let used = say!("volund temper の {code} で、公式の検査もする", "for the official checks, {code} of volund temper");
    Some(Found { name, needed: false, used, said, lost: None, fix })
}
