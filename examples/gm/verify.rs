//! Test the bank reader and player without downloading or bundling any recordings.
#[path = "src/bank.rs"]
mod bank;
#[path = "../../tool/hash.rs"]
pub mod hash;
#[path = "src/player.rs"]
mod player;

use bank::Bank;
use player::Player;

fn chunk(name: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut bytes = [name.as_slice(), &(payload.len() as u32).to_le_bytes(), payload].concat();
    if payload.len() & 1 != 0 {
        bytes.push(0);
    }
    bytes
}

fn put(b: &mut [u8], offset: usize, x: u16) {
    b[offset..offset + 2].copy_from_slice(&x.to_le_bytes());
}

// Every program has its own preset. All point at an eight-sample synthetic pulse.
fn fixture() -> Vec<u8> {
    let mut phdr = vec![0; 130 * 38];
    let mut pbag = vec![0; 130 * 4];
    let mut pgen = vec![0; 130 * 4];
    for i in 0..130 {
        put(&mut phdr, i * 38 + 20, (i % 128) as u16);
        if i == 128 {
            put(&mut phdr, i * 38 + 22, 128);
        }
        put(&mut phdr, i * 38 + 24, i as u16);
        put(&mut pbag, i * 4, i as u16);
        put(&mut pgen, i * 4, 41);
    }
    let mut inst = vec![0; 44];
    put(&mut inst, 42, 1);
    let mut shdr = vec![0; 92];
    for (at, n) in [(24, 8), (28, 1), (32, 6), (36, 48000), (40, 60), (44, 1)] {
        put(&mut shdr, at, n);
    }
    let mut pd = b"pdta".to_vec();
    for (name, data) in [
        (b"phdr", phdr),
        (b"pbag", pbag),
        (b"pgen", pgen),
        (b"inst", inst),
        (b"ibag", vec![0, 0, 0, 0, 4, 0, 0, 0]),
        (
            b"igen",
            vec![43, 0, 35, 81, 44, 0, 32, 127, 54, 0, 1, 0, 53, 0, 0, 0, 0, 0, 0, 0],
        ),
        (b"shdr", shdr),
    ] {
        pd.extend(chunk(name, &data));
    }
    let mut sd = b"sdta".to_vec();
    sd.extend(chunk(b"smpl", &[0, 0, 0, 32, 0, 64, 0, 32, 0, 0, 0, 128, 0, 0, 0, 0]));
    chunk(
        b"RIFF",
        &[b"sfbk".as_slice(), &chunk(b"LIST", &sd), &chunk(b"LIST", &pd)].concat(),
    )
}

#[test]
fn every_program_and_drum_key_plays_and_reopens() {
    let bytes = fixture();
    let bank = Bank::read(&bytes, None).unwrap();
    let restored = Bank::read(&bytes, Some(&bank.digest)).unwrap();
    let render = |bank| {
        let mut p = Player::new(bank, 48000.0);
        let mut out = Vec::new();
        for (channel, number, key) in (0..128).map(|n| (n % 9, n, 60)).chain((35..=81).map(|k| (9, 0, k))) {
            p.reset();
            assert!(p.press(channel, key, 100, 0, number));
            let sound = (0..512).map(|_| p.next(0.0)).collect::<Vec<_>>();
            assert!(sound[256..].iter().any(|frame| frame[0] != 0.0));
            p.release(channel, key);
            for _ in 0..512 {
                p.next(0.0);
            }
            assert_eq!(p.next(0.0), [0.0; 2]);
            out.extend(sound);
        }
        assert!(!p.press(0, 60, 31, 0, 0));
        assert!(!p.press(0, 82, 127, 0, 0));
        assert!(!p.press(0, 60, 127, 1, 0));
        assert!(!p.press(9, 60, 127, 0, 1));
        out
    };
    assert_eq!(render(bank), render(restored));
}

#[test]
fn a_changed_missing_or_broken_bank_never_plays_instead() {
    let mut bytes = fixture();
    let digest = Bank::read(&bytes, None).unwrap().digest;
    let at = |id: &[u8]| bytes.windows(4).position(|x| x == id).unwrap() + 8;
    let (sample, link, pcm) = (at(b"shdr"), at(b"igen") + 14, at(b"smpl"));
    bytes[pcm] ^= 1;
    assert!(Bank::read(&bytes, Some(&digest)).is_err());
    assert!(Bank::open(std::path::Path::new(""), None).is_err());
    for n in [0, 4, 8, 11, 12, 20, bytes.len() - 1] {
        assert!(Bank::read(&bytes[..n], None).is_err());
    }
    for pos in [sample + 24, sample + 28, sample + 32, link] {
        let mut broken = bytes.clone();
        put(&mut broken, pos, u16::MAX);
        assert!(Bank::read(&broken, None).is_err());
    }
}

#[test]
fn a_shared_sample_can_have_two_different_filter_cutoffs() {
    let sound = |cutoff| {
        let mut bytes = fixture();
        // Replace the velocity range with an initial filter cutoff in absolute cents.
        let at = bytes.windows(4).position(|x| x == b"igen").unwrap() + 12;
        put(&mut bytes, at, 8);
        put(&mut bytes, at + 2, cutoff);
        let mut p = Player::new(Bank::read(&bytes, None).unwrap(), 48000.0);
        assert!(p.press(0, 60, 100, 0, 0));
        (0..512).map(|_| p.next(0.0)[0]).collect::<Vec<_>>()
    };
    let dark = sound(6900);
    let bright = sound(11073);
    assert!(dark.iter().chain(&bright).all(|x| x.is_finite()));
    let energy = |samples: &[f32]| samples.iter().map(|x| x * x).sum::<f32>();
    assert!(energy(&dark) > 0.0 && energy(&dark) < energy(&bright));
}

