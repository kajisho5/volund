//! Validate the bank and write a new VOLUND project. No bank bytes or paths are copied.
#![forbid(unsafe_code)]
#[path = "src/bank.rs"]
mod bank;
#[path = "../../tool/hash.rs"]
#[allow(dead_code)]
mod hash;
#[path = "src/player.rs"]
mod player;
use player::Player;
use std::{fs, path::Path};

fn check(p: &mut Player, channel: u8, program: u8, key: u8) -> Result<(), String> {
    p.reset();
    if !p.press(channel, key, 100, 0, program) {
        return Err(format!(
            "Missing region for channel {}, program {program}, key {key}",
            channel + 1
        ));
    }
    let mut peak = 0.0_f32;
    for _ in 0..24000 {
        let frame = p.next(0.0);
        for x in frame {
            if !x.is_finite() {
                return Err("Invalid output".into());
            }
            peak = peak.max(x.abs());
        }
    }
    p.release(channel, key);
    if peak == 0.0 {
        return Err(format!("Silent program {program}, key {key}"));
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().collect();
    if !(2..=3).contains(&args.len()) {
        return Err("Usage: select FILE.sf2 [NEW_DIRECTORY]".into());
    }
    let bank = bank::Bank::open(Path::new(&args[1]), None)?;
    let digest = bank.digest.clone();
    println!(
        "SHA-256 {digest}\n{} presets, {} PCM bytes. Ignored generator IDs {:?}. Skipped zones and presets {}. Modulators are ignored.",
        bank.presets.len(),
        bank.pcm.len() * 2,
        bank.ignored,
        bank.skipped
    );
    for &(bank_id, number) in bank.presets.keys() {
        if bank_id != 0 {
            println!("Bank {bank_id}, program {number}");
        }
    }
    let names: Vec<_> = (0..128)
        .map(|i| {
            let name = bank.names.get(&(0, i)).map_or("Missing", String::as_str);
            let label = format!("P{:03} {}", i + 1, name.chars().take(6).collect::<String>());
            format!("\"{}\"", label.trim_end())
        })
        .collect();
    let catalogue: String = bank
        .names
        .iter()
        .map(|((id, n), name)| format!("{id}\t{n}\t{name}\n"))
        .collect();
    let mut p = Player::new(bank, 48000.0);
    for number in 0..128 {
        check(&mut p, 0, number, 60)?;
    }
    for key in 35..=81 {
        check(&mut p, 9, 0, key)?;
    }
    println!("All 128 melodic programs and 47 drum keys sounded at velocity 100.");
    for kit in 1..128 {
        if p.bank.presets.contains_key(&(128, kit)) {
            let missing: Vec<_> = (35..=81).filter(|&key| check(&mut p, 9, kit, key).is_err()).collect();
            println!("Kit {kit}: {}/47 drum keys sounded. Missing or silent keys: {missing:?}", 47 - missing.len());
        }
    }
    measure(&mut p);
    if let Some(folder) = args.get(2) {
        let root = Path::new(folder);
        fs::create_dir(root).map_err(|e| e.to_string())?;
        fs::create_dir(root.join("src")).map_err(|e| e.to_string())?;
        let files = [
            ("src/lib.rs", include_str!("src/lib.rs")),
            ("src/bank.rs", include_str!("src/bank.rs")),
            ("src/player.rs", include_str!("src/player.rs")),
            ("src/hash.rs", include_str!("../../tool/hash.rs")),
            ("Cargo.toml", include_str!("Cargo.toml.in")),
            ("bank.sha256", &digest),
            ("programs.tsv", &catalogue),
            (
                "volund.toml",
                &include_str!("volund.toml.in")
                    .replace("@BANK@", &digest[..24])
                    .replace("@NAMES@", &names.join(", "))
                    .replace("@FIRST@", &names[0]),
            ),
            (".gitignore", "/build\n*.sf2\n"),
        ];
        for (name, text) in files {
            fs::write(root.join(name), text).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// One second of 16 parts, five times. Loading the bank is outside the timed section.
fn measure(p: &mut Player) {
    let mut elapsed = [std::time::Duration::ZERO; 5];
    for lap in &mut elapsed {
        p.reset();
        let start = std::time::Instant::now();
        for channel in 0..16 {
            let program = if channel == 9 { 0 } else { channel };
            assert!(p.press(channel, 60, 100, 0, program));
        }
        for _ in 0..48000 {
            std::hint::black_box(p.next(0.0));
        }
        *lap = start.elapsed();
    }
    elapsed.sort();
    println!("16 parts, one second at 48000 Hz, median of five runs: {:?}", elapsed[2]);
}
