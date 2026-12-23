//! 音声スレッドの間だけ、極端に小さい数を 0 として扱う（計算が急に重くなるのを防ぐ）。
//! 小数の計算の丸め方には触らない

use std::arch::asm;

/// 作ってから消えるまでの間
pub(crate) struct NoDenormals {
    #[cfg(target_arch = "x86_64")]
    old: u32,
    #[cfg(target_arch = "aarch64")]
    old: u64,
}

#[cfg(target_arch = "x86_64")]
impl NoDenormals {
    #[inline]
    pub(crate) fn new() -> Self {
        let mut old = 0_u32;
        // SAFETY: MXCSR を自分の場所へ写すだけ
        unsafe { asm!("stmxcsr [{}]", in(reg) &mut old, options(nostack, preserves_flags)) };
        Self::set(old | 0x8040); // 小さい答えを 0 に（FTZ）、小さい入力を 0 に（DAZ）
        NoDenormals { old }
    }
    #[inline]
    fn set(value: u32) {
        // SAFETY: 変えるのは FTZ と DAZ のビットだけか、元の値に戻すだけ。どちらの間も、計算の結果が正しい小数であることは変わらない
        unsafe { asm!("ldmxcsr [{}]", in(reg) &value, options(nostack, preserves_flags)) };
    }
}

#[cfg(target_arch = "aarch64")]
impl NoDenormals {
    #[inline]
    pub(crate) fn new() -> Self {
        let old: u64;
        // SAFETY: FPCR を読むだけ
        unsafe { asm!("mrs {}, fpcr", out(reg) old, options(nomem, nostack, preserves_flags)) };
        Self::set(old | 1 << 24); // FZ
        NoDenormals { old }
    }
    #[inline]
    fn set(value: u64) {
        // SAFETY: 変えるのは FZ のビットだけか、元の値に戻すだけ。どちらの間も、計算の結果が正しい小数であることは変わらない
        unsafe { asm!("msr fpcr, {}", in(reg) value, options(nostack, preserves_flags)) };
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
compile_error!("この CPU での、極端に小さい数の扱いが決まっていない");

impl Drop for NoDenormals {
    #[inline]
    fn drop(&mut self) {
        Self::set(self.old);
    }
}
