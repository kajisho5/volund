//! Names in Rust, the layout of what was made, the VOLUND inside the tool, and the parts for reading and writing

use super::good;
use super::scene::{Scene, changed, replaced};
use crate::kit::TARGETS;
use crate::suite::Package;
use crate::names::{TAKEN, is_usable, step_name, type_name};
use crate::value::Value;
use crate::{code, files, forge, json, lock, report, source};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::sync::Mutex;

// ---- Names ----

#[test]
fn names_of_steps() {
    let names = [
        ("Soft Clip", "SoftClip"),
        ("1/4", "_1_4"),
        ("-6 dB", "Minus6DB"),
        ("+6 dB", "Plus6DB"),
        ("C#", "CSharp"),
        ("B♭", "BFlat"),
        ("∞", "Infinity"),
        ("なめらか", "なめらか"),
        ("★", "Step8"),
        ("×2", "_2"),
        ("A-B", "AB"),
        ("é", "É"),
        ("D・E", "DE"),
        ("x²", "X"),
        ("E -6", "EMinus6"),
        ("14", "_14"),
        ("Ａ ﾊﾞ", "Step16"),
    ];
    for (i, (text, name)) in names.into_iter().enumerate() {
        assert_eq!(step_name(text, i), name);
    }
    assert_eq!((&*type_name("filter.type"), &*type_name("a_1.2")), ("FilterType", "A1_2"));
}

/// Can source be compiled without even a warning?
fn compiles(source: &str) -> Result<(), String> {
    let scene = Scene::new();
    let mut command = scene.command("rustc");
    command.args(["--edition", "2024", "--crate-type", "lib", "--emit", "metadata", "-D", "warnings", "-"]);
    let mut child = command.stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(source.as_bytes()).unwrap();
    let done = child.wait_with_output().unwrap();
    if done.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&done.stderr).into_owned()) }
}
/// Tries several side by side
fn all_compile(sources: Vec<String>) -> Vec<(String, Result<(), String>)> {
    let (rest, done) = (Mutex::new(sources), Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let Some(source) = rest.lock().unwrap().pop() else { break };
                    let result = compiles(&source);
                    done.lock().unwrap().push((source, result));
                }
            });
        }
    });
    done.into_inner().unwrap()
}

/// rustc accepts every character we decided to use in the names of steps
#[test]
fn every_letter_of_the_names() {
    let texts = ('\0'..=char::MAX).flat_map(|c| [c.to_string(), format!("a{c}")]);
    let names: Vec<_> = texts.map(|text| step_name(&text, 0)).collect::<BTreeSet<_>>().into_iter().collect();
    assert!(names.len() > 60_000, "{}", names.len());
    let sources = names.chunks(3000).map(|names| {
        let constants: String = names.iter().map(|name| format!("pub const {name}: u8 = 0;\n")).collect();
        format!("#![allow(non_upper_case_globals, uncommon_codepoints, confusable_idents, mixed_script_confusables)]\n{constants}")
    });
    for (_, result) in all_compile(sources.collect()) {
        result.unwrap();
    }
}

/// The names we decided cannot be used really cannot be used. The names we decided can be used can be
#[test]
fn words_the_compiler_keeps() {
    let words = "Self abstract as async await become box break const continue crate do dyn else enum extern false final fn for gen if impl in let \
                 loop macro match mod move mut override priv pub ref return self static struct super trait true try type typeof unsafe unsized use \
                 virtual where while yield auto default float raw register safe union";
    let sources = words.split_whitespace().map(|word| format!("pub struct P {{ pub {word}: u8 }}")).collect();
    for (source, result) in all_compile(sources) {
        let word = source.split_whitespace().nth(5).unwrap().trim_end_matches(':');
        assert_eq!(is_usable(word), result.is_ok(), "{word}");
    }
}

/// All the names that would be trouble for the type of a step are in the list of refused ones. `Note`, `Touch`, `Cut` and `Pedal` are allowed, because they are common names for the length of an echo (`note`), the feel of a key (`touch`), a filter (`cut`) and a foot (`pedal`). The other 5 are allowed because they hardly ever appear in the code of a product
#[test]
fn names_of_the_prelude() {
    let library = source::files().find(|(name, _)| *name == "lib.rs").unwrap().1;
    let library = std::str::from_utf8(library).unwrap();
    let prelude = library.split_once("pub mod prelude {").unwrap().1;
    let is_type = |word: &&str| word.starts_with(|c: char| c.is_ascii_uppercase()) && word.chars().nth(1).is_some_and(|c| c.is_ascii_lowercase());
    let names: BTreeSet<_> = prelude.split(|c: char| !c.is_ascii_alphanumeric()).filter(is_type).filter(|name| !TAKEN.contains(name)).collect();
    assert_eq!(names, ["Choice", "Cut", "Level", "Note", "Pedal", "PedalKind", "Range", "Touch", "Transport"].into());
}

