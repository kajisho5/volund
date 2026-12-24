//! volund forge：つまみのコードを作り、cargo でビルドして、build/ に置く（docs/spec.md 13 章）

use crate::check;
use crate::cli::{Args, Opt};
use crate::code;
use crate::files::{self, At, Trouble, from};
use crate::json;
use crate::lock::Lock;
use crate::process::{self, is_stopped, wait_for};
use crate::project::{self, FORMATS, Project};
use crate::report::{BUILD, Done, MISSING, Problem, Report, STOPPED, Stop, USAGE};
use crate::source;
use crate::text::{pick, say};
use crate::value::Value;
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
        Opt::choice("--format", "FORMAT", &FORMATS, pick("この形式だけ作る", "build only these formats")).many(),
        Opt::flag("--debug", pick("デバッグ用に作る。build/debug/ に置く", "build for debugging, into build/debug/")),
        Opt::flag("--clean", pick("前に作ったものを消してから作る", "delete earlier results first")),
    ]
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let (project, lock) = check::inspect(&args.root, report, false)?;
    report.skipped.clear(); // 検査のほうの「未実施」。ここで知らせるのは、作れない形式だけ
    let formats = choose(&project, &args.texts("--format"), report)?;
    let mut forge = Forge { build: args.root.join("build"), project: &project, debug: args.has("--debug"), report };
    let made = forge.make(&lock, &formats, args.has("--clean"))?;
    let names = made.iter().map(|(_, path, size)| format!("{} ({} KB)", from(&args.root, path), size.div_ceil(1024)));
    let names = names.collect::<Vec<_>>().join(", ");
    report.summary = say!("作ったもの: {names}", "built {names}");
    report.files.extend(made.iter().map(|(format, path, _)| (*format, from(&args.root, path))));
    Ok(())
}

// ---- 形式 ----

/// できたものの名前の終わり。まだ作れない形式なら None
pub fn suffix(format: &str) -> Option<&'static str> {
    match format {
        "clap" => Some(".clap"),
        "vst3" => Some(".vst3"),
        _ => None,
    }
}

/// 今回作る形式。作れないものは、理由を report に入れて飛ばす
fn choose(project: &Project, asked: &[String], report: &mut Report) -> Done<Vec<&'static str>> {
    if let Some(format) = asked.iter().find(|format| !project.formats.contains(format)) {
        let title = say!("{format} は、この製品の形式に入っていない", "{format} is not one of the formats of this product");
        let problem = Problem::new("usage", title).at(project::FILE, None).found(project.formats.join(" "));
        return report.stop(USAGE, problem.fix(say!("[formats] の build に \"{format}\" を足す", "add \"{format}\" to build in [formats]")));
    }
    let wanted = if asked.is_empty() { &project.formats } else { asked };
    let (can, cannot): (Vec<_>, Vec<_>) = FORMATS.into_iter().filter(|format| wanted.iter().any(|one| one == format)).partition(|format| suffix(format).is_some());
    for format in cannot {
        let name = format.to_uppercase();
        report.skip(format, say!("{name} を作る部分は、まだない", "building {name} is not implemented yet"));
    }
    if can.is_empty() {
        return report.stop(USAGE, Problem::new("usage", pick("作れる形式がない", "none of the formats can be built")));
    }
    Ok(can)
}

/// ホストが読む形。置く場所と、その中身。中のライブラリは、どの形式も同じ
pub fn bundle(os: &str, project: &Project, format: &str, binary: &[u8]) -> Vec<(PathBuf, Vec<u8>)> {
    let name = &project.name;
    let out = PathBuf::from(format!("{name}{}", suffix(format).unwrap_or_default()));
    let contents = out.join("Contents");
    match (os, format) {
        ("macos", _) => vec![
            (contents.join("Info.plist"), info(project, format).into_bytes()),
            (contents.join("PkgInfo"), b"BNDL????".to_vec()),
            (contents.join("MacOS").join(name), binary.to_vec()),
        ],
        ("windows", "vst3") => vec![(contents.join("x86_64-win").join(&out), binary.to_vec())],
        (_, "vst3") => vec![(contents.join(format!("{}-linux", consts::ARCH)).join(format!("{name}.so")), binary.to_vec())],
        _ => vec![(out, binary.to_vec())],
    }
}

/// macOS の Info.plist
fn info(project: &Project, format: &str) -> String {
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
    let rows = entries.map(|(key, value)| format!("\t<key>{key}</key>\n\t<string>{}</string>\n", plain(value)));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n{}\t<key>NSHighResolutionCapable</key>\n\t<true/>\n</dict>\n</plist>\n",
        rows.concat()
    )
}

