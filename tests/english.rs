//! 英語の文書が、日本語の文書とずれていないか。見出し・箇条書き・表・コードの例を、上から順に 1 行ずつ比べる

use crate::has_japanese;
use crate::scene::{Scene, between};

const PAIRS: [(&str, &str, &str, &str); 6] = [
    ("docs/ai.md", include_str!("../docs/ai.md"), "docs/en/ai.md", include_str!("../docs/en/ai.md")),
    ("docs/spec.md", include_str!("../docs/spec.md"), "docs/en/spec.md", include_str!("../docs/en/spec.md")),
    ("docs/parts.md", include_str!("../docs/parts.md"), "docs/en/parts.md", include_str!("../docs/en/parts.md")),
    ("docs/window.md", include_str!("../docs/window.md"), "docs/en/window.md", include_str!("../docs/en/window.md")),
    ("docs/looks.md", include_str!("../docs/looks.md"), "docs/en/looks.md", include_str!("../docs/en/looks.md")),
    ("docs/design.md", include_str!("../docs/design.md"), "docs/en/design.md", include_str!("../docs/en/design.md")),
];
const README: (&str, &str) = (include_str!("../README.ja.md"), include_str!("../README.md"));

/// 行の番号、コードの例の中ならその種類（rust など）、中身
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

/// ` で囲んだ言葉。順番は、訳すと変わる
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
/// 訳しても変わらない、行の始まり：見出しの段と番号、箇条書きの字下げと印、引用、コードの例の囲み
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

/// 表の 1 行。列の数と、英数字だけの列は同じ。はじめの列は、` で囲んだ言葉も同じ
fn same_row(ja: &str, en: &str) -> bool {
    let (ja, en) = (cells(ja), cells(en));
    let same = |(ja, en): (&String, &String)| !ja.is_ascii() || ja == en;
    ja.len() == en.len() && ja.iter().zip(&en).all(same) && ticked(&ja[0]) == ticked(&en[0])
}

/// コードの 1 行。コメントと、日本語の文字列は比べない。英語のほうの手順には、--lang en が付いていてよい
fn same_code(kind: &str, ja: &str, en: &str) -> bool {
    if kind == "text" {
        let name = |line: &str| line.split("  ").find(|word| !word.is_empty()).map(str::to_string); // 空白を空けて書いた説明は比べない
        return name(ja) == name(en);
    }
    let comment = match kind {
        "rust" | "js" => "//",
        "toml" | "bash" => "#",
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
    let en = if kind == "bash" { en.replace(" --lang en", "") } else { en.to_string() };
    let (ja, en) = (parts(ja), parts(&en));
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
    assert_eq!(ja.len(), en.len(), "{} と {} の、行の数", names.0, names.1);
}

/// 日本語と英語のファイルが、1 行ずつ対応しているか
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

/// README は、文章の分け方が違ってよい
#[test]
fn the_readme() {
    let [ja, en] = [README.0, README.1].map(|text| lines(text).into_iter().filter(|line| line.1.is_some() || !matches!(&*mark(line.2), "文" | "") || is_table(line.2)).collect::<Vec<_>>());
    compare(("README.ja.md", "README.md"), &ja, &en);
}

#[test]
fn no_japanese_left() {
    let readme = README.1.replace("[日本語](README.ja.md)", "");
    for (name, text) in PAIRS.map(|pair| (pair.2, pair.3)).into_iter().chain([("README.md", &*readme)]) {
        let left: Vec<_> = lines(text).into_iter().filter(|line| has_japanese(line.2)).collect();
        assert!(left.is_empty(), "{name} {left:?}");
    }
}

/// 英語にした例も、名前や説明の長さの決まりを守っている
#[test]
fn the_examples() {
    for (_, _, name, text) in &PAIRS[..3] {
        let data = Scene::with(between(text, "```toml\n", "```")).json(&["check"], 0);
        assert_eq!(crate::errors(&data).len(), 0, "{name} {}", data.pretty());
    }
}

/// 比べ方が、本当にずれを見つける
#[test]
fn differences_are_found() {
    let ja = "## 1. 章\n\n文。\n\n| 名前 | 値 |\n| --- | --- |\n| `a` を使う | 1 |\n\n- 項目\n\n```toml\nid = \"x\" # 目印\nhelp = \"説明\"\n```\n\n```bash\nvolund new a # 作る\n```\n";
    let en = "## 1. Chapter\n\nText.\n\n| Name | Value |\n| --- | --- |\n| uses `a` | 1 |\n\n- item\n\n```toml\nid = \"x\" # a mark\nhelp = \"Help\"\n```\n\n```bash\nvolund new a --lang en # make\n```\n";
    let is_same = |en: &str| {
        let (ja, en) = (lines(ja), lines(en));
        ja.len() == en.len() && ja.iter().zip(&en).all(|(ja, en)| same(*ja, *en))
    };
    assert!(is_same(en));
    for (old, new) in [("## 1.", "## 2."), ("## 1.", "### 1."), ("| 1 |\n", "| 2 |\n"), ("`a`", "`b`"), ("| uses `a` | 1 |\n", ""), ("- item", "item"), ("\"x\"", "\"y\""), ("id =", "ids ="), ("```toml", "```rust"), ("new a", "new b"), ("--lang en", "--quiet"), ("Text.\n", "")] {
        assert!(!is_same(&crate::scene::replaced(en, old, new)), "{old} → {new}");
    }
}
