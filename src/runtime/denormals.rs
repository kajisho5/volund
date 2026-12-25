//! Treats extremely small numbers as 0, only while the audio thread is at work (this keeps the computing from suddenly getting heavy).
//! Does not touch how floating-point results are rounded

use std::arch::asm;

/// From when it is made until it goes away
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
        // SAFETY: only copies MXCSR to our own place
        unsafe { asm!("stmxcsr [{}]", in(reg) &mut old, options(nostack, preserves_flags)) };
        Self::set(old | 0x8040); // small results to 0 (FTZ), small inputs to 0 (DAZ)
        NoDenormals { old }
    }
    #[inline]
    fn set(value: u32) {
        // SAFETY: only the FTZ and DAZ bits are changed, or the old value is put back. In both cases, the results are still correct floating-point numbers
        unsafe { asm!("ldmxcsr [{}]", in(reg) &value, options(nostack, preserves_flags)) };
    }
}

#[cfg(target_arch = "aarch64")]
impl NoDenormals {
    #[inline]
    pub(crate) fn new() -> Self {
        let old: u64;
        // SAFETY: only reads FPCR
        unsafe { asm!("mrs {}, fpcr", out(reg) old, options(nomem, nostack, preserves_flags)) };
        Self::set(old | 1 << 24); // FZ
        NoDenormals { old }
    }
    #[inline]
    fn set(value: u64) {
        // SAFETY: only the FZ bit is changed, or the old value is put back. In both cases, the results are still correct floating-point numbers
        unsafe { asm!("msr fpcr, {}", in(reg) value, options(nostack, preserves_flags)) };
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
compile_error!("VOLUND does not know how this CPU treats extremely small numbers");

impl Drop for NoDenormals {
    #[inline]
    fn drop(&mut self) {
        Self::set(self.old);
    }
}
