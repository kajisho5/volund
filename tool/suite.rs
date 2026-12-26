//! What goes into one file: a single product, or a suite of them (docs/spec.md, chapter 13)

use crate::check;
use crate::code;
use crate::files::{self, At, Trouble, from};
use crate::forge::unpack;
use crate::lock::Lock;
use crate::project::{self, FILE, Project};
use crate::report::{Done, FAILED, Problem, Report, Stop, USAGE};
use crate::rules::{Rule, Source, is_text, outside};
use crate::source;
use crate::text::{pick, say};
use crate::toml;
use crate::value::{Table, Value, quoted};
use std::fs;
use std::path::{Component, Path, PathBuf};

const LOCK: &str = "Cargo.lock";
const MANIFEST: &str = "Cargo.toml";

/// One product in a file
pub struct Part {
    pub folder: String, // as it is written in the suite. Empty for a product on its own
    pub project: Project,
    pub lock: Lock,
}

/// What a file that hosts open is called, and what is in it
pub struct Package {
    pub root: PathBuf, // the folder of volund.toml
    pub id: String,
    pub name: String,
    pub version: String,
    pub formats: Vec<String>,
    pub parts: Vec<Part>, // at least one
    pub is_suite: bool,
}

impl Package {
    /// The file of a product on its own
    pub fn single(project: Project, lock: Lock) -> Package {
        let Project { root, id, name, version, formats, .. } = &project;
        let (root, id, name, version, formats) = (root.clone(), id.clone(), name.clone(), version.clone(), formats.clone());
        Package { root, id, name, version, formats, parts: vec![Part { folder: String::new(), project, lock }], is_suite: false }
    }
    pub fn system_linker(&self) -> bool {
        self.parts.iter().any(|part| part.project.system_linker)
    }
    pub fn foreign(&self) -> bool {
        self.parts.iter().any(|part| part.project.foreign)
    }
    /// The folders whose places on this computer do not go into the result, and what is written instead. When two match, the later one wins
    pub fn places(&self) -> Vec<(PathBuf, String)> {
        let own = (self.root.clone(), ".".to_string());
        std::iter::once(own).chain(self.parts.iter().filter(|_| self.is_suite).map(|part| (part.project.root.clone(), part.folder.clone()))).collect()
    }
}

/// Reads what is in this folder and checks it: a product, or a suite with all of its products
pub fn load(root: &Path, report: &mut Report) -> Done<Package> {
    if is_suite(root) {
        return open(root, report);
    }
    let (project, lock) = check::inspect(root, report, false)?;
    Ok(Package::single(project, lock))
}

/// Is the volund.toml in this folder that of a suite? false if it cannot be read: reading it as a product tells why
pub fn is_suite(root: &Path) -> bool {
    let text = fs::read_to_string(root.join(FILE)).unwrap_or_default();
    toml::read(&text.trim_start_matches('\u{feff}').replace("\r\n", "\n")).is_ok_and(|top| top.has("suite"))
}

// ---- volund.toml of a suite ----

/// The items of [suite]
pub fn suite() -> Vec<Rule> {
    // The same answer on every OS: the folder has to be found on the other computers too
    let is_place = |one: &Value| is_text(one, 255) && one.text().is_some_and(|text| !text.contains(['\\', ':']) && !text.starts_with('/'));
    let test = move |value: &Value| !value.list().is_empty() && value.list().iter().all(is_place);
    let expected = pick("製品のフォルダを 1 つ以上。この volund.toml からの場所を、/ で区切って書く", "one or more product folders, seen from this volund.toml, with / between names");
    vec![project::plugin_id(), project::plugin_name(), project::version(), Rule::new("products", expected, "[\"first-blade\", \"second-blade\"]", test).need()]
}

