//! volund forge (docs/spec.md, chapter 13). Builds with the real cargo

mod systems;

use crate::scene::{Scene, replaced};
use crate::value::Value;
use crate::{finish, only, summary, text, texts, told};
use std::fs::{self, File, FileTimes};
use std::ops::Deref;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

const NAME: &str = "鍛造 & Gain's (50%) #1; $HOME";
const SOURCE: &str = "src/lib.rs";
const BENT: &str = "x.tanh()"; // the place in the template that is rewritten to change the sound

/// Does what the test decided before and after rustc
const WRAPPER: &str = "#!/bin/sh\neval \"$BEFORE\"\n\"$@\" || exit\neval \"$AFTER\"\n";

/// A freshly made product. Only cargo's folder is handed on from the previous test, so that VOLUND is not compiled again and again
struct Shop {
    place: PathBuf,
    root: PathBuf,
    parent: Scene,
    product: Scene,
    _key: File, // once this is closed, another test can use the place
}

impl Deref for Shop {
    type Target = Scene;
    fn deref(&self) -> &Scene {
        &self.product
    }
}
impl Drop for Shop {
    fn drop(&mut self) {
        let _ = fs::rename(self.root.join("build/cargo"), self.place.join("cargo"));
    }
}

/// Borrows one free place
fn borrow() -> (PathBuf, File) {
    loop {
        for i in 1..=4 {
            let place = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("鍛造 の 場所 {i}"));
            fs::create_dir_all(&place).unwrap();
            let key = File::create(place.join("key")).unwrap();
            if key.try_lock().is_ok() {
                return (place, key);
            }
        }
        sleep(Duration::from_millis(20));
    }
}

/// A product made with volund new, with only the name changed
fn product(parent: &Scene) -> Scene {
    parent.json(&["new", "first-blade"], 0);
    let product = Scene { root: parent.path("first-blade") };
    product.edit("\"First Blade\"", &format!("\"{NAME}\""));
    product
}

type Made = [Option<Vec<u8>>; 2]; // CLAP and VST3

impl Shop {
    fn new() -> Shop {
        let (place, _key) = borrow();
        let parent = Scene { root: place.join("製品") };
        let _ = fs::remove_dir_all(&parent.root);
        fs::create_dir(&parent.root).unwrap();
        let product = product(&parent);
        let root = product.root.clone();
        fs::create_dir(root.join("build")).unwrap();
        let _ = fs::rename(place.join("cargo"), root.join("build/cargo")); // the first time, it is not there yet
        let wrapper = place.join("wrapped rustc");
        fs::write(&wrapper, WRAPPER).unwrap();
        fs::set_permissions(&wrapper, PermissionsExt::from_mode(0o755)).unwrap();
        Shop { place, root, parent, product, _key }
    }
    /// A forge that runs rustc through WRAPPER
    fn wrapped(&self, words: &[&str]) -> Command {
        let mut command = self.volund(&[&["forge", "--json"], words].concat());
        command.env("RUSTC_WRAPPER", self.place.join("wrapped rustc"));
        command
    }

    /// The contents of the files that were made
    fn made(&self, folder: &str) -> Made {
        let inside = format!("{folder}/{NAME}.vst3/Contents/{}-linux/{NAME}.so", std::env::consts::ARCH);
        [format!("{folder}/{NAME}.clap"), inside].map(|name| fs::read(self.path(&name)).ok())
    }
    fn ok(&self, words: &[&str]) -> Made {
        self.json(&[&["forge"], words].concat(), 0);
        self.made("build")
    }
    fn ok_wrapped(&self) -> Made {
        told(&mut self.wrapped(&[]), 0);
        self.made("build")
    }
    /// The result of a failed build with source
    fn wrong(&self, source: &str) -> Value {
        let good = self.text(SOURCE);
        self.put(SOURCE, source);
        let data = self.json(&["forge"], 4);
        self.put(SOURCE, good);
        data
    }

    /// What the last forge compiled
    fn compiled(&self) -> Vec<String> {
        let log = self.text("build/log/forge.log");
        log.lines().filter_map(|line| line.trim().strip_prefix("Compiling ")?.split(' ').next()).map(str::to_string).collect()
    }
    fn louder(&self) -> String {
        replaced(&self.text(SOURCE), BENT, &format!("{BENT} * 0.5"))
    }
}

