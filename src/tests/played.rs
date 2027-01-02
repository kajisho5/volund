//! The keys pressed in the window on their way to the sound, the way back, and A and B (docs/spec.md 11.2)

use super::notes::SYNTH;
use super::notes::feet::{Scribe, Told, told, wipe};
use super::place::{leak, placed, put};
use super::sounds::Home;
use super::window::{Clap, Peer, Server};
use super::*;
use crate::glue::{OwnInfo, What};
use crate::runtime::core::make;
use crate::runtime::fingers::{Fingers, Followed, next};
use crate::runtime::keys::Message;
use crate::runtime::instance::Stage;
use crate::runtime::wire::Watch;
use crate::view::curve::{compare, keyboard};
use crate::view::own::Knob;
use crate::view::piece::Piece;
use std::sync::LazyLock;

fn what(name: &'static str) -> What {
    let make: fn(&[Knob]) -> Box<dyn Piece> = if name == "volund.keyboard" { |_| keyboard(182.0) } else { |_| compare() };
    What::Own(OwnInfo { name, make, params: &[], readout: None })
}
/// An instrument with a keyboard in its window
pub(super) fn with_keys() -> &'static PluginInfo {
    static INFO: LazyLock<&'static PluginInfo> = LazyLock::new(|| placed(&SYNTH, vec![put(what("volund.keyboard"), 0.0, 0.0)]));
    *INFO
}

struct Stand {
    it: Instance,
    stage: Stage,
}
impl Stand {
    fn new() -> Self {
        let (it, stage) = Instance::new(Product { info: with_keys(), create: make::<Scribe<false>> });
        wipe();
        Stand { it, stage }
    }
    fn start(&mut self) {
        assert!(self.it.activate(&mut self.stage, 48000.0));
        wipe();
    }
    fn block(&mut self, notes: &[Message]) -> Vec<Told> {
        let mut out = [0.0_f32; 64];
        let to = [out.as_mut_ptr(); 2];
        self.stage.begin(&self.it, 64);
        notes.iter().for_each(|note| self.stage.note(*note));
        // SAFETY: both have the same length and do not move until this function is over
        let io = unsafe { crate::runtime::engine::Io::new(&[], &[], &to) };
        assert_eq!(self.stage.run(&io, 0, 64), 64);
        self.stage.end(&self.it);
        told().into_iter().map(|told| told.1).collect()
    }
}

/// Every order of pressing, releasing and a block passing, up to 9 of them. The sound always goes on and off in turn, ends up where the finger is,
/// and hears a key that was touched between two blocks
#[test]
fn played_every_order() {
    const LONG: usize = 9;
    for order in 0..3_usize.pow(LONG as u32) {
        let (fingers, mut followed) = (Fingers::new(), Followed::new());
        let (mut down, mut sounds, mut touched, mut left) = (false, false, false, false);
        let mut block = |down: bool, touched: &mut bool, left: &mut bool| {
            let before = sounds;
            let mut count = 0;
            *left = fingers.follow(&mut followed, |message| {
                let on = match message {
                    Message::On { channel: 0, key: 60, force, .. } => {
                        assert!((force - 0.6).abs() < 0.01);
                        true
                    }
                    Message::Off { channel: Some(0), key: Some(60), .. } => false,
                    _ => panic!("{message:?}"),
                };
                assert_ne!(on, sounds, "{order}: twice the same");
                (sounds, count) = (on, count + 1);
            });
            assert!(count <= 1, "{order}: two in one block, and the first one is not heard");
            assert!(!*touched || count == 1 || before, "{order}: a key that was touched is not heard");
            assert_eq!(*left, sounds != down, "{order}");
            *touched = false;
        };
        for i in 0..LONG {
            match order / 3_usize.pow(i as u32) % 3 {
                0 => {
                    fingers.play(60, Some(0.6));
                    (touched, down) = (touched || !down, true);
                }
                1 => {
                    fingers.play(60, None);
                    down = false;
                }
                _ => block(down, &mut touched, &mut left),
            }
        }
        block(down, &mut touched, &mut left);
        block(down, &mut touched, &mut left);
        assert!(!left, "{order}: it never catches up");
    }
}

