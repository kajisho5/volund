//! volund.toml の誤りの知らせ（docs/spec.md 3 章）

use crate::scene::{Scene, changed, example, replaced};
use crate::{errors, has_japanese, only, places, summary, text, texts, value::Value};
use std::sync::LazyLock;

const DRIVE_HELP: &str = "\"歪みの量。上げるほど倍音が増え、音が前に出る\"";
const PARAMS: &str = "params = [\"drive\", \"tone\", \"shape\", \"volund.mix\", \"volund.output\"]";

/// start から end の手前まで。見本の中の、続いた何行か
fn part(start: &str, end: &str) -> String {
    let rest = &example()[example().find(start).expect(start)..];
    rest[..rest.find(end).expect(end)].to_string()
}
fn param(number: usize) -> String {
    format!("\n[[param]]\nid = \"p{number}\"\nname = \"P{number}\"\nhelp = \"試し\"\nmin = 0\nmax = 1\ndefault = 0\n")
}
fn line_of(problem: &Value) -> usize {
    problem.at("where").at("line").whole().unwrap_or_default() as usize
}

/// 名前、直す前、直したあと、番号、指すはずの行に入っている文字、知らせの中に出るはずの文字
type Mistake = (&'static str, String, String, &'static str, &'static str, &'static str);

