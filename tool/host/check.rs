//! 検査項目（docs/spec.md 15 章）の結果の形と、何度も使う比べ方

use super::bench::{Bench, Random, Setting, Sound, Take, decibels};
use super::plugin::Done;
use crate::text::say;
use crate::value::Value;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Passed,
    Failed,
    Skipped,
}
pub struct Verdict {
    pub state: State,
    pub title: String, // 何が悪いか。飛ばしたときは、その理由
    pub found: String,
    pub expected: String,
    pub why: String,      // 分かるときだけ
    pub measured: String, // 合格のときも残す、測った値
    pub more: Vec<(&'static str, Value)>, // その項目だけの答え
}
impl Verdict {
    fn new(state: State) -> Self {
        Verdict { state, title: String::new(), found: String::new(), expected: String::new(), why: String::new(), measured: String::new(), more: Vec::new() }
    }
}
pub fn passed(measured: impl Into<String>) -> Verdict {
    Verdict { measured: measured.into(), ..Verdict::new(State::Passed) }
}
pub fn failed(title: impl Into<String>, found: impl Into<String>, expected: impl Into<String>) -> Verdict {
    Verdict { title: title.into(), found: found.into(), expected: expected.into(), ..Verdict::new(State::Failed) }
}
pub fn skipped(reason: impl Into<String>) -> Verdict {
    Verdict { title: reason.into(), ..Verdict::new(State::Skipped) }
}
/// 音の計算の途中で止まった。`when` は、そのときの条件
pub fn stopped(why: &str, when: &str) -> Verdict {
    let mut found = if why.is_empty() { say!("process() がエラーを返した", "process() returned an error") } else { why.into() };
    if !when.is_empty() {
        found += &say!("（{when}）", " ({when})");
    }
    failed(say!("音の計算の途中で止まった", "The audio code stopped"), found, say!("最後まで計算する", "audio to the end"))
}

fn finite() -> String {
    say!("有限の値", "finite values")
}
pub fn not_finite(found: &str) -> Verdict {
    failed(say!("有限でない値を出した", "The output is not finite"), found, finite())
}

pub type Check = fn(&Bench) -> Done<Verdict>;
pub type Items = &'static [(&'static str, Check)];

// ---- 何度も使う比べ方 -------------------------------------------------------

#[derive(Clone, Copy, Default)]
pub struct Gap {
    pub level: f64, // 差の最大。片方だけ有限でなければ ∞
    pub at: usize,
}
pub fn difference(a: &Sound, b: &Sound) -> Gap {
    difference_in(a, b, 0..a.frames())
}
pub fn difference_in(a: &Sound, b: &Sound, part: Range<usize>) -> Gap {
    let mut worst = Gap::default();
    for (x, y) in a.channels.iter().zip(&b.channels) {
        for i in part.start..part.end.min(a.frames()) {
            let level = (f64::from(x[i]) - f64::from(y[i])).abs();
            if level.is_nan() {
                return Gap { level: f64::INFINITY, at: i };
            }
            if level > worst.level {
                worst = Gap { level, at: i };
            }
        }
    }
    worst
}

fn quiet_level(b: &Bench) -> f64 {
    b.limit(-120.0)
}
/// 差が −120 dBFS（か、ゆるめた基準）未満か
pub fn is_quiet(b: &Bench, gap: Gap) -> bool {
    gap.level < 10_f64.powf(quiet_level(b) / 20.0)
}
pub fn quiet_text(b: &Bench) -> String {
    say!("{} dBFS 未満", "below {} dBFS", quiet_level(b))
}
pub fn dbfs(level: f64) -> String {
    dbfs_to(level, 1)
}
pub fn dbfs_to(level: f64, digits: usize) -> String {
    if level.is_finite() { format!("{:.*} dBFS", digits, decibels(level)) } else { say!("有限でない値", "a value that is not finite") }
}
/// どの設定の、どこで違ったか
pub fn gap_text(b: &Bench, gap: Gap, place: &str) -> String {
    say!("差 {}（{}、{:.3} 秒の所）", "difference {} ({}, at {:.3} s)", dbfs(gap.level), place, b.seconds(gap.at))
}

/// ビット単位で同じなら None。違えば、差の大きさと、最初に違った所。基準をゆるめた項目では、差が小さければよい
pub fn first_change(b: &Bench, x: &Sound, y: &Sound) -> Option<Gap> {
    let place = |(x, y): (&Vec<f32>, &Vec<f32>)| x.iter().zip(y).position(|(x, y)| x.to_bits() != y.to_bits());
    let at = x.channels.iter().zip(&y.channels).filter_map(place).min()?;
    let gap = difference(x, y);
    if b.is_relaxed() && is_quiet(b, gap) { None } else { Some(Gap { at, ..gap }) }
}
pub fn identical_text(b: &Bench) -> String {
    if b.is_relaxed() { quiet_text(b) } else { say!("ビット単位で同じ", "bit-identical") }
}

/// `moves` なら、全部のつまみを動かす。初期設定では動かさず、乱数の設定では動かして使う
pub fn moving(b: &Bench, input: Sound, s: &Setting, moves: bool) -> Done<Take> {
    if !moves {
        return Ok(b.take(input));
    }
    let curves = b.moves(&mut Random::new(7), &s.values, input.frames())?;
    Ok(Take { curves, ..b.take_from(input, 1_000_003) }) // 曲の途中の、32 の倍数でない所から始める
}
