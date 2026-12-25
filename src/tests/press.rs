//! 窓のボタンを押したことが、製品に届く（docs/spec.md 5.5）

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
/// 初めの 4 つ（Bypass・Mix・Output・Auto gain）のない製品
static LEAN: PluginInfo = PluginInfo { params: SHORT.params.split_at(4).1, ..SHORT };
pub(super) static SHORT: PluginInfo = PluginInfo { actions: ACTIONS, replay: true, ..info(false) };

/// Learn を押すごとに音量が 0.1 上がり、Clear で 0 に戻る。押してからの格子の数を見せる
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
    /// 左右に同じ音を入れて、左の音を返す
    fn run(&mut self, input: &[f32]) -> Vec<f32> {
        let mut out = [vec![9.0; input.len()], vec![9.0; input.len()]];
        let to = out.each_mut().map(|x| x.as_mut_ptr());
        let from = [input.as_ptr(); 2];
        // SAFETY: どれも同じ長さで、この関数が終わるまで動かない
        let io = unsafe { Io::new(&from, &[], &to) };
        let transport = Transport { playing: true, tempo: 120.0, beat: self.at as f64 / 24000.0, ..Transport::default() };
        let watching = NoMemory::new(); // 押しても、メモリを確保しない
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

/// 押した次の格子の頭で、1 回だけ届く。ブロックの長さにも、窓が見ているかにもよらない
#[test]
fn 押す_次の格子で_1_回だけ届く() {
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

/// 続けて押した分は、1 格子に 1 回ずつ、全部届く。別のボタンは、同じ格子で届く
#[test]
fn 押す_続けて押した分も_全部届く() {
    let mut deck = Deck::new(&LEAN, Use::Never);
    deck.run(&[1.0; GRID]);
    (0..3).for_each(|_| deck.engine.press(0));
    let out = deck.run(&[1.0; GRID * 5]);
    let heads: Vec<f32> = out.iter().step_by(GRID).map(|x| (x * 10.0).round()).collect();
    assert_eq!(heads, [1.0, 2.0, 3.0, 3.0, 3.0]);
    deck.engine.press(1);
    deck.engine.press(0);
    assert!(near(&deck.run(&[1.0; GRID]), 0.0), "Learn のあとに Clear が見える");
}

/// 休んでいる間に押した分は、音が戻ったときに届く。それまで、製品は呼ばれない
#[test]
fn 押す_休んでいる間に押すと_音が来たときに届く() {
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

/// 音を始める前や、始め直す間に押した分も、なくならない
#[test]
fn 押す_始め直しても_残っている() {
    let mut deck = Deck::new(&LEAN, Use::Never);
    deck.engine.press(0);
    deck.engine.reset();
    deck.engine.prepare(96000.0, 2, false, &LEAN.params.iter().map(|p| p.default_host()).collect::<Vec<_>>()).unwrap();
    deck.at = 0;
    assert!(near(&deck.run(&[1.0; 640]), 0.1));
}

/// 覚えた音を返している途中で押したら、計算に戻ってから届く。そのあとは、もう覚えた音を使わない
#[test]
fn 押す_覚えた音を返している途中でも_届く() {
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
    // 押したことのある 1 個は、いつも計算する
    assert_eq!(deck.engine.replay().map_or(0, Replay::spared), 0);
    let mut deck = Deck::new(&SHORT, Use::Always);
    play(&mut deck, None);
    play(&mut deck, None);
    let spared = deck.engine.replay().map_or(0, Replay::spared);
    assert!(spared > 700, "覚えた音を使っていない：{spared}");
    let out = play(&mut deck, Some(100));
    let after = deck.engine.replay().map_or(0, Replay::spared);
    let first = out.iter().position(|x| *x != 0.0).unwrap();
    assert!((12800..12800 + 960).contains(&first), "20 ミリ秒までに届かない：{first}");
    assert!(first % GRID == 0 && out[first..].iter().zip(&sound[first..]).all(|(y, x)| (y - x * 0.1).abs() < 1.0e-6));
    assert_eq!(deck.engine.waiting(), 0);
    play(&mut deck, None);
    assert!(deck.engine.replay().map_or(0, Replay::spared) == after, "押したあとも、覚えた音を使っている");
}

/// 製品が見せた進み具合が、窓に届く。休みの間は 0
#[test]
fn 押す_進み具合が窓に届く() {
    let mut deck = Deck::new(&LEAN, Use::Never);
    let mut watch = Watch::new(&deck.wire);
    deck.engine.press(0);
    deck.run(&[1.0; GRID * 5]);
    assert!(matches!(deck.wire.reading(0), Reading::Drop { slot: 0, .. }));
    assert_eq!(watch.read(0.01).shown, [vec![0.25, 0.5, 0.75, 1.0, 1.0], vec![0.0; 5]]);
    deck.run(&[0.0; 4096]);
    assert_eq!(watch.read(0.01).shown[0].last(), Some(&0.0));
}