/// Code, file, line
fn places(data: &Value) -> Vec<(&str, &str, usize)> {
    let place = |one| {
        let at = Value::at(one, "where");
        (text(one, "code"), text(at, "file"), at.at("line").whole().unwrap_or_default() as usize)
    };
    data.at("problems").list().iter().map(place).collect()
}
/// The number of the only line that contains part
fn line(source: &str, part: &str) -> usize {
    let lines: Vec<_> = source.lines().enumerate().filter(|(_, line)| line.contains(part)).collect();
    assert_eq!(lines.len(), 1, "{part}");
    lines[0].0 + 1
}
fn date(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}
fn set_date(path: &Path, date: SystemTime) {
    File::options().append(true).open(path).unwrap().set_times(FileTimes::new().set_modified(date)).unwrap();
}

// ---- What is rebuilt and what is not ----

#[test]
fn only_what_changed_is_rebuilt() {
    let shop = Shop::new();
    let first = shop.ok(&["--clean"]);
    assert!(first[0].is_some() && first[0] == first[1]);
    assert_eq!(shop.compiled(), ["volund", "first-blade"]);
    let source = shop.path(SOURCE);
    let (good, louder, before) = (shop.text(SOURCE), shop.louder(), date(&source));

    assert!(shop.ok(&[]) == first);
    assert!(shop.compiled().is_empty());
    shop.put(SOURCE, &louder);
    assert!(shop.ok(&[]) != first);
    assert_eq!(shop.compiled(), ["first-blade"]);
    shop.put(SOURCE, &good);
    set_date(&source, before); // go back to a file with an old date
    assert!(shop.ok(&[]) == first);

    shop.put("src/level.rs", "pub const LEVEL: f32 = 1.0;\n");
    shop.put(SOURCE, replaced(&louder, "0.5", "level::LEVEL") + "\nmod level;\n");
    let same = shop.ok(&[]);
    shop.put("src/level.rs", "pub const LEVEL: f32 = 0.5;\n");
    assert!(shop.ok(&[]) != same);
    assert_eq!(shop.compiled(), ["first-blade"]);

    shop.edit("0.1.0", "0.2.0");
    let made = shop.ok(&[]);
    assert!(made[0].as_ref().unwrap().windows(5).any(|part| part == b"0.2.0"));
}

/// Code shared between products is put into src/ through a link
#[test]
fn a_linked_folder() {
    let shop = Shop::new();
    let half = shop.put("shared/half.rs", "pub fn half(x: f32) -> f32 {\n    x * 0.5\n}\n");
    symlink(shop.path("shared"), shop.path("src/shared")).unwrap();
    shop.put(SOURCE, replaced(&shop.text(SOURCE), BENT, "half::half(x)") + "\n#[path = \"shared/half.rs\"]\nmod half;\n");
    let first = shop.ok(&[]);
    shop.put("shared/half.rs", "pub fn half(x: f32) -> f32 {\n    x * 0.25\n}\n");
    set_date(&half, SystemTime::UNIX_EPOCH); // when a file with an old date takes its place
    assert!(shop.ok(&[]) != first);
}

/// Puts back a Cargo.toml with an old date
#[test]
fn an_older_manifest() {
    let shop = Shop::new();
    let first = shop.ok(&[]);
    let (path, good) = (shop.path("Cargo.toml"), shop.text("Cargo.toml"));
    let before = date(&path);
    shop.put("Cargo.toml", replaced(&good, "[profile.release]", "[profile.release]\nopt-level = 1"));
    assert!(shop.ok(&[]) != first);
    shop.put("Cargo.toml", good);
    set_date(&path, before);
    assert!(shop.ok(&[]) == first);
}

#[test]
fn saving_during_the_build() {
    let shop = Shop::new();
    shop.ok_wrapped();
    let louder = shop.put("louder.rs", shop.louder());
    shop.put(SOURCE, shop.text(SOURCE) + "\n");
    let save = format!("case \"$*\" in *{SOURCE}*) cp \"{}\" \"{}\";; esac", louder.display(), shop.path(SOURCE).display());
    told(shop.wrapped(&[]).env("AFTER", save), 0);
    let stale = shop.made("build");
    let fresh = shop.ok_wrapped();
    assert!(fresh != stale);
    told(&mut shop.wrapped(&["--clean"]), 0);
    assert!(shop.made("build") == fresh);
}

