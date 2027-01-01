//! The settings of a product (volund.toml). The rules for writing it are in docs/spec.md, chapter 3

use crate::names::{self, TAKEN};
use crate::presets::Preset;
use crate::report::{Done, Problem, Report, Stop, USAGE};
use crate::rules::{Later, Rule, Section, Source, choice, flag, is_text, outside, shown, text};
use crate::suite;
use crate::text::{half, nearest, pick, say};
use crate::value::Value;
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use volund::glue::beat;
use volund::glue::curve;
use volund::glue::file;
use volund::glue::gauge::{self, Gauge, Reads};
use volund::glue::look::{self, Look};
use volund::glue::{SOUNDS_WIDTH, least, takes_width};

pub const FILE: &str = "volund.toml";
const MAX_PARAMS: usize = 1024;
const PER_PAGE: usize = 8;

#[derive(Clone, Debug, Default)]
pub struct Param {
    pub id: String,
    pub name: String,
    pub help: String,
    pub unit: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,       // for a knob with steps, which one it is
    pub steps: Vec<String>, // if empty, a continuous value
    pub curve: String,
    pub k: f64,
    pub min_label: Option<String>,
    pub max_label: Option<String>,
    pub look: Option<String>, // how it looks in the window
    pub short: Vec<String>, // the names shown on a control surface, longest first
    pub smooth_ms: f64,
    pub automate: bool,
    pub restart: bool,
    pub frame: bool,         // handled by the common frame (such as volund.bypass)
    pub line: Option<usize>, // the line on which the id is written
}

/// A measured value shown in the window
#[derive(Clone, Debug)]
pub struct Readout {
    pub id: String,
    pub name: String,
    pub unit: String,
    pub kind: String,
    pub look: &'static Gauge,
    pub min: f64,
    pub max: f64,
}

impl Readout {
    /// Is it one the product hands over with show()? The others are measured by the core
    pub fn is_given(&self) -> bool {
        !self.look.reads.is_heard()
    }
}

/// A button in the window
#[derive(Clone, Debug)]
pub struct Action {
    pub id: String,
    pub name: String,
    pub help: String,
    pub look: &'static beat::Look,
    pub hold: bool, // takes effect when held down to the end
}
/// `[[saved]]`: numbers that are saved with the product and are not a knob
#[derive(Clone, Debug)]
pub struct Saved {
    pub id: String,
    pub count: usize,
    pub default: f64,
    pub preset: bool,        // part of a sound with a name
    pub line: Option<usize>, // the line on which the id is written
}

/// `[[file]]`: a file the user chooses in the window. Only WAV
#[derive(Clone, Debug)]
pub struct File {
    pub id: String,
    pub name: String,
    pub max_mb: u32,
}

/// `[[output]]` or `[[sidechain]]`: one more besides the first. Hosts save its place in the list, and volund.lock guards it
#[derive(Clone, Debug)]
pub struct Port {
    pub id: String,
    pub name: String,
    pub line: Option<usize>, // the line on which the id is written
}

#[derive(Clone, Debug)]
pub struct Page {
    pub name: String,
    pub params: Vec<String>,
}

/// `[[place]]`: where one part of the window goes
#[derive(Clone, Debug)]
pub struct Place {
    pub what: Put,
    pub at: (f64, f64),
    pub scale: f64,
    pub width: Option<f64>,
    pub page: Option<usize>, // None for every page
}
#[derive(Clone, Debug)]
pub enum Put {
    Param(String),
    Readout(usize),
    Action(usize),
    Title,
    Sounds,
    Pages,
    /// The function in the code of the product, the knobs its part moves, and the readout it hears
    Own { path: String, params: Vec<String>, readout: Option<usize> },
    /// A curve of VOLUND that moves several knobs (`look`), the knobs, and the readout it hears
    Curve { curve: Curve, params: Vec<String>, readout: Option<usize> },
}
/// The numbers are places in `params` of the `Put`
#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    Eq(Vec<Band>),
    Compressor { knee: Option<usize> }, // the threshold and the ratio come first
    Envelope([Option<usize>; 4]),       // attack, decay, sustain, release
    Keyboard,                           // moves no knob, but plays notes
    Compare,                            // moves all of them at once
    File(usize),                        // moves none, and shows the `[[file]]` at this place
}
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub shape: &'static str, // one of SHAPES
    pub hz: usize,
    pub gain: Option<usize>,
    pub q: Q,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q {
    Fixed(f64),
    Knob(usize),
}
impl Curve {
    /// The name written in `look`
    pub fn name(&self) -> &'static str {
        match self {
            Curve::Eq(_) => "eq",
            Curve::Compressor { .. } => "compressor",
            Curve::Envelope(_) => "envelope",
            Curve::Keyboard => "keyboard",
            Curve::Compare => "compare",
            Curve::File(_) => "file",
        }
    }
    /// How wide it is by itself, and at the least. None if the width cannot be changed
    pub fn widths(&self) -> Option<(f32, f32)> {
        match self {
            Curve::Eq(_) => Some(curve::EQ),
            Curve::Compressor { .. } | Curve::Compare => None,
            Curve::Keyboard => Some(curve::KEYBOARD),
            Curve::Envelope(_) => Some(curve::ENVELOPE),
            Curve::File(_) => Some(file::WIDTHS),
        }
    }
}

/// A relaxed limit (temper.allow)
#[derive(Clone, Debug)]
pub struct Allow {
    pub check: String,
    pub value: Value,
    pub reason: String,
}

#[derive(Debug)]
pub struct Project {
    pub root: PathBuf, // the folder of the product
    pub id: String,
    pub name: String,
    pub version: String,
    pub summary: String,
    pub features: Vec<String>,
    pub maker_name: String,
    pub maker_code: String,
    pub maker_url: String,
    pub formats: Vec<String>,
    pub system_linker: bool, // are the tools of this computer used for linking?
    pub foreign: bool,       // is the sound written in another language?
    pub mono: bool,
    pub stereo: bool,
    pub sidechain: bool,
    pub sidechains: Vec<Port>, // after the first one
    pub outputs: Vec<Port>,    // after the main one
    pub notes: bool,      // receives notes
    pub mpe: bool,        // and the movements of each finger
    pub pedals: bool,     // and the pedals themselves
    pub sends: bool,      // sends notes
    pub instrument: bool, // an instrument. It has no audio input
    pub silent: bool,     // notes only (note-effect). It has no audio at all
    pub live_bypass: bool,
    pub replay: bool,        // does it use the system that gives back remembered sound?
    pub size: Option<(u16, u16)>, // of the window, at 100 %. None for what the parts need
    pub zoom: (f64, f64),    // the lowest and highest scale of the window, in %
    pub dark: Option<bool>,  // None follows the OS
    pub hidden: Vec<String>, // knobs that are not in the window on purpose
    pub places: Vec<Place>,  // empty when everything lines up by itself
    pub params: Vec<Param>,  // in this order: Bypass, those chosen in the frame, those of the product
    pub readouts: Vec<Readout>,
    pub actions: Vec<Action>,
    pub saved: Vec<Saved>,
    pub files: Vec<File>,
    pub pages: Vec<Page>,
    pub auto_pages: bool, // divided automatically, without writing [[page]]
    pub allows: Vec<Allow>,
    pub presets: Vec<Preset>, // those in presets/. volund check reads them after this
    pub data: Vec<u8>, // the contents exactly as read
}

/// The knobs of the common frame (5.3). bypass is always there
fn frame_params() -> [(&'static str, Param); 5] {
    let param = |id: &str, name: &str, help: &str| Param {
        id: format!("volund.{id}"),
        name: name.to_string(),
        help: help.to_string(),
        curve: "lin".to_string(),
        max: 1.0,
        k: 1.0,
        smooth_ms: 20.0,
        automate: true,
        frame: true,
        ..Param::default()
    };
    let switch = |id, name, help| Param { steps: vec!["Off".to_string(), "On".to_string()], ..param(id, name, help) };
    let mix = param("mix", "Mix", "How much of the processed sound is mixed with the original");
    let output = param("output", "Output", "The volume at the very end");
    [
        ("bypass", switch("bypass", "Bypass", "Stops the processing and lets the original sound through")),
        ("mix", Param { unit: "%".to_string(), max: 100.0, default: 100.0, ..mix }),
        ("output", Param { unit: "dB".to_string(), min: -24.0, max: 24.0, ..output }),
        ("autogain", switch("autogain", "Auto Gain", "Keeps the loudness the same before and after the processing")),
        ("delta", switch("delta", "Delta", "Lets you hear only what the processing changed")),
    ]
}

/// The CLAP features that an effect can give for itself
pub const FEATURES: &str = "audio-effect analyzer filter phaser equalizer de-esser phase-vocoder granular frequency-shifter pitch-shifter \
    distortion transient-shaper compressor expander gate limiter flanger chorus delay reverb tremolo glitch utility pitch-correction \
    restoration multi-effects mixing mastering mono stereo synthesizer sampler drum drum-machine note-effect";
/// The feature of a product that receives notes and sends notes, and has no sound
const NOTES_ONLY: &str = "note-effect";

/// A feature that makes it an instrument? With even one of them it has no audio input, and it receives notes and plays them
pub fn is_instrument(feature: &str) -> bool {
    matches!(feature, "synthesizer" | "sampler" | "drum" | "drum-machine")
}

/// A feature that says what kind of thing it is?
pub fn is_kind(feature: &str) -> bool {
    FEATURES.split(' ').any(|known| known == feature) && !matches!(feature, "audio-effect" | "mono" | "stereo")
}

/// How to write these is decided, but they do not work yet. When one starts to work, remove it from here
pub const NOT_YET: [Later; 7] = [
    ("audio.live", "録音スイッチ", "the recording switch"),
    ("param.short", "操作卓の短い表示", "short names on control surfaces"),
    ("ui.engine", "描き方の指定", "choosing how the window is drawn"),
    ("ai.connect", "利用者の AI とのつなぎ口", "the connection to the user's AI"),
    ("sign", "署名", "signing"),
    ("ship", "出荷", "shipping"),
    ("license", "ライセンス認証", "licensing"),
];

// ---- The rules for the items (3.2) ----

/// A finite number that does not become 0 or ∞ as an f32? It is passed to the audio processing as an f32
fn is_finite(value: &Value) -> bool {
    value.number().is_some_and(|x| x == 0.0 || (f64::from(f32::MIN_POSITIVE)..=f64::from(f32::MAX)).contains(&x.abs()))
}
fn finite() -> &'static str {
    pick("有限の数。0 か、大きさが 1.2e-38〜3.4e38", "a finite number: 0, or between 1.2e-38 and 3.4e38 in size")
}
fn is_number_or_text(value: &Value) -> bool {
    value.text().is_some() || is_finite(value)
}

