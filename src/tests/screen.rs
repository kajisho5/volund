//! What the contents of the window do when touched and with keys. No window of the OS is used

use super::view::SAMPLE;
use crate::glue::{Curve, ParamInfo, PluginInfo};
use crate::tests::{INFO, OFF_ON, info, stepped};
use crate::view::hand::Hand;
use crate::view::line::{Point, at};
use crate::view::parts::{Face, Kind};
use crate::view::piece::{Key, Phase, Touch};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::{DARK, LIGHT};

/// The window, and the values on the side of the host
struct Desk {
    screen: Screen,
    values: Vec<f64>,
    acts: Vec<Act>,
    from: Point,
}
impl Desk {
    fn new(info: &'static PluginInfo) -> Self {
        let values: Vec<f64> = info.params.iter().map(ParamInfo::default_host).collect();
        Desk { screen: Screen::new(info, LIGHT, 1.0, &values), values, acts: Vec::new(), from: at(0.0, 0.0) }
    }
    fn touch(&mut self, phase: Phase, p: Point, turn: Point, taps: u32, fine: bool) {
        if phase == Phase::Down {
            self.from = p;
        }
        self.screen.touch(&Touch { phase, at: p, from: self.from, turn, taps, fine }, &mut self.acts);
        self.follow();
    }
    fn key(&mut self, key: Key) -> bool {
        self.key_as(key, false)
    }
    fn key_as(&mut self, key: Key, fine: bool) -> bool {
        let used = self.screen.key(key, fine, &mut self.acts);
        self.follow();
        used
    }
    /// Grab, turn and let go must always come in the right order
    fn follow(&mut self) {
        let mut held: Option<usize> = None;
        for act in &self.acts {
            match *act {
                Act::Grab(i) => assert!(held.replace(i).is_none()),
                Act::Turn(i, x) => {
                    assert_eq!(held, Some(i));
                    self.values[i] = x;
                }
                Act::Free(i) => assert_eq!(held.take(), Some(i)),
                Act::Press(_) => unreachable!("the sample has no buttons"),
                Act::Play(..) => unreachable!("the sample has no keyboard"),
                Act::Fill => unreachable!("only the window hands over sounds"),
            }
        }
        if held.is_none() {
            self.acts.clear();
        }
    }
    fn click(&mut self, p: Point) {
        self.touch(Phase::Down, p, at(0.0, 0.0), 1, false);
        self.touch(Phase::Up, p, at(0.0, 0.0), 1, false);
    }
    fn wheel(&mut self, p: Point, down: f32, fine: bool) {
        self.touch(Phase::Wheel, p, at(0.0, down), 0, fine);
    }
    fn settle(&mut self) {
        for _ in 0..200 {
            if !self.screen.step(&self.values, 1.0 / 60.0) {
                return;
            }
        }
        panic!("it does not stop");
    }
    fn type_in(&mut self, text: &str) {
        text.chars().for_each(|c| assert!(self.key(Key::Char(c))));
    }
}
fn index(info: &PluginInfo, id: &str) -> usize {
    info.params.iter().position(|p| p.id == id).unwrap()
}
/// The middle of a part. For a knob, the middle of the ring
fn spot(info: &'static PluginInfo, id: &str) -> Point {
    let face = Face::standard(info);
    let part = face.parts.iter().find(|part| part.param == index(info, id)).unwrap();
    at((part.area.x0 + part.area.x1) * 0.5, part.area.y0 + if part.kind == Kind::Knob { 49.0 } else { 15.0 })
}

#[test]
fn touch_dragging_a_knob() {
    let mut desk = Desk::new(&SAMPLE);
    let (drive, p) = (index(&SAMPLE, "drive"), spot(&SAMPLE, "drive"));
    let start = desk.values[drive];
    desk.touch(Phase::Down, p, at(0.0, 0.0), 1, false);
    assert_eq!(desk.acts, [Act::Grab(drive)]);
    desk.touch(Phase::Move, at(p.x + 10.0, p.y - 30.0), at(0.0, 0.0), 1, false);
    assert!((desk.values[drive] - start - 0.2).abs() < 1e-9);
    desk.touch(Phase::Move, at(p.x + 10.0, p.y - 50.0), at(0.0, 0.0), 1, true);
    assert!((desk.values[drive] - start - 0.2125).abs() < 1e-9, "in fine steps with Shift");
    // While you move it yourself, an old value that comes back late does not pull it back
    let old = vec![0.0; desk.values.len()];
    desk.screen.step(&old, 0.01);
    desk.touch(Phase::Move, at(p.x + 10.0, p.y - 70.0), at(0.0, 0.0), 1, false);
    assert!((desk.values[drive] - start - 0.3125).abs() < 1e-9);
    // Dragged past the end and back, it starts back at once
    desk.touch(Phase::Move, at(p.x, p.y - 900.0), at(0.0, 0.0), 1, false);
    assert_eq!(desk.values[drive], 1.0);
    desk.touch(Phase::Move, at(p.x, p.y - 880.0), at(0.0, 0.0), 1, false);
    assert!((desk.values[drive] - 0.9).abs() < 1e-9);
    desk.touch(Phase::Leave, p, at(0.0, 0.0), 1, false);
    assert!(desk.acts.is_empty(), "when it is taken away, it counts as let go");
    // Pressed twice in a row, it goes back to the default
    desk.touch(Phase::Down, p, at(0.0, 0.0), 2, false);
    desk.touch(Phase::Up, p, at(0.0, 0.0), 2, false);
    assert_eq!(desk.values[drive], start);
}

