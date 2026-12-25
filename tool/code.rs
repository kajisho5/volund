//! build/volund.rs を作る。製品の volund::params!() が取り込むコードで、形は src/glue.rs に合わせる

use crate::lock::{self, Lock};
use crate::names::{member, step_name, type_name};
use crate::project::{self, Action, Param, Project, Readout};
use volund::glue::fingerprint;
use volund::glue::gauge::{self, Reads};
use volund::glue::look::{self, Look};

/// CLAP の分類に近い、VST3 の分類。なければ「Fx」だけになる
fn vst3_feature(clap: &str) -> Option<&'static str> {
    Some(match clap {
        "analyzer" => "Analyzer",
        "filter" => "Filter",
        "equalizer" => "EQ",
        "phaser" | "flanger" | "chorus" | "tremolo" | "frequency-shifter" => "Modulation",
        "pitch-shifter" | "pitch-correction" => "Pitch Shift",
        "distortion" => "Distortion",
        "de-esser" | "transient-shaper" | "compressor" | "expander" | "gate" | "limiter" => "Dynamics",
        "delay" => "Delay",
        "reverb" => "Reverb",
        "utility" | "mixing" => "Tools",
        "restoration" => "Restoration",
        "mastering" => "Mastering",
        "synthesizer" => "Synth",
        "sampler" => "Sampler",
        "drum" | "drum-machine" => "Drum",
        _ => return None,
    })
}

fn unique<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut out = Vec::new();
    for name in names {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

fn clap_features(project: &Project) -> Vec<&str> {
    let layouts = [("stereo", project.stereo), ("mono", project.mono)].into_iter().filter(|layout| layout.1).map(|layout| layout.0);
    unique([if project.instrument { "instrument" } else { "audio-effect" }].into_iter().chain(project.features.iter().map(String::as_str)).chain(layouts))
}

fn vst3_features(project: &Project) -> String {
    // 片方だけのとき、VST3 では分類にも書く
    let only = match (project.mono, project.stereo) {
        (true, false) => Some("Mono"),
        (false, true) => Some("Stereo"),
        _ => None,
    };
    unique([if project.instrument { "Instrument" } else { "Fx" }].into_iter().chain(project.features.iter().filter_map(|name| vst3_feature(name))).chain(only)).join("|")
}

fn step_names(p: &Param) -> Vec<String> {
    p.steps.iter().enumerate().map(|(i, step)| step_name(step, i)).collect()
}

/// 段階のあるつまみの enum
fn steps(p: &Param) -> String {
    let steps = step_names(p).into_iter().zip(&p.steps).map(|(name, text)| format!("    /// {text}\n    {name},\n"));
    let (text, name) = (&p.name, type_name(&p.id));
    format!(
        "/// {text} の段階\n#[allow(non_camel_case_types)]\n#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub enum {name} {{\n{}}}\n\n",
        steps.collect::<String>()
    )
}

fn index(p: &Param) -> String {
    let names = step_names(p);
    let (last, rest) = names.split_last().expect("段階は 2 つ以上ある");
    let arms = rest.iter().enumerate().map(|(i, name)| format!("                {i} => Self::{name},\n"));
    format!(
        "    impl volund::Steps for {} {{
        fn from_index(index: usize) -> Self {{
            match index {{
{}                _ => Self::{last},
            }}
        }}
        fn index(self) -> usize {{
            self as usize
        }}
    }}

",
        type_name(&p.id),
        arms.collect::<String>()
    )
}

/// つまみの値の型
fn kind(p: &Param) -> &'static str {
    match p.unit.as_str() {
        _ if !p.steps.is_empty() => "Choice",
        "dB" => "Level",
        _ => "Range",
    }
}

/// つまみの宣言と、IDE でつまみの名前に合わせると出る説明
fn field(p: &Param) -> String {
    let Param { name, help, min, max, unit, .. } = p;
    let short = |n: &f64| format!("{n:?}").trim_end_matches(".0").to_string(); // 20000、0.5、3.4e38
    let span = format!("（{}〜{}{}{unit}）", short(min), short(max), if unit.is_empty() { "" } else { " " });
    let span = if p.steps.is_empty() { span } else { String::new() };
    let about = format!("{name}{span}：{help}").replace('\n', "\n    /// ");
    let of = if p.steps.is_empty() { String::new() } else { format!("<{}>", type_name(&p.id)) };
    format!("    /// {about}\n    pub {}: volund::{}{of},\n", member(&p.id), kind(p))
}

