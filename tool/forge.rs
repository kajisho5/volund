//! volund forge：つまみのコードを作り、cargo でビルドして、build/ に置く（docs/spec.md 13 章）

use crate::check;
use crate::cli::{Args, Opt};
use crate::code;
use crate::files::{self, At, Trouble, from};
use crate::json;
use crate::kit::{self, TARGETS, Target};
use crate::lock::Lock;
use crate::process::{self, is_stopped, wait_for};
use crate::project::{self, FORMATS, Project};
use crate::report::{BUILD, Done, MISSING, Problem, Report, STOPPED, Stop, USAGE};
use crate::source;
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

const MAX_ERRORS: usize = 20; // コンパイルエラーは、最初のもの以外は巻き添えのことが多い

pub fn options() -> Vec<Opt> {
    vec![
        Opt::choice("--target", "OS", &kit::NAMES, pick("この OS 用に作る。build/<名前>/ に置く。書かなければ、この PC 用", "build for these systems, into build/<name>/; for this computer if omitted")).many(),
        Opt::choice("--format", "FORMAT", &FORMATS, pick("この形式だけ作る", "build only these formats")).many(),
        Opt::flag("--debug", pick("デバッグ用に作る。build/debug/ に置く", "build for debugging, into build/debug/")),
        Opt::flag("--clean", pick("前に作ったものを消してから作る", "delete earlier results first")),
    ]
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let (project, lock) = check::inspect(&args.root, report, false)?;
    report.skipped.clear(); // 検査のほうの「未実施」。ここで知らせるのは、作れない形式だけ
    let goals = aim(&args.texts("--target"), args.has("--debug"), report)?;
    let formats = choose(&project, &args.texts("--format"), &goals, report)?;
    let mut forge = Forge { build: args.root.join("build"), project: &project, debug: args.has("--debug"), report };
    let made = forge.make(&lock, &goals, &formats, args.has("--clean"))?;
    let names: Vec<_> = if goals.len() == 1 {
        made.iter().map(|(_, path, size)| format!("{} ({} KB)", from(&args.root, path), size.div_ceil(1024))).collect()
    } else {
        goals.iter().map(|goal| from(&args.root, &args.root.join("build").join(&goal.1))).collect()
    };
    let names = names.join(", ");
    report.summary = say!("作ったもの: {names}", "built {names}");
    report.files.extend(made.into_iter().map(|(name, path, _)| (name, from(&args.root, &path))));
    Ok(())
}

// ---- 相手の OS ----

/// 作る相手と、build/ の中の置き場所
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

// ---- 形式 ----

/// できたものの名前の終わり。まだ作れない形式なら None
pub fn suffix(format: &str) -> Option<&'static str> {
    match format {
        "clap" => Some(".clap"),
        "vst3" => Some(".vst3"),
        "au" => Some(".component"),
        _ => None,
    }
}
/// その OS に、その形式があるか
fn has_format(target: &Target, format: &str) -> bool {
    format != "au" || target.os == "macos"
}

