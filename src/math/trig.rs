//! Trigonometric functions.
//!
//! A table holds sin and cos of 256 equal steps round the circle. Only the offset r from the nearest point (at most ±0.0123) is added with a short formula.
//! sin(a + r) = sin(a) cos(r) + cos(a) sin(r)

use super::Way;
use super::exp::{NEAR, SHIFT};
use super::pair::{PI, Pair, near, sum, top};

/// One of 256 equal steps of the circle. π/128
const STEP: Pair = PI.times(1.0 / 128.0);
/// The same, split into parts of 31 digits. Multiplying by n has no error
pub(super) const STEP_PARTS: [f64; 3] = [0.024543692605220713, 9.495469536864782e-13, 4.551143837645869e-22];
pub(super) const PER_STEP: f64 = 40.74366543152521;

/// sin(π/128 * i). hi has 26 digits. cos is 64 further on
pub(super) static CIRCLE: [Pair; 320] = {
    let mut table = [Pair::exact(0.0); 320];
    let mut i = 0;
    while i < 320 {
        let (turn, at) = (i / 64, i % 64);
        let (is_cos, at) = if at <= 32 { (turn % 2 == 1, at) } else { (turn % 2 == 0, 64 - at) };
        let y = series(STEP.slow_mul(Pair::exact(at as f64)), is_cos).split();
        table[i] = if turn == 2 || turn == 3 { y.negative() } else { y };
        i += 1;
    }
    table
};

/// sin(x) or cos(x) from the series. 0 <= x < 0.8
const fn series(x: Pair, is_cos: bool) -> Pair {
    let x2 = x.slow_mul(x).negative();
    let mut n = if is_cos { 28 } else { 29 };
    let mut total = Pair::exact(1.0);
    while n > 1 {
        total = Pair::exact(1.0).plus(total.slow_mul(x2).slow_div(Pair::exact((n * (n - 1)) as f64)));
        n -= 2;
    }
    if is_cos { total } else { total.slow_mul(x) }
}

/// n (the remainder of dividing by 256) and r of x = π/128 * n + r
#[inline(always)]
fn reduce(x: f64) -> (usize, Pair) {
    if x.abs() < 100_000.0 {
        let at = x * PER_STEP + SHIFT;
        let n = at - SHIFT;
        let r = sum(x - n * STEP_PARTS[0], -(n * STEP_PARTS[1]));
        // When r is very small, splitting into three does not give enough digits
        if n == 0.0 || r.hi.abs() > 1e-9 {
            return (at.to_bits() as usize & 255, near(r.hi, r.lo - n * STEP_PARTS[2]));
        }
    }
    reduce_far(x)
}

/// The first 1,280 (binary) digits of 2/π after the point
static TWO_PER_PI: [u64; 20] = [
    0xa2f9_836e_4e44_1529,
    0xfc27_57d1_f534_ddc0,
    0xdb62_9599_3c43_9041,
    0xfe51_63ab_debb_c561,
    0xb724_6e3a_424d_d2e0,
    0x0649_2eea_09d1_921c,
    0xfe1d_eb1c_b129_a73e,
    0xe882_35f5_2ebb_4484,
    0xe99c_7026_b45f_7e41,
    0x3991_d639_8353_39f4,
    0x9c84_5f8b_bdf9_283b,
    0x1ff8_97ff_de05_980f,
    0xef2f_118b_5a0a_6d1f,
    0x6d36_7ecf_27cb_09b7,
    0x4f46_3f66_9e5f_ea2d,
    0x7527_bac7_ebe5_f17b,
    0x3d07_39f7_8a52_92ea,
    0x6bfb_5fb1_1f8d_5d08,
    0x5603_3046_fc7b_6bab,
    0xf0cf_bc20_9af4_361d,
];

