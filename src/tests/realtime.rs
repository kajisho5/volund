//! The audio thread: it does not break while other threads run at the same time, and allocates no memory (docs/spec.md 6.5)

use super::*;
use crate::effect::GRID;
use crate::runtime::room::Room;
use std::hint::black_box;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

/// Gives broken values while mode is C, and moves level by itself. Uses every notice to the host
#[derive(Default)]
struct Busy(Late);
impl Effect for Busy {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.0.prepare(p, s);
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        cx.write(&p.level, if p.level.target() < 0.5 { 0.75 } else { 0.25 });
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        self.0.process(p, b);
        if p.mode == Mode::C {
            b.output(0)[0] = f32::NAN;
        }
    }
    fn latency(&self, p: &Params) -> usize {
        self.0.latency(p)
    }
}

/// If mode is C, level is 1; if not, 0. Counts the cells that are neither
#[derive(Default)]
struct Paired;
static TAKEN: AtomicUsize = AtomicUsize::new(0); // how many times a load was received
static MIXED: AtomicUsize = AtomicUsize::new(0);
impl Effect for Paired {
    type Params = Params;
    fn control(&mut self, p: &Params, _: &Context) {
        TAKEN.fetch_add(p.mode.changed().into(), Ordering::Relaxed);
        MIXED.fetch_add(((p.mode == Mode::C) != (p.level.now() == 1.0)).into(), Ordering::Relaxed);
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// 1e-40. An extremely small number that does not become 0 in ordinary computing
fn tiny() -> f32 {
    black_box(1e-20_f32) * black_box(1e-20_f32)
}
#[derive(Default)]
struct Tiny;
thread_local! { static SEEN: Cell<f32> = const { Cell::new(1.0) }; }
impl Effect for Tiny {
    type Params = Params;
    fn control(&mut self, _: &Params, _: &Context) {
        SEEN.set(tiny());
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
}

#[test]
fn thread_save_load_and_display_during_sound_all_agree() {
    let states = [rig::<Busy>(&[(GAIN, 0.2), (MIX, 0.5), (SIZE, 1.0)]).save(), rig::<Busy>(&[(OUTPUT, 0.2), (MODE, 1.0)]).save()];
    let mut busy = rig::<Busy>(&[]);
    let (front, stop, rounds) = (busy.front, AtomicBool::new(false), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let input = Audio::bursts(4800, 900, 900, 71);
            for k in 0.. {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                busy.told.clear();
                busy.play(&input, &moves(4800, 100, &[BYPASS, MIX, OUTPUT, DELTA, GAIN, MODE, SIZE], k), -(k as isize % 100) - 1);
                if k % 8 == 0 {
                    busy.reset();
                }
                rounds.fetch_add(1, Ordering::Relaxed);
            }
        });
        let mut k = 0;
        while k < 1000 || rounds.load(Ordering::Relaxed) < 20 {
            assert!(front.load(&states[k % 2]));
            assert_eq!(front.save().len(), states[0].len());
            assert!(front.value(GAIN) >= 0.0);
            assert!(front.tail() >= front.latency());
            front.on_main_thread();
            k += 1;
        }
        stop.store(true, Ordering::Relaxed);
    });
    busy.on_main_thread(); // receives the trouble that happened last too
    assert!(busy.callbacks() > 0);
    assert!(busy.restarts() > 0);
    assert_ne!(busy.take_log(), "");

    // Even when loading and knob changes overlap, the sound is what the shown values say
    let (input, mut now) = (Audio::noise(96000), busy.settings());
    now[SIZE as usize - 1].1 = 0.0; // it was not restarted, so the sound keeps the size from before
    assert_eq!(busy.run(&input).part(72000..).differs_at(&rig::<Busy>(&now).run(&input).part(72000..)), None);
}

#[test]
fn thread_room_holds_only_one_and_the_refused_do_not_empty_it() {
    let room = Room::new(0_u64);
    let first = room.try_enter();
    assert!(first.is_some());
    for _ in 0..3 {
        assert!(room.try_enter().is_none());
    }
    drop(first);
    // 4 threads add 1 at a time to the number inside, trying as often as it takes to get in
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..20_000 {
                    loop {
                        let Some(mut count) = room.try_enter() else { continue };
                        *count = black_box(*count) + 1;
                        break;
                    }
                }
            });
        }
    });
    assert_eq!(*room.enter().unwrap(), 80_000);
}

#[test]
fn thread_loading_again_and_again_never_mixes_2_settings() {
    let states = [rig::<Paired>(&[]).save(), rig::<Paired>(&[(MODE, 2.0), (LEVEL, 1.0)]).save()];
    let mut paired = rig::<Paired>(&[]);
    let (front, stop) = (paired.front, AtomicBool::new(false));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let input = Audio::new(GRID);
            while !stop.load(Ordering::Relaxed) {
                paired.run(&input);
                paired.parts.clear();
            }
        });
        let start = Instant::now(); // on a PC with 1 core, they seldom overlap
        for k in 0.. {
            if TAKEN.load(Ordering::Relaxed) >= 200_000 || start.elapsed() > Duration::from_secs(10) {
                break;
            }
            assert!(front.load(&states[k % 2]));
        }
        stop.store(true, Ordering::Relaxed);
    });
    assert_eq!(MIXED.load(Ordering::Relaxed), 0);
}

#[test]
fn audio_thread_makes_tiny_numbers_0_then_restores_the_host() {
    rig::<Tiny>(&[]).run(&Audio::new(64));
    assert_eq!(SEEN.get(), 0.0);
    assert_ne!(tiny(), 0.0);
}

#[test]
fn audio_thread_neither_allocates_nor_frees_memory() {
    let before = alloc::calls();
    {
        let _guard = NoMemory::new();
        drop(black_box(Box::new(1)));
    }
    assert_eq!(alloc::calls(), before + 2, "it is not counting");

    fn check<E: Effect>(input: &Audio) {
        for channels in [1, 2] {
            let mut rig = Rig::new(product_of::<E>(&SIDE_INFO), &[], 48000.0, channels);
            let other = rig.save();
            rig.side = Some(input.clone());
            rig.tempo = 120.0;
            for seed in 1..=3 {
                rig.told.clear();
                rig.play(input, &moves(96000, 100, &[BYPASS, MIX, OUTPUT, AUTO, DELTA, GAIN, LEVEL, MODE, SIZE], seed), -(seed as isize));
                assert!(rig.load(&other));
                rig.reset();
            }
        }
    }
    let input = Audio::bursts(96000, 3000, 3000, 72);
    check::<Gain>(&input);
    check::<Late>(&input);
    check::<Echo>(&input);
    check::<Hum>(&input);
    check::<Busy>(&input);
    assert_eq!(alloc::calls(), before + 2);
}