/// A list of texts without repeats?
fn is_set(value: &Value) -> bool {
    let list = value.list();
    list.iter().enumerate().all(|(i, one)| is_text(one, 64) && !list[..i].contains(one))
}

fn several(key: &'static str, options: &'static [&'static str], default: &[&str]) -> Rule {
    let expected = say!("{} から 1 つ以上。重ねない", "one or more of {}, without repeats", options.join(pick("・", ", ")));
    let known = |one: &Value| one.text().is_some_and(|text| options.contains(&text));
    let default = Value::from(default.to_vec());
    Rule::new(key, expected, default.to_string(), move |value| !value.list().is_empty() && is_set(value) && value.list().iter().all(known)).or(default)
}

fn pair(key: &'static str, low: f64, high: f64, expected: &str, example: &str) -> Rule {
    let inside = move |one: &Value| one.number().is_some_and(|x| (low..=high).contains(&x));
    Rule::new(key, expected, example, move |value| value.list().len() == 2 && value.list().iter().all(inside))
}

/// Can it be the name of a file? A "." at the start makes a hidden file. Windows drops a "." at the end, and reads con or nul.x as the name of a device
fn is_file_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().to_ascii_lowercase();
    let port = stem.strip_prefix("com").or(stem.strip_prefix("lpt"));
    let device = matches!(&*stem, "con" | "prn" | "aux" | "nul") || port.is_some_and(|n| matches!(n, "¹" | "²" | "³") || (n.len() == 1 && n.as_bytes()[0].is_ascii_digit()));
    !name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*']) && !name.starts_with('.') && !name.ends_with('.') && !device
}

/// A name of only small letters, digits and the character more, joined with "."?
fn is_dotted(text: &str, limit: usize, more: char) -> bool {
    let part = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == more);
    text.len() <= limit && text.split('.').all(part)
}

/// Makes it half-width and lower case, and turns spaces, _ and - into joint
fn slug(text: &str, joint: &str) -> String {
    let text = half(text).to_lowercase();
    let words = text.split(|c: char| c.is_whitespace() || matches!(c, '_' | '-')).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(joint)
}

/// A text that fits the rule?
fn fits(test: impl Fn(&str) -> bool + 'static) -> impl Fn(&Value) -> bool {
    move |value| value.text().is_some_and(&test)
}

pub fn plugin_id() -> Rule {
    let expected = pick("小文字・数字・- を「.」でつないだ逆ドメイン。128 文字まで", "lower-case letters, digits and -, joined by dots, up to 128 characters");
    let test = fits(|text| text.contains('.') && is_dotted(text, 128, '-'));
    Rule::new("id", expected, "\"com.example.first-blade\"", test).need().code("C02").repair(|text| slug(text, "-"))
}
pub fn plugin_name() -> Rule {
    let expected = pick(
        "1〜64 文字。ファイルの名前になるので、< > : \" / \\ | ? * と、前後の空白と「.」、con や nul のような Windows の機器の名前は使えない",
        "up to 64 characters. It becomes a file name: none of < > : \" / \\ | ? *, no space or dot at either end, no Windows device name such as con or nul",
    );
    Rule::new("name", expected, "\"First Blade\"", |value| is_text(value, 64) && value.text().is_some_and(is_file_name)).need()
}
pub fn maker_name() -> Rule {
    text("name", 64, "Example Audio").need()
}
pub fn version() -> Rule {
    let number = |part: &str| part == "0" || (!part.is_empty() && !part.starts_with('0') && part.bytes().all(|b| b.is_ascii_digit()));
    let test = fits(move |text| text.len() <= 32 && text.split('.').count() == 3 && text.split('.').all(number));
    let repair = |text: &str| text.trim_start_matches(['v', 'V']).to_string() + &".0".repeat(2_usize.saturating_sub(text.matches('.').count()));
    Rule::new("version", pick("1.2.3 の形", "three numbers, such as 1.2.3"), "\"0.1.0\"", test).need().repair(repair)
}
fn maker_code() -> Rule {
    let expected = pick("半角の英数字 4 文字。大文字を 1 つ以上", "4 letters or digits with at least one capital");
    let test = fits(|text| text.len() == 4 && text.bytes().all(|b| b.is_ascii_alphanumeric()) && text.bytes().any(|b| b.is_ascii_uppercase()));
    let repair = |text: &str| {
        let mut code = half(text).to_lowercase();
        code.get_mut(..1).into_iter().for_each(str::make_ascii_uppercase);
        code
    };
    Rule::new("code", expected, "\"Exmp\"", test).need().code("C02").repair(repair)
}
fn url() -> Rule {
    let expected = pick("https:// で始まる URL。255 文字まで", "a URL that starts with https://, up to 255 characters");
    let rest = |rest: &str| !rest.is_empty() && !rest.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>' | '\\'));
    let test = fits(move |text| text.chars().count() <= 255 && text.strip_prefix("https://").is_some_and(rest));
    let repair = |text: &str| "https://".to_string() + text.strip_prefix("http://").unwrap_or(text);
    Rule::new("url", expected, "\"https://example.com\"", test).or("").repair(repair)
}
fn id(example: &str) -> Rule {
    let expected = pick("英小文字で始まる、小文字・数字・_・「.」。64 文字まで", "lower-case letters, digits, _ and dots, starting with a letter, up to 64");
    let test = fits(|text| text.starts_with(|c: char| c.is_ascii_lowercase()) && is_dotted(text, 64, '_'));
    Rule::new("id", expected, format!("{example:?}"), test).need().code("C02").repair(|text| slug(text, "_"))
}
fn help() -> Rule {
    text("help", 200, pick("何が変わるか、どんなときに使うかを 1 文で", "what changes, or when to use it")).need().missing("C07").lines()
}

fn plugin() -> Vec<Rule> {
    let features = pick("CLAP の分類を 1 つ以上", "one or more CLAP features");
    vec![
        plugin_id(),
        plugin_name(),
        version(),
        choice("kind", &["effect"]).or("effect"),
        text("summary", 200, pick("何をするプラグインかを 1 文で", "what the plug-in does")).need(),
        Rule::new("features", features, "[\"distortion\"]", |value| !value.list().is_empty() && value.list().iter().all(|one| is_text(one, 64))).need(),
    ]
}
fn maker() -> Vec<Rule> {
    vec![maker_name(), maker_code(), url()]
}
pub const FORMATS: [&str; 5] = ["clap", "vst3", "au", "app", "aax"];
pub fn formats() -> Vec<Rule> {
    vec![several("build", &FORMATS, &FORMATS[..3])]
}
fn build() -> Vec<Rule> {
    vec![choice("core", &["rust", "c"]).or("rust"), choice("linker", &["volund", "system"]).or("volund")]
}
fn audio() -> Vec<Rule> {
    vec![
        several("layouts", &["mono", "stereo"], &["mono", "stereo"]),
        flag("sidechain", false),
        flag("midi_in", false),
        flag("midi_out", false),
        flag("mpe", false),
        flag("pedals", false),
        choice("live", &["process", "bypass"]).or("process"),
        flag("replay", true),
    ]
}
fn frame() -> Vec<Rule> {
    let expected = pick("true か false か、初めの値（0〜100 %）", "true, false, or the initial value from 0 to 100 %");
    let mix = Rule::new("mix", expected, "true", |value| value.flag().is_some() || value.number().is_some_and(|x| (0.0..=100.0).contains(&x)));
    let others = frame_params().into_iter().map(|(key, _)| key).filter(|key| !matches!(*key, "bypass" | "mix"));
    std::iter::once(mix.or(false)).chain(others.map(|key| flag(key, false))).collect()
}
pub fn param() -> Vec<Rule> {
    let steps = pick("2〜128 個の名前。1 つ 32 文字まで", "2 to 128 names of up to 32 characters");
    let short = pick("1 つ以上の名前を、長い順に。1 つ 32 文字まで", "one or more names, longest first, up to 32 characters each");
    let names = |value: &Value| value.list().iter().all(|one| is_text(one, 32));
    let length = |one: &Value| one.text().map_or(0, |text| text.chars().count());
    let smooth = |value: &Value| value.number().is_some_and(|x| (0.0..=1000.0).contains(&x));
    vec![
        id("drive"),
        text("name", 32, "Drive").need(),
        help(),
        Rule::new("min", finite(), "0.0", is_finite),
        Rule::new("max", finite(), "24.0", is_finite),
        Rule::new("default", pick("有限の数か、段階の名前", "a finite number, or the name of a step"), "6.0", is_number_or_text),
        Rule::new("steps", steps, "[\"Soft\", \"Hard\"]", move |value| (2..=128).contains(&value.list().len()) && names(value)),
        choice("curve", &["lin", "log", "skew", "symlog", "fader"]).or("lin"),
        Rule::new("k", pick("0 より大きい有限の数", "a finite number above 0"), "2.0", |value| is_finite(value) && value.number() > Some(0.0)),
        text("unit", 16, "dB").or(""),
        text("min_label", 32, "Off"),
        text("max_label", 32, "Max"),
        Rule::new("short", short, "[\"Drive\", \"Drv\"]", move |value| !value.list().is_empty() && names(value) && value.list().is_sorted_by(|a, b| length(a) >= length(b))),
        Rule::new("smooth_ms", pick("0〜1000 の数", "a number from 0 to 1000"), "20", smooth).or(20.0),
        flag("automate", true),
        flag("restart", false),
        choice("look", look::NAMES),
    ]
}
fn page() -> Vec<Rule> {
    let expected = pick("1〜8 個のパラメータの id。重ねない", "1 to 8 parameter ids, without repeats");
    let params = Rule::new("params", expected, "[\"drive\"]", |value| (1..=PER_PAGE).contains(&value.list().len()) && is_set(value));
    vec![text("name", 32, "Main").need(), params.need()]
}
pub fn readout() -> Vec<Rule> {
    vec![
        id("gr"),
        text("name", 32, "Reduction").need(),
        choice("kind", &["input", "output", "change", "gain-reduction", "value"]).or("value"),
        choice("look", gauge::NAMES),
        text("unit", 16, "dB").or(""),
        Rule::new("min", finite(), "0.0", is_finite),
        Rule::new("max", finite(), "1.0", is_finite),
    ]
}
pub fn action() -> Vec<Rule> {
    vec![id("learn"), text("name", 32, "Learn").need(), help(), choice("look", beat::NAMES).or(beat::NAMES[0]), flag("hold", false)]
}
pub fn saved() -> Vec<Rule> {
    let count = pick("1〜4096 の整数", "a whole number from 1 to 4096");
    let test = |value: &Value| value.number().is_some_and(|n| n.fract() == 0.0 && (1.0..=4096.0).contains(&n));
    vec![id("profile"), Rule::new("count", count, "64", test).or(1.0), Rule::new("default", finite(), "0.0", is_finite).or(0.0), flag("preset", false)]
}
pub fn file() -> Vec<Rule> {
    let most = pick("1〜512 の整数", "a whole number from 1 to 512");
    let test = |value: &Value| value.number().is_some_and(|n| n.fract() == 0.0 && (1.0..=512.0).contains(&n));
    vec![id("sample"), text("name", 32, "Sample").need(), Rule::new("max_mb", most, "64", test).or(64.0)]
}
pub fn port() -> Vec<Rule> {
    vec![id("snare"), text("name", 32, "Snare").need()]
}
fn ui() -> Vec<Rule> {
    let size = pick("[幅, 高さ]。どちらも 200〜4000", "[width, height], from 200 to 4000");
    let zoom = pick("[下限, 上限]。50〜1000 % で、間に 100 があること", "[lowest, highest] in %, from 50 to 1000, with 100 between them");
    let any = pair("zoom", 50.0, 1000.0, zoom, "[75, 300]");
    let has_100 = move |value: &Value| any.allows(value) && (value.list()[0].number() <= Some(100.0) && value.list()[1].number() >= Some(100.0));
    let engine = choice("engine", &["auto", "light", "web"]).or("auto");
    let hidden = Rule::new("hidden", pick("つまみの id。重ねない", "parameter ids, without repeats"), "[\"volund.output\"]", is_set);
    vec![pair("size", 200.0, 4000.0, size, "[560, 320]"), choice("theme", &["auto", "light", "dark"]).or("auto"), engine, Rule::new("zoom", zoom, "[75, 300]", has_100), hidden]
}
/// The parts of the frame that `[[place]]` can put somewhere
const NAMES: [(&str, Put); 3] = [("volund.title", Put::Title), ("volund.sounds", Put::Sounds), ("volund.pages", Put::Pages)];

