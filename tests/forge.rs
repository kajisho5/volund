//! volund forge（docs/spec.md 13 章）。本物の cargo で作る

mod systems;

use crate::scene::{Scene, replaced};
use crate::value::Value;
use crate::{finish, only, text, texts, told};
use std::fs::{self, File, FileTimes};
use std::ops::Deref;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

const NAME: &str = "鍛造 & Gain's (50%) #1; $HOME";
const SOURCE: &str = "src/lib.rs";
const BENT: &str = "x.tanh()"; // ひな形の中で、音を変えるために書き換える所

/// rustc の前と後に、試験が決めたことをする
const WRAPPER: &str = "#!/bin/sh\neval \"$BEFORE\"\n\"$@\" || exit\neval \"$AFTER\"\n";

/// 作りたての製品。cargo の置き場だけは前の試験から引き継いで、VOLUND を何度もコンパイルしない
struct Shop {
    place: PathBuf,
    root: PathBuf,
    parent: Scene,
    product: Scene,
    _key: File, // 閉じると、ほかの試験がこの場所を使える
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

/// 空いている場所を 1 つ借りる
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

/// volund new で作り、名前だけ変えた製品
fn product(parent: &Scene) -> Scene {
    parent.json(&["new", "first-blade"], 0);
    let product = Scene { root: parent.path("first-blade") };
    product.edit("\"First Blade\"", &format!("\"{NAME}\""));
    product
}

type Made = [Option<Vec<u8>>; 2]; // CLAP と VST3

impl Shop {
    fn new() -> Shop {
        let (place, _key) = borrow();
        let parent = Scene { root: place.join("製品") };
        let _ = fs::remove_dir_all(&parent.root);
        fs::create_dir(&parent.root).unwrap();
        let product = product(&parent);
        let root = product.root.clone();
        fs::create_dir(root.join("build")).unwrap();
        let _ = fs::rename(place.join("cargo"), root.join("build/cargo")); // 初めてなら、まだない
        let wrapper = place.join("wrapped rustc");
        fs::write(&wrapper, WRAPPER).unwrap();
        fs::set_permissions(&wrapper, PermissionsExt::from_mode(0o755)).unwrap();
        Shop { place, root, parent, product, _key }
    }
    /// WRAPPER を通して rustc を動かす forge
    fn wrapped(&self, words: &[&str]) -> Command {
        let mut command = self.volund(&[&["forge", "--json"], words].concat());
        command.env("RUSTC_WRAPPER", self.place.join("wrapped rustc"));
        command
    }

    /// できたファイルの中身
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
    /// source でビルドに失敗した結果
    fn wrong(&self, source: &str) -> Value {
        let good = self.text(SOURCE);
        self.put(SOURCE, source);
        let data = self.json(&["forge"], 4);
        self.put(SOURCE, good);
        data
    }

    /// 最後の forge がコンパイルしたもの
    fn compiled(&self) -> Vec<String> {
        let log = self.text("build/log/forge.log");
        log.lines().filter_map(|line| line.trim().strip_prefix("Compiling ")?.split(' ').next()).map(str::to_string).collect()
    }
    fn louder(&self) -> String {
        replaced(&self.text(SOURCE), BENT, &format!("{BENT} * 0.5"))
    }
}

/// 番号、ファイル、行
fn places(data: &Value) -> Vec<(&str, &str, usize)> {
    let place = |one| {
        let at = Value::at(one, "where");
        (text(one, "code"), text(at, "file"), at.at("line").whole().unwrap_or_default() as usize)
    };
    data.at("problems").list().iter().map(place).collect()
}
/// part を含む、ただ 1 つの行の番号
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

// ---- 何を作り直し、何を作り直さないか ----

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
    set_date(&source, before); // 日付の古いファイルに戻す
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

/// 製品どうしで分け合うコードを、リンクで src/ に入れる
#[test]
fn a_linked_folder() {
    let shop = Shop::new();
    let half = shop.put("shared/half.rs", "pub fn half(x: f32) -> f32 {\n    x * 0.5\n}\n");
    symlink(shop.path("shared"), shop.path("src/shared")).unwrap();
    shop.put(SOURCE, replaced(&shop.text(SOURCE), BENT, "half::half(x)") + "\n#[path = \"shared/half.rs\"]\nmod half;\n");
    let first = shop.ok(&[]);
    shop.put("shared/half.rs", "pub fn half(x: f32) -> f32 {\n    x * 0.25\n}\n");
    set_date(&half, SystemTime::UNIX_EPOCH); // 日付の古いファイルに差し替えたとき
    assert!(shop.ok(&[]) != first);
}

/// Cargo.toml を、日付の古いものに戻す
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

/// 作った VOLUND の写しに手を入れても、次の forge が元に戻す。前のバージョンにだけあったファイルも消す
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

