//! 計算の関数（sin・exp・pow など）。どの OS・CPU でも、1 ビットも違わない答えになる。
//!
//! OS にあるものは、OS と、そのバージョンと、CPU の種類で、答えの最後の桁が違う。それを使うと、同じ製品でも、
//! Windows で作った曲が Mac で少し違う音になる。ここにあるものは、足し算・引き算・掛け算・割り算・平方根だけで書いた。
//! その 5 つは、どの CPU でも答えが決まっている。
//!
//! 製品では、ふつうに `x.sin()` と書けば、ここにつながる（`names.rs`）。
//!
//! | | 答え |
//! | --- | --- |
//! | f32 | 数学の答えに、いちばん近い値 |
//! | f64 | ほとんどは、いちばん近い値。まれに、その隣 |

#![allow(clippy::neg_cmp_op_on_partial_ord)] // !(a < b) と書いて、NaN も、端の値と同じ道へ送る

mod atan;
mod exp;
mod log;
mod names;
mod other;
mod pair;
mod single;
mod trig;

pub(crate) use names::choose;
#[cfg(test)]
pub(crate) use names::hold;
use pair::Pair;

/// 掛けて足す計算の仕方。1 度にする命令のある CPU では、それを使うほうが速い。どちらでも、関数の答えは同じ
trait Way {
    const HAS_INSTRUCTION: bool;
    /// a * b + c。途中の端数が変わるので、f32 の関数だけが使う。いちばん近い f32 は 1 つしかないから、答えは変わらない
    fn add(a: f64, b: f64, c: f64) -> f64;
    /// a * b と、その端数。どちらの仕方でも、ちょうど同じになる
    fn product(a: f64, b: f64) -> Pair;
    /// a - b * few を、丸め 1 度で。few は 26 桁（2 進）までの数で、b * few は a に近いこと（半分から 2 倍まで）。
    /// 分けて計算しても、最後の引き算のほかには誤差が出ないので、どちらの仕方でも、ちょうど同じになる
    fn less(a: f64, b: f64, few: f64) -> f64;
}
#[cfg(target_arch = "x86_64")]
struct Apart;
#[cfg(target_arch = "x86_64")]
impl Way for Apart {
    const HAS_INSTRUCTION: bool = false;
    #[inline(always)]
    fn add(a: f64, b: f64, c: f64) -> f64 {
        a * b + c
    }
    #[inline(always)]
    fn product(a: f64, b: f64) -> Pair {
        pair::product(a, b)
    }
    #[inline(always)]
    fn less(a: f64, b: f64, few: f64) -> f64 {
        let head = pair::top(b);
        (a - head * few) - (b - head) * few
    }
}
struct Fused;
impl Way for Fused {
    const HAS_INSTRUCTION: bool = true;
    #[inline(always)]
    fn add(a: f64, b: f64, c: f64) -> f64 {
        fuse(a, b, c)
    }
    #[inline(always)]
    fn product(a: f64, b: f64) -> Pair {
        Pair::new(a * b, fuse(a, b, -(a * b)))
    }
    #[inline(always)]
    fn less(a: f64, b: f64, few: f64) -> f64 {
        fuse(b, -few, a)
    }
}

/// a * b + c を、丸め 1 度の命令で。x86 で a.mul_add(b, c) と書くと、最適化しないビルドでは fma という名前の関数を呼び、
/// それは names.rs からここへ戻ってきて、終わらない
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn fuse(a: f64, b: f64, c: f64) -> f64 {
    use std::arch::x86_64::{_mm_cvtsd_f64, _mm_fmadd_sd, _mm_set_sd};
    // SAFETY: Fused は、この命令のある CPU でだけ選ばれる（names.rs の choose）
    unsafe { _mm_cvtsd_f64(_mm_fmadd_sd(_mm_set_sd(a), _mm_set_sd(b), _mm_set_sd(c))) }
}
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn fuse_single(a: f32, b: f32, c: f32) -> f32 {
    use std::arch::x86_64::{_mm_cvtss_f32, _mm_fmadd_ss, _mm_set_ss};
    // SAFETY: fuse と同じ
    unsafe { _mm_cvtss_f32(_mm_fmadd_ss(_mm_set_ss(a), _mm_set_ss(b), _mm_set_ss(c))) }
}
#[cfg(target_arch = "aarch64")] // いつも 1 つの命令になる
#[inline(always)]
fn fuse(a: f64, b: f64, c: f64) -> f64 {
    a.mul_add(b, c)
}
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn fuse_single(a: f32, b: f32, c: f32) -> f32 {
    a.mul_add(b, c)
}
