//! プラグインを呼んでいる間の見張り：音声スレッドの関数の中でのメモリの確保と、いつまでも終わらない呼び出し

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

thread_local! {
    static AUDIO: Cell<bool> = const { Cell::new(false) };
}
static BEGAN: AtomicI64 = AtomicI64::new(0); // 呼び出し中でなければ 0
static TAKEN: AtomicU64 = AtomicU64::new(0);
static FREED: AtomicU64 = AtomicU64::new(0);
static LIVE: AtomicI64 = AtomicI64::new(0);

/// 始まってからの、ナノ秒と 1
fn now() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as i64 + 1
}

/// プラグインの関数を 1 回呼ぶ間だけ置く
pub struct Call(());
impl Call {
    pub fn new() -> Self {
        BEGAN.store(now(), Relaxed);
        Call(())
    }
    /// 音声スレッドで呼ばれる関数
    pub fn audio() -> Self {
        let call = Self::new();
        AUDIO.set(true);
        call
    }
}
impl Drop for Call {
    fn drop(&mut self) {
        AUDIO.set(false);
        BEGAN.store(0, Relaxed);
    }
}

/// 今の呼び出しが始まってからの秒数。どのスレッドからでも聞ける
pub fn stuck_seconds() -> f64 {
    match BEGAN.load(Relaxed) {
        0 => 0.0,
        began => (now() - began) as f64 * 1e-9,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Heap {
    pub taken: u64, // Call::audio() の間に確保した回数
    pub freed: u64,
    pub live: i64, // 今使っているバイト数（どこで確保したものも）
}
pub fn heap() -> Heap {
    Heap { taken: TAKEN.load(Relaxed), freed: FREED.load(Relaxed), live: LIVE.load(Relaxed) }
}

/// このスレッドが CPU を使った量。単位は OS ごとに違うので、比だけに使う
#[cfg(unix)]
pub fn thread_time() -> u64 {
    #[repr(C)]
    struct Time {
        seconds: i64,
        nanoseconds: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: i32, to: *mut Time) -> i32;
    }
    const THREAD: i32 = if cfg!(target_os = "macos") { 16 } else { 3 }; // CLOCK_THREAD_CPUTIME_ID
    let mut time = Time { seconds: 0, nanoseconds: 0 };
    // SAFETY: 64 ビットの OS の timespec と、同じ形
    unsafe { clock_gettime(THREAD, &mut time) };
    time.seconds as u64 * 1_000_000_000 + time.nanoseconds as u64
}
#[cfg(windows)]
pub fn thread_time() -> u64 {
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn QueryThreadCycleTime(thread: *mut std::ffi::c_void, to: *mut u64) -> i32;
    }
    let mut time = 0;
    // SAFETY: 書く場所は、呼び終わるまである
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut time) };
    time
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub use counted::is_watched as heap_is_watched;
/// この OS では、まだ数えられない
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn heap_is_watched() -> bool {
    false
}

/// 実行ファイルに同じ名前の関数があると、あとから読み込むプラグインも、OS の部品も、こちらを使う
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod counted {
    use super::{AUDIO, FREED, LIVE, Relaxed, TAKEN};
    use std::ffi::{CStr, c_char, c_int, c_void};

    const INVALID: c_int = 22; // EINVAL
    const NO_MEMORY: c_int = 12; // ENOMEM

    unsafe extern "C" {
        fn __libc_malloc(n: usize) -> *mut c_void;
        fn __libc_calloc(n: usize, size: usize) -> *mut c_void;
        fn __libc_realloc(old: *mut c_void, n: usize) -> *mut c_void;
        fn __libc_memalign(align: usize, n: usize) -> *mut c_void;
        fn __libc_free(p: *mut c_void);
        fn malloc_usable_size(p: *mut c_void) -> usize;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    /// プラグインが使うのも、下の malloc か
    pub fn is_watched() -> bool {
        const NAME: &CStr = c"malloc";
        // SAFETY: null は、「読み込んだ順に全部を探す」の決まり
        unsafe { dlsym(std::ptr::null_mut(), NAME.as_ptr()) }.addr() == malloc as *const () as usize
    }

    /// # Safety
    /// `p` は null か、確保したばかりのもの
    unsafe fn took(p: *mut c_void) -> *mut c_void {
        if !p.is_null() {
            // SAFETY: 呼ぶ側の約束どおり
            LIVE.fetch_add(unsafe { malloc_usable_size(p) } as i64, Relaxed);
            if AUDIO.get() {
                TAKEN.fetch_add(1, Relaxed);
            }
        }
        p
    }
    /// # Safety
    /// `p` は null か、まだ返していないもの
    unsafe fn gives(p: *mut c_void) {
        if !p.is_null() {
            // SAFETY: 呼ぶ側の約束どおり
            LIVE.fetch_sub(unsafe { malloc_usable_size(p) } as i64, Relaxed);
            if AUDIO.get() {
                FREED.fetch_add(1, Relaxed);
            }
        }
    }

    // SAFETY（下の全部）：C の標準の関数と、同じ名前・同じ形・同じ約束。中身は、数えてから glibc のものを呼ぶだけ
    #[unsafe(no_mangle)]
    unsafe extern "C" fn malloc(n: usize) -> *mut c_void {
        // SAFETY: 上に書いたとおり
        unsafe { took(__libc_malloc(n)) }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn calloc(n: usize, size: usize) -> *mut c_void {
        // SAFETY: 上に書いたとおり
        unsafe { took(__libc_calloc(n, size)) }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn memalign(align: usize, n: usize) -> *mut c_void {
        // SAFETY: 上に書いたとおり
        unsafe { took(__libc_memalign(align, n)) }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn aligned_alloc(align: usize, n: usize) -> *mut c_void {
        // SAFETY: 上に書いたとおり
        unsafe { memalign(align, n) }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn posix_memalign(out: *mut *mut c_void, align: usize, n: usize) -> c_int {
        if !align.is_power_of_two() || !align.is_multiple_of(size_of::<*mut c_void>()) {
            return INVALID;
        }
        // SAFETY: 上に書いたとおり
        unsafe {
            let p = memalign(align, n);
            if p.is_null() {
                return NO_MEMORY;
            }
            out.write(p);
        }
        0
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn realloc(old: *mut c_void, n: usize) -> *mut c_void {
        // SAFETY: 上に書いたとおり
        unsafe {
            gives(old);
            took(__libc_realloc(old, n))
        }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn free(p: *mut c_void) {
        // SAFETY: 上に書いたとおり
        unsafe {
            gives(p);
            __libc_free(p);
        }
    }
}
