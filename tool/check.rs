//! volund check：コンパイラも SDK も使わずに、設定と番号を確かめる（検査 C、docs/spec.md 15 章）

use crate::cli::{Args, Opt};
use crate::files::{self, from};
use crate::git::{self, git};
use crate::lock::{self, Lock};
use crate::process::wait_for;
use crate::project::{self, Project};
use crate::report::{Done, FAILED, PERSON, Problem, Report, STOPPED, Stop, USAGE};
use crate::text::{pick, say};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, TryRecvError};
use std::thread;

pub const CODES: [&str; 7] = ["C01", "C02", "C03", "C04", "C05", "C06", "C07"];

pub fn options() -> Vec<Opt> {
    let all = pick("この中の製品を全部調べ、製品どうしの重なりも見る", "check every product in the folder, and clashes between them");
    let force = pick("番号の互換を壊す変更を認める。人だけができる", "accept a change that breaks compatibility; only a person can do this");
    vec![Opt::value("--all", "DIR", all).not_with("--break"), Opt::flag("--break", force)]
}

/// 道具と cargo が作るフォルダか、隠しフォルダ。調べない
pub fn is_made(name: &str) -> bool {
    matches!(name, "build" | "dist" | "target") || name.starts_with('.')
}

/// 製品 1 つの検査。forge と temper も、始める前にこれを呼ぶ。force は lock::update と同じ
pub fn inspect(root: &Path, report: &mut Report, force: bool) -> Done<(Project, Lock)> {
    let before = report.errors();
    let product = project::load(root, report)?;
    look_for_forbidden(root, report);
    let numbers = lock::update(&product, report, force);
    if numbers.is_ok() {
        look_for_uncommitted(root, report);
        check_aax(&product, report);
    } else {
        report.skip("C05", pick("先に C03 を直す", "fix C03 first")); // volund.lock を読めなかった
    }
    let failed = report.errors() - before;
    if failed > 0 {
        report.summary = say!("volund check に不合格が {failed} 件あるので、ここで止めた", "stopped: volund check found {failed} problem(s)");
        return Err(Stop(FAILED));
    }
    Ok((product, numbers?))
}

/// C03：volund.toml だけをコミットして、番号の記録を忘れていないか
fn look_for_uncommitted(root: &Path, report: &mut Report) {
    if !git::is_inside(root) {
        if let Some(trouble) = git::trouble(root) {
            let title = say!(
                "git が使えないので、{} をコミットしてあるものと比べていない",
                "git does not work here, so {} was not compared with the committed one",
                lock::FILE
            );
            let fix = pick("git を入れるか、原因の文にあるコマンドを実行する", "install git, or run the command git suggests");
            report.problem(Problem::new("C03", title).at(lock::FILE, None).why(trouble).fix(fix).warning());
        }
        return;
    }
    let is_saved = |name| {
        let tracked = git(root, &["ls-files", "--", name]);
        let changed = git(root, &["status", "--porcelain", "--", name]);
        tracked.is_some_and(|names| !names.is_empty()) && changed.is_some_and(|names| names.is_empty())
    };
    if is_saved(project::FILE) && !is_saved(lock::FILE) {
        let problem = Problem::new("C03", say!("{} の今の中身が、コミットされていない", "the current {} is not committed", lock::FILE))
            .at(lock::FILE, None)
            .why(pick("ほかの PC でビルドすると、違う番号が付くことがある", "a build on another computer may give parameters different numbers"))
            .fix(say!("コミットする：git add {0} && git commit", "commit it: git add {0} && git commit", lock::FILE));
        report.problem(problem);
    }
}

