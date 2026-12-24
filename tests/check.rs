//! volund check（docs/spec.md 15 章の C、4 章の --break）

use crate::scene::{SPEC, Scene, between, changed, example, replaced};
use crate::{errors, finish, only, places, summary, text, texts, told};
use std::fs;

const KEY: &str = concat!("-----BEGIN ", "PRIVATE KEY-----\n");

/// AAX を作らないので、C05 は飛ばす
fn free() -> String {
    changed(", \"aax\"", "")
}
fn second() -> String {
    replaced(&changed("com.example.first-blade", "com.example.second-blade"), "First Blade", "Second Blade")
}

#[test]
fn the_example() {
    let scene = Scene::with(example());
    let data = scene.json(&["check"], 0);
    assert_eq!(summary(&data), "7 項目中 6 合格、0 不合格、1 未実施");
    assert_eq!(texts(data.at("skipped").list(), "code"), ["C04"]);
    assert_eq!(summary(&scene.json(&["check", "--lang", "en"], 0)), "7 checks: 6 passed, 0 failed, 1 skipped");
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
    assert_eq!(summary(&data), "7 項目中 4 合格、1 不合格、2 未実施");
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
    assert_eq!(places(&found), ["C06 .env", "C06 notes.txt", "C06 sdk/aax-sdk-2-9-0/Interfaces/a.txt"]); // 種類ごとに 1 つ
    let kinds: Vec<_> = found.iter().map(|problem| text(problem, "title").split("が、").next().unwrap()).collect();
    assert_eq!(kinds, ["鍵や秘密の設定", "秘密鍵", "AAX の SDK"]);
}

/// git の中では、コミットされうるものだけを見る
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
    std::os::unix::fs::symlink("/proc/self/mem", scene.path("locked.txt")).unwrap(); // だれが読んでも失敗するファイル
    let data = scene.json(&["check"], 0);
    let found: Vec<_> = data.at("problems").list().iter().filter(|problem| text(problem, "code") == "C06").collect();
    assert_eq!((places(&found), text(found[0], "severity")), (vec!["C06 locked.txt".to_string()], "warning"));
}

// ---- C03 と git ----

/// リポジトリの外なら、git がなくても困らない
#[test]
fn without_git() {
    let scene = Scene::with(&free());
    let data = told(scene.volund(&["check", "--json"]).env("PATH", &scene.root), 0);
    assert!(!texts(data.at("problems").list(), "code").contains(&"C03"));
    assert!(scene.path("volund.lock").exists());
}

/// リポジトリの中なのに git が使えないときは、比べていないことを言う
#[test]
fn git_that_does_not_work() {
    let scene = Scene::with(&free());
    scene.git(&["init", "-q"]);
    let other = "GIT_TEST_ASSUME_DIFFERENT_OWNER"; // コンテナの中では、フォルダの持ち主が違うことが多い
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
    scene.json(&["check"], 0); // どちらも書き換えている途中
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

/// 「製品」フォルダに、製品をいくつか置く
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
    assert_eq!((places(&errors(&data)), summary(&data)), (vec!["C04 c/volund.toml".to_string()], "製品 3 個中 2 個合格"));

    scene.put("製品/b/sdk/aax-sdk/x.h", "");
    scene.put("製品/b/key.p8", "");
    let data = scene.json(&ALL, 1);
    assert_eq!(places(&errors(&data)), ["C06 b/key.p8", "C06 b/sdk/aax-sdk/x.h", "C04 c/volund.toml"]);
    assert_eq!(summary(&data), "製品 3 個中 1 個合格");
}

/// フォルダごと写して作った製品は、番号が全部重なる。もとの 1 つだけを言う
#[test]
fn a_copied_product() {
    let scene = products(&[("a", &free()), ("b", &free()), ("broken", "[plugin]\n")]);
    let data = scene.json(&ALL, 1);
    assert_eq!(texts(data.at("skipped").list(), "code"), ["C05"]); // 同じ理由は 1 つにまとめる
    assert_eq!(clashes(&data), ["plugin.id が、a と同じ：com.example.first-blade", "plugin.name が、a と同じ：first blade"]);
    assert_eq!(summary(&data), "製品 3 個中 1 個合格");
    assert!(places(&errors(&data)).contains(&"C01 broken/volund.toml".to_string()));
}

/// 番号の記録だけを写すと、id が違っても番号が重なる
#[test]
fn a_copied_record() {
    let scene = products(&[("a", example()), ("b", &second())]);
    let record = format!("format = 1{}", between(SPEC, "```toml\nformat = 1", "```"));
    let record: String = record.split_inclusive('\n').filter(|line| !line.starts_with("plugin ")).collect(); // どの製品の記録かを書いていないもの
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
    assert_eq!(summary(&scene.json(&ALL, 0)), "製品 2 個中 2 個合格");
}

#[test]
fn no_products() {
    let scene = Scene::new();
    for words in [&["check", "--all", "."][..], &["check", "--all", "ない"], &["check", "--all", ".", "--break"]] {
        scene.json(words, 2);
    }
}

// ---- --break は、端末の前の人だけ ----