/// If you edit the copy of VOLUND it made, the next forge puts it back. Files that only the previous version had are deleted too
#[test]
fn the_copy_of_volund() {
    let shop = Shop::new();
    let first = shop.ok(&[]);
    let (frame, old) = ("build/volund/src/runtime/frame.rs", "build/volund/src/runtime/old.rs");
    let good = shop.text(frame);
    shop.put(frame, replaced(&good, "AUTO_LIMIT_DB: f64 = 18.0;", "AUTO_LIMIT_DB: f64 = 12.0;"));
    shop.put(old, "");
    assert!(shop.ok(&[]) == first);
    assert_eq!((shop.text(frame), shop.path(old).exists()), (good, false));
}

#[test]
fn options() {
    let shop = Shop::new();
    shop.json(&["forge", "--format", "clap"], 0);
    assert_eq!(shop.made("build").map(|made| made.is_some()), [true, false]);
    let both = shop.ok(&[]);
    assert!(both[0] == both[1]);

    let data = shop.json(&["forge", "--debug"], 0);
    assert_eq!(text(data.at("files"), "clap"), format!("build/debug/{NAME}.clap"));
    assert!(shop.made("build/debug")[1].is_some() && shop.made("build/debug") != both && shop.made("build") == both);

    let other = shop.put("build/temper/report.html", ""); // made by another command
    assert!(shop.ok(&["--clean"]) == both); // even when rebuilt, not one byte differs
    assert_eq!(shop.compiled(), ["volund", "first-blade"]);
    assert_eq!((shop.path("build/debug").exists(), other.exists()), (false, true));
}

/// AAX, which cannot be made yet, and AU, which is only for macOS
#[test]
fn formats_that_are_skipped() {
    let shop = Shop::new();
    shop.put("volund.toml", shop.text("volund.toml") + "\n[formats]\nbuild = [\"clap\", \"au\", \"aax\"]\n");
    let data = shop.json(&["forge"], 0);
    let skipped = data.at("skipped").list();
    assert_eq!(texts(skipped, "code"), ["au", "aax"]);
    assert!(text(&skipped[0], "reason").contains("--target macos"), "{}", text(&skipped[0], "reason"));
    assert_eq!(shop.made("build").map(|made| made.is_some()), [true, false]);
    for words in [&["--format", "au", "aax"][..], &["--format", "vst3"], &["--target", "windows", "linux", "--format", "au"]] {
        assert_eq!(text(only(&shop.json(&[&["forge"], words].concat(), 2)), "code"), "usage", "{words:?}");
    }
}

/// After forge has run once, cargo can be used directly. If you change the settings and forget forge, it stops
#[test]
fn cargo_and_the_editor() {
    let shop = Shop::new();
    shop.ok(&[]);
    let check = || finish(shop.command("cargo").args(["check", "--quiet"]).env("CARGO_TERM_COLOR", "never"));
    let said = check();
    assert_eq!((said.code, &*said.err), (Some(0), ""));
    shop.git(&["init", "-q"]);
    let seen = finish(shop.command("git").args(["status", "--porcelain", "-uall"])).out;
    assert!(seen.contains("Cargo.lock") && !seen.contains("target/") && !seen.contains("build/"), "{seen}");

    shop.edit("0.1.0", "0.2.0");
    let said = check();
    assert!(said.code != Some(0) && said.err.contains("run volund forge to make build/volund.rs again"), "{}", said.err);
    shop.ok(&[]);
    assert_eq!(check().code, Some(0));
}

// ---- The contents of the files that were made ----

