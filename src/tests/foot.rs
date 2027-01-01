//! The row below the window of a program without a DAW: the table with all its cells, all the orders, and what the columns say (src/view/foot.rs)

use super::place::{leak, own, pad, put, written};
use super::view::SAMPLE;
use super::*;
use crate::app::choice::{Choice, Midi};
use crate::app::columns::{Gone, entries, rows};
use crate::app::{Device, Facts, Wanted};
use crate::view::canvas::Said;
use crate::view::foot::{Column, Do, Entry, Foot, Stand, Turn, Want, next};
use crate::view::line::{Area, Point, at};
use crate::view::piece::{Key, Phase, Touch};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::{DARK, LIGHT, Theme};

/// The window with a foot, and the two devices that it is given
struct Desk {
    screen: Screen,
    values: Vec<f64>,
    acts: Vec<Act>,
    taken: Vec<(Column, usize)>,
}
impl Desk {
    fn new(info: &'static PluginInfo, theme: Theme, zoom: f32) -> Self {
        let values: Vec<f64> = info.params.iter().map(ParamInfo::default_host).collect();
        let mut screen = Screen::new(info, theme, zoom, &values);
        screen.stand_alone();
        let (width, height) = screen.natural();
        screen.resize((width * zoom).ceil() as usize, (height * zoom).ceil() as usize);
        Desk { screen, values, acts: Vec::new(), taken: Vec::new() }
    }
    fn foot(&mut self) -> &mut Foot {
        self.screen.foot().unwrap()
    }
    fn middle(&mut self, column: Column) -> Point {
        let area = self.foot().area(column).unwrap();
        at(0.5 * (area.x0 + area.x1), 0.5 * (area.y0 + area.y1))
    }
    fn press(&mut self, p: Point) {
        for phase in [Phase::Down, Phase::Up] {
            self.screen.touch(&Touch { phase, at: p, from: p, turn: at(0.0, 0.0), taps: 1, fine: false }, &mut self.acts);
        }
    }
    fn key(&mut self, key: Key) -> bool {
        self.screen.key(key, false, &mut self.acts)
    }
    /// What the program does after each frame
    fn answer(&mut self) {
        for want in self.foot().wants() {
            match want {
                Want::Rows(column) => self.screen.unfold_foot(column, ["None", "Studio Interface", "Webcam"].map(String::from).to_vec(), 1),
                Want::Take(column, row) => self.taken.push((column, row)),
            }
        }
    }
    fn settle(&mut self) {
        for _ in 0..400 {
            if !self.screen.step(&self.values, 1.0 / 60.0) {
                return;
            }
        }
        panic!("it does not stop");
    }
    fn words(&self) -> Vec<String> {
        self.screen.words().into_iter().map(|(_, said)| said.text).collect()
    }
    fn says(&self, word: &str) -> bool {
        self.words().iter().any(|one| one == word)
    }
}
/// The middle of a row of the list, while there is room around the names
fn row(i: usize) -> Point {
    at(80.0, 58.0 + 36.0 * (i as f32 + 0.5))
}

#[test]
fn foot_opens_a_list_and_takes_what_is_chosen() {
    let mut desk = Desk::new(&SAMPLE, LIGHT, 1.0);
    let input = desk.middle(Column::Input);
    desk.press(input);
    desk.answer();
    desk.settle();
    assert!(desk.says("Webcam") && desk.screen.is_listing_foot(), "{:?}", desk.words());
    desk.press(row(2));
    desk.answer();
    desk.settle();
    assert_eq!(desk.taken, [(Column::Input, 2)]);
    assert!(!desk.says("Webcam") && !desk.screen.is_listing_foot());
    assert!(desk.acts.is_empty(), "a knob below the list was moved: {:?}", desk.acts);
}

// ---- The table ----

#[test]
fn foot_promises_of_the_table() {
    for stand in [Stand::Shut, Stand::Open] {
        for turn in [Turn::Column, Turn::Same, Turn::Row, Turn::Away] {
            let (to, act) = next(stand, turn);
            let what = format!("{stand:?}, {turn:?} → {to:?}, {act:?}");
            assert_eq!(act == Do::Unfold, to == Stand::Open, "it is open only after opening it: {what}");
            assert_eq!(act == Do::Take, stand == Stand::Open && turn == Turn::Row, "something else is chosen only by a row: {what}");
            assert!(turn != Turn::Away || to == Stand::Shut, "when something else is pressed, nothing stays open: {what}");
            assert_eq!(act == Do::Nothing, stand == to && act != Do::Unfold, "a change is never silent: {what}");
        }
    }
}

