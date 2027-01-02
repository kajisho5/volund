//! Makes build/volund.rs, the code that volund::params!() of the product takes in. Its form follows src/glue.rs

use crate::header;
use crate::lock::{self, Lock};
use crate::names::{member, step_name, type_name};
use crate::project::{Band, Curve, Q, SHAPES, self, Action, Param, Place, Port, Project, Put, Readout};
use volund::glue::fingerprint;
use volund::glue::gauge::{self, Reads};
use volund::glue::look::{self, Look};

/// The VST3 category closest to a CLAP feature. Without one, it is only "Fx"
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
    let kind = if project.instrument { "instrument" } else if project.silent { "note-effect" } else { "audio-effect" };
    let layouts = layouts.filter(|_| !project.silent);
    unique([kind].into_iter().chain(project.features.iter().map(String::as_str)).chain(layouts))
}

fn vst3_features(project: &Project) -> String {
    // if there is only one of them, VST3 also names it in the category
    let only = match (project.mono, project.stereo) {
        (true, false) => Some("Mono"),
        (false, true) => Some("Stereo"),
        _ => None,
    };
    // VST3 has no category for products that only have notes. Hosts hand notes to instruments, so they go there
    unique([if project.instrument || project.silent { "Instrument" } else { "Fx" }].into_iter().chain(project.features.iter().filter_map(|name| vst3_feature(name))).chain(only)).join("|")
}

/// What the steps are called in the code
pub fn step_names(p: &Param) -> Vec<String> {
    p.steps.iter().enumerate().map(|(i, step)| step_name(step, i)).collect()
}

/// The enum of a knob with steps
fn steps(p: &Param) -> String {
    let steps = step_names(p).into_iter().zip(&p.steps).map(|(name, text)| format!("    /// {text}\n    {name},\n"));
    let (text, name) = (&p.name, type_name(&p.id));
    format!(
        "/// The steps of {text}\n#[allow(non_camel_case_types)]\n#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub enum {name} {{\n{}}}\n\n",
        steps.collect::<String>()
    )
}

fn index(p: &Param) -> String {
    let names = step_names(p);
    let (last, rest) = names.split_last().expect("there are at least 2 steps");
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

/// The type of the value of a knob
fn kind(p: &Param) -> &'static str {
    match p.unit.as_str() {
        _ if !p.steps.is_empty() => "Choice",
        "dB" => "Level",
        _ => "Range",
    }
}

/// The declaration of a knob, and the description that appears when you point at its name in an IDE
fn field(p: &Param) -> String {
    let Param { name, help, min, max, unit, .. } = p;
    let short = |n: &f64| format!("{n:?}").trim_end_matches(".0").to_string(); // 20000, 0.5, 3.4e38
    let span = format!(" ({} to {}{}{unit})", short(min), short(max), if unit.is_empty() { "" } else { " " });
    let span = if p.steps.is_empty() { span } else { String::new() };
    let about = format!("{name}{span}: {help}").replace('\n', "\n    /// ");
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
    // the standard movement is already in the window
    let look = look.as_ref().filter(|look| *look != "gather").and_then(|name| {
        let kind = match look::find(name)? {
            Look::Gait(_) => "Gait",
            Look::Dial(_) => "Dial",
            Look::Latch(_) => "Latch",
        };
        Some(format!("volund::glue::knob(&volund::glue::look::Look::{kind}(volund::glue::look::{}))", name.to_uppercase()))
    });
    let look = look.unwrap_or("None".into());
    format!(
        "                ParamInfo {{ n: {n}, id: {id:?}, name: {name:?}, help: {help:?}, unit: {unit:?}, min: {min:?}, max: {max:?}, \
         default: {default:?}, k: {k:?}, smooth_ms: {smooth:?}, curve: Curve::{curve}, automate: {automate}, restart: {restart}, \
         min_label: {min_label:?}, max_label: {max_label:?}, steps: &{steps:?}, slot: {slot:?}, look: {look} }},\n"
    )
}

/// The description of one measured value. `slot` is its place among those the product hands over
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
         look: volund::glue::meter(&volund::glue::gauge::{place}) }},\n"
    )
}

/// The description of one button in the window. `slot` is the place of its progress among what the product hands over
fn button(a: &Action, slot: usize) -> String {
    let Action { id, name, help, look, hold } = a;
    let (look, feel) = (look.name.to_uppercase(), if *hold { "Hold" } else { "Press" });
    format!("                volund::glue::ActionInfo {{ id: {id:?}, name: {name:?}, help: {help:?}, slot: {slot}, look: volund::glue::button(&volund::glue::beat::{look}), feel: volund::glue::Feel::{feel} }},\n")
}