    let other = shop.put("build/temper/report.html", ""); // ほかのコマンドが作ったもの
    assert!(shop.ok(&["--clean"]) == both); // 作り直しても、1 バイトも違わない
    assert_eq!(shop.compiled(), ["volund", "first-blade"]);
    assert_eq!((shop.path("build/debug").exists(), other.exists()), (false, true));
}

/// まだ作れない AAX と、macOS 用だけの AU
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

/// forge を 1 度動かしたら、あとは cargo を直接使える。設定を変えたのに forge を忘れると、止まる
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
    assert!(said.code != Some(0) && said.err.contains("volund forge で build/volund.rs を作り直す"), "{}", said.err);
    shop.ok(&[]);
    assert_eq!(check().code, Some(0));
}

// ---- できたファイルの中身 ----

/// 作った人の名前や、フォルダの場所が、配るものに残らない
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

// ---- 失敗したときの、理由と場所 ----

#[test]
fn compile_errors() {
    let shop = Shop::new();
    let good = shop.text(SOURCE);
    let old = "        self.z = [0.0; 2];";
    for (new, title) in [
        ("        self.z = nothing;", "cannot find value `nothing` in this scope [E0425]"),
        ("        self.z = [0.0; 3];", "mismatched types [E0308]"),
        ("        self.z = = [0.0; 2];", "expected expression, found `=`"),
        ("        let _ = |s: &Setup| drop(s.buffer::<String>(4));", "`String` は、`buffer` に入れられない [E0277]"), // VOLUND の中の決まり
    ] {
        let data = shop.wrong(&replaced(&good, old, new));
        assert_eq!(places(&data), [("compile", SOURCE, line(&good, old))], "{}", data.pretty());
        assert_eq!(text(only(&data), "title"), title);
    }
    shop.ok(&[]);
}

/// コンパイラが勧める直し方も伝える。ただの説明は、直し方として出さない
#[test]
fn advice_from_the_compiler() {
    let shop = Shop::new();
    let good = shop.text(SOURCE);
    let data = shop.wrong(&good.replace("TAU", "TAUX"));
    assert_eq!(text(only(&data), "fix"), "a similar name exists in the module: TAU");
    let data = shop.wrong(&replaced(&good, "volund::plugin!(FirstBlade)", "volund::plugin!(u8)"));
    assert_eq!((text(only(&data), "title"), only(&data).at("fix")), ("`u8` に、音の処理がない [E0277]", &Value::Null));
}

