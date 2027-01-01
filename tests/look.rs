//! volund look (docs/spec.md 16.2)

use crate::scene::{Scene, replaced};
use crate::temper::{product, sample};
use crate::value::Value;
use crate::{only, summary, text, texts};
use std::fs;

/// The width and height of the image
fn size(scene: &Scene, image: &str) -> (u32, u32) {
    let data = fs::read(scene.path(image)).unwrap();
    assert_eq!(data[..8], *b"\x89PNG\r\n\x1a\n");
    let number = |at: usize| u32::from_be_bytes(data[at..at + 4].try_into().unwrap());
    (number(16), number(20))
}

fn part<'a>(said: &'a Value, id: &str) -> &'a Value {
    said.at("parts").list().iter().find(|part| text(part, "param") == id).unwrap()
}

/// A build for programs that never show the plugin. This kind of product has a meter and a button too
#[test]
fn a_build_without_a_window() {
    let scene = Scene::new();
    scene.json(&["new", "gate", "--template", "gate"], 0);
    let run = |words: &[&str], code: i32| scene.json(&[words, &["-C", "gate"]].concat(), code);
    let made = |folder: &str| -> Vec<u64> {
        let binaries = |path: &std::path::Path| path.is_file() && !path.extension().is_some_and(|x| x == "plist") && !path.ends_with("PkgInfo");
        let mut rest = vec![scene.path(&format!("gate/{folder}/Gate.clap"))];
        let mut sizes = Vec::new();
        while let Some(path) = rest.pop() {
            match fs::read_dir(&path) {
                Ok(list) => rest.extend(list.map(|file| file.unwrap().path())),
                Err(_) if binaries(&path) => sizes.push(fs::metadata(&path).unwrap().len()),
                Err(_) => {}
            }
        }
        sizes
    };
    run(&["forge"], 0);
    run(&["temper", "--record"], 0);
    run(&["look"], 0);
    let record = || crate::json::read(&scene.text("gate/build/Gate.clap.json")).unwrap();
    let (whole, with) = (made("build"), record());
    run(&["forge", "--no-window"], 0);
    let (small, without) = (made("build"), record());
    // the record says that the sound comes from the same source
    let [with, without] = [with, without].map(|one| (one.at("options").at("window").flag(), text(&one.at("products").list()[0], "engine").to_string()));
    assert_eq!((with.0, without.0, with.1), (Some(true), Some(false), without.1));
    assert!(whole.len() == 1 && small.len() == 1 && small[0] * 10 < whole[0] * 8, "{whole:?} {small:?}");

    // all checks pass, the recorded songs still sound the same, and those of the window say why they did not run
    let data = run(&["temper", "--quick"], 0);
    assert_eq!(data.at("problems").list(), [], "{}", data.pretty());
    let data = run(&["temper", "--only", "S14,P04,U02,U04"], 0);
    assert_eq!(summary(&data), "4 checks: 2 passed, 0 failed, 2 skipped", "{}", data.pretty());
    assert!(data.at("skipped").list().iter().all(|one| text(one, "reason").contains("--no-window")), "{}", data.pretty());
    assert!(scene.text("gate/build/temper/report.json").contains("4 songs, bit-identical"));
    let data = run(&["look"], 1);
    assert_eq!((text(only(&data), "title"), text(only(&data), "found")), ("There is no window", "a build made with volund forge --no-window"));
    // and back
    run(&["forge"], 0);
    assert_eq!(made("build"), whole);
}

#[test]
fn both_themes_and_the_parts() {
    let scene = product("good");
    let said = scene.json(&["look"], 0);
    assert_eq!(texts(said.at("parts").list(), "param"), ["drive", "size", "volund.mix", "volund.output", "shape", "volund.bypass"]);
    assert_eq!(texts(said.at("parts").list(), "kind"), ["v-knob", "v-knob", "v-knob", "v-knob", "v-select", "v-switch"]);
    assert_eq!((text(part(&said, "drive"), "name"), text(part(&said, "drive"), "text")), ("Drive", "0.0 dB"));
    let wanted = (said.at("width").whole().unwrap() as u32, said.at("height").whole().unwrap() as u32);
    let [light, dark] = ["build/look/light.png", "build/look/dark.png"].map(|image| {
        assert_eq!(size(&scene, image), wanted);
        fs::read(scene.path(image)).unwrap()
    });
    assert_ne!(light, dark);
    // the text that was drawn can be read as data, together with its place
    let words = said.at("words").list();
    let of = |id: &str| words.iter().filter(|word| text(word, "of") == id).map(|word| text(word, "text")).collect::<Vec<_>>();
    assert_eq!((of("drive"), of("shape"), of("volund.bypass")), (vec!["Drive", "0.0", "dB"], vec!["Soft", "Hard"], vec!["Bypass"]));
    assert_eq!((text(&words[0], "text"), words[0].at("of")), ("Temper Test", &Value::Null));
    assert!(words.iter().all(|word| word.at("cut").flag() == Some(false) && word.at("missing").whole() == Some(0)));
    // the parts are laid out inside the window without overlapping (U04)
    let area = |part: &Value| ["x", "y", "width", "height"].map(|key| part.at(key).number().unwrap());
    let parts: Vec<_> = said.at("parts").list().iter().map(area).collect();
    for (i, a) in parts.iter().enumerate() {
        assert!(a[0] >= 0.0 && a[1] >= 0.0 && a[0] + a[2] <= f64::from(wanted.0) && a[1] + a[3] <= f64::from(wanted.1), "{a:?}");
        for b in &parts[..i] {
            assert!(a[0] >= b[0] + b[2] || b[0] >= a[0] + a[2] || a[1] >= b[1] + b[3] || b[1] >= a[1] + a[3], "{a:?} {b:?}");
        }
    }
    assert_eq!(summary(&scene.json(&["look"], 0)), "drew the window (6 parts)");
}

