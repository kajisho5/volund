//! The parts for linking for every OS with Rust alone (tool/kit.rs). Whether a real linker can read them is checked by tests/forge/systems.rs

use super::scene::Scene;
use crate::kit::{Kit, NAMES, TARGETS, Target, WINDOWS_FILES, cpu, is_math, learn, prepare, universal};
use crate::source;
use std::collections::HashSet;
use std::fs;

const LISTS: [(&str, &str); 3] =
    [("windows", include_str!("../kit/windows.txt")), ("macos", include_str!("../kit/macos.txt")), ("linux", include_str!("../kit/linux.txt"))];

/// If one name is in 2 places, nobody knows which one it is linked to
#[test]
fn each_name_is_in_one_place() {
    for (os, list) in LISTS {
        for arch in ["x86_64", "aarch64"] {
            let (mut seen, mut is_mine) = (HashSet::new(), false);
            for line in list.lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
                if let Some(title) = line.strip_suffix(':') {
                    let only = ["x86_64", "aarch64"].into_iter().find(|name| title.ends_with(name) && (os == "macos" || title.contains(' ')));
                    is_mine = only.is_none_or(|only| only == arch);
                    continue;
                }
                assert!(line.starts_with("    ") && line.chars().count() <= 145, "{os}: {line}");
                for name in line.split_whitespace().filter(|_| is_mine) {
                    assert!(name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_$".contains(&b)) && seen.insert(name), "{os} {arch}: {name}");
                }
            }
            assert!(seen.len() > 150, "{os} {arch}: {}", seen.len());
            // the math functions of the OS are not used. Every name also has one for f32 (with f at the end) and one with the underscore of the Mac
            let math = ["sin", "cosf", "__sincos_stret", "_powf", "fmaf", "floor", "roundf", "exp10", "tgammaf", "lgamma_r"];
            assert_eq!(seen.iter().find(|name| math.contains(name) || is_math(name)), None, "{os} {arch}");
        }
    }
}

/// The linker looks for a file for every library that VOLUND names, and it has to be in the parts
#[test]
fn every_library_that_volund_names() {
    let mut named = HashSet::new();
    for (path, text) in source::files().filter(|(path, _)| path.contains("win") || path.starts_with("runtime/")) {
        let text = std::str::from_utf8(text).unwrap();
        for part in text.split("#[link(name = \"").skip(1) {
            let name = part.split('"').next().unwrap();
            assert!(WINDOWS_FILES.contains(&name), "{path}: {name}.lib is not in WINDOWS_FILES");
            assert!(LISTS[0].1.contains(&format!("\n{name}.dll:\n")), "{path}: {name}.dll is not in windows.txt");
            named.insert(name);
        }
    }
    assert!(named.len() >= 4, "{named:?}");
}

#[test]
fn targets() {
    assert_eq!(NAMES, ["windows", "windows-arm", "macos", "linux", "linux-arm", "all"]);
    let here = Target::here().unwrap();
    assert!(here.os == std::env::consts::OS && here.suffix() == std::env::consts::DLL_SUFFIX);
}

