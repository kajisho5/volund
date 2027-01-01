//! volund temper (docs/spec.md, chapter 15). Do the samples broken on purpose fail with the intended code, and do the correct ones all pass?
//!
//! F01 and F02 are tried only when the official checkers are found in PATH or through VOLUND_CLAP_VALIDATOR and VOLUND_VST3_VALIDATOR. F03 is tried on macOS,
//! and tests/guide.rs does so with every kind of product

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

/// Every item the host looks at, apart from S02 (which looks at the same things at other rates)
const HOST: &str = "S01,S03,S04,S05,S06,S07,S08,S09,S10,S11,S12,S13,S16,S17,S18,S19,S20,S21,S23,S24,P01,P02,P03,P06,R01,R05,U02,U04";
/// These cannot be seen in plugins not made with VOLUND, or in products that move their knobs themselves
const REPLAY: [&str; 3] = ["S16", "S17", "S18"];
/// In plugins not made with VOLUND, the inside of the window cannot be seen either
const WINDOW: [&str; 2] = ["U02", "U04"];
/// So far, memory allocations can only be counted on Linux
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

// ---- Making the samples ----

struct Samples {
    root: PathBuf,
    _key: File, // once this is closed, another cargo test can use the place
}

/// Builds all samples just once and puts them into the build/ of each product. For what has not changed, the earlier build is used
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
    names.extend(broken_raw().into_iter().chain(["sends", "raw_none", "same_number", "paged", "metered", "placed", "placed_outside", "crowded", "window_lost", "window_long", "window_strange", "output_lost", "output_mixed", "key_unrouted", "first", "next_same", "next_late", "next_other"]).map(str::to_string));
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

/// The name of this computer, as chosen with forge --target
fn here() -> &'static str {
    match (env::consts::OS, env::consts::ARCH) {
        ("windows", "aarch64") => "windows-arm",
        ("linux", "aarch64") => "linux-arm",
        (os, _) => os,
    }
}
/// The files that hold the program of the plugin for this computer. CLAP and VST3
fn programs() -> [String; 2] {
    let cpu = if cfg!(all(windows, target_arch = "aarch64")) { "arm64" } else { env::consts::ARCH };
    match env::consts::OS {
        "macos" => ["clap", "vst3"].map(|format| format!("{NAME}.{format}/Contents/MacOS/{NAME}")),
        "windows" => [format!("{NAME}.clap"), format!("{NAME}.vst3/Contents/{cpu}-win/{NAME}.vst3")],
        _ => [format!("{NAME}.clap"), format!("{NAME}.vst3/Contents/{cpu}-linux/{NAME}.so")],
    }
}
/// The table that lets macOS open a folder as one plugin
const BUNDLE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n<key>CFBundleExecutable</key><string>@</string>\n\
    <key>CFBundleIdentifier</key><string>com.example.temper</string>\n<key>CFBundlePackageType</key><string>BNDL</string>\n</dict></plist>\n";

/// Does not touch a file with the same contents, so that cargo does not rebuild
fn put(scene: &Scene, name: &str, text: &str) {
    if fs::read_to_string(scene.path(name)).ok().as_deref() != Some(text) {
        scene.put(name, text);
    }
}

/// The samples that write CLAP directly
fn is_raw(name: &str) -> bool {
    name.starts_with("raw_")
}
fn broken_raw() -> Vec<&'static str> {
    BROKEN_CLAP.iter().map(|(name, _)| *name).filter(|name| is_raw(name)).collect()
}

