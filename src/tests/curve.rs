//! Curves that move the knobs of a product (docs/spec.md 11.2)

use super::place::{Desk, leak, placed, put};
use super::view::{SAMPLE, defaults};
use crate::dsp::Filter;
use crate::effect::Setup;
use crate::glue::{Curve, OwnInfo, ParamInfo, PluginInfo, What};
use crate::runtime::wire::{News, Wire};
use crate::view::curve::{Band, Bend, Stages, Width, compressor, envelope, eq};
use crate::view::line::{Point, at};
use crate::view::own::Knob;
use crate::view::piece::{Key, Phase, Piece, Sound};
use crate::view::screen::Act;
use std::f32::consts::TAU;
use std::sync::LazyLock;

const fn knob(n: u32, name: &'static str, unit: &'static str, (min, max, default): (f64, f64, f64), curve: Curve) -> ParamInfo {
    ParamInfo { n, name, id: name, unit, min, max, default, curve, slot: Some(n as usize), ..super::knob(n, "", "", 0.0, 1.0, 0.0) }
}
const CUT: usize = 0; // the places in PARAMS, and the numbers
const HZ: usize = 1;
const GAIN: usize = 2;
const SHARP: usize = 3;
const THRESHOLD: usize = 4;
const RATIO: usize = 5;
const KNEE: usize = 6;
const ATTACK: usize = 7;
const DECAY: usize = 8;
const SUSTAIN: usize = 9;
const RELEASE: usize = 10;
const PARAMS: &[ParamInfo] = &[
    knob(0, "Cut", "Hz", (10.0, 500.0, 10.0), Curve::Log),
    knob(1, "Freq", "Hz", (100.0, 10000.0, 1000.0), Curve::Log),
    knob(2, "Gain", "dB", (-15.0, 15.0, 0.0), Curve::Lin),
    knob(3, "Q", "", (0.3, 10.0, 1.0), Curve::Log),
    knob(4, "Threshold", "dB", (-60.0, 0.0, -20.0), Curve::Lin),
    knob(5, "Ratio", "", (1.0, 20.0, 4.0), Curve::Log),
    knob(6, "Knee", "dB", (0.0, 24.0, 6.0), Curve::Lin),
    knob(7, "Attack", "ms", (1.0, 1000.0, 10.0), Curve::Log),
    knob(8, "Decay", "ms", (1.0, 1000.0, 100.0), Curve::Log),
    knob(9, "Sustain", "%", (0.0, 100.0, 50.0), Curve::Lin),
    knob(10, "Release", "ms", (1.0, 1000.0, 200.0), Curve::Log),
];
const BANDS: &[Band] = &[
    Band { bend: Bend::LowCut, hz: 0, gain: None, q: Width::Fixed(0.7) },
    Band { bend: Bend::Bell, hz: 1, gain: Some(2), q: Width::Knob(3) },
];
const ALL: Stages = Stages { attack: Some(0), decay: Some(1), sustain: Some(2), release: Some(3) };

fn desk(name: &'static str, make: fn(&[Knob]) -> Box<dyn Piece>, params: &'static [u32]) -> Desk {
    static INFO: LazyLock<&'static PluginInfo> = LazyLock::new(|| leak(PluginInfo { params: PARAMS, pages: &[], readouts: &[], ..SAMPLE }));
    Desk::new(placed(*INFO, vec![put(What::Own(OwnInfo { name, make, params, readout: None }), 0.0, 0.0)]))
}
fn an_eq() -> Desk {
    desk("eq", |knobs| eq(knobs, BANDS, 728.0), &[0, 1, 2, 3])
}
fn a_compressor() -> Desk {
    desk("compressor", |knobs| compressor(knobs, Some(2)), &[4, 5, 6])
}
fn an_envelope() -> Desk {
    desk("envelope", |knobs| envelope(knobs, ALL, 476.0), &[7, 8, 9, 10])
}
impl Desk {
    fn plain(&self, i: usize) -> f64 {
        PARAMS[i].to_plain(self.values[i])
    }
    fn set(&mut self, i: usize, plain: f64) {
        self.values[i] = PARAMS[i].to_host(plain);
        self.follow(Vec::new());
    }
    fn drag(&mut self, from: Point, to: Point) {
        self.touch(Phase::Down, from.x, from.y);
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            self.touch(Phase::Move, from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        }
        self.touch(Phase::Up, to.x, to.y);
    }
    fn moved(&self) -> Vec<usize> {
        let first = defaults(&PluginInfo { params: PARAMS, ..SAMPLE });
        (0..PARAMS.len()).filter(|&i| (self.values[i] - first[i]).abs() > 1e-6).collect()
    }
}
fn close(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}
fn x_of(hz: f32) -> f32 {
    (hz / 20.0).log(1000.0) * 698.0
}

