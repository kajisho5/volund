//! Asks git

use crate::process;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// What git answered. If there is no git or it failed, the reason
fn ask(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let said = process::run(Command::new("git").arg("-C").arg(root).args(args), Duration::from_secs(30)).map_err(|e| format!("git: {e}"))?;
    if said.status.success() {
        return Ok(said.out);
    }
    let why = String::from_utf8_lossy(&said.err).split_whitespace().collect::<Vec<_>>().join(" ");
    Err(if why.is_empty() { format!("git: {}", said.status) } else { why })
}

/// What git answered. None if it failed
pub fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    ask(root, args).ok()
}

pub fn is_inside(root: &Path) -> bool {
    git(root, &["rev-parse", "--git-dir"]).is_some()
}

/// The reason why git cannot be used although there is a .git
pub fn trouble(root: &Path) -> Option<String> {
    root.ancestors().any(|folder| folder.join(".git").exists()).then(|| ask(root, &["rev-parse", "--git-dir"]).err())?
}
