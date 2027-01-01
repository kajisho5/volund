//! Parts put where `[[place]]` says, and parts that come from the code of a product (docs/spec.md 11.2)

use super::button::NAMES as LONG;
use super::gauge::readout;
use super::press::ACTIONS;
use super::view::{SAMPLE, defaults, with_look};
use super::{BYPASS, INFO, MIX};
use crate::glue::{OwnInfo, PageInfo, PlaceInfo, PluginInfo, UiInfo, What};
use crate::runtime::inspect::{KINDS, Place};
use crate::view::beat;
use crate::view::gauge::ALL;
use crate::view::line::{Area, Point, at};
use crate::view::look;
use crate::view::motion::Spring;
use crate::view::parts::{Face, Shows};
use crate::view::own::Knob;
use crate::view::piece::{Key, Phase, Piece, Sound, Touch};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::{DARK, INK, LIGHT, Sheet, Theme};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};

const FRAME: f32 = 1.0 / 60.0;
const DRIVE: usize = 3; // the places in SAMPLE.params
const TONE: usize = 4;
const SHAPE: usize = 5;
const PHASE: usize = 8;

pub(super) fn leak(info: PluginInfo) -> &'static PluginInfo {
    Box::leak(Box::new(info))
}
pub(super) fn placed(info: &'static PluginInfo, places: Vec<PlaceInfo>) -> &'static PluginInfo {
    leak(PluginInfo { ui: UiInfo { places: places.leak(), ..info.ui }, ..*info })
}
pub(super) fn put(what: What, x: f32, y: f32) -> PlaceInfo {
    PlaceInfo { what, at: (x, y), scale: 1.0, width: None, page: None }
}
/// What `volund look --places` writes: everything in the window, just where it is now
pub(super) fn written(face: &Face) -> Vec<PlaceInfo> {
    let info = face.info();
    let place = |place: Place| {
        let width = Some(place.width / place.scale);
        let (what, width) = match KINDS[place.kind as usize] {
            "v-knob" | "v-switch" => (What::Param(place.param), None),
            "v-select" => (What::Param(place.param), width),
            "v-meter" => (What::Readout(place.param as usize), width.filter(|_| info.readouts[place.param as usize].look.is_broad())),
            "v-button" => (What::Action(place.param as usize), width),
            "v-title" => (What::Title, width),
            "v-sounds" => (What::Sounds, width),
            "v-pages" => (What::Pages, width),
            other => panic!("{other} is not a part of the standard window"),
        };
        PlaceInfo { what, at: (place.x, place.y), scale: place.scale, width, page: usize::try_from(place.page).ok() }
    };
    (0..).map_while(|i| face.place(i)).map(place).collect()
}

pub(super) struct Desk {
    pub screen: Screen,
    pub values: Vec<f64>,
    from: Point,
    pub taps: u32,
    pub turn: f32,
    pub acts: Vec<Act>,
}
impl Desk {
    pub fn new(info: &'static PluginInfo) -> Self {
        Desk::at(info, LIGHT, 1.0)
    }
    pub fn at(info: &'static PluginInfo, theme: Theme, zoom: f32) -> Self {
        let values = defaults(info);
        Desk { screen: Screen::new(info, theme, zoom, &values), values, from: at(0.0, 0.0), taps: 1, turn: 1.0, acts: Vec::new() }
    }
    pub fn picture(&mut self) -> Vec<u32> {
        let mut to = vec![0xff00ff; self.screen.width * self.screen.height];
        self.screen.canvas.spoil_all();
        self.screen.paint_into(&mut to);
        to
    }
    /// Does one thing and hands back what reached the host. The host follows
    pub fn touch(&mut self, phase: Phase, x: f32, y: f32) -> Vec<Act> {
        let p = at(x, y);
        if phase == Phase::Down {
            self.from = p;
        }
        let mut acts = Vec::new();
        self.screen.touch(&Touch { phase, at: p, from: self.from, turn: at(0.0, self.turn), taps: self.taps, fine: false }, &mut acts);
        self.follow(acts)
    }
    pub fn key(&mut self, key: Key, fine: bool) -> (bool, Vec<Act>) {
        let mut acts = Vec::new();
        let used = self.screen.key(key, fine, &mut acts);
        (used, self.follow(acts))
    }
    pub fn follow(&mut self, acts: Vec<Act>) -> Vec<Act> {
        for act in &acts {
            if let Act::Turn(param, to) = act {
                self.values[*param] = *to;
            }
        }
        self.screen.step(&self.values, FRAME);
        self.acts.extend(acts.iter().copied());
        acts
    }
    pub fn rest(&mut self) {
        assert!((0..600).any(|_| !self.screen.step(&self.values, FRAME)), "it does not stop");
    }
    /// Every knob that was grabbed was let go, and none moved without being grabbed
    pub fn pairs(&self) {
        let mut grabbed = Vec::new();
        for act in &self.acts {
            match act {
                Act::Grab(i) => {
                    assert!(!grabbed.contains(i), "grabbed twice: {:?}", self.acts);
                    grabbed.push(*i);
                }
                Act::Turn(i, _) => assert!(grabbed.contains(i), "moved without a grab: {:?}", self.acts),
                Act::Free(i) => assert_eq!(grabbed.iter().position(|x| x == i).map(|i| grabbed.remove(i)), Some(*i), "{:?}", self.acts),
                Act::Press(_) | Act::Play(..) => {}
                Act::Fill => unreachable!("only the window hands over sounds"),
            }
        }
        assert!(grabbed.is_empty(), "still grabbed: {:?}", self.acts);
    }
}

/// Written out as `[[place]]` and read back, the window has not changed by one pixel. So anyone can begin from the standard window
#[test]
fn place_the_standard_window_written_out_is_the_same_window() {
    let pages = &[PageInfo { name: "Main", params: &[6, 7, 9, 10] }, PageInfo { name: "Tone", params: &[8, 11, MIX] }];
    let meters: Vec<_> = ["reduction", "spectrum", "level", "scope"].iter().filter_map(|name| ALL.iter().find(|gauge| gauge.name.to_lowercase().contains(name))).copied().collect();
    assert!(!meters.is_empty());
    let meters: Vec<_> = meters.iter().chain(ALL.iter().step_by(23)).take(8).enumerate().map(|(i, gauge)| readout(gauge, i)).collect();
    let action = |i: usize| crate::glue::ActionInfo { name: LONG[i], look: beat::ALL[i % beat::ALL.len()], slot: i, ..ACTIONS[0] };
    let full = leak(PluginInfo { readouts: meters.leak(), actions: (0..5).map(action).collect::<Vec<_>>().leak(), ..SAMPLE });
    let all = [&SAMPLE, &INFO, full, leak(PluginInfo { pages, auto_pages: false, ..*full })];
    for (i, info) in all.into_iter().chain(look::NAMES.iter().map(|name| with_look(name))).enumerate() {
        let face = Face::new(info);
        let ui = UiInfo { size: Some((face.width as u16, face.height as u16)), places: written(&face).leak(), ..info.ui };
        let again = leak(PluginInfo { ui, ..*info });
        for (theme, zoom) in [(LIGHT, 1.0), (DARK, 1.37), (LIGHT, 0.75)] {
            let (mut one, mut other) = (Desk::at(info, theme, zoom), Desk::at(again, theme, zoom));
            assert_eq!((one.screen.width, one.screen.height), (other.screen.width, other.screen.height), "number {i}");
            assert!(one.picture() == other.picture(), "number {i} at {zoom}");
            // and the same touches do the same
            for step in 0..60 {
                let p = at((step * 97 % 400) as f32, (step * 61) as f32 % one.screen.face.height);
                for phase in [Phase::Down, Phase::Up] {
                    assert_eq!(one.touch(phase, p.x, p.y), other.touch(phase, p.x, p.y), "number {i}, at {p:?}");
                }
            }
            one.rest();
            other.rest();
            assert!(one.picture() == other.picture(), "number {i} at {zoom}, after the touches");
        }
    }
}

/// With `ui.size`, the standard window is drawn larger or smaller and in the middle. The places are those that are seen, so nothing is outside, and written out it looks the same
#[test]
fn place_is_told_as_it_is_seen_in_a_window_of_another_size() {
    for size in [(400, 300), (1000, 600), (900, 300), (300, 900)] {
        let info = leak(PluginInfo { ui: UiInfo { size: Some(size), ..SAMPLE.ui }, actions: ACTIONS, ..SAMPLE });
        let face = Face::new(info);
        let (wide, high) = (f32::from(size.0), f32::from(size.1));
        let all: Vec<Place> = (0..).map_while(|i| face.place(i)).collect();
        assert!(all.iter().all(|p| p.x >= 0.0 && p.y >= 0.0 && p.x + p.width <= wide && p.y + p.height <= high), "{size:?}: {all:?}");
        let mut one = Desk::new(info);
        for (part, said) in one.screen.words() {
            let Some(p) = part.map(|part| all[part]) else { continue };
            let inside = said.area.x0 > p.x - 9.0 && said.area.x1 < p.x + p.width + 9.0 && said.area.y0 > p.y - 9.0 && said.area.y1 < p.y + p.height + 9.0;
            assert!(inside, "{size:?}: {} at {:?}, in {p:?}", said.text, said.area);
        }
        let mut other = Desk::new(placed(info, written(&face)));
        let (a, b) = (one.picture(), other.picture());
        assert_eq!(a.len(), b.len());
        let part = |pixel: u32, by: u32| (pixel >> by & 255) as i32;
        let far = a.iter().zip(&b).map(|(a, b)| [0, 8, 16].map(|by| (part(*a, by) - part(*b, by)).abs()).into_iter().max().unwrap()).max().unwrap();
        assert!(far <= 2, "{size:?}: a pixel differs by {far}");
    }
}

/// Parts that lie close together: what is pressed is what is released, and what the wheel turns
#[test]
fn place_the_nearest_of_two_close_parts_is_the_one_that_is_meant() {
    let info = placed(&SAMPLE, vec![put(What::Param(10), 20.0, 20.0), put(What::Param(BYPASS), 20.0, 68.0)]);
    let mut desk = Desk::new(info);
    let [upper, lower] = [0, 1].map(|i| desk.screen.face.place(i).unwrap());
    let y = upper.y + upper.height - 1.0;
    assert!(lower.y > y && lower.y - y < 8.0, "they are not close: {upper:?} {lower:?}");
    let before = desk.values.clone();
    desk.touch(Phase::Down, 40.0, y);
    desk.touch(Phase::Up, 40.0, y);
    let moved = |desk: &Desk| (0..before.len()).filter(|&i| desk.values[i] != before[i]).collect::<Vec<_>>();
    assert_eq!(moved(&desk), [7]);
    let mut acts = Vec::new();
    desk.screen.touch(&Touch { phase: Phase::Wheel, at: at(40.0, y), from: at(40.0, y), turn: at(0.0, if desk.values[7] > 0.5 { 1.0 } else { -1.0 }), taps: 1, fine: false }, &mut acts);
    desk.follow(acts);
    assert_eq!(moved(&desk), [0; 0]);
}

/// A button in the area of a knob is in front of it, for the eye and for the finger
#[test]
fn place_a_button_over_a_knob_is_pressed() {
    let info = leak(PluginInfo { actions: ACTIONS, ..SAMPLE });
    let mut desk = Desk::new(placed(info, vec![PlaceInfo { scale: 3.0, ..put(What::Param(6), 20.0, 20.0) }, put(What::Action(0), 40.0, 60.0)]));
    assert!(desk.touch(Phase::Down, 60.0, 70.0).is_empty());
    desk.touch(Phase::Up, 60.0, 70.0);
    desk.rest();
    assert_eq!((desk.screen.presses().collect::<Vec<_>>(), desk.acts.len()), (vec![0], 0));
}

/// The names of an opened list can be read and chosen in any window: a very low one, and one whose name of the sound is not at the top
#[test]
fn place_an_opened_list_can_be_read_anywhere() {
    let size = |places, size| leak(PluginInfo { ui: UiInfo { size, ..placed(&SAMPLE, places).ui }, ..SAMPLE });
    let low = size(vec![PlaceInfo { width: Some(200.0), ..put(What::Param(9), 0.0, 0.0) }], None);
    let below = size(vec![put(What::Param(9), 28.0, 58.0), put(What::Sounds, 28.0, 300.0)], Some((400, 380)));
    let across = size(vec![put(What::Param(9), 28.0, 100.0), put(What::Sounds, 28.0, 30.0)], Some((400, 380)));
    for info in [low, below, across] {
        let mut desk = Desk::new(info);
        let list = desk.screen.face.place(0).unwrap();
        desk.touch(Phase::Down, list.x + 20.0, list.y + 30.0);
        desk.touch(Phase::Up, list.x + 20.0, list.y + 30.0);
        desk.rest();
        desk.picture();
        let words = desk.screen.words();
        let rows: Vec<_> = words.iter().filter(|(_, said)| ["Small Room", "Large Hall", "Cathedral", "Plate"].contains(&said.text.as_str())).collect();
        let row = rows.iter().rev().find(|(_, said)| said.text == "Large Hall").unwrap_or_else(|| panic!("{words:?}"));
        assert!(row.1.area.y0 >= 0.0 && row.1.area.y1 <= desk.screen.height as f32, "{row:?}");
        // nothing of the name of the sound is left over the list
        let mut with = Desk::new(leak(PluginInfo { ui: UiInfo { places: info.ui.places[..1].to_vec().leak(), size: Some((desk.screen.width as u16, desk.screen.height as u16)), ..info.ui }, ..*info }));
        with.screen.face.list = desk.screen.face.list;
        with.touch(Phase::Down, list.x + 20.0, list.y + 30.0);
        with.touch(Phase::Up, list.x + 20.0, list.y + 30.0);
        with.rest();
        assert!(desk.picture() == with.picture(), "something shines through the list");
        let p = at((row.1.area.x0 + row.1.area.x1) * 0.5, (row.1.area.y0 + row.1.area.y1) * 0.5);
        desk.touch(Phase::Down, p.x, p.y);
        desk.touch(Phase::Up, p.x, p.y);
        assert_eq!(desk.values[6], 1.0);
    }
}

/// No part breaks at the least width that `[[place]]` allows, wherever it is touched
#[test]
fn place_every_part_works_at_its_least_width() {
    let sweep = |info: &'static PluginInfo, name: &str| {
        let mut desk = Desk::new(info);
        let (width, height) = (desk.screen.width as f32, desk.screen.height as f32);
        for step in 0..15 {
            let p = at((step % 5) as f32 / 4.0 * width, (step / 5) as f32 / 2.0 * height);
            for phase in [Phase::Over, Phase::Down, Phase::Move, Phase::Up, Phase::Wheel] {
                let q = if phase == Phase::Move { at(width - p.x, height - p.y) } else { p };
                desk.touch(phase, q.x, q.y);
            }
        }
        desk.picture();
        assert!(!desk.screen.words().iter().any(|(_, said)| said.area.x0.is_nan()), "{name}");
    };
    for gauge in ALL.iter().filter(|gauge| gauge.is_broad()) {
        let info = leak(PluginInfo { readouts: vec![readout(gauge, 0)].leak(), ..SAMPLE });
        let width = Some(crate::view::parts::least(gauge));
        sweep(placed(info, vec![PlaceInfo { width, ..put(What::Readout(0), 0.0, 0.0) }]), gauge.name);
    }
    let narrow = |what| PlaceInfo { width: Some(20.0), ..put(what, 0.0, 0.0) };
    let info = leak(PluginInfo { actions: ACTIONS, pages: &[PageInfo { name: "One", params: &[6] }, PageInfo { name: "Two", params: &[7] }], ..SAMPLE });
    for what in [What::Param(8), What::Param(9), What::Param(11), What::Action(0), What::Title, What::Pages] {
        sweep(placed(info, vec![narrow(what)]), "a row");
    }
    for name in look::NAMES {
        let info = with_look(name);
        for param in info.params.iter().filter(|p| crate::view::parts::takes_width(p.steps, look::find(name).as_ref())) {
            sweep(placed(info, vec![narrow(What::Param(param.n))]), name);
        }
    }
}

