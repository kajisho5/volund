//! Build Library Player, register external assets and inspect the local index.
#![forbid(unsafe_code)]
#![allow(dead_code)]
#[path = "src/bank.rs"]
mod bank;
#[path = "sampler/catalog.rs"]
mod catalog;
#[path = "../../tool/hash.rs"]
mod hash;
#[path = "sampler/library.rs"]
mod library;
#[path = "sampler/map.rs"]
mod map;
#[path = "src/player.rs"]
mod player;
#[path = "sampler/wave.rs"]
mod wave;
use bank::Result;
use library::{Asset, Id, LIMIT, SLOTS, Sound, entry, hex, index};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn build(dir: &Path, default: Id) -> Result<()> {
    let labels = |first| {
        (first..first + 128)
            .map(|n| format!("\"{n}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let settings = include_str!("sampler/volund.toml.in")
        .replace("@NUMBERS@", &labels(0))
        .replace("@SLOTS@", &labels(1))
        .replace(
            "@ID@",
            if default == [0; 32] {
                String::new()
            } else {
                format!(".b{}", &hex(default)[..24])
            }
            .as_str(),
        );
    fs::create_dir(dir)
        .and_then(|_| fs::create_dir(dir.join("src")))
        .map_err(|e| e.to_string())?;
    let package = include_str!("Cargo.toml.in").replace("gm-player", "library-player");
    for (file, text) in [
        ("Cargo.toml", package.as_str()),
        ("volund.toml", settings.as_str()),
        ("src/lib.rs", include_str!("sampler/lib.rs")),
        ("src/library.rs", include_str!("sampler/library.rs")),
        ("src/wave.rs", include_str!("sampler/wave.rs")),
        ("src/map.rs", include_str!("sampler/map.rs")),
        ("src/player.rs", include_str!("src/player.rs")),
        ("src/bank.rs", include_str!("src/bank.rs")),
        ("src/hash.rs", include_str!("../../tool/hash.rs")),
        (".gitignore", "/build\n*.slot\n*.sf2\n*.wav\n"),
    ] {
        fs::write(dir.join(file), text).map_err(|e| e.to_string())?;
    }
    fs::write(dir.join("default.id"), default).map_err(|e| e.to_string())
}

fn slot(s: &str) -> Result<usize> {
    s.parse::<usize>()
        .ok()
        .filter(|i| (1..=SLOTS).contains(i))
        .ok_or("Expected a slot from 1 to 128".into())
}

fn choose() -> Result<PathBuf> {
    #[cfg(target_os="linux")]
    let output=Command::new("zenity").args(["--file-selection","--title=Choose a SoundFont or WAV"]).output().or_else(|_|{
        Command::new("python3").args(["-I","-c","from tkinter import filedialog; print(filedialog.askopenfilename(title='Choose a SoundFont or WAV'))"]).output()
    });
    #[cfg(target_os = "macos")]
    let output = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "POSIX path of (choose file with prompt \"Choose a SoundFont or WAV\")",
        ])
        .output();
    #[cfg(windows)]
    let output=Command::new("powershell.exe").args(["-NoProfile","-STA","-Command",r#"[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; $f=New-Object System.Windows.Forms.OpenFileDialog; $f.Filter='SoundFonts and WAV|*.sf2;*.wav'; if($f.ShowDialog() -eq 'OK'){[Console]::WriteLine($f.FileName)}"#]).output();
    let result = output.map_err(|_| "No file chooser available. Use add with a path.")?;
    let file = std::str::from_utf8(&result.stdout)
        .map_err(|_| "Invalid path")?
        .trim_end_matches(['\n', '\r']);
    if !result.status.success() || file.is_empty() {
        return Err("No file selected".into());
    }
    Ok(file.into())
}

fn list(dir: &Path) -> Result<()> {
    let mut remaining = LIMIT;
    let mut errors = 0;
    println!("slot\trole\tlocation\tidentity\tfile_sha256\tstatus");
    for slot in 1..=SLOTS {
        if !index(dir, slot).exists() {
            continue;
        }
        match Asset::load(dir, slot, 48000.0, remaining) {
            Ok(asset) => {
                remaining -= asset.size;
                let role = asset.role();
                println!(
                    "{slot}\t{role}\texternal\t{}\t{}\tok",
                    hex(asset.id),
                    hex(asset.digest)
                );
            }
            Err(error) => {
                errors += 1;
                if let Ok(e) = entry(dir, slot) {
                    println!(
                        "{slot}\t{}\texternal\t{}\t{}\t{error}",
                        e.role, e.id, e.digest
                    );
                } else {
                    println!("{slot}\tunknown\texternal\t-\t-\tInvalid index");
                }
            }
        }
    }
    if errors > 0 {
        return Err(format!("{errors} unavailable slots"));
    }
    Ok(())
}

// Check one playable key and velocity per actual preset. No GM completeness assumption.
fn audit(asset: Asset) -> Result<()> {
    let Sound::Sf2(mut player) = asset.sound else {
        if let Sound::Wav(wave) = asset.sound {
            if !wave.frames.iter().flatten().any(|&s| s != 0.0) {
                return Err("Silent WAV".into());
            }
            println!(
                "{} frames at {} Hz, root {}, nonzero audio",
                wave.frames.len(),
                wave.rate,
                wave.root
            );
        }
        return Ok(());
    };
    let mut silent = 0;
    let mut checked = 0;
    let presets: Vec<_> = player.bank.presets.keys().copied().collect();
    println!("bank\tprogram\tkey\tvelocity\tpeak");
    for preset @ (bank, program) in presets {
        let region = &player.bank.presets[&preset][0];
        let key = 60_u8.clamp(region.keys.0, region.keys.1);
        let velocity = 100_u8.clamp(region.velocity.0, region.velocity.1);
        player.reset();
        let mut peak = 0.0_f32;
        if key <= 127
            && (1..=127).contains(&velocity)
            && player.press_preset(0, key, velocity, preset)
        {
            for _ in 0..24000 {
                for x in player.next(0.0) {
                    if !x.is_finite() {
                        return Err("Invalid output".into());
                    }
                    peak = peak.max(x.abs());
                }
            }
        }
        checked += 1;
        silent += usize::from(peak == 0.0);
        println!("{bank}\t{program}\t{key}\t{velocity}\t{peak}");
    }
    eprintln!("{checked} presets checked, {silent} silent during the first half second");
    if silent > 0 {
        return Err("Some probes were silent".into());
    }
    Ok(())
}

fn presets(asset: Asset) {
    match asset.sound {
        Sound::Wav(w) => println!("{} frames, {} Hz, root {}", w.frames.len(), w.rate, w.root),
        Sound::Sf2(p) => {
            println!("bank\tmsb\tlsb\tprogram\tname");
            for ((bank, n), name) in p.bank.names {
                println!("{bank}\t{}\t{}\t{n}\t{name}", bank >> 7, bank & 127);
            }
            eprintln!(
                "Ignored generators {:?}. Skipped zones and presets {}. Modulators are ignored.",
                p.bank.ignored, p.bank.skipped
            );
        }
    }
}

const USAGE: &str = "Usage: shelf [FILE | choose SLOT | add SLOT FILE [MAP] | list | presets SLOT | audit SLOT | relink SLOT FILE | build NEW_DIRECTORY [DEFAULT_SLOT]]";

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if matches!(
        args.first().map(String::as_str),
        Some("-h" | "--help" | "help")
    ) {
        println!("{USAGE}");
        return Ok(());
    }
    if let [command, folder, rest @ ..] = args.as_slice()
        && command == "build"
        && rest.len() <= 1
    {
        let id = if let Some(s) = rest.first() {
            Asset::load(&library::home()?, slot(s)?, 48000.0, LIMIT)?.id
        } else {
            [0; 32]
        };
        return build(Path::new(folder), id);
    }
    let dir = library::home()?;
    match args.as_slice() {
        [cmd] if cmd == "list" => return list(&dir),
        [cmd, s] if cmd == "presets" || cmd == "audit" => {
            let asset = Asset::load(&dir, slot(s)?, 48000.0, LIMIT)?;
            if cmd == "audit" {
                return audit(asset);
            }
            presets(asset);
            return Ok(());
        }
        [cmd, s, file] if cmd == "relink" => {
            catalog::relink(&dir, slot(s)?, Path::new(file))?;
        }
        [cmd, s, file, rest @ ..] if cmd == "add" && rest.len() <= 1 => {
            let rules = rest
                .first()
                .map(|s| catalog::rules(Path::new(s)))
                .transpose()?
                .unwrap_or_default();
            catalog::add(&dir, slot(s)?, Path::new(file), &rules, None)?;
        }
        [cmd, s] if cmd == "choose" => {
            catalog::add(&dir, slot(s)?, &choose()?, "", None)?;
        }
        [] | [_] => {
            let first = (1..=SLOTS)
                .find(|&n| !index(&dir, n).exists())
                .ok_or("No empty slot")?;
            let path = if args.is_empty() {
                choose()?
            } else {
                PathBuf::from(&args[0])
            };
            catalog::add(&dir, first, &path, "", None)?;
            println!(
                "Added slot {first}. Reopen Library Player, select {first} and press Use slot."
            );
        }
        _ => return Err(USAGE.into()),
    }
    // The change is done. Another broken slot is shown, but it is not a failure of this command.
    if let Err(note) = list(&dir) {
        eprintln!("{note}");
    }
    Ok(())
}
