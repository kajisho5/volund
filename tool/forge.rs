//! volund forge: makes the code of the knobs, builds with cargo, and puts the result in build/ (docs/spec.md, chapter 13)

use crate::check;
use crate::cli::{Args, Opt};
use crate::code;
use crate::engine;
use crate::files::{self, At, Trouble, from};
use crate::header;
use crate::install;
use crate::json;
use crate::kit::{self, TARGETS, Target};
use crate::process::{self, is_stopped, wait_for};
use crate::project::{self, FORMATS};
use crate::report::{BUILD, Done, MISSING, Problem, Report, STOPPED, Stop, USAGE};
use crate::source;
use crate::suite::{self, Package, Part};
use crate::text::{pick, say};
use crate::value::Value;
use std::collections::BTreeSet;
use std::env::{self, consts};
use std::ffi::OsStr;
use std::fs::{self, File, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, UNIX_EPOCH};

const MAX_ERRORS: usize = 20; // compile errors after the first one often only follow from it

pub fn options() -> Vec<Opt> {
    vec![
        Opt::choice("--target", "OS", &kit::NAMES, pick("この OS 用に作る。build/<名前>/ に置く。書かなければ、この PC 用", "build for these systems, into build/<name>/; for this computer if omitted")).many(),
        Opt::choice("--format", "FORMAT", &FORMATS, pick("この形式だけ作る", "build only these formats")).many(),
        Opt::flag("--install", pick("できたものを、DAW が探すフォルダにも置く", "also put the result where the DAW looks")).not_with("--target"),
        Opt::flag("--uninstall", pick("--install が置いたものを取り除く。何も作らない", "take out what --install put there; builds nothing")).not_with("--install"),
        Opt::flag("--no-window", pick("窓を入れずに作る。小さくなり、音は同じ", "build without the window: smaller, with the same sound")),
        Opt::flag("--debug", pick("デバッグ用に作る。build/debug/ に置く", "build for debugging, into build/debug/")),
        Opt::flag("--clean", pick("前に作ったものを消してから作る", "delete earlier results first")),
    ]
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let package = suite::load(&args.root, report)?;
    let build = args.root.join("build");
    if args.has("--uninstall") {
        report.skipped.clear();
        let gone = install::uninstall(&package, &build, &install::var, report)?;
        let names = gone.iter().map(|path| path.display().to_string()).collect::<Vec<_>>().join(", ");
        report.summary = if gone.is_empty() { pick("置いてあるものはない", "nothing was installed").to_string() } else { say!("取り除いたもの: {names}", "removed {names}") };
        return Ok(());
    }
    report.skipped.clear(); // the "skipped" of the checks. What is reported here is only the formats that cannot be built
    let goals = aim(&args.texts("--target"), args.has("--debug"), report)?;
    let formats = choose(&package, &args.texts("--format"), &goals, report)?;
    let linking = if package.system_linker() { Linking::System } else { Linking::Kit };
    let root = if package.is_suite { suite::workshop(&build) } else { args.root.clone() };
    let mut forge = Forge { root, build: build.clone(), own_name: package.id.clone(), places: package.places(), linking, debug: args.has("--debug"), window: !args.has("--no-window"), program: false, used: Vec::new(), others: Vec::new(), report };
    let made = forge.make(&package, &goals, &formats, args.has("--clean"))?;
    if args.has("--install") {
        let kinds = formats.iter().copied().filter(|format| has_format(goals[0].0, format));
        let made: Vec<_> = kinds.zip(made.iter().map(|one| one.1.clone())).filter(|one| one.0 != "app").collect(); // a host has no use for a program
        let there = install::install(&package, &build, &made, &install::var, report)?;
        let names = there.iter().map(|(_, path)| path.display().to_string()).collect::<Vec<_>>().join(", ");
        report.summary = say!("置いたもの: {names}。DAW でプラグインを探し直すと出てくる", "installed {names}. Have your DAW scan its plug-ins again");
        report.files.extend(there.into_iter().map(|(format, path)| (format!("installed/{format}"), path.display().to_string())));
        report.files.extend(made.into_iter().map(|(format, path)| (format.to_string(), from(&args.root, &path))));
        return Ok(());
    }
    let names: Vec<_> = if goals.len() == 1 {
        made.iter().map(|(_, path, size)| format!("{} ({} KB)", from(&args.root, path), size.div_ceil(1024))).collect()
    } else {
        goals.iter().map(|goal| from(&args.root, &args.root.join("build").join(&goal.1))).collect()
    };
    let names = names.join(", ");
    report.summary = say!("作ったもの: {names}", "built {names}");
    let records: Vec<_> = made.iter().map(|(name, path, _)| (format!("record/{name}"), from(&args.root, &engine::place(path)))).collect();
    report.files.extend(made.into_iter().map(|(name, path, _)| (name, from(&args.root, &path))));
    report.files.extend(records);
    Ok(())
}

// ---- The systems to build for ----

/// A system to build for, and its place inside build/
type Goal = (&'static Target, PathBuf);

fn aim(asked: &[String], debug: bool, report: &mut Report) -> Done<Vec<Goal>> {
    let base = Path::new(if debug { "debug" } else { "" });
    if !asked.is_empty() {
        let is_asked = |target: &&Target| asked.iter().any(|name| name == "all" || name == target.name);
        return Ok(TARGETS.iter().filter(is_asked).map(|target| (target, base.join(target.name))).collect());
    }
    let Some(here) = Target::here() else {
        let title = say!("この PC（{0} {1}）用は作れない", "cannot build for this computer ({0} {1})", consts::OS, consts::ARCH);
        return report.stop(USAGE, Problem::new("usage", title).fix(say!("相手を選ぶ：--target {}", "choose --target {}", kit::NAMES.join(" "))));
    };
    Ok(vec![(here, base.to_path_buf())])
}

// ---- Formats ----

/// The end of the name of a plug-in. None for what is not a plug-in, or cannot be built yet
pub fn suffix(format: &str) -> Option<&'static str> {
    match format {
        "clap" => Some(".clap"),
        "vst3" => Some(".vst3"),
        "au" => Some(".component"),
        _ => None,
    }
}
/// The result, seen from build/. A program has a folder of its own, because on Linux it is called like the product, and that could be "log" too
fn result(target: &Target, name: &str, format: &str) -> PathBuf {
    match (format, target.os) {
        ("app", "macos") => Path::new("app").join(format!("{name}.app")),
        ("app", _) => Path::new("app").join(format!("{name}{}", target.program_suffix())),
        _ => PathBuf::from(format!("{name}{}", suffix(format).unwrap_or_default())),
    }
}
/// Does that system have that format?
fn has_format(target: &Target, format: &str) -> bool {
    format != "au" || target.os == "macos"
}