#[test]
fn values_size_and_place() {
    let scene = product("good");
    let plain = scene.json(&["look", "--theme", "light"], 0);
    let before = fs::read(scene.path("build/look/light.png")).unwrap();
    assert!(!scene.path("build/look/dark.png").exists());
    let said = scene.json(&["look", "--theme", "light", "--set", "drive=-7.5", "shape=Hard", "--set", "volund.mix=40", "--out", "絵 の 場所"], 0);
    let shown = ["drive", "shape", "volund.mix"].map(|id| text(part(&said, id), "text"));
    assert_eq!(shown, ["-7.5 dB", "Hard", "40%"]);
    assert_ne!(fs::read(scene.path("絵 の 場所/light.png")).unwrap(), before);
    assert_eq!(fs::read(scene.path("build/look/light.png")).unwrap(), before);
    scene.json(&["look", "--theme", "light", "--zoom", "2"], 0);
    let double = |key: &str| plain.at(key).whole().unwrap() as u32 * 2;
    assert_eq!(size(&scene, "build/look/light.png"), (double("width"), double("height")));
}

/// A window put together by hand. Everything is where `[[place]]` says, a part of the product tells which knobs it moves, and what runs
/// over the edge is reported. `--places` writes the window that lines up by itself in a form that can go on from there
#[test]
fn places() {
    let scene = product("placed");
    let said = scene.json(&["look", "--theme", "light", "--places"], 2);
    assert_eq!(text(&said.at("problems").list()[0], "title"), "volund.toml already has a [[place]]");
    let said = scene.json(&["look", "--theme", "light"], 0);
    assert_eq!(said.at("problems").list(), []);
    assert_eq!((said.at("width").whole(), said.at("height").whole()), (Some(460), Some(380)));
    let parts = said.at("parts").list();
    assert_eq!(texts(parts, "kind"), ["v-switch", "v-knob", "v-select", "v-own"]);
    let area = |part: &Value| ["x", "y", "width", "height"].map(|key| part.at(key).number().unwrap());
    let ends = [area(part(&said, "size")), area(part(&said, "shape")), area(&parts[3])];
    assert_eq!(ends.map(|area| [area[0], area[1]]), [[28.0, 70.0], [40.0, 300.0], [260.0, 70.0]]);
    assert_eq!((ends[0][2], ends[1][2], ends[2][2]), (147.0, 200.0, 160.0));
    assert_eq!((text(&parts[3], "own"), texts_of(parts[3].at("params"))), ("parts::pad", vec!["drive", "volund.mix"]));
    assert_eq!(texts(said.at("names").list(), "kind"), ["v-title"]);
    let words: Vec<_> = said.at("words").list().iter().filter(|word| word.at("of").text() == Some("parts::pad")).map(|word| text(word, "text")).collect();
    assert_eq!(words, ["0.0 dB", "100%"]);

    let scene = product("placed_outside");
    let said = scene.json(&["look", "--theme", "light"], 0);
    let told: Vec<_> = said.at("problems").list().iter().filter(|problem| text(problem, "code") == "U02").map(|problem| text(problem, "title")).collect();
    assert_eq!(told, ["runs over the edge of the window: shape"]);

    // Of a window that lines up by itself: put into volund.toml, it is accepted, and names every part
    let scene = product("good");
    let said = scene.json(&["look", "--theme", "light", "--places"], 0);
    let made = scene.text("build/look/places.toml");
    let before = scene.text("volund.toml");
    scene.put("volund.toml", before + "\n" + &made);
    assert_eq!(scene.json(&["check"], 0).at("problems").list(), []);
    assert_eq!(made.matches("[[place]]").count(), said.at("parts").list().len() + 2, "{made}");
    assert!(made.contains("id = \"volund.title\"\nat = [28, 18]\nwidth = "), "{made}");

    // Of one that was divided into pages by itself and made smaller to fit ui.size, looked at in twice the size: everything is inside, and it is accepted too
    let scene = product("crowded");
    let said = scene.json(&["look", "--theme", "light", "--places", "--zoom", "2"], 0);
    assert!(said.at("problems").list().iter().all(|problem| text(problem, "code") != "U02"), "{}", said.pretty());
    let scale = said.at("parts").list()[0].at("scale").number().unwrap();
    assert!(scale < 1.0, "{scale}");
    let made = scene.text("build/look/places.toml");
    assert!(made.contains("size = [420, 300]") && made.contains("[[page]]\nname = \"Main 2\"") && made.contains("page = \"Main 2\"") && made.contains("scale = 0."), "{made}");
    scene.put("volund.toml", replaced(&scene.text("volund.toml"), "[ui]\nsize = [420, 300]\n", &made));
    assert_eq!(scene.json(&["check"], 0).at("problems").list(), []);
}
fn texts_of(list: &Value) -> Vec<&str> {
    list.list().iter().filter_map(Value::text).collect()
}

