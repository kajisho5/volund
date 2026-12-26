//! Are the English documents in step with the Japanese ones? Compares headings, lists, tables and code examples line by line from the top

use crate::has_japanese;
use crate::scene::{Scene, between};
use std::fs;
use std::path::Path;

const PAIRS: [(&str, &str, &str, &str); 10] = [
    ("docs/ja/ai.md", include_str!("../docs/ja/ai.md"), "docs/ai.md", include_str!("../docs/ai.md")),
    ("docs/ja/spec.md", include_str!("../docs/ja/spec.md"), "docs/spec.md", include_str!("../docs/spec.md")),
    ("docs/ja/parts.md", include_str!("../docs/ja/parts.md"), "docs/parts.md", include_str!("../docs/parts.md")),
    ("docs/ja/window.md", include_str!("../docs/ja/window.md"), "docs/window.md", include_str!("../docs/window.md")),
    ("docs/ja/looks.md", include_str!("../docs/ja/looks.md"), "docs/looks.md", include_str!("../docs/looks.md")),
    ("docs/ja/design.md", include_str!("../docs/ja/design.md"), "docs/design.md", include_str!("../docs/design.md")),
    ("AGENTS.ja.md", include_str!("../AGENTS.ja.md"), "AGENTS.md", include_str!("../AGENTS.md")),
    ("CONTRIBUTING.ja.md", include_str!("../CONTRIBUTING.ja.md"), "CONTRIBUTING.md", include_str!("../CONTRIBUTING.md")),
    ("CHANGELOG.ja.md", include_str!("../CHANGELOG.ja.md"), "CHANGELOG.md", include_str!("../CHANGELOG.md")),
    ("docs/ja/blueprint.md", include_str!("../docs/ja/blueprint.md"), "docs/blueprint.md", include_str!("../docs/blueprint.md")),
];
const README: (&str, &str) = (include_str!("../README.ja.md"), include_str!("../README.md"));

/// The line number, the kind if inside a code example (such as rust), and the contents
type Line<'a> = (usize, Option<&'a str>, &'a str);

fn lines(text: &str) -> Vec<Line<'_>> {
    let mut code = None;
    let mut one = |(n, line)| {
        let fence = str::strip_prefix(line, "```");
        let now = if fence.is_some() { None } else { code };
        if let Some(kind) = fence {
            code = if code.is_none() { Some(kind) } else { None };
        }
        (n + 1, now, line)
    };
    text.lines().enumerate().map(&mut one).collect()
}

/// The words between `. Their order changes in translation
fn ticked(text: &str) -> Vec<&str> {
    let mut words: Vec<_> = text.split('`').skip(1).step_by(2).filter(|word| !word.contains('<')).collect();
    words.sort_unstable();
    words
}
fn cells(line: &str) -> Vec<String> {
    line.replace("\\|", "\0").trim_matches('|').split('|').map(|cell| cell.trim().to_string()).collect()
}
fn is_table(line: &str) -> bool {
    line.starts_with('|')
}
/// The start of a line, which translation does not change: level and number of a heading, indent and mark of a list item, a quote, the fence of a code example
fn mark(line: &str) -> String {
    let body = line.trim_start();
    let first = body.split(' ').next().unwrap_or_default();
    let number = |word: &str| word.starts_with(|c: char| c.is_ascii_digit()) && word.ends_with(|c: char| c.is_ascii_digit() || c == '.');
    if first.starts_with('#') {
        let second = body.split(' ').nth(1).filter(|word| number(word)).unwrap_or_default();
        return format!("{first} {second}");
    }
    let is_item = first == "-" || number(first) && first.ends_with('.');
    let indent = " ".repeat(line.len() - body.len());
    if is_item { indent + first } else if matches!(first, ">" | "") || first.starts_with("```") { first.to_string() } else { "文".to_string() }
}

/// One row of a table. The number of columns, and the columns with only ASCII, are the same. In the first column, the words between ` are the same too
fn same_row(ja: &str, en: &str) -> bool {
    let (ja, en) = (cells(ja), cells(en));
    let same = |(ja, en): (&String, &String)| !ja.is_ascii() || ja == en;
    ja.len() == en.len() && ja.iter().zip(&en).all(same) && ticked(&ja[0]) == ticked(&en[0])
}