/// Makes one of tests/temper/products/ into a product folder
fn make(root: &Path, name: &str, sources: &Path, here: &Path) {
    let product = std::mem::ManuallyDrop::new(Scene { root: root.to_path_buf() }); // left in place, not deleted
    let package = format!("[package]\nname = \"{name}\"\nedition = \"2024\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\nvolund = {{ path = {here:?} }}\n");
    put(&product, "Cargo.toml", &package);
    let source = match name {
        _ if is_raw(name) => "raw",
        "sends" => "receives",
        "output_lost" | "output_mixed" => "outputs",
        "key_unrouted" => "keyed",
        "same_number" | "paged" | "metered" | "placed" | "placed_outside" | "crowded" | "window_lost" | "window_long" | "window_strange" | "first" | "next_same" | "next_late" | "next_other" => "good", // same_number has the same contents, but 2 knobs have the same number
        _ => name,
    };
    for (file, source) in [("src/lib.rs", source), ("src/delay.rs", "delay")] {
        let text = fs::read_to_string(sources.join(format!("{source}.rs"))).unwrap();
        let text = match name {
            _ if source == "delay" => text,
            "placed" => replaced(&text, "volund::params!();", "volund::params!();\nmod parts;"),
            "metered" => replaced(&text, "            self.at = (self.at + 1)", "            b.show(&p.gr, 8.0 * self.level);\n            self.at = (self.at + 1)"),
            "output_lost" => replaced(&text, "            b.add_to(&p.high, i, high);", "            if let Some(out) = b.out(&p.high, 0) {\n                out[i] += high[0];\n            }"), // nowhere if it is off
            "output_mixed" => replaced(&text, "b.add_to(&p.high, i, high)", "if b.out(&p.high, 0).is_some() { b.add_to(&p.high, i, high) } else { b.add_to(&p.low, i, high) }"), // on another one if it is off
            "key_unrouted" => replaced(&text, "bass.map_or(0.0, |bass| bass[i])", "bass.map_or(x[i], |bass| bass[i])"), // its own sound if nothing is connected
            "next_same" => replaced(&text, "loud / (1.0 + loud.abs())", "loud * (1.0 / (1.0 + loud.abs()))"), // only the rounding differs
            "next_late" => replaced(&text, "* s.rate).round() as usize);\n            self.echo", "* s.rate).round() as usize + 100);\n            self.echo"), // the lookahead is 100 samples longer
            "next_other" => replaced(&text, "0.5 * self.echo", "0.4999 * self.echo"), // the level of the echo differs by 1/5000
            _ => text,
        };
        put(&product, file, &text);
    }
    put(&product, "src/parts.rs", include_str!("temper/parts.rs")); // only "placed" uses it
    let mut settings = match name {
        "bare" => SETTINGS.split("[frame]").next().unwrap().to_string(), // Bypass is the only knob
        "good" | "same_number" | "sidechain" | "unrouted" => format!("{SETTINGS}\n[audio]\nsidechain = true\n"),
        "paged" => paged(),
        "metered" => metered(),
        "placed" => placed(),
        "placed_outside" => placed_outside(),
        "crowded" => crowded(),
        "window_lost" => SETTINGS.to_string() + "\n[[page]]\nname = \"Main\"\nparams = [\"drive\", \"size\", \"volund.mix\", \"volund.output\"]\n", // no Shape
        "window_long" => replaced(SETTINGS, "[\"Soft\", \"Hard\"]", "[\"Soft\", \"Hard\", \"A Name Longer Than the Window\"]"),
        "window_strange" => replaced(SETTINGS, "name = \"Drive\"", "name = \"เสียง\""),
        "outputs" | "output_lost" | "output_mixed" => {
            let drums = replaced(&replaced(SETTINGS, "[\"utility\"]", "[\"drum\"]"), "mix = true\n", "");
            drums + "\n[[output]]\nid = \"low\"\nname = \"Low\"\n\n[[output]]\nid = \"high\"\nname = \"High\"\n"
        }
        "keyed" | "key_unrouted" => format!("{SETTINGS}\n[audio]\nsidechain = true\n\n[[sidechain]]\nid = \"bass\"\nname = \"Bass\"\n"),
        "button" | "button_unread" | "button_uneven" | "button_allocates" => buttoned(),
        "receives" => format!("{SETTINGS}\n[audio]\nmidi_in = true\n"),
        "touch_unread" => format!("{SETTINGS}\n[audio]\nmidi_in = true\nmpe = true\n"),
        "sends" | "letters_none" | "letters_uneven" => format!("{SETTINGS}\n[audio]\nmidi_out = true\n"),
        "button_keeps" | "button_forgets" => buttoned() + "\n[[saved]]\nid = \"level\"\ndefault = 0.5\n",
        "first" => first(),
        _ if name.starts_with("next_") => {
            let before = Scene::with(&first());
            before.json(&["check"], 0);
            put(&product, "volund.lock", &before.text("volund.lock")); // the numbers of the knobs go on from the first version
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
        let lock = product.text("volund.lock"); // in this sample, Gain is number 1 and Bypass number 2
        let lock = replaced(&replaced(&lock, "n     = 1\n", "n     = 0\n"), "n     = 2\n", "n     = 1\n");
        product.put("volund.lock", replaced(&lock, "n     = 0\n", "n     = 2\n"));
        return;
    }
    let said = finish(product.volund(&["forge"]).env("CARGO", "no-such-cargo")); // makes only the code of the knobs
    assert_eq!(said.code, Some(3), "{}", said.err);
    if name == "same_number" {
        product.put("build/volund.rs", replaced(&product.text("build/volund.rs"), "n: 5,", "n: 4,")); // volund check would refuse it, so the finished code is broken instead
    }
}

/// The settings of the first version: the contents are the same as good, without the side-chain
fn first() -> String {
    SETTINGS.to_string() + &idle("gone")
}
/// The settings of the next version: one knob removed, one added, one more step, and a side-chain
fn next() -> String {
    let next = replaced(SETTINGS, "\"0.1.0\"", "\"0.2.0\"");
    replaced(&next, "[\"Soft\", \"Hard\"]", "[\"Soft\", \"Hard\", \"Fold\"]") + &idle("extra") + "\n[audio]\nsidechain = true\n"
}
/// A knob that does nothing
fn idle(id: &str) -> String {
    format!("\n[[param]]\nid = \"{id}\"\nname = \"{id}\"\nhelp = \"何もしない\"\nmin = 0.0\nmax = 1.0\ndefault = 0.5\n")
}

/// The folder of a sample product
pub fn sample(name: &str) -> std::mem::ManuallyDrop<Scene> {
    std::mem::ManuallyDrop::new(Scene { root: SAMPLES.root.join(name) })
}
/// The result of checking a sample
fn temper(name: &str, codes: &str, code: i32) -> Value {
    sample(name).json(&["temper", "--only", codes], code)
}
fn codes(list: &Value) -> BTreeSet<&str> {
    texts(list.list(), "code").into_iter().collect()
}

// ---- The samples ----

/// Tries every item. Do only the codes in wanted fail, in every format?
fn fails(name: &str, wanted: &str) {
    let wanted: BTreeSet<_> = wanted.split_whitespace().filter(|code| !UNCOUNTED.contains(code)).collect();
    let data = temper(name, HOST, i32::from(!wanted.is_empty()));
    assert_eq!(codes(data.at("problems")), wanted, "{}", data.pretty());
    let is_clap = is_raw(name) || BROKEN_CLAP.iter().any(|one| one.0 == name);
    // a warning comes from the settings, before any format is built, so it names none
    for problem in data.at("problems").list().iter().filter(|problem| text(problem, "severity") == "error") {
        let found = text(problem, "found");
        assert!(found.contains("CLAP") && (is_clap || found.contains("VST3")), "{found}");
    }
    let unseen: &[&str] = match name {
        "job" | "button_keeps" | "button_forgets" | "touch_unread" | "letters_none" | "letters_uneven" | "outputs" | "output_lost" | "output_mixed" | "keyed" | "key_unrouted" => &["S16", "S18"],
        _ if is_raw(name) || name == "writes" => &REPLAY,
        _ => &[],
    };
    let window: &[&str] = if is_raw(name) { &WINDOW } else { &[] };
    let buttons: &[&str] = if name.starts_with("button") { &[] } else { &["S19"] };
    let fingers: &[&str] = if name == "touch_unread" { &[] } else { &["S20"] };
    let letters: &[&str] = if name.starts_with("letters") { &[] } else { &["S21"] };
    let ports: &[&str] = if name.starts_with("output") || name.starts_with("key") { &[] } else { &["S24"] };
    let history: &[&str] = if name.starts_with("history") { &[] } else { &["S23"] };
    assert_eq!(codes(data.at("skipped")), unseen.iter().chain(window).chain(buttons).chain(fingers).chain(letters).chain(history).chain(ports).chain(UNCOUNTED).copied().collect(), "{}", data.pretty());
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
    history "",
    full_scale "",
    writes "",
    button "",
    button_keeps "",
    job "",
    outputs "",
    keyed "",
    placed "",
    crowded "",
    bare "",
    raw_none "",
}
samples! { BROKEN broken:
    allocates "R01",
    block_length "S01 S08 S16",
    bounce "S10",
    button_allocates "R01",
    button_uneven "S19",
    button_forgets "P02",
    button_unread "S19",
    history_short "S23",
    latency "S03",
    latency_setting "S03",
    leaks "R05",
    letters_none "S21",
    letters_uneven "S21",
    memory "S16 S17 S18",
    mono "S12",
    key_unrouted "S24",
    no_sound "S03",
    output_lost "S24",
    output_mixed "S24",
    rate_change "S09",
    reset "S05 S16 S18",
    sidechain "S12",
    silence_cost "S07",
    tail "S04",
    tempo_cost "S11",
    too_loud "P01",
    touch_unread "S20",
    unrouted "S12",
    placed_outside "U02 U04",
    window_lost "U02",
    window_long "U04",
    window_strange "U04",
}
// CLAP only: VST3 cannot tell the host that the frame silenced a broken value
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

/// The same plugin stops the host if it plays a test signal. S17 must still reach it.
#[test]
fn note_ports_skip_replay_before_playing() {
    for name in ["receives", "sends"] {
        let data = temper(name, "S16,S17,S18", 1);
        assert_eq!(codes(data.at("skipped")), ["S16", "S18"].into(), "{name}: {}", data.pretty());
        assert_eq!(codes(data.at("problems")), ["S17"].into(), "{name}: {}", data.pretty());
        let found = text(only(&data), "found");
        assert!(found.contains("CLAP") && found.contains("VST3"), "{name}: {found}");
    }
}

/// No sample is left unused
#[test]
fn every_sample_is_used() {
    let others = ["crashes_on_open", "fixed_echo", "fixed_filter", "known", "metered", "paged", "rate", "receives", "same_number", "sends", "tempo_hangs"]; // used in the tests below and in look
    let versions = ["first", "next_same", "next_late", "next_other"];
    let used: BTreeSet<_> = [GOOD, BROKEN, BROKEN_CLAP].into_iter().flatten().map(|one| one.0).chain(others).chain(versions).collect();
    let made = fs::read_dir(&SAMPLES.root).unwrap().map(|one| one.unwrap().path()).filter(|path| path.join("volund.toml").exists());
    assert_eq!(made.map(|path| path.file_name().unwrap().to_str().unwrap().to_string()).collect::<BTreeSet<_>>(), used.into_iter().map(str::to_string).collect());
}

/// With meters, it passes all checks, just like the sample without them
#[test]
fn with_meters() {
    let data = temper("metered", HOST, 0);
    assert_eq!(data.at("problems").list(), []);
}

/// Correct only at 48 kHz
#[test]
fn wrong_at_other_rates() {
    let data = temper("rate", "S02,S03", 1);
    assert_eq!(text(only(&data), "code"), "S02");
    assert!(text(only(&data), "found").contains("S03 (44100, 88200, 96000, 176400, 192000 Hz)"), "{}", data.pretty());
}

/// Passes the other checks at every rate, but the sound changes
#[test]
fn fixed_to_one_rate() {
    for name in ["fixed_filter", "fixed_echo"] {
        let data = temper(name, "S02", 1);
        let found = text(only(&data), "found");
        assert!(found.contains("96000 Hz against 192000 Hz") && !found.contains("S0"), "{name}: {found}");
    }
}

#[test]
fn rates_wait_for_the_first() {
    let data = temper("latency", "S02,S03", 1);
    assert_eq!(text(only(&data), "code"), "S03");
    assert!(text(&data.at("skipped").list()[0], "reason").contains("S03"));
    assert_eq!(text(only(&temper("latency", "S02", 1)), "code"), "S02"); // found even if S03 was not asked for
}

#[test]
fn an_endless_call() {
    let data = temper("tempo_hangs", "S11", 1);
    let problems = data.at("problems").list();
    assert!(!problems.is_empty() && problems.iter().all(|one| text(one, "found").contains("no return after 10 seconds")), "{}", data.pretty());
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

// ---- The official checkers ----

/// Is the tool there? If not, that test is not done
pub fn has_validator(format: &str) -> bool {
    let name = env::var_os(format!("VOLUND_{}_VALIDATOR", format.to_uppercase())).unwrap_or(format!("{format}-validator").into());
    let found = env::split_paths(&env::var_os("PATH").unwrap_or_default()).any(|folder| folder.join(&name).is_file());
    assert!(found || env::var_os(format!("VOLUND_{}_VALIDATOR", format.to_uppercase())).is_none(), "the {format}-validator set by the environment variable is missing: {name:?}");
    if !found {
        eprintln!("not tested, because there is no {format}-validator");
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
        assert_eq!([text(only(&data), "found"), text(only(&data), "expected")], ["VST3: 1 failed (Scan Parameters)", "0 failed"]);
        assert!(text(only(&data), "why").contains("ID already used"));
    }
}

/// An AU that macOS cannot open. auval says so, and nothing stays in the folder of the user
#[cfg(target_os = "macos")]
#[test]
fn the_official_au_check() {
    let parent = Scene::new();
    parent.json(&["new", "dull-blade"], 0);
    let product = Scene { root: parent.path("dull-blade") };
    product.json(&["forge"], 0);
    assert_eq!(product.json(&["temper", "--only", "F03"], 0).at("skipped").list(), []);
    let list = "build/Dull Blade.component/Contents/Info.plist";
    let now = product.text(list);
    let entry = crate::scene::between(now.split_once("factoryFunction</key>").unwrap().1, "<string>", "</string>");
    product.put(list, replaced(&now, &format!("<string>{entry}</string>"), "<string>NoSuchFunction</string>"));
    let data = product.json(&["temper", "--only", "F03"], 1);
    assert!(text(only(&data), "found").starts_with("AU: "), "{}", data.pretty());
    let there = Path::new(&env::var_os("HOME").unwrap()).join("Library/Audio/Plug-Ins/Components/Dull Blade.component");
    assert!(!there.exists());
}

// ---- The commands ----

/// A product with the sample name placed in build/ as if forge had made it
pub fn product(name: &str) -> Scene {
    let settings = match name {
        "paged" => paged(),
        "metered" => metered(),
        "placed" => placed(),
        "placed_outside" => placed_outside(),
        "crowded" => crowded(),
        "button" => buttoned(),
        _ => SETTINGS.to_string(),
    };
    let scene = Scene::with(&settings);
    build(&scene, name);
    scene
}
/// One whose window was put together by hand, with a part of its own
fn placed() -> String {
    let one = |id: &str, rest: &str| format!("\n[[place]]\nid = \"{id}\"\n{rest}\n");
    let own = "\n[[place]]\nown = \"parts::pad\"\nparams = [\"drive\", \"volund.mix\"]\nreadout = \"out\"\nat = [260, 70]\n";
    let window = "\n[ui]\nsize = [460, 380]\nhidden = [\"volund.output\"]\n\n[[readout]]\nid = \"out\"\nname = \"Out\"\nkind = \"output\"\n";
    let places = [one("volund.title", "at = [28, 18]"), one("volund.bypass", "at = [330, 14]"), one("size", "at = [28, 70]\nscale = 1.5"), one("shape", "at = [40, 300]\nwidth = 200"), own.into()];
    [SETTINGS, window, &places.concat()].concat()
}
/// The same with Shape half outside the window, and without the part of its own
fn placed_outside() -> String {
    let own = "own = \"parts::pad\"\nparams = [\"drive\", \"volund.mix\"]\nreadout = \"out\"";
    let window = replaced(&placed(), "at = [40, 300]", "at = [440, 300]");
    replaced(&replaced(&window, own, "id = \"drive\""), "hidden = [", "hidden = [\"volund.mix\", ")
}
/// So many parameters that the window is divided into pages by itself, in a window smaller than they need
fn crowded() -> String {
    let more = (1..=24).map(|i| format!("\n[[param]]\nid = \"more{i}\"\nname = \"More {i}\"\nhelp = \"試す\"\nmin = 0.0\nmax = 1.0\ndefault = 0.5\n"));
    SETTINGS.to_string() + &more.collect::<String>() + "\n[ui]\nsize = [420, 300]\n"
}
/// One whose window is divided into 2 pages
fn paged() -> String {
    format!("{SETTINGS}\n[[page]]\nname = \"Tone\"\nparams = [\"drive\", \"shape\"]\n\n[[page]]\nname = \"Out\"\nparams = [\"size\", \"volund.mix\", \"volund.output\"]\n")
}
/// The correct sample with meters
fn metered() -> String {
    let one = |id: &str, rest: &str| format!("\n[[readout]]\nid = \"{id}\"\nname = \"{id}\"\n{rest}\n");
    [SETTINGS, "\n[audio]\nsidechain = true\n", &one("in", "kind = \"input\"\nlook = \"tilt\""), &one("gr", "kind = \"gain-reduction\""), &one("out", "kind = \"output\"\nlook = \"spectrum\""), &one("diff", "kind = \"change\"")].concat()
}
/// One with 2 buttons
fn buttoned() -> String {
    let one = |id: &str, name: &str, rest: &str| format!("\n[[action]]\nid = \"{id}\"\nname = \"{name}\"\nhelp = \"試す\"\n{rest}\n");
    [SETTINGS, &one("learn", "Learn", "look = \"curl\""), &one("clear", "Clear", "hold = true")].concat()
}
/// Places the sample name in build/ as if forge had made it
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
    told(command.env("VOLUND_CLAP_VALIDATOR", "/nowhere").env("VOLUND_VST3_VALIDATOR", "/nowhere").env("VOLUND_AU_VALIDATOR", "/nowhere"), 0)
}

#[test]
fn everything() {
    let scene = product("good");
    let data = without_validators(&scene, &[]);
    let count = 23 + UNCOUNTED.len();
    assert_eq!(summary(&data), format!("52 checks: {} passed, 0 failed, {count} skipped", 52 - count));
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
    let count = 12 + UNCOUNTED.contains(&"R01") as usize;
    assert_eq!(summary(&without_validators(&product("good"), &["--quick"])), format!("25 checks: {} passed, 0 failed, {count} skipped", 25 - count));
}

#[test]
fn only_what_was_asked() {
    let scene = product("block_length");
    let data = scene.json(&["temper", "--only", "s01,S03,R03"], 1);
    assert_eq!(summary(&data), "3 checks: 1 passed, 1 failed, 1 skipped");
    assert_eq!((text(only(&data), "code"), text(only(&data), "expected")), ("S01", "below -120 dBFS"));
    assert_eq!(text(only(&scene.json(&["temper", "--only", "S99"], 2)), "title"), "unknown check: S99");
}

#[test]
fn relaxed_limits() {
    let scene = product("block_length");
    let relax = |code: &str| format!("{SETTINGS}[[temper.allow]]\ncheck = \"{code}\"\nvalue = 6\nreason = \"ためし\"\n");
    scene.put("volund.toml", relax("S01"));
    let data = scene.json(&["temper", "--only", "S01"], 0);
    let [relaxed] = data.at("relaxed").list() else { panic!("{}", data.pretty()) };
    assert_eq!((text(relaxed, "code"), relaxed.at("value").whole(), text(relaxed, "reason")), ("S01", Some(6), "ためし"));
    assert_eq!(summary(&data), "1 checks: 1 passed, 0 failed, 0 skipped; 1 with a relaxed limit (S01)");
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
    assert!(skipped(&scene).contains(&format!("there is no build/{NAME}.vst3 for this computer")));

    // made on another computer by choosing this OS
    let here = here();
    fs::create_dir(scene.path(&format!("build/{here}"))).unwrap();
    fs::rename(scene.path(&format!("build/{NAME}.clap")), scene.path(&format!("build/{here}/{NAME}.clap"))).unwrap();
    assert!(skipped(&scene).contains(&format!("there is no build/{here}/{NAME}.vst3 for this computer")));
}

/// A build/ made on a computer with another OS, brought here as it is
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
    other[18] = 40; // for 32-bit ARM
    for (clap, inside) in [(b"MZ".to_vec(), "x86_64-win"), (other, "arm-linux")] {
        scene.put(&format!("build/{NAME}.clap"), clap);
        scene.put(&format!("build/{NAME}.vst3/Contents/{inside}/{NAME}"), "");
        assert_eq!(scene.json(&["temper", "--only", "S13"], 0).at("skipped").list(), []);
        fs::remove_dir_all(scene.path(&format!("build/{NAME}.vst3"))).unwrap();
    }
    // if there is at least one for this computer, build/ is the one looked at
    scene.put(&format!("build/{NAME}.clap"), real);
    assert!(text(&scene.json(&["temper", "--only", "S13"], 0).at("skipped").list()[0], "reason").contains(&format!(" build/{NAME}.vst3 for this computer")));

    // there are only builds for other systems
    fs::remove_dir_all(scene.path("build")).unwrap();
    scene.put(&format!("build/{NAME}.clap/Contents/MacOS/{NAME}"), b"\xca\xfe\xba\xbe");
    let data = scene.json(&["temper"], 2);
    assert!(text(only(&data), "title").contains("no plug-in that this computer can open") && text(only(&data), "expected").contains(&format!("build/{NAME}.clap")));
}

