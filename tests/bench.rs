//! The folders in which the tests build products, so that VOLUND is not compiled for every product

use crate::scene::Scene;
use std::fs::{self, File};
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

/// A place where products with the same id are built one after another. cargo's folder and VOLUND's own source stay, so VOLUND is compiled once per place and not once per product.
/// The id has to be the same: for macOS it is part of what rustc is told, and VOLUND is compiled again for another one
pub struct Bench {
    place: PathBuf,
    before: (Vec<(PathBuf, SystemTime)>, Vec<Vec<u8>>),
    _key: File, // once this is closed, another test can use the place
}

impl Bench {
    pub fn borrow() -> Bench {
        let many = std::thread::available_parallelism().map_or(2, |n| n.get()).min(3);
        loop {
            for i in 1..=many {
                let place = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("作業 の 場所 {i}"));
                fs::create_dir_all(&place).unwrap();
                let _key = File::create(place.join("key")).unwrap();
                if _key.try_lock().is_ok() {
                    let before = (compiled(&place), source(&place));
                    return Bench { place, before, _key };
                }
            }
            sleep(Duration::from_millis(20));
        }
    }
    /// An empty product folder. Always at the same path, because the path is part of what rustc is told
    fn empty(&self) -> ManuallyDrop<Scene> {
        let root = self.place.join("product");
        let kept = ["cargo", "volund"].map(|part| (root.join("build").join(part), self.place.join(part)));
        for (inside, outside) in &kept {
            let _ = fs::remove_dir_all(outside);
            let _ = fs::rename(inside, outside); // the first time, it is not there yet
        }
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("build")).unwrap();
        for (inside, outside) in &kept {
            let _ = fs::rename(outside, inside);
        }
        ManuallyDrop::new(Scene { root }) // left in place for the next product
    }
    /// What `volund new` makes
    pub fn new_product(&self, words: &[&str]) -> ManuallyDrop<Scene> {
        assert_eq!(words[0], "worn-blade", "all products in a Bench have one name (see above). On macOS, and only there, another one would compile VOLUND again");
        let (product, parent) = (self.empty(), Scene::new());
        parent.json(&[&["new"], words].concat(), 0);
        let made = format!("{}/", words[0]);
        for file in parent.files(words[0]) {
            product.put(&file, fs::read(parent.path(&(made.clone() + &file))).unwrap());
        }
        product
    }
}

/// VOLUND as compiled for the products in place, with the time of each
fn compiled(place: &Path) -> Vec<(PathBuf, SystemTime)> {
    let build = Scene { root: place.join("product/build") };
    let build = ManuallyDrop::new(build);
    let all = if build.path("cargo").is_dir() { build.files("cargo") } else { Vec::new() };
    let all = all.into_iter().filter(|file| file.ends_with(".rlib") && file.contains("/libvolund"));
    all.map(|file| build.path("cargo").join(file)).map(|path| (path.clone(), fs::metadata(path).unwrap().modified().unwrap())).collect()
}

/// The contents of VOLUND's source in the last product. Its dates say nothing: written afresh, the same contents have new ones
fn source(place: &Path) -> Vec<Vec<u8>> {
    let volund = ManuallyDrop::new(Scene { root: place.join("product/build/volund") });
    let all = if volund.root.is_dir() { volund.files("") } else { Vec::new() };
    all.iter().map(|file| fs::read(volund.path(file)).unwrap()).collect()
}

/// Was VOLUND compiled again although its source had not changed? That alone once took more than half the time of these tests
impl Drop for Bench {
    fn drop(&mut self) {
        let (before, source_before) = &self.before;
        if std::thread::panicking() || *source_before != source(&self.place) {
            return;
        }
        for (path, now) in compiled(&self.place) {
            assert!(before.iter().all(|one| one.0 != path || one.1 == now), "VOLUND was compiled again without a change: {path:?}");
        }
    }
}