/// Neither the name of the person who built it nor the place of the folder stays in what is distributed
#[test]
fn nothing_about_this_computer() {
    let shop = Shop::new();
    let home = shop.parent.path("home of a person");
    let shared = "home of a person/shared";
    shop.parent.put(&format!("{shared}/Cargo.toml"), "[package]\nname = \"shared\"\nedition = \"2024\"\n");
    shop.parent.put(&format!("{shared}/src/lib.rs"), "#[inline(never)]\npub fn first(x: &[f32]) -> f32 {\n    x[0]\n}\n");
    let path = shop.parent.path(shared);
    let manifest = shop.text("Cargo.toml");
    shop.put("Cargo.toml", replaced(&manifest, "[dependencies]", &format!("[dependencies]\nshared = {{ path = {path:?} }}")));
    shop.put(SOURCE, replaced(&shop.text(SOURCE), BENT, "shared::first(&x.to_le_bytes().map(f32::from))"));
    let mut command = shop.volund(&["forge", "--json"]);
    let real = std::env::home_dir().unwrap();
    for (name, folder) in [("RUSTUP_HOME", ".rustup"), ("CARGO_HOME", ".cargo")] {
        command.env(name, std::env::var_os(name).unwrap_or(real.join(folder).into()));
    }
    told(command.env("HOME", &home), 0);
    let made = shop.made("build")[0].take().unwrap();
    let has = |text: &str| made.windows(text.len()).any(|part| part == text.as_bytes());
    assert!(has("volund/src/") && has("~/shared/src/lib.rs"));
    for place in [&shop.place, &home, &real, Path::new(env!("CARGO_MANIFEST_DIR"))] {
        assert!(!has(place.to_str().unwrap()), "{}", place.display());
    }
}

#[test]
fn only_the_entries_are_visible() {
    let shop = Shop::new();
    for (words, folder) in [(&["forge"][..], "build"), (&["forge", "--debug"], "build/debug")] {
        shop.json(words, 0);
        let said = finish(shop.command("nm").args(["-D", "--defined-only"]).arg(shop.path(&format!("{folder}/{NAME}.clap"))));
        let mut names: Vec<_> = said.out.lines().filter_map(|line| line.split_whitespace().last()).collect();
        names.sort_unstable();
        assert_eq!(names, ["GetPluginFactory", "ModuleEntry", "ModuleExit", "clap_entry"]);
    }
}

// ---- Reason and place of a failure ----

#[test]
fn compile_errors() {
    let shop = Shop::new();
    let good = shop.text(SOURCE);
    let old = "        self.z = [0.0; 2];";
    for (new, title) in [
        ("        self.z = nothing;", "cannot find value `nothing` in this scope [E0425]"),
        ("        self.z = [0.0; 3];", "mismatched types [E0308]"),
        ("        self.z = = [0.0; 2];", "expected expression, found `=`"),
        ("        let _ = |s: &Setup| drop(s.buffer::<String>(4));", "`String` cannot go into a `buffer` [E0277]"), // a rule inside VOLUND
    ] {
        let data = shop.wrong(&replaced(&good, old, new));
        assert_eq!(places(&data), [("compile", SOURCE, line(&good, old))], "{}", data.pretty());
        assert_eq!(text(only(&data), "title"), title);
    }
    shop.ok(&[]);
}

/// For macOS every product is built twice, for two kinds of CPU. A mistake in its build.rs is told once
#[test]
fn a_mistake_for_both_kinds_of_cpu() {
    let shop = Shop::new();
    // the second runs next to the first, so wait until both have begun: cargo starts nothing new after a failure
    shop.put("build.rs", "fn main() {\n    std::thread::sleep(std::time::Duration::from_secs(2));\n    eprintln!(\"no, not like this\");\n    std::process::exit(1);\n}\n");
    let data = shop.json(&["forge", "--target", "macos"], 4);
    let problem = only(&data);
    assert!(text(problem, "title").starts_with("failed to run custom build command") && text(problem, "found").contains("no, not like this"), "{}", data.pretty());
}

/// The fix the compiler suggests is passed on too. A mere explanation is not presented as a fix
#[test]
fn advice_from_the_compiler() {
    let shop = Shop::new();
    let good = shop.text(SOURCE);
    let data = shop.wrong(&good.replace("TAU", "TAUX"));
    assert_eq!(text(only(&data), "fix"), "a similar name exists in the module: TAU");
    let data = shop.wrong(&replaced(&good, "volund::plugin!(FirstBlade)", "volund::plugin!(u8)"));
    assert_eq!((text(only(&data), "title"), only(&data).at("fix")), ("`u8` has no audio processing [E0277]", &Value::Null));
}