/// The descriptions of the outputs or the side-chains after the first one
fn ports(list: &[Port]) -> String {
    let all: Vec<_> = list.iter().map(|port| format!("volund::glue::PortInfo {{ id: {:?}, name: {:?} }}", port.id, port.name)).collect();
    all.join(", ")
}

/// The code that makes a curve
fn made(curve: &Curve, wide: f32) -> String {
    const HOME: &str = "volund::glue::curve";
    match curve {
        Curve::Eq(bands) => {
            let bands = bands.iter().map(|Band { shape, hz, gain, q }| {
                let bend = SHAPES.iter().find(|known| known.0 == *shape).map_or("Bell", |known| known.1);
                let q = match q {
                    Q::Fixed(q) => format!("Fixed({:?})", *q as f32),
                    Q::Knob(i) => format!("Knob({i})"),
                };
                format!("{HOME}::Band {{ bend: {HOME}::Bend::{bend}, hz: {hz}, gain: {gain:?}, q: {HOME}::Width::{q} }}")
            });
            format!("{HOME}::eq(knobs, &[{}], {wide:?})", bands.collect::<Vec<_>>().join(", "))
        }
        Curve::Compressor { knee } => format!("{HOME}::compressor(knobs, {knee:?})"),
        Curve::Envelope([attack, decay, sustain, release]) => {
            format!("{HOME}::envelope(knobs, {HOME}::Stages {{ attack: {attack:?}, decay: {decay:?}, sustain: {sustain:?}, release: {release:?} }}, {wide:?})")
        }
        Curve::Keyboard => format!("{HOME}::keyboard({wide:?})"),
        Curve::Compare => format!("{HOME}::compare()"),
        Curve::File(i) => format!("volund::glue::file::file({i}, {wide:?})"),
    }
}

/// Where one part of the window goes
fn put(place: &Place, number: &dyn Fn(&str) -> i64) -> String {
    let Place { what, at: (x, y), scale, width, page } = place;
    let what = match what {
        Put::Param(id) => format!("Param({})", number(id)),
        Put::Readout(i) => format!("Readout({i})"),
        Put::Action(i) => format!("Action({i})"),
        Put::Title => "Title".into(),
        Put::Sounds => "Sounds".into(),
        Put::Pages => "Pages".into(),
        Put::Own { path, params, readout } => {
            let params: Vec<_> = params.iter().map(|id| number(id)).collect();
            format!("Own(volund::glue::OwnInfo {{ name: {path:?}, make: crate::{path}, params: &{params:?}, readout: {readout:?} }})")
        }
        Put::Curve { curve, params, readout } => {
            let params: Vec<_> = params.iter().map(|id| number(id)).collect();
            let wide = curve.widths().map_or(0.0, |widths| width.map_or(widths.0, |width| width as f32));
            format!("Own(volund::glue::OwnInfo {{ name: \"volund.{}\", make: |{}| {}, params: &{params:?}, readout: {readout:?} }})", curve.name(), if params.is_empty() { "_" } else { "knobs" }, made(curve, wide))
        }
    };
    format!("                volund::glue::PlaceInfo {{ what: volund::glue::What::{what}, at: ({x:?}, {y:?}), scale: {scale:?}, width: {width:?}, page: {page:?} }},\n")
}

/// If you change only the settings and build directly with cargo or from an IDE, it would run with the old knobs. This makes the compilation stop there
fn guard(project: &Project) -> String {
    format!(
        "    const _: () = assert!(
        fingerprint(include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{0}\"))) == {1:#x},
        \"{0} has changed: run volund forge to make build/volund.rs again\"
    );

",
        project::FILE,
        fingerprint(&project.data)
    )
}

/// Joins the product to the functions of the other language (src/foreign.rs)
fn foreign(project: &Project, own: &[&Param]) -> String {
    if !project.foreign {
        return String::new();
    }
    let knobs: Vec<_> = own.iter().map(|p| format!("Wire::wire(&self.{})", member(&p.id))).collect();
    let saved: Vec<_> = project.saved.iter().map(|saved| format!("self.{}.wire()", member(&saved.id))).collect();
    let saved = if saved.is_empty() {
        String::new()
    } else {
        format!("        fn wire_saved(&self, to: &mut [volund::glue::foreign::WiredSaved]) {{\n            to.copy_from_slice(&[{}]);\n        }}\n", saved.join(", "))
    };
    format!(
        "
    use volund::glue::foreign::{{Table, Wire, Wired, WiredKnob}};
    unsafe extern \"C\" {{
        fn volund_core_entry() -> *const Table;
    }}
    // SAFETY: the number in the table says whether it was compiled with the build/core.h made together with this file
    unsafe impl Wired for Params {{
        const HEADER: u64 = {:#018x};
        fn table() -> *const Table {{
            // SAFETY: written with the declaration in build/core.h
            unsafe {{ volund_core_entry() }}
        }}
        fn wire(&self, to: &mut [WiredKnob]) {{
            let knobs: [WiredKnob; {}] = [{}];
            knobs.into_iter().zip(to).for_each(|(knob, to)| *to = knob);
        }}
{saved}    }}
",
        header::number(&header::header(project)),
        knobs.len(),
        knobs.join(", ")
    )
}

