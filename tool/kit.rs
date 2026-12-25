//! どの OS のプラグインも、どの PC からでも、Rust だけで作るための部品（docs/spec.md 13 章）。
//!
//! 機械語をつないで 1 つのファイルにする道具（rust-lld）は、Rust に付いてくる。ほかに要るのは「OS の関数の名前と、置き場所」
//! だけなので、その一覧を自分で持ち（tool/kit/）、リンカーが読む形に書き出す。
//! だから、gcc も Xcode も Visual Studio も、相手の OS の PC も要らない。入っている道具の違いで、できるものが変わることもない。
//! 中身のある部品（DLL の始まりなど）は、製品に入れる src/platform/ にある

use crate::files::{self, Trouble};
use std::env::consts;
use std::fs;
use std::path::Path;

/// --target で選べる名前
pub const NAMES: [&str; TARGETS.len() + 1] = {
    let mut names = ["all"; TARGETS.len() + 1];
    let mut i = 0;
    while i < TARGETS.len() {
        names[i] = TARGETS[i].name;
        i += 1;
    }
    names
};

/// 作る相手
#[derive(Debug, PartialEq)]
pub struct Target {
    pub name: &'static str,
    pub os: &'static str,
    /// CPU ごとの、Rust での名前。macOS は、2 つを 1 つのファイルにまとめる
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
    /// この PC
    pub fn here() -> Option<&'static Target> {
        TARGETS.iter().find(|target| target.os == consts::OS && target.triples.iter().any(|triple| cpu(triple) == consts::ARCH))
    }

    /// できるライブラリの、名前の終わり
    pub fn suffix(&self) -> &'static str {
        match self.os {
            "windows" => ".dll",
            "macos" => ".dylib",
            _ => ".so",
        }
    }

    /// ほかの OS か CPU 用のファイルか。head は、ファイルの先頭。プラグインのファイルに見えなければ false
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

/// ファイルの先頭に書く、CPU の番号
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

// ---- 名前の一覧 ----

const WINDOWS: &str = include_str!("kit/windows.txt");
const MACOS: &str = include_str!("kit/macos.txt");
const LINUX: &str = include_str!("kit/linux.txt");

/// 一覧に入れない名前。どれも計算の関数で、OS ごとに答えの端数が違う。VOLUND が自分で持つもの（src/math/）が使われる。
/// だから、この名前が残っていたら、つなげずに止まるのが正しい。f32 用には、終わりに f が付く
const MATH: [&str; 38] = [
    "acos", "acosh", "asin", "asinh", "atan", "atan2", "atanh", "cbrt", "ceil", "cos", "cosh", "erf", "erfc", "exp", "exp10", "exp2", "expm1",
    "floor", "fma", "hypot", "lgamma", "lgamma_r", "log", "log10", "log1p", "log2", "nearbyint", "pow", "rint", "round", "roundeven", "sin",
    "sincos", "sinh", "tan", "tanh", "tgamma", "trunc",
];
pub fn is_math(name: &str) -> bool {
    let plain = name.trim_start_matches('_').trim_end_matches("_stret");
    MATH.contains(&plain) || plain.strip_suffix('f').is_some_and(|name| MATH.contains(&name)) || plain == "lgammaf_r"
}

/// 標準ライブラリと VOLUND が、ファイルとして探すもの。中身は kernel32 に全部入れるので、あとは空でよい
const WINDOWS_FILES: [&str; 8] = ["kernel32", "ntdll", "userenv", "ws2_32", "synchronization", "dbghelp", "user32", "gdi32"];
const MACOS_LIBRARY: &str = "/usr/lib/libSystem.B.dylib"; // macOS の関数は、全部ここにある

/// 見出しと、その下の名前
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

const MORE: &str = "more.txt"; // 前に learn が覚えた名前

fn learned(folder: &Path) -> Vec<String> {
    fs::read_to_string(folder.join(MORE)).unwrap_or_default().lines().map(str::to_string).collect()
}

/// 一覧にない名前がありそうな DLL。Windows の関数は大文字、C の関数は小文字か _ で始まる
fn likely_dll(name: &str) -> &'static str {
    match name.as_bytes() {
        [b'N', b't', ..] | [b'R', b't', b'l', ..] => "ntdll.dll",
        [b'A'..=b'Z', ..] => "kernel32.dll",
        _ => "ucrtbase.dll",
    }
}

/// リンカーが読む部品
#[derive(Debug, Default, PartialEq)]
pub struct Kit {
    pub flags: Vec<String>,   // rustc への指定
    pub is_new: bool,         // 前と変わったか
    pub guessed: Vec<String>, // 一覧になく、置き場所を推し量った名前
}

/// リンカーが読む部品を、folder に書く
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
        flags.push("-Ctarget-feature=+crt-static".to_string()); // Visual C++ のランタイムを、DLL として探さない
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
            names.extend(more.iter().map(|name| (name.as_str(), ""))); // バージョンを書かなければ、動かすときに、いちばん古いものにつながる
        }
        for (file, names) in &files {
            let short = file.split('.').next().unwrap_or_default();
            let short = if short.starts_with("ld-linux") { "libld-linux" } else { short };
            wanted.push((format!("{short}.so"), shared_library(machine("linux", cpu(triple)), file, names)));
        }
        // 中身のない関数を、DAW が開くときでなく、ここで見つける
        flags.extend([format!("-L{place}"), "-lld-linux".to_string(), "-zdefs".to_string(), "--error-limit=0".to_string()].map(|word| format!("-Clink-arg={word}")));
    }
    let mut is_new = false;
    for (name, data) in wanted {
        is_new |= files::put(&folder.join(name), &data, false)?;
    }
    Ok(Kit { flags, is_new, guessed: more })
}

