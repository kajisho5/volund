//! Math functions (src/math/). That the answers are right, and that they do not differ by one bit on any CPU

use super::*;
use crate::math::hold::{Hold, is_best};
use crate::runtime::denormals::NoDenormals;
use std::hint::black_box;

/// Called directly by name. With `x.asinh()`, the standard library may compute it with a formula that differs between versions of Rust
macro_rules! by_name {
    ($($method:ident $single:ident $double:ident;)*) => {
        // SAFETY: functions of the same form, in src/math/names.rs
        unsafe extern "C" {
            $(safe fn $single(x: f32) -> f32;
            safe fn $double(x: f64) -> f64;)*
        }
        trait ByName {
            $(fn $method(self) -> Self;)*
        }
        impl ByName for f32 {
            $(fn $method(self) -> f32 { $single(self) })*
        }
        impl ByName for f64 {
            $(fn $method(self) -> f64 { $double(self) })*
        }
    };
}
by_name! {
    own_asinh asinhf asinh;
    own_acosh acoshf acosh;
    own_atanh atanhf atanh;
}

/// All the functions that both f32 and f64 have. In the same order as `PRINTS`
macro_rules! every_function {
    ($float:ident) => {
        [
            |x: $float, _: $float, _: $float| x.sin(),
            |x, _, _| x.cos(),
            |x, _, _| x.tan(),
            |x, _, _| x.asin(),
            |x, _, _| x.acos(),
            |x, _, _| x.atan(),
            |x, y, _| x.atan2(y),
            |x, _, _| x.sinh(),
            |x, _, _| x.cosh(),
            |x, _, _| x.tanh(),
            |x, _, _| x.own_asinh(),
            |x, _, _| x.own_acosh(),
            |x, _, _| x.own_atanh(),
            |x, _, _| x.exp(),
            |x, _, _| x.exp2(),
            |x, _, _| x.exp_m1(),
            |x, _, _| x.ln(),
            |x, _, _| x.log2(),
            |x, _, _| x.log10(),
            |x, _, _| x.ln_1p(),
            |x, y, _| x.log(y),
            |x, y, _| x.abs().powf(y),
            |x, y, _| x.powf(y.round()),
            |x, _, _| (10.0 as $float).powf(x),
            |x, _, _| (2.0 as $float).powf(x),
            |x, _, _| x.powf(0.5),
            |x, _, _| x.powi(3),
            |x, y, _| x.powi(y as i32),
            |x, _, _| x.cbrt(),
            |x, y, _| x.hypot(y),
            |x, y, z| x.mul_add(y, z),
            |x, _, _| x.sin_cos().0 + x.sin_cos().1,
            |x, y, _| x % y,
            |x, _, _| x.floor() + x.ceil() * 2.0 + x.trunc() * 4.0 + x.round() * 8.0 + x.round_ties_even() * 16.0,
        ]
    };
}
const SINGLE: [fn(f32, f32, f32) -> f32; 34] = every_function!(f32);
const DOUBLE: [fn(f64, f64, f64) -> f64; 34] = every_function!(f64);

