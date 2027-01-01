//! volund look: turns the window into a PNG and returns a list of its parts (docs/spec.md 16.2)

use crate::cli::{Args, Opt};
use crate::files::{self, from};
use crate::lock::Lock;
use crate::project::{Project, Put};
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
        Opt::flag("--places", pick("いまの並びを [[place]] の形で places.toml に書き出す。そこから動かして始められる", "also write where everything is now to places.toml, as [[place]] tables to start from")),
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

/// Reports a part that runs over the edge of the window, right where it is being laid out. The one that stops is U02 of volund temper
fn inside(part: &Value, wide: f64, high: f64, report: &mut Report) {
    let number = |key: &str| part.at(key).number().unwrap_or_default();
    let (right, bottom) = (number("x") + number("width"), number("y") + number("height"));
    if right <= wide + 0.5 && bottom <= high + 0.5 {
        return;
    }
    let id = ["param", "readout", "action", "own"].into_iter().find_map(|key| part.at(key).text()).unwrap_or_default();
    let title = say!("窓からはみ出している：{id}", "runs over the edge of the window: {id}");
    let found = say!("右端 {right:.0}、下端 {bottom:.0}", "its right end at {right:.0}, its bottom at {bottom:.0}");
    let expected = say!("{wide:.0} × {high:.0} の中", "within {wide:.0} x {high:.0}");
    let fix = pick("place.at を小さくするか、ui.size を大きくする", "use a smaller place.at or a larger ui.size");
    report.problem(Problem::new("U02", title).found(found).expected(expected).fix(fix).warning());
}

/// Where everything is now, written the way `volund.toml` has it. With this in `volund.toml`, the window stays the same
fn places(project: &Project, (wide, high): (f64, f64), names: &[Value], parts: &[Value]) -> String {
    // as short as it can be written without changing the place
    let number = |part: &Value, key: &str| part.at(key).number().unwrap_or_default() as f32;
    let mut out = say!(
        "# 窓のいまの並び。volund.toml に写して、ここから動かす。[ui] がもうあれば、size だけをそこへ足す\n\n[ui]\nsize = [{}, {}]\n",
        "# Where everything in the window is now. Copy this into volund.toml and move things from here. If there is an [ui] already, only add size to it\n\n[ui]\nsize = [{}, {}]\n",
        wide.ceil(),
        high.ceil()
    );
    if project.auto_pages && parts.iter().any(|part| part.at("page").whole().is_some()) {
        // a [[place]] can only name a page that is written
        for page in &project.pages {
            let params: Vec<_> = page.params.iter().map(|id| format!("{id:?}")).collect();
            out += &format!("\n[[page]]\nname = {}\nparams = [{}]\n", Value::from(page.name.as_str()), params.join(", "));
        }
    }
    let texts = |ids: &Value| ids.list().iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
    for part in names.iter().chain(parts) {
        let of = |key: &str| part.at(key).text();
        let scale = number(part, "scale");
        let (id, wide) = match of("kind") {
            Some("v-title") => (Some("volund.title"), true),
            Some("v-sounds") => (Some("volund.sounds"), true),
            Some("v-pages") => (Some("volund.pages"), true),
            Some("v-meter") => (of("readout"), project.readouts.iter().any(|r| Some(r.id.as_str()) == of("readout") && r.look.is_broad())),
            _ => (of("param").or(of("action")), false),
        };
        out += "\n[[place]]\n";
        match (id, of("own")) {
            (Some(id), _) => out += &format!("id = {id:?}\n"),
            (_, own) => out += &format!("own = {:?}\nparams = [{}]\n", own.unwrap_or_default(), texts(part.at("params"))),
        }
        out += &format!("at = [{}, {}]\n", number(part, "x"), number(part, "y"));
        if wide {
            out += &format!("width = {}\n", number(part, "width") / scale);
        }
        if (scale - 1.0).abs() > 1e-4 {
            out += &format!("scale = {scale}\n");
        }
        let page = part.at("page").whole().and_then(|page| project.pages.get(usize::try_from(page).ok()?.checked_sub(1)?));
        if let Some(page) = page {
            out += &format!("page = {}\n", Value::from(page.name.as_str()));
        }
    }
    out
}

pub fn run(args: &Args, report: &mut Report) -> Done<()> {
    let zoom = args.text("--zoom").unwrap_or("1".into());
    let times = zoom.parse::<f64>().unwrap_or_default();
    if !(0.5..=4.0).contains(&times) {
        let title = say!("--zoom に {zoom} は使えない", "--zoom cannot be {zoom}");
        return report.stop(USAGE, Problem::new("usage", title).expected(pick("0.5〜4 の数", "a number from 0.5 to 4")));
    }
    let package = load(args, report)?;
    let Part { project, lock, .. } = &package.parts[0];
    if args.has("--places") && !project.places.is_empty() {
        let title = pick("volund.toml に [[place]] がもうある", "volund.toml already has a [[place]]");
        let fix = pick("置き場所は volund.toml で直す。自動の並びから始め直すなら、[[place]] を全部消してから使う", "move things in volund.toml. To start over from the automatic layout, remove every [[place]] first");
        return report.stop(USAGE, Problem::new("usage", title).fix(fix));
    }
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
                let own = index("own").and_then(|i| project.places.get(i)).and_then(|place| match &place.what {
                    Put::Own { path, params, .. } => Some((path.as_str(), params)),
                    Put::Curve { curve, params, .. } => Some((curve.name(), params)),
                    _ => None,
                });
                if let Some((path, params)) = own
                    && let Value::Table(table) = part
                {
                    for item in &mut table.items {
                        match item.key.as_str() {
                            "own" => item.value = path.into(),
                            "params" => item.value = Value::List(params.iter().map(|id| id.as_str().into()).collect()),
                            _ => {}
                        }
                    }
                    continue;
                }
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
        let ids: Vec<Value> = parts.list().iter().map(|part| ["param", "readout", "action", "own"].map(|key| part.at(key)).into_iter().find(|id| id.text().is_some()).cloned().unwrap_or(Value::Null)).collect();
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
        // the picture is as large as --zoom says, the places are those at 100 %
        let side = |key: &str| look.at(key).number().unwrap_or_default() / times;
        for part in parts.list() {
            inside(part, side("width"), side("height"), report);
        }
        if args.has("--places") {
            let file = folder.join("places.toml");
            let written = places(project, (side("width"), side("height")), look.at("names").list(), parts.list());
            if let Err(files::Trouble { file, why }) = files::put(&file, written.as_bytes(), false) {
                let problem = Problem::new("file", pick("ファイルを読み書きできない", "cannot read or write a file"));
                return report.stop(FAILED, problem.at(file.display().to_string(), None).why(why.to_string()));
            }
            report.files.push((pick("いまの並び", "where everything is").into(), from(&args.root, &file)));
        }
        report.extra.extend([("width", look.at("width").clone()), ("height", look.at("height").clone()), ("parts", parts), ("names", look.at("names").clone()), ("words", words)]);
    }
    Ok(())
}
