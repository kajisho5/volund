//! Tests of the picture in the window

use crate::glue::{Curve, PageInfo, ParamInfo, PluginInfo};
use crate::runtime::taste::{CYCLE, Wave};
use crate::tests::{BYPASS, INFO, MIX, OFF_ON, OUTPUT, knob, stepped};
use crate::view::line::{Line, Point, at};
use crate::view::look::{self, Look};
use crate::view::motion::{Leap, Pose};
use crate::view::parts::{Face, HEAD};
use crate::view::piece::{Key, Phase, Touch};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::{DARK, LIGHT};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A product in which every kind of part appears
pub(super) static SAMPLE: PluginInfo = PluginInfo {
    name: c"First Blade",
    params: &[
        stepped(BYPASS, "volund.bypass", "Bypass", OFF_ON),
        ParamInfo { unit: "%", ..knob(MIX, "volund.mix", "Mix", 0.0, 100.0, 100.0) },
        ParamInfo { unit: "dB", ..knob(OUTPUT, "volund.output", "Output", -24.0, 24.0, 0.0) },
        ParamInfo { unit: "dB", slot: Some(0), ..knob(6, "drive", "Drive", 0.0, 24.0, 6.0) },
        ParamInfo { unit: "Hz", curve: Curve::Log, slot: Some(1), ..knob(7, "tone", "Tone", 500.0, 20000.0, 12000.0) },
        ParamInfo { slot: Some(2), ..stepped(8, "shape", "Shape", &["Soft", "Hard"]) },
        ParamInfo { slot: Some(3), ..stepped(9, "room", "Room", &["Small Room", "Large Hall", "Cathedral", "Plate"]) },
        ParamInfo { slot: Some(4), default: 1.0, ..stepped(10, "limit", "Limit", OFF_ON) },
        ParamInfo { slot: Some(5), ..stepped(11, "phase", "Phase", &["Zero", "Min", "Linear"]) },
    ],
    ..INFO_COPY
};
const INFO_COPY: PluginInfo = crate::tests::info(false);

pub(super) fn defaults(info: &PluginInfo) -> Vec<f64> {
    info.params.iter().map(ParamInfo::default_host).collect()
}

fn blank(screen: &Screen) -> Vec<u32> {
    vec![0xff00ff; screen.width * screen.height]
}

const FRAME: f32 = 1.0 / 60.0;

/// A picture painted again bit by bit is the same, to the pixel, as one painted from scratch. While it moves, nothing is left unpainted at any moment
#[test]
fn screen_painting_only_what_changed_gives_the_same_picture() {
    for (info, theme, zoom) in [(&SAMPLE, LIGHT, 1.0), (&INFO, DARK, 1.0), (&SAMPLE, DARK, 1.37), (&SAMPLE, LIGHT, 2.0)] {
        let (mut values, mut seed) = (defaults(info), 7_u32);
        let mut kept = Screen::new(info, theme, zoom, &values);
        let mut picture = blank(&kept);
        let all = kept.paint_into(&mut picture);
        let mut dice = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed >> 8) / f64::from(1 << 24)
        };
        for turn in 0..60 {
            let i = (dice() * values.len() as f64) as usize;
            let (p, top) = (&info.params[i], info.params[i].host_max());
            // Small movements, and movements from end to end
            let to = if turn % 3 == 0 { dice() } else { values[i] / top + dice() * 0.06 - 0.03 };
            values[i] = p.clean_host(to * (top + if p.curve == Curve::Step { 0.999 } else { 0.0 }));
            // One time in 3, on to the next before the movement ends
            let mut frames = if turn % 3 == 1 { 5 } else { 200 };
            while kept.step(&values, FRAME) && frames > 0 {
                let count = kept.paint_into(&mut picture);
                assert!(count * 4 < all, "moving just one painted {count} of {all} tiles");
                frames -= 1;
            }
            kept.paint_into(&mut picture);
            if turn % 3 != 1 {
                kept.step(&values, FRAME);
                assert_eq!(kept.paint_into(&mut picture), 0, "still painting after the movement ended");
                let mut fresh = blank(&kept);
                Screen::new(info, theme, zoom, &values).paint_into(&mut fresh);
                assert!(picture == fresh, "turn {turn}: after setting knob {i} to {}", values[i]);
            }
            // In-between shapes are also the same as a picture in which everything was painted again
            let mut whole = blank(&kept);
            kept.canvas.spoil_all();
            kept.paint_into(&mut whole);
            assert!(picture == whole, "in the middle of turn {turn}");
        }
    }
}

