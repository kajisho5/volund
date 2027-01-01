//! volund check (the C checks in docs/spec.md, chapter 15, and --break in chapter 4)

use crate::scene::{SPEC, Scene, between, changed, example, replaced};
use crate::{errors, finish, only, places, summary, text, texts, told};
use crate::value::Value;
use std::fs;

const KEY: &str = concat!("-----BEGIN ", "PRIVATE KEY-----\n");

/// It does not make AAX, so C05 is skipped
fn free() -> String {
    changed(", \"aax\"", "")
}
fn texts_of<'a>(problems: &[&'a Value], key: &str) -> Vec<&'a str> {
    problems.iter().map(|one| text(one, key)).collect()
}
fn second() -> String {
    replaced(&changed("com.example.first-blade", "com.example.second-blade"), "First Blade", "Second Blade")
}

#[test]
fn the_example() {
    let scene = Scene::with(example());
    let data = scene.json(&["check"], 0);
    assert_eq!(summary(&data), "7 checks: 6 passed, 0 failed, 1 skipped");
    assert_eq!(texts(data.at("skipped").list(), "code"), ["C04"]);
    assert_eq!(summary(&scene.json(&["check", "--lang", "ja"], 0)), "7 項目中 6 合格、0 不合格、1 未実施");
    assert_eq!(scene.run(&["check", "--quiet"]).out, "");
}

#[test]
fn wrong_settings_and_a_broken_record() {
    let scene = Scene::with(&replaced(&free(), "\"0.1.0\"", "\"1\""));
    assert_eq!(places(&errors(&scene.json(&["check"], 2))), ["C01 volund.toml"]);
    scene.put("volund.toml", free());
    scene.put("volund.lock", "format = ");
    let data = scene.json(&["check"], 1);
    assert_eq!(places(&errors(&data)), ["C03 volund.lock"]);
    assert_eq!(summary(&data), "7 checks: 4 passed, 1 failed, 2 skipped");
}

// ---- The sounds in presets/ ----

#[test]
fn sounds_that_come_with_the_product() {
    let scene = Scene::with(&free());
    let head = "VOLUND-PRESET 1\nplugin=com.example.first-blade\n";
    scene.put("presets/Good.vpreset", format!("{head}drive=24\ntone=500\nshape=Hard\nvolund.mix=0\n"));
    assert_eq!(summary(&scene.json(&["check"], 0)), "7 checks: 5 passed, 0 failed, 2 skipped");

    // each line that cannot be used, with its number
    scene.put("presets/Lines.vpreset", format!("{head}drive=24.5\ntone=loud\nshape=Medium\n\nspeed=3\nvolund.bypass=On\ndrive=1\ndrive=2\nwords\n"));
    let data = scene.json(&["check"], 1);
    let found = errors(&data);
    let told: Vec<_> = found.iter().map(|one| (one.at("where").at("line").number().unwrap() as usize, text(one, "title"), text(one, "fix"))).collect();
    let (value, none) = ("a value that cannot be used", "this product has no such parameter");
    let remove = "remove the line";
    assert_eq!(told, [
        (3, value, "write a number from 0 to 24"), (4, value, "write a number from 500 to 20000"), (5, value, "write one of: Soft, Hard"), (7, none, remove),
        (8, "Bypass and Delta are not part of a sound", remove), (10, "the same parameter is written twice", remove), (11, none, remove),
    ]);
    assert!(found.iter().all(|one| text(one.at("where"), "file") == "presets/Lines.vpreset" && text(one, "code") == "C01"));
    assert_eq!(text(found[0], "found"), "drive=24.5");
    fs::remove_file(scene.path("presets/Lines.vpreset")).unwrap();

    // files that are not the sound of this product at all
    let long = "x".repeat(41);
    let files = [
        ("CON", head.to_string(), "a file name that cannot be the name of a sound"), (&long, head.to_string(), "a file name that cannot be the name of a sound"),
        ("It", head.replace("first", "second"), "a sound for another product"), ("It", head.replace(" 1", " 2"), "a sound in a format newer than this volund"),
        ("It", "drive=1\n".into(), "not the file of a sound"), ("It", head.to_string() + &"\n".repeat(9000), "the file of a sound is too big"),
    ];
    for (name, body, title) in files {
        let path = scene.put(&format!("presets/{name}.vpreset"), body);
        assert_eq!(texts_of(&errors(&scene.json(&["check"], 1)), "title"), [title], "{name}");
        fs::remove_file(path).unwrap();
    }
    for i in 0..512 {
        scene.put(&format!("presets/{i}.vpreset"), head);
    }
    let data = scene.json(&["check"], 1);
    assert_eq!((texts_of(&errors(&data), "found"), texts_of(&errors(&data), "expected")), (vec!["513"], vec!["up to 512"]));
}

