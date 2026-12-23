//! 今のスレッドの番号。標準の `std::thread::current()` は、初めて呼ばれたスレッドでメモリを確保し、
//! そのスレッドが終わるまでプラグインのファイルが閉じなくなるので、使わない

#[cfg(unix)]
pub(crate) fn id() -> usize {
    unsafe extern "C" {
        fn pthread_self() -> usize; // Linux では整数、macOS ではポインター。どちらもこの大きさ
    }
    // SAFETY: いつ、どのスレッドから呼んでもよい
    unsafe { pthread_self() }
}

#[cfg(windows)]
pub(crate) fn id() -> usize {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    // SAFETY: いつ、どのスレッドから呼んでもよい
    unsafe { GetCurrentThreadId() as usize }
}