/// One line of code. Comments and Japanese strings are not compared. The steps on the Japanese side may have --lang ja
fn same_code(kind: &str, ja: &str, en: &str) -> bool {
    if kind == "text" {
        let name = |line: &str| line.split("  ").find(|word| !word.is_empty()).map(str::to_string); // descriptions written after a gap are not compared
        return name(ja) == name(en);
    }
    let comment = match kind {
        "rust" | "js" => "//",
        "toml" | "bash" => "#",
        "c" => "/*",
        _ => "\0",
    };
    let parts = |line: &str| {
        let mut found = Vec::new();
        for (i, part) in line.split('"').enumerate() {
            let (code, rest) = part.split_once(comment).filter(|_| i % 2 == 0).map_or((part, None), |(code, rest)| (code, Some(rest)));
            found.push(code.trim_end().to_string());
            if rest.is_some() {
                break;
            }
        }
        found
    };
    let ja = if kind == "bash" { ja.replace(" --lang ja", "") } else { ja.to_string() };
    let (ja, en) = (parts(&ja), parts(en));
    let same = |(i, (ja, en)): (usize, (&String, &String))| ja == en || i % 2 == 1 && has_japanese(ja);
    ja.len() == en.len() && ja.iter().zip(&en).enumerate().all(same)
}

fn same(ja: Line, en: Line) -> bool {
    match (ja.1, en.1) {
        (Some(kind), Some(other)) => kind == other && same_code(kind, ja.2, en.2),
        (None, None) if is_table(ja.2) && is_table(en.2) => same_row(ja.2, en.2),
        (None, None) => is_table(ja.2) == is_table(en.2) && mark(ja.2) == mark(en.2),
        _ => false,
    }
}
fn compare(names: (&str, &str), ja: &[Line], en: &[Line]) {
    for (ja, en) in ja.iter().zip(en) {
        assert!(same(*ja, *en), "\n{}:{} {}\n{}:{} {}", names.0, ja.0, ja.2, names.1, en.0, en.2);
    }
    assert_eq!(ja.len(), en.len(), "the number of lines in {} and {}", names.0, names.1);
}

/// Do the Japanese and English files match line by line?
pub fn in_step(name: &str, ja: &str, en: &str) {
    let kind = match name.rsplit_once('.') {
        Some((_, "rs")) => Some("rust"),
        Some((_, "toml")) => Some("toml"),
        Some((_, "md")) => None,
        _ => Some("bash"),
    };
    let all = |text| lines(text).into_iter().map(|line| (line.0, line.1.or(kind), line.2)).collect::<Vec<_>>();
    compare((name, name), &all(ja), &all(en));
}

#[test]
fn the_documents() {
    for (ja_name, ja, en_name, en) in PAIRS {
        compare((ja_name, en_name), &lines(ja), &lines(en));
    }
}

/// The change log begins with the version in Cargo.toml, and the programs for people are built with the Rust the tests use
#[test]
fn the_release() {
    for (name, text) in [("CHANGELOG.md", PAIRS[8].3), ("CHANGELOG.ja.md", PAIRS[8].1)] {
        let first = text.lines().find_map(|line| line.strip_prefix("## ")).expect("no version");
        let rest = first.strip_prefix(env!("CARGO_PKG_VERSION")).unwrap_or_else(|| panic!("{name} begins with {first}"));
        assert!(rest.starts_with(": "), "{name} begins with {first}");
    }
    let rust = |text: &str| text.lines().find_map(|line| Some(line.trim().strip_prefix("RUST: ")?.split(' ').next()?.to_string())).expect("no RUST");
    assert_eq!(rust(include_str!("../.github/workflows/check.yml")), rust(include_str!("../.github/workflows/release.yml")));
}

/// The README may divide its sentences differently
#[test]
fn the_readme() {
    let [ja, en] = [README.0, README.1].map(|text| lines(text).into_iter().filter(|line| line.1.is_some() || !matches!(&*mark(line.2), "文" | "") || is_table(line.2)).collect::<Vec<_>>());
    compare(("README.ja.md", "README.md"), &ja, &en);
}

#[test]
fn no_japanese_left() {
    for (name, text) in PAIRS.map(|pair| (pair.2, pair.3)).into_iter().chain([("README.md", README.1)]) {
        let text = text.replace("[日本語](", "["); // the link to the translation
        let left: Vec<_> = lines(&text).into_iter().filter(|line| has_japanese(line.2)).collect();
        assert!(left.is_empty(), "{name} {left:?}");
    }
}