/// The numbers of [[saved]] in a sound
#[test]
fn rows_of_numbers_in_a_sound() {
    let row = |id: &str, count: usize, preset: bool| format!("\n[[saved]]\nid = \"{id}\"\ncount = {count}\npreset = {preset}\n");
    let scene = Scene::with(&(free() + &row("profile", 4, true) + &row("times", 1, false)));
    let head = "VOLUND-PRESET 1\nplugin=com.example.first-blade\n";
    scene.put("presets/Good.vpreset", format!("{head}profile=1 2\ndrive=24\nprofile=-3e-20 4\n"));
    scene.json(&["check"], 0);
    let wrong = [
        ("profile=1 2 3\n", 3, "not as many numbers as the count in [[saved]]"), ("profile=1 2\nprofile=3 4 5\n", 4, "not as many numbers as the count in [[saved]]"),
        ("profile=1 2 x 4\n", 3, "a value that cannot be used"), ("times=1\n", 3, "numbers that are not part of a sound"),
    ];
    for (body, line, title) in wrong {
        scene.put("presets/Wrong.vpreset", format!("{head}{body}"));
        let data = scene.json(&["check"], 1);
        let found = errors(&data);
        assert_eq!((found.len(), text(found[0], "title"), found[0].at("where").at("line").number()), (1, title, Some(f64::from(line))), "{body}");
    }
    fs::remove_file(scene.path("presets/Wrong.vpreset")).unwrap();
    // all of them together
    for (counts, code) in [([4000, 96], 0), ([4000, 97], 2)] {
        let scene = Scene::with(&(free() + &row("a", counts[0], true) + &row("b", counts[1], true) + &row("c", 4096, false)));
        let data = scene.json(&["check"], code);
        assert_eq!(texts_of(&errors(&data), "found"), if code == 0 { vec![] } else { vec!["4097"] });
    }
}

// ---- C06 ----

#[test]
fn forbidden_files() {
    let scene = Scene::with(&free());
    let empty = [
        "sdk/aax-sdk-2-9-0/Interfaces/a.txt",
        "sdk/aax-sdk-2-9-0/Interfaces/b.txt",
        "src/AAX_Exports.cpp",
        ".env",
        ".env.example",
        "鍵/配布 用.p12",
        "build/x.pem",
        ".cache/x.pem",
        "src/env.cpp",
    ];
    for name in empty {
        scene.put(name, "");
    }
    scene.put("notes.txt", format!("memo\n{KEY}"));
    let data = scene.json(&["check"], 1);
    let found = errors(&data);
    assert_eq!(places(&found), ["C06 .env", "C06 notes.txt", "C06 sdk/aax-sdk-2-9-0/Interfaces/a.txt"]); // one of each kind
    let kinds: Vec<_> = found.iter().map(|problem| text(problem, "title").trim_start_matches("the product folder contains ")).collect();
    assert_eq!(kinds, ["a key or secret settings", "a private key", "the AAX SDK"]);
}