fn open(root: &Path, report: &mut Report) -> Done<Package> {
    let before = report.errors();
    let raw = fs::read(root.join(FILE)).unwrap_or_default(); // is_suite() has just read it
    let (mut source, top) = Source::open(FILE, &raw, report, "C01", None)?;
    let top = outside(&top);
    source.unknown(&top, &["suite", "formats"]);
    let (own, formats) = (source.table(&top, "suite"), source.table(&top, "formats"));
    let read = source.read(&own, &suite());
    let formats = source.read(&formats, &project::formats());
    let mut folders: Vec<(String, PathBuf)> = Vec::new();
    for folder in read.at("products").list().iter().filter_map(Value::text) {
        let place = plain(&root.join(folder));
        let is_there = place.join(FILE).is_file();
        let (title, fix) = if !is_there {
            let title = say!("{folder} に、製品がない", "there is no product in {folder}");
            (title, say!("{FILE} のあるフォルダを書く", "write a folder that has a {FILE}"))
        } else if folders.iter().any(|one| one.1 == place) {
            (say!("{folder} が 2 度書いてある", "{folder} is listed twice"), say!("片方を消す", "remove one of them"))
        } else if is_suite(&place) {
            let title = say!("{folder} は、別のまとまり", "{folder} is another suite");
            (title, say!("その中の製品を、1 つずつ書く", "list the products in it one by one"))
        } else {
            folders.push((folder.trim_end_matches('/').to_string(), place));
            continue;
        };
        source.bad(&own, "products", Problem::new("", title).fix(fix));
    }
    let text = |key: &str| read.at(key).text().unwrap_or_default().to_string();
    let (id, name, version) = (text("id"), text("name"), text("version"));
    let (products, bad) = check::several(&folders, report);
    for (folder, _, _) in products.iter().filter(|one| one.1.foreign) {
        let title = say!("{folder} は、音をほかの言語で書いた製品。まだ、まとまりに入れられない", "the sound of {folder} is written in another language; a suite cannot hold it yet");
        let fix = say!("suite.products から消し、そのフォルダで volund forge をかける", "remove it from suite.products and run volund forge in its folder");
        report.problem(Problem::new("C01", title).at(FILE, None).fix(fix));
    }
    let failed = report.errors() - before;
    if failed > 0 {
        let names = if bad.is_empty() { FILE.to_string() } else { bad.join(", ") };
        report.summary = say!("volund check に不合格が {failed} 件あるので、ここで止めた（{names}）", "stopped: volund check found {failed} problem(s) ({names})");
        let is_wrong = |problem: &Problem| !problem.warning && ["C01", "C02", "C07"].contains(&problem.code);
        return Err(Stop(if report.problems.iter().any(is_wrong) { USAGE } else { FAILED })); // as for a product
    }
    let formats = formats.at("build").list().iter().filter_map(Value::text).map(str::to_string).collect();
    let parts = products.into_iter().map(|(folder, project, lock)| Part { folder, project, lock }).collect();
    Ok(Package { root: root.to_path_buf(), id, name, version, formats, parts, is_suite: true })
}

/// The same place without "." and ".." where they can be left out
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if matches!(out.components().next_back(), Some(Component::Normal(_))) => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// A command that works on one product was run in the folder of a suite
pub fn refuse<T>(report: &mut Report) -> Done<T> {
    let title = pick("ここは、製品をまとめるフォルダ。この命令は、1 つの製品にかける", "this folder holds a suite; this command works on one product");
    report.stop(USAGE, Problem::new("usage", title).at(FILE, None).fix(pick("製品のフォルダで実行するか、-C で指定する", "run it in the folder of a product, or use -C")))
}

// ---- What cargo builds ----

/// The folder of the package that joins the products
pub fn workshop(build: &Path) -> PathBuf {
    build.join("suite")
}

/// Writes the package that joins the products. Each of them is built from its own sources, with a Cargo.toml of its own in here, and all share one VOLUND
pub fn write(package: &Package, build: &Path) -> Result<(), Trouble> {
    let top = workshop(build);
    unpack(&top.join("volund"), &source::manifest())?;
    let mut names: Vec<String> = vec!["volund".to_string(), "suite".to_string()];
    let (mut needs, mut list) = (String::new(), String::new());
    for (i, part) in package.parts.iter().enumerate() {
        let home = top.join(format!("p{i}"));
        let (name, text) = manifest(&part.project.root, &names)?;
        needs += &format!("p{i} = {{ package = {}, path = \"p{i}\" }}\n", quoted(&name));
        list += &format!("    ::p{i}::VOLUND, // {}. If it is missing, write volund::plugin!(YourType); at the end of its src/lib.rs\n", part.folder);
        names.push(name);
        files::put(&home.join(MANIFEST), text.as_bytes(), false)?;
        files::put(&home.join(FILE), &part.project.data, false)?; // build/volund.rs compares itself with it
        files::put(&home.join("build").join("volund.rs"), code::code(&part.project, &part.lock).as_bytes(), false)?;
    }
    let own = format!(
        "# Made by volund forge\n[package]\nname = \"suite\"\nversion = {}\nedition = \"2024\"\npublish = false\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n\
         [dependencies]\nvolund = {{ path = \"volund\" }}\n{needs}\n[profile.release]\ncodegen-units = 1\nstrip = \"symbols\"\n\n[workspace]\n",
        quoted(&package.version)
    );
    files::put(&top.join(MANIFEST), own.as_bytes(), false)?;
    files::put(&top.join("src").join("lib.rs"), format!("//! Made by volund forge\n\nvolund::suite![\n{list}];\n").as_bytes(), false)?;
    let kept = package.root.join(LOCK);
    if kept.is_file() {
        files::put(&top.join(LOCK), &fs::read(&kept).at(&kept)?, false)?;
    }
    Ok(())
}

