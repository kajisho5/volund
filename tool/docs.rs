//! volund docs: looks things up in the guides kept inside the tool, by chapter or by word (docs/spec.md 17.1)

use crate::cli::{Args, Opt};
use crate::report::{Done, Problem, Report, USAGE};
use crate::text::{half, nearest, pick, say};
use crate::value::{Value, table};
use std::collections::BTreeSet;

/// Name, Japanese, English
const BOOKS: [(&str, &str, &str); 6] = [
    ("guide", include_str!("../docs/ja/ai.md"), include_str!("../docs/ai.md")),
    ("parts", include_str!("../docs/ja/parts.md"), include_str!("../docs/parts.md")),
    ("window", include_str!("../docs/ja/window.md"), include_str!("../docs/window.md")),
    ("looks", include_str!("../docs/ja/looks.md"), include_str!("../docs/looks.md")),
    ("blueprint", include_str!("../docs/ja/blueprint.md"), include_str!("../docs/blueprint.md")),
    ("spec", include_str!("../docs/ja/spec.md"), include_str!("../docs/spec.md")),
];
/// The number of chapters shown by a search
const SHOWN: usize = 8;
/// From an example longer than this, only the part around the word is shown
const LONG: usize = 12;

pub fn options() -> Vec<Opt> {
    vec![Opt::flag("WORD", pick("guide・parts・window・looks・blueprint・spec と章の番号か、探す言葉", "guide, parts, window, looks, blueprint or spec and a chapter, or words to look for")).many()]
}

/// A stretch that begins at a heading with a number. For the part before the first chapter, the number is empty
struct Chapter<'a> {
    number: &'a str,
    title: &'a str,
    text: &'a str, // all of it, including the chapters below
    own: &'a str,  // up to the next number
}

impl Chapter<'_> {
    fn id(&self, book: &str) -> String {
        format!("{book} {}", self.number).trim_end().to_string()
    }
}

fn chapters(book: &str) -> Vec<Chapter<'_>> {
    let mut marks = vec![(0, 1, "", book.lines().next().unwrap_or_default().trim_start_matches("# "))];
    let (mut at, mut inside) = (0, false);
    for line in book.split_inclusive('\n') {
        inside ^= line.starts_with("```");
        let head = line.trim_end().split_once(' ').filter(|head| !inside && matches!(head.0, "##" | "###"));
        if let Some((number, title)) = head.and_then(|head| head.1.split_once(' ')).filter(|one| one.0.starts_with(|c: char| c.is_ascii_digit())) {
            marks.push((at, line.find(' ').unwrap_or_default(), number.trim_end_matches('.'), title));
        }
        at += line.len();
    }
    let next = |i: usize, deep: usize| marks[i + 1..].iter().find(|mark| mark.1 <= deep).map_or(book.len(), |mark| mark.0);
    let all = marks.iter().enumerate();
    all.map(|(i, &(start, level, number, title))| Chapter { number, title, text: &book[start..next(i, level)], own: &book[start..next(i, 3)] }).collect()
}

// ---- Searching ----

/// One unit of a search. In a table each row, in a list each item
#[derive(Clone, Copy, PartialEq)]
enum Kind<'a> {
    Heading,
    Code,
    Row(&'a str), // the 2 lines of the table heading
    Item,
    Text,
}
type Block<'a> = (Kind<'a>, &'a str);

fn kind(line: &str) -> Kind<'_> {
    let first = line.trim_start().split(' ').next().unwrap_or_default();
    let is_number = first.len() > 1 && first.ends_with('.') && first[..first.len() - 1].bytes().all(|b| b.is_ascii_digit());
    match first {
        _ if line.starts_with("```") => Kind::Code,
        _ if line.starts_with('|') => Kind::Row(""),
        "##" | "###" | "#" => Kind::Heading,
        "-" => Kind::Item,
        _ if is_number => Kind::Item,
        _ => Kind::Text,
    }
}

fn blocks(text: &str) -> Vec<Block<'_>> {
    let mut found: Vec<Block> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let line = rest.split_inclusive('\n').next().unwrap_or_default();
        let sort = kind(line);
        let size = match sort {
            _ if line.trim().is_empty() => {
                rest = &rest[line.len()..];
                continue;
            }
            Kind::Code => rest[3..].find("\n```").map_or(rest.len(), |at| at + 7),
            Kind::Row(_) => {
                let lines: Vec<_> = rest.split_inclusive('\n').take_while(|line| line.starts_with('|')).collect();
                let head = lines.iter().take(2).map(|line| line.len()).sum();
                let mut at = head;
                for row in lines.iter().skip(2) {
                    found.push((Kind::Row(rest[..head].trim_end()), rest[at..at + row.len()].trim_end()));
                    at += row.len();
                }
                rest = &rest[at..];
                continue;
            }
            Kind::Heading => line.len(),
            Kind::Item | Kind::Text => {
                let more = rest.split_inclusive('\n').skip(1).take_while(|line| !line.trim().is_empty() && kind(line) == Kind::Text);
                line.len() + more.map(str::len).sum::<usize>()
            }
        };
        found.push((sort, rest[..size].trim_end()));
        rest = &rest[size..];
    }
    found
}

