//! 速さのために、CPU へ頼むこと。効かなくても、結果は変わらない

use crate::memory::CACHE_LINE;

/// 次に触る所を、今の計算の裏で取り寄せておく。しばらく触っていないメモリを、順番に待たないため
#[inline]
pub(crate) fn fetch<T>(next: &[T]) {
    let at = next.as_ptr().cast::<i8>();
    for i in (0..size_of_val(next)).step_by(CACHE_LINE) {
        let at = at.wrapping_add(i);
        #[cfg(target_arch = "x86_64")]
        // SAFETY: 取り寄せを頼むだけで、読みも書きもしない
        unsafe {
            std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(at);
        }
        #[cfg(target_arch = "aarch64")]
        // SAFETY: 取り寄せを頼むだけで、読みも書きもしない
        unsafe {
            std::arch::asm!("prfm pstl1keep, [{}]", in(reg) at, options(nostack, preserves_flags, readonly));
        }
    }
}
