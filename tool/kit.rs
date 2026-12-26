//! The parts for building the plug-ins of every system, from any computer, with Rust alone (docs/spec.md, chapter 13).
//!
//! The tool that joins machine code into one file (rust-lld) comes with Rust. All that is needed besides it is "the names of the functions of the system,
//! and where they are", so VOLUND keeps that list itself (tool/kit/) and writes it out in the form the linker reads.
//! So neither gcc nor Xcode nor Visual Studio is needed, nor a computer with that system. The result does not change with the tools that are installed either.
//! The parts with contents (such as the start of a DLL) are in src/platform/, which goes into the product

use crate::files::{self, Trouble};
use std::env::consts;
use std::fs;
use std::path::Path;

/// The names that can be chosen with --target
pub const NAMES: [&str; TARGETS.len() + 1] = {
    let mut names = ["all"; TARGETS.len() + 1];
    let mut i = 0;
    while i < TARGETS.len() {
        names[i] = TARGETS[i].name;
        i += 1;
    }
    names
};

/// A system to build for
#[derive(Debug, PartialEq)]
pub struct Target {
    pub name: &'static str,
    pub os: &'static str,
    /// The name in Rust for each CPU. For macOS, the 2 are put together into one file
    pub triples: &'static [&'static str],
}

pub const TARGETS: [Target; 5] = [
    Target { name: "windows", os: "windows", triples: &["x86_64-pc-windows-msvc"] },
    Target { name: "windows-arm", os: "windows", triples: &["aarch64-pc-windows-msvc"] },
    Target { name: "macos", os: "macos", triples: &["x86_64-apple-darwin", "aarch64-apple-darwin"] },
    Target { name: "linux", os: "linux", triples: &["x86_64-unknown-linux-gnu"] },
    Target { name: "linux-arm", os: "linux", triples: &["aarch64-unknown-linux-gnu"] },
];

impl Target {
    /// This computer
    pub fn here() -> Option<&'static Target> {
        TARGETS.iter().find(|target| target.os == consts::OS && target.triples.iter().any(|triple| cpu(triple) == consts::ARCH))
    }

    /// The end of the name of the library that is made
    pub fn suffix(&self) -> &'static str {
        match self.os {
            "windows" => ".dll",
            "macos" => ".dylib",
            _ => ".so",
        }
    }

    /// The end of the name of the program that is made
    pub fn program_suffix(&self) -> &'static str {
        if self.os == "windows" { ".exe" } else { "" }
    }

    /// Is the file for another system or CPU? head is the start of the file. false if it does not look like the file of a plug-in
    pub fn is_foreign(&self, head: &[u8]) -> bool {
        let number = |at: usize| head.get(at..at + 2).map_or(0, |two| u16::from_le_bytes([two[0], two[1]]));
        let (os, found) = match head {
            [0x7f, b'E', b'L', b'F', ..] => ("linux", number(18)),
            [b'M', b'Z', ..] => ("windows", number(usize::from(number(0x3c)) + 4)),
            [0xca, 0xfe, 0xba, 0xbe, ..] | [0xcf, 0xfa, 0xed, 0xfe, ..] => return self.os != "macos",
            _ => return false,
        };
        os != self.os || found != machine(self.os, cpu(self.triples[0]))
    }
}

/// The number of the CPU, written at the start of the file
fn machine(os: &str, cpu: &str) -> u16 {
    match (os, cpu) {
        ("windows", "x86_64") => 0x8664,
        ("windows", _) => 0xaa64,
        (_, "x86_64") => 62,
        _ => 183,
    }
}

pub fn cpu(triple: &str) -> &str {
    triple.split('-').next().unwrap_or_default()
}

// ---- The list of names ----

const WINDOWS: &str = include_str!("kit/windows.txt");
const MACOS: &str = include_str!("kit/macos.txt");
const LINUX: &str = include_str!("kit/linux.txt");