/// The formats to build this time. For those that cannot be built, puts the reason into report and skips them
fn choose(package: &Package, asked: &[String], goals: &[Goal], report: &mut Report) -> Done<Vec<&'static str>> {
    if let Some(format) = asked.iter().find(|format| !package.formats.contains(format)) {
        let title = say!("{format} は、この製品の形式に入っていない", "{format} is not one of the formats of this product");
        let problem = Problem::new("usage", title).at(project::FILE, None).found(package.formats.join(" "));
        return report.stop(USAGE, problem.fix(say!("[formats] の build に \"{format}\" を足す", "add \"{format}\" to build in [formats]")));
    }
    let wanted = if asked.is_empty() { &package.formats } else { asked };
    let can_make = |format: &&str| match *format {
        "app" => !package.is_suite,
        _ => suffix(format).is_some() && goals.iter().any(|goal| has_format(goal.0, format)),
    };
    let (can, cannot): (Vec<_>, Vec<_>) = FORMATS.into_iter().filter(|format| wanted.iter().any(|one| one == format)).partition(can_make);
    for format in cannot {
        let name = format.to_uppercase();
        let why = match suffix(format) {
            None if format == "app" => say!("プログラムは、製品 1 つで動く。その製品のフォルダで作る", "a program runs one product; build it in the folder of that product"),
            None => say!("{name} を作る部分は、まだない", "building {name} is not implemented yet"),
            Some(_) => say!("{name} は macOS だけの形式。--target macos で、この PC でも作れる", "{name} exists only on macOS; --target macos builds it on this computer too"),
        };
        report.skip(format, why);
    }
    if can.is_empty() {
        return report.stop(USAGE, Problem::new("usage", pick("作れる形式がない", "none of the formats can be built")));
    }
    Ok(can)
}

/// The form a host reads: where to put it, and its contents. The library inside is the same in every format
pub fn bundle(target: &Target, package: &Package, format: &str, binary: &[u8]) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    if target.os == "macos" {
        let contents = result(target, &package.name, format).join("Contents");
        files.push((contents.join("Info.plist"), info(package, format).into_bytes()));
        files.push((contents.join("PkgInfo"), format!("{}????", kind(format)).into_bytes()));
    }
    files.push((program(target, &package.name, format), binary.to_vec()));
    files
}
/// The file in the result that holds the program
pub fn program(target: &Target, name: &str, format: &str) -> PathBuf {
    let out = result(target, name, format);
    let (contents, cpu) = (out.join("Contents"), kit::cpu(target.triples[0]));
    match (target.os, format) {
        ("macos", _) => contents.join("MacOS").join(name),
        ("windows", "vst3") => contents.join(if cpu == "aarch64" { "arm64-win" } else { "x86_64-win" }).join(&out),
        (_, "vst3") => contents.join(format!("{cpu}-linux")).join(format!("{name}.so")),
        _ => out,
    }
}

/// What macOS calls it: a program, or something that a program loads
fn kind(format: &str) -> &'static str {
    if format == "app" { "APPL" } else { "BNDL" }
}

/// The Info.plist of macOS
fn info(package: &Package, format: &str) -> String {
    let entries = [
        ("CFBundleDevelopmentRegion", "en"),
        ("CFBundleExecutable", &package.name),
        ("CFBundleIdentifier", &format!("{}.{format}", package.id)),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundleName", &package.name),
        ("CFBundlePackageType", kind(format)),
        ("CFBundleShortVersionString", &package.version),
        ("CFBundleSignature", "????"),
        ("CFBundleVersion", &package.version),
    ];
    let plain = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let rows = |entries: &[(&str, &str)], tabs: &str| -> String {
        entries.iter().map(|(key, value)| format!("{tabs}<key>{key}</key>\n{tabs}<string>{}</string>\n", plain(value))).collect()
    };
    // macOS finds the AUs through this table
    let component = |Part { project, lock, .. }: &Part| {
        let entries = [
            ("name", &*format!("{}: {}", project.maker_name, project.name)),
            ("description", if project.summary.is_empty() { &project.name } else { &project.summary }),
            ("type", lock.id("au_type")),
            ("subtype", lock.id("au_subtype")),
            ("manufacturer", &project.maker_code),
            ("factoryFunction", "volund_au_factory"),
        ];
        // 1.2.3 is 0x010203. Each number goes up to 255
        let version = project.version.split('.').fold(0, |sum, part| sum << 8 | part.parse().unwrap_or(255).min(255_u32));
        format!(
            "\t\t<dict>\n{}\t\t\t<key>version</key>\n\t\t\t<integer>{version}</integer>\n\t\t\t<key>sandboxSafe</key>\n\t\t\t<true/>\n\t\t</dict>\n",
            rows(&entries, "\t\t\t")
        )
    };
    let more = match format {
        "au" => format!("\t<key>AudioComponents</key>\n\t<array>\n{}\t</array>\n", package.parts.iter().map(component).collect::<String>()),
        // macOS shows this when it asks the user whether the program may hear the input. Without it, the program is ended there
        "app" => rows(&[("NSMicrophoneUsageDescription", &format!("{} works on the sound of the input that you choose.", package.name)), ("LSMinimumSystemVersion", "11.0")], "\t"),
        _ => String::new(),
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n{}{more}\t<key>NSHighResolutionCapable</key>\n\t<true/>\n</dict>\n</plist>\n",
        rows(&entries, "\t")
    )
}

// ---- Building ----

/// With what the machine code is joined into one file
#[derive(Clone, Copy, PartialEq)]
pub enum Linking {
    /// The parts that VOLUND brings (tool/kit.rs)
    Kit,
    /// The tools of this computer
    System,
    /// Not at all: for a static library, the program that uses it does that
    None,
}

