//! The language of the messages

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(true); // English unless something is written

pub fn speak_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}
pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}
pub fn pick<'a>(ja: &'a str, en: &'a str) -> &'a str {
    if is_english() { en } else { ja }
}

/// Builds the text in the chosen language. The first is Japanese, the second English, and both get the same values
macro_rules! say {
    ($ja:literal, $en:literal $(, $($value:tt)*)?) => {
        if $crate::text::is_english() { format!($en $(, $($value)*)?) } else { format!($ja $(, $($value)*)?) }
    };
}
pub(crate) use say;

/// An integer with a separator every 3 digits
pub fn count(n: f64) -> String {
    let digits = format!("{:.0}", n.abs());
    let mut out = String::from(if n < 0.0 { "-" } else { "" });
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Is it a visible character? Spaces count too
pub fn is_visible(c: char) -> bool {
    matches!(c, '\'' | '"' | '\\') || format!("a{c}").escape_debug().nth(1) == Some(c)
}

/// Turns full-width letters, digits, symbols and spaces into half-width ones
pub fn half(text: &str) -> String {
    let one = |c| match c {
        '！'..='～' => char::from_u32(u32::from(c) - 0xfee0).unwrap_or(c),
        '　' => ' ',
        '−' => '-',
        _ => c,
    };
    text.chars().map(one).collect()
}

/// The one with the closest spelling. None if there is none
pub fn nearest<'a>(word: &str, known: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let word: Vec<char> = word.chars().collect();
    let alike = |other: &str| {
        let other: Vec<char> = other.chars().collect();
        200 * common(&word, &other) / (word.len() + other.len()).max(1) // how many characters match in the same order (%)
    };
    known.into_iter().map(|other| (alike(other), other)).filter(|found| found.0 >= 60).max_by_key(|found| found.0).map(|found| found.1)
}

/// The largest number of characters that match in the same order
fn common(a: &[char], b: &[char]) -> usize {
    let mut row = vec![0; b.len() + 1];
    for x in a {
        let mut corner = 0;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = if x == y { corner + 1 } else { up.max(row[j]) };
            corner = up;
        }
    }
    row[b.len()]
}
