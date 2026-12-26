//! volund docs: looks things up in the guides inside the tool, by chapter or by word (docs/spec.md 17.1)

use crate::scene::{Scene, between};
use crate::{has_japanese, json, only, summary, text, texts, value::Value};

/// Name, Japanese, English
const BOOKS: [(&str, &str, &str); 6] = [
    ("guide", include_str!("../docs/ja/ai.md"), include_str!("../docs/ai.md")),
    ("parts", include_str!("../docs/ja/parts.md"), include_str!("../docs/parts.md")),
    ("window", include_str!("../docs/ja/window.md"), include_str!("../docs/window.md")),
    ("looks", include_str!("../docs/ja/looks.md"), include_str!("../docs/looks.md")),
    ("blueprint", include_str!("../docs/ja/blueprint.md"), include_str!("../docs/blueprint.md")),
    ("spec", include_str!("../docs/ja/spec.md"), include_str!("../docs/spec.md")),
];

/// The headings with a number, leaving out lines in examples that start with "#": level, number, title
fn headings(book: &str) -> Vec<(usize, &str, &str)> {
    let mut inside = false;
    let mut found = Vec::new();
    for line in book.lines() {
        inside ^= line.starts_with("```");
        let Some((marks, rest)) = line.split_once(' ').filter(|one| !inside && matches!(one.0, "##" | "###")) else { continue };
        if let Some((number, title)) = rest.split_once(' ').filter(|one| one.0.starts_with(|c: char| c.is_ascii_digit())) {
            found.push((marks.len(), number.trim_end_matches('.'), title));
        }
    }
    found
}
fn docs(scene: &Scene, words: &[&str], lang: &str) -> String {
    let said = scene.run(&[&["docs"], words, &["--lang", lang]].concat());
    assert_eq!((said.code, &*said.err), (Some(0), ""), "{words:?}");
    said.out
}
fn data(scene: &Scene, words: &[&str], lang: &str) -> Value {
    json::read(&docs(scene, &[words, &["--json"]].concat(), lang)).unwrap().at("docs").clone()
}

/// The list has every chapter of all 5 books. It begins with what to read first
#[test]
fn the_list() {
    let scene = Scene::new();
    for (lang, first) in [("ja", "volund docs guide --lang ja"), ("en", "volund docs guide")] {
        let out = docs(&scene, &[], lang);
        assert!(out.lines().take(3).any(|line| line.trim() == first), "{out}");
        assert_eq!(has_japanese(&out), lang == "ja", "{out}");
        assert!(out.lines().all(|line| line.chars().count() <= 100), "{out}");
        let listed = data(&scene, &[], lang);
        for ((name, ja, en), book) in BOOKS.iter().zip(listed.at("books").list()) {
            let source = if lang == "ja" { ja } else { en };
            assert_eq!((text(book, "name"), text(book, "title")), (*name, source.lines().next().unwrap().trim_start_matches("# ")));
            let ids: Vec<_> = headings(source).iter().map(|one| format!("{name} {}", one.1)).collect();
            assert_eq!(texts(book.at("chapters").list(), "id"), ids);
            assert!(headings(source).iter().all(|(_, number, title)| out.lines().any(|line| line.trim() == format!("{number:<5} {title}"))), "{out}");
        }
    }
}

/// Looking up a whole book gives the document, not one character different. It is not cut, even beyond 60 lines
#[test]
fn whole_books() {
    let scene = Scene::new();
    for (name, ja, en) in BOOKS {
        for (lang, source) in [("ja", ja), ("en", en)] {
            assert_eq!(docs(&scene, &[name], lang).trim_end(), source.trim_end(), "{name} {lang}");
        }
    }
    assert!(scene.files("").is_empty(), "something was written to the folder");
}

/// Looking up a chapter gives everything from its heading up to the next heading of the same level
#[test]
fn chapters() {
    let scene = Scene::new();
    for (name, ja, en) in BOOKS {
        let marks = headings(ja);
        assert!(marks.len() >= if name == "looks" { 1 } else { 9 });
        for (lang, source) in [("ja", ja), ("en", en)] {
            // the tool is fast, but starting it for 96 chapters takes long, so in English only some of them are looked at
            for (i, (level, number, title)) in headings(source).into_iter().enumerate().filter(|(i, _)| lang == "ja" || i % 5 == 0) {
                let start = source.find(&format!("\n{} {}", "#".repeat(level), if level == 2 { format!("{number}. {title}") } else { format!("{number} {title}") })).unwrap();
                let end = marks[i + 1..].iter().find(|one| one.0 <= level).map_or(source.len(), |next| {
                    let title = headings(source).into_iter().find(|one| one.1 == next.1).unwrap();
                    source.find(&format!("\n{} {}{} {}", "#".repeat(title.0), title.1, if title.0 == 2 { "." } else { "" }, title.2)).unwrap()
                });
                assert_eq!(docs(&scene, &[name, number], lang).trim_end(), source[start + 1..end].trim_end(), "{name} {number}");
            }
        }
    }
    let one = data(&scene, &["spec", "5.5"], "ja");
    assert_eq!((text(&one, "id"), text(&one, "title")), ("spec 5.5", "ボタン（`[[action]]`）"));
    assert!(text(&one, "text").starts_with("### 5.5 ") && !text(&one, "text").contains("\n## 6"));
    assert_eq!(docs(&scene, &["spec", "5.5."], "ja"), docs(&scene, &["spec", "5.5"], "ja"));
}

