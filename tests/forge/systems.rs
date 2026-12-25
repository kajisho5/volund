//! Can this computer alone build for every OS (--target)? The files are read directly here, without any tools

use super::{BENT, NAME, SOURCE, Shop, symlink};
use crate::scene::{Scene, replaced};
use crate::value::Value;
use crate::{finish, only, text, texts, told};
use std::fs;
use std::path::Path;

/// The name of the target, and the files that are read there. CLAP and VST3
const PLACES: [(&str, &str, &str); 5] = [
    ("windows", ".clap", ".vst3/Contents/x86_64-win/@.vst3"),
    ("windows-arm", ".clap", ".vst3/Contents/arm64-win/@.vst3"),
    ("macos", ".clap/Contents/MacOS/@", ".vst3/Contents/MacOS/@"),
    ("linux", ".clap", ".vst3/Contents/x86_64-linux/@.so"),
    ("linux-arm", ".clap", ".vst3/Contents/aarch64-linux/@.so"),
];

fn read(at: &Scene, target: &str) -> Vec<u8> {
    let (_, clap, vst3) = PLACES.into_iter().find(|place| place.0 == target).unwrap();
    let [clap, vst3] = [clap, vst3].map(|end| fs::read(at.path(&format!("build/{target}/{NAME}{}", end.replace('@', NAME)))).unwrap());
    assert!(clap == vst3, "{target}");
    let au = at.path(&format!("build/{target}/{NAME}.component/Contents/MacOS/{NAME}"));
    assert!(if target == "macos" { fs::read(au).unwrap() == clap } else { !au.exists() });
    clap
}

// ---- How to read the files ----

/// One finished library: the number of the CPU, the names visible outside, the libraries it borrows
#[derive(Debug, PartialEq)]
struct Library {
    cpu: u32,
    shows: Vec<String>,
    borrows: Vec<String>,
}

fn number(data: &[u8], at: usize, size: usize) -> usize {
    data[at..at + size].iter().rev().fold(0, |sum, byte| sum << 8 | usize::from(*byte))
}
fn name(data: &[u8], at: usize) -> String {
    data[at..].iter().take_while(|byte| **byte != 0).map(|byte| char::from(*byte)).collect()
}

fn windows(d: &[u8]) -> Library {
    let four = |at| number(d, at, 4);
    let head = four(0x3c);
    assert_eq!(&d[head..head + 4], b"PE\0\0");
    let (count, top) = (number(d, head + 6, 2), head + 24 + number(d, head + 20, 2));
    assert_eq!((number(d, head + 22, 2) & 0x2000 != 0, number(d, head + 24, 2)), (true, 0x20b)); // a DLL, 64-bit
    let place = |rva: usize| {
        let section = (0..count).map(|i| top + 40 * i).find(|at| (four(at + 12)..four(at + 12) + four(at + 8)).contains(&rva)).unwrap();
        rva - four(section + 12) + four(section + 20)
    };
    let table = |i: usize| place(four(head + 24 + 112 + 8 * i));
    let shows = table(0);
    let names = place(four(shows + 32));
    let borrows = (0..).map(|i| table(1) + 20 * i).take_while(|at| four(at + 12) != 0);
    Library {
        cpu: number(d, head + 4, 2) as u32,
        shows: (0..four(shows + 24)).map(|i| name(d, place(four(names + 4 * i)))).collect(),
        borrows: borrows.map(|at| name(d, place(four(at + 12)))).collect(),
    }
}

fn macos(d: &[u8]) -> Library {
    let four = |at| number(d, at, 4);
    assert_eq!((four(0), four(12)), (0xfeed_facf, 6)); // 64-bit, a library
    let (mut shows, mut borrows, mut at) = (Vec::new(), Vec::new(), 32);
    for _ in 0..four(16) {
        match four(at) {
            2 => {
                let (symbols, names) = (four(at + 8), four(at + 16));
                let mine = (0..four(at + 12)).map(|i| symbols + 16 * i).filter(|at| d[at + 4] & 1 != 0 && d[at + 4] & 0xe != 0);
                shows = mine.map(|at| name(d, names + four(at))).collect();
            }
            0xc => borrows.push(name(d, at + four(at + 8))),
            0xd => assert_eq!(name(d, at + four(at + 8)), "@rpath/com.example.first-blade"),
            0x32 => assert_eq!((four(at + 8), four(at + 12)), (1, 11 << 16)), // from macOS 11
            _ => {}
        }
        at += four(at + 4);
    }
    shows.sort();
    Library { cpu: four(4) as u32, shows, borrows }
}

