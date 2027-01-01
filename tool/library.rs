//! volund library: the DSP parts as a library for programs in any language (docs/spec.md, chapter 24). It needs no product

use crate::archive;
use crate::cli::{Args, Opt};
use crate::files::{self, from};
use crate::forge::{Forge, Linking, unpack};
use crate::header::PARTS;
use crate::kit::{self, TARGETS, Target};
use crate::report::{BUILD, Done, FAILED, Problem, Report, USAGE};
use crate::text::{pick, say};
use std::env::consts;


pub fn options() -> Vec<Opt> {
    vec![Opt::choice("--target", "OS", &kit::NAMES, pick("この OS 用に作る。書かなければ、この PC 用", "build for these systems; for this computer if left out")).many()]
}

/// The names of the files for a system: the one that is loaded, what the linker needs for it (only Windows has one), and the one that is built in
struct Names {
    shared: &'static str,
    import: Option<&'static str>,
    fixed: &'static str,
}
fn names(target: &Target) -> Names {
    match target.os {
        "windows" => Names { shared: "volund.dll", import: Some("volund.dll.lib"), fixed: "volund.lib" },
        "macos" => Names { shared: "libvolund.dylib", import: None, fixed: "libvolund.a" },
        _ => Names { shared: "libvolund.so", import: None, fixed: "libvolund.a" },
    }
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let asked = args.texts("--target");
    let is_asked = |target: &&Target| if asked.is_empty() { Some(*target) == Target::here() } else { asked.iter().any(|name| name == "all" || name == target.name) };
    let targets: Vec<&Target> = TARGETS.iter().filter(is_asked).collect();
    if targets.is_empty() {
        let title = say!("この PC（{0} {1}）用は作れない", "cannot build for this computer ({0} {1})", consts::OS, consts::ARCH);
        return report.stop(USAGE, Problem::new("usage", title).fix(say!("相手を選ぶ：--target {}", "choose --target {}", kit::NAMES.join(" "))));
    }
    let (out, work) = (args.root.join("build").join("library"), args.root.join("build").join(".library"));
    let root = work.join("volund");
    let mut forge = Forge { root: root.clone(), build: work.clone(), own_name: "libvolund.dylib".to_string(), places: vec![(root.clone(), ".".to_string())], linking: Linking::Kit, debug: false, window: false, program: false, used: Vec::new(), others: Vec::new(), report };
    let _alone = forge.alone()?;
    let triples: Vec<&str> = targets.iter().flat_map(|target| target.triples).copied().collect();
    let mut made = Vec::new();

    // Which one is loaded is decided when linking, and the one that is built in is not linked here. The code that VOLUND brings to do without the
    // tools of the system (volund_kit) belongs only in the first, so there are two builds
    let more = |triple: &str| {
        // the name that a program looks for when it starts. Without it, that would be the whole path from when it was linked
        if triple.contains("linux") { vec!["--cfg=volund_library", "-Clink-arg=-soname=libvolund.so"] } else { vec!["--cfg=volund_library"] }
    };
    forge.io(unpack(&root, &manifest("cdylib", "symbols")))?;
    let shared = forge.cargo(&["build"], &triples, &more)?;
    for target in &targets {
        let names = names(target);
        for (name, kind) in [(Some(names.shared), "shared"), (names.import, "import")] {
            let Some(name) = name else { continue };
            let Some(parts) = forge.collect(&shared, target, name.trim_start_matches("lib").trim_start_matches("volund"))? else {
                return forge.lost(name);
            };
            made.push((target, name, kind, kit::universal(target, parts)));
        }
    }
    forge.linking = Linking::None;
    forge.io(unpack(&root, &manifest("staticlib", "debuginfo")))?;
    let fixed = forge.cargo(&["build"], &triples, &|_| vec!["--cfg=volund_library"])?;
    for target in &targets {
        let name = names(target).fixed;
        let Some(parts) = forge.collect(&fixed, target, &name[name.len() - if target.os == "windows" { 4 } else { 2 }..])? else {
            return forge.lost(name);
        };
        let parts = parts.iter().map(|part| fronted(part)).collect::<Result<Vec<_>, _>>();
        match parts {
            Ok(parts) => made.push((target, name, "static", kit::universal(target, parts))),
            Err(why) => {
                let title = say!("{0} 用の静的ライブラリを仕上げられない", "cannot finish the static library for {0}", target.name);
                return forge.report.stop(FAILED, Problem::new("internal", title).why(why));
            }
        }
    }
    let header = out.join("volund.h");
    forge.io(files::put(&header, PARTS.as_bytes(), false))?;
    let mut list = vec![("header".to_string(), from(&args.root, &header))];
    for (target, name, kind, data) in made {
        let path = out.join(target.name).join(name);
        forge.io(files::put(&path, &data, kind == "shared"))?;
        list.push((format!("{}/{kind}", target.name), from(&args.root, &path)));
    }
    let systems = targets.iter().map(|target| target.name).collect::<Vec<_>>().join(", ");
    let place = from(&args.root, &out);
    report.summary = say!("{place} に作った。volund.h と、{systems} 用のライブラリ", "made {place}: volund.h, and the libraries for {systems}");
    report.files = list;
    Ok(())
}

/// The Cargo.toml of the library. The profile is that of a product, except that everything is looked at together
fn manifest(kind: &str, strip: &str) -> String {
    let more = format!("\n[lib]\ncrate-type = [\"{kind}\"]\n\n[profile.release]\ncodegen-units = 1\nlto = \"fat\"\nstrip = \"{strip}\"\n\n[workspace]\n");
    crate::source::manifest() + &more
}

/// A static library in which only names of VOLUND are left, and the check that it is so
fn fronted(library: &[u8]) -> Result<Vec<u8>, String> {
    let library = archive::fronted_library(library)?;
    let (shown, missing) = archive::names(&library)?;
    let is_ours = |name: &&String| name.trim_start_matches("__imp_").trim_start_matches('_').starts_with(archive::FRONT);
    let foreign: Vec<&str> = shown.iter().filter(|name| !is_ours(name)).map(String::as_str).collect();
    // with the math functions of another system, the sound would differ
    let math: Vec<&str> = missing.iter().filter(|name| kit::is_math(name)).map(String::as_str).collect();
    if !foreign.is_empty() || !math.is_empty() {
        return Err(format!("names that would be visible: {}; math functions that are missing: {}", foreign.join(" "), math.join(" ")));
    }
    Ok(library)
}

impl Forge<'_> {
    fn lost<T>(&mut self, name: &str) -> Done<T> {
        self.report.stop(BUILD, Problem::new("cargo", say!("cargo が {name} を作らなかった", "cargo did not make {name}")))
    }
}