#[test]
fn the_macro() {
    let shop = Shop::new();
    let (good, call) = (shop.text(SOURCE), "volund::plugin!(FirstBlade);");
    let data = shop.wrong(&replaced(&good, call, ""));
    assert_eq!((places(&data), text(only(&data), "title")), (vec![("link", SOURCE, 0)], "volund::plugin! is missing"));
    let twice = format!("{good}{call}\n");
    let data = shop.wrong(&twice);
    let last = twice.lines().count();
    assert!([last - 1, last].map(|line| ("compile", SOURCE, line)).contains(&places(&data)[0]) && places(&data).len() == 1); // which of the two it points to is up to the compiler
    assert!(text(only(&data), "title").contains("already defined"));
}

#[test]
fn an_undefined_function() {
    let shop = Shop::new();
    let outside = "unsafe extern \"C\" {\n    fn missing(x: f32) -> f32;\n}";
    let source = replaced(&shop.text(SOURCE), "#![forbid(unsafe_code)]", outside);
    let data = shop.wrong(&replaced(&source, BENT, "unsafe { missing(x) }"));
    let title = text(only(&data), "title");
    assert_eq!(text(only(&data), "code"), "link");
    assert!(title.contains("undefined symbol: missing") || title.contains("undefined reference to `missing'"), "{title}");
}

#[test]
fn missing_tools() {
    let shop = Shop::new();
    let from = |command: &str| finish(shop.command("sh").args(["-c", command])).out.trim().to_string();
    let tools = shop.path("tools");
    fs::create_dir(&tools).unwrap();
    symlink(from("command -v git"), tools.join("git")).unwrap();
    let forge = || {
        let mut command = shop.volund(&["forge", "--json"]);
        command.env("PATH", &tools).env("CARGO_HOME", &tools);
        told(&mut command, 3)
    };
    let data = forge();
    assert_eq!(text(only(&data), "title"), "Rust is not installed");
    assert!(text(only(&data), "fix").contains("rustup.rs"));
    told(shop.volund(&["forge", "--json"]).env("CARGO", "no-such-cargo"), 3);

    let real = from("rustc --print sysroot");
    for name in ["cargo", "rustc"] {
        symlink(format!("{real}/bin/{name}"), tools.join(name)).unwrap();
    }
    told(shop.volund(&["forge", "--json"]).env("PATH", &tools).env("CARGO_HOME", &tools), 0); // nothing but Rust is needed
    let good = shop.text("volund.toml");
    shop.put("volund.toml", format!("{good}\n[build]\nlinker = \"system\"\n"));
    let data = forge();
    assert_eq!(text(only(&data), "found"), "linker `cc` not found");
    assert!(text(only(&data), "fix").contains("apt install gcc"));
    shop.json(&["forge"], 0); // with cc, the tools of this computer can build it too
    shop.put("volund.toml", good);

    let old = "#!/bin/sh\n[ \"$1\" = --version ] && echo \"cargo 1.88.0 (873a06493 2025-05-10)\" && exit\necho \"error: feature edition2024 is required\" >&2; exit 101\n";
    let old = shop.put("tools/old cargo", old);
    fs::set_permissions(&old, PermissionsExt::from_mode(0o755)).unwrap();
    let data = told(shop.volund(&["forge", "--json"]).env("CARGO", old), 3);
    assert_eq!((text(only(&data), "found"), text(only(&data), "expected")), ("cargo 1.88.0 (873a06493 2025-05-10)", "1.91 or newer"));

    told(shop.volund(&["forge", "--json"]).env_remove("PATH"), 0); // without the environment variable, the usual place is searched
}

// ---- Putting it where the DAW looks (--install) ----

/// All the files below a folder of the user, with their contents
fn inside(shop: &Shop, folder: &str) -> Vec<(String, Vec<u8>)> {
    if !shop.path(folder).exists() {
        return Vec::new();
    }
    shop.files(folder).into_iter().map(|name| (name.clone(), fs::read(shop.path(&format!("{folder}/{name}"))).unwrap())).collect()
}
/// Runs forge for a user whose home is `home`, with the Rust of this computer
fn forge_at(shop: &Shop, words: &[&str], home: Option<&str>) -> Command {
    let mut command = shop.volund(&[&["forge", "--json"], words].concat());
    let real = std::env::home_dir().unwrap();
    for (name, folder) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
        command.env(name, std::env::var_os(name).map_or(real.join(folder), PathBuf::from));
    }
    match home {
        Some(home) => command.env("HOME", shop.path(home)),
        None => command.env_remove("HOME"),
    };
    command
}
fn install(shop: &Shop, words: &[&str], code: i32) -> Value {
    told(&mut forge_at(shop, words, Some("home")), code)
}