fn linux(d: &[u8]) -> Library {
    let eight = |at| number(d, at, 8);
    assert_eq!((&d[..5], number(d, 16, 2)), (&b"\x7fELF\x02"[..], 3));
    let sections: Vec<usize> = (0..number(d, 60, 2)).map(|i| eight(40) + 64 * i).collect();
    let one = |kind: usize| *sections.iter().find(|at| number(d, **at + 4, 4) == kind).unwrap();
    let (symbols, dynamic) = (one(11), one(6));
    let names = eight(sections[number(d, symbols + 40, 4)] + 24);
    let rows = |section: usize, size: usize| (0..eight(section + 32) / size).map(move |i| eight(section + 24) + size * i);
    let mut shows: Vec<_> = rows(symbols, 24).filter(|at| number(d, at + 6, 2) != 0).map(|at| name(d, names + number(d, at, 4))).collect();
    shows.sort();
    let borrows = rows(dynamic, 16).filter(|at| eight(*at) == 1).map(|at| name(d, names + eight(at + 8)));
    Library { cpu: number(d, 18, 2) as u32, shows, borrows: borrows.collect() }
}

/// The newest version of glibc it needs
fn newest_glibc(d: &[u8]) -> u32 {
    let found = d.windows(8).enumerate().filter(|(_, part)| *part == b"GLIBC_2.").map(|(i, _)| name(d, i + 8));
    found.map(|text| text.split('.').next().unwrap().parse().unwrap()).max().unwrap()
}

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}
fn library(cpu: u32, shows: &[&str], borrows: &[&str]) -> Library {
    Library { cpu, shows: strings(shows), borrows: strings(borrows) }
}

// ---- Building ----

/// Makes the product use all the math functions. Those of the OS are not in the list for linking, so if VOLUND lacks even one, it does not link
fn use_every_function(shop: &Shop) {
    let one = "x.sin() + x.cos() + (x + 1.0).sin() + (x + 2.0).cos() + x.tan() + x.asin() + x.acos() + x.atan() + x.atan2(y) + x.sinh() + x.cosh() + x.tanh() \
               + x.asinh() + x.acosh() + x.atanh() + x.exp() + x.exp2() + x.exp_m1() + x.ln() + x.log2() + x.log10() + x.ln_1p() + x.powf(y) + T::powf(10.0, x) \
               + T::powf(2.0, x) + x.powi(y as i32) + x.cbrt() + x.hypot(y) + x.mul_add(y, x) + x % y + x.floor() + x.ceil() + x.round() + x.trunc() + x.round_ties_even()";
    let both = ["f32", "f64"].map(|float| format!("\nfn {float}_all(x: {float}, y: {float}) -> {float} {{\n    {}\n}}\n", one.replace("T::", &format!("{float}::")))).concat();
    let source = replaced(&shop.text(SOURCE), BENT, "f32_all(x, 0.3) + f64_all(x.into(), 0.3) as f32");
    shop.put(SOURCE, source + &both);
}

/// When linking with the tools of this computer, the functions of the OS would link too. Even so, those of VOLUND are used
#[test]
fn math_with_the_linker_of_this_computer() {
    let shop = Shop::new();
    use_every_function(&shop);
    shop.put("volund.toml", shop.text("volund.toml") + "\n[build]\nlinker = \"system\"\n");
    for debug in [None, Some("--debug")] {
        let args: Vec<&str> = ["forge", "--format", "clap"].into_iter().chain(debug).collect();
        shop.json(&args, 0);
        let made = shop.path(&format!("build/{}{NAME}.clap", debug.map_or("", |_| "debug/")));
        let borrowed = finish(shop.command("nm").args(["-D", "--undefined-only"]).arg(made)).out;
        let names: Vec<&str> = borrowed.lines().filter_map(|line| line.split_whitespace().last()).map(|name| name.split('@').next().unwrap()).collect();
        assert!(names.contains(&"free"), "{names:?}");
        let is_from = |name: &&&str| ["sin", "cos", "tan", "exp", "log", "pow", "cbrt", "hypot", "fma", "floor", "ceil", "round", "trunc", "rint", "nearby"].iter().any(|part| name.contains(part));
        assert_eq!(names.iter().filter(is_from).collect::<Vec<_>>(), Vec::<&&str>::new());
    }
}

