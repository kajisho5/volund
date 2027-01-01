//! The hand and the mouse on the window: the table with all its cells, and all the orders (src/view/hand.rs)

use super::gauge::readout;
use super::place::{leak, own, pad, put, written};
use super::press::ACTIONS;
use super::rest::every_order;
use super::view::SAMPLE;
use crate::glue::{PageInfo, ParamInfo, PluginInfo, UiInfo};
use crate::view::gauge::{Gauge, Reads};
use crate::view::hand::{Do, Hand, Spot, Turn, next};
use crate::view::line::{Area, Point, at};
use crate::view::parts::{Face, Kind};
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
fn hand_promises_of_the_table() {
    for (hand, turn) in HANDS.iter().flat_map(|hand| TURNS.map(|turn| (*hand, turn))) {
        let (to, act) = next(hand, turn);
        let what = format!("{hand:?}, {turn:?} → {to:?}, {act:?}");
        assert!(!matches!(turn, Turn::Up | Turn::Lost) || to == Hand::Idle, "once it lets go or the press is taken away, nothing is ever pressed: {what}");
        assert_eq!(act == Do::Grab, hand != Hand::Drag && to == Hand::Drag, "a grab is always told: {what}");
        assert_eq!(act == Do::Free, hand == Hand::Drag && to != Hand::Drag && act != Do::Again, "letting go is always told: {what}");
        assert!(act != Do::Pull || (hand, to) == (Hand::Drag, Hand::Drag), "it can be dragged only while it is grabbed: {what}");
        assert_eq!(act == Do::Again, hand != Hand::Idle && matches!(turn, Turn::Down(_)), "a press during a press first takes the old one away: {what}");
        assert_eq!(act == Do::Pass, act != Do::Again && (to == Hand::Pass || hand == Hand::Pass) && !matches!(turn, Turn::Wheel | Turn::Key), "the part is given the press and the release alike: {what}");
        assert_eq!(act == Do::Decide, (hand, turn) == (Hand::Press, Turn::Up), "it is decided only on letting go: {what}");
        assert!(hand == Hand::Idle || !matches!(turn, Turn::Wheel | Turn::Key) || (to, act) == (hand, Do::Nothing), "during a press, neither the wheel nor the keys work: {what}");
    }
}

thread_local!(static HEARD: RefCell<Vec<Phase>> = const { RefCell::new(Vec::new()) });
/// A meter that only writes down how it was touched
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

/// What is made to happen. `Down` holds the number of a place in `Desk::spots` below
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
const NAMES: [&str; 8] = ["knob", "list", "switch", "page", "meter", "button", "empty place", "part of the product"];
const EVENTS: [Event; 16] = [
    Event::Down(0), Event::Down(1), Event::Down(2), Event::Down(3), Event::Down(4), Event::Down(5), Event::Down(6), Event::Down(7),
    Event::Again, Event::Move, Event::Away, Event::Up, Event::Lost, Event::Wheel, Event::Key(Key::Up), Event::Key(Key::Enter),
];

struct Desk {
    screen: Screen,
    values: Vec<f64>,
    spots: [Point; 8],
    at: Point,
    from: Point,
    grabbed: Vec<usize>, // the knobs being moved, as seen by the host
    pushed: bool,           // in the middle of a press, as seen by the meter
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
        let spots = [at(middle(knob).x, knob.y0 + 49.0), middle(first(Kind::List)), middle(first(Kind::Switch)), page, middle(face.meters[0].area), middle(face.buttons[0].area), at(1.0, 1.0), middle(face.meters[1].area)];
        Desk { screen, values, spots, at: at(1.0, 1.0), from: at(1.0, 1.0), grabbed: Vec::new(), pushed: false }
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
    /// Makes one thing happen and returns what reached the host. With `safe`, it always takes the old press away before a new one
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
    /// Seen by the host and by the meter alike, a press and a release always come as a pair
    fn follow(&mut self, acts: &[Act]) {
        for act in acts {
            match *act {
                Act::Grab(i) => {
                    assert!(!self.grabbed.contains(&i), "grabbed again before letting go");
                    self.grabbed.push(i);
                }
                Act::Turn(i, x) => {
                    assert!(self.grabbed.contains(&i), "moved without a grab");
                    self.values[i] = x;
                }
                Act::Free(i) => {
                    assert!(self.grabbed.contains(&i), "let go of something that was not grabbed");
                    self.grabbed.retain(|k| *k != i);
                }
                Act::Press(_) => unreachable!("presses are handed over together by presses()"),
                Act::Play(..) => unreachable!("the sample has no keyboard"),
                Act::Fill => unreachable!("only the window hands over sounds"),
            }
        }
        for phase in HEARD.take() {
            // Leave also comes when the mouse moves off the meter without a press
            assert!(phase == Phase::Leave || self.pushed == matches!(phase, Phase::Move | Phase::Up), "the meter got {phase:?} (in the middle of a press: {})", self.pushed);
            self.pushed = matches!(phase, Phase::Down | Phase::Move);
        }
    }
}

/// Whatever the order of touches, nothing stays grabbed or pressed. Even if a release never arrives and the next press comes,
/// the result is the same as when the old press was taken away first
#[test]
fn hand_in_every_order_press_and_release_are_a_pair() {
    let pages = &[PageInfo { name: "Main", params: &[6, 7, 9, 10] }, PageInfo { name: "Tone", params: &[8, 11] }];
    let info = leak(PluginInfo { pages, auto_pages: false, actions: ACTIONS, readouts: vec![readout(&PROBE, 0)].leak(), ..SAMPLE });
    // The standard window, with a part of the product below it
    let face = Face::new(info);
    let places = [written(&face), vec![put(own(pad, &[6, 7]), 28.0, face.height)]].concat();
    let info = leak(PluginInfo { ui: UiInfo { places: places.leak(), ..info.ui }, ..*info });
    let (mut plain, mut safe) = (Desk::new(info), Desk::new(info));
    for (i, hand) in [Hand::Drag, Hand::Press, Hand::Press, Hand::Press, Hand::Pass, Hand::Pass, Hand::Idle, Hand::Pass].into_iter().enumerate() {
        let mut desk = Desk::new(info);
        desk.happen(Event::Down(i), false);
        assert_eq!(desk.screen.hand(), hand, "the place of the {} in the sample", NAMES[i]);
    }
    HEARD.take();
    for (n, event) in every_order(&EVENTS, 4).into_iter().enumerate() {
        let before = plain.screen.hand();
        let acts = [plain.happen(event, false), safe.happen(event, true)];
        let hand = plain.screen.hand();
        let what = || format!("number {n}, {event:?} ({before:?} → {hand:?})");
        assert_eq!(acts[0], acts[1], "differs from taking the old press away first: {}", what());
        assert!(plain.values == safe.values && hand == safe.screen.hand(), "{}", what());
        assert!(!plain.grabbed.is_empty() == (hand == Hand::Drag) || hand == Hand::Pass, "differs from what the host was told: {}", what());
        assert!(plain.grabbed == safe.grabbed, "{}", what());
        assert!(!plain.pushed || hand == Hand::Pass, "the meter was left pressed: {}", what());
        assert_eq!(plain.screen.presses().collect::<Vec<_>>(), safe.screen.presses().collect::<Vec<_>>(), "{}", what());
        if before != Hand::Idle && matches!(event, Event::Wheel | Event::Key(_)) {
            assert!(acts[0].is_empty() && hand == before, "it moved during a press: {}", what());
        }
    }
}