/// C05：AAX を作るときに要る指定がそろっているか。チャンネル構成ごとの番号は、lock::update がいつもそろえる
fn check_aax(product: &Project, report: &mut Report) {
    if !product.formats.iter().any(|name| name == "aax") {
        return report.skip("C05", pick("formats.build に aax がない", "formats.build does not include aax"));
    }
    if !product.features.iter().any(|name| project::is_kind(name)) {
        let problem = Problem::new("C05", pick("AAX の分類を決められない", "cannot choose an AAX category")).at(project::FILE, None).found(product.features.join(" "));
        report.problem(problem.fix(pick(
            "plugin.features に、\"equalizer\" や \"compressor\" のような分類を足す",
            "add a feature such as \"equalizer\" or \"compressor\" to plugin.features",
        )));
    }
    let is_placed = |id| product.pages.iter().any(|page| page.params.contains(id));
    let lost: Vec<&str> = product.params[1..].iter().filter(|p| p.automate && !is_placed(&p.id)).map(|p| p.id.as_str()).collect();
    if !lost.is_empty() {
        let title = say!("どのページにもないパラメータが {} ある", "{} parameter(s) are on no page", lost.len());
        let problem = Problem::new("C05", title)
            .at(project::FILE, None)
            .found(lost.join(" "))
            .why(pick("操作卓から動かせない", "they cannot be moved from a control surface"));
        report.problem(problem.fix(pick(
            "[[page]] に足すか、[[page]] を全部消して自動に任せる",
            "add them to a [[page]], or remove every [[page]] to have them made automatically",
        )));
    }
    let mut owners: Vec<(&str, &str)> = Vec::new();
    for p in &product.params {
        for name in [&p.name].into_iter().chain(&p.short) {
            match owners.iter().find(|owner| owner.0 == name) {
                None => owners.push((name, &p.id)),
                Some((_, owner)) if *owner != p.id => {
                    let title = say!("操作卓に出る名前が重なっている：{name}", "two parameters show the same name on a control surface: {name}");
                    let problem = Problem::new("C05", title).at(project::FILE, p.line).found(format!("{owner}, {}", p.id));
                    report.problem(problem.fix(pick("片方の name か short を変える", "change name or short of one of them")));
                }
                Some(_) => {}
            }
        }
    }
}

/// 入れてはいけないファイルなら、その種類（日本語、英語）。name は「/」でつないだ場所
fn forbidden(name: &str) -> Option<(&'static str, &'static str)> {
    let name = name.to_ascii_lowercase();
    let mut folders: Vec<&str> = name.split('/').collect();
    let file = folders.pop().unwrap_or_default();
    let (stem, kind) = file.rsplit_once('.').unwrap_or((file, ""));
    let is_sdk = |folder: &str| folder.strip_prefix("aax").is_some_and(|rest| rest.contains("sdk"));
    let is_source = matches!(kind, "h" | "hpp" | "cpp" | "mm") && (stem == "aax" || stem.starts_with("aax_"));
    if folders.into_iter().any(is_sdk) || is_source {
        return Some(("AAX の SDK", "the AAX SDK"));
    }
    let is_env = file == ".env" || (file.starts_with(".env.") && file != ".env.example");
    (is_env || matches!(kind, "p8" | "p12" | "pfx" | "pem" | "key")).then_some(("鍵や秘密の設定", "a key or secret settings"))
}

/// 「-----BEGIN PRIVATE KEY-----」の形の行があるか
fn holds_private_key(data: &[u8]) -> bool {
    let is_head = |part: &str| part.starts_with("BEGIN ") && part.ends_with("PRIVATE KEY") && part.bytes().all(|b| b == b' ' || b.is_ascii_uppercase());
    let text = String::from_utf8_lossy(data);
    let parts: Vec<&str> = text.split("-----").collect();
    parts.windows(3).any(|three| is_head(three[1]))
}

/// C06：リポジトリに入れてはいけないもの。git の中では、コミットされうるファイルだけを見る
fn look_for_forbidden(root: &Path, report: &mut Report) {
    let mut names: Vec<PathBuf> = match git(root, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]) {
        Some(listed) => listed.split(|&b| b == 0).filter(|name| !name.is_empty()).map(|name| root.join(native(name))).collect(),
        None => walk(root, false).into_iter().flat_map(|folder| folder.files).collect(),
    };
    names.sort();
    let mut told = Vec::new();
    for path in names {
        let name = from(root, &path);
        let mut kind = forbidden(&name);
        if kind.is_none() && fs::metadata(&path).is_ok_and(|about| about.is_file() && about.len() < 1_000_000) {
            match fs::read(&path) {
                Ok(data) => kind = holds_private_key(&data).then_some(("秘密鍵", "a private key")),
                Err(e) => {
                    let title = pick("中身を調べられないファイルがある", "cannot look into a file");
                    report.problem(Problem::new("C06", title).at(&name, None).why(e.to_string()).warning());
                }
            }
        }
        // SDK は何百もファイルがあるので、種類ごとに 1 つだけ出す
        let Some((ja, en)) = kind.filter(|kind| !told.contains(kind)) else { continue };
        told.push((ja, en));
        let title = say!("{}が、製品のフォルダに入っている", "the product folder contains {}", pick(ja, en));
        let fix = pick("フォルダの外へ移す。コミットしたことがある鍵は、作り直す", "move it out of the folder; replace any key that was ever committed");
        report.problem(Problem::new("C06", title).at(name, None).fix(fix));
    }
}