#[test]
fn installing() {
    let shop = Shop::new();
    fs::create_dir(shop.path("home")).unwrap();
    shop.put("home/.vst3/Other.vst3/Contents/x86_64-linux/Other.so", "of someone else");
    let other = inside(&shop, "home");
    let data = install(&shop, &["--install"], 0);
    let there = |name: &str| [format!("home/.clap/{name}.clap"), format!("home/.vst3/{name}.vst3")].map(|path| shop.path(&path).display().to_string());
    assert_eq!(summary(&data), format!("installed {}. Have your DAW scan its plug-ins again", there(NAME).join(", ")));
    assert_eq!(["installed/clap", "installed/vst3"].map(|key| text(data.at("files"), key).to_string()), there(NAME));
    assert_eq!(text(data.at("files"), "clap"), format!("build/{NAME}.clap"));
    // the same files as in build/, and what others put there is still there
    let same = |name: &str| {
        let bundle = inside(&shop, &format!("home/.vst3/{name}.vst3"));
        assert!(bundle.len() == 1 && bundle == inside(&shop, &format!("build/{name}.vst3")));
        assert_eq!(inside(&shop, "home/.clap"), [(format!("{name}.clap"), fs::read(shop.path(&format!("build/{name}.clap"))).unwrap())]);
        assert!(inside(&shop, "home").contains(&other[0]));
    };
    same(NAME);

    // another build takes its place, even with another id. Under another name, the earlier one goes
    shop.edit("com.example.first-blade", "com.example.second-blade");
    fs::remove_file(shop.path("volund.lock")).unwrap();
    shop.put(SOURCE, shop.louder());
    install(&shop, &["--install"], 0);
    same(NAME);
    shop.edit(&format!("\"{NAME}\""), "\"Second Blade\"");
    install(&shop, &["--install", "--format", "clap"], 0); // only this format, so the other one stays
    assert!(shop.path(&format!("home/.vst3/{NAME}.vst3")).exists() && !shop.path(&format!("home/.clap/{NAME}.clap")).exists());
    install(&shop, &["--install"], 0);
    same("Second Blade");
    assert_eq!(inside(&shop, "home").len(), 3);

    // it is taken out, and only it
    let data = install(&shop, &["--uninstall"], 0);
    assert_eq!(summary(&data), format!("removed {}", there("Second Blade").join(", ")));
    assert_eq!(inside(&shop, "home"), other);
    assert_eq!(summary(&install(&shop, &["--uninstall"], 0)), "nothing was installed");
}

/// Nothing of someone else is overwritten or deleted, also when it took the place of one that was put there
#[test]
fn a_plugin_of_someone_else() {
    let shop = Shop::new();
    let theirs = format!("home/.vst3/{NAME}.vst3/Contents/x86_64-linux/{NAME}.so");
    shop.put(&theirs, "of someone else");
    let data = install(&shop, &["--install"], 2);
    assert_eq!(text(only(&data), "title"), format!("another plug-in named {NAME} is already there"));
    assert_eq!(inside(&shop, "home").len(), 1); // the CLAP was not copied either
    install(&shop, &["--install", "--format", "clap"], 0);

    shop.put(&format!("home/.clap/{NAME}.clap"), "of someone else too");
    shop.edit(&format!("\"{NAME}\""), "\"Second Blade\"");
    install(&shop, &["--install"], 0);
    assert_eq!((shop.text(&theirs), shop.text(&format!("home/.clap/{NAME}.clap"))), ("of someone else".to_string(), "of someone else too".to_string()));
    install(&shop, &["--uninstall"], 0);
    assert_eq!(inside(&shop, "home").len(), 2);
}