/// Names that do not go into the list. All of them are math functions, and the last digits of their answers differ between systems. The ones VOLUND has itself (src/math/) are used.
/// So if one of these names is left over, stopping without linking is right. The ones for f32 have an f at the end
const MATH: [&str; 38] = [
    "acos", "acosh", "asin", "asinh", "atan", "atan2", "atanh", "cbrt", "ceil", "cos", "cosh", "erf", "erfc", "exp", "exp10", "exp2", "expm1",
    "floor", "fma", "hypot", "lgamma", "lgamma_r", "log", "log10", "log1p", "log2", "nearbyint", "pow", "rint", "round", "roundeven", "sin",
    "sincos", "sinh", "tan", "tanh", "tgamma", "trunc",
];
pub fn is_math(name: &str) -> bool {
    let plain = name.trim_start_matches('_').trim_end_matches("_stret");
    MATH.contains(&plain) || plain.strip_suffix('f').is_some_and(|name| MATH.contains(&name)) || plain == "lgammaf_r"
}

/// What the standard library and VOLUND look for as files. Everything goes into kernel32, so the others can be empty
pub const WINDOWS_FILES: [&str; 13] =
    ["kernel32", "ntdll", "userenv", "ws2_32", "synchronization", "dbghelp", "user32", "gdi32", "advapi32", "shell32", "ole32", "avrt", "winmm"];
const MACOS_LIBRARY: &str = "/usr/lib/libSystem.B.dylib"; // all the functions of macOS are here

/// A heading, and the names below it
fn sections(list: &'static str) -> Vec<(&'static str, Vec<&'static str>)> {
    let mut all: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in list.lines().filter(|line| !line.starts_with('#')) {
        match (line.strip_suffix(':'), all.last_mut()) {
            (Some(title), _) => all.push((title, Vec::new())),
            (None, Some((_, names))) => names.extend(line.split_whitespace()),
            (None, None) => {}
        }
    }
    all
}

const MORE: &str = "more.txt"; // the names learned earlier by learn

fn learned(folder: &Path) -> Vec<String> {
    fs::read_to_string(folder.join(MORE)).unwrap_or_default().lines().map(str::to_string).collect()
}

/// The DLL likely to have a name that is not in the list. Functions of Windows begin with a capital, functions of C with a small letter or _
fn likely_dll(name: &str) -> &'static str {
    match name.as_bytes() {
        [b'N', b't', ..] | [b'R', b't', b'l', ..] => "ntdll.dll",
        [b'A'..=b'Z', ..] => "kernel32.dll",
        _ => "ucrtbase.dll",
    }
}

/// The parts that the linker reads
#[derive(Debug, Default, PartialEq)]
pub struct Kit {
    pub flags: Vec<String>,   // what to tell rustc
    pub is_new: bool,         // did it change since last time?
    pub guessed: Vec<String>, // names that are not in the list, whose place was guessed
}

