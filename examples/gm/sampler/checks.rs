//! No external bank or DAW required.
use super::{
    Bank, Player, catalog, chunk, fixture,
    library::{Asset, LIMIT, Library, SLOTS, Sound, entry},
    map::{Map, parse, resolve},
    wave::Wave,
};
use std::fs;
fn riff(kind: u16, bits: u16, channels: u16, data: &[u8]) -> Vec<u8> {
    let width = channels * (bits / 8);
    let mut fmt = Vec::new();
    fmt.extend(kind.to_le_bytes());
    fmt.extend(channels.to_le_bytes());
    fmt.extend(48000u32.to_le_bytes());
    fmt.extend((48000u32 * u32::from(width)).to_le_bytes());
    fmt.extend(width.to_le_bytes());
    fmt.extend(bits.to_le_bytes());
    let mut root = vec![0; 36];
    root[12] = 69;
    chunk(
        b"RIFF",
        &[
            b"WAVE".as_slice(),
            &chunk(b"fmt ", &fmt),
            &chunk(b"smpl", &root),
            &chunk(b"data", data),
        ]
        .concat(),
    )
}
#[test]
fn map_each_address_and_play_sparse_extensions() {
    let m = parse("# custom map\nGS 1 3 200\nXG 64 15 903").unwrap();
    assert_eq!(resolve(&m, 2, 0, 131), Some(200));
    assert_eq!(resolve(&m, 3, 0, 64 * 128 + 15), Some(903));
    assert_eq!(resolve(&m, 2, 1, 130), None);
    assert!(parse("XG 1 128 0").is_err());
    assert!(parse("GM2 0 0 4\nGM2 0 0 5").is_err());
    assert_eq!(Map::Gm2.bank(9, 120 << 7), Some(128));
    assert_eq!(Map::Gm2.bank(9, 121 << 7), Some(0));
    assert_eq!(Map::Gs.bank(9, 0), Some(128));
    assert_eq!(Map::Gs.bank(0, 8 << 7), Some(8));
    assert_eq!(Map::Xg.bank(0, 127 << 7), Some(128));
    for address in 0..=16383 {
        assert_eq!(Map::Raw.bank(9, address), Some(address));
    }
    let mut b = Bank::read(&fixture(), None).unwrap();
    // A second, differently tuned bank, with all 128 programs.
    for i in 0..128 {
        let mut regions = b.presets[&(0, i)].clone();
        regions[0].cents = 1200;
        b.presets.insert((1, i), regions);
    }
    let mut p = Player::new(b, 48000.0);
    for n in 0..128 {
        let mut play = |mode: usize, high: u16, low: u16| {
            p.reset();
            let dest = resolve(&m, mode, 1, (high << 7) | low).unwrap();
            assert!(p.press_preset(1, 60, 100, (dest, n)));
            (0..80).map(|_| p.next(0.0)).collect::<Vec<_>>()
        };
        let plain = play(1, 121, 0);
        let variation = play(1, 121, 1);
        assert_ne!(plain, variation);
        assert_eq!(variation, play(2, 1, 0));
        assert_eq!(variation, play(3, 0, 1));
        assert_eq!(variation, play(4, 0, 1));
    }
    assert!(!p.press_preset(0, 60, 100, (99, 0)));
}

#[test]
fn wav_stereo_pitch_release_and_bad_input() {
    for (kind, bits, bytes) in [
        (1, 8, vec![192]),
        (1, 16, vec![0, 64]),
        (1, 24, vec![0, 0, 64]),
        (1, 32, vec![0, 0, 0, 64]),
        (3, 32, 0.5f32.to_le_bytes().to_vec()),
        (3, 64, 0.5f64.to_le_bytes().to_vec()),
    ] {
        let a = Wave::read(&riff(kind, bits, 1, &bytes)).unwrap();
        assert_eq!(a.frames, [[0.5, 0.5]]);
        assert_eq!((a.rate, a.root), (48000, 69));
    }
    for bytes in [
        riff(3, 32, 1, &f32::NAN.to_le_bytes()),
        riff(1, 16, 2, &[1, 2]),
        riff(1, 24, 1, &[]),
        riff(1, 64, 1, &[0; 8]),
    ] {
        assert!(Wave::read(&bytes).is_err());
    }
    let bytes = riff(1, 16, 2, &[0, 64, 0, 192, 0, 32, 0, 224].repeat(1024));
    for length in 0..bytes.len() {
        assert!(Wave::read(&bytes[..length]).is_err());
    }
    let mut w = Wave::read(&bytes).unwrap();
    w.press(2, 69, 127, 69, 48000.0);
    assert_eq!(w.next(0.0), [0.5, -0.5]);
    assert_eq!(w.next(0.0), [0.25, -0.25]);
    w.reset();
    w.press(2, 81, 127, 69, 48000.0);
    assert_eq!(w.next(0.0), [0.5, -0.5]);
    assert_eq!(w.next(0.0), [0.5, -0.5]);
    w.release(1, 81, 48000.0);
    assert_eq!(w.next(0.0), [0.5, -0.5]);
    w.release(2, 81, 48000.0);
    for _ in 0..481 {
        w.next(0.0);
    }
    assert_eq!(w.next(0.0), [0.0; 2]);
}

fn folder() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "volund-library-{}-{:?}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    dir
}

