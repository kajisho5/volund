//! OS の計算の関数と同じ名前で、ここの関数を見せる。
//!
//! `x.sin()` と書くと、コンパイラは `sinf` という名前の関数を呼ぶ。その名前をこのライブラリの中に持っておくと、
//! OS のものより先に見つかる。どれも、このライブラリの中だけの名前なので、DAW やほかのプラグインの計算は変わらない

use super::other::{whole_double, whole_single};
use super::{Fused, Way, atan, exp, log, other, single, trig};
use std::arch::global_asm;
#[cfg(any(test, target_arch = "x86_64"))]
use std::sync::atomic::{AtomicBool, Ordering};

/// 名前の付け方。使わない名前は、つなぐときに消えるように、1 つずつ別の場所に置く
#[cfg(target_vendor = "apple")]
macro_rules! named {
    ($name:literal, $code:expr, $($sym:tt)*) => {
        global_asm!(".text", concat!(".globl _", $name, "\n.private_extern _", $name, "\n.p2align 4\n_", $name, ":"), $code, $($sym)*);
    };
}
#[cfg(windows)]
macro_rules! named {
    ($name:literal, $code:expr, $($sym:tt)*) => {
        global_asm!(concat!(".section .text$", $name, ",\"xr\",one_only,", $name, "\n.globl ", $name, "\n.p2align 4\n", $name, ":"), $code, ".text", $($sym)*);
    };
}
#[cfg(not(any(target_vendor = "apple", windows)))]
macro_rules! named {
    ($name:literal, $code:expr, $($sym:tt)*) => {
        global_asm!(
            concat!(".pushsection .text.", $name, ",\"ax\",@progbits\n.globl ", $name, "\n.hidden ", $name, "\n.type ", $name, ",@function\n.p2align 4\n", $name, ":"),
            $code, concat!(".size ", $name, ", . - ", $name, "\n.popsection"), $($sym)*
        );
    };
}

/// 「掛けて足す」を 1 度にする命令が、この CPU にあるか。0 のままでも、遅いだけで、答えは同じ
#[cfg(target_arch = "x86_64")]
static HAS_FMA: AtomicBool = AtomicBool::new(false);

/// この CPU に合った計算の仕方を選ぶ。音を出す前に 1 度呼ぶ
pub(crate) fn choose() {
    #[cfg(target_arch = "x86_64")]
    {
        #[cfg(test)]
        if hold::IS_HELD.load(Ordering::Relaxed) {
            return;
        }
        HAS_FMA.store(is_x86_feature_detected!("fma"), Ordering::Relaxed);
    }
}

/// 試験で、仕方を決めておく。ほかの試験も同時に走っているので、持っている間は、choose を呼んでも変わらない
#[cfg(test)]
pub(crate) mod hold {
    use super::*;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    pub(super) static IS_HELD: AtomicBool = AtomicBool::new(false);
    static ONE: Mutex<()> = Mutex::new(());

    pub(crate) struct Hold {
        _one: MutexGuard<'static, ()>,
    }
    impl Hold {
        /// この CPU に合った仕方か、命令のない CPU と同じ仕方か
        pub(crate) fn new(is_best: bool) -> Hold {
            let hold = Hold { _one: ONE.lock().unwrap_or_else(PoisonError::into_inner) };
            choose();
            IS_HELD.store(true, Ordering::Relaxed);
            #[cfg(target_arch = "x86_64")]
            HAS_FMA.fetch_and(is_best, Ordering::Relaxed);
            #[cfg(not(target_arch = "x86_64"))]
            let _ = is_best; // どの CPU にも命令がある
            hold
        }
        /// 決めておくのをやめる。仕方は、次に choose を呼ぶまで変わらない
        pub(crate) fn let_go(&self) {
            IS_HELD.store(false, Ordering::Relaxed);
        }
    }
    impl Drop for Hold {
        fn drop(&mut self) {
            self.let_go();
            choose();
        }
    }

    /// 今の仕方が、この CPU に合ったものか
    pub(crate) fn is_best() -> bool {
        #[cfg(target_arch = "x86_64")]
        return HAS_FMA.load(Ordering::Relaxed) == is_x86_feature_detected!("fma");
        #[cfg(not(target_arch = "x86_64"))]
        true
    }
}