/// Every order of what can happen, on the real screen. What is open always goes together, whether the program answers at once or a frame later,
/// and no knob below a list ever moves
#[test]
fn foot_every_order_in_the_window() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Step {
        Column(Column),
        Row,
        Beside, // on the list, but on none of its rows
        Name,   // of the sound
        Top,
        Escape,
        Enter,
        Tab,
        Frame,
    }
    use Step::{Beside, Enter, Escape, Frame, Name, Row, Tab, Top};
    let mut desk = Desk::new(&SAMPLE, LIGHT, 1.0);
    let bar = desk.screen.face.bar.unwrap();
    let bar = at(0.5 * (bar.x0 + bar.x1), 0.5 * (bar.y0 + bar.y1));
    let all = [Step::Column(Column::Output), Step::Column(Column::Input), Step::Column(Column::Delay), Row, Beside, Name, Top, Escape, Enter, Tab, Frame];
    for event in super::rest::every_order(&all, 4) {
        let was = (desk.foot().is_open(), desk.screen.is_listing());
        match event {
            Step::Column(column) => {
                let p = desk.middle(column);
                desk.press(p);
            }
            Row => desk.press(row(2)),
            Beside => desk.press(row(4)),
            Name => desk.press(bar),
            Top => desk.press(at(4.0, 4.0)),
            Escape => _ = desk.key(Key::Escape),
            Enter => _ = desk.key(Key::Enter),
            Tab => _ = desk.key(Key::Tab),
            Frame => {}
        }
        for want in desk.screen.wants() {
            if want == crate::view::bar::Want::Names {
                desk.screen.unfold_sounds(vec![crate::runtime::sounds::Sound::start()], Some(0), None);
            }
        }
        if event == Frame {
            desk.answer();
            desk.screen.step(&desk.values, 0.02);
            assert_eq!(desk.screen.is_listing_foot(), desk.foot().is_open(), "{event:?} from {was:?}");
        }
        assert!(!(desk.foot().is_open() && desk.screen.is_listing()), "two lists at once: {event:?} from {was:?}");
        assert!(was == (false, false) || desk.acts.is_empty(), "{event:?} from {was:?}: {:?}", desk.acts);
        desk.acts.clear();
    }
    let times = |column| desk.taken.iter().filter(|(one, _)| *one == column).count();
    assert!(times(Column::Output) >= 4 && times(Column::Input) >= 4, "everything happened: {:?}", desk.taken);
    assert!(desk.taken.iter().all(|(column, row)| *column != Column::Delay && *row < 3));
}

#[test]
fn foot_with_the_keys_alone() {
    let mut desk = Desk::new(&SAMPLE, LIGHT, 1.0);
    assert!(desk.screen.key(Key::Tab, true, &mut Vec::new()) && desk.key(Key::Enter)); // backwards, so the last one first
    assert_eq!(desk.foot().wants(), [Want::Rows(Column::Rate)]);
    desk.screen.unfold_foot(Column::Rate, vec!["Default".into(), "48 kHz".into(), "96 kHz".into()], 1);
    assert!(desk.key(Key::Down) && desk.key(Key::Down) && desk.key(Key::Enter));
    assert_eq!(desk.foot().wants(), [Want::Take(Column::Rate, 2)]);
    // once around, every part of the window is reached
    let bar = desk.screen.face.parts.len() + desk.screen.buttons.len();
    (0..bar + 1).for_each(|_| assert!(desk.key(Key::Tab)));
    assert!(desk.key(Key::Tab) && desk.key(Key::Enter));
    assert_eq!(desk.foot().wants(), [Want::Rows(Column::Output)]);
    assert!(desk.key(Key::Escape) && !desk.foot().is_open());
}