pub fn place() -> Vec<Rule> {
    let number = |key, low: f64, high: f64, example: &str| {
        let expected = say!("{low}〜{high} の数", "a number from {low} to {high}");
        Rule::new(key, expected, example, move |value: &Value| value.number().is_some_and(|x| (low..=high).contains(&x)))
    };
    let some = pick("1〜16 個のつまみの id。重ねない", "1 to 16 parameter ids, without repeats");
    let path = pick("製品のコードの中の関数。crate:: は書かない", "a function in the code of the product, without crate::");
    let bands = say!("1〜{} 個の帯域", "1 to {} bands", curve::MOST_BANDS);
    let is_path = |text: &str| text.len() <= 128 && text.split("::").all(|name| is_word(name) && names::is_usable(name));
    vec![
        Rule::new("id", pick("つまみ・readout・action の id か、volund.title などの名前", "the id of a parameter, readout or action, or a name such as volund.title"), "\"drive\"", |value| is_text(value, 64)),
        Rule::new("own", path, "\"parts::pad\"", fits(is_path)),
        choice("look", &["eq", "compressor", "envelope", "keyboard", "compare", "file"]),
        Rule::new("file", pick("[[file]] の id", "the id of a [[file]]"), "\"sample\"", |value| is_text(value, 64)),
        Rule::new("bands", bands, "[{ shape = \"bell\", hz = \"mid.hz\", gain = \"mid.gain\", q = \"mid.q\" }]", |value| (1..=curve::MOST_BANDS).contains(&value.list().len()) && value.list().iter().all(|band| matches!(band, Value::Table(_)))),
        Rule::new("knobs", pick("役割と、つまみの id の組", "what each parameter is for, and its id"), "{ threshold = \"threshold\", ratio = \"ratio\" }", |value| matches!(value, Value::Table(_))),
        Rule::new("params", some, "[\"drive\", \"tone\"]", |value| (1..=16).contains(&value.list().len()) && is_set(value)),
        Rule::new("readout", pick("[[readout]] の id", "the id of a [[readout]]"), "\"out\"", |value| is_text(value, 64)),
        pair("at", 0.0, 4000.0, pick("[左, 上]。どちらも 0〜4000", "[left, top], from 0 to 4000"), "[28, 84]").need(),
        number("scale", 0.5, 4.0, "1.5").or(1.0),
        number("width", 20.0, 4000.0, "300"),
        Rule::new("page", pick("[[page]] の name", "the name of a [[page]]"), "\"Main\"", |value| is_text(value, 32)),
    ]
}
/// Can it be the name of a function or a module?
fn is_word(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && name != "_"
}
fn ai() -> Vec<Rule> {
    vec![flag("connect", true)]
}
fn allow() -> Vec<Rule> {
    let relaxed = pick("ゆるめたあとの基準。数なら有限", "the relaxed limit; a finite one if it is a number");
    vec![
        Rule::new("check", pick("検査の番号", "a check code"), "\"S01\"", fits(crate::temper::is_code)).need(),
        Rule::new("value", relaxed, "-100", is_number_or_text).need(),
        text("reason", 200, pick("ゆるめる理由", "why it is relaxed")).need(),
    ]
}

/// The tables that can be written only once each, and their items
pub fn tables() -> [(&'static str, Vec<Rule>); 8] {
    [("plugin", plugin()), ("maker", maker()), ("formats", formats()), ("build", build()), ("audio", audio()), ("frame", frame()), ("ui", ui()), ("ai", ai())]
}

// ---- The rules between items ----

/// The Rust names that the tool makes, and their owners. Finds reserved words and clashes
type Owners = HashMap<String, String>;

fn take(source: &mut Source, at: &Section, name: String, owners: &mut Owners) {
    let (found, label) = (shown(at.data.get("id").unwrap_or(&Value::Null)), at.label("id"));
    let (title, why) = if !names::is_usable(&name) {
        let title = say!("{label} が、Rust の名前にできない", "{label} cannot be used as a Rust name");
        (title, say!("Rust では {name} になる。Rust がほかの意味で使う名前", "it becomes {name}, which Rust reserves"))
    } else if let Some(owner) = owners.get(&name) {
        let title = say!("{label} の、Rust での名前が重なる", "{label} clashes with another Rust name");
        (title, say!("Rust では {name} になる。{owner} と同じ", "it becomes {name}, the same as {owner}"))
    } else {
        owners.insert(name, found);
        return;
    };
    let problem = Problem::new("C02", title).found(found).why(why);
    source.bad(at, "id", problem.fix(pick("別の名前にする", "choose another name")));
}

fn check_features(source: &mut Source, plugin: &Section, found: &Value, layouts: Option<&Value>) {
    let known = || FEATURES.split(' ');
    for (i, one) in found.list().iter().enumerate() {
        let name = one.text().unwrap_or_default();
        let near = nearest(name, known());
        let private = |name: &str| name.split_once(':').is_some_and(|(space, rest)| !rest.contains(':') && is_dotted(space, 64, '-') && is_dotted(rest, 64, '-'));
        let (title, fix) = if found.list()[..i].contains(one) {
            (say!("分類が重なっている：{name}", "repeated feature: {name}"), say!("片方を消す", "remove one of them"))
        } else if matches!(name, "mono" | "stereo") && layouts.is_some_and(|layouts| !layouts.list().contains(one)) {
            let fix = say!("{name} を消す。audio.layouts から決まるので、書かなくてよい", "remove {name}; it is taken from audio.layouts");
            (say!("分類の {name} が、audio.layouts と合わない", "feature {name} does not match audio.layouts"), fix)
        } else if name == "audio-effect" && found.list().iter().filter_map(Value::text).any(is_instrument) {
            (say!("楽器に audio-effect は付けられない", "an instrument cannot be an audio-effect"), say!("audio-effect を消す", "remove audio-effect"))
        } else if name == NOTES_ONLY && found.list().iter().filter_map(Value::text).any(|other| other == "audio-effect" || is_instrument(other)) {
            (say!("音のある製品に {name} は付けられない", "a product with sound cannot be a {name}"), say!("{name} を消して、audio.midi_out = true を書く", "remove {name}, and write audio.midi_out = true"))
        } else if known().any(|known| known == name) || private(name) {
            continue; // CLAP freely allows "namespace:feature"
        } else {
            let fix = near.map_or_else(|| say!("使える分類から選ぶ", "pick a known feature"), |near| say!("{near} の書き間違いなら直す", "did you mean {near}?"));
            (say!("使えない分類：{name}", "not a known feature: {name}"), fix)
        };
        let problem = Problem::new("", title).found(shown(found)).fix(fix);
        source.bad(plugin, "features", problem.expected(say!("使える分類：{FEATURES}", "known features: {FEATURES}")));
    }
}

fn check_steps(source: &mut Source, at: &Section, steps: &[String]) {
    // how typed text is told apart when it is turned back into a step (normalized in src/runtime/values.rs)
    let typed = |step: &str| half(step).trim().to_lowercase();
    let mut seen: Vec<(&str, String, String)> = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let (as_typed, name) = (typed(step), names::step_name(step, i));
        let mut fix = pick("片方の名前を変える", "rename one of them");
        let (title, why) = if let Some((other, ..)) = seen.iter().find(|other| other.1 == as_typed) {
            let why = say!("大文字と小文字、全角と半角は区別しない", "upper and lower case count as the same");
            (say!("段階の名前が重なっている：{other} と {step}", "repeated step name: {other} and {step}"), why)
        } else if let Some((other, ..)) = seen.iter().find(|other| other.2 == name) {
            let title = say!("段階の、Rust での名前が重なる：{other} と {step}", "steps with the same Rust name: {other} and {step}");
            (title, say!("Rust では、どちらも {name} になる", "both become {name}"))
        } else if !names::is_usable(&name) {
            fix = pick("別の名前にする", "choose another name");
            let title = say!("段階の名前が、Rust の名前にできない：{step}", "step name cannot be used in Rust: {step}");
            (title, say!("Rust は、{name} をほかの意味で使う", "Rust uses {name} for something else"))
        } else {
            seen.push((step, as_typed, name));
            continue;
        };
        let problem = Problem::new("", title).found(shown(&step.as_str().into())).why(why).fix(fix);
        source.bad(at, "steps", problem.expected(pick("1 つごとに違う名前", "a different name for each step")));
    }
}

