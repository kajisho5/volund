//! Job: the audio thread never waits for the background, and a bounce is the same every time (docs/spec.md 6.6)

use super::*;
use crate::{GRID, Job};
use crate::runtime::desk::Worker;
use crate::runtime::engine::Engine;
use crate::runtime::replay::{Plan, Use};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{Duration, Instant};

const TURN: usize = 30 * GRID; // 20 milliseconds at 48 kHz

/// Its answer is a table made from the level knob. Left is the sound of now() and before() mixed by mix(), right is 1 in the cell where an answer arrived
#[derive(Default)]
struct Drawn {
    table: Job<f32, Vec<f32>>,
    new: bool,
}
thread_local! {
    static SLOW: Cell<u64> = const { Cell::new(0) }; // milliseconds for one answer. Read when start() is called
}
/// The number of answers that are alive, over all tests that count them
static ALIVE: AtomicUsize = AtomicUsize::new(0);

impl Effect for Drawn {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        let slow = Duration::from_millis(SLOW.get());
        let mut times = 0;
        self.table.start(s, p.level.target(), move |level| {
            times += 1;
            if times > 1 && !slow.is_zero() {
                std::thread::sleep(slow);
            }
            vec![level; 1000]
        });
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        self.new = self.table.ask(cx, p.level.target());
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        let (now, before, mix) = (self.table.now()[7], self.table.before().map(|old| old[7]), self.table.mix(b));
        for i in 0..b.frames() {
            b.output(0)[i] = before.map_or(now, |old| old + (now - old) * mix.at(i));
            assert!(before.is_some() || mix.at(i) == 1.0);
        }
        b.output(1).fill(self.new.into());
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// The product computes this fast: every answer is there long before it is due. The PC of the tests can be slow, so it waits as in a bounce
fn patient<E: Effect>(settings: &[(u32, f64)]) -> Rig {
    patient_at::<E>(settings, 48000.0)
}
fn patient_at<E: Effect>(settings: &[(u32, f64)], rate: f64) -> Rig {
    let mut rig = rig::<E>(settings);
    rig.stop();
    // SAFETY: valid until Rig is gone
    unsafe {
        let it: &crate::runtime::inspect::Inspector = rig.find(CStr::from_bytes_with_nul(&[&crate::runtime::inspect::INSPECTOR[..], b"\0"].concat()).unwrap());
        (it.patient)(it.this, 1);
    }
    assert!(rig.start(rate));
    rig
}

fn level_at(when: usize, x: f64) -> Event {
    (when, LEVEL, x)
}

#[test]
fn job_answers_20_ms_after_the_question_and_changes_in_20_ms() {
    let mut rig = patient::<Drawn>(&[(LEVEL, 0.25)]);
    let out = rig.play(&Audio::noise(4 * TURN), &[level_at(64, 0.75)], 64);
    // the question is handed over in the cell that starts at 64
    let (arrives, over) = (64 + TURN, 64 + 2 * TURN);
    for i in 0..out.len() {
        let wanted = 0.25 + 0.5 * ((i as f64 - arrives as f64) / TURN as f64).clamp(0.0, 1.0);
        assert!((f64::from(out.0[0][i]) - wanted).abs() < 1e-6, "sample {i}: {} instead of {wanted}", out.0[0][i]);
        assert_eq!(out.0[1][i] == 1.0, (arrives..arrives + GRID).contains(&i), "sample {i}");
    }
    assert_eq!(out.0[0][over], 0.75);
}

/// While a knob keeps moving, each answer is changed to at just the time the next one arrives: no step, and no moment without a change
#[test]
fn job_follows_a_moving_knob_without_a_step() {
    let mut rig = patient::<Drawn>(&[(LEVEL, 0.0)]);
    let frames = 20 * TURN;
    let turns: Vec<Event> = (0..frames / GRID).map(|i| level_at(i * GRID, i as f64 * GRID as f64 / frames as f64)).collect();
    let out = rig.play(&Audio::noise(frames), &turns, 64);
    let most = out.0[0].windows(2).map(|x| (x[1] - x[0]).abs()).fold(0.0, f32::max);
    assert!(most < 1.1 / frames as f32, "{most}");
    // question at 0, answer after one turn, change over after two. From there on it runs behind by the same time
    for i in (3 * TURN..frames).step_by(TURN) {
        let late = i as f32 / frames as f32 - out.0[0][i];
        assert!((late - 2.0 * TURN as f32 / frames as f32).abs() < 1.0e-3, "sample {i}: {late}");
    }
    assert_eq!(out.0[1].chunks(GRID).filter(|x| x[0] == 1.0).count(), 19);
}

/// The block length does not change when an answer arrives, nor the change to it
#[test]
fn job_does_not_depend_on_the_blocks() {
    let turns = moves(30_000, 700, &[LEVEL], 3);
    let mut all = [64, 1, 32, 77, 4096, -5].map(|cut| patient::<Drawn>(&[]).play(&Audio::noise(30_000), &turns, cut)).into_iter();
    let first = all.next().unwrap();
    for other in all {
        assert_eq!(first.differs_at(&other), None);
    }
}

/// The rate changes the number of cells, not the time
#[test]
fn job_takes_20_ms_at_every_rate() {
    for (rate, cells) in [(44_100.0, 28), (96_000.0, 60), (192_000.0, 120), (8_000.0, 5), (1_000.0, 1)] {
        let mut rig = patient_at::<Drawn>(&[(LEVEL, 0.25)], rate);
        let out = rig.play(&Audio::noise(300 * GRID), &[level_at(0, 0.75)], 64);
        assert_eq!(out.0[1].iter().position(|x| *x == 1.0), Some(cells * GRID), "{rate} Hz");
    }
}

/// However slow the work is, a block of the audio thread ends right away, and the sound stays at the old answer until the new one is there
#[test]
fn job_never_holds_up_the_audio_thread() {
    SLOW.set(300);
    let mut rig = rig::<Drawn>(&[(LEVEL, 0.25)]);
    let (input, start) = (Audio::noise(TURN), Instant::now());
    let first = rig.play(&input, &[level_at(0, 0.75)], 64);
    let mut slowest = Duration::ZERO;
    for _ in 0..200 {
        let begin = Instant::now();
        let out = rig.run(&input);
        slowest = slowest.max(begin.elapsed());
        if start.elapsed() < Duration::from_millis(250) {
            assert!(out.0[0].iter().all(|x| *x == 0.25));
        }
    }
    assert!(first.0[0].iter().all(|x| *x == 0.25));
    assert!(slowest < Duration::from_millis(150), "{slowest:?}");
    while rig.run(&input).0[0].last() != Some(&0.75) {
        assert!(start.elapsed() < Duration::from_secs(20), "the answer never came");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// In a bounce, slow work gives bit for bit the same sound as fast work, also after starting over
#[test]
fn job_bounces_the_same_however_slow() {
    let turns = moves(20_000, 500, &[LEVEL], 9);
    let bounce = |slow| {
        SLOW.set(slow);
        let mut rig = patient::<Drawn>(&[(LEVEL, 0.1)]);
        let first = rig.play(&Audio::noise(20_000), &turns, 512);
        rig.flush(&[(LEVEL, 0.1)]);
        rig.reset();
        let second = rig.play(&Audio::noise(20_000), &turns, 512);
        assert_eq!(first.differs_at(&second), None, "after reset, {slow} ms");
        first
    };
    let fast = bounce(0);
    assert_eq!(fast.differs_at(&bounce(3)), None);
}

/// The first answer is there from the first sample, and starting again with other settings begins from theirs
#[test]
fn job_has_its_first_answer_at_the_start() {
    let mut rig = rig::<Drawn>(&[(LEVEL, 0.5)]);
    assert!(rig.run(&Audio::noise(TURN / 2)).0[0].iter().all(|x| *x == 0.5));
    rig.stop();
    rig.flush(&[(LEVEL, 0.875)]);
    assert!(rig.start(48000.0));
    let out = rig.run(&Audio::noise(4 * TURN));
    assert!(out.0[0].iter().all(|x| *x == 0.875) && out.0[1].iter().all(|x| *x == 0.0));
}

/// Counts itself
struct Counted;
impl Counted {
    fn new() -> Self {
        ALIVE.fetch_add(1, Ordering::Relaxed);
        Counted
    }
}
impl Drop for Counted {
    fn drop(&mut self) {
        ALIVE.fetch_sub(1, Ordering::Relaxed);
    }
}
#[derive(Default)]
struct Hoarder(Job<f32, Counted>);
impl Effect for Hoarder {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.0.start(s, p.level.target(), |_| Counted::new());
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        self.0.ask(cx, p.level.target());
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// Never more than 3 answers are kept, only 1 once it is quiet, and none after the end. (`Rig` checks that the audio thread frees none of them itself)
#[test]
fn job_throws_away_what_is_not_needed() {
    let mut rig = patient::<Hoarder>(&[]);
    for round in 0..40 {
        rig.play(&Audio::noise(TURN / 3), &[level_at(0, f64::from(round % 7) / 7.0)], 64);
        assert!((1..=3).contains(&ALIVE.load(Ordering::Relaxed)));
    }
    rig.run(&Audio::noise(4 * TURN));
    let start = Instant::now();
    while ALIVE.load(Ordering::Relaxed) != 1 {
        assert!(start.elapsed() < Duration::from_secs(10), "{} answers are left", ALIVE.load(Ordering::Relaxed));
        // 80 ms of sound take far less than that to compute. On a busy computer the worker may still have the desk by then, and the last one is handed over at a later cell
        rig.run(&Audio::noise(GRID));
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(rig);
    assert_eq!(ALIVE.load(Ordering::Relaxed), 0);
}

/// Breaks when the level is above half
#[derive(Default)]
struct Fragile(Job<f32, f32>);
impl Effect for Fragile {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.0.start(s, 0.0, |level| if level > 0.5 { panic!("too much for me") } else { level });
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        self.0.ask(cx, p.level.target());
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        b.output(0).fill(1.0);
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// If the work panics, the product stops with a notice, as when it panics itself. The DAW goes on
#[test]
fn job_that_panics_stops_only_the_product() {
    let mut rig = patient::<Fragile>(&[]);
    assert!(rig.run(&Audio::noise(TURN)).0[0].iter().all(|x| *x == 1.0));
    let out = rig.play(&Audio::noise(3 * TURN), &[level_at(0, 1.0)], 64);
    assert_eq!((out.0[0][TURN - 1], out.0[0][2 * TURN]), (1.0, 0.0));
    assert!(std::mem::take(&mut rig.failures) > 0);
    rig.on_main_thread();
    let log = rig.take_log();
    assert!(log.contains("something went wrong"), "{log}");
}

/// A product with a Job is not remembered, because the time at which an answer arrives is not decided by the sound
#[test]
fn job_is_not_replayed() {
    static REPLAYED: PluginInfo = PluginInfo { replay: true, ..INFO };
    let values: Vec<f64> = REPLAYED.params.iter().map(ParamInfo::default_host).collect();
    let remembers = |body| {
        let mut engine = Engine::new(&REPLAYED, body);
        engine.plan(Plan { usage: Use::Always, pace: 24, direct: true, ..Plan::default() });
        engine.prepare(48000.0, 2, false, &values).unwrap();
        engine.replay().is_some()
    };
    assert!(remembers(crate::runtime::core::make::<Gain>()));
    assert!(!remembers(crate::runtime::core::make::<Drawn>()));
}

/// The end comes at any moment after a question, also before the thread has woken up. It never gets stuck
#[test]
fn job_ends_right_after_a_question() {
    let (done, is_done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for round in 0..3000 {
            let mut worker = Worker::hire(false, |x: u32| x + 1).unwrap();
            for _ in 0..round % 40 {
                std::hint::spin_loop();
            }
            worker.give(&mut Some(round), &mut None);
            drop(worker);
        }
        done.send(()).unwrap();
    });
    is_done.recv_timeout(Duration::from_secs(60)).expect("a worker never went home");
}

/// The end waits for the answer the thread is working on. Until then, what the product lent to the work must not go away
#[test]
fn job_ends_while_it_works() {
    static ENDED: AtomicU64 = AtomicU64::new(0);
    static BEGUN: AtomicBool = AtomicBool::new(false);
    #[derive(Default)]
    struct Busy(Job<f32, ()>);
    impl Effect for Busy {
        type Params = Params;
        fn prepare(&mut self, _: &Params, s: &Setup) {
            let mut times = 0;
            self.0.start(s, -1.0, move |_| {
                times += 1;
                if times > 1 {
                    BEGUN.store(true, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_millis(5));
                    ENDED.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
        fn control(&mut self, p: &Params, cx: &Context) {
            self.0.ask(cx, p.level.target());
        }
        fn process(&mut self, _: &Params, _: &mut Block) {}
    }
    for _ in 0..10 {
        BEGUN.store(false, Ordering::Relaxed);
        let before = ENDED.load(Ordering::Relaxed);
        let mut rig = rig::<Busy>(&[]);
        rig.run(&Audio::noise(64));
        while !BEGUN.load(Ordering::Relaxed) {
            std::thread::yield_now();
        }
        drop(rig); // waits for the work that has begun
        assert!(ENDED.load(Ordering::Relaxed) > before);
    }
}
