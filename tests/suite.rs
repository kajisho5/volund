//! Several products in one file (docs/spec.md, chapter 13)

use crate::scene::Scene;
use crate::value::Value;
use crate::{errors, only, places, summary, text, texts};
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
    top.json(&["new", "coarse", "--core", "c", "-C", "all"], 0);
    assert!(with("more/synth", "coarse").contains("another language"));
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
