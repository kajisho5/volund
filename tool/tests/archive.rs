//! The names in a static library, with small files made by hand. tests/library.rs does the same with a real library and real linkers

use crate::archive::{fronted_library, names};
use std::iter::repeat;

const CODE: &[u8] = b"the code: \x01\x02\x03\x04 it stays as it is";
const FORMS: [&str; 3] = ["elf", "coff", "mach"];

/// Numbers with their sizes in bytes, one after another
fn row(numbers: &[(usize, usize)]) -> Vec<u8> {
    numbers.iter().flat_map(|(value, bytes)| (*value as u64).to_le_bytes().into_iter().chain(repeat(0)).take(*bytes)).collect()
}

/// An object file: one name that cannot be seen from outside, those that are `here`, and those that it only uses
fn object(form: &str, here: &[&str], used: &[&str]) -> Vec<u8> {
    let all = here.iter().map(|name| (*name, true)).chain(used.iter().map(|name| (*name, false)));
    let all: Vec<(String, bool)> = all.map(|(name, is_here)| (if form == "mach" { format!("_{name}") } else { name.to_string() }, is_here)).collect();
    let mut words = if form == "coff" { vec![0; 4] } else { vec![0] };
    let mut place = |name: &str| {
        words.extend(name.bytes().chain([0]));
        words.len() - name.len() - 1
    };
    let hidden = place("sin.hidden");
    let count = all.len() + 1;
    match form {
        "elf" => {
            let mut table = row(&[(hidden, 4), (0, 2), (1, 2), (0, 16)]);
            for (name, is_here) in &all {
                table.extend(row(&[(place(name), 4), (0x12, 2), (usize::from(*is_here), 2), (0, 16)]));
            }
            let (at, texts) = (64 + CODE.len(), 64 + CODE.len() + table.len());
            let mut file = [b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0", &row(&[(1, 2), (62, 2), (1, 4), (0, 16), (texts + words.len(), 8), (0, 10), (64, 2), (3, 2), (2, 2)])[..]].concat();
            file.extend([CODE, &table, &words].concat());
            file.extend([0; 64]);
            file.extend(row(&[(0, 4), (2, 4), (0, 16), (at, 8), (table.len(), 8), (2, 4), (1, 4), (8, 8), (24, 8)]));
            file.extend(row(&[(0, 4), (3, 4), (0, 16), (texts, 8), (words.len(), 8), (0, 24)]));
            file
        }
        "mach" => {
            let mut table = row(&[(hidden, 4), (0x0e, 1), (1, 1), (0, 10)]);
            for (name, is_here) in &all {
                table.extend(row(&[(place(name), 4), (if *is_here { 0x0f } else { 0x01 }, 1), (usize::from(*is_here), 1), (0, 10)]));
            }
            let at = 32 + 24 + CODE.len();
            let head = row(&[(0xfeed_facf, 4), (0x0100_000c, 4), (0, 4), (1, 4), (1, 4), (24, 4), (0, 8)]);
            let note = row(&[(2, 4), (24, 4), (at, 4), (count, 4), (at + table.len(), 4), (words.len(), 4)]);
            [&head, &note, CODE, &table, &words].concat()
        }
        _ => {
            // up to 8 letters are in the row itself
            let mut name_in = |name: &str| if name.len() > 8 { row(&[(0, 4), (place(name), 4)]) } else { [name.as_bytes(), &vec![0; 8 - name.len()]].concat() };
            // a hidden name has one more row that says something about it
            let mut table = [row(&[(0, 4), (hidden, 4)]), row(&[(0, 4), (1, 2), (0, 2), (3, 1), (1, 1)]), vec![2; 18]].concat();
            for (name, is_here) in &all {
                table.extend([name_in(name), row(&[(0, 4), (usize::from(*is_here), 2), (0, 2), (2, 1), (0, 1)])].concat());
            }
            let long = words.len();
            words[..4].copy_from_slice(&(long as u32).to_le_bytes());
            let head = row(&[(0x8664, 2), (1, 2), (0, 4), (20 + CODE.len(), 4), (count + 1, 4), (0, 4)]);
            [&head, CODE, &table, &words].concat()
        }
    }
}

/// The archive that rustc would make of these files
fn archive(form: &str, files: &[Vec<u8>]) -> Vec<u8> {
    let head = |name: &str, long: usize| format!("{name:<16}{:<12}{:<6}{:<6}{:<8}{long:<10}`\n", 0, 0, 0, 644).into_bytes();
    let mut all = [&b"!<arch>\n"[..], &head("/", 4), &[0; 4]].concat(); // the table for finding a file by a name. It is made anew
    for (i, file) in files.iter().enumerate() {
        if form == "mach" {
            all.extend([head("#1/8", 8 + file.len()), format!("{i:05}.o\0").into_bytes()].concat());
        } else {
            all.extend(head(&format!("/{i}"), file.len()));
        }
        all.extend(file);
        all.resize(all.len().next_multiple_of(2), b'\n');
    }
    all
}

/// What the library shows, and what it needs from elsewhere
fn told(library: &[u8]) -> (String, String) {
    let (shown, missing) = names(library).unwrap();
    let join = |names: std::collections::BTreeSet<String>| names.into_iter().collect::<Vec<_>>().join(" ");
    (join(shown), join(missing))
}

/// Two functions of the header, what they need, and something that nobody needs
fn library(form: &str) -> Vec<u8> {
    let first = object(form, &["volund_filter_new", "sin"], &["malloc", "a_long_name_of_the_library"]);
    let second = object(form, &["a_long_name_of_the_library", "exp"], &["sin", "strlen"]);
    let third = object(form, &["nobody_needs_this", "cos"], &["sin", "write"]);
    archive(form, &[first, second, third, object(form, &["volund_free"], &["free"])])
}

#[test]
fn every_name_that_shows_begins_with_volund() {
    for form in FORMS {
        let mark = if form == "mach" { "_" } else { "" };
        let marked = |names: &str| names.split(' ').map(|name| format!("{mark}{name}")).collect::<Vec<_>>().join(" ");
        let before = library(form);
        assert_eq!(told(&before), (marked("a_long_name_of_the_library cos exp nobody_needs_this sin volund_filter_new volund_free"), marked("free malloc strlen write")), "{form}");
        let after = fronted_library(&before).unwrap();
        assert_eq!(told(&after), (marked("volund_a_long_name_of_the_library volund_exp volund_filter_new volund_free volund_sin"), marked("free malloc strlen")), "{form}");
        assert_eq!(after.windows(CODE.len()).filter(|bytes| *bytes == CODE).count(), 3, "{form}"); // one file is gone, and the others hold the same code
        assert!(after.windows(10).any(|bytes| bytes == b"sin.hidden"), "{form}");
        // done once more, nothing changes
        assert_eq!(told(&fronted_library(&after).unwrap()), told(&after), "{form}");
    }
}

/// Windows only: a file that says which DLL has a function. The name must stay, because Windows looks for it in the DLL
fn import(name: &str) -> Vec<u8> {
    let names = format!("{name}\0some.dll\0");
    [row(&[(0, 2), (0xffff, 2), (0, 2), (0x8664, 2), (0, 4), (names.len(), 4), (0, 2), (4, 2)]), names.into_bytes()].concat()
}

#[test]
fn a_function_of_a_dll_keeps_its_name() {
    let one = object("coff", &["volund_filter_new"], &["__imp_GiveMeNumbers"]);
    let two = object("coff", &["nobody_needs_this"], &["GiveMeSomethingElse"]);
    let all = archive("coff", &[one, import("GiveMeNumbers"), two, import("GiveMeSomethingElse")]);
    assert_eq!(told(&all).1, "");
    let after = fronted_library(&all).unwrap();
    assert_eq!(told(&after), ("GiveMeNumbers __imp_GiveMeNumbers volund_filter_new".to_string(), String::new()));
    assert!(after.windows(import("GiveMeNumbers").len()).any(|bytes| bytes == import("GiveMeNumbers")));
    for long in 0..all.len() {
        let _ = fronted_library(&all[..long]);
    }
}

/// Broken in any way, there is an answer, and no panic
#[test]
fn a_broken_library_is_refused() {
    for form in FORMS {
        let whole = library(form);
        for long in 0..whole.len() {
            let _ = fronted_library(&whole[..long]);
            for byte in [0, 0x7f, 0xff] {
                let mut other = whole.clone();
                other[long] = byte;
                let _ = fronted_library(&other);
            }
        }
        assert!(names(&whole[..whole.len() - 5]).is_err(), "{form}");
    }
    assert!(fronted_library(b"!<arch>\n").is_err() && fronted_library(b"").is_err());
}