fn info(p: &Param, n: i64, slot: Option<usize>) -> String {
    let (min, max, k, smooth, curve) = if p.steps.is_empty() {
        let curve = match p.curve.as_str() {
            "log" => "Log",
            "skew" => "Skew",
            "symlog" => "SymLog",
            "fader" => "Fader",
            _ => "Lin",
        };
        (p.min, p.max, p.k, p.smooth_ms, curve)
    } else {
        (0.0, p.steps.len() as f64 - 1.0, 1.0, 0.0, "Step")
    };
    let Param { id, name, help, unit, default, automate, restart, min_label, max_label, steps, look, .. } = p;
    // 標準の動きは、もう窓に入っている
    let look = look.as_ref().filter(|look| *look != "gather").and_then(|name| {
        let kind = match look::find(name)? {
            Look::Gait(_) => "Gait",
            Look::Dial(_) => "Dial",
            Look::Latch(_) => "Latch",
        };
        Some(format!("Some(&volund::glue::look::Look::{kind}(volund::glue::look::{}))", name.to_uppercase()))
    });
    let look = look.unwrap_or("None".into());
    format!(
        "                ParamInfo {{ n: {n}, id: {id:?}, name: {name:?}, help: {help:?}, unit: {unit:?}, min: {min:?}, max: {max:?}, \
         default: {default:?}, k: {k:?}, smooth_ms: {smooth:?}, curve: Curve::{curve}, automate: {automate}, restart: {restart}, \
         min_label: {min_label:?}, max_label: {max_label:?}, steps: &{steps:?}, slot: {slot:?}, look: {look} }},\n"
    )
}

/// 測った値 1 つの説明。`slot` は、製品が渡すもののうち、何番目か
fn measured(r: &Readout, slot: usize) -> String {
    let Readout { id, name, unit, kind, look, min, max } = r;
    let reading = match look.reads {
        Reads::Sound if kind == "input" => "Input".to_string(),
        Reads::Sound => "Output".to_string(),
        Reads::Change => "Change".to_string(),
        Reads::Drop => format!("Drop {{ slot: {slot}, max: {max:?} }}"),
        Reads::Value => format!("Value {{ slot: {slot}, min: {min:?}, max: {max:?} }}"),
    };
    let place = if gauge::BASE.iter().any(|one| one.name == look.name) { look.name.to_uppercase() } else { format!("one::{}", look.name.replace('-', "_")) };
    format!(
        "                volund::glue::ReadoutInfo {{ id: {id:?}, name: {name:?}, unit: {unit:?}, reading: volund::glue::Reading::{reading}, \
         look: &volund::glue::gauge::{place} }},\n"
    )
}

/// 窓のボタン 1 つの説明。`slot` は、進み具合が、製品が渡すもののうちの何番目か
fn button(a: &Action, slot: usize) -> String {
    let Action { id, name, help, look, hold } = a;
    let (look, feel) = (look.name.to_uppercase(), if *hold { "Hold" } else { "Press" });
    format!("                volund::glue::ActionInfo {{ id: {id:?}, name: {name:?}, help: {help:?}, slot: {slot}, look: &volund::glue::beat::{look}, feel: volund::glue::Feel::{feel} }},\n")
}

/// 設定だけ直して、cargo や IDE から直接ビルドすると、古いつまみのまま動く。それをコンパイルで止める
fn guard(project: &Project) -> String {
    format!(
        "    const _: () = assert!(
        fingerprint(include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{0}\"))) == {1:#x},
        \"{0} が変わっている。volund forge で build/volund.rs を作り直す\"
    );

",
        project::FILE,
        fingerprint(&project.data)
    )
}

