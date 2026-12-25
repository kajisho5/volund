//! volund temper（docs/spec.md 15 章）。わざと壊した見本が狙った番号で落ち、正しい見本が全部通るか
//!
//! F01 と F02 は、公式の検査道具が PATH か環境変数（VOLUND_CLAP_VALIDATOR・VOLUND_VST3_VALIDATOR）で見つかるときだけ試す

use crate::scene::{Scene, replaced};
#[cfg(target_os = "linux")]
use crate::{scene::between, terminal::answer};
use crate::value::Value;
use crate::{finish, json, only, summary, text, texts, told};
use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// ホストが見る項目の全部。S02（ほかのレートでも同じことを見る）のほか
const HOST: &str = "S01,S03,S04,S05,S06,S07,S08,S09,S10,S11,S12,S13,S16,S17,S18,S19,P01,P02,P03,P06,R01,R05,U02,U04";
/// VOLUND で作っていないプラグインと、つまみを自分で動かす製品では、見られない
const REPLAY: [&str; 3] = ["S16", "S17", "S18"];
/// VOLUND で作っていないプラグインでは、窓の中も見られない
const WINDOW: [&str; 2] = ["U02", "U04"];
/// メモリの確保を数えられるのは、まだ Linux だけ
pub const UNCOUNTED: &[&str] = if cfg!(target_os = "linux") { &[] } else { &["R01", "R05"] };
const NAME: &str = "Temper Test";

const SETTINGS: &str = r#"
[plugin]
id = "com.example.temper"
name = "Temper Test"
version = "0.1.0"
summary = "test"
features = ["utility"]

[maker]
name = "Example Audio"
code = "Exmp"

[frame]
mix = true
output = true

[[param]]
id = "drive"
name = "Drive"
help = "音量を変える"
min = -12.0
max = 12.0
default = 0.0
unit = "dB"

[[param]]
id = "size"
name = "Size"
help = "先読みの長さを変える"
min = 1.0
max = 20.0
default = 10.0
unit = "ms"
curve = "log"
restart = true

[[param]]
id = "shape"
name = "Shape"
help = "丸め方を選ぶ"
steps = ["Soft", "Hard"]
default = "Soft"
"#;

// ---- 見本を作る ----

struct Samples {
    root: PathBuf,
    _key: File, // 閉じると、ほかの cargo test が、ここを使える
}

/// 全部の見本を 1 度だけビルドして、それぞれの製品の build/ に置く。変わっていないものは、前に作ったものを使う
static SAMPLES: LazyLock<Samples> = LazyLock::new(|| {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("検査 の 見本");
    fs::create_dir_all(&root).unwrap();
    let key = File::create(root.join("key")).unwrap();
    key.lock().unwrap();

    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sources = here.join("tests/temper/products");
    let mut names: Vec<String> = fs::read_dir(&sources).unwrap().map(|one| one.unwrap().path().file_stem().unwrap().to_str().unwrap().to_string()).collect();
    names.retain(|name| name != "delay" && name != "raw");
    names.sort();
    names.extend(broken_raw().into_iter().chain(["raw_none", "same_number", "paged", "metered", "window_lost", "window_long", "window_strange", "first", "next_same", "next_late", "next_other"]).map(str::to_string));
    for name in &names {
        make(&root.join(name), name, &sources, here);
    }
    let project = Scene { root };
    put(&project, "Cargo.toml", &format!("[workspace]\nmembers = {names:?}\nresolver = \"3\"\n"));
    let said = finish(project.command("cargo").args(["build", "--release", "--quiet"]));
    assert_eq!(said.code, Some(0), "{}", said.err);
    for name in &names {
        let made = project.path(&format!("target/release/{}{name}{}", env::consts::DLL_PREFIX, env::consts::DLL_SUFFIX));
        for place in programs() {
            let place = project.path(&format!("{name}/build/{place}"));
            fs::create_dir_all(place.parent().unwrap()).unwrap();
            let _ = fs::remove_file(&place);
            fs::hard_link(&made, &place).unwrap();
            if cfg!(target_os = "macos") {
                fs::write(place.parent().unwrap().with_file_name("Info.plist"), BUNDLE.replace('@', NAME)).unwrap();
            }
        }
    }
    Samples { root: std::mem::take(&mut std::mem::ManuallyDrop::new(project).root), _key: key }
});

