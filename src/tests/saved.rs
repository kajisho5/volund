//! `[[saved]]`: numbers that are not knobs come back with the project (docs/spec.md 6.6)

use super::state::{chunk, file, parm};
use super::*;
use crate::glue::{Held, SavedInfo};
use crate::{GRID, Saved};

const SHELVES: &[SavedInfo] = &[SavedInfo { id: "profile", count: 4, default: 0.5 }, SavedInfo { id: "times", count: 1, default: 0.0 }];
static SAVED: PluginInfo = PluginInfo { saved: SHELVES, ..info(false) };

pub(super) struct Kept {
    knobs: Params,
    profile: Saved<4>,
    times: Saved<1>,
}
impl Knobs for Kept {
    const INFO: &'static PluginInfo = &SAVED;
    fn new() -> Self {
        Kept { knobs: Params::new(), profile: Saved::new(0, 0.5), times: Saved::new(1, 0.0) }
    }
    fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>)) {
        self.knobs.each(visit);
    }
    fn saved(&mut self, visit: &mut dyn FnMut(&mut Held)) {
        visit(self.profile.held());
        visit(self.times.held());
    }
}

/// While Mode is B, keeps the level in all of profile. While it is C, keeps things that are not numbers. Left is what was kept, right is the level.
/// While Size is Large, right is 1 in the cells where profile changed
#[derive(Default)]
pub(super) struct Learns {
    seen: f32,
    marks: bool,
}
impl Effect for Learns {
    type Params = Kept;
    fn prepare(&mut self, p: &Kept, _: &Setup) {
        self.seen = p.profile.now()[0];
        self.marks = p.knobs.size.now() == Size::Large;
    }
    fn control(&mut self, p: &Kept, cx: &Context) {
        if p.profile.changed() {
            self.seen = p.profile.now()[0];
        }
        assert_eq!(p.profile.now(), &[self.seen; 4], "changed() did not tell");
        match p.knobs.mode.now() {
            Mode::A => {}
            Mode::B => {
                cx.keep(&p.profile, &[p.knobs.level.target(); 4]);
                cx.keep(&p.times, &[p.times.now()[0] + 1.0]);
            }
            Mode::C => cx.keep(&p.profile, &[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::NAN]),
        }
    }
    fn process(&mut self, p: &Kept, b: &mut Block) {
        b.output(0).fill(p.profile.now()[0]);
        b.output(1).fill(if self.marks { p.profile.changed().into() } else { p.knobs.level.now() });
    }
    fn tail(&self, _: &Kept) -> f64 {
        f64::INFINITY
    }
}

const A: f64 = 0.0;
const B: f64 = 1.0;
const C: f64 = 2.0;

fn learns(settings: &[(u32, f64)]) -> Rig {
    rig::<Learns>(settings)
}
/// Plays for this many cells. Left and right
fn play(rig: &mut Rig, cells: usize) -> Audio {
    rig.run(&Audio::new(cells * GRID))
}
/// A project in which the level and all of profile are x
fn project(x: f32) -> Vec<u8> {
    let mut body = b"profile\0\x04\0\0\0".to_vec();
    (0..4).for_each(|_| body.extend(x.to_le_bytes()));
    file(&[parm(&[(LEVEL, x.into())]), chunk(b"SAVE", &body)].concat())
}

#[test]
fn saved_numbers_take_effect_from_the_next_cell_for_any_block_length() {
    let at = 31 * GRID + 5;
    let events = [(at, LEVEL, 0.75), (at, MODE, B), (at + 9 * GRID, MODE, A), (at + 20 * GRID, MODE, B), (at + 20 * GRID, LEVEL, 0.25)];
    let sound = |cut| learns(&[(SIZE, 1.0)]).play(&Audio::new(80 * GRID), &events, cut);
    let whole = sound(64);
    // the knobs arrive at the head of cell 32, control() keeps the level there, and it is there in cell 33
    let level_in = |cell: usize| whole.0[0][cell * GRID..][..GRID].iter().all(|x| *x == whole.0[0][cell * GRID]).then_some(whole.0[0][cell * GRID]);
    assert_eq!([32, 33, 51, 52, 53].map(level_in), [Some(0.5), Some(0.75), Some(0.75), Some(0.75), Some(0.25)]);
    let marked: Vec<_> = (0..80).filter(|cell| whole.0[1][cell * GRID] == 1.0).collect();
    assert_eq!(marked, [0, 33, 53], "changed() is true at the start, and in the cells where the numbers changed");
    for cut in [1, 31, 500, 4096, -1, -2] {
        assert_eq!(sound(cut).differs_at(&whole), None, "blocks of {cut}");
    }
}