/// Tells files for another OS or CPU apart before opening them
#[test]
fn files_for_other_systems() {
    let elf = |machine: u16| [&b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x03\0"[..], &machine.to_le_bytes()].concat();
    let pe = |machine: u16| {
        let mut head = vec![0; 0x80];
        (head[0], head[1], head[0x3c]) = (b'M', b'Z', 0x80);
        [head, b"PE\0\0".to_vec(), machine.to_le_bytes().to_vec()].concat()
    };
    let mach = [0xcf, 0xfa, 0xed, 0xfe, 7, 0, 0, 1].to_vec();
    let files = [("windows", pe(0x8664)), ("windows-arm", pe(0xaa64)), ("macos", [vec![0xca, 0xfe, 0xba, 0xbe], vec![0; 28]].concat()), ("macos", mach), ("linux", elf(62)), ("linux-arm", elf(183))];
    for target in &TARGETS {
        for (name, head) in &files {
            assert_eq!(target.is_foreign(head), *name != target.name, "{} looks at one for {name}", target.name);
        }
        assert!(target.is_foreign(&elf(40)) && target.is_foreign(&pe(0x14c))); // for 32 bits
        assert!([&b""[..], b"#!/bin/sh", b"\x7fEL"].into_iter().all(|head| !target.is_foreign(head))); // not known until it is opened
    }
}

/// The parts are written only when they have changed. Once written, they make cargo build again
#[test]
fn parts_for_the_linker() {
    let scene = Scene::new();
    for triple in TARGETS.iter().flat_map(|target| target.triples) {
        let folder = scene.path(triple);
        let first = prepare(&folder, triple).unwrap();
        assert!(first.is_new && first.flags[0] == "-Clinker=rust-lld" && first.flags.iter().any(|flag| flag.contains(folder.to_str().unwrap())));
        assert_eq!(prepare(&folder, triple).unwrap(), Kit { is_new: false, ..first });
        let has = |name: &str| fs::read_dir(&folder).unwrap().any(|one| fs::read(one.unwrap().path()).unwrap().windows(name.len()).any(|part| part == name.as_bytes()));
        assert!(!has("NtBrandNew") && !has("brand_new"));
        let listed = if triple.contains("windows") { "CloseHandle" } else if triple.contains("apple") { "_free" } else { "free" };
        fs::write(folder.join("more.txt"), format!("NtBrandNew\n{listed}\nbrand_new\n")).unwrap();
        let more = prepare(&folder, triple).unwrap();
        assert_eq!((more.is_new, more.guessed), (true, vec!["NtBrandNew".to_string(), "brand_new".to_string()])); // what is in the list now is no longer guessed
        assert!(has("NtBrandNew\0ntdll.dll") == triple.contains("windows") && has("brand_new"));
    }
}

/// Only names that the standard library uses are added. A typing mistake in a product stays an error
#[test]
fn names_from_the_messages() {
    let scene = Scene::new();
    let learned = |name: &str, text: &str| {
        let folder = scene.path(name);
        (learn(&folder, text).unwrap(), learn(&folder, text).unwrap(), fs::read_to_string(folder.join("more.txt")).unwrap_or_default())
    };
    let linux = "rust-lld: error: undefined symbol: statx2
>>> referenced by std.cf5ed8c40caa2925-cgu.0
>>>               std-9ebf.std.cf5ed8c40caa2925-cgu.0.rcgu.o:(std::fs::metadata) in archive /r/lib/rustlib/x86_64-unknown-linux-gnu/lib/libstd-9ebf.rlib

rust-lld: error: undefined symbol: missing
>>> referenced by lib.rs:3 (src/lib.rs:3)
>>>               first_blade.first_blade.2126-cgu.0.rcgu.o:(<first_blade::FirstBlade as volund::effect::Effect>::process)";
    let macos = "rust-lld: error: undefined symbol: __Unwind_New
>>> referenced by gcc.rs:73 (library/panic_unwind/src/gcc.rs:73)
>>>               /r/lib/rustlib/aarch64-apple-darwin/lib/libpanic_unwind-e983.rlib(panic_unwind-e983.cgu.0.rcgu.o):(symbol __RNvCs6d+0x70)";
    let windows = "lld-link: error: undefined symbol: __declspec(dllimport) GetNewThing
>>> referenced by /rustc/20dd/library\\std\\src\\sys.rs:279
>>>               libstd-0bf9.rlib(std-0bf9.cgu.0.rcgu.o):(std::sys::new)
>>> referenced 3 more times";
    assert_eq!(learned("a", linux), (true, false, "statx2".to_string()));
    assert_eq!(learned("b", macos), (true, false, "__Unwind_New".to_string()));
    assert_eq!(learned("c", windows), (true, false, "GetNewThing".to_string()));
    assert_eq!(learned("d", linux.split_once("\n\n").unwrap().1), (false, false, String::new()));
}

/// A macOS file that holds the ones for 2 kinds of CPU
#[test]
fn two_kinds_of_mac() {
    let part = |kind: [u32; 2], size: usize| [&0xfeed_facf_u32.to_le_bytes()[..], &kind[0].to_le_bytes(), &kind[1].to_le_bytes(), &vec![7; size]].concat();
    // A program for x86-64 has a bit more in its kind than a plugin has. macOS does not start it unless the list at the front says the same
    let kinds = [[0x0100_0007, 0x8000_0003], [0x0100_000c, 0]];
    let parts = [part(kinds[0], 20_000), part(kinds[1], 5)];
    let macos = TARGETS.iter().find(|target| target.name == "macos").unwrap();
    let both = universal(macos, parts.to_vec());
    assert_eq!(universal(macos, vec![vec![1, 2]]), [1, 2]);
    let number = |i: usize| u32::from_be_bytes(both[4 * i..4 * i + 4].try_into().unwrap());
    assert_eq!((number(0), number(1)), (0xcafe_babe, 2));
    for (i, at) in [(0, 1 << 14), (1, 3 << 14)] {
        let size = parts[i].len();
        assert_eq!([2, 3, 4, 5, 6].map(|n| number(5 * i + n)), [kinds[i][0], kinds[i][1], at, size as u32, 14]);
        assert!(both[at as usize..at as usize + size] == parts[i]);
    }
    // a static library does not say its kind at the front
    let both = universal(macos, vec![b"!<arch>\n, 1".to_vec(), b"!<arch>\n, 2".to_vec()]);
    assert_eq!([2, 3, 7, 8].map(|i| u32::from_be_bytes(both[4 * i..4 * i + 4].try_into().unwrap())), [0x0100_0007, 3, 0x0100_000c, 0]);
    assert_eq!(cpu("aarch64-apple-darwin"), "aarch64");
}