/// A part of the product and the columns of the foot are both reached with Tab, one after another, and each gets its own keys
#[test]
fn foot_below_a_part_of_the_product() {
    const MOVED: &[u32] = &[SAMPLE.params[3].n, SAMPLE.params[4].n];
    let mut places = written(&crate::view::parts::Face::new(&SAMPLE));
    places.push(put(own(pad, MOVED), 40.0, 420.0));
    let mut desk = Desk::new(leak(PluginInfo { ui: UiInfo { places: places.leak(), ..SAMPLE.ui }, ..SAMPLE }), LIGHT, 1.0);
    let before = desk.screen.face.parts.len() + desk.screen.buttons.len() + 1; // with the name of the sound
    (0..before + 1).for_each(|_| assert!(desk.key(Key::Tab)));
    assert!(desk.key(Key::Right) && desk.foot().wants().is_empty());
    assert!(matches!(desk.acts[..], [Act::Grab(3), Act::Turn(3, _), Act::Free(3)]), "{:?}", desk.acts);
    desk.acts.clear();
    for column in [Column::Output, Column::Input, Column::Rate] {
        assert!(desk.key(Key::Tab) && desk.key(Key::Enter));
        assert_eq!(desk.foot().wants(), [Want::Rows(column)]);
        assert!(desk.key(Key::Escape) && desk.acts.is_empty());
    }
    desk.settle();
}

/// Something that cannot be is shown with its own name and not with the name of what was there before. Then everything is as it was
#[test]
fn foot_says_what_is_refused() {
    let mut desk = Desk::new(&SAMPLE, LIGHT, 1.0);
    desk.foot().show(Column::Output, Entry { text: "Studio Interface".into(), unit: "", gone: true });
    desk.settle();
    let before = desk.words();
    desk.foot().refuse(Column::Output, "Webcam".into(), "Does not open");
    desk.screen.step(&desk.values, 0.02);
    desk.screen.paint_into(&mut vec![0; desk.screen.width * desk.screen.height]);
    assert!(desk.says("Webcam") && desk.says("Does not open") && !desk.says("Studio Interface") && !desk.says("Not plugged in"), "{:?}", desk.words());
    (0..100).for_each(|_| _ = desk.screen.step(&desk.values, 0.05));
    desk.settle();
    assert_eq!(desk.words(), before);
}

// ---- What it looks like ----

/// The columns lie side by side below everything else, whatever the product has, and all text stays in its place
#[test]
fn foot_fits_below_every_window() {
    static PLAIN: PluginInfo = PluginInfo { params: &[], ..INFO };
    static SYNTH: PluginInfo = PluginInfo { instrument: true, notes: true, ..INFO };
    static BOTH: PluginInfo = PluginInfo { notes: true, ..INFO };
    static WIDE: PluginInfo = PluginInfo { notes: true, ..SAMPLE };
    static FIXED: PluginInfo = PluginInfo { ui: crate::glue::UiInfo { size: Some((900, 420)), ..SAMPLE.ui }, ..SAMPLE };
    for (info, count) in [(&PLAIN, 4), (&SYNTH, 4), (&BOTH, 5), (&SAMPLE, 4), (&WIDE, 5), (&FIXED, 4)] {
        let plain = Screen::new(info, LIGHT, 1.0, &[0.0; 32][..info.params.len()]);
        let mut desk = Desk::new(info, LIGHT, 1.0);
        let long = "Speakers (High Definition Audio Device)".to_string();
        for column in [Column::Output, Column::Input, Column::Midi] {
            desk.foot().show(column, Entry { text: long.clone(), ..Entry::default() });
        }
        desk.foot().show(Column::Rate, Entry { text: "176.4".into(), unit: "kHz", gone: false });
        desk.foot().show(Column::Delay, Entry { text: "123".into(), unit: "ms", gone: false });
        desk.settle();
        let (width, height) = desk.screen.natural();
        let (own, high) = plain.natural();
        assert!(width == own && height > high + 70.0, "{width}×{height} below {own}×{high}");
        let face = (desk.screen.face.width, desk.screen.face.height);
        let areas: Vec<_> = [Column::Output, Column::Input, Column::Midi, Column::Rate, Column::Delay].into_iter().filter_map(|column| desk.foot().area(column)).collect();
        assert_eq!(areas.len(), count);
        for (i, a) in areas.iter().enumerate() {
            assert!(a.x0 >= 27.9 && a.x1 <= face.0 - 27.9 && a.y0 > face.1 && a.y1 <= face.1 + desk.foot().high, "{a:?} in {face:?}");
            assert!(areas[..i].iter().all(|b| !a.touches(b)), "{areas:?}");
            assert!(i >= count - 2 || a.x1 - a.x0 >= 110.0, "too narrow for a name: {a:?}");
        }
        assert!(desk.says("176.4") && desk.says("kHz") && desk.says("123"), "{:?}", desk.words());
        // a text is told where it is seen, the areas are those before the window is made to fit ui.size
        let back = |area: Area| (desk.screen.place(area.x0, area.y0), desk.screen.place(area.x1, area.y1));
        let words = desk.screen.words().into_iter().map(|(_, said)| (back(said.area), said)).map(|((a, b), said)| Said { area: Area { x0: a.x, y0: a.y, x1: b.x, y1: b.y }, ..said });
        for said in words.filter(|said| said.area.y0 > face.1) {
            assert!(areas.iter().any(|a| said.area.x0 >= a.x0 - 0.5 && said.area.x1 <= a.x1 + 0.5 && said.area.y1 <= a.y1), "{said:?} in {areas:?}");
        }
    }
}

