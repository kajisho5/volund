//! `[[saved]]`: numbers that are not knobs come back with the project (docs/spec.md 6.6)

use super::sounds::Home;
use super::state::{chunk, file, parm};
use super::*;
use crate::glue::{Held, SavedInfo};
use crate::runtime::instance::Instance;
use crate::runtime::sounds::{Now, Origin, Sound};
use crate::{GRID, Saved};

const SHELVES: &[SavedInfo] = &[SavedInfo { id: "profile", count: 4, default: 0.5, preset: true }, SavedInfo { id: "times", count: 1, default: 0.0, preset: false }];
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

// ---- As part of a sound ----

fn whole(it: &Instance) -> Vec<f64> {
    (0..SAVED.params.len()).map(|i| it.value(i)).collect()
}
/// What the window does when this sound is chosen
fn choose(it: &Instance, sound: &Sound) -> usize {
    let (values, numbers, skipped) = Now::read(&SAVED, sound).unwrap();
    let old = (whole(it), it.kept(&it.sounds()));
    for (i, x) in values.iter().enumerate().filter_map(|(i, x)| Some((i, (*x)?))) {
        it.turn(i, x);
    }
    it.sounds().fill = Some(numbers.clone());
    it.sounds().became(&SAVED, sound.clone(), old, (whole(it), numbers));
    it.fill();
    skipped
}
fn is_changed(it: &Instance) -> bool {
    let now = it.sounds();
    now.is_changed(&SAVED, |i| it.value(i), &it.kept(&now))
}
fn user(name: &str) -> Sound {
    Sound { from: Origin::User, name: name.into() }
}

/// Only the rows with `preset = true` go into the file, and they come back together with the knobs
#[test]
fn saved_numbers_that_are_part_of_a_sound() {
    let home = Home::new();
    let mut rig = learns(&[(MODE, B), (LEVEL, 0.75)]);
    play(&mut rig, 4);
    rig.flush(&[(MODE, A)]);
    play(&mut rig, 2);
    let it = rig.it();
    assert!(is_changed(it));
    let kept = it.kept(&it.sounds());
    it.sounds().save(&SAVED, "Mine", &whole(it), &kept).unwrap();
    assert!(!is_changed(it));
    let text = home.text(&SAVED, "Mine");
    assert!(text.ends_with("\nprofile=0.75 0.75 0.75 0.75\n") && !text.contains("times"), "{text}");

    let mut other = learns(&[(MODE, B), (LEVEL, 0.25)]);
    play(&mut other, 3);
    other.flush(&[(MODE, A)]);
    play(&mut other, 2);
    let it = other.it();
    let times = it.save()[..].to_vec();
    assert_eq!(choose(it, &user("Mine")), 0);
    assert!(!is_changed(it));
    let out = play(&mut other, 1);
    assert_eq!((out.0[0][0], out.0[1][0]), (0.75, 0.75), "they are there in the next cell");
    let it = other.it();
    assert!(!is_changed(it));
    let row = |data: &[u8]| data[data.windows(6).position(|part| part == b"times\0").unwrap()..].to_vec();
    assert_eq!(row(&it.save()), row(&times), "a row that is not part of a sound stays as it was");
    // and back
    let (_, numbers) = it.sounds().back(&SAVED).unwrap();
    assert_eq!(numbers[..4], [0.25; 4]);
    // the numbers alone count as a change too, and the default sound has the default numbers
    choose(it, &user("Mine"));
    other.flush(&[(LEVEL, 0.5), (MODE, B)]);
    play(&mut other, 3);
    other.flush(&[(LEVEL, 0.75), (MODE, A)]);
    play(&mut other, 2);
    assert!(is_changed(other.it()));
    choose(other.it(), &Sound::start());
    assert_eq!(play(&mut other, 1).0[0][0], 0.5);
    // the project tells whether they had changed
    let data = other.it().save();
    let fresh = learns(&[]);
    assert!(fresh.load(&data) && !is_changed(fresh.it()));
}

/// An opened project takes its values at once. A chosen sound must not, or it would click
#[test]
fn saved_numbers_do_not_keep_the_knobs_from_gliding() {
    let home = Home::new();
    let mut rig = learns(&[]);
    play(&mut rig, 5);
    choose(rig.it(), &home.put(&SAVED, "Soft", "VOLUND-PRESET 1\nplugin=com.example.unit\nvolund.output=-24\nprofile=1 1 1 1\n"));
    let out = play(&mut rig, 60);
    assert!(out.0[0][0] > 0.9, "{}", out.0[0][0]);
    assert!((out.0[0][60 * GRID - 1] - 0.0631).abs() < 1e-3, "{}", out.0[0][60 * GRID - 1]);
}