/// The front end reaches out first, the back end follows. No overshoot, still after 0.75 seconds, and the same shape at the same time at any frame rate
#[test]
fn screen_movement_of_the_line() {
    let goal = (54.0, 85.0);
    let mut fine = Pose::at((0.0, 28.0));
    let (mut longest, mut before) = (0.0_f32, fine.ends());
    for frame in 1..=180 {
        fine.step(goal, FRAME / 4.0);
        let ends = fine.ends();
        assert!(ends.0 >= before.0 && ends.1 >= before.1 && ends.0 <= goal.0 && ends.1 <= goal.1);
        longest = longest.max(ends.1 - ends.0);
        before = ends;
        if frame == 20 {
            let mut coarse = Pose::at((0.0, 28.0));
            coarse.step(goal, FRAME * 5.0);
            let other = coarse.ends();
            assert!((other.0 - ends.0).abs() < 0.01 && (other.1 - ends.1).abs() < 0.01, "{ends:?} {other:?}");
        }
    }
    assert!((45.0..85.0).contains(&longest), "{longest}");
    assert_eq!(fine.ends(), goal);
    assert!(!fine.step(goal, FRAME));
}

/// A part for choosing is thicker by the next frame, waits, sets off, and stops at its old thickness. Another choice on the way turns it round without a stop
#[test]
fn screen_line_under_a_choice_swells_before_it_moves() {
    let (from, goal, back) = ((0.0, 28.0), (54.0, 85.0), (100.0, 128.0));
    let run = |frames: f32, count: usize| {
        let mut line = Leap::at(from);
        for _ in 0..count {
            line.step(goal, true, FRAME * frames);
        }
        line
    };
    let first = run(1.0, 1);
    assert!(first.thick() > 1.2 && first.ends() == from, "{first:?}");
    assert!(run(1.0, 5).thick() > 2.2 && run(1.0, 5).ends() == from);
    assert!(run(1.0, 8).ends().1 > from.1 + 5.0, "{:?}", run(1.0, 8));
    let (fine, coarse) = (run(0.25, 48), run(12.0, 1)); // 0.2 seconds
    assert!((fine.ends().1 - coarse.ends().1).abs() < 0.02 && (fine.thick() - coarse.thick()).abs() < 0.002, "{fine:?} {coarse:?}");
    let mut done = run(1.0, 60);
    assert!(done.ends() == goal && done.thick() == 1.0 && !done.step(goal, true, FRAME), "{done:?}");

    let mut line = run(1.0, 8);
    let before = line.ends();
    line.step(back, true, FRAME);
    assert!(line.ends().1 > before.1, "it stopped when another was chosen on the way");
    // Even when pressed every 0.4 seconds, it swells every time
    let mut quick = run(1.0, 24);
    (0..4).for_each(|_| assert!(quick.step(from, true, FRAME)));
    assert!(quick.thick() > 2.0 && (quick.ends().0 - goal.0).abs() < 2.0, "{quick:?}");
    // A knob moves at once, without holding
    let mut knob = Leap::at(from);
    knob.step(goal, false, FRAME);
    assert!(knob.ends().1 > from.1 && knob.thick() == 1.0);
}