/// The examples put into English also keep the rules on names and the length of help texts
#[test]
fn the_examples() {
    for (_, _, name, text) in &PAIRS[..3] {
        let data = Scene::with(between(text, "```toml\n", "```")).json(&["check"], 0);
        assert_eq!(crate::errors(&data).len(), 0, "{name} {}", data.pretty());
    }
}

/// The comparison really finds differences
#[test]
fn differences_are_found() {
    let ja = "## 1. 章\n\n文。\n\n| 名前 | 値 |\n| --- | --- |\n| `a` を使う | 1 |\n\n- 項目\n\n```toml\nid = \"x\" # 目印\nhelp = \"説明\"\n```\n\n```bash\nvolund new a --lang ja # 作る\n```\n";
    let en = "## 1. Chapter\n\nText.\n\n| Name | Value |\n| --- | --- |\n| uses `a` | 1 |\n\n- item\n\n```toml\nid = \"x\" # a mark\nhelp = \"Help\"\n```\n\n```bash\nvolund new a # make\n```\n";
    let is_same = |en: &str| {
        let (ja, en) = (lines(ja), lines(en));
        ja.len() == en.len() && ja.iter().zip(&en).all(|(ja, en)| same(*ja, *en))
    };
    assert!(is_same(en));
    for (old, new) in [("## 1.", "## 2."), ("## 1.", "### 1."), ("| 1 |\n", "| 2 |\n"), ("`a`", "`b`"), ("| uses `a` | 1 |\n", ""), ("- item", "item"), ("\"x\"", "\"y\""), ("id =", "ids ="), ("```toml", "```rust"), ("new a", "new b"), ("new a #", "new a --quiet #"), ("Text.\n", "")] {
        assert!(!is_same(&crate::scene::replaced(en, old, new)), "{old} → {new}");
    }
}

/// The code and the comment of a line of Rust. A `//` in a string is not a comment
fn halves(line: &str) -> (&str, &str) {
    let (mut quoted, mut after_backslash) = (false, false);
    let bytes = line.as_bytes();
    for (i, byte) in bytes.iter().enumerate() {
        let is_escaped = after_backslash;
        after_backslash = *byte == b'\\' && !is_escaped;
        let is_char = i > 0 && bytes[i - 1] == b'\'' && bytes.get(i + 1) == Some(&b'\'');
        match byte {
            b'"' if !is_escaped && !(is_char && !quoted) => quoted = !quoted,
            b'/' if !quoted && bytes.get(i + 1) == Some(&b'/') => return line.split_at(i),
            _ => {}
        }
    }
    (line, "")
}
/// A comment, or the name of a function, that is not in English
fn is_untranslated(line: &str) -> bool {
    let (code, comment) = halves(line);
    let is_code = |before: &str| before.replace("\\\"", "").matches('"').count().is_multiple_of(2); // not in a string
    let name = code.split_once("fn ").filter(|(before, _)| is_code(before)).and_then(|(_, rest)| rest.split(['(', '<']).next()).unwrap_or_default();
    has_japanese(comment) || has_japanese(name)
}

#[test]
fn comments_and_names() {
    for (line, expected) in [
        ("let a = 1; // 数", true),
        ("fn 数() {", true),
        ("let a = \"fn 数() {\";", false),
        ("let a = \"数\"; // a number", false),
        ("let a = \"// 数\";", false),
        ("let a = \"\\\"\"; // 数", true),
        ("let a = '\"'; // 数", true),
        ("let a = '\\\\'; // 数", true),
        ("fn f(a: &str) { g(\"数\") }", false),
    ] {
        assert_eq!(is_untranslated(line), expected, "{line}");
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut folders: Vec<_> = ["src", "tool", "tests", "examples"].map(|name| root.join(name)).into();
    let (mut seen, mut left) = (0, Vec::new());
    while let Some(folder) = folders.pop() {
        for path in fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
            if path.is_dir() {
                // the templates hold both languages, and the other two are not in the repository
                let is_ours = !path.ends_with("tool/template") && !path.ends_with("build") && !path.ends_with("target");
                if is_ours {
                    folders.push(path);
                }
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                seen += 1;
                let text = fs::read_to_string(&path).unwrap();
                left.extend(text.lines().enumerate().filter(|(_, line)| is_untranslated(line)).map(|(n, line)| format!("{}:{} {line}", path.display(), n + 1)));
            }
        }
    }
    assert!(seen > 200, "{seen}");
    assert!(left.is_empty(), "write these in English:\n{}", left.join("\n"));
}