/// The movement of the line can be seen only on a knob whose names are side by side in the window. On others nothing happens, so it is reported
fn check_look(source: &mut Source, at: &Section, steps: &[String]) {
    let Some(found) = at.data.get("look") else { return };
    let Some(look) = found.text().and_then(look::find) else { return }; // no such name. Already reported
    let steps: Vec<&str> = steps.iter().map(String::as_str).collect();
    if look.suits(&steps) {
        return;
    }
    let usable = look::NAMES.iter().filter(|name| look::find(name).is_some_and(|look| look.suits(&steps)));
    let expected = usable.map(|name| format!("\"{name}\"")).collect::<Vec<_>>().join(pick("、", ", "));
    if steps.is_empty() {
        let title = say!("連続するパラメータに、この {0} は使えない", "this {0} cannot be used for a continuous parameter", at.label("look"));
        let why = pick("段階から選ぶつまみの見た目なので", "it draws a choice between steps");
        let fix = pick("使えるものにするか、look を消す。段階のある値なら steps を書く", "use one of these, remove look, or add steps for a stepped value");
        return source.bad(at, "look", Problem::new("", title).found(shown(found)).expected(expected).why(why).fix(fix));
    }
    // it would be a nuisance if just adding a step or renaming one stopped the build, so for a knob with steps it is only a warning
    let why = if look::is_switch(&steps) {
        pick("Off と On だけのつまみは、切り替えになる", "Off and On become a switch")
    } else if matches!(look, Look::Gait(_)) {
        pick("名前が横に入りきらないので、開いて選ぶ形になる", "the names do not fit side by side, so they become a list")
    } else {
        pick("段階から選ぶつまみの見た目ではない", "it does not draw a choice between steps")
    };
    let title = say!("このつまみでは、{0} は何もしない", "{0} has no effect on this parameter", at.label("look"));
    let fix = pick("使えるものにするか、look を消す", "use one of these, or remove look");
    source.bad(at, "look", Problem::new("", title).warning().found(shown(found)).expected(expected).why(why).fix(fix));
}

/// The rules for the values of a knob with steps
fn stepped(source: &mut Source, at: &Section, v: &Value, param: &mut Param) {
    for key in ["min", "max", "curve", "k", "unit", "min_label", "max_label", "smooth_ms"] {
        if let Some(found) = at.data.get(key) {
            let label = at.label(key);
            let title = say!("段階のあるパラメータに {label} は使えない", "{label} cannot be used together with steps");
            let fix = say!("{key} を消す。連続する値にするなら steps を消す", "remove {key}, or remove steps for a continuous value");
            source.bad(at, key, Problem::new("", title).found(shown(found)).fix(fix));
        }
    }
    let steps = v.at("steps");
    if *steps == Value::Null {
        return; // written the wrong way. Already reported
    }
    param.steps = strings(steps);
    check_steps(source, at, &param.steps);
    check_look(source, at, &param.steps);
    let default = v.at("default");
    if let Some(found) = steps.list().iter().position(|step| step == default) {
        param.default = found as f64;
    } else if *default != Value::Null {
        let near = nearest(&default.text().map_or(default.to_string(), str::to_string), param.steps.iter().map(String::as_str));
        let example = shown(&near.unwrap_or(&param.steps[0]).into());
        let title = say!("{0} が、段階の名前にない", "{0} is not one of the steps", at.label("default"));
        let fix = say!("default = {example} のように書く", "write it like default = {example}");
        source.bad(at, "default", Problem::new("", title).found(shown(default)).expected(shown(steps)).fix(fix));
    }
}

/// The rules for the values of a continuous knob (5.1)
fn continuous(source: &mut Source, at: &Section, v: &Value, param: &mut Param) {
    check_look(source, at, &[]);
    let rules = self::param();
    let rule = |key: &str| rules.iter().find(|rule| rule.key == key);
    for rule in ["min", "max", "default"].into_iter().filter_map(rule) {
        if !at.data.has(rule.key) {
            source.lack(at, rule, pick("。段階のある値なら steps を書く", ", or steps for a stepped value"));
        }
    }
    let default = v.at("default");
    if default.text().is_some() {
        let title = say!("{0} は数で書く", "{0} must be a number", at.label("default"));
        let fix = pick("default = 6.0 のように書く。段階のある値なら steps も書く", "write it like default = 6.0, or add steps");
        source.bad(at, "default", Problem::new("", title).found(shown(default)).expected(finite()).fix(fix));
    }
    let curve = param.curve.as_str();
    if let Some(k) = rule("k")
        && curve == "skew"
        && !at.data.has("k")
    {
        source.lack(at, k, pick("。大きいほど、小さい値を細かく動かせる", "; a larger k gives finer control near min"));
    }
    if matches!(curve, "lin" | "log" | "fader")
        && let Some(found) = at.data.get("k")
    {
        let title = say!("curve が {curve} のとき、{0} は使えない", "{0} cannot be used when curve is {curve}", at.label("k"));
        source.bad(at, "k", Problem::new("", title).found(shown(found)).fix(pick("k を消すか、curve を直す", "remove k, or correct curve")));
    }
    let (Some(low), Some(high)) = (v.at("min").number(), v.at("max").number()) else { return };
    let (min, max) = (shown(v.at("min")), shown(v.at("max")));
    let (label, span) = (at.label("min"), format!("min = {min}, max = {max}"));
    let mut wrong = |key: &str, title: String, found: &str, expected: String, fix: &str| {
        source.bad(at, key, Problem::new("", title).found(found).expected(expected).fix(fix));
    };
    if low >= high {
        let title = say!("{label} が max より小さくない", "{label} is not below max");
        wrong("min", title, &span, "min < max".to_string(), pick("正しい範囲に直す", "correct the range"));
    } else if curve == "log" && low <= 0.0 {
        let title = say!("curve が log のとき、{label} は 0 より大きくする", "{label} must be above 0 when curve is log");
        let fix = pick("min を 0 より大きくするか、curve を skew か symlog にする", "raise min above 0, or use skew or symlog");
        wrong("min", title, &span, "min > 0".to_string(), fix);
    } else if curve == "symlog" && low != -high {
        let title = say!("curve が symlog のとき、{label} は max の符号を変えた数にする", "{label} must be -max when curve is symlog");
        wrong("min", title, &span, format!("min = {:?}", -high), pick("0 をはさんで同じ広さにする", "make the range symmetric around 0"));
    } else if curve == "fader" && (low, high, param.unit.as_str()) != (-100.0, 10.0, "dB") {
        let title = say!("curve が fader のとき、範囲は決まっている", "the range is fixed when curve is fader");
        let fix = pick("正しい値のとおりに書く。ほかの範囲なら lin を使う", "use these values, or lin for another range");
        let found = format!("{span}, unit = {}", shown(&param.unit.as_str().into()));
        wrong("curve", title, &found, "min = -100, max = 10, unit = \"dB\"".to_string(), fix);
    } else if default.number().is_some_and(|x| !(low..=high).contains(&x)) {
        let title = say!("{0} が範囲の外", "{0} is out of range", at.label("default"));
        let expected = say!("{min}〜{max}", "{min} to {max}");
        wrong("default", title, &shown(default), expected, pick("範囲の中の値にする", "use a value inside the range"));
    }
    (param.min, param.max, param.default) = (low, high, default.number().unwrap_or(low));
    if curve == "fader" && param.min_label.is_none() {
        param.min_label = Some("Off".to_string()); // the left end of a fader is silence
    }
}

fn strings(list: &Value) -> Vec<String> {
    list.list().iter().filter_map(Value::text).map(str::to_string).collect()
}
fn string(value: &Value) -> String {
    value.text().unwrap_or_default().to_string()
}
fn is_on(value: &Value) -> bool {
    value.flag() == Some(true)
}

/// One knob. None if its id cannot be used
fn read_param(source: &mut Source, at: &Section, before: &[Param], members: &mut Owners, types: &mut Owners) -> Option<Param> {
    let v = source.read(at, &param());
    let curve = string(v.at("curve"));
    let mut param = Param {
        id: string(v.at("id")),
        name: string(v.at("name")),
        help: string(v.at("help")),
        unit: string(v.at("unit")),
        k: v.at("k").number().unwrap_or(if curve == "symlog" { 2000.0 } else { 1.0 }),
        curve,
        max: 1.0,
        min_label: v.at("min_label").text().map(str::to_string),
        max_label: v.at("max_label").text().map(str::to_string),
        look: v.at("look").text().map(str::to_string),
        short: strings(v.at("short")),
        smooth_ms: v.at("smooth_ms").number().unwrap_or(20.0),
        automate: is_on(v.at("automate")),
        restart: is_on(v.at("restart")),
        line: at.line("id"),
        ..Param::default()
    };
    if at.data.has("steps") { stepped(source, at, &v, &mut param) } else { continuous(source, at, &v, &mut param) }
    let id = param.id.as_str();
    if id.is_empty() {
        return None;
    }
    if let Some(line) = before.iter().find(|other| other.id == id && !other.frame).and_then(|other| other.line) {
        let problem = Problem::new("C02", say!("id が重なっている：{id}", "repeated id: {id}")).found(shown(v.at("id")));
        let problem = problem.why(say!("{line} 行目と同じ", "the same as line {line}"));
        source.bad(at, "id", problem.fix(pick("片方の id を変える", "change one of them")));
        return None;
    }
    if id == "volund" || id.starts_with("volund.") {
        let title = pick("volund で始まる id は、共通の枠が使う", "ids that start with volund belong to the frame");
        let fix = pick("別の id にする。Mix や Output が要るなら [frame] で選ぶ", "choose another id; pick Mix or Output in [frame]");
        source.bad(at, "id", Problem::new("C02", title).found(shown(v.at("id"))).fix(fix));
    }
    take(source, at, names::member(id), members);
    if at.data.has("steps") {
        take(source, at, names::type_name(id), types);
    }
    if param.restart {
        if at.data.get("automate") == Some(&Value::Flag(true)) {
            let title = say!("{0} が true のつまみは、自動化できない", "a parameter with {0} = true cannot be automated", at.label("restart"));
            let why = pick("変わるたびに、ホストが音を止めて始め直すため", "the host stops and restarts the sound each time it changes");
            let problem = Problem::new("", title).found("true").expected("false").why(why);
            source.bad(at, "automate", problem.fix(pick("automate の行を消す", "remove the automate line")));
        }
        param.automate = false;
    }
    Some(param)
}