#[test]
fn wrong_settings() {
    let scene = Scene::with(&replaced(SETTINGS, "version = \"0.1.0\"", "version = 1"));
    assert!(summary(&scene.json(&["temper"], 2)).contains("the plug-in is not tested"));
    assert!(summary(&scene.json(&["temper", "--record"], 2)).contains("until they are fixed"));
}

// ---- Songs from previous versions (S14, P04, --record) ----

const FIRST: &str = "tests/states/0.1.0.toml";
const SECOND: &str = "tests/states/0.2.0.toml";

/// A product with name as 0.1.0, and its songs recorded
fn recorded(name: &str) -> Scene {
    let scene = product(name);
    if name == "first" {
        scene.put("volund.toml", first());
    }
    let data = scene.json(&["temper", "--record"], 0);
    assert_eq!(summary(&data), "recorded 4 songs of 0.1.0; commit them");
    assert_eq!(text(data.at("files"), "record"), FIRST);
    scene
}
/// Turns it into the next version. name is what it contains
fn update(scene: &Scene, name: &str) {
    scene.put("volund.toml", next());
    build(scene, name);
}
fn songs(scene: &Scene, code: i32) -> Value {
    scene.json(&["temper", "--only", "S14,P04"], code)
}
/// Every recorded song sounds the same in every format
fn passes(scene: &Scene, measured: &str) {
    let data = songs(scene, 0);
    assert_eq!(summary(&data), "2 checks: 2 passed, 0 failed, 0 skipped", "{}", data.pretty());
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
    passes(&scene, "4 songs, bit-identical"); // even when songs recorded in CLAP are opened in VST3
    scene.json(&["temper", "--record"], 0);
    assert_eq!(scene.text(FIRST), record); // the same however often it is recorded
}

