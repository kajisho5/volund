//! What goes into one file: a single product, or a suite of them (docs/spec.md, chapter 13)

use crate::check;
use crate::code;
use crate::files::{self, At, Trouble, from};
use crate::forge::unpack;
use crate::header;
use crate::lock::Lock;
use crate::object::Object;
use crate::project::{self, FILE, Project};
use crate::report::{Done, FAILED, Problem, Report, Stop, USAGE};
use crate::rules::{Rule, Source, is_text, outside};
use crate::source;
use crate::text::{pick, say};
use crate::toml;
use crate::value::{Table, Value, quoted};
use std::collections::BTreeSet;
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
    let mut names: Vec<String> = ["volund".to_string(), "suite".to_string()].into_iter().chain(package.parts.iter().enumerate().map(|(i, part)| core_name(i, &part.project))).collect();
    let (mut needs, mut list, mut cores) = (String::new(), String::new(), Vec::new());
    for (i, part) in package.parts.iter().enumerate() {
        let home = top.join(format!("p{i}"));
        let (name, text) = manifest(&part.project, Use::Product, &names)?;
        needs += &format!("p{i} = {{ package = {}, path = \"p{i}\" }}\n", quoted(&name));
        list += &format!("    ::p{i}::VOLUND, // {}. If it is missing, write volund::plugin!(YourType); at the end of its src/lib.rs\n", part.folder);
        names.push(name);
        files::put(&home.join(MANIFEST), text.as_bytes(), false)?;
        files::put(&home.join(FILE), &part.project.data, false)?; // build/volund.rs compares itself with it
        let own = code::code(&part.project, &part.lock).replace(&format!("fn {ENTRY}("), &format!("#[link_name = \"{}{ENTRY}\"]\n        fn {ENTRY}(", front(i)));
        files::put(&home.join("build").join("volund.rs"), own.as_bytes(), false)?;
        if part.project.foreign {
            let home = core(build, i);
            copy(&part.project.root, &home)?;
            let (_, text) = manifest(&part.project, Use::Core(i), &names)?;
            files::put(&home.join(MANIFEST), text.as_bytes(), false)?;
            files::put(&home.join(NOTHING), b"", false)?;
            files::put(&home.join("build").join("core.h"), header::finished(&header::header(&part.project)).as_bytes(), false)?;
            files::put(&home.join("build").join("volund.h"), header::PARTS.as_bytes(), false)?;
            cores.push(format!("\"c{i}\""));
        }
    }
    let script = top.join("build.rs");
    if cores.is_empty() {
        files::remove(&script)?;
    } else {
        files::put(&script, include_bytes!("suite/build.rs"), false)?;
    }
    let own = format!(
        "# Made by volund forge\n[package]\nname = \"suite\"\nversion = {}\nedition = \"2024\"\npublish = false\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n\
         [dependencies]\nvolund = {{ path = \"volund\" }}\n{needs}\n[profile.release]\ncodegen-units = 1\nstrip = \"symbols\"\n\n[workspace]\nmembers = [{}]\n",
        quoted(&package.version),
        cores.join(", ")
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

/// What the Cargo.toml of a product becomes
enum Use {
    Product,     // a library that the suite brings in
    Core(usize), // only its build.rs, which compiles the other language
}

/// The Cargo.toml of a product for this use. Returns the name of the package too, which differs from those already taken
fn manifest(project: &Project, what: Use, taken: &[String]) -> Result<(String, String), Trouble> {
    let (root, is_core) = (&project.root, matches!(what, Use::Core(_)));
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
                if let Use::Core(i) = what {
                    name = core_name(i, project);
                } else {
                    while taken.contains(&name) {
                        name += "-2";
                    }
                }
                put(table, "name", name.as_str().into());
                let script = table.get("build").and_then(Value::text).unwrap_or("build.rs").to_string();
                if project.foreign && !is_core {
                    put(table, "build", false.into()); // it runs as a core
                } else if root.join(&script).is_file() {
                    put(table, "build", place(root, &script));
                }
                table.items.retain(|item| !["workspace", "readme", "license-file"].contains(&item.key.as_str()));
            }
            "dependencies" | "build-dependencies" => {
                table.items.retain(|need| !is_core || need.key != "volund"); // its build.rs does without
                bring(table, root);
            }
            "lib" if is_core => *table = Table::default(),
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
    put(&mut library, "path", if is_core { NOTHING.into() } else { place(root, &source) });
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

// ---- Products whose sound is in another language. cargo does not pass what their build.rs makes on to the suite, and all of them use the same names.
// So each build.rs runs first, on a copy of the product, and its object files go into the suite with a name of their own before each of their names ----

/// The function that every one of them has
const ENTRY: &str = "volund_core_entry";
/// The source of a core for Rust: an empty file
const NOTHING: &str = "nothing.rs";

/// What goes before the names of this product
fn front(i: usize) -> String {
    format!("volund_p{i}_")
}
/// What its package is called. cargo says this name when its build.rs fails
pub fn core_name(i: usize, product: &Project) -> String {
    let own = product.id.rsplit('.').next().unwrap_or_default();
    format!("core-{i}-{}", own.replace(|c: char| !c.is_ascii_alphanumeric(), "-"))
}
/// The copy of a product, in which its build.rs runs
pub fn core(build: &Path, i: usize) -> PathBuf {
    workshop(build).join(format!("c{i}"))
}

/// Makes `to` the same as the folder of the product, without what is made there
fn copy(from: &Path, to: &Path) -> Result<(), Trouble> {
    let files: Vec<PathBuf> = check::walk(from, true).into_iter().flat_map(|folder| folder.files).filter(|path| path.is_file()).collect();
    let own = [MANIFEST, NOTHING].map(|name| to.join(name));
    for old in check::walk(to, false).into_iter().flat_map(|folder| folder.files) {
        if !own.contains(&old) && !old.strip_prefix(to).is_ok_and(|inside| from.join(inside).is_file()) {
            files::remove(&old)?;
        }
    }
    for path in files {
        let Ok(inside) = path.strip_prefix(from) else { continue };
        if inside != Path::new(MANIFEST) && inside != Path::new(LOCK) {
            files::put(&to.join(inside), &fs::read(&path).at(&path)?, runs(&path))?;
        }
    }
    Ok(())
}
#[cfg(unix)]
fn runs(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|about| std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o111 != 0)
}
#[cfg(not(unix))]
fn runs(_: &Path) -> bool {
    false
}