/// git が出したファイルの名前
fn native(name: &[u8]) -> OsString {
    #[cfg(unix)]
    return std::os::unix::ffi::OsStringExt::from_vec(name.to_vec());
    #[cfg(not(unix))]
    String::from_utf8_lossy(name).into_owned().into()
}

/// 調べるフォルダ 1 つ
pub struct Folder {
    pub path: PathBuf,
    pub files: Vec<PathBuf>,
}

/// top と、その中の調べるフォルダの全部。links なら、リンクの先も見る。リンクの輪に入らないよう、同じ所は 1 回だけ
pub fn walk(top: &Path, links: bool) -> Vec<Folder> {
    let (mut found, mut seen, mut rest) = (Vec::new(), Vec::new(), vec![top.to_path_buf()]);
    while let Some(path) = rest.pop() {
        let real = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if seen.contains(&real) {
            continue;
        }
        seen.push(real);
        let is_folder = |path: &PathBuf| path.is_dir() && (links || !path.is_symlink());
        let (folders, files): (Vec<_>, Vec<_>) = files::list(&path).unwrap_or_default().into_iter().partition(is_folder);
        let is_made = |path: &PathBuf| path.file_name().and_then(OsStr::to_str).is_some_and(is_made);
        rest.extend(folders.into_iter().rev().filter(|path| !is_made(path)));
        found.push(Folder { path, files });
    }
    found
}

/// C04：製品どうしで、番号や名前が重なっていないか。直すほうのフォルダを返す
fn look_for_clashes(products: &[(String, Project, Lock)], report: &mut Report) -> Vec<String> {
    let mut owners: Vec<(&str, String, &str)> = Vec::new(); // 何の番号か、その値、持ち主のフォルダ
    let mut clashed = Vec::new();
    for (folder, p, n) in products {
        let ids = [
            ("plugin.id", p.id.clone()),
            ("plugin.name", p.name.to_uppercase().to_lowercase()), // ファイルの名前になる。大文字と小文字を区別しない OS がある
            ("vst3", n.id("vst3").to_string()),
            ("AU", format!("{} {} {}", n.id("au_type"), n.id("au_subtype"), p.maker_code)),
            ("AAX", format!("{} {}", p.maker_code, n.id("aax_product"))),
        ];
        let mut same = Vec::new();
        for (key, value) in ids {
            match owners.iter().find(|owner| owner.0 == key && owner.1 == value) {
                Some((_, _, first)) => same.push((key, value, *first)),
                None => owners.push((key, value, folder)),
            }
        }
        if same.iter().any(|one| one.0 == "plugin.id") {
            same.retain(|one| one.0.starts_with("plugin.")); // ほかの番号は plugin.id から決まるので、どれも同じになる
        }
        for (key, value, first) in same {
            let item = if key == "plugin.name" { key } else { "plugin.id" };
            let title = say!("{key} が、{first} と同じ：{value}", "{key} is the same as in {first}: {value}");
            let fix = say!("まだ配っていないほうの {item} を変える", "change {item} of the one you have not released");
            report.problem(Problem::new("C04", title).at(format!("{folder}/{}", project::FILE), None).fix(fix));
            clashed.push(folder.clone());
        }
    }
    clashed
}

fn check_all(top: &Path, report: &mut Report) -> Done<()> {
    let mut folders: Vec<PathBuf> = walk(top, true).into_iter().filter(|folder| folder.path.join(project::FILE).is_file()).map(|folder| folder.path).collect();
    folders.sort();
    if folders.is_empty() {
        let problem = Problem::new("C01", say!("{} が 1 つもない", "no {} found", project::FILE)).at(top.display().to_string(), None);
        return report.stop(USAGE, problem.fix(pick("製品が入っているフォルダを指す", "point to the folder that holds the products")));
    }
    let (mut products, mut bad) = (Vec::new(), Vec::new());
    for folder in &folders {
        let name = if folder == top { ".".to_string() } else { from(top, folder) };
        let mut own = Report::new(&report.command);
        match inspect(folder, &mut own, false) {
            Ok((product, numbers)) => products.push((name.clone(), product, numbers)),
            Err(_) => bad.push(name.clone()), // 理由は own に入っている。ほかの製品は続けて調べる
        }
        for problem in &mut own.problems {
            problem.file = problem.file.take().map(|file| format!("{name}/{file}"));
        }
        report.problems.append(&mut own.problems);
        for skipped in own.skipped {
            if !report.skipped.contains(&skipped) {
                report.skipped.push(skipped);
            }
        }
    }
    bad.extend(look_for_clashes(&products, report));
    bad.sort();
    bad.dedup();
    let (count, good) = (folders.len(), folders.len() - bad.len());
    report.summary = say!("製品 {count} 個中 {good} 個合格", "{good} of {count} products passed");
    Ok(())
}

