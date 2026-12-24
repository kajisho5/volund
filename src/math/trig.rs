//! 三角関数。
//!
//! 円を 256 等分した点の sin と cos を表に持ち、いちばん近い点からのずれ r（±0.0123 まで）だけを、短い式で足す。
//! sin(a + r) = sin(a) cos(r) + cos(a) sin(r)

use super::Way;
use super::exp::{NEAR, SHIFT};
use super::pair::{PI, Pair, near, sum, top};

/// 円の 256 等分。π/128
const STEP: Pair = PI.times(1.0 / 128.0);
/// それを、31 桁ずつに分けたもの。n を掛けても誤差が出ない
pub(super) const STEP_PARTS: [f64; 3] = [0.024543692605220713, 9.495469536864782e-13, 4.551143837645869e-22];
pub(super) const PER_STEP: f64 = 40.74366543152521;

/// sin(π/128 * i)。hi は 26 桁。cos は 64 個先にある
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

/// sin(x) か cos(x) を、足し算の列から。0 <= x < 0.8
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

/// x = π/128 * n + r の、n（256 で割った余り）と r
#[inline(always)]
fn reduce(x: f64) -> (usize, Pair) {
    if x.abs() < 100_000.0 {
        let at = x * PER_STEP + SHIFT;
        let n = at - SHIFT;
        let r = sum(x - n * STEP_PARTS[0], -(n * STEP_PARTS[1]));
        // r がとても小さいときは、3 つに分けただけでは桁が足りない
        if n == 0.0 || r.hi.abs() > 1e-9 {
            return (at.to_bits() as usize & 255, near(r.hi, r.lo - n * STEP_PARTS[2]));
        }
    }
    reduce_far(x)
}

/// 2/π の、小数点より下の 1,280 桁（2 進）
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

/// reduce と同じ。x がとても大きいときや、答えがとても 0 に近いとき。整数の計算で、桁を失わずに割る
#[cold]
#[inline(never)]
fn reduce_far(x: f64) -> (usize, Pair) {
    if !x.is_finite() {
        return (0, Pair::exact(f64::NAN));
    }
    // |x| = whole * 2^power。1 周（2π）で割った小数の部分は、whole * (2/π の、power - 2 桁目からの部分) の、小数の部分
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

    // 1 周を 256 に分けた、いちばん近い点と、そこからのずれ
    let n = (turn[0] >> 55).div_ceil(2);
    turn[0] = turn[0].wrapping_sub(n << 56);
    let is_below = turn[0] >> 63 == 1;
    if is_below {
        let mut carry = true;
        for word in turn.iter_mut().rev() {
            (*word, carry) = (!*word).overflowing_add(u64::from(carry));
        }
    }
    let mut weight = 1.0 / 16_777_216.0; // 2^-24。1/256 周を 1 としたときの、上の 32 桁の重み
    let mut rest = Pair::exact(0.0);
    for half in turn.iter().flat_map(|word| [word >> 32, word & 0xFFFF_FFFF]) {
        rest = rest.plus(Pair::exact(half as f64 * weight));
        weight *= 1.0 / 4_294_967_296.0;
    }
    let r = rest.slow_mul(STEP);
    let (n, r) = if x > 0.0 { (n, r) } else { (n.wrapping_neg(), r.negative()) };
    (n as usize & 255, if is_below { r.negative() } else { r })
}

/// 円の i 番目の点から、r だけ進んだ所の sin。lo は、hi の最後の桁より大きいことがある
#[inline(always)]
fn sin_from(i: usize, r: Pair) -> Pair {
    let (sin, cos) = (CIRCLE[i & 255], CIRCLE[(i & 255) + 64]);
    let (r1, r2) = (top(r.hi), r.hi * r.hi);
    let curve = r.hi * r2 * (r2 * (1.0 / 120.0 - r2 * (1.0 / 5040.0)) - 1.0 / 6.0); // sin(r) - r
    let drop = r2 * (r2 * ((1.0 / 24.0 - r2 * (1.0 / 720.0)) + r2 * r2 * (1.0 / 40320.0)) - 0.5); // cos(r) - 1
    let main = sum(sin.hi, cos.hi * r1); // cos.hi も r1 も 26 桁なので、誤差なし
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
