//! The format of a saved state, and loading it (docs/spec.md, chapter 9)

use super::*;

// ---- Puts together a saved state, written by looking only at the specification ----

fn crc(s: &[u8]) -> u32 {
    !s.iter().fold(!0, |c, byte| (0..8).fold(c ^ u32::from(*byte), |c, _| (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())))
}
/// `size` is changed to write a length that is not true
fn chunk_of(kind: &[u8], body: &[u8], size: u32) -> Vec<u8> {
    let head = [kind, &size.to_le_bytes()].concat();
    [&head, &crc(&[&head, body].concat()).to_le_bytes()[..], body].concat()
}
pub(super) fn chunk(kind: &[u8], body: &[u8]) -> Vec<u8> {
    chunk_of(kind, body, body.len() as u32)
}
fn head(size: u32) -> Vec<u8> {
    [b"VOLUND", &1_u16.to_le_bytes()[..], &size.to_le_bytes()].concat()
}
pub(super) fn file(chunks: &[u8]) -> Vec<u8> {
    [&head(chunks.len() as u32), chunks].concat()
}
fn body(values: &[(u32, f64)]) -> Vec<u8> {
    let each = values.iter().flat_map(|(n, plain)| [&n.to_le_bytes()[..], &plain.to_le_bytes()].concat());
    (values.len() as u32).to_le_bytes().into_iter().chain(each).collect()
}
pub(super) fn parm(values: &[(u32, f64)]) -> Vec<u8> {
    chunk(b"PARM", &body(values))
}

const VALUES: [(u32, f64); 9] = [(BYPASS, 1.0), (MIX, 25.0), (OUTPUT, -6.0), (AUTO, 1.0), (DELTA, 1.0), (GAIN, -12.5), (LEVEL, 0.75), (MODE, 2.0), (SIZE, 1.0)];

#[track_caller]
fn assert_has(rig: &Rig, values: &[(u32, f64)]) {
    for &(param, plain) in values {
        let now = INFO.params[param as usize - 1].to_plain(rig.value(param));
        assert!((now - plain).abs() < 1e-9, "{param} is {now} (should be {plain})");
    }
}

/// A plugin whose settings have been chosen
struct Picky {
    rig: Rig,
    before: Vec<u8>,
}
impl Picky {
    fn new() -> Self {
        let rig = rig::<Gain>(&[(GAIN, 0.3), (LEVEL, 0.6), (MODE, 1.0)]);
        let before = rig.save();
        Picky { rig, before }
    }
    /// Does it refuse to load, without a single setting changing?
    #[track_caller]
    fn refuses(&self, data: &[u8]) {
        assert!(!self.rig.load(data), "it was loaded: {data:?}");
        assert_eq!(self.rig.save(), self.before);
    }
}

#[test]
fn state_is_written_in_the_order_of_the_spec() {
    assert_eq!(crc(b"123456789"), 0xCBF4_3926);
    let rig = rig::<Gain>(&[]);
    assert!(rig.load(&file(&parm(&VALUES))));
    let info = chunk(b"INFO", b"com.example.unit\x001.2.3\0");
    let plain = [info, parm(&VALUES)].concat();
    assert_eq!(rig.save(), file(&plain));
    // the size of the window comes after that, once there is one. A strange one is as if there were none, and one that is cut off is refused
    let sized = |zoom: &[u8]| file(&[&plain[..], &chunk(b"VIEW", zoom)].concat());
    for strange in [0.0_f32, -1.0, f32::NAN, f32::INFINITY] {
        assert!(rig.load(&sized(&strange.to_le_bytes())));
        assert_eq!(rig.save(), file(&plain));
    }
    assert!(!rig.load(&sized(&[0; 3])));
    assert!(rig.load(&sized(&1.25_f32.to_le_bytes())));
    assert_eq!(rig.save(), sized(&1.25_f32.to_le_bytes()));
}

#[test]
fn state_there_and_back_keeps_values_however_often_repeated() {
    let mut dice = Dice(51);
    for _ in 0..200 {
        let any = |p: &ParamInfo| (p.n, if p.steps.is_empty() { dice.unit() } else { dice.below(p.steps.len()) as f64 });
        let settings: Vec<_> = INFO.params.iter().map(any).collect();
        let (saved, to) = (rig::<Gain>(&settings).save(), rig::<Gain>(&[]));
        assert!(to.load(&saved));
        for _ in 0..100 {
            assert!(to.load(&to.save()));
        }
        for (param, x) in settings {
            assert!((to.value(param) - x).abs() < 1e-12);
        }
    }
}

#[test]
fn state_cut_off_is_refused_at_any_length() {
    let (picky, saved) = (Picky::new(), rig::<Gain>(&[]).save());
    (0..saved.len()).for_each(|n| picky.refuses(&saved[..n]));
    assert!(picky.rig.load(&saved));
}

