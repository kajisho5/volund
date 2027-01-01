//! Files on their way from the OS to the window: dropped on it, or chosen in the window of the OS for choosing files (docs/spec.md 11.2)

use crate::runtime::instance::lock;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Brought {
    /// Dropped at this place (pixels from the top left of the window). Of several files, the first one
    Dropped { x: f32, y: f32, path: PathBuf },
    /// Chosen for the file with this number
    Chosen(usize, PathBuf),
    /// The OS has no window for choosing files, or it did not open
    Failed,
}

/// Where they wait until the window looks. The window for choosing may be on a thread of its own, and may outlive ours
#[derive(Clone, Default)]
pub(crate) struct Basket(Arc<Mutex<Vec<Brought>>>);

impl Basket {
    pub(crate) fn put(&self, one: Brought) {
        lock(&self.0).push(one);
    }
    pub(crate) fn empty(&self) -> Vec<Brought> {
        std::mem::take(&mut *lock(&self.0))
    }
}

/// The path in `file:///some/a%20file.wav`. None for what is not a file on this machine
#[cfg(target_os = "linux")]
pub(crate) fn from_uri(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let (host, rest) = uri.trim_end_matches(['\r', '\n', '\0']).strip_prefix("file://")?.split_at_checked(uri.get(7..)?.find('/')?)?;
    if !host.is_empty() && host != "localhost" {
        let here = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
        if host != here.trim() {
            return None;
        }
    }
    let mut path = Vec::new();
    let mut bytes = rest.bytes();
    while let Some(byte) = bytes.next() {
        path.push(if byte == b'%' {
            let mut digit = || char::from(bytes.next()?).to_digit(16);
            (digit()? * 16 + digit()?) as u8
        } else {
            byte
        });
    }
    (!path.contains(&0)).then(|| std::ffi::OsString::from_vec(path).into())
}