static MISTAKES: LazyLock<Vec<Mistake>> = LazyLock::new(|| {
    let long = |unit: &str, count| unit.repeat(count);
    let params = part("[[param]]", "[[page]]");
    let single = replaced(&part("[[param]]\nid      = \"drive\"", "[[param]]\nid      = \"tone\""), "[[param]]", "[param]");
    let features = part("features = ", "sidechain = ");
    let mono = features.replace("distortion", "mono").replace("[\"mono\", \"stereo\"]", "[\"stereo\"]");
    let rows: Vec<(&str, &str, String, &str, &str, &str)> = vec![
        ("文字を囲んでいない", "\"First Blade\"", "First Blade".into(), "C01", "First Blade", "name     = First Blade"),
        ("大文字の NaN", "min     = 0.0", "min = NaN".into(), "C01", "min = NaN", "数は 0.5"),
        ("大文字の True", "sidechain = false", "sidechain = True".into(), "C01", "sidechain = True", "true と false"),
        ("0 を省いた数", "min     = 0.0", "min = .5".into(), "C01", "min = .5", "数は 0.5"),
        ("数に単位", "default = 6.0", "default = 6dB".into(), "C01", "default = 6dB", "単位"),
        ("小数点がカンマ", "default = 6.0", "default = 6,0".into(), "C01", "default = 6,0", "「,」"),
        ("閉じる引用符がない", "\"First Blade\"", "\"First Blade".into(), "C01", "\"First Blade", "閉じる"),
        ("同じ項目が 2 回", "version  = \"0.1.0\"", "version = \"0.1.0\"\nversion = \"0.1.1\"".into(), "C01", "\"0.1.1\"", "2 回"),
        ("同じ表が 2 回", "[ui]", "[maker]\nname = \"x\"\n[ui]".into(), "C01", "[maker]", "2 回"),
        ("配列が閉じていない", "[\"distortion\"]", "[\"distortion\"".into(), "C01", "[\"distortion\"", "閉じて"),
        ("数のつまみに look", "default = 6.0", "default = 6.0\nlook = \"chase\"".into(), "C01", "look = \"chase\"", "steps を書く"),
        ("連続するつまみに段の見た目", "default = 6.0", "default = 6.0\nlook = \"notch\"".into(), "C01", "look = \"notch\"", "look を消す"),
        ("ない動き", "\"waveform\"", "\"wavefrom\"".into(), "C01", "look    = \"wavefrom\"", "waveform"),
        ("型違い", "min     = 0.0", "min = \"0\"".into(), "C01", "min = \"0\"", "有限の数"),
        ("数ではなく真偽", "min     = 0.0", "min = true".into(), "C01", "min = true", "有限の数"),
        ("真偽ではなく数", "sidechain = false", "sidechain = 0".into(), "C01", "sidechain = 0", "true か false"),
        ("nan", "min     = 0.0", "min = nan".into(), "C01", "min = nan", "有限の数"),
        ("無限", "max     = 24.0", "max = inf".into(), "C01", "max = inf", "有限の数"),
        ("大きすぎる整数", "max     = 24.0", format!("max = 1{}", long("0", 60)), "C01", "max = 1000", "3.4e38"),
        ("とても大きい既定値", "default = 6.0", format!("default = 1{}", long("0", 400)), "C01", "default = 1000", "有限の数"),
        ("桁が多すぎる 16 進", "default = 6.0", format!("default = 0x1{}", long("0", 5000)), "C01", "default = 0x1", "有限の数"),
        ("0 になる小ささ", "min     = 500.0", "min = 1e-300".into(), "C01", "min = 1e-300", "1.2e-38"),
        ("範囲の外", "default = 6.0", "default = 99.0".into(), "C01", "default = 99.0", "0.0〜24.0"),
        ("min と max が同じ", "max     = 24.0", "max = 0.0".into(), "C01", "min     = 0.0", "min < max"),
        ("min と max が逆", "max     = 24.0", "max = -1".into(), "C01", "min     = 0.0", "min < max"),
        ("smooth_ms が範囲の外", "default = 6.0", "default = 6.0\nsmooth_ms = 1001".into(), "C01", "smooth_ms", "0〜1000"),
        ("default がない", "default = 6.0\n", "".into(), "C01", "[[param]]", "param.default がない（drive）"),
        ("極端に長い名前", "\"First Blade\"", format!("\"{}\"", long("長", 5000)), "C01", "長長", "64 文字"),
        ("3 連の引用符が閉じていない", "\"First Blade\"", "\"\"\"First Blade".into(), "C01", "\"\"\"First Blade", "閉じる"),
        ("全角の空白で字下げ", "mix    = true", "mix　= true".into(), "C01", "mix　=", "mix<U+3000>= true"),
        ("Mix の初めの値が範囲の外", "mix    = true", "mix = 101".into(), "C01", "mix = 101", "0〜100"),
        ("Mix が文字", "mix    = true", "mix = \"on\"".into(), "C01", "mix = \"on\"", "0〜100"),
        ("名前が空", "\"First Blade\"", "\"\"".into(), "C01", "name     = \"\"", "plugin.name"),
        ("名前の前に空白", "\"First Blade\"", "\" First Blade\"".into(), "C01", "\" First Blade\"", "空白"),
        ("ファイルにできない名前", "\"First Blade\"", "\"First/Blade\"".into(), "C01", "First/Blade", "ファイルの名前"),
        ("Windows の予約名", "\"First Blade\"", "\"nul\"".into(), "C01", "\"nul\"", "機器の名前"),
        ("Windows の予約名（小さい数字）", "\"First Blade\"", "\"com¹\"".into(), "C01", "\"com¹\"", "機器の名前"),
        ("Windows の予約名と拡張子", "\"First Blade\"", "\"Com1.x\"".into(), "C01", "\"Com1.x\"", "機器の名前"),
        ("1 つ上のフォルダ", "\"First Blade\"", "\"..\"".into(), "C01", "\"..\"", "「.」"),
        ("隠しファイル", "\"First Blade\"", "\".Blade\"".into(), "C01", "\".Blade\"", "「.」"),
        ("末尾の点", "\"First Blade\"", "\"Blade.\"".into(), "C01", "\"Blade.\"", "「.」"),
        ("名前に改行", "\"First Blade\"", "\"First\\nBlade\"".into(), "C01", "First\\nBlade", "U+000A"),
        ("説明にタブ", "\"歪みの量。", "\"歪みの\\t量。".into(), "C01", "歪みの\\t量", "U+0009"),
        ("制御文字", "\"First Blade\"", "\"First\\u0007Blade\"".into(), "C01", "u0007", "U+0007"),
        ("向きを変える印", "\"First Blade\"", "\"First\\u202eBlade\"".into(), "C01", "u202e", "U+202E"),
        ("絵文字の id", "\"com.example.first-blade\"", "\"com.example.🗡\"".into(), "C02", "🗡", "逆ドメイン"),
        ("全角の id", "id      = \"drive\"", "id = \"ｄｒｉｖｅ\"".into(), "C02", "ｄｒｉｖｅ", "id = \"drive\""),
        ("空白の入った id", "id      = \"drive\"", "id = \"Drive Amount\"".into(), "C02", "Drive Amount", "id = \"drive_amount\""),
        ("ドメインでない id", "\"com.example.first-blade\"", "\"first-blade\"".into(), "C02", "\"first-blade\"", "逆ドメイン"),
        ("全角の作者コード", "\"Exmp\"", "\"Ｅｘｍｐ\"".into(), "C02", "Ｅｘｍｐ", "code = \"Exmp\""),
        ("小文字だけの作者コード", "\"Exmp\"", "\"exmp\"".into(), "C02", "\"exmp\"", "code = \"Exmp\""),
        ("バージョンの形", "\"0.1.0\"", "\"v1.2\"".into(), "C01", "\"v1.2\"", "version = \"1.2.0\""),
        ("http の URL", "https://example.com", "http://example.com".into(), "C01", "http://", "https://example.com"),
        ("知らない項目", "unit    = \"dB\"", "unti = \"dB\"".into(), "C01", "unti", "unit の書き間違い"),
        ("知らない表", "[ui]", "[uii]".into(), "C01", "[uii]", "ui の書き間違い"),
        ("まったく知らない項目", "[ui]", "[ui]\ncolor = 1".into(), "C01", "color", "知らない項目がある：ui.color"),
        ("枠の Bypass は選べない", "[frame]", "[frame]\nbypass = false".into(), "C01", "bypass", "知らない項目"),
        ("別の表の項目", "[frame]", "[frame]\nsidechain = true".into(), "C01", "sidechain = true", "[audio] の中"),
        ("括弧が足りない", &params, single, "C01", "[param]", "[param] [[param]]"),
        ("括弧が多い", "[maker]", "[[maker]]".into(), "C01", "[[maker]]", "[maker] と書く"),
        ("括弧が多い表の中", "[maker]", "[[maker]]\ncolor = 1".into(), "C01", "color", "消す"),
        ("表ではない", "[plugin]", "ai = true\n[plugin]".into(), "C01", "ai = true", "[ai] の行"),
        ("表の並びではない", "[ui]\nsize", "[temper]\nallow".into(), "C01", "allow", "[[temper.allow]]"),
        ("重なった id", "id      = \"tone\"", "id = \"drive\"".into(), "C02", "id = \"drive\"", "行目と同じ"),
        ("Rust で重なる id", "id      = \"drive\"", "id = \"a.b\"\nname = \"A\"\nhelp = \"a\"\nmin = 0\nmax = 1\ndefault = 0\n[[param]]\nid = \"a_b\"".into(), "C02", "\"a_b\"", "a_b になる"),
        ("Rust の予約語の id", "id      = \"drive\"", "id = \"loop\"".into(), "C02", "\"loop\"", "ほかの意味"),
        ("標準の型と同じ名前になる id", "id      = \"shape\"", "id = \"option\"".into(), "C02", "\"option\"", "Option になる"),
        ("段階の型が重なる id", "id      = \"tone\"", "id = \"Shape\"".into(), "C02", "\"Shape\"", "id = \"shape\""),
        ("共通の枠の id", "id      = \"drive\"", "id = \"volund.mix\"".into(), "C02", "\"volund.mix\"", "[frame]"),
        ("説明がない", &DRIVE_LINE, "".into(), "C07", "[[param]]", "[[param]] に help"),
        ("説明が空", DRIVE_HELP, "\"\"".into(), "C07", "help    = \"\"", "param.help"),
        ("log なのに 0", "min     = 500.0", "min = 0".into(), "C01", "min = 0", "min > 0"),
        ("symlog が非対称", "default = 6.0", "default = 6.0\ncurve = \"symlog\"".into(), "C01", "min     = 0.0", "min = -24.0"),
        ("skew に k がない", "default = 6.0", "default = 6.0\ncurve = \"skew\"".into(), "C01", "[[param]]", "param.k"),
        ("k が負", "default = 6.0", "default = 6.0\ncurve = \"skew\"\nk = -1".into(), "C01", "k = -1", "0 より大きい"),
        ("lin に k", "default = 6.0", "default = 6.0\nk = 2.0".into(), "C01", "k = 2.0", "使えない"),
        ("fader の範囲", "default = 6.0", "default = 6.0\ncurve = \"fader\"".into(), "C01", "curve = \"fader\"", "min = -100"),
        ("知らない曲線", "curve   = \"log\"", "curve = \"exp\"".into(), "C01", "\"exp\"", "symlog"),
        ("段階の名前が重なる", "[\"Soft\", \"Hard\"]", "[\"Soft\", \"ＳＯＦＴ\"]".into(), "C01", "ＳＯＦＴ", "重なっている"),
        ("段階が数", "[\"Soft\", \"Hard\"]", "[1, 2]".into(), "C01", "[1, 2]", "2〜128"),
        ("段階が 1 つ", "[\"Soft\", \"Hard\"]", "[\"Soft\"]".into(), "C01", "[\"Soft\"]", "2〜128"),
        ("段階が Rust で重なる", "[\"Soft\", \"Hard\"]", "[\"Soft\", \"a b\", \"aB\"]".into(), "C01", "aB", "AB になる"),
        ("段階が Rust の予約語", "[\"Soft\", \"Hard\"]", "[\"Soft\", \"self\"]".into(), "C01", "self", "Self をほかの意味"),
        ("段階に min", "steps   = [\"Soft\", \"Hard\"]", "steps = [\"Soft\", \"Hard\"]\nmin = 0".into(), "C01", "min = 0", "使えない"),
        ("段階と似ていない既定値", "default = \"Soft\"", "default = \"XYZ\"".into(), "C01", "\"XYZ\"", "default = \"Soft\""),
        ("段階にない既定値", "default = \"Soft\"", "default = \"Sotf\"".into(), "C01", "\"Sotf\"", "default = \"Soft\""),
        ("連続なのに文字の既定値", "default = 6.0", "default = \"Soft\"".into(), "C01", "default = \"Soft\"", "数で書く"),
        ("effect でない分類", "[\"distortion\"]", "[\"instrument\"]".into(), "C01", "instrument", "使える分類"),
        ("分類の書き間違い", "[\"distortion\"]", "[\"compresor\"]".into(), "C01", "compresor", "compressor の書き間違い"),
        ("重なった分類", "[\"distortion\"]", "[\"distortion\", \"distortion\"]".into(), "C01", "distortion", "重なっている"),
        ("構成と合わない分類", &features, mono, "C01", "features", "audio.layouts と合わない"),
        ("ページにないパラメータ", "params = [\"drive\"", "params = [\"drve\"".into(), "C01", "drve", "drive の書き間違い"),
        ("枠にない id", "params = [\"drive\"", "params = [\"volund.mux\"".into(), "C01", "volund.mux", "volund.mix の書き間違い"),
        ("枠で選んでいない Delta", "params = [\"drive\"", "params = [\"volund.delta\"".into(), "C01", "volund.delta", "delta = true"),
        ("ページに 9 個", "params = [\"drive\", \"tone\"", "params = [\"drive\", \"a\", \"b\", \"c\", \"d\", \"e\", \"tone\"".into(), "C01", "params", "1〜8 個"),
        ("窓の大きさ", "[560, 320]", "[560]".into(), "C01", "[560]", "200〜4000"),
        ("ない検査をゆるめる", "[ui]", "[[temper.allow]]\ncheck = \"S99\"\nvalue = -100\nreason = \"r\"\n[ui]".into(), "C01", "S99", "検査の番号"),
        ("基準が無限", "[ui]", "[[temper.allow]]\ncheck = \"S01\"\nvalue = inf\nreason = \"r\"\n[ui]".into(), "C01", "value = inf", "有限"),
        ("ゆるめる理由がない", "[ui]", "[[temper.allow]]\ncheck = \"S01\"\nvalue = -100\n[ui]".into(), "C01", "[[temper.allow]]", "temper.allow.reason"),
        ("readout の id が重なる", "[ui]", "[[readout]]\nid = \"gr\"\nname = \"A\"\n[[readout]]\nid = \"gr\" # 2\nname = \"B\"\n[ui]".into(), "C02", "# 2", "重なっている"),
        ("readout の id が、つまみと重なる", "[ui]", "[[readout]]\nid = \"drive\" # 2\nname = \"A\"\n[ui]".into(), "C02", "# 2", "同じ"),
        ("kind に合わない look", "[ui]", "[[readout]]\nid = \"gr\"\nname = \"A\"\nkind = \"gain-reduction\"\nlook = \"needle\"\n[ui]".into(), "C01", "needle", "\"reduction\""),
        ("知らない look", "[ui]", "[[readout]]\nid = \"gr\"\nname = \"A\"\nkind = \"input\"\nlook = \"neddle\"\n[ui]".into(), "C01", "neddle", "swell・needle・ladder"),
        ("違いに目盛り", "[ui]", "[[readout]]\nid = \"c\"\nname = \"A\"\nkind = \"change\"\nmax = 3\n[ui]".into(), "C01", "max = 3", "max を消す"),
        ("違いに、音の look", "[ui]", "[[readout]]\nid = \"c\"\nname = \"A\"\nkind = \"change\"\nlook = \"peak\"\n[ui]".into(), "C01", "peak", "\"overlay\"、\"difference\"、\"transfer\"、\"ghost\"、\"residue\""),
        ("音に目盛り", "[ui]", "[[readout]]\nid = \"in\"\nname = \"A\"\nkind = \"input\"\nmax = 3\n[ui]".into(), "C01", "max = 3", "max を消す"),
        ("下げ幅に単位", "[ui]", "[[readout]]\nid = \"gr\"\nname = \"A\"\nkind = \"gain-reduction\"\nunit = \"dB\" # 2\n[ui]".into(), "C01", "# 2", "unit を消す"),
        ("目盛りが逆", "[ui]", "[[readout]]\nid = \"v\"\nname = \"A\"\nmin = 2\nmax = 1 # 2\n[ui]".into(), "C01", "# 2", "min < max"),
        ("action の id が重なる", "[ui]", "[[action]]\nid = \"a\"\nname = \"A\"\nhelp = \"h\"\n[[action]]\nid = \"a\" # 2\nname = \"B\"\nhelp = \"h\"\n[ui]".into(), "C02", "# 2", "重なっている"),
        ("action の id が、つまみと重なる", "[ui]", "[[action]]\nid = \"drive\" # 2\nname = \"A\"\nhelp = \"h\"\n[ui]".into(), "C02", "# 2", "同じ"),
        ("action の説明がない", "[ui]", "[[action]]\nid = \"a\"\nname = \"A\"\n[ui]".into(), "C07", "[[action]]", "help"),
        ("知らない見た目のボタン", "[ui]", "[[action]]\nid = \"a\"\nname = \"A\"\nhelp = \"h\"\nlook = \"tap\"\n[ui]".into(), "C01", "tap", "eclipse"),
        ("長押しが true でも false でもない", "[ui]", "[[action]]\nid = \"a\"\nname = \"A\"\nhelp = \"h\"\nhold = 0.9\n[ui]".into(), "C01", "0.9", "true か false"),
        ("ボタンが 9 個", "[ui]", (0..9).map(|i| format!("[[action]]\nid = \"a{i}\"\nname = \"A\"\nhelp = \"h\"\n")).collect::<String>() + "[ui]", "C01", "[[action]]", "8 個まで"),
    ];
    rows.into_iter().map(|(name, old, new, code, line, said)| (name, old.to_string(), new, code, line, said)).collect()
});
static DRIVE_LINE: LazyLock<String> = LazyLock::new(|| format!("help    = {DRIVE_HELP}\n"));

