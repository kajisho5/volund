//! volund new：製品のひな形を作る（docs/spec.md 2 章）

use crate::check::is_made;
use crate::cli::{Args, Opt};
use crate::files::{self, At, Trouble};
use crate::names::{TAKEN, is_usable};
use crate::report::{Done, Problem, Report, Stop, USAGE};
use crate::rules::{Rule, odd, shown};
use crate::text::{pick, say};
use crate::value::quoted;
use crate::{lock, project};
use std::fs;
use std::path::Path;

/// 名前と、日本語・英語の中身
const TEMPLATE: [(&str, &str, &str); 7] = [
    ("volund.toml", include_str!("template/volund.toml"), include_str!("template/en/volund.toml")),
    ("Cargo.toml", include_str!("template/package.toml"), include_str!("template/en/package.toml")), // 同じ名前だと、cargo install が製品と間違えて警告を出す
    ("src/lib.rs", include_str!("template/src/lib.rs"), include_str!("template/en/src/lib.rs")),
    ("AGENTS.md", include_str!("template/AGENTS.md"), include_str!("template/en/AGENTS.md")),
    ("CLAUDE.md", include_str!("template/CLAUDE.md"), include_str!("template/CLAUDE.md")),
    (".gitignore", include_str!("template/gitignore"), include_str!("template/en/gitignore")),
    ("tests/states/.gitkeep", "", ""), // 空のフォルダも git に残す
];

pub fn options() -> Vec<Opt> {
    let name = pick(
        "first-blade のような、フォルダの名前。英小文字で始まる、小文字・数字・-",
        "folder name such as first-blade: lower-case letters, digits and -",
    );
    vec![
        Opt::flag("NAME", name),
        Opt::value("--id", "ID", pick("製品の id。書かなければ com.example.NAME", "product id; com.example.NAME by default")),
        Opt::value("--maker", "MAKER", pick("作者の名前。書かなければ Example Audio", "maker name; Example Audio by default")),
    ]
}

/// 作者の 4 文字。Example Audio → Exmp。英数字が足りなければ、名前から計算する
fn maker_code(name: &str) -> String {
    let mut letters = name.chars().filter(char::is_ascii_alphanumeric);
    let first = letters.next().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_uppercase());
    let rest = letters.filter(|c| !"aeiouAEIOU".contains(*c)).take(3).map(|c| c.to_ascii_lowercase());
    let short: String = first.into_iter().chain(rest).collect();
    if first.is_some() && short.len() == 4 { short } else { lock::code(name) }
}

/// first-blade → First Blade
fn title(slug: &str) -> String {
    let one = |word: &str| word.get(..1).unwrap_or_default().to_uppercase() + word.get(1..).unwrap_or_default();
    slug.split('-').map(one).collect::<Vec<_>>().join(" ")
}

fn is_good(slug: &str) -> bool {
    let is_word = |word: &str| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let is_name = slug.starts_with(|c: char| c.is_ascii_lowercase()) && slug.split('-').all(is_word);
    is_name && !is_made(slug) && slug != "volund" && project::plugin_name().allows(&title(slug).into())
}

/// FirstBlade → first-blade
fn suggested(slug: &str) -> String {
    let mut words = String::new();
    for c in slug.chars() {
        if c.is_ascii_uppercase() && !words.ends_with(|c: char| c.is_ascii_uppercase() || c == ' ') {
            words.push(' ');
        }
        words.push(if c.is_ascii_alphanumeric() { c } else { ' ' });
    }
    let near = words.trim_start_matches(|c: char| !c.is_ascii_alphabetic()).to_ascii_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
    [near.clone(), near + "-effect"].into_iter().find(|name| is_good(name)).unwrap_or("first-blade".to_string())
}

/// もう何かがあるか。中を見られないフォルダも、あるとみなす
fn is_used(path: &Path) -> bool {
    path.symlink_metadata().is_ok() && !fs::read_dir(path).is_ok_and(|mut inside| inside.next().is_none())
}

fn check(report: &mut Report, what: &str, found: &str, rule: &Rule, example: &str) {
    if rule.allows(&found.into()) && odd(found, false).is_none() {
        return;
    }
    let title = say!("{what} の値が正しくない", "wrong value for {what}");
    let problem = Problem::new("usage", title).found(shown(&found.into())).expected(&rule.expected);
    report.problem(problem.fix(say!("{example} のように書く", "write it like {example}")));
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let slug = args.text("NAME").unwrap_or_default();
    let id = args.text("--id").unwrap_or(format!("com.example.{slug}"));
    let maker = args.text("--maker").unwrap_or("Example Audio".to_string());
    if is_good(&slug) {
        check(report, "--id", &id, &project::plugin_id(), &format!("com.example.{slug}"));
        if is_used(&args.root.join(&slug)) {
            let title = say!("{slug} がもうあり、空ではない", "{slug} already exists and is not empty");
            let fix = pick("別の名前にするか、空のフォルダにする", "choose another name, or empty the folder");
            report.problem(Problem::new("usage", title).at(&slug, None).fix(fix));
        }
    } else {
        let expected = pick(
            "英小文字で始まる、小文字・数字・-。64 文字まで。con や build のように、Windows か volund が使う名前は除く",
            "lower-case letters, digits and -, starting with a letter, up to 64 characters; not a name Windows or volund uses, such as con or build",
        );
        check(report, "NAME", &slug, &Rule::new("", expected, "", |_| false), &suggested(&slug));
    }
    check(report, "--maker", &maker, &project::maker_name(), "\"Example Audio\"");
    if !report.problems.is_empty() {
        return Err(Stop(USAGE));
    }

    let name = title(&slug);
    let mut class = name.replace(' ', "");
    if TAKEN.contains(&class.as_str()) || class == "Shape" || !is_usable(&class) {
        class += "Plugin"; // ひな形の中で、もう使っている名前
    }
    let maker_text = quoted(&maker);
    let values = [
        ("@ID@", id.as_str()),
        ("@NAME@", &name),
        ("@CLASS@", &class),
        ("@SLUG@", &slug),
        ("@CODE@", &maker_code(&maker)),
        ("@MAKER@", &maker_text[1..maker_text.len() - 1]),
    ];
    // 途中で失敗したら半端に残さないよう、別の名前のフォルダで作ってから移す
    let (root, work) = (args.root.join(&slug), args.root.join(format!(".{slug}.{}", std::process::id())));
    if let Err(Trouble { why, .. }) = write(&work, &root, &values) {
        let _ = files::remove(&work); // 消せなくても、知らせるのは初めの失敗
        return report.stop(USAGE, Problem::new("file", say!("{slug} を作れない", "cannot create {slug}")).why(why.to_string()));
    }
    let settings = format!("{slug}/{}", project::FILE);
    report.summary = say!("{slug} を作った。次は: cd {slug} && volund check && volund forge", "created {slug}. next: cd {slug} && volund check && volund forge");
    report.files = [("source", format!("{slug}/src/lib.rs")), ("settings", settings), ("root", slug)].map(|(name, path)| (name.to_string(), path)).into();
    report.files.reverse();
    Ok(())
}

fn write(work: &Path, root: &Path, values: &[(&str, &str)]) -> Result<(), Trouble> {
    for (name, ja, en) in TEMPLATE {
        let content = values.iter().fold(pick(ja, en).to_string(), |content, (mark, value)| content.replace(mark, value));
        files::put(&work.join(name), content.as_bytes(), false)?;
    }
    if root.exists() {
        fs::remove_dir(root).at(root)?;
    }
    fs::rename(work, root).at(root)
}
