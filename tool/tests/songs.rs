//! The records of songs from earlier versions, and the fingerprint of sound (docs/spec.md, chapter 15)

use super::scene::{Scene, replaced};
use crate::songs::{Move, PARTS, Print, Record, Song, decode, encode, made_by, read};

const FRAMES: usize = 88200; // a length that cannot be divided by 32

/// Noise with an average of −20 dBFS
fn noise(seed: u32) -> Vec<Vec<f32>> {
    let mut x = seed;
    let mut one = || {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(x as i32) / f64::from(i32::MAX) * 0.173_205
    };
    (0..2).map(|_| (0..FRAMES).map(|_| one() as f32).collect()).collect()
}
/// Adds change(channel, place) to sound
fn changed(sound: &[Vec<f32>], change: impl Fn(usize, usize) -> f64) -> Vec<Vec<f32>> {
    let one = |(c, x): (usize, &Vec<f32>)| x.iter().enumerate().map(|(i, x)| (f64::from(*x) + change(c, i)) as f32).collect();
    sound.iter().enumerate().map(one).collect()
}
fn db(x: f64) -> f64 {
    20.0 * x.log10()
}

/// Does the difference read from the fingerprints alone match the one computed from the sound itself?
#[test]
fn the_size_of_a_difference() {
    let old = noise(1);
    let other = noise(2);
    let print = Print::of(&old);
    for level in [-20.0, -60.0, -100.0, -120.0, -140.0] {
        let scale = 10_f64.powf((level + 20.0) / 20.0);
        for (name, now) in [
            ("noise", changed(&old, |c, i| f64::from(other[c][i]) * scale)),
            ("sine wave", changed(&old, |_, i| (i as f64 * 0.0131).sin() * 0.1414 * scale)),
            ("direct current", changed(&old, |_, _| 0.1 * scale)),
        ] {
            let gaps = print.gaps(&Print::of(&now));
            for (part, gap) in gaps.iter().enumerate() {
                let inside = |i: &usize| *i * PARTS / FRAMES == part;
                let sum: f64 = (0..2).flat_map(|c| (0..FRAMES).filter(inside).map(move |i| (c, i))).map(|(c, i)| (f64::from(now[c][i]) - f64::from(old[c][i])).powi(2)).sum();
                let real = (sum / (2.0 * (FRAMES / PARTS) as f64)).sqrt();
                assert!((db(*gap) - db(real)).abs() < 12.0, "{name} {level} dB, number {part}: {} and {}", db(*gap), db(real)); // a single stretch varies
            }
            let all = (gaps.iter().map(|gap| gap * gap).sum::<f64>() / PARTS as f64).sqrt();
            assert!((db(all) - level).abs() < 1.5, "{name} {level} dB: {}", db(all));
        }
    }
}

/// Even a difference in the last bit of 1 sample shows
#[test]
fn the_smallest_difference() {
    let old = noise(1);
    let print = Print::of(&old);
    assert_eq!(print, Print::of(&old.clone()));
    for (channel, at) in [(0, 0), (1, FRAMES - 1), (0, 44_100)] {
        let mut now = old.clone();
        now[channel][at] = f32::from_bits(now[channel][at].to_bits() ^ 1);
        assert_ne!(print, Print::of(&now));
    }
    let mut now = old.clone();
    now[0].swap(10, 11);
    assert_ne!(print, Print::of(&now));

    // the sign of 0 and very small numbers, which differ between CPUs, do not count as a difference
    let quiet = |x: f32| Print::of(&[vec![x; 1000], vec![0.0; 1000]]);
    assert!([-0.0, 1e-39, -1e-39, 1e-31].into_iter().all(|x| quiet(x) == quiet(0.0)));
    assert_ne!(quiet(1e-29), quiet(0.0));
}

/// The time of the place that differs is known
#[test]
fn the_place_of_a_difference() {
    let old = noise(1);
    let click = changed(&old, |c, i| if (c, i) == (1, FRAMES * 3 / 4 + 5) { 0.5 } else { 0.0 });
    let gaps = Print::of(&old).gaps(&Print::of(&click));
    let loud: Vec<usize> = (0..PARTS).filter(|part| gaps[*part] > 1e-6).collect();
    assert_eq!(loud, [PARTS * 3 / 4]);
    let broken = changed(&old, |_, i| if i == 10 { f64::NAN } else { 0.0 });
    assert!(Print::of(&old).gaps(&Print::of(&broken))[0].is_nan());
}

/// Can it be compared forever with fingerprints kept earlier? If the numbers here change, all the records of released products become useless
#[test]
fn a_print_kept_forever() {
    let sound = [(0..3200).map(|i| ((i * 37 % 101) as f32 - 50.0) / 64.0).collect::<Vec<f32>>(), (0..3200).map(|i| ((i * 53 % 97) as f32 - 48.0) / 128.0).collect()];
    let song = Song { name: "a".to_string(), rate: 48000, sidechain: false, state: vec![1, 2, 3], moves: Vec::new(), print: Print::of(&sound) };
    let content = Record { version: "1.0.0".to_string(), songs: vec![song] }.content();
    assert_eq!(content, KEPT, "{content}");
}
const KEPT: &str = r#"# Written by volund temper --record. Do not edit it; commit it
format = 1