/// The files that the build.rs of a core looked at. What was copied is named by its place in the product
pub fn originals(used: Vec<PathBuf>, build: &Path, i: usize, product: &Path) -> Vec<PathBuf> {
    let home = core(build, i);
    let back = |path: PathBuf| match path.strip_prefix(&home) {
        Ok(inside) if inside == Path::new(NOTHING) || inside == Path::new(MANIFEST) => None,
        Ok(inside) if !inside.starts_with("build") => Some(product.join(inside)),
        _ => Some(path), // core.h and volund.h, or a file from somewhere else
    };
    used.into_iter().filter_map(back).collect()
}

/// Passes what the build.rs of each core said to the linker of the suite, for one system. `said` has the number of the product, its folder and the text.
/// Returns what is wrong with a product, if it cannot go in
pub fn join(build: &Path, triple: &str, said: &[(usize, &str, String)]) -> Result<Option<Problem>, Trouble> {
    let place = workshop(build).join("cores").join(triple);
    let (mut lines, mut kept) = (String::new(), vec![place.join("link.txt")]);
    for (i, folder, said) in said {
        let (mut objects, mut rest) = (Vec::new(), Vec::new());
        for line in said.lines() {
            let Some((key, value)) = line.strip_prefix("cargo::").or(line.strip_prefix("cargo:")).and_then(|line| line.split_once('=')) else { continue };
            match key {
                "rustc-link-arg" | "rustc-link-arg-cdylib" | "rustc-cdylib-link-arg" => {
                    let file = core(build, *i).join(value);
                    match fs::read(&file) {
                        Ok(data) => objects.push((file, data)),
                        Err(_) => rest.push(format!("rustc-link-arg={value}")), // not a file, but a word for the linker
                    }
                }
                "rustc-link-lib" | "rustc-link-search" => rest.push(format!("{key}={value}")),
                _ => {}
            }
        }
        let read: Vec<Option<Object>> = objects.iter().map(|one| Object::read(&one.1)).collect();
        let names: BTreeSet<Vec<u8>> = read.iter().flatten().flat_map(Object::names).map(<[u8]>::to_vec).collect();
        if !read.iter().flatten().any(|object| object.names().any(|name| object.plain(name) == ENTRY.as_bytes())) {
            let title = say!("{0} の {ENTRY} が、build.rs の渡すオブジェクトファイルにない", "{ENTRY} of {0} is in no object file that its build.rs passes on", folder);
            let why = pick("まとまりでは、製品ごとに名前を変えてつなぐ。ライブラリの中の名前と、-flto で作ったものの名前は変えられない", "in a suite the names of each product are changed before they are joined; those in a library, or in a file made with -flto, cannot be");
            let fix = pick("build.rs で cargo::rustc-link-arg=<オブジェクトファイル> と出す", "have build.rs print cargo::rustc-link-arg=<object file>");
            return Ok(Some(Problem::new("link", title).why(why).fix(fix)));
        }
        for (n, ((file, _), object)) in objects.iter().zip(&read).enumerate() {
            let mut path = file.clone();
            if let Some(object) = object {
                let Some(data) = object.renamed(&names, &front(*i)) else {
                    return Ok(Some(Problem::new("link", say!("{} が大きすぎる", "{} is too large", file.display()))));
                };
                path = place.join(format!("p{i}-{n}-{}", file.file_name().unwrap_or_default().to_string_lossy()));
                files::put(&path, &data, false)?;
                kept.push(path.clone());
            }
            rest.push(format!("rustc-link-arg={}", path.display()));
        }
        lines += &rest.into_iter().map(|line| line + "\n").collect::<String>();
    }
    files::put(&place.join("link.txt"), lines.as_bytes(), false)?;
    files::list(&place).at(&place)?.into_iter().filter(|path| !kept.contains(path)).try_for_each(|path| files::remove(&path))?;
    Ok(None)
}
