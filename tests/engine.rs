//! The record next to each result: which sound is in it, and whose file it is (docs/spec.md, chapter 13)

use crate::bench::Bench;
use crate::gm::hash::{hex, sha256};
use crate::scene::{Scene, replaced};
use crate::value::Value;
use crate::{json, text};
use std::fs;
use std::path::Path;

/// What a host can say about its own build and the one that a song was made with, by the table in the specification
#[derive(Debug, PartialEq)]
enum Verdict {
    SameSource,
    Different,
    Unknown,
}
/// The record at `path`, if there is one and it belongs to the file that is there
fn known(path: &Path) -> Option<Value> {
    let record = json::read(&fs::read_to_string(path).ok()?)?;
    let file = fs::read(path.parent()?.join(text(record.at("file"), "path"))).ok()?;
    (text(record.at("file"), "sha256") == hex(&sha256(&file))).then_some(record)
}
fn verdict(a: Option<&Value>, b: Option<&Value>) -> Verdict {
    let of = |record: Option<&Value>| record.map(|record| { let one = &record.at("products").list()[0]; (text(one, "id").to_string(), text(one, "engine").to_string()) });
    match (of(a), of(b)) {
        (Some(a), Some(b)) if a == b => Verdict::SameSource,
        (Some(_), Some(_)) => Verdict::Different,
        _ => Verdict::Unknown,
    }
}
fn built(product: &Scene, words: &[&str]) -> Value {
    product.json(&[&["forge"], words].concat(), 0);
    known(&product.path("build/Worn Blade.clap.json")).unwrap()
}
fn engine(record: &Value) -> &str {
    text(&record.at("products").list()[0], "engine")
}

/// The same version, with and without a change of the sound
#[test]
fn another_sound_in_the_same_version() {
    let bench = Bench::borrow();
    let product = bench.new_product(&["worn-blade"]);
    let data = product.json(&["forge"], 0);
    assert_eq!(text(data.at("files"), "record/clap"), "build/Worn Blade.clap.json");
    let [clap, vst3] = ["clap", "vst3"].map(|format| known(&product.path(&format!("build/Worn Blade.{format}.json"))).unwrap());
    let own = &clap.at("products").list()[0];
    assert_eq!((text(own, "id"), text(own, "name"), text(own, "version"), own.at("state_format").whole()), ("com.example.worn-blade", "Worn Blade", "0.1.0", Some(1)));
    assert_eq!((clap.at("format").whole(), text(&clap, "volund"), text(&clap, "rust").starts_with("rustc 1.")), (Some(1), env!("CARGO_PKG_VERSION"), true));
    let file = clap.at("file");
    assert_eq!((text(file, "format"), text(file, "os"), file.at("cpu").list().is_empty(), engine(&clap).len()), ("clap", std::env::consts::OS, false, 64));
    assert_eq!((engine(&clap), text(vst3.at("file"), "format")), (engine(&vst3), "vst3"));

    // What only the eye sees
    let (settings, source, manifest) = (product.text("volund.toml"), product.text("src/lib.rs"), product.text("Cargo.toml"));
    for (old, new) in [("name    = \"Drive\"", "name    = \"Push\""), ("help    = \"", "help    = \"Also: "), ("version  = \"0.1.0\"", "version  = \"0.2.0\""), ("[[param]]", "[ui]\ntheme = \"dark\"\n\n[[param]]")] {
        product.put("volund.toml", settings.replacen(old, new, 1));
        assert_ne!(product.text("volund.toml"), settings, "{old}");
        let now = built(&product, &[]);
        assert_eq!(verdict(Some(&clap), Some(&now)), Verdict::SameSource, "{new}");
        assert_ne!(text(clap.at("file"), "sha256"), text(now.at("file"), "sha256"), "{new}");
    }
    product.put("volund.toml", &settings);
    assert_eq!(["debug", "window"].map(|key| clap.at("options").at(key).flag()), [Some(false), Some(true)]);
    // The line ends of Windows
    product.put("src/lib.rs", source.replace('\n', "\r\n"));
    assert_eq!(engine(&built(&product, &[])), engine(&clap));

    // What can be heard: the code, a setting, a file that the code reads, another Cargo.toml
    product.put("src/lib.rs", replaced(&source, "x.tanh()", "x.tanh() * 0.5"));
    let code = built(&product, &[]);
    assert_eq!(verdict(Some(&clap), Some(&code)), Verdict::Different);
    product.put("src/lib.rs", &source);
    product.edit("default = 6.0", "default = 7.0");
    let setting = built(&product, &[]);
    product.put("volund.toml", &settings);
    product.put("sounds/click.bin", [1_u8, 2, 255]);
    product.put("src/lib.rs", format!("{source}\n#[allow(dead_code)]\nconst CLICK: &[u8] = include_bytes!(\"../sounds/click.bin\");\n"));
    let sound = built(&product, &[]);
    product.put("sounds/click.bin", [1_u8, 2, 254]);
    let other = built(&product, &[]);
    product.put("src/lib.rs", &source);
    product.put("Cargo.toml", format!("{manifest}\n# another one\n"));
    let listed = built(&product, &[]);
    product.put("Cargo.toml", &manifest);
    let all: std::collections::BTreeSet<_> = [&clap, &code, &setting, &sound, &other, &listed].into_iter().map(engine).collect();
    assert_eq!(all.len(), 6);

    // Everything back as it was: also the number, and the file itself
    let again = built(&product, &[]);
    assert_eq!(again.pretty(), clap.pretty());

    // A build from before there were records, and a file that was replaced: nobody can say
    let place = product.path("build/Worn Blade.clap");
    let inside = product.path("build").join(text(clap.at("file"), "path"));
    let mut data = fs::read(&inside).unwrap();
    *data.last_mut().unwrap() ^= 1;
    fs::write(&inside, data).unwrap();
    let record = product.path("build/Worn Blade.clap.json");
    assert_eq!((place.exists(), verdict(Some(&clap), known(&record).as_ref())), (true, Verdict::Unknown));
    fs::remove_file(&record).unwrap();
    assert_eq!(verdict(Some(&clap), known(&record).as_ref()), Verdict::Unknown);
}

