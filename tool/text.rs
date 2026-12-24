//! 表示の言葉

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn speak_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}
pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}
pub fn pick<'a>(ja: &'a str, en: &'a str) -> &'a str {
    if is_english() { en } else { ja }
}

/// 選ばれている言葉のほうを組み立てる。前が日本語、後ろが英語で、どちらにも同じ値を入れる
macro_rules! say {
    ($ja:literal, $en:literal $(, $($value:tt)*)?) => {
        if $crate::text::is_english() { format!($en $(, $($value)*)?) } else { format!($ja $(, $($value)*)?) }
    };
}
pub(crate) use say;

/// 3 桁ごとに区切った整数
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

/// 目に見える文字か。空白も数える
pub fn is_visible(c: char) -> bool {
    matches!(c, '\'' | '"' | '\\') || format!("a{c}").escape_debug().nth(1) == Some(c)
}

/// 全角の英数字・記号・空白を、半角にする
pub fn half(text: &str) -> String {
    let one = |c| match c {
        '！'..='～' => char::from_u32(u32::from(c) - 0xfee0).unwrap_or(c),
        '　' => ' ',
        '−' => '-',
        _ => c,
    };
    text.chars().map(one).collect()
}

/// 綴りが近いもの。なければ None
pub fn nearest<'a>(word: &str, known: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let word: Vec<char> = word.chars().collect();
    let alike = |other: &str| {
        let other: Vec<char> = other.chars().collect();
        200 * common(&word, &other) / (word.len() + other.len()).max(1) // 同じ順番で重なる文字の割合（%）
    };
    known.into_iter().map(|other| (alike(other), other)).filter(|found| found.0 >= 60).max_by_key(|found| found.0).map(|found| found.1)
}

/// 同じ順番で重なる文字の数の、いちばん多いもの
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
