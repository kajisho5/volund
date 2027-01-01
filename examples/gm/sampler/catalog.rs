//! Only the companion tool writes the private library.
use super::{
    bank::Result,
    library::{Asset, Id, LIMIT, SLOTS, entry, hex, index, read},
};
use std::{
    fs,
    io::{self, ErrorKind, Write},
    path::Path,
};

/// Publish a finished entry without ever replacing one. Some file systems have no hard links.
pub fn publish(
    temp: &Path,
    target: &Path,
    link: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    match link(temp, target) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => {}
        done => return done,
    }
    let data = fs::read(temp)?;
    let mut f = fs::File::create_new(target)?;
    f.write_all(&data).and_then(|_| f.sync_all()).inspect_err(|_| {
        // It was created just above, so nothing of the user is removed.
        let _ = fs::remove_file(target);
    })
}

pub fn add(dir: &Path, slot: usize, path: &Path, rules: &str, expected: Option<Id>) -> Result<Id> {
    add_within(dir, slot, path, rules, expected, LIMIT)
}

pub fn add_within(
    dir: &Path,
    slot: usize,
    path: &Path,
    rules: &str,
    expected: Option<Id>,
    limit: usize,
) -> Result<Id> {
    if !(1..=SLOTS).contains(&slot) {
        return Err("Slot must be 1 to 128".into());
    }
    let path = path.canonicalize().map_err(|_| "Cannot find file")?;
    let file = path
        .to_str()
        .filter(|s| !s.contains(['\r', '\n']))
        .ok_or("Expected a single UTF-8 path")?;
    let asset = Asset::open(&path, rules, 48000.0, limit)?;
    if expected.is_some_and(|id| id != asset.id) {
        return Err("Content does not match".into());
    }
    let target = index(dir, slot);
    if target.exists() && expected.is_none() {
        return Err("Slot is occupied. Use an empty slot.".into());
    }
    // Files load in slot order. One more than fits would silence a project that uses a later slot.
    // The recorded size counts, so a file on a drive that is away keeps its place.
    let used: usize = (1..=SLOTS)
        .filter(|&other| other != slot)
        .filter_map(|other| entry(dir, other).ok())
        .map(|other| other.size)
        .sum();
    if used + asset.size > limit {
        return Err(format!(
            "Does not fit beside the registered files: {used} of {limit} bytes are in use and this one needs {}",
            asset.size
        ));
    }
    let data = format!(
        "v1\t{}\t{}\t{}\t{}\n{file}\n{rules}",
        asset.role(),
        hex(asset.id),
        hex(asset.digest),
        asset.size
    );
    if data.len() > 65536 {
        return Err("Mapping is too long".into());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temp = dir.join(format!("{slot:03}-{}.tmp", std::process::id()));
    let mut f = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
    let result = f
        .write_all(data.as_bytes())
        .and_then(|_| f.sync_all())
        .and_then(|_| {
            drop(f);
            if expected.is_some() {
                fs::rename(&temp, &target)
            } else {
                publish(&temp, &target, |from, to| fs::hard_link(from, to))
            }
        });
    let _ = fs::remove_file(&temp);
    result.map_err(|e| e.to_string())?;
    Ok(asset.id)
}
pub fn relink(dir: &Path, slot: usize, path: &Path) -> Result<Id> {
    let record = entry(dir, slot)?;
    let id = record.id;
    let expected = std::array::from_fn(|i| u8::from_str_radix(&id[2 * i..2 * i + 2], 16).unwrap());
    add(dir, slot, path, &record.rules, Some(expected))
}
pub fn rules(path: &Path) -> Result<String> {
    String::from_utf8(read(path, 60000)?).map_err(|_| "Expected a UTF-8 bank map".into())
}
