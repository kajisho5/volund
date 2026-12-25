//! 窓の上の指とマウス：全部のマスの表と、全部の順番（src/view/hand.rs）

use super::gauge::readout;
use super::press::ACTIONS;
use super::rest::every_order;
use super::view::SAMPLE;
use crate::glue::{PageInfo, ParamInfo, PluginInfo};
use crate::view::gauge::{Gauge, Reads};
use crate::view::hand::{Do, Hand, Spot, Turn, next};
use crate::view::line::{Area, Point, at};
use crate::view::parts::Kind;
use crate::view::piece::{Key, Phase, Piece, Touch};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::{LIGHT, Sheet};
use std::cell::RefCell;

pub(super) const HANDS: [Hand; 4] = [Hand::Idle, Hand::Drag, Hand::Press, Hand::Pass];
pub(super) const TURNS: [Turn; 10] = [
    Turn::Down(Spot::Knob), Turn::Down(Spot::Twice), Turn::Down(Spot::Press), Turn::Down(Spot::Pass), Turn::Down(Spot::Empty),
    Turn::Move, Turn::Up, Turn::Lost, Turn::Wheel, Turn::Key,
];

#[test]
fn 指_表の約束() {
    for (hand, turn) in HANDS.iter().flat_map(|hand| TURNS.map(|turn| (*hand, turn))) {
        let (to, act) = next(hand, turn);
        let what = format!("{hand:?}、{turn:?} → {to:?}、{act:?}");
        assert!(!matches!(turn, Turn::Up | Turn::Lost) || to == Hand::Idle, "離したか、取り上げられたら、必ず何も押していない：{what}");
        assert_eq!(act == Do::Grab, hand != Hand::Drag && to == Hand::Drag, "つかんだら、必ず伝える：{what}");
        assert_eq!(act == Do::Free, hand == Hand::Drag && to != Hand::Drag && act != Do::Again, "離したら、必ず伝える：{what}");
        assert!(act != Do::Pull || (hand, to) == (Hand::Drag, Hand::Drag), "つかんでいるときだけ引ける：{what}");
        assert_eq!(act == Do::Again, hand != Hand::Idle && matches!(turn, Turn::Down(_)), "押している間に押したら、先に取り上げる：{what}");
        assert_eq!(act == Do::Pass, act != Do::Again && (to == Hand::Pass || hand == Hand::Pass) && !matches!(turn, Turn::Wheel | Turn::Key), "部品には、押したことも離したことも渡す：{what}");
        assert_eq!(act == Do::Decide, (hand, turn) == (Hand::Press, Turn::Up), "決まるのは、離したときだけ：{what}");
        assert!(hand == Hand::Idle || !matches!(turn, Turn::Wheel | Turn::Key) || (to, act) == (hand, Do::Nothing), "押している間は、ホイールもキーも効かない：{what}");
    }
}

thread_local!(static HEARD: RefCell<Vec<Phase>> = const { RefCell::new(Vec::new()) });
/// 触られたことを、書き留めるだけのメーター
struct Probe;
impl Piece for Probe {
    fn size(&self) -> (f32, f32) {
        (160.0, 90.0)
    }
    fn draw(&self, _: &mut Sheet) {}
    fn step(&mut self, _: f32) -> bool {
        false
    }
    fn touch(&mut self, touch: &Touch) {
        HEARD.with_borrow_mut(|heard| heard.push(touch.phase));
    }
}
static PROBE: Gauge = Gauge { name: "Probe", reads: Reads::Sound, area: (0.0, 160.0), make: |_| Box::new(Probe) };

/// 起こすこと。`Down` は、下の `Desk::spots` の何番目か
#[derive(Clone, Copy, PartialEq, Debug)]
enum Event {
    Down(usize),
    Again,
    Move,
    Away,
    Up,
    Lost,
    Wheel,
    Key(Key),
}
const NAMES: [&str; 7] = ["つまみ", "一覧", "入り切り", "ページ", "メーター", "ボタン", "空いた所"];
const EVENTS: [Event; 15] = [
    Event::Down(0), Event::Down(1), Event::Down(2), Event::Down(3), Event::Down(4), Event::Down(5), Event::Down(6),
    Event::Again, Event::Move, Event::Away, Event::Up, Event::Lost, Event::Wheel, Event::Key(Key::Up), Event::Key(Key::Enter),
];