/// A point of the equalizer moves the frequency and the amount at once, in one grab each, and lands under the finger
#[test]
fn curve_a_point_of_the_equalizer_moves_two_knobs() {
    let mut desk = an_eq();
    desk.drag(at(x_of(1000.0), 100.0), at(x_of(2000.0), 100.0 - 9.0 * 84.0 / 18.0));
    close(desk.plain(HZ), 2000.0, 5.0);
    close(desk.plain(GAIN), 9.0, 0.02);
    assert_eq!(desk.moved(), [HZ, GAIN]);
    assert_eq!(desk.acts.iter().filter(|act| matches!(act, Act::Grab(_))).count(), 2);
    // Far outside and back: it follows the finger again from where it left
    desk.acts.clear();
    let p = at(x_of(2000.0), 100.0 - 9.0 * 84.0 / 18.0);
    desk.touch(Phase::Down, p.x, p.y);
    desk.touch(Phase::Move, p.x, -500.0);
    close(desk.plain(GAIN), 15.0, 1e-6);
    desk.touch(Phase::Move, p.x, p.y);
    desk.touch(Phase::Up, p.x, p.y);
    close(desk.plain(GAIN), 9.0, 0.02);
    assert!(!desk.acts.contains(&Act::Grab(HZ)), "a knob that did not move was recorded");
    // Away from every point, a press does nothing
    desk.acts.clear();
    desk.drag(at(x_of(300.0), 20.0), at(x_of(600.0), 60.0));
    assert_eq!(desk.acts, []);
    desk.pairs();
}

/// The wheel changes the Q of the point under the mouse, and a double press puts back that band only
#[test]
fn curve_one_band_at_a_time() {
    let mut desk = an_eq();
    desk.drag(at(8.0, 100.0), at(x_of(100.0), 100.0));
    desk.drag(at(x_of(1000.0), 100.0), at(x_of(3000.0), 60.0));
    desk.touch(Phase::Wheel, x_of(3000.0), 60.0);
    assert!(desk.plain(SHARP) < 0.95, "{}", desk.plain(SHARP));
    assert_eq!(desk.moved(), [CUT, HZ, GAIN, SHARP]);
    desk.taps = 2;
    desk.touch(Phase::Down, x_of(3000.0), 60.0);
    desk.touch(Phase::Move, x_of(3000.0), 90.0);
    desk.touch(Phase::Up, x_of(3000.0), 90.0);
    assert_eq!(desk.moved(), [CUT], "only the band that was pressed goes back, and it stays there");
    // Beside the points, everything goes back, as in any other part
    desk.touch(Phase::Down, x_of(300.0), 20.0);
    assert_eq!(desk.moved(), []);
    desk.touch(Phase::Up, x_of(300.0), 20.0);
    desk.pairs();
}

/// The line of the equalizer is what its filters really do to a sine
#[test]
fn curve_the_equalizer_draws_what_is_heard() {
    let mut desk = an_eq();
    for (i, value) in [(CUT, 80.0), (HZ, 1500.0), (GAIN, 12.0), (SHARP, 2.0)] {
        desk.set(i, value);
    }
    let s = Setup::new(48_000.0, 2, false);
    let (mut cut, mut bell) = (Filter::default(), Filter::default());
    cut.prepare(&s);
    bell.prepare(&s);
    cut.high_pass(80.0, 0.7);
    bell.bell(1500.0, 2.0, 12.0);
    let picture = desk.picture();
    let (width, dark) = (desk.screen.width, |p: u32| p & 0xff < 0x60);
    for hz in [60.0_f32, 700.0, 1200.0, 3000.0] {
        let all = (0..48_000).map(|i| bell.next(0, cut.next(0, (TAU * hz * i as f32 / 48_000.0).sin())));
        let loud = all.skip(24_000).fold(0.0_f32, |most, y| most.max(y.abs()));
        let y = 100.0 - 20.0 * loud.log10() * 84.0 / 18.0;
        let column: Vec<usize> = (10..192).filter(|y| dark(picture[y * width + x_of(hz) as usize])).collect();
        let middle = column.iter().sum::<usize>() as f32 / column.len() as f32 + 0.5;
        assert!((middle - y).abs() < 1.5, "{hz} Hz is drawn at {middle}, and heard at {y}");
    }
}

