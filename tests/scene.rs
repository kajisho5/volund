//! A throwaway folder for the tests, in which volund and git can be run

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

pub const SPEC: &str = include_str!("../docs/spec.md");

/// The first part between start and end
pub fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let rest = text.split_once(start).unwrap_or_else(|| panic!("\"{start}\" is missing")).1;
    rest.split_once(end).unwrap_or_else(|| panic!("after \"{start}\", \"{end}\" is missing")).0
}

/// The volund.toml of docs/spec.md 3.1
pub fn example() -> &'static str {
    between(SPEC, "```toml\n", "```")
}

/// The sample volund.toml with just one place changed
pub fn changed(old: &str, new: &str) -> String {
    replaced(example(), old, new)
}
pub fn replaced(text: &str, old: &str, new: &str) -> String {
    assert!(text.contains(old), "\"{old}\" is missing:\n{text}");
    text.replacen(old, new, 1)
}

/// Chapter n of the guide for AI agents. 0 is the preface
pub fn chapter(n: usize) -> &'static str {
    include_str!("../docs/ai.md").split("\n## ").nth(n).unwrap_or_else(|| panic!("there is no chapter {n}"))
}
/// The words between ` in chapter n. Example code does not count
pub fn ticked(n: usize) -> Vec<&'static str> {
    chapter(n).split("```").step_by(2).flat_map(|text| text.split('`').skip(1).step_by(2)).collect()
}

/// A folder with Japanese and spaces in its name. It disappears after use
pub struct Scene {
    pub root: PathBuf,
}

impl Scene {
    pub fn new() -> Scene {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("製品 の フォルダ {} {}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let top = fs::canonicalize(std::env::temp_dir()).unwrap().into_os_string().into_string().unwrap();
        let root = Path::new(top.trim_start_matches(r"\\?\")).join(name); // on Windows, make it a path in the usual form
        fs::create_dir(&root).unwrap();
        Scene { root }
    }
    /// A product with text as its volund.toml
    pub fn with(text: &str) -> Scene {
        let scene = Scene::new();
        scene.put("volund.toml", text);
        scene
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
    pub fn put(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
    pub fn text(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// All the files in folder, given relative to folder and sorted by name
    pub fn files(&self, folder: &str) -> Vec<String> {
        fn look(at: &Path, top: &Path, found: &mut Vec<String>) {
            for path in fs::read_dir(at).unwrap().map(|one| one.unwrap().path()) {
                if path.is_dir() && !path.is_symlink() {
                    look(&path, top, found);
                } else {
                    found.push(path.strip_prefix(top).unwrap().to_str().unwrap().replace('\\', "/"));
                }
            }
        }
        let (top, mut found) = (self.path(folder), Vec::new());
        look(&top, &top, &mut found);
        found.sort();
        found
    }

    /// Runs something here. Your own git settings, and the settings of the cargo that runs the tests, are not used
    pub fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(program);
        for (name, _) in std::env::vars_os() {
            let name = name.to_string_lossy();
            if (name.starts_with("GIT_") || name.starts_with("CARGO") || name.starts_with("LD_")) && name != "CARGO_HOME" {
                command.env_remove(&*name);
            }
        }
        for who in ["AUTHOR", "COMMITTER"] {
            command.env(format!("GIT_{who}_NAME"), "Test").env(format!("GIT_{who}_EMAIL"), "test@example.com");
        }
        let nothing = if cfg!(windows) { "NUL" } else { "/dev/null" };
        command.env("GIT_CONFIG_GLOBAL", nothing).env("GIT_CONFIG_SYSTEM", nothing).current_dir(&self.root);
        command
    }

    /// Runs git. If it fails, returns what git says
    pub fn try_git(&self, words: &[&str]) -> Result<(), String> {
        let done = self.command("git").args(words).output().unwrap();
        if done.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&done.stderr).into_owned()) }
    }
    pub fn git(&self, words: &[&str]) {
        self.try_git(words).unwrap_or_else(|said| panic!("git {words:?}: {said}"));
    }
    /// Commits everything
    pub fn commit(&self) {
        self.git(&["add", "."]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "test"]);
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