/// Which versions of other libraries were used is kept next to volund.toml, as cargo does for a product
pub fn keep(package: &Package, build: &Path) -> Result<(), Trouble> {
    let made = workshop(build).join(LOCK);
    files::put(&package.root.join(LOCK), &fs::read(&made).at(&made)?, false).map(|_| ())
}

/// The Cargo.toml of a product, as a library that the suite brings in. Returns the name of the package too, which differs from those already taken
fn manifest(root: &Path, taken: &[String]) -> Result<(String, String), Trouble> {
    let file = root.join(MANIFEST);
    let text = fs::read_to_string(&file).at(&file)?;
    let wrong = |wrong: toml::Wrong| std::io::Error::other(say!("{0} 行目を読めない：{1}", "cannot read line {0}: {1}", wrong.line, pick(wrong.why.0, wrong.why.1)));
    let mut top = toml::read(&text.replace("\r\n", "\n")).map_err(wrong).at(&file)?;
    // what belongs to building it on its own
    top.items.retain(|item| ["package", "lib", "dependencies", "build-dependencies", "target", "features", "lints"].contains(&item.key.as_str()));
    let mut name = "product".to_string();
    for item in &mut top.items {
        let Value::Table(table) = &mut item.value else { continue };
        match item.key.as_str() {
            "package" => {
                name = table.get("name").and_then(Value::text).unwrap_or(&name).to_string();
                while taken.contains(&name) {
                    name += "-2";
                }
                put(table, "name", name.as_str().into());
                let script = table.get("build").and_then(Value::text).unwrap_or("build.rs").to_string();
                if root.join(&script).is_file() {
                    put(table, "build", place(root, &script));
                }
                table.items.retain(|item| !["workspace", "readme", "license-file"].contains(&item.key.as_str()));
            }
            "dependencies" | "build-dependencies" => bring(table, root),
            "target" => {
                for system in &mut table.items {
                    let Value::Table(system) = &mut system.value else { continue };
                    for kind in &mut system.items {
                        if let Value::Table(kind) = &mut kind.value {
                            bring(kind, root);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut library = match top.get("lib") {
        Some(Value::Table(table)) => table.clone(),
        _ => Table::default(),
    };
    let source = library.get("path").and_then(Value::text).unwrap_or("src/lib.rs").to_string();
    put(&mut library, "path", place(root, &source));
    put(&mut library, "crate-type", Value::List(vec!["rlib".into()]));
    put(&mut top, "lib", Value::Table(library));
    let rows: String = top.items.iter().map(|item| format!("{} = {}\n", quoted(&item.key), inline(&item.value))).collect();
    Ok((name, format!("# Made by volund forge from {}\n{rows}", from(root, &file))))
}

/// The other libraries. A place is written from the root of the computer, because the Cargo.toml moves, and VOLUND is the one that all products share
fn bring(needs: &mut Table, root: &Path) {
    for need in &mut needs.items {
        let Value::Table(table) = &mut need.value else { continue };
        if need.key == "volund" {
            put(table, "path", "../volund".into());
        } else if let Some(path) = table.get("path").and_then(Value::text).map(str::to_string) {
            put(table, "path", place(root, &path));
        }
    }
}
fn place(root: &Path, path: &str) -> Value {
    plain(&root.join(path)).to_string_lossy().into_owned().into()
}
/// Sets an item, in place of an earlier one
fn put(table: &mut Table, key: &str, value: Value) {
    table.items.retain(|item| item.key != key);
    table.items.push(crate::value::Item { key: key.to_string(), line: 0, value });
}

/// A value of TOML on one line
fn inline(value: &Value) -> String {
    let join = |all: Vec<String>| all.join(", ");
    match value {
        Value::List(list) => format!("[{}]", join(list.iter().map(inline).collect())),
        Value::Table(table) => format!("{{ {} }}", join(table.items.iter().map(|item| format!("{} = {}", quoted(&item.key), inline(&item.value))).collect())),
        value => value.to_string(),
    }
}