/// The next press may come without a release having arrived. The knob before it must not stay held
#[test]
fn touch_next_press_without_letting_go() {
    let mut desk = Desk::new(&SAMPLE);
    let (drive, tone) = (index(&SAMPLE, "drive"), index(&SAMPLE, "tone"));
    desk.touch(Phase::Down, spot(&SAMPLE, "drive"), at(0.0, 0.0), 1, false);
    desk.touch(Phase::Down, spot(&SAMPLE, "tone"), at(0.0, 0.0), 1, false);
    assert_eq!(desk.acts, [Act::Grab(drive), Act::Free(drive), Act::Grab(tone)]);
    desk.touch(Phase::Up, spot(&SAMPLE, "tone"), at(0.0, 0.0), 1, false);
    assert!(desk.acts.is_empty() && desk.screen.hand() == Hand::Idle);
}

#[test]
fn touch_choices_and_switches() {
    let mut desk = Desk::new(&SAMPLE);
    let (shape, limit, bypass) = (index(&SAMPLE, "shape"), index(&SAMPLE, "limit"), index(&SAMPLE, "volund.bypass"));
    let p = spot(&SAMPLE, "shape");
    desk.click(at(p.x + 30.0, p.y));
    assert_eq!(desk.values[shape], 1.0);
    desk.click(at(p.x - 40.0, p.y));
    assert_eq!(desk.values[shape], 0.0);
    desk.click(spot(&SAMPLE, "limit"));
    assert_eq!(desk.values[limit], 0.0);
    desk.click(spot(&SAMPLE, "volund.bypass"));
    assert_eq!(desk.values[bypass], 1.0);
    // Letting go outside after a press calls it off
    desk.touch(Phase::Down, p, at(0.0, 0.0), 1, false);
    desk.touch(Phase::Up, at(5.0, 5.0), at(0.0, 0.0), 1, false);
    assert_eq!(desk.values[shape], 0.0);
    // Turning the wheel down goes to the next one. A switch goes on when turned up
    desk.wheel(p, 1.0, false);
    desk.wheel(p, 1.0, false);
    assert_eq!(desk.values[shape], 1.0);
    desk.wheel(spot(&SAMPLE, "limit"), -1.0, false);
    assert_eq!(desk.values[limit], 1.0);
}

#[test]
fn touch_opening_a_list_and_choosing() {
    let mut desk = Desk::new(&SAMPLE);
    let (room, p) = (index(&SAMPLE, "room"), spot(&SAMPLE, "room"));
    let row = |i: usize| at(60.0, 58.0 + 26.0 * i as f32 + 12.0);
    desk.click(p);
    desk.settle();
    desk.click(row(2));
    assert_eq!(desk.values[room], 2.0);
    desk.settle();
    // A press outside closes it without choosing. Once closed, the knobs under it move
    desk.click(p);
    desk.click(at(100.0, 10.0));
    desk.settle();
    assert_eq!(desk.values[room], 2.0);
    // The arrows and Enter choose too. Esc calls it off
    desk.click(p);
    assert!(desk.key(Key::Down) && desk.key(Key::Enter));
    assert_eq!(desk.values[room], 3.0);
    desk.click(p);
    assert!(desk.key(Key::Home) && desk.key(Key::Escape));
    assert_eq!(desk.values[room], 3.0);
    desk.settle();
    // The picture after opening and closing is the same as one painted from scratch
    let mut kept = vec![0; desk.screen.width * desk.screen.height];
    desk.screen.canvas.spoil_all();
    desk.screen.paint_into(&mut kept);
    let mut fresh = vec![0; kept.len()];
    Screen::new(&SAMPLE, LIGHT, 1.0, &desk.values).paint_into(&mut fresh);
    assert!(kept == fresh);
}

const MANY: &[&str] = &[
    "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25",
    "26", "27", "28", "29", "30", "31", "32", "33", "34", "35", "36", "37", "38", "39", "40", "41", "42", "43", "44", "45", "46", "47", "48", "49", "50",
];
static LONG: PluginInfo = PluginInfo {
    params: &[stepped(1, "volund.bypass", "Bypass", OFF_ON), ParamInfo { slot: Some(0), ..stepped(6, "many", "Many", MANY) }],
    ..info(false)
};