/// For every item of the settings and every check code, the line that describes it comes first
#[test]
fn settings_and_checks_come_first() {
    let scene = Scene::new();
    let spec = BOOKS.iter().find(|book| book.0 == "spec").unwrap().1;
    let settings = between(spec, "\n### 3.2 ", "\n### 3.3 ").lines().filter_map(|line| line.strip_prefix("| `")?.split('`').next());
    let checks = between(spec, "\n## 15. ", "\n### 測り方").lines().filter_map(|line| line.strip_prefix("| ")?.split(' ').next()).filter(|word| word.len() == 3 && word.is_ascii() && word.ends_with(|c: char| c.is_ascii_digit()));
    let words: Vec<_> = settings.map(|word| (word, &["guide 2", "guide 2.1", "guide 2.2", "spec 3.2"][..])).chain(checks.map(|word| (word, &["spec 15"][..]))).collect();
    assert!(words.len() > 90, "{}", words.len());
    for (word, ids) in words {
        let found = data(&scene, &[word], "ja");
        let first = &found.at("found").list()[0];
        assert!(ids.contains(&text(first, "id")), "{word} {}", text(first, "id"));
        assert!(text(first, "text").lines().any(|line| line.starts_with(&format!("| `{word}`")) || line.starts_with(&format!("| {word} "))), "{word}\n{}", text(first, "text"));
    }
}

/// Matched as whole words. With several words, only places that have them all. One book can be chosen. Case and full or half width do not matter
#[test]
fn searching() {
    let scene = Scene::new();
    let out = docs(&scene, &["hold"], "ja");
    assert!(out.contains("volund docs spec 3.2") && out.contains("`action.hold`"), "{out}");
    assert!(!out.lines().any(|line| line.contains("threshold") && !line.replace("threshold", "").contains("hold")), "{out}");
    let found = data(&scene, &["hold"], "ja");
    let ids = texts(found.at("found").list(), "id");
    assert_eq!((ids.len() as f64).min(8.0), found.at("count").number().unwrap().min(8.0));
    assert!(out.contains(summary(&json::read(&docs(&scene, &["hold", "--json"], "ja")).unwrap())));
    // a table comes with its heading row
    let first = text(&found.at("found").list()[0], "text");
    assert!(first.starts_with("| 項目 |") && first.lines().nth(1).unwrap().starts_with("| ---"), "{first}");
    // all of the words
    for one in data(&scene, &["latency", "prepare"], "en").at("found").list() {
        let text = text(one, "text").to_lowercase();
        assert!(text.contains("latency") && text.contains("prepare"), "{text}");
    }
    assert!(texts(data(&scene, &["parts", "tail"], "ja").at("found").list(), "id").iter().all(|id| id.starts_with("parts ")));
    for (a, b) in [("cx.pressed", "CX.PRESSED"), ("S01", "Ｓ０１"), ("残響", "残響")] {
        assert_eq!(data(&scene, &[a], "ja").at("found"), data(&scene, &[b], "ja").at("found"));
    }
    // from a long example, only the part around the word is printed
    let widest = data(&scene, &["the"], "en");
    assert!(widest.at("found").list().len() == 8 && widest.at("count").number().unwrap() > 8.0);
    assert!(docs(&scene, &["the"], "en").lines().last().unwrap().contains("more"));
}

/// If there is nothing, exit code 2. A similar spelling is suggested
#[test]
fn nothing_found() {
    let scene = Scene::new();
    for (words, said) in [(&["latncy"][..], "latency"), (&["zzzz"], "volund docs"), (&["spec", "99"], "volund docs"), (&["spec", "5.9"], "spec 5")] {
        let data = scene.json(&[&["docs"], words].concat(), 2);
        assert!(text(only(&data), "fix").contains(said), "{words:?} {}", data.pretty());
    }
}

/// Every example of volund docs in the documents and templates can be looked up
#[test]
fn every_example_works() {
    let scene = Scene::new();
    let pages = [
        BOOKS[0].1, BOOKS[0].2, BOOKS[1].1, BOOKS[1].2, BOOKS[2].1, BOOKS[2].2, BOOKS[3].1, BOOKS[3].2,
        include_str!("../tool/template/ja/AGENTS.md"), include_str!("../tool/template/AGENTS.md"), include_str!("../tool/template/volund.toml"),
    ];
    let mut seen = Vec::new();
    for page in pages {
        for rest in page.split("volund docs").skip(1) {
            let words = rest.split(['`', '\n', '|', '}', '（']).next().unwrap().trim();
            if !words.contains('[') && !seen.contains(&words) {
                seen.push(words);
                docs(&scene, &words.split(' ').filter(|word| !word.is_empty() && !["--lang", "ja"].contains(word)).collect::<Vec<_>>(), if words.contains("--lang ja") { "ja" } else { "en" });
            }
        }
    }
    assert!(seen.len() >= 8, "{seen:?}");
}
