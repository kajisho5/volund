//! The rules shared by all commands (docs/spec.md, chapters 13 and 14), and explain

use crate::scene::{SPEC, Scene, between, example, replaced};
use crate::{errors, finish, has_japanese, json, only, summary, text, value::Value};
use std::fs;
use std::process::Stdio;

const KEYS: [&str; 8] = ["volund", "command", "ok", "summary", "relaxed", "problems", "skipped", "files"];
const COMMANDS: [&str; 16] = ["new", "check", "forge", "live", "temper", "gather", "listen", "repeat", "assets", "look", "explain", "docs", "mcp", "seal", "ship", "doctor"];
const NOT_YET: [&str; 4] = ["live", "mcp", "seal", "ship"];

/// However it ends, standard output is JSON and nothing else. The exit code and ok agree
#[test]
fn json_only() {
    let scene = Scene::new();
    let cases: [(&[&str], i32, &str); 20] = [
        (&["--version"], 0, "volund"),
        (&["--help"], 0, "volund"),
        (&["check", "--help"], 0, "check"),
        (&[], 2, "volund"),
        (&["chek"], 2, "chek"),
        (&["check", "--bad"], 2, "check"),
        (&["check", "extra"], 2, "check"),
        (&["check", "--lang", "fr"], 2, "check"),
        (&["check", "-C", "ない"], 2, "check"),
        (&["check"], 2, "check"),
        (&["forge"], 2, "forge"),
        (&["build"], 2, "forge"),
        (&["forge", "--format", "exe"], 2, "forge"),
        (&["explain"], 2, "explain"),
        (&["explain", "Z01"], 2, "explain"),
        (&["explain", "C01"], 0, "explain"),
        (&["docs"], 0, "docs"),
        (&["docs", "hold"], 0, "docs"),
        (&["docs", "zzzz"], 2, "docs"),
        (&["new", "Bad Name"], 2, "new"),
    ];
    for (words, code, command) in cases {
        let data = scene.json(words, code);
        let Value::Table(table) = &data else { panic!("{}", data.pretty()) };
        assert_eq!(table.items.iter().map(|item| &*item.key).take(8).collect::<Vec<_>>(), KEYS);
        assert_eq!((text(&data, "volund"), text(&data, "command")), (env!("CARGO_PKG_VERSION"), command));
        assert_eq!(errors(&data).is_empty(), code == 0, "{words:?}");
        assert!(!summary(&data).is_empty(), "{words:?}"); // an AI reads this first
        assert_eq!(scene.run(&[&["--json"], words].concat()).code, Some(code)); // it may also come before the command
    }
}

/// What appears in the terminal. Problems go to standard error, the summary to standard output
#[test]
fn what_people_see() {
    let scene = Scene::with(example());
    let shows = |words: &[&str], code: i32, out: &str, err: &str| {
        let said = scene.run(words);
        assert_eq!((said.code, &*said.out, &*said.err), (Some(code), out, err), "{words:?}");
    };
    scene.edit("size = [560, 320]", "engine = \"light\"");
    let note = "volund.toml:58: warning C01: ui.engine does not work yet\n  why: choosing how the window is drawn is not implemented yet\n  fix: you can keep it; it has no effect for now\n\
                skipped C04: use --all <folder> to look for clashes with other products\n";
    shows(&["check"], 0, "7 checks: 6 passed, 0 failed, 1 skipped\n", note);
    shows(&["check", "--quiet"], 0, "", "");
    shows(&["seal"], 2, "", "error usage: volund seal is not implemented yet\n"); // the same text is not printed twice

    scene.edit("[ui]\nengine = \"light\"\n", "");
    scene.edit("max     = 24.0", "max = true");
    let wrong = "volund.toml:32: エラー C01: param.max の値が正しくない（drive）\n  見つかった値: true\n  \
                 正しい値: 有限の数。0 か、大きさが 1.2e-38〜3.4e38\n  直し方: max = 24.0 のように書く\n";
    shows(&["check", "--lang", "ja"], 2, "volund.toml に直す所が 1 ある\n", wrong);
    let wrong = "volund.toml:32: error C01: param.max has a wrong value (drive)\n  found: true\n  \
                 expected: a finite number: 0, or between 1.2e-38 and 3.4e38 in size\n  fix: write it like max = 24.0\n";
    shows(&["check"], 2, "1 error(s) in volund.toml\n", wrong);
    shows(&["check", "--quiet"], 2, "", wrong);

    let data = scene.json(&["check"], 2);
    let place = only(&data).at("where");
    assert_eq!((text(place, "file"), place.at("line").whole()), ("volund.toml", Some(32)));
    assert_eq!(text(only(&data), "explain"), "volund explain C01");
    assert!(scene.run(&["check", "--json", "--lang", "ja"]).out.contains("値が正しくない")); // not in the \u form
    assert_eq!(*only(&scene.json(&["chek"], 2)).at("explain"), Value::Null);
}

#[test]
fn commands_to_come() {
    let scene = Scene::new();
    for name in NOT_YET {
        assert_eq!(summary(&scene.json(&[name, "--any"], 2)), format!("volund {name} is not implemented yet"));
    }
    assert_eq!(summary(&scene.json(&["dev", "--lang", "ja"], 2)), "volund live は、まだ作っていない");
    assert!(scene.run(&["live", "--quiet"]).err.contains("volund live is not implemented yet"));
}