#[test]
fn a_long_list_shows_only_whole_columns() {
    static PROGRAMS: PluginInfo = PluginInfo {
        params: &[stepped(1, "volund.bypass", "Bypass", OFF_ON), ParamInfo { slot: Some(0), ..stepped(6, "many", "Many", &["P001 Piano"; 128]) }],
        ..info(false)
    };
    let mut desk = Desk::new(&PROGRAMS);
    desk.click(spot(&PROGRAMS, "many"));
    desk.settle();
    let words = desk.screen.words();
    assert!(words.iter().any(|(_, w)| w.text == "P001 Piano"));
    for (_, word) in words {
        assert!(!word.cut, "{}", word.text);
    }
    desk.click(at(desk.screen.face.width - 4.0, 70.0));
    assert_eq!(desk.values[1], 0.0);
}

/// Even with more choices than fit in the window, you can reach the last one
#[test]
fn touch_long_list() {
    let mut desk = Desk::new(&LONG);
    desk.click(spot(&LONG, "many"));
    for _ in 0..200 {
        desk.wheel(at(100.0, 80.0), 1.0, false);
    }
    desk.settle();
    assert!(desk.key(Key::Enter));
    assert_eq!(desk.values[1], 49.0);
    desk.settle();
    desk.click(spot(&LONG, "many"));
    desk.settle();
    // Press the one that is shown at the top left
    desk.click(at(40.0, 70.0));
    assert!((1.0..49.0).contains(&desk.values[1]), "{}", desk.values[1]);
}

/// Without a wheel or keys, as with a finger or a pen, every column can still be reached
#[test]
fn the_margin_slides_a_long_list_and_chooses_nothing() {
    for press in [false, true] {
        let mut desk = Desk::new(&LONG);
        desk.click(spot(&LONG, "many"));
        desk.settle();
        let first = desk.values[1];
        let shows = |desk: &Desk, i: usize| desk.screen.words().iter().any(|(_, w)| w.text == MANY[i]);
        let slide = |desk: &mut Desk, x: f32, to: usize| {
            assert!(!shows(desk, to));
            for _ in 0..60 {
                if press { desk.click(at(x, 70.0)) } else { desk.touch(Phase::Over, at(x, 70.0), at(0.0, 0.0), 0, false) }
                desk.settle();
            }
            assert!(shows(desk, to), "press {press}, {}", MANY[to]);
            assert_eq!(desk.values[1], first, "press {press}");
        };
        let right = desk.screen.face.width - 4.0;
        slide(&mut desk, right, 49);
        slide(&mut desk, 4.0, 1); // the chosen one, 0, is also written above the list
    }
}

/// A finger stays down for a while, and the list slides under it. What was hidden when it went down is not chosen when it goes up
#[test]
fn the_margin_chooses_nothing_while_the_list_slides() {
    for frames in 0..40 {
        let mut desk = Desk::new(&LONG);
        desk.click(spot(&LONG, "many"));
        desk.settle();
        let (first, right) = (desk.values[1], desk.screen.face.width - 4.0);
        for x in [right, right, 4.0, 4.0] {
            desk.touch(Phase::Down, at(x, 70.0), at(0.0, 0.0), 1, false);
            (0..frames).for_each(|_| _ = desk.screen.step(&desk.values, 1.0 / 60.0));
            desk.touch(Phase::Up, at(x, 70.0), at(0.0, 0.0), 1, false);
            assert_eq!(desk.values[1], first, "{frames} frames, x {x}");
            desk.settle();
        }
        // What is shown can still be chosen
        desk.click(at(40.0, 70.0 + 26.0));
        assert_ne!(desk.values[1], first, "{frames} frames");
    }
}