/// The count starts over after 24 bits. Nothing happens there
#[test]
fn played_after_very_many_presses() {
    const LAST: u32 = (1 << 24) - 1;
    assert_eq!(next(LAST, LAST), (LAST, None, false));
    assert_eq!(next(LAST, 0), (0, Some(false), false));
    assert_eq!(next(LAST - 1, 0), (LAST, Some(true), true));
    assert_eq!(next(LAST - 1, 1), (1, Some(true), false));
}

/// Through the whole core: also out of rest, and over a restart
#[test]
fn played_reaches_the_sound() {
    let mut stand = Stand::new();
    stand.it.finger(62, Some(1.0)); // while there is no sound: not made up for
    stand.it.finger(62, None);
    stand.it.finger(64, Some(1.0)); // but this one is still down when the sound starts
    stand.start();
    assert_eq!(stand.block(&[]), [Told::On(0, 64)]);
    stand.it.finger(64, None);
    assert_eq!(stand.block(&[]), [Told::Off(0, 64)]);
    (0..200).for_each(|_| assert_eq!(stand.block(&[]), []));
    assert!(stand.stage.is_resting());
    stand.it.finger(60, Some(0.5));
    stand.it.finger(60, None);
    assert_eq!(stand.block(&[]), [Told::On(0, 60)]);
    assert_eq!(stand.block(&[]), [Told::Off(0, 60)]);
    assert_eq!(stand.block(&[]), []);
    // held over a restart
    stand.it.finger(65, Some(0.5));
    assert_eq!(stand.block(&[]), [Told::On(0, 65)]);
    stand.it.deactivate(&mut stand.stage);
    stand.start();
    assert_eq!(stand.block(&[]), [Told::On(0, 65)]);
    stand.it.finger(65, None);
    assert_eq!(stand.block(&[]), [Told::Off(0, 65)]);
    // a product without a keyboard in its window takes none
    let (it, _) = Instance::new(Product { info: &SYNTH, create: make::<Scribe<false>> });
    it.finger(60, Some(1.0));
}

/// Without any sound in between, a key would go down and up at the same moment. So it waits for a block with sound in it
#[test]
fn played_while_the_host_only_looks() {
    let mut stand = Stand::new();
    stand.start();
    stand.it.finger(60, Some(0.5));
    stand.stage.follow(&stand.it, false); // what CLAP does in flush()
    stand.it.finger(60, None);
    stand.stage.follow(&stand.it, false);
    stand.stage.begin(&stand.it, 0);
    stand.stage.end(&stand.it);
    assert_eq!(stand.block(&[]), [Told::On(0, 60)]);
    assert_eq!(stand.block(&[]), [Told::Off(0, 60)]);
}

/// The host clears the sound. A key that is still down sounds again, and one that was released does not
#[test]
fn played_over_a_reset() {
    for (before, after, want) in [(true, true, vec![Told::On(0, 60)]), (true, false, vec![]), (false, true, vec![Told::On(0, 60)])] {
        let mut stand = Stand::new();
        stand.start();
        if before {
            stand.it.finger(60, Some(0.5));
            stand.block(&[]);
        }
        stand.it.finger(60, after.then_some(0.5));
        stand.stage.reset(&stand.it);
        wipe();
        assert_eq!(stand.block(&[]), want, "{before} {after}");
        assert_eq!(stand.block(&[]), []);
        stand.it.finger(60, None);
        assert_eq!(stand.block(&[]), if after { vec![Told::Off(0, 60)] } else { vec![] });
    }
}

/// The same key from the host is one key, as with two keyboards on one channel: whoever lets go first ends it, and nothing hangs
#[test]
fn played_together_with_the_host() {
    let mut stand = Stand::new();
    stand.start();
    let (on, off) = (Message::On { channel: 0, key: 60, force: 1.0, id: -1 }, Message::Off { channel: Some(0), key: Some(60), force: 0.5 });
    assert_eq!(stand.block(&[on]), [Told::On(0, 60)]);
    stand.it.finger(60, Some(0.5));
    assert_eq!(stand.block(&[]), [Told::Off(0, 60), Told::On(0, 60)]);
    stand.it.finger(60, None);
    assert_eq!(stand.block(&[]), [Told::Off(0, 60)]);
    assert_eq!(stand.block(&[off]), []);
}