/// A part at twice the size is reached over its whole area, and pulling it takes the same way as at the normal size
#[test]
fn place_a_larger_part_is_touched_and_turned_like_any_other() {
    let twice = |place: PlaceInfo| PlaceInfo { scale: 2.0, ..place };
    let info = placed(&SAMPLE, vec![put(What::Param(6), 20.0, 20.0), twice(put(What::Param(7), 200.0, 40.0)), twice(put(What::Param(BYPASS), 20.0, 300.0)), twice(put(What::Param(11), 250.0, 300.0))]);
    let face = Face::new(info);
    let seen: Vec<Area> = (0..4).map(|i| face.place(i).unwrap()).map(|p| Area::of(p.x, p.y, p.width, p.height)).collect();
    assert_eq!((seen[1].x0, seen[1].y0), (200.0, 40.0));
    assert_eq!((seen[1].x1 - seen[1].x0, seen[1].y1 - seen[1].y0), ((seen[0].x1 - seen[0].x0) * 2.0, (seen[0].y1 - seen[0].y0) * 2.0));
    assert_eq!((face.width, face.height), (seen[1].x1.max(seen[3].x1) + 28.0, seen[3].y1.max(seen[2].y1) + 28.0), "it is as large as its parts need");

    let mut desk = Desk::new(info);
    let middle = |area: Area| at((area.x0 + area.x1) * 0.5, area.y0 + (area.y1 - area.y0) * 0.43);
    let pull = |desk: &mut Desk, area: Area, param: usize| {
        let (p, before) = (middle(area), desk.values[param]);
        desk.touch(Phase::Down, p.x, p.y);
        desk.touch(Phase::Move, p.x, p.y + 30.0);
        desk.touch(Phase::Up, p.x, p.y + 30.0);
        before - desk.values[param]
    };
    let (one, two) = (pull(&mut desk, seen[0], DRIVE), pull(&mut desk, seen[1], TONE));
    assert!(one > 0.1 && (one - two).abs() < 1e-3, "{one} and {two}");
    let corner = at(seen[2].x1 - 6.0, seen[2].y1 - 6.0); // the far corner of the switch
    desk.touch(Phase::Down, corner.x, corner.y);
    desk.touch(Phase::Up, corner.x, corner.y);
    assert_eq!(desk.values[0], 1.0);
    // The names of a choice lie twice as far apart
    let y = seen[3].y0 + (seen[3].y1 - seen[3].y0) * 0.7;
    desk.touch(Phase::Down, seen[3].x1 - 12.0, y);
    desk.touch(Phase::Up, seen[3].x1 - 12.0, y);
    assert_eq!(desk.values[PHASE], 2.0);
    desk.pairs();
}