fn read_pages(source: &mut Source, tables: &[Section], params: &[Param]) -> Vec<Page> {
    if tables.is_empty() {
        // automatic. Those of the product come first, and Bypass, which the host shows separately, is left out
        let (frame, own): (Vec<_>, Vec<_>) = params[1..].iter().map(|p| (p.frame, p.id.clone())).partition(|p| p.0);
        let ids: Vec<String> = own.into_iter().chain(frame).map(|p| p.1).collect();
        let name = |i| if i == 0 { "Main".to_string() } else { format!("Main {}", i + 1) };
        return ids.chunks(PER_PAGE).enumerate().map(|(i, ids)| Page { name: name(i), params: ids.to_vec() }).collect();
    }
    let mut pages = Vec::new();
    for at in tables {
        let v = source.read(at, &page());
        let page = Page { name: string(v.at("name")), params: strings(v.at("params")) };
        for id in &page.params {
            if params.iter().any(|p| p.id == *id) {
                continue;
            }
            let frame = id.strip_prefix("volund.").filter(|key| frame().iter().any(|rule| rule.key == *key));
            let fix = match (frame, nearest(id, params.iter().map(|p| p.id.as_str()))) {
                (Some(key), _) => say!("[frame] に {key} = true と書く", "write {key} = true in [frame]"),
                (None, Some(near)) => say!("{near} の書き間違いなら直す", "did you mean {near}?"),
                (None, None) => say!("この id を消すか、[[param]] を足す", "remove it, or add a [[param]]"),
            };
            let title = say!("ページに、ないパラメータがある：{id}", "the page names a parameter that does not exist: {id}");
            source.bad(at, "params", Problem::new("", title).found(shown(&id.as_str().into())).fix(fix));
        }
        pages.push(page);
    }
    pages
}

/// The number of measured values that can be shown in the window. The same number for buttons and for [[saved]]
const MAX_READOUTS: usize = 8;
/// How many numbers of [[saved]] a sound can have, so that its file stays within its limits
const MAX_IN_PRESET: usize = 4096;

/// How many outputs there can be besides the main one, and side-chains besides the first one
const MAX_OUTPUTS: usize = 15;
const MAX_SIDECHAINS: usize = 3;

fn count_up(source: &mut Source, tables: &[Section], name: &str, most: usize) {
    if let Some(more) = tables.get(most) {
        let title = say!("[[{name}]] が多すぎる（{} 個）", "too many [[{name}]] tables ({})", tables.len());
        let problem = Problem::new("", title).found(tables.len().to_string()).expected(say!("{most} 個まで", "up to {most}"));
        source.bad(more, "", problem.fix(pick("ここから後ろを減らす", "remove some from here on")));
    }
}
fn repeated(source: &mut Source, at: &Section, id: &str) {
    let problem = Problem::new("C02", say!("id が重なっている：{id}", "repeated id: {id}")).found(shown(at.data.get("id").unwrap_or(&Value::Null)));
    source.bad(at, "id", problem.fix(pick("片方の id を変える", "change one of them")));
}

fn read_readouts(source: &mut Source, tables: &[Section], members: &mut Owners) -> Vec<Readout> {
    count_up(source, tables, "readout", MAX_READOUTS);
    let mut readouts: Vec<Readout> = Vec::new();
    for at in tables {
        let v = source.read(at, &readout());
        let (Some(id), Some(kind)) = (v.at("id").text(), v.at("kind").text()) else { continue };
        let reads = match kind {
            "value" => Reads::Value,
            "gain-reduction" => Reads::Drop,
            "change" => Reads::Change,
            _ => Reads::Sound,
        };
        if readouts.iter().any(|other| other.id == id) {
            repeated(source, at, id);
            continue;
        }
        if !reads.is_heard() {
            take(source, at, names::member(id), members); // goes into Params
        }
        // silently dropping an item that is not used would make people think that it works
        let unused: &[&str] = match reads {
            Reads::Value => &[],
            Reads::Drop => &["unit", "min"],
            Reads::Sound | Reads::Change => &["unit", "min", "max"],
        };
        for key in unused {
            if let Some(found) = at.data.get(key) {
                let title = say!("kind が {kind} のとき、{0} は使えない", "{0} cannot be used when kind is {kind}", at.label(key));
                source.bad(at, key, Problem::new("", title).found(shown(found)).fix(say!("{key} を消す", "remove {key}")));
            }
        }
        let number = |key: &str, usual: f64| v.at(key).number().unwrap_or(usual);
        let (min, max) = if reads == Reads::Drop { (0.0, number("max", 18.0)) } else { (number("min", 0.0), number("max", 1.0)) };
        if min >= max {
            let title = say!("{0} が min より大きくない", "{0} is not above min", at.label("max"));
            let problem = Problem::new("", title).found(format!("min = {min:?}, max = {max:?}")).expected("min < max");
            source.bad(at, if at.data.has("max") { "max" } else { "min" }, problem.fix(pick("正しい範囲に直す", "correct the range")));
        }
        let usable = || gauge::ALL.iter().filter(|gauge| gauge.reads == reads);
        let usual = usable().next().expect("every kind has a way to be shown");
        let look = v.at("look").text().and_then(gauge::find).unwrap_or(usual);
        if look.reads != reads {
            let title = say!("kind が {kind} のとき、この {0} は使えない", "this {0} cannot be used when kind is {kind}", at.label("look"));
            let expected = usable().map(|gauge| format!("\"{}\"", gauge.name)).collect::<Vec<_>>().join(pick("、", ", "));
            let fix = pick("使えるものにするか、look を消す", "use one of these, or remove look");
            source.bad(at, "look", Problem::new("", title).found(shown(v.at("look"))).expected(expected).fix(fix));
        }
        let unit = if reads == Reads::Drop { "dB".into() } else { string(v.at("unit")) };
        readouts.push(Readout { id: id.into(), name: string(v.at("name")), unit, kind: kind.into(), look, min, max });
    }
    readouts
}

fn read_actions(source: &mut Source, tables: &[Section], members: &mut Owners) -> Vec<Action> {
    count_up(source, tables, "action", MAX_READOUTS);
    let mut actions: Vec<Action> = Vec::new();
    for at in tables {
        let v = source.read(at, &action());
        let Some(id) = v.at("id").text() else { continue };
        if actions.iter().any(|other| other.id == id) {
            repeated(source, at, id);
            continue;
        }
        take(source, at, names::member(id), members); // goes into Params
        let look = v.at("look").text().and_then(beat::find).unwrap_or(beat::ALL[0]);
        actions.push(Action { id: id.into(), name: string(v.at("name")), help: string(v.at("help")), look, hold: v.at("hold").flag() == Some(true) });
    }
    actions
}

fn read_saved(source: &mut Source, tables: &[Section], members: &mut Owners) -> Vec<Saved> {
    count_up(source, tables, "saved", MAX_READOUTS);
    let mut all: Vec<Saved> = Vec::new();
    for at in tables {
        let v = source.read(at, &saved());
        let Some(id) = v.at("id").text() else { continue };
        if all.iter().any(|other| other.id == id) {
            repeated(source, at, id);
            continue;
        }
        take(source, at, names::member(id), members); // goes into Params
        let number = |key| v.at(key).number().unwrap_or_default();
        let preset = v.at("preset").flag() == Some(true);
        let count = number("count") as usize;
        let sum = count + all.iter().filter(|other| other.preset).map(|other| other.count).sum::<usize>();
        if preset && sum > MAX_IN_PRESET {
            let title = pick("音色に入る数が多すぎる", "too many numbers in a sound");
            let problem = Problem::new("", title).found(sum.to_string()).expected(say!("preset = true の行を全部合わせて {MAX_IN_PRESET} 個まで", "up to {MAX_IN_PRESET} in all rows with preset = true"));
            source.bad(at, "preset", problem.fix(pick("個数を減らすか、preset を消す", "lower the count, or remove preset")));
        }
        all.push(Saved { id: id.into(), count, default: number("default"), preset, line: at.line("id") });
    }
    all
}

fn read_files(source: &mut Source, tables: &[Section], foreign: bool, members: &mut Owners) -> Vec<File> {
    if let Some(first) = tables.first().filter(|_| foreign) {
        let why = pick("C の関数の表には、ファイルの中身を渡す欄がまだない", "the table of functions for C has no place for the contents of a file yet");
        let problem = Problem::new("", pick("[[file]] は、音を別の言語で書いた製品では使えない", "[[file]] does not work in a product whose sound is written in another language"));
        source.bad(first, "", problem.why(why).fix(pick("[[file]] を消すか、音を Rust で書く", "remove [[file]], or write the sound in Rust")));
    }
    count_up(source, tables, "file", MAX_READOUTS);
    let mut all: Vec<File> = Vec::new();
    for at in tables {
        let v = source.read(at, &file());
        let Some(id) = v.at("id").text() else { continue };
        if all.iter().any(|other| other.id == id) {
            repeated(source, at, id);
            continue;
        }
        take(source, at, names::member(id), members); // goes into Params
        all.push(File { id: id.into(), name: string(v.at("name")), max_mb: v.at("max_mb").number().unwrap_or_default() as u32 });
    }
    all
}

/// `wrong` says why the product cannot have any: the reason, and what to do
fn read_ports(source: &mut Source, tables: &[Section], name: &str, most: usize, wrong: Option<(&str, String)>, members: &mut Owners) -> Vec<Port> {
    if let (Some(first), Some((why, fix))) = (tables.first(), wrong) {
        source.bad(first, "", Problem::new("", say!("[[{name}]] は、この製品では使えない", "[[{name}]] does not work in this product")).why(why).fix(fix));
    }
    count_up(source, tables, name, most);
    let mut all: Vec<Port> = Vec::new();
    for at in tables {
        let v = source.read(at, &port());
        let Some(id) = v.at("id").text() else { continue };
        if all.iter().any(|other| other.id == id) {
            repeated(source, at, id);
            continue;
        }
        take(source, at, names::member(id), members); // goes into Params
        all.push(Port { id: id.into(), name: string(v.at("name")), line: at.line("id") });
    }
    all
}

/// Reports an id that nothing has
fn stranger(source: &mut Source, at: &Section, key: &str, id: &str, known: &[&str]) {
    let title = say!("{} に、ない id がある：{id}", "{} names something that does not exist: {id}", at.label(key));
    let fix = nearest(id, known.iter().copied()).map_or(pick("その id を消すか、作る", "remove it, or make one with that id").to_string(), |near| say!("{near} の書き間違いなら直す", "did you mean {near}?"));
    source.bad(at, key, Problem::new("", title).found(shown(&id.into())).fix(fix));
}

/// The forms of a band of an equalizer: how it is written, its name in `volund::glue::curve::Bend`, and whether it has an amount
pub const SHAPES: [(&str, &str, bool); 5] =
    [("low-cut", "LowCut", false), ("high-cut", "HighCut", false), ("low-shelf", "LowShelf", true), ("high-shelf", "HighShelf", true), ("bell", "Bell", true)];