// ---- What was made ----

/// Looks at the formats and categories just as they appear in the generated code
#[test]
fn features() {
    let one = |features: &str, layouts: &str| {
        let project = good(&replaced(&changed("[\"distortion\"]", features), "layouts   = [\"mono\", \"stereo\"]", &format!("layouts = {layouts}")));
        let lock = lock::update(&project, &mut report::Report::new("check"), false).unwrap_or_else(|_| panic!("{features}"));
        let code = code::code(&project, &lock);
        let line = |start: &str| code.lines().find_map(|line| line.trim().strip_prefix(start)).unwrap_or_else(|| panic!("no {start}\n{code}")).to_string();
        (line("vst3_features: "), line("features: "))
    };
    let clap = |names: &str| format!("&[{}],", names.split(' ').map(|name| format!("c\"{name}\"")).collect::<Vec<_>>().join(", "));
    let both = "[\"mono\", \"stereo\"]";
    for (features, layouts, vst3, names) in [
        ("[\"distortion\"]", both, "Fx|Distortion", "audio-effect distortion stereo mono"),
        ("[\"compressor\", \"limiter\", \"mastering\"]", "[\"mono\"]", "Fx|Dynamics|Mastering|Mono", "audio-effect compressor limiter mastering mono"),
        ("[\"granular\", \"example-audio:odd\"]", "[\"stereo\"]", "Fx|Stereo", "audio-effect granular example-audio:odd stereo"),
        ("[\"stereo\", \"reverb\"]", "[\"stereo\", \"mono\"]", "Fx|Reverb", "audio-effect stereo reverb mono"),
    ] {
        assert_eq!(one(features, layouts), (format!("\"{vst3}\","), clap(names)));
    }
}

/// For every OS, at least the layout of the contents can be checked here
#[test]
fn bundles() {
    let project = good(&replaced(&changed("First Blade", "A & B"), "0.1.0", "1.20.300"));
    let lock = lock::update(&project, &mut report::Report::new("check"), false).unwrap_or_else(|_| panic!());
    let package = Package::single(project, lock);
    let summary = &*package.parts[0].project.summary;
    let target = |name: &str| TARGETS.iter().find(|target| target.name == name).unwrap();
    let places = |name, format| forge::bundle(target(name), &package, format, b"library").into_iter().map(|(path, _)| path.to_str().unwrap().replace('\\', "/")).collect::<Vec<_>>();
    for (name, inside) in [("linux", "x86_64-linux/A & B.so"), ("linux-arm", "aarch64-linux/A & B.so"), ("windows", "x86_64-win/A & B.vst3"), ("windows-arm", "arm64-win/A & B.vst3")] {
        assert_eq!((places(name, "clap"), places(name, "vst3")), (vec!["A & B.clap".to_string()], vec![format!("A & B.vst3/Contents/{inside}")]));
    }
    for (format, end) in [("clap", "clap"), ("vst3", "vst3"), ("au", "component")] {
        let made = forge::bundle(target("macos"), &package, format, b"library");
        let top = format!("A & B.{end}/Contents");
        assert_eq!(places("macos", format), [format!("{top}/Info.plist"), format!("{top}/PkgInfo"), format!("{top}/MacOS/A & B")]);
        assert_eq!((&*made[1].1, &*made[2].1), (&b"BNDL????"[..], &b"library"[..]));
        let info = str::from_utf8(&made[0].1).unwrap();
        let value = |key: &str| info.split_once(&format!("<key>{key}</key>\n\t<string>")).unwrap().1.split_once("</string>").unwrap().0;
        assert_eq!(value("CFBundleIdentifier"), format!("com.example.first-blade.{format}"));
        assert_eq!((value("CFBundleExecutable"), value("CFBundleVersion")), ("A &amp; B", "1.20.300"));
        // macOS finds the AU with this table. The numbers are the same as those in volund.lock and in the code
        let list = info.split_once("<key>AudioComponents</key>").map(|(_, rest)| rest.split_once("</array>").unwrap().0.split_whitespace().collect::<Vec<_>>().join(" "));
        let row = |key: &str, value: &str| format!("<key>{key}</key> {value} ");
        let words = [("name", "Example Audio: A &amp; B"), ("description", summary), ("type", "aufx"), ("subtype", "McAJ"), ("manufacturer", "Exmp"), ("factoryFunction", "volund_au_factory")];
        let rows = words.map(|(key, text)| row(key, &format!("<string>{text}</string>"))).concat() + &row("version", "<integer>70911</integer>") + &row("sandboxSafe", "<true/>");
        assert_eq!(list, (format == "au").then(|| format!("<array> <dict> {rows}</dict>")));
    }
}