/// The fingerprints of the answers. They were the same on Linux x86-64, Windows x86-64 and Linux ARM64
const PRINTS: [(&str, u32, u32); 34] = [
    ("sin", 0x7a3dfb11, 0x32608d84),
    ("cos", 0xcc63a4eb, 0xaa396218),
    ("tan", 0xa60ab22d, 0x3d5c62a6),
    ("asin", 0xdc0bcab1, 0xe0244db8),
    ("acos", 0x0add3e13, 0x4df28963),
    ("atan", 0xcd0b084c, 0x33c6b49a),
    ("atan2", 0xbe3bc5cd, 0xceed7b29),
    ("sinh", 0x08d0c3a7, 0x593c9290),
    ("cosh", 0xd79b29fb, 0xa0cae74e),
    ("tanh", 0xa318c6b1, 0x641a605d),
    ("asinh", 0xa8625a4e, 0xebb649e6),
    ("acosh", 0xb3e906c2, 0x61638b3e),
    ("atanh", 0xa367bd45, 0xfb679f86),
    ("exp", 0xa20bcb14, 0x6d7ff24a),
    ("exp2", 0x654dd863, 0x77a83871),
    ("exp_m1", 0x7db61b5f, 0x5559901c),
    ("ln", 0x48f323eb, 0x85ecc97b),
    ("log2", 0x20dd973c, 0xd7819682),
    ("log10", 0xa9499c1e, 0xfea4be68),
    ("ln_1p", 0x132ac607, 0x0f163121),
    ("log", 0xe973dba8, 0xa48c44fe),
    ("powf", 0xba6230ce, 0xd014c285),
    ("powf(integer)", 0xbaaaa115, 0x5618117a),
    ("10^x", 0x9c2942a7, 0x453200fb),
    ("2^x", 0x654dd863, 0x77a83871),
    ("x^0.5", 0x31e9cec9, 0x75c37cea),
    ("powi(3)", 0xe8e3db93, 0x9aba696d),
    ("powi", 0x777696cd, 0x51772b59),
    ("cbrt", 0x90dd9c86, 0xd2d8ae3f),
    ("hypot", 0xb7841345, 0xa504d351),
    ("mul_add", 0x83ee4f53, 0xb70d8bad),
    ("sin_cos", 0x3fddcf4d, 0xd6025a7c),
    ("%", 0x1b4fa753, 0x5b97a9c4),
    ("to an integer", 0x903d35e9, 0x3da4db5c),
];

/// Half are of sizes found in sound, half are any number at all
fn single(dice: &mut Dice, is_any: bool) -> f32 {
    let bits = dice.next();
    if is_any { f32::from_bits(bits as u32) } else { ((bits >> 40) as f32 / 1_048_576.0 - 8.0) * [0.1, 1.0, 1.0, 10.0][(bits & 3) as usize] }
}
fn double(dice: &mut Dice, is_any: bool) -> f64 {
    let bits = dice.next();
    if is_any { f64::from_bits(bits) } else { ((bits >> 11) as f64 / 562_949_953_421_312.0 - 8.0) * [0.1, 1.0, 1.0, 10.0][(bits & 3) as usize] }
}

/// Mixes 20,000 answers. What is inside a value that is not a number (NaN) differs from CPU to CPU, so it is made the same
macro_rules! print_of {
    ($function:expr, $input:ident, $float:ident) => {{
        let (mut dice, mut print) = (Dice(5), 7_u64);
        for i in 0..20_000 {
            let [x, y, z] = [0; 3].map(|_| black_box($input(&mut dice, i % 2 == 1)));
            let answer = $function(x, y, z);
            let answer = if answer.is_nan() { $float::NAN } else { answer };
            print = (print ^ answer.to_bits() as u64).wrapping_mul(0x0000_0100_0000_01B3);
            print ^= print >> 29;
        }
        print as u32
    }};
}

#[test]
fn math_same_answers_on_every_cpu() {
    for is_best in [false, true] {
        let _hold = Hold::new(is_best);
        let found: Vec<_> = (0..PRINTS.len()).map(|i| (PRINTS[i].0, print_of!(SINGLE[i], single, f32), print_of!(DOUBLE[i], double, f64))).collect();
        let wrong: Vec<_> = found.iter().zip(&PRINTS).filter(|(found, wanted)| found != wanted).map(|(found, _)| found).collect();
        assert!(wrong.is_empty(), "{wrong:#x?}");
    }
}

