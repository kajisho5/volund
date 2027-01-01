//! Controls in a window of another program (docs/spec.md, chapter 26)

use crate::draw::*;
use crate::surface::{DARK, LIGHT, Painted, Surface, add_typeface};

/// Writes down what reaches it
#[derive(Default)]
struct Notes {
    wide: f32,
    heard: Vec<(Phase, f32, f32)>, // where, and where the press began
    keys: usize,
}

impl Piece for Notes {
    fn size(&self) -> (f32, f32) {
        (self.wide, 20.0)
    }
    fn draw(&self, to: &mut Sheet) {
        to.line(at(0.0, 10.0), at(self.heard.len() as f32, 10.0), BOLD, INK);
    }
    fn touch(&mut self, touch: &Touch) {
        self.heard.push((touch.phase, touch.at.x, touch.from.x));
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        self.keys += 1;
        key == Key::Up
    }
}

fn notes(wide: f32) -> Surface<Notes> {
    Surface::new(Notes { wide, ..Notes::default() }, LIGHT, 1.0)
}
fn touch(phase: Phase, x: f32) -> Touch {
    Touch { phase, at: at(x, 5.0), from: at(0.0, 0.0), turn: at(0.0, 0.0), taps: 1, fine: false }
}

/// In every order of four things, a press that has begun ends once, and what comes after it is not a drag
#[test]
fn surface_presses_end_once() {
    const ALL: [Option<Phase>; 5] = [Some(Phase::Down), Some(Phase::Move), Some(Phase::Up), Some(Phase::Leave), None]; // None: turned off and on
    for order in 0..5_usize.pow(4) {
        let acts: Vec<_> = (0..4).map(|i| ALL[order / 5_usize.pow(i) % 5]).collect();
        let (mut it, mut held) = (notes(50.0), false);
        for (i, act) in acts.iter().enumerate() {
            let count = it.piece().heard.len();
            match act {
                Some(Phase::Leave) => it.leave(),
                Some(phase) => it.touch(touch(*phase, i as f32)),
                None => {
                    it.turn_off(true);
                    it.touch(touch(Phase::Down, 9.0));
                    assert!(!it.key(Key::Up, false) && !it.grabs(at(1.0, 1.0)));
                    it.turn_off(false);
                }
            }
            let new = &it.piece().heard[count..];
            match act {
                Some(Phase::Down) => held = true,
                Some(Phase::Move) => assert_eq!(new.len(), usize::from(held), "{acts:?}"),
                Some(Phase::Up) => assert_eq!(new.len(), usize::from(std::mem::take(&mut held)), "{acts:?}"),
                _ => {
                    assert!(new.iter().all(|one| one.0 == Phase::Leave) && (new.len() == 1 || !held), "{acts:?}");
                    held = false;
                }
            }
        }
        assert_eq!(it.piece().keys, 0);
    }
}

#[test]
fn surface_paints_only_what_changed() {
    let mut it = notes(64.0);
    let mut pixels = vec![0; 64 * 20];
    let all = Painted { x: 0, y: 0, width: 64, height: 20 };
    assert_eq!((it.size(), it.paint(&mut pixels), it.paint(&mut pixels)), ((64, 20), Some(all), None));
    assert!(pixels.iter().all(|&pixel| pixel == 0xffff_ffff)); // nothing but the ground
    // It is told something, but the picture is the same: nothing to paint
    it.change(|_| ());
    assert!(!it.step(0.1) && it.paint(&mut pixels).is_none());
    it.touch(touch(Phase::Down, 3.0));
    assert!(it.paint(&mut pixels).is_some_and(|one| one.width == 16));
    // The press began at 3
    it.touch(touch(Phase::Move, 8.0));
    assert_eq!(it.piece().heard, [(Phase::Down, 3.0, 3.0), (Phase::Move, 8.0, 3.0)]);
    // Once more, in other colors, and with another size
    it.look(LIGHT, 1.0);
    assert_eq!(it.paint(&mut pixels), Some(all));
    it.look(DARK, 2.0);
    pixels.resize(128 * 40, 0);
    assert_eq!((it.size(), it.paint(&mut pixels)), ((128, 40), Some(Painted { x: 0, y: 0, width: 128, height: 40 })));
    assert_eq!(pixels[128 * 39], 0xff1b_1816); // blue, green, red
    it.change(|notes| notes.wide = 100.0);
    assert_eq!(it.size(), (200, 40));
}

/// A part that unfolds by itself. Its picture is as large as it is, whatever made it change
#[test]
fn surface_follows_the_size_of_the_part() {
    struct Fold(f32);
    impl Piece for Fold {
        fn size(&self) -> (f32, f32) {
            (20.0, self.0)
        }
        fn draw(&self, _: &mut Sheet) {}
        fn touch(&mut self, touch: &Touch) {
            self.0 = if touch.phase == Phase::Down { 40.0 } else { 10.0 };
        }
        fn key(&mut self, _: Key, _: bool) -> bool {
            self.0 = 50.0;
            true
        }
        fn step(&mut self, _: f32) -> bool {
            self.0 = 60.0;
            false
        }
    }
    let mut it = Surface::new(Fold(10.0), LIGHT, 2.0);
    let mut see = |act: fn(&mut Surface<Fold>), high: usize| {
        act(&mut it);
        assert_eq!(it.size(), (40, high));
        let all = Painted { x: 0, y: 0, width: 40, height: high };
        assert_eq!(it.paint(&mut vec![0; 40 * high]), Some(all));
    };
    see(|_| (), 20);
    see(|it| it.touch(touch(Phase::Down, 1.0)), 80);
    see(|it| it.leave(), 20);
    see(|it| assert!(it.key(Key::Up, false)), 100);
    see(|it| assert!(!it.step(0.1)), 120);
    see(|it| it.change(|fold| fold.0 = 15.0), 30);
}

#[test]
#[should_panic(expected = "the picture is 50 × 20 pixels, and there is room for 999")]
fn surface_says_that_there_is_no_room() {
    notes(50.0).paint(&mut [0; 999]);
}

#[test]
fn surface_zoom_stays_in_its_range() {
    for (zoom, wide) in [(0.0, 25), (-3.0, 25), (f32::NAN, 100), (1.25, 125), (f32::INFINITY, 800)] {
        assert_eq!(Surface::new(Notes { wide: 100.0, ..Notes::default() }, LIGHT, zoom).size().0, wide, "{zoom}");
    }
}

/// Files that are not typefaces. Those that are cut short are in `letters.rs`
#[test]
fn surface_refuses_what_is_not_a_typeface() {
    for data in [&b""[..], b"a text that is longer than 16 bytes", &[0; 200], &[0xff; 200], b"wOF2\0\x01\0\0\0\0\0\x10\0\x0a\0\0 and so on"] {
        assert!(!add_typeface(data.to_vec()), "{data:?}");
    }
}