/// Writes the parts that the linker reads into folder
pub fn prepare(folder: &Path, triple: &str) -> Result<Kit, Trouble> {
    let mut more = learned(folder);
    let mut wanted: Vec<(String, Vec<u8>)> = Vec::new();
    let is_x86 = cpu(triple) == "x86_64";
    let place = folder.display();
    let mut flags = vec!["-Clinker=rust-lld".to_string(), "--cfg=volund_kit".to_string()];
    if triple.contains("windows") {
        let mut names: Vec<(&str, &str)> = sections(WINDOWS).into_iter().flat_map(|(dll, names)| names.into_iter().map(move |name| (name, dll))).collect();
        more.retain(|name| !names.iter().any(|one| one.0 == name));
        names.extend(more.iter().map(|name| (name.as_str(), likely_dll(name))));
        let full = import_library(machine("windows", cpu(triple)), &names);
        wanted.extend(WINDOWS_FILES.map(|name| (format!("{name}.lib"), if name == "kernel32" { full.clone() } else { ARCHIVE.to_vec() })));
        flags.push("-Ctarget-feature=+crt-static".to_string()); // do not look for the Visual C++ runtime as a DLL
        flags.extend([format!("/LIBPATH:{place}"), "/NODEFAULTLIB".to_string(), "/ERRORLIMIT:0".to_string()].map(|word| format!("-Clink-arg={word}")));
    } else if triple.contains("apple") {
        let mine = |title: &str| title == "both" || title == cpu(triple);
        let mut names: Vec<&str> = sections(MACOS).into_iter().filter(|(title, _)| mine(title)).flat_map(|(_, names)| names).collect();
        more.retain(|name| !names.contains(&name.as_str()));
        names.extend(more.iter().map(String::as_str));
        let text = tbd(if is_x86 { "x86_64" } else { "arm64" }, &names);
        wanted.extend(["System", "c", "m"].map(|name| (format!("lib{name}.tbd"), text.clone().into_bytes())));
        flags.extend([format!("-L{place}"), "--error-limit=0".to_string()].map(|word| format!("-Clink-arg={word}")));
    } else {
        let mut files: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();
        for (title, names) in sections(LINUX) {
            let mut words = title.split(' ');
            let (file, version, only) = (words.next().unwrap_or_default(), words.next().unwrap_or_default(), words.next());
            if only.is_some_and(|only| only != cpu(triple)) {
                continue;
            }
            let file = if file.starts_with("ld-linux") && !is_x86 { "ld-linux-aarch64.so.1" } else { file };
            let version = if version.starts_with("GLIBC_") && !is_x86 { "GLIBC_2.17" } else { version };
            let names = names.into_iter().map(|name| (name, version));
            match files.iter_mut().find(|one| one.0 == file) {
                Some((_, all)) => all.extend(names),
                None => files.push((file, names.collect())),
            }
        }
        more.retain(|name| !files.iter().any(|(_, names)| names.iter().any(|one| one.0 == name)));
        if let Some((_, names)) = files.iter_mut().find(|one| one.0 == "libc.so.6") {
            names.extend(more.iter().map(|name| (name.as_str(), ""))); // without a version, it is bound to the oldest one when it runs
        }
        for (file, names) in &files {
            let short = file.split('.').next().unwrap_or_default();
            let short = if short.starts_with("ld-linux") { "libld-linux" } else { short };
            wanted.push((format!("{short}.so"), shared_library(machine("linux", cpu(triple)), file, names)));
        }
        // finds functions without a body here, not when the DAW opens it
        flags.extend([format!("-L{place}"), "-lld-linux".to_string(), "-zdefs".to_string(), "--error-limit=0".to_string()].map(|word| format!("-Clink-arg={word}")));
    }
    let mut is_new = false;
    for (name, data) in wanted {
        is_new |= files::put(&folder.join(name), &data, false)?;
    }
    Ok(Kit { flags, is_new, guessed: more })
}

/// What the linker is told besides that when it makes a program: where it begins, and what loads it
pub fn program(triple: &str) -> &'static [&'static str] {
    match (triple.contains("windows"), triple.contains("linux"), cpu(triple)) {
        (true, ..) => &["/SUBSYSTEM:WINDOWS", "/ENTRY:mainCRTStartup"],
        (_, true, "x86_64") => &["-dynamic-linker", "/lib64/ld-linux-x86-64.so.2"],
        (_, true, _) => &["-dynamic-linker", "/lib/ld-linux-aarch64.so.1"],
        _ => &[],
    }
}

/// If linking failed only because of names that are not in the list, remembers them. Are there more now?
pub fn learn(folder: &Path, text: &str) -> Result<bool, Trouble> {
    let mut known = learned(folder);
    let new: Vec<String> = unlisted(text).into_iter().filter(|name| !known.contains(name)).collect();
    if new.is_empty() {
        return Ok(false);
    }
    known.extend(new);
    files::put(&folder.join(MORE), known.join("\n").as_bytes(), false)
}