#[test]
fn the_macro() {
    let shop = Shop::new();
    let (good, call) = (shop.text(SOURCE), "volund::plugin!(FirstBlade);");
    let data = shop.wrong(&replaced(&good, call, ""));
    assert_eq!((places(&data), text(only(&data), "title")), (vec![("link", SOURCE, 0)], "volund::plugin! がない"));
    let twice = format!("{good}{call}\n");
    let data = shop.wrong(&twice);
    let last = twice.lines().count();
    assert!([last - 1, last].map(|line| ("compile", SOURCE, line)).contains(&places(&data)[0]) && places(&data).len() == 1); // どちらを指すかは、コンパイラ次第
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
    assert_eq!(text(only(&data), "title"), "Rust がない");
    assert!(text(only(&data), "fix").contains("rustup.rs"));
    told(shop.volund(&["forge", "--json"]).env("CARGO", "no-such-cargo"), 3);

    let real = from("rustc --print sysroot");
    for name in ["cargo", "rustc"] {
        symlink(format!("{real}/bin/{name}"), tools.join(name)).unwrap();
    }
    told(shop.volund(&["forge", "--json"]).env("PATH", &tools).env("CARGO_HOME", &tools), 0); // Rust のほかには、何も要らない
    let good = shop.text("volund.toml");
    shop.put("volund.toml", format!("{good}\n[build]\nlinker = \"system\"\n"));
    let data = forge();
    assert_eq!(text(only(&data), "found"), "linker `cc` not found");
    assert!(text(only(&data), "fix").contains("apt install gcc"));
    shop.json(&["forge"], 0); // cc があれば、この PC の道具でも作れる
    shop.put("volund.toml", good);

    let old = "#!/bin/sh\n[ \"$1\" = --version ] && echo \"cargo 1.88.0 (873a06493 2025-05-10)\" && exit\necho \"error: feature edition2024 is required\" >&2; exit 101\n";
    let old = shop.put("tools/old cargo", old);
    fs::set_permissions(&old, PermissionsExt::from_mode(0o755)).unwrap();
    let data = told(shop.volund(&["forge", "--json"]).env("CARGO", old), 3);
    assert_eq!((text(only(&data), "found"), text(only(&data), "expected")), ("cargo 1.88.0 (873a06493 2025-05-10)", "1.91 以上"));

    told(shop.volund(&["forge", "--json"]).env_remove("PATH"), 0); // 環境変数がないときは、ふつうの場所を見る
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

/// 上のフォルダに Cargo.toml があっても、ビルドできる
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

/// 置き場所の名前は、できるものに影響しない
#[test]
fn hard_names() {
    let mut shop = Shop::new();
    let first = shop.ok(&[]);
    for name in ["a\"b;c [2026] *?", "a\\b ${HOME} #1 'x' &~", "100%"] {
        let next = shop.parent.path(name);
        fs::rename(&shop.product.root, &next).unwrap();
        shop.product.root = next;
        if name.contains('%') && shop.run(&["forge", "--quiet"]).code == Some(4) {
            assert!(text(only(&shop.json(&["forge"], 4)), "fix").contains('%')); // lld は、% の入った場所に書けない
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

// ---- 途中で止めても、次に壊れない ----

/// できあがるはずのファイルを、書きかけのまま残す
const HALF: &str =
    "for o; do case \"$o\" in --out-dir) next=1;; *) [ -n \"$next\" ] && echo half > \"$o/libfirst_blade.so\"; next=;; esac; done";

fn start(command: &mut Command) -> Child {
    command.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap()
}
/// during を含むコンパイルの途中で、forge に合図を送る。戻り値は終了コード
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
        // 置き換える直前に止められたときの残り
        let left = [format!("build/{NAME}.clap.1.tmp"), format!("build/{NAME}.vst3/Contents/{NAME}.so.1.tmp")];
        left.iter().for_each(|name| drop(shop.put(name, "half")));
        assert!(shop.ok_wrapped() == good, "{signal}");
        assert!(left.iter().all(|name| !shop.path(name).exists()));
    }
}

/// VOLUND を作っている途中
#[test]
fn stopped_in_the_first_build() {
    let shop = Shop::new();
    fs::remove_dir_all(shop.path("build")).unwrap();
    assert_eq!(stop(&shop, "-KILL", "crate-name volund"), None);
    shop.ok_wrapped();
}

/// メモリが足りないときなどに、OS が 1 つだけを止める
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