/// Reads the knobs of a curve, one after another
struct Wiring<'s, 'r, 'a> {
    source: &'s mut Source<'r>,
    at: &'s Section<'a>,
    params: &'s [Param],
    ids: Vec<String>, // what the curve moves, in the order of its description
    good: bool,
}
impl Wiring<'_, '_, '_> {
    fn bad(&mut self, key: &str, problem: Problem) {
        self.good = false;
        self.source.bad(self.at, key, problem);
    }
    /// The knobs in one table. `place` is how the table is called in a message
    fn table<const N: usize>(&mut self, key: &str, place: &str, value: &Value, known: [&'static str; N]) -> [Option<Value>; N] {
        let Value::Table(table) = value else { return known.map(|_| None) };
        for item in table.items.iter().filter(|item| !known.contains(&item.key.as_str())) {
            let title = say!("{place} に、ない項目がある：{}", "{place} has an unknown item: {}", item.key);
            let fix = nearest(&item.key, known).map_or(pick("その項目を消す", "remove it").to_string(), |near| say!("{near} の書き間違いなら直す", "did you mean {near}?"));
            self.bad(key, Problem::new("", title).expected(known.join(", ")).fix(fix));
        }
        known.map(|name| table.get(name).cloned())
    }
    /// The place of one knob among those of the curve. `unit` is the unit it has to be in, if that matters
    fn knob(&mut self, key: &str, label: &str, value: Option<Value>, unit: Option<&str>) -> Option<usize> {
        let value = value?;
        let Some(id) = value.text().map(str::to_string) else {
            let title = say!("{label} の値が正しくない", "{label} has a wrong value");
            self.bad(key, Problem::new("", title).found(shown(&value)).expected(pick("つまみの id", "the id of a parameter")).fix(say!("{label} には、つまみの id を書く", "write the id of a parameter for {label}")));
            return None;
        };
        let params = self.params;
        let Some(param) = params.iter().find(|p| p.id == id) else {
            self.good = false;
            let known: Vec<&str> = params.iter().map(|p| p.id.as_str()).collect();
            stranger(self.source, self.at, key, &id, &known);
            return None;
        };
        if self.ids.contains(&id) {
            let title = say!("同じつまみを 2 回使っている：{id}", "uses the same parameter twice: {id}");
            self.bad(key, Problem::new("", title).fix(pick("役割ごとに、別のつまみを書く", "give each job a parameter of its own")));
        }
        if !param.steps.is_empty() {
            let title = say!("{label} に、選ぶつまみは使えない：{id}", "{label} needs a continuous parameter: {id}");
            self.bad(key, Problem::new("", title).fix(pick("steps のない、数のつまみを書く", "name one with min and max instead of steps")));
        } else if let Some(unit) = unit.filter(|unit| param.unit != *unit) {
            let title = say!("{label} のつまみの単位が違う：{id}", "the parameter for {label} has another unit: {id}");
            let found = if param.unit.is_empty() { pick("なし", "none").to_string() } else { param.unit.clone() };
            self.bad(key, Problem::new("", title).found(found).expected(unit).fix(say!("unit = \"{unit}\" のつまみを書く。線は、その単位で描く", "name one with unit = \"{unit}\". The line is drawn in that unit")));
        }
        self.ids.push(id);
        Some(self.ids.len() - 1)
    }
    fn lacks(&mut self, key: &str, label: &str, example: &str) {
        let title = say!("{label} がない", "{label} is missing");
        self.bad(key, Problem::new("", title).fix(say!("{example} のように足す", "add it, such as {example}")));
    }
    fn eq(&mut self, bands: &Value) -> Curve {
        let mut all = Vec::new();
        for (i, band) in bands.list().iter().enumerate() {
            let place = say!("bands の {} 番目", "band {}", i + 1);
            let [shape, hz, gain, q] = self.table("bands", &place, band, ["shape", "hz", "gain", "q"]);
            let names = SHAPES.map(|shape| shape.0).join(", ");
            let Some((shape, _, has_gain)) = shape.as_ref().and_then(Value::text).and_then(|text| SHAPES.into_iter().find(|shape| shape.0 == text)) else {
                let title = say!("{place}の shape が正しくない", "{place} needs a shape");
                let problem = Problem::new("", title).expected(names).fix(pick("shape = \"bell\" のように書く", "write it like shape = \"bell\""));
                self.bad("bands", if let Some(found) = shape { problem.found(shown(&found)) } else { problem });
                continue;
            };
            if hz.is_none() {
                self.lacks("bands", &say!("{place}の hz", "hz of {place}"), "hz = \"mid.hz\"");
            }
            let hz = self.knob("bands", "hz", hz, Some("Hz"));
            if has_gain && gain.is_none() {
                self.lacks("bands", &say!("{place}の gain", "gain of {place}"), "gain = \"mid.gain\"");
            } else if !has_gain && gain.is_some() {
                let title = say!("{shape} に gain はない", "{shape} has no gain");
                self.bad("bands", Problem::new("", title).fix(pick("gain を消す", "remove gain")));
            }
            let gain = self.knob("bands", "gain", gain, Some("dB"));
            let q = match q.as_ref().and_then(Value::number) {
                Some(q) if (0.1..=100.0).contains(&q) => Q::Fixed(q),
                Some(q) => {
                    let title = say!("{place}の q が正しくない", "q of {place} has a wrong value");
                    self.bad("bands", Problem::new("", title).found(q.to_string()).expected(pick("0.1〜100 の数か、つまみの id", "a number from 0.1 to 100, or the id of a parameter")).fix("q = 0.7"));
                    continue;
                }
                None => self.knob("bands", "q", q, None).map_or(Q::Fixed(f64::from(curve::USUAL_Q)), Q::Knob),
            };
            all.extend(hz.map(|hz| Band { shape, hz, gain, q }));
        }
        Curve::Eq(all)
    }
    fn compressor(&mut self, knobs: &Value) -> Curve {
        let [threshold, ratio, knee] = self.table("knobs", "knobs", knobs, ["threshold", "ratio", "knee"]);
        for (value, name) in [(&threshold, "threshold"), (&ratio, "ratio")] {
            if value.is_none() {
                self.lacks("knobs", &say!("knobs の {name}", "{name} in knobs"), &format!("{name} = {name:?}"));
            }
        }
        self.knob("knobs", "threshold", threshold, Some("dB"));
        self.knob("knobs", "ratio", ratio, None);
        Curve::Compressor { knee: self.knob("knobs", "knee", knee, Some("dB")) }
    }
    fn envelope(&mut self, knobs: &Value) -> Curve {
        const NAMES: [&str; 4] = ["attack", "decay", "sustain", "release"];
        let found = self.table("knobs", "knobs", knobs, NAMES);
        let [attack, decay, sustain, release] = [0, 1, 2, 3].map(|i| found[i].is_some());
        if !(attack || decay || release) {
            self.lacks("knobs", pick("attack・decay・release のどれか", "one of attack, decay and release"), "attack = \"attack\"");
        }
        if sustain && !decay {
            self.lacks("knobs", pick("sustain と一緒に使う decay", "decay, which sustain needs"), "decay = \"decay\"");
        }
        if decay && release && !sustain {
            self.lacks("knobs", pick("decay と release の間の sustain", "sustain, between decay and release"), "sustain = \"sustain\"");
        }
        let mut places = [None; 4];
        for (i, value) in found.into_iter().enumerate() {
            places[i] = self.knob("knobs", NAMES[i], value, None);
        }
        Curve::Envelope(places)
    }
}

/// What can be put in the window
struct Things<'a> {
    params: &'a [Param],
    readouts: &'a [Readout],
    actions: &'a [Action],
    files: &'a [File],
    pages: &'a [Page],
    listed: bool, // are the pages written with [[page]]?
    notes: bool,  // does it receive notes?
}

