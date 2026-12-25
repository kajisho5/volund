//! The help that comes up while the mouse rests on a part (docs/spec.md 11.1)

use super::place::leak;
use super::press::ACTIONS;
use super::view::{SAMPLE, defaults};
use crate::glue::{ActionInfo, ParamInfo, PluginInfo};
use crate::view::font::width;
use crate::view::line::{Area, at};
use crate::view::note::{State, Turn, WAIT, next, wrap};
use crate::view::parts::Kind;
use crate::view::piece::{Key, Phase, Touch};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::{LIGHT, PLAIN};

pub(super) const STATES: [State; 4] = [State::Away, State::Waits, State::Shown, State::Done];
pub(super) const TURNS: [Turn; 4] = [Turn::On, Turn::Rested, Turn::Used, Turn::Off];
const FRAME: f32 = 1.0 / 60.0;
const HELP: &str = "Amount of distortion. More of it adds harmonics and brings the sound forward";

/// The sample with a help text for every knob and button
fn explained() -> &'static PluginInfo {
    let params: Vec<_> = SAMPLE.params.iter().map(|p| ParamInfo { help: format!("{HELP} ({})", p.name).leak(), ..*p }).collect();
    let actions: Vec<_> = ACTIONS.iter().map(|a| ActionInfo { help: format!("{HELP} ({})", a.name).leak(), ..*a }).collect();
    leak(PluginInfo { params: params.leak(), actions: actions.leak(), ..SAMPLE })
}

struct Desk {
    screen: Screen,
    values: Vec<f64>,
    acts: Vec<Act>,
}
impl Desk {
    fn new(info: &'static PluginInfo) -> Self {
        let values = defaults(info);
        Desk { screen: Screen::new(info, LIGHT, 1.0, &values), values, acts: Vec::new() }
    }
    fn touch(&mut self, phase: Phase, x: f32, y: f32) {
        let p = at(x, y);
        self.screen.touch(&Touch { phase, at: p, from: p, turn: at(0.0, 1.0), taps: 1, fine: false }, &mut self.acts);
        for act in self.acts.drain(..) {
            if let Act::Turn(param, to) = act {
                self.values[param] = to;
            }
        }
    }
    fn wait(&mut self, seconds: f32) {
        (0..(seconds / FRAME).round() as usize).for_each(|_| _ = self.screen.step(&self.values, FRAME));
    }
    /// The lines of the help that can be read now, and where they are
    fn lines(&self) -> Vec<(String, Area)> {
        let info = self.screen.face.info();
        let all: Vec<_> = info.params.iter().map(|p| p.help).chain(info.actions.iter().map(|a| a.help)).collect();
        self.screen.words().into_iter().map(|(_, said)| (said.text, said.area)).filter(|(text, _)| text.contains(' ') && all.iter().any(|help| help.contains(&**text))).collect()
    }
    fn picture(&mut self) -> Vec<u32> {
        let mut to = vec![0xff00ff; self.screen.width * self.screen.height];
        self.screen.canvas.spoil_all();
        self.screen.paint_into(&mut to);
        to
    }
    fn help(&self) -> String {
        self.lines().into_iter().map(|line| line.0).collect::<Vec<_>>().join(" ")
    }
    fn middle(&self, part: usize) -> (f32, f32) {
        let area = self.screen.face.parts[part].area;
        ((area.x0 + area.x1) * 0.5, area.y0 + (area.y1 - area.y0).min(80.0) * 0.5)
    }
}

/// Every cell of the table once more, in words that do not come from the code
#[test]
fn help_every_cell_of_the_table() {
    for state in STATES {
        // leaving always ends it
        assert_eq!(next(state, Turn::Off), State::Away);
        // time alone only opens it while it is being waited for
        assert_eq!(next(state, Turn::Rested), if state == State::Waits { State::Shown } else { state });
        // after the part was used it stays away until the mouse has left
        assert_eq!(next(state, Turn::Used), if state == State::Away { State::Away } else { State::Done });
        assert_eq!(next(state, Turn::On), if state == State::Away { State::Waits } else { state });
    }
}

