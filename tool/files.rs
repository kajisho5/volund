//! ファイルの読み書き。失敗したら、どのファイルかも返す

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// 読み書きの失敗
#[derive(Debug)]
pub struct Trouble {
    pub file: PathBuf,
    pub why: io::Error,
}

pub trait At<T> {
    /// どのファイルでの失敗かを付ける
    fn at(self, file: &Path) -> Result<T, Trouble>;
}
impl<T> At<T> for io::Result<T> {
    fn at(self, file: &Path) -> Result<T, Trouble> {
        self.map_err(|why| Trouble { file: file.to_path_buf(), why })
    }
}

/// リンクなら、指す先。まだなくてもよい
fn target(path: &Path) -> PathBuf {
    let mut path = path.to_path_buf();
    for _ in 0..40 {
        let Ok(next) = fs::read_link(&path) else { break };
        path = path.with_file_name("").join(next);
    }
    path
}

/// 中身が同じなら触らない。変えるときは、別の名前で書いてから置き換える（途中で止まっても、使っている最中でも、壊さない）。
/// リンクなら、リンクを残して、指す先を書く。戻り値は、書いたか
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
        let _ = fs::remove_file(&temporary); // 書く前に失敗していれば、ない
    }
    let _ = runs; // Windows では使わない
    done.map(|()| true).at(path)
}

/// ファイルかフォルダを消す。なければ何もしない
pub fn remove(path: &Path) -> Result<(), Trouble> {
    let done = if path.is_dir() && !path.is_symlink() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
    done.or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) }).at(path)
}

/// フォルダの中の名前。順番をそろえる
pub fn list(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut all = fs::read_dir(folder)?.map(|entry| Ok(entry?.path())).collect::<io::Result<Vec<_>>>()?;
    all.sort();
    Ok(all)
}

/// 「/」でつないだ、base からの場所。base の中になければ、そのまま
pub fn from(base: &Path, path: &Path) -> String {
    let path = path.strip_prefix(base).unwrap_or(path).to_string_lossy();
    if cfg!(windows) { path.replace('\\', "/") } else { path.into_owned() }
}
