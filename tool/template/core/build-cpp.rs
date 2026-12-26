//! {{src/core.cpp を組み立てる。cargo が、製品の前に動かす。ファイルを足す、設定を変えるなど、自由に直してよい|Compiles src/core.cpp. Cargo runs this before the product. It is yours to change: more files, other flags}}

use std::env::var;
use std::process::Command;

fn main() {
    let (out, target, here) = (var("OUT_DIR").unwrap(), var("TARGET").unwrap(), var("HOST").unwrap());
    let is_mac = target.contains("apple") && here.contains("apple");
    // {{この PC 用は c++（CXX で変えられる）。ほかの OS 用と、Windows では zig|for this computer c++, or what CXX says; for other systems, and on Windows, zig}}
    let mut compiler = if is_mac || target == here && !here.contains("windows") {
        Command::new(var("CXX").unwrap_or("c++".to_string()))
    } else {
        let mut zig = Command::new("zig");
        zig.args(["c++", "-target", &system(&target)]);
        zig
    };
    if is_mac {
        compiler.args(["-arch", if target.starts_with("aarch64") { "arm64" } else { "x86_64" }]);
    }
    if !target.contains("windows") {
        compiler.arg("-fPIC");
    }
    // {{C++ の実行時の部品を使わない。使うなら、この行を消して volund.toml の [build] に linker = "system"|the runtime of C++ is not used. To use it, delete this line and set linker = "system" under [build] in volund.toml}}
    compiler.args(["-fno-exceptions", "-fno-rtti"]);
    // {{-ffp-contract=off：掛け算と足し算を 1 つにまとめさせない。まとめると、CPU によって音が変わる|-ffp-contract=off: a multiplication and an addition are not joined into one, which would sound different on some CPUs}}
    compiler.args(["-std=c++20", "-O2", "-Wall", "-Wextra", "-ffp-contract=off", "-c", "src/core.cpp", "-o", &format!("{out}/core.o")]);
    run(&mut compiler);
    println!("cargo::rustc-link-arg={out}/core.o");
    println!("cargo::rerun-if-changed=src");
    println!("cargo::rerun-if-changed=build/core.h");
    println!("cargo::rerun-if-env-changed=CXX");
}

/// {{Rust の相手の名前を、zig の名前にする。Windows は、zig がヘッダーを持っている gnu で作る（できる物は同じ形）|Turns the name of a system in Rust into the one in zig. For Windows it is gnu, whose headers zig has (the object has the same form)}}
fn system(target: &str) -> String {
    let cpu = target.split('-').next().unwrap();
    let os = if target.contains("windows") { "windows-gnu" } else if target.contains("apple") { "macos.11.0" } else { "linux-gnu" };
    format!("{cpu}-{os}")
}

fn run(command: &mut Command) {
    let name = command.get_program().to_string_lossy().into_owned();
    let help = if name == "zig" { "{{。zig を入れる|. Install zig}}: https://ziglang.org/download/" } else { "" };
    match command.status() {
        Ok(status) if status.success() => {}
        Ok(_) => std::process::exit(1), // {{理由は、上に出ている|the reason is shown above}}
        Err(e) => panic!("{name} {{を動かせない|cannot be run}}: {e}{help}"),
    }
}
