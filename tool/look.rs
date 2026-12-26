//! volund look: turns the window into a PNG and returns a list of its parts (docs/spec.md 16.2)

use crate::cli::{Args, Opt};
use crate::files::from;
use crate::lock::Lock;
use crate::project::Project;
use crate::report::{Done, FAILED, Problem, Report, USAGE};
use crate::suite::Part;
use crate::temper::{ask_host, built, load};
use crate::text::{nearest, pick, say};
use crate::value::Value;
use std::ffi::OsString;
use std::path::PathBuf;
use volund::glue::unexpected_letter;

const THEMES: &[&str] = &["light", "dark"];

pub fn options() -> Vec<Opt> {
    vec![
        Opt::value("--set", "drive=12", pick("つまみの値。並べて書ける", "parameter values; more than one is fine")).many(),
        Opt::choice("--theme", "light|dark", THEMES, pick("地の色。書かなければ両方", "background; both if left out")),
        Opt::value("--zoom", "2", pick("大きさ。0.5〜4。書かなければ 1", "size, 0.5 to 4; 1 if left out")),
        Opt::value("--page", "2", pick("何ページ目か。名前でもよい。書かなければ 1", "which page, by number or name; 1 if left out")),
        Opt::value("--out", "DIR", pick("絵を置くフォルダ。書かなければ build/look", "folder for the images; build/look if left out")),
    ]
}

/// What to say about a name with a letter that not everyone can see
pub fn rare(text: &str) -> (String, &'static str) {
    let title = say!("どのパソコンでも読めるとは限らない文字があり、□ になる：{text}", "not every computer has a letter in this, and shows it as □: {text}");
    (title, pick("ヨーロッパの文字・日本語・中国語・韓国語にする", "use letters of Europe, Japanese, Chinese or Korean"))
}

/// Reports text that cannot be read, also to those who do not look at the image. The one that always looks is U04 of volund temper
fn tell(word: &Value, report: &mut Report) {
    let text = word.at("text").text().unwrap_or_default();
    let (title, fix) = if unexpected_letter(text).is_some() {
        rare(text)
    } else if word.at("missing").whole().is_some_and(|count| count > 0) {
        let title = say!("このパソコンに書体がなく、□ になる：{text}", "this computer has no typeface for it, so it shows as □ here: {text}");
        (title, pick("ここで見るには、その言葉の書体を入れる。Windows と macOS には初めからある", "to see it here, install a typeface for that language; Windows and macOS come with one"))
    } else if word.at("cut").flag() == Some(true) {
        (say!("窓で、文字が途中で切れる：{text}", "text is cut off in the window: {text}"), pick("名前を短くする", "use a shorter name"))
    } else {
        return;
    };
    let found = word.at("of").text().unwrap_or("plugin.name / page.name").to_string();
    report.problem(Problem::new("U04", title).found(found).fix(fix).warning());
}