/// A product in which every knob that can take it has the same one look
pub(super) fn with_look(name: &'static str) -> &'static PluginInfo {
    static MADE: Mutex<BTreeMap<&str, &'static PluginInfo>> = Mutex::new(BTreeMap::new());
    MADE.lock().unwrap().entry(name).or_insert_with(|| {
        let look: &'static Look = Box::leak(Box::new(look::find(name).unwrap()));
        let params: Vec<ParamInfo> = SAMPLE.params.iter().map(|p| ParamInfo { look: (!p.is_bypass()).then_some(look), ..*p }).collect();
        Box::leak(Box::new(PluginInfo { params: params.leak(), ..SAMPLE }))
    })
}
fn named(kind: impl Fn(&Look) -> bool) -> Vec<&'static str> {
    look::NAMES.iter().copied().filter(|name| kind(&look::find(name).unwrap())).collect()
}
/// The larger drive is, and the later the choice, the squarer the wave
fn square(values: &[f64]) -> Option<Wave> {
    let hard = 1.0 + 8.0 * values[3] as f32 + 3.0 * values[5] as f32;
    Some(std::array::from_fn(|i| (hard * (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin()).clamp(-1.0, 1.0)))
}

/// Every movement: nothing left unpainted at any frame on the way, it stops under what was chosen, and after repeated presses it reaches the last one pressed
#[test]
fn screen_all_movements_of_the_line_under_a_choice() {
    let names = named(|look| matches!(look, Look::Gait(_)));
    assert_eq!(names.len(), 12);
    for name in names {
        for (theme, zoom) in [(LIGHT, 1.0), (DARK, 1.37)] {
            let info = with_look(name);
            let mut values = defaults(info);
            let mut kept = Screen::new(info, theme, zoom, &values);
            kept.listen(|| Box::new(square));
            let mut picture = blank(&kept);
            let all = kept.paint_into(&mut picture);
            // Pressed every 0.4 seconds. At the end, changed twice while it is moving
            for (turn, (param, to, frames)) in [(5, 1.0, 24), (8, 2.0, 24), (5, 0.0, 24), (8, 0.0, 3), (8, 1.0, 5), (8, 2.0, 600)].into_iter().enumerate() {
                values[param] = to;
                let mut moved = 0;
                for frame in 0..frames {
                    if !kept.step(&values, FRAME) {
                        break;
                    }
                    let count = kept.paint_into(&mut picture);
                    assert!(count * 3 < all, "{name}: painted {count} of {all} tiles");
                    moved += usize::from(count > 0);
                    if frame % 3 == 0 {
                        let mut whole = blank(&kept);
                        kept.canvas.spoil_all();
                        kept.paint_into(&mut whole);
                        assert!(picture == whole, "{name}, turn {turn}, frame {frame}");
                    }
                }
                assert!(moved >= 3, "{name} did not move in turn {turn}");
            }
            assert!(!kept.step(&values, FRAME), "{name} does not stop");
            let mut fresh = blank(&kept);
            let mut other = Screen::new(info, theme, zoom, &values);
            other.listen(|| Box::new(square));
            other.paint_into(&mut fresh);
            assert!(picture == fresh, "{name} does not stop under what was chosen");
        }
    }
}

/// The waveform line changes when other knobs are moved too. While one keeps moving, it listens again only up to about 15 times a second
#[test]
fn screen_waveform_line_listens_again() {
    let heard = Arc::new(AtomicUsize::new(0));
    let count = heard.clone();
    let info = with_look("waveform");
    let mut values = defaults(info);
    let mut screen = Screen::new(info, LIGHT, 1.0, &values);
    screen.listen(|| {
        Box::new(move |values| {
            count.fetch_add(1, Ordering::Relaxed);
            square(values)
        })
    });
    let mut picture = blank(&screen);
    screen.paint_into(&mut picture);
    let (before, line) = (picture.clone(), (HEAD as usize + 142 + 20) * screen.width..(HEAD as usize + 142 + 44) * screen.width);
    heard.store(0, Ordering::Relaxed);
    for i in 0..60 {
        values[3] = f64::from(i) / 60.0;
        screen.step(&values, FRAME);
    }
    assert!((8..=2 * 16).contains(&heard.load(Ordering::Relaxed)), "{} times", heard.load(Ordering::Relaxed)); // there are two waveform lines
    while screen.step(&values, FRAME) {}
    screen.paint_into(&mut picture);
    assert!(before[line.clone()] != picture[line], "the line has the same shape after Drive was moved");
    // If nothing changes, it does not listen again
    heard.store(0, Ordering::Relaxed);
    (0..60).for_each(|_| assert!(!screen.step(&values, FRAME)));
    assert_eq!(heard.load(Ordering::Relaxed), 0);
    // A window with no waveform line does not make one more instance of the product either
    Screen::new(&SAMPLE, LIGHT, 1.0, &values).listen(|| panic!("it tried to listen"));
}

/// Moves the window with the hand of a user. Checks at every frame on the way that nothing is left unpainted
struct Hands {
    name: &'static str,
    info: &'static PluginInfo,
    screen: Screen,
    values: Vec<f64>,
    picture: Vec<u32>,
    all: usize,
    from: Point,
    acts: Vec<Act>,
    frame: usize,
}

impl Hands {
    fn new(name: &'static str, theme: crate::view::sheet::Theme, zoom: f32) -> Self {
        Self::of(name, with_look(name), theme, zoom)
    }
    fn of(name: &'static str, info: &'static PluginInfo, theme: crate::view::sheet::Theme, zoom: f32) -> Self {
        let values = defaults(info);
        let mut screen = Screen::new(info, theme, zoom, &values);
        let mut picture = blank(&screen);
        let all = screen.paint_into(&mut picture);
        Hands { name, info, screen, values, picture, all, from: at(0.0, 0.0), acts: Vec::new(), frame: 0 }
    }
    /// From the top left of the part of the knob `param`
    fn place(&self, param: usize, x: f32, y: f32) -> Point {
        let area = self.screen.face.parts.iter().find(|part| part.param == param).unwrap().area;
        at(area.x0 + x, area.y0 + y)
    }
    fn touch(&mut self, phase: Phase, to: Point, taps: u32) {
        if phase == Phase::Down {
            self.from = to;
        }
        let from = self.acts.len();
        self.screen.touch(&Touch { phase, at: to, from: self.from, turn: at(0.0, 0.0), taps, fine: false }, &mut self.acts);
        for act in &self.acts[from..] {
            if let Act::Turn(param, to) = act {
                self.values[*param] = *to;
            }
        }
    }
    /// One frame. true while it still moves
    fn frame(&mut self) -> bool {
        let moving = self.screen.step(&self.values, FRAME);
        let count = self.screen.paint_into(&mut self.picture);
        assert!(count * 3 < self.all || self.name == "pages", "{}: out of {} tiles, painted {count}", self.name, self.all);
        self.frame += 1;
        if self.frame.is_multiple_of(3) {
            let mut whole = blank(&self.screen);
            self.screen.canvas.spoil_all();
            self.screen.paint_into(&mut whole);
            assert!(self.picture == whole, "{}, frame {}: something is left unpainted", self.name, self.frame);
        }
        moving
    }
    /// Waits until it stops, and checks that the picture is the same as one that had these values from the start
    fn rest(&mut self) {
        assert!((0..600).any(|_| !self.frame()), "{} does not stop", self.name);
        self.frame();
        let mut fresh = blank(&self.screen);
        Screen::new(self.info, self.screen_theme(), self.zoom(), &self.values).paint_into(&mut fresh);
        assert!(self.picture == fresh, "{} does not stop at the value", self.name);
    }
    fn screen_theme(&self) -> crate::view::sheet::Theme {
        self.screen.theme()
    }
    fn zoom(&self) -> f32 {
        self.screen.zoom()
    }
}

const DRIVE: usize = 3;
const OUT: usize = 2;
const PHASE: usize = 8;
const LIMIT: usize = 7;

/// Every look of a knob moves when dragged, stops when let go, and goes back to the default on a double press. The host gets grab, move, let go, in that order
#[test]
fn screen_all_looks_of_a_knob() {
    let names = named(|look| look.suits(&[]));
    assert_eq!(names.len(), 8, "{names:?}");
    for name in names {
        for (theme, zoom) in [(LIGHT, 1.0), (DARK, 1.37)] {
            let mut hands = Hands::new(name, theme, zoom);
            for param in [DRIVE, OUT] {
                let before = hands.values[param];
                hands.acts.clear();
                // The spiral is turned, the lines are dragged sideways, the others are dragged up
                let path = |i: f32| match name {
                    "coil" => at(49.0 + 40.0 * (i * 0.4).sin(), 49.0 - 40.0 * (i * 0.4).cos()),
                    "line" | "string" => at(40.0 + 6.0 * i, 76.0),
                    _ => at(49.0, 49.0 - 8.0 * i),
                };
                let start = hands.place(param, path(0.0).x, path(0.0).y);
                hands.touch(Phase::Down, start, 1);
                for i in 1..=8 {
                    let to = hands.place(param, path(i as f32).x, path(i as f32).y);
                    hands.touch(Phase::Move, to, 1);
                    hands.frame();
                }
                let after = hands.values[param];
                assert!((after - before).abs() > 0.05, "{name}: does not move when dragged, {before} → {after}");
                (0..40).for_each(|_| _ = hands.frame());
                let end = hands.place(param, path(8.0).x, path(8.0).y);
                hands.touch(Phase::Up, end, 1);
                assert!(hands.acts.first() == Some(&Act::Grab(param)) && hands.acts.last() == Some(&Act::Free(param)), "{name} {:?}", hands.acts);
                assert_eq!(hands.acts.iter().filter(|act| matches!(act, Act::Grab(_) | Act::Free(_))).count(), 2);
                hands.rest();
                assert_eq!(hands.values[param], after, "{name}: the value moved after it was let go");
                // Moving by automation does not break the picture on the way either
                hands.values[param] = 0.03;
                (0..7).for_each(|_| _ = hands.frame());
                hands.values[param] = 0.98;
                hands.rest();
                hands.touch(Phase::Down, start, 2);
                hands.touch(Phase::Up, start, 2);
                assert_eq!(hands.values[param], hands.info.params[param].default_host(), "{name}: a double press does not bring it back");
                hands.rest();
            }
        }
    }
}

/// A look that catches at 0 becomes 0 near 0, and comes loose once it is past
#[test]
fn screen_looks_that_catch_in_the_middle() {
    for (name, y) in [("centre", 49.0), ("string", 76.0)] {
        let mut hands = Hands::new(name, LIGHT, 1.0);
        hands.values[OUT] = 0.4;
        hands.rest();
        let start = hands.place(OUT, 20.0, y);
        hands.touch(Phase::Down, start, 1);
        let mut seen = Vec::new();
        for i in 1..=80 {
            hands.touch(Phase::Move, at(start.x + 0.5 * i as f32, start.y), 1);
            hands.frame();
            seen.push(hands.values[OUT]);
        }
        assert!(seen.iter().filter(|x| **x == 0.5).count() >= 2 && seen[79] > 0.53, "{name} {seen:?}");
        assert!(seen.windows(2).all(|two| two[0] <= two[1]), "{name} {seen:?}");
    }
}

/// Looks for turning through steps. Even long names can be chosen without opening. Dragging goes one step at a time and stops at the nearest one
#[test]
fn screen_all_looks_for_turning_through_steps() {
    let names = named(|look| look.suits(&["Low", "High"]) && matches!(look, Look::Dial(_)));
    assert_eq!(names, ["notch", "dock"]);
    for name in names {
        for (theme, zoom) in [(LIGHT, 1.0), (DARK, 1.37)] {
            let mut hands = Hands::new(name, theme, zoom);
            for (param, last) in [(PHASE, 2.0), (6, 3.0)] {
                let (from, by) = if name == "dock" { (at(4.0, 80.0), 90.0) } else { (at(40.0, 49.0), 36.0 * last) };
                let start = hands.place(param, from.x, from.y);
                hands.touch(Phase::Down, start, 1);
                let mut seen = Vec::new();
                for i in 1..=30 {
                    hands.touch(Phase::Move, at(start.x + by * i as f32 / 30.0, start.y), 1);
                    hands.frame();
                    seen.push(hands.values[param]);
                }
                seen.dedup();
                assert_eq!(seen, (0..=last as usize).map(|i| i as f64).collect::<Vec<_>>(), "{name}");
                (0..40).for_each(|_| _ = hands.frame());
                hands.touch(Phase::Up, at(start.x + by, start.y), 1);
                hands.rest();
                assert_eq!(hands.values[param], f64::from(last));
                hands.touch(Phase::Down, start, 2);
                hands.touch(Phase::Up, start, 2);
                assert_eq!(hands.values[param], 0.0);
                hands.rest();
            }
        }
    }
}

/// Every look of a switch goes on when pressed and off when pressed again. Pressed again while it moves, it stops in the shape of the last value
#[test]
fn screen_all_looks_of_a_switch() {
    let names = named(|look| look.suits(&["Off", "On"]));
    assert_eq!(names.len(), 5, "{names:?}");
    for name in names {
        for (theme, zoom) in [(LIGHT, 1.0), (DARK, 1.37)] {
            let mut hands = Hands::new(name, theme, zoom);
            assert_eq!(hands.values[LIMIT], 1.0);
            let spot = hands.place(LIMIT, 12.0, 14.0);
            for (turn, frames) in [600, 600, 4, 9, 2, 600].into_iter().enumerate() {
                hands.touch(Phase::Down, spot, 1);
                (0..3).for_each(|_| _ = hands.frame());
                hands.touch(Phase::Up, spot, 1);
                assert_eq!(hands.values[LIMIT], (turn % 2) as f64, "{name}");
                if frames == 600 { hands.rest() } else { (0..frames).for_each(|_| _ = hands.frame()) }
            }
        }
    }
}

/// A product with `count` knobs, put on pages of 8 automatically or by its maker
pub(super) fn with_pages(count: u32, auto_pages: bool) -> &'static PluginInfo {
    let mut params = SAMPLE.params[..3].to_vec();
    params.extend((0..count).map(|i| match i % 5 {
        4 => ParamInfo { slot: Some(i as usize), ..stepped(100 + i, "x", "Shape", &["Soft", "Hard"]) },
        _ => ParamInfo { unit: "dB", slot: Some(i as usize), ..knob(100 + i, "x", "Drive", 0.0, 24.0, 6.0) },
    }));
    let numbers: Vec<u32> = (0..count).map(|i| 100 + i).chain([MIX, OUTPUT]).collect();
    const NAMES: [&str; 9] = ["Main", "Tone", "Space", "Low", "Mid", "High", "Glue", "Air", "Out"];
    let pages: Vec<PageInfo> = numbers.chunks(8).zip(NAMES).map(|(params, name)| PageInfo { name, params: params.to_vec().leak() }).collect();
    Box::leak(Box::new(PluginInfo { params: params.leak(), pages: pages.leak(), auto_pages, ..SAMPLE }))
}