/// `$name` を呼ばれたら、`$own` の中の、この CPU に合うほうへ飛ぶ
#[cfg(target_arch = "x86_64")]
macro_rules! show {
    ($name:literal, $own:ident) => {
        named!($name, "cmp byte ptr [rip + {}], 0\njne {}\njmp {}", sym HAS_FMA, sym $own::fused, sym $own::apart);
    };
}
#[cfg(target_arch = "aarch64")] // どの CPU にも命令がある
macro_rules! show {
    ($name:literal, $own:ident) => {
        named!($name, "b {}", sym $own::fused);
    };
}

#[inline(always)]
fn pow_single<W: Way>(x: f32, y: f32) -> f32 {
    match whole_single::whole(y) {
        Some(n) => whole_single::power(x, n),
        None => single::pow::<W>(x, y),
    }
}
#[inline(always)]
fn pow_double<W: Way>(x: f64, y: f64) -> f64 {
    match whole_double::whole(y) {
        Some(n) => whole_double::power(x, n),
        None => log::quick_pow::<W>(x, y),
    }
}

macro_rules! names {
    ($($name:literal $own:ident($($x:ident: $ty:ty),*) -> $out:ty, |$way:ident| $body:expr;)*) => {$(
        mod $own {
            use super::*;
            #[cfg_attr(target_arch = "x86_64", target_feature(enable = "fma"))]
            pub(super) extern "C" fn fused($($x: $ty),*) -> $out {
                type $way = Fused;
                $body
            }
            #[cfg(target_arch = "x86_64")]
            pub(super) extern "C" fn apart($($x: $ty),*) -> $out {
                type $way = super::super::Apart;
                $body
            }
        }
        show!($name, $own);
    )*};
}

names! {
    "sinf" sinf(x: f32) -> f32, |W| single::sin::<W>(x);
    "cosf" cosf(x: f32) -> f32, |W| single::cos::<W>(x);
    "tanf" tanf(x: f32) -> f32, |W| single::tan::<W>(x);
    "asinf" asinf(x: f32) -> f32, |W| single::asin::<W>(x);
    "acosf" acosf(x: f32) -> f32, |W| single::acos::<W>(x);
    "atanf" atanf(x: f32) -> f32, |W| single::atan::<W>(x);
    "atan2f" atan2f(y: f32, x: f32) -> f32, |W| single::atan2::<W>(y, x);
    "sinhf" sinhf(x: f32) -> f32, |W| single::sinh::<W>(x);
    "coshf" coshf(x: f32) -> f32, |W| single::cosh::<W>(x);
    "tanhf" tanhf(x: f32) -> f32, |W| single::tanh::<W>(x);
    "asinhf" asinhf(x: f32) -> f32, |W| single::asinh::<W>(x);
    "acoshf" acoshf(x: f32) -> f32, |W| single::acosh::<W>(x);
    "atanhf" atanhf(x: f32) -> f32, |W| single::atanh::<W>(x);
    "expf" expf(x: f32) -> f32, |W| single::exp::<W>(x);
    "exp2f" exp2f(x: f32) -> f32, |W| single::exp2::<W>(x);
    "expm1f" expm1f(x: f32) -> f32, |W| single::exp_m1::<W>(x);
    "logf" logf(x: f32) -> f32, |W| single::ln::<W>(x);
    "log2f" log2f(x: f32) -> f32, |W| single::log2::<W>(x);
    "log10f" log10f(x: f32) -> f32, |W| single::log10::<W>(x);
    "log1pf" log1pf(x: f32) -> f32, |W| single::ln_1p::<W>(x);
    "powf" powf(x: f32, y: f32) -> f32, |W| pow_single::<W>(x, y);
    "__powisf2" powisf2(x: f32, n: i32) -> f32, |W| whole_single::any_power(x, n, pow_single::<W>);
    "cbrtf" cbrtf(x: f32) -> f32, |W| single::cbrt::<W>(x);
    "hypotf" hypotf(x: f32, y: f32) -> f32, |W| single::hypot::<W>(x, y);
    "fmaf" fmaf(x: f32, y: f32, z: f32) -> f32, |W| single::mul_add::<W>(x, y, z);

    "sin" sin(x: f64) -> f64, |_W| trig::sin(x).wide();
    "cos" cos(x: f64) -> f64, |_W| trig::cos(x).wide();
    "tan" tan(x: f64) -> f64, |W| trig::tan::<W>(x).wide();
    "asin" asin(x: f64) -> f64, |W| atan::asin::<W>(x).wide();
    "acos" acos(x: f64) -> f64, |W| atan::acos::<W>(x).wide();
    "atan" atan_(x: f64) -> f64, |W| atan::atan::<W>(x).wide();
    "atan2" atan2(y: f64, x: f64) -> f64, |W| atan::atan2::<W>(y, x).wide();
    "sinh" sinh(x: f64) -> f64, |W| exp::sinh::<W>(x).wide();
    "cosh" cosh(x: f64) -> f64, |W| exp::cosh::<W>(x).wide();
    "tanh" tanh(x: f64) -> f64, |W| exp::tanh::<W>(x).wide();
    "asinh" asinh(x: f64) -> f64, |W| log::asinh::<W>(x).wide();
    "acosh" acosh(x: f64) -> f64, |W| log::acosh::<W>(x).wide();
    "atanh" atanh(x: f64) -> f64, |W| log::atanh::<W>(x).wide();
    "exp" exp_(x: f64) -> f64, |_W| exp::quick_exp(x);
    "exp2" exp2(x: f64) -> f64, |_W| exp::quick_exp2(x);
    "expm1" expm1(x: f64) -> f64, |_W| exp::exp_m1(x).wide();
    "log" log_(x: f64) -> f64, |W| log::quick_ln::<W>(x);
    "log2" log2(x: f64) -> f64, |W| log::quick_log2::<W>(x);
    "log10" log10(x: f64) -> f64, |W| log::quick_log10::<W>(x);
    "log1p" log1p(x: f64) -> f64, |W| log::ln_1p::<W>(x).wide();
    "pow" pow(x: f64, y: f64) -> f64, |W| pow_double::<W>(x, y);
    "__powidf2" powidf2(x: f64, n: i32) -> f64, |W| whole_double::any_power(x, n, pow_double::<W>);
    "cbrt" cbrt(x: f64) -> f64, |W| log::quick_cbrt::<W>(x);
    "hypot" hypot(x: f64, y: f64) -> f64, |W| other::hypot::<W>(x, y).wide();
    "fma" fma(x: f64, y: f64, z: f64) -> f64, |W| other::mul_add::<W>(x, y, z);
}
#[cfg(windows)] // Windows での名前
show!("_hypot", hypot);
#[cfg(windows)]
show!("_hypotf", hypotf);