/// What the product learns in a row that is not part of a sound goes on, also if somebody was in the vault when it wanted to hand it in
#[test]
fn saved_numbers_that_are_learned_while_a_sound_is_chosen() {
    let _home = Home::new();
    let mut rig = learns(&[(MODE, B), (LEVEL, 0.75)]);
    play(&mut rig, 5);
    let it = rig.it();
    let count = || it.vault().copy().0[4];
    assert_eq!(count(), 5.0);
    let inside = it.vault().open();
    play(&mut rig, 3); // three more that cannot be handed in
    drop(inside);
    assert_eq!(count(), 5.0);
    it.sounds().fill = Some(vec![0.25, 0.25, 0.25, 0.25, 99.0]);
    it.fill();
    let inside = it.vault().open();
    let out = play(&mut rig, 1);
    assert_eq!(out.0[0][0], 0.75, "nothing can be taken while somebody is inside");
    drop(inside);
    let out = play(&mut rig, 1);
    assert_eq!(out.0[0][0], 0.25, "and it is not forgotten");
    assert_eq!(count(), 10.0);
}

/// Some hosts save when a knob is let go. The numbers of the chosen sound have not been handed over by then
#[test]
fn saved_numbers_of_a_sound_that_is_being_chosen() {
    let _home = Home::new();
    let rig = learns(&[]);
    let it = rig.it();
    it.sounds().became(&SAVED, user("Mine"), (whole(it), vec![0.5; 5]), (whole(it), vec![0.25, 0.25, 0.25, 0.25, 0.0]));
    it.sounds().fill = Some(vec![0.25, 0.25, 0.25, 0.25, 99.0]);
    let data = it.save();
    assert_eq!(saved_profile(&data), [0.25; 4]);
    it.fill();
    assert_eq!(it.save(), data);
}

/// A file from someone else. A row is used as a whole or not at all
#[test]
fn saved_numbers_in_a_file_from_someone_else() {
    let home = Home::new();
    let read = |rows: &str| {
        let sound = home.put(&SAVED, "It", format!("VOLUND-PRESET 1\nplugin=com.example.unit\n{rows}"));
        let (_, numbers, skipped) = Now::read(&SAVED, &sound).unwrap();
        ([numbers[0], numbers[1], numbers[2], numbers[3]], skipped)
    };
    assert_eq!(read("profile=1 2 3 4"), ([1.0, 2.0, 3.0, 4.0], 0));
    assert_eq!(read("profile = 1  2\nlevel=0.5\nprofile=3\t-4e-3\n"), ([1.0, 2.0, 3.0, -0.004], 0), "in several lines");
    assert_eq!(read(""), ([0.5; 4], 0), "saved before the product had it");
    for wrong in ["1 2 3", "1 2 3 4 5", "1 2 3 x", "1 2 3 nan", "1 2 3 inf", "1 2 3 1e99", ""] {
        assert_eq!(read(&format!("profile={wrong}\n")), ([0.5; 4], 1), "{wrong}");
    }
    assert_eq!(read("profile=1 2\nprofile=3 x\nprofile=4\n"), ([0.5; 4], 3));
    assert_eq!(read("times=3\nprofile=1 2 3 4"), ([1.0, 2.0, 3.0, 4.0], 1), "a row that is not part of a sound");
}

/// The longest row there can be, with numbers of every length, comes back to the last bit and stays within the limits of the file
#[test]
fn saved_numbers_of_every_size_in_a_file() {
    static LONG: PluginInfo = PluginInfo { saved: &[SavedInfo { id: "a-row-with-a-name-that-is-as-long-as-it-is-allowed-to-be-here-xx", count: 4096, default: 0.0, preset: true }], ..info(false) };
    let home = Home::new();
    let mut dice = Dice(3);
    let mut numbers: Vec<f32> = std::iter::repeat_with(|| f32::from_bits(dice.next() as u32)).filter(|x| x.is_finite()).take(4092).collect();
    numbers.extend([f32::MIN_POSITIVE, f32::MAX, -f32::MAX, -0.0]);
    let values: Vec<f64> = LONG.params.iter().map(crate::glue::ParamInfo::default_host).collect();
    Now::new(&LONG).save(&LONG, "Long", &values, &numbers).unwrap();
    let text = home.text(&LONG, "Long");
    assert!(text.len() < 80 << 10 && text.lines().all(|line| line.len() <= 1024), "{}", text.len());
    let (_, back, skipped) = Now::read(&LONG, &user("Long")).unwrap();
    assert!(back.iter().zip(&numbers).all(|(a, b)| a.to_bits() == b.to_bits()) && back.len() == 4096 && skipped == 0);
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