#[test]
fn help_comes_when_the_mouse_rests_and_goes_when_it_leaves() {
    let mut desk = Desk::new(explained());
    let still = desk.picture();
    let (x, y) = desk.middle(0);
    desk.touch(Phase::Over, x, y);
    desk.wait(WAIT - 0.1);
    assert_eq!(desk.help(), "");
    // Moving on the same part starts the waiting again
    desk.touch(Phase::Over, x + 3.0, y);
    desk.wait(WAIT - 0.1);
    assert_eq!(desk.help(), "");
    desk.wait(0.4);
    assert_eq!(desk.help(), format!("{HELP} ({})", desk.screen.face.param(0).name));
    // It stays while the mouse moves on the part, and goes with it to the next one
    desk.touch(Phase::Over, x, y + 3.0);
    desk.wait(0.4);
    assert!(desk.help().contains(HELP));
    let (x, y) = desk.middle(1);
    desk.touch(Phase::Over, x, y);
    desk.wait(0.5);
    assert_eq!(desk.help(), "", "the help of the first part is still there");
    desk.wait(0.7);
    assert_eq!(desk.help(), format!("{HELP} ({})", desk.screen.face.param(1).name));
    // Nothing is left of it, down to the pixel, and then nothing is drawn any more
    desk.touch(Phase::Leave, x, y);
    desk.wait(1.0);
    assert!(desk.picture() == still);
    assert!(!desk.screen.step(&desk.values.clone(), FRAME));
}

/// In a program without a DAW, the help and the row for the devices are there at the same time, and there is none for the row itself
#[test]
fn help_above_the_foot() {
    let mut desk = Desk::new(explained());
    desk.screen.stand_alone();
    let below = desk.screen.face.height;
    let row = |desk: &Desk| -> Vec<String> { desk.screen.words().into_iter().filter(|(_, said)| said.area.y0 > below).map(|(_, said)| said.text).collect() };
    desk.wait(0.5);
    let (before, still) = (row(&desk), desk.picture());
    assert!(!before.is_empty());
    let (x, y) = desk.middle(0);
    desk.touch(Phase::Over, x, y);
    desk.wait(WAIT + 0.4);
    assert!(desk.help().contains(HELP));
    assert_eq!(row(&desk), before);
    desk.touch(Phase::Over, 80.0, below + 40.0);
    desk.wait(WAIT + 1.0);
    assert!(!desk.help().contains(HELP));
    assert_eq!(row(&desk), before);
    desk.touch(Phase::Leave, x, y);
    desk.wait(1.0);
    assert!(desk.picture() == still, "something is left of the help");
}

#[test]
fn help_does_not_come_back_after_the_part_was_used() {
    let info = explained();
    let part = (0..SAMPLE.params.len()).find(|&i| !Desk::new(info).screen.face.param(i).is_bypass()).unwrap();
    let uses: [fn(&mut Desk, f32, f32); 3] = [
        |desk, x, y| {
            desk.touch(Phase::Down, x, y);
            desk.wait(1.5);
            assert_eq!(desk.help(), "", "during a press");
            desk.touch(Phase::Up, x, y);
        },
        |desk, x, y| desk.touch(Phase::Wheel, x, y),
        |desk, _, _| {
            desk.screen.key(Key::Tab, false, &mut Vec::new());
            desk.wait(1.5);
            assert!(desk.help().contains(HELP), "after the keys came to it");
            assert!(desk.screen.key(Key::Up, false, &mut Vec::new()));
        },
    ];
    for used in uses {
        let mut desk = Desk::new(info);
        let (x, y) = desk.middle(part);
        desk.touch(Phase::Over, x, y);
        desk.wait(1.5);
        assert!(desk.help().contains(HELP));
        used(&mut desk, x, y);
        desk.wait(2.0);
        assert_eq!(desk.help(), "");
    }
}

/// Whatever part it belongs to, all of it can be read and the part itself stays in sight, also in a small window
#[test]
fn help_is_inside_the_window_and_beside_its_part() {
    let info = explained();
    let count = Desk::new(info).screen.face.parts.len();
    for part in 0..count {
        let mut desk = Desk::new(info);
        if let Some(page) = desk.screen.face.parts[part].page {
            desk.screen.open_at(page);
        }
        let (x, y) = desk.middle(part);
        desk.touch(Phase::Over, x, y);
        desk.wait(1.5);
        let (lines, own) = (desk.lines(), desk.screen.face.parts[part].area);
        assert!(!lines.is_empty(), "{part}");
        for (text, area) in lines {
            assert!(area.x0 >= 0.0 && area.y0 >= 0.0 && area.x1 <= desk.screen.width as f32 && area.y1 <= desk.screen.height as f32, "{text}: {area:?}");
            assert!(area.y0 >= own.y1 || area.y1 <= own.y0, "the help covers its own part: {area:?} {own:?}");
        }
    }
    let mut desk = Desk::new(info);
    let area = desk.screen.face.buttons[0].area;
    desk.touch(Phase::Over, (area.x0 + area.x1) * 0.5, (area.y0 + area.y1) * 0.5);
    desk.wait(1.5);
    assert_eq!(desk.help(), format!("{HELP} ({})", ACTIONS[0].name));
}