[[song]]
name  = "a"
rate  = 48000
state = "AQID"
bits  = "1528b7529be490bc"
sound = "MEbivOH11j5VZB69UuOzvutf2L5L+py+XvC8PT4PMb65Zo++0e8SP6WSjD4BzgM+47EcvhkKs77Klwo+VilDPil2CT6HzFg/vM47vejVjr75D2m9UuOzvY49n74m04G+nrJUPe35gL1VZJ49T2JJvkSiFL/xYa2+tszmPBdFjj67CRe+iYgeP/f0EL9nfFs9f5btvqS0qb4Inly+k2ERP8xcLz7D0BA7QLI4v+qBdT7h9Va9uU3RPRDURz/1OEu/VWSevsPQELvcr0c/LbyYvsjbxL6fkDe/l8k9v5Umtr6YpyA+JDnZOzZIt73h9Va+E+bAPrbDBz3h9da9h13nPjPHzL7zBLW8bX6wvcxcrz4SCN4+XvC8PZUmtj01jHE+/xG+PUvhXj6Lo/Y9SGB0vtku3b6HXec+k2GRPgKTqD7GyUu/7KwsP/7dJz9b9wG/GfF0PhxyX754xhS+Pg8xvjA9Az6j74Q+2+oiPVYpw74Ows6+JvUevkv6nD57UF6+VwemPv5MGb4pXcs+hnalvjgNXD4omKY+8IPKvXppnD5DM6O+eMYUPmygzT63qsk+BTawvgRYTT6/T6a9JMEIP3mLub2Lo3a+hZhCvWT78L76XD0/F07tvtJehL2bMeo9hEIPPxB+lD4UxKO+F07tPn+WbT5CVUA+ifcPPzWDkj4="
"#; // values that were confirmed to be the same when computed again in another language

// ---- Files ----

fn record() -> Record {
    let song = |name: &str, moves: Vec<Move>, sidechain: bool| {
        Song { name: name.to_string(), rate: 44100, sidechain, state: name.bytes().collect(), moves, print: Print::of(&noise(3)) }
    };
    let moves = vec![Move { time: 2, n: 3, value: 0.417 }, Move { time: 34, n: 4, value: 1.0 }];
    Record { version: "0.10.0".to_string(), songs: vec![song("default", Vec::new(), true), song("moving", moves, false)] }
}

#[test]
fn a_record_read_back() {
    let scene = Scene::new();
    let folder = scene.path("states");
    assert!(read(&folder).unwrap().is_empty()); // the folder does not have to exist
    let record = record();
    scene.put("states/.gitkeep", "");
    for version in ["0.10.0", "0.9.1", "0.9.0", "1.0.0"] {
        scene.put(&format!("states/{version}.toml"), record.content().replace('\n', if version == "0.9.1" { "\r\n" } else { "\n" }));
    }
    let all = read(&folder).unwrap();
    assert_eq!(all.iter().map(|one| &*one.version).collect::<Vec<_>>(), ["0.9.0", "0.9.1", "0.10.0", "1.0.0"]); // the oldest first
    for one in &all {
        assert_eq!(one.content(), record.content());
        assert_eq!((one.songs[1].moves.clone(), one.songs[0].sidechain, one.songs[1].sidechain), (record.songs[1].moves.clone(), true, false));
        assert_eq!((&one.songs[0].print, &*one.songs[0].state), (&record.songs[0].print, &b"default"[..]));
    }
}

#[test]
fn a_broken_record() {
    let good = record().content();
    let sound = good.lines().find(|line| line.starts_with("sound")).unwrap();
    let cases = [
        (String::new(), "0.1.0.toml:1: there are no songs"),
        (replaced(&good, "format = 1", "format = 2"), "0.1.0.toml:2: written by a newer VOLUND"),
        (replaced(&good, "rate  = 44100", "rate = 0"), "0.1.0.toml:4: default is incomplete"),
        (replaced(&good, "[2, 3, 0.417]", "[0, 3, 0.417]"), "0.1.0.toml:12: moving is incomplete"),
        (replaced(&good, "[2, 3, 0.417]", "[2, 3]"), "0.1.0.toml:12: moving is incomplete"),
        (replaced(&good, sound, "sound = \"AAAA\""), "0.1.0.toml:4: default is incomplete"),
        (replaced(&good, "state = \"", "state = \"?"), "0.1.0.toml:4: default is incomplete"),
        (good.replace("bits", "bit"), "0.1.0.toml:4: default is incomplete"),
        (good + "[[song", "0.1.0.toml:19: "),
    ];
    for (text, told) in cases {
        let scene = Scene::new();
        scene.put("0.1.0.toml", &text);
        let why = read(&scene.root).err().unwrap_or_else(|| panic!("it can be read: {text}"));
        assert!(why.starts_with(told), "{why}");
    }
}

#[test]
fn base64() {
    for (data, text) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")] {
        assert_eq!((&*encode(data.as_bytes()), decode(text).as_deref()), (text, Some(data.as_bytes()))); // the examples of RFC 4648
    }
    let all: Vec<u8> = (0..=255).collect();
    assert_eq!(decode(&encode(&all)), Some(all));
    for bad in ["Z", "Zg", "Zg=", "Z===", "====", "Zg==Zg==", "Zg=v", "Zm9?", "Zm9v\n"] {
        assert_eq!(decode(bad), None, "{bad}");
    }
}

#[test]
fn the_version_in_a_state() {
    let state = b"VOLUND\x01\0\x99\0\0\0INFO\x0c\0\0\0????com.a\x000.1.0\0PARM";
    assert_eq!(made_by(state).as_deref(), Some("0.1.0"));
    assert!([&b"VOLUND"[..], b"", b"OTHER!\x01\0\x99\0\0\0INFO\x0c\0\0\0????com.a\x000.1.0\0", &state[..30]].into_iter().all(|bad| made_by(bad).is_none()));
}