/// word inside text. Where it begins or ends with a letter or digit, only at a word boundary. Both are already in lower case
fn has(text: &str, word: &str, whole: bool) -> bool {
    let is_part = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    text.match_indices(word).any(|(at, _)| {
        let (before, after) = (text[..at].chars().next_back(), text[at + word.len()..].chars().next());
        !whole || !(is_part(word.chars().next()) && is_part(before) || is_part(word.chars().next_back()) && is_part(after))
    })
}

/// 0 if it is not there. The larger, the more it is the description of the word itself
fn score(block: &Block, words: &[String], whole: bool) -> usize {
    let text = block.1.to_lowercase();
    if !words.iter().all(|word| has(&text, word, whole)) {
        return 0;
    }
    let ticked = |text: &str, fits: &dyn Fn(&str) -> bool| text.split('`').skip(1).step_by(2).any(fits);
    let cell = text.split('|').nth(1).unwrap_or_default().trim();
    let one = |word: &String| match block.0 {
        Kind::Row(_) if cell.trim_matches('`').split(' ').next() == Some(word) => 6, // this row is the description of the word
        Kind::Row(_) if ticked(cell, &|one| one == word) => 5,
        Kind::Row(_) if ticked(cell, &|one| one.strip_suffix(word.as_str()).is_some_and(|left| left.ends_with('.'))) => 4,
        Kind::Heading => 3,
        Kind::Code => 1,
        _ if ticked(&text, &|one| one == word) => 2,
        _ => 1,
    };
    words.iter().map(one).max().unwrap_or_default()
}

/// In a long example, the lines with the word and the 2 lines before and after
fn around(code: &str, words: &[String]) -> String {
    let lines: Vec<_> = code.lines().collect();
    if lines.len() <= LONG {
        return code.to_string();
    }
    let hits: Vec<_> = (0..lines.len()).filter(|&i| words.iter().any(|word| has(&lines[i].to_lowercase(), word, false))).collect();
    let mut out = Vec::new();
    let mut last = 0;
    for i in (1..lines.len() - 1).filter(|i| hits.iter().any(|hit| hit.abs_diff(*i) <= 2)) {
        out.extend((i > last + 1).then_some("…"));
        out.push(lines[i]);
        last = i;
    }
    format!("{}\n{}\n```", lines[0], out.join("\n"))
}

/// Joins the units that matched in one chapter. If only a heading matched, the unit right below it is shown too
fn joined(blocks: &[Block], words: &[String], whole: bool) -> String {
    let mut out = String::new();
    let mut last = None;
    for (i, block) in blocks.iter().enumerate() {
        let under = i > 0 && blocks[i - 1].0 == Kind::Heading && score(&blocks[i - 1], words, whole) > 0;
        if score(block, words, whole) == 0 && !under || block.0 == Kind::Heading {
            continue;
        }
        let near = last == Some(block.0) && block.0 != Kind::Text && block.0 != Kind::Code; // rows of the same table, and list items in a row
        if last.is_some() {
            out += if near { "\n" } else { "\n\n" };
        }
        if let Kind::Row(head) = block.0
            && !near
        {
            out += head;
            out += "\n";
        }
        out += &if block.0 == Kind::Code { around(block.1, words) } else { block.1.to_string() };
        last = Some(block.0);
    }
    out
}

/// Number, title, text, score. The closest to a description of the word itself comes first
type Found = Vec<(String, String, String, usize)>;

fn search(books: &[(&str, &str)], words: &[String], whole: bool) -> Found {
    let mut found = Found::new();
    for (name, text) in books {
        for chapter in chapters(text) {
            let blocks = blocks(chapter.own);
            let best = blocks.iter().map(|block| score(block, words, whole)).max().unwrap_or_default();
            if best > 0 {
                found.push((chapter.id(name), chapter.title.to_string(), joined(&blocks, words, whole), best));
            }
        }
    }
    found.sort_by_key(|one| std::cmp::Reverse(one.3)); // with the same score, in the order of the books
    found
}

