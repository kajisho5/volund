//! volund new（docs/spec.md 2 章）

use crate::english::in_step;
use crate::scene::{SPEC, Scene, between, replaced};
use crate::{finish, has_japanese, only, places, summary, text};
use std::collections::BTreeMap;
use std::fs;

const FILES: [&str; 7] = [".gitignore", "AGENTS.md", "CLAUDE.md", "Cargo.toml", "src/lib.rs", "tests/states/.gitkeep", "volund.toml"];

const FILES_OF_A_KIND: [&str; 2] = ["volund.toml", "src/lib.rs"]; // 種類ごとに違うもの

/// folder の中の全部
fn contents(scene: &Scene, folder: &str) -> BTreeMap<String, String> {
    scene.files(folder).into_iter().map(|name| (name.clone(), scene.text(&format!("{folder}/{name}")))).collect()
}

#[test]
fn a_new_product() {
    let scene = Scene::new();
    let data = scene.json(&["new", "first-blade"], 0);
    let made = data.at("files");
    assert_eq!([text(made, "root"), text(made, "settings"), text(made, "source")], ["first-blade", "first-blade/volund.toml", "first-blade/src/lib.rs"]);
    assert!(summary(&data).contains("cd first-blade && volund check && volund forge"));
    let files = contents(&scene, "first-blade");
    assert_eq!(files.keys().collect::<Vec<_>>(), FILES.iter().collect::<Vec<_>>());
    assert_eq!(fs::read_dir(&scene.root).unwrap().count(), 1); // 一時ファイルが残らない
    assert_eq!(files["src/lib.rs"], between(between(SPEC, "\n### 6.1 ", "\n### 6.2 "), "```rust\n", "```")); // 仕様書の見本と同じ
    for (name, text) in &files {
        assert!(!text.split('@').any(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_uppercase())), "{name}\n{text}"); // 埋め忘れ
    }
    assert_eq!(scene.json(&["check", "-C", "first-blade"], 0).at("problems").list(), []);
}

/// 表示が英語なら、中身の説明も英語。説明のほかは、日本語のときと同じ
#[test]
fn in_english() {
    let scene = Scene::new();
    scene.json(&["new", "first-blade", "--lang", "en"], 0);
    let english = contents(&scene, "first-blade");
    assert_eq!(scene.json(&["check", "-C", "first-blade"], 0).at("problems").list(), []);
    fs::remove_dir_all(scene.path("first-blade")).unwrap();
    scene.json(&["new", "first-blade", "--lang", "ja"], 0);
    let japanese = contents(&scene, "first-blade");
    assert_eq!(english.keys().collect::<Vec<_>>(), FILES.iter().collect::<Vec<_>>());
    for (name, text) in &english {
        assert!(!has_japanese(text), "{name}\n{text}");
        in_step(name, &japanese[name], text);
    }
    assert_eq!(english["src/lib.rs"], between(between(include_str!("../docs/en/spec.md"), "\n### 6.1 ", "\n### 6.2 "), "```rust\n", "```")); // 仕様書の見本と同じ
}

/// 選べる種類。仕様書の表と、`new --help` に並ぶもの
pub fn kinds() -> Vec<&'static str> {
    let table = between(SPEC, "| 種類 | 中身 |\n| --- | --- |\n", "\n\n");
    table.lines().map(|line| between(line, "| `", "` |")).collect()
}

