//! AI 用の説明書（docs/ai.md）が、今の道具と合っているか（docs/spec.md 17.1）。載せた例と examples/ の見本を、説明書の手順のとおりに作って検査する

use crate::scene::{SPEC, Scene, between, chapter, ticked};
use crate::temper::{UNCOUNTED, has_validator};
use crate::{json, text, texts};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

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

/// 1 章の手順で作って検査する。問題も、ゆるめた基準もないか。words は temper の指定
fn make(product: &Scene, words: &[&str]) {
    let mut skipped = Codes::new();
    for words in [&["check"], &["forge"], &*[&["temper"], words].concat()] {
        let data = product.json(words, 0);
        assert_eq!((data.at("problems").list().len(), data.at("relaxed").list().len()), (0, 0), "{}", data.pretty());
        skipped = texts(data.at("skipped").list(), "code").into_iter().map(str::to_string).collect();
    }
    let mut expected = later();
    expected.extend(["C04", "C05"].map(str::to_string)); // 製品が 1 つだけなので、比べる相手がない。AAX の SDK もない
    expected.extend([("clap", "F01"), ("vst3", "F02")].into_iter().filter(|one| !has_validator(one.0)).map(|one| one.1.to_string()));
    expected.extend(UNCOUNTED.iter().map(|code| code.to_string()));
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
    let parent = Scene::new();
    let name = between(chapter(1), "volund new ", " ");
    parent.json(&["new", name], 0);
    let product = Scene { root: parent.path(name) };
    assert_eq!(product.files("src"), ["lib.rs"]);
    let [settings, source] = ["toml", "rust"].map(|kind| between(chapter(5), &format!("```{kind}\n"), "```"));
    let made = product.text("volund.toml");
    assert!(settings.contains(made.lines().find(|line| line.starts_with("id ")).unwrap())); // 説明書のとおりに作った名前と合う
    product.put("volund.toml", settings);
    product.put("src/lib.rs", source);
    make(&product, &[]);
}

fn an_example(name: &str) {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples").join(name);
    let product = Scene::new();
    for file in ["Cargo.toml", "Cargo.lock", "volund.toml", "volund.lock", "src/lib.rs", "tests/states/0.1.0.toml"] {
        product.put(file, fs::read(from.join(file)).unwrap());
    }
    make(&product, &["--quick"]);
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