/// A point whose frequency is outside of the picture comes along at once when it is pulled, and can be put back there
#[test]
fn curve_a_cut_that_rests_outside_of_the_picture() {
    let mut desk = an_eq();
    assert_eq!(desk.plain(CUT), 10.0);
    let (picture, width) = (desk.picture(), desk.screen.width);
    assert!(picture[95 * width + 8] & 0xff < 0x60, "the point is not on the line");
    desk.drag(at(8.0, 100.0), at(x_of(100.0), 100.0));
    let off = x_of(desk.plain(CUT) as f32) - x_of(100.0);
    assert!(off.abs() <= 8.1, "{off} pixels away from the finger");
    desk.drag(at(x_of(desk.plain(CUT) as f32), 100.0), at(0.0, 100.0));
    assert_eq!(desk.plain(CUT), 10.0);
    desk.pairs();
}

/// The point of a shelf stays under the finger, and its amount is what the finger asked for
#[test]
fn curve_a_shelf_follows_the_finger() {
    const SHELF: &[Band] = &[Band { bend: Bend::LowShelf, hz: 0, gain: Some(1), q: Width::Fixed(0.7) }];
    let mut desk = desk("eq", |knobs| eq(knobs, SHELF, 728.0), &[1, 2]);
    desk.touch(Phase::Down, x_of(1000.0), 100.0);
    desk.touch(Phase::Move, x_of(1000.0), 72.0); // 6 dB up
    close(desk.plain(GAIN), 12.0, 0.02);
    desk.touch(Phase::Up, x_of(1000.0), 72.0);
    desk.acts.clear();
    desk.touch(Phase::Down, x_of(1000.0), 72.0 - 13.0); // within reach of the point only if it is there
    desk.touch(Phase::Move, x_of(1000.0), 72.0 - 13.0 + 28.0);
    close(desk.plain(GAIN), 0.0, 0.02);
    desk.touch(Phase::Up, x_of(1000.0), 72.0 - 13.0 + 28.0);
    desk.pairs();
}

/// Close to half the sample rate a filter sounds different at another rate. The line follows, with or without a readout
#[test]
fn curve_the_line_follows_the_sample_rate() {
    let mut desk = an_eq();
    desk.set(HZ, 10_000.0);
    desk.set(GAIN, 15.0);
    assert!(Wire::new(desk.screen.face.info()).is_some(), "the window would never hear of the sample rate");
    let at_48 = desk.picture();
    desk.screen.hear(&News { rate: 96_000.0, ..News::default() });
    desk.follow(Vec::new());
    assert!(desk.picture() != at_48);
    desk.screen.hear(&News { rate: 48_000.0, ..News::default() });
    desk.follow(Vec::new());
    assert!(desk.picture() == at_48);
}

/// A Q that stands at 0 comes away from there
#[test]
fn curve_a_q_of_zero() {
    const ONE: &[Band] = &[Band { bend: Bend::LowCut, hz: 0, gain: None, q: Width::Knob(1) }];
    let mut desk = desk("eq", |knobs| eq(knobs, ONE, 728.0), &[0, 6]); // the knee runs from 0
    desk.set(KNEE, 0.0);
    desk.key(Key::Tab, false);
    desk.key(Key::Char(']'), false);
    assert!(desk.plain(KNEE) > 0.0);
}

/// The checks see every knob of an equalizer with 8 full bands
#[test]
fn curve_every_knob_of_8_bands_is_seen() {
    const MANY: &[u32] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 0, 1];
    let desk = desk("eq", |knobs| eq(knobs, BANDS, 728.0), MANY);
    let place = desk.screen.face.place(0).unwrap();
    assert_eq!(&place.params[..place.count as usize], MANY);
}

/// The bend of the compressor moves the threshold whichever way it is pulled along the line. The right end moves the ratio, and stops at the ends of the knob
#[test]
fn curve_the_compressor() {
    let mut desk = a_compressor();
    let (side, level) = (|db: f32| (db + 60.0) / 60.0 * 200.0, |db: f32| 204.0 - (db + 60.0) / 60.0 * 200.0);
    for to in [at(side(-32.0), level(-32.0)), at(side(-32.0), level(-20.0)), at(side(-20.0), level(-32.0))] {
        desk.set(THRESHOLD, -20.0);
        desk.drag(at(side(-20.0), level(-20.0)), to);
        close(desk.plain(THRESHOLD), -32.0, 0.05);
    }
    // In steps of one pixel, now sideways and now down, it is the same
    desk.set(THRESHOLD, -20.0);
    let p = at(side(-20.0), level(-20.0));
    desk.touch(Phase::Down, p.x, p.y);
    for i in 1..=80_u8 {
        desk.touch(Phase::Move, p.x - f32::from(i.div_ceil(2)), p.y + f32::from(i / 2));
    }
    desk.touch(Phase::Up, p.x - 40.0, p.y + 40.0);
    close(desk.plain(THRESHOLD), -32.0, 0.05);
    desk.set(THRESHOLD, -24.0);
    desk.drag(at(200.0, level(-18.0)), at(200.0, level(-12.0)));
    close(desk.plain(RATIO), 2.0, 0.01);
    desk.drag(at(200.0, level(-12.0)), at(200.0, level(-50.0)));
    close(desk.plain(RATIO), 20.0, 1e-6);
    assert_eq!(desk.moved(), [THRESHOLD, RATIO]);
    desk.touch(Phase::Wheel, 100.0, 100.0);
    assert_eq!(desk.moved(), [THRESHOLD, RATIO, KNEE]);
    // At a threshold of 0 dB nothing is over it, whatever the ratio is
    desk.set(THRESHOLD, 0.0);
    desk.set(RATIO, 4.0);
    desk.key(Key::Up, false);
    assert!(desk.plain(RATIO) < 4.0);
    desk.pairs();
}

