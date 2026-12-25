//! AI 用の説明書（docs/ai.md）が、今の道具と合っているか（docs/spec.md 17.1）。載せた例と examples/ の見本を、説明書の手順のとおりに作って検査する

use crate::new::kinds;
use crate::scene::{SPEC, Scene, between, chapter, ticked};
use crate::temper::{UNCOUNTED, has_validator};
use crate::{json, text, texts};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

type Codes = BTreeSet<String>;

/// 8 章に書いてある、まだ動かない検査の番号
fn later() -> Codes {
    let all: Codes = between(SPEC, "\n## 15. ", "\n## 16. ").split('|').map(str::trim).filter(|word| is_code(word)).map(str::to_string).collect();
    let mut found = Codes::new();
    for part in between(chapter(8), "検査の ", "。").split('・') {
        let (first, last) = part.split_once('〜').unwrap_or((part, part));
        let kind = part.strip_suffix(" の全部");
        let named = all.iter().filter(|code| kind.map_or((first..=last).contains(&&***code), |kind| code.starts_with(kind)));
        let before = found.len();
        found.extend(named.cloned());
        assert!(found.len() > before, "{part}");
    }
    found
}
fn is_code(word: &str) -> bool {
    word.len() == 3 && word.starts_with(|c: char| c.is_ascii_uppercase()) && word[1..].bytes().all(|c| c.is_ascii_digit())
}

#[test]
fn the_length() {
    assert!(include_str!("../docs/ai.md").lines().count() <= 300);
    assert!((1..=8).all(|n| chapter(n).starts_with(&format!("{n}. ")))); // ほかの試験は、章の番号で探す
}

/// 動くコマンドは 1 章に、まだのものは 8 章にある
#[test]
fn every_command() {
    let scene = Scene::new();
    let help = scene.run(&["--help"]).out;
    let names: Vec<_> = between(&help, "コマンド:\n", "\n\n").lines().map(|line| line.split_whitespace().next().unwrap()).collect();
    let (made, planned): (Vec<_>, Vec<_>) = names.into_iter().partition(|name| scene.run(&[name, "--help"]).code == Some(0));
    let mut first: Vec<_> = ticked(1).iter().flat_map(|text| text.split(' ')).collect();
    first.extend(between(chapter(1), "```bash\n", "```").split_whitespace());
    assert!(made.iter().all(|name| first.contains(name)), "{made:?}");
    assert_eq!(ticked(8).into_iter().filter(|name| planned.contains(name) || made.contains(name)).collect::<Vec<_>>(), planned);
}

/// 6 章で名前を出した検査は、もう動く
#[test]
fn named_checks() {
    let later = later();
    let named = chapter(6).split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| is_code(word));
    assert_eq!(named.filter(|code| later.contains(*code)).collect::<Vec<_>>(), [""; 0]);
}

#[test]
fn exit_codes() {
    let line = between(chapter(1), "- 終了コード：", "\n");
    let shown = line.split('、').map(|one| one.split(' ').next().unwrap());
    let table = between(SPEC, "| 終了コード | 意味 |\n| --- | --- |\n", "\n\n").lines().map(|row| row.split('|').nth(1).unwrap().trim());
    assert_eq!(shown.collect::<Vec<_>>(), table.collect::<Vec<_>>());
}

/// 1 章の手順で作って検査する。問題も、ゆるめた基準もないか。words は temper の指定、unread は、製品の作りのせいで読み取れない検査
fn make(product: &Scene, words: &[&str], unread: &[&str]) {
    let mut skipped = Codes::new();
    for words in [&["check"], &["forge"], &*[&["temper"], words].concat()] {
        let data = product.json(words, 0);
        assert_eq!((data.at("problems").list().len(), data.at("relaxed").list().len()), (0, 0), "{}", data.pretty());
        skipped = texts(data.at("skipped").list(), "code").into_iter().map(str::to_string).collect();
    }
    let mut expected = later();
    expected.extend(["C04", "C05"].map(str::to_string)); // 製品が 1 つだけなので、比べる相手がない。AAX の SDK もない
    expected.extend([("clap", "F01"), ("vst3", "F02")].into_iter().filter(|one| !has_validator(one.0)).map(|one| one.1.to_string()));
    expected.extend(UNCOUNTED.iter().chain(unread).map(|code| code.to_string()));
    if !product.text("volund.toml").contains("[[action]]") {
        expected.insert("S19".to_string()); // ボタンがない
    }
    if words.is_empty() {
        expected.extend(["S14", "P04"].map(str::to_string)); // 作ったばかりで、前のバージョンがない
        assert_eq!(skipped, expected);
    } else {
        assert!(skipped.is_subset(&expected), "{skipped:?}");
    }
}