/// つなげなかった理由が、一覧にない名前だけなら、覚えておく。増えたか
pub fn learn(folder: &Path, text: &str) -> Result<bool, Trouble> {
    let mut known = learned(folder);
    let new: Vec<String> = unlisted(text).into_iter().filter(|name| !known.contains(name)).collect();
    if new.is_empty() {
        return Ok(false);
    }
    known.extend(new);
    files::put(&folder.join(MORE), known.join("\n").as_bytes(), false)
}

/// つなげなかった理由のうち、標準ライブラリが使うのに、一覧にない名前。新しい Rust では、増えることがある。
/// 製品が使う名前は、書き間違いかもしれないので、足さない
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

// ---- リンカーが読む形 ----

const ARCHIVE: &[u8] = b"!<arch>\n";

/// Windows の、「この名前は、この DLL にある」とだけ書いた部品（import library）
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
            // 印、CPU、日付、文字の長さ、何番目か、「名前のとおりの、関数」
            let head: Vec<u8> = [0, 0xffff, 0, machine, 0, 0, text.len() as u16, 0, 0, 1 << 2].into_iter().flat_map(u16::to_le_bytes).collect();
            let mut part = member(&[&head, text.as_bytes()].concat());
            part[..16].copy_from_slice(format!("{:<16}", "import/").as_bytes());
            part
        })
        .collect();
    // いちばん前に、名前から部品を引く表。1 つの関数を、直接呼ぶ名前と、番地の入った場所の名前の、2 つで引ける
    let index: String = names.iter().map(|(name, _)| format!("{name}\0__imp_{name}\0")).collect();
    let start = ARCHIVE.len() + member(&vec![0; 4 + 8 * names.len() + index.len()]).len();
    let places = parts.iter().scan(start, |at, part| Some(std::mem::replace(at, *at + part.len()) as u32));
    let numbers = [2 * names.len() as u32].into_iter().chain(places.flat_map(|at| [at, at]));
    let table: Vec<u8> = numbers.flat_map(u32::to_be_bytes).chain(index.into_bytes()).collect();
    [ARCHIVE.to_vec(), member(&table)].into_iter().chain(parts).collect::<Vec<_>>().concat()
}

/// macOS の、名前だけを書いた部品（tbd）
fn tbd(cpu: &str, names: &[&str]) -> String {
    let names: Vec<String> = names.iter().map(|name| format!("'{name}'")).collect();
    format!(
        "--- !tapi-tbd\ntbd-version: 4\ntargets: [ {cpu}-macos ]\ninstall-name: '{MACOS_LIBRARY}'\nexports:\n  - targets: [ {cpu}-macos ]\n    symbols: [ {} ]\n...\n",
        names.join(", ")
    )
}

/// Linux の、名前とバージョンだけの共有ライブラリ（ELF）。中身の代わりに、表だけがある
fn shared_library(machine: u16, file: &str, names: &[(&str, &str)]) -> Vec<u8> {
    let mut texts = vec![0u8];
    let mut text = |text: &str| {
        let at = texts.len() as u32;
        texts.extend(text.bytes().chain([0]));
        at
    };
    let mut versions = vec![file]; // 1 番目は、ライブラリ自身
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
        symbols.extend([1 << 4, 0, 1, 0]); // 外から見える。どこかにある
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
    let dynamic: Vec<u8> = [14, u64::from(itself), 0, 0].into_iter().flat_map(u64::to_le_bytes).collect(); // 自分の名前
    // 種類、中身、使う表、数、1 つの大きさ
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

/// ELF の、バージョンの名前から作る番号
fn hash(text: &str) -> u32 {
    text.bytes().fold(0, |now, byte| {
        let next = (now << 4) + u32::from(byte);
        let high = next & 0xf000_0000;
        (next ^ (high >> 24)) & !high
    })
}

/// macOS の、2 種類の CPU 用を 1 つにまとめたファイル
pub fn universal(parts: &[Vec<u8>]) -> Vec<u8> {
    const PAGE: usize = 1 << 14;
    let mut all: Vec<u8> = [0xcafe_babe, parts.len() as u32].into_iter().flat_map(u32::to_be_bytes).collect();
    let mut at = PAGE;
    for part in parts {
        let number = |from: usize| part.get(from..from + 4).map_or(0, |four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]));
        // CPU の種類が 2 つ、場所、大きさ、そろえ方
        all.extend([number(4), number(8), at as u32, part.len() as u32, PAGE.trailing_zeros()].into_iter().flat_map(u32::to_be_bytes));
        at = (at + part.len()).next_multiple_of(PAGE);
    }
    for part in parts {
        all.resize(all.len().next_multiple_of(PAGE), 0);
        all.extend(part);
    }
    all
}