/// The audio thread treats extremely small numbers as 0. Even so, answers of ordinary size do not change
#[test]
fn math_same_answers_on_the_audio_thread() {
    let mut dice = Dice(9);
    for i in 0..PRINTS.len() {
        for _ in 0..2000 {
            let [x, y, z] = [0; 3].map(|_| black_box(single(&mut dice, false)));
            let [a, b, c] = [0; 3].map(|_| black_box(double(&mut dice, false)));
            let usual = (SINGLE[i](x, y, z), DOUBLE[i](a, b, c));
            let guard = NoDenormals::new();
            let there = (SINGLE[i](x, y, z), DOUBLE[i](a, b, c));
            drop(guard);
            assert!(!usual.0.is_normal() || usual.0 == there.0, "{} {x} {y} {z}: {usual:?} {there:?}", PRINTS[i].0);
            assert!(!usual.1.is_normal() || usual.1 == there.1, "{} {a} {b} {c}: {usual:?} {there:?}", PRINTS[i].0);
        }
    }
}

/// f32 is the nearest value, f64 at most the one next to it. The answers were worked out with 240 (binary) digits
#[test]
#[allow(clippy::approx_constant)] // a table of answers, so the numbers are written as they are
fn math_right_answers() {
    macro_rules! answers {
        ($($name:ident: $($x:literal $(, $y:literal)* => $answer:literal),*;)*) => {$($(
            let (x, answer) = (black_box($x as f32), $answer as f64);
            assert_eq!(x.$name($(black_box($y as f32))*), answer as f32, "{} {x}", stringify!($name));
            let found = f64::from(x).$name($(f64::from(black_box($y as f32)))*);
            assert!((found.to_bits() as i64 - answer.to_bits() as i64).abs() <= 1, "{} {x}: {found:e} {answer:e}", stringify!($name));
        )*)*};
    }
    answers! {
        sin: 1.0 => 0.8414709848078965, -0.001 => -0.0009999998808307693, 52516.434 => 0.9999999999999999, 1e30 => -0.7911634385219837;
        cos: 1.0 => 0.5403023058681398, -0.001 => 0.9999994999999942, 52516.434 => -1.6221329239221883e-8, 1e30 => -0.6116047854178966;
        tan: 1.0 => 1.5574077246549023, -0.001 => -0.0010000003808309655, 52516.434 => -61647229.10512657, 1e30 => 1.2935860826880194;
        asin: 0.5 => 0.5235987755982989, -0.00044363167 => -0.0004436316812642524, 0.999 => 1.5260715275839687, -0.499 => -0.522444474303917, 0.51 => 0.535184779188612, -0.87 => -1.055202330219945;
        acos: 0.5 => 1.0471975511965979, -0.00044363167 => 1.571239958476161, 0.999 => 0.044724799210927854, 0.499 => 1.0483518524909796, 0.51 => 1.0356115476062846, -0.87 => 2.6259986570148417;
        atan: 0.5 => 0.4636476090008061, -0.001 => -0.0009999997141642704, 1e06 => 1.5707953267948966, 0.9999 => 0.7853481525995686, -1.001 => -0.7858979368224485, 37.5 => 1.5441359784202986;
        sinh: 0.5 => 0.5210953054937474, -0.001 => -0.00100000021416415, 2e01 => 242582597.70489514;
        cosh: 0.5 => 1.1276259652063807, -0.001 => 1.000000500000089, 2e01 => 242582597.70489514;
        tanh: 0.5 => 0.46211715726000974, -0.001 => -0.0009999997141642038, 3.0 => 0.9950547536867305;
        own_asinh: 0.5 => 0.48121182505960347, -0.001 => -0.000999999880830836, 1e06 => 14.50865773852447;
        own_acosh: 1.001 => 0.0447186782504623, 1.5 => 0.9624236501192069, 1e06 => 14.508657738523969;
        own_atanh: 0.5 => 0.5493061443340549, -0.001 => -0.001000000380831032, 0.999 => 3.800207607813536;
        exp: 1.0 => 2.718281828459045, -0.001 => 0.999000499785925, -2e01 => 2.061153622438558e-9;
        exp2: 0.5 => 1.4142135623730951, -0.001 => 0.9993070929575526, -20.3 => 7.746246584885029e-7;
        exp_m1: 1.0 => 1.7182818284590453, -0.001 => -0.000999500214074986, -2e01 => -0.9999999979388464;
        ln: 2.0 => 0.6931471805599453, 1.001 => 0.0009995470164405893, 1e-30 => -69.07755278665029, 0.9971 => -0.002904217547050695, 0.7075 => -0.346017676423736, 1.4137 => 0.34621036996241805;
        log2: 3.0 => 1.584962500721156, 1.001 => 0.0014420415237541974, 1e-30 => -99.65784284204598, 0.9971 => -0.0041899002527927475, 0.7075 => -0.4991979858364459;
        log10: 2.0 => 0.3010299956639812, 1.001 => 0.0004340977536430069, 1e-30 => -29.99999999862282, 0.9971 => -0.0012612856549307145, 0.7075 => -0.15027356751181345;
        ln_1p: 1.0 => 0.6931471805599453, -0.001 => -0.0010005003811285299, 1e30 => 69.07755280486883;
        cbrt: 2.0 => 1.2599210498948732, -0.001 => -0.10000000158324836, 1e30 => 10000000050.15822;
        powf: 2.5, 1.7 => 4.747861413271591, 1e01, -0.15 => 0.7079457746679526, 0.001, 0.333 => 0.10023052242178039, 0.9971, 2000.5 => 0.002997768192889786, 3.3, -60.5 => 4.264881974091595e-32;
        atan2: 1.0, 2.0 => 0.4636476090008061, -0.001, -3.0 => -3.1412593202529733, 1e06, -0.001 => 1.5707963277948966, 1.0, -0.999 => 2.355694246552754, -5.0, 0.25 => -1.5208379310729538;
        hypot: 1.0, 2.0 => 2.23606797749979, -0.001, 3.0 => 3.000000166666678, 1e06, 1e05 => 1004987.562112089;
    }
}