pub fn code(project: &Project, lock: &Lock) -> String {
    let own: Vec<&Param> = project.params.iter().filter(|p| !p.frame).collect();
    let number = |id: &str| lock.numbers.get(id).copied().unwrap_or_default();
    let slot = |p: &Param| own.iter().position(|one| one.id == p.id);
    let all = |one: &dyn Fn(&Param) -> String| own.iter().map(|p| one(p)).collect::<String>();
    let choices = |one: &dyn Fn(&Param) -> String| own.iter().filter(|p| !p.steps.is_empty()).map(|p| one(p)).collect::<String>();

    // the host sees them in the order of their numbers. Reordering volund.toml moves nothing inside the host
    let mut params: Vec<&Param> = project.params.iter().collect();
    params.sort_by_key(|p| number(&p.id));
    let params: String = params.into_iter().map(|p| info(p, number(&p.id), slot(p))).collect();
    let pages = project.pages.iter().map(|page| {
        let numbers: Vec<_> = page.params.iter().map(|id| number(id)).collect();
        format!("                volund::glue::PageInfo {{ name: {:?}, params: &{numbers:?} }},\n", page.name)
    });

    // what the product hands over goes into Params
    let given: Vec<&Readout> = project.readouts.iter().filter(|r| r.is_given()).collect();
    let place = |r: &Readout| given.iter().position(|one| one.id == r.id).unwrap_or_default();
    let readouts: String = project.readouts.iter().map(|r| measured(r, place(r))).collect();
    let more = given.iter().map(|r| format!("    /// {}: a value shown in the window. Give it with `b.show(&p.{1}, x)`\n    pub {1}: volund::Readout,\n", r.name, member(&r.id)));
    let makes = given.iter().map(|r| format!("                {}: volund::Readout::new({}, {}),\n", member(&r.id), place(r), r.look.reads == Reads::Drop));

    // the progress comes after the measured values
    let actions: String = project.actions.iter().enumerate().map(|(i, a)| button(a, given.len() + i)).collect();
    let buttons = project.actions.iter().map(|a| {
        let about = format!("{}: a button in the window. {}", a.name, a.help).replace('\n', "\n    /// ");
        format!("    /// {about}\n    /// Ask whether it was pressed with `cx.pressed(&p.{0})`\n    pub {0}: volund::Button,\n", member(&a.id))
    });
    let made = project.actions.iter().enumerate().map(|(i, a)| format!("                {}: volund::Button::new({i}, {}),\n", member(&a.id), given.len() + i));

    let saved: String = project.saved.iter().map(|s| format!("                volund::glue::SavedInfo {{ id: {:?}, count: {}, default: {:?}, preset: {} }},\n", s.id, s.count, s.default, s.preset)).collect();
    let numbers = project.saved.iter().map(|s| {
        format!("    /// Numbers saved with the product. Read them with `p.{0}.now()`, change them with `cx.keep(&p.{0}, &x)`\n    pub {0}: volund::Saved<{1}>,\n", member(&s.id), s.count)
    });
    let shelves = project.saved.iter().enumerate().map(|(i, s)| format!("                {}: volund::Saved::new({i}, {:?}),\n", member(&s.id), s.default));
    let held: String = project.saved.iter().map(|s| format!("            visit(self.{}.held());\n", member(&s.id))).collect();
    let held = if held.is_empty() { held } else { format!("        fn saved(&mut self, visit: &mut dyn FnMut(&mut volund::glue::Held)) {{\n{held}        }}\n") };

    let files: String = project.files.iter().map(|f| format!("                volund::glue::FileInfo {{ id: {:?}, name: {:?}, max_mb: {} }},\n", f.id, f.name, f.max_mb)).collect();
    let papers = project.files.iter().map(|f| {
        format!("    /// The file {}, which the user chooses. Read it with `p.{1}.now()`\n    pub {1}: volund::File,\n", f.name, member(&f.id))
    });
    let blank = project.files.iter().map(|f| format!("                {}: volund::File::empty(),\n", member(&f.id)));
    let handed: String = project.files.iter().map(|f| format!("            visit(&mut self.{});\n", member(&f.id))).collect();
    let handed = if handed.is_empty() { handed } else { format!("        fn files(&mut self, visit: &mut dyn FnMut(&mut volund::File)) {{\n{handed}        }}\n") };

    let outs = project.outputs.iter().map(|port| {
        format!("    /// The output {}. Give it sound with `b.add_to(&p.{1}, i, [l, r])`\n    pub {1}: volund::Output,\n", port.name, member(&port.id))
    });
    let keys = project.sidechains.iter().map(|port| {
        format!("    /// The side-chain {}. Read it with `b.key_both(&p.{1}, i)`\n    pub {1}: volund::Sidechain,\n", port.name, member(&port.id))
    });
    let doors = [("Output", &project.outputs), ("Sidechain", &project.sidechains)].into_iter();
    let doors = doors.flat_map(|(kind, list)| list.iter().enumerate().map(move |(i, port)| format!("                {}: volund::{kind}::new({i}),\n", member(&port.id))));

    let sounds = project.presets.iter().map(|sound| {
        let values: Vec<_> = sound.values.iter().map(|(id, value)| (number(id), value)).collect();
        let saved: String = sound.saved.iter().map(|(i, numbers)| format!("({i}, &{numbers:?}), ")).collect();
        format!("                volund::glue::SoundInfo {{ name: {:?}, values: &{values:?}, saved: &[{saved}] }},\n", sound.name)
    });
    let sounds: String = sounds.collect();

    let hidden: Vec<_> = project.hidden.iter().map(|id| number(id)).collect();
    let places: String = project.places.iter().map(|one| put(one, &number)).collect();
    // Without a window, the parts of the product do not go into it either
    let places = if places.is_empty() { "&[]".into() } else { format!("if volund::glue::WINDOW {{ &[\n{places}            ] }} else {{ &[] }}") };

    let Project { id, name, version, summary, maker_name, maker_url, maker_code, mono, stereo, sidechain, notes, mpe, pedals, sends, instrument, silent, live_bypass, replay, size, zoom, dark, .. } = project;
    let features: Vec<String> = clap_features(project).into_iter().map(|name| format!("c{name:?}")).collect();
    let vst3: Vec<String> = lock.id("vst3").as_bytes().chunks(2).map(|two| format!("0x{}", String::from_utf8_lossy(two))).collect();
    let unused = if own.is_empty() { "            let _ = visit;\n" } else { "" };
    format!(
        "// Made by volund from {toml} and {record}. Do not edit it

{enums}/// The values of the knobs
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
            saved: &[
{saved}            ],
            files: &[
{files}            ],
            pages: &[
{pages}            ],
            sounds: &[
{sounds}            ],
            auto_pages: {auto_pages},
            mono: {mono},
            stereo: {stereo},
            sidechain: {sidechain},
            sidechains: &[{sidechains}],
            outputs: &[{outputs}],
            notes: {notes},
            mpe: {mpe},
            pedals: {pedals},
            sends: {sends},
            instrument: {no_input},
            silent: {silent},
            live_bypass: {live_bypass},
            replay: {replay},
            ui: volund::glue::UiInfo {{ size: {size:?}, zoom: ({low:?}, {high:?}), dark: {dark:?}, hidden: &{hidden:?}, places: {places} }},
        }};
        fn new() -> Self {{
            Params {{
{news}            }}
        }}
        fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>)) {{
{seats}{unused}        }}
{held}{handed}    }}
{foreign}}};
",
        no_input = *instrument || *silent,
        low = zoom.0 / 100.0,
        high = zoom.1 / 100.0,
        toml = project::FILE,
        record = lock::FILE,
        enums = choices(&steps),
        fields = all(&field) + &more.chain(buttons).chain(numbers).chain(papers).chain(outs).chain(keys).collect::<String>(),
        guard = guard(project),
        indexes = choices(&index),
        au_type = lock.id("au_type"),
        au_subtype = lock.id("au_subtype"),
        features = features.join(", "),
        vst3_features = vst3_features(project),
        vst3 = vst3.join(", "),
        pages = pages.collect::<String>(),
        auto_pages = project.auto_pages,
        news = all(&|p| format!("                {}: volund::{}::new({}),\n", member(&p.id), kind(p), slot(p).unwrap_or_default())) + &makes.chain(made).chain(shelves).chain(blank).chain(doors).collect::<String>(),
        foreign = foreign(project, &own),
        sidechains = ports(&project.sidechains),
        outputs = ports(&project.outputs),
        seats = all(&|p| format!("            visit(self.{}.seat());\n", member(&p.id))),
    )
}