/// どの種類も、日本語でも英語でも、そのまま設定の検査に通る。英語の中に日本語は残らず、説明のほかは同じ
#[test]
fn every_kind() {
    let scene = Scene::new();
    let help = scene.run(&["new", "--help"]).out;
    assert_eq!(between(&help, "書かなければ drive： ", "\n  --").split_whitespace().collect::<Vec<_>>(), kinds()); // 長いので、折り返してある
    let table = between(include_str!("../docs/en/spec.md"), "| Kind | What it is |\n| --- | --- |\n", "\n\n");
    assert_eq!(table.lines().map(|line| between(line, "| `", "` |")).collect::<Vec<_>>(), kinds());
    for kind in kinds() {
        let make = |lang: &str| {
            let _ = fs::remove_dir_all(scene.path("worn-blade"));
            scene.json(&["new", "worn-blade", "--template", kind, "--lang", lang], 0);
            assert_eq!(scene.json(&["check", "-C", "worn-blade"], 0).at("problems").list(), [], "{kind}");
            FILES_OF_A_KIND.map(|file| {
                let text = scene.text(&format!("worn-blade/{file}"));
                assert!(!text.contains('@') && !text.contains("{{"), "{kind}\n{text}"); // 埋め忘れ
                text
            })
        };
        let (japanese, english) = (make("ja"), make("en"));
        for (i, file) in FILES_OF_A_KIND.iter().enumerate() {
            assert!(!has_japanese(&english[i]), "{kind}\n{}", english[i]);
            in_step(file, &japanese[i], &english[i]);
        }
    }
    assert_eq!(scene.json(&["new", "first-blade", "--template", "synth"], 2).at("problems").list().len(), 1);
}

/// 製品の名前が、ひな形で使っている部品や段階の名前と重なっても、コンパイルできる名前にする
#[test]
fn a_name_the_kind_uses() {
    let scene = Scene::new();
    for (name, kind, class) in [("reverb", "reverb", "ReverbPlugin"), ("sync", "delay", "SyncPlugin"), ("reverb", "delay", "Reverb")] {
        let _ = fs::remove_dir_all(scene.path(name));
        scene.json(&["new", name, "--template", kind], 0);
        assert!(scene.text(&format!("{name}/src/lib.rs")).contains(&format!("volund::plugin!({class});")), "{name} {kind}");
    }
}

/// 見本は短い（docs/design.md の G1。空行は除く）
#[test]
fn a_short_sample() {
    let scene = Scene::new();
    scene.json(&["new", "first-blade"], 0);
    for (name, limit) in [("volund.toml", 50), ("src/lib.rs", 40)] {
        let text = scene.text(&format!("first-blade/{name}"));
        assert!(text.lines().filter(|line| !line.trim().is_empty()).count() <= limit, "{name}");
    }
}

/// 番号の記録は、最初の check が作る。作ってすぐコミットしても、見本のつまみを自由に書き換えられる
#[test]
fn rewriting_the_sample() {
    let scene = Scene::new();
    scene.json(&["new", "first-blade"], 0);
    scene.git(&["init", "-q"]);
    scene.commit();
    let settings = scene.text("first-blade/volund.toml");
    scene.put("first-blade/volund.toml", replaced(&settings, "max     = 24.0", "max     = 36.0"));
    scene.git(&["commit", "-q", "-a", "-m", "test"]);
    let data = scene.json(&["check", "-C", "first-blade"], 1);
    assert_eq!(places(&[only(&data)]), ["C03 volund.lock"]); // 記録を、まだコミットしていない
    scene.commit();
    assert_eq!(scene.json(&["check", "-C", "first-blade"], 0).at("problems").list(), []);
}

#[test]
fn nothing_is_overwritten() {
    let scene = Scene::new();
    fs::create_dir(scene.path("empty")).unwrap();
    scene.json(&["new", "empty"], 0);
    let before = contents(&scene, "empty");
    assert!(text(only(&scene.json(&["new", "empty"], 2)), "title").contains("空ではない"));
    assert_eq!(contents(&scene, "empty"), before);
    scene.put("file", "x");
    scene.json(&["new", "file"], 2);
    assert_eq!(scene.text("file"), "x");
}

/// ファイルを作れない所
#[cfg(target_os = "linux")]
#[test]
fn a_place_that_cannot_be_written() {
    let data = Scene::new().json(&["new", "first-blade", "-C", "/proc"], 2);
    assert_eq!(text(only(&data), "title"), "first-blade を作れない");
}

/// 同じ名前で同時に作っても、できるのは 1 つで、中身がそろっている
#[test]
fn several_at_once() {
    let scene = Scene::new();
    let children: Vec<_> = (0..8).map(|_| scene.volund(&["new", "first-blade", "--quiet"]).stderr(std::process::Stdio::null()).spawn().unwrap()).collect();
    let codes: Vec<_> = children.into_iter().map(|mut child| child.wait().unwrap().code()).collect();
    assert_eq!(codes.iter().filter(|code| **code == Some(0)).count(), 1, "{codes:?}");
    assert_eq!(codes.iter().filter(|code| **code == Some(2)).count(), 7, "{codes:?}");
    assert_eq!(fs::read_dir(&scene.root).unwrap().count(), 1);
    assert_eq!(scene.files("first-blade"), FILES);
}