#[test]
fn touch_typing_a_number() {
    let mut desk = Desk::new(&SAMPLE);
    let (drive, tone, p) = (index(&SAMPLE, "drive"), index(&SAMPLE, "tone"), spot(&SAMPLE, "drive"));
    let label = at(p.x, p.y + 56.0);
    let shown = |desk: &Desk, i: usize| SAMPLE.params[i].format(desk.values[i]);
    assert!(!desk.key(Key::Char('5')), "with no place to type, the key goes back to the host");
    desk.click(label);
    assert!(desk.screen.writes());
    desk.type_in("9.5");
    assert!(desk.key(Key::Enter) && !desk.screen.writes());
    assert_eq!(shown(&desk, drive), "9.5 dB");
    // What cannot be read stays, so that it can be corrected
    desk.click(label);
    desk.type_in("9..5");
    assert!(desk.key(Key::Enter) && desk.screen.writes());
    assert!(desk.key(Key::Backspace) && desk.key(Key::Backspace) && desk.key(Key::Backspace) && desk.key(Key::Enter));
    assert_eq!(shown(&desk, drive), "9.0 dB");
    // Esc calls it off. Left empty, it changes nothing
    desk.click(label);
    desk.type_in("3");
    assert!(desk.key(Key::Escape) && !desk.screen.writes());
    desk.click(label);
    assert!(desk.key(Key::Enter) && !desk.screen.writes());
    assert_eq!(shown(&desk, drive), "9.0 dB");
    // Tab goes to the next knob. Type a digit, and you are already typing
    assert!(desk.key(Key::Tab));
    desk.type_in("2.5k");
    assert!(desk.key(Key::Enter));
    assert!(shown(&desk, tone).starts_with("2.5"), "{}", shown(&desk, tone));
    // Text that is too long or strange does not make it crash
    desk.type_in("1");
    desk.type_in(&"日本語のとても長い文字を、いつまでも打ち続ける、かもしれない".repeat(3));
    assert!(desk.key(Key::Enter) && desk.screen.writes());
    desk.screen.leave();
    assert!(!desk.screen.writes());
}

/// Every knob can be moved with the keys alone
#[test]
fn touch_everything_with_keys_alone() {
    let mut desk = Desk::new(&SAMPLE);
    for wrong in [Key::Up, Key::Enter, Key::Escape, Key::Char(' '), Key::Delete] {
        assert!(!desk.key(wrong), "not used while nothing is selected");
    }
    let count = Face::standard(&SAMPLE).parts.len();
    for _ in 0..count {
        let before = desk.values.clone();
        assert!(desk.key(Key::Tab));
        assert!(desk.key(Key::End));
        assert!(desk.key(Key::Home));
        assert!(desk.key(Key::Up));
        let moved: Vec<usize> = (0..before.len()).filter(|&i| desk.values[i] != 0.0 && desk.values[i] != before[i]).collect();
        let i = moved.first().copied().or_else(|| (0..before.len()).find(|&i| desk.values[i] == 1.0)).unwrap();
        assert!(!desk.key(Key::Char(' ')), "the space bar is handed back for playback");
        assert!(desk.key(Key::Delete));
        assert_eq!(desk.values[i], SAMPLE.params[i].default_host());
    }
    assert!(desk.key_as(Key::Tab, true) && desk.key(Key::Escape) && !desk.key(Key::Up));
}

/// However long it is touched at random, it does not crash, nothing stays held and nothing is left unpainted
#[test]
fn touch_at_random() {
    for (info, theme, seed) in [(&SAMPLE, DARK, 3_u32), (&INFO, LIGHT, 4), (&LONG, LIGHT, 5)] {
        let mut desk = Desk::new(info);
        let zoom = 1.25;
        desk.screen = Screen::new(info, theme, zoom, &desk.values);
        let mut picture = vec![0; desk.screen.width * desk.screen.height];
        let mut seed = seed;
        let mut dice = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % n
        };
        for turn in 0..4000 {
            let p = at(dice(700) as f32 - 40.0, dice(420) as f32 - 40.0);
            let phase = [Phase::Down, Phase::Move, Phase::Move, Phase::Up, Phase::Wheel, Phase::Over, Phase::Leave][dice(7) as usize];
            match dice(5) {
                0 => {
                    let keys = [Key::Tab, Key::Up, Key::Down, Key::Left, Key::Right, Key::Enter, Key::Escape, Key::Home, Key::End, Key::Delete, Key::Char('4')];
                    desk.key_as(keys[dice(11) as usize], dice(3) == 0);
                }
                // The next press waits until the last one is taken away (the same order as the messages of the OS)
                _ if phase == Phase::Down && desk.screen.hand() != Hand::Idle => desk.touch(Phase::Up, p, at(0.0, 0.0), 1, false),
                _ => desk.touch(phase, p, at(0.0, dice(3) as f32 - 1.0), 1 + dice(2), dice(4) == 0),
            }
            for (p, x) in info.params.iter().zip(&desk.values) {
                assert!((0.0..=p.host_max()).contains(x) && (p.curve != Curve::Step || x.fract() == 0.0));
            }
            if dice(3) == 0 {
                desk.screen.step(&desk.values, 0.02);
            }
            desk.screen.paint_into(&mut picture);
            if turn % 200 == 0 {
                let mut whole = vec![1; picture.len()];
                desk.screen.canvas.spoil_all();
                desk.screen.paint_into(&mut whole);
                assert!(picture == whole, "turn {turn}: something is left unpainted");
            }
        }
        desk.touch(Phase::Leave, at(0.0, 0.0), at(0.0, 0.0), 1, false);
        assert!(desk.acts.is_empty());
    }
}
