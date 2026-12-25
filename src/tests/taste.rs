//! Is the shape of the chosen sound (the line in the window) that of sound really passed through the product?

use super::*;
use crate::runtime::taste::{CYCLE, Taste, Wave};
use std::cell::RefCell;

/// A passes sound as it is, B clips it at half the height, C is silent. It comes out late, and a large value makes it panic
#[derive(Default)]
struct Clip {
    late: Vec<Vec<f32>>,
}
const LATE: usize = 77; // the delay ends partway through a cycle
thread_local! { static MADE: RefCell<Vec<(usize, bool)>> = const { RefCell::new(Vec::new()) }; } // at the time of prepare(), the size and whether the host is bouncing

impl Effect for Clip {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.late = vec![vec![0.0; LATE]; s.channels];
        MADE.with_borrow_mut(|made| made.push((p.size.now().index(), s.offline)));
    }
    fn reset(&mut self) {
        self.late.iter_mut().for_each(|late| late.fill(0.0));
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        assert!(p.level.now() < 0.9, "fails on purpose");
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for (y, x) in y.iter_mut().zip(x) {
                let x = x * crate::params::gain(p.gain.now());
                let wet = match p.mode.now() {
                    Mode::A => x,
                    Mode::B => x.clamp(-0.5, 0.5),
                    Mode::C => 0.0,
                };
                *y = std::mem::replace(&mut self.late[c][0], wet);
                self.late[c].rotate_left(1);
            }
        }
    }
    fn latency(&self, _: &Params) -> usize {
        LATE
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

fn settings(set: &[(u32, f64)]) -> Vec<f64> {
    let value = |p: &ParamInfo| set.iter().find(|one| one.0 == p.n).map_or(p.default_host(), |one| one.1);
    INFO.params.iter().map(value).collect()
}
fn sine(i: usize) -> f32 {
    (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin()
}
fn worst(wave: &Wave, wanted: impl Fn(f32) -> f32) -> f32 {
    wave.iter().enumerate().map(|(i, x)| (x - wanted(sine(i))).abs()).fold(0.0, f32::max)
}

#[test]
fn shape_of_the_sound_is_what_really_passed_through() {
    MADE.take();
    let mut taste = Taste::new(Product::of::<Clip>(), None);
    let plain = taste.wave(&settings(&[])).unwrap();
    assert!(worst(&plain, |x| x) < 0.002, "{}", worst(&plain, |x| x));
    // Even with a product that comes out late, the starts line up. Settings of the common frame (Bypass, Mix, Output, Auto Gain, Delta) do not change it
    let frame = [(MODE, 1.0), (BYPASS, 1.0), (MIX, 0.0), (OUTPUT, 1.0), (AUTO, 1.0), (DELTA, 1.0)];
    for set in [&frame[..1], &frame] {
        let clipped = taste.wave(&settings(set)).unwrap();
        assert!(worst(&clipped, |x| (x * 2.0).clamp(-1.0, 1.0)) < 0.05, "{}", worst(&clipped, |x| (x * 2.0).clamp(-1.0, 1.0)));
    }
    assert_eq!(taste.wave(&settings(&[(MODE, 2.0)])).unwrap(), [0.0; CYCLE], "the line bends although there is silence");
    // The other knobs work too. Turned down on the way in, it is not clipped even with B
    let quiet = taste.wave(&settings(&[(MODE, 1.0), (GAIN, 0.6)])).unwrap();
    assert!(worst(&quiet, |x| x) < 0.002);
    // Nothing is left of the sound with the settings before
    assert_eq!(taste.wave(&settings(&[])).unwrap(), plain);
    // It is made again only when a knob that needs a restart has changed
    assert_eq!(MADE.with_borrow(Vec::len), 1);
    taste.wave(&settings(&[(SIZE, 1.0)])).unwrap();
    assert_eq!(MADE.take(), [(0, false), (1, false)]);
}

/// A product that panics on the way is given up after one try. It does not bring down the DAW either
#[test]
fn shape_of_the_sound_of_a_product_that_cannot_be_heard() {
    let mut taste = Taste::new(Product::of::<Clip>(), None);
    assert!(taste.wave(&settings(&[(LEVEL, 1.0)])).is_none());
    MADE.take();
    assert!(taste.wave(&settings(&[])).is_none() && MADE.take().is_empty(), "played a product again that had failed");
}