/// Inside git, only what could be committed is looked at
#[test]
fn forbidden_files_with_git() {
    let scene = Scene::with(&free());
    scene.git(&["init", "-q"]);
    scene.put(".gitignore", ".env\n");
    scene.put(".env", "");
    let key = scene.put("build/配布.pem", "");
    assert_eq!(places(&errors(&scene.json(&["check"], 1))), ["C06 build/配布.pem"]);
    fs::remove_file(key).unwrap();
    scene.git(&["add", "-f", ".env"]);
    assert_eq!(places(&errors(&scene.json(&["check"], 1))), ["C06 .env"]);
}

#[cfg(target_os = "linux")]
#[test]
fn a_file_that_cannot_be_read() {
    let scene = Scene::with(&free());
    std::os::unix::fs::symlink("/proc/self/mem", scene.path("locked.txt")).unwrap(); // a file that fails whoever reads it
    let data = scene.json(&["check"], 0);
    let found: Vec<_> = data.at("problems").list().iter().filter(|problem| text(problem, "code") == "C06").collect();
    assert_eq!((places(&found), text(found[0], "severity")), (vec!["C06 locked.txt".to_string()], "warning"));
}

// ---- C03 and git ----

/// Outside a repository, it does no harm if git is missing
#[test]
fn without_git() {
    let scene = Scene::with(&free());
    let data = told(scene.volund(&["check", "--json"]).env("PATH", &scene.root), 0);
    assert!(!texts(data.at("problems").list(), "code").contains(&"C03"));
    assert!(scene.path("volund.lock").exists());
}

/// Inside a repository where git cannot be used, it says that nothing was compared
#[test]
fn git_that_does_not_work() {
    let scene = Scene::with(&free());
    scene.git(&["init", "-q"]);
    let other = "GIT_TEST_ASSUME_DIFFERENT_OWNER"; // in containers, the folder often has a different owner
    for (name, value, why) in [("PATH", scene.root.to_str().unwrap(), "git"), (other, "1", "safe.directory")] {
        let data = told(scene.volund(&["check", "--json"]).env(name, value), 0);
        let found: Vec<_> = data.at("problems").list().iter().filter(|problem| text(problem, "code") == "C03").collect();
        assert_eq!((found.len(), text(found[0], "severity")), (1, "warning"));
        assert!(text(found[0], "why").contains(why), "{}", data.pretty());
    }
}

#[test]
fn a_record_left_out_of_the_commit() {
    let scene = Scene::with(&free());
    let forgotten = || assert_eq!(places(&errors(&scene.json(&["check"], 1))), ["C03 volund.lock"]);
    scene.git(&["init", "-q"]);
    scene.json(&["check"], 0);
    scene.git(&["add", "volund.toml"]);
    scene.git(&["commit", "-q", "-m", "test"]);
    forgotten();
    scene.git(&["add", "volund.lock"]);
    forgotten();
    scene.git(&["commit", "-q", "-m", "test"]);
    scene.json(&["check"], 0);

    scene.edit("[frame]", "[frame]\ndelta = true");
    scene.json(&["check"], 0); // both are still being edited
    scene.git(&["commit", "-q", "-m", "test", "volund.toml"]);
    forgotten();
    scene.git(&["commit", "-q", "-m", "test", "volund.lock"]);
    scene.json(&["check"], 0);
}

// ---- C05 ----

#[test]
fn what_only_aax_needs() {
    let text = replaced(&changed("[\"distortion\"]", "[\"example-audio:odd\"]"), ", \"volund.mix\"", "");
    let scene = Scene::with(&replaced(&text, "name    = \"Shape\"", "name = \"Drive\""));
    let data = scene.json(&["check"], 1);
    let found: Vec<_> = errors(&data).into_iter().map(|problem| (crate::text(problem, "code"), crate::text(problem, "found"))).collect();
    assert_eq!(found, [("C05", "example-audio:odd"), ("C05", "volund.mix"), ("C05", "drive, shape")]);
}

// ---- C04 ----

/// Puts some products in the folder that ALL names
fn products(texts: &[(&str, &str)]) -> Scene {
    let scene = Scene::new();
    for (name, text) in texts {
        scene.put(&format!("製品/{name}/volund.toml"), text);
    }
    scene
}
const ALL: [&str; 3] = ["check", "--all", "製品"];

