//! Buttons in the window: layout, pressing, holding, progress, keys, and all the way to the sound (docs/spec.md 5.5 and 11.1)

use super::press::{ACTIONS, Louder, SHORT};
use super::view::SAMPLE;
use super::*;
use crate::glue::ActionInfo;
use crate::runtime::core::make;
use crate::runtime::instance::{Instance, Product};
use crate::runtime::wire::News;
use crate::view::beat::{self, Beat, Look};
use super::rest::every_order;
use crate::view::button::{Button, Do, Feel, Push, Turn, next};
use crate::view::hand::Hand;
use crate::view::canvas::{Canvas, Shape, TILE};
use crate::view::line::{Area, Point, at};
use crate::view::parts::Face;
use crate::view::piece::{Key, Phase, Touch};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::{DARK, LIGHT, NAME, Sheet, Theme};

pub(super) const NAMES: [&str; 8] = ["Learn", "Clear", "Tap", "Capture Room Noise", "Freeze", "Reset Peak Hold", "Undo", "Randomize"];

/// Adds `count` buttons to the sample. Every other one is a hold. The looks run in order from `look`, two buttons to each
fn dressed(plain: &'static PluginInfo, count: usize, look: usize) -> &'static PluginInfo {
    let action = |i: usize| ActionInfo { id: NAMES[i], name: NAMES[i], help: "", slot: i, look: beat::ALL[(look + i / 2) % beat::ALL.len()], feel: if i % 2 == 1 { Feel::Hold } else { Feel::Press } };
    let actions = (0..count).map(action).collect::<Vec<_>>().leak();
    Box::leak(Box::new(PluginInfo { actions, ..*plain }))
}
fn with(plain: &'static PluginInfo, count: usize) -> &'static PluginInfo {
    dressed(plain, count, 0)
}

struct Desk {
    screen: Screen,
    values: Vec<f64>,
    from: Point,
}
impl Desk {
    fn new(count: usize) -> Self {
        Desk::of(with(&SAMPLE, count))
    }
    fn of(info: &'static PluginInfo) -> Self {
        let values: Vec<f64> = info.params.iter().map(ParamInfo::default_host).collect();
        Desk { screen: Screen::new(info, LIGHT, 1.0, &values), values, from: at(0.0, 0.0) }
    }
    fn touch(&mut self, phase: Phase, p: Point) {
        if phase == Phase::Down {
            self.from = p;
        }
        let mut acts = Vec::new();
        self.screen.touch(&Touch { phase, at: p, from: self.from, turn: at(0.0, 0.0), taps: 1, fine: false }, &mut acts);
        assert!(acts.iter().all(|act| !matches!(act, Act::Press(_))), "presses are handed over together, through presses()");
    }
    /// What was decided so far
    fn presses(&mut self) -> Vec<usize> {
        self.screen.presses().collect()
    }
    /// Moves on by 1/60 of a second at a time. Returns how long it kept moving
    fn wait(&mut self, seconds: f32) -> f32 {
        let mut moved = 0.0;
        for i in 0..(seconds * 60.0).round() as usize {
            if self.screen.step(&self.values, 1.0 / 60.0) {
                moved = (i + 1) as f32 / 60.0;
            }
        }
        moved
    }
    fn middle(&self, button: usize) -> Point {
        let area = self.screen.face.buttons[button].area;
        at((area.x0 + area.x1) * 0.5, (area.y0 + area.y1) * 0.5)
    }
    fn picture(&mut self) -> Vec<u32> {
        let mut to = vec![0; self.screen.width * self.screen.height];
        self.screen.canvas.spoil_all();
        self.screen.paint_into(&mut to);
        to
    }
    /// Delivers the progress shown by the product to the window
    fn show(&mut self, button: usize, values: &[f32]) {
        let mut news = News { rate: 48000.0, ..News::default() };
        news.shown = (0..self.screen.face.buttons.len()).map(|i| if i == button { values.to_vec() } else { vec![0.0; values.len()] }).collect();
        self.screen.hear(&news);
    }
}

pub(super) const PUSHES: [Push; 4] = [Push::Rest, Push::Down, Push::Filling, Push::Alone];
pub(super) const TURNS: [Turn; 7] = [Turn::Down, Turn::Enter, Turn::Wait, Turn::Up, Turn::Lost, Turn::Full, Turn::Done];

#[test]
fn button_promises_of_the_table() {
    for (push, feel, turn) in PUSHES.iter().flat_map(|p| [Feel::Press, Feel::Hold, Feel::Either].map(|f| (*p, f))).flat_map(|(p, f)| TURNS.map(|t| (p, f, t))) {
        let (to, act) = next(push, feel, turn);
        let what = format!("{feel:?}: {push:?}, {turn:?} → {to:?}, {act:?}");
        let fires = matches!(act, Do::Tap | Do::Fire | Do::Complete);
        assert!(!fires || to == Push::Rest, "once it counts, it is let go. It never counts twice in a row: {what}");
        assert!(!fires || push != Push::Rest || turn == Turn::Enter, "it does not count without a press: {what}");
        assert!(!fires || !matches!(turn, Turn::Lost | Turn::Done | Turn::Down | Turn::Wait), "only letting go, Enter and holding to the end count: {what}");
        assert!(!(fires && feel == Feel::Hold) || turn == Turn::Full, "a hold only counts when held to the end: {what}");
        assert!(turn != Turn::Lost || to == Push::Rest, "when it is taken away, it is let go: {what}");
        assert!(turn != Turn::Done || to == push, "a press does not vanish when the work of the product ends: {what}");
        assert!(!matches!(turn, Turn::Up | Turn::Wait) || push != Push::Alone || to == push, "a hold started with Enter has nothing to do with the finger: {what}");
    }
}

/// What to make happen
#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Down,
    Out,
    Up,
    UpOut,
    Leave,
    Enter,
    /// Wait a little
    Short,
    /// Wait until a hold counts
    Long,
    /// The work of the product ends
    Done,
}
const EVENTS: [Event; 9] = [Event::Down, Event::Out, Event::Up, Event::UpOut, Event::Leave, Event::Enter, Event::Short, Event::Long, Event::Done];

/// In whatever order it is pressed, exactly the presses count, and in the end it always comes to rest on the first picture
#[test]
fn button_in_every_order_counts_exactly_what_was_pressed() {
    for feel in [Feel::Press, Feel::Hold] {
        let area = Area { x0: 0.0, y0: 0.0, x1: 98.0, y1: 38.0 };
        let mut button = Button::new("Learn", &beat::LAP, feel, area);
        // Whether the finger is pressing, or a hold started with Enter is going on
        let (mut finger, mut alone) = (false, false);
        for (n, event) in every_order(&EVENTS, 5).into_iter().enumerate() {
            let (p, out) = (at(40.0, 20.0), at(40.0, -90.0));
            let mut fired = 0;
            let mut touch = |phase, at| fired += usize::from(button.touch(&Touch { phase, at, from: p, turn: at, taps: 1, fine: false }));
            let mut want = 0;
            match event {
                Event::Down => {
                    touch(Phase::Down, p);
                    (finger, alone) = (true, false);
                }
                Event::Out => {
                    touch(Phase::Move, out);
                    (finger, alone) = (false, false);
                }
                Event::UpOut => {
                    touch(Phase::Up, out);
                    (finger, alone) = (false, false);
                }
                Event::Leave => {
                    touch(Phase::Leave, p);
                    (finger, alone) = (false, false);
                }
                Event::Up => {
                    touch(Phase::Up, p);
                    want = usize::from(std::mem::take(&mut finger) && feel == Feel::Press);
                }
                Event::Enter => {
                    fired += usize::from(button.enter());
                    if !finger && !alone {
                        (want, alone) = (usize::from(feel == Feel::Press), feel == Feel::Hold);
                    }
                }
                Event::Short | Event::Long => {
                    let seconds = if event == Event::Short { 0.05 } else { 1.2 };
                    for _ in 0..(seconds * 60.0) as usize {
                        fired += usize::from(button.step(1.0 / 60.0).1);
                    }
                    if feel == Feel::Hold && event == Event::Long {
                        want = usize::from(std::mem::take(&mut finger) || std::mem::take(&mut alone));
                    }
                }
                Event::Done => button.hear(&[1.0, 0.0]),
            }
            assert_eq!(fired, want, "{feel:?}, number {n}, {event:?}");
        }
        button.leave();
        (0..240).for_each(|_| _ = button.step(1.0 / 60.0));
        assert_eq!(button.step(1.0 / 60.0), (false, false), "{feel:?}: it does not stop");
    }
}

/// They line up with the columns of the knobs, inside the window, without overlapping anything else
#[test]
fn button_layout() {
    for count in 1..=8 {
        let info = with(&SAMPLE, count);
        let (plain, face) = (Face::standard(&SAMPLE), Face::standard(info));
        assert_eq!((face.width, face.buttons.len()), (plain.width, count), "the window does not get wider for buttons");
        assert!(face.height >= plain.height && Face::standard(with(&SAMPLE, 0)).height == plain.height);
        let areas: Vec<_> = face.parts.iter().map(|part| part.area).chain(face.buttons.iter().map(|press| press.area)).collect();
        for (i, a) in areas.iter().enumerate() {
            assert!(a.x0 >= 0.0 && a.y0 >= 0.0 && a.x1 <= face.width && a.y1 <= face.height, "number {i} with {count}");
            assert!(areas[..i].iter().all(|b| a.x1 <= b.x0 || b.x1 <= a.x0 || a.y1 <= b.y0 || b.y1 <= a.y0), "number {i} with {count} overlaps");
        }
        for button in &face.buttons {
            assert!(plain.parts.iter().any(|part| part.area.x0 == button.area.x0), "not in line with the columns of the knobs");
        }
    }
    // If there is room to the right of the choices, it goes there and the window gets no taller. The line under the name and the bottom edge align
    let params: &'static [ParamInfo] = SAMPLE.params.iter().filter(|p| !["room", "limit", "phase"].contains(&p.id)).cloned().collect::<Vec<_>>().leak();
    let few: &'static PluginInfo = Box::leak(Box::new(PluginInfo { params, ..SAMPLE }));
    let (plain, one, two) = (Face::standard(few), Face::standard(with(few, 1)), Face::standard(with(few, 4)));
    let shape = one.parts.iter().find(|part| few.params[part.param].id == "shape").unwrap().area;
    assert_eq!((one.height, one.buttons[0].area.y1), (plain.height, shape.y0 + 32.0));
    assert!(one.buttons[0].area.x0 >= shape.x1 && two.height > plain.height && two.buttons[0].area.x0 == shape.x0);
}

/// Press and let go: once. Letting go outside or having it taken away calls it off. In every look the press shows, and the first picture comes back
#[test]
fn button_press_and_let_go_counts_once() {
    (0..beat::ALL.len()).for_each(tap);
}
fn tap(look: usize) {
    let &Look { name, life, .. } = beat::ALL[look];
    let mut desk = Desk::of(dressed(&SAMPLE, 4, look));
    let p = desk.middle(0);
    let still = desk.picture();
    desk.touch(Phase::Down, p);
    assert_eq!(desk.presses(), []);
    assert!(desk.wait(0.05) > 0.0 && desk.picture() != still, "{name}: the press does not show at once");
    assert!(desk.wait(2.0) < 0.5, "{name}: it keeps drawing even while held still");
    desk.touch(Phase::Up, p);
    assert_eq!(desk.presses(), [0]);
    desk.wait(0.05);
    assert!(desk.picture() != still, "{name}: letting go does not show");
    let moved = desk.wait(3.0);
    assert!(moved < life + 0.05 && desk.picture() == still, "{name}: after {moved} seconds the first picture is still not back");
    // Even when pressed and let go within the same frame, the press shows
    desk.touch(Phase::Down, p);
    desk.touch(Phase::Up, p);
    desk.wait(0.05);
    assert!(desk.picture() != still && desk.presses() == [0] && desk.wait(3.0) < life + 0.1 && desk.picture() == still, "{name}");
    for out in [Phase::Up, Phase::Leave] {
        desk.touch(Phase::Down, p);
        desk.wait(0.1);
        desk.touch(Phase::Move, at(p.x, p.y - 80.0));
        desk.touch(out, at(p.x, p.y - 80.0));
        assert!(desk.wait(3.0) < life + 0.05 && desk.presses().is_empty() && desk.picture() == still, "{name}");
    }
    // Presses in quick succession all arrive too
    (0..5).for_each(|_| {
        desk.touch(Phase::Down, p);
        desk.touch(Phase::Up, p);
    });
    assert_eq!(desk.presses(), [0; 5]);
}

/// Held to the end, it counts once, before letting go
#[test]
fn button_hold() {
    (0..beat::ALL.len()).for_each(hold);
}
fn hold(look: usize) {
    let &Look { name, life, .. } = beat::ALL[look];
    let mut desk = Desk::of(dressed(&SAMPLE, 4, look));
    let p = desk.middle(1);
    let still = desk.picture();
    desk.touch(Phase::Down, p);
    desk.wait(0.8);
    assert_eq!(desk.presses(), [], "too early");
    desk.touch(Phase::Up, p);
    assert!(desk.wait(3.0) < life.max(1.0) + 0.05 && desk.presses().is_empty() && desk.picture() == still, "{name}: when called off halfway, it goes back");
    desk.touch(Phase::Down, p);
    desk.wait(1.0);
    assert_eq!(desk.presses(), [1]);
    desk.wait(3.0);
    desk.touch(Phase::Up, p);
    assert!(desk.wait(3.0) < 1.0 && desk.presses().is_empty() && desk.picture() == still, "{name}: held on and on, it counts only once");
    // Moving outside while holding calls it off
    desk.touch(Phase::Down, p);
    desk.wait(0.5);
    desk.touch(Phase::Move, at(p.x, p.y - 80.0));
    desk.wait(2.0);
    assert!(desk.presses().is_empty());
}

/// The progress shown by the product can be seen in the picture. In every look each step gives another picture, and at the end it goes back
#[test]
fn button_progress_shows_in_every_look() {
    for (look, &Look { name, .. }) in beat::ALL.iter().enumerate() {
        let mut desk = Desk::of(dressed(&SAMPLE, 1, look));
        let still = desk.picture();
        let mut seen = vec![still.clone()];
        for part in [0.1, 0.3, 0.5, 0.7, 0.9] {
            desk.show(0, &[part]);
            assert!(desk.wait(1.0) < 0.6, "{name}: it keeps moving even after it arrived");
            let now = desk.picture();
            let far = |a: &[u32]| a.iter().zip(&now).filter(|(a, b)| (**a & 0xff).abs_diff(**b & 0xff) > 0x60).count();
            assert!(seen.iter().all(|before| far(before) > 25), "{name}: it does not show that it got to {part}");
            seen.push(now);
        }
        desk.show(0, &[1.0, 0.0]);
        assert!(desk.wait(3.0) > 0.2 && desk.picture() == still, "{name}");
    }
}

/// The picture does not jump. Just before and after the clock switches, it is the same. What sticks out does not reach the next column
#[test]
fn button_movement_is_joined() {
    let area = Area { x0: 40.0, y0: 40.0, x1: 138.0, y1: 76.0 };
    let picture = |look: &Look, beat: &Beat, theme: Theme| {
        let mut canvas = Canvas::new(180, 116, theme.ground);
        let mut sheet = Sheet::new(&theme, 1.0);
        (look.draw)(beat, "Learn", &mut sheet);
        canvas.show(0, sheet.out);
        let mut out = vec![0_u32; 180 * 116];
        canvas.paint(|tile| (0..tile.height).for_each(|y| out[(tile.y + y) * 180 + tile.x..][..tile.width].copy_from_slice(&tile.pixels[y * TILE..][..tile.width])));
        out
    };
    // The sum of the differences in brightness (one pixel of pure black against pure white is 1)
    let far = |a: &[u32], b: &[u32]| a.iter().zip(b).map(|(a, b)| (a & 0xff).abs_diff(b & 0xff) as f32 / 255.0).sum::<f32>();
    let mut bad = Vec::new();
    for &look in beat::ALL {
        let &Look { name, life, .. } = look;
        for (theme, from) in [(LIGHT, at(52.0, 50.0)), (DARK, at(89.0, 58.0)), (LIGHT, at(131.0, 70.0))] {
            let still = Beat { from, ..Beat::still(area) };
            let down = Beat { held: 0.12, ..still };
            let draw = |beat: Beat| picture(look, &beat, theme);
            let rest = draw(still);
            let mut check = |what: &str, a: Vec<u32>, b: Vec<u32>, most: f32| {
                let gap = far(&a, &b);
                if gap > most {
                    bad.push(format!("{name}: {what}, the picture jumps by {gap:.1}"));
                }
            };
            check("at the moment of the press", rest.clone(), draw(Beat { held: 1.0e-4, ..still }), 2.0);
            check("at the moment of letting go", draw(down), draw(Beat { gone: 0.0, fired: true, ..down }), 12.0);
            check("at the moment of calling it off", draw(down), draw(Beat { gone: 0.0, ..down }), 2.0);
            check("at the end of the movement", draw(Beat { gone: life, fired: true, ..down }), rest.clone(), 40.0);
            check("at the end of calling it off", draw(Beat { gone: life, ..down }), rest.clone(), 2.0);
            check("at the start of the progress", rest.clone(), draw(Beat { way: 1.0e-4, ..still }), 6.0);
            check("at the start of a hold", draw(down), draw(Beat { way: 1.0e-4, hold: true, ..down }), 6.0);
            check("at the end after it is done", draw(Beat { full: 1.0, ..still }), rest.clone(), 12.0);
            // At any time, at most 22 pixels outside the button (the next column is 28 pixels away)
            let ways = (0..40).map(|i| i as f32 / 40.0);
            let all = ways.clone().map(|t| Beat { held: t * 0.2, ..still }).chain(ways.clone().map(|t| Beat { gone: t * life, fired: true, ..down })).chain(ways.clone().map(|t| Beat { way: t, hold: true, ..down })).chain(ways.map(|t| Beat { full: t, ..still }));
            for beat in all {
                let ground = u32::from_be_bytes([0, theme.ground[0], theme.ground[1], theme.ground[2]]) & 0xff;
                for (i, x) in draw(beat).into_iter().enumerate().filter(|(_, x)| (x & 0xff).abs_diff(ground) > 8) {
                    let p = at((i % 180) as f32 + 0.5, (i / 180) as f32 + 0.5);
                    if !area.grown(22.0).has(p) {
                        bad.push(format!("{name}: sticks out as far as {p:?} ({x:x}). {beat:?}"));
                        break;
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Even a long name does not go outside the edge
#[test]
fn button_long_names() {
    let area = Area { x0: 40.0, y0: 40.0, x1: 138.0, y1: 76.0 };
    let names = ["Learn", "Capture Room Noise", "Automatic Gain Compensation Mode", "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW", "i"];
    let (wide, high) = (180 * names.len(), 116 * beat::ALL.len());
    let mut out = vec![0_u32; wide * high];
    for (row, look) in beat::ALL.iter().enumerate() {
        for (column, name) in names.iter().enumerate() {
            let mut canvas = Canvas::new(180, 116, LIGHT.ground);
            let mut sheet = Sheet::new(&LIGHT, 1.0);
            (look.draw)(&Beat::still(area), name, &mut sheet);
            // the text does not shrink to a size that cannot be read
            for shape in &sheet.out {
                if let Shape::Text { how, .. } = &shape.shape {
                    assert!(how.size >= NAME.size * 0.75, "{}: {name} {}", look.name, how.size);
                }
            }
            canvas.show(0, sheet.out);
            canvas.paint(|tile| {
                for y in 0..tile.height {
                    for x in 0..tile.width {
                        let (px, py, color) = (tile.x + x, tile.y + y, tile.pixels[y * TILE + x]);
                        out[(row * 116 + py) * wide + column * 180 + px] = color;
                        assert!(color & 0xff > 0xf0 || area.grown(3.0).has(at(px as f32 + 0.5, py as f32 + 0.5)), "{}: {name}", look.name);
                    }
                }
            });
        }
    }
    if let Ok(path) = std::env::var("VOLUND_SEE") {
        let bytes: Vec<u8> = out.iter().flat_map(|x| x.to_be_bytes().into_iter().skip(1)).collect();
        std::fs::write(path, [format!("P6 {wide} {high} 255\n").into_bytes(), bytes].concat()).unwrap();
    }
}

/// It moves differently depending on where it is pressed
#[test]
fn button_moves_differently_by_where_it_is_pressed() {
    let same: Vec<&str> = (0..beat::ALL.len())
        .filter(|&look| {
            let [left, right] = [-30.0, 30.0].map(|x| {
                let mut desk = Desk::of(dressed(&SAMPLE, 1, look));
                let p = desk.middle(0);
                desk.touch(Phase::Down, at(p.x + x, p.y));
                desk.wait(0.025);
                desk.picture()
            });
            left == right
        })
        .map(|look| beat::NAMES[look])
        .collect();
    assert_eq!(same, ["strike", "curl", "shut"], "these 3 move from the middle");
}

/// In the standard look the progress becomes the line of the rim. At rest nothing is drawn again, and at the end the first picture comes back
#[test]
fn button_progress() {
    let mut desk = Desk::new(4);
    let still = desk.picture();
    let ink = |picture: &[u32]| picture.iter().filter(|&&x| x & 0xff < 0x60).count();
    let mut before = ink(&still);
    for part in [0.25, 0.5, 0.75, 1.0] {
        desk.show(0, &[part - 0.1, part]);
        assert!(desk.wait(1.0) < 0.5, "it keeps moving even after it arrived");
        let now = ink(&desk.picture());
        assert!(now > before + 80, "{part}: the line does not grow ({before} → {now})");
        before = now;
    }
    // Even when it goes up to 1 and back to 0 within the same frame, it shows that it is done
    desk.show(0, &[0.0]);
    let done = desk.wait(0.05) > 0.0 && ink(&desk.picture()) > before;
    assert!(done && desk.wait(2.0) < 1.05 && desk.picture() == still);
    desk.show(0, &[0.9, 1.0, 0.0]);
    desk.wait(0.05);
    assert!(ink(&desk.picture()) > before && desk.wait(2.0) < 1.05 && desk.picture() == still);
    // When it stops halfway, the line only shrinks
    desk.show(0, &[0.5]);
    desk.wait(1.0);
    let half = ink(&desk.picture());
    desk.show(0, &[0.0]);
    desk.wait(0.05);
    assert!(ink(&desk.picture()) < half && desk.wait(2.0) < 1.05 && desk.picture() == still);
    for odd in [f32::NAN, f32::INFINITY, -1.0, 7.0] {
        desk.show(1, &[odd]);
        assert!(desk.wait(2.0) < 1.05, "{odd}");
    }
}

/// Even when the work of the product ends in the middle of a press, that press does not vanish
#[test]
fn button_pressed_just_as_the_work_ends_still_arrives() {
    let mut desk = Desk::new(2);
    for (button, seconds) in [(0, 0.05), (1, 1.0)] {
        let p = desk.middle(button);
        desk.show(button, &[1.0]);
        desk.wait(1.0);
        desk.touch(Phase::Down, p);
        desk.show(button, &[0.0]);
        desk.wait(seconds);
        desk.touch(Phase::Up, p);
        assert_eq!(desk.presses(), [button]);
        desk.wait(3.0);
    }
}

/// It can be pressed with keys alone. A hold starts with Enter and is called off with Escape
#[test]
fn button_keys() {
    let mut desk = Desk::new(2);
    let key = |desk: &mut Desk, key| desk.screen.key(key, false, &mut Vec::new());
    let parts = desk.screen.face.parts.len();
    (0..=parts).for_each(|_| assert!(key(&mut desk, Key::Tab)));
    let marked = desk.picture();
    assert!(key(&mut desk, Key::Enter));
    assert_eq!(desk.presses(), [0]);
    assert!(!key(&mut desk, Key::Up) && !key(&mut desk, Key::Char('5')) && !key(&mut desk, Key::Char(' ')), "keys it does not use go back to the host");
    desk.wait(2.0);
    assert!(desk.picture() == marked);
    assert!(key(&mut desk, Key::Tab) && key(&mut desk, Key::Enter));
    desk.wait(0.5);
    assert!(key(&mut desk, Key::Escape));
    desk.wait(2.0);
    assert!(desk.presses().is_empty() && !key(&mut desk, Key::Enter), "Escape takes the mark away too");
    (0..parts + 2).for_each(|_| assert!(key(&mut desk, Key::Tab)));
    assert!(key(&mut desk, Key::Enter));
    desk.wait(1.0);
    assert_eq!(desk.presses(), [1]);
    assert!(key(&mut desk, Key::Tab) && !key(&mut desk, Key::End), "after that, the row with the name of the sound");
    assert!(key(&mut desk, Key::Tab) && key(&mut desk, Key::End), "and back to the first knob");
}

/// Even touched at random, the number of presses matches the number that count, and in the end it rests on the first picture
#[test]
fn button_touched_at_random() {
    let mut dice = Dice(35);
    let mut desk = Desk::new(8);
    desk.wait(1.0);
    let still = desk.picture();
    let mut all = 0;
    for _ in 0..4000 {
        // only around the buttons. Knobs and lists are covered by other tests
        let (mid, away) = (desk.middle(dice.below(8)), if dice.unit() < 0.2 { 90.0 } else { 12.0 });
        let p = at(mid.x + (dice.unit() as f32 - 0.5) * away, mid.y + (dice.unit() as f32 - 0.5) * away);
        let phase = [Phase::Down, Phase::Move, Phase::Move, Phase::Up, Phase::Up, Phase::Leave, Phase::Over][dice.below(7)];
        if desk.screen.hand() != Hand::Idle || phase == Phase::Over || (phase == Phase::Down && desk.screen.face.button(0, p, 6.0).is_some()) {
            desk.touch(phase, p);
        }
        if dice.unit() < 0.3 {
            desk.show(dice.below(8), &[dice.unit() as f32]);
        }
        desk.wait(dice.unit().powi(3) as f32 * 1.4);
        let presses = desk.presses();
        assert!(presses.len() <= 2, "{presses:?}");
        all += presses.len();
    }
    assert!(all > 40, "{all}");
    desk.touch(Phase::Leave, at(0.0, 0.0));
    (0..8).for_each(|i| desk.show(i, &[0.0]));
    desk.wait(3.0);
    assert!(desk.presses().is_empty() && desk.picture() == still);
}

/// What is pressed in the window reaches the product as it plays, exactly as many times as it was pressed. Also what was pressed before the start
#[test]
fn button_reaches_the_sound() {
    let (it, mut stage) = Instance::new(Product { info: &SHORT, create: make::<Louder> });
    it.press(0);
    assert!(it.activate(&mut stage, 48000.0));
    let mut play = |it: &Instance| {
        let (input, mut out) = ([1.0_f32; 320], [0.0_f32; 320]);
        let (from, to) = ([input.as_ptr(); 2], [out.as_mut_ptr(); 2]);
        stage.begin(it, 320);
        // SAFETY: all have the same length and do not move until this function is over
        let io = unsafe { crate::runtime::engine::Io::new(&from, &[], &to) };
        assert_eq!(stage.run(&io, 0, 320), 320);
        stage.end(it);
        out[319]
    };
    assert!((play(&it) - 0.1).abs() < 1e-6, "what was pressed before the start");
    (0..3).for_each(|_| it.press(0));
    assert!((play(&it) - 0.4).abs() < 1e-6);
    assert!((play(&it) - 0.4).abs() < 1e-6, "it arrived twice");
    it.press(1);
    assert_eq!(play(&it), 0.0);
    assert_eq!((ACTIONS.len(), SHORT.actions.len()), (2, 2));
}
