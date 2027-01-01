//! build/volund.rs (docs/spec.md 6.2). Really compiles it and checks the values the product sees

use crate::scene::{Scene, between, example, replaced};
use crate::{finish, told};
use std::fs::{self, File};
use std::path::Path;
use std::sync::LazyLock;

/// Text that turns into other text, or does not compile, if it is written the wrong way
const NASTY: [&str; 6] = ["引用 \" と \\ と \\n", "三連 {} {0} }}", "なめらか 🗡 é", "%s %d {} // /* */", "'x' \\u{3042} \\x41 1", "r#\"(x)\"#"];

/// Everything the product can see. Text is printed as a row of bytes
const DUMP: &str = r#"
use volund::Steps;
use volund::glue::Knobs;

volund::params!();

fn main() {
    let it = Params::INFO;
    println!("{:?}", it.params.iter().map(|p| (p.n, p.id, p.slot)).collect::<Vec<_>>());
    for text in [it.id, it.name, it.version, it.summary, it.vendor, it.url, it.au_type, it.au_subtype, it.au_maker] {
        println!("{:?}", text.to_bytes());
    }
    println!("{} {:?}", it.vst3_features, it.features);
    println!("{}", it.vst3_id.map(|byte| format!("{byte:02x}")).concat());
    println!("{:?}", (it.mono, it.stereo, it.sidechain, it.live_bypass, it.replay));
    for p in it.params.iter().filter(|p| p.slot.is_some()) {
        let labels = (p.min_label.is_some(), p.max_label.is_some());
        println!("{:?}", (p.min, p.max, p.default, p.k, p.smooth_ms, p.curve, p.automate, p.restart, labels));
        let texts = [p.id, p.name, p.help, p.unit].into_iter().chain(p.min_label).chain(p.max_label);
        texts.chain(p.steps.iter().copied()).for_each(|text| println!("{:?}", text.as_bytes()));
    }
    it.pages.iter().for_each(|page| println!("{:?} {:?}", page.name.as_bytes(), page.params));

    use FilterType as T;
    let names = [T::SoftClip, T::_1_4, T::Minus6DB, T::Plus6DB, T::CSharp, T::なめらか, T::Step6, T::_2, T::AB, T::É, T::DE, T::X, T::EMinus6];
    assert!(names.into_iter().enumerate().all(|(i, name)| name.index() == i && T::from_index(i) == name));
}
"#;

/// Only the number of knobs and their order
const COUNT: &str = r#"
use volund::glue::Knobs;

volund::params!();

fn main() {
    let (it, mut seats) = (Params::INFO, 0);
    <Params as Knobs>::new().each(&mut |_| seats += 1);
    println!("{} {seats} {}", it.params.len(), it.pages.len());
    println!("{:?}", it.params.iter().take(6).map(|p| (p.n, p.id, p.slot)).collect::<Vec<_>>());
}
"#;

/// So that the same place is not used at the same time as another cargo test
static KEY: LazyLock<File> = LazyLock::new(|| {
    let key = File::create(Path::new(env!("CARGO_TARGET_TMPDIR")).join("生成コード の 鍵")).unwrap();
    key.lock().unwrap();
    key
});

/// Always made in the same place, so that VOLUND is compiled once and reused. The programs all end up in one place, so name differs for each test
fn product(name: &str) -> Scene {
    LazyLock::force(&KEY);
    let product = Scene { root: Path::new(env!("CARGO_TARGET_TMPDIR")).join("生成コード").join(name) };
    let _ = fs::remove_dir_all(&product.root);
    let here = env!("CARGO_MANIFEST_DIR");
    let package = format!("[package]\nname = {name:?}\nedition = \"2024\"\n\n[dependencies]\nvolund = {{ path = {here:?} }}\n\n[workspace]\n");
    product.put("Cargo.toml", package);
    product
}

/// Uses the code made from text in source, and returns what it printed. Warnings count as failures too
fn run(product: &Scene, text: &str, source: &str) -> String {
    product.put("volund.toml", text);
    product.put("src/main.rs", source);
    told(product.volund(&["forge", "--json"]).env("CARGO", "no-such-cargo"), 3); // stops right after the code is made
    let said = finish(product.command("cargo").args(["run", "--quiet"]).env("CARGO_TARGET_DIR", product.path("../target")));
    assert_eq!((said.code, &*said.err), (Some(0), ""));
    said.out
}