/// However many knobs, each appears once on some page. Parts do not overlap or stick out of the window. Split only automatically, it is one sheet while it fits
#[test]
fn screen_shows_every_knob() {
    for (count, auto, tabs) in [(1, true, 0), (6, true, 0), (7, true, 0), (11, true, 0), (20, true, 0), (60, true, 8), (6, false, 0), (7, false, 2), (30, false, 4)] {
        let face = Face::standard(with_pages(count, auto));
        assert_eq!(face.tabs.len(), tabs, "{count} knobs");
        let mut seen: Vec<usize> = face.parts.iter().map(|part| part.param).collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..count as usize + 3).collect::<Vec<_>>(), "{count} knobs");
        for (i, a) in face.parts.iter().enumerate() {
            assert!(a.area.x0 >= 27.9 && a.area.x1 <= face.width - 27.9 && a.area.y1 < face.height, "{count} knobs, number {i}, {a:?}");
            for b in &face.parts[..i] {
                let same = a.page.is_none() || b.page.is_none() || a.page == b.page;
                assert!(!same || a.area.x1 <= b.area.x0 || b.area.x1 <= a.area.x0 || a.area.y1 <= b.area.y0 || b.area.y1 <= a.area.y0, "{count} knobs: {a:?} and {b:?}");
            }
        }
        assert!(tabs == 0 || face.tabs.windows(2).all(|two| two[0].1 + two[0].2 + 8.0 < two[1].1), "{:?}", face.tabs);
        assert!(face.width <= 28.0 * 2.0 + 126.0 * 6.0 && (tabs > 0 || face.height <= 672.0), "{count} knobs, {}×{}", face.width, face.height);
    }
}