/// 誤りの番号と行が合い、知らせの中に、原因か直し方の手がかりがある
#[test]
fn mistakes() {
    let scene = Scene::new();
    for (name, old, new, code, line, said) in &*MISTAKES {
        let text = changed(old, new);
        scene.put("volund.toml", &text);
        let data = scene.json(&["check"], 2);
        let is_it = |problem: &&&Value| {
            let all = ["title", "found", "expected", "why", "fix"].map(|key| crate::text(problem, key)).join(" ");
            text.lines().nth(line_of(problem) - 1).unwrap_or_default().contains(line) && all.contains(said)
        };
        let found: Vec<_> = errors(&data).iter().filter(is_it).map(|problem| crate::text(problem, "code")).collect();
        assert_eq!(found, [*code], "{name}\n{}", data.pretty());
    }
}

/// 英語で出したとき、利用者が書いた文字のほかに日本語が混ざらない
#[test]
fn mistakes_in_english() {
    let scene = Scene::new();
    for (name, old, new, ..) in &*MISTAKES {
        scene.put("volund.toml", changed(old, new));
        for problem in scene.json(&["check", "--lang", "en"], 2).at("problems").list() {
            if !has_japanese(text(problem, "found")) && !has_japanese(new) {
                let said = ["title", "expected", "why", "fix"].map(|key| text(problem, key)).join(" ");
                assert!(!has_japanese(&said), "{name}: {said}");
            }
        }
    }
}

