//! Converting between host values, the values people read, and text (docs/spec.md, chapter 5)

use super::*;
use crate::runtime::text::{copy_text, to_utf16};

const fn range(curve: Curve, min: f64, max: f64, unit: &'static str, k: f64) -> ParamInfo {
    ParamInfo { curve, unit, k, ..knob(1, "x", "X", min, max, min) }
}
static DB: ParamInfo = range(Curve::Lin, -60.0, 12.0, "dB", 0.0);
static HZ: ParamInfo = range(Curve::Log, 20.0, 20000.0, "Hz", 0.0);
static MS: ParamInfo = range(Curve::Log, 0.05, 5000.0, "ms", 0.0);
static SEC: ParamInfo = range(Curve::Skew, 0.0, 10.0, "s", 3.0);
static FADER: ParamInfo = ParamInfo { min_label: Some("Off"), ..range(Curve::Fader, -100.0, 10.0, "dB", 0.0) };
static RATIO: ParamInfo = ParamInfo { max_label: Some("∞"), ..range(Curve::Skew, 1.0, 20.0, "", 2.0) };
static SYM: ParamInfo = range(Curve::SymLog, -24.0, 24.0, "dB", 2000.0);
static MORE: [ParamInfo; 7] = [
    range(Curve::Lin, 0.0, 100.0, "%", 0.0),
    range(Curve::Lin, 0.0, 10.0, "%", 0.0),
    range(Curve::Lin, -3.0, 3.0, "dB", 0.0),
    range(Curve::Lin, -0.1, 0.3, "", 0.0),
    range(Curve::Skew, 0.0, 1.0, "", 0.3),
    range(Curve::SymLog, -1.0, 1.0, "", 0.1),
    range(Curve::SymLog, -100.0, 100.0, "%", 12.3),
];
fn all() -> impl Iterator<Item = &'static ParamInfo> {
    [&DB, &HZ, &MS, &SEC, &FADER, &RATIO, &SYM].into_iter().chain(&MORE)
}
fn mode() -> &'static ParamInfo {
    &INFO.params[MODE as usize - 1]
}

/// The ends, the middle, the bends in the curves, and 10,000 random numbers
fn many_hosts() -> Vec<f64> {
    let mut dice = Dice(41);
    let mut xs = vec![0.0, 1e-300, 1e-6, 0.25, 0.5, 0.75, 1.0 - 1e-6, 1.0];
    xs.extend((0..10000).map(|_| dice.unit()));
    xs.sort_by(f64::total_cmp);
    xs
}

/// Value → text → value → text: the text does not change
#[track_caller]
fn assert_steady(info: &ParamInfo, x: f64) {
    let first = info.format(x);
    let back = info.parse(&first).unwrap_or_else(|| panic!("'{first}' cannot be read"));
    assert_eq!(info.format(back), first, "{info:?} at {x}");
}

#[test]
fn value_curves_are_as_in_the_table_of_the_spec() {
    let bend = 24.0 * (2001_f64.sqrt() - 1.0) / 2000.0;
    for (info, x, plain) in [
        (&DB, 0.5, -24.0), (&HZ, 0.5, 632.455_532_033_675_9), (&SEC, 0.5, 1.25), (&SYM, 0.75, bend), (&SYM, 0.25, -bend), (&FADER, 1e-9, -100.0),
        (&FADER, 0.125, -75.0), (&FADER, 0.25, -50.0), (&FADER, 0.5, -20.0), (&FADER, 0.75, 0.0), (&FADER, 1.0, 10.0),
    ] {
        assert!((info.to_plain(x) - plain).abs() < 1e-6, "{info:?} at {x} is {}", info.to_plain(x));
    }
    assert_eq!(FADER.plain_to_gain(FADER.to_plain(0.0)), 0.0); // Off is silence
    assert!((DB.plain_to_gain(-60.0) - 0.001).abs() < 1e-12);
}

#[test]
fn value_there_and_back_is_the_same_and_a_turn_to_the_right_raises_it() {
    for info in all() {
        let mut before = f64::NEG_INFINITY;
        for x in many_hosts() {
            let v = info.to_plain(x);
            assert!((info.to_host(v) - x).abs() < 1e-11, "{info:?} at {x}");
            assert!((info.min as f32..=info.max as f32).contains(&(v as f32)), "{info:?} at {x} is {v}");
            assert!(v >= before, "{info:?} went down at {x}");
            before = v;
        }
        assert_eq!([info.to_plain(0.0) as f32, info.to_plain(1.0) as f32], [info.min as f32, info.max as f32]);
    }
    for step in [0.0, 1.0, 2.0] {
        assert_eq!(mode().to_host(mode().to_plain(step)), step);
    }
}