/// The part of the sample before the knobs
fn head() -> &'static str {
    example().split_once("[[param]]").unwrap().0
}
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The contents of volund.toml and volund.lock go unchanged into the items that src/glue.rs defines
#[test]
fn contents_arrive_unchanged() {
    let summary = NASTY.join(" ");
    let mut text = replaced(head(), "[frame]", "[frame]\nautogain = true\ndelta = true");
    text = replaced(&text, "sidechain = false", "sidechain = true\nlive = \"bypass\"\nreplay = false");
    text = replaced(&text, &quoted(between(head(), "summary  = \"", "\"")), &quoted(&summary));

    let curves = [
        ("lin", "-1e-7", "3.4e38", "automate = false", "", "(-1e-7, 3.4e38, 3.4e38, 1.0, 20.0, Lin, false, false, (false, true))"),
        ("log", "20", "20000", "unit = \"Hz\"\nsmooth_ms = 0.5", "Hz", "(20.0, 20000.0, 20000.0, 1.0, 0.5, Log, true, false, (false, true))"),
        ("skew", "0", "1", "k = 0.3\nrestart = true", "", "(0.0, 1.0, 1.0, 0.3, 20.0, Skew, false, true, (false, true))"),
        ("symlog", "-8", "8", "", "", "(-8.0, 8.0, 8.0, 2000.0, 20.0, SymLog, true, false, (false, true))"),
        ("fader", "-100", "10", "unit = \"dB\"", "dB", "(-100.0, 10.0, 10.0, 1.0, 20.0, Fader, true, false, (true, true))"),
    ];
    let mut params = Vec::new();
    let mut put = |numbers: String, texts: &[&str]| {
        params.push(numbers);
        params.extend(texts.iter().map(|text| format!("{:?}", text.as_bytes())));
    };
    for ((curve, min, max, more, unit, numbers), name) in curves.into_iter().zip(NASTY) {
        let (id, label) = (format!("{curve}.b_c"), quoted(name));
        text += &format!("[[param]]\nid = \"{id}\"\nname = {label}\nhelp = \"\"\"\n1 行目\n{}\"\"\"\n", &label[1..label.len() - 1]);
        text += &format!("min = {min}\nmax = {max}\ndefault = {max}\ncurve = \"{curve}\"\nmax_label = {label}\n{more}\n");
        let low = if curve == "fader" { Some("Off") } else { None }; // added even if it is not written
        put(numbers.to_string(), &[&id, name, &format!("1 行目\n{name}"), unit].into_iter().chain(low).chain([name]).collect::<Vec<_>>());
    }
    let mut steps = vec!["Soft Clip", "1/4", "-6 dB", "+6 dB", "C#", "なめらか", "★", "×2", "A-B", "é", "D・E", "x²", "E -6"];
    steps.extend(NASTY);
    let list: Vec<_> = steps.iter().map(|step| quoted(step)).collect();
    text += &format!("[[param]]\nid = \"filter.type\"\nname = \"型\"\nhelp = \"試し\"\nsteps = [{}]\ndefault = \"★\"\n", list.join(", "));
    let last = steps.len() - 1;
    put(format!("(0.0, {last}.0, 6.0, 1.0, 0.0, Step, true, false, (false, false))"), &[&["filter.type", "型", "試し", ""], &*steps].concat());

    let product = product("contents");
    let out = run(&product, &text, DUMP);
    let lock = product.text("volund.lock");
    let recorded = |key: &str| between(&lock, &format!("{key:<11} = \""), "\"").to_string();
    let texts = ["com.example.first-blade", "First Blade", "0.1.0", &summary, "Example Audio", "https://example.com"];
    let mut expected: Vec<_> = texts.into_iter().chain(["aufx", &recorded("au_subtype"), "Exmp"]).map(|text| format!("{:?}", text.as_bytes())).collect();
    expected.insert(0, {
        let frame = ["bypass", "mix", "output", "autogain", "delta"].into_iter().enumerate().map(|(i, id)| format!("({}, \"volund.{id}\", None)", i + 1));
        let own = curves.iter().map(|curve| format!("{}.b_c", curve.0)).chain(["filter.type".to_string()]).enumerate();
        format!("[{}]", frame.chain(own.map(|(i, id)| format!("({}, {id:?}, Some({i}))", i + 6))).collect::<Vec<_>>().join(", "))
    });
    expected.push("Fx|Distortion [\"audio-effect\", \"distortion\", \"stereo\", \"mono\"]".to_string());
    expected.push(recorded("vst3"));
    expected.push("(true, true, true, true, false)".to_string());
    expected.extend(params);
    let mut shown = out.lines();
    expected.iter().for_each(|line| assert_eq!(shown.next(), Some(&**line)));
    let pages: Vec<_> = shown.map(|page| page.split_once("] [").unwrap().1).collect();
    assert_eq!(pages, ["6, 7, 8, 9, 10, 11, 2, 3]", "4, 5]"]); // the knobs of the product, then those of the frame, 8 to a page
}

