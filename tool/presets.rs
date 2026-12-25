//! The sounds that come with the product: presets/*.vpreset (docs/spec.md 10.4)

use crate::files::{from, list};
use crate::project::{Param, Project};
use crate::report::{Problem, Report};
use crate::text::{pick, say};
use std::io::ErrorKind;
use std::fs;
use std::path::{Path, PathBuf};
use volund::glue::sounds::{KIND, LONGEST, Line, Refusal, counts, is_name, lines, value_of};

pub const FOLDER: &str = "presets";
const MOST: usize = 512;

/// One sound, ready to be written into the plugin
#[derive(Debug)]
pub struct Preset {
    pub name: String,
    pub values: Vec<(String, f64)>, // the id of the parameter, and its value. For a knob with steps, which one it is
}

/// Reads all of them, in the order of their names. What cannot be used is an error, since here it can still be corrected
pub fn read(project: &Project, report: &mut Report) -> Vec<Preset> {
    let files = match list(&project.root.join(FOLDER)) {
        Ok(files) => files,
        Err(e) if e.kind() == ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            report.problem(Problem::new("C01", say!("{FOLDER} を読めない", "cannot read {FOLDER}")).at(FOLDER, None).why(e.to_string()));
            return Vec::new();
        }
    };
    let name_of = |path: &Path| path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let is_one = |path: &PathBuf| path.extension().is_some_and(|kind| kind == KIND) && !name_of(path).starts_with('.');
    let files: Vec<_> = files.into_iter().filter(is_one).collect();
    if files.len() > MOST {
        let title = say!("{FOLDER} の音色が多すぎる", "too many sounds in {FOLDER}");
        report.problem(Problem::new("C01", title).at(FOLDER, None).found(files.len().to_string()).expected(say!("{MOST} 個まで", "up to {MOST}")));
        return Vec::new();
    }
    files.iter().filter_map(|path| one(project, path, name_of(path), report)).collect()
}

fn one(project: &Project, path: &Path, name: String, report: &mut Report) -> Option<Preset> {
    let file = from(&project.root, path);
    let mut stop = |problem: Problem| {
        report.problem(problem.at(&file, None));
        None
    };
    if !is_name(&name) {
        let title = say!("音色の名前に使えないファイル名がある", "a file name that cannot be the name of a sound");
        let why = pick("ファイルの名前が、窓に出る音色の名前になる", "the name of the file is the name shown in the window");
        let fix = say!(
            "{LONGEST} 文字までにして、< > : \" / \\ | ? * と、頭の点、CON のような Windows が使う名前を避ける",
            "keep it within {LONGEST} characters, without < > : \" / \\ | ? *, a dot at the start, or a name Windows keeps for itself such as CON"
        );
        return stop(Problem::new("C01", title).found(name).why(why).fix(fix));
    }
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(e) => return stop(Problem::new("C01", pick("音色のファイルを読めない", "cannot read the file of a sound")).why(e.to_string())),
    };
    let all = match lines(&data, &project.id) {
        Ok(all) => all,
        Err(refusal) => {
            let title = match refusal {
                Refusal::Other(id) => {
                    let title = pick("ほかの製品の音色が入っている", "a sound for another product");
                    let fix = pick("この製品の音色なら、2 行目を直す", "if it does belong to this product, correct the second line");
                    return stop(Problem::new("C01", title).found(format!("plugin={id}")).expected(format!("plugin={}", project.id)).fix(fix));
                }
                Refusal::TooBig => pick("音色のファイルが大きすぎる", "the file of a sound is too big"),
                Refusal::Newer => pick("この volund より新しい形式の音色", "a sound in a format newer than this volund"),
                _ => pick("音色のファイルではない", "not the file of a sound"),
            };
            let fix = pick("窓の Save as… で保存したファイルを使う", "use a file saved with Save as… in the window");
            return stop(Problem::new("C01", title).fix(fix));
        }
    };
    let mut values: Vec<(String, f64)> = Vec::new();
    for line in all {
        match value(&project.params, &line, &values) {
            Ok(value) => values.push((line.id.into(), value)),
            Err((title, fix)) => report.problem(Problem::new("C01", title).at(&file, line.number).found(format!("{}={}", line.id, line.value)).fix(fix)),
        }
    }
    Some(Preset { name, values })
}

/// What one line sets. If it cannot be used, what is wrong and how to correct it
fn value(params: &[Param], line: &Line, before: &[(String, f64)]) -> Result<f64, (&'static str, String)> {
    let remove = |title| Err((title, pick("その行を消す", "remove the line").to_string()));
    if !counts(line.id) {
        return remove(pick("Bypass と Delta は、音色に入らない", "Bypass and Delta are not part of a sound"));
    }
    let Some(p) = params.iter().find(|p| p.id == line.id) else {
        return remove(pick("この製品にないパラメータ", "this product has no such parameter"));
    };
    if before.iter().any(|(id, _)| id == line.id) {
        return remove(pick("同じパラメータが 2 回書いてある", "the same parameter is written twice"));
    }
    let title = pick("使えない値", "a value that cannot be used");
    match value_of(line.value, &p.steps) {
        Some(value) if !p.steps.is_empty() || (p.min..=p.max).contains(&value) => Ok(value),
        _ if p.steps.is_empty() => Err((title, say!("{} から {} までの数を書く", "write a number from {} to {}", p.min, p.max))),
        _ => Err((title, say!("次のどれかを書く：{}", "write one of: {}", p.steps.join(", ")))),
    }
}