/// 今回作る形式。作れないものは、理由を report に入れて飛ばす
fn choose(project: &Project, asked: &[String], goals: &[Goal], report: &mut Report) -> Done<Vec<&'static str>> {
    if let Some(format) = asked.iter().find(|format| !project.formats.contains(format)) {
        let title = say!("{format} は、この製品の形式に入っていない", "{format} is not one of the formats of this product");
        let problem = Problem::new("usage", title).at(project::FILE, None).found(project.formats.join(" "));
        return report.stop(USAGE, problem.fix(say!("[formats] の build に \"{format}\" を足す", "add \"{format}\" to build in [formats]")));
    }
    let wanted = if asked.is_empty() { &project.formats } else { asked };
    let can_make = |format: &&str| suffix(format).is_some() && goals.iter().any(|goal| has_format(goal.0, format));
    let (can, cannot): (Vec<_>, Vec<_>) = FORMATS.into_iter().filter(|format| wanted.iter().any(|one| one == format)).partition(can_make);
    for format in cannot {
        let name = format.to_uppercase();
        let why = match suffix(format) {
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

/// ホストが読む形。置く場所と、その中身。中のライブラリは、どの形式も同じ
pub fn bundle(target: &Target, project: &Project, lock: &Lock, format: &str, binary: &[u8]) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    if target.os == "macos" {
        let contents = PathBuf::from(format!("{}{}", project.name, suffix(format).unwrap_or_default())).join("Contents");
        files.push((contents.join("Info.plist"), info(project, lock, format).into_bytes()));
        files.push((contents.join("PkgInfo"), b"BNDL????".to_vec()));
    }
    files.push((program(target, &project.name, format), binary.to_vec()));
    files
}
/// できたもののうち、プログラムが入っているファイル
pub fn program(target: &Target, name: &str, format: &str) -> PathBuf {
    let out = PathBuf::from(format!("{name}{}", suffix(format).unwrap_or_default()));
    let (contents, cpu) = (out.join("Contents"), kit::cpu(target.triples[0]));
    match (target.os, format) {
        ("macos", _) => contents.join("MacOS").join(name),
        ("windows", "vst3") => contents.join(if cpu == "aarch64" { "arm64-win" } else { "x86_64-win" }).join(&out),
        (_, "vst3") => contents.join(format!("{cpu}-linux")).join(format!("{name}.so")),
        _ => out,
    }
}

/// macOS の Info.plist
fn info(project: &Project, lock: &Lock, format: &str) -> String {
    let entries = [
        ("CFBundleDevelopmentRegion", "en"),
        ("CFBundleExecutable", &project.name),
        ("CFBundleIdentifier", &format!("{}.{format}", project.id)),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundleName", &project.name),
        ("CFBundlePackageType", "BNDL"),
        ("CFBundleShortVersionString", &project.version),
        ("CFBundleSignature", "????"),
        ("CFBundleVersion", &project.version),
    ];
    let plain = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let rows = |entries: &[(&str, &str)], tabs: &str| -> String {
        entries.iter().map(|(key, value)| format!("{tabs}<key>{key}</key>\n{tabs}<string>{}</string>\n", plain(value))).collect()
    };
    // macOS は、この表で AU を見つける
    let component = if format == "au" {
        let entries = [
            ("name", &*format!("{}: {}", project.maker_name, project.name)),
            ("description", if project.summary.is_empty() { &project.name } else { &project.summary }),
            ("type", lock.id("au_type")),
            ("subtype", lock.id("au_subtype")),
            ("manufacturer", &project.maker_code),
            ("factoryFunction", "volund_au_factory"),
        ];
        // 1.2.3 は 0x010203。1 つの数は 255 まで
        let version = project.version.split('.').fold(0, |sum, part| sum << 8 | part.parse().unwrap_or(255).min(255_u32));
        format!(
            "\t<key>AudioComponents</key>\n\t<array>\n\t\t<dict>\n{}\t\t\t<key>version</key>\n\t\t\t<integer>{version}</integer>\n\
             \t\t\t<key>sandboxSafe</key>\n\t\t\t<true/>\n\t\t</dict>\n\t</array>\n",
            rows(&entries, "\t\t\t")
        )
    } else {
        String::new()
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n{}{component}\t<key>NSHighResolutionCapable</key>\n\t<true/>\n</dict>\n</plist>\n",
        rows(&entries, "\t")
    )
}

// ---- ビルド ----

struct Forge<'a> {
    project: &'a Project,
    build: PathBuf,
    debug: bool,
    report: &'a mut Report,
}

/// 名前（相手を選んだときは「windows/clap」の形）、場所、大きさ
type Made = (String, PathBuf, usize);