/// Drawing only what has changed gives the same picture as drawing everything, and once nothing moves, nothing is drawn
#[test]
fn foot_is_drawn_again_only_where_it_changed() {
    for (theme, zoom) in [(LIGHT, 1.0), (DARK, 1.5)] {
        let mut desk = Desk::new(&SAMPLE, theme, zoom);
        let mut kept = vec![0; desk.screen.width * desk.screen.height];
        let [output, input] = [Column::Output, Column::Input].map(|column| desk.middle(column));
        let gone = || Entry { text: "Studio Interface".into(), unit: "", gone: true };
        let steps: [&dyn Fn(&mut Desk); 9] = [
            &|_| {},
            &|desk| desk.press(input),
            &|desk| desk.press(output), // straight from one list to another
            &|desk| desk.press(row(2)),
            &|desk| desk.foot().show(Column::Output, gone()),
            &|desk| desk.foot().refuse(Column::Rate, "192 kHz".into(), "Not possible"),
            &|desk| _ = desk.key(Key::Tab),
            &|desk| desk.press(input),
            &|desk| _ = desk.key(Key::Escape),
        ];
        for (i, step) in steps.iter().enumerate() {
            step(&mut desk);
            desk.answer();
            for _ in 0..3 {
                desk.screen.step(&desk.values, 0.03);
                desk.screen.paint_into(&mut kept);
            }
            desk.settle();
            desk.screen.paint_into(&mut kept);
            assert_eq!(desk.screen.paint_into(&mut kept), 0, "it still draws after step {i}");
            let mut fresh = vec![0; kept.len()];
            desk.screen.canvas.spoil_all();
            desk.screen.paint_into(&mut fresh);
            assert!(kept == fresh, "a rest of the picture before stays after step {i}");
        }
    }
}

// ---- What the columns say ----

fn device(id: &str, name: &str, ins: bool, outs: bool) -> Device {
    Device { id: id.into(), name: name.into(), ins, outs }
}
fn some() -> [Device; 4] {
    [device("default", "The usual one", true, true), device("a", "Studio Interface", true, true), device("b", "Webcam", true, false), device("c", "Headphones", false, true)]
}
fn chosen(output: Option<&str>, input: Option<&str>) -> Choice {
    let sound = Wanted { output: output.map(Into::into), input: input.map(Into::into), rate: None, frames: None };
    Choice { sound, output_name: "Studio Interface".into(), input_name: "Webcam".into(), midi: Midi::All }
}