fn clashes(data: &crate::value::Value) -> Vec<&str> {
    errors(data).into_iter().filter(|problem| text(problem, "code") == "C04").map(|problem| text(problem, "title")).collect()
}

#[test]
fn products_with_the_same_name() {
    let same = replaced(&changed("com.example.first-blade", "com.example.c"), "First Blade", "FIRST blade");
    let scene = products(&[("a", example()), ("b", &second()), ("c", &same)]);
    let data = scene.json(&ALL, 1);
    assert_eq!((places(&errors(&data)), summary(&data)), (vec!["C04 c/volund.toml".to_string()], "2 of 3 products passed"));

    scene.put("製品/b/sdk/aax-sdk/x.h", "");
    scene.put("製品/b/key.p8", "");
    let data = scene.json(&ALL, 1);
    assert_eq!(places(&errors(&data)), ["C06 b/key.p8", "C06 b/sdk/aax-sdk/x.h", "C04 c/volund.toml"]);
    assert_eq!(summary(&data), "1 of 3 products passed");
}

/// In a product made by copying the whole folder, every number clashes. Only the original one is named
#[test]
fn a_copied_product() {
    let scene = products(&[("a", &free()), ("b", &free()), ("broken", "[plugin]\n")]);
    let data = scene.json(&ALL, 1);
    assert_eq!(texts(data.at("skipped").list(), "code"), ["C05"]); // the same reason is given once
    assert_eq!(clashes(&data), ["plugin.id is the same as in a: com.example.first-blade", "plugin.name is the same as in a: first blade"]);
    assert_eq!(summary(&data), "1 of 3 products passed");
    assert!(places(&errors(&data)).contains(&"C01 broken/volund.toml".to_string()));
}

/// If only the record of numbers is copied, the numbers clash even with a different id
#[test]
fn a_copied_record() {
    let scene = products(&[("a", example()), ("b", &second())]);
    let record = format!("format = 1{}", between(SPEC, "```toml\nformat = 1", "```"));
    let record: String = record.split_inclusive('\n').filter(|line| !line.starts_with("plugin ")).collect(); // one that does not say which product the record belongs to
    for name in ["a", "b"] {
        scene.put(&format!("製品/{name}/volund.lock"), &record);
    }
    let data = scene.json(&ALL, 1);
    let kinds: Vec<_> = clashes(&data).into_iter().map(|title| title.split(' ').next().unwrap()).collect();
    assert_eq!(kinds, ["vst3", "AU", "AAX"]);
}

#[cfg(unix)]
#[test]
fn products_behind_links() {
    use std::os::unix::fs::symlink;
    let scene = products(&[("a", example())]);
    scene.put("外/volund.toml", second());
    symlink(scene.path("外"), scene.path("製品/link")).unwrap();
    symlink(scene.path("製品"), scene.path("製品/loop")).unwrap();
    assert_eq!(summary(&scene.json(&ALL, 0)), "2 of 2 products passed");
}

#[test]
fn no_products() {
    let scene = Scene::new();
    for words in [&["check", "--all", "."][..], &["check", "--all", "ない"], &["check", "--all", ".", "--break"]] {
        scene.json(words, 2);
    }
}

// ---- --break only works for a person at the terminal ----

/// A product where the meaning of a number was changed and not accepted yet
fn breaking() -> (Scene, String) {
    let scene = Scene::with(&free());
    scene.json(&["check"], 0);
    scene.edit("max     = 24.0", "max = 36.0");
    let record = scene.text("volund.lock");
    (scene, record)
}

#[test]
fn breaking_without_a_terminal() {
    let (scene, record) = breaking();
    assert!(summary(&scene.json(&["check", "--break"], 5)).contains("when a person runs it in a terminal"));
    let said = scene.run(&["check", "--break", "--quiet"]);
    assert_eq!((said.code, &*said.out, said.err.contains("when a person runs it in a terminal")), (Some(5), "", true));
    scene.json(&["check"], 1); // not accepted unless it is told to
    assert_eq!(scene.text("volund.lock"), record);
}