/// 段階のあるつまみに、使えない見た目を書いても何も起きない。使えるので、止めずに知らせて、使えるものを並べる
#[test]
fn a_look_without_effect() {
    let scene = Scene::new();
    let steps = "[\"Soft\", \"Hard\"]\ndefault = \"Soft\"";
    let (long, four) = ("[\"Soft\", \"A Rather Long Name Of A Step\"]\ndefault = \"Soft\"", "[\"Soft\", \"Warm\", \"Hard\", \"Fold\"]\ndefault = \"Soft\"");
    let two = "[\"Off\", \"On\"]\ndefault = \"On\"";
    for (new, look, why, usable) in [
        (two, "waveform", "切り替え", "\"lever\""),
        (two, "notch", "切り替え", "\"check\""),
        (two, "check", "", ""),
        (long, "waveform", "開いて選ぶ", "\"notch\""),
        (long, "notch", "", ""),
        (four, "swell", "段階から選ぶ", "\"dock\""),
        (four, "power", "段階から選ぶ", "\"chase\""),
        (four, "waveform", "", ""),
        (four, "dock", "", ""),
    ] {
        scene.put("volund.toml", changed(steps, new).replace("\"waveform\"", &format!("\"{look}\"")));
        let said = scene.json(&["check"], 0);
        let found: Vec<_> = said.at("problems").list().iter().filter(|problem| text(problem, "title").contains("look")).collect();
        if why.is_empty() {
            assert!(found.is_empty(), "{said}");
        } else {
            assert!(found.len() == 1 && text(found[0], "severity") == "warning" && text(found[0], "why").contains(why), "{said}");
            assert!(text(found[0], "expected").contains(usable), "{said}");
        }
    }
}

