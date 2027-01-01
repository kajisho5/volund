//! Several products in one file (docs/spec.md, chapter 13)

use crate::scene::Scene;
#[cfg(unix)]
use crate::scene::replaced;
use crate::value::Value;
use crate::{errors, only, places, summary, text, texts};
#[cfg(unix)]
use crate::finish;
use std::fs;

const SUITE: &str = "[suite]
id = \"com.example.everything\"
name = \"Every Thing\"
version = \"1.2.0\"
products = [\"drive\", \"more/synth\", \"../echo\"]

[formats]
build = [\"clap\", \"vst3\", \"au\"]
";

/// A folder "all" with two products in it, and one next to it
fn suite() -> Scene {
    let top = Scene::new();
    top.put("all/volund.toml", SUITE);
    top.put("all/more/readme.txt", "");
    for (place, name, kind) in [("all", "drive", "drive"), ("all/more", "synth", "synth"), (".", "echo", "delay")] {
        top.json(&["new", name, "--template", kind, "-C", place], 0);
    }
    top
}
fn run(top: &Scene, words: &[&str], code: i32) -> Value {
    top.json(&[words, &["-C", "all"]].concat(), code)
}

/// Every host sees each product in the one file, and each sounds the way it does on its own
#[test]
fn three_products_in_one_file() {
    let top = suite();
    for product in ["all/drive", "all/more/synth", "echo"] {
        top.json(&["forge", "-C", product], 0);
        top.json(&["temper", "--record", "-C", product], 0);
    }
    let alone = ["all/drive/build/Drive.clap", "echo/build/Echo.clap"].map(|file| top.path(file));
    let before: Vec<_> = ["all/drive", "echo"].iter().map(|product| (top.text(&format!("{product}/Cargo.toml")), top.text(&format!("{product}/build/volund.rs")))).collect();

    let data = run(&top, &["forge"], 0);
    assert_eq!(data.at("problems").list(), [], "{}", data.pretty());
    let mut made: Vec<_> = fs::read_dir(top.path("all/build")).unwrap().map(|one| one.unwrap().file_name().into_string().unwrap()).filter(|name| name.starts_with("Every") && !name.ends_with(".json")).collect();
    made.sort();
    assert_eq!(made, if cfg!(target_os = "macos") { &["Every Thing.clap", "Every Thing.component", "Every Thing.vst3"][..] } else { &["Every Thing.clap", "Every Thing.vst3"] });
    if cfg!(not(target_os = "macos")) {
        // most of a file is VOLUND, which is in there once
        let size = |path| fs::metadata(path).unwrap().len();
        assert!(size(top.path("all/build/Every Thing.clap")) * 10 < alone.map(size).iter().sum::<u64>() * 6);
    }
    // what each of them sounds like has the same number as on its own
    let record = |path: &str| crate::json::read(&top.text(path)).unwrap();
    let engines: Vec<_> = record("all/build/Every Thing.clap.json").at("products").list().iter().map(|one| text(one, "engine").to_string()).collect();
    let own = ["all/drive/build/Drive", "all/more/synth/build/Synth", "echo/build/Echo"].map(|path| text(&record(&format!("{path}.clap.json")).at("products").list()[0], "engine").to_string());
    assert_eq!(engines, own);
    assert!(own[0] != own[1] && own[1] != own[2]);
    // one of them can be kept and played again, also by someone who only has the file
    top.put("a.wav", crate::wav::bytes(48000, &[vec![0.25; 4800]], 16));
    assert!(text(only(&run(&top, &["repeat", "../kept", "--record", "--input", "../a.wav"], 2)), "title").contains("suite"));
    let whole = "all/build/Every Thing.clap";
    let recording = ["repeat", "kept", "--record", "--input", "a.wav", "--plugin", whole];
    assert_eq!(text(&top.json(&recording, 1), "result"), "cannot_play");
    top.json(&[&recording[..], &["--id", "com.example.echo"]].concat(), 0);
    for plugin in ["all/build/Every Thing.clap", "all/build/Every Thing.vst3"] {
        let data = top.json(&["repeat", "kept", "--plugin", plugin], 0);
        assert_eq!((text(&data, "result"), text(&data, "sources"), text(&data, "id")), ("same", "same", "com.example.echo"));
    }
    let data = top.json(&["repeat", "kept", "--plugin", "all/drive/build/Drive.clap"], 1);
    assert_eq!(text(&data, "result"), "cannot_play");
    // nothing of the products has changed, and which versions were used is kept
    assert!(["all/drive", "echo"].iter().zip(before).all(|(product, before)| (top.text(&format!("{product}/Cargo.toml")), top.text(&format!("{product}/build/volund.rs"))) == before));
    assert!(top.text("all/Cargo.lock").contains("name = \"echo\""));

    let data = run(&top, &["temper", "--quick"], 0);
    assert_eq!(data.at("problems").list(), [], "{}", data.pretty());
    assert!(summary(&data).starts_with("drive: ") && summary(&data).contains(" / more/synth: ") && summary(&data).contains(" / ../echo: "), "{}", summary(&data));
    // only the drive and the echo have the replay memory
    let why: Vec<_> = data.at("skipped").list().iter().filter(|one| text(one, "code") == "S16").map(|one| text(one, "reason")).collect();
    assert_eq!(why, ["more/synth: This product does not use the replay memory"]);
    let data = run(&top, &["temper", "--only", "S14,P04,F03"], 0);
    assert_eq!(data.at("problems").list(), [], "{}", data.pretty());
    let report = crate::json::read(&top.text("all/build/temper/report.json")).unwrap();
    for product in ["drive", "more/synth", "../echo"] {
        let mine: Vec<_> = report.at("results").list().iter().filter(|one| text(one, "product") == product).collect();
        let songs = mine.iter().filter(|one| text(one, "code") == "S14" && text(one, "measured") == "4 songs, bit-identical").count();
        assert_eq!(songs, 2, "{product} {}", report.pretty());
        assert_eq!(mine.iter().filter(|one| text(one, "code") == "F03" && text(one, "state") == "passed").count(), usize::from(cfg!(target_os = "macos")), "{}", report.pretty());
    }

    // which products and which sound this was, for the table of several computers
    let here = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    assert_eq!((text(&report, "system").to_string() + "-" + text(&report, "cpu"), report.at("products").list().iter().map(|one| text(one, "engine").to_string()).collect::<Vec<_>>()), (here.clone(), own.to_vec()));
    let data = top.json(&["gather", "all/build/temper", "--expect", &here], 0);
    let all = data.at("products").list();
    assert_eq!(all.iter().map(|one| text(one, "result")).collect::<Vec<_>>(), ["bit_identical"; 3], "{}", data.pretty());
    let data = top.json(&["gather", "all/build/temper", "--expect", "plan9-mips"], 1);
    assert!(data.at("products").list().iter().all(|one| text(one, "result") == "undecided"), "{}", data.pretty());

    // a run that ends early does not leave the results of the last one behind
    let settings = top.text("all/volund.toml");
    top.put("all/volund.toml", settings.replacen("version", "versoin", 1));
    run(&top, &["temper", "--only", "S14"], 2);
    assert!(!top.path("all/build/temper/report.json").exists());
    top.put("all/volund.toml", settings);

    // a mistake in one of them is shown with its place
    top.put("echo/src/lib.rs", format!("{}\nfn wrong() -> f32 {{ \"\" }}\n", top.text("echo/src/lib.rs")));
    let data = run(&top, &["forge"], 4);
    let place = only(&data).at("where");
    assert!(text(place, "file").ends_with("echo/src/lib.rs"), "{}", data.pretty());
    assert_eq!(place.at("line").whole(), Some(top.text("echo/src/lib.rs").lines().count() as i64));
}

/// Two products in C++ and one in C. All three have a function `volund_core_entry`, and the two in C++ also have `struct core` and
/// `shape()`, which does something else in each. A linker takes one of two such functions without a word. And each still sounds as it does alone
#[cfg(unix)] // on Windows, build.rs uses zig, which the computers of the automatic tests do not have
#[test]
fn products_in_other_languages() {
    let top = Scene::new();
    let all = [("first", "cpp"), ("second", "cpp"), ("third", "c")];
    for (name, language) in all {
        top.json(&["new", name, "--core", language], 0);
    }
    for (name, how) in [("first", "x * 0.5f"), ("second", "x / (1.0f + std::abs(x))")] {
        let source = top.text(&format!("{name}/src/core.cpp"));
        let own = format!("__attribute__((noinline)) inline float shape(float x) {{\n    return {how};\n}}\n\nstruct core {{");
        top.put(&format!("{name}/src/core.cpp"), replaced(&replaced(&source, "struct core {", &own), "std::tanh(x)", "shape(x)"));
    }
    // the third uses all that a build.rs can say, and files in folders with names that are skipped only at the top
    top.put("third/vendor/dist/less.h", "float less(float x);\n");
    let library = |factor: &str| {
        top.put("less.c", format!("float less(float x) {{ return x * {factor}; }}\n"));
        // for macOS, every product is made for both kinds of CPU, so the library has to hold both
        let ways: [&[&str]; 2] = if cfg!(target_os = "macos") {
            [&["cc", "-arch", "x86_64", "-arch", "arm64", "-O2", "-c", "less.c", "-o", "less.o"], &["libtool", "-static", "-o", "third/lib/libless.a", "less.o"]]
        } else {
            [&["cc", "-O2", "-fPIC", "-c", "less.c", "-o", "less.o"], &["ar", "rcs", "third/lib/libless.a", "less.o"]]
        };
        for words in ways {
            assert_eq!(finish(top.command(words[0]).args(&words[1..])).code, Some(0));
        }
    };
    std::fs::create_dir_all(top.path("third/lib")).unwrap();
    library("0.5f");
    let source = top.text("third/src/core.c");
    let source = replaced(&replaced(&source, "tanhf(x)", "less(tanhf(x))"), "#include \"../build/core.h\"", "#include \"../build/core.h\"\n#include \"../vendor/dist/less.h\"");
    top.put("third/src/core.c", &source);
    let said = "println!(\"cargo::rustc-link-arg={out}/core.o\");";
    let more = ["rustc-link-lib=static=less", "rerun-if-changed=lib/libless.a", "rustc-env=WORD=sharp", "rustc-cfg=blunt", "rustc-check-cfg=cfg(blunt)"];
    let said_by_it = format!("{said}\n    println!(\"cargo::rustc-link-search=native={{}}/lib\", std::env::var(\"CARGO_MANIFEST_DIR\").unwrap());");
    let script = replaced(&top.text("third/build.rs"), said, &more.iter().fold(said_by_it, |all, one| format!("{all}\n    println!(\"cargo::{one}\");")));
    top.put("third/build.rs", &script);
    top.put("third/src/lib.rs", format!("{}\n#[cfg(not(blunt))]\ncompile_error!(\"no cfg\");\nconst _: &str = env!(\"WORD\");\n", top.text("third/src/lib.rs")));
    top.put("third/Cargo.toml", format!("{}\n[lints.rust]\nmissing_docs = \"deny\"\n", replaced(&top.text("third/Cargo.toml"), "[package]\n", "[package]\nlinks = \"third\"\n")));
    top.put("all/volund.toml", replaced(SUITE, "\"drive\", \"more/synth\", \"../echo\"", "\"../first\", \"../second\", \"../third\""));
    for (name, _) in all {
        top.json(&["forge", "-C", name], 0);
        top.json(&["temper", "--record", "-C", name], 0);
    }
    run(&top, &["forge"], 0);
    let engine = |path: &str, i: usize| text(&crate::json::read(&top.text(path)).unwrap().at("products").list()[i], "engine").to_string();
    for (i, (name, _)) in all.iter().enumerate() {
        let capital = format!("{}{}", name[..1].to_uppercase(), &name[1..]);
        assert_eq!(engine("all/build/Every Thing.clap.json", i), engine(&format!("{name}/build/{capital}.clap.json"), 0), "{name}");
    }
    let data = run(&top, &["temper", "--only", "S14,P04"], 0);
    assert_eq!(data.at("problems").list(), [], "{}", data.pretty());
    assert_eq!(top.text("all/build/temper/report.json").matches("4 songs, bit-identical").count(), 6); // CLAP and VST3

    // what their build.rs looked at is written down with its date, so that another file with an older date is noticed
    let seen = |file: std::io::Result<std::fs::DirEntry>| {
        let path = file.unwrap().path();
        path.file_name().unwrap().to_string_lossy().starts_with("used-").then(|| std::fs::read_to_string(&path).unwrap())
    };
    let used: String = std::fs::read_dir(top.path("all/build/cargo")).unwrap().filter_map(seen).collect();
    assert!(used.lines().any(|line| line.ends_with("third/lib/libless.a")), "{used}");

    // another library is noticed
    library("0.25f");
    run(&top, &["forge"], 0);
    let data = run(&top, &["temper", "--only", "S14"], 1);
    assert!(errors(&data).iter().all(|one| text(one.at("where"), "file").contains("third") || text(one, "title").contains("third")), "{}", data.pretty());

    // the message says which product has the mistake
    top.put("third/src/core.c", "wrong\n");
    let data = run(&top, &["forge"], 4);
    assert!(text(only(&data), "title").contains("third") && data.pretty().contains("src/core.c:1"), "{}", data.pretty());
    top.put("third/src/core.c", source);

    // names in a library cannot be changed
    let library = "let _ = Command::new(\"ar\").args([\"rcs\", &format!(\"{out}/libown.a\"), &format!(\"{out}/core.o\")]).status();\n    println!(\"cargo::rustc-link-search={out}\");\n    println!(\"cargo::rustc-link-lib=static=own\");";
    top.put("third/build.rs", replaced(&script, said, library));
    let data = run(&top, &["forge"], 4);
    assert!(text(only(&data), "title").starts_with("volund_core_entry of ../third is in no object file"), "{}", data.pretty());
}

#[test]
fn what_a_suite_can_hold() {
    let top = suite();
    let data = run(&top, &["check"], 0);
    assert_eq!(summary(&data), "a suite of 3 products: passed");
    let with = |old: &str, new: &str| {
        top.put("all/volund.toml", SUITE.replacen(old, new, 1));
        let data = run(&top, &["check"], 2);
        assert_eq!(places(&errors(&data)), ["C01 volund.toml"], "{}", data.pretty());
        format!("{} {}", text(only(&data), "title"), text(only(&data), "fix"))
    };
    let all = "[\"drive\", \"more/synth\", \"../echo\"]";
    assert!(with(all, "[\"drive\", \"dirve\"]").starts_with("there is no product in dirve"));
    assert!(with(all, "[\"drive\", \"more/../drive/\"]").starts_with("more/../drive/ is listed twice"));
    for wrong in ["[]", "\"drive\"", "[1]", "[\"\"]", "[\"more\\\\synth\"]", "[\"/drive\"]", "[\"C:/drive\"]"] {
        assert!(with(all, wrong).contains("products"), "{wrong}");
    }
    assert!(with("[formats]", "[plugin]\nid = 1\n[formats]").contains("plugin"));
    assert!(with("version", "size = 1\nversion").contains("suite.size"));
    top.put("all/other/volund.toml", SUITE);
    assert!(with("more/synth", "other").starts_with("other is another suite"));
    // each product is checked too, and whether they can be told apart
    top.put("all/volund.toml", SUITE);
    let toml = top.text("echo/volund.toml");
    top.put("echo/volund.toml", toml.replacen("com.example.echo", "com.example.drive", 1));
    fs::remove_file(top.path("echo/volund.lock")).unwrap();
    let data = run(&top, &["check"], 1);
    assert!(errors(&data).iter().any(|one| text(one, "code") == "C04"), "{}", data.pretty());
    fs::remove_file(top.path("echo/volund.lock")).unwrap();
    top.put("echo/volund.toml", toml.replacen("\n[maker]", "\n[makre]", 1));
    let data = run(&top, &["forge"], 2);
    assert!(errors(&data).iter().all(|one| text(one.at("where"), "file") == "../echo/volund.toml"), "{}", data.pretty());
}

/// What works on one product says so in the folder of a suite, and looking at everything in a folder leaves the suite out
#[test]
fn commands_for_one_product() {
    let top = suite();
    for words in [&["look"][..], &["listen"], &["temper", "--record"], &["check", "--break"]] {
        let data = run(&top, words, 2);
        assert!(text(only(&data), "title").starts_with("this folder holds a suite"), "{words:?} {}", data.pretty());
    }
    let data = top.json(&["check", "--all", "."], 0);
    assert_eq!(summary(&data), "3 of 3 products passed");
    assert_eq!(texts(data.at("problems").list(), "code"), Vec::<&str>::new());
}
