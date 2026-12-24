//! build/volund.rs（docs/spec.md 6.2 章）。本当にコンパイルして、製品から見える値を確かめる

use crate::scene::{Scene, between, example, replaced};
use crate::{finish, told};
use std::fs::{self, File};
use std::path::Path;
use std::sync::LazyLock;

/// 書き方を間違えると、別の文字になるか、コンパイルできない文字
const NASTY: [&str; 6] = ["引用 \" と \\ と \\n", "三連 {} {0} }}", "なめらか 🗡 é", "%s %d {} // /* */", "'x' \\u{3042} \\x41 1", "r#\"(x)\"#"];

/// 製品から見えるものの全部。文字は、バイトの並びで出す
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

/// つまみの数と順番だけ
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

/// ほかの cargo test と、同じ場所を同時に使わないように
static KEY: LazyLock<File> = LazyLock::new(|| {
    let key = File::create(Path::new(env!("CARGO_TARGET_TMPDIR")).join("生成コード の 鍵")).unwrap();
    key.lock().unwrap();
    key
});

/// いつも同じ場所に作る。VOLUND を 1 度だけコンパイルして、使い回す。できるプログラムの置き場が同じなので、name は試験ごとに変える
fn product(name: &str) -> Scene {
    LazyLock::force(&KEY);
    let product = Scene { root: Path::new(env!("CARGO_TARGET_TMPDIR")).join("生成コード").join(name) };
    let _ = fs::remove_dir_all(&product.root);
    let here = env!("CARGO_MANIFEST_DIR");
    let package = format!("[package]\nname = {name:?}\nedition = \"2024\"\n\n[dependencies]\nvolund = {{ path = {here:?} }}\n\n[workspace]\n");
    product.put("Cargo.toml", package);
    product
}

/// text から作ったコードを、source から使う。出したものを返す。警告も失敗とみなす
fn run(product: &Scene, text: &str, source: &str) -> String {
    product.put("volund.toml", text);
    product.put("src/main.rs", source);
    told(product.volund(&["forge", "--json"]).env("CARGO", "no-such-cargo"), 3); // コードを作った所で止まる
    let said = finish(product.command("cargo").args(["run", "--quiet"]).env("CARGO_TARGET_DIR", product.path("../target")));
    assert_eq!((said.code, &*said.err), (Some(0), ""));
    said.out
}

/// 見本の、つまみより前
fn head() -> &'static str {
    example().split_once("[[param]]").unwrap().0
}
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// volund.toml と volund.lock の中身が、src/glue.rs の決めた項目に、そのまま入る
#[test]
fn contents_arrive_unchanged() {
    let summary = NASTY.join(" ");
    let mut text = replaced(head(), "[frame]", "[frame]\nautogain = true\ndelta = true");
    text = replaced(&text, "sidechain = false", "sidechain = true\nlive = \"bypass\"\nreplay = false");
    text = replaced(&text, "\"入力を持ち上げて歪ませ、高い音を丸める\"", &quoted(&summary));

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
        let low = if curve == "fader" { Some("Off") } else { None }; // 書いていなくても付く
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
    assert_eq!(pages, ["6, 7, 8, 9, 10, 11, 2, 3]", "4, 5]"]); // 製品のつまみ、枠のつまみの順に、8 個ずつ
}

#[test]
fn no_params_and_many() {
    let product = product("counts");
    let (before, frame) = head().split_once("[frame]").unwrap();
    assert!(!frame.contains("\n[")); // [frame] が、つまみの前の最後の表
    let many: String = (0..1024).map(|i| format!("[[param]]\nid = \"p{i}\"\nname = \"P{i}\"\nhelp = \"試し\"\nmin = 0\nmax = 1\ndefault = 0\n")).collect();
    for (text, counts) in [(before, "1 0 0"), (head(), "3 0 1"), (&(head().to_string() + &many), "1027 1024 129")] {
        assert_eq!(run(&product, text, COUNT).lines().next(), Some(counts));
    }
}

/// 並べ替えても、ホストに見せる順番は番号の順。slot は volund.toml の順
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
