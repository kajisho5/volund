//! The length of the hypotenuse, multiply and add, whole-number powers, rounding to whole numbers

use super::{Way, fuse};
use super::pair::{Pair, near};

/// √(x^2 + y^2)
pub(super) fn hypot<W: Way>(x: f64, y: f64) -> Pair {
    let (x, y) = (x.abs(), y.abs());
    if x == f64::INFINITY || y == f64::INFINITY {
        return Pair::exact(f64::INFINITY);
    }
    let (long, short) = if x < y { (y, x) } else { (x, y) };
    if !(short > long * (1.0 / 36_028_797_018_963_968.0)) {
        return Pair::exact(long + short); // when the short one is at most 2^-55 times the long one, it does not show in the answer. NaN comes here too
    }
    // Keeps it within the range even when squared
    const UP: f64 = f64::from_bits((1023 + 600) << 52);
    const DOWN: f64 = f64::from_bits((1023 - 600) << 52);
    let (lift, back) = if long > 1e150 { (DOWN, UP) } else if long < 1e-120 { (UP, DOWN) } else { (1.0, 1.0) };
    let (a, b) = (W::product(long * lift, long * lift), W::product(short * lift, short * lift));
    let total = near(a.hi, b.hi);
    near(total.hi, total.lo + a.lo + b.lo).sqrt::<W>().times(back)
}

/// x * y + z, rounded once
#[inline(always)]
pub(super) fn mul_add<W: Way>(x: f64, y: f64, z: f64) -> f64 {
    if W::HAS_INSTRUCTION { fuse(x, y, z) } else { mul_add_by_whole(x, y, z) }
}

/// For a CPU without the instruction. Computes with whole numbers and rounds only once at the end
fn mul_add_by_whole(x: f64, y: f64, z: f64) -> f64 {
    let (x, y, z) = (flushed(x), flushed(y), flushed(z));
    // What needs only one rounding
    if !x.is_finite() || !y.is_finite() || x == 0.0 || y == 0.0 {
        return x * y + z;
    }
    if !z.is_finite() || z == 0.0 {
        return if z == 0.0 { x * y } else { z };
    }
    // Every number is whole * 2^power
    let parts = |x: f64| {
        let bits = x.to_bits();
        let (power, low) = ((bits >> 52 & 0x7FF) as i32, bits & 0xF_FFFF_FFFF_FFFF);
        let (whole, power) = if power == 0 { (low, -1074) } else { (low | 1 << 52, power - 1075) };
        let up = whole.leading_zeros() - 11;
        (i128::from(whole << up) * if x < 0.0 { -1 } else { 1 }, power - up as i32)
    };
    let ((a, a_power), (b, b_power), (c, c_power)) = (parts(x), parts(y), parts(z));
    let (product, product_power) = (a * b, a_power + b_power); // below 2^106
    // Line them up so that they can be added. What falls off below leaves only the fact that it is "not exact", in the lowest digit
    let power = product_power.max(c_power - 68) - 4;
    let align = |whole: i128, from: i32| {
        let shift = from - power;
        if shift >= 0 {
            whole << shift
        } else if shift > -127 {
            whole >> -shift | i128::from(whole & ((1 << -shift) - 1) != 0)
        } else {
            whole.signum()
        }
    };
    let total = align(product, product_power) + align(c, c_power);
    if total == 0 {
        return 0.0;
    }
    flushed(round(total < 0, total.unsigned_abs(), power))
}

/// The audio thread is set to turn numbers that are too small into 0 (runtime/denormals.rs). Then they become 0 here too, as with the instruction
fn flushed(x: f64) -> f64 {
    if x.is_subnormal() { std::hint::black_box(x) * std::hint::black_box(1.0) } else { x }
}