#[test]
fn every_system_from_here() {
    let shop = Shop::new();
    use_every_function(&shop);
    let data = shop.json(&["forge", "--target", "all"], 0);
    assert_eq!(texts(data.at("skipped").list(), "code"), Vec::<&str>::new());
    assert_eq!(text(data.at("files"), "macos/au"), format!("build/macos/{NAME}.component"));
    for (target, clap, _) in PLACES {
        let end = if clap.contains('/') { ".clap" } else { clap };
        assert_eq!(text(data.at("files"), &format!("{target}/clap")), format!("build/{target}/{NAME}{end}"));
    }

    let entries = ["GetPluginFactory", "InitDll", "ExitDll", "clap_entry"];
    for (target, cpu) in [("windows", 0x8664), ("windows-arm", 0xaa64)] {
        let mut made = windows(&read(&shop, target));
        // all of them come with Windows (user32, gdi32 and advapi32 are for the window). The Visual C++ runtime is not needed
        const OWN: [&str; 9] = [
            "kernel32.dll", "ntdll.dll", "ucrtbase.dll", "api-ms-win-core-synch-l1-2-0.dll", "user32.dll", "gdi32.dll", "advapi32.dll", "shell32.dll", "ole32.dll",
        ];
        made.borrows.retain(|name| !OWN.contains(&&**name));
        let mut shows = entries;
        shows.sort_unstable();
        assert_eq!(made, library(cpu, &shows, &[]), "{target}");
    }

    let both = read(&shop, "macos");
    let big = |at: usize| both[at..at + 4].iter().fold(0, |sum, byte| sum << 8 | usize::from(*byte));
    assert_eq!((big(0), big(4)), (0xcafe_babe, 2));
    for (i, cpu) in [(0, 0x0100_0007), (1, 0x0100_000c)] {
        let (at, size) = (big(8 + 20 * i + 8), big(8 + 20 * i + 12));
        assert_eq!((big(8 + 20 * i), at % (1 << big(8 + 20 * i + 16))), (cpu, 0));
        let shows = ["_GetPluginFactory", "_bundleEntry", "_bundleExit", "_clap_entry", "_volund_au_factory"];
        assert_eq!(macos(&both[at..at + size]), library(cpu as u32, &shows, &["/usr/lib/libSystem.B.dylib"]));
    }

    for (target, cpu) in [("linux", 62), ("linux-arm", 183)] {
        let data = read(&shop, target);
        let mut made = linux(&data);
        // all of them have been in Linux since 2012
        made.borrows.retain(|name| !["libc.so.6", "libm.so.6", "libdl.so.2", "libpthread.so.0", "libgcc_s.so.1"].contains(&&**name) && !name.starts_with("ld-linux"));
        assert_eq!(made, library(cpu, &["GetPluginFactory", "ModuleEntry", "ModuleExit", "clap_entry"], &[]), "{target}");
        assert!(newest_glibc(&data) <= 17, "{target}");
    }

    // with or without a target, the result for this computer is the same
    let here = if cfg!(target_arch = "aarch64") { "linux-arm" } else { "linux" };
    assert!(shop.ok(&[])[0].as_deref() == Some(&read(&shop, here)));

    // built in another folder, it is the same
    let folder = Scene { root: shop.parent.path("べつの 所") };
    fs::create_dir(&folder.root).unwrap();
    let other = super::product(&folder);
    other.put(SOURCE, shop.text(SOURCE));
    other.json(&["forge", "--target", "windows", "macos", "--format", "clap", "vst3", "au"], 0);
    for target in ["windows", "macos"] {
        assert!(read(&other, target) == read(&shop, target), "{target}");
    }
    assert!(!other.path("build/linux").exists());

    shop.json(&["forge", "--clean", "--debug", "--target", here], 0);
    assert_eq!((shop.path("build/windows").exists(), shop.path(&format!("build/debug/{here}/{NAME}.clap")).exists()), (false, true));
}

