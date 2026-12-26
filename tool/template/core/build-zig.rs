//! {{src/core.zig を組み立てる。cargo が、製品の前に動かす。ファイルを足す、設定を変えるなど、自由に直してよい|Compiles src/core.zig. Cargo runs this before the product. It is yours to change: more files, other flags}}

use std::env::var;
use std::fs::File;
use std::process::Command;

fn main() {
    let (out, target) = (var("OUT_DIR").unwrap(), system(&var("TARGET").unwrap()));
    // {{build/core.h を zig に訳す。@import("volund") で読める。-lc で、このパソコンのでなく zig のヘッダーを使う|build/core.h in zig, which @import("volund") reads. With -lc it takes the headers of zig and not those of this computer}}
    let header = format!("{out}/volund.zig");
    run(Command::new("zig").args(["translate-c", "build/core.h", "-lc", "-target", &target]).stdout(File::create(&header).unwrap()));
    run(Command::new("zig")
        .args(["build-obj", "-O", "ReleaseFast", "-fPIC", "-target", &target, "--dep", "volund", "-Mroot=src/core.zig"])
        .args([format!("-Mvolund={header}"), format!("-femit-bin={out}/core.o")]));
    println!("cargo::rustc-link-arg={out}/core.o");
    println!("cargo::rerun-if-changed=src");
    println!("cargo::rerun-if-changed=build/core.h");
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
