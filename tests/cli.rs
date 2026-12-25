//! コマンドの共通の決まり（docs/spec.md 13・14 章）と explain

use crate::scene::{SPEC, Scene, between, example, replaced};
use crate::{errors, finish, has_japanese, json, only, summary, text, value::Value};
use std::fs;
use std::process::Stdio;

const KEYS: [&str; 8] = ["volund", "command", "ok", "summary", "relaxed", "problems", "skipped", "files"];
const COMMANDS: [&str; 13] = ["new", "check", "forge", "live", "temper", "listen", "look", "explain", "docs", "mcp", "seal", "ship", "doctor"];
const NOT_YET: [&str; 6] = ["live", "listen", "mcp", "seal", "ship", "doctor"];

/// どんな終わり方でも、標準出力は JSON だけ。終了コードと ok が合う
#[test]
fn json_only() {
    let scene = Scene::new();
    let cases: [(&[&str], i32, &str); 21] = [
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
        (&["doctor"], 2, "doctor"),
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
        assert!(!summary(&data).is_empty(), "{words:?}"); // AI は、まずここを読む
        assert_eq!(scene.run(&[&["--json"], words].concat()).code, Some(code)); // コマンドの前に書いてもよい
    }
}

/// 端末に出る文。問題は標準エラー出力、まとめは標準出力
#[test]
fn what_people_see() {
    let scene = Scene::with(example());
    let shows = |words: &[&str], code: i32, out: &str, err: &str| {
        let said = scene.run(words);
        assert_eq!((said.code, &*said.out, &*said.err), (Some(code), out, err), "{words:?}");
    };
    let note = "volund.toml:57: 注意 C01: ui はまだ使えない\n  原因: 窓の大きさや描き方の指定が、まだできていない\n  直し方: 書いたままでよい。今は何も変わらない\n\
                未実施 C04: ほかの製品との重なりは、--all <フォルダ> で調べる\n";
    shows(&["check"], 0, "7 項目中 6 合格、0 不合格、1 未実施\n", note);
    shows(&["check", "--quiet"], 0, "", "");
    shows(&["seal"], 2, "", "エラー usage: volund seal は、まだ作っていない\n"); // 同じ文を 2 回出さない

    scene.edit("[ui]\nsize = [560, 320]\n", "");
    scene.edit("max     = 24.0", "max = true");
    let wrong = "volund.toml:32: エラー C01: param.max の値が正しくない（drive）\n  見つかった値: true\n  \
                 正しい値: 有限の数。0 か、大きさが 1.2e-38〜3.4e38\n  直し方: max = 24.0 のように書く\n";
    shows(&["check"], 2, "volund.toml に直す所が 1 ある\n", wrong);
    shows(&["check", "--quiet"], 2, "", wrong);
    let wrong = "volund.toml:32: error C01: param.max has a wrong value (drive)\n  found: true\n  \
                 expected: a finite number: 0, or between 1.2e-38 and 3.4e38 in size\n  fix: write it like max = 24.0\n";
    shows(&["check", "--lang", "en"], 2, "1 error(s) in volund.toml\n", wrong);

    let data = scene.json(&["check"], 2);
    let place = only(&data).at("where");
    assert_eq!((text(place, "file"), place.at("line").whole()), ("volund.toml", Some(32)));
    assert_eq!(text(only(&data), "explain"), "volund explain C01");
    assert!(scene.run(&["check", "--json"]).out.contains("値が正しくない")); // \u の形にしない
    assert_eq!(*only(&scene.json(&["chek"], 2)).at("explain"), Value::Null);
}

#[test]
fn commands_to_come() {
    let scene = Scene::new();
    for name in NOT_YET {
        assert_eq!(summary(&scene.json(&[name, "--any"], 2)), format!("volund {name} は、まだ作っていない"));
    }
    assert_eq!(summary(&scene.json(&["dev", "--lang", "en"], 2)), "volund live is not implemented yet");
    assert!(scene.run(&["live", "--quiet"]).err.contains("volund live は、まだ作っていない"));
}

#[test]
fn help() {
    let scene = Scene::new();
    for lang in ["ja", "en"] {
        for name in ["", "new", "check", "forge", "temper", "explain", "docs"] {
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
        (&["chek"], "volund check の書き間違い"),
        (&["check", "--qui"], "知らない指定がある：--qui"), // 縮めた形は、先のバージョンで意味が変わる
        (&["check", "--bad"], "知らない指定がある：--bad"),
        (&["check", "--bad", "--lang", "en"], "unknown option: --bad"),
        (&["--lang", "fr", "check"], "--lang に fr は使えない。使えるのは ja en"),
        (&["--lang", "en", "check", "--bad", "--lang=ja"], "知らない指定がある：--bad"), // あとに書いたほう
        (&["check", "--all"], "--all"),
        (&["check", "--all", ".", "--break"], "一緒に使えない"),
        (&["new", "a", "b"], "知らない指定がある：b"),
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
    assert_eq!(scene.run(&["-C", "中", "check", "-C", "."]).code, Some(0)); // あとに書いたほうを使う
}

#[test]
fn long_output() {
    let many: String = (0..100).map(|i| format!("[[param]]\nid = \"p{i}\"\n")).collect();
    let scene = Scene::with(&(example().split("[[param]]").next().unwrap().to_string() + &many));
    let said = scene.run(&["check"]);
    assert!((said.out + &said.err).lines().count() <= 60);
    assert!(said.err.contains("全部は build/log/check.txt"));
    let full = scene.text("build/log/check.txt");
    assert_eq!(full.lines().filter(|line| line.starts_with("volund.toml:")).count(), 500);
    assert_eq!(scene.json(&["check"], 2).at("problems").list().len(), 500);
    fs::remove_dir_all(scene.path("build")).unwrap();
    scene.put("build", ""); // フォルダのはずの所に、ファイルがある
    assert!(scene.run(&["check"]).err.contains("に書けない"));
}

/// 「| head」のように、読む側が先に閉じても、エラーを出さない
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
    assert_eq!((done.status.code(), err.lines().count(), err.contains("書き出せない")), (Some(1), 1, true), "{err}");
}

#[test]
fn explains_every_check() {
    let chapter = between(SPEC, "\n## 15. ", "\n## 16. ");
    let is_code = |word: &str| word.len() == 3 && word.starts_with(|c| "CSPRUF".contains(c)) && word[1..].parse::<u8>().is_ok();
    let codes: Vec<&str> = chapter.lines().filter_map(|line| line.strip_prefix("| ")?.split(' ').next()).filter(|word| is_code(word)).collect();
    assert_eq!(codes.len(), 48);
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

/// 直し方の例に書いてあるコマンドが、本当にある
#[test]
fn advice_names_real_commands() {
    let scene = Scene::with(&replaced(example(), "id      = \"drive\"", "id = \"Drive Amount\""));
    let said = finish(&mut scene.volund(&["check"]));
    assert!(said.err.contains("id = \"drive_amount\" のように書く"), "{}", said.err);
}