/// When the standard library uses a name that is not in the list (a newer Rust). Here a crate named alloc plays that part
#[test]
fn a_name_the_list_does_not_have() {
    let shop = Shop::new();
    let outside = "unsafe extern \"C\" {\n    fn a64l(text: *const u8) -> i64;\n}\npub fn one() -> f32 {\n    unsafe { a64l(c\"/\".as_ptr().cast()) as f32 }\n}\n";
    shop.put("alloc/Cargo.toml", "[package]\nname = \"alloc\"\nedition = \"2024\"\n");
    shop.put("alloc/src/lib.rs", outside);
    shop.put("Cargo.toml", replaced(&shop.text("Cargo.toml"), "[dependencies]", "[dependencies]\nalloc = { path = \"alloc\" }"));
    shop.put(SOURCE, replaced(&shop.text(SOURCE), BENT, "x * alloc::one()"));
    for _ in 0..2 {
        let data = shop.json(&["forge"], 0);
        let problem = only(&data);
        assert_eq!((text(problem, "severity"), text(problem, "found")), ("warning", "a64l"));
    }
    let made = shop.path(&format!("build/{NAME}.clap"));
    assert!(finish(shop.command("nm").args(["-D", "--undefined-only"]).arg(&made)).out.contains(" a64l\n"));
    shop.json(&["temper", "--only", "S01"], 0);
    shop.put(SOURCE, replaced(&shop.text(SOURCE), " * alloc::one()", ""));
    assert_eq!(shop.json(&["forge"], 0).at("problems").list().len(), 0); // no longer used
}

/// For fixed numbers, the compiler may do the math in advance with the functions of the computer that builds. The sound would then change with that computer.
/// For the numbers here, the last digit of the answer differs from the sinh of Linux. If it differs, a panic stops the sound and the check fails
#[test]
fn math_of_fixed_numbers() {
    let shop = Shop::new();
    let sums = [0.5625, 0.625, 0.9375, 1.375, 1.625, 1.6875, 1.75, 1.8125].map(|x| format!("assert_eq!({x}_f64.sinh(), std::hint::black_box({x}_f64).sinh()); ")).concat();
    shop.put(SOURCE, replaced(&shop.text(SOURCE), BENT, &format!("{{ {sums}{BENT} }}")));
    shop.json(&["forge", "--format", "clap"], 0);
    shop.json(&["temper", "--only", "S01"], 0);
}

// ---- Missing tools ----

/// A copy of real. The contents are links, so it takes no space. It only has the standard library for this computer
fn small_rust(real: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for from in fs::read_dir(real).unwrap().map(|one| one.unwrap().path()) {
        let name = from.file_name().unwrap().to_str().unwrap();
        let is_other = to.ends_with("rustlib") && from.is_dir() && !name.starts_with(std::env::consts::ARCH) || name.contains("windows") || name.contains("apple");
        if is_other || ["share", "etc", "src"].contains(&name) {
            continue;
        }
        if from.is_dir() {
            small_rust(&from, &to.join(name));
        } else if fs::hard_link(&from, to.join(name)).is_err() {
            fs::copy(&from, to.join(name)).unwrap();
        }
    }
}

#[test]
fn a_rust_without_the_other_systems() {
    let shop = Shop::new();
    let from = |command: &str| finish(shop.command("sh").args(["-c", command])).out.trim().to_string();
    let rust = shop.path("小さい Rust");
    small_rust(Path::new(&from("rustc --print sysroot")), &rust);
    symlink(from("command -v git"), rust.join("bin/git")).unwrap();
    let forge = |words: &[&str], code: i32| -> Value {
        let mut command = shop.volund(&[&["forge", "--json"], words].concat());
        told(command.env("PATH", rust.join("bin")).env("CARGO_HOME", &rust), code)
    };
    // neither the place of Rust nor added components (such as the source of the standard library) change what is made
    let made = shop.ok(&[]);
    forge(&["--clean"], 0);
    assert!(shop.made("build") == made);

    let data = forge(&["--target", "windows", "macos"], 3);
    let lost = "x86_64-pc-windows-msvc x86_64-apple-darwin aarch64-apple-darwin";
    assert_eq!((text(only(&data), "found"), text(only(&data), "fix")), (lost, &*format!("rustup target add {lost}")));
    fs::remove_dir_all(rust.join(format!("lib/rustlib/{}-unknown-linux-gnu/bin", std::env::consts::ARCH))).unwrap();
    shop.put(SOURCE, shop.louder());
    let data = forge(&[], 3);
    assert_eq!(text(only(&data), "found"), "linker `rust-lld` not found");
    assert!(text(only(&data), "fix").contains("linker = \"system\""));
}
