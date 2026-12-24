//! Windows：DLL の始まりと終わり。ふつうは、Visual C++ の部品が受け持つところ。
//! 名前は、このライブラリの中だけで使い、外からは見えない

use std::arch::global_asm;
use std::ffi::c_void;
use std::hint::black_box;
use std::mem::transmute;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

// ---- DLL を読み込むときと、外すとき ----

/// 引数のない関数の番地。なければ、空
type Call = Option<unsafe extern "C" fn()>;

const MOST: usize = 32; // C の標準が決めている、atexit で必ず覚えられる数
static AT_END: [AtomicPtr<c_void>; MOST] = [const { AtomicPtr::new(null_mut()) }; MOST];
static COUNT: AtomicUsize = AtomicUsize::new(0);

/// atexit。DLL を外すときに呼ぶものを覚える。標準ライブラリは、スレッドの片付けのために OS に頼んだことを、これで取り消す
extern "C" fn at_end(call: unsafe extern "C" fn()) -> i32 {
    let Some(place) = AT_END.get(COUNT.fetch_add(1, Ordering::Relaxed)) else { return 1 };
    place.store(call as *mut c_void, Ordering::Release);
    0
}

/// DLL を読み込むとき、外すとき、スレッドが始まるときと終わるときに、Windows が呼ぶ
///
/// # Safety
/// Windows だけが呼ぶ
unsafe extern "system" fn main(_dll: *mut c_void, reason: u32, is_exiting: *mut c_void) -> i32 {
    const UNLOAD: u32 = 0;
    const LOAD: u32 = 1;
    unsafe extern "C" {
        static volund_starts: Call;
        static volund_starts_end: Call;
    }
    if reason == LOAD {
        let (mut next, end) = (black_box(&raw const volund_starts), black_box(&raw const volund_starts_end));
        while next < end {
            // SAFETY: 2 つの印の間には、DLL の始まりに呼ぶ関数の番地だけが並ぶ。すき間は 0
            if let Some(call) = unsafe { *next } {
                // SAFETY: 置いた人が、始まりに 1 度だけ呼ばれるつもりで作った関数
                unsafe { call() };
            }
            next = next.wrapping_add(1);
        }
    }
    // DAW ごと終わるときは、片付けない。ほかのスレッドが、途中で止められている
    if reason == UNLOAD && is_exiting.is_null() {
        for place in AT_END.iter().rev() {
            // SAFETY: at_end が入れた関数か、空
            let call: Call = unsafe { transmute(place.swap(null_mut(), Ordering::Acquire)) };
            if let Some(call) = call {
                // SAFETY: DLL を外すので、ほかのスレッドは、もうこの中にいない
                unsafe { call() };
            }
        }
    }
    1
}

// ---- リンカーとコンパイラが、名前で探す物 ----

#[cfg(target_arch = "x86_64")]
macro_rules! jump { () => { "jmp" }; }
#[cfg(target_arch = "aarch64")]
macro_rules! jump { () => { "b" }; }

// 同じ区画の中は、「$」の後ろの文字の順に並ぶ。始まりと終わりの印の間に、ほかの部品が置いた物が入る
global_asm!(
    ".globl _DllMainCRTStartup", "_DllMainCRTStartup:", concat!(jump!(), " {main}"),
    ".globl atexit", "atexit:", concat!(jump!(), " {at_end}"),
    // DLL の始まりに呼ぶ関数
    ".section .CRT$XCA,\"dr\"", ".globl volund_starts", ".p2align 3", "volund_starts: .quad 0",
    ".section .CRT$XCZ,\"dr\"", ".globl volund_starts_end", ".p2align 3", "volund_starts_end: .quad 0",
    // スレッドの始まりと終わりに、Windows が呼ぶ関数。終わりは 0 で知らせる
    ".section .CRT$XLA,\"dr\"", ".p2align 3", "volund_calls: .quad 0",
    ".section .CRT$XLZ,\"dr\"", ".p2align 3", ".quad 0",
    // スレッドごとの変数の、もとになる値
    ".section .tls,\"dw\"", ".p2align 3", "volund_tls: .quad 0",
    ".section .tls$ZZZ,\"dw\"", ".p2align 3", "volund_tls_end: .quad 0",
    // それを使うための番号。読み込むときに、Windows が書く
    ".data", ".globl _tls_index", ".p2align 3", "_tls_index: .quad 0",
    // 上の 3 つの場所を、Windows に知らせる表
    ".section .rdata,\"dr\"", ".globl _tls_used", ".p2align 3",
    "_tls_used: .quad volund_tls, volund_tls_end, _tls_index, volund_calls + 8, 0",
    // 小数を使う、という印
    ".globl _fltused", "_fltused: .long 0x9875",
    // panic が C++ の例外の形を借りるときに指す先。中身は使われない
    ".globl \"??_7type_info@@6B@\"", ".p2align 3", "\"??_7type_info@@6B@\": .quad 0",
    ".text",
    main = sym main,
    at_end = sym at_end,
);

// 4 KB より大きい場所をスタックに取る関数が、頭で呼ぶ。1 ページずつ触って、Windows にスタックを伸ばさせる。
// 取る大きさは rax にある。使ったレジスターは、元に戻す
#[cfg(target_arch = "x86_64")]
global_asm!(
    ".globl __chkstk", "__chkstk:",
    "push rcx", "push rax",
    "lea rcx, [rsp + 24]", // 呼んだ側の、スタックの先
    "2:", "cmp rax, 0x1000", "jb 3f",
    "sub rcx, 0x1000", "test [rcx], rcx", "sub rax, 0x1000", "jmp 2b",
    "3:", "sub rcx, rax", "test [rcx], rcx",
    "pop rax", "pop rcx", "ret",
);
// 大きさは、x15 に 16 バイトいくつ分かで入っている。x16 と x17 は、壊してよい決まり
#[cfg(target_arch = "aarch64")]
global_asm!(
    ".globl __chkstk", "__chkstk:",
    "lsl x16, x15, #4", "mov x17, sp",
    "2:", "sub x17, x17, #0x1000", "subs x16, x16, #0x1000", "ldr xzr, [x17]", "b.gt 2b",
    "ret",
);
