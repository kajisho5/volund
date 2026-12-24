//! 試験で使う、その場かぎりのフォルダ。中で volund と git を動かせる

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

pub const SPEC: &str = include_str!("../docs/spec.md");

/// start と end にはさまれた、はじめの部分
pub fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let rest = text.split_once(start).unwrap_or_else(|| panic!("「{start}」がない")).1;
    rest.split_once(end).unwrap_or_else(|| panic!("「{start}」のあとに「{end}」がない")).0
}

/// 仕様書 3.1 章の volund.toml
pub fn example() -> &'static str {
    between(SPEC, "```toml\n", "```")
}

/// 見本の volund.toml の、1 か所だけを変えたもの
pub fn changed(old: &str, new: &str) -> String {
    replaced(example(), old, new)
}
pub fn replaced(text: &str, old: &str, new: &str) -> String {
    assert!(text.contains(old), "「{old}」がない：\n{text}");
    text.replacen(old, new, 1)
}

/// AI 用の説明書の、n 章。0 は前書き
pub fn chapter(n: usize) -> &'static str {
    include_str!("../docs/ai.md").split("\n## ").nth(n).unwrap_or_else(|| panic!("{n} 章がない"))
}
/// n 章の、` で囲んだ言葉。例のコードは数えない
pub fn ticked(n: usize) -> Vec<&'static str> {
    chapter(n).split("```").step_by(2).flat_map(|text| text.split('`').skip(1).step_by(2)).collect()
}

/// 日本語と空白の入ったフォルダ。使い終わると消える
pub struct Scene {
    pub root: PathBuf,
}

impl Scene {
    pub fn new() -> Scene {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("製品 の フォルダ {} {}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let top = fs::canonicalize(std::env::temp_dir()).unwrap().into_os_string().into_string().unwrap();
        let root = Path::new(top.trim_start_matches(r"\\?\")).join(name); // Windows では、ふつうの書き方の場所にする
        fs::create_dir(&root).unwrap();
        Scene { root }
    }
    /// text を volund.toml にした製品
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

    /// folder の中のファイルの全部。folder からの場所で、名前の順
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

    /// ここで動かす。自分の git の設定と、試験を動かしている cargo の設定は使わない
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

    /// git を動かす。うまくいかなければ、git の言い分を返す
    pub fn try_git(&self, words: &[&str]) -> Result<(), String> {
        let done = self.command("git").args(words).output().unwrap();
        if done.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&done.stderr).into_owned()) }
    }
    pub fn git(&self, words: &[&str]) {
        self.try_git(words).unwrap_or_else(|said| panic!("git {words:?}: {said}"));
    }
    /// 全部をコミットする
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
