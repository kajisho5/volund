//! volund assets: which files a saved sound needs, and whether this computer has them (docs/spec.md 16.5).
//! Only reads. Nothing is copied, fetched or put in the place of something else, and the folders of whoever saved it are not told

use crate::cli::{Args, Opt};
use crate::files::{from, list};
use crate::hash::{hex, sha256};
use crate::report::{Done, FAILED, Problem, Report, USAGE};
use crate::songs::decode;
use crate::text::{pick, say};
use crate::value::{Value, table};
use std::fs;
use std::path::{Component, Path, PathBuf, Prefix};
use volund::glue::{Needed, Needs, needs};

pub fn options() -> Vec<Opt> {
    vec![
        Opt::flag("FILE", pick("保存データの入ったファイル（保存した音、プロジェクト、repeat.toml など）", "a file with what a product saved: a preset or project of a DAW, a repeat.toml")),
        Opt::value("--in", "DIR", pick("移動したファイルを探すフォルダ", "a folder to look for files that were moved")),
    ]
}

/// How it is with one file on this computer
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Where it was, with the same contents
    Same,
    /// The same contents, here in the folder of --in
    Moved(String),
    /// Something else has its name and its place
    Changed,
    Missing,
    /// It is there, but cannot be opened, and why. Nothing was compared
    Closed(String),
    /// It is there, but nobody knows whether it is the one
    Unknown,
}
impl State {
    fn name(&self) -> &'static str {
        match self {
            State::Same => "same",
            State::Moved(_) => "moved",
            State::Changed => "changed",
            State::Missing => "missing",
            State::Closed(_) => "unreadable",
            State::Unknown => "unknown",
        }
    }
    fn words(&self) -> String {
        match self {
            State::Same => pick("そのまま", "the same").into(),
            State::Moved(to) => say!("移動した：{to}", "moved: {to}"),
            State::Changed => pick("中身が違う", "has changed").into(),
            State::Missing => pick("見つからない", "not found").into(),
            State::Closed(_) => pick("読めない", "cannot be read").into(),
            State::Unknown => pick("同じものか分からない", "nobody knows whether it is the same").into(),
        }
    }
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let path = args.root.join(args.value("FILE").unwrap_or_default()); // the name as it is, which need not be text
    let shown = from(&args.root, &path);
    let data = match fs::read(&path) {
        Ok(data) => data,
        Err(why) => return report.stop(USAGE, Problem::new("usage", say!("{shown} を読めない", "{shown} cannot be read")).why(why.to_string())),
    };
    let mut folder = Vec::new();
    if let Some(name) = args.value("--in")
        && let Err(why) = find(&args.root.join(name), &mut folder)
    {
        let name = name.to_string_lossy();
        return report.stop(USAGE, Problem::new("usage", say!("{name} を読めない", "{name} cannot be read")).why(why.to_string()));
    }
    let all = saved(&data);
    if all.is_empty() {
        let title = say!("{shown} に、VOLUND の製品が保存したデータが見つからない", "nothing that a product made with VOLUND saved was found in {shown}");
        let why = pick("圧縮したプロジェクトや、壊れたデータの中は読めない", "it cannot look into projects that are compressed, or into damaged data");
        let fix = pick("DAW でその音をプリセットとして保存し、そのファイルを渡す", "save the sound as a preset in the DAW, and name that file");
        return report.stop(FAILED, Problem::new("assets", title).why(why).fix(fix));
    }
    let (mut products, mut text, mut count, mut lost) = (Vec::new(), Vec::new(), 0, 0);
    for Needs { id, version, files, .. } in all {
        text.push(format!("{} {}", plain(&id), plain(&version)));
        if files.is_empty() {
            text.push(format!("  {}", pick("要るファイルはない", "needs no files")));
        }
        let mut rows = Vec::new();
        for file in &files {
            let state = state_of(file, &args.root, &folder);
            count += 1;
            let (slot, name) = (plain(&file.id), plain(&file.name));
            text.push(format!("  {slot}  {name}  {}", plain(&state.words())));
            let title = match &state {
                State::Changed => say!("保存したときと中身が違う：{}", "not the contents that were saved: {}", name),
                State::Missing => say!("見つからない：{}", "not found: {}", name),
                State::Closed(_) => say!("読めない：{}", "cannot be read: {}", name),
                State::Unknown => say!("同じものか分からない：{}", "nobody knows whether it is the same: {}", name),
                State::Moved(_) => say!("別の場所にある：{}", "it is somewhere else now: {}", name),
                State::Same => String::new(),
            };
            if !title.is_empty() {
                let why = match &state {
                    State::Closed(why) => why,
                    State::Moved(_) => pick("製品は、移動したファイルを自分では探さない。選び直すまで無音のまま", "the product does not look for it, and stays silent until it is chosen again"),
                    State::Unknown => pick("読み終わる前に保存したので、中身の指紋がない", "it was saved before the file had been read, so there is no fingerprint"),
                    _ => pick("製品は、別の音に替えずに無音にする", "the product stays silent and does not play something else instead"),
                };
                let fix = match &state {
                    State::Closed(_) => pick("読む権限があるか、ほかのプログラムが使っていないかを確かめる", "see whether you are allowed to read it, and whether another program is using it"),
                    State::Moved(_) => pick("製品の窓で、いまの場所のファイルを選び直す", "choose it again in the window of the product, where it is now"),
                    State::Unknown => pick("製品の窓で鳴らして確かめ、保存し直す", "listen to it in the product, and save it again"),
                    _ => pick("元のファイルを持っている人からもらい、製品の窓で選び直す。手元にあるなら --in でフォルダを渡すと探せる", "get the file from whoever has it, and choose it again in the window of the product. If it is somewhere here, --in <folder> finds it"),
                };
                let problem = Problem::new("assets", title).found(format!("{}: {slot}", plain(&id))).why(why).fix(fix);
                let is_lost = matches!(state, State::Changed | State::Missing | State::Closed(_));
                lost += usize::from(is_lost);
                report.problem(if is_lost { problem } else { problem.warning() });
            }
            rows.push(row(file, &state));
        }
        products.push(table([("id", id.into()), ("version", version.into()), ("files", Value::List(rows))]));
    }
    let many = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let (made, needed, wanted) = (products.len(), many(products.len(), "product"), many(count, "file"));
    report.summary = match count {
        0 => say!("{made} 製品：要るファイルはない", "{needed}: no files are needed"),
        _ => say!("{made} 製品、{count} ファイル：{lost} 個がそろっていない", "{needed}, {wanted}: {lost} missing or not the same"),
    };
    report.text = text.join("\n");
    report.extra = vec![("products", Value::List(products))];
    Ok(())
}

