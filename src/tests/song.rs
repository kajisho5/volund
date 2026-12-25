//! The song position and the grid (docs/spec.md 7.1)

use super::*;
use crate::effect::GRID;
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io, Place};
use std::cell::RefCell;

/// A product that writes down at which samples of the song a cell started (control)
#[derive(Default)]
struct Heads;
thread_local! {
    static PIECES: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) }; // 0 is the start of a cell. The others are the length of process()
    static BEAT: Cell<f64> = const { Cell::new(0.0) };
}
impl Effect for Heads {
    type Params = Params;
    fn control(&mut self, _: &Params, cx: &Context) {
        PIECES.with_borrow_mut(|x| x.push(0));
        BEAT.set(cx.transport().beat);
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        PIECES.with_borrow_mut(|x| x.push(b.frames()));
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

struct Song(Engine);
impl Song {
    fn new() -> Self {
        let mut engine = Engine::new(&INFO, make::<Heads>());
        engine.prepare(48000.0, 2, false, &INFO.params.iter().map(|p| if p.steps.is_empty() { 0.5 } else { 0.0 }).collect::<Vec<_>>()).unwrap();
        PIECES.take();
        Song(engine)
    }
    fn at(&mut self, playing: bool, beat: f64, sample: i64) {
        let transport = Transport { playing, tempo: 120.0, beat, ..Transport::default() };
        self.0.place(&Place { transport, sample: Some(sample), has_bar: true });
    }
    fn run(&mut self, frames: usize) {
        // SAFETY: there is not a single pointer
        self.0.run(&unsafe { Io::new(&[], &[], &[]) }, 0, frames);
    }
    fn play(&mut self, sample: i64, frames: usize) {
        self.at(true, 0.0, sample);
        self.run(frames);
    }
}
/// The samples where cells started, counted from `from`
fn heads(from: i64) -> Vec<i64> {
    let (mut at, mut heads) = (from, Vec::new());
    for x in PIECES.take() {
        if x == 0 {
            heads.push(at);
        }
        at += x as i64;
    }
    heads
}

#[test]
fn song_position_counts_cells_from_the_start_while_playing() {
    for block in [1, 7, 31, 32, 33, 64, 100, 480] {
        let (mut song, mut at) = (Song::new(), 1010); // from a place that cannot be divided by 32
        while at < 3000 {
            song.play(at, block);
            at += block as i64;
        }
        let expected: Vec<i64> = std::iter::once(1010).chain((1024..at).step_by(GRID)).collect(); // once where it began
        assert_eq!(heads(1010), expected, "{block} at a time");
    }
}

#[test]
fn song_position_is_the_same_before_the_start_of_the_song() {
    Song::new().play(-100, 200);
    assert_eq!(heads(-100), [-100, -96, -64, -32, 0, 32, 64, 96]);
}

#[test]
fn song_position_starts_a_new_cell_where_it_jumps() {
    let mut song = Song::new();
    song.play(0, 40);
    song.play(500, 60);
    song.play(560, 40);
    assert_eq!(heads(0), [0, 32, 40, 40 + 12, 40 + 44, 40 + 76]); // 500, 512, 544, 576
}

#[test]
fn song_position_jump_to_the_start_of_a_cell_starts_it_only_once() {
    let mut song = Song::new();
    song.play(0, 32);
    song.play(32, 32);
    song.play(3200, 32); // from the end of a cell
    song.play(3232, 40);
    song.play(96, 32); // from the middle of a cell
    assert_eq!(heads(0), [0, 32, 64, 96, 128, 136]);
}

#[test]
fn song_position_small_slips_of_the_host_do_not_cut_a_new_cell() {
    let mut song = Song::new();
    for k in 0..50 {
        song.play(k * 100 + k % 3 - 1, 100);
    }
    let heads = heads(-1);
    assert_eq!(heads.len(), 158);
    assert!(heads[1..].windows(2).all(|x| x[1] - x[0] == 32), "{heads:?}");
}

#[test]
fn song_position_counts_freely_when_stopped_or_not_told() {
    let mut song = Song::new();
    for _ in 0..10 {
        song.at(false, 0.0, 1000);
        song.run(50);
    }
    assert_eq!(heads(0), (0..500).step_by(GRID).collect::<Vec<i64>>());

    let transport = Transport { playing: true, tempo: 120.0, ..Transport::default() };
    song.0.place(&Place { transport, sample: None, has_bar: false });
    song.run(64);
    assert_eq!(heads(500), [512, 544]);
}

#[test]
fn song_position_does_not_trust_random_places_and_counts_on() {
    let (mut song, mut dice) = (Song::new(), Dice(3));
    for _ in 0..200 {
        song.play(dice.below(1 << 30) as i64, 50);
    }
    let wild = heads(0);
    assert!(wild.len() > 300);
    assert!(wild[7..].windows(2).all(|x| x[1] - x[0] == 32), "{wild:?}");

    // once it moves on in the ordinary way, it counts from the start of the song again
    for k in 0..4 {
        song.play(4000 + k * 50, 50);
    }
    PIECES.take();
    song.play(4200, 100);
    assert_eq!(heads(4200), [4224, 4256, 4288]);
}

#[test]
fn song_position_next_head_takes_a_jump_as_a_start_right_there() {
    let mut song = Song::new();
    song.play(0, 40);
    song.at(true, 0.0, 500);
    assert_eq!([0, 1, 12, 13].map(|time| song.0.next_head(0, time)), [0, 12, 12, 44]);
}

#[test]
fn song_position_beat_given_to_the_product_is_at_the_cell_start() {
    let mut song = Song::new();
    for at in (0..1000).step_by(50) {
        song.at(true, at as f64 / 24000.0, at); // at 120 bpm, 1 sample is 1/24000 of a beat
        song.run(50);
        let head = (at + 49) / 32 * 32;
        assert!((BEAT.get() - head as f64 / 24000.0).abs() < 1e-9, "{at}: {}", BEAT.get());
    }
}

#[test]
fn song_position_impossible_places_do_not_stop_the_counting() {
    let mut song = Song::new();
    song.play(0, 40);
    for odd in [i64::MIN, i64::MAX, i64::MIN + 1, i64::MAX - 100] {
        song.play(odd, 64);
    }
    assert_eq!(heads(0), (0..296).step_by(GRID).collect::<Vec<i64>>());
}