#[test]
fn value_not_finite_is_the_default_and_out_of_range_is_the_end() {
    let info = ParamInfo { default: -24.0, ..range(Curve::Lin, -60.0, 12.0, "dB", 0.0) };
    for broken in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!([info.clean_host(broken), info.to_host(broken), mode().clean_host(broken)], [0.5, 0.5, 0.0]);
        assert_eq!(info.format(broken), "-24.0 dB");
    }
    for any in all() {
        assert_eq!([any.clean_host(-0.1), any.clean_host(1e300), any.to_host(-1e300), any.to_host(1e300)], [0.0, 1.0, 0.0, 1.0]);
    }
    // Steps are rounded down (a rule of CLAP). Even so, an error in the computation does not bring it down a step
    assert_eq!([1.4, 1.9, 1.999_999_999_9, 99.0].map(|x| mode().clean_host(x)), [1.0, 1.0, 2.0, 2.0]);
}

#[test]
fn text_from_a_value_read_back_gives_the_same_text() {
    for info in all() {
        let mut xs = many_hosts();
        for edge in [0.05, 0.5, 1.0, 10.0, 100.0, 1000.0, 10000.0] {
            // where the number of digits or the unit changes
            for off in [-0.006, -0.0051, -0.005, -0.0049, -0.0006, -0.0005, 0.0, 0.0004, 0.0005, 0.005] {
                let v: f64 = edge * (1.0 + off);
                xs.extend([v, -v].into_iter().filter(|v| (info.min..info.max).contains(v)).map(|v| info.to_host(v)));
            }
        }
        xs.into_iter().for_each(|x| assert_steady(info, x));
    }
    for info in INFO.params {
        for step in 0..info.steps.len() {
            assert_eq!(info.parse(&info.format(step as f64)), Some(step as f64));
        }
    }
    // Right next to the labels at the ends (Off and ∞)
    [1e-6, 1e-4, 1e-3].into_iter().for_each(|x| assert_steady(&FADER, x));
    [1.0 - 1e-3, 1.0 - 1e-4, 1.0 - 1e-6].into_iter().for_each(|x| assert_steady(&RATIO, x));
}

#[test]
fn text_as_it_is_shown() {
    for (info, plain, text) in [
        (&HZ, 999.4, "999 Hz"), (&HZ, 999.7, "1.00 kHz"), (&HZ, 9996.0, "10.0 kHz"), (&HZ, 99.7, "99.7 Hz"), (&MS, 999.7, "1.00 s"), (&MS, 0.1, "0.10 ms"),
        (&DB, -0.04, "0.0 dB"), (&DB, -12.34, "-12.3 dB"), (&FADER, -100.0, "Off"), (&RATIO, 20.0, "∞"), (&RATIO, 4.0, "4.00"), (&MORE[0], 12.6, "13%"),
        (&MORE[1], 2.34, "2.3%"), (&MORE[2], 1.234, "1.23 dB"),
    ] {
        assert_eq!(info.format(info.to_host(plain)), text); // "-0.0" is never written
    }
}

