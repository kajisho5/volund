//! Made by volund forge. Passes on what the build.rs of a product in another language said

fn main() {
    let of = |name: &str| std::env::var(name).unwrap();
    let list = format!("{}/UPcores/{}/LIST", of("CARGO_MANIFEST_DIR"), of("TARGET"));
    println!("cargo::rerun-if-changed={list}");
    std::fs::read_to_string(&list).unwrap().lines().for_each(|line| println!("cargo::{line}"));
}
