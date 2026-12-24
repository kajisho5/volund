//! 音声スレッド：ほかのスレッドと同時に動いても壊れず、メモリを確保しない（docs/spec.md 6.5）

use super::*;
use crate::effect::GRID;
use crate::runtime::room::Room;
use std::hint::black_box;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

/// mode が C の間は壊れた値を出し、level を自分で動かす。ホストへの知らせを全部使う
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

/// mode が C なら level は 1、そうでなければ 0。どちらでもない格子を数える
#[derive(Default)]
struct Paired;
static TAKEN: AtomicUsize = AtomicUsize::new(0); // 読み込みを受け取った回数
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

/// 1e-40。普通の計算では 0 にならない、極端に小さい数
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
fn スレッド_音を処理しながら保存と読み込みと表示を続けても食い違わない() {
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
    busy.on_main_thread(); // 最後に起きた不具合も、受け取っておく
    assert!(busy.callbacks() > 0);
    assert!(busy.restarts() > 0);
    assert_ne!(busy.take_log(), "");

    // 読み込みとつまみの変化が重なっても、表示されている値のとおりの音になる
    let (input, mut now) = (Audio::noise(96000), busy.settings());
    now[SIZE as usize - 1].1 = 0.0; // 作り直していないので、音は前の size のまま
    assert_eq!(busy.run(&input).part(72000..).differs_at(&rig::<Busy>(&now).run(&input).part(72000..)), None);
}

#[test]
fn スレッド_部屋には_1_人しか入れず入れなかった人が空けることもない() {
    let room = Room::new(0_u64);
    let first = room.try_enter();
    assert!(first.is_some());
    for _ in 0..3 {
        assert!(room.try_enter().is_none());
    }
    drop(first);
    // 4 本のスレッドが、入れるまで何度でも試しながら、中の数を 1 つずつ増やす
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
fn スレッド_続けて読み込んでも_2_つの設定が混ざった音にならない() {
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
        let start = Instant::now(); // 1 コアの PC では、なかなか重ならない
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
fn 音声スレッドの間だけ極端に小さい数が_0_になりホストの設定は元に戻る() {
    rig::<Tiny>(&[]).run(&Audio::new(64));
    assert_eq!(SEEN.get(), 0.0);
    assert_ne!(tiny(), 0.0);
}

#[test]
fn 音声スレッドでメモリを確保も解放もしない() {
    let before = alloc::calls();
    {
        let _guard = NoMemory::new();
        drop(black_box(Box::new(1)));
    }
    assert_eq!(alloc::calls(), before + 2, "数えられていない");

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