/// The values of --set, with the numbers of the knobs in place of their ids
pub fn settings(args: &Args, project: &Project, lock: &Lock, report: &mut Report) -> Done<Vec<OsString>> {
    let mut words = Vec::new();
    for one in args.texts("--set") {
        let (id, value) = one.split_once('=').unwrap_or((&one, ""));
        let Some(number) = lock.numbers.get(id).filter(|_| one.contains('=')) else {
            let near = nearest(id, project.params.iter().map(|param| param.id.as_str()));
            let title = say!("知らないつまみ：{one}", "unknown parameter: {one}");
            let mut problem = Problem::new("usage", title).expected(pick("ID=値（例：drive=12）", "id=value, such as drive=12"));
            problem.fix = near.map(|near| say!("{near} の書き間違いなら直す", "did you mean {near}?"));
            return report.stop(USAGE, problem);
        };
        words.extend(["--set".into(), format!("{number}={value}").into()]);
    }
    Ok(words)
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let zoom = args.text("--zoom").unwrap_or("1".into());
    if !zoom.parse::<f32>().is_ok_and(|zoom| (0.5..=4.0).contains(&zoom)) {
        let title = say!("--zoom に {zoom} は使えない", "--zoom cannot be {zoom}");
        return report.stop(USAGE, Problem::new("usage", title).expected(pick("0.5〜4 の数", "a number from 0.5 to 4")));
    }
    let package = load(args, report)?;
    let Part { project, lock, .. } = &package.parts[0];
    let mut shared: Vec<OsString> = vec!["--zoom".into(), zoom.into()];
    if let Some(wanted) = args.text("--page") {
        let names: Vec<&str> = project.pages.iter().map(|page| page.name.as_str()).collect();
        let number = wanted.parse::<usize>().ok().and_then(|number| number.checked_sub(1)).filter(|&i| i < names.len());
        let Some(page) = names.iter().position(|name| *name == wanted).or(number) else {
            let title = say!("ないページ：{wanted}", "no such page: {wanted}");
            let expected = say!("1〜{} の数か、名前（{}）", "1 to {}, or a name ({})", names.len(), names.join(", "));
            return report.stop(USAGE, Problem::new("usage", title).expected(expected));
        };
        shared.extend(["--page".into(), page.to_string().into()]);
    }
    shared.extend(settings(args, project, lock, report)?);
    let Some((_, file)) = built(&package, report)?.into_iter().next() else { return Ok(()) };
    let folder = args.value("--out").map_or(project.root.join("build/look"), |folder| args.root.join(PathBuf::from(folder)));
    let mut looks = Vec::new();
    for theme in THEMES.iter().filter(|theme| args.text("--theme").is_none_or(|wanted| wanted == **theme)) {
        let image = folder.join(format!("{theme}.png"));
        let mut words: Vec<OsString> = vec![file.clone().into(), "look".into(), "--out".into(), image.clone().into()];
        words.extend(shared.iter().cloned());
        if *theme == "dark" {
            words.push("--dark".into());
        }
        let said = ask_host(words);
        if said.at("state").text() != Some("passed") {
            let text = |key: &str| said.at(key).text().unwrap_or_default().to_string();
            return report.stop(FAILED, Problem::new("look", text("title")).found(text("found")).expected(text("expected")));
        }
        looks.push(said);
        report.files.push((say!("画面（{theme}）", "window ({theme})"), from(&args.root, &image)));
    }
    if let Some(look) = looks.first() {
        let mut parts = look.at("parts").clone();
        if let Value::List(parts) = &mut parts {
            // the host only knows numbers, so they are turned into ids
            for part in parts.iter_mut() {
                let index = |key: &str| part.at(key).whole().and_then(|i| usize::try_from(i).ok());
                let readout = index("readout").and_then(|i| project.readouts.get(i)).map(|r| ("readout", &r.id, &r.name));
                let action = index("action").and_then(|i| project.actions.get(i)).map(|a| ("action", &a.id, &a.name));
                if let Some((key, id, name)) = readout.or(action) {
                    let known = [(key, id.as_str()), ("name", name.as_str())];
                    if let Value::Table(table) = part {
                        for item in &mut table.items {
                            if let Some((_, text)) = known.iter().find(|(key, _)| *key == item.key) {
                                item.value = (*text).into();
                            }
                        }
                    }
                    continue;
                }
                let number = part.at("param").whole();
                let id = lock.numbers.iter().find(|(_, n)| Some(**n) == number).map(|(id, _)| id.clone()).unwrap_or_default();
                if let Value::Table(table) = part
                    && let Some(item) = table.items.iter_mut().find(|item| item.key == "param")
                {
                    item.value = id.into();
                }
            }
            report.summary = say!("画面を描いた（部品 {} 個）", "drew the window ({} parts)", parts.len());
        }
        // the owner of a text is turned from a number into an id too
        let ids: Vec<Value> = parts.list().iter().map(|part| ["param", "readout", "action"].map(|key| part.at(key)).into_iter().find(|id| id.text().is_some()).cloned().unwrap_or(Value::Null)).collect();
        let mut words = look.at("words").clone();
        if let Value::List(words) = &mut words {
            for word in words {
                let of = word.at("of").whole().and_then(|i| ids.get(usize::try_from(i).ok()?).cloned());
                if let Value::Table(table) = word
                    && let Some(item) = table.items.iter_mut().find(|item| item.key == "of")
                {
                    item.value = of.unwrap_or(Value::Null);
                }
            }
        }
        for word in words.list() {
            tell(word, report);
        }
        report.extra.extend([("width", look.at("width").clone()), ("height", look.at("height").clone()), ("parts", parts), ("words", words)]);
    }
    Ok(())
}
