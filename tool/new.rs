//! volund new: makes a product from a template (docs/spec.md, chapter 2)

use crate::check::is_made;
use crate::cli::{Args, Opt};
use crate::files::{self, At, Trouble};
use crate::names::{TAKEN, is_usable, type_name};
use crate::report::{Done, Problem, Report, Stop, USAGE};
use crate::rules::{Rule, odd, shown};
use crate::text::{pick, say};
use crate::value::quoted;
use crate::{lock, project};
use std::fs;
use std::path::Path;

/// What goes into every template: the name, and the contents in Japanese and in English
const COMMON: [(&str, &str, &str); 5] = [
    ("Cargo.toml", include_str!("template/ja/package.toml"), include_str!("template/package.toml")), // with the same name, cargo install takes it for a product and gives a warning
    ("AGENTS.md", include_str!("template/ja/AGENTS.md"), include_str!("template/AGENTS.md")),
    ("CLAUDE.md", include_str!("template/CLAUDE.md"), include_str!("template/CLAUDE.md")),
    (".gitignore", include_str!("template/ja/gitignore"), include_str!("template/gitignore")),
    ("tests/states/.gitkeep", "", ""), // keeps the empty folder in git
];
/// The part of volund.toml that is the same in every template
const SETTINGS: &str = include_str!("template/volund.toml");

/// A template
struct Template {
    name: &'static str,
    settings: &'static str, // the part of volund.toml that differs between products: the rest of [plugin], and after an empty line what follows [maker]
    source: &'static str,   // src/lib.rs
}
macro_rules! templates {
    ($($name:literal)*) => {
        const NAMES: &[&str] = &[$($name),*];
        const JAPANESE: &str = concat!("どんな製品から始めるか。書かなければ drive：" $(, " ", $name)*);
        const ENGLISH: &str = concat!("what to start from; drive by default:" $(, " ", $name)*);
        const TEMPLATES: &[Template] = &[$(Template {
            name: $name,
            settings: include_str!(concat!("template/", $name, "/volund.toml")),
            source: include_str!(concat!("template/", $name, "/lib.rs")),
        }),*];
    };
}
templates!("drive" "eq" "compressor" "limiter" "gate" "deesser" "multiband" "delay" "reverb" "chorus" "phaser" "pitch" "crusher" "stereo" "synth");

/// Keeps only one side of `{{Japanese|English}}`
fn one_language(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((before, after)) = rest.split_once("{{") {
        let (both, after) = after.split_once("}}").expect("every {{ in a template has its closing }}");
        let (ja, en) = both.split_once('|').expect("there is a | inside {{ }} in a template");
        out += before;
        out += pick(ja, en);
        rest = after;
    }
    out + rest
}

pub fn options() -> Vec<Opt> {
    let name = pick(
        "first-blade のような、フォルダの名前。英小文字で始まる、小文字・数字・-",
        "folder name such as first-blade: lower-case letters, digits and -",
    );
    vec![
        Opt::flag("NAME", name),
        Opt::choice("--template", "KIND", NAMES, pick(JAPANESE, ENGLISH)),
        Opt::value("--id", "ID", pick("製品の id。書かなければ com.example.NAME", "product id; com.example.NAME by default")),
        Opt::value("--maker", "MAKER", pick("作者の名前。書かなければ Example Audio", "maker name; Example Audio by default")),
    ]
}

/// The 4 characters of the maker. Example Audio → Exmp. If there are not enough letters and digits, they are computed from the name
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

/// Is something already there? A folder that cannot be looked into also counts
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
    let template = args.text("--template").unwrap_or(NAMES[0].to_string());
    let template = TEMPLATES.iter().find(|one| one.name == template).expect("the option was checked when it was read");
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
    // the names used inside the template, and the names of the types for knobs with steps
    let words = template.source.split(|c: char| !c.is_ascii_alphanumeric()).map(str::to_string);
    let types = template.settings.lines().filter_map(|line| Some(type_name(line.strip_prefix("id")?.split('"').nth(1)?)));
    if TAKEN.contains(&class.as_str()) || !is_usable(&class) || words.chain(types).any(|word| word == class) {
        class += "Plugin";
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
    // made in a folder with another name and then moved, so that nothing half-made is left if it fails halfway
    let (root, work) = (args.root.join(&slug), args.root.join(format!(".{slug}.{}", std::process::id())));
    if let Err(Trouble { why, .. }) = write(&work, &root, template, &values) {
        let _ = files::remove(&work); // even if this cannot be deleted, the first failure is the one to report
        return report.stop(USAGE, Problem::new("file", say!("{slug} を作れない", "cannot create {slug}")).why(why.to_string()));
    }
    let settings = format!("{slug}/{}", project::FILE);
    report.summary = say!("{slug} を作った。次は: cd {slug} && volund check && volund forge", "created {slug}. next: cd {slug} && volund check && volund forge");
    report.files = [("source", format!("{slug}/src/lib.rs")), ("settings", settings), ("root", slug)].map(|(name, path)| (name.to_string(), path)).into();
    report.files.reverse();
    Ok(())
}

fn write(work: &Path, root: &Path, template: &Template, values: &[(&str, &str)]) -> Result<(), Trouble> {
    let (about, rest) = template.settings.split_once("\n\n").expect("the settings of a template have an empty line");
    let settings = one_language(&SETTINGS.replace("@ABOUT@", &format!("{about}\n")).replace("@REST@", rest));
    let own = [("volund.toml", settings), ("src/lib.rs", one_language(template.source))];
    for (name, text) in own.into_iter().chain(COMMON.map(|(name, ja, en)| (name, pick(ja, en).to_string()))) {
        let content = values.iter().fold(text, |content, (mark, value)| content.replace(mark, value));
        files::put(&work.join(name), content.as_bytes(), false)?;
    }
    if root.exists() {
        fs::remove_dir(root).at(root)?;
    }
    fs::rename(work, root).at(root)
}
