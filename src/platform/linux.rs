//! Linux：gcc が、共有ライブラリの頭と終わりに足す物を、ここで持つ。
//! どれも、このライブラリの中だけの名前（.hidden）で、外からは見えない

use std::arch::global_asm;

// スレッドの終わりの片付けを頼むときに、どのライブラリの物かを、この番地で伝える
global_asm!(".data", ".globl __dso_handle", ".hidden __dso_handle", ".p2align 3", "__dso_handle: .quad 0", ".text");

// ファイルの情報。glibc 2.32 まで、これはライブラリの中になく、つなぐときに足す物だった。番号付きの名前なら、どの glibc にもある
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

// 引数を後ろへずらして、1 つ目に番号を入れる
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
