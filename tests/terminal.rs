//! 端末の前に人がいるときの動きを試す部品。端末は script（util-linux）が作る

use crate::scene::Scene;
use std::fs;
use std::io::{Read, Write};
use std::process::{Command, Stdio};

/// line を、端末につないだシェルで動かす
pub fn shell(scene: &Scene, line: &str) -> Command {
    let mut command = scene.command("script");
    command.env("VOLUND", env!("CARGO_BIN_EXE_volund")).env("SHELL", "/bin/sh").args(["-qefc", line, "/dev/null"]);
    command
}

/// volund を words で動かす。聞かれたら act をして、answer を打つ。戻り値は、終了コード、端末に出た文、標準出力
pub fn answer(scene: &Scene, words: &str, answer: &str, act: impl FnOnce()) -> (Option<i32>, String, String) {
    let line = format!("echo $$ > pid.txt; exec \"$VOLUND\" {words} > out.txt");
    let mut child = shell(scene, &line).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let (mut keys, mut shown, mut screen, mut act) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), Vec::new(), Some(act));
    let mut more = [0; 4096];
    while let Ok(count @ 1..) = shown.read(&mut more) {
        screen.extend(&more[..count]);
        if String::from_utf8_lossy(&screen).contains("打ち込む：")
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