/// In the VOLUND files put into the tool, nothing is missing and nothing is left over
#[test]
fn the_library_inside() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    if !here.join("tests").exists() {
        return; // there is no src/ inside the single file that is shipped
    }
    fn look(at: &Path, found: &mut Vec<std::path::PathBuf>) {
        for path in fs::read_dir(at).unwrap().map(|one| one.unwrap().path()) {
            if path.is_dir() { look(&path, found) } else { found.push(path) }
        }
    }
    let mut found = Vec::new();
    look(&here.join("src"), &mut found);
    let names: BTreeSet<_> = found.iter().map(|path| files::from(&here.join("src"), path)).filter(|name| !name.starts_with("tests/")).collect();
    assert_eq!(names, source::files().map(|(name, _)| name.to_string()).collect());
    assert!(source::manifest().contains(&format!("version = \"{}\"", env!("CARGO_PKG_VERSION"))));
}

// ---- Reading and writing, and other programs ----

#[test]
fn json() {
    let read = |text| json::read(text).map(|value| value.pretty().split_whitespace().collect::<String>());
    for text in ["[]", "{}", "[1,-2.5,true,null,\"a\"]", "{\"a\":{\"b\":[\"あ🗡\"]}}"] {
        assert_eq!(read(text).as_deref(), Some(text));
    }
    assert_eq!(read(r#" "\u3042\ud83d\udde1\n\"\\\/" "#).as_deref(), Some(r#""あ🗡\n\"\\/""#));
    for text in ["", "[", "[1,]", "{\"a\"}", "{a:1}", "\"a", "nul", "1 2", "\"\\ud83d\"", "\"\\x\""] {
        assert_eq!(read(text), None, "{text}");
    }
    // JSON has neither ∞ nor a value that is not a number. TOML has both
    let odd = Value::List([f64::NAN, f64::INFINITY, -f64::INFINITY, 0.5].map(Value::Number).into());
    assert_eq!((odd.line(), read(&odd.pretty())), ("[null, null, null, 0.5]".into(), Some("[null,null,null,0.5]".into())));
    assert_eq!(odd.to_string(), "[nan, inf, -inf, 0.5]");
    assert_eq!(json::read(&"[".repeat(1_000_000)), None); // does not crash even if it is nested too deep
}

#[cfg(unix)]
#[test]
fn other_programs() {
    use crate::process::run;
    use std::io::ErrorKind;
    use std::process::Command;
    use std::time::Duration;

    let shell = |line: &str, patience| run(Command::new("sh").args(["-c", line]), patience);
    let long = Duration::from_secs(60);
    let said = shell("yes 1234567 | head -c 3000000; yes | head -c 3000000 >&2; exit 3", long).unwrap(); // does not get stuck even if a lot is written to both
    assert_eq!((said.out.len(), said.err.len(), said.status.code()), (3_000_000, 3_000_000, Some(3)));
    let start = std::time::Instant::now();
    let late = shell("sleep 50 & sleep 50; echo x", Duration::from_millis(100)).err().unwrap(); // stops what it started, and what that started too
    assert_eq!((late.kind(), start.elapsed() < Duration::from_secs(20)), (ErrorKind::TimedOut, true));
    assert_eq!(run(&mut Command::new("no-such-program"), long).err().unwrap().kind(), ErrorKind::NotFound);
}

#[test]
fn files_change_only_when_needed() {
    let scene = Scene::new();
    let path = scene.path("深い 所/a.txt");
    files::put(&path, b"1", false).unwrap();
    let date = || fs::metadata(&path).unwrap().modified().unwrap();
    let before = date();
    files::put(&path, b"1", false).unwrap();
    assert_eq!(date(), before);
    files::put(&path, b"2", false).unwrap();
    assert_eq!((fs::read(&path).unwrap(), scene.files("")), (b"2".to_vec(), vec!["深い 所/a.txt".to_string()])); // no temporary file is left
    fs::create_dir(scene.path("b")).unwrap();
    assert!(files::put(&scene.path("b"), b"1", false).is_err());
    assert_eq!(scene.files(""), ["深い 所/a.txt"]);
    files::remove(&scene.path("深い 所")).unwrap();
    files::remove(&scene.path("ない")).unwrap();
    assert_eq!(fs::read_dir(&scene.root).unwrap().count(), 1);
}