/// A window divided into pages can be drawn page by page. The list of parts has those of every page
#[test]
fn pages() {
    let scene = product("paged");
    let picture = |page: &[&str]| {
        let said = scene.json(&[&["look", "--theme", "light"], page].concat(), 0);
        let pages = said.at("parts").list().iter().map(|part| (text(part, "param").to_string(), part.at("page").whole())).collect::<Vec<_>>();
        let of = |name: &str| pages.iter().find(|part| part.0 == name).unwrap().1;
        assert_eq!((of("drive"), of("shape"), of("size"), of("volund.output"), of("volund.bypass")), (Some(1), Some(1), Some(2), Some(2), None));
        fs::read(scene.path("build/look/light.png")).unwrap()
    };
    let (first, second) = (picture(&[]), picture(&["--page", "2"]));
    assert!(first != second && picture(&["--page", "1"]) == first && picture(&["--page", "Out"]) == second);
    for wrong in ["0", "3", "Tnoe"] {
        let said = scene.json(&["look", "--page", wrong], 2);
        assert_eq!((summary(&said), text(only(&said), "expected")), (&*format!("no such page: {wrong}"), "1 to 2, or a name (Tone, Out)"));
    }
}

/// Meters are told apart from knobs by the id of the readout. The image is made by playing the sample sound, so it is the same every time
#[test]
fn meters() {
    let scene = product("metered");
    let picture = || {
        let said = scene.json(&["look", "--theme", "light"], 0);
        let meters: Vec<_> = said.at("parts").list().iter().filter(|part| text(part, "kind") == "v-meter").cloned().collect();
        assert_eq!(texts(&meters, "readout"), ["in", "gr", "out", "diff"]);
        assert!(meters.iter().all(|part| part.at("page").whole().is_none() && part.at("param").text().is_none()));
        assert_eq!(texts(&meters, "name"), ["in", "gr", "out", "diff"]);
        fs::read(scene.path("build/look/light.png")).unwrap()
    };
    let first = picture();
    assert!(first == picture());
}

/// Buttons are identified by the id of the action
#[test]
fn buttons() {
    let said = product("button").json(&["look", "--theme", "light"], 0);
    let buttons: Vec<_> = said.at("parts").list().iter().filter(|part| text(part, "kind") == "v-button").cloned().collect();
    assert_eq!((texts(&buttons, "action"), texts(&buttons, "name")), (vec!["learn", "clear"], vec!["Learn", "Clear"]));
    assert!(buttons.iter().all(|part| part.at("page").whole().is_none() && part.at("height").number() > Some(30.0)));
}

#[test]
fn mistakes() {
    let scene = product("good");
    let said = scene.json(&["look", "--set", "drvie=3"], 2);
    assert_eq!((summary(&said), text(only(&said), "fix")), ("unknown parameter: drvie=3", "did you mean drive?"));
    assert_eq!(summary(&scene.json(&["look", "--set", "drive"], 2)), "unknown parameter: drive");
    let said = scene.json(&["look", "--set", "drive=大きめ"], 1);
    assert_eq!((summary(&said), text(only(&said), "found")), ("Not a value of Drive", "大きめ"));
    for zoom in ["0", "9", "nan", "大"] {
        assert_eq!(summary(&scene.json(&["look", "--zoom", zoom], 2)), format!("--zoom cannot be {zoom}"));
    }
    assert_eq!(summary(&sample("raw_none").json(&["look"], 1)), "The window cannot be drawn"); // not made with VOLUND
    fs::remove_dir_all(scene.path("build")).unwrap();
    assert_eq!(text(only(&scene.json(&["look"], 2)), "fix"), "volund forge");
}

/// Text that cannot be read is found without looking at the image
#[test]
fn words_nobody_can_read() {
    let said = product("window_strange").json(&["look", "--theme", "light"], 0);
    let problem = &said.at("problems").list()[0];
    assert_eq!((text(problem, "code"), text(problem, "severity"), text(problem, "found")), ("U04", "warning", "drive"));
    assert!(text(problem, "title").contains("เสียง"), "{}", said.pretty());
    let word = said.at("words").list().iter().find(|word| text(word, "of") == "drive").unwrap();
    assert_eq!((text(word, "text"), word.at("missing").whole()), ("เสียง", Some(5)));
    let said = product("window_long").json(&["look", "--theme", "light", "--set", "shape=A Name Longer Than the Window"], 0);
    assert!(said.at("words").list().iter().any(|word| text(word, "of") == "shape" && word.at("cut").flag() == Some(true)), "{}", said.pretty());
}
