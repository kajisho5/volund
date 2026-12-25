//! Turns the ids and texts of volund.toml into Rust names

/// The names the language uses, and the ones it keeps free for the future
const KEYWORDS: &str = "Self abstract as async await become box break const continue crate do dyn else enum extern false final fn for \
    gen if impl in let loop macro match mod move mut override priv pub ref return self static struct super trait true try type typeof \
    unsafe unsized use virtual where while yield";

/// The names that product code always uses. A step type with one of these names would hide them
pub const TAKEN: [&str; 13] =
    ["Params", "Effect", "Block", "Buffer", "Context", "Setup", "Job", "Default", "Option", "Result", "String", "Vec", "Box"];

pub fn is_usable(name: &str) -> bool {
    !KEYWORDS.split_whitespace().any(|word| word == name)
}

pub fn member(id: &str) -> String {
    id.replace('.', "_")
}

/// The name of the type for a knob with steps. filter.type → FilterType
pub fn type_name(id: &str) -> String {
    joined(id.split(['.', '_']))
}

/// Joins the words with a capital at the start of each, as in SoftClip. Puts _ between two digits (to tell 1/4 from 14)
fn joined<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for word in words {
        let mut rest = word.chars();
        let Some(first) = rest.next() else { continue };
        if out.ends_with(char::is_numeric) && first.is_numeric() {
            out.push('_');
        }
        out.extend(first.to_uppercase());
        out += rest.as_str();
    }
    out
}

/// Turns the name of a step into a Rust name. Soft Clip → SoftClip, 1/4 → _1_4, -6 dB → Minus6DB, C# → CSharp
pub fn step_name(text: &str, index: usize) -> String {
    let all: Vec<char> = text.chars().collect();
    let mut words = String::new();
    for (i, &c) in all.iter().enumerate() {
        let between = i > 0 && is_letter(all[i - 1]) && all.get(i + 1).is_some_and(|&next| is_letter(next));
        match c {
            '+' => words += "Plus",
            '-' | '−' if !between => words += "Minus", // a "hyphen", as in A-B, is not a sign
            '#' | '♯' => words += "Sharp",
            '♭' => words += "Flat",
            '∞' => words += "Infinity",
            _ => words.push(if is_letter(c) { c } else { ' ' }),
        }
    }
    let name = joined(words.split(' '));
    match name.chars().next() {
        None => format!("Step{index}"),
        Some(first) if first.is_alphabetic() => name,
        Some(_) => format!("_{name}"),
    }
}

/// Is it a character for a Rust name? Only the range that every version of rustc accepts. Everything else is treated like a space
fn is_letter(c: char) -> bool {
    let known = matches!(c, '0'..='z' | 'À'..='ž' | 'Ά'..='ӿ' | '々' | 'ぁ'..='ヺ' | 'ー' | '一'..='龥' | '가'..='힣');
    known && (c.is_alphabetic() || c.is_ascii_digit())
}