/// この PC の名前。forge の --target で選ぶもの
fn here() -> &'static str {
    match (env::consts::OS, env::consts::ARCH) {
        ("windows", "aarch64") => "windows-arm",
        ("linux", "aarch64") => "linux-arm",
        (os, _) => os,
    }
}
/// この PC 用のプラグインの、プログラムが入っているファイル。CLAP と VST3
fn programs() -> [String; 2] {
    let cpu = if cfg!(all(windows, target_arch = "aarch64")) { "arm64" } else { env::consts::ARCH };
    match env::consts::OS {
        "macos" => ["clap", "vst3"].map(|format| format!("{NAME}.{format}/Contents/MacOS/{NAME}")),
        "windows" => [format!("{NAME}.clap"), format!("{NAME}.vst3/Contents/{cpu}-win/{NAME}.vst3")],
        _ => [format!("{NAME}.clap"), format!("{NAME}.vst3/Contents/{cpu}-linux/{NAME}.so")],
    }
}
/// macOS が、フォルダを 1 つのプラグインとして開くための表
const BUNDLE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n<key>CFBundleExecutable</key><string>@</string>\n\
    <key>CFBundleIdentifier</key><string>com.example.temper</string>\n<key>CFBundlePackageType</key><string>BNDL</string>\n</dict></plist>\n";

/// 中身が同じなら触らない。cargo が作り直さないように
fn put(scene: &Scene, name: &str, text: &str) {
    if fs::read_to_string(scene.path(name)).ok().as_deref() != Some(text) {
        scene.put(name, text);
    }
}

/// CLAP を直接書いた見本
fn is_raw(name: &str) -> bool {
    name.starts_with("raw_")
}
fn broken_raw() -> Vec<&'static str> {
    BROKEN_CLAP.iter().map(|(name, _)| *name).filter(|name| is_raw(name)).collect()
}

/// tests/temper/products/ の 1 つを、製品のフォルダにする
fn make(root: &Path, name: &str, sources: &Path, here: &Path) {
    let product = std::mem::ManuallyDrop::new(Scene { root: root.to_path_buf() }); // 消さずに残す
    let package = format!("[package]\nname = \"{name}\"\nedition = \"2024\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\nvolund = {{ path = {here:?} }}\n");
    put(&product, "Cargo.toml", &package);
    let source = match name {
        _ if is_raw(name) => "raw",
        "same_number" | "paged" | "metered" | "window_lost" | "window_long" | "window_strange" | "first" | "next_same" | "next_late" | "next_other" => "good", // same_number は、同じ中身で、2 つのつまみの番号が同じ
        _ => name,
    };
    for (file, source) in [("src/lib.rs", source), ("src/delay.rs", "delay")] {
        let text = fs::read_to_string(sources.join(format!("{source}.rs"))).unwrap();
        let text = match name {
            _ if source == "delay" => text,
            "metered" => replaced(&text, "            self.at = (self.at + 1)", "            b.show(&p.gr, 8.0 * self.level);\n            self.at = (self.at + 1)"),
            "next_same" => replaced(&text, "loud / (1.0 + loud.abs())", "loud * (1.0 / (1.0 + loud.abs()))"), // 端数だけが違う
            "next_late" => replaced(&text, "* s.rate).round() as usize);\n            self.echo", "* s.rate).round() as usize + 100);\n            self.echo"), // 先読みが 100 サンプル長い
            "next_other" => replaced(&text, "0.5 * self.echo", "0.4999 * self.echo"), // こだまの大きさが 1/5000 違う
            _ => text,
        };
        put(&product, file, &text);
    }
    let mut settings = match name {
        "bare" => SETTINGS.split("[frame]").next().unwrap().to_string(), // つまみは Bypass だけ
        "good" | "same_number" | "sidechain" | "unrouted" => format!("{SETTINGS}\n[audio]\nsidechain = true\n"),
        "paged" => paged(),
        "metered" => metered(),
        "window_lost" => SETTINGS.to_string() + "\n[[page]]\nname = \"Main\"\nparams = [\"drive\", \"size\", \"volund.mix\", \"volund.output\"]\n", // Shape がない
        "window_long" => replaced(SETTINGS, "[\"Soft\", \"Hard\"]", "[\"Soft\", \"Hard\", \"A Name Longer Than the Window\"]"),
        "window_strange" => replaced(SETTINGS, "name = \"Drive\"", "name = \"歪み\""),
        "button" | "button_unread" | "button_uneven" | "button_allocates" => buttoned(),
        "first" => first(),
        _ if name.starts_with("next_") => {
            let before = Scene::with(&first());
            before.json(&["check"], 0);
            put(&product, "volund.lock", &before.text("volund.lock")); // つまみの番号は、初めのバージョンから続く
            next()
        }
        _ if is_raw(name) => {
            let gain = "[[param]]\nid = \"gain\"\nname = \"Gain\"\nhelp = \"音量\"\nmin = -12.0\nmax = 12.0\ndefault = 0.0\n";
            SETTINGS.split("[frame]").next().unwrap().to_string() + gain
        }
        _ => SETTINGS.to_string(),
    };
    if is_raw(name) || BROKEN_CLAP.iter().any(|one| one.0 == name) {
        settings += "\n[formats]\nbuild = [\"clap\"]\n";
    }
    put(&product, "volund.toml", &settings);
    if is_raw(name) {
        let _ = fs::remove_file(product.path("volund.lock"));
        assert_eq!(product.run(&["check"]).code, Some(0));
        let lock = product.text("volund.lock"); // この見本は、Gain が 1 番、Bypass が 2 番
        let lock = replaced(&replaced(&lock, "n     = 1\n", "n     = 0\n"), "n     = 2\n", "n     = 1\n");
        product.put("volund.lock", replaced(&lock, "n     = 0\n", "n     = 2\n"));
        return;
    }
    let said = finish(product.volund(&["forge"]).env("CARGO", "no-such-cargo")); // つまみのコードだけを作る
    assert_eq!(said.code, Some(3), "{}", said.err);
    if name == "same_number" {
        product.put("build/volund.rs", replaced(&product.text("build/volund.rs"), "n: 5,", "n: 4,")); // volund check が断るので、できたコードのほうを壊す
    }
}

