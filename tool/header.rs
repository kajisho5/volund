//! Makes build/core.h, for a product whose sound is written in another language (docs/spec.md 6.9).
//! The part that is the same for every product is tool/core.h, and src/foreign.rs has the same shapes in Rust

use crate::names::member;
use crate::project::{self, Param, Project};
use std::collections::BTreeSet;
use volund::glue::fingerprint;
use volund::glue::gauge::Reads;

const FIXED: &str = include_str!("core.h");
/// The DSP parts. It goes next to build/core.h, which includes it
pub const PARTS: &str = include_str!("library.h");

/// The words of C and C++, which cannot be the name of a member
const KEYWORDS: &str = "alignas alignof and and_eq asm auto bitand bitor bool break case catch char char8_t char16_t char32_t class compl concept const \
    consteval constexpr constinit const_cast continue co_await co_return co_yield decltype default delete do double dynamic_cast else enum explicit \
    export extern false float for friend goto if inline int long mutable namespace new noexcept not not_eq nullptr operator or or_eq private \
    protected public register reinterpret_cast requires restrict return short signed sizeof static static_assert static_cast struct switch template \
    this thread_local throw true try typedef typeid typename typeof typeof_unqual union unsigned using virtual void volatile wchar_t while xor xor_eq \
    linux unix errno";
/// Names that stdint.h, limits.h and the like already use. A knob "size" with a step "Max" would hit one
const MACROS: &str = "SIZE_MAX PTRDIFF_MAX PTRDIFF_MIN INT_MAX INT_MIN UINT_MAX CHAR_MAX CHAR_MIN CHAR_BIT SCHAR_MAX SCHAR_MIN UCHAR_MAX SHRT_MAX SHRT_MIN \
    USHRT_MAX LONG_MAX LONG_MIN ULONG_MAX LLONG_MAX LLONG_MIN ULLONG_MAX RAND_MAX WCHAR_MAX WCHAR_MIN WINT_MAX WINT_MIN FLT_MAX FLT_MIN DBL_MAX DBL_MIN \
    LDBL_MAX LDBL_MIN FP_NAN FP_ZERO FP_INFINITE FP_NORMAL FP_SUBNORMAL";

/// Names that have not been used yet
struct Names(BTreeSet<String>);
impl Names {
    fn new(taken: &str) -> Self {
        Names(taken.split_whitespace().map(str::to_string).collect())
    }
    /// If it is taken, `end` goes after it, as often as it takes
    fn add(&mut self, name: String, end: &str) -> String {
        let mut name = name;
        while self.0.contains(&name) {
            name += end;
        }
        self.0.insert(name.clone());
        name
    }
}

/// Soft Clip → SOFT_CLIP, -6 dB → MINUS_6_DB, C# → C_SHARP. Empty if there is no letter or digit of ASCII
fn words(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '+' => out += " plus ",
            '-' | '−' if out.trim_end().is_empty() => out += " minus ",
            '#' | '♯' => out += " sharp ",
            '♭' => out += " flat ",
            '∞' => out += " infinity ",
            _ => out.push(if c.is_ascii_alphanumeric() { c } else { ' ' }),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join("_").to_ascii_uppercase()
}

/// Text that cannot end the comment it is in
fn comment(text: &str) -> String {
    text.replace("*/", "* /").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The names of the steps, and what they are worth
fn steps(p: &Param, names: &mut Names) -> String {
    let front = member(&p.id).to_ascii_uppercase();
    let one = |(i, step): (usize, &String)| {
        let word = Some(words(step)).filter(|word| !word.is_empty()).unwrap_or_else(|| i.to_string());
        let name = names.add(format!("{front}_{word}"), &format!("_{i}"));
        format!("    {name} = {i}, /* {} */\n", comment(step))
    };
    format!("/* The steps of {} */\nenum {{\n{}}};\n", comment(&p.name), p.steps.iter().enumerate().map(one).collect::<String>())
}

pub fn header(project: &Project) -> String {
    let (mut names, mut members) = (Names::new(MACROS), Names::new(KEYWORDS));
    let own: Vec<&Param> = project.params.iter().filter(|p| !p.frame).collect();
    let short = |n: f64| format!("{n:?}").trim_end_matches(".0").to_string();
    let mut product = String::new();
    for p in own.iter().filter(|p| !p.steps.is_empty()) {
        product += &steps(p, &mut names);
    }

    if !project.saved.is_empty() {
        product += "/* How many numbers are saved */\nenum {\n";
        for saved in &project.saved {
            product += &format!("    {} = {},\n", names.add(format!("{}_COUNT", member(&saved.id).to_ascii_uppercase()), "_"), saved.count);
        }
        product += "};\n";
    }

    product += "/* The knobs, and what is saved */\ntypedef struct core_params {\n";
    for p in &own {
        let span = if p.steps.is_empty() { format!(" ({} to {}{}{})", short(p.min), short(p.max), if p.unit.is_empty() { "" } else { " " }, p.unit) } else { String::new() };
        product += &format!("    volund_knob {}; /* {} */\n", members.add(member(&p.id), "_"), comment(&format!("{}{span}: {}", p.name, p.help)));
    }
    for saved in &project.saved {
        product += &format!("    volund_saved {}; /* {} number{} */\n", members.add(member(&saved.id), "_"), saved.count, if saved.count == 1 { "" } else { "s" });
    }
    if own.is_empty() && project.saved.is_empty() {
        product += "    char none; /* there are none, and a struct cannot be empty in C */\n";
    }
    product += "} core_params;\n";

    let given: Vec<_> = project.readouts.iter().filter(|r| r.is_given()).collect();
    if !given.is_empty() {
        product += "/* For volund_show() */\nenum {\n";
        for (i, r) in given.iter().enumerate() {
            let number = if r.look.reads == Reads::Drop { i | 256 } else { i }; // of these, the largest within a cell stays (src/foreign.rs)
            let name = names.add(format!("SHOW_{}", member(&r.id).to_ascii_uppercase()), "_");
            product += &format!("    {name} = {number}, /* {} */\n", comment(&r.name));
        }
        product += "};\n";
    }
    for (kind, ports) in [("output", &project.outputs), ("input", &project.inputs)] {
        if ports.is_empty() {
            continue;
        }
        product += &format!("/* For volund_{kind}_{}() */\nenum {{\n", if kind == "output" { "to" } else { "from" });
        for (i, port) in ports.iter().enumerate() {
            let name = names.add(format!("{}_{}", kind.to_ascii_uppercase(), member(&port.id).to_ascii_uppercase()), "_");
            product += &format!("    {name} = {i}, /* {} */\n", comment(&port.name));
        }
        product += "};\n";
    }
    if !project.actions.is_empty() {
        product += "/* For volund_pressed() and volund_progress() */\nenum {\n";
        for (i, a) in project.actions.iter().enumerate() {
            let name = names.add(format!("BUTTON_{}", member(&a.id).to_ascii_uppercase()), "_");
            product += &format!("    {name} = {i}, /* {} */\n", comment(&format!("{}: {}", a.name, a.help)));
        }
        product += "};\n";
    }
    FIXED.replace("@NOTE@", &format!("Made by volund from {}. Do not edit it", project::FILE)).replace("@PRODUCT@\n", &product).replace("@PARTS@", &format!("{:016x}", fingerprint(PARTS.as_bytes())))
}

/// The number of the header, which goes into it and into build/volund.rs
pub fn number(header: &str) -> u64 {
    fingerprint(header.as_bytes())
}
pub fn finished(header: &str) -> String {
    header.replace("@HEADER@", &format!("{:#018x}", number(header)))
}