#[test]
fn saved_numbers_come_back_in_another_instance() {
    let mut first = learns(&[(MODE, B), (LEVEL, 0.75)]);
    play(&mut first, 10);
    first.flush(&[(MODE, A)]);
    play(&mut first, 2);
    let data = first.save();

    let mut second = learns(&[]);
    assert_eq!(play(&mut second, 1).0[0][0], 0.5, "the default");
    assert!(second.load(&data)); // while it plays
    let out = play(&mut second, 2);
    assert_eq!((out.0[0][0], out.0[1][0]), (0.75, 0.75));
    assert_eq!(second.save(), data);

    let mut third = learns(&[]);
    third.stop();
    assert!(third.load(&data)); // while it is stopped
    assert_eq!(third.save(), data);
    assert!(third.start(96000.0));
    assert_eq!(play(&mut third, 1).0[0][0], 0.75);
    assert_eq!(third.save(), data);
}

/// Hosts save right after they load. The answer must not depend on whether a block came in between
#[test]
fn saved_numbers_that_were_just_loaded_are_what_is_saved() {
    let mut rig = learns(&[(MODE, B), (LEVEL, 0.75)]);
    play(&mut rig, 10);
    rig.run(&Audio::new(5)); // now it is in the middle of a cell, and the product goes on learning
    let data = project(0.25);
    assert!(rig.load(&data));
    let saved = rig.save();
    let out = play(&mut rig, 3);
    assert_eq!(out.0[0][GRID - 6], 0.75, "they changed in the middle of a cell");
    assert_eq!(out.0[0][GRID - 5], 0.25);
    assert_eq!(rig.save(), saved);
    let mut again = learns(&[]);
    assert!(again.load(&saved));
    assert_eq!(play(&mut again, 1).0[0][0], 0.25);
}

#[test]
fn saved_numbers_stay_when_the_sound_stops_and_starts() {
    let mut rig = learns(&[(LEVEL, 0.75)]);
    play(&mut rig, 3);
    rig.flush(&[(MODE, B)]);
    play(&mut rig, 1); // kept in the last cell. The next one never comes
    rig.stop();
    rig.flush(&[(MODE, A)]);
    let data = rig.save();
    assert!(rig.start(44100.0));
    assert_eq!(play(&mut rig, 1).0[0][0], 0.75);
    rig.reset();
    assert_eq!(play(&mut rig, 1).0[0][0], 0.75);
    assert_eq!(rig.save(), data);
}

#[test]
fn saved_numbers_that_are_not_numbers_are_left_as_they_were() {
    let mut rig = learns(&[(MODE, C)]);
    assert_eq!(play(&mut rig, 5).0[0], [0.5; 5 * GRID]);
    let mut other = learns(&[]);
    assert!(other.load(&rig.save()));
    assert_eq!(play(&mut other, 1).0[0][0], 0.5);
}