#[test]
fn math_values_at_the_edges() {
    const BIG: f32 = f32::INFINITY;
    macro_rules! ends {
        ($($name:ident: $($x:expr $(, $y:expr)* => $answer:expr),*;)*) => {$($(
            let (single, double) = (black_box::<f32>($x).$name($(black_box($y))*), f64::from(black_box::<f32>($x)).$name($(f64::from(black_box::<f32>($y)))*));
            let answer: f32 = $answer;
            let is_same = |found: f32| found.to_bits() == answer.to_bits() || found.is_nan() && answer.is_nan();
            assert!(is_same(single) && is_same(double as f32), "{}({}): {single} {double} {answer}", stringify!($name), stringify!($x $(, $y)*));
        )*)*};
    }
    const NAN: f32 = f32::NAN;
    use std::f32::consts::{FRAC_PI_2, PI};
    ends! {
        sin: 0.0 => 0.0, -0.0 => -0.0, BIG => NAN, NAN => NAN;
        cos: 0.0 => 1.0, BIG => NAN;
        tan: -0.0 => -0.0, BIG => NAN;
        asin: -0.0 => -0.0, 1.0 => FRAC_PI_2, 1.5 => NAN;
        acos: 1.0 => 0.0, -1.0 => PI, 1.5 => NAN;
        atan: -0.0 => -0.0, BIG => FRAC_PI_2, -BIG => -FRAC_PI_2;
        atan2: 0.0, -1.0 => PI, -0.0, -1.0 => -PI, 1.0, 0.0 => FRAC_PI_2, -0.0, 1.0 => -0.0, 1.0, NAN => NAN;
        sinh: -0.0 => -0.0, -BIG => -BIG;
        cosh: 0.0 => 1.0, -BIG => BIG;
        tanh: -0.0 => -0.0, BIG => 1.0, -BIG => -1.0;
        own_asinh: -0.0 => -0.0, BIG => BIG;
        own_acosh: 1.0 => 0.0, 0.5 => NAN, BIG => BIG;
        own_atanh: -0.0 => -0.0, 1.0 => BIG, -1.0 => -BIG, 1.5 => NAN;
        asinh: BIG => BIG;
        acosh: 1.0 => 0.0, 0.5 => NAN, BIG => BIG;
        atanh: 1.0 => BIG, -1.0 => -BIG, 1.5 => NAN;
        exp: 0.0 => 1.0, BIG => BIG, -BIG => 0.0, 1e4 => BIG, -1e4 => 0.0;
        exp2: 0.0 => 1.0, 10.0 => 1024.0, -BIG => 0.0;
        exp_m1: -0.0 => -0.0, -BIG => -1.0;
        ln: 1.0 => 0.0, 0.0 => -BIG, -1.0 => NAN, BIG => BIG;
        log2: 1024.0 => 10.0, 0.0 => -BIG;
        log10: 1000.0 => 3.0, 0.0 => -BIG;
        ln_1p: -0.0 => -0.0, -1.0 => -BIG, -2.0 => NAN;
        powf: 0.0, 0.0 => 1.0, NAN, 0.0 => 1.0, 0.0, -1.0 => BIG, -8.0, 3.0 => -512.0, -8.0, 0.5 => NAN, 0.5, BIG => 0.0, 4.0, 0.5 => 2.0, 10.0, 3.0 => 1000.0;
        cbrt: 27.0 => 3.0, -8.0 => -2.0, -0.0 => -0.0, -BIG => -BIG;
        hypot: 3.0, 4.0 => 5.0, -BIG, NAN => BIG, 0.0, 0.0 => 0.0;
        floor: -0.5 => -1.0, 2.5 => 2.0, BIG => BIG;
        ceil: -0.5 => -0.0, 2.5 => 3.0;
        round: -0.5 => -1.0, 0.499_999_97 => 0.0, 2.5 => 3.0, 8_388_609.0 => 8_388_609.0;
        round_ties_even: 2.5 => 2.0, 3.5 => 4.0;
    }
}