/// Songs from previous versions sound the same even when knobs and steps are added or removed
#[test]
fn an_update_with_the_same_sound() {
    let scene = recorded("first");
    let first = scene.text(FIRST);
    update(&scene, "next_same");
    passes(&scene, "4 songs, differences up to about -1"); // smaller than −120 dBFS
    let data = scene.json(&["temper", "--record"], 0); // the sound is still the earlier one, so it is added without asking a person
    assert_eq!((summary(&data), text(data.at("files"), "record")), ("recorded 4 songs of 0.2.0; commit them", SECOND));
    assert_eq!(scene.text(FIRST), first); // always compared with the first sound, so that it does not drift little by little
    passes(&scene, "8 songs, differences up to about -1");
}

/// The added latency is compensated before comparing. Only the song in which the knobs take effect at another place becomes a different sound
#[test]
fn an_update_with_more_latency() {
    let scene = recorded("first");
    update(&scene, "next_late");
    let data = songs(&scene, 1);
    let found = text(only(&data), "found");
    assert!(found.starts_with("CLAP, VST3: 0.1.0 moving: ") && !found.contains("more songs"), "{found}");
}

/// Changing just one place is enough to see that the songs from previous versions sound different
#[cfg(target_os = "linux")] // on other systems, a person at the terminal cannot be simulated
#[test]
fn an_update_with_another_sound() {
    let scene = recorded("first");
    let first = scene.text(FIRST);
    update(&scene, "next_other");
    let data = songs(&scene, 1);
    let problem = only(&data); // it can be read, so P04 passes
    assert_eq!((text(problem, "code"), text(problem, "expected")), ("S14", "below -120 dBFS"));
    let found = text(problem, "found");
    let level: i32 = between(found, ": difference about ", " dBFS, from 0.00 s").parse().unwrap(); // the echo is at about −20 dBFS. 1/5000 of that
    assert!(found.starts_with("CLAP, VST3: 0.1.0 ") && (-100..-80).contains(&level), "{found}");

    // if no person is watching, it is not accepted
    let data = scene.json(&["temper", "--record"], 5);
    let list = text(only(&data), "found");
    let levels: Vec<i32> = list.split(" / ").map(|one| between(one, ": difference about ", " dBFS").parse().unwrap()).collect();
    assert!(list.starts_with("0.1.0 default: difference about -") && levels.len() == 4 && levels.iter().max() == Some(&level), "{list} / {found}");
    assert_eq!((scene.text(FIRST), scene.path(SECOND).exists()), (first.clone(), false));
    let (code, screen, _) = answer(&scene, "temper --record", "Temper\n", || {});
    assert_eq!((code, screen.contains("0.1.0 default: difference about -"), scene.text(FIRST) == first, scene.path(SECOND).exists()), (Some(5), true, true, false));

    // if the sound is put back after refusing, the refused sound does not remain
    build(&scene, "next_same");
    scene.json(&["temper", "--record"], 0);
    assert_eq!(scene.text(FIRST), first);
    fs::remove_file(scene.path(SECOND)).unwrap();
    build(&scene, "next_other");

    let (code, screen, out) = answer(&scene, "temper --record", "Temper Test\n", || {});
    assert_eq!((code, &*out), (Some(0), "recorded 4 songs of 0.2.0; 4 songs have a new sound (0.1.0); commit them\n"), "{screen}");
    let (old, new) = (scene.text(FIRST), scene.text(SECOND));
    let lines = |record: &str, key: &str| record.lines().filter(|line| line.starts_with(key)).map(str::to_string).collect::<Vec<_>>();
    for key in ["name", "rate", "state", "moves"] {
        assert_eq!(lines(&old, key), lines(&first, key)); // the songs stay as they are. Only the sound changes
    }
    assert!(lines(&old, "bits").iter().zip(lines(&first, "bits")).all(|(old, first)| *old != first));
    assert_eq!(new.matches("[[song]]").count(), 4);
    passes(&scene, "8 songs, bit-identical");
}