/// A square that moves two knobs, as a product would write it
struct Pad {
    knobs: [f32; 2],
}
thread_local! {
    static TOLD: RefCell<Vec<(&'static str, Vec<f32>)>> = const { RefCell::new(Vec::new()) }; // what reached it, in order
}
fn told(what: &'static str, values: &[f32]) {
    TOLD.with_borrow_mut(|told| told.push((what, values.to_vec())));
}
impl Piece for Pad {
    fn size(&self) -> (f32, f32) {
        (100.0, 100.0)
    }
    fn draw(&self, to: &mut Sheet) {
        let [x, y] = self.knobs;
        to.line(at(x * 100.0, 0.0), at(x * 100.0, 100.0), 2.0, INK);
        to.line(at(0.0, 100.0 - y * 100.0), at(100.0, 100.0 - y * 100.0), 2.0, INK);
    }
    fn touch(&mut self, touch: &Touch) {
        let name = match touch.phase {
            Phase::Down => "down",
            Phase::Move => "move",
            Phase::Up => "up",
            Phase::Leave => "leave",
            Phase::Over | Phase::Wheel => return,
        };
        if matches!(touch.phase, Phase::Down | Phase::Move) {
            self.knobs = [(touch.at.x / 100.0).clamp(0.0, 1.0), (1.0 - touch.at.y / 100.0).clamp(0.0, 1.0)];
        }
        told(name, &self.knobs);
    }
    fn key(&mut self, key: Key, _fine: bool) -> bool {
        let by = match key {
            Key::Right => 0.25,
            Key::Left => -0.25,
            _ => return false,
        };
        self.knobs[0] = (self.knobs[0] + by).clamp(0.0, 1.0);
        true
    }
    fn set(&mut self, values: &[f32]) {
        self.knobs = [values[0], values[1]];
        told("set", values);
    }
    fn values(&self) -> &[f32] {
        &self.knobs
    }
}
pub(super) fn pad(_: &[Knob]) -> Box<dyn Piece> {
    Box::new(Pad { knobs: [0.0; 2] })
}
pub(super) const fn own(make: fn(&[Knob]) -> Box<dyn Piece>, params: &'static [u32]) -> What {
    What::Own(OwnInfo { name: "parts::pad", make, params, readout: None })
}
static BEGUN: AtomicU32 = AtomicU32::new(0);
/// Counts how often it was put back to how it began
struct Again;
impl Piece for Again {
    fn size(&self) -> (f32, f32) {
        (60.0, 60.0)
    }
    fn draw(&self, _: &mut Sheet) {}
    fn reset(&mut self) {
        BEGUN.fetch_add(1, Ordering::Relaxed);
    }
}
/// A double press and Delete do the same
#[test]
fn place_delete_puts_back_what_the_part_keeps_for_itself_too() {
    let mut desk = Desk::new(placed(&SAMPLE, vec![put(own(|_| Box::new(Again), &[6]), 0.0, 0.0)]));
    desk.taps = 2;
    desk.touch(Phase::Down, 30.0, 30.0);
    assert_eq!(BEGUN.load(Ordering::Relaxed), 1);
    desk.touch(Phase::Up, 30.0, 30.0);
    assert!(desk.key(Key::Tab, false).0 && desk.key(Key::Delete, false).0);
    assert_eq!(BEGUN.load(Ordering::Relaxed), 2);
}
fn last() -> Option<(&'static str, Vec<f32>)> {
    TOLD.with_borrow(|told| told.last().cloned())
}

/// Pulling a part of the product moves its knobs in the host, with one grab and one release each. It hears where the knobs go from elsewhere,
/// but not in the middle of a press
#[test]
fn place_a_part_of_the_product_moves_its_knobs() {
    let info = placed(&SAMPLE, vec![put(What::Param(6), 10.0, 10.0), put(own(pad, &[6, 7]), 200.0, 50.0)]);
    let mut desk = Desk::new(info);
    let first = defaults(info);
    assert_eq!(last(), Some(("set", vec![first[DRIVE] as f32, first[TONE] as f32])), "it was not told at the start");
    assert_eq!(desk.touch(Phase::Down, 250.0, 75.0), [Act::Grab(DRIVE), Act::Turn(DRIVE, 0.5), Act::Grab(TONE), Act::Turn(TONE, 0.75)]);
    assert_eq!(desk.touch(Phase::Move, 275.0, 75.0), [Act::Turn(DRIVE, 0.75)]);
    // The host is late: what it says about a grabbed knob is an old value
    let now = desk.values.clone();
    desk.values = first.clone();
    desk.screen.step(&first, FRAME);
    desk.values = now;
    assert_eq!(last(), Some(("move", vec![0.75, 0.75])));
    // Outside the window too, until the release
    assert_eq!(desk.touch(Phase::Move, 900.0, -50.0), [Act::Turn(DRIVE, 1.0), Act::Turn(TONE, 1.0)]);
    let ends = desk.touch(Phase::Up, 900.0, -50.0);
    assert!(ends == [Act::Free(DRIVE), Act::Free(TONE)], "{ends:?}");
    // From the host, and from another part in the same window
    desk.values[TONE] = 0.25;
    desk.screen.step(&desk.values, FRAME);
    assert_eq!(last(), Some(("set", vec![1.0, 0.25])));
    let knob = desk.screen.face.place(0).unwrap();
    desk.touch(Phase::Down, knob.x + 49.0, knob.y + 49.0);
    desk.touch(Phase::Move, knob.x + 49.0, knob.y + 149.0);
    desk.touch(Phase::Up, knob.x + 49.0, knob.y + 149.0);
    assert_eq!(last(), Some(("set", vec![desk.values[DRIVE] as f32, 0.25])));
    assert!(desk.values[DRIVE] < 0.9);
    // Pressing twice in a row brings every one of its knobs back to its default, and they stay there while the finger is still down
    desk.touch(Phase::Down, 210.0, 60.0);
    desk.touch(Phase::Up, 210.0, 60.0);
    desk.taps = 2;
    desk.touch(Phase::Down, 210.0, 60.0);
    assert_eq!(desk.values, first);
    desk.touch(Phase::Move, 230.0, 90.0);
    desk.touch(Phase::Up, 230.0, 90.0);
    assert_eq!((desk.values.clone(), last()), (first.clone(), Some(("set", vec![first[DRIVE] as f32, first[TONE] as f32]))));
    // Taken away in the middle of a press (the window was closed or hidden)
    desk.taps = 1;
    desk.touch(Phase::Down, 250.0, 100.0);
    assert_eq!(desk.touch(Phase::Leave, 0.0, 0.0), [Act::Free(DRIVE), Act::Free(TONE)]);
    desk.pairs();
}

/// The keys reach a part of the product as well: Tab stops at it, Delete brings its knobs back to their defaults, and the keys it does not know are left to the host
#[test]
fn place_a_part_of_the_product_takes_keys() {
    let info = placed(&SAMPLE, vec![put(What::Param(6), 10.0, 10.0), put(own(pad, &[7, 6]), 200.0, 50.0)]);
    let mut desk = Desk::new(info);
    let before = desk.picture();
    desk.key(Key::Tab, false);
    desk.key(Key::Tab, false);
    desk.rest();
    assert!(before != desk.picture(), "nobody can see where the keys go");
    let from = desk.values[TONE];
    assert_eq!(desk.key(Key::Left, false), (true, vec![Act::Grab(TONE), Act::Turn(TONE, f64::from(from as f32 - 0.25)), Act::Free(TONE)]));
    assert!(!desk.key(Key::Up, false).0);
    assert!(desk.key(Key::Delete, false).0);
    assert_eq!(desk.values, defaults(info));
    // Tab goes round, both ways
    desk.key(Key::Tab, false);
    desk.key(Key::Up, false);
    assert!(desk.values[DRIVE] > defaults(info)[DRIVE]);
    desk.key(Key::Tab, true);
    assert!(desk.key(Key::Left, false).0);
    desk.pairs();
}

/// A knob with steps lands on a step. The part may show a place in between while it is pulled, and is told the real one at the release
#[test]
fn place_steps_are_rounded_at_the_release() {
    let info = placed(&SAMPLE, vec![put(own(pad, &[11, 8]), 0.0, 0.0)]);
    let mut desk = Desk::new(info);
    assert_eq!(desk.touch(Phase::Down, 60.0, 90.0), [Act::Grab(PHASE), Act::Turn(PHASE, 1.0)]);
    assert_eq!(desk.touch(Phase::Move, 70.0, 90.0), []);
    assert_eq!(last(), Some(("move", vec![0.7, 1.0 - 0.9])));
    desk.touch(Phase::Up, 70.0, 90.0);
    assert_eq!((last(), desk.values[SHAPE]), (Some(("set", vec![0.5, 0.0])), 0.0));
    desk.pairs();
}

static HEARD: AtomicU32 = AtomicU32::new(0);
struct Ear;
impl Piece for Ear {
    fn size(&self) -> (f32, f32) {
        (60.0, 60.0)
    }
    fn draw(&self, _: &mut Sheet) {}
    fn hear(&mut self, sound: &Sound) {
        HEARD.fetch_add(sound.left.len() as u32, Ordering::Relaxed);
    }
}
/// A part of the product hears the `[[readout]]` it was given
#[test]
fn place_a_part_of_the_product_hears_a_readout() {
    let scope = ALL.iter().copied().find(|gauge| gauge.reads == crate::view::gauge::Reads::Sound).unwrap();
    let info = leak(PluginInfo { readouts: vec![readout(scope, 0)].leak(), ..SAMPLE });
    let ear = What::Own(OwnInfo { name: "parts::ear", make: |_| Box::new(Ear), params: &[], readout: Some(0) });
    let mut desk = Desk::new(placed(info, vec![put(ear, 0.0, 0.0)]));
    let part = || [vec![0.5; 800], vec![0.5; 800]];
    desk.screen.hear(&crate::runtime::wire::News { rate: 48000.0, late: 0, lit: [0; 4], sound: [part(), part()], shown: Vec::new() });
    assert_eq!(HEARD.load(Ordering::Relaxed), 800);
    // It moves nothing, so the keys pass it by
    assert!(!desk.key(Key::Tab, false).0);
}

/// Knobs and buttons stand in front of meters and parts of the product, both to the eye and to the finger
#[test]
fn place_knobs_stand_in_front_of_the_parts_behind_them() {
    let info = leak(PluginInfo { actions: ACTIONS, ..SAMPLE });
    let behind = PlaceInfo { scale: 3.0, ..put(own(pad, &[6, 7]), 0.0, 0.0) };
    // In whatever order they are written
    for flip in [false, true] {
        let mut places = vec![put(What::Param(9), 20.0, 20.0), behind, put(What::Action(1), 150.0, 200.0), put(What::Action(0), 20.0, 200.0)];
        if flip {
            places.reverse();
        }
        let mut desk = Desk::new(placed(info, places));
        let find = |desk: &Desk, kind: &str, param: u32| (0..).map_while(|i| desk.screen.face.place(i)).find(|p| KINDS[p.kind as usize] == kind && p.param == param).unwrap();
        let list = find(&desk, "v-select", 9);
        assert!(desk.touch(Phase::Down, list.x + 30.0, list.y + 30.0).is_empty(), "the pad took the press on the list");
        desk.touch(Phase::Up, list.x + 30.0, list.y + 30.0);
        desk.key(Key::Escape, false);
        desk.rest();
        let learn = find(&desk, "v-button", 0);
        desk.touch(Phase::Down, learn.x + 20.0, learn.y + 10.0);
        desk.touch(Phase::Up, learn.x + 20.0, learn.y + 10.0);
        desk.rest();
        assert_eq!((desk.screen.presses().collect::<Vec<_>>(), desk.acts.len()), (vec![0], 0), "the action, not the place in the list");
        // Right beside them, the pad
        assert_eq!(desk.touch(Phase::Down, 150.0, 150.0).len(), 4);
        assert_eq!(desk.values[DRIVE], 0.5);
        desk.touch(Phase::Up, 150.0, 150.0);
        desk.pairs();
    }
}

/// What is on one page is neither seen nor touched on another, whatever it is
#[test]
fn place_meters_buttons_and_parts_of_the_product_belong_to_pages_too() {
    let pages = &[PageInfo { name: "One", params: &[6] }, PageInfo { name: "Two", params: &[7] }];
    let info = leak(PluginInfo { pages, auto_pages: false, actions: ACTIONS, ..SAMPLE });
    let on = |page: usize, place: PlaceInfo| PlaceInfo { page: Some(page), ..place };
    let places = vec![put(What::Pages, 10.0, 0.0), on(0, put(own(pad, &[6, 7]), 10.0, 50.0)), on(1, put(What::Action(0), 10.0, 60.0)), on(1, put(What::Param(7), 200.0, 50.0))];
    let mut desk = Desk::new(placed(info, places));
    let tab = |desk: &Desk, page: usize| (0..400).map(|x| at(x as f32, 12.0)).find(|p| desk.screen.face.tab(*p) == Some(page)).unwrap();
    assert_eq!(desk.touch(Phase::Down, 60.0, 80.0).len(), 4);
    desk.touch(Phase::Up, 60.0, 80.0);
    let to = tab(&desk, 1);
    desk.touch(Phase::Down, to.x + 6.0, to.y);
    desk.touch(Phase::Up, to.x + 6.0, to.y);
    desk.rest();
    assert!(desk.touch(Phase::Down, 30.0, 80.0).is_empty(), "the pad of the other page took the press");
    desk.touch(Phase::Up, 30.0, 80.0);
    desk.rest();
    assert_eq!(desk.screen.presses().collect::<Vec<_>>(), [0]);
    // The keys turn to the page of the part they reach
    desk.key(Key::Tab, false);
    assert_eq!(desk.screen.page(), 1);
    desk.key(Key::Tab, true);
    assert_eq!(desk.screen.page(), 0, "the part of the product on the first page");
    desk.pairs();
}

/// Goes to where its knob is with a spring. With `restless`, it never says that it is done
struct Late {
    goal: f32,
    seen: Spring,
    restless: bool,
}
impl Piece for Late {
    fn size(&self) -> (f32, f32) {
        (100.0, 100.0)
    }
    fn draw(&self, to: &mut Sheet) {
        to.dot(at(10.0 + 80.0 * self.seen.at, 50.0), 8.0, INK);
    }
    fn step(&mut self, seconds: f32) -> bool {
        STEPS.fetch_add(1, Ordering::Relaxed);
        self.seen.go(self.goal, 0.03, 0.001, seconds) | self.restless
    }
    fn set(&mut self, values: &[f32]) {
        self.goal = values[0];
    }
}
static STEPS: AtomicU32 = AtomicU32::new(0);

/// When the window opens, a part of the product is already where its knob is. One that never rests does not keep the window from opening
#[test]
fn place_a_part_of_the_product_starts_at_its_values() {
    let late = |_: &[Knob]| Box::new(Late { goal: 0.0, seen: Spring::new(0.0), restless: false }) as Box<dyn Piece>;
    let mut desk = Desk::new(placed(&SAMPLE, vec![put(own(late, &[MIX]), 0.0, 0.0)]));
    let first = desk.picture();
    desk.rest();
    assert!(first == desk.picture(), "it ran there after the window was open");
    let nothing = |_: &[Knob]| Box::new(Late { goal: 0.0, seen: Spring::new(0.0), restless: false }) as Box<dyn Piece>;
    assert!(first != Desk::new(placed(&SAMPLE, vec![put(own(nothing, &[]), 0.0, 0.0)])).picture(), "the knob is at the start of its way, so nothing was tried");
    let restless = |_: &[Knob]| Box::new(Late { goal: 0.0, seen: Spring::new(0.0), restless: true }) as Box<dyn Piece>;
    STEPS.store(0, Ordering::Relaxed);
    Desk::new(placed(&SAMPLE, vec![put(own(restless, &[MIX]), 0.0, 0.0)]));
    assert_eq!(STEPS.load(Ordering::Relaxed), 60);
}

/// `ui.hidden` takes a knob out of the standard window, and nothing else changes
#[test]
fn place_hidden_knobs_are_not_in_the_window() {
    let info = leak(PluginInfo { ui: UiInfo { hidden: &[MIX, BYPASS, 9], ..UiInfo::STANDARD }, ..SAMPLE });
    let shown = |info| Face::new(info).parts.iter().map(|part| info.params[part.param].n).collect::<Vec<_>>();
    let mut all = shown(&SAMPLE);
    all.retain(|n| ![MIX, BYPASS, 9].contains(n));
    let mut left = shown(info);
    all.sort_unstable();
    left.sort_unstable();
    assert_eq!(left, all);
}

/// Panics wherever it is told to
struct Broken(u32);
static WHERE: AtomicU32 = AtomicU32::new(0);
impl Broken {
    fn here(&self, place: u32) {
        assert!(self.0 != place, "on purpose");
    }
}
impl Piece for Broken {
    fn size(&self) -> (f32, f32) {
        self.here(1);
        (100.0, 100.0)
    }
    fn draw(&self, to: &mut Sheet) {
        to.within(Area::of(0.0, 0.0, 10.0, 10.0), |to| {
            to.shifted(5.0, 5.0, |to| {
                to.line(at(0.0, 0.0), at(100.0, 100.0), 9.0, INK);
                self.here(2);
            });
        });
    }
    fn step(&mut self, _: f32) -> bool {
        self.here(3);
        false
    }
    fn touch(&mut self, _: &Touch) {
        self.here(4);
    }
    fn set(&mut self, _: &[f32]) {
        self.here(5);
    }
    fn values(&self) -> &[f32] {
        self.here(6);
        &[0.0; 1] // and one too few
    }
    fn reset(&mut self) {
        self.here(7);
    }
}
impl Drop for Broken {
    fn drop(&mut self) {
        self.here(8);
    }
}
/// A part that panics is shown as broken. The rest of the window goes on, down to the pixel
#[test]
fn place_a_broken_part_does_not_break_the_window() {
    let broken = own(|_| Box::new(Broken(WHERE.load(Ordering::Relaxed))), &[6, 7]);
    let info = placed(&SAMPLE, vec![put(broken, 10.0, 10.0), put(What::Param(7), 200.0, 10.0), put(What::Title, 10.0, 200.0)]);
    let mut plain: Option<Vec<u32>> = None;
    for place in 0..=8 {
        WHERE.store(place, Ordering::Relaxed);
        let mut desk = Desk::new(info);
        for taps in [1, 2] {
            desk.taps = taps;
            desk.touch(Phase::Down, 40.0, 40.0);
            desk.touch(Phase::Up, 40.0, 40.0);
        }
        desk.taps = 1;
        desk.touch(Phase::Down, 249.0, 59.0);
        desk.touch(Phase::Move, 249.0, 159.0);
        desk.touch(Phase::Up, 249.0, 159.0);
        desk.rest();
        desk.pairs();
        let picture = desk.picture();
        // Everything to the right of the part
        let right: Vec<u32> = picture.chunks(desk.screen.width).take(150).flat_map(|row| row[190..].to_vec()).collect();
        assert!(*plain.get_or_insert_with(|| right.clone()) == right, "{place}: the knob beside it looks different");
        assert!(desk.values[TONE] < defaults(info)[TONE], "{place}: the knob beside it does not move");
    }
}

/// The inspector says which knobs a part of the product moves
#[test]
fn place_the_inspector_sees_the_knobs_a_part_moves() {
    let face = Face::new(placed(&SAMPLE, vec![put(What::Title, 0.0, 0.0), put(own(pad, &[11, 6]), 10.0, 60.0)]));
    let place = face.place(0).unwrap();
    assert_eq!((KINDS[place.kind as usize], place.param, place.count, &place.params[..3]), ("v-own", 1, 2, &[11, 6, 0][..]));
    assert_eq!((place.x, place.y, place.width, place.height), (10.0, 60.0, 100.0, 100.0));
    assert_eq!(KINDS[face.place(1).unwrap().kind as usize], "v-title");
    assert!(face.place(2).is_none() && matches!(face.meters[0].shows, Shows::Own(..)));
}
