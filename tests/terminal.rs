//! Parts for testing what happens when a person is at the terminal. script (util-linux) makes the terminal

use crate::scene::Scene;
use std::fs;
use std::io::{Read, Write};
use std::process::{Command, Stdio};

/// Runs line in a shell connected to a terminal
pub fn shell(scene: &Scene, line: &str) -> Command {
    let mut command = scene.command("script");
    command.env("VOLUND", env!("CARGO_BIN_EXE_volund")).env("SHELL", "/bin/sh").args(["-qefc", line, "/dev/null"]);
    command
}

/// Runs volund with words. When asked, does act and types answer. Returns the exit code, what appeared in the terminal, and standard output
pub fn answer(scene: &Scene, words: &str, answer: &str, act: impl FnOnce()) -> (Option<i32>, String, String) {
    let line = format!("echo $$ > pid.txt; exec \"$VOLUND\" {words} > out.txt");
    let mut child = shell(scene, &line).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let (mut keys, mut shown, mut screen, mut act) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), Vec::new(), Some(act));
    let mut more = [0; 4096];
    while let Ok(count @ 1..) = shown.read(&mut more) {
        screen.extend(&more[..count]);
        if String::from_utf8_lossy(&screen).contains("to go on: ")
            && let Some(act) = act.take()
        {
            act();
            keys.write_all(answer.as_bytes()).unwrap();
        }
    }
    let code = child.wait().unwrap().code();
    let out = scene.text("out.txt");
    fs::remove_file(scene.path("out.txt")).unwrap();
    fs::remove_file(scene.path("pid.txt")).unwrap();
    (code, String::from_utf8(screen).unwrap(), out)
}
