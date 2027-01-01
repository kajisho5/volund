//! The folders in which the tests build products, so that VOLUND is not compiled for every product

use crate::gm::hash::{hex, sha256};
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
    before: Vec<Compiled>,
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
                    let before = compiled(&place);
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

/// VOLUND as compiled for the products in a place
struct Compiled {
    file: PathBuf,
    time: SystemTime,
    source: String, // what it was compiled from, as far as it is known
}
/// Each line has the source and the file. A product leaves what is for other kinds of products as it was, perhaps from an older VOLUND, so each file needs its own
fn sources(place: &Path) -> PathBuf {
    place.join("sources")
}
fn compiled(place: &Path) -> Vec<Compiled> {
    let build = ManuallyDrop::new(Scene { root: place.join("product/build") });
    let all = if build.path("cargo").is_dir() { build.files("cargo") } else { Vec::new() };
    let known = fs::read_to_string(sources(place)).unwrap_or_default();
    let all = all.into_iter().filter(|file| file.ends_with(".rlib") && file.contains("/libvolund"));
    let one = |name: String| {
        let file = build.path("cargo").join(&name);
        let source = known.lines().filter_map(|line| line.split_once(' ')).find(|line| line.1 == name).map_or("", |line| line.0).to_string();
        Compiled { time: fs::metadata(&file).unwrap().modified().unwrap(), source, file: PathBuf::from(name) }
    };
    all.map(one).collect()
}

/// The contents of VOLUND's source in the last product. Its dates say nothing: written afresh, the same contents have new ones
fn source(place: &Path) -> String {
    let volund = ManuallyDrop::new(Scene { root: place.join("product/build/volund") });
    let all = if volund.root.is_dir() { volund.files("") } else { Vec::new() };
    hex(&sha256(&all.iter().flat_map(|file| fs::read(volund.path(file)).unwrap()).collect::<Vec<_>>()))
}

/// Was VOLUND compiled again although its source had not changed? That alone once took more than half the time of these tests
impl Drop for Bench {
    fn drop(&mut self) {
        let list = sources(&self.place);
        let _ = fs::remove_file(&list); // if this test has failed, nobody knows what the files are from
        if std::thread::panicking() {
            return;
        }
        let (source, mut lines) = (source(&self.place), String::new());
        for now in compiled(&self.place) {
            let before = self.before.iter().find(|one| one.file == now.file);
            let is_old = before.is_some_and(|one| one.time == now.time);
            assert!(is_old || before.is_none_or(|one| one.source != source), "VOLUND was compiled again without a change: {:?}", now.file);
            lines += &format!("{} {}\n", if is_old { &before.unwrap().source } else { &source }, now.file.display());
        }
        fs::write(list, lines).unwrap();
    }
}