// ---- ビルド ----

struct Forge<'a> {
    project: &'a Project,
    build: PathBuf,
    debug: bool,
    report: &'a mut Report,
}

/// 形式、できたもの、その大きさ
type Made = (&'static str, PathBuf, usize);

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

    fn make(&mut self, lock: &Lock, formats: &[&'static str], clean: bool) -> Done<Vec<Made>> {
        let _alone = self.io(alone(&self.build))?;
        if clean {
            self.io(self.clean())?;
        }
        self.io(self.sweep())?;
        self.io(self.prepare(lock))?;
        let binary = self.cargo()?;
        let out = if self.debug { self.build.join("debug") } else { self.build.clone() };
        let mut made = Vec::new();
        for format in formats {
            for (path, data) in bundle(consts::OS, self.project, format, &binary) {
                self.io(files::put(&out.join(path), &data, true))?;
            }
            made.push((*format, out.join(format!("{}{}", self.project.name, suffix(format).unwrap_or_default())), binary.len()));
        }
        Ok(made)
    }

    /// forge が作ったものを消す。検査の結果などは残す
    fn clean(&self) -> Result<(), Trouble> {
        for path in files::list(&self.build).at(&self.build)? {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if matches!(&*name, "cargo" | "volund" | "volund.rs" | "debug") || name.ends_with(".clap") || name.ends_with(".vst3") {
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

    /// cargo を動かす。戻り値は、できたライブラリの中身
    fn cargo(&mut self) -> Done<Vec<u8>> {
        let (root, work) = (self.project.root.clone(), self.build.join("cargo"));
        let mut command = cargo();
        command.args(["build", "--message-format", "json", "--manifest-path"]).arg(root.join("Cargo.toml")).arg("--target-dir").arg(&work);
        if !self.debug {
            command.arg("--release");
            // この PC の場所や、作った人の名前を、できるものに入れない。どこで作っても同じものになる。両方に当たるときは、あとのほうが勝つ
            let home = env::home_dir().map(|home| format!("--remap-path-prefix={}=~", home.display()));
            let here = format!("--remap-path-prefix={}=.", root.display());
            command.args(flags("all()", &home.iter().map(String::as_str).chain([&*here]).collect::<Vec<_>>()));
        }
        if cfg!(windows) {
            command.args(flags("target_env = \"msvc\"", &["-Ctarget-feature=+crt-static"])); // Visual C++ のランタイムを入れていない PC でも動くように
        }
        if cfg!(target_os = "linux") {
            command.args(flags("target_os = \"linux\"", &["-Clink-arg=-Wl,-z,defs"])); // 中身のない関数を、DAW が開くときでなく、ここで見つける
        }
        if cfg!(target_os = "macos") {
            command.args(["--target", "aarch64-apple-darwin", "--target", "x86_64-apple-darwin"]);
            if env::var_os("MACOSX_DEPLOYMENT_TARGET").is_none() {
                command.env("MACOSX_DEPLOYMENT_TARGET", "11.0");
            }
        }
        self.io(forget_if_missed(&work))?;
        let said = self.compile(command.current_dir(&root))?;
        let is_mine = |line: &&Value| {
            let target = line.at("target").at("crate_types").list();
            let manifest = Path::new(line.at("manifest_path").text().unwrap_or_default());
            line.at("reason").text() == Some("compiler-artifact") && target.contains(&"cdylib".into()) && manifest.parent() == Some(root.as_path())
        };
        let names = said.iter().filter(is_mine).flat_map(|line| line.at("filenames").list()).filter_map(Value::text);
        let mut made: Vec<PathBuf> = names.filter(|name| name.ends_with(consts::DLL_SUFFIX)).map(PathBuf::from).collect();
        if made.is_empty() {
            let title = pick("Cargo.toml が、プラグインの形のライブラリを作らない", "Cargo.toml does not build a library that can be a plug-in");
            let fix = pick("[lib] に crate-type = [\"cdylib\"] と書く", "write crate-type = [\"cdylib\"] in [lib]");
            return self.report.stop(BUILD, Problem::new("cargo", title).at("Cargo.toml", None).fix(fix));
        }
        self.io(remember(&work, &made))?;
        if made.len() > 1 {
            // macOS：2 種類の CPU の分を 1 つにする
            let both = work.join(format!("both{}", consts::DLL_SUFFIX));
            let joined = process::run(Command::new("lipo").arg("-create").args(&made).arg("-output").arg(&both), Duration::MAX);
            let joined = joined.and_then(|said| if said.status.success() { Ok(()) } else { Err(std::io::Error::other(String::from_utf8_lossy(&said.err))) });
            self.io(joined.at(&both))?;
            made = vec![both];
        }
        let binary = self.io(fs::read(&made[0]).at(&made[0]))?;
        if !binary.windows(10).any(|part| part == b"clap_entry") {
            let fix = pick("src/lib.rs の終わりに 1 度だけ書く: volund::plugin!(製品の型);", "write it once at the end of src/lib.rs: volund::plugin!(YourType);");
            let problem = Problem::new("link", pick("volund::plugin! がない", "volund::plugin! is missing")).at("src/lib.rs", None);
            return self.report.stop(BUILD, problem.fix(fix));
        }
        Ok(binary)
    }

    /// cargo を動かして、その知らせの全部を返す。失敗したら、理由を report に入れて止まる
    fn compile(&mut self, command: &mut Command) -> Done<Vec<Value>> {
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
        let told: Vec<&Value> = lines.iter().filter(|line| line.at("reason").text() == Some("compiler-message")).map(|line| line.at("message")).collect();
        let rendered: String = told.iter().filter_map(|message| message.at("rendered").text()).collect();
        let text = format!("$ {}\n{}{rendered}", shell(command), String::from_utf8_lossy(&said.err));
        self.io(files::put(&log, text.as_bytes(), false))?;
        self.report.files.push(("log", name));
        if said.status.success() { Ok(lines) } else { self.explain(&told, &text) }
    }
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

fn cargo() -> Command {
    let mut path = env::var_os("PATH").unwrap_or(if cfg!(windows) { "." } else { "/usr/bin:/bin" }.into());
    let home = env::var_os("CARGO_HOME").map(PathBuf::from).or(env::home_dir().map(|home| home.join(".cargo")));
    if let Some(home) = home {
        path.push(if cfg!(windows) { ";" } else { ":" });
        path.push(home.join("bin")); // 入れたばかりだと、開いている端末の PATH にはまだない
    }
    let mut command = Command::new(env::var_os("CARGO").unwrap_or("cargo".into()));
    command.env("PATH", path).env("CARGO_TERM_COLOR", "never");
    command
}

/// rustc に渡す設定。利用者の .cargo/config.toml にある設定は、そのまま残る
fn flags(when: &str, flags: &[&str]) -> [String; 2] {
    ["--config".to_string(), format!("target.'cfg({when})'.rustflags = {}", Value::from(flags.to_vec()))]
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

const USED: &str = "used.txt"; // 1 行目は、できたものの日付。これより新しいファイルなら、cargo も気づく。あとは、使ったファイルの日付と名前

fn date_of(path: impl AsRef<Path>) -> Option<u128> {
    let date = fs::metadata(path).and_then(|about| about.modified()).ok()?;
    Some(date.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos())
}

fn remember(work: &Path, made: &[PathBuf]) -> Result<(), Trouble> {
    let mut text = format!("{}\n", made.iter().filter_map(date_of).max().unwrap_or(u128::MAX));
    for library in made {
        // 隣に、使ったファイルの一覧がある。名前の中の空白には、\ が付く
        let listed = fs::read_to_string(library.with_extension("d")).unwrap_or_default();
        let names = listed.trim().split_once(": ").map_or("", |two| two.1).replace("\\ ", "\0");
        for name in names.split(' ').map(|name| name.replace('\0', " ")) {
            text += &date_of(&name).map(|date| format!("{date} {name}\n")).unwrap_or_default();
        }
    }
    files::put(&work.join(USED), text.as_bytes(), false)
}

fn forget_if_missed(work: &Path) -> Result<(), Trouble> {
    let Ok(before) = fs::read_to_string(work.join(USED)) else { return Ok(()) };
    let mut lines = before.lines();
    let end = lines.next().and_then(|line| line.parse().ok()).unwrap_or(u128::MAX);
    let is_missed = |line: &str| {
        let Some((date, name)) = line.split_once(' ') else { return true };
        date_of(name).is_some_and(|now| now.to_string() != date && now <= end)
    };
    if lines.any(is_missed) { files::remove(work) } else { Ok(()) }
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
                return self.report.stop(MISSING, problem.found(*title).fix(linker()));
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

    /// 古い Rust なら、直し方を出して止まる
    fn check_rust(&mut self) -> Done<()> {
        let needed = env!("CARGO_PKG_RUST_VERSION");
        let said = process::run(cargo().arg("--version").current_dir(&self.project.root), Duration::from_secs(60));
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
            let is_reason = ["undefined", "unresolved", "duplicate"].iter().any(|word| line.to_lowercase().contains(word));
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
            self.report.problem(Problem::new("link", line));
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
