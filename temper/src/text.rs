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