/// The dot of the compressor is at the level of the sound, and comes to rest after it
#[test]
fn curve_the_compressor_hears() {
    let knobs: Vec<Knob> = PARAMS[4..7].iter().map(Knob).collect();
    let mut it = compressor(&knobs, Some(2));
    assert!(!it.step(1.0 / 60.0), "moves without a sound");
    it.hear(&Sound { left: &[0.5], right: &[-0.25], rate: 48_000.0 });
    assert!(it.step(1.0 / 60.0));
    assert!((0..200).any(|_| !it.step(1.0 / 60.0)), "never rests");
}

/// The corners of a note: sideways is the time, and the end of the decay also moves the level up and down
#[test]
fn curve_the_shape_of_a_note() {
    let mut desk = an_envelope();
    let most = ((476.0 - 12.0 - 476.0 * 0.2) / 3.0_f32, 476.0 * 0.2);
    let far = |v: f64| most.0 * (0.12 + 0.88 * v as f32);
    let now = |desk: &Desk| {
        let [a, d, s, r] = [ATTACK, DECAY, SUSTAIN, RELEASE].map(|i| desk.values[i]);
        let down = far(a) + far(d);
        [at(far(a), 14.0), at(down, 236.0 - 222.0 * s as f32), at(down + most.1 + far(r), 236.0)]
    };
    let [_, down, _] = now(&desk);
    desk.drag(down, at(down.x + 20.0, down.y - 55.5));
    close(desk.plain(SUSTAIN), 75.0, 0.1);
    close(f64::from(now(&desk)[1].x), f64::from(down.x + 20.0), 0.1);
    assert_eq!(desk.moved(), [DECAY, SUSTAIN]);
    let [up, _, gone] = now(&desk);
    desk.drag(up, at(up.x + 300.0, 14.0));
    assert_eq!(desk.values[ATTACK], 1.0);
    desk.drag(at(gone.x + far(1.0) - up.x, 236.0), at(0.0, 236.0));
    assert_eq!(desk.values[RELEASE], 0.0);
    assert!(desk.screen.width as f32 >= now(&desk)[2].x);
    desk.pairs();
}

/// The keys reach every knob of a curve, and Delete puts back the one they move
#[test]
fn curve_keys() {
    for (mut desk, keys, moved) in [
        (an_eq(), &[Key::Right, Key::Enter, Key::Right, Key::Up, Key::Char(']')][..], &[CUT, HZ, GAIN, SHARP][..]),
        (a_compressor(), &[Key::Right, Key::Up, Key::Char('[')], &[THRESHOLD, RATIO, KNEE]),
        (an_envelope(), &[Key::Right, Key::Enter, Key::Right, Key::Enter, Key::Up, Key::Enter, Key::Left], &[ATTACK, DECAY, SUSTAIN, RELEASE]),
    ] {
        desk.key(Key::Tab, false);
        for key in keys {
            assert!(desk.key(*key, false).0, "{key:?}");
        }
        assert_eq!(desk.moved(), moved);
        desk.key(Key::Delete, false);
        assert!(desk.moved().len() < moved.len());
        desk.pairs();
    }
}

/// Whatever the knobs are, nothing is drawn outside and no value is lost
#[test]
fn curve_every_corner_stays_inside() {
    for make in [an_eq as fn() -> Desk, a_compressor, an_envelope] {
        for corner in 0..16_u32 {
            let mut desk = make();
            for i in 0..PARAMS.len() {
                desk.values[i] = f64::from(corner >> (i % 4) & 1);
            }
            desk.follow(Vec::new());
            let before = desk.values.clone();
            let picture = desk.picture();
            assert!(picture.iter().all(|&p| p != 0xff00ff));
            desk.drag(at(2.0, 2.0), at(2.0, 2.0));
            assert_eq!(desk.values, before, "a press alone moved something");
            desk.pairs();
        }
    }
}