/// From an older or a newer version of the product
#[test]
fn saved_numbers_of_another_shape_become_the_default() {
    let row = |id: &str, numbers: &[f32]| {
        let mut out = [id.as_bytes(), &[0], &(numbers.len() as u32).to_le_bytes()].concat();
        numbers.iter().for_each(|x| out.extend(x.to_le_bytes()));
        out
    };
    let load = |body: Option<&[u8]>| {
        let mut rig = learns(&[(MODE, B), (LEVEL, 0.75)]);
        play(&mut rig, 4);
        let chunks = [parm(&[(LEVEL, 0.0)]), body.map(|body| chunk(b"SAVE", body)).unwrap_or_default()].concat();
        rig.load(&file(&chunks)).then(|| play(&mut rig, 2).0[0][GRID])
    };
    assert_eq!(load(None), Some(0.5), "saved before the product had any");
    assert_eq!(load(Some(b"")), Some(0.5));
    assert_eq!(load(Some(&row("profile", &[0.25; 4]))), Some(0.25));
    assert_eq!(load(Some(&row("profile", &[0.25; 5]))), Some(0.5), "another count");
    assert_eq!(load(Some(&row("gone", &[0.25; 4]))), Some(0.5), "an id the product does not have");
    assert_eq!(load(Some(&[row("gone", &[0.75; 9]), row("times", &[3.0]), row("profile", &[0.25; 4])].concat())), Some(0.25), "in another order");
    assert_eq!(load(Some(&row("profile", &[f32::NAN; 4]))), Some(0.5));
    let whole = row("profile", &[0.25; 4]);
    for end in 1..whole.len() {
        assert_eq!(load(Some(&whole[..end])), None, "cut off at {end}");
    }
    assert_eq!(load(Some(b"profile\0\xff\xff\xff\xff1234")), None, "a count that is not true");
}

/// Without this the host closes the project without asking whether to save it
#[test]
fn saved_numbers_tell_the_host_that_the_project_changed() {
    let mut rig = learns(&[(LEVEL, 0.75)]);
    play(&mut rig, 4);
    assert_eq!((rig.callbacks(), rig.dirty()), (0, 0), "nothing was kept");
    rig.flush(&[(MODE, B)]);
    play(&mut rig, 4);
    assert!(rig.callbacks() > 0);
    assert_eq!(rig.dirty(), 0, "not from the audio thread");
    rig.on_main_thread();
    assert_eq!(rig.dirty(), 1);
    rig.on_main_thread();
    assert_eq!(rig.dirty(), 1, "told once for each request");
    rig.flush(&[(MODE, A)]);
    play(&mut rig, 4);
    rig.on_main_thread();
    let before = (rig.callbacks(), rig.dirty());
    play(&mut rig, 40);
    rig.on_main_thread();
    assert_eq!((rig.callbacks(), rig.dirty()), before, "nothing new was kept");
}

/// One thread saves and loads all the time while the other one plays. What was loaded together changes together, and what is saved is never half of two
#[test]
fn saved_numbers_and_knobs_change_together() {
    for learning in [A, B] {
        let mut rig = learns(&[(MODE, learning), (LEVEL, 0.5)]);
        let front = rig.front;
        let done = &std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let front = front; // all of it, not only the pointers inside
                let mut dice = Dice(7);
                for _ in 0..if cfg!(debug_assertions) { 2000 } else { 20000 } {
                    if learning == A && dice.below(2) == 0 {
                        assert!(front.load(&project(dice.below(1000) as f32 / 1000.0)));
                    }
                    let numbers = saved_profile(&front.save());
                    assert!(numbers.iter().all(|x| *x == numbers[0]), "{numbers:?}");
                }
                done.store(true, Ordering::Release);
            });
            for round in 0.. {
                if done.load(Ordering::Acquire) {
                    break;
                }
                let events = if learning == B { moves(50 * GRID, 2 * GRID, &[LEVEL], round) } else { Vec::new() };
                let out = rig.play(&Audio::new(50 * GRID), &events, -3);
                if learning == A {
                    assert_eq!(out.0[0], out.0[1], "the level and the profile come from different projects");
                }
            }
        });
    }
}
/// The numbers of profile inside a saved project
fn saved_profile(data: &[u8]) -> [f32; 4] {
    let at = data.windows(8).position(|part| part == b"profile\0").expect("nothing was saved") + 12;
    std::array::from_fn(|i| f32::from_le_bytes(*data[at + 4 * i..].first_chunk().unwrap()))
}