/// The order of steps is what a song keeps, and a build.rs can name places with nothing in them, or with everything
#[test]
fn steps_and_what_a_build_script_watches() {
    let bench = Bench::borrow();
    let product = bench.new_product(&["worn-blade"]);
    let settings = product.text("volund.toml");
    let with = |steps: &str| {
        product.put("volund.toml", format!("{settings}\n[[param]]\nid = \"bend\"\nname = \"Bend\"\nhelp = \"how it bends\"\nsteps = {steps}\ndefault = \"Soft\"\n"));
        let _ = fs::remove_file(product.path("volund.lock"));
        engine(&built(&product, &[])).to_string()
    };
    assert_ne!(with("[\"Soft\", \"Hard\", \"Fold\"]"), with("[\"Soft\", \"Fold\", \"Hard\"]"));

    product.put("volund.toml", &settings);
    product.put("build.rs", "fn main() {\n    println!(\"cargo::rerun-if-changed=nothing/here.bin\");\n    println!(\"cargo::rerun-if-changed=.\");\n}\n");
    product.put(".git/HEAD", "one");
    let before = built(&product, &[]);
    product.put(".git/HEAD", "two");
    product.put("build/cargo/left.bin", [1_u8]);
    product.put("build/log/left.txt", "1");
    assert_eq!(engine(&built(&product, &[])), engine(&before));
}

/// The same number on every system, although each has a file of its own
#[cfg(target_os = "linux")] // the other systems are built from here (tests/forge/systems.rs)
#[test]
fn the_same_sound_for_every_system() {
    let bench = Bench::borrow();
    let product = bench.new_product(&["worn-blade"]);
    let here = built(&product, &[]);
    let data = product.json(&["forge", "--target", "windows", "macos"], 0);
    assert_eq!(text(data.at("files"), "record/macos/au"), "build/macos/Worn Blade.component.json");
    for (place, os, cpus) in [("windows/Worn Blade.vst3", "windows", &["x86_64"][..]), ("macos/Worn Blade.component", "macos", &["x86_64", "aarch64"])] {
        let record = known(&product.path(&format!("build/{place}.json"))).unwrap();
        let file = record.at("file");
        assert_eq!((engine(&record), text(file, "os")), (engine(&here), os));
        assert_eq!(file.at("cpu").list().iter().filter_map(Value::text).collect::<Vec<_>>(), cpus);
        assert_ne!(text(file, "sha256"), text(here.at("file"), "sha256"));
    }
}

/// A sound in C: what its build.rs compiles counts too
#[cfg(unix)] // on Windows, build.rs uses zig, which the computers of the automatic tests do not have
#[test]
fn a_sound_in_another_language() {
    let scene = Scene::new(); // not in a Bench: it is linked in another way, and VOLUND is compiled for that
    scene.json(&["new", "worn-blade", "--core", "c"], 0);
    let product = Scene { root: scene.path("worn-blade") };
    let before = built(&product, &[]);
    let source = product.text("src/core.c");
    product.put("src/core.c", format!("{source}\n/* another one */\n"));
    assert_ne!(engine(&built(&product, &[])), engine(&before));
    product.put("src/core.c", source);
    assert_eq!(engine(&built(&product, &[])), engine(&before));
}