/// 中身は good と同じで、サイドチェーンのない、初めのバージョンの設定
fn first() -> String {
    SETTINGS.to_string() + &idle("gone")
}
/// 次のバージョンの設定。つまみを 1 つ消して、1 つ足し、段階を増やし、サイドチェーンを付けた
fn next() -> String {
    let next = replaced(SETTINGS, "\"0.1.0\"", "\"0.2.0\"");
    replaced(&next, "[\"Soft\", \"Hard\"]", "[\"Soft\", \"Hard\", \"Fold\"]") + &idle("extra") + "\n[audio]\nsidechain = true\n"
}
/// 何もしないつまみ
fn idle(id: &str) -> String {
    format!("\n[[param]]\nid = \"{id}\"\nname = \"{id}\"\nhelp = \"何もしない\"\nmin = 0.0\nmax = 1.0\ndefault = 0.5\n")
}

/// 見本の製品のフォルダ
pub fn sample(name: &str) -> std::mem::ManuallyDrop<Scene> {
    std::mem::ManuallyDrop::new(Scene { root: SAMPLES.root.join(name) })
}
/// 見本を検査した結果
fn temper(name: &str, codes: &str, code: i32) -> Value {
    sample(name).json(&["temper", "--only", codes], code)
}
fn codes(list: &Value) -> BTreeSet<&str> {
    texts(list.list(), "code").into_iter().collect()
}

// ---- 見本 ----

/// 全部の項目を試して、wanted の番号だけが、どの形式でも落ちるか
fn fails(name: &str, wanted: &str) {
    let wanted: BTreeSet<_> = wanted.split_whitespace().filter(|code| !UNCOUNTED.contains(code)).collect();
    let data = temper(name, HOST, i32::from(!wanted.is_empty()));
    assert_eq!(codes(data.at("problems")), wanted, "{}", data.pretty());
    let is_clap = is_raw(name) || BROKEN_CLAP.iter().any(|one| one.0 == name);
    for problem in data.at("problems").list() {
        let found = text(problem, "found");
        assert!(found.contains("CLAP") && (is_clap || found.contains("VST3")), "{found}");
    }
    let unseen: &[&str] = if is_raw(name) || name == "writes" { &REPLAY } else { &[] };
    let window: &[&str] = if is_raw(name) { &WINDOW } else { &[] };
    let buttons: &[&str] = if name.starts_with("button") { &[] } else { &["S19"] };
    assert_eq!(codes(data.at("skipped")), unseen.iter().chain(window).chain(buttons).chain(UNCOUNTED).copied().collect(), "{}", data.pretty());
}