pub struct Forge<'a> {
    pub root: PathBuf,  // the folder of the Cargo.toml
    pub build: PathBuf, // where everything that is made goes
    pub own_name: String, // the name that the library gives itself on macOS
    pub places: Vec<(PathBuf, String)>, // folders of this computer that do not go into the result, and what is written instead
    pub linking: Linking,
    pub debug: bool,
    pub window: bool, // false leaves out everything that draws
    pub program: bool, // what is linked now is a program, not a library
    pub used: Vec<PathBuf>, // the files that the compiler read for the result collected last
    pub others: Vec<PathBuf>, // in a suite, those that the build.rs of the products in other languages looked at
    pub report: &'a mut Report,
}

/// The name (in the form "windows/clap" when systems were chosen), the place, the size
type Made = (String, PathBuf, usize);
/// The contents, and the number of the sound of each product in it
type Built = (Vec<u8>, Vec<String>);

impl Forge<'_> {
    /// Keeps others from building in the same place until what it returns is dropped
    pub fn alone(&mut self) -> Done<File> {
        let build = self.build.clone();
        self.io(alone(&build))
    }

    /// If a file cannot be read or written, puts the reason into report and stops
    pub fn io<T>(&mut self, done: Result<T, Trouble>) -> Done<T> {
        done.or_else(|Trouble { file, why }| {
            if is_stopped() {
                return Err(Stop(STOPPED));
            }
            let problem = Problem::new("file", pick("ファイルを読み書きできない", "cannot read or write a file"));
            self.report.stop(BUILD, problem.at(file.display().to_string(), None).why(why.to_string()))
        })
    }

    fn make(&mut self, package: &Package, goals: &[Goal], formats: &[&str], clean: bool) -> Done<Vec<Made>> {
        let _alone = self.alone()?;
        if clean {
            self.io(self.clean())?;
        }
        self.io(self.sweep())?;
        self.io(self.prepare(package))?;
        let rust = self.rust();
        let libraries = if formats.iter().any(|format| *format != "app") { self.libraries(goals, package)? } else { Vec::new() };
        let programs = if formats.contains(&"app") { self.programs(goals, package)? } else { Vec::new() };
        let mut made = Vec::new();
        for (i, (target, folder)) in goals.iter().enumerate() {
            let out = self.build.join(folder);
            for format in formats.iter().filter(|format| has_format(target, format)) {
                let (binary, engines) = if *format == "app" { &programs[i] } else { &libraries[i] };
                for (path, data) in bundle(target, package, format, binary) {
                    self.io(files::put(&out.join(path), &data, true))?;
                }
                let place = result(target, &package.name, format);
                let inside = program(target, &package.name, format);
                let inside = from(place.parent().unwrap_or(Path::new("")), &inside);
                let cpus: Vec<&str> = target.triples.iter().map(|triple| kit::cpu(triple)).collect();
                let record = engine::record(package, engines, format, (target.os, &cpus), (&rust, self.debug, self.window), &inside, binary);
                self.io(files::put(&engine::place(&out.join(&place)), record.as_bytes(), false))?;
                let name = if folder.ends_with(target.name) { format!("{}/{format}", target.name) } else { format.to_string() };
                made.push((name, out.join(place), binary.len()));
            }
        }
        Ok(made)
    }

    /// Deletes what forge made. The results of the checks and so on stay
    fn clean(&self) -> Result<(), Trouble> {
        for path in files::list(&self.build).at(&self.build)? {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let is_mine = matches!(&*name, "app" | "cargo" | "volund" | "volund.rs" | "core.h" | "volund.h" | "debug" | "suite") || TARGETS.iter().any(|target| target.name == name);
            if is_mine || FORMATS.into_iter().filter_map(suffix).any(|end| name.ends_with(end) || name.ends_with(&format!("{end}{}", engine::SUFFIX))) {
                files::remove(&path)?;
            }
        }
        Ok(())
    }

    /// Deletes what is left when an earlier forge was stopped while writing, so that it does not get mixed into the folder that is handed out
    fn sweep(&self) -> Result<(), Trouble> {
        let mut rest = files::list(&self.build).at(&self.build)?;
        while let Some(path) = rest.pop() {
            if path.extension().is_some_and(|x| x == "tmp") {
                files::remove(&path)?;
            } else if path.is_dir() && !path.is_symlink() && !["cargo", "log", "temper"].iter().any(|name| path.ends_with(name)) {
                rest.extend(files::list(&path).at(&path)?);
            }
        }
        Ok(())
    }

    /// What the Cargo.toml and src/ of the product read. The contents of VOLUND are written here too, so the build and an IDE work with the product folder alone
    fn prepare(&self, package: &Package) -> Result<(), Trouble> {
        if package.is_suite {
            return suite::write(package, &self.build);
        }
        let Part { project, lock, .. } = &package.parts[0];
        files::put(&self.build.join("volund.rs"), code::code(project, lock).as_bytes(), false)?;
        let (header, parts) = (self.build.join("core.h"), self.build.join("volund.h"));
        if project.foreign {
            files::put(&header, header::finished(&header::header(project)).as_bytes(), false)?;
            files::put(&parts, header::PARTS.as_bytes(), false)?;
        } else {
            files::remove(&header)?;
            files::remove(&parts)?;
        }
        unpack(&self.build.join("volund"), &source::manifest())
    }

    /// What VOLUND is told about this build
    fn settings(&self, package: &Package) -> Vec<&'static str> {
        let mut more = Vec::new();
        if package.foreign() {
            more.push("--cfg=volund_parts");
        }
        if package.is_suite {
            more.push("--cfg=volund_suite");
        }
        if !self.window {
            more.push("--cfg=volund_windowless");
        }
        if self.program {
            more.push("--cfg=volund_app");
        }
        more
    }

    /// Builds the product as a program for each system. The library of the product becomes the program, so its Cargo.toml and build.rs are used as they are
    fn programs(&mut self, goals: &[Goal], package: &Package) -> Done<Vec<Built>> {
        self.program = true;
        let more = self.settings(package);
        let mut programs = Vec::new();
        for (target, _) in goals {
            let mut made = Vec::new();
            for triple in target.triples {
                made.extend(self.cargo(&["rustc", "--lib", "--crate-type", "bin"], &[triple], &|_| more.clone())?); // cargo takes a --crate-type for one system at a time
            }
            let Some(parts) = self.collect(&made, target, target.program_suffix())? else { return self.no_plugin() };
            programs.push((kit::universal(target, parts), self.engines(package)?));
        }
        self.program = false;
        Ok(programs)
    }

    fn no_plugin<T>(&mut self) -> Done<T> {
        let fix = pick("src/lib.rs の終わりに 1 度だけ書く: volund::plugin!(製品の型);", "write it once at the end of src/lib.rs: volund::plugin!(YourType);");
        let problem = Problem::new("link", pick("volund::plugin! がない", "volund::plugin! is missing")).at("src/lib.rs", None);
        self.report.stop(BUILD, problem.fix(fix))
    }

    /// Builds the product for each system. Returns the contents of the library
    fn libraries(&mut self, goals: &[Goal], package: &Package) -> Done<Vec<Built>> {
        let triples: Vec<&str> = goals.iter().flat_map(|goal| goal.0.triples).copied().collect();
        let more = self.settings(package);
        if package.is_suite && package.foreign() {
            self.others = self.cores(package, &triples, &|_| more.clone())?;
        }
        let made = self.cargo(&["build"], &triples, &|_| more.clone())?;
        if package.is_suite {
            self.io(suite::keep(package, &self.build))?;
        }
        let mut binaries = Vec::new();
        for (target, _) in goals {
            let Some(parts) = self.collect(&made, target, target.suffix())? else {
                let title = pick("Cargo.toml が、プラグインの形のライブラリを作らない", "Cargo.toml does not build a library that can be a plug-in");
                let fix = pick("[lib] に crate-type = [\"cdylib\"] と書く", "write crate-type = [\"cdylib\"] in [lib]");
                return self.report.stop(BUILD, Problem::new("cargo", title).at("Cargo.toml", None).fix(fix));
            };
            let binary = kit::universal(target, parts);
            if !has(&binary, b"clap_entry") {
                return self.no_plugin();
            }
            binaries.push((binary, self.engines(package)?));
        }
        Ok(binaries)
    }

    /// In a suite, runs the build.rs of the products whose sound is in another language, and hands what they made to the linker. Returns the files they looked at
    fn cores(&mut self, package: &Package, triples: &[&str], more: &dyn Fn(&str) -> Vec<&'static str>) -> Done<Vec<PathBuf>> {
        let parts: Vec<_> = package.parts.iter().enumerate().filter(|(_, part)| part.project.foreign).collect();
        let names: Vec<String> = parts.iter().map(|(i, part)| suite::core_name(*i, &part.project)).collect();
        let words: Vec<&str> = ["build"].into_iter().chain(names.iter().flat_map(|name| ["--package", name])).collect();
        let lines = self.run(&words, triples, more)?;
        let mut used = Vec::new();
        for triple in triples {
            let (folder, mut said) = (self.work().join(triple), Vec::new());
            for (i, part) in &parts {
                let manifest = suite::core(&self.build, *i).join("Cargo.toml");
                let made = |line: &&Value| line.at("manifest_path").text().is_some_and(|path| Path::new(path) == manifest);
                let files = lines.iter().filter(made).flat_map(|line| line.at("filenames").list()).filter_map(Value::text).map(PathBuf::from);
                let library = files.into_iter().find(|path| path.starts_with(&folder) && path.extension().is_some_and(|end| end == "rlib"));
                used.extend(suite::originals(library.map_or(Vec::new(), |path| used_by(&path)), &self.build, *i, &part.project.root));
                let id = lines.iter().find(made).map(|line| line.at("package_id"));
                let ran = |line: &&Value| line.at("reason").text() == Some("build-script-executed") && Some(line.at("package_id")) == id;
                let out = lines.iter().filter(ran).filter_map(|line| line.at("out_dir").text()).map(Path::new).find(|out| out.starts_with(&folder));
                let text = match out.and_then(Path::parent) {
                    // what it printed. The second place is where an older cargo puts it
                    Some(top) => self.io(fs::read_to_string(top.join("run").join("stdout")).or_else(|_| fs::read_to_string(top.join("output"))).at(top))?,
                    None => String::new(), // it has no build.rs
                };
                said.push((*i, part.folder.as_str(), text));
            }
            if let Some(problem) = self.io(suite::join(&self.build, triple, &said))? {
                return self.report.stop(BUILD, problem);
            }
        }
        Ok(used)
    }

    /// The number of the sound of each product, from the files used for the result collected last
    fn engines(&mut self, package: &Package) -> Done<Vec<String>> {
        let numbers = package.parts.iter().map(|part| engine::of(package, part, &self.used, &self.build, &self.root)).collect();
        self.io(numbers)
    }
    /// The version of Rust that builds it. Empty if it does not say
    fn rust(&self) -> String {
        let said = process::run(tool("RUSTC", "rustc").arg("-V").current_dir(&self.root), Duration::from_secs(60));
        said.map_or(String::new(), |said| String::from_utf8_lossy(&said.out).trim().to_string())
    }

    /// Of the files that cargo made, the contents of the one for each CPU of this system whose name ends in `suffix`. None if there is none
    pub fn collect(&mut self, made: &[PathBuf], target: &Target, suffix: &str) -> Done<Option<Vec<Vec<u8>>>> {
        let work = self.work();
        let (mut parts, mut guessed) = (Vec::new(), BTreeSet::new());
        self.used.clear();
        for triple in target.triples {
            let folder = work.join(triple);
            // a program has no suffix but on Windows, and what is made next to it has one
            let is_kind = |path: &Path| if suffix.is_empty() { path.extension().is_none() } else { path.to_string_lossy().ends_with(suffix) };
            let is_this = |path: &&PathBuf| path.starts_with(&folder) && is_kind(path);
            let Some(library) = made.iter().find(is_this) else { return Ok(None) };
            let used = [used_by(library), self.others.clone()].concat();
            self.io(remember(&work, triple, library, &used))?;
            self.used.extend(used);
            let data = self.io(fs::read(library).at(library))?;
            if self.linking == Linking::Kit {
                let names = self.io(kit::prepare(&work.join("kit").join(triple), triple))?.guessed;
                guessed.extend(names.into_iter().filter(|name| has(&data, format!("{name}\0").as_bytes())));
            }
            parts.push(data);
        }
        if !guessed.is_empty() {
            let title = pick("この Rust の標準ライブラリが、VOLUND の知らない名前を使う", "the standard library of this Rust uses names VOLUND does not know");
            let fix = pick("新しい volund を入れる。今できたものは、その OS で volund temper をかけて確かめる", "install a newer volund; until then, run volund temper on that system");
            self.report.problem(Problem::new("link", title).warning().found(Vec::from_iter(guessed).join(" ")).fix(fix));
        }
        Ok(Some(parts))
    }

    /// Runs cargo with these words, for these kinds of CPU and system. `more` is what rustc is told for each. Returns the files that it made of the package in root
    pub fn cargo(&mut self, words: &[&str], triples: &[&str], more: &dyn Fn(&str) -> Vec<&'static str>) -> Done<Vec<PathBuf>> {
        let said = self.run(words, triples, more)?;
        let is_mine = |line: &&Value| {
            let manifest = Path::new(line.at("manifest_path").text().unwrap_or_default());
            line.at("reason").text() == Some("compiler-artifact") && manifest.parent() == Some(self.root.as_path())
        };
        Ok(said.iter().filter(is_mine).flat_map(|line| line.at("filenames").list()).filter_map(Value::text).map(PathBuf::from).collect())
    }
    /// The same. Returns all that cargo said
    fn run(&mut self, words: &[&str], triples: &[&str], more: &dyn Fn(&str) -> Vec<&'static str>) -> Done<Vec<Value>> {
        let (root, work) = (self.root.clone(), self.work());
        self.io(forget_if_missed(&work, triples))?;
        let mut command = tool("CARGO", "cargo");
        command.args(words).args(["--message-format", "json", "--manifest-path"]).arg(root.join("Cargo.toml")).arg("--target-dir").arg(&work);
        if !self.debug {
            command.arg("--release");
        }
        let sources = if self.debug { None } else { self.standard_sources() };
        for triple in triples {
            let mut flags = self.io(self.flags(&work, triple, sources.as_deref()))?;
            flags.extend(more(triple).into_iter().map(str::to_string));
            command.args(["--target", triple, "--config"]).arg(format!("target.{triple}.rustflags = {}", Value::from(flags)));
        }
        if triples.iter().any(|triple| triple.contains("apple")) {
            if env::var_os("MACOSX_DEPLOYMENT_TARGET").is_none() {
                command.env("MACOSX_DEPLOYMENT_TARGET", "11.0");
            }
            if !cfg!(target_os = "macos") {
                command.env("SDKROOT", work.join("kit")); // so that rustc does not look for Xcode, which this computer does not have
            }
        }
        command.env_remove("RUSTFLAGS").env_remove("CARGO_ENCODED_RUSTFLAGS").current_dir(&root); // their contents are already in flags

        loop {
            let (is_done, lines, text) = self.compile(&mut command)?;
            if is_done {
                return Ok(lines);
            }
            let told: Vec<&Value> = messages(&lines).collect();
            if !self.io(learn(&work, triples, &told))? {
                self.check_targets(triples, &told)?;
                return self.explain(&told, &text);
            }
        }
    }

    /// The folder of cargo. What it makes for a program is kept apart: in one folder, VOLUND would be compiled anew each time the two take turns
    fn work(&self) -> PathBuf {
        let work = self.build.join("cargo");
        if self.program { work.join("app") } else { work }
    }

    /// The place where the Rust in use is installed
    fn sysroot(&self) -> Option<PathBuf> {
        sysroot(&self.root)
    }

    /// On a computer with the source of the standard library installed, its place gets into the result. This setting turns it back into the original name, the same as on a computer without it
    fn standard_sources(&self) -> Option<String> {
        let place = self.sysroot()?.join("lib").join("rustlib").join("src").join("rust");
        if !place.exists() {
            return None;
        }
        let said = process::run(tool("RUSTC", "rustc").arg("-vV").current_dir(&self.root), Duration::from_secs(60)).ok()?;
        let commit = String::from_utf8_lossy(&said.out).lines().find_map(|line| line.strip_prefix("commit-hash: ").map(str::to_string))?;
        Some(format!("--remap-path-prefix={}=/rustc/{commit}", place.display()))
    }

    /// The settings passed to rustc. Those in the user's .cargo/config.toml and environment variables stay in effect
    fn flags(&self, work: &Path, triple: &str, sources: Option<&str>) -> Result<Vec<String>, Trouble> {
        let mut flags: Vec<String> = match (env::var("CARGO_ENCODED_RUSTFLAGS"), env::var("RUSTFLAGS")) {
            (Ok(text), _) => text.split('\x1f').filter(|word| !word.is_empty()).map(str::to_string).collect(),
            (_, Ok(text)) => text.split_whitespace().map(str::to_string).collect(),
            _ => Vec::new(),
        };
        // If the compiler computed things like the sin of a fixed number beforehand, the answer would be that of the computer it was built on. Computed inside the result, it is the same everywhere
        flags.push("-Cllvm-args=-disable-fp-call-folding".to_string());
        if !self.debug {
            // Places on this computer and the name of whoever built it do not go into the result. It comes out the same wherever it is built. When both match, the later one wins
            flags.extend(env::home_dir().map(|home| format!("--remap-path-prefix={}=~", home.display())));
            flags.extend(sources.map(str::to_string));
            flags.extend(self.places.iter().map(|(place, name)| format!("--remap-path-prefix={}={name}", place.display())));
            if triple.contains("windows") {
                flags.extend(["-Clink-arg=/DEBUG:NONE", "-Clink-arg=/BREPRO"].map(str::to_string)); // the time it was made, and the number derived from places, do not go in either
            }
        }
        if self.linking == Linking::None {
            return Ok(flags);
        }
        // A library of macOS holds its own name. If it is not given, the place of the folder on this computer goes in
        let own_name = (!self.program).then(|| format!("@rpath/{}", self.own_name));
        if self.linking == Linking::System {
            if triple.contains("windows") {
                flags.push("-Ctarget-feature=+crt-static".to_string()); // so that it also runs on computers without the Visual C++ runtime
            } else if triple.contains("linux") {
                flags.push("-Clink-arg=-Wl,-z,defs".to_string()); // finds functions without a body here, not when the DAW opens it
            } else {
                flags.extend(own_name.map(|name| format!("-Clink-arg=-Wl,-install_name,{name}")));
            }
            if self.program && triple.contains("windows") {
                flags.extend(kit::program(triple).iter().map(|word| format!("-Clink-arg={word}")));
            }
            return Ok(flags);
        }
        if let Some(name) = own_name.filter(|_| triple.contains("apple")) {
            flags.extend(["-install_name", &name].map(|word| format!("-Clink-arg={word}")));
        }
        if self.program {
            flags.extend(kit::program(triple).iter().map(|word| format!("-Clink-arg={word}")));
        }
        let kit = kit::prepare(&work.join("kit").join(triple), triple)?;
        if kit.is_new {
            files::remove(&work.join(triple))?; // cargo does not notice that the parts to link have changed
        }
        flags.extend(kit.flags);
        Ok(flags)
    }

    /// Runs cargo. Whether it worked, all of its messages, and the text for the log
    fn compile(&mut self, command: &mut Command) -> Done<(bool, Vec<Value>, String)> {
        let log = self.build.join("log").join("forge.log");
        let name = from(&self.root, &log);
        let said = match process::run(command, Duration::MAX) {
            Ok(said) => said,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return self.report.stop(MISSING, Problem::new("tool", pick("Rust がない", "Rust is not installed")).fix(rustup()));
            }
            Err(why) => return self.io(Err(Trouble { file: command.get_program().into(), why })),
        };
        let lines = String::from_utf8_lossy(&said.out);
        let lines: Vec<Value> = lines.lines().filter(|line| line.starts_with('{')).filter_map(json::read).collect();
        let rendered: String = messages(&lines).filter_map(|message| message.at("rendered").text()).collect();
        let text = format!("$ {}\n{}{rendered}", shell(command), String::from_utf8_lossy(&said.err));
        self.io(files::put(&log, text.as_bytes(), false))?;
        self.report.files = vec![("log".to_string(), name)];
        Ok((said.status.success(), lines, text))
    }
}