/// A product with a swaying filter and distortion that feeds its own output back. If the last digit of an answer differs, the differences pile up
#[derive(Default)]
struct Sway {
    low: [f64; 2],
    band: [f64; 2],
    back: [f32; 2],
    turn: f64,
    curve: f64,
    fall: f32,
}
impl Effect for Sway {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.fall = (-1.0 / (0.05 * s.rate as f32)).exp();
    }
    fn reset(&mut self) {
        *self = Sway { fall: self.fall, ..Sway::default() };
    }
    fn control(&mut self, p: &Params, _: &Context) {
        self.turn += 0.37;
        self.curve = (0.05 * (2.0 * f64::from(p.level.now()) * self.turn.sin()).exp2()).tan();
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                let (low, band, g) = (self.low[c], self.band[c], self.curve);
                let high = (f64::from(x[i] * p.gain.gain(i) + 0.9 * self.fall * self.back[c]) - (0.3 + g) * band - low) / (1.0 + g * (0.3 + g));
                let (now_band, now_low) = (g * high + band, g * (g * high + band) + low);
                (self.band[c], self.low[c]) = (g * high + now_band, g * now_band + now_low);
                self.back[c] = (2.0 * (now_low + 0.5 * now_band) as f32).tanh();
                y[i] = self.back[c] + 0.1 * (now_band.abs() + 1e-3).ln() as f32;
            }
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// The fingerprint of 2 seconds of sound with moving knobs. It was the same on Linux x86-64, Windows x86-64 and Linux ARM64
#[test]
fn math_sound_of_a_product_is_the_same_on_every_cpu() {
    let input = Audio::noise(96_000);
    let events = moves(input.len(), 900, &[MIX, OUTPUT, AUTO, DELTA, GAIN, LEVEL], 21);
    for is_best in [false, true] {
        let _hold = Hold::new(is_best);
        let mut rig = rig::<Sway>(&[]);
        let output = rig.play(&input, &events, 480);
        let mut print = 7_u64;
        for x in output.0.iter().flatten() {
            // the sign of 0, and extremely small numbers (neither shows in the sound), may differ between CPUs
            let x = if x.abs() < 1e-30 { 0.0 } else { *x };
            print = (print ^ u64::from(x.to_bits())).wrapping_mul(0x0000_0100_0000_01B3);
            print ^= print >> 29;
        }
        assert!(output.level_db(48_000..96_000) > -40.0);
        assert_eq!(print, 0xe0f1_ab76_d594_1d49, "{print:#018x}");
    }
}