#[test]
fn text_typed_in_is_read() {
    for (info, text, plain) in [
        (&HZ, "440", 440.0), (&HZ, "440hz", 440.0), (&HZ, "1k", 1000.0), (&HZ, "1.5 kHz", 1500.0), (&HZ, "１．５ｋＨｚ", 1500.0), (&HZ, "\t 440　Hz \n", 440.0),
        (&HZ, "99999999", 20000.0), (&HZ, "-5", 20.0), (&DB, "-3", -3.0), (&DB, "−3 dB", -3.0), (&DB, "－３　ｄＢ", -3.0), (&DB, "+3DB", 3.0), (&DB, "-.5", -0.5),
        (&DB, "00003.", 3.0), (&MS, "1.5s", 1500.0), (&MS, "500 ms", 500.0), (&SEC, "500ms", 0.5), (&FADER, "off", -100.0), (&FADER, "ＯＦＦ", -100.0),
        (&RATIO, "∞", 20.0),
        // In many countries the decimal mark is a comma
        (&DB, "-0,5", -0.5), (&DB, "1,5", 1.5), (&DB, ",5 dB", 0.5), (&DB, "3,", 3.0), (&DB, "３，５", 3.5), (&HZ, "1,25 kHz", 1250.0), (&MS, "0,125 s", 125.0),
        (&HZ, "0440,500", 440.5), (&HZ, "1234,567", 1234.567), (&HZ, "1.234", 20.0),
    ] {
        let x = info.parse(text).unwrap_or_else(|| panic!("'{text}' cannot be read"));
        assert!((info.to_plain(x) - plain).abs() <= 1e-6 * plain.abs(), "'{text}' is {}", info.to_plain(x));
    }
    assert_eq!(INFO.params[SIZE as usize - 1].parse(" ＬＡＲＧＥ "), Some(1.0));
    assert_eq!(mode().parse("D"), None);
    for bad in [
        "", " ", "　", "abc", "dB", "-", ".", "+.", "--3", "1.2.3", "1e3", "0x10", "1 2", ",", "1,2,3", "1.000,5", "1,000.5", "3 Hz", "3 dBx", "NaN", "inf", "∞", "\u{FFFD}",
    ] {
        assert_eq!(DB.parse(bad), None, "'{bad}'");
    }
    // A thousand, or one? It is not guessed
    for bad in ["1,000", "1,000 Hz", "１，０００", "-12,500", "440,000", "1,000,000"] {
        assert_eq!(HZ.parse(bad), None, "'{bad}'");
    }
}

#[test]
fn text_of_extreme_length_does_not_crash_or_give_a_wrong_value() {
    for length in [20, 100, 300, 320, 100_000] {
        let [nines, zeros, spaces, xs] = ["9", "0", " ", "x"].map(|c| c.repeat(length));
        for (text, plain) in [
            (nines.clone(), 12.0), (format!("-{nines}"), -60.0), (format!("{zeros}3"), 3.0), (format!("0.{nines}"), 1.0), (format!("3.{zeros}dB"), 3.0),
            (format!("{spaces}3"), 3.0), (format!("3{spaces}"), 3.0), (format!("3 {spaces}dB"), 3.0),
        ] {
            match DB.parse(&text) {
                Some(x) => assert!((DB.to_plain(x) - plain).abs() < 1e-6, "{plain} in {length} characters is {}", DB.to_plain(x)),
                None => assert!(length > 300, "{plain} in {length} characters"), // what is too long may be refused
            }
        }
        assert_eq!(DB.parse(&xs), None);
    }
}

#[test]
fn text_too_long_for_its_place_still_ends_and_keeps_characters_whole() {
    for (from, capacity, to) in [("無音", 0, None), ("無音", 1, Some("")), ("無音", 3, Some("")), ("無音", 4, Some("無")), ("無音", 6, Some("無")), ("無音", 7, Some("無音")), ("a音楽", 6, Some("a音"))] {
        let mut text = [b'#' as c_char; 8];
        copy_text(&mut text[..capacity], from);
        assert_eq!(text[capacity], b'#' as c_char, "it went past the end");
        if let Some(to) = to {
            let bytes = text.map(|x| x.to_ne_bytes()[0]);
            assert_eq!(CStr::from_bytes_until_nul(&bytes[..capacity]).unwrap().to_str(), Ok(to), "a place of {capacity} bytes");
        }
    }
    for (from, capacity, to) in [("aé音∞𝄞", 16, "aé音∞𝄞"), ("ab𝄞", 5, "ab𝄞"), ("ab𝄞", 4, "ab"), ("ab", 1, "")] {
        let mut wide = [0xFFFF; 17];
        to_utf16(&mut wide[..capacity], from);
        let end = wide.iter().position(|x| *x == 0).expect("there is no end");
        assert!(end < capacity);
        assert_eq!(String::from_utf16_lossy(&wide[..end]), to);
        assert!(wide[capacity..].iter().all(|x| *x == 0xFFFF), "it went past the end");
    }
    to_utf16(&mut [], "a");
}

#[test]
fn gain_from_minus_120_to_60_db_is_off_by_less_than_a_millionth() {
    for i in -1_200_000..=600_000 {
        let db = i as f32 * 1e-4;
        let off = f64::from(crate::gain(db)) / 10_f64.powf(f64::from(db) / 20.0) - 1.0;
        assert!(off.abs() < 1e-6, "{off} at {db} dB");
    }
    assert_eq!(crate::gain(0.0), 1.0);
    assert!(crate::gain(f32::NEG_INFINITY) < 1e-37);
    assert!(crate::gain(f32::INFINITY).is_finite());
}