/// The window sees which keys are held, wherever they come from, and that they are let go
#[test]
fn played_keys_light_up_in_the_window() {
    let mut stand = Stand::new();
    stand.start();
    let on = |channel, key| Message::On { channel, key, force: 1.0, id: -1 };
    stand.block(&[on(0, 36)]);
    let lit = |watch: &mut Watch| {
        let lit = watch.read(0.02).lit;
        (0..128).filter(|key| lit[key / 32] >> (key % 32) & 1 == 1).collect::<Vec<_>>()
    };
    let mut watch = stand.it.watch().unwrap();
    stand.block(&[]);
    assert_eq!(lit(&mut watch), [36], "it was held before the window was opened");
    stand.it.finger(60, Some(1.0));
    stand.block(&[on(3, 127)]);
    assert_eq!(lit(&mut watch), [36, 60, 127]);
    stand.it.finger(60, None);
    stand.block(&[Message::Off { channel: Some(0), key: Some(36), force: 0.5 }]);
    assert_eq!(lit(&mut watch), [127]);
    stand.it.deactivate(&mut stand.stage);
    assert_eq!(lit(&mut watch), [], "there is no sound any more");
    stand.start();
    stand.block(&[on(0, 40)]);
    assert_eq!(lit(&mut watch), [40]);
    // let go while the window is closed, and then the host stops asking for sound
    drop(watch);
    stand.block(&[Message::Off { channel: Some(0), key: Some(40), force: 0.5 }]);
    assert_eq!(lit(&mut stand.it.watch().unwrap()), []);
}

/// A real window in a real host: a click plays, B starts as A, each keeps its own knobs, and closing the window does not lose the other one
#[test]
fn played_in_a_window() {
    let _server = Server::start();
    let _home = Home::new();
    let info = leak(PluginInfo { ui: crate::glue::UiInfo { size: Some((400, 300)), ..with_keys().ui }, ..*with_keys() });
    let info = placed(info, vec![put(what("volund.keyboard"), 0.0, 0.0), put(what("volund.compare"), 0.0, 200.0)]);
    let mut peer = Peer::new();
    let mut rig = Rig::new(Product { info, create: make::<Scribe<false>> }, &[], 48000.0, 0);
    let level = info.params.iter().position(|p| p.n == LEVEL).unwrap();
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let click = |peer: &mut Peer, clap: &Clap, window: usize, x: f32, y: f32| {
        #[cfg(target_os = "linux")]
        peer.brush(window);
        peer.press(window, x, y);
        peer.release(window, x, y);
        clap.wait(60);
    };
    wipe();
    assert_eq!(clap.rig.desk().wakes.load(Ordering::Relaxed), 0);
    click(&mut peer, &clap, window, 13.0, 80.0);
    assert!(clap.rig.desk().wakes.load(Ordering::Relaxed) > 0, "a host that put it to sleep has to be told");
    clap.rig.run(&Audio::new(256));
    assert_eq!(told().into_iter().map(|told| told.1).collect::<Vec<_>>(), [Told::On(0, 48), Told::Off(0, 48)]);

    let (a, b, copy) = (20.0, 66.0, 130.0);
    let set = |clap: &Clap, to: f64| {
        clap.rig.it().turn(level, to);
        clap.wait(40);
    };
    let first = clap.rig.value(LEVEL);
    click(&mut peer, &clap, window, b, 216.0);
    assert_eq!(clap.rig.value(LEVEL), first, "B begins as A");
    set(&clap, 0.75);
    click(&mut peer, &clap, window, a, 216.0);
    assert_eq!(clap.rig.value(LEVEL), first);
    click(&mut peer, &clap, window, b, 216.0);
    assert_eq!(clap.rig.value(LEVEL), 0.75);
    clap.close();
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    click(&mut peer, &clap, window, a, 216.0);
    assert_eq!(clap.rig.value(LEVEL), first, "it was B when the window was closed");
    set(&clap, 0.25);
    click(&mut peer, &clap, window, copy, 216.0);
    set(&clap, 0.5);
    click(&mut peer, &clap, window, b, 216.0);
    assert_eq!(clap.rig.value(LEVEL), 0.25, "A was copied to B before it was moved");
    clap.close();
}