/// In a product with a relaxed limit, a difference within it does not count as a changed sound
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

/// A committed record is the sound of that version. To change it, raise the version
#[test]
fn the_same_version_with_another_sound() {
    let scene = recorded("good");
    scene.git(&["init", "-q"]);
    build(&scene, "silence_cost");
    let changed = scene.text(FIRST);
    scene.json(&["temper", "--record"], 0); // before the commit, it can be recorded again freely
    assert_ne!(scene.text(FIRST), changed);
    build(&scene, "good");
    scene.json(&["temper", "--record"], 0);
    assert_eq!(scene.text(FIRST), changed);
    fs::copy(scene.path(FIRST), scene.path("tests/states/0.0.9.toml")).unwrap();
    build(&scene, "silence_cost");
    let data = scene.json(&["temper", "--record"], 0); // songs that are not committed yet do not need a person, even those of a previous version
    assert_eq!(summary(&data), "recorded 4 songs of 0.1.0; 4 songs have a new sound (0.0.9); commit them"); // 0.1.0, which was recorded again, is not counted
    assert_ne!(scene.text("tests/states/0.0.9.toml"), changed);
    fs::remove_file(scene.path("tests/states/0.0.9.toml")).unwrap();
    build(&scene, "good");
    scene.json(&["temper", "--record"], 0);

    scene.commit();
    let data = scene.json(&["temper", "--record"], 0);
    assert_eq!((summary(&data), data.at("files").at("record")), ("0.1.0 is already recorded, and its sound has not changed", &Value::Null));
    build(&scene, "silence_cost");
    let data = scene.json(&["temper", "--record"], 1);
    assert!(text(only(&data), "fix").contains("raise version in volund.toml"), "{}", data.pretty());
    assert_eq!(scene.text(FIRST), changed);
}