#[test]
fn names() {
    let scene = Scene::new();
    let long = "a".repeat(65);
    let cases = [
        ("First Blade", "first-blade"),
        ("FirstBlade", "first-blade"),
        ("first_blade", "first-blade"),
        ("ひな形", "first-blade"),
        ("../x", "x"),
        ("con", "con-effect"),
        ("build", "build-effect"),
        ("volund", "volund-effect"),
        ("", "first-blade"),
        (&long, "first-blade"),
    ];
    for (name, better) in cases {
        let data = scene.json(&["new", name], 2);
        assert!(text(only(&data), "fix").starts_with(&format!("{better} ")), "{}", data.pretty());
    }
    assert_eq!(fs::read_dir(&scene.root).unwrap().count(), 0);
    scene.json(&["new", &long[1..]], 0);
}

#[test]
fn id_and_maker() {
    let scene = Scene::new();
    scene.json(&["new", "eq", "--id", "com.example.my-eq", "--maker", "\"音\" \\ Lab"], 0);
    let settings = scene.text("eq/volund.toml");
    assert!(settings.contains("\"com.example.my-eq\"") && settings.contains(r#""\"音\" \\ Lab""#), "{settings}");
    assert_eq!(scene.json(&["check", "-C", "eq"], 0).at("problems").list(), []);
    let long = "長".repeat(65);
    for (option, value) in [("--id", "eq"), ("--id", "com.Example.eq"), ("--maker", ""), ("--maker", "a\nb"), ("--maker", &long), ("--maker", "a\u{202e}b")] {
        assert!(text(only(&scene.json(&["new", "other", option, value], 2)), "title").contains(option));
    }
    assert_eq!(fs::read_dir(&scene.root).unwrap().count(), 1);
    scene.json(&["new", "wide", "--maker", "音の　会社"], 0);
    scene.json(&["check", "-C", "wide"], 0);
}

/// UTF-8 でない文字
#[cfg(unix)]
#[test]
fn a_maker_that_is_not_utf8() {
    let maker = std::os::unix::ffi::OsStrExt::from_bytes(b"a\xff");
    let data = crate::told(Scene::new().volund(&["new", "other", "--json", "--maker"]).arg::<&std::ffi::OsStr>(maker), 2);
    assert!(text(only(&data), "title").contains("--maker"));
}

/// 製品の名前が、Rust・標準ライブラリ・VOLUND・ひな形の使う名前でも、警告なしでコンパイルできる
#[test]
fn names_used_by_others() {
    let taken = ["params", "effect", "block", "buffer", "context", "setup", "default", "option", "result", "string", "vec", "box"];
    let names = ["x", "a1", "shape", "std", "core", "test", "main", "lib", "self", "crate", "loop", "macro-rules"];
    let scene = Scene::new();
    for name in names.iter().chain(&taken) {
        scene.json(&["new", name], 0);
    }
    // 1 つのワークスペースにまとめて、VOLUND のコンパイルを 1 回で済ませる
    for name in names.iter().chain(&taken) {
        let said = finish(scene.volund(&["forge", "-C", name]).env("CARGO", "no-such-cargo"));
        assert_eq!(said.code, Some(3), "{}", said.err); // build/ の中のコードだけができる
        let library = "[lib]\ncrate-type = [\"cdylib\"]\n[dependencies]\nvolund = { path = \"../x/build/volund\" }\n";
        scene.put(&format!("{name}/Cargo.toml"), format!("[package]\nname = \"{name}\"\nedition = \"2024\"\n{library}"));
    }
    scene.put("Cargo.toml", "[workspace]\nresolver = \"3\"\nmembers = [\"*\"]\nexclude = [\"target\"]\n");
    let said = finish(scene.command("cargo").args(["check", "--quiet"]).env("CARGO_TERM_COLOR", "never"));
    assert_eq!((said.code, &*said.err), (Some(0), ""));
}
