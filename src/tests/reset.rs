//! reset() and starting again: nothing is left of the sound before, and the sound is bit for bit the same as from a new one

use super::*;

const ALL: &[u32] = &[BYPASS, MIX, OUTPUT, AUTO, DELTA, GAIN, LEVEL, MODE];

fn like_new<E: Effect>(again: impl Fn(&mut Rig)) {
    for seed in 1..=8 {
        let mut used = rig::<E>(&[]);
        used.play(&Audio::bursts(30011, 3000, 2000, seed), &moves(30011, 200, ALL, seed), -(seed as isize)); // ends in the middle of a cell
        again(&mut used);
        let (mut fresh, input) = (rig::<E>(&used.settings()), Audio::noise_of(10000, 0.5, seed));
        assert_eq!(used.latency(), fresh.latency());
        assert_eq!(used.run(&input).differs_at(&fresh.run(&input)), None, "seed {seed}");
    }
}

fn leaves_nothing<E: Effect>() {
    let mut rig = rig::<E>(&[]);
    rig.run(&Audio::noise(5001));
    rig.reset();
    assert_eq!(rig.run(&Audio::new(5000)).differs_at(&Audio::new(5000)), None);
}

/// Leaves the buffers it was lent filled up when it is done with them
#[derive(Default)]
struct Borrower;
impl Effect for Borrower {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        for n in [1, 3, 100_000] {
            let (mut bytes, mut wide) = (s.buffer::<u8>(n), s.buffer::<[f64; 8]>(n));
            assert_eq!((bytes.len(), wide.len()), (n, n));
            assert_eq!((bytes.as_ptr().addr() % 64, wide.as_ptr().addr() % 64), (0, 0));
            assert!(bytes.iter().all(|x| *x == 0) && wide.as_flattened().iter().all(|x| x.to_bits() == 0));
            bytes.fill(1);
            wide.fill([1.0; 8]);
        }
        assert!(s.buffer::<f32>(0).is_empty());
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
}

/// Asks for a buffer too large to be lent
#[derive(Default)]
struct Greedy;
thread_local! { static COUNT: Cell<usize> = const { Cell::new(1) }; }
impl Effect for Greedy {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        s.buffer::<f64>(COUNT.get());
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            y.copy_from_slice(x);
        }
    }
}

#[test]
fn reset_leaves_nothing_of_the_sound_before() {
    leaves_nothing::<Late>();
    leaves_nothing::<Echo>();
}

#[test]
fn reset_is_followed_by_sound_bit_for_bit_the_same_as_a_new_one() {
    let reset = |rig: &mut Rig| rig.reset();
    like_new::<Gain>(reset);
    like_new::<Late>(reset);
    like_new::<Echo>(reset);
    like_new::<Hum>(reset);
    like_new::<Scope>(reset);
}

#[test]
fn start_again_after_another_rate_is_bit_for_bit_the_same_as_new() {
    let again = |rig: &mut Rig| {
        rig.stop();
        assert!(rig.start(96000.0));
        rig.play(&Audio::noise(3001), &[(100, SIZE, 1.0)], 64);
        rig.stop();
        assert!(rig.start(48000.0));
    };
    like_new::<Gain>(again);
    like_new::<Late>(again);
    like_new::<Echo>(again);
}

#[test]
fn start_again_refuses_impossible_rates_and_then_works_as_usual() {
    let mut used = rig::<Echo>(&[]);
    used.run(&Audio::noise(1001));
    used.stop();
    for rate in [0.0, -48000.0, 1e300, f64::INFINITY, f64::NAN] {
        assert!(!used.start(rate), "{rate}");
    }
    assert!(used.start(48000.0));
    let input = Audio::noise(5000);
    assert_eq!(used.run(&input).differs_at(&rig::<Echo>(&[]).run(&input)), None);
}

#[test]
fn buffer_suits_every_type_and_starts_at_0_on_every_prepare() {
    let mut rig = rig::<Borrower>(&[]);
    for _ in 0..5 {
        rig.stop();
        assert!(rig.start(48000.0));
    }
}

#[test]
fn buffer_too_large_is_refused_with_a_reason_and_later_works() {
    let mut greedy = rig::<Greedy>(&[]);
    greedy.stop();
    // the multiplication overflows; it does not, but the size is too large; it can be asked for, but is refused
    for (k, count) in [usize::MAX / 8 + 2, usize::MAX / 16, isize::MAX as usize / 8 - 100].into_iter().enumerate() {
        COUNT.set(count);
        assert!(!greedy.start(48000.0), "{count} items");
        assert_eq!(greedy.callbacks(), k + 1);
        greedy.on_main_thread();
        assert_eq!(greedy.take_log(), "Unit: could not start the audio (not enough memory)");
    }
    COUNT.set(1);
    assert!(greedy.start(48000.0));
    assert_eq!(greedy.run(&Audio::noise(64)).differs_at(&rig::<Greedy>(&[]).run(&Audio::noise(64))), None);
    assert_eq!(greedy.take_log(), "");
}