/// 5 章の例
#[test]
fn the_example() {
    a_new_product(between(chapter(1), "volund new ", " "), chapter(5), &[]);
}
/// 音の部品の説明書の例
#[test]
fn every_kind_of_product() {
    let kinds = kinds();
    let next = AtomicUsize::new(1); // 0 番目の drive は、examples/ の First Blade と同じ
    let work = || {
        while let Some(kind) = kinds.get(next.fetch_add(1, Ordering::Relaxed)) {
            let parent = Scene::new();
            parent.json(&["new", "worn-blade", "--template", kind], 0);
            let mut unread = vec!["S03", "S14", "P04"]; // 広がる音からは、遅延を読み取れない。前のバージョンもない
            if *kind == "synth" {
                unread.push("S16"); // 音符を受け取る製品は、記憶を使わない
            }
            make(&Scene { root: parent.path("worn-blade") }, &["--quick"], &unread);
        }
    };
    thread::scope(|all| (0..3).for_each(|_| drop(all.spawn(work))));
}
#[test]
fn the_example_with_parts() {
    a_new_product(between(PARTS, "volund new ", "`"), PARTS, &["S03"]); // こだまだけを返すので、遅延を読み取れない
}
/// `volund new` で作って、説明書に載せた 2 つのファイルを上書きする
fn a_new_product(name: &str, from: &str, unread: &[&str]) {
    let parent = Scene::new();
    parent.json(&["new", name], 0);
    let product = Scene { root: parent.path(name) };
    assert_eq!(product.files("src"), ["lib.rs"]);
    let [settings, source] = ["toml", "rust"].map(|kind| between(from, &format!("```{kind}\n"), "```"));
    let made = product.text("volund.toml");
    assert!(settings.contains(made.lines().find(|line| line.starts_with("id ")).unwrap())); // 説明書のとおりに作った名前と合う
    product.put("volund.toml", settings);
    product.put("src/lib.rs", source);
    make(&product, &[], unread);
}

const PARTS: &str = include_str!("../docs/parts.md");

/// 音の部品と、その公開の関数が、全部説明書にある
#[test]
fn every_part() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/dsp");
    let entry = fs::read_to_string(folder.join("mod.rs")).unwrap();
    let words: BTreeSet<_> = PARTS.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').collect();
    let mut missing = Vec::new();
    for line in entry.lines().filter_map(|line| line.strip_prefix("pub use ")) {
        let (file, names) = line.trim_end_matches(';').split_once("::").unwrap();
        missing.extend(names.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').filter(|name| !name.is_empty()).map(str::to_string));
        let source = fs::read_to_string(folder.join(file).with_extension("rs")).unwrap();
        missing.extend(source.lines().filter_map(|line| line.trim_start().strip_prefix("pub fn ")).map(|rest| rest.split(['(', '<']).next().unwrap().to_string()));
    }
    assert!(missing.len() > 100, "{missing:?}");
    missing.retain(|name| !words.contains(name.as_str()));
    assert_eq!(missing, Vec::<String>::new());
}

fn an_example(name: &str) {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples").join(name);
    let product = Scene::new();
    for file in ["Cargo.toml", "Cargo.lock", "volund.toml", "volund.lock", "src/lib.rs", "tests/states/0.1.0.toml"] {
        product.put(file, fs::read(from.join(file)).unwrap());
    }
    make(&product, &["--quick"], &[]);
    assert_eq!(product.text("volund.lock"), fs::read_to_string(from.join("volund.lock")).unwrap()); // 番号の記録が古くない
    // VOLUND を直しても、製品の音は 1 ビットも変わらない
    let report = json::read(&product.text("build/temper/report.json")).unwrap();
    let sounds: Vec<_> = report.at("results").list().iter().filter(|one| text(one, "code") == "S14").map(|one| text(one, "measured")).collect();
    assert_eq!(sounds, ["4 曲。1 ビットも違わない"; 2]);
}
#[test]
fn first_blade() {
    an_example("first-blade");
}
#[test]
fn plain_gain() {
    an_example("plain-gain");
}