fn read_places(source: &mut Source, tables: &[Section], it: &Things) -> Vec<Place> {
    let params: Vec<&str> = it.params.iter().map(|p| p.id.as_str()).collect();
    let readouts: Vec<&str> = it.readouts.iter().map(|r| r.id.as_str()).collect();
    let actions = it.actions.iter().map(|a| a.id.as_str());
    let known: Vec<&str> = params.iter().chain(&readouts).copied().chain(actions).chain(NAMES.iter().map(|name| name.0)).collect();
    let mut places: Vec<Place> = Vec::new();
    for at in tables {
        let v = source.read(at, &place());
        let (id, own) = (v.at("id").text(), v.at("own").text());
        if ["id", "own", "look"].iter().filter(|key| at.data.has(key)).count() != 1 {
            let title = pick("[[place]] には、id・own・look のどれか 1 つを書く", "a [[place]] needs one of id, own and look");
            let fix = pick("置くものの id を書く。曲線なら look、製品のコードで作った部品なら own に関数を書く", "write the id of what goes there, look for a curve, or in own the function that makes a part of your own");
            source.bad(at, "own", Problem::new("", title).fix(fix));
            continue;
        }
        let mut refuse = |key: &str, title: String| {
            if let Some(found) = at.data.get(key) {
                source.bad(at, key, Problem::new("", title).found(shown(found)).fix(say!("{key} を消す", "remove {key}")));
            }
        };
        if v.at("look").text() != Some("file") {
            refuse("file", say!("{0} は、look = \"file\" と一緒に書く", "{0} goes with look = \"file\"", at.label("file")));
        }
        for key in ["bands", "knobs"].into_iter().filter(|_| !at.data.has("look")) {
            refuse(key, say!("{0} は、look と一緒に書く", "{0} goes with look", at.label(key)));
        }
        let mut wide = true; // can it be given a width?
        let mut curve_width = None; // what a curve needs at the least
        let plain = match v.at("look").text() {
            Some("keyboard") => Some(Curve::Keyboard),
            Some("compare") => Some(Curve::Compare),
            _ => None,
        };
        let what = if let Some(curve) = plain {
            let look = curve.name();
            for key in ["bands", "knobs", "params", "readout"] {
                refuse(key, say!("look = \"{look}\" では {0} を使わない", "look = \"{look}\" does not use {0}", at.label(key)));
            }
            if curve == Curve::Keyboard && !it.notes {
                let title = pick("鍵盤は、音符を受け取る製品だけで使える", "a keyboard works only in a product that receives notes");
                source.bad(at, "look", Problem::new("", title).fix(pick("audio.midi_in = true を足すか、この [[place]] を消す", "add audio.midi_in = true, or remove this [[place]]")));
            }
            if places.iter().any(|other| matches!(&other.what, Put::Curve { curve: placed, .. } if *placed == curve)) {
                source.bad(at, "look", Problem::new("", say!("{look} を 2 回置いている", "{look} is placed twice")).fix(pick("片方を消す", "remove one of them")));
            }
            (wide, curve_width) = (curve.widths().is_some(), curve.widths().map(|widths| widths.1));
            Put::Curve { curve, params: Vec::new(), readout: None }
        } else if v.at("look").text() == Some("file") {
            for key in ["bands", "knobs", "params"] {
                refuse(key, say!("look = \"file\" では {0} を使わない", "look = \"file\" does not use {0}", at.label(key)));
            }
            let files: Vec<&str> = it.files.iter().map(|file| file.id.as_str()).collect();
            let Some(id) = v.at("file").text() else {
                if !at.data.has("file") {
                    let title = say!("look = \"file\" には {0} が要る", "look = \"file\" needs {0}", at.label("file"));
                    source.bad(at, "file", Problem::new("", title).fix(pick("file に、[[file]] の id を書く", "write the id of a [[file]] in file")));
                }
                continue;
            };
            let Some(which) = files.iter().position(|one| *one == id) else {
                stranger(source, at, "file", id, &files);
                continue;
            };
            if places.iter().any(|other| matches!(&other.what, Put::Curve { curve: Curve::File(placed), .. } if *placed == which)) {
                source.bad(at, "file", Problem::new("", say!("{id} を 2 回置いている", "{id} is placed twice")).fix(pick("片方を消す", "remove one of them")));
            }
            let readout = v.at("readout").text().and_then(|id| {
                let Some(found) = readouts.iter().position(|one| *one == id) else {
                    stranger(source, at, "readout", id, &readouts);
                    return None;
                };
                if it.readouts[found].kind != "value" {
                    let problem = Problem::new("", say!("look = \"file\" は、この readout を聞けない：{id}", "look = \"file\" cannot hear this readout: {id}")).found(format!("kind = {:?}", it.readouts[found].kind));
                    source.bad(at, "readout", problem.fix(pick("kind = value の readout を書く。0〜1 で、今鳴っている位置を示す", "name one with kind = value. From 0 to 1, it shows where the sound is now")));
                }
                Some(found)
            });
            curve_width = Some(file::WIDTHS.1);
            Put::Curve { curve: Curve::File(which), params: Vec::new(), readout }
        } else if let Some(look) = v.at("look").text() {
            refuse("params", say!("{0} は、own と一緒に書く", "{0} goes with own", at.label("params")));
            let (key, other) = if look == "eq" { ("bands", "knobs") } else { ("knobs", "bands") };
            refuse(other, say!("look = \"{look}\" では {0} を使わない", "look = \"{look}\" does not use {0}", at.label(other)));
            if !at.data.has(key) {
                let example = if look == "eq" { "bands = [{ shape = \"bell\", hz = \"mid.hz\", gain = \"mid.gain\" }]" } else if look == "compressor" { "knobs = { threshold = \"threshold\", ratio = \"ratio\" }" } else { "knobs = { attack = \"attack\", release = \"release\" }" };
                let title = say!("look = \"{look}\" には {0} が要る", "look = \"{look}\" needs {0}", at.label(key));
                source.bad(at, key, Problem::new("", title).fix(say!("{example} のように足す", "add it, such as {example}")));
                continue;
            }
            let readout = v.at("readout").text().and_then(|id| {
                let Some(found) = readouts.iter().position(|one| *one == id) else {
                    stranger(source, at, "readout", id, &readouts);
                    return None;
                };
                let (kind, fits) = (it.readouts[found].kind.as_str(), if look == "eq" { &["input", "output"][..] } else if look == "compressor" { &["input"][..] } else { &[][..] });
                if !fits.contains(&kind) {
                    let title = say!("look = \"{look}\" は、この readout を聞けない：{id}", "look = \"{look}\" cannot hear this readout: {id}");
                    let problem = Problem::new("", title).found(format!("kind = {kind:?}"));
                    let fix = if fits.is_empty() { pick("readout を消す", "remove readout").to_string() } else { say!("kind = {} の readout を書く", "name one with kind = {}", fits.join(pick(" か ", " or "))) };
                    source.bad(at, "readout", problem.fix(fix));
                }
                Some(found)
            });
            let mut wiring = Wiring { source: &mut *source, at, params: it.params, ids: Vec::new(), good: *v.at(key) != Value::Null };
            let curve = match look {
                "eq" => wiring.eq(v.at(key)),
                "compressor" => wiring.compressor(v.at(key)),
                _ => wiring.envelope(v.at(key)),
            };
            let Wiring { ids, good, .. } = wiring;
            if !good {
                continue; // already reported
            }
            (wide, curve_width) = (curve.widths().is_some(), curve.widths().map(|widths| widths.1));
            Put::Curve { curve, params: ids, readout }
        } else if let Some(path) = own {
            wide = false;
            let moves = strings(v.at("params"));
            for id in moves.iter().filter(|id| !params.contains(&id.as_str())) {
                stranger(source, at, "params", id, &params);
            }
            let readout = v.at("readout").text().and_then(|id| {
                let found = readouts.iter().position(|one| *one == id);
                if found.is_none() {
                    stranger(source, at, "readout", id, &readouts);
                }
                found
            });
            Put::Own { path: path.into(), params: moves, readout }
        } else if let Some(id) = id {
            for key in ["params", "readout"] {
                refuse(key, say!("{0} は、own と一緒に書く", "{0} goes with own", at.label(key)));
            }
            let param = it.params.iter().find(|p| p.id == id);
            let readout = readouts.iter().position(|one| *one == id);
            let action = it.actions.iter().position(|one| one.id == id);
            if [param.is_some(), readout.is_some(), action.is_some()].iter().filter(|has| **has).count() > 1 {
                let title = say!("つまみ・readout・ボタンのうち 2 つが、同じ id を使っている：{id}", "two of a parameter, a readout and a button share the id {id}");
                source.bad(at, "id", Problem::new("C02", title).fix(pick("片方の id を変える", "change one of them")));
            }
            if let Some(param) = param {
                wide = takes_width(&param.steps.iter().map(String::as_str).collect::<Vec<_>>(), param.look.as_deref().and_then(look::find).as_ref());
                Put::Param(id.into())
            } else if let Some(i) = readout {
                wide = it.readouts[i].look.is_broad();
                Put::Readout(i)
            } else if let Some(i) = action {
                Put::Action(i)
            } else if let Some((_, name)) = NAMES.into_iter().find(|name| name.0 == id) {
                if places.iter().any(|other| std::mem::discriminant(&other.what) == std::mem::discriminant(&name)) {
                    source.bad(at, "id", Problem::new("", say!("{id} を 2 回置いている", "{id} is placed twice")).fix(pick("片方を消す", "remove one of them")));
                }
                name
            } else {
                stranger(source, at, "id", id, &known);
                continue;
            }
        } else {
            continue; // written the wrong way. Already reported
        };
        if !wide && let Some(found) = at.data.get("width") {
            let title = say!("この部品の {0} は変えられない", "{0} cannot be changed for this part", at.label("width"));
            let why = pick("width は、名前を横に並べる部品と、幅の広いメーターで使う", "width is for names side by side, buttons and broad meters");
            source.bad(at, "width", Problem::new("", title).found(shown(found)).why(why).fix(pick("大きくするなら scale を使う", "use scale to make it larger")));
        }
        let width = v.at("width").number();
        if matches!(what, Put::Sounds) && width.is_some_and(|width| width < f64::from(SOUNDS_WIDTH)) {
            let problem = Problem::new("", say!("音色の行が狭すぎる", "the row of the sounds is too narrow")).found(shown(v.at("width")));
            source.bad(at, "width", problem.expected(say!("{SOUNDS_WIDTH} 以上", "{SOUNDS_WIDTH} or more")).fix(say!("width = {SOUNDS_WIDTH} にする", "use width = {SOUNDS_WIDTH}")));
        }
        if let (Put::Readout(i), true, Some(width)) = (&what, wide, width)
            && width < f64::from(least(it.readouts[*i].look))
        {
            let need = least(it.readouts[*i].look);
            let problem = Problem::new("", say!("メーターが狭すぎる", "the meter is too narrow")).found(shown(v.at("width"))).expected(say!("{need} 以上", "{need} or more"));
            source.bad(at, "width", problem.fix(say!("width = {need} にして、小さく見せるなら scale を使う", "use width = {need}, and scale to make it smaller")));
        }
        if let Some((least, width)) = curve_width.zip(width).filter(|(least, width)| *width < f64::from(*least)) {
            let problem = Problem::new("", pick("曲線が狭すぎる", "the curve is too narrow")).found(shown(&width.into())).expected(say!("{least} 以上", "{least} or more"));
            source.bad(at, "width", problem.fix(say!("width = {least} にして、小さく見せるなら scale を使う", "use width = {least}, and scale to make it smaller")));
        }
        let names: Vec<&str> = it.pages.iter().filter(|_| it.listed).map(|page| page.name.as_str()).collect();
        let page = v.at("page").text().and_then(|name| {
            let found = names.iter().position(|one| *one == name);
            if found.is_none() {
                stranger(source, at, "page", name, &names);
            }
            found
        });
        let pair = |value: &Value| value.list().first().and_then(Value::number).zip(value.list().get(1).and_then(Value::number));
        places.push(Place { what, at: pair(v.at("at")).unwrap_or_default(), scale: v.at("scale").number().unwrap_or(1.0), width, page });
    }
    let has_names = places.iter().any(|place| matches!(place.what, Put::Pages));
    if let Some((_, at)) = places.iter().zip(tables).find(|(place, _)| place.page.is_some() && !has_names) {
        let title = pick("ページを切り替える所がない", "there is no way to turn the pages");
        let problem = Problem::new("", title).why(pick("page を書いた部品は、そのページでしか見えない", "a part with a page is only seen on that page"));
        source.bad(at, "page", problem.fix(pick("id = \"volund.pages\" の [[place]] を足す", "add a [[place]] with id = \"volund.pages\"")));
    }
    places
}