/// Pressing the name of a page turns to it. Nothing is left unpainted at any frame, and hidden knobs cannot be touched. Moving on with keys turns the page too
#[test]
fn screen_turning_pages() {
    let info = with_pages(30, false);
    for (theme, zoom) in [(LIGHT, 1.0), (DARK, 1.37)] {
        let mut hands = Hands::of("pages", info, theme, zoom);
        let tab = |face: &Face, i: usize| at(28.0 + face.tabs[i].1 + face.tabs[i].2 * 0.5, HEAD + 12.0);
        let first = |face: &Face, page: usize| face.parts.iter().position(|part| part.page == Some(page)).unwrap();
        for page in [2, 0, 1, 3] {
            let to = tab(&hands.screen.face, page);
            hands.touch(Phase::Down, to, 1);
            hands.touch(Phase::Up, to, 1);
            assert!(hands.acts.is_empty());
            // From the 3rd one on, to the next while it is still moving
            (0..if page == 1 { 5 } else { 90 }).for_each(|_| _ = hands.frame());
            if page != 1 {
                assert!(!hands.frame(), "it does not stop");
                let mut fresh = blank(&hands.screen);
                let mut other = Screen::new(info, theme, zoom, &hands.values);
                other.open_at(page);
                other.paint_into(&mut fresh);
                assert!(hands.picture == fresh, "page {page}");
            }
            // At the same place, only the knob of the current page moves
            let part = hands.screen.face.parts[first(&hands.screen.face, page)].clone();
            let spot = at(part.area.x0 + 49.0, part.area.y0 + 49.0);
            hands.touch(Phase::Down, spot, 1);
            hands.touch(Phase::Move, at(spot.x, spot.y - 20.0), 1);
            hands.touch(Phase::Up, at(spot.x, spot.y - 20.0), 1);
            assert!(hands.acts.len() == 3 && hands.acts[0] == Act::Grab(part.param), "{:?}", hands.acts);
            hands.acts.clear();
        }
        let count = hands.screen.face.parts.len();
        for i in 0..count {
            assert!(hands.screen.key(Key::Tab, false, &mut hands.acts) && hands.screen.key(Key::End, false, &mut hands.acts));
            let part = &hands.screen.face.parts[i];
            let spot = at(part.area.x0 + 20.0, part.area.y0 + 15.0);
            (0..90).for_each(|_| _ = hands.frame());
            assert_eq!(hands.screen.face.hit(hands.screen.page(), spot, 0.0), Some(i), "the part chosen with keys is not on the page that is shown");
        }
    }
}