#[test]
fn no_params_and_many() {
    let product = product("counts");
    let (before, frame) = head().split_once("[frame]").unwrap();
    assert!(!frame.contains("\n[")); // [frame] is the last table before the knobs
    let many: String = (0..1024).map(|i| format!("[[param]]\nid = \"p{i}\"\nname = \"P{i}\"\nhelp = \"試し\"\nmin = 0\nmax = 1\ndefault = 0\n")).collect();
    for (text, counts) in [(before, "1 0 0"), (head(), "3 0 1"), (&(head().to_string() + &many), "1027 1024 129")] {
        assert_eq!(run(&product, text, COUNT).lines().next(), Some(counts));
    }
}

/// Even after reordering, the host sees them in the order of their numbers. slot follows the order in volund.toml
#[test]
fn numbers_follow_the_lock() {
    let product = product("order");
    let row = |drive, tone, shape| {
        let own = format!("(4, \"drive\", Some({drive})), (5, \"tone\", Some({tone})), (6, \"shape\", Some({shape}))");
        format!("6 3 1\n[(1, \"volund.bypass\", None), (2, \"volund.mix\", None), (3, \"volund.output\", None), {own}]\n")
    };
    assert_eq!(run(&product, example(), COUNT), row(0, 1, 2));
    let (head, params) = example().split_once("[[param]]").unwrap();
    let (drive, rest) = params.split_once("\n\n").unwrap();
    let moved = replaced(rest, "[[page]]", &format!("[[param]]{drive}\n\n[[page]]"));
    assert_eq!(run(&product, &format!("{head}{moved}"), COUNT), row(2, 0, 1));
}

/// The numbers of [[saved]] in a sound, with the number of the row
#[test]
fn sounds_arrive_with_their_numbers() {
    let product = product("numbers");
    product.put("presets/It.vpreset", "VOLUND-PRESET 1\nplugin=com.example.first-blade\nprofile=1 -2.5\nprofile=3e-20\n");
    let text = format!("{}\n[[saved]]\nid = \"times\"\n\n[[saved]]\nid = \"profile\"\ncount = 3\npreset = true\n", example());
    let dump = COUNT.replace("println!(\"{}", "println!(\"{:?} {:?}\", it.sounds[0].saved, it.saved.iter().map(|s| s.preset).collect::<Vec<_>>());\n    println!(\"{}");
    let shown = run(&product, &text, &dump);
    assert_eq!(shown.lines().next(), Some("[(1, [1.0, -2.5, 3e-20])] [false, true]"));
}

/// The sounds in presets/, in the order of their names, with the numbers of volund.lock
#[test]
fn sounds_arrive_unchanged() {
    let product = product("sounds");
    let head = "VOLUND-PRESET 1\nplugin=com.example.first-blade\n";
    for (name, text) in [("夜 é", "tone=500\n\ndrive=0.1"), ("Air", "shape=Hard\r\nvolund.mix=35\n"), ("Zero", "")] {
        product.put(&format!("presets/{name}.vpreset"), format!("{head}{text}"));
    }
    product.put("presets/notes.txt", "not a sound");
    product.put("presets/.hidden.vpreset", "not a sound");
    let dump = COUNT.replace("println!(\"{}", "println!(\"{:?}\", it.sounds.iter().map(|s| (s.name, s.values)).collect::<Vec<_>>());\n    println!(\"{}");
    let shown = run(&product, example(), &dump);
    assert_eq!(shown.lines().next(), Some(r#"[("Air", [(6, 1.0), (2, 35.0)]), ("Zero", []), ("夜 é", [(5, 500.0), (4, 0.1)])]"#));
}