/// Writes the VOLUND that is inside this tool to a folder, as a package of Rust
pub fn unpack(library: &Path, manifest: &str) -> Result<(), Trouble> {
    files::put(&library.join("Cargo.toml"), manifest.as_bytes(), false)?;
    let source = library.join("src");
    let old = check::walk(&source, false).into_iter().flat_map(|folder| folder.files);
    for path in old.filter(|path| !source::files().any(|(name, _)| *path == source.join(name))) {
        files::remove(&path)?; // a file that only an earlier version of VOLUND had
    }
    for (name, data) in source::files() {
        files::put(&source.join(name), data, false)?;
    }
    Ok(())
}

fn has(data: &[u8], word: &[u8]) -> bool {
    data.windows(word.len()).any(|part| part == word)
}

/// If linking failed because a name that the standard library uses is not in the list, adds it. Is it worth another try?
fn learn(work: &Path, triples: &[&str], told: &[&Value]) -> Result<bool, Trouble> {
    let mut is_new = false;
    for message in told {
        let text = notes(message);
        // which system it is for can be told from the place of the parts in the link command
        let place = text.replace('\\', "/").replace("//", "/");
        for triple in triples.iter().filter(|triple| place.contains(&format!("/kit/{triple}"))) {
            let kit = work.join("kit").join(triple);
            if kit::learn(&kit, &text)? {
                kit::prepare(&kit, triple)?;
                is_new = true;
            }
        }
    }
    Ok(is_new)
}