/// どの項目も、決めた範囲の端は通り、その隣は通らない
#[test]
fn limits() {
    let quoted = |head: &str, length: usize| format!("\"{head}{}\"", "a".repeat(length - head.chars().count()));
    let names = |mark: &str, count: usize| format!("[{}]", (0..count).map(|i| format!("\"{mark}{i}\"")).collect::<Vec<_>>().join(", "));
    let all = |values: &[&str]| values.iter().map(|value| value.to_string()).collect::<Vec<_>>();
    let sizes = |head: &'static str, sizes: &[usize]| sizes.iter().map(|&size| quoted(head, size)).collect::<Vec<_>>();
    let summary = format!("\"{}\"", example().split_once("summary  = \"").unwrap().1.split_once('"').unwrap().0);
    let url = "https://example.com/";
    let page = |count| format!("{}[[page]]\nname = \"A\"\nparams = {}\n[ui]", (0..count).map(param).collect::<String>(), names("p", count));
    let steps = |count| format!("{}\ndefault = \"N0\"", names("N", count));
    let long_short = format!("[{}]", quoted("D", 33));
    let version = |length: usize| format!("\"0.1.{}\"", "1".repeat(length - 4));

    // 項目、直す前、直したあと（@ に値が入る）、通る値、通らない値
    type Case<'a> = (&'a str, &'a str, &'a str, Vec<String>, Vec<String>);
    let cases: Vec<Case> = vec![
        ("plugin.id", "\"com.example.first-blade\"", "@", sizes("com.example.", &[128]), sizes("com.example.", &[129])),
        ("plugin.name", "\"First Blade\"", "@", sizes("F", &[1, 64]), sizes("F", &[65])),
        ("plugin.version", "\"0.1.0\"", "@", vec![version(32)], vec![version(33)]),
        ("plugin.summary", &summary, "@", sizes("s", &[1, 200]), sizes("s", &[201])),
        ("plugin.features", "[\"distortion\"]", "@", all(&["[\"filter\", \"reverb\"]"]), all(&["[]", "[1]"])),
        ("maker.name", "\"Example Audio\"", "@", sizes("m", &[1, 64]), sizes("m", &[65])),
        ("maker.code", "\"Exmp\"", "@", sizes("E", &[4]), sizes("E", &[3, 5])),
        ("maker.url", "\"https://example.com\"", "@", sizes(url, &[255]), sizes(url, &[256])),
        ("formats.build", "[\"clap\", \"vst3\", \"au\", \"aax\"]", "@", all(&["[\"clap\"]"]), all(&["[]", "[\"clap\", \"clap\"]", "[\"exe\"]"])),
        ("audio.layouts", "[\"mono\", \"stereo\"]", "@", all(&["[\"mono\"]"]), all(&["[]", "[\"mono\", \"mono\"]", "[\"quad\"]"])),
        ("param.name", "name    = \"Drive\"", "name = @", sizes("d", &[1, 32]), sizes("d", &[33])),
        ("param.help", DRIVE_HELP, "@", sizes("h", &[1, 200]), sizes("h", &[201])),
        ("param.help の改行", DRIVE_HELP, "@", all(&["\"a\\nb\"", "\"\"\"\na\nb\n\"\"\""]), all(&["\"a\\tb\"", "\"\\n\""])),
        ("param.min（log）", "min     = 500.0", "min = @", all(&["1e-3", "1.2e-38"]), all(&["0", "-1"])),
        ("param.min", "min     = 0.0", "min = @", all(&["-3.4028234e38", "-0.0", "-1.2e-38"]), all(&["-3.4028236e38", "-1.1e-38"])),
        ("param.max", "max     = 24.0", "max = @", all(&["3.4028234e38"]), all(&["3.4028236e38", "0.0"])),
        ("param.default", "default = 6.0", "default = @", all(&["0.0", "24.0"]), all(&["-0.1", "24.1"])),
        ("param.smooth_ms", "default = 6.0", "default = 6.0\nsmooth_ms = @", all(&["0", "1000"]), all(&["-1", "1000.1"])),
        ("param.k", "default = 6.0", "default = 6.0\ncurve = \"skew\"\nk = @", all(&["1.2e-38", "3.4e38"]), all(&["0", "1.1e-38", "3.5e38"])),
        ("param.unit", "\"dB\"", "@", sizes("d", &[1, 16]), sizes("d", &[17])),
        ("param.min_label", "default = 6.0", "default = 6.0\nmin_label = @", sizes("m", &[1, 32]), sizes("m", &[33])),
        ("param.max_label", "default = 6.0", "default = 6.0\nmax_label = @", sizes("m", &[1, 32]), sizes("m", &[33])),
        ("param.short", "default = 6.0", "default = 6.0\nshort = @", all(&["[\"Drv\", \"Dr\"]", "[\"D\"]"]), all(&["[]", "[\"Dr\", \"Drv\"]", &long_short])),
        ("param.steps の数", "[\"Soft\", \"Hard\"]\ndefault = \"Soft\"", "@", vec![steps(2), steps(128)], vec![steps(1), steps(129)]),
        ("param.steps の名前", "\"Hard\"", "@", sizes("H", &[1, 32]), sizes("H", &[33])),
        ("param.look", "\"waveform\"", "@", all(&["\"chase\"", "\"gather\"", "\"dent\""]), all(&["\"Waveform\"", "\"\"", "1"])),
        ("page.name", "\"Main\"", "@", sizes("M", &[1, 32]), sizes("M", &[33])),
        ("page.params", PARAMS, "params = @", all(&["[\"drive\"]"]), all(&["[]", "[\"drive\", \"drive\"]"])),
        ("page.params の数", "[ui]", "@", vec![page(1), page(8)], vec![page(9)]),
        ("readout.name", "[ui]", "[[readout]]\nid = \"gr\"\nname = @\n[ui]", sizes("G", &[1, 32]), sizes("G", &[33])),
        ("readout.unit", "[ui]", "[[readout]]\nid = \"gr\"\nname = \"G\"\nunit = @\n[ui]", sizes("d", &[1, 16]), sizes("d", &[17])),
        ("action.name", "[ui]", "[[action]]\nid = \"a\"\nhelp = \"h\"\nname = @\n[ui]", sizes("L", &[1, 32]), sizes("L", &[33])),
        ("temper.allow.reason", "[ui]", "[[temper.allow]]\ncheck = \"S01\"\nvalue = -100\nreason = @\n[ui]", sizes("r", &[1, 200]), sizes("r", &[201])),
        ("ui.size", "[560, 320]", "@", all(&["[200, 4000]"]), all(&["[199, 320]", "[560, 4001]", "[560, 320, 1]", "[\"560\", 320]"])),
        ("ui.zoom", "[560, 320]", "[560, 320]\nzoom = @", all(&["[1, 1000]", "[100, 100]"]), all(&["[0, 100]", "[100, 1001]", "[100]", "[200, 75]"])),
    ];
    let scene = Scene::new();
    let check = |name: &str, text: String, good: bool| {
        scene.put("volund.toml", text);
        let _ = std::fs::remove_file(scene.path("volund.lock"));
        let said = scene.run(&["check", "--quiet"]);
        assert_eq!(said.code != Some(2), good, "{name}\n{}\n{}", scene.text("volund.toml"), said.err);
    };
    for (name, old, new, good, bad) in cases {
        for (values, is_good) in [(good, true), (bad, false)] {
            for value in values {
                check(name, changed(old, &new.replace('@', &value)), is_good);
            }
        }
    }
    for (length, good) in [(1, true), (64, true), (65, false)] {
        check("param.id", example().replace("\"drive\"", &quoted("d", length)), good); // ページからも指している
    }
}