/// For people. The names come from whoever made it, and must not move the cursor or clear a line in a terminal
fn plain(text: &str) -> String {
    text.replace(char::is_control, "\u{fffd}")
}

fn row(file: &Needed, state: &State) -> Value {
    let mut row = table([
        ("id", file.id.as_str().into()), ("file", file.name.as_str().into()), ("source", "external".into()),
        ("state", state.name().into()), ("without", "silent".into()),
    ]);
    if let Some(print) = &file.print {
        row.set("size", Value::Whole(file.size.try_into().unwrap_or(i64::MAX)));
        row.set("sha256", hex(print).into());
    }
    if let State::Moved(to) = state {
        row.set("now", to.as_str().into());
    }
    row
}

/// Everything that products made with VOLUND saved in this file, each of them once. As it is, or in Base64
fn saved(data: &[u8]) -> Vec<Needs> {
    let mut all: Vec<Needs> = Vec::new();
    let mut at = 0;
    while let Some(next) = data[at..].windows(MARK.len()).position(|six| six == MARK) {
        at += next;
        let found = needs(&data[at..]);
        at += found.as_ref().map_or(MARK.len(), |found| found.size);
        all.extend(found.filter(|one| !all.contains(one)));
    }
    for run in runs(data) {
        for (lead, letters) in FOLDED.into_iter().enumerate() {
            let hits = run.windows(letters.len()).enumerate().filter(|(_, some)| *some == letters).map(|(at, _)| at);
            for start in hits.filter_map(|at| at.checked_sub(FIRST[lead])) {
                all.extend(unfolded(&run[start..], lead).filter(|one| !all.contains(one)));
            }
        }
    }
    all
}
const MARK: &[u8] = b"VOLUND";
/// The same in Base64, where 3 bytes become 4 letters. It looks different with 0, 1 or 2 bytes of something else before it in its 3.
/// Only the letters that do not depend on what is around it
const FOLDED: [&[u8]; 3] = [b"Vk9MVU5E", b"ZPTFVOR", b"WT0xVTk"];
/// Where in its 4 letters each of these begins
const FIRST: [usize; 3] = [0, 2, 3];