/// Of the messages of cargo, the words of the compiler
fn messages(lines: &[Value]) -> impl Iterator<Item = &Value> {
    lines.iter().filter(|line| line.at("reason").text() == Some("compiler-message")).map(|line| line.at("message"))
}
/// All the notes attached to the words of the compiler
fn notes(message: &Value) -> String {
    message.at("children").list().iter().filter_map(|child| child.at("message").text()).collect::<Vec<_>>().join("\n")
}

/// Runs forge for the same product one at a time. When the returned value is dropped, or the program ends halfway, the system releases the lock
fn alone(build: &Path) -> Result<File, Trouble> {
    fs::create_dir_all(build).at(build)?;
    let path = build.join(".forge-lock");
    let file = File::create(&path).at(&path)?;
    let is_mine = || match file.try_lock() {
        Ok(()) => Ok(Some(())),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    };
    wait_for(is_mine).at(&path)?;
    Ok(file)
}

/// A tool of Rust. An environment variable can name another one
pub fn tool(variable: &str, name: &str) -> Command {
    let mut path = env::var_os("PATH").unwrap_or(if cfg!(windows) { "." } else { "/usr/bin:/bin" }.into());
    let home = env::var_os("CARGO_HOME").map(PathBuf::from).or(env::home_dir().map(|home| home.join(".cargo")));
    if let Some(home) = home {
        path.push(if cfg!(windows) { ";" } else { ":" });
        path.push(home.join("bin")); // right after installing, it is not in the PATH of an open terminal yet
    }
    let mut command = Command::new(env::var_os(variable).unwrap_or(name.into()));
    command.env("PATH", path).env("CARGO_TERM_COLOR", "never");
    command
}