/// 製品名と、互換を壊す変更の知らせ。なければ None
fn breaking(root: &Path) -> Option<(String, String)> {
    let mut trial = Report::new("check");
    let product = project::load(root, &mut trial).ok()?; // だめなら、同じ理由を、このあとの inspect が知らせる
    let _ = lock::update(&product, &mut trial, false).ok()?;
    trial.problems.retain(|problem| !problem.warning);
    (!trial.problems.is_empty()).then(|| (product.name, trial.lines().join("\n")))
}

/// 端末の前に、人がいるか。打ち込む側と、聞く文が出る側の、両方が端末
pub fn has_person() -> bool {
    io::stdin().is_terminal() && io::stderr().is_terminal()
}
/// changes を見せて、製品名を打ち込んでもらう。違えば、終了コード 5 で止まる
pub fn ask_person(changes: &str, name: &str, report: &mut Report) -> Done<()> {
    let question = say!("続けるなら、製品名（{name}）を打ち込む：", "type the product name ({name}) to go on: ");
    let _ = write!(io::stderr(), "{changes}\n{question}"); // 書けない端末なら、答えも来ない
    if ask()?.trim() == name {
        return Ok(());
    }
    let title = pick("製品名が違うので、何も変えていない", "the name does not match; nothing was changed");
    report.stop(PERSON, Problem::new("person", title))
}

/// --break：互換を壊してよいかを、端末の前の人に確かめる。壊すものがなければ聞かずに false
fn confirm(root: &Path, report: &mut Report) -> Done<bool> {
    let mut refuse = |title| report.stop(PERSON, Problem::new("person", title));
    if !has_person() {
        return refuse(pick("--break は、人が端末で実行したときだけ使える", "--break only works when a person runs it in a terminal"));
    }
    let shown = breaking(root);
    let Some((name, changes)) = &shown else { return Ok(false) };
    ask_person(changes, name, report)?;
    if breaking(root) != shown {
        // 見せていない変更まで、認めたことにしない
        let title = pick(
            "聞いている間に設定が変わったので、何も変えていない。もう一度実行する",
            "the settings changed while asking; nothing was changed. Run this again",
        );
        return report.stop(PERSON, Problem::new("person", title));
    }
    Ok(true)
}

/// 端末で 1 行を待つ
fn ask() -> Done<String> {
    let (tell, told) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        let _ = io::stdin().read_line(&mut line); // 読めなければ、空のまま
        let _ = tell.send(line); // 先に止まっていれば、聞く人はもういない
    });
    let answer = wait_for(|| match told.try_recv() {
        Ok(line) => Ok(Some(line)),
        Err(TryRecvError::Empty) => Ok(None),
        Err(TryRecvError::Disconnected) => Ok(Some(String::new())),
    });
    answer.map_err(|_| Stop(STOPPED))
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    if let Some(folder) = args.value("--all") {
        return check_all(Path::new(folder), report);
    }
    let force = args.has("--break") && confirm(&args.root, report)?;
    match inspect(&args.root, report, force) {
        Err(Stop(code)) if code != FAILED => return Err(Stop(code)),
        _ => {}
    }
    report.skip("C04", pick("ほかの製品との重なりは、--all <フォルダ> で調べる", "use --all <folder> to look for clashes with other products"));
    let is_skipped = |code: &&str| report.skipped.iter().any(|skipped| skipped.0 == *code);
    let is_failed = |code: &&str| report.problems.iter().any(|problem| problem.code == *code && !problem.warning);
    let failed = CODES.iter().filter(|code| is_failed(code)).count();
    let skipped = CODES.iter().filter(|code| is_skipped(code)).count();
    let passed = CODES.iter().filter(|code| !is_failed(code) && !is_skipped(code)).count();
    let all = CODES.len();
    report.summary = say!(
        "{all} 項目中 {passed} 合格、{failed} 不合格、{skipped} 未実施",
        "{all} checks: {passed} passed, {failed} failed, {skipped} skipped"
    );
    Ok(())
}
