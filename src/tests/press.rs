//! A press of a button in the window reaches the product (docs/spec.md 5.5)

use super::*;
use crate::effect::GRID;
use crate::glue::{ActionInfo, Reading};
use crate::params::Button;
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io, Place};
use crate::runtime::replay::{Plan, Replay, Use};
use crate::runtime::wire::{Watch, Wire};
use crate::view::beat;
use crate::view::button::Feel;

const LEARN: Button = Button::new(0, 0);
const CLEAR: Button = Button::new(1, 1);
pub(super) const ACTIONS: &[ActionInfo] = &[
    ActionInfo { id: "learn", name: "Learn", help: "", slot: 0, look: &beat::LAP, feel: Feel::Press },
    ActionInfo { id: "clear", name: "Clear", help: "", slot: 1, look: &beat::CUT, feel: Feel::Hold },
];
/// A product without the first 4 (Bypass, Mix, Output, Auto gain)
static LEAN: PluginInfo = PluginInfo { params: SHORT.params.split_at(4).1, ..SHORT };
pub(super) static SHORT: PluginInfo = PluginInfo { actions: ACTIONS, replay: true, ..info(false) };

/// Each press of Learn raises the volume by 0.1, and Clear brings it back to 0. Shows the number of cells since the press
#[derive(Default)]
pub(super) struct Louder {
    by: f32,
    since: f32,
}
impl Effect for Louder {
    type Params = Params;
    fn control(&mut self, _: &Params, cx: &Context) {
        if cx.pressed(&LEARN) {
            (self.by, self.since) = (self.by + 0.1, 0.0);
        }
        if cx.pressed(&CLEAR) {
            self.by = 0.0;
        }
        self.since += 1.0;
        cx.show(&LEARN, (self.since / 4.0).min(1.0));
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.put(i, b.both(i).map(|x| x * self.by));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

struct Deck {
    engine: Engine,
    wire: Arc<Wire>,
    at: usize,
}
impl Deck {
    fn new(info: &'static PluginInfo, usage: Use) -> Self {
        let mut engine = Engine::new(info, make::<Louder>());
        let wire = Wire::new(info).unwrap();
        engine.connect(Some(wire.clone()));
        engine.plan(Plan { usage, cost: 0.0, pace: 24, reels: 0, direct: true });
        engine.prepare(48000.0, 2, false, &info.params.iter().map(|p| p.default_host()).collect::<Vec<_>>()).unwrap();
        Deck { engine, wire, at: 0 }
    }
    /// Passes the same sound to left and right, and returns the left
    fn run(&mut self, input: &[f32]) -> Vec<f32> {
        let mut out = [vec![9.0; input.len()], vec![9.0; input.len()]];
        let to = out.each_mut().map(|x| x.as_mut_ptr());
        let from = [input.as_ptr(); 2];
        // SAFETY: all have the same length and do not move until this function ends
        let io = unsafe { Io::new(&from, &[], &to) };
        let transport = Transport { playing: true, tempo: 120.0, beat: self.at as f64 / 24000.0, ..Transport::default() };
        let watching = NoMemory::new(); // no memory is allocated on a press either
        self.engine.place(&Place { transport, sample: Some(self.at as i64), has_bar: false });
        self.engine.begin_block(input.len());
        assert_eq!(self.engine.run(&io, 0, input.len()), input.len());
        drop(watching);
        self.at += input.len();
        out[0].clone()
    }
}

fn near(got: &[f32], want: f32) -> bool {
    got.iter().all(|x| (x - want).abs() < 1.0e-6)
}

/// Arrives only once, at the start of the cell after the press. Neither the block length nor a window looking on makes a difference
#[test]
fn press_arrives_only_once_in_the_next_cell() {
    for info in [&SHORT, &LEAN] {
        for (block, watched) in [(1, false), (7, true), (32, false), (100, true), (512, false), (512, true)] {
            let mut deck = Deck::new(info, Use::Never);
            let _watch = watched.then(|| Watch::new(&deck.wire));
            assert!(near(&deck.run(&[1.0; 48]), 0.0));
            deck.engine.press(0);
            let out: Vec<f32> = [1.0; 1024].chunks(block).flat_map(|x| deck.run(x)).collect();
            assert!(near(&out[..16], 0.0) && near(&out[16..], 0.1), "{block}");
        }
    }
}

/// Presses one after another all arrive, one per cell. Another button arrives in the same cell
#[test]
fn press_after_press_all_arrive() {
    let mut deck = Deck::new(&LEAN, Use::Never);
    deck.run(&[1.0; GRID]);
    (0..3).for_each(|_| deck.engine.press(0));
    let out = deck.run(&[1.0; GRID * 5]);
    let heads: Vec<f32> = out.iter().step_by(GRID).map(|x| (x * 10.0).round()).collect();
    assert_eq!(heads, [1.0, 2.0, 3.0, 3.0, 3.0]);
    deck.engine.press(1);
    deck.engine.press(0);
    assert!(near(&deck.run(&[1.0; GRID]), 0.0), "Clear is seen after Learn");
}

/// Presses made during a rest arrive when sound comes back. Until then, the product is not called
#[test]
fn press_during_a_rest_arrives_when_sound_comes() {
    for (info, before) in [(&SHORT, 0), (&LEAN, 0), (&LEAN, 11)] {
        let mut deck = Deck::new(info, Use::Never);
        deck.run(&[0.0; 4096]);
        assert!(deck.engine.is_resting());
        deck.engine.press(0);
        assert_eq!(deck.engine.waiting(), 1);
        deck.run(&[0.0; 4096]);
        assert!(deck.engine.is_resting() && deck.engine.waiting() == 1);
        deck.run(&vec![0.0; before]);
        assert!(near(&deck.run(&[1.0; 640]), 0.1), "{before}");
        assert_eq!(deck.engine.waiting(), 0);
    }
}

/// Presses made before the sound starts, or while it starts again, are not lost either
#[test]
fn press_is_still_there_after_starting_again() {
    let mut deck = Deck::new(&LEAN, Use::Never);
    deck.engine.press(0);
    deck.engine.reset();
    deck.engine.prepare(96000.0, 2, false, &LEAN.params.iter().map(|p| p.default_host()).collect::<Vec<_>>()).unwrap();
    deck.at = 0;
    assert!(near(&deck.run(&[1.0; 640]), 0.1));
}

/// A press while remembered sound is being returned arrives once it is back to computing. After that, remembered sound is no longer used
#[test]
fn press_arrives_even_while_remembered_sound_is_returned() {
    let sound = Audio::noise(48000).0[0].clone();
    let mut deck = Deck::new(&SHORT, Use::Always);
    let play = |deck: &mut Deck, press: Option<usize>| -> Vec<f32> {
        deck.at = 0;
        let mut out = Vec::new();
        for (i, x) in sound.chunks(128).enumerate() {
            if press == Some(i) {
                deck.engine.press(0);
            }
            out.extend(deck.run(x));
        }
        out
    };
    deck.engine.press(0);
    play(&mut deck, None);
    // An instance that has ever been pressed always computes
    assert_eq!(deck.engine.replay().map_or(0, Replay::spared), 0);
    let mut deck = Deck::new(&SHORT, Use::Always);
    play(&mut deck, None);
    play(&mut deck, None);
    let spared = deck.engine.replay().map_or(0, Replay::spared);
    assert!(spared > 700, "remembered sound is not used: {spared}");
    let out = play(&mut deck, Some(100));
    let after = deck.engine.replay().map_or(0, Replay::spared);
    let first = out.iter().position(|x| *x != 0.0).unwrap();
    assert!((12800..12800 + 960).contains(&first), "does not arrive within 20 milliseconds: {first}");
    assert!(first % GRID == 0 && out[first..].iter().zip(&sound[first..]).all(|(y, x)| (y - x * 0.1).abs() < 1.0e-6));
    assert_eq!(deck.engine.waiting(), 0);
    play(&mut deck, None);
    assert!(deck.engine.replay().map_or(0, Replay::spared) == after, "remembered sound is still used after the press");
}

/// The progress the product shows reaches the window. During a rest it is 0
#[test]
fn press_progress_reaches_the_window() {
    let mut deck = Deck::new(&LEAN, Use::Never);
    let mut watch = Watch::new(&deck.wire);
    deck.engine.press(0);
    deck.run(&[1.0; GRID * 5]);
    assert!(matches!(deck.wire.reading(0), Reading::Drop { slot: 0, .. }));
    assert_eq!(watch.read(0.01).shown, [vec![0.25, 0.5, 0.75, 1.0, 1.0], vec![0.0; 5]]);
    deck.run(&[0.0; 4096]);
    assert_eq!(watch.read(0.01).shown[0].last(), Some(&0.0));
}
