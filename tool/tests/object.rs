//! Names in object files (tool/object.rs). tests/suite.rs joins such files for real, on the systems that have a compiler of C

use crate::object::Object;
use std::collections::BTreeSet;
use std::process::Command;

/// One function that others can use, one that only this file uses, and two that are somewhere else
const SOURCE: &str = "#![no_std]
unsafe extern \"C\" { fn helper(x: f32) -> f32; fn outside(x: f32) -> f32; }
#[inline(never)] fn hidden(x: f32) -> f32 { unsafe { outside(x) + 1.0 } }
#[unsafe(no_mangle)] pub extern \"C\" fn volund_core_entry(x: f32) -> f32 { unsafe { helper(hidden(x)) } }
#[unsafe(no_mangle)] pub extern \"C\" fn run(x: f32) -> f32 { x }
";

/// What a compiler makes of it for each system. The tests of forge need the same standard libraries
fn objects() -> Vec<(&'static str, Vec<u8>)> {
    let scene = super::Scene::new();
    scene.put("one.rs", SOURCE);
    let systems = ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu", "x86_64-apple-darwin", "aarch64-apple-darwin", "x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"];
    let make = |system: &'static str| {
        let (from, to) = (scene.path("one.rs"), scene.path("one.o"));
        let done = Command::new("rustc").args(["--crate-type=lib", "--emit=obj", "-Cpanic=abort", "-O", "-Ccodegen-units=1", "--target", system, "-o"]).arg(&to).arg(from).output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        (system, std::fs::read(to).unwrap())
    };
    systems.map(make).into()
}
fn names(data: &[u8]) -> BTreeSet<String> {
    let object = Object::read(data).unwrap();
    let all = object.names().map(|name| String::from_utf8(object.plain(name).to_vec()).unwrap());
    all.filter(|name| !name.starts_with("__real@")).collect() // on Windows, a fixed number is named after its value
}

/// What is made here and what is used from another file of the same product get the new beginning. What comes from elsewhere keeps its name
#[test]
fn every_system() {
    for (system, data) in objects() {
        assert_eq!(names(&data), ["run", "volund_core_entry"].map(str::to_string).into(), "{system}");
        let front = if system.contains("apple") { "_" } else { "" };
        let all = ["volund_core_entry", "run", "helper"].map(|name| format!("{front}{name}").into_bytes()).into();
        let new = Object::read(&data).unwrap().renamed(&all, "volund_p3_").unwrap();
        assert_eq!(names(&new), ["volund_p3_run", "volund_p3_volund_core_entry"].map(str::to_string).into(), "{system}");
        let has = |name: &str| {
            let name = format!("{front}{name}\0");
            new.windows(name.len()).any(|part| part == name.as_bytes())
        };
        assert!(has("volund_p3_helper") && !has("volund_p3_outside"), "{system}");
        // doing nothing changes no name, and it can be done again
        assert_eq!(names(&Object::read(&new).unwrap().renamed(&BTreeSet::new(), "x").unwrap()), names(&new));
    }
}

/// A file that is cut off or damaged is refused, and never crashes the tool
#[test]
fn damaged() {
    assert!([&b"!<arch>\n"[..], b"BC\xc0\xde", b"", &[0; 64]].iter().all(|data| Object::read(data).is_none()));
    for (_, data) in objects() {
        let all = BTreeSet::from([b"run".to_vec(), b"_run".to_vec()]);
        let try_it = |data: &[u8]| drop(Object::read(data).and_then(|object| object.renamed(&all, "p")));
        (0..data.len()).for_each(|long| try_it(&data[..long]));
        let mut wrong = data.clone();
        for i in 0..data.len() {
            for byte in [0, 0x7f, 0xff] {
                wrong[i] = byte;
                try_it(&wrong);
            }
            wrong[i] = data[i];
        }
    }
}