#[test]
fn help() {
    let scene = Scene::new();
    for lang in ["ja", "en"] {
        for name in ["", "new", "check", "forge", "temper", "gather", "listen", "assets", "explain", "docs"] {
            let words: Vec<&str> = [name, "--help", "--lang", lang].into_iter().filter(|word| !word.is_empty()).collect();
            let said = scene.run(&words);
            assert_eq!((said.code, &*said.err), (Some(0), ""));
            assert_eq!(has_japanese(&said.out), lang == "ja", "{}", said.out);
            for option in ["--json", "--quiet", "--lang", "-C DIR", "--help"] {
                assert!(said.out.contains(option), "{name} {option}");
            }
            assert!(said.out.lines().all(|line| line.chars().count() <= 100), "{}", said.out);
        }
    }
    let all = scene.run(&["--help"]).out;
    assert!(COMMANDS.iter().all(|name| all.contains(&format!("\n  {name} "))), "{all}");
}

#[test]
fn mistakes_in_the_words() {
    let scene = Scene::new();
    let cases: [(&[&str], &str); 9] = [
        (&["chek"], "did you mean volund check?"),
        (&["check", "--qui"], "unknown option: --qui"), // a shortened form would change its meaning in a later version
        (&["check", "--bad", "--lang", "ja"], "知らない指定がある：--bad"),
        (&["check", "--bad"], "unknown option: --bad"),
        (&["--lang", "fr", "check"], "--lang cannot be fr; use one of en ja"),
        (&["--lang", "en", "check", "--bad", "--lang=ja"], "知らない指定がある：--bad"), // the one written last
        (&["check", "--all"], "--all"),
        (&["check", "--all", ".", "--break"], "cannot be used together"),
        (&["new", "a", "b"], "unexpected argument: b"),
    ];
    for (words, said) in cases {
        let err = scene.run(words).err;
        assert!(err.contains(said), "{words:?}\n{err}");
    }
}

#[test]
fn another_folder() {
    let scene = Scene::with(example());
    fs::create_dir(scene.path("中")).unwrap();
    assert_eq!(scene.run(&["-C", "中", "check"]).code, Some(2));
    assert_eq!(scene.run(&["check", "-C", scene.root.to_str().unwrap()]).code, Some(0));
    assert_eq!(scene.run(&["-C", "中", "check", "-C", "."]).code, Some(0)); // the one written last is used
}

#[test]
fn long_output() {
    let many: String = (0..100).map(|i| format!("[[param]]\nid = \"p{i}\"\n")).collect();
    let scene = Scene::with(&(example().split("[[param]]").next().unwrap().to_string() + &many));
    let said = scene.run(&["check"]);
    assert!((said.out + &said.err).lines().count() <= 60);
    assert!(said.err.contains("all of them are in build/log/check.txt"));
    let full = scene.text("build/log/check.txt");
    assert_eq!(full.lines().filter(|line| line.starts_with("volund.toml:")).count(), 500);
    assert_eq!(scene.json(&["check"], 2).at("problems").list().len(), 500);
    fs::remove_dir_all(scene.path("build")).unwrap();
    scene.put("build", ""); // there is a file where the folder should be
    assert!(scene.run(&["check"]).err.contains("cannot write"));
}

/// If the reader closes first, as with "| head", no error is printed
#[test]
fn a_closed_pipe() {
    let mut child = Scene::new().volund(&["--help"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    drop(child.stdout.take());
    let done = child.wait_with_output().unwrap();
    assert_eq!((done.status.code(), done.stderr), (Some(0), Vec::new()));
}

#[cfg(target_os = "linux")]
#[test]
fn a_full_disk() {
    let full = fs::File::options().write(true).open("/dev/full").unwrap();
    let done = Scene::new().volund(&["--version"]).stdout(full).stderr(Stdio::piped()).spawn().unwrap().wait_with_output().unwrap();
    let err = String::from_utf8(done.stderr).unwrap();
    assert_eq!((done.status.code(), err.lines().count(), err.contains("cannot write the result")), (Some(1), 1, true), "{err}");
}

#[test]
fn explains_every_check() {
    let chapter = between(SPEC, "\n## 15. ", "\n## 16. ");
    let is_code = |word: &str| word.len() == 3 && word.starts_with(|c| "CSPRUF".contains(c)) && word[1..].parse::<u8>().is_ok();
    let codes: Vec<&str> = chapter.lines().filter_map(|line| line.strip_prefix("| ")?.split(' ').next()).filter(|word| is_code(word)).collect();
    assert_eq!(codes.len(), 52);
    let scene = Scene::new();
    for code in codes {
        for (lang, off) in [("ja", "今は動かない: "), ("en", "Does not run now: ")] {
            let said = scene.run(&["explain", &code.to_lowercase(), "--lang", lang]);
            assert_eq!((said.code, &*said.err), (Some(0), ""));
            assert!(said.out.starts_with(&format!("{code} ")) && said.out.lines().count() <= 60, "{}", said.out);
            assert!(lang == "ja" || !has_japanese(&said.out), "{}", said.out);
            let data = json::read(&scene.run(&["explain", code, "--lang", lang, "--json"]).out).unwrap();
            let check = data.at("check");
            assert!(["title", "why", "fix", "example"].iter().all(|key| !text(check, key).is_empty()), "{}", data.pretty());
            assert_eq!(said.out.lines().nth(1).unwrap().starts_with(off), *check.at("not_yet") != Value::Null, "{}", said.out);
        }
    }
    assert!(text(only(&scene.json(&["explain", "Z99"], 2)), "title").contains("Z99"));
}

/// The commands in the examples of fixes really exist
#[test]
fn advice_names_real_commands() {
    let scene = Scene::with(&replaced(example(), "id      = \"drive\"", "id = \"Drive Amount\""));
    let said = finish(&mut scene.volund(&["check"]));
    assert!(said.err.contains("write it like id = \"drive_amount\""), "{}", said.err);
}
