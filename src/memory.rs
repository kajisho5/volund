//! 音の記憶の置き場

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;

/// CPU がメモリを取り寄せる単位
pub(crate) const CACHE_LINE: usize = 64;

/// メモリが足りない。`prepare()` の途中なら、ホストには「始められない」と伝わる
#[derive(Debug)]
pub(crate) struct NoMemory;

/// [`Buffer`] に入れられる数
///
/// # Safety
/// 全部のビットが 0 の並びを、正しい値として読める型だけに付ける
#[diagnostic::on_unimplemented(message = "`{Self}` は、`buffer` に入れられない", label = "入れられるのは、数と、数の配列だけ")]
pub unsafe trait Number: Copy + Send + Sync + 'static {}

macro_rules! numbers {
    ($($t:ty)*) => { $(
        // SAFETY: 全部のビットが 0 なら、数の 0
        unsafe impl Number for $t {}
    )* };
}
numbers!(f32 f64 i8 i16 i32 i64 u8 u16 u32 u64 usize isize);
// SAFETY: 並びの中身が、全部 0 でよい型なので
unsafe impl<T: Number, const N: usize> Number for [T; N] {}

/// 0 で始まる、決まった長さの数の並び。スライスとして使う。
/// 大きいものは、触るまで OS がメモリを割り当てない。[`Setup::buffer`](crate::Setup::buffer) で作る
pub struct Buffer<T: Number> {
    at: NonNull<T>, // CACHE_LINE にそろえた頭
    len: usize,
    block: Option<(NonNull<u8>, Layout)>, // OS にもらった場所。長さが 0 なら、もらっていない
}

impl<T: Number> Buffer<T> {
    pub(crate) fn new(len: usize) -> Result<Self, NoMemory> {
        const { assert!(align_of::<T>() <= CACHE_LINE) };
        let bytes = len.checked_mul(size_of::<T>()).ok_or(NoMemory)?;
        if bytes == 0 {
            return Ok(Buffer { at: NonNull::dangling(), len, block: None });
        }
        // そろえ方を 16 より大きく頼むと、標準の置き場は 0 を書いて回る（全部のメモリを使う）。余分にもらって、頭をずらす
        let layout = bytes.checked_add(CACHE_LINE).and_then(|all| Layout::from_size_align(all, 16).ok()).ok_or(NoMemory)?;
        // SAFETY: 大きさは 0 ではない
        let raw = NonNull::new(unsafe { alloc_zeroed(layout) }).ok_or(NoMemory)?;
        let shift = raw.as_ptr().align_offset(CACHE_LINE);
        assert!(shift < CACHE_LINE);
        // SAFETY: 余分にもらった CACHE_LINE バイトの中でずらすだけなので、後ろに bytes バイトが残る
        let at = unsafe { raw.add(shift) }.cast::<T>();
        Ok(Buffer { at, len, block: Some((raw, layout)) })
    }
}

impl<T: Number> Default for Buffer<T> {
    /// 長さ 0
    fn default() -> Self {
        Buffer { at: NonNull::dangling(), len: 0, block: None }
    }
}

impl<T: Number> Drop for Buffer<T> {
    fn drop(&mut self) {
        if let Some((raw, layout)) = self.block {
            // SAFETY: new() で、同じ大きさでもらった場所
            unsafe { dealloc(raw.as_ptr(), layout) }
        }
    }
}

impl<T: Number> Deref for Buffer<T> {
    type Target = [T];
    #[inline]
    fn deref(&self) -> &[T] {
        // SAFETY: at から len 個は、この Buffer だけが持つ場所で、全部 0 か、正しい値が入っている
        unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.len) }
    }
}

impl<T: Number> DerefMut for Buffer<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        // SAFETY: deref() と同じ。&mut self なので、ほかからは見えていない
        unsafe { std::slice::from_raw_parts_mut(self.at.as_ptr(), self.len) }
    }
}

// SAFETY: 持っているのは自分だけの場所で、中身は別のスレッドへ渡してよい数
unsafe impl<T: Number> Send for Buffer<T> {}
// SAFETY: & からは読むことしかできない
unsafe impl<T: Number> Sync for Buffer<T> {}
