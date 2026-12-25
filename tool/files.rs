//! Reading and writing files. On failure, it also returns which file it was

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// A failed read or write
#[derive(Debug)]
pub struct Trouble {
    pub file: PathBuf,
    pub why: io::Error,
}

pub trait At<T> {
    /// Adds which file it failed on
    fn at(self, file: &Path) -> Result<T, Trouble>;
}
impl<T> At<T> for io::Result<T> {
    fn at(self, file: &Path) -> Result<T, Trouble> {
        self.map_err(|why| Trouble { file: file.to_path_buf(), why })
    }
}

/// If it is a link, what it points to. That may not exist yet
fn target(path: &Path) -> PathBuf {
    let mut path = path.to_path_buf();
    for _ in 0..40 {
        let Ok(next) = fs::read_link(&path) else { break };
        path = path.with_file_name("").join(next);
    }
    path
}

/// Does not touch a file with the same contents. To change one, it writes under another name and then replaces it (this breaks nothing, even if stopped halfway or while the file is in use).
/// If it is a link, the link stays and what it points to is written. Returns whether it wrote
pub fn put(path: &Path, data: &[u8], runs: bool) -> Result<bool, Trouble> {
    if fs::read(path).is_ok_and(|now| now == data) {
        return Ok(false);
    }
    let real = target(path);
    let folder = real.parent().unwrap_or(Path::new(""));
    let mut name = real.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = folder.join(name);
    let write = || {
        fs::create_dir_all(folder)?;
        fs::write(&temporary, data)?;
        #[cfg(unix)]
        if runs {
            fs::set_permissions(&temporary, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        }
        fs::rename(&temporary, &real)
    };
    let done = write();
    if done.is_err() {
        let _ = fs::remove_file(&temporary); // if it failed before writing, there is none
    }
    let _ = runs; // not used on Windows
    done.map(|()| true).at(path)
}

/// Deletes a file or folder. Does nothing if there is none
pub fn remove(path: &Path) -> Result<(), Trouble> {
    let done = if path.is_dir() && !path.is_symlink() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
    done.or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) }).at(path)
}

/// The names in the folder, always in the same order
pub fn list(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut all = fs::read_dir(folder)?.map(|entry| Ok(entry?.path())).collect::<io::Result<Vec<_>>>()?;
    all.sort();
    Ok(all)
}

/// The path from base, joined with "/". If it is not inside base, it stays as it is
pub fn from(base: &Path, path: &Path) -> String {
    let path = path.strip_prefix(base).unwrap_or(path).to_string_lossy();
    if cfg!(windows) { path.replace('\\', "/") } else { path.into_owned() }
}