#[test]
fn state_broken_by_even_1_bit_is_refused() {
    let (picky, mut data) = (Picky::new(), rig::<Gain>(&[]).save());
    for at in 0..data.len() {
        for bit in 0..8 {
            data[at] ^= 1 << bit;
            picky.refuses(&data);
            data[at] ^= 1 << bit;
        }
    }
    assert!(picky.rig.load(&data));
}

#[test]
fn state_of_random_bytes_is_refused() {
    let (picky, mut dice) = (Picky::new(), Dice(52));
    let mut junk = |n| (0..n).map(|_| dice.next() as u8).collect::<Vec<_>>();
    for k in 0..3000 {
        let some = junk(k * 7 % 200);
        picky.refuses(&some);
        picky.refuses(&file(&some));
        picky.refuses(&file(&chunk(b"PARM", &some)));
        picky.refuses(&file(&[parm(&VALUES), junk(1 + k % 40)].concat()));
    }
}

#[test]
fn state_with_untrue_sizes_is_refused() {
    let (picky, good, inside) = (Picky::new(), parm(&VALUES), body(&VALUES));
    let (all, len, count) = (good.len() as u32, inside.len() as u32, VALUES.len() as u32);
    for size in [0, 1, 11, all - 1, all + 1, 64 << 20, u32::MAX] {
        picky.refuses(&[head(size), good.clone()].concat());
    }
    // If it says that it is over the limit of 64 MB, its contents are not read
    assert_eq!(picky.rig.load_by(&[head((64 << 20) - 11), good].concat(), usize::MAX), (false, 12));
    for size in [0, len - 12, len + 1, u32::MAX] {
        picky.refuses(&file(&chunk_of(b"PARM", &inside, size)));
    }
    for count in [0, count - 1, count + 1, u32::MAX, 0x1555_5555 + count] {
        picky.refuses(&file(&chunk(b"PARM", &[&count.to_le_bytes(), &inside[4..]].concat())));
    }
    for extra in 1..12 {
        picky.refuses(&file(&chunk(b"PARM", &[&inside[..], &vec![b'x'; extra]].concat())));
    }
}

#[test]
fn state_skips_unknown_chunks_and_numbers_and_missing_ones_default() {
    let rig = rig::<Gain>(&[]);
    assert!(rig.load(&file(&[chunk(b"WHAT", "中身".as_bytes()), parm(&VALUES), chunk(b"LAST", b"")].concat())));
    assert_has(&rig, &VALUES);

    assert!(rig.load(&file(&parm(&[(GAIN, 6.0)]))));
    assert_has(&rig, &[(BYPASS, 0.0), (MIX, 100.0), (OUTPUT, 0.0), (AUTO, 0.0), (DELTA, 0.0), (GAIN, 6.0), (LEVEL, 0.0), (MODE, 0.0), (SIZE, 0.0)]);

    let mut more = [&VALUES[..], &[(4_000_000_000, 3.0), (10, 2.0), (0, 1.0)]].concat();
    more.reverse();
    assert!(rig.load(&file(&parm(&more))));
    assert_has(&rig, &VALUES);
}

#[test]
fn state_strange_values_become_the_default_or_the_end_of_the_range() {
    let rig = rig::<Gain>(&[]);
    assert!(rig.load(&file(&parm(&[(MIX, f64::NAN), (OUTPUT, f64::NEG_INFINITY), (GAIN, 1e300), (LEVEL, -5.0), (MODE, 99.0), (SIZE, -1.0)]))));
    assert_has(&rig, &[(MIX, 100.0), (OUTPUT, 0.0), (GAIN, 12.0), (LEVEL, 0.0), (MODE, 2.0), (SIZE, 0.0)]);
}

#[test]
fn state_in_a_newer_format_version_is_refused() {
    let picky = Picky::new();
    for format in [0_u16, 2, 256, 65535] {
        let mut data = file(&parm(&VALUES));
        data[6..8].copy_from_slice(&format.to_le_bytes());
        picky.refuses(&data);
    }
}

#[test]
fn state_of_another_product_is_not_loaded() {
    let picky = Picky::new();
    for id in ["com.example.unix\0", "com\0", "com.example.unit", "com.example.unit2\0", ""] {
        picky.refuses(&file(&[chunk(b"INFO", format!("{id}1.2.3\0").as_bytes()), parm(&VALUES)].concat()));
    }
    assert!(picky.rig.load(&file(&[chunk(b"INFO", b"com.example.unit\x009.9.9\0"), parm(&VALUES)].concat())));
    assert_has(&picky.rig, &VALUES);
}

#[test]
fn state_reads_only_its_own_part_even_in_pieces_with_data_after_it() {
    let from = rig::<Gain>(&[]);
    assert!(from.load(&file(&parm(&VALUES))));
    let saved = from.save();
    for step in [1, 5, 13, usize::MAX] {
        assert_eq!(from.save_by(step), saved);
        let other = rig::<Gain>(&[]);
        assert_eq!(other.load_by(&[&saved[..], &saved, "別のデータ".as_bytes()].concat(), step), (true, saved.len()));
        assert_eq!(other.save(), saved);
    }
}