/// The command in a form that can be pasted into a terminal as it is
fn shell(command: &Command) -> String {
    let is_plain = |word: &str| !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c));
    let quote = |word: &OsStr| {
        let word = word.to_string_lossy();
        if is_plain(&word) { word.into_owned() } else { format!("'{}'", word.replace('\'', "'\\''")) }
    };
    [command.get_program()].into_iter().chain(command.get_args()).map(quote).collect::<Vec<_>>().join(" ")
}

// cargo only looks at whether the date of a file is newer than the last build. It does not notice when a file is replaced by one with an older date,
// so the dates of the files that were used are remembered, and if they differ, everything is built again from the start

/// The first line is the date of the result. With a file newer than this, cargo notices too. After that, the dates and names of the files that were used
fn used(work: &Path, triple: &str) -> PathBuf {
    work.join(format!("used-{triple}.txt"))
}

fn date_of(path: impl AsRef<Path>) -> Option<u128> {
    let date = fs::metadata(path).and_then(|about| about.modified()).ok()?;
    Some(date.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos())
}

/// Next to what cargo made is a list of the files that were used. A space inside a name has a \ in front of it
fn used_by(library: &Path) -> Vec<PathBuf> {
    let listed = fs::read_to_string(library.with_extension("d")).unwrap_or_default();
    let names = listed.trim().split_once(": ").map_or("", |two| two.1).replace("\\ ", "\0");
    names.split(' ').filter(|name| !name.is_empty()).map(|name| name.replace('\0', " ").into()).collect()
}