/// Of the reasons why linking failed, the names that the standard library uses but that are not in the list. A new Rust can bring more of them.
/// Names used by the product are not added, because they may be typos
fn unlisted(text: &str) -> Vec<String> {
    const STANDARD: [&str; 5] = ["libstd-", "libcore-", "liballoc-", "libpanic_unwind-", "libcompiler_builtins-"];
    let mut found = Vec::new();
    for part in text.split("undefined symbol: ").skip(1) {
        let mut lines = part.lines();
        let name = lines.next().unwrap_or_default().trim().trim_start_matches("__declspec(dllimport) ");
        let is_standard = lines.take_while(|line| line.trim_start().starts_with(">>>")).any(|line| STANDARD.iter().any(|name| line.contains(name)));
        if is_standard && !name.is_empty() && !is_math(name) && !found.iter().any(|one| one == name) {
            found.push(name.to_string());
        }
    }
    found
}

// ---- The forms the linker reads ----

const ARCHIVE: &[u8] = b"!<arch>\n";

/// The part for Windows that only says "this name is in this DLL" (import library)
fn import_library(machine: u16, names: &[(&str, &str)]) -> Vec<u8> {
    let member = |data: &[u8]| {
        let mut all = format!("{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", "/", 0, 0, 0, 0, data.len()).into_bytes();
        all.extend(data);
        all.resize(all.len().next_multiple_of(2), 0);
        all
    };
    let parts: Vec<Vec<u8>> = names
        .iter()
        .map(|(name, dll)| {
            let text = format!("{name}\0{dll}\0");
            // mark, CPU, date, length of the text, which number, "a function, under exactly this name"
            let head: Vec<u8> = [0, 0xffff, 0, machine, 0, 0, text.len() as u16, 0, 0, 1 << 2].into_iter().flat_map(u16::to_le_bytes).collect();
            let mut part = member(&[&head, text.as_bytes()].concat());
            part[..16].copy_from_slice(format!("{:<16}", "import/").as_bytes());
            part
        })
        .collect();
    // at the very front, a table for finding a part by name. One function is found under 2 names: the one to call directly, and the one of the place that holds the address
    let index: String = names.iter().map(|(name, _)| format!("{name}\0__imp_{name}\0")).collect();
    let start = ARCHIVE.len() + member(&vec![0; 4 + 8 * names.len() + index.len()]).len();
    let places = parts.iter().scan(start, |at, part| Some(std::mem::replace(at, *at + part.len()) as u32));
    let numbers = [2 * names.len() as u32].into_iter().chain(places.flat_map(|at| [at, at]));
    let table: Vec<u8> = numbers.flat_map(u32::to_be_bytes).chain(index.into_bytes()).collect();
    [ARCHIVE.to_vec(), member(&table)].into_iter().chain(parts).collect::<Vec<_>>().concat()
}

/// The part for macOS that only lists names (tbd)
fn tbd(cpu: &str, names: &[&str]) -> String {
    let names: Vec<String> = names.iter().map(|name| format!("'{name}'")).collect();
    format!(
        "--- !tapi-tbd\ntbd-version: 4\ntargets: [ {cpu}-macos ]\ninstall-name: '{MACOS_LIBRARY}'\nexports:\n  - targets: [ {cpu}-macos ]\n    symbols: [ {} ]\n...\n",
        names.join(", ")
    )
}