#[test]
fn installing_goes_wrong() {
    let shop = Shop::new();
    let data = told(&mut forge_at(&shop, &["--install"], None), 2);
    assert!(text(only(&data), "title").contains("HOME is missing"), "{}", data.pretty());
    shop.put("home", "a file, not a folder");
    let data = install(&shop, &["--install"], 4);
    assert_eq!((text(only(&data), "code"), text(only(&data), "fix")), ("file", "if a DAW is using the plug-in, close it and try again"));
    for words in [["--install", "--target"], ["--install", "--uninstall"]] {
        let words = [&words[..], if words[1] == "--target" { &["linux"] } else { &[] }].concat();
        assert_eq!(shop.run(&[&["forge"], &words[..]].concat()).code, Some(2));
    }
}

/// A link in the folder that points to build/ stays a link
#[test]
fn a_link_to_the_build() {
    let shop = Shop::new();
    shop.ok(&[]);
    let link = shop.path(&format!("home/.clap/{NAME}.clap"));
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    symlink(shop.path(&format!("build/{NAME}.clap")), &link).unwrap();
    install(&shop, &["--install"], 0);
    assert!(link.is_symlink() && shop.made("build")[0].is_some());
    install(&shop, &["--uninstall"], 0);
    assert!(link.symlink_metadata().is_err() && shop.made("build")[0].is_some());
}

#[test]
fn a_wrong_manifest() {
    let shop = Shop::new();
    let good = shop.text("Cargo.toml");
    let broken = |old: &str, new: &str| {
        shop.put("Cargo.toml", replaced(&good, old, new));
        let data = shop.json(&["forge"], 4);
        shop.put("Cargo.toml", &good);
        data.at("problems").list()[0].clone()
    };
    let problem = broken("edition = \"2024\"", "edition = ");
    let at = problem.at("where");
    assert_eq!((text(&problem, "code"), text(at, "file"), at.at("line").whole()), ("cargo", "Cargo.toml", Some(line(&good, "edition") as i64)));
    assert!(text(&broken("crate-type = [\"cdylib\"]", ""), "fix").contains("crate-type = [\"cdylib\"]"));
    assert!(text(&broken("codegen-units = 1", "codegen-units = 1\npanic = \"abort\""), "title").contains("panic = \"abort\""));
    fs::remove_file(shop.path("Cargo.toml")).unwrap();
    assert_eq!(text(&shop.json(&["forge"], 4).at("problems").list()[0], "code"), "cargo");
    shop.put("Cargo.toml", good);
    let source = shop.text(SOURCE);
    fs::remove_file(shop.path(SOURCE)).unwrap();
    let data = shop.json(&["forge"], 4);
    assert!(text(&data.at("problems").list()[0], "found").contains(SOURCE), "{}", data.pretty());
    shop.put(SOURCE, source);
    shop.ok(&[]);
}

/// It builds even if a folder above has a Cargo.toml
#[test]
fn inside_another_project() {
    let shop = Shop::new();
    shop.parent.put("Cargo.toml", "[workspace]\nmembers = [\"other\"]\n");
    shop.ok(&[]);
}

#[test]
fn dates_in_the_future() {
    let shop = Shop::new();
    let good = shop.ok(&[]);
    for name in [SOURCE, "Cargo.toml", "build/volund.rs"] {
        set_date(&shop.path(name), SystemTime::now() + Duration::from_secs(3 * 24 * 3600));
    }
    assert!(shop.ok(&[]) == good);
    shop.put(SOURCE, shop.louder());
    assert!(shop.ok(&[]) != good);
}

/// The name of the place does not affect what is made
#[test]
fn hard_names() {
    let mut shop = Shop::new();
    let first = shop.ok(&[]);
    for name in ["a\"b;c [2026] *?", "a\\b ${HOME} #1 'x' &~", "100%"] {
        let next = shop.parent.path(name);
        fs::rename(&shop.product.root, &next).unwrap();
        shop.product.root = next;
        if name.contains('%') && shop.run(&["forge", "--quiet"]).code == Some(4) {
            assert!(text(only(&shop.json(&["forge"], 4)), "fix").contains('%')); // lld cannot write to a place with % in it
            continue;
        }
        assert!(shop.ok(&[]) == first, "{name}");
    }
}

