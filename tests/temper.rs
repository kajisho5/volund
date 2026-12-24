//! volund temper（docs/spec.md 15 章）。わざと壊した見本が狙った番号で落ち、正しい見本が全部通るか
//!
//! F01 と F02 は、公式の検査道具が PATH か環境変数（VOLUND_CLAP_VALIDATOR・VOLUND_VST3_VALIDATOR）で見つかるときだけ試す

use crate::scene::{Scene, replaced};
use crate::value::Value;
use crate::{finish, json, only, summary, text, texts, told};
use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// ホストが見る項目の全部。S02（ほかのレートでも同じことを見る）のほか
const HOST: &str = "S01,S03,S04,S05,S06,S07,S08,S09,S10,S11,S12,S13,S16,S17,S18,P01,P02,P03,P06,R01,R05";
/// VOLUND で作っていないプラグインと、つまみを自分で動かす製品では、見られない
const REPLAY: [&str; 3] = ["S16", "S17", "S18"];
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
    names.extend(broken_raw().into_iter().chain(["raw_none", "same_number"]).map(str::to_string));
    for name in &names {
        make(&root.join(name), name, &sources, here);
    }
    let project = Scene { root };
    put(&project, "Cargo.toml", &format!("[workspace]\nmembers = {names:?}\nresolver = \"3\"\n"));
    let said = finish(project.command("cargo").args(["build", "--release", "--quiet"]));
    assert_eq!(said.code, Some(0), "{}", said.err);
    for name in &names {
        let made = project.path(&format!("target/release/lib{name}.so"));
        let inside = format!("{name}/build/{NAME}.vst3/Contents/{}-linux/{NAME}.so", env::consts::ARCH);
        for place in [format!("{name}/build/{NAME}.clap"), inside].map(|place| project.path(&place)) {
            fs::create_dir_all(place.parent().unwrap()).unwrap();
            let _ = fs::remove_file(&place);
            fs::hard_link(&made, place).unwrap();
        }
    }
    Samples { root: std::mem::take(&mut std::mem::ManuallyDrop::new(project).root), _key: key }
});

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
    let source = if is_raw(name) { "raw" } else if name == "same_number" { "good" } else { name }; // same_number は、同じ中身で、2 つのつまみの番号が同じ
    for (file, source) in [("src/lib.rs", source), ("src/delay.rs", "delay")] {
        put(&product, file, &fs::read_to_string(sources.join(format!("{source}.rs"))).unwrap());
    }
    let mut settings = match name {
        "bare" => SETTINGS.split("[frame]").next().unwrap().to_string(), // つまみは Bypass だけ
        "good" | "same_number" | "sidechain" => format!("{SETTINGS}\n[audio]\nsidechain = true\n"),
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

/// 見本の製品のフォルダ
fn sample(name: &str) -> std::mem::ManuallyDrop<Scene> {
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
    let data = temper(name, HOST, i32::from(!wanted.is_empty()));
    assert_eq!(codes(data.at("problems")), wanted.split_whitespace().collect(), "{}", data.pretty());
    let is_clap = is_raw(name) || BROKEN_CLAP.iter().any(|one| one.0 == name);
    for problem in data.at("problems").list() {
        let found = text(problem, "found");
        assert!(found.contains("CLAP") && (is_clap || found.contains("VST3")), "{found}");
    }
    let unseen: &[&str] = if is_raw(name) || name == "writes" { &REPLAY } else { &[] };
    assert_eq!(codes(data.at("skipped")), unseen.iter().copied().collect(), "{}", data.pretty());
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
    bare "",
    raw_none "",
}
samples! { BROKEN broken:
    allocates "R01",
    block_length "S01 S08 S16",
    bounce "S10",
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
    let others = ["crashes_on_open", "fixed_echo", "fixed_filter", "rate", "same_number", "tempo_hangs"]; // 下の試験で使う
    let used: BTreeSet<_> = [GOOD, BROKEN, BROKEN_CLAP].into_iter().flatten().map(|one| one.0).chain(others).collect();
    let made = fs::read_dir(&SAMPLES.root).unwrap().map(|one| one.unwrap().path()).filter(|path| path.join("volund.toml").exists());
    assert_eq!(made.map(|path| path.file_name().unwrap().to_str().unwrap().to_string()).collect::<BTreeSet<_>>(), used.into_iter().map(str::to_string).collect());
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
    assert!(text(only(&data), "found").contains("SIGABRT"), "{}", data.pretty());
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
fn product(name: &str) -> Scene {
    let (from, scene) = (sample(name), Scene::with(SETTINGS));
    for file in from.files("build").into_iter().filter(|file| file.starts_with(NAME)) {
        let place = scene.path(&format!("build/{file}"));
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::copy(from.path(&format!("build/{file}")), place).unwrap();
    }
    scene
}
fn without_validators(scene: &Scene, words: &[&str]) -> Value {
    let mut command = scene.volund(&[&["temper", "--json"], words].concat());
    told(command.env("VOLUND_CLAP_VALIDATOR", "/nowhere").env("VOLUND_VST3_VALIDATOR", "/nowhere"), 0)
}

#[test]
fn everything() {
    let scene = product("good");
    let data = without_validators(&scene, &[]);
    assert_eq!(summary(&data), "47 項目中 27 合格、0 不合格、20 未実施");
    let skipped = data.at("skipped").list();
    assert_eq!(skipped.len(), 20);
    assert!(skipped.iter().any(|one| text(one, "code") == "F01" && text(one, "reason").contains("VOLUND_CLAP_VALIDATOR")));
    let mut saved = json::read(&scene.text(text(data.at("files"), "report"))).unwrap();
    assert_eq!(text(&saved.at("results").list()[0], "code"), "open");
    let Value::Table(table) = &mut saved else { panic!() };
    table.items.retain(|item| item.key != "results");
    assert_eq!(saved.pretty(), data.pretty());
}

#[test]
fn the_quick_ones() {
    assert_eq!(summary(&without_validators(&product("good"), &["--quick"])), "18 項目中 12 合格、0 不合格、6 未実施");
}

#[test]
fn only_what_was_asked() {
    let scene = product("block_length");
    let data = scene.json(&["temper", "--only", "s01,R01,R03"], 1);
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
    assert!(skipped(&scene).starts_with(&format!("build/{NAME}.vst3 がない")));

    // ほかの PC で、この OS を選んで作ったもの
    let here = if cfg!(target_arch = "aarch64") { "linux-arm" } else { "linux" };
    fs::create_dir(scene.path(&format!("build/{here}"))).unwrap();
    fs::rename(scene.path(&format!("build/{NAME}.clap")), scene.path(&format!("build/{here}/{NAME}.clap"))).unwrap();
    assert!(skipped(&scene).starts_with(&format!("build/{here}/{NAME}.vst3 がない")));
}

#[test]
fn wrong_settings() {
    let scene = Scene::with(&replaced(SETTINGS, "version = \"0.1.0\"", "version = 1"));
    assert!(summary(&scene.json(&["temper"], 2)).contains("プラグインの検査はしない"));
    assert!(summary(&scene.json(&["temper", "--record"], 2)).contains("まだ作っていない"));
}