/// A shared library for Linux with only names and versions (ELF). Instead of contents, there are only tables
fn shared_library(machine: u16, file: &str, names: &[(&str, &str)]) -> Vec<u8> {
    let mut texts = vec![0u8];
    let mut text = |text: &str| {
        let at = texts.len() as u32;
        texts.extend(text.bytes().chain([0]));
        at
    };
    let mut versions = vec![file]; // the first is the library itself
    for (_, version) in names.iter().filter(|(_, version)| !version.is_empty()) {
        if !versions.contains(version) {
            versions.push(version);
        }
    }
    let itself = text(file);
    let mut symbols = vec![0u8; 24];
    let mut numbers = vec![0u8; 2];
    for (name, version) in names {
        symbols.extend(text(name).to_le_bytes());
        symbols.extend([1 << 4, 0, 1, 0]); // visible from outside. It exists somewhere
        symbols.extend([0; 16]);
        let number = versions.iter().position(|one| one == version).unwrap_or(0) as u16 + 1;
        numbers.extend(number.to_le_bytes());
    }
    let mut table = Vec::new();
    for (i, version) in versions.iter().enumerate() {
        let is_last = i + 1 == versions.len();
        table.extend([1, u16::from(i == 0), i as u16 + 1, 1].into_iter().flat_map(u16::to_le_bytes));
        table.extend([hash(version), 20, if is_last { 0 } else { 28 }, text(version), 0].into_iter().flat_map(u32::to_le_bytes));
    }
    let dynamic: Vec<u8> = [14, u64::from(itself), 0, 0].into_iter().flat_map(u64::to_le_bytes).collect(); // its own name
    // kind, contents, the table it uses, count, size of each
    let sections: [(u32, &[u8], u32, u32, u64); 6] = [
        (0, &[], 0, 0, 0),
        (3, &texts, 0, 0, 0),
        (11, &symbols, 1, 1, 24),
        (0x6fff_ffff, &numbers, 2, 0, 2),
        (0x6fff_fffd, &table, 1, versions.len() as u32, 0),
        (6, &dynamic, 1, 0, 16),
    ];
    let (mut body, mut heads) = (Vec::new(), Vec::new());
    for (kind, data, link, info, each) in sections {
        body.resize(body.len().next_multiple_of(8), 0);
        heads.extend([0, kind].into_iter().flat_map(u32::to_le_bytes));
        heads.extend([0, 0, 64 + body.len() as u64, data.len() as u64].into_iter().flat_map(u64::to_le_bytes));
        heads.extend([link, info].into_iter().flat_map(u32::to_le_bytes));
        heads.extend([8, each].into_iter().flat_map(u64::to_le_bytes));
        body.extend(data);
    }
    body.resize(body.len().next_multiple_of(8), 0);
    let mut all = b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0".to_vec();
    all.extend([3, machine, 1, 0].into_iter().flat_map(u16::to_le_bytes));
    all.extend([0, 0, 64 + body.len() as u64].into_iter().flat_map(u64::to_le_bytes));
    all.extend([0, 0, 64, 56, 0, 64, sections.len() as u16, 0].into_iter().flat_map(u16::to_le_bytes));
    [all, body, heads].concat()
}

/// The number ELF makes from the name of a version
fn hash(text: &str) -> u32 {
    text.bytes().fold(0, |now, byte| {
        let next = (now << 4) + u32::from(byte);
        let high = next & 0xf000_0000;
        (next ^ (high >> 24)) & !high
    })
}

/// The one file for this system: for macOS, the ones for the 2 kinds of CPU are put together
pub fn universal(target: &Target, mut parts: Vec<Vec<u8>>) -> Vec<u8> {
    const PAGE: usize = 1 << 14;
    if let [one] = &mut parts[..] {
        return std::mem::take(one);
    }
    let mut all: Vec<u8> = [0xcafe_babe, parts.len() as u32].into_iter().flat_map(u32::to_be_bytes).collect();
    let mut at = PAGE;
    for (part, triple) in parts.iter().zip(target.triples) {
        // The part itself says its kind of CPU. macOS starts a program only if the list says exactly the same. A static library does not say it
        let kind = match part.first_chunk::<12>().map(|head| head.as_chunks::<4>().0) {
            Some([magic, kind, more]) if u32::from_le_bytes(*magic) == 0xfeed_facf => [*kind, *more].map(u32::from_le_bytes),
            _ if cpu(triple) == "x86_64" => [0x0100_0007, 3],
            _ => [0x0100_000c, 0],
        };
        // the 2 numbers of the CPU kind, place, size, alignment
        all.extend([kind[0], kind[1], at as u32, part.len() as u32, PAGE.trailing_zeros()].into_iter().flat_map(u32::to_be_bytes));
        at = (at + part.len()).next_multiple_of(PAGE);
    }
    for part in parts {
        all.resize(all.len().next_multiple_of(PAGE), 0);
        all.extend(part);
    }
    all
}