/// An open list hides the names of the pages too. In two products that differ only in those names, the picture with the list open is the same
#[test]
fn screen_open_list_hides_the_names_of_the_pages() {
    const MANY: &[&str] = &["One", "Two", "Three", "Four", "Five", "Six", "Seven"];
    let open = |names: [&'static str; 2]| {
        let plain = with_pages(7, false);
        let mut params = plain.params.to_vec();
        params[3] = ParamInfo { slot: Some(0), ..stepped(100, "x", "Shape", MANY) };
        let pages: Vec<PageInfo> = plain.pages.iter().zip(names).map(|(page, name)| PageInfo { name, params: page.params }).collect();
        let info = Box::leak(Box::new(PluginInfo { params: params.leak(), pages: pages.leak(), ..*plain }));
        let mut hands = Hands::of("pages", info, LIGHT, 1.0);
        let closed = hands.picture.clone();
        let spot = hands.place(3, 20.0, 15.0);
        hands.touch(Phase::Down, spot, 1);
        hands.touch(Phase::Up, spot, 1);
        (0..90).for_each(|_| _ = hands.frame());
        (closed, hands.picture)
    };
    let ((closed, opened), (other_closed, other_opened)) = (open(["Main", "Tone"]), open(["Wide", "Echo"]));
    assert!(closed != other_closed && closed != opened);
    assert!(opened == other_opened, "the name of a page is left on top of the list");
}