fn remember(work: &Path, triple: &str, library: &Path, used_by: &[PathBuf]) -> Result<(), Trouble> {
    let mut text = format!("{}\n", date_of(library).unwrap_or(u128::MAX));
    for path in used_by {
        text += &date_of(path).map(|date| format!("{date} {}\n", path.display())).unwrap_or_default();
    }
    files::put(&used(work, triple), text.as_bytes(), false).map(|_| ())
}

fn forget_if_missed(work: &Path, triples: &[&str]) -> Result<(), Trouble> {
    let is_stale = |triple: &&str| {
        let Ok(before) = fs::read_to_string(used(work, triple)) else { return false };
        let mut lines = before.lines();
        let end = lines.next().and_then(|line| line.parse().ok()).unwrap_or(u128::MAX);
        lines.any(|line| {
            let Some((date, name)) = line.split_once(' ') else { return true };
            date_of(name).is_some_and(|now| now.to_string() != date && now <= end)
        })
    };
    if triples.iter().any(is_stale) { files::remove(work) } else { Ok(()) }
}

// ---- Missing tools ----

pub fn rustup() -> &'static str {
    if cfg!(windows) {
        pick(
            "https://rustup.rs の rustup-init.exe を動かす（途中で、Visual Studio の C++ の部品も入れる）",
            "run rustup-init.exe from https://rustup.rs (it also installs the C++ parts of Visual Studio)",
        )
    } else {
        "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
    }
}
pub fn linker() -> &'static str {
    match consts::OS {
        "windows" => pick(
            "Visual Studio Installer で「C++ によるデスクトップ開発」を入れる",
            "add \"Desktop development with C++\" in the Visual Studio Installer",
        ),
        "macos" => "xcode-select --install",
        _ => pick("Ubuntu と Debian なら: sudo apt install gcc", "on Ubuntu or Debian: sudo apt install gcc"),
    }
}

/// How to get rust-lld, which links without the tools of the computer
pub fn lld() -> &'static str {
    pick(
        "https://rustup.rs の Rust には付いてくる。ほかの Rust を使うなら、volund.toml に [build] linker = \"system\" と書く",
        "it comes with Rust from https://rustup.rs; with another Rust, write [build] linker = \"system\" in volund.toml",
    )
}

/// The place where the Rust used in root is installed
pub fn sysroot(root: &Path) -> Option<PathBuf> {
    let said = process::run(tool("RUSTC", "rustc").args(["--print", "sysroot"]).current_dir(root), Duration::from_secs(60)).ok()?;
    let place = PathBuf::from(String::from_utf8(said.out).ok()?.trim());
    place.join("lib").join("rustlib").is_dir().then_some(place)
}

/// If the Rust that said this about its version is too old, the problem and how to fix it
pub fn check_age(told: &str) -> Option<(Problem, String)> {
    let needed = env!("CARGO_PKG_RUST_VERSION");
    if version(told).is_none_or(|now| Some(now) >= version(needed)) {
        return None;
    }
    let problem = Problem::new("tool", pick("Rust が古い", "Rust is too old")).found(told).expected(say!("{needed} 以上", "{needed} or newer"));
    Some((problem, format!("rustup update  /  {}", rustup())))
}

/// The version in a text like "cargo 1.88.0 (…)"
fn version(text: &str) -> Option<(u32, u32)> {
    let mut numbers = text.split_whitespace().find(|word| word.starts_with(|c: char| c.is_ascii_digit()))?.split('.');
    Some((numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?))
}

// ---- Reading the errors ----

/// The place of an error: file and line
type Spot = Option<(String, Option<usize>)>;