// ---- Running ----

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let books = BOOKS.map(|(name, ja, en)| (name, pick(ja, en)));
    let more = pick(" --lang ja", ""); // so that the command shown can be typed as it is
    let words: Vec<_> = args.texts("WORD").iter().map(|word| half(word).trim().to_lowercase()).filter(|word| !word.is_empty()).collect();
    let Some(first) = words.first() else {
        list(&books, more, report);
        return Ok(());
    };
    let book = books.iter().find(|book| book.0 == first);
    match (book, &words[usize::from(book.is_some())..]) {
        (Some((name, text)), []) => {
            report.text = text.trim_end().to_string();
            report.extra.push(("docs", table([("id", (*name).into()), ("title", chapters(text)[0].title.into()), ("text", (*text).into())])));
            Ok(())
        }
        (Some((name, text)), [number]) if number.starts_with(|c: char| c.is_ascii_digit()) => {
            let (all, number) = (chapters(text), number.trim_end_matches('.'));
            let Some(chapter) = all.iter().find(|chapter| chapter.number == number) else {
                let above = number.split('.').next().filter(|above| *above != number && all.iter().any(|chapter| chapter.number == *above));
                let near = above.map_or(format!("volund docs{more}"), |above| format!("volund docs {name} {above}{more}"));
                let title = say!("{name} に {number} 章はない", "{name} has no chapter {number}");
                return report.stop(USAGE, Problem::new("usage", title).fix(say!("ある章を見る：{near}", "see what there is: {near}")));
            };
            report.text = chapter.text.trim_end().to_string();
            report.extra.push(("docs", table([("id", chapter.id(name).into()), ("title", chapter.title.into()), ("text", chapter.text.into())])));
            Ok(())
        }
        (Some(book), words) => find(&[*book], words, more, report),
        (None, words) => find(&books, words, more, report),
    }
}

fn list(books: &[(&str, &str)], more: &str, report: &mut Report) {
    let version = crate::VERSION;
    report.summary = say!("VOLUND {version} の説明書。まず、これを読む：", "The documents for VOLUND {version}. Read this first:");
    let mut out = format!("  volund docs guide{more}\n");
    let mut data = Vec::new();
    for (name, text) in books {
        let all = chapters(text);
        out += &format!("\n{name}  {}\n", all[0].title);
        out.extend(all[1..].iter().map(|chapter| format!("  {:<5} {}\n", chapter.number, chapter.title)));
        let rows = all[1..].iter().map(|chapter| table([("id", chapter.id(name).into()), ("title", chapter.title.into())]));
        data.push(table([("name", (*name).into()), ("title", all[0].title.into()), ("chapters", Value::List(rows.collect()))]));
    }
    out += &say!("\n章を読む: volund docs spec 5.5\n言葉で探す: volund docs hold", "\nread a chapter: volund docs spec 5.5{more}\nlook for a word: volund docs hold{more}");
    report.text = out;
    report.extra.push(("docs", table([("books", Value::List(data))])));
}

fn find(books: &[(&str, &str)], words: &[String], more: &str, report: &mut Report) -> Done<()> {
    let mut found = search(books, words, true);
    if found.is_empty() {
        found = search(books, words, false); // even in the middle of a word
    }
    let asked = words.join(" ");
    if found.is_empty() {
        let all: Vec<_> = books.iter().map(|book| book.1.to_lowercase()).collect();
        let known: BTreeSet<_> = all.iter().flat_map(|text| text.split(|c: char| !(c.is_ascii_alphanumeric() || "_-.".contains(c)))).map(|word| word.trim_matches('.')).filter(|word| word.len() > 2).collect();
        let better: Vec<_> = words.iter().map(|word| if known.contains(word.as_str()) { Some(word.as_str()) } else { nearest(word, known.iter().copied()) }).collect();
        let better = better.into_iter().collect::<Option<Vec<_>>>().map(|words| words.join(" ")).filter(|better| *better != asked);
        let fix = better.map_or_else(|| say!("章の一覧から選ぶ：volund docs", "choose from the chapters: volund docs{more}"), |near| say!("これではないか：volund docs {near}", "did you mean: volund docs {near}{more}"));
        return report.stop(USAGE, Problem::new("usage", say!("見つからない：{asked}", "not found: {asked}")).fix(fix));
    }
    let count = found.len();
    report.summary = say!("「{asked}」がある章：{count}", "chapters with \"{asked}\": {count}");
    found.truncate(SHOWN);
    let one = |(id, title, text, _): &(String, String, String, usize)| format!("\nvolund docs {id}{more}  {title}\n{text}\n");
    report.text = found.iter().map(one).collect::<String>().trim_end().to_string();
    if count > SHOWN {
        let rest = count - SHOWN;
        report.text += &say!("\n\nほか {rest} 章。言葉を足すと絞れる", "\n\n{rest} more; add a word to narrow them down");
    }
    let rows = found.iter().map(|(id, title, text, _)| table([("id", id.as_str().into()), ("title", title.as_str().into()), ("text", text.as_str().into())]));
    report.extra.push(("docs", table([("count", count.into()), ("found", Value::List(rows.collect()))])));
    Ok(())
}
