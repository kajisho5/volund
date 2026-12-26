//! Linux: what gcc adds at the start and the end of a shared library is kept here instead.
//! All of the names exist only inside this library (.hidden) and cannot be seen from outside

use std::arch::global_asm;

// When cleaning up at the end of a thread is requested, this address tells which library it belongs to
global_asm!(".data", ".globl __dso_handle", ".hidden __dso_handle", ".p2align 3", "__dso_handle: .quad 0", ".text");

// Information about files. Up to glibc 2.32 this was not in the library but added when linking. The names that take a number are in every glibc
macro_rules! numbered {
    ($($name:literal and $same:literal: $order:ident $real:literal;)*) => {
        $(global_asm!(
            concat!(".globl ", $name, "\n.hidden ", $name, "\n.globl ", $same, "\n.hidden ", $same),
            concat!($name, ":\n", $same, ":"),
            $order!(),
            concat!(jump!(), " ", $real),
        );)*
    };
}

// Shifts the arguments back by one and puts the number in the first
#[cfg(target_arch = "x86_64")]
mod order {
    macro_rules! two { () => { "mov rdx, rsi\nmov rsi, rdi\nmov edi, 1" }; }
    macro_rules! four { () => { "mov r8d, ecx\nmov rcx, rdx\nmov rdx, rsi\nmov esi, edi\nmov edi, 1" }; }
    macro_rules! jump { () => { "jmp" }; }
    pub(super) use {four, jump, two};
}
#[cfg(target_arch = "aarch64")]
mod order {
    macro_rules! two { () => { "mov x2, x1\nmov x1, x0\nmov w0, #0" }; }
    macro_rules! four { () => { "mov w4, w3\nmov x3, x2\nmov x2, x1\nmov w1, w0\nmov w0, #0" }; }
    macro_rules! jump { () => { "b" }; }
    pub(super) use {four, jump, two};
}
use order::{four, jump, two};

numbered! {
    "stat64" and "stat": two "__xstat64";
    "fstat64" and "fstat": two "__fxstat64";
    "lstat64" and "lstat": two "__lxstat64";
    "fstatat64" and "fstatat": four "__fxstatat64";
}

// ---- A program that runs the product without a host -----------------------------

// Where Linux starts it. On the stack there are the number of words of the command line and the words, and one register has what to call at the end
#[cfg(all(volund_app, target_arch = "x86_64"))]
global_asm!(
    ".globl _start\n.hidden _start\n_start:",
    "xor ebp, ebp\nmov r9, rdx\npop rsi\nmov rdx, rsp",
    "and rsp, -16\npush rax\npush rsp",
    "xor r8d, r8d\nlea rcx, [rip + {begin}]\nlea rdi, [rip + main]",
    "call __libc_start_main\nud2",
    begin = sym begin,
);
#[cfg(all(volund_app, target_arch = "aarch64"))]
global_asm!(
    ".globl _start\n.hidden _start\n_start:",
    "mov x29, #0\nmov x30, #0\nmov x5, x0\nldr x1, [sp]\nadd x2, sp, #8\nmov x6, sp",
    "mov x4, #0\nadrp x3, {begin}\nadd x3, x3, :lo12:{begin}\nadrp x0, main\nadd x0, x0, :lo12:main",
    "bl __libc_start_main\nbrk #1",
    begin = sym begin,
);

/// What has to run before main: the standard library keeps the command line there. From glibc 2.34 on this could be left to it, before that it was in what gcc adds
#[cfg(volund_app)]
unsafe extern "C" fn begin(count: i32, words: *const *const u8, variables: *const *const u8) {
    type Start = unsafe extern "C" fn(i32, *const *const u8, *const *const u8);
    unsafe extern "C" {
        static __init_array_start: Start;
        static __init_array_end: Start;
    }
    let (mut at, end) = (&raw const __init_array_start, &raw const __init_array_end);
    while at < end {
        // SAFETY: the linker puts these two names around a row of functions of this form
        unsafe {
            (*at)(count, words, variables);
            at = at.add(1);
        }
    }
}
