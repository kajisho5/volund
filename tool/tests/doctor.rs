//! What volund doctor tries: an empty library, for every system it can be built for here

use crate::doctor::{CLAP_VALIDATOR, Work};
use crate::forge::sysroot;
use crate::kit::TARGETS;
use std::fs;
use std::path::Path;

#[test]
fn the_empty_library_can_be_built_for_every_system() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let place = sysroot(root).expect("Rust is installed").join("lib").join("rustlib");
    let work = Work::new();
    let mut failures = Vec::new();
    let mut count = 0;
    for target in &TARGETS {
        for triple in target.triples.iter().filter(|triple| place.join(triple).join("lib").exists()) {
            // Report both CPUs even if the first one fails to link.
            if let Ok(Some(error)) | Err(error) = work.build(root, triple, target.suffix(), false) {
                failures.push(format!("{triple}: {error}"));
            }
            count += 1;
        }
    }
    assert!(count > 0);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Where the standard library is missing, that is what the compiler says, and doctor reads it from there
#[test]
fn a_missing_standard_library_is_told_apart() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let place = sysroot(root).expect("Rust is installed").join("lib").join("rustlib");
    let other = "powerpc64le-unknown-linux-gnu";
    if !place.join(other).exists() {
        let said = Work::new().build(root, other, ".so", true).unwrap().expect("it cannot be built");
        assert!(said.contains("E0463"), "{said}");
    }
    assert!(fs::exists(place).unwrap());
}

/// The version that doctor tells to install is the one the automatic checks use
#[test]
fn the_validator_is_the_one_in_use() {
    assert!(include_str!("../../.github/workflows/check.yml").contains(&format!("CLAP_VALIDATOR: {CLAP_VALIDATOR}\n")));
}
