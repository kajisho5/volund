//! volund assets: which files a saved sound needs, and whether this computer has them (docs/spec.md 16.5).
//! Only reads. Nothing is copied, fetched or put in the place of something else, and the folders of whoever saved it are not told

use crate::cli::{Args, Opt};
use crate::files::{from, list};
use crate::hash::hex;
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
            State::Unknown => "unknown",
        }
    }
    fn words(&self) -> String {
        match self {
            State::Same => pick("そのまま", "the same").into(),
            State::Moved(to) => say!("移動した：{to}", "moved: {to}"),
            State::Changed => pick("中身が違う", "has changed").into(),
            State::Missing => pick("見つからない", "not found").into(),
            State::Unknown => pick("同じものか分からない", "nobody knows whether it is the same").into(),
        }
    }
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let path = args.root.join(args.text("FILE").unwrap_or_default());
    let shown = from(&args.root, &path);
    let data = match fs::read(&path) {
        Ok(data) => data,
        Err(why) => return report.stop(USAGE, Problem::new("usage", say!("{shown} を読めない", "{shown} cannot be read")).why(why.to_string())),
    };
    let mut folder = Vec::new();
    if let Some(name) = args.text("--in")
        && let Err(why) = find(&args.root.join(&name), &mut folder)
    {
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
        text.push(format!("{id} {version}"));
        if files.is_empty() {
            text.push(format!("  {}", pick("要るファイルはない", "needs no files")));
        }
        let mut rows = Vec::new();
        for file in &files {
            let state = state_of(file, &args.root, &folder);
            count += 1;
            text.push(format!("  {}  {}  {}", file.id, file.name, state.words()));
            let title = match state {
                State::Changed => say!("保存したときと中身が違う：{}", "not the contents that were saved: {}", file.name),
                State::Missing => say!("見つからない：{}", "not found: {}", file.name),
                State::Unknown => say!("同じものか分からない：{}", "nobody knows whether it is the same: {}", file.name),
                State::Moved(_) => say!("別の場所にある：{}", "it is somewhere else now: {}", file.name),
                State::Same => String::new(),
            };
            if !title.is_empty() {
                let why = match state {
                    State::Moved(_) => pick("製品は、移動したファイルを自分では探さない。選び直すまで無音のまま", "the product does not look for it, and stays silent until it is chosen again"),
                    State::Unknown => pick("読み終わる前に保存したので、中身の指紋がない", "it was saved before the file had been read, so there is no fingerprint"),
                    _ => pick("製品は、別の音に替えずに無音にする", "the product stays silent and does not play something else instead"),
                };
                let fix = match state {
                    State::Moved(_) => pick("製品の窓で、いまの場所のファイルを選び直す", "choose it again in the window of the product, where it is now"),
                    State::Unknown => pick("製品の窓で鳴らして確かめ、保存し直す", "listen to it in the product, and save it again"),
                    _ => pick("元のファイルを持っている人からもらい、製品の窓で選び直す。手元にあるなら --in でフォルダを渡すと探せる", "get the file from whoever has it, and choose it again in the window of the product. If it is somewhere here, --in <folder> finds it"),
                };
                let problem = Problem::new("assets", title).found(format!("{id}: {}", file.id)).why(why).fix(fix);
                let is_lost = matches!(state, State::Changed | State::Missing);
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
        _ => say!("{made} 製品、{count} ファイル：{lost} 個がそろっていない", "{needed}, {wanted}: {lost} missing or changed"),
    };
    report.text = text.join("\n");
    report.extra = vec![("products", Value::List(products))];
    Ok(())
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
    const PLAIN: &[u8] = b"VOLUND";
    const LETTERS: &[u8] = b"Vk9MVU5E"; // the same in Base64
    let mut all: Vec<Needs> = Vec::new();
    let mut at = 0;
    while let Some(next) = data[at..].iter().position(|byte| *byte == PLAIN[0]) {
        at += next;
        let rest = &data[at..];
        let found = if rest.starts_with(PLAIN) { needs(rest) } else { Some(rest).filter(|rest| rest.starts_with(LETTERS)).and_then(unfolded).and_then(|data| needs(&data)) };
        at += found.as_ref().map_or(1, |found| if rest.starts_with(PLAIN) { found.size } else { LETTERS.len() });
        all.extend(found.filter(|one| !all.contains(one)));
    }
    all
}
/// Base64 to its end. There can be line breaks in between
fn unfolded(data: &[u8]) -> Option<Vec<u8>> {
    let is_letter = |byte: &u8| byte.is_ascii_alphanumeric() || b"+/=".contains(byte);
    let text: String = data.iter().take_while(|byte| is_letter(byte) || byte.is_ascii_whitespace()).filter(|byte| is_letter(byte)).map(|byte| char::from(*byte)).collect();
    // What comes after it can look like a part of it, and a state knows how long it is
    decode(&text[..text.find('=').map_or(text.len(), |end| end.next_multiple_of(4)).min(text.len()) / 4 * 4])
}

fn state_of(file: &Needed, root: &Path, folder: &[PathBuf]) -> State {
    let there = is_here(&file.path) && fs::metadata(&file.path).is_ok_and(|it| it.is_file());
    let Some(print) = &file.print else { return if there { State::Unknown } else { State::Missing } };
    // The length first, so that only what can be the same is read
    let is_it = |path: &Path| fs::metadata(path).is_ok_and(|it| it.is_file() && it.len() == file.size) && fs::read(path).is_ok_and(|data| crate::hash::sha256(&data) == *print);
    if there && is_it(&file.path) {
        return State::Same;
    }
    match folder.iter().find(|path| is_it(path)) {
        Some(path) => State::Moved(from(root, path)),
        None if there => State::Changed,
        None => State::Missing,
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