#[test]
fn a_file_instead_of_the_folder() {
    let shop = Shop::new();
    fs::rename(shop.path("build"), shop.path("kept")).unwrap();
    shop.put("build", "");
    let data = shop.json(&["forge"], 4);
    assert_eq!(places(&data), [("file", shop.path("build").to_str().unwrap(), 0)]);
    fs::remove_file(shop.path("build")).unwrap();
    fs::rename(shop.path("kept"), shop.path("build")).unwrap();
}

#[test]
fn a_failed_check_stops_everything() {
    let shop = Shop::new();
    shop.edit("0.1.0", "いち");
    shop.json(&["forge"], 2);
    assert!(!shop.path("build/volund.rs").exists());
}

// ---- Stopping halfway does not break the next run ----

/// Leaves the file that should have been finished half-written
const HALF: &str =
    "for o; do case \"$o\" in --out-dir) next=1;; *) [ -n \"$next\" ] && echo half > \"$o/libfirst_blade.so\"; next=;; esac; done";

fn start(command: &mut Command) -> Child {
    command.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap()
}
/// Sends forge a signal in the middle of the compilation that contains during. Returns the exit code
fn stop(shop: &Shop, signal: &str, during: &str) -> Option<i32> {
    let begun = shop.path("begun");
    let _ = fs::remove_file(&begun);
    let half = format!("case \"$*\" in *\"{during}\"*) {HALF}; : > \"{}\"; sleep 1;; esac", begun.display());
    let mut child = start(shop.wrapped(&[]).env("BEFORE", half));
    while !begun.exists() && child.try_wait().unwrap().is_none() {
        sleep(Duration::from_millis(5));
    }
    assert!(Command::new("kill").args([signal, &child.id().to_string()]).status().unwrap().success());
    child.wait().unwrap().code()
}

#[test]
fn stopped_while_compiling() {
    let shop = Shop::new();
    let (good, source) = (shop.ok_wrapped(), shop.text(SOURCE));
    for (signal, code) in [("-INT", Some(130)), ("-TERM", Some(130)), ("-KILL", None)] {
        shop.put(SOURCE, format!("{source}\n"));
        assert_eq!(stop(&shop, signal, SOURCE), code, "{signal}");
        // what is left when it was stopped just before the replacement
        let left = [format!("build/{NAME}.clap.1.tmp"), format!("build/{NAME}.vst3/Contents/{NAME}.so.1.tmp")];
        left.iter().for_each(|name| drop(shop.put(name, "half")));
        assert!(shop.ok_wrapped() == good, "{signal}");
        assert!(left.iter().all(|name| !shop.path(name).exists()));
    }
}

/// While VOLUND is being built
#[test]
fn stopped_in_the_first_build() {
    let shop = Shop::new();
    fs::remove_dir_all(shop.path("build")).unwrap();
    assert_eq!(stop(&shop, "-KILL", "crate-name volund"), None);
    shop.ok_wrapped();
}

/// When memory runs short, for example, the OS stops only one of them
#[test]
fn only_cargo_or_rustc_is_killed() {
    let shop = Shop::new();
    let (good, source) = (shop.ok_wrapped(), shop.text(SOURCE));
    for target in ["$PPID", "$$"] {
        shop.put(SOURCE, format!("{source}\n"));
        let kill = format!("case \"$*\" in *{SOURCE}*) {HALF}; kill -9 {target}; exit 1;; esac");
        let data = told(shop.wrapped(&[]).env("BEFORE", kill), 4);
        assert!(!data.at("problems").list().is_empty());
        assert!(shop.ok_wrapped() == good, "{target}");
    }
}

#[test]
fn several_at_once() {
    let shop = Shop::new();
    let folder = Scene { root: shop.parent.path("もう 1 つの製品") };
    fs::create_dir(&folder.root).unwrap();
    let other = product(&folder);
    let children: Vec<_> = [&shop.product, &other, &shop.product].iter().map(|one| start(&mut one.volund(&["forge"]))).collect();
    for mut child in children {
        assert_eq!(child.wait().unwrap().code(), Some(0));
    }
    let made = |at: &Scene| fs::read(at.path(&format!("build/{NAME}.clap"))).unwrap();
    assert!(made(&shop) == made(&other));
}
