//! Where the DAW looks (docs/spec.md, chapter 13). Whether the files really get there is checked by tests/forge.rs

use super::good;
use super::scene::{SPEC, between, example};
use crate::files;
use crate::install::{folder, install, lend, uninstall};
use crate::lock;
use crate::report::Report;
use crate::suite::Package;
use std::env::consts::OS;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

/// The table in the specification says the same as the code
#[test]
fn the_folders() {
    let home = if cfg!(windows) { "C:\\me" } else { "/me" };
    let var = |name: &str| ["LOCALAPPDATA", "HOME"].contains(&name).then(|| OsString::from(home));
    let table = between(SPEC, "### Putting it where the DAW looks", "\n- ");
    let mut count = 0;
    for (name, format) in [("CLAP", "clap"), ("VST3", "vst3"), ("AU", "au")] {
        let row: Vec<&str> = between(table, &format!("| {name} |"), "|\n").split('|').map(str::trim).collect();
        for (os, told) in ["windows", "macos", "linux"].into_iter().zip(row) {
            let told = told.trim_matches('`').replace("%LOCALAPPDATA%", home).replace('~', home);
            let told: PathBuf = told.split(['/', '\\']).collect::<Vec<_>>().join("/").into();
            let found = folder(os, format, &var).unwrap_or_default();
            assert_eq!(found.to_string_lossy().replace('\\', "/"), told.to_string_lossy(), "{os} {format}");
            count += usize::from(found != PathBuf::new());
        }
    }
    assert_eq!(count, 7);
    assert_eq!(folder("macos", "aax", &var), None);
}

/// Without the environment variable, or with one that is no whole path, nothing is guessed
#[test]
fn no_home() {
    for value in [None, Some(""), Some("me/too")] {
        for os in ["windows", "macos", "linux"] {
            assert_eq!(folder(os, "vst3", &|_| value.map(OsString::from)), None);
        }
    }
}

/// auval finds the AU while it looks at it, and afterwards the folder is as it was. What the user has there is never touched
#[test]
fn lending_an_au() {
    let top = std::env::temp_dir().join(format!("volund 貸す {}", std::process::id()));
    let _ = fs::remove_dir_all(&top);
    let home = top.join("home");
    let var = |_: &str| Some(home.clone().into_os_string());
    // With the separators of this OS, as in the message
    let (au, there) = (top.join("build/One.component"), folder("macos", "au", &var).unwrap().join("One.component"));
    assert_eq!(there, home.join("Library/Audio/Plug-Ins/Components/One.component"));
    let put = |at: &Path, text: &str| {
        for name in ["Contents/Info.plist", "Contents/MacOS/One"] {
            files::put(&at.join(name), format!("{name} {text}").as_bytes(), true).unwrap_or_else(|_| panic!("{at:?}"));
        }
    };
    let read = || ["Contents/Info.plist", "Contents/MacOS/One"].map(|name| fs::read_to_string(there.join(name)).unwrap_or_default());
    let new = ["Contents/Info.plist new", "Contents/MacOS/One new"].map(str::to_string);
    put(&au, "new");
    assert_eq!(lend(&au, &var, read), Ok(new.clone()));
    assert!(!there.exists() && au.exists());

    put(&there, "new"); // the same one was installed: it stays
    assert_eq!(lend(&au, &var, read), Ok(new));
    assert!(there.exists());

    put(&there, "old"); // an older one: nothing is done
    let why = lend(&au, &var, || panic!("it was looked at")).unwrap_err();
    assert!(why.contains(there.to_str().unwrap()) && why.contains("volund forge --install"), "{why}");
    assert_eq!(read(), ["Contents/Info.plist old", "Contents/MacOS/One old"]);

    assert!(lend(&au, &|_| None, || ()).unwrap_err().contains("HOME"));
    fs::remove_dir_all(&there).unwrap();
    assert!(lend(&top.join("none.component"), &var, || ()).is_err());
    fs::remove_dir_all(&top).unwrap();
}

/// On every OS: puts it there, replaces it, leaves what others put there, and takes it out
#[test]
fn there_and_back() {
    let top = std::env::temp_dir().join(format!("volund 置く {}", std::process::id()));
    let _ = fs::remove_dir_all(&top);
    let (build, home) = (top.join("build"), top.join("home"));
    let var = |_: &str| Some(home.clone().into_os_string());
    let project = good(example());
    let lock = lock::update(&project, &mut Report::new("check"), false).unwrap_or_else(|_| panic!());
    let package = Package::single(project, lock);
    let project = &package.parts[0].project;
    let formats: &[&'static str] = if cfg!(target_os = "macos") { &["clap", "vst3", "au"] } else { &["clap", "vst3"] };
    let suffix = |format: &str| crate::forge::suffix(format).unwrap();
    let make = |text: &str| -> Vec<(&'static str, PathBuf)> {
        let one = |format: &&'static str| {
            let bundle = build.join(format!("{}{}", project.name, suffix(format)));
            let inside = if *format == "clap" && !cfg!(target_os = "macos") { bundle.clone() } else { bundle.join("Contents").join("code") };
            files::put(&inside, format!("{text}{}\0", project.id).as_bytes(), true).unwrap_or_else(|_| panic!("{inside:?}"));
            (*format, bundle)
        };
        formats.iter().map(one).collect()
    };
    let read = |path: &Path| fs::read(if path.is_dir() { path.join("Contents").join("code") } else { path.to_path_buf() }).unwrap();
    let mut report = Report::default();
    for text in ["one", "two"] {
        let made = make(text);
        let there = install(&package, &build, &made, &var, &mut report).unwrap_or_else(|_| panic!("{text}"));
        assert_eq!(there.len(), formats.len());
        for ((format, to), (_, from)) in there.iter().zip(&made) {
            assert_eq!(*to, folder(OS, format, &var).unwrap().join(from.file_name().unwrap()));
            assert_eq!((read(to), read(from)), (read(from), format!("{text}{}\0", project.id).into_bytes()));
        }
    }
    let theirs = folder(OS, "vst3", &var).unwrap().join("Other.vst3");
    fs::write(&theirs, "of someone else").unwrap();
    let gone = uninstall(&package, &build, &var, &mut report).unwrap_or_else(|_| panic!());
    assert!(gone.len() == formats.len() && gone.iter().all(|path| !path.exists()) && theirs.exists());
    assert!(uninstall(&package, &build, &var, &mut report).is_ok_and(|gone| gone.is_empty()));
    fs::remove_dir_all(&top).unwrap();
}
