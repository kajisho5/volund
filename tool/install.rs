//! volund forge --install: puts the finished plug-in where the DAW looks (docs/spec.md, chapter 13)

use crate::files::{self, At, Trouble};
use crate::forge::suffix;
use crate::project::FORMATS;
use crate::report::{BUILD, Done, Problem, Report, USAGE};
use crate::suite::Package;
use crate::text::{pick, say};
use std::env::consts;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use volund::glue::fingerprint;

const RECORD: &str = "installed.txt"; // in build/

/// The name of the folder for a format. None if that OS does not have the format
fn part(os: &str, format: &str) -> Option<&'static str> {
    match (os, format) {
        ("windows" | "macos", "clap") => Some("CLAP"),
        ("windows" | "macos", "vst3") => Some("VST3"),
        ("macos", "au") => Some("Components"),
        ("linux", "clap") => Some(".clap"),
        ("linux", "vst3") => Some(".vst3"),
        _ => None,
    }
}
/// Reads an environment variable
pub type Var<'a> = &'a dyn Fn(&str) -> Option<OsString>;
/// That of this process
pub fn var(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

/// The folder of the current user for a format, on an OS
pub fn folder(os: &str, format: &str, var: Var) -> Option<PathBuf> {
    let base = |name: &str| var(name).filter(|value| !value.is_empty()).map(PathBuf::from).filter(|path| path.is_absolute());
    let part = part(os, format)?;
    let base = match os {
        "windows" => base("LOCALAPPDATA")?.join("Programs").join("Common"),
        "macos" => base("HOME")?.join("Library/Audio/Plug-Ins"),
        _ => base("HOME")?,
    };
    Some(base.join(part))
}

/// All the files in a bundle, or the one file, always in the same order
fn contents(path: &Path) -> Result<Vec<(PathBuf, Vec<u8>)>, Trouble> {
    if !path.is_dir() {
        return Ok(vec![(path.to_path_buf(), fs::read(path).at(path)?)]);
    }
    let mut all = Vec::new();
    for inside in files::list(path).at(path)? {
        all.extend(contents(&inside)?);
    }
    Ok(all)
}
/// Copies a bundle, or the one file
fn copy(from: &Path, to: &Path) -> Result<(), Trouble> {
    for (file, data) in contents(from)? {
        let inside = file.strip_prefix(from).unwrap_or(Path::new(""));
        files::put(&if inside.as_os_str().is_empty() { to.to_path_buf() } else { to.join(inside) }, &data, true)?;
    }
    Ok(())
}
/// The fingerprint of what is there. None if there is nothing, or if it cannot be read
fn mark(path: &Path) -> Option<u64> {
    let all = contents(path).ok()?;
    Some(fingerprint(&all.iter().flat_map(|(name, data)| [name.as_os_str().as_encoded_bytes(), data]).collect::<Vec<_>>().concat()))
}
/// Does it hold one of the products in this package? The id of a product is in every build, with a 0 at its end
fn is_ours(path: &Path, package: &Package) -> bool {
    let mut ids = package.parts.iter().map(|part| [part.project.id.as_bytes(), &[0]].concat());
    contents(path).is_ok_and(|all| ids.any(|id| all.iter().any(|(_, data)| data.windows(id.len()).any(|part| part == id))))
}

/// What an earlier --install put there
struct Record {
    file: PathBuf,
    all: Vec<(u64, PathBuf)>,
}
impl Record {
    fn read(build: &Path) -> Record {
        let file = build.join(RECORD);
        let text = fs::read_to_string(&file).unwrap_or_default();
        let one = |line: &str| line.split_once(' ').and_then(|(mark, path)| Some((u64::from_str_radix(mark, 16).ok()?, PathBuf::from(path))));
        Record { all: text.lines().filter_map(one).collect(), file }
    }
    fn write(&self) -> Result<(), Trouble> {
        if self.all.is_empty() {
            return files::remove(&self.file);
        }
        let text: String = self.all.iter().map(|(mark, path)| format!("{mark:016x} {}\n", path.display())).collect();
        files::put(&self.file, text.as_bytes(), false).map(|_| ())
    }
    /// Is what is there still what was put there?
    fn has(&self, path: &Path) -> bool {
        self.all.iter().any(|one| one.1 == path && mark(path) == Some(one.0))
    }
    fn forget(&mut self, path: &Path) {
        self.all.retain(|one| one.1 != path);
    }
}

fn is_there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn trouble<T>(report: &mut Report, Trouble { file, why }: Trouble) -> Done<T> {
    let problem = Problem::new("file", pick("プラグインのフォルダを読み書きできない", "cannot read or write the plug-in folder"));
    let problem = problem.at(file.display().to_string(), None).why(why.to_string());
    report.stop(BUILD, problem.fix(pick("DAW がプラグインを使っているなら、閉じてからもう一度", "if a DAW is using the plug-in, close it and try again")))
}

/// Where each format goes. Stops if this computer has no such place
fn places(formats: &[&'static str], var: Var, report: &mut Report) -> Done<Vec<(&'static str, PathBuf)>> {
    let find = |format: &&'static str| folder(consts::OS, format, var).map(|folder| (*format, folder));
    let found: Vec<_> = formats.iter().filter_map(find).collect();
    if found.len() < formats.len() {
        let name = if cfg!(windows) { "LOCALAPPDATA" } else { "HOME" };
        let title = say!("プラグインのフォルダが分からない。環境変数 {name} がない", "cannot tell where the plug-in folder is: the environment variable {name} is missing");
        return report.stop(USAGE, Problem::new("usage", title));
    }
    Ok(found)
}

/// Copies what was built (format and place) to the folders. Returns where each one is now
pub fn install(package: &Package, build: &Path, made: &[(&'static str, PathBuf)], var: Var, report: &mut Report) -> Done<Vec<(&'static str, PathBuf)>> {
    let formats: Vec<_> = made.iter().map(|one| one.0).collect();
    let goals: Vec<(&str, &Path, PathBuf)> =
        places(&formats, var, report)?.into_iter().zip(made).map(|((format, folder), (_, from))| (format, from.as_path(), folder.join(from.file_name().unwrap_or_default()))).collect();
    let mut record = Record::read(build);
    // look at all of them first, so that nothing is copied if one of them cannot be
    let others: Vec<_> = goals.iter().map(|goal| &goal.2).filter(|to| is_there(to) && !record.has(to) && !is_ours(to, package)).collect();
    for to in &others {
        let title = say!("{} という名前の、別のプラグインがもうある", "another plug-in named {} is already there", package.name);
        let fix = pick("volund.toml の名前（name）を変えるか、そのプラグインを別の場所へ移す", "change the name in volund.toml, or move that plug-in somewhere else");
        report.problem(Problem::new("usage", title).at(to.display().to_string(), None).fix(fix));
    }
    if !others.is_empty() {
        return Err(crate::report::Stop(USAGE));
    }
    let done = (|| {
        for (was, old) in std::mem::take(&mut record.all) {
            if mark(&old) != Some(was) {
                continue; // it is gone, or something else took its place
            }
            let is_same_kind = goals.iter().any(|goal| old.parent() == goal.2.parent());
            if is_same_kind && old.file_stem().is_none_or(|name| name != package.name.as_str()) {
                files::remove(&old)?; // under an earlier name
            } else {
                record.all.push((was, old));
            }
        }
        for (_, from, to) in &goals {
            copy(from, to)?;
            record.forget(to);
            record.all.extend(mark(to).map(|mark| (mark, to.clone())));
        }
        record.write()
    })();
    match done {
        Ok(()) => Ok(goals.into_iter().map(|(format, _, to)| (format, to)).collect()),
        Err(why) => trouble(report, why),
    }
}

/// macOS opens an AU only from the folders it looks in. So it is there for as long as `work` takes, and then it is taken out again.
/// If the same one is there already it stays, and another one is not touched. Err says why nothing was done, or what was left behind
pub fn lend<T>(au: &Path, var: Var, work: impl FnOnce() -> T) -> Result<T, String> {
    let name = au.file_name().unwrap_or_default();
    let own = folder("macos", "au", var).ok_or_else(|| say!("環境変数 HOME がない", "the environment variable HOME is missing"))?;
    let (own, shared) = (own.join(name), Path::new("/Library/Audio/Plug-Ins/Components").join(name));
    let inside = |path: &Path| contents(path).map(|all| all.into_iter().map(|(file, data)| (file.strip_prefix(path).map(Path::to_path_buf), data)).collect::<Vec<_>>());
    let is_same = |path: &Path| matches!((inside(au), inside(path)), (Ok(new), Ok(old)) if new == old);
    if let Some(old) = [&shared, &own].into_iter().find(|path| is_there(path) && !is_same(path)) {
        return Err(say!("{0} に、別のビルドが入っている。volund forge --install で新しくする", "{0} is another build; volund forge --install brings it up to date", old.display()));
    }
    if is_there(&shared) || is_there(&own) {
        return Ok(work());
    }
    let bad = |Trouble { file, why }: Trouble| say!("{0} を読み書きできない（{why}）", "cannot read or write {0} ({why})", file.display());
    let done = copy(au, &own).map(|()| work());
    files::remove(&own).map_err(bad)?;
    done.map_err(bad)
}

/// Takes out what install() put there, and any build of this product under its present name. Returns what was taken out
pub fn uninstall(package: &Package, build: &Path, var: Var, report: &mut Report) -> Done<Vec<PathBuf>> {
    let formats: Vec<_> = FORMATS.into_iter().filter(|format| part(consts::OS, format).is_some()).collect();
    let mut record = Record::read(build);
    let mut all: Vec<PathBuf> = record.all.iter().map(|one| one.1.clone()).filter(|path| record.has(path)).collect();
    for (format, folder) in places(&formats, var, report)? {
        let path = folder.join(format!("{}{}", package.name, suffix(format).unwrap_or_default()));
        if !all.contains(&path) && is_ours(&path, package) {
            all.push(path);
        }
    }
    let done = all.iter().try_for_each(|path| files::remove(path)).and_then(|()| {
        record.all.clear();
        record.write()
    });
    match done {
        Ok(()) => Ok(all),
        Err(why) => trouble(report, why),
    }
}
