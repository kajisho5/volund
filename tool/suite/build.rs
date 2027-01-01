//! Made by volund forge. Passes the parts in other languages to the linker

use std::{env::var, fs};

fn main() {
    let list = format!("{}/cores/{}/link.txt", var("CARGO_MANIFEST_DIR").unwrap(), var("TARGET").unwrap());
    println!("cargo::rerun-if-changed={list}");
    for line in fs::read_to_string(&list).unwrap().lines() {
        println!("cargo::{line}");
        if let Some(file) = line.strip_prefix("rustc-link-arg=") {
            if fs::exists(file).unwrap_or(false) {
                println!("cargo::rerun-if-changed={file}");
            }
        }
    }
}
