//! Math functions (sin, exp, pow and so on). The answers are bit-identical on every OS and CPU.
//!
//! In those of the OS, the last digit of the answer differs by OS, its version and the kind of CPU. With them, even the same product
//! would make a song from Windows sound a little different on a Mac. Those here use only addition, subtraction, multiplication, division and square roots.
//! The answers of these five are fixed on every CPU.
//!
//! In a product, simply write `x.sin()` and it ends up here (`names.rs`).
//!
//! | | Answer |
//! | --- | --- |
//! | f32 | The value closest to the mathematical answer |
//! | f64 | Mostly the closest value. Rarely, the one next to it |

#![allow(clippy::neg_cmp_op_on_partial_ord)] // written as !(a < b), so that NaN goes the same way as the values at the edge

mod atan;
mod exp;
mod log;
pub(crate) mod names;
mod other;
mod pair;
mod single;
mod trig;

pub(crate) use names::choose;
#[cfg(test)]
pub(crate) use names::hold;
use pair::Pair;

/// How to multiply and add. On a CPU with an instruction that does it at once, using that is faster. Either way, the functions give the same answers
trait Way {
    const HAS_INSTRUCTION: bool;
    /// a * b + c. What is left over on the way differs, so only the f32 functions use it. There is only one closest f32, so the answer does not change
    fn add(a: f64, b: f64, c: f64) -> f64;
    /// a * b and what is left over. Exactly the same either way
    fn product(a: f64, b: f64) -> Pair;
    /// a - b * few, rounded once. few has at most 26 (binary) digits, and b * few is close to a (from half of it to twice).
    /// Even when computed in parts, nothing but the last subtraction has an error, so it is exactly the same either way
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

/// a * b + c with the instruction that rounds once. With a.mul_add(b, c) on x86, a build without optimization calls a function named fma,
/// which comes back here from names.rs and never ends
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn fuse(a: f64, b: f64, c: f64) -> f64 {
    use std::arch::x86_64::{_mm_cvtsd_f64, _mm_fmadd_sd, _mm_set_sd};
    // SAFETY: Fused is chosen only on a CPU that has this instruction (choose in names.rs)
    unsafe { _mm_cvtsd_f64(_mm_fmadd_sd(_mm_set_sd(a), _mm_set_sd(b), _mm_set_sd(c))) }
}
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn fuse_single(a: f32, b: f32, c: f32) -> f32 {
    use std::arch::x86_64::{_mm_cvtss_f32, _mm_fmadd_ss, _mm_set_ss};
    // SAFETY: the same as fuse
    unsafe { _mm_cvtss_f32(_mm_fmadd_ss(_mm_set_ss(a), _mm_set_ss(b), _mm_set_ss(c))) }
}
#[cfg(target_arch = "aarch64")] // always becomes one instruction
#[inline(always)]
fn fuse(a: f64, b: f64, c: f64) -> f64 {
    a.mul_add(b, c)
}
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn fuse_single(a: f32, b: f32, c: f32) -> f32 {
    a.mul_add(b, c)
}