#[test]
fn foot_says_how_it_runs() {
    let facts = Facts { output: "a".into(), input: Some("b".into()), rate: 44_100, frames: 128, late: 256 };
    let said = |choice: &Choice, facts: Option<&Facts>, gone: Gone| {
        entries(choice, facts, gone, &some()).map(|(_, entry)| format!("{}{}{}", if entry.gone { "!" } else { "" }, entry.text, entry.unit))
    };
    assert_eq!(said(&chosen(Some("a"), Some("b")), Some(&facts), Gone::default()), ["Studio Interface", "Webcam", "All", "44.1kHz", "5.8ms"]);
    // the usual one: the name of what it is now. On some systems it is told by its name already
    let facts = Facts { output: "Built-in Output".into(), input: None, rate: 48_000, late: 9600, ..facts };
    assert_eq!(said(&chosen(None, None), Some(&facts), Gone::default()), ["Built-in Output", "None", "All", "48kHz", "200ms"]);
    let gone = Gone { output: true, input: true, midi: true };
    let choice = Choice { midi: Midi::One("Keys 61".into()), ..chosen(Some("x"), Some("y")) };
    assert_eq!(said(&choice, Some(&facts), gone), ["!Studio Interface", "!Webcam", "!Keys 61", "48kHz", "200ms"]);
    assert_eq!(said(&Choice { midi: Midi::None, ..chosen(None, None) }, None, Gone::default()), ["!No device", "None", "None", "-", "-"]);
    assert!(Gone::default().less_than(gone) && !gone.less_than(gone) && !gone.less_than(Gone::default()));
}

/// Taking a row changes what the column is about, and nothing else. The mark is at what is chosen now
#[test]
fn foot_lists_what_can_be_chosen() {
    let list = |column, choice: &Choice| {
        let (rows, now) = rows(column, choice, &some(), &["Keys 61".to_string()]);
        assert_eq!((&rows[now].1.sound, &rows[now].1.midi), (&choice.sound, &choice.midi));
        (rows.iter().map(|row| row.0.clone()).collect::<Vec<_>>(), now, rows)
    };
    let choice = chosen(Some("c"), None);
    let (names, now, rows) = list(Column::Output, &choice);
    assert_eq!((names, now), (["Default", "Studio Interface", "Headphones"].map(String::from).to_vec(), 2));
    assert_eq!(rows[1].1, chosen(Some("a"), None));
    assert_eq!(rows[0].1.sound, chosen(None, None).sound);
    let (names, now, rows) = list(Column::Input, &choice);
    assert_eq!((names, now), (["None", "The usual one", "Studio Interface", "Webcam"].map(String::from).to_vec(), 0));
    assert_eq!(rows[3].1, chosen(Some("c"), Some("b")));
    // one that is not plugged in stays the chosen one, and can be left as it is
    let (names, now, rows) = list(Column::Input, &chosen(None, Some("gone")));
    assert_eq!((&*names[now], now, &rows[now].1), ("Webcam (not plugged in)", 4, &chosen(None, Some("gone"))));
    let midi = |name: &str| Choice { midi: Midi::One(name.into()), ..chosen(None, None) };
    let (names, now, _) = list(Column::Midi, &midi("Keys 61"));
    assert_eq!((names, now), (["All", "None", "Keys 61"].map(String::from).to_vec(), 2));
    assert_eq!(list(Column::Midi, &midi("Pads")).0[3], "Pads (not plugged in)");
    let odd = Choice { sound: Wanted { rate: Some(32_000), ..Wanted::default() }, ..Choice::default() };
    let (names, now, _) = list(Column::Rate, &odd);
    assert_eq!((names.len(), &*names[now], now), (8, "32 kHz", 1));
    assert_eq!(list(Column::Rate, &Choice::default()).0, ["Default", "44.1 kHz", "48 kHz", "88.2 kHz", "96 kHz", "176.4 kHz", "192 kHz"]);
}

/// The names of the devices are kept with the choice, for when they are not plugged in. Files from before that are read too
#[test]
fn foot_settings_come_back() {
    let choice = Choice { midi: Midi::One("Keys = 61".into()), ..chosen(Some("a=b"), Some("b")) };
    assert_eq!(Choice::read(&choice.write()), choice);
    let odd = Choice { output_name: "two\nlines=".into(), ..choice.clone() };
    assert_eq!(Choice::read(&odd.write()), Choice { output_name: "two lines=".into(), ..choice });
    let old = Choice::read("VOLUND-APP 1\noutput=a\ninput=\nmidi=*\nrate=96000\nframes=64\n");
    assert_eq!(old.sound, Wanted { output: Some("a".into()), input: None, rate: Some(96_000), frames: Some(64) });
    assert_eq!((&*old.output_name, old.midi), ("a", Midi::All), "without a name, the id has to do");
}