#[path="sampler/catalog.rs"]
mod catalog;
#[path="sampler/library.rs"]
mod library;
#[path="sampler/map.rs"]
mod map;
#[path="sampler/wave.rs"]
mod wave;
#[path="sampler/checks.rs"]
mod checks;

#[test]
fn the_first_frame_can_be_inside_the_loop() {
    let mut bytes = fixture();
    let offset = bytes.windows(4).position(|x| x == b"igen").unwrap() + 12;
    put(&mut bytes, offset, 0);
    put(&mut bytes, offset + 2, 4);
    let mut player = Player::new(Bank::read(&bytes, None).unwrap(), 48000.0);
    assert!(player.press(0, 60, 100, 0, 0));
    assert_eq!(player.next(0.0), [0.0; 2]);
    assert!(player.next(0.0)[0] < 0.0);
    assert!(player.next(0.0)[0] > 0.0);
    put(&mut bytes, offset + 2, 6);
    assert!(Bank::read(&bytes, None).is_err());
}

#[test]
fn a_preset_can_reduce_the_pitch_step_to_zero() {
    let mut bytes = fixture();
    let at = |id: &[u8]| bytes.windows(4).position(|x| x == id).unwrap() + 8;
    let (instrument, preset, bags) = (at(b"igen") + 4, at(b"pgen"), at(b"pbag"));
    put(&mut bytes, instrument, 56);
    put(&mut bytes, instrument + 2, 8);
    put(&mut bytes, preset, 56);
    put(&mut bytes, preset + 2, (-75_i16) as u16);
    for i in 1..130 {
        put(&mut bytes, bags + 4 * i, (i + 1) as u16);
    }
    let b = Bank::read(&bytes, None).unwrap();
    assert_eq!(b.presets[&(0, 0)][0].scale, 0);
    assert_eq!(b.presets[&(0, 1)][0].scale, 8);
    put(&mut bytes, instrument + 2, 3000);
    assert!(Bank::read(&bytes, None).is_err());
}

#[test]
fn a_zone_can_leave_the_root_key_to_the_sample() {
    let mut bytes = fixture();
    let at = |id: &[u8]| bytes.windows(4).position(|x| x == id).unwrap() + 8;
    let (zone, sample) = (at(b"igen") + 4, at(b"shdr") + 40);
    put(&mut bytes, zone, 58);
    for (own, header, root) in [(-1, 60, 60), (-1, 72, 72), (-1, 200, 60), (48, 72, 48), (-1, 255, 255)] {
        put(&mut bytes, zone + 2, own as u16);
        bytes[sample] = header;
        let bank = Bank::read(&bytes, None).unwrap();
        assert_eq!(bank.presets[&(0, 0)][0].root, root, "{own} {header}");
    }
}

#[test]
fn leftovers_in_a_bank_are_skipped_and_counted() {
    let mut bytes = fixture();
    let at = |id: &[u8]| bytes.windows(4).position(|x| x == id).unwrap() + 8;
    let (presets, zones) = (at(b"phdr"), at(b"pgen"));
    // Preset 0 gets a second zone with no instrument, and preset 1 is left with no zones.
    put(&mut bytes, presets + 38 + 24, 2);
    put(&mut bytes, zones + 4, 51);
    let bank = Bank::read(&bytes, None).unwrap();
    assert_eq!((bank.presets.len(), bank.names.len(), bank.skipped), (128, 128, 2));
    let mut p = Player::new(bank, 48000.0);
    assert!(p.press(0, 60, 100, 0, 0));
    assert!(!p.press(0, 60, 100, 0, 1));
    assert!(p.press(0, 60, 100, 0, 2));
}

#[test]
fn an_exclusive_group_stops_a_note_of_the_same_sample() {
    let mut bytes = fixture();
    let zone = bytes.windows(4).position(|x| x == b"igen").unwrap() + 12;
    put(&mut bytes, zone, 57);
    put(&mut bytes, zone + 2, 1);
    let play = |keys: &[u8], layers: usize| {
        let mut bank = Bank::read(&bytes, None).unwrap();
        let drums = bank.presets.get_mut(&(128, 0)).unwrap();
        *drums = vec![drums[0]; layers];
        let mut p = Player::new(bank, 48000.0);
        for &key in keys {
            assert!(p.press(9, key, 100, 0, 0));
        }
        (0..256).map(|_| p.next(0.0)[0]).collect::<Vec<_>>()
    };
    let closed = play(&[42], 1);
    assert!(closed.iter().any(|&x| x != 0.0));
    assert_eq!(play(&[46, 42], 1), closed);
    // The layers of one press belong together.
    assert_eq!(play(&[46, 42], 2), closed.iter().map(|x| x * 2.0).collect::<Vec<_>>());
}

#[test]
fn an_exclusive_group_stays_within_its_preset() {
    let mut bytes = fixture();
    let zone = bytes.windows(4).position(|x| x == b"igen").unwrap() + 12;
    put(&mut bytes, zone, 57);
    put(&mut bytes, zone + 2, 1);
    let play = |notes: &[(u8, u8)]| {
        let mut p = Player::new(Bank::read(&bytes, None).unwrap(), 48000.0);
        for &(key, program) in notes {
            assert!(p.press(0, key, 100, 0, program));
        }
        (0..256).map(|_| p.next(0.0)[0]).collect::<Vec<_>>()
    };
    let (first, second) = (play(&[(60, 0)]), play(&[(64, 1)]));
    let both: Vec<_> = first.iter().zip(&second).map(|(a, b)| a + b).collect();
    assert_eq!(play(&[(60, 0), (64, 1)]), both, "another preset of the channel goes on");
    assert_eq!(play(&[(60, 0), (64, 0)]), play(&[(64, 0)]), "the same preset stops");
}