#[test]
fn every_problem_at_once() {
    let text = changed("\"0.1.0\"", "\"1\"");
    let text = replaced(&replaced(&text, "min     = 0.0", "min = 30"), "\"Exmp\"", "\"no\"");
    let data = Scene::with(&replaced(&text, "\"drive\", \"tone\"", "\"a\", \"b\"")).json(&["check"], 2);
    assert_eq!((errors(&data).len(), summary(&data)), (5, "volund.toml に直す所が 5 ある"));
    assert!(data.at("problems").list().iter().map(line_of).is_sorted());
}

#[test]
fn what_must_be_written() {
    let top = "plugin.id plugin.name plugin.version plugin.summary plugin.features maker.name maker.code";
    let more = "param.id param.name param.help param.min param.max param.default page.name page.params readout.id readout.name \
                action.id action.name action.help temper.allow.check temper.allow.value temper.allow.reason";
    for (text, items) in [("", top.to_string()), ("[[param]]\n[[page]]\n[[readout]]\n[[action]]\n[[temper.allow]]\n", format!("{top} {more}"))] {
        let data = Scene::with(text).json(&["check"], 2);
        let mut said: Vec<_> = errors(&data).into_iter().map(|problem| crate::text(problem, "title").to_string()).collect();
        let mut wanted: Vec<_> = items.split_whitespace().map(|item| format!("{item} がない")).collect();
        said.sort();
        wanted.sort();
        assert_eq!(said, wanted);
    }
}