/// 番号の意味を変えて、まだ認めていない製品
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
    assert!(summary(&scene.json(&["check", "--break"], 5)).contains("人が端末で"));
    let said = scene.run(&["check", "--break", "--quiet"]);
    assert_eq!((said.code, &*said.out, said.err.contains("人が端末で")), (Some(5), "", true));
    scene.json(&["check"], 1); // 言われないかぎり、認めない
    assert_eq!(scene.text("volund.lock"), record);
}

#[cfg(target_os = "linux")]
mod terminal {
    use super::*;
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};

    /// line を、端末につないだシェルで動かす。端末は script（util-linux）が作る
    fn shell(scene: &Scene, line: &str) -> Command {
        let mut command = scene.command("script");
        command.env("VOLUND", env!("CARGO_BIN_EXE_volund")).env("SHELL", "/bin/sh").args(["-qefc", line, "/dev/null"]);
        command
    }

    /// 聞かれたら act をして、answer を打つ。戻り値は、終了コード、端末に出た文、標準出力
    fn answer(scene: &Scene, words: &str, answer: &str, act: impl FnOnce()) -> (Option<i32>, String, String) {
        let line = format!("echo $$ > pid.txt; exec \"$VOLUND\" check --break {words} > out.txt");
        let mut child = shell(scene, &line).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (mut keys, mut shown, mut screen, mut act) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), Vec::new(), Some(act));
        let mut more = [0; 4096];
        while let Ok(count @ 1..) = shown.read(&mut more) {
            screen.extend(&more[..count]);
            if String::from_utf8_lossy(&screen).contains("打ち込む：")
                && let Some(act) = act.take()
            {
                act();
                keys.write_all(answer.as_bytes()).unwrap();
            }
        }
        let code = child.wait().unwrap().code();
        let out = scene.text("out.txt");
        fs::remove_file(scene.path("out.txt")).unwrap();
        fs::remove_file(scene.path("pid.txt")).unwrap();
        (code, String::from_utf8(screen).unwrap(), out)
    }

    /// 打ち込む側と、聞く文が出る側。片方だけが端末でも、人が見ているとは限らない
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
        let (code, screen, _) = answer(&scene, "", "First\n", || {});
        assert_eq!((code, screen.contains("max = 36.0")), (Some(5), true));
        assert_eq!(scene.text("volund.lock"), record);

        let (code, screen, _) = answer(&scene, "", "First Blade\n", || scene.edit("max = 36.0", "max = 48.0"));
        assert_eq!((code, screen.contains("聞いている間に設定が変わった")), (Some(5), true)); // 見せていない変更は認めない
        assert_eq!(scene.text("volund.lock"), record);
        scene.edit("max = 48.0", "max = 36.0");

        let stop = || assert!(Command::new("kill").arg(scene.text("pid.txt").trim()).status().unwrap().success());
        for (code, _, out) in [answer(&scene, "--json", "\u{3}", || {}), answer(&scene, "--json", "", stop)] {
            let data = crate::json::read(&out).unwrap(); // Ctrl+C と、外からの停止
            assert_eq!((code, summary(&data), data.at("problems").list().len()), (Some(130), "途中で止めた", 0));
            assert_eq!(scene.text("volund.lock"), record);
        }

        let (code, _, out) = answer(&scene, "", "First Blade\n", || {});
        assert_eq!((code, &*out), (Some(0), "7 項目中 5 合格、0 不合格、2 未実施\n"));
        assert!(scene.text("volund.lock").contains("max   = 36.0"));
        scene.json(&["check"], 0);

        let never = || panic!("聞かないはず");
        assert_eq!(answer(&scene, "", "", never).0, Some(0)); // 壊す変更がなければ、聞かずに通る
        scene.edit("\"0.1.0\"", "\"1\"");
        assert_eq!(answer(&scene, "", "", never).0, Some(2)); // 設定の誤りは、認めても通らない
    }

    /// 認めたあとは、コミットするまで check が止める
    #[test]
    fn accepted_with_git() {
        let scene = Scene::with(&free());
        scene.git(&["init", "-q"]);
        scene.json(&["check"], 0);
        scene.commit();
        scene.edit("max     = 24.0", "max = 36.0");
        scene.json(&["check"], 1);
        let (code, screen, _) = answer(&scene, "", "First Blade\n", || {});
        assert_eq!((code, screen.contains("volund.toml と一緒にコミットする")), (Some(0), true));
        let data = scene.json(&["check"], 1);
        assert!(text(errors(&data)[0], "fix").contains("認めたものなら、コミットする"));
        scene.git(&["commit", "-q", "-a", "-m", "test"]);
        scene.json(&["check"], 0);
    }
}

/// 読む人のために、直し方がいつも付く
#[test]
fn a_missing_file() {
    let scene = Scene::new();
    assert!(text(only(&scene.json(&["check"], 2)), "fix").contains("volund new"));
    fs::create_dir(scene.path("volund.toml")).unwrap();
    let data = scene.json(&["check"], 2);
    assert_eq!((text(only(&data), "code"), text(only(&data), "title")), ("C01", "volund.toml を読めない"));
    assert_eq!(finish(&mut scene.volund(&["check", "--quiet"])).code, Some(2));
}