/// The same as reduce, for when x is very large or the answer is very close to 0. Divides with whole numbers and loses no digits
#[cold]
#[inline(never)]
fn reduce_far(x: f64) -> (usize, Pair) {
    if !x.is_finite() {
        return (0, Pair::exact(f64::NAN));
    }
    // |x| = whole * 2^power. The fraction left after dividing by a turn (2π) is the fraction of whole * (2/π from its digit power - 2 on)
    let bits = x.to_bits();
    let whole = bits & 0xF_FFFF_FFFF_FFFF | 1 << 52;
    let from = (bits >> 52 & 0x7FF) as i64 - 1075 - 2;
    let word = |i: i64| usize::try_from(i).ok().and_then(|i| TWO_PER_PI.get(i)).copied().unwrap_or(0);
    let digits = |at: i64| {
        let (i, shift) = (at.div_euclid(64), at.rem_euclid(64));
        if shift == 0 { word(i) } else { word(i) << shift | word(i + 1) >> (64 - shift) }
    };
    let (mut turn, mut carry) = ([0_u64; 4], 0);
    for i in (0..4).rev() {
        let part = u128::from(digits(from + 64 * i as i64)) * u128::from(whole) + carry;
        turn[i] = part as u64;
        carry = part >> 64;
    }

    // The nearest point when a turn is split into 256, and the offset from it
    let n = (turn[0] >> 55).div_ceil(2);
    turn[0] = turn[0].wrapping_sub(n << 56);
    let is_below = turn[0] >> 63 == 1;
    if is_below {
        let mut carry = true;
        for word in turn.iter_mut().rev() {
            (*word, carry) = (!*word).overflowing_add(u64::from(carry));
        }
    }
    let mut weight = 1.0 / 16_777_216.0; // 2^-24: the weight of the top 32 digits when 1/256 of a turn is 1
    let mut rest = Pair::exact(0.0);
    for half in turn.iter().flat_map(|word| [word >> 32, word & 0xFFFF_FFFF]) {
        rest = rest.plus(Pair::exact(half as f64 * weight));
        weight *= 1.0 / 4_294_967_296.0;
    }
    let r = rest.slow_mul(STEP);
    let (n, r) = if x > 0.0 { (n, r) } else { (n.wrapping_neg(), r.negative()) };
    (n as usize & 255, if is_below { r.negative() } else { r })
}

/// The sin of the place r on from point i of the circle. lo can be larger than the last digit of hi
#[inline(always)]
fn sin_from(i: usize, r: Pair) -> Pair {
    let (sin, cos) = (CIRCLE[i & 255], CIRCLE[(i & 255) + 64]);
    let (r1, r2) = (top(r.hi), r.hi * r.hi);
    let curve = r.hi * r2 * (r2 * (1.0 / 120.0 - r2 * (1.0 / 5040.0)) - 1.0 / 6.0); // sin(r) - r
    let drop = r2 * (r2 * ((1.0 / 24.0 - r2 * (1.0 / 720.0)) + r2 * r2 * (1.0 / 40320.0)) - 0.5); // cos(r) - 1
    let main = sum(sin.hi, cos.hi * r1); // cos.hi and r1 both have 26 digits, so no error
    let small = sin.lo + cos.lo * (r.hi + curve) + cos.hi * ((r.hi - r1) + (r.lo + curve)) + (sin.hi + sin.lo) * drop;
    Pair::new(main.hi, main.lo + small)
}

pub(super) fn sin(x: f64) -> Pair {
    if x.abs() < NEAR {
        return Pair::new(x, x * x * x * (-1.0 / 6.0));
    }
    let (n, r) = reduce(x);
    sin_from(n, r)
}
pub(super) fn cos(x: f64) -> Pair {
    let (n, r) = reduce(x);
    sin_from(n + 64, r)
}
pub(super) fn sin_cos(x: f64) -> [Pair; 2] {
    if x.abs() < NEAR {
        return [sin(x), cos(x)];
    }
    let (n, r) = reduce(x);
    [sin_from(n, r), sin_from(n + 64, r)]
}
pub(super) fn tan<W: Way>(x: f64) -> Pair {
    if x.abs() < NEAR {
        return Pair::new(x, x * x * x * (1.0 / 3.0));
    }
    let [sin, cos] = sin_cos(x).map(|y| near(y.hi, y.lo));
    sin.div::<W>(cos)
}