/// The stretches of Base64 letters, without the line breaks in them. Words around them can be in there too
fn runs(data: &[u8]) -> Vec<Vec<u8>> {
    let is_letter = |byte: &u8| byte.is_ascii_alphanumeric() || b"+/".contains(byte);
    let stretches = data.split(|byte| !is_letter(byte) && !byte.is_ascii_whitespace());
    stretches.map(|one| one.iter().copied().filter(|byte| is_letter(byte)).collect::<Vec<_>>()).filter(|one| one.len() > MARK.len()).collect()
}
/// What begins `lead` bytes after the start of these letters. It says how long it is, so what comes after it does not matter
fn unfolded(letters: &[u8], lead: usize) -> Option<Needs> {
    let bytes = |count: usize| {
        let mut text = String::from_utf8(letters[..(count * 4).div_ceil(3).min(letters.len())].to_vec()).ok()?;
        while text.len() % 4 > 1 {
            text.push('=');
        }
        decode(&text[..text.len() / 4 * 4])
    };
    let size = u32::from_le_bytes(*bytes(lead + 12)?.get(lead + 8..)?.first_chunk()?) as usize;
    needs(bytes(lead + 12 + size)?.get(lead..)?)
}

fn state_of(file: &Needed, root: &Path, folder: &[PathBuf]) -> State {
    let there = is_here(&file.path) && fs::metadata(&file.path).is_ok_and(|it| it.is_file());
    let Some(print) = &file.print else { return if there { State::Unknown } else { State::Missing } };
    // The length first, so that only what can be the same is read
    let is_it = |path: &Path| match fs::metadata(path) {
        Ok(it) if it.is_file() && it.len() == file.size => fs::read(path).map(|data| sha256(&data) == *print),
        _ => Ok(false),
    };
    let here = if there { is_it(&file.path) } else { Ok(false) };
    if let Ok(true) = here {
        return State::Same;
    }
    match (folder.iter().find(|path| matches!(is_it(path), Ok(true))), here) {
        (Some(path), _) => State::Moved(from(root, path)),
        (None, Err(why)) => State::Closed(why.to_string()),
        (None, _) if there => State::Changed,
        (None, _) => State::Missing,
    }
}
/// A saved sound can come from anyone. Windows would sign in to another computer if it is only asked about a file there
fn is_here(path: &Path) -> bool {
    path.is_absolute() && !matches!(path.components().next(), Some(Component::Prefix(one)) if !matches!(one.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

/// Every file in the folder and in those inside it. Links to folders are not followed, so it comes to an end
fn find(folder: &Path, into: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for path in list(folder)? {
        if path.is_dir() {
            if !path.is_symlink() {
                let _ = find(&path, into); // one that cannot be opened does not stop the others
            }
        } else {
            into.push(path);
        }
    }
    Ok(())
}