/// The estimate of where a line falls (span) does not miss a single pixel
#[test]
fn screen_no_place_where_a_line_falls_is_missed() {
    let lines = [(at(61.3, 58.0), 46.0, 6.5), (at(60.0, 60.0), 55.5, 1.2), (at(70.0, 40.0), 9.0, 13.0), (at(64.0, 64.0), 3.0, 8.0)];
    for (center, r, thick) in lines {
        for to in [0.02, 0.5, 1.0] {
            let pen = Line::ring(center, r, 0.0, to, thick).pen();
            let mut some = 0;
            for y in 0..128 {
                let mut all = [0.0; 128];
                pen.row(0.5, y as f32 + 0.5, &mut all);
                for from in (0..128).step_by(16) {
                    let span = pen.span(from, from + 16, y as f32 + 0.5);
                    assert!(span.start >= from && span.end <= from + 16);
                    let lost = (from..from + 16).filter(|x| !span.contains(x) && all[*x] > 0.0).count();
                    assert_eq!(lost, 0, "radius {r}, row {y}, from {from}");
                    some += span.len();
                }
            }
            assert!(some < 128 * 128 / 2);
        }
    }
}

/// For looking with your own eyes. Run it with a folder in VOLUND_LOOK, and it puts pictures of the parts moving there, 60 for each second
#[test]
#[ignore = "makes pictures to look at"]
fn screen_watch_the_movement() {
    let Ok(folder) = std::env::var("VOLUND_LOOK") else { return };
    // Time (seconds), knob, value
    let script = [
        (0.5, 5, 1.0), (1.1, 5, 0.0), (1.7, 5, 1.0), (2.5, 8, 1.0), (3.0, 8, 2.0), (3.6, 8, 0.0), (4.3, 7, 0.0), (4.9, 7, 1.0),
        (5.6, 3, 0.72), (6.1, 4, 0.35), (6.6, 2, 0.8), (6.9, 1, 0.45), (7.5, 0, 1.0), (8.2, 0, 0.0),
        (8.7, 5, 0.0), (8.7, 8, 2.0), (8.7, 3, 0.25), (8.7, 4, 0.86), (8.7, 2, 0.5), (8.7, 1, 1.0), (9.3, 8, 0.0),
    ];
    for (name, theme) in [("light", LIGHT), ("dark", DARK)] {
        let mut values = defaults(&SAMPLE);
        let mut screen = Screen::new(&SAMPLE, theme, 2.0, &values);
        let mut picture = blank(&screen);
        let mut data = Vec::new();
        for frame in 0..612 {
            let now = f64::from(frame) / 60.0;
            for (_, i, to) in script.iter().filter(|(time, ..)| (time * 60.0_f64).round() as i32 == frame) {
                values[*i] = *to;
            }
            assert!(now < 11.0);
            screen.step(&values, FRAME);
            screen.paint_into(&mut picture);
            data.extend(picture.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
        }
        std::fs::write(format!("{folder}/{name}.rgb"), data).unwrap();
        println!("{name} {}×{}", screen.width, screen.height);
    }
}

/// For looking at the speed. From changing one value until what changed is painted again
#[test]
#[ignore = "measures the speed"]
fn screen_speed_of_a_movement() {
    for zoom in [1.0_f32, 2.0] {
        for (name, i, by) in [("knob and number", 3, 0.004), ("knob and number, by a lot", 3, 0.13), ("choice", 5, 1.0), ("switch", 7, 1.0)] {
            let mut values = defaults(&SAMPLE);
            let mut screen = Screen::new(&SAMPLE, LIGHT, zoom, &values);
            let mut picture = blank(&screen);
            screen.paint_into(&mut picture);
            let (mut times, mut tiles) = (Vec::new(), 0);
            for _ in 0..4000 {
                values[i] = (values[i] + by) % if by == 1.0 { 2.0 } else { 1.0 };
                let start = std::time::Instant::now();
                screen.step(&values, 1.0); // in 1 second, the movement ends
                tiles += screen.paint_into(&mut picture);
                times.push(start.elapsed().as_secs_f64() * 1.0e6);
            }
            times.sort_by(f64::total_cmp);
            println!("{zoom}x {name}: median {:.1} µs, 99 % {:.1} µs, {} tiles", times[2000], times[3960], tiles / 4000);
        }
    }
}