impl Forge<'_> {
    /// ファイルを読み書きできなければ、理由を report に入れて止まる
    fn io<T>(&mut self, done: Result<T, Trouble>) -> Done<T> {
        done.or_else(|Trouble { file, why }| {
            if is_stopped() {
                return Err(Stop(STOPPED));
            }
            let problem = Problem::new("file", pick("ファイルを読み書きできない", "cannot read or write a file"));
            self.report.stop(BUILD, problem.at(file.display().to_string(), None).why(why.to_string()))
        })
    }

    fn make(&mut self, lock: &Lock, goals: &[Goal], formats: &[&str], clean: bool) -> Done<Vec<Made>> {
        let _alone = self.io(alone(&self.build))?;
        if clean {
            self.io(self.clean())?;
        }
        self.io(self.sweep())?;
        self.io(self.prepare(lock))?;
        let binaries = self.cargo(goals)?;
        let mut made = Vec::new();
        for ((target, folder), binary) in goals.iter().zip(&binaries) {
            let out = self.build.join(folder);
            for format in formats.iter().filter(|format| has_format(target, format)) {
                for (path, data) in bundle(target, self.project, lock, format, binary) {
                    self.io(files::put(&out.join(path), &data, true))?;
                }
                let name = if folder.ends_with(target.name) { format!("{}/{format}", target.name) } else { format.to_string() };
                made.push((name, out.join(format!("{}{}", self.project.name, suffix(format).unwrap_or_default())), binary.len()));
            }
        }
        Ok(made)
    }

    /// forge が作ったものを消す。検査の結果などは残す
    fn clean(&self) -> Result<(), Trouble> {
        for path in files::list(&self.build).at(&self.build)? {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let is_mine = matches!(&*name, "cargo" | "volund" | "volund.rs" | "debug") || TARGETS.iter().any(|target| target.name == name);
            if is_mine || FORMATS.into_iter().filter_map(suffix).any(|end| name.ends_with(end)) {
                files::remove(&path)?;
            }
        }
        Ok(())
    }

    /// 前の forge が、書いている途中で止められたときの残りを消す。配るもののフォルダに、混ざらないように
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

    /// 製品の Cargo.toml と src/ が読むもの。VOLUND の中身もここに書くので、製品のフォルダだけで、ビルドも IDE も動く
    fn prepare(&self, lock: &Lock) -> Result<(), Trouble> {
        files::put(&self.build.join("volund.rs"), code::code(self.project, lock).as_bytes(), false)?;
        let library = self.build.join("volund");
        files::put(&library.join("Cargo.toml"), source::manifest().as_bytes(), false)?;
        let source = library.join("src");
        let old = check::walk(&source, false).into_iter().flat_map(|folder| folder.files);
        for path in old.filter(|path| !source::FILES.iter().any(|(name, _)| *path == source.join(name))) {
            files::remove(&path)?; // 前のバージョンの VOLUND にだけあったファイル
        }
        for (name, text) in source::FILES {
            files::put(&source.join(name), text.as_bytes(), false)?;
        }
        Ok(())
    }

    /// cargo を動かす。戻り値は、相手ごとの、できたライブラリの中身
    fn cargo(&mut self, goals: &[Goal]) -> Done<Vec<Vec<u8>>> {
        let (root, work) = (self.project.root.clone(), self.build.join("cargo"));
        let triples: Vec<&str> = goals.iter().flat_map(|goal| goal.0.triples).copied().collect();
        self.io(forget_if_missed(&work, &triples))?;
        let mut command = tool("CARGO", "cargo");
        command.args(["build", "--message-format", "json", "--manifest-path"]).arg(root.join("Cargo.toml")).arg("--target-dir").arg(&work);
        if !self.debug {
            command.arg("--release");
        }
        let sources = if self.debug { None } else { self.standard_sources() };
        for triple in &triples {
            let flags = self.io(self.flags(&work, triple, sources.as_deref()))?;
            command.args(["--target", triple, "--config"]).arg(format!("target.{triple}.rustflags = {}", Value::from(flags)));
        }
        if triples.iter().any(|triple| triple.contains("apple")) {
            if env::var_os("MACOSX_DEPLOYMENT_TARGET").is_none() {
                command.env("MACOSX_DEPLOYMENT_TARGET", "11.0");
            }
            if !cfg!(target_os = "macos") {
                command.env("SDKROOT", work.join("kit")); // rustc が、この PC にない Xcode を探さないように
            }
        }
        command.env_remove("RUSTFLAGS").env_remove("CARGO_ENCODED_RUSTFLAGS").current_dir(&root); // 中身は flags に入れた

        let said = loop {
            let (is_done, lines, text) = self.compile(&mut command)?;
            if is_done {
                break lines;
            }
            let told: Vec<&Value> = messages(&lines).collect();
            if !self.io(learn(&work, &triples, &told))? {
                self.check_targets(&triples, &told)?;
                return self.explain(&told, &text);
            }
        };
        let is_mine = |line: &&Value| {
            let target = line.at("target").at("crate_types").list();
            let manifest = Path::new(line.at("manifest_path").text().unwrap_or_default());
            line.at("reason").text() == Some("compiler-artifact") && target.contains(&"cdylib".into()) && manifest.parent() == Some(root.as_path())
        };
        let made: Vec<&Path> = said.iter().filter(is_mine).flat_map(|line| line.at("filenames").list()).filter_map(Value::text).map(Path::new).collect();
        let (mut binaries, mut guessed) = (Vec::new(), BTreeSet::new());
        for (target, _) in goals {
            let mut parts = Vec::new();
            for triple in target.triples {
                let folder = work.join(triple);
                let is_this = |path: &&&Path| path.starts_with(&folder) && path.to_string_lossy().ends_with(target.suffix());
                let Some(library) = made.iter().find(is_this) else {
                    let title = pick("Cargo.toml が、プラグインの形のライブラリを作らない", "Cargo.toml does not build a library that can be a plug-in");
                    let fix = pick("[lib] に crate-type = [\"cdylib\"] と書く", "write crate-type = [\"cdylib\"] in [lib]");
                    return self.report.stop(BUILD, Problem::new("cargo", title).at("Cargo.toml", None).fix(fix));
                };
                self.io(remember(&work, triple, library))?;
                let data = self.io(fs::read(library).at(library))?;
                if !self.project.system_linker {
                    let names = self.io(kit::prepare(&work.join("kit").join(triple), triple))?.guessed;
                    guessed.extend(names.into_iter().filter(|name| has(&data, format!("{name}\0").as_bytes())));
                }
                parts.push(data);
            }
            let binary = if let [one] = &mut parts[..] { std::mem::take(one) } else { kit::universal(&parts) };
            if !has(&binary, b"clap_entry") {
                let fix = pick("src/lib.rs の終わりに 1 度だけ書く: volund::plugin!(製品の型);", "write it once at the end of src/lib.rs: volund::plugin!(YourType);");
                let problem = Problem::new("link", pick("volund::plugin! がない", "volund::plugin! is missing")).at("src/lib.rs", None);
                return self.report.stop(BUILD, problem.fix(fix));
            }
            binaries.push(binary);
        }
        if !guessed.is_empty() {
            let title = pick("この Rust の標準ライブラリが、VOLUND の知らない名前を使う", "the standard library of this Rust uses names VOLUND does not know");
            let fix = pick("新しい volund を入れる。今できたものは、その OS で volund temper をかけて確かめる", "install a newer volund; until then, run volund temper on that system");
            self.report.problem(Problem::new("link", title).warning().found(Vec::from_iter(guessed).join(" ")).fix(fix));
        }
        Ok(binaries)
    }

    /// 使う Rust が入っている場所
    fn sysroot(&self) -> Option<PathBuf> {
        let said = process::run(tool("RUSTC", "rustc").args(["--print", "sysroot"]).current_dir(&self.project.root), Duration::from_secs(60)).ok()?;
        let place = PathBuf::from(String::from_utf8(said.out).ok()?.trim());
        place.join("lib").join("rustlib").is_dir().then_some(place)
    }

    /// 標準ライブラリのソースを入れてある PC では、その場所が、できるものに入る。入れていない PC と同じ、もとの名前に戻す指定
    fn standard_sources(&self) -> Option<String> {
        let place = self.sysroot()?.join("lib").join("rustlib").join("src").join("rust");
        if !place.exists() {
            return None;
        }
        let said = process::run(tool("RUSTC", "rustc").arg("-vV").current_dir(&self.project.root), Duration::from_secs(60)).ok()?;
        let commit = String::from_utf8_lossy(&said.out).lines().find_map(|line| line.strip_prefix("commit-hash: ").map(str::to_string))?;
        Some(format!("--remap-path-prefix={}=/rustc/{commit}", place.display()))
    }

    /// rustc に渡す設定。利用者の .cargo/config.toml や環境変数にある設定も、そのまま残る
    fn flags(&self, work: &Path, triple: &str, sources: Option<&str>) -> Result<Vec<String>, Trouble> {
        let mut flags: Vec<String> = match (env::var("CARGO_ENCODED_RUSTFLAGS"), env::var("RUSTFLAGS")) {
            (Ok(text), _) => text.split('\x1f').filter(|word| !word.is_empty()).map(str::to_string).collect(),
            (_, Ok(text)) => text.split_whitespace().map(str::to_string).collect(),
            _ => Vec::new(),
        };
        // 決まった数の sin などを、コンパイラが先に計算すると、作った PC の答えになる。できるものの中で計算させれば、どこでも同じ答え
        flags.push("-Cllvm-args=-disable-fp-call-folding".to_string());
        if !self.debug {
            // この PC の場所や、作った人の名前を、できるものに入れない。どこで作っても同じものになる。両方に当たるときは、あとのほうが勝つ
            flags.extend(env::home_dir().map(|home| format!("--remap-path-prefix={}=~", home.display())));
            flags.extend(sources.map(str::to_string));
            flags.push(format!("--remap-path-prefix={}=.", self.project.root.display()));
            if triple.contains("windows") {
                flags.extend(["-Clink-arg=/DEBUG:NONE", "-Clink-arg=/BREPRO"].map(str::to_string)); // 作った時刻や、場所から決まる番号も入れない
            }
        }
        // macOS のライブラリは、自分の名前を持つ。書かないと、この PC のフォルダの場所が入る
        let own_name = format!("@rpath/{}", self.project.id);
        if self.project.system_linker {
            if triple.contains("windows") {
                flags.push("-Ctarget-feature=+crt-static".to_string()); // Visual C++ のランタイムを入れていない PC でも動くように
            } else if triple.contains("linux") {
                flags.push("-Clink-arg=-Wl,-z,defs".to_string()); // 中身のない関数を、DAW が開くときでなく、ここで見つける
            } else {
                flags.push(format!("-Clink-arg=-Wl,-install_name,{own_name}"));
            }
            return Ok(flags);
        }
        if triple.contains("apple") {
            flags.extend(["-install_name", &own_name].map(|word| format!("-Clink-arg={word}")));
        }
        let kit = kit::prepare(&work.join("kit").join(triple), triple)?;
        if kit.is_new {
            files::remove(&work.join(triple))?; // cargo は、つなぐ部品が変わったことに気づかない
        }
        flags.extend(kit.flags);
        Ok(flags)
    }

    /// cargo を動かす。うまくいったか、知らせの全部、記録の文
    fn compile(&mut self, command: &mut Command) -> Done<(bool, Vec<Value>, String)> {
        let log = self.build.join("log").join("forge.log");
        let name = from(&self.project.root, &log);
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

fn has(data: &[u8], word: &[u8]) -> bool {
    data.windows(word.len()).any(|part| part == word)
}

/// つなげなかった理由が、標準ライブラリの使う名前が一覧にないことなら、足す。やり直せるか
fn learn(work: &Path, triples: &[&str], told: &[&Value]) -> Result<bool, Trouble> {
    let mut is_new = false;
    for message in told {
        let text = notes(message);
        // どの相手の分かは、つなぐコマンドの中の、部品の場所で分かる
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

/// cargo の知らせのうち、コンパイラの言葉
fn messages(lines: &[Value]) -> impl Iterator<Item = &Value> {
    lines.iter().filter(|line| line.at("reason").text() == Some("compiler-message")).map(|line| line.at("message"))
}
/// コンパイラの言葉に付いた、説明の全部
fn notes(message: &Value) -> String {
    message.at("children").list().iter().filter_map(|child| child.at("message").text()).collect::<Vec<_>>().join("\n")
}

/// 同じ製品の forge を 1 つずつ動かす。戻り値を捨てるか、途中で終わると、OS が鍵を外す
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

/// Rust の道具。環境変数で、別のものを指定できる
fn tool(variable: &str, name: &str) -> Command {
    let mut path = env::var_os("PATH").unwrap_or(if cfg!(windows) { "." } else { "/usr/bin:/bin" }.into());
    let home = env::var_os("CARGO_HOME").map(PathBuf::from).or(env::home_dir().map(|home| home.join(".cargo")));
    if let Some(home) = home {
        path.push(if cfg!(windows) { ";" } else { ":" });
        path.push(home.join("bin")); // 入れたばかりだと、開いている端末の PATH にはまだない
    }
    let mut command = Command::new(env::var_os(variable).unwrap_or(name.into()));
    command.env("PATH", path).env("CARGO_TERM_COLOR", "never");
    command
}

/// 端末にそのまま貼れる形のコマンド
fn shell(command: &Command) -> String {
    let is_plain = |word: &str| !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c));
    let quote = |word: &OsStr| {
        let word = word.to_string_lossy();
        if is_plain(&word) { word.into_owned() } else { format!("'{}'", word.replace('\'', "'\\''")) }
    };
    [command.get_program()].into_iter().chain(command.get_args()).map(quote).collect::<Vec<_>>().join(" ")
}

// cargo は、ファイルの日付が前のビルドより新しいかだけを見る。日付の古いファイルに差し替えると気づかないので、
// 使ったファイルの日付を覚えておき、違っていたら最初から作り直す

/// 1 行目は、できたものの日付。これより新しいファイルなら、cargo も気づく。あとは、使ったファイルの日付と名前
fn used(work: &Path, triple: &str) -> PathBuf {
    work.join(format!("used-{triple}.txt"))
}

fn date_of(path: impl AsRef<Path>) -> Option<u128> {
    let date = fs::metadata(path).and_then(|about| about.modified()).ok()?;
    Some(date.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos())
}

fn remember(work: &Path, triple: &str, library: &Path) -> Result<(), Trouble> {
    let mut text = format!("{}\n", date_of(library).unwrap_or(u128::MAX));
    // 隣に、使ったファイルの一覧がある。名前の中の空白には、\ が付く
    let listed = fs::read_to_string(library.with_extension("d")).unwrap_or_default();
    let names = listed.trim().split_once(": ").map_or("", |two| two.1).replace("\\ ", "\0");
    for name in names.split(' ').map(|name| name.replace('\0', " ")) {
        text += &date_of(&name).map(|date| format!("{date} {name}\n")).unwrap_or_default();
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

// ---- 足りない道具 ----

fn rustup() -> &'static str {
    if cfg!(windows) {
        pick(
            "https://rustup.rs の rustup-init.exe を動かす（途中で、Visual Studio の C++ の部品も入れる）",
            "run rustup-init.exe from https://rustup.rs (it also installs the C++ parts of Visual Studio)",
        )
    } else {
        "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
    }
}
fn linker() -> &'static str {
    match consts::OS {
        "windows" => pick(
            "Visual Studio Installer で「C++ によるデスクトップ開発」を入れる",
            "add \"Desktop development with C++\" in the Visual Studio Installer",
        ),
        "macos" => "xcode-select --install",
        _ => pick("Ubuntu と Debian なら: sudo apt install gcc", "on Ubuntu or Debian: sudo apt install gcc"),
    }
}

/// 「cargo 1.88.0 (…)」のような文にあるバージョン
fn version(text: &str) -> Option<(u32, u32)> {
    let mut numbers = text.split_whitespace().find(|word| word.starts_with(|c: char| c.is_ascii_digit()))?.split('.');
    Some((numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?))
}

// ---- エラーの読み取り ----

/// エラーの場所。ファイルと行
type Spot = Option<(String, Option<usize>)>;

impl Forge<'_> {
    /// 製品の中のファイルなら、製品のフォルダからの場所。rustc は、いちばん上のワークスペースからの場所で書く
    fn inside(&self, name: &str) -> Option<String> {
        let root = &self.project.root;
        let path = root.ancestors().map(|base| base.join(name)).find(|path| path.is_file())?;
        let (path, root) = (fs::canonicalize(path).ok()?, fs::canonicalize(root).ok()?);
        path.starts_with(&root).then(|| from(&root, &path)).filter(|name| !name.starts_with("build/volund/"))
    }

    /// エラーの場所と、そこに付いた言葉。マクロの中なら、製品のコードでそれを使った所
    fn spot(&self, message: &Value) -> (Spot, Option<String>) {
        let mut spans: Vec<&Value> = message.at("spans").list().iter().collect();
        spans.sort_by_key(|span| span.at("is_primary").flag() != Some(true));
        let name = |at: &Value| at.at("file_name").text().unwrap_or_default().to_string();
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

    /// 失敗の理由を report に入れて、止まる
    fn explain<T>(&mut self, told: &[&Value], text: &str) -> Done<T> {
        let log = from(&self.project.root, &self.build.join("log").join("forge.log"));
        let mut errors: Vec<(&str, Spot, Option<String>, &Value)> = Vec::new();
        for message in told {
            let title = message.at("message").text().unwrap_or_default();
            let (spot, label) = self.spot(message);
            let is_error = message.at("level").text().is_some_and(|level| level.starts_with("error")) && !title.starts_with("aborting due to");
            // マクロの中の 2 か所で使っていると、同じものが 2 つ出る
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
                let own = pick(
                    "https://rustup.rs の Rust には付いてくる。ほかの Rust を使うなら、volund.toml に [build] linker = \"system\" と書く",
                    "it comes with Rust from https://rustup.rs; with another Rust, write [build] linker = \"system\" in volund.toml",
                );
                return self.report.stop(MISSING, problem.found(*title).fix(if title.contains("rust-lld") { own } else { linker() }));
            }
            if title.starts_with("linking with ") {
                self.explain_linker(title, message);
                continue;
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

    /// 相手の OS 用の標準ライブラリがないのが理由なら、入れ方を出して止まる
    fn check_targets(&mut self, triples: &[&str], told: &[&Value]) -> Done<()> {
        if !told.iter().any(|message| message.at("code").at("code").text() == Some("E0463")) {
            return Ok(()); // 「can't find crate」でなければ、別の理由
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

    /// 古い Rust なら、直し方を出して止まる
    fn check_rust(&mut self) -> Done<()> {
        let needed = env!("CARGO_PKG_RUST_VERSION");
        let said = process::run(tool("CARGO", "cargo").arg("--version").current_dir(&self.project.root), Duration::from_secs(60));
        let told = said.map(|said| String::from_utf8_lossy(&said.out).trim().to_string()).unwrap_or_default();
        if version(&told).is_none_or(|now| Some(now) >= version(needed)) {
            return Ok(());
        }
        let problem = Problem::new("tool", pick("Rust が古い", "Rust is too old")).found(told);
        let problem = problem.expected(say!("{needed} 以上", "{needed} or newer")).fix(format!("rustup update  /  {}", rustup()));
        self.report.stop(MISSING, problem)
    }

    /// cargo 自身の失敗。「error: 」から始まる段落に、理由が書いてある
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
            // 「--> Cargo.toml:3:1」の形
            let spot = rest.iter().find_map(|line| line.trim_start().strip_prefix("--> ")?.rsplit_once(':')?.0.rsplit_once(':'));
            if let Some((file, line)) = spot {
                problem = problem.at(self.inside(file).unwrap_or(file.to_string()), line.parse().ok());
            }
            self.report.problem(problem);
        }
    }

    fn explain_linker(&mut self, title: &str, message: &Value) {
        let notes = message.at("children").list().iter().filter_map(|child| child.at("message").text());
        let lines: Vec<&str> = notes.flat_map(str::lines).filter(|line| !line.contains("\" \"")).map(str::trim).collect(); // 動かしたコマンドは除く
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
                continue; // ほかの OS 用でも、同じ理由
            }
            let mut problem = Problem::new("link", line);
            if !self.project.system_linker && !line.contains("duplicate") {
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

/// rustc が勧める直し方
fn advice(message: &Value) -> Option<String> {
    let mut texts = Vec::new();
    for child in message.at("children").list() {
        let text = child.at("message").text().unwrap_or_default();
        let is_note = ["the trait ", "the following ", "the full "].iter().any(|start| text.starts_with(start)); // 直し方でなく、説明
        if child.at("level").text() != Some("help") || is_note {
            continue;
        }
        let new = child.at("spans").list().iter().filter_map(|span| span.at("suggested_replacement").text()).map(str::trim);
        let new: Vec<&str> = new.filter(|new| !new.is_empty()).collect();
        texts.push(if new.is_empty() { text.to_string() } else { format!("{text}: {}", new.join(" … ")) });
    }
    (!texts.is_empty()).then(|| texts.join("\n"))
}
