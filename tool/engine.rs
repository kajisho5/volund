//! What decides the sound of a build, as one number, and the record that lies next to each result (docs/spec.md, chapter 13)

use crate::code::step_names;
use crate::files::{At, Trouble, from};
use crate::hash::{hex, sha256};
use crate::json;
use crate::lock::Lock;
use crate::project::{File, Param, Port, Project, Saved};
use crate::source;
use crate::suite::{Package, Part};
use crate::toml;
use crate::value::{Value, table};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use volund::glue::STATE_FORMAT;

/// What comes after the name of the result
pub const SUFFIX: &str = ".json";
/// Where the record of this result is
pub fn place(result: &Path) -> PathBuf {
    let mut name = result.as_os_str().to_os_string();
    name.push(SUFFIX);
    name.into()
}

/// The form of the record
const FORMAT: usize = 1;
/// The parts of VOLUND that only draw, open windows, or run a program without a DAW. They hear the sound but do not change it
const SILENT: [&str; 4] = ["view/", "window/", "app/", "library/"];

/// The parts of one number. Each goes in with its length, so that two different rows never look the same
#[derive(Default)]
struct Parts(Vec<u8>);
impl Parts {
    fn add(&mut self, name: &str, data: &[u8]) {
        for part in [name.as_bytes(), data] {
            self.0.extend((part.len() as u64).to_le_bytes());
            self.0.extend(part);
        }
    }
    fn done(self) -> String {
        hex(&sha256(&self.0))
    }
}

/// The settings that reach the sound. Names, help texts, versions and everything about the window do not.
/// All fields are listed on purpose: whoever adds one has to decide here
fn settings(project: &Project, lock: &Lock) -> String {
    let Project {
        system_linker, foreign, mono, stereo, sidechain, notes, mpe, pedals, sends, instrument, silent, live_bypass, replay, params, actions, saved, files, sidechains, outputs,
        // who made it and what it is called
        root: _, id: _, name: _, version: _, summary: _, features: _, maker_name: _, maker_code: _, maker_url: _, formats: _,
        // the window
        size: _, zoom: _, dark: _, hidden: _, places: _, readouts: _, pages: _, auto_pages: _,
        // the checks, sounds that are only settings, and the text itself
        allows: _, presets: _, data: _,
    } = project;
    let mut out = format!("{:?}\n", [system_linker, foreign, mono, stereo, sidechain, notes, mpe, pedals, sends, instrument, silent, live_bypass, replay]);
    for param in params {
        let Param {
            id, min, max, default, steps, curve, k, smooth_ms, restart, frame,
            name: _, help: _, unit: _, min_label: _, max_label: _, look: _, short: _, automate: _, line: _,
        } = param;
        let steps = if steps.is_empty() { Vec::new() } else { step_names(param) }; // a song keeps which one it is, so their order decides what it plays
        out += &format!("param {id:?} {:?} {min:?} {max:?} {default:?} {steps:?} {curve:?} {k:?} {smooth_ms:?} {restart} {frame}\n", lock.numbers.get(id));
    }
    actions.iter().for_each(|action| out += &format!("button {:?} {}\n", action.id, action.hold));
    saved.iter().for_each(|Saved { id, count, default, preset: _, line: _ }| out += &format!("saved {id:?} {count} {default:?}\n"));
    files.iter().for_each(|File { id, max_mb, name: _ }| out += &format!("file {id:?} {max_mb}\n"));
    for (kind, ports) in [("sidechain", sidechains), ("output", outputs)] {
        ports.iter().for_each(|Port { id, name: _, line: _ }| out += &format!("{kind} {id:?}\n"));
    }
    out
}

/// The other libraries that cargo fetched: which, which version, and the checksum
fn fetched(lock: &Path) -> Result<String, Trouble> {
    let text = fs::read_to_string(lock).at(lock)?;
    let wrong = |wrong: toml::Wrong| std::io::Error::other(format!("{}: {}", wrong.line, wrong.why.0));
    let top = toml::read(&text.replace("\r\n", "\n")).map_err(wrong).at(lock)?;
    let all = top.get("package").map_or(&[][..], Value::list).iter().filter(|one| one.at("source").text().is_some());
    Ok(all.map(|one| format!("{:?}\n", ["name", "version", "source", "checksum"].map(|key| one.at(key).text()))).collect())
}

/// A text has the same number with the line ends of Windows
fn plain(data: Vec<u8>) -> Vec<u8> {
    match String::from_utf8(data) {
        Ok(text) => text.replace("\r\n", "\n").into_bytes(),
        Err(data) => data.into_bytes(),
    }
}