#[test]
fn a_library_survives_a_move_and_rejects_a_swap() {
    let dir = folder();
    let file = dir.join("user sample.wav");
    let moved = dir.join("moved.wav");
    let sf = dir.join("fixture.sf2");
    let mapping = dir.join("map.txt");
    fs::write(&file, riff(1, 16, 1, &[0, 64])).unwrap();
    fs::write(&sf, fixture()).unwrap();
    fs::write(&mapping, "GS 1 3 0").unwrap();
    let id = catalog::add(&dir, 2, &file, "", None).unwrap();
    assert!(catalog::add(&dir, SLOTS + 1, &file, "", None).is_err());
    assert!(catalog::add(&dir, 2, &sf, "", None).is_err());
    assert!(catalog::add(&dir, 3, &sf, "GS 0 0 801", None).is_err());
    let mapped = catalog::add(&dir, 3, &sf, &catalog::rules(&mapping).unwrap(), None).unwrap();
    let mut a = Asset::load(&dir, 3, 48000.0, LIMIT).unwrap();
    assert!(a.size > 0);
    assert_ne!(a.digest, mapped);
    assert_eq!(a.mapping.get(&(2, 131)), Some(&0));
    if let Sound::Sf2(p) = &a.sound {
        assert_eq!(p.bank.presets.len(), 129);
    } else {
        panic!("wrong instrument")
    }
    a.reset();
    assert!(Asset::load(&dir, 3, 48000.0, 1).is_err());
    let l = Library::prepare(&dir, 48000.0);
    assert_eq!(l.find(id), Some(1));
    if let Sound::Wav(w) = &l.slots[1].as_ref().unwrap().sound {
        assert_eq!(w.frames[0], [0.5; 2]);
    } else {
        panic!("wrong instrument")
    }
    fs::rename(&file, &moved).unwrap();
    assert!(Asset::load(&dir, 2, 48000.0, LIMIT).is_err());
    fs::write(&file, riff(1, 16, 1, &[0, 32])).unwrap();
    assert!(Library::prepare(&dir, 48000.0).find(id).is_none());
    assert!(catalog::relink(&dir, 2, &file).is_err());
    assert_eq!(catalog::relink(&dir, 2, &moved).unwrap(), id);
    assert_eq!(entry(&dir, 2).unwrap().id, super::library::hex(id));
    fs::rename(dir.join("002.slot"), dir.join("009.slot")).unwrap();
    assert_eq!(Library::prepare(&dir, 48000.0).find(id), Some(8));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_new_file_never_pushes_out_a_registered_one() {
    let dir = folder();
    let file = |n: u8| {
        let path = dir.join(format!("{n}.wav"));
        fs::write(&path, riff(1, 16, 1, &[n, 64])).unwrap();
        path
    };
    let limit = riff(1, 16, 1, &[0, 64]).len() * 2;
    let add = |slot, n| catalog::add_within(&dir, slot, &file(n), "", None, limit);
    let used = add(50, 1).unwrap();
    add(2, 2).unwrap();
    assert!(add(1, 3).unwrap_err().contains("Does not fit"));
    assert!(entry(&dir, 1).is_err());
    assert_eq!(Library::prepare(&dir, 48000.0).find(used), Some(49));
    fs::remove_file(super::library::index(&dir, 2)).unwrap();
    add(1, 3).unwrap();
    // A registered file on a drive that is away still has its place.
    fs::rename(dir.join("1.wav"), dir.join("away.wav")).unwrap();
    assert!(add(2, 2).unwrap_err().contains("Does not fit"));
    fs::rename(dir.join("away.wav"), dir.join("1.wav")).unwrap();
    assert_eq!(Library::prepare(&dir, 48000.0).find(used), Some(49));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_entry_is_published_without_hard_links_and_never_replaced() {
    let dir = folder();
    let (temp, target) = (dir.join("a.tmp"), dir.join("a.slot"));
    fs::write(&temp, "new").unwrap();
    let none = |_: &std::path::Path, _: &std::path::Path| Err(std::io::ErrorKind::Unsupported.into());
    catalog::publish(&temp, &target, none).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"new");
    fs::write(&target, "old").unwrap();
    assert!(catalog::publish(&temp, &target, none).is_err());
    assert!(catalog::publish(&temp, &target, |a, b| fs::hard_link(a, b)).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"old");
    fs::remove_dir_all(dir).unwrap();
}

/// The real program. A repair succeeds even while another slot is still broken, and only `list` says no
#[test]
fn a_repair_is_not_blamed_for_another_broken_slot() {
    use std::process::Command;
    let dir = folder();
    let shelf = dir.join(format!("shelf{}", std::env::consts::EXE_SUFFIX));
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/gm/shelf.rs");
    let built = Command::new("rustc").args(["--edition=2024", source, "-o"]).arg(&shelf).status();
    assert!(built.unwrap().success());
    let run = |args: &[&str]| {
        let out = Command::new(&shelf).args(args).env("VOLUND_LIBRARY", &dir).output().unwrap();
        out.status.success()
    };
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    for (slot, n) in [("1", 1), ("2", 2)] {
        fs::write(path(slot), riff(1, 16, 1, &[n, 64])).unwrap();
        assert!(run(&["add", slot, &path(slot)]));
        fs::rename(path(slot), path(&format!("moved {slot}"))).unwrap();
    }
    assert!(!run(&["list"]));
    assert!(run(&["relink", "1", &path("moved 1")]));
    assert!(!run(&["list"]));
    assert!(!run(&["relink", "2", &path("moved 1")]));
    assert!(run(&["relink", "2", &path("moved 2")]));
    assert!(run(&["list"]));
    fs::remove_dir_all(dir).unwrap();
}