#[cfg(target_os = "linux")]
mod terminal {
    use super::*;
    use crate::terminal::{answer, shell};
    use std::io::Write;
    use std::process::{Command, Stdio};

    /// The side you type on, and the side where the question appears. If only one of them is a terminal, a person may not be watching
    #[test]
    fn half_a_terminal() {
        let (scene, record) = breaking();
        for half in ["< /dev/null", "2> /dev/null"] {
            let mut child = shell(&scene, &format!("\"$VOLUND\" check --break {half}")).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
            let mut keys = child.stdin.take().unwrap();
            keys.write_all(b"First Blade\n").unwrap();
            assert_eq!(child.wait().unwrap().code(), Some(5), "{half}");
            assert_eq!(scene.text("volund.lock"), record);
        }
    }

    #[test]
    fn asking_a_person() {
        let (scene, record) = breaking();
        let (code, screen, _) = answer(&scene, "check --break", "First\n", || {});
        assert_eq!((code, screen.contains("max = 36.0")), (Some(5), true));
        assert_eq!(scene.text("volund.lock"), record);

        let (code, screen, _) = answer(&scene, "check --break", "First Blade\n", || scene.edit("max = 36.0", "max = 48.0"));
        assert_eq!((code, screen.contains("the settings changed while asking")), (Some(5), true)); // a change that was not shown is not accepted
        assert_eq!(scene.text("volund.lock"), record);
        scene.edit("max = 48.0", "max = 36.0");

        let stop = || assert!(Command::new("kill").arg(scene.text("pid.txt").trim()).status().unwrap().success());
        for (code, _, out) in [answer(&scene, "check --break --json", "\u{3}", || {}), answer(&scene, "check --break --json", "", stop)] {
            let data = crate::json::read(&out).unwrap(); // Ctrl+C, and a stop from outside
            assert_eq!((code, summary(&data), data.at("problems").list().len()), (Some(130), "stopped", 0));
            assert_eq!(scene.text("volund.lock"), record);
        }

        let (code, _, out) = answer(&scene, "check --break", "First Blade\n", || {});
        assert_eq!((code, &*out), (Some(0), "7 checks: 5 passed, 0 failed, 2 skipped\n"));
        assert!(scene.text("volund.lock").contains("max   = 36.0"));
        scene.json(&["check"], 0);

        let never = || panic!("should not ask");
        assert_eq!(answer(&scene, "check --break", "", never).0, Some(0)); // with no breaking change, it goes through without asking
        scene.edit("\"0.1.0\"", "\"1\"");
        assert_eq!(answer(&scene, "check --break", "", never).0, Some(2)); // a mistake in the settings does not pass even if you accept it
    }

    /// After accepting, check stops you until you commit
    #[test]
    fn accepted_with_git() {
        let scene = Scene::with(&free());
        scene.git(&["init", "-q"]);
        scene.json(&["check"], 0);
        scene.commit();
        scene.edit("max     = 24.0", "max = 36.0");
        scene.json(&["check"], 1);
        let (code, screen, _) = answer(&scene, "check --break", "First Blade\n", || {});
        assert_eq!((code, screen.contains("commit it together with volund.toml")), (Some(0), true));
        let data = scene.json(&["check"], 1);
        assert!(text(errors(&data)[0], "fix").contains("If a person accepted it with volund check --break, commit it"));
        scene.git(&["commit", "-q", "-a", "-m", "test"]);
        scene.json(&["check"], 0);
    }
}

/// Whoever reads it, a fix is always given
#[test]
fn a_missing_file() {
    let scene = Scene::new();
    assert!(text(only(&scene.json(&["check"], 2)), "fix").contains("volund new"));
    fs::create_dir(scene.path("volund.toml")).unwrap();
    let data = scene.json(&["check"], 2);
    assert_eq!((text(only(&data), "code"), text(only(&data), "title")), ("C01", "cannot read volund.toml"));
    assert_eq!(finish(&mut scene.volund(&["check", "--quiet"])).code, Some(2));
}