/// Committed records that are edited by hand or deleted do not pass
#[cfg(target_os = "linux")]
#[test]
fn a_touched_record() {
    let scene = recorded("first");
    scene.git(&["init", "-q"]);
    scene.commit();
    passes(&scene, "4 songs, bit-identical");
    update(&scene, "next_other");
    let (code, screen, _) = answer(&scene, "temper --record", "Temper Test\n", || {});
    assert_eq!(code, Some(0), "{screen}");
    let problem = songs(&scene, 1); // even what a person accepted is stopped until it is committed
    assert!(text(only(&problem), "title").contains(FIRST) && text(only(&problem), "fix").contains("If a person accepted it with volund temper --record, commit it"), "{}", problem.pretty());
    scene.commit();
    passes(&scene, "8 songs, bit-identical");

    fs::remove_file(scene.path(FIRST)).unwrap();
    for data in [songs(&scene, 1), scene.json(&["temper", "--record"], 1)] {
        assert_eq!(text(only(&data), "code"), "S14");
        assert!(text(only(&data), "title").contains(FIRST) && text(only(&data), "fix").contains("git checkout HEAD -- tests/states"), "{}", data.pretty());
    }
}

/// When a record cannot be read, and when the saved data cannot be read
#[test]
fn records_that_cannot_be_read() {
    let scene = recorded("good");
    let record = scene.text(FIRST);
    let state = record.lines().find(|line| line.starts_with("state")).unwrap();
    for (bad, told) in [
        ("[[song".to_string(), "0.1.0.toml:1"),
        (replaced(&record, "rate  = 48000\n", ""), "default"),
        (replaced(&record, "format = 1", "format = 2"), "newer VOLUND"),
        (replaced(&record, state, "state = \"Vk9MVU5E\""), "0.1.0 default"),
    ] {
        scene.put(FIRST, bad);
        let data = songs(&scene, 1);
        assert_eq!((text(only(&data), "code"), text(&data.at("skipped").list()[0], "code")), ("P04", "S14"), "{}", data.pretty());
        assert!(text(&data.at("skipped").list()[0], "reason").contains("P04"));
        assert!(text(only(&data), "found").contains(told), "{told}: {}", data.pretty());
        assert_eq!(text(only(&scene.json(&["temper", "--record"], 1)), "code"), "P04");
    }
}

/// The version was raised, but nothing was rebuilt
#[test]
fn a_stale_build() {
    let scene = product("good");
    scene.put("volund.toml", next());
    let data = scene.json(&["temper", "--record"], 2);
    assert_eq!([text(only(&data), "found"), text(only(&data), "expected"), text(only(&data), "fix")], ["0.1.0", "0.2.0", "volund forge"]);
    assert!(!scene.path(SECOND).exists());
}

/// Products that sound different every time, and products that output broken values, are not recorded
#[test]
fn a_sound_that_cannot_be_recorded() {
    for (name, code) in [("bounce", "S10"), ("too_loud", "P01")] {
        let scene = product(name);
        assert_eq!(text(only(&scene.json(&["temper", "--record"], 1)), "code"), code);
        assert!(!scene.path(FIRST).exists());
    }
}
