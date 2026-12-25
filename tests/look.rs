//! volund look（docs/spec.md 16.2）

use crate::scene::Scene;
use crate::temper::{product, sample};
use crate::value::Value;
use crate::{only, summary, text, texts};
use std::fs;

/// 絵の幅と高さ
fn size(scene: &Scene, image: &str) -> (u32, u32) {
    let data = fs::read(scene.path(image)).unwrap();
    assert_eq!(data[..8], *b"\x89PNG\r\n\x1a\n");
    let number = |at: usize| u32::from_be_bytes(data[at..at + 4].try_into().unwrap());
    (number(16), number(20))
}

fn part<'a>(said: &'a Value, id: &str) -> &'a Value {
    said.at("parts").list().iter().find(|part| text(part, "param") == id).unwrap()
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
    // 描いた文字を、場所と一緒に、数字で読める
    let words = said.at("words").list();
    let of = |id: &str| words.iter().filter(|word| text(word, "of") == id).map(|word| text(word, "text")).collect::<Vec<_>>();
    assert_eq!((of("drive"), of("shape"), of("volund.bypass")), (vec!["Drive", "0.0", "dB"], vec!["Soft", "Hard"], vec!["Bypass"]));
    assert_eq!((text(&words[0], "text"), words[0].at("of")), ("Temper Test", &Value::Null));
    assert!(words.iter().all(|word| word.at("cut").flag() == Some(false) && word.at("missing").whole() == Some(0)));
    // 部品は、窓の中に、重ならずに並ぶ（U04）
    let area = |part: &Value| ["x", "y", "width", "height"].map(|key| part.at(key).number().unwrap());
    let parts: Vec<_> = said.at("parts").list().iter().map(area).collect();
    for (i, a) in parts.iter().enumerate() {
        assert!(a[0] >= 0.0 && a[1] >= 0.0 && a[0] + a[2] <= f64::from(wanted.0) && a[1] + a[3] <= f64::from(wanted.1), "{a:?}");
        for b in &parts[..i] {
            assert!(a[0] >= b[0] + b[2] || b[0] >= a[0] + a[2] || a[1] >= b[1] + b[3] || b[1] >= a[1] + a[3], "{a:?} {b:?}");
        }
    }
    assert_eq!(summary(&scene.json(&["look", "--lang", "en"], 0)), "drew the window (6 parts)");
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

/// ページに分けた窓は、ページごとに描ける。部品の一覧には、どのページのものも入る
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
        assert_eq!((summary(&said), text(only(&said), "expected")), (&*format!("ないページ：{wrong}"), "1〜2 の数か、名前（Tone, Out）"));
    }
}

/// メーターは、つまみとは別に、readout の id で分かる。見本の音を聞かせた絵なので、何度描いても同じ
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

/// ボタンは、action の id で分かる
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
    assert_eq!((summary(&said), text(only(&said), "fix")), ("知らないつまみ：drvie=3", "drive の書き間違いなら直す"));
    assert_eq!(summary(&scene.json(&["look", "--set", "drive"], 2)), "知らないつまみ：drive");
    let said = scene.json(&["look", "--set", "drive=大きめ"], 1);
    assert_eq!((summary(&said), text(only(&said), "found")), ("Drive の値として読めない", "大きめ"));
    for zoom in ["0", "9", "nan", "大"] {
        assert_eq!(summary(&scene.json(&["look", "--zoom", zoom], 2)), format!("--zoom に {zoom} は使えない"));
    }
    assert_eq!(summary(&sample("raw_none").json(&["look"], 1)), "画面を描けない"); // VOLUND で作っていない
    fs::remove_dir_all(scene.path("build")).unwrap();
    assert_eq!(text(only(&scene.json(&["look"], 2)), "fix"), "volund forge");
}

/// 絵を見なくても、読めない文字が分かる
#[test]
fn words_nobody_can_read() {
    let said = product("window_strange").json(&["look", "--theme", "light", "--lang", "en"], 0);
    let problem = &said.at("problems").list()[0];
    assert_eq!((text(problem, "code"), text(problem, "severity"), text(problem, "found")), ("U04", "warning", "drive"));
    assert!(text(problem, "title").contains("歪み"), "{}", said.pretty());
    let word = said.at("words").list().iter().find(|word| text(word, "of") == "drive").unwrap();
    assert_eq!((text(word, "text"), word.at("missing").whole()), ("歪み", Some(2)));
    let said = product("window_long").json(&["look", "--theme", "light", "--set", "shape=A Name Longer Than the Window"], 0);
    assert!(said.at("words").list().iter().any(|word| text(word, "of") == "shape" && word.at("cut").flag() == Some(true)), "{}", said.pretty());
}
