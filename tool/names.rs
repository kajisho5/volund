//! volund.toml の id と文字を、Rust の名前にする

/// 言語が使う名前と、将来のために空けてある名前
const KEYWORDS: &str = "Self abstract as async await become box break const continue crate do dyn else enum extern false final fn for \
    gen if impl in let loop macro match mod move mut override priv pub ref return self static struct super trait true try type typeof \
    unsafe unsized use virtual where while yield";

/// 製品のコードが必ず使う名前。段階の型に付けると、そちらが隠れてしまう
pub const TAKEN: [&str; 12] =
    ["Params", "Effect", "Block", "Buffer", "Context", "Setup", "Default", "Option", "Result", "String", "Vec", "Box"];

pub fn is_usable(name: &str) -> bool {
    !KEYWORDS.split_whitespace().any(|word| word == name)
}

pub fn member(id: &str) -> String {
    id.replace('.', "_")
}

/// 段階のあるつまみの、型の名前。filter.type → FilterType
pub fn type_name(id: &str) -> String {
    joined(id.split(['.', '_']))
}

/// SoftClip のように、頭を大文字にしてつなぐ。数字どうしの間には _ を入れる（1/4 と 14 を分けるため）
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

/// 段階の名前を、Rust の名前にする。Soft Clip → SoftClip、1/4 → _1_4、-6 dB → Minus6DB、C# → CSharp
pub fn step_name(text: &str, index: usize) -> String {
    let all: Vec<char> = text.chars().collect();
    let mut words = String::new();
    for (i, &c) in all.iter().enumerate() {
        let between = i > 0 && is_letter(all[i - 1]) && all.get(i + 1).is_some_and(|&next| is_letter(next));
        match c {
            '+' => words += "Plus",
            '-' | '−' if !between => words += "Minus", // A-B のような「つなぎ」は、符号ではない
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

/// Rust の名前に使う文字か。どのバージョンの rustc でも使える範囲だけにして、ほかは空白と同じに扱う
fn is_letter(c: char) -> bool {
    let known = matches!(c, '0'..='z' | 'À'..='ž' | 'Ά'..='ӿ' | '々' | 'ぁ'..='ヺ' | 'ー' | '一'..='龥' | '가'..='힣');
    known && (c.is_alphabetic() || c.is_ascii_digit())
}