impl Forge<'_> {
    /// For a file inside the product, its place from the product folder. rustc writes places from the topmost workspace
    fn inside(&self, name: &str) -> Option<String> {
        let root = &self.root;
        let path = root.ancestors().map(|base| base.join(name)).find(|path| path.is_file())?;
        let (path, root) = (fs::canonicalize(path).ok()?, fs::canonicalize(root).ok()?);
        path.starts_with(&root).then(|| from(&root, &path)).filter(|name| !name.starts_with("build/volund/"))
    }

    /// The place of an error, and the words attached to it. If it is inside a macro, the place in the product code that used the macro
    fn spot(&self, message: &Value) -> (Spot, Option<String>) {
        let mut spans: Vec<&Value> = message.at("spans").list().iter().collect();
        spans.sort_by_key(|span| span.at("is_primary").flag() != Some(true));
        let name = |at: &Value| from(Path::new(""), Path::new(at.at("file_name").text().unwrap_or_default()));
        let line = |at: &Value| at.at("line_start").whole().map(|line| line as usize);
        let label = |span: &Value| span.at("label").text().map(str::to_string);
        for span in &spans {
            let mut at = *span;
            while *at != Value::Null {
                if let Some(file) = self.inside(&name(at)) {
                    return (Some((file, line(at))), label(span));
                }
                at = at.at("expansion").at("span");
            }
        }
        spans.first().map_or((None, None), |span| (Some((name(span), line(span))), label(span)))
    }

    /// Puts the reason for the failure into report and stops
    fn explain<T>(&mut self, told: &[&Value], text: &str) -> Done<T> {
        let log = from(&self.root, &self.build.join("log").join("forge.log"));
        let mut errors: Vec<(&str, Spot, Option<String>, &Value)> = Vec::new();
        for message in told {
            let title = message.at("message").text().unwrap_or_default();
            let (spot, label) = self.spot(message);
            let is_error = message.at("level").text().is_some_and(|level| level.starts_with("error")) && !title.starts_with("aborting due to");
            // if a macro uses it in 2 places, the same one comes twice
            if is_error && !errors.iter().any(|error| error.0 == title && error.1 == spot) {
                errors.push((title, spot, label, message));
            }
        }
        if errors.is_empty() {
            self.check_rust()?;
            self.explain_cargo(text);
            self.report.summary = say!("ビルドに失敗した。全文は {log}", "the build failed; see {log}");
            return Err(Stop(BUILD));
        }
        for (title, spot, label, message) in errors.iter().take(MAX_ERRORS) {
            if title.starts_with("linker `") && title.ends_with("` not found") {
                let problem = Problem::new("tool", pick("プログラムをつなぐ道具（リンカー）がない", "no linker found"));
                return self.report.stop(MISSING, problem.found(*title).fix(if title.contains("rust-lld") { lld() } else { linker() }));
            }
            if title.starts_with("linking with ") {
                self.explain_linker(title, message);
                continue;
            }
            if message.at("code").at("code").text() == Some("E0601") {
                return self.no_plugin(); // there is no main, which plugin! makes for a program
            }
            let code = message.at("code").at("code").text().map(|code| format!(" [{code}]")).unwrap_or_default();
            let mut problem = Problem::new("compile", format!("{title}{code}"));
            (problem.why, problem.fix) = (label.clone(), advice(message));
            if let Some((file, line)) = spot {
                problem = problem.at(file, *line);
            }
            self.report.problem(problem);
        }
        let count = errors.len();
        self.report.summary = say!("コンパイルエラー {count} 件。全文は {log}", "{count} compile error(s); see {log}");
        Err(Stop(BUILD))
    }

    /// If the reason is that the standard library for the system is missing, says how to install it and stops
    fn check_targets(&mut self, triples: &[&str], told: &[&Value]) -> Done<()> {
        if !told.iter().any(|message| message.at("code").at("code").text() == Some("E0463")) {
            return Ok(()); // if it is not "can't find crate", the reason is another one
        }
        let Some(place) = self.sysroot() else { return Ok(()) };
        let lost: Vec<&str> = triples.iter().copied().filter(|triple| !place.join("lib").join("rustlib").join(triple).join("lib").exists()).collect();
        if lost.is_empty() {
            return Ok(());
        }
        let lost = lost.join(" ");
        let title = pick("相手の OS 用の標準ライブラリがない", "the standard library for the other system is not installed");
        self.report.stop(MISSING, Problem::new("tool", title).found(&lost).fix(format!("rustup target add {lost}")))
    }

    /// If Rust is too old, says how to fix it and stops
    fn check_rust(&mut self) -> Done<()> {
        let said = process::run(tool("CARGO", "cargo").arg("--version").current_dir(&self.root), Duration::from_secs(60));
        let told = said.map(|said| String::from_utf8_lossy(&said.out).trim().to_string()).unwrap_or_default();
        match check_age(&told) {
            Some((problem, fix)) => self.report.stop(MISSING, problem.fix(fix)),
            None => Ok(()),
        }
    }

    /// A failure of cargo itself. The reason is in the paragraph that begins with "error: "
    fn explain_cargo(&mut self, text: &str) {
        let mut paragraphs: Vec<(&str, Vec<&str>)> = Vec::new();
        let mut open = false;
        for line in text.lines() {
            if let Some(title) = line.strip_prefix("error: ") {
                paragraphs.push((title, Vec::new()));
                open = true;
            } else if line.starts_with("warning: ") {
                open = false;
            } else if let Some((_, rest)) = paragraphs.last_mut().filter(|_| open) {
                rest.push(line);
            }
        }
        if paragraphs.is_empty() {
            paragraphs.push((pick("ビルドの途中で失敗した", "the build stopped"), Vec::new()));
        }
        for (title, rest) in paragraphs {
            let mut problem = Problem::new("cargo", title);
            problem.found = Some(rest.join("\n").trim().to_string()).filter(|text| !text.is_empty());
            // the form "--> Cargo.toml:3:1"
            let spot = rest.iter().find_map(|line| line.trim_start().strip_prefix("--> ")?.rsplit_once(':')?.0.rsplit_once(':'));
            if let Some((file, line)) = spot {
                problem = problem.at(self.inside(file).unwrap_or(file.to_string()), line.parse().ok());
            }
            if self.report.problems.iter().any(|old| old.title == problem.title && old.found == problem.found) {
                continue; // the same mistake, for another system
            }
            self.report.problem(problem);
        }
    }

    fn explain_linker(&mut self, title: &str, message: &Value) {
        let notes = message.at("children").list().iter().filter_map(|child| child.at("message").text());
        let lines: Vec<&str> = notes.flat_map(str::lines).filter(|line| !line.contains("\" \"")).map(str::trim).collect(); // without the command that was run
        let mut lost: Vec<&str> = Vec::new();
        for line in &lines {
            let is_reason = ["undefined", "unresolved", "duplicate", "unable to find", "not found for", "could not open"].iter().any(|word| line.to_lowercase().contains(word));
            if is_reason && !lost.contains(line) {
                lost.push(line);
            }
        }
        if lost.is_empty() {
            let last = lines[lines.len().saturating_sub(5)..].iter().copied().filter(|line| !line.is_empty()).collect::<Vec<_>>();
            let mut problem = Problem::new("link", title).found(last.join("\n"));
            if lines.iter().any(|line| line.contains("cannot open output file")) && self.build.to_string_lossy().contains('%') {
                let fix = pick("% の入ったフォルダの名前を変える。lld は、そういう場所に書けない", "rename the folder that has % in its name; lld cannot write there");
                problem = problem.fix(fix);
            }
            return self.report.problem(problem);
        }
        for line in lost.into_iter().take(MAX_ERRORS) {
            if self.report.problems.iter().any(|problem| problem.title == line) {
                continue; // the same reason, for another system
            }
            let mut problem = Problem::new("link", line);
            if self.linking == Linking::Kit && !line.contains("duplicate") {
                let fix = pick(
                    "名前が正しいか見る。C や C++ の部品を使うなら、volund.toml に [build] linker = \"system\" と書いて、この PC の道具でつなぐ",
                    "check the name; if it is from a C or C++ library, write [build] linker = \"system\" in volund.toml to link with the tools of this computer",
                );
                problem = problem.fix(fix);
            }
            self.report.problem(problem);
        }
    }
}

/// The fix that rustc suggests
fn advice(message: &Value) -> Option<String> {
    let mut texts = Vec::new();
    for child in message.at("children").list() {
        let text = child.at("message").text().unwrap_or_default();
        let is_note = ["the trait ", "the following ", "the full "].iter().any(|start| text.starts_with(start)); // a note, not a fix
        if child.at("level").text() != Some("help") || is_note {
            continue;
        }
        let new = child.at("spans").list().iter().filter_map(|span| span.at("suggested_replacement").text()).map(str::trim);
        let new: Vec<&str> = new.filter(|new| !new.is_empty()).collect();
        texts.push(if new.is_empty() { text.to_string() } else { format!("{text}: {}", new.join(" … ")) });
    }
    (!texts.is_empty()).then(|| texts.join("\n"))
}
