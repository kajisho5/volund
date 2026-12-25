//! 音声スレッドで、メモリの確保か解放をしていないかを数える

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static WATCHING: Cell<bool> = const { Cell::new(false) };
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

fn count() {
    // スレッドの終わりぎわは、もう読めないことがある
    let _ = WATCHING.try_with(|on| {
        if on.get() {
            let _ = CALLS.try_with(|calls| calls.set(calls.get() + 1));
        }
    });
}

// SAFETY: どれも、標準のものにそのまま任せる
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: 呼ぶ側の約束どおり。下の 3 つも同じ
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: 同じ
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count();
        // SAFETY: 同じ
        unsafe { System.realloc(at, layout, size) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        count();
        // SAFETY: 同じ
        unsafe { System.dealloc(at, layout) };
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// これがある間、このスレッドの確保と解放を数える
pub(super) struct NoMemory(());

impl NoMemory {
    pub(super) fn new() -> Self {
        WATCHING.set(true);
        stop(false);
        NoMemory(())
    }
}
impl Drop for NoMemory {
    fn drop(&mut self) {
        stop(true);
        WATCHING.set(false);
    }
}

// ---- 命令を数える試験（cost.rs）に、音の処理の始まりと終わりを知らせる ----

thread_local! {
    static SKIP: Cell<Option<usize>> = const { Cell::new(None) }; // あと何回、知らせずに通すか
}
/// このスレッドで、`skip` 回のあとから、始まりと終わりごとに止まる
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn stops(skip: usize) {
    SKIP.set(Some(skip));
}
fn stop(ends: bool) {
    match SKIP.get() {
        None => {}
        Some(0) => {
            #[cfg(target_os = "linux")]
            {
                unsafe extern "C" {
                    fn raise(signal: i32) -> i32;
                }
                // SAFETY: 数えている親が、すぐに続きへ進める
                unsafe { raise(19) }; // SIGSTOP
            }
        }
        Some(left) => SKIP.set(Some(left - usize::from(ends))),
    }
}

/// このスレッドで、数えた回数
pub(super) fn calls() -> usize {
    CALLS.get()
}