/// 書いていない項目は、その表を指す
#[test]
fn a_missing_item() {
    let text = changed("default = 12000.0\n", "");
    let data = Scene::with(&text).json(&["check"], 2);
    assert_eq!(text.lines().nth(line_of(errors(&data)[0])), Some("id      = \"tone\"")); // [[param]] の次の行
}

#[test]
fn a_long_value_is_shortened() {
    let data = Scene::with(&changed("\"First Blade\"", &format!("\"{}\"", "長".repeat(5000)))).json(&["check"], 2);
    assert_eq!(text(errors(&data)[0], "found"), format!("\"{}...", "長".repeat(76)));
}

#[test]
fn too_many_params() {
    let text = example().split("[[param]]").next().unwrap().to_string() + &(0..1025).map(param).collect::<String>();
    let data = Scene::with(&text).json(&["check"], 2);
    let problem = only(&data);
    assert_eq!((crate::text(problem, "code"), crate::text(problem, "found")), ("C01", "1025"));
    assert_eq!(text.lines().nth(line_of(problem)), Some("id = \"p1024\""));
}

/// 文字コードの誤り、深すぎる入れ子、BOM と CRLF
#[test]
fn odd_files() {
    let deep = [b"x = ".to_vec(), vec![b'['; 100_000]].concat();
    let cases = [
        (b"a = 1\nb = 2\nc = '\xff'\n".to_vec(), 3),
        (deep, 1),
        ([b"x = ".to_vec(), vec![b'1'; 5000]].concat(), 1),
        (b"\xef\xbb\xbf[plugin]\r\nid = 1\r\n".to_vec(), 2),
    ];
    let scene = Scene::new();
    for (content, line) in cases {
        scene.put("volund.toml", &content);
        let data = scene.json(&["check"], 2);
        assert!(data.at("problems").list().iter().any(|problem| line_of(problem) == line), "{line}\n{}", data.pretty());
    }
}

