//! volund doctor (docs/spec.md, chapter 13). On Linux, pretends that things are missing by changing what the command can see

use crate::scene::Scene;
#[cfg(target_os = "linux")]
use crate::scene::example;
use crate::{summary, text};

/// This computer builds VOLUND itself, so it can build plugins
#[test]
fn a_computer_that_has_what_it_needs() {
    let scene = Scene::new();
    let said = scene.json(&["doctor"], 0);
    assert_eq!(summary(&said), "this computer can build plugins");
    assert_eq!(said.at("problems").list(), []);
    for tool in said.at("tools").list() {
        // everything that is not there comes with a command or an address
        assert_eq!(text(tool, "state") == "missing", tool.at("fix").text().is_some_and(|fix| !fix.is_empty()), "{}", said.pretty());
        assert!(tool.at("needed").flag() == Some(false) || text(tool, "state") == "ready");
    }
    assert_eq!(scene.files(""), Vec::<String>::new(), "it writes nothing here");
}

/// Runs doctor with one environment variable changed
#[cfg(target_os = "linux")]
mod lacking {
    use super::*;
    use crate::value::Value;
    use crate::{finish, only, told};
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn tool<'a>(said: &'a Value, name: &str) -> &'a Value {
        said.at("tools").list().iter().find(|tool| text(tool, "name") == name).unwrap_or_else(|| panic!("{name}: {}", said.pretty()))
    }
    fn script(scene: &Scene, name: &str, body: &str) -> String {
        let path = scene.put(name, format!("#!/bin/sh\n{body}\n"));
        fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
        path.to_str().unwrap().to_string()
    }
    /// The validators can also be named by a variable, as in the checks on GitHub
    const NAMED: [&str; 2] = ["VOLUND_CLAP_VALIDATOR", "VOLUND_VST3_VALIDATOR"];
    fn doctor(scene: &Scene, set: &[(&str, &str)], code: i32) -> Value {
        told(NAMED.iter().fold(scene.volund(&["doctor", "--json"]).envs(set.iter().copied()), |command, name| command.env_remove(name)), code)
    }

    #[test]
    fn rust() {
        let scene = Scene::new();
        fs::create_dir(scene.path("empty")).unwrap();
        let empty = scene.path("empty");
        let empty = empty.to_str().unwrap();
        let nothing = [("PATH", empty), ("CARGO_HOME", empty)];
        let said = doctor(&scene, &nothing, 3);
        assert_eq!((text(only(&said), "title"), text(only(&said), "severity")), ("Rust is not installed", "error"));
        assert!(text(only(&said), "fix").contains("rustup.rs"));
        assert_eq!(summary(&said), "this computer cannot build plugins yet; missing: Rust");
        for name in ["git", "clap-validator", "vst3-validator"] {
            assert_eq!((text(tool(&said, name), "state"), tool(&said, name).at("needed").flag()), ("missing", Some(false)));
        }
        // in the terminal, the commands to install are on lines of their own
        let shown = finish(NAMED.iter().fold(scene.volund(&["doctor"]).envs(nothing), |command, name| command.env_remove(name)));
        assert!(shown.out.lines().any(|line| line.trim() == text(tool(&said, "clap-validator"), "fix")), "{}", shown.out);

        let old = script(&scene, "old cargo", "echo 'cargo 1.88.0 (873a06493 2025-05-10)'");
        let said = doctor(&scene, &[("CARGO", &old)], 3);
        assert_eq!((text(only(&said), "title"), text(only(&said), "expected")), ("Rust is too old", "1.91 or newer"));
        let broken = script(&scene, "broken rustc", "echo 'error: rustup could not choose a version of rustc to run' >&2; exit 1");
        let said = doctor(&scene, &[("RUSTC", &broken)], 3);
        assert_eq!(text(only(&said), "title"), "rustc does not run");
        assert!(text(only(&said), "why").contains("could not choose a version"));
    }

    /// Rust is there, but not all that forge needs. This is found out only by trying
    #[test]
    fn parts_of_rust() {
        let scene = Scene::new();
        let real = finish(scene.command("rustc").args(["--print", "sysroot"])).out.trim().to_string();
        fs::create_dir_all(scene.path("none/lib/rustlib")).unwrap();
        let without = script(&scene, "rustc without std", &format!("exec '{real}/bin/rustc' --sysroot '{}' \"$@\"", scene.path("none").display()));
        let said = doctor(&scene, &[("RUSTC", &without)], 3);
        assert_eq!(text(only(&said), "title"), "a standard library is missing");
        assert_eq!(text(only(&said), "fix"), format!("rustup target add {}", text(only(&said), "found")));

        // The Rust of a distribution has no rustup, and may have no rust-lld
        fs::create_dir(scene.path("tools")).unwrap();
        symlink(format!("{real}/bin/cargo"), scene.path("tools/cargo")).unwrap();
        let bare = script(&scene, "tools/rustc", &format!("case \"$*\" in *rust-lld*) echo 'error: linker `rust-lld` not found' >&2; exit 1;; esac\nexec '{real}/bin/rustc' \"$@\""));
        let tools = scene.path("tools");
        let tools = tools.to_str().unwrap();
        let set = [("PATH", tools), ("CARGO_HOME", tools), ("RUSTC", &bare)];
        let said = doctor(&scene, &set, 3);
        assert_eq!((text(only(&said), "title"), text(only(&said), "found")), ("no linker found", "error: linker `rust-lld` not found"));
        assert!(text(only(&said), "fix").contains("linker = \"system\""));
        assert!(said.at("tools").list().iter().filter(|one| text(one, "name").starts_with("--target")).all(|one| !text(one, "fix").starts_with("rustup")));

        // A product that links with the tools of the computer needs those
        scene.put("volund.toml", format!("{}\n[build]\nlinker = \"system\"\n", example()));
        let said = doctor(&scene, &set, 3);
        assert_eq!(text(only(&said), "found"), "error: linker `cc` not found");
        assert!(text(only(&said), "fix").contains("apt install gcc"));
        scene.json(&["doctor"], 0);
    }
}