/// The size of the window changes while the help is there: it is drawn again at the new size, not left behind at the old one
#[test]
fn help_follows_the_size_of_the_window() {
    let info = explained();
    let shown = |before: bool| {
        let mut desk = Desk::new(info);
        let double = (desk.screen.width * 2, desk.screen.height * 2);
        let zoom = if before { 2.0 } else { 1.0 };
        if before {
            desk.screen.resize(double.0, double.1);
        }
        let (x, y) = desk.middle(0);
        let p = desk.screen.place(x * zoom, y * zoom);
        desk.touch(Phase::Over, p.x, p.y);
        desk.wait(1.5);
        if !before {
            desk.screen.resize(double.0, double.1);
        }
        desk.picture()
    };
    assert!(shown(true) == shown(false));
}

/// While a number is typed, what is typed matters more
#[test]
fn help_stays_away_while_a_number_is_typed() {
    let mut desk = Desk::new(explained());
    let knobs: Vec<_> = (0..desk.screen.face.parts.len()).filter(|&i| desk.screen.face.parts[i].kind == Kind::Knob).collect();
    let (x, y) = (desk.middle(knobs[0]).0, desk.screen.face.parts[knobs[0]].area.y1 - 6.0); // its name
    desk.touch(Phase::Down, x, y);
    desk.touch(Phase::Up, x, y);
    assert!(desk.screen.writes());
    for part in [knobs[0], knobs[1]] {
        let (x, y) = desk.middle(part);
        desk.touch(Phase::Over, x, y);
        desk.wait(1.5);
        assert_eq!(desk.help(), "", "{part}");
    }
}

/// Lines are as wide as they may be, nothing gets lost, and Japanese lines end where they may end
#[test]
fn help_is_divided_where_a_line_may_end() {
    let texts = [HELP, "歪みの量。上げるほど倍音が増え、音が前に出る（強くしすぎると、細かい音が潰れる）。", "Lowは低い音、Highは「高い音」。どちらも 0 dB で元のまま。", "a", "one\ntwo", "저음을 부드럽게 줄입니다. 값이 낮을수록 어두워집니다."];
    for text in texts {
        let bare = |text: &str| text.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        for wide in [60.0, 90.0, 150.0, 350.0, 5000.0] {
            let lines = wrap(text, PLAIN, wide);
            assert_eq!(bare(&lines.concat()), bare(text));
            for (i, line) in lines.iter().enumerate() {
                assert!(!line.is_empty() && line.trim_end() == line, "{lines:?}");
                assert!(width(line, PLAIN) <= wide || !line.contains(' ') && line.chars().count() <= 12, "{line} is wider than {wide}");
                assert!(i == 0 || !line.starts_with(['、', '。', '）', '」', 'ー']), "{lines:?}");
                assert!(!line.ends_with(['（', '「']), "{lines:?}");
            }
        }
    }
    assert_eq!(wrap("one\ntwo", PLAIN, 5000.0), ["one", "two"]);
    // Korean has spaces between its words, and a line ends only there. How wide its letters are depends on the typefaces of the computer
    let first = width("저음을", PLAIN);
    assert_eq!(wrap(texts[5], PLAIN, first + 0.5)[0], "저음을");
    for wide in [0.5, 1.0, 2.0, 3.0, 5.0, 8.0, 100.0] {
        assert_eq!(wrap(texts[5], PLAIN, first * wide).join(" "), texts[5]);
    }
}

/// Draws the help into target/looks/help-*.ppm to look at it
#[test]
#[ignore = "only for looking at it"]
fn help_look() {
    let info = explained();
    for (name, theme, part) in [("top", LIGHT, 5), ("low", crate::view::sheet::DARK, 0), ("mid", crate::view::sheet::DARK, 2)] {
        let values = defaults(info);
        let mut desk = Desk { screen: Screen::new(info, theme, 2.0, &values), values, acts: Vec::new() };
        let (x, y) = desk.middle(part);
        desk.touch(Phase::Over, x, y);
        desk.wait(1.5);
        let (wide, high) = (desk.screen.width, desk.screen.height);
        let bytes: Vec<u8> = desk.picture().iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/looks");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(format!("help-{name}.ppm")), [format!("P6 {wide} {high} 255\n").into_bytes(), bytes].concat()).unwrap();
    }
}