macro_rules! samples {
    ($list:ident $module:ident: $($name:ident $codes:literal,)*) => {
        const $list: &[(&str, &str)] = &[$((stringify!($name), $codes)),*];
        mod $module {
            $(#[test] fn $name() { super::fails(stringify!($name), $codes) })*
        }
    };
}
samples! { GOOD good:
    good "",
    full_scale "",
    writes "",
    button "",
    bare "",
    raw_none "",
}
samples! { BROKEN broken:
    allocates "R01",
    block_length "S01 S08 S16",
    bounce "S10",
    button_allocates "R01",
    button_uneven "S19",
    button_unread "S19",
    latency "S03",
    latency_setting "S03",
    leaks "R05",
    memory "S16 S17 S18",
    mono "S12",
    no_sound "S03",
    rate_change "S09",
    reset "S05 S16 S18",
    sidechain "S12",
    silence_cost "S07",
    tail "S04",
    tempo_cost "S11",
    too_loud "P01",
    unrouted "S12",
    window_lost "U02",
    window_long "U04",
    window_strange "U04",
}
// CLAP だけ：枠が壊れた値を無音にしたことを、VST3 はホストに知らせられない
samples! { BROKEN_CLAP broken_clap:
    never_recovers "S06",
    nan_at_the_end "P01",
    raw_stays_nan "S06",
    raw_long_block "S08",
    raw_early_bypass "S13",
    raw_lost_value "P02",
    raw_unchecked_state "P03",
    raw_rough_text "P06",
    raw_crashes "S11",
}

/// 使っていない見本がない
#[test]
fn every_sample_is_used() {
    let others = ["crashes_on_open", "fixed_echo", "fixed_filter", "metered", "paged", "rate", "same_number", "tempo_hangs"]; // 下の試験と look で使う
    let versions = ["first", "next_same", "next_late", "next_other"];
    let used: BTreeSet<_> = [GOOD, BROKEN, BROKEN_CLAP].into_iter().flatten().map(|one| one.0).chain(others).chain(versions).collect();
    let made = fs::read_dir(&SAMPLES.root).unwrap().map(|one| one.unwrap().path()).filter(|path| path.join("volund.toml").exists());
    assert_eq!(made.map(|path| path.file_name().unwrap().to_str().unwrap().to_string()).collect::<BTreeSet<_>>(), used.into_iter().map(str::to_string).collect());
}

/// メーターを付けても、付けない見本と同じように、全部の検査に通る
#[test]
fn with_meters() {
    let data = temper("metered", HOST, 0);
    assert_eq!(data.at("problems").list(), []);
}

/// 48 kHz でだけ正しい
#[test]
fn wrong_at_other_rates() {
    let data = temper("rate", "S02,S03", 1);
    assert_eq!(text(only(&data), "code"), "S02");
    assert!(text(only(&data), "found").contains("S03（44100・88200・96000・176400・192000 Hz）"), "{}", data.pretty());
}

/// どのレートでもほかの検査には通るが、音が変わる
#[test]
fn fixed_to_one_rate() {
    for name in ["fixed_filter", "fixed_echo"] {
        let data = temper(name, "S02", 1);
        let found = text(only(&data), "found");
        assert!(found.contains("96000 Hz と 192000 Hz") && !found.contains("S0"), "{name}: {found}");
    }
}

#[test]
fn rates_wait_for_the_first() {
    let data = temper("latency", "S02,S03", 1);
    assert_eq!(text(only(&data), "code"), "S03");
    assert!(text(&data.at("skipped").list()[0], "reason").contains("S03"));
    assert_eq!(text(only(&temper("latency", "S02", 1)), "code"), "S02"); // S03 を頼まれていなくても、見逃さない
}

#[test]
fn an_endless_call() {
    let data = temper("tempo_hangs", "S11", 1);
    let problems = data.at("problems").list();
    assert!(!problems.is_empty() && problems.iter().all(|one| text(one, "found").contains("10 秒たっても戻らない")), "{}", data.pretty());
}

#[test]
fn a_crash() {
    let data = temper("raw_crashes", "S11", 1);
    let how = if cfg!(windows) { "0xc0000409" } else { "SIGABRT" };
    assert!(text(only(&data), "found").contains(how), "{}", data.pretty());
}

#[test]
fn a_product_that_cannot_be_opened() {
    let data = temper("crashes_on_open", "S01,S02,R01", 1);
    assert_eq!(codes(data.at("problems")), ["F01", "F02"].into());
    assert_eq!(codes(data.at("skipped")), ["S01", "S02", "R01"].into());
}

// ---- 公式の検査道具 ----

/// 道具があるか。なければ、その試験はしない
pub fn has_validator(format: &str) -> bool {
    let name = env::var_os(format!("VOLUND_{}_VALIDATOR", format.to_uppercase())).unwrap_or(format!("{format}-validator").into());
    let found = env::split_paths(&env::var_os("PATH").unwrap_or_default()).any(|folder| folder.join(&name).is_file());
    assert!(found || env::var_os(format!("VOLUND_{}_VALIDATOR", format.to_uppercase())).is_none(), "環境変数で決めた {format}-validator がない：{name:?}");
    if !found {
        eprintln!("{format}-validator がないので、試していない");
    }
    found
}

#[test]
fn the_official_clap_check() {
    if has_validator("clap") {
        for name in ["raw_none", "good", "bare"] {
            assert_eq!(temper(name, "F01", 0).at("skipped").list(), []);
        }
        assert!(text(only(&temper("raw_lost_value", "F01", 1)), "found").contains("state-reproducibility-basic"));
    }
}

#[test]
fn the_official_vst3_check() {
    if has_validator("vst3") {
        assert_eq!(temper("good", "F02", 0).at("skipped").list(), []);
        let data = temper("same_number", "F02", 1);
        assert_eq!([text(only(&data), "found"), text(only(&data), "expected")], ["VST3: 不合格 1（Scan Parameters）", "不合格 0"]);
        assert!(text(only(&data), "why").contains("ID already used"));
    }
}

// ---- コマンド ----

/// name の見本を、forge が作ったように build/ へ置いた製品
pub fn product(name: &str) -> Scene {
    let settings = match name {
        "paged" => paged(),
        "metered" => metered(),
        "button" => buttoned(),
        _ => SETTINGS.to_string(),
    };
    let scene = Scene::with(&settings);
    build(&scene, name);
    scene
}
/// 窓が 2 ページに分かれるもの
fn paged() -> String {
    format!("{SETTINGS}\n[[page]]\nname = \"Tone\"\nparams = [\"drive\", \"shape\"]\n\n[[page]]\nname = \"Out\"\nparams = [\"size\", \"volund.mix\", \"volund.output\"]\n")
}
/// 正しい見本に、メーターを付けたもの
fn metered() -> String {
    let one = |id: &str, rest: &str| format!("\n[[readout]]\nid = \"{id}\"\nname = \"{id}\"\n{rest}\n");
    [SETTINGS, "\n[audio]\nsidechain = true\n", &one("in", "kind = \"input\"\nlook = \"tilt\""), &one("gr", "kind = \"gain-reduction\""), &one("out", "kind = \"output\"\nlook = \"spectrum\""), &one("diff", "kind = \"change\"")].concat()
}
/// ボタンを 2 つ付けたもの
fn buttoned() -> String {
    let one = |id: &str, name: &str, rest: &str| format!("\n[[action]]\nid = \"{id}\"\nname = \"{name}\"\nhelp = \"試す\"\n{rest}\n");
    [SETTINGS, &one("learn", "Learn", "look = \"curl\""), &one("clear", "Clear", "hold = true")].concat()
}
/// name の見本を、forge が作ったように build/ へ置く
fn build(scene: &Scene, name: &str) {
    let from = sample(name);
    for file in from.files("build").into_iter().filter(|file| file.starts_with(NAME)) {
        let place = scene.path(&format!("build/{file}"));
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::copy(from.path(&format!("build/{file}")), place).unwrap();
    }
}
fn without_validators(scene: &Scene, words: &[&str]) -> Value {
    let mut command = scene.volund(&[&["temper", "--json"], words].concat());
    told(command.env("VOLUND_CLAP_VALIDATOR", "/nowhere").env("VOLUND_VST3_VALIDATOR", "/nowhere"), 0)
}

#[test]
fn everything() {
    let scene = product("good");
    let data = without_validators(&scene, &[]);
    let count = 19 + UNCOUNTED.len();
    assert_eq!(summary(&data), format!("48 項目中 {} 合格、0 不合格、{count} 未実施", 48 - count));
    let skipped = data.at("skipped").list();
    assert_eq!(skipped.len(), count);
    assert!(skipped.iter().any(|one| text(one, "code") == "F01" && text(one, "reason").contains("VOLUND_CLAP_VALIDATOR")));
    let mut saved = json::read(&scene.text(text(data.at("files"), "report"))).unwrap();
    assert_eq!(text(&saved.at("results").list()[0], "code"), "open");
    let Value::Table(table) = &mut saved else { panic!() };
    table.items.retain(|item| item.key != "results");
    assert_eq!(saved.pretty(), data.pretty());
}

#[test]
fn the_quick_ones() {
    let count = 8 + UNCOUNTED.contains(&"R01") as usize;
    assert_eq!(summary(&without_validators(&product("good"), &["--quick"])), format!("21 項目中 {} 合格、0 不合格、{count} 未実施", 21 - count));
}

#[test]
fn only_what_was_asked() {
    let scene = product("block_length");
    let data = scene.json(&["temper", "--only", "s01,S03,R03"], 1);
    assert_eq!(summary(&data), "3 項目中 1 合格、1 不合格、1 未実施");
    assert_eq!((text(only(&data), "code"), text(only(&data), "expected")), ("S01", "-120 dBFS 未満"));
    assert_eq!(text(only(&scene.json(&["temper", "--only", "S99"], 2)), "title"), "知らない番号：S99");
}

#[test]
fn relaxed_limits() {
    let scene = product("block_length");
    let relax = |code: &str| format!("{SETTINGS}[[temper.allow]]\ncheck = \"{code}\"\nvalue = 6\nreason = \"ためし\"\n");
    scene.put("volund.toml", relax("S01"));
    let data = scene.json(&["temper", "--only", "S01"], 0);
    let [relaxed] = data.at("relaxed").list() else { panic!("{}", data.pretty()) };
    assert_eq!((text(relaxed, "code"), relaxed.at("value").whole(), text(relaxed, "reason")), ("S01", Some(6), "ためし"));
    assert_eq!(summary(&data), "1 項目中 1 合格、0 不合格、0 未実施。基準をゆるめた項目 1（S01）");
    scene.put("volund.toml", relax("S12"));
    assert!(text(only(&scene.json(&["temper", "--only", "S12"], 2)), "title").contains("S12"));
}

#[test]
fn before_the_build() {
    assert_eq!(text(only(&Scene::with(SETTINGS).json(&["temper"], 2)), "fix"), "volund forge");
    let scene = product("good");
    fs::remove_dir_all(scene.path(&format!("build/{NAME}.vst3"))).unwrap();
    let skipped = |scene: &Scene| {
        let data = scene.json(&["temper", "--only", "S01"], 0);
        assert_eq!(data.at("skipped").list().len(), 1);
        text(&data.at("skipped").list()[0], "reason").to_string()
    };
    assert!(skipped(&scene).starts_with(&format!("この PC 用の build/{NAME}.vst3 がない")));

    // ほかの PC で、この OS を選んで作ったもの
    let here = here();
    fs::create_dir(scene.path(&format!("build/{here}"))).unwrap();
    fs::rename(scene.path(&format!("build/{NAME}.clap")), scene.path(&format!("build/{here}/{NAME}.clap"))).unwrap();
    assert!(skipped(&scene).starts_with(&format!("この PC 用の build/{here}/{NAME}.vst3 がない")));
}

/// ほかの OS の PC で作った build/ を、そのまま持ってきた
#[cfg(target_os = "linux")]
#[test]
fn a_build_from_another_system() {
    let scene = product("good");
    let here = here();
    fs::rename(scene.path("build"), scene.path("mine")).unwrap();
    fs::create_dir(scene.path("build")).unwrap();
    fs::rename(scene.path("mine"), scene.path(&format!("build/{here}"))).unwrap();
    let real = fs::read(scene.path(&format!("build/{here}/{NAME}.clap"))).unwrap();
    let mut other = real[..64].to_vec();
    other[18] = 40; // 32 ビットの ARM 用
    for (clap, inside) in [(b"MZ".to_vec(), "x86_64-win"), (other, "arm-linux")] {
        scene.put(&format!("build/{NAME}.clap"), clap);
        scene.put(&format!("build/{NAME}.vst3/Contents/{inside}/{NAME}"), "");
        assert_eq!(scene.json(&["temper", "--only", "S13"], 0).at("skipped").list(), []);
        fs::remove_dir_all(scene.path(&format!("build/{NAME}.vst3"))).unwrap();
    }
    // この PC 用のものが 1 つでもあれば、build/ のほうを見る
    scene.put(&format!("build/{NAME}.clap"), real);
    assert!(text(&scene.json(&["temper", "--only", "S13"], 0).at("skipped").list()[0], "reason").contains(&format!(" build/{NAME}.vst3 がない")));

    // ほかの OS 用しかない
    fs::remove_dir_all(scene.path("build")).unwrap();
    scene.put(&format!("build/{NAME}.clap/Contents/MacOS/{NAME}"), b"\xca\xfe\xba\xbe");
    let data = scene.json(&["temper"], 2);
    assert!(text(only(&data), "title").contains("この PC で開けるプラグインが") && text(only(&data), "expected").contains(&format!("build/{NAME}.clap")));
}

#[test]
fn wrong_settings() {
    let scene = Scene::with(&replaced(SETTINGS, "version = \"0.1.0\"", "version = 1"));
    assert!(summary(&scene.json(&["temper"], 2)).contains("プラグインの検査はしない"));
    assert!(summary(&scene.json(&["temper", "--record"], 2)).contains("直すまで"));
}

// ---- 前のバージョンの曲（S14・P04、--record） ----

const FIRST: &str = "tests/states/0.1.0.toml";
const SECOND: &str = "tests/states/0.2.0.toml";

/// name を 0.1.0 として、曲を記録した製品
fn recorded(name: &str) -> Scene {
    let scene = product(name);
    if name == "first" {
        scene.put("volund.toml", first());
    }
    let data = scene.json(&["temper", "--record"], 0);
    assert_eq!(summary(&data), "0.1.0 の 4 曲を記録した。コミットする");
    assert_eq!(text(data.at("files"), "record"), FIRST);
    scene
}
/// 次のバージョンにする。name は、その中身
fn update(scene: &Scene, name: &str) {
    scene.put("volund.toml", next());
    build(scene, name);
}
fn songs(scene: &Scene, code: i32) -> Value {
    scene.json(&["temper", "--only", "S14,P04"], code)
}
/// 記録した曲の全部が、どの形式でも、同じ音で鳴る
fn passes(scene: &Scene, measured: &str) {
    let data = songs(scene, 0);
    assert_eq!(summary(&data), "2 項目中 2 合格、0 不合格、0 未実施", "{}", data.pretty());
    let report = json::read(&scene.text("build/temper/report.json")).unwrap();
    let sounds: Vec<_> = report.at("results").list().iter().filter(|one| text(one, "code") == "S14").collect();
    assert_eq!(sounds.iter().map(|one| text(one, "format")).collect::<Vec<_>>(), ["clap", "vst3"]);
    assert!(sounds.iter().all(|one| text(one, "measured").contains(measured)), "{}", report.pretty());
}

#[test]
fn recording_the_songs() {
    let scene = product("good");
    let data = songs(&scene, 0);
    assert!(data.at("skipped").list().iter().all(|one| text(one, "reason").contains("volund temper --record")), "{}", data.pretty());
    assert_eq!(codes(data.at("skipped")), ["S14", "P04"].into());
    drop(scene);

    let scene = recorded("good");
    let record = scene.text(FIRST);
    assert_eq!(record.matches("[[song]]").count(), 4);
    assert!(record.len() < 6000, "{}", record.len());
    passes(&scene, "4 曲。1 ビットも違わない"); // CLAP で記録した曲を、VST3 で開いても
    scene.json(&["temper", "--record"], 0);
    assert_eq!(scene.text(FIRST), record); // 何度記録しても同じ
}

/// つまみや段階が増えたり減ったりしても、前のバージョンの曲が同じ音で鳴る
#[test]
fn an_update_with_the_same_sound() {
    let scene = recorded("first");
    let first = scene.text(FIRST);
    update(&scene, "next_same");
    passes(&scene, "4 曲。差 およそ -1"); // −120 dBFS より小さい
    let data = scene.json(&["temper", "--record"], 0); // 前の音のままなので、人に聞かずに足せる
    assert_eq!((summary(&data), text(data.at("files"), "record")), ("0.2.0 の 4 曲を記録した。コミットする", SECOND));
    assert_eq!(scene.text(FIRST), first); // 少しずつずれていかないように、初めの音と比べ続ける
    passes(&scene, "8 曲。差 およそ -1");
}

/// 遅延が伸びた分は、そろえて比べる。つまみの効く位置がずれた曲だけが、違う音になる
#[test]
fn an_update_with_more_latency() {
    let scene = recorded("first");
    update(&scene, "next_late");
    let data = songs(&scene, 1);
    let found = text(only(&data), "found");
    assert!(found.starts_with("CLAP・VST3: 0.1.0 の moving：") && !found.contains("ほか"), "{found}");
}

/// 1 か所を変えただけで、前のバージョンの曲の音が変わったことが分かる
#[cfg(target_os = "linux")] // 端末の前に人がいる形を、ほかの OS では作れない
#[test]
fn an_update_with_another_sound() {
    let scene = recorded("first");
    let first = scene.text(FIRST);
    update(&scene, "next_other");
    let data = songs(&scene, 1);
    let problem = only(&data); // 読めるので、P04 は通る
    assert_eq!((text(problem, "code"), text(problem, "expected")), ("S14", "-120 dBFS 未満"));
    let found = text(problem, "found");
    let level: i32 = between(found, "：差 およそ ", " dBFS、0.00 秒から").parse().unwrap(); // こだまは −20 dBFS あたり。その 1/5000
    assert!(found.starts_with("CLAP・VST3: 0.1.0 の ") && (-100..-80).contains(&level), "{found}");

    // 人が見ていなければ、認めない
    let data = scene.json(&["temper", "--record"], 5);
    let list = text(only(&data), "found");
    let levels: Vec<i32> = list.split(" / ").map(|one| between(one, "：差 およそ ", " dBFS").parse().unwrap()).collect();
    assert!(list.starts_with("0.1.0 の default：差 およそ -") && levels.len() == 4 && levels.iter().max() == Some(&level), "{list} / {found}");
    assert_eq!((scene.text(FIRST), scene.path(SECOND).exists()), (first.clone(), false));
    let (code, screen, _) = answer(&scene, "temper --record", "Temper\n", || {});
    assert_eq!((code, screen.contains("0.1.0 の default：差 およそ -"), scene.text(FIRST) == first, scene.path(SECOND).exists()), (Some(5), true, true, false));

    // 断ったあとで音を元に戻せば、断った音は残らない
    build(&scene, "next_same");
    scene.json(&["temper", "--record"], 0);
    assert_eq!(scene.text(FIRST), first);
    fs::remove_file(scene.path(SECOND)).unwrap();
    build(&scene, "next_other");

    let (code, screen, out) = answer(&scene, "temper --record", "Temper Test\n", || {});
    assert_eq!((code, &*out), (Some(0), "0.2.0 の 4 曲を記録した。音を変えた曲 4（0.1.0）。コミットする\n"), "{screen}");
    let (old, new) = (scene.text(FIRST), scene.text(SECOND));
    let lines = |record: &str, key: &str| record.lines().filter(|line| line.starts_with(key)).map(str::to_string).collect::<Vec<_>>();
    for key in ["name", "rate", "state", "moves"] {
        assert_eq!(lines(&old, key), lines(&first, key)); // 曲はそのまま。音だけが変わる
    }
    assert!(lines(&old, "bits").iter().zip(lines(&first, "bits")).all(|(old, first)| *old != first));
    assert_eq!(new.matches("[[song]]").count(), 4);
    passes(&scene, "8 曲。1 ビットも違わない");
}

/// 基準をゆるめた製品では、その中の違いを、音が変わったことにしない
#[test]
fn a_relaxed_limit() {
    let scene = recorded("first");
    let first = scene.text(FIRST);
    update(&scene, "next_other");
    scene.put("volund.toml", next() + "\n[[temper.allow]]\ncheck = \"S14\"\nvalue = -60\nreason = \"こだまの計算を直した\"\n");
    assert_eq!(songs(&scene, 0).at("problems").list(), []);
    let data = scene.json(&["temper", "--record"], 0);
    assert_eq!((data.at("relaxed").list().len(), scene.text(FIRST) == first, scene.path(SECOND).exists()), (1, true, true), "{}", data.pretty());
}

/// コミットした記録は、そのバージョンの音。変えるなら、バージョンを上げる
#[test]
fn the_same_version_with_another_sound() {
    let scene = recorded("good");
    scene.git(&["init", "-q"]);
    build(&scene, "silence_cost");
    let changed = scene.text(FIRST);
    scene.json(&["temper", "--record"], 0); // コミットする前は、自由に記録し直せる
    assert_ne!(scene.text(FIRST), changed);
    build(&scene, "good");
    scene.json(&["temper", "--record"], 0);
    assert_eq!(scene.text(FIRST), changed);
    fs::copy(scene.path(FIRST), scene.path("tests/states/0.0.9.toml")).unwrap();
    build(&scene, "silence_cost");
    let data = scene.json(&["temper", "--record"], 0); // まだコミットしていない曲なら、前のバージョンのものでも、人に聞かない
    assert_eq!(summary(&data), "0.1.0 の 4 曲を記録した。音を変えた曲 4（0.0.9）。コミットする"); // 記録し直した 0.1.0 は数えない
    assert_ne!(scene.text("tests/states/0.0.9.toml"), changed);
    fs::remove_file(scene.path("tests/states/0.0.9.toml")).unwrap();
    build(&scene, "good");
    scene.json(&["temper", "--record"], 0);

    scene.commit();
    let data = scene.json(&["temper", "--record"], 0);
    assert_eq!((summary(&data), data.at("files").at("record")), ("0.1.0 の曲は、もう記録してある。音も変わっていない", &Value::Null));
    build(&scene, "silence_cost");
    let data = scene.json(&["temper", "--record"], 1);
    assert!(text(only(&data), "fix").contains("version を上げ"), "{}", data.pretty());
    assert_eq!(scene.text(FIRST), changed);
}

/// コミットした記録を、手で直したり消したりしても、通らない
#[cfg(target_os = "linux")]
#[test]
fn a_touched_record() {
    let scene = recorded("first");
    scene.git(&["init", "-q"]);
    scene.commit();
    passes(&scene, "4 曲。1 ビットも違わない");
    update(&scene, "next_other");
    let (code, screen, _) = answer(&scene, "temper --record", "Temper Test\n", || {});
    assert_eq!(code, Some(0), "{screen}");
    let problem = songs(&scene, 1); // 人が認めたものも、コミットするまでは止める
    assert!(text(only(&problem), "title").contains(FIRST) && text(only(&problem), "fix").contains("認めたものなら、コミットする"), "{}", problem.pretty());
    scene.commit();
    passes(&scene, "8 曲。1 ビットも違わない");

    fs::remove_file(scene.path(FIRST)).unwrap();
    for data in [songs(&scene, 1), scene.json(&["temper", "--record"], 1)] {
        assert_eq!(text(only(&data), "code"), "S14");
        assert!(text(only(&data), "title").contains(FIRST) && text(only(&data), "fix").contains("git checkout HEAD -- tests/states"), "{}", data.pretty());
    }
}

/// 記録を読めないときと、保存データを読めないとき
#[test]
fn records_that_cannot_be_read() {
    let scene = recorded("good");
    let record = scene.text(FIRST);
    let state = record.lines().find(|line| line.starts_with("state")).unwrap();
    for (bad, told) in [
        ("[[song".to_string(), "0.1.0.toml:1"),
        (replaced(&record, "rate  = 48000\n", ""), "default"),
        (replaced(&record, "format = 1", "format = 2"), "新しい"),
        (replaced(&record, state, "state = \"Vk9MVU5E\""), "0.1.0 の default"),
    ] {
        scene.put(FIRST, bad);
        let data = songs(&scene, 1);
        assert_eq!((text(only(&data), "code"), text(&data.at("skipped").list()[0], "code")), ("P04", "S14"), "{}", data.pretty());
        assert!(text(&data.at("skipped").list()[0], "reason").contains("P04"));
        assert!(text(only(&data), "found").contains(told), "{told}: {}", data.pretty());
        assert_eq!(text(only(&scene.json(&["temper", "--record"], 1)), "code"), "P04");
    }
}

/// バージョンを上げたのに、作り直していない
#[test]
fn a_stale_build() {
    let scene = product("good");
    scene.put("volund.toml", next());
    let data = scene.json(&["temper", "--record"], 2);
    assert_eq!([text(only(&data), "found"), text(only(&data), "expected"), text(only(&data), "fix")], ["0.1.0", "0.2.0", "volund forge"]);
    assert!(!scene.path(SECOND).exists());
}

/// 鳴らすたびに音が違う製品や、壊れた値を出す製品は、記録しない
#[test]
fn a_sound_that_cannot_be_recorded() {
    for (name, code) in [("bounce", "S10"), ("too_loud", "P01")] {
        let scene = product(name);
        assert_eq!(text(only(&scene.json(&["temper", "--record"], 1)), "code"), code);
        assert!(!scene.path(FIRST).exists());
    }
}