/// The f64 closest to whole * 2^power
fn round(is_negative: bool, whole: u128, power: i32) -> f64 {
    let top = 127 - whole.leading_zeros() as i32 + power; // the weight of the highest digit
    let last = (top - 52).max(-1074); // the weight of the lowest digit of the answer
    let shift = last - power;
    let (mut kept, rest, half) = match shift {
        ..=0 => (whole << -shift, 0, 1),
        1..=127 => (whole >> shift, whole & ((1 << shift) - 1), 1 << (shift - 1)),
        _ => (0, 1, 2),
    };
    if rest > half || rest == half && kept & 1 == 1 {
        kept += 1;
    }
    let (kept, power) = if kept >> 53 == 1 { (kept >> 1, last + 1) } else { (kept, last) };
    let bits = if kept >> 52 == 0 {
        kept as u64
    } else if power > 971 {
        f64::INFINITY.to_bits()
    } else {
        ((power + 1075) as u64) << 52 | kept as u64 & 0xF_FFFF_FFFF_FFFF
    };
    f64::from_bits(bits | u64::from(is_negative) << 63)
}

/// Whole-number powers by repeated multiplication. For a fixed number, as in x.powi(3), the compiler puts in the multiplications in this order.
/// For one that varies, it calls pow on Windows and __powisf2 elsewhere. pow uses this too for whole-number powers, so the answer is always the same
macro_rules! power {
    ($($float:ident, $mod:ident;)*) => {$(
        pub(super) mod $mod {
            /// The range in which the compiler may turn a varying number into a fixed one (by unrolling a loop)
            const LIMIT: i32 = 64;

            #[inline(always)]
            pub(crate) fn whole(y: $float) -> Option<i32> {
                if !(y.abs() <= LIMIT as $float) {
                    return None;
                }
                // SAFETY: it is at most LIMIT, so it fits in an i32
                let n = unsafe { y.to_int_unchecked::<i32>() };
                (n as $float == y).then_some(n)
            }
            pub(crate) fn power(x: $float, n: i32) -> $float {
                let (mut square, mut left, mut total) = (x, n.unsigned_abs(), 1.0);
                loop {
                    if left & 1 == 1 {
                        total *= square;
                    }
                    left >>= 1;
                    if left == 0 {
                        return if n < 0 { 1.0 / total } else { total };
                    }
                    square *= square;
                }
            }
            /// n of x.powi(n) can be any number
            pub(crate) fn any_power(x: $float, n: i32, pow: impl Fn($float, $float) -> $float) -> $float {
                if n.unsigned_abs() <= LIMIT as u32 { power(x, n) } else { pow(x, n as $float) }
            }
        }
    )*};
}
power! {
    f32, whole_single;
    f64, whole_double;
}

/// Rounding to whole numbers. On ARM it is one instruction and this function is not called. Either way it is the same, down to 0 and numbers that are too small
#[cfg(target_arch = "x86_64")]
macro_rules! whole {
    ($($float:ident, $int:ident, $limit:literal, $mod:ident;)*) => {$(
        pub(super) mod $mod {
            /// Above this, every number is whole
            const LIMIT: $float = $limit;
            /// Corrects the number brought to a whole one with `more`. Whole numbers and NaN stay as they are
            #[inline(always)]
            fn fix(x: $float, more: impl Fn($float) -> $float) -> $float {
                if !(x.abs() < LIMIT) {
                    return x;
                }
                // SAFETY: its size fits in the integer type
                let cut = unsafe { x.to_int_unchecked::<$int>() } as $float;
                more(cut).copysign(x)
            }
            pub(crate) extern "C" fn trunc(x: $float) -> $float {
                fix(x, |cut| cut)
            }
            pub(crate) extern "C" fn floor(x: $float) -> $float {
                fix(x, |cut| if cut > x { cut - 1.0 } else { cut })
            }
            pub(crate) extern "C" fn ceil(x: $float) -> $float {
                fix(x, |cut| if cut < x { cut + 1.0 } else { cut })
            }
            /// Exactly in the middle, it goes away from 0
            pub(crate) extern "C" fn round(x: $float) -> $float {
                fix(x, |cut| if (x - cut).abs() >= 0.5 { cut.abs() + 1.0 } else { cut })
            }
            /// Exactly in the middle, it goes to the even one
            pub(crate) extern "C" fn even(x: $float) -> $float {
                fix(x, |_| (x.abs() + LIMIT) - LIMIT)
            }
        }
    )*};
}
#[cfg(target_arch = "x86_64")]
whole! {
    f32, i32, 8_388_608.0, single;
    f64, i64, 4_503_599_627_370_496.0, double;
}