/// All the files at these places, also those inside folders, but not in the folders `made`. A build.rs can name a place where there is nothing
fn all(places: impl IntoIterator<Item = PathBuf>, made: &[PathBuf]) -> Result<BTreeSet<PathBuf>, Trouble> {
    let (mut rest, mut seen, mut out) = (Vec::from_iter(places), BTreeSet::new(), BTreeSet::new());
    while let Some(path) = rest.pop() {
        let real = match fs::canonicalize(&path) {
            Ok(real) => real,
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => continue,
            Err(why) => return Err(why).at(&path),
        };
        if !real.is_dir() {
            out.insert(real);
        } else if seen.insert(real.clone()) {
            let inside = crate::files::list(&real).at(&real)?;
            rest.extend(inside.into_iter().filter(|one| !made.contains(one) && one.file_name().is_none_or(|name| name != ".git")));
        }
    }
    Ok(out)
}

/// The number of the sound of one product. `used` are the files that the compiler read, `build` is the folder of what forge makes, and `place` that of the Cargo.lock
pub fn of(package: &Package, part: &Part, used: &[PathBuf], build: &Path, place: &Path) -> Result<String, Trouble> {
    if used.is_empty() {
        // Without the list, two different products would get the same number
        return Err(std::io::Error::other("cargo did not say which files it used")).at(build);
    }
    let real = |path: &Path| fs::canonicalize(path).at(path);
    let (root, build) = (real(&part.project.root)?, real(build)?);
    let others = package.parts.iter().map(|part| real(&part.project.root)).collect::<Result<Vec<_>, _>>()?;
    let mut parts = Parts::default();
    parts.add("settings", settings(&part.project, &part.lock).as_bytes());
    for (name, data) in source::files().filter(|(name, _)| !SILENT.iter().any(|silent| name.starts_with(silent))) {
        parts.add(name, &plain(data.to_vec()));
    }
    parts.add("fetched", fetched(&place.join("Cargo.lock"))?.as_bytes());
    let (mut own, mut more) = (BTreeSet::new(), BTreeSet::new());
    // What is built changes each time. A build.rs that watches a whole folder does not mean it
    let made: Vec<_> = others.iter().map(|other| other.join("build")).chain([build.clone(), build.join("cargo")]).collect();
    for path in all(used.iter().cloned().chain([root.join("Cargo.toml")]), &made)? {
        // of what forge makes, only the files of a build.rs count. The rest comes from the settings and from VOLUND
        let is_made = path.starts_with(&build) && !path.starts_with(build.join("cargo"));
        let is_of_another = others.iter().any(|other| *other != root && path.starts_with(other) && !root.starts_with(other));
        if is_made || is_of_another || path == root.join(crate::project::FILE) {
            continue;
        }
        let data = plain(fs::read(&path).at(&path)?);
        if path.starts_with(&root) && !path.starts_with(&build) {
            own.insert((from(&root, &path), data));
        } else {
            more.insert(data); // where it is differs by computer
        }
    }
    own.into_iter().for_each(|(name, data)| parts.add(&name, &data));
    more.into_iter().for_each(|data| parts.add("", &data));
    Ok(parts.done())
}

/// The record of one result. `binary` is the program in it, at `path` from where the record is
pub fn record(package: &Package, engines: &[String], format: &str, (os, cpus): (&str, &[&str]), (rust, debug, window): (&str, bool, bool), path: &str, binary: &[u8]) -> String {
    let products = package.parts.iter().zip(engines).map(|(Part { project, .. }, engine)| {
        let [id, name, version] = [&project.id, &project.name, &project.version].map(|text| text.as_str().into());
        table([("id", id), ("name", name), ("version", version), ("engine", engine.as_str().into()), ("state_format", usize::from(STATE_FORMAT).into())])
    });
    let cpus = cpus.iter().map(|cpu| (*cpu).into()).collect();
    let record = table([
        ("format", FORMAT.into()),
        ("volund", crate::VERSION.into()),
        ("rust", rust.into()),
        ("options", table([("debug", debug.into()), ("window", window.into())])),
        ("file", table([("path", path.into()), ("format", format.into()), ("os", os.into()), ("cpu", Value::List(cpus)), ("sha256", hex(&sha256(binary)).as_str().into())])),
        ("products", Value::List(products.collect())),
    ]);
    record.pretty() + "\n"
}

/// What is known of the sound in this plug-in, from the record next to it (chapter 13). None if there is no record, or if the file is not the one in it
pub fn of_file(plugin: &Path, id: &str) -> Option<String> {
    let record = json::read(&fs::read_to_string(place(plugin)).ok()?)?;
    let file = record.at("file");
    let binary = fs::read(plugin.parent()?.join(file.at("path").text()?)).ok()?;
    if file.at("sha256").text() != Some(&hex(&sha256(&binary))) {
        return None;
    }
    record.at("products").list().iter().find(|one| one.at("id").text() == Some(id))?.at("engine").text().map(str::to_string)
}