/// TOML の書き方の誤りのどれにも、日本語の原因が付く
#[test]
fn broken_toml() {
    let broken = "a = NaN|a|= 1|[a.]|a b|a = 6dB|a = 1\na = 2|a = {b = 1, b = 2}|[a]\n[a]|[a]\nb.c = 1\n[a.b]|[a.b]\n[a]\nb.c = 1\
        |a = {b = 1}\na.c = 1|a = []\n[[a]]|[a|[[a]|a = [1|a = {b = 1|a = \"x|a = \"x\nb = 1|a = 'x|a = 'x\nb = 'y'|a = '''x|a = \"\"\"x\
        |a = \"\u{1}\"|a = '\u{1}'|# \u{1}|a = \"\\m\"|a = \"\\Users\"|a = \"\\ud800\"";
    let scene = Scene::new();
    for text in broken.split('|') {
        scene.put("volund.toml", text);
        let data = scene.json(&["check"], 2);
        assert!(has_japanese(crate::text(only(&data), "why")) && line_of(only(&data)) > 0, "{text}\n{}", data.pretty());
        assert!(!has_japanese(crate::text(only(&scene.json(&["check", "--lang", "en"], 2)), "why")), "{text}");
    }
}

/// まだ動かない項目を書いても、通る。動かないことは知らせる
#[test]
fn items_to_come() {
    let text = changed("sidechain = false", "sidechain = true\nmidi_in = true\nlive = \"bypass\"\nreplay = true");
    let text = replaced(&text, "unit    = \"dB\"", "unit = \"dB\"\nshort = [\"Drive\", \"Drv\"]")
        + "[[readout]]\nid = \"gr\"\nname = \"GR\"\nkind = \"gain-reduction\"\n[[action]]\nid = \"learn\"\nname = \"Learn\"\nhelp = \"聴く\"\n\
           [ai]\nconnect = true\n[sign]\na = 1\n[ship]\n[license]\n";
    let data = Scene::with(&text).json(&["check"], 0);
    let mut said: Vec<_> = texts(data.at("problems").list(), "title").into_iter().map(|title| title.split(' ').next().unwrap()).collect();
    said.sort_unstable();
    assert_eq!(said, ["ai.connect", "audio.live", "audio.midi_in", "license", "param.short", "ship", "sign", "ui"]);

    let off = replaced(example().split("[ui]").next().unwrap(), "sidechain = false", "midi_in = false\nreplay = false") + "[ai]\nconnect = false\n";
    assert_eq!(Scene::with(&off).json(&["check"], 0).at("problems").list(), []);
}

/// 上で使った見本は、そのままなら正しい
#[test]
fn the_sample_is_right() {
    let data = Scene::with(example()).json(&["check"], 0);
    assert_eq!(places(&data.at("problems").list().iter().collect::<Vec<_>>()), ["C01 volund.toml"]);
    assert_eq!(text(only(&data), "title"), "ui はまだ使えない");
    assert!(example().contains(PARAMS) && example().contains(&*DRIVE_LINE));
}