/// Whether the way that suits this CPU is chosen when it gets ready to make sound
#[test]
fn math_way_is_chosen_when_getting_ready() {
    let hold = Hold::new(false);
    hold.let_go();
    rig::<Sway>(&[]);
    assert!(is_best());
}

/// x cubed, whether written x * x * x, powi(3) or powf(3.0), and whether the power is fixed or can change
#[test]
fn math_integer_powers_do_not_depend_on_how_they_are_written() {
    let mut dice = Dice(3);
    for _ in 0..5000 {
        let (x, y) = (black_box(single(&mut dice, false)), black_box(double(&mut dice, false)));
        assert_eq!([x * x * x; 3], [x.powi(3), x.powf(3.0), x.powi(black_box(3))]);
        assert_eq!([1.0 / (y * y); 3], [y.powi(-2), y.powf(-2.0), y.powf(black_box(-2.0))]);
        let n = dice.below(101) as i32 - 50;
        assert!(x.powi(n) == x.powf(n as f32) && y.powi(n) == y.powf(n.into()), "{x} {y} {n}");
    }
}

/// For every f32 input (4.3 billion), compares the answers of the 2 ways with that of the finer formula in f64. After changing src/math/:
/// cargo test --release --lib every_input -- --ignored --nocapture
#[test]
#[ignore = "takes about 30 minutes"]
fn math_over_every_input() {
    let wrong: u64 = (0..PRINTS.len()).filter(|i| ONE_INPUT.contains(&PRINTS[*i].0)).map(every_input).sum();
    assert_eq!(wrong, 0);
}
const ONE_INPUT: [&str; 21] = [
    "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh", "exp", "exp2", "exp_m1", "ln", "log2", "log10", "ln_1p",
    "10^x", "cbrt",
];
fn every_input(i: usize) -> u64 {
    let mut found = Vec::new();
    for is_best in [false, true] {
        let _hold = Hold::new(is_best);
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get() as u64);
        let part = |first: u64| {
            let (mut wrong, mut at) = (0_u64, first);
            while at < 1 << 32 {
                let x = black_box(f32::from_bits(at as u32));
                let (answer, exact) = (SINGLE[i](x, 0.0, 0.0), DOUBLE[i](x.into(), 0.0, 0.0));
                // if the f64 answer is right next to the middle of two f32 values, this alone does not tell which one is nearer
                let is_middle = (exact.to_bits() as u32 & 0x1FFF_FFFF).abs_diff(0x1000_0000) <= 2;
                let is_same = answer.to_bits() == (exact as f32).to_bits() || answer.is_nan() && exact.is_nan();
                // by rule an integer power gives the same as repeated multiplying (see math_integer_powers_do_not_depend_on_how_they_are_written)
                let is_power = PRINTS[i].0 == "10^x" && x.fract() == 0.0 && x.abs() <= 64.0;
                if !(is_same || is_middle || is_power || exact.abs() < f32::MIN_POSITIVE.into()) {
                    wrong += 1;
                    if wrong == 1 {
                        println!("  {x:e} {answer:e} {exact:e}");
                    }
                }
                at += threads;
            }
            wrong
        };
        found.push(std::thread::scope(|scope| (0..threads).map(|first| scope.spawn(move || part(first))).collect::<Vec<_>>().into_iter().map(|one| one.join().unwrap()).sum::<u64>()));
    }
    println!("{}: {found:?}", PRINTS[i].0);
    found.iter().sum()
}