struct Desk {
    screen: Screen,
    values: Vec<f64>,
    spots: [Point; 7],
    at: Point,
    from: Point,
    grabbed: Option<usize>, // ホストから見て、動かしている途中のつまみ
    pushed: bool,           // メーターから見て、押されている途中
}
impl Desk {
    fn new(info: &'static PluginInfo) -> Self {
        let values: Vec<f64> = info.params.iter().map(ParamInfo::default_host).collect();
        let screen = Screen::new(info, LIGHT, 1.0, &values);
        let middle = |area: Area| at((area.x0 + area.x1) * 0.5, (area.y0 + area.y1) * 0.5);
        let face = &screen.face;
        let first = |kind: Kind| face.parts.iter().find(|part| part.kind == kind && part.page == Some(0)).unwrap().area;
        let knob = first(Kind::Knob);
        let page = (0..500).flat_map(|y| (0..500).map(move |x| at(x as f32, y as f32))).find(|p| face.tab(*p) == Some(1)).unwrap();
        let page = at(page.x + 12.0, page.y + 12.0);
        let spots = [at(middle(knob).x, knob.y0 + 49.0), middle(first(Kind::List)), middle(first(Kind::Switch)), page, middle(face.meters[0].area), middle(face.buttons[0]), at(1.0, 1.0)];
        Desk { screen, values, spots, at: at(1.0, 1.0), from: at(1.0, 1.0), grabbed: None, pushed: false }
    }
    fn touch(&mut self, phase: Phase, p: Point, taps: u32) -> Vec<Act> {
        self.at = p;
        if phase == Phase::Down {
            self.from = p;
        }
        let mut acts = Vec::new();
        self.screen.touch(&Touch { phase, at: p, from: self.from, turn: at(0.0, 1.0), taps, fine: false }, &mut acts);
        acts
    }
    /// 1 つ起こして、ホストに伝わったことを返す。`safe` なら、押す前に、いつも先に取り上げる
    fn happen(&mut self, event: Event, safe: bool) -> Vec<Act> {
        let mut acts = Vec::new();
        if safe && matches!(event, Event::Down(_) | Event::Again) && self.screen.hand() != Hand::Idle {
            acts = self.touch(Phase::Leave, self.at, 1);
        }
        let near = at(self.at.x + 3.0, self.at.y - 7.0);
        acts.extend(match event {
            Event::Down(i) => self.touch(Phase::Down, self.spots[i], 1),
            Event::Again => self.touch(Phase::Down, self.spots[0], 2),
            Event::Move => self.touch(Phase::Move, near, 1),
            Event::Away => self.touch(Phase::Move, self.spots[6], 1),
            Event::Up => self.touch(Phase::Up, self.at, 1),
            Event::Lost => self.touch(Phase::Leave, self.at, 1),
            Event::Wheel => self.touch(Phase::Wheel, self.at, 1),
            Event::Key(key) => {
                let mut acts = Vec::new();
                self.screen.key(key, false, &mut acts);
                acts
            }
        });
        self.follow(&acts);
        self.screen.step(&self.values, 0.02);
        acts
    }
    /// ホストから見ても、メーターから見ても、押すと離すが、いつも 1 組であること
    fn follow(&mut self, acts: &[Act]) {
        for act in acts {
            match *act {
                Act::Grab(i) => assert_eq!(self.grabbed.replace(i), None, "離す前に、またつかんだ"),
                Act::Turn(i, x) => {
                    assert_eq!(self.grabbed, Some(i), "つかまずに動かした");
                    self.values[i] = x;
                }
                Act::Free(i) => assert_eq!(self.grabbed.take(), Some(i), "つかんでいないものを離した"),
                Act::Press(_) => unreachable!("押したことは、まとめて presses() で渡す"),
            }
        }
        for phase in HEARD.take() {
            // 押さずに上から離れたときも、Leave が来る
            assert!(phase == Phase::Leave || self.pushed == matches!(phase, Phase::Move | Phase::Up), "メーターに {phase:?}（押した途中：{}）", self.pushed);
            self.pushed = matches!(phase, Phase::Down | Phase::Move);
        }
    }
}

/// どの順番で触っても、つかみっぱなし・押しっぱなしにならない。離した知らせが届かずに次を押しても、
/// 先に取り上げられたときと同じになる
#[test]
fn 指_全部の順番で_押すと離すが_1_組() {
    let pages = &[PageInfo { name: "Main", params: &[6, 7, 9, 10] }, PageInfo { name: "Tone", params: &[8, 11] }];
    let info: &'static PluginInfo = Box::leak(Box::new(PluginInfo { pages, auto_pages: false, actions: ACTIONS, readouts: vec![readout(&PROBE, 0)].leak(), ..SAMPLE }));
    let (mut plain, mut safe) = (Desk::new(info), Desk::new(info));
    for (i, hand) in [Hand::Drag, Hand::Press, Hand::Press, Hand::Press, Hand::Pass, Hand::Pass, Hand::Idle].into_iter().enumerate() {
        let mut desk = Desk::new(info);
        desk.happen(Event::Down(i), false);
        assert_eq!(desk.screen.hand(), hand, "見本の、{} の場所", NAMES[i]);
    }
    HEARD.take();
    for (n, event) in every_order(&EVENTS, 4).into_iter().enumerate() {
        let before = plain.screen.hand();
        let acts = [plain.happen(event, false), safe.happen(event, true)];
        let hand = plain.screen.hand();
        let what = || format!("{n} 番目の {event:?}（{before:?} → {hand:?}）");
        assert_eq!(acts[0], acts[1], "先に取り上げたときと違う：{}", what());
        assert!(plain.values == safe.values && hand == safe.screen.hand(), "{}", what());
        assert_eq!(plain.grabbed.is_some(), hand == Hand::Drag, "ホストに伝えたことと、違う：{}", what());
        assert!(!plain.pushed || hand == Hand::Pass, "メーターが、押されたままになった：{}", what());
        assert_eq!(plain.screen.presses().collect::<Vec<_>>(), safe.screen.presses().collect::<Vec<_>>(), "{}", what());
        if before != Hand::Idle && matches!(event, Event::Wheel | Event::Key(_)) {
            assert!(acts[0].is_empty() && hand == before, "押している間に動いた：{}", what());
        }
    }
}