pub fn code(project: &Project, lock: &Lock) -> String {
    let own: Vec<&Param> = project.params.iter().filter(|p| !p.frame).collect();
    let number = |id: &str| lock.numbers.get(id).copied().unwrap_or_default();
    let slot = |p: &Param| own.iter().position(|one| one.id == p.id);
    let all = |one: &dyn Fn(&Param) -> String| own.iter().map(|p| one(p)).collect::<String>();
    let choices = |one: &dyn Fn(&Param) -> String| own.iter().filter(|p| !p.steps.is_empty()).map(|p| one(p)).collect::<String>();

    // ホストに見せる順番は番号の順。volund.toml を並べ替えても、ホストの中では動かない
    let mut params: Vec<&Param> = project.params.iter().collect();
    params.sort_by_key(|p| number(&p.id));
    let params: String = params.into_iter().map(|p| info(p, number(&p.id), slot(p))).collect();
    let pages = project.pages.iter().map(|page| {
        let numbers: Vec<_> = page.params.iter().map(|id| number(id)).collect();
        format!("                volund::glue::PageInfo {{ name: {:?}, params: &{numbers:?} }},\n", page.name)
    });

    // 製品が渡すものは、Params に入る
    let given: Vec<&Readout> = project.readouts.iter().filter(|r| r.is_given()).collect();
    let place = |r: &Readout| given.iter().position(|one| one.id == r.id).unwrap_or_default();
    let readouts: String = project.readouts.iter().map(|r| measured(r, place(r))).collect();
    let more = given.iter().map(|r| format!("    /// {}：窓に出す値。`b.show(&p.{1}, x)` で渡す\n    pub {1}: volund::Readout,\n", r.name, member(&r.id)));
    let makes = given.iter().map(|r| format!("                {}: volund::Readout::new({}, {}),\n", member(&r.id), place(r), r.look.reads == Reads::Drop));

    // 進み具合は、測った値のあとに続ける
    let actions: String = project.actions.iter().enumerate().map(|(i, a)| button(a, given.len() + i)).collect();
    let buttons = project.actions.iter().map(|a| {
        let about = format!("{}：窓のボタン。{}", a.name, a.help).replace('\n', "\n    /// ");
        format!("    /// {about}\n    /// 押されたかは `cx.pressed(&p.{0})` で聞く\n    pub {0}: volund::Button,\n", member(&a.id))
    });
    let made = project.actions.iter().enumerate().map(|(i, a)| format!("                {}: volund::Button::new({i}, {}),\n", member(&a.id), given.len() + i));

    let Project { id, name, version, summary, maker_name, maker_url, maker_code, mono, stereo, sidechain, notes, instrument, live_bypass, replay, .. } = project;
    let features: Vec<String> = clap_features(project).into_iter().map(|name| format!("c{name:?}")).collect();
    let vst3: Vec<String> = lock.id("vst3").as_bytes().chunks(2).map(|two| format!("0x{}", String::from_utf8_lossy(two))).collect();
    let unused = if own.is_empty() { "            let _ = visit;\n" } else { "" };
    format!(
        "// {toml} と {record} から volund が作った。人は直さない

{enums}/// つまみの値
#[allow(non_snake_case)]
pub struct Params {{
{fields}}}

const _: () = {{
    use volund::glue::{{Curve, Knobs, ParamInfo, PluginInfo, Seat, fingerprint}};

{guard}{indexes}    impl Knobs for Params {{
        const INFO: &'static PluginInfo = &PluginInfo {{
            id: c{id:?},
            name: c{name:?},
            version: c{version:?},
            summary: c{summary:?},
            vendor: c{maker_name:?},
            url: c{maker_url:?},
            au_type: c{au_type:?},
            au_subtype: c{au_subtype:?},
            au_maker: c{maker_code:?},
            features: &[{features}],
            vst3_features: {vst3_features:?},
            vst3_id: [{vst3}],
            params: &[
{params}            ],
            readouts: &[
{readouts}            ],
            actions: &[
{actions}            ],
            pages: &[
{pages}            ],
            auto_pages: {auto_pages},
            mono: {mono},
            stereo: {stereo},
            sidechain: {sidechain},
            notes: {notes},
            instrument: {instrument},
            live_bypass: {live_bypass},
            replay: {replay},
        }};
        fn new() -> Self {{
            Params {{
{news}            }}
        }}
        fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>)) {{
{seats}{unused}        }}
    }}
}};
",
        toml = project::FILE,
        record = lock::FILE,
        enums = choices(&steps),
        fields = all(&field) + &more.chain(buttons).collect::<String>(),
        guard = guard(project),
        indexes = choices(&index),
        au_type = lock.id("au_type"),
        au_subtype = lock.id("au_subtype"),
        features = features.join(", "),
        vst3_features = vst3_features(project),
        vst3 = vst3.join(", "),
        pages = pages.collect::<String>(),
        auto_pages = project.auto_pages,
        news = all(&|p| format!("                {}: volund::{}::new({}),\n", member(&p.id), kind(p), slot(p).unwrap_or_default())) + &makes.chain(made).collect::<String>(),
        seats = all(&|p| format!("            visit(self.{}.seat());\n", member(&p.id))),
    )
}