/// Reads volund.toml and checks it. All problems are collected into report, and with even one error it stops
pub fn load(root: &Path, report: &mut Report) -> Done<Project> {
    let before = report.problems.len();
    let raw = match fs::read(root.join(FILE)) {
        Ok(raw) => raw,
        Err(e) => {
            let mut problem = Problem::new("C01", say!("{FILE} を読めない", "cannot read {FILE}")).why(e.to_string());
            if e.kind() == ErrorKind::NotFound {
                let fix = pick(
                    "製品のフォルダで実行するか、-C で指定する。新しく作るなら volund new <名前>",
                    "run it in the product folder, use -C, or create a product with volund new <name>",
                );
                problem = Problem::new("C01", say!("{FILE} がない", "{FILE} not found")).fix(fix);
            }
            return report.stop(USAGE, problem.at(FILE, None).found(root.display().to_string()));
        }
    };
    let (mut source, top) = Source::open(FILE, &raw, report, "C01", None)?;
    if top.has("suite") {
        return suite::refuse(report);
    }
    let source = &mut source;
    source.later = NOT_YET.to_vec();
    let known = tables();
    source.homes = known.iter().map(|(name, rules)| (*name, rules.iter().map(|rule| rule.key).collect())).collect();

    let top = outside(&top);
    let others = ["param", "page", "readout", "action", "saved", "file", "output", "sidechain", "place", "temper", "sign", "ship", "license"];
    source.unknown(&top, &known.iter().map(|table| table.0).chain(others).collect::<Vec<_>>());
    let tables = known.each_ref().map(|(name, _)| source.table(&top, name));
    let mut read = |i: usize| source.read(&tables[i], &known[i].1);
    let (p, m, f, build, a, chosen) = (read(0), read(1), read(2), read(3), read(4), read(5));
    let layouts = a.at("layouts");
    check_features(source, &tables[0], p.at("features"), (*layouts != Value::Null).then_some(layouts));

    let instrument = p.at("features").list().iter().filter_map(Value::text).any(is_instrument);
    if instrument {
        // there is no audio input, so what mixes with the input or compares with it does not work
        for (at, read, key) in [(5, &chosen, "mix"), (5, &chosen, "autogain"), (5, &chosen, "delta"), (4, &a, "sidechain")] {
            if is_on(read.at(key)) || read.at(key).number().is_some() {
                let label = tables[at].label(key);
                let problem = Problem::new("", say!("{label} は、楽器では使えない", "{label} does not work in an instrument"))
                    .why(pick("楽器には音の入力がない", "an instrument has no audio input"))
                    .fix(say!("{key} を消す", "remove {key}"));
                source.bad(&tables[at], key, problem);
            }
        }
    }

    let silent = p.at("features").list().iter().any(|one| one.text() == Some(NOTES_ONLY));
    if silent && !instrument {
        for (at, read, key) in [(5, &chosen, "mix"), (5, &chosen, "output"), (5, &chosen, "autogain"), (5, &chosen, "delta"), (4, &a, "sidechain")] {
            if is_on(read.at(key)) || read.at(key).number().is_some() {
                let label = tables[at].label(key);
                let problem = Problem::new("", say!("{label} は、{NOTES_ONLY} では使えない", "{label} does not work in a {NOTES_ONLY}"))
                    .why(pick("音の出入りがない", "it has no audio"))
                    .fix(say!("{key} を消す", "remove {key}"));
                source.bad(&tables[at], key, problem);
            }
        }
        if strings(f.at("build")).iter().any(|format| format == "app") {
            let problem = Problem::new("", say!("{NOTES_ONLY} は、app では作れない", "a {NOTES_ONLY} cannot be an app"))
                .why(pick("音が出ず、DAW なしのプログラムは音符をまだ外へ出せない", "it has no sound, and a program without a DAW cannot send notes anywhere yet"))
                .fix(pick("formats.build から \"app\" を消す", "remove \"app\" from formats.build"));
            source.bad(&tables[2], "build", problem);
        }
    }

    for (key, why) in [
        ("mpe", pick("1 音ごとの動きは、音符に付いて届く", "the movements belong to notes")),
        ("pedals", pick("ペダルは、音符をどう鳴らすかを変えるもの", "the pedals change how notes sound")),
    ] {
        if is_on(a.at(key)) && !instrument && !silent && !is_on(a.at("midi_in")) {
            let problem = Problem::new("", say!("{0} は、音符を受け取る製品だけで使える", "{0} works only in a product that receives notes", tables[4].label(key)))
                .why(why)
                .fix(pick("audio.midi_in = true を書くか、plugin.features を楽器のものにする", "write audio.midi_in = true, or make plugin.features those of an instrument"));
            source.bad(&tables[4], key, problem);
        }
    }
    if is_on(a.at("pedals")) && (silent || is_on(a.at("midi_out"))) {
        let problem = Problem::new("", say!("{0} は、音符を送る製品ではまだ使えない", "{0} does not work yet in a product that sends notes", tables[4].label("pedals")))
            .why(pick("ペダルの動きを、次の楽器へ送る方法がまだない", "there is no way yet to send the pedals on to the next instrument"))
            .fix(pick("どちらか 1 つにする", "keep only one of the two"));
        source.bad(&tables[4], "pedals", problem);
    }

    let listed = source.tables(&top, "param");
    if let Some(more) = listed.get(MAX_PARAMS) {
        let count = listed.len();
        let problem = Problem::new("", say!("パラメータが多すぎる（{count} 個）", "too many parameters ({count})")).found(count.to_string());
        let problem = problem.expected(say!("{MAX_PARAMS} 個まで", "up to {MAX_PARAMS}"));
        source.bad(more, "", problem.fix(pick("ここから後ろを減らす", "remove some from here on")));
    }
    let mut params: Vec<Param> = Vec::new();
    for (key, mut param) in frame_params() {
        let first = chosen.at(key).number(); // when an initial value is written, as in mix = 35
        param.default = first.unwrap_or(param.default);
        if key == "bypass" || is_on(chosen.at(key)) || first.is_some() {
            params.push(param);
        }
    }
    let library = pick("VOLUND か標準ライブラリの名前", "a name VOLUND or the standard library uses");
    let mut types: Owners = TAKEN.map(|name| (name.to_string(), library.to_string())).into();
    let mut members = Owners::new();
    for at in &listed {
        let param = read_param(source, at, &params, &mut members, &mut types);
        params.extend(param);
    }
    let listed = source.tables(&top, "page");
    let pages = read_pages(source, &listed, &params);
    let measured = source.tables(&top, "readout");
    let readouts = read_readouts(source, &measured, &mut members);
    let buttons = source.tables(&top, "action");
    let actions = read_actions(source, &buttons, &mut members);
    let kept = source.tables(&top, "saved");
    let saved = read_saved(source, &kept, &mut members);
    let chosen_files = source.tables(&top, "file");
    let files = read_files(source, &chosen_files, build.at("core").text() == Some("c"), &mut members);
    let more = source.tables(&top, "output");
    let wrong = (!instrument || silent).then(|| {
        let why = pick("出力を分けられるのは楽器だけ。エフェクトの Mix や Bypass は、入力と同じ並びの出力でしか意味を持たない", "only an instrument can have several outputs; Mix and Bypass of an effect need an output that matches the input");
        (why, say!("[[output]] を消すか、plugin.features を楽器のものにする", "remove [[output]], or make plugin.features those of an instrument"))
    });
    let outputs = read_ports(source, &more, "output", MAX_OUTPUTS, wrong, &mut members);
    let more = source.tables(&top, "sidechain");
    let wrong = (!is_on(a.at("sidechain"))).then(|| {
        let why = pick("[[sidechain]] は 2 つ目から。1 つ目は audio.sidechain = true で付く", "[[sidechain]] adds the second and later ones; the first one comes with audio.sidechain = true");
        (why, if instrument || silent { say!("[[sidechain]] を消す", "remove [[sidechain]]") } else { say!("[audio] に sidechain = true と書く", "write sidechain = true in [audio]") })
    });
    let sidechains = read_ports(source, &more, "sidechain", MAX_SIDECHAINS, wrong, &mut members);
    let window = source.read(&tables[6], &known[6].1);
    let spots = source.tables(&top, "place");
    let notes = instrument || silent || is_on(a.at("midi_in"));
    let places = read_places(source, &spots, &Things { params: &params, readouts: &readouts, actions: &actions, files: &files, pages: &pages, listed: !listed.is_empty(), notes });
    for (i, at) in chosen_files.iter().enumerate().take(files.len()) {
        // only if the tables and the files go together: otherwise something else is wrong, and already reported
        if files.len() == chosen_files.len() && !spots.iter().any(|spot| spot.data.get("file").and_then(Value::text) == Some(&files[i].id)) {
            let problem = Problem::new("", say!("{} を選ぶ所が、窓にない", "there is no place in the window to choose {}", files[i].id));
            source.bad(at, "id", problem.fix(say!("look = \"file\" と file = \"{0}\" の [[place]] を足す", "add a [[place]] with look = \"file\" and file = \"{0}\"", files[i].id)));
        }
    }
    let hidden = strings(window.at("hidden"));
    for id in hidden.iter().filter(|id| !params.iter().any(|p| p.id == **id)) {
        stranger(source, &tables[6], "hidden", id, &params.iter().map(|p| p.id.as_str()).collect::<Vec<_>>());
    }
    source.read(&tables[7], &known[7].1);
    let temper = source.table(&top, "temper");
    source.unknown(&temper, &["allow"]);
    let mut allows = Vec::new();
    for at in source.tables(&temper, "allow") {
        let v = source.read(&at, &allow());
        allows.push(Allow { check: string(v.at("check")), value: v.at("value").clone(), reason: string(v.at("reason")) });
    }
    for name in ["sign", "ship", "license"] {
        source.wait(&top, name);
    }

    let errors = source.errors;
    report.problems[before..].sort_by_key(|problem| problem.line.unwrap_or(0));
    if errors > 0 {
        report.summary = say!("{FILE} に直す所が {errors} ある", "{errors} error(s) in {FILE}");
        return Err(Stop(USAGE));
    }
    let has = |name: &str| layouts.list().contains(&name.into());
    let two = |value: &Value| if let [a, b] = value.list() { a.number().zip(b.number()) } else { None };
    Ok(Project {
        root: root.to_path_buf(),
        id: string(p.at("id")),
        name: string(p.at("name")),
        version: string(p.at("version")),
        summary: string(p.at("summary")),
        features: strings(p.at("features")),
        maker_name: string(m.at("name")),
        maker_code: string(m.at("code")),
        maker_url: string(m.at("url")),
        formats: strings(f.at("build")),
        system_linker: build.at("linker").text() == Some("system"),
        foreign: build.at("core").text() == Some("c"),
        mono: has("mono"),
        stereo: has("stereo"),
        sidechain: is_on(a.at("sidechain")),
        sidechains,
        outputs,
        notes,
        mpe: is_on(a.at("mpe")),
        pedals: is_on(a.at("pedals")),
        sends: silent || is_on(a.at("midi_out")),
        instrument,
        silent,
        live_bypass: a.at("live").text() == Some("bypass"),
        replay: is_on(a.at("replay")),
        size: two(window.at("size")).map(|(width, height)| (width as u16, height as u16)),
        zoom: two(window.at("zoom")).unwrap_or((75.0, 300.0)),
        dark: window.at("theme").text().filter(|theme| *theme != "auto").map(|theme| theme == "dark"),
        hidden,
        places,
        params,
        readouts,
        actions,
        saved,
        files,
        pages,
        auto_pages: listed.is_empty(),
        allows,
        presets: Vec::new(),
        data: raw,
    })
}
