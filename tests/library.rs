//! The library for other languages (docs/spec.md, chapter 24), with real compilers. The sound of each part is checked in src/tests/library.rs,
//! and how the names are changed in tool/tests/archive.rs

use crate::scene::{SPEC, Scene, between};
use crate::{finish, only, text};
use std::process::Command;

/// The sound of examples/library, as src/tests/library.rs has it from a product
const NOTE: &str = include_str!("library/note.txt");

/// What a program wrote is that sound. `head` is the number of bytes in front of it
fn is_the_note(scene: &Scene, file: &str, head: usize) {
    let bytes = std::fs::read(scene.path(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    let number = bytes[head..].iter().fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| (sum ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3));
    assert_eq!(format!("{number:016x}"), NOTE.trim(), "{file}");
    std::fs::remove_file(scene.path(file)).unwrap();
}
fn works(command: &mut Command) -> String {
    let done = finish(command);
    assert_eq!(done.code, Some(0), "{command:?}\n{}{}", done.out, done.err);
    done.out
}
fn is_there(scene: &Scene, program: &str) -> bool {
    scene.command(program).arg("--version").output().is_ok_and(|done| done.status.success())
}

/// One build, and everything that can use it on this computer
#[test]
fn every_language_makes_the_same_sound() {
    let scene = Scene::new();
    let data = scene.json(&["library"], 0);
    assert_eq!(data.at("problems").list(), []);
    let system = text(&data, "summary").rsplit(' ').next().unwrap(); // "… for linux"
    let [header, shared, fixed] = ["header", &format!("{system}/shared"), &format!("{system}/static")].map(|kind| text(data.at("files"), kind).to_string());
    assert_eq!(scene.text(&header), include_str!("../tool/library.h"));
    assert_eq!(scene.files("build/library").len(), if cfg!(windows) { 4 } else { 3 });
    for (name, text) in [("note.cpp", include_str!("../examples/library/note.cpp")), ("note.py", include_str!("../examples/library/note.py")), ("note.swift", include_str!("../examples/library/note.swift"))] {
        scene.put(name, text);
    }

    // built into a program that has its own math functions, and its own standard library of Rust
    scene.put("own.rs", include_str!("library/own.rs"));
    let place = scene.path(&fixed).parent().unwrap().to_str().unwrap().to_string();
    for way in if cfg!(windows) { &["own", "shared"][..] } else { &["own"] } {
        // by its name alone, the linker of macOS takes the one that is loaded, which is in the same folder
        let from = if *way == "own" { format!("-Clink-arg={}", scene.path(&fixed).display()) } else { format!("-Lnative={place}") };
        works(scene.command("rustc").args(["--edition", "2024", "-O", "own.rs", "--cfg", way, &from, "-o", &format!("{place}/{way}.exe")]));
        assert_eq!(works(&mut scene.command(format!("{place}/{way}.exe"))).trim(), "42 42 42 42");
        is_the_note(&scene, "note.raw", 0);
    }

    // Python loads it
    let python = ["python3", "python"].into_iter().find(|name| is_there(&scene, name)).expect("this test needs Python");
    works(scene.command(python).args(["note.py", &shared]));
    is_the_note(&scene, "note.wav", 44);

    // Swift and C++, built in and loaded
    if is_there(&scene, "swiftc") {
        works(scene.command("swiftc").args(["note.swift", "-import-objc-header", &header, &fixed, "-o", "swift"]));
        works(&mut scene.command(scene.path("swift")));
        is_the_note(&scene, "note.wav", 44);
    }
    if cfg!(unix) {
        // C, with the example of the specification
        scene.put("example.c", between(between(SPEC, "\n## 24. ", "\n- Whole programs"), "```c\n", "```"));
        works(scene.command("cc").args(["-std=c99", "-Wall", "-Wextra", "-pedantic", "-Werror", "-fsyntax-only", "-I", "build/library", "example.c"]));
        for library in [&fixed, &shared] {
            works(scene.command("c++").args(["-std=c++17", "-Wall", "-Wextra", "-Werror", "-I", "build/library", "note.cpp", library, "-o", "cpp", &format!("-Wl,-rpath,{place}")]));
            scene.put("elsewhere/here", ""); // where it is started does not matter
            works(scene.command(scene.path("cpp")).current_dir(scene.path("elsewhere")));
            is_the_note(&scene, "elsewhere/note.wav", 44);
        }
    }
}

#[test]
fn a_system_that_does_not_exist() {
    let data = Scene::new().json(&["library", "--target", "beos"], 2);
    assert!(text(only(&data), "title").starts_with("--target cannot be beos; use one of windows "));
}