// 10^x は、OS に専用の関数があると、コンパイラがそちらを呼ぶ。答えは、ない OS の pow(10, x) と同じにする
#[cfg(not(target_env = "msvc"))]
names! {
    "exp10f" exp10f(x: f32) -> f32, |W| pow_single::<W>(10.0, x);
    "exp10" exp10(x: f64) -> f64, |W| pow_double::<W>(10.0, x);
}
#[cfg(target_vendor = "apple")]
show!("__exp10f", exp10f);
#[cfg(target_vendor = "apple")]
show!("__exp10", exp10);

// 同じ x の sin と cos を続けて使うと、コンパイラが 1 つの呼び出しにまとめる
#[cfg(target_vendor = "apple")]
#[repr(C)]
struct Two<T>(T, T);
#[cfg(target_vendor = "apple")]
names! {
    "__sincosf_stret" sincosf(x: f32) -> Two<f32>, |W| { let [sin, cos] = single::sin_cos::<W>(x); Two(sin, cos) };
    "__sincos_stret" sincos(x: f64) -> Two<f64>, |_W| { let [sin, cos] = trig::sin_cos(x); Two(sin.wide(), cos.wide()) };
}
#[cfg(not(any(target_vendor = "apple", target_env = "msvc")))]
names! {
    "sincosf" sincosf(x: f32, sin: &mut f32, cos: &mut f32) -> (), |W| [*sin, *cos] = single::sin_cos::<W>(x);
    "sincos" sincos(x: f64, sin: &mut f64, cos: &mut f64) -> (), |_W| [*sin, *cos] = trig::sin_cos(x).map(|y| y.wide());
}

// 整数にする計算。x86 では、OS の関数を呼ぶ
#[cfg(target_arch = "x86_64")]
macro_rules! whole {
    ($($name:literal $own:path;)*) => { $(named!($name, "jmp {}", sym $own);)* };
}
#[cfg(target_arch = "x86_64")]
whole! {
    "truncf" other::single::trunc;
    "floorf" other::single::floor;
    "ceilf" other::single::ceil;
    "roundf" other::single::round;
    "rintf" other::single::even;
    "nearbyintf" other::single::even;
    "roundevenf" other::single::even;
    "trunc" other::double::trunc;
    "floor" other::double::floor;
    "ceil" other::double::ceil;
    "round" other::double::round;
    "rint" other::double::even;
    "nearbyint" other::double::even;
    "roundeven" other::double::even;
}
