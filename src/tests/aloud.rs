//! What a screen reader finds in the window, and what it may ask for (docs/spec.md 11.7)

use super::place::{leak, own, pad, placed, put};
use super::press::ACTIONS;
use super::view::{SAMPLE, defaults};
use crate::glue::{ActionInfo, Curve, PageInfo, ParamInfo, PlaceInfo, PluginInfo, ReadoutInfo, Reading, What};
use crate::runtime::wire::News;
use crate::view::kit::meter;
use crate::view::foot::{Column, Entry, Foot, Want};
use crate::view::line::at;
use crate::view::parts::Kind;
use crate::view::piece::{Key, Phase, Touch};
use crate::view::screen::aloud::{Aloud, Is, Item, Told, Who, Wish};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::LIGHT;

const FRAME: f32 = 1.0 / 60.0;

/// Every kind of part, buttons, a sound with a name, and a help for each
fn explained() -> &'static PluginInfo {
    let params: Vec<_> = SAMPLE.params.iter().map(|p| ParamInfo { help: format!("What {} does", p.name).leak(), ..*p }).collect();
    let actions: Vec<_> = ACTIONS.iter().map(|a| ActionInfo { help: format!("What {} does", a.name).leak(), ..*a }).collect();
    leak(PluginInfo { params: params.leak(), actions: actions.leak(), ..SAMPLE })
}
/// The part of the product moves Tone and Drive
fn with_pad() -> &'static PluginInfo {
    placed(explained(), vec![put(What::Param(6), 10.0, 60.0), put(What::Param(9), 120.0, 60.0), put(own(pad, &[7, 6]), 260.0, 60.0)])
}

struct Desk {
    screen: Screen,
    values: Vec<f64>,
}
impl Desk {
    fn new(info: &'static PluginInfo) -> Self {
        let values = defaults(info);
        let mut screen = Screen::new(info, LIGHT, 1.5, &values);
        screen.name("Warm Bus", false);
        let mut desk = Desk { screen, values };
        desk.settle();
        desk
    }
    fn heed(&mut self, acts: Vec<Act>) -> Vec<Act> {
        for act in &acts {
            if let Act::Turn(param, to) = act {
                self.values[*param] = *to;
            }
        }
        self.settle();
        acts
    }
    fn settle(&mut self) {
        (0..120).for_each(|_| _ = self.screen.step(&self.values, FRAME));
    }
    fn grant(&mut self, who: Who, wish: Wish) -> Vec<Act> {
        let mut acts = Vec::new();
        self.screen.grant(who, wish, &mut acts);
        self.heed(acts)
    }
    fn key(&mut self, key: Key) -> bool {
        let mut acts = Vec::new();
        let used = self.screen.key(key, false, &mut acts);
        self.heed(acts);
        used
    }
    fn touch(&mut self, phase: Phase, x: f32, y: f32) -> Vec<Act> {
        let (p, mut acts) = (at(x, y), Vec::new());
        self.screen.touch(&Touch { phase, at: p, from: p, turn: at(0.0, 1.0), taps: 1, fine: false }, &mut acts);
        self.heed(acts)
    }
    fn told(&self) -> Told {
        self.screen.aloud()
    }
    fn item(&self, who: Who) -> Item {
        self.told().find(who).unwrap_or_else(|| panic!("there is no {who:?}")).clone()
    }
    fn part(&self, kind: Kind) -> (Who, usize) {
        let i = self.screen.face.parts.iter().position(|part| part.kind == kind && !self.screen.face.info().params[part.param].is_bypass()).unwrap();
        (Who::Part(i), self.screen.face.parts[i].param)
    }
}

/// Everything that can be touched has its name, its help, its value in words and in numbers, and the place where it is drawn
#[test]
fn aloud_tells_everything_in_the_window() {
    for info in [explained(), with_pad()] {
        let desk = Desk::new(info);
        let (told, face) = (desk.told(), &desk.screen.face);
        assert_eq!((told.title, told.focus), ("First Blade", None));
        let of = |i: usize| (told.find(Who::Part(i)).unwrap(), &face.parts[i]);
        for (item, part) in (0..face.parts.len()).map(of) {
            let (p, host) = (&info.params[part.param], desk.values[part.param]);
            assert_eq!((&*item.name, &*item.help, item.value.clone(), item.keys), (p.name, p.help, p.format(host), true));
            assert_eq!(item.is, if part.kind == Kind::Switch { Is::Switch } else { Is::Value }, "{}", p.name);
            let way = item.way.unwrap();
            assert_eq!((way.now, way.end), if p.curve == Curve::Step { (host, p.host_max()) } else { (host * 100.0, 100.0) });
            // Pressing in the middle of what is told touches that very part
            let [left, top, right, bottom] = item.area;
            assert!(left >= 0.0 && top >= 0.0 && right <= desk.screen.width as f32 && bottom <= desk.screen.height as f32, "{}: {:?}", p.name, item.area);
            assert_eq!(told.at((left + right) * 0.5, (top + bottom) * 0.5), Some(item));
            let real = part.lens.real(part.area);
            assert!((left - real.x0 * 1.5).abs() < 1.0 && (bottom - real.y1 * 1.5).abs() < 1.0);
        }
        for (i, press) in face.buttons.iter().enumerate() {
            let (item, action) = (desk.item(Who::Button(i)), &info.actions[press.action]);
            assert_eq!((&*item.name, &*item.help, item.is), (action.name, action.help, Is::Button));
        }
        if info.ui.places.is_empty() {
            assert_eq!(told.items.iter().filter(|item| item.is == Is::Button).count(), face.buttons.len() + 1);
            assert_eq!(desk.item(Who::Sound).title(), "Sound: Warm Bus");
        }
        let mut numbers: Vec<_> = told.items.iter().map(|item| item.who.number()).collect();
        let count = numbers.len();
        numbers.sort_unstable();
        numbers.dedup();
        assert!(numbers.len() == count && numbers[0] > 0, "two things have the same number");
    }
    // A part of the product: one for each knob it moves
    let desk = Desk::new(with_pad());
    let own: Vec<_> = desk.told().items.into_iter().filter(|item| matches!(item.who, Who::Own(..))).map(|item| (item.name, item.value, item.keys)).collect();
    assert_eq!(own, [("Tone".into(), "12.0 kHz".into(), true), ("Drive".into(), "6.0 dB".into(), false)]);
}

/// Values go where the reader asks, with one grab and one release, and in no other way than with the keys
#[test]
fn aloud_values_move() {
    let mut desk = Desk::new(with_pad());
    let (knob, drive) = desk.part(Kind::Knob);
    assert_eq!(desk.grant(knob, Wish::Put(50.0)), [Act::Grab(drive), Act::Turn(drive, 0.5), Act::Free(drive)]);
    assert_eq!(desk.item(knob).value, "12.0 dB");
    assert_eq!(desk.grant(knob, Wish::Write(" 18 dB ".into())), [Act::Grab(drive), Act::Turn(drive, 0.75), Act::Free(drive)]);
    desk.grant(knob, Wish::Step(1));
    assert!((desk.values[drive] - 0.76).abs() < 1e-9);
    desk.grant(knob, Wish::Step(-1));
    assert!((desk.values[drive] - 0.75).abs() < 1e-9);
    // What is not a value changes nothing, and what is too far stops at the end
    for wish in [Wish::Put(f64::NAN), Wish::Put(f64::INFINITY), Wish::Write("loud".into()), Wish::Write(String::new())] {
        assert_eq!(desk.grant(knob, wish.clone()), [], "{wish:?}");
    }
    desk.grant(knob, Wish::Put(1e300));
    assert_eq!(desk.values[drive].to_bits(), 1.0_f64.to_bits());
    // With steps: the number of the step, or its name
    let (room, param) = desk.part(Kind::List);
    desk.grant(room, Wish::Put(2.2));
    assert_eq!((desk.values[param], desk.item(room).value), (2.0, "Cathedral".into()));
    desk.grant(room, Wish::Write("large hall".into()));
    assert_eq!(desk.item(room).value, "Large Hall");
    desk.grant(room, Wish::Step(1));
    assert_eq!(desk.item(room).value, "Cathedral");
    // The knobs that a part of the product moves
    let i = desk.told().items.iter().find_map(|item| if let Who::Own(i, 1) = item.who { Some(i) } else { None }).unwrap();
    desk.grant(Who::Own(i, 1), Wish::Put(25.0));
    assert_eq!((desk.item(Who::Own(i, 1)).value, desk.item(knob).value), ("6.0 dB".into(), "6.0 dB".into()));
}

/// The reader brings the keys to a part. From then on they stay in the window, and Space presses, until Escape or a press of the mouse
#[test]
fn aloud_focus_takes_the_keys_until_escape() {
    let mut desk = Desk::new(explained());
    let (switch, param) = desk.part(Kind::Switch);
    // Without a reader, Space is left to the host: it plays and stops
    desk.key(Key::Tab);
    assert!(!desk.key(Key::Char(' ')) && !desk.screen.takes_keys());
    desk.key(Key::Escape);

    let ends: [fn(&mut Desk); 3] = [|desk| _ = desk.key(Key::Escape), |desk| _ = desk.touch(Phase::Down, 1.0, 1.0), |desk| desk.screen.leave()];
    for end in ends {
        let before = desk.values[param];
        assert_eq!(desk.grant(switch, Wish::Focus), []);
        assert_eq!((desk.told().focus, desk.screen.takes_keys()), (Some(switch), true));
        assert!(desk.key(Key::Char(' ')));
        assert_ne!(desk.values[param].to_bits(), before.to_bits());
        assert!(desk.key(Key::Tab) && desk.screen.takes_keys());
        let next = desk.told().focus;
        assert!(next.is_some() && next != Some(switch));
        end(&mut desk);
        assert_eq!((desk.told().focus, desk.screen.takes_keys()), (None, false));
        desk.touch(Phase::Up, 1.0, 1.0);
    }
}

/// While a list is open there are only its rows, and while something is typed there is only the field
#[test]
fn aloud_lists_and_fields() {
    let mut desk = Desk::new(explained());
    let (room, param) = desk.part(Kind::List);
    desk.grant(room, Wish::Press);
    let told = desk.told();
    assert_eq!(told.items.iter().map(|item| (&*item.name, item.is, item.on)).collect::<Vec<_>>(), [
        ("Small Room", Is::Row, true), ("Large Hall", Is::Row, false), ("Cathedral", Is::Row, false), ("Plate", Is::Row, false),
    ]);
    assert_eq!(told.focus, Some(Who::Row(0)));
    // What is told of a row is where it is drawn
    let [left, top, right, bottom] = desk.item(Who::Row(2)).area;
    desk.touch(Phase::Over, (left + right) * 0.5 / 1.5, (top + bottom) * 0.5 / 1.5);
    assert_eq!(desk.told().focus, Some(Who::Row(2)));
    // What was there before the list opened is not there now
    assert_eq!(desk.grant(room, Wish::Put(3.0)), []);
    desk.grant(Who::Row(3), Wish::Focus);
    assert_eq!(desk.told().focus, Some(Who::Row(3)));
    desk.grant(Who::Row(1), Wish::Press);
    assert_eq!((desk.values[param], desk.told().focus), (1.0, Some(room)));

    let (knob, param) = desk.part(Kind::Knob);
    desk.grant(knob, Wish::Press);
    let field = desk.item(Who::Text(0));
    assert_eq!((desk.told().items.len(), field.is, &*field.value, desk.told().focus), (1, Is::Field, "", Some(Who::Text(0))));
    assert!(field.help.contains(&SAMPLE.params[param].format(desk.values[param])), "{}", field.help);
    // It cannot be read: the reader hears why, as a new thing
    desk.grant(Who::Text(0), Wish::Write("loud".into()));
    assert_eq!(desk.item(Who::Text(0)).value, "loud");
    desk.grant(Who::Text(0), Wish::Press);
    assert_eq!(desk.item(Who::Text(1)).name, format!("{}: this cannot be read", SAMPLE.params[param].name));
    desk.grant(Who::Text(1), Wish::Write("12".into()));
    desk.grant(Who::Text(0), Wish::Press);
    assert_eq!((desk.item(knob).value, desk.told().focus), (SAMPLE.params[param].format(SAMPLE.params[param].parse("12").unwrap()), Some(knob)));
}

/// Whatever is asked of whatever thing, at any moment: nothing breaks, no knob stays held, and what is not there is passed over
#[test]
fn aloud_any_wish_at_any_moment() {
    let mut seed = 5_u32;
    let mut dice = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % n
    };
    for (info, alone) in [(explained(), false), (with_pad(), false), (with_pad(), true)] {
        let mut desk = Desk::new(info);
        if alone {
            desk.screen.stand_alone();
            desk.settle();
        }
        let (mut held, mut moved) = (0_i32, 0);
        for _ in 0..3000 {
            let all = desk.told().items;
            // One time in 8, something that is not there now
            let who = if dice(8) == 0 { [Who::Row(2), Who::Text(9), Who::Part(200), Who::Own(7, 3), Who::Page(9), Who::Meter(0), Who::Foot(1)][dice(7)] } else { all[dice(all.len())].who };
            let wish = [Wish::Focus, Wish::Press, Wish::Step(1), Wish::Step(-1), Wish::Put(dice(140) as f64 - 20.0), Wish::Write("3".into()), Wish::Write("ü\u{0}\n".into())][dice(7)].clone();
            let mut acts = Vec::new();
            match dice(12) {
                0 => _ = desk.screen.key(Key::Escape, false, &mut acts),
                1 => {
                    let p = at(dice(500) as f32, dice(300) as f32);
                    let phase = [Phase::Down, Phase::Up][dice(2)];
                    desk.screen.touch(&Touch { phase, at: p, from: p, turn: at(0.0, 0.0), taps: 1, fine: false }, &mut acts);
                }
                _ => desk.screen.grant(who, wish.clone(), &mut acts),
            }
            for act in &acts {
                match act {
                    Act::Grab(_) => held += 1,
                    Act::Free(_) => held -= 1,
                    Act::Turn(param, to) => {
                        assert!((0.0..=info.params[*param].host_max()).contains(to));
                        (desk.values[*param], moved) = (*to, moved + 1);
                    }
                    Act::Press(_) | Act::Play(..) => {}
                    Act::Fill => unreachable!("only the window hands over sounds"),
                }
            }
            assert!((0..=2).contains(&held), "{who:?} {wish:?}");
            desk.screen.step(&desk.values, FRAME);
            desk.screen.wants();
            for want in desk.screen.foot().map(Foot::wants).unwrap_or_default() {
                if let Want::Rows(column) = want {
                    desk.screen.unfold_foot(column, vec!["None".into(), "Studio".into(), "Hall".into()], 1);
                }
            }
            let told = desk.told();
            assert!(!told.items.is_empty() && told.focus.is_none_or(|who| told.find(who).is_some()), "{who:?} {wish:?}");
        }
        desk.touch(Phase::Up, 0.0, 0.0);
        assert!(moved > 100, "{moved}");
    }
}

/// In a program without a DAW, the row below the window is there too. What its list shows is read and chosen like any other
#[test]
fn aloud_row_of_the_devices() {
    let mut desk = Desk::new(explained());
    desk.screen.stand_alone();
    desk.settle();
    for (column, text, unit) in [(Column::Output, "Studio Out", ""), (Column::Rate, "48", "kHz"), (Column::Delay, "11", "ms")] {
        desk.screen.foot().unwrap().show(column, Entry { text: text.into(), unit, gone: false });
    }
    let row: Vec<_> = desk.told().items.into_iter().filter(|item| matches!(item.who, Who::Foot(_))).collect();
    assert_eq!(row.iter().map(|item| (item.title(), item.is, item.keys)).collect::<Vec<_>>(), [
        ("Output: Studio Out".to_string(), Is::Button, true), ("Input".into(), Is::Button, true), ("Rate: 48 kHz".into(), Is::Button, true), ("Delay: 11 ms".into(), Is::Meter, false),
    ]);
    // The keys go through the whole window and then along the row
    let mut way = Vec::new();
    for _ in 0..desk.told().items.iter().filter(|item| item.keys).count() {
        desk.key(Key::Tab);
        way.extend(desk.told().focus);
    }
    assert_eq!(way[way.len() - 3..], [Who::Foot(0), Who::Foot(1), Who::Foot(2)]);

    for (i, column) in [Column::Output, Column::Input, Column::Rate].into_iter().enumerate() {
        desk.grant(Who::Foot(i), Wish::Focus);
        assert_eq!(desk.told().focus, Some(Who::Foot(i)));
        desk.grant(Who::Foot(i), Wish::Press);
        assert_eq!(desk.screen.foot().unwrap().wants(), [Want::Rows(column)]);
        desk.screen.unfold_foot(column, vec!["None".into(), "Studio In".into()], 0);
        desk.settle();
        assert_eq!(desk.told().items.iter().map(|item| (&*item.name, item.on)).collect::<Vec<_>>(), [("None", true), ("Studio In", false)]);
        // What is told of a row is where it is drawn
        let [left, top, right, bottom] = desk.item(Who::Row(1)).area;
        let p = desk.screen.place((left + right) * 0.5, (top + bottom) * 0.5);
        desk.touch(Phase::Over, p.x, p.y);
        assert_eq!(desk.told().focus, Some(Who::Row(1)));
        desk.grant(Who::Row(1), Wish::Press);
        assert_eq!(desk.screen.foot().unwrap().wants(), [Want::Take(column, 1)]);
        desk.settle();
    }
    // The delay can only be read, and a refusal is read in the place of what it is about
    desk.grant(Who::Foot(3), Wish::Press);
    assert_eq!((desk.screen.foot().unwrap().wants(), desk.told().focus), (vec![], Some(Who::Foot(2))));
    desk.screen.foot().unwrap().refuse(Column::Rate, "96".into(), "Cannot be used");
    assert_eq!(desk.item(Who::Foot(2)).title(), "Cannot be used: 96");
}

/// The names of the pages are always there. Of the rest, only what is on the page that is shown
#[test]
fn aloud_pages() {
    let pages = &[PageInfo { name: "One", params: &[6] }, PageInfo { name: "Two", params: &[7] }];
    let info = leak(PluginInfo { pages, auto_pages: false, actions: ACTIONS, ..*explained() });
    let on = |page: usize, place: PlaceInfo| PlaceInfo { page: Some(page), ..place };
    let places = vec![put(What::Pages, 10.0, 0.0), on(0, put(own(pad, &[6, 7]), 10.0, 50.0)), on(1, put(What::Action(0), 10.0, 60.0)), on(1, put(What::Param(7), 200.0, 50.0))];
    let mut desk = Desk::new(placed(info, places));
    let names = |desk: &Desk| desk.told().items.iter().map(|item| (item.name.clone(), item.on)).collect::<Vec<_>>();
    let as_text = |names: &[(&str, bool)]| names.iter().map(|(name, on)| ((*name).to_string(), *on)).collect::<Vec<_>>();
    assert_eq!(names(&desk), as_text(&[("One", true), ("Two", false), ("Drive", false), ("Tone", false)]));
    // Pressing where the name of the page is told to be turns to it, and so does the wish
    let [left, top, right, bottom] = desk.item(Who::Page(1)).area.map(|x| x / 1.5);
    desk.touch(Phase::Down, (left + right) * 0.5, (top + bottom) * 0.5);
    desk.touch(Phase::Up, (left + right) * 0.5, (top + bottom) * 0.5);
    let two = as_text(&[("One", false), ("Two", true), ("Tone", false), (ACTIONS[0].name, false)]);
    assert_eq!(names(&desk), two);
    desk.grant(Who::Page(0), Wish::Press);
    assert_eq!(names(&desk).len(), 4);
    assert!(desk.item(Who::Page(0)).on);
    desk.grant(Who::Page(1), Wish::Press);
    assert_eq!(names(&desk), two);
}

/// Turning the page does not take the keys from a reader, neither with Tab nor by pressing the name of a page
#[test]
fn aloud_keys_stay_when_the_page_turns() {
    let pages = &[PageInfo { name: "One", params: &[6] }, PageInfo { name: "Two", params: &[7] }];
    let on = |page: usize, place: PlaceInfo| PlaceInfo { page: Some(page), ..place };
    let info = leak(PluginInfo { pages, auto_pages: false, ..*explained() });
    let mut desk = Desk::new(placed(info, vec![put(What::Pages, 10.0, 0.0), on(0, put(What::Param(6), 10.0, 50.0)), on(1, put(What::Param(7), 10.0, 50.0))]));
    let parts = [6, 7].map(|param| Who::Part(desk.screen.face.parts.iter().position(|part| info.params[part.param].n == param).unwrap()));
    desk.grant(parts[0], Wish::Focus);
    desk.key(Key::Tab);
    assert_eq!((desk.screen.takes_keys(), desk.told().focus), (true, Some(parts[1])));
    desk.grant(Who::Page(0), Wish::Press);
    assert_eq!((desk.screen.takes_keys(), desk.told().focus), (true, Some(parts[0])));
    desk.key(Key::Escape);
    // Without a reader nobody takes them
    desk.key(Key::Tab);
    desk.grant(Who::Page(1), Wish::Press);
    assert_eq!((desk.screen.takes_keys(), desk.told().focus), (false, None));
}

/// A part of the product that moves a switch: pressing it changes that switch, and nothing else
#[test]
fn aloud_switch_of_a_part_of_the_product() {
    let all = explained();
    let switch = all.params.iter().position(|p| p.steps.len() == 2 && crate::view::look::is_switch(p.steps) && !p.is_bypass());
    let params: Vec<_> = all.params.iter().enumerate().map(|(i, p)| if i == 8 { ParamInfo { steps: &["Off", "On"], curve: Curve::Step, min: 0.0, max: 1.0, default: 0.0, ..*p } } else { ParamInfo { ..*p } }).collect();
    let (info, param) = switch.map_or_else(|| (leak(PluginInfo { params: params.leak(), ..*all }), 8), |i| (all, i));
    let mut desk = Desk::new(placed(info, vec![put(own(pad, Box::leak(Box::new([info.params[6].n, info.params[param].n]))), 10.0, 60.0)]));
    assert_eq!(desk.item(Who::Own(0, 1)).is, Is::Switch);
    let before = desk.item(Who::Own(0, 1)).on;
    for on in [!before, before] {
        let acts = desk.grant(Who::Own(0, 1), Wish::Press);
        assert!(matches!(acts[..], [Act::Grab(a), Act::Turn(b, _), Act::Free(c)] if [a, b, c] == [param; 3]), "{acts:?}");
        assert_eq!(desk.item(Who::Own(0, 1)).on, on);
    }
}

/// What a reader is told first is from when the window opened. All that has changed since is told right after, and from then on only what it is at
#[test]
fn aloud_what_changed_before_the_reader_came() {
    let mut desk = Desk::new(explained());
    let (aloud, (knob, param)) = (Aloud::default(), desk.part(Kind::Knob));
    aloud.tell(desk.told());
    aloud.news();
    desk.values[param] = 0.9;
    desk.settle();
    let old = aloud.find(knob).unwrap().value;
    aloud.tell(desk.told());
    assert_eq!(aloud.news().values, [knob]);
    assert_ne!(aloud.find(knob).unwrap().value, old);
    desk.values[param] = 0.1;
    desk.settle();
    aloud.tell(desk.told());
    assert!(aloud.news().is_empty(), "automation does not make it speak");
}

/// A meter can be read: its name, and what it shows now
#[test]
fn aloud_meters() {
    let info = leak(PluginInfo { readouts: &[ReadoutInfo { id: "gr", name: "Reduction", unit: "dB", reading: Reading::Drop { slot: 0, max: 24.0 }, look: &meter::REDUCTION }], ..*explained() });
    let mut desk = Desk::new(info);
    let before = desk.item(Who::Meter(0));
    assert_eq!((&*before.name, before.is, before.keys), ("Reduction", Is::Meter, false));
    desk.screen.hear(&News { rate: 48000.0, late: 0, lit: [0; 4], sound: Default::default(), shown: vec![vec![6.0], vec![], vec![], vec![]] });
    desk.settle();
    let title = desk.item(Who::Meter(0)).title();
    assert!(title.starts_with("Reduction: ") && title.contains('6'), "{title}");
    assert_eq!(desk.grant(Who::Meter(0), Wish::Put(3.0)), []);
}

/// During a press of the mouse, nothing is taken away from it
#[test]
fn aloud_waits_for_the_mouse() {
    let mut desk = Desk::new(explained());
    let (knob, _) = desk.part(Kind::Knob);
    let area = desk.screen.face.parts[0].area;
    let Who::Part(i) = knob else { unreachable!() };
    let area = if i == 0 { area } else { desk.screen.face.parts[i].area };
    desk.touch(Phase::Down, (area.x0 + area.x1) * 0.5, area.y0 + 40.0);
    assert_eq!(desk.grant(knob, Wish::Put(10.0)), []);
    desk.touch(Phase::Up, (area.x0 + area.x1) * 0.5, area.y0 + 40.0);
    assert_eq!(desk.grant(knob, Wish::Put(10.0)).len(), 3);
}

/// The reader is told what it has to know, once, and is not flooded by automation
#[test]
fn aloud_news() {
    let mut desk = Desk::new(explained());
    let (aloud, (knob, param), (room, _)) = (Aloud::default(), desk.part(Kind::Knob), desk.part(Kind::List));
    aloud.tell(desk.told());
    assert!(!aloud.is_heard());
    aloud.news();
    assert_eq!(aloud.find(knob), Some(desk.item(knob)));
    assert!(aloud.is_heard());
    aloud.tell(desk.told()); // from here on it is kept up to date
    assert!(aloud.news().is_empty());
    // Automation moves a knob that the reader is not at: nothing to say, but the value is there when it asks
    desk.values[param] = 0.5;
    desk.settle();
    aloud.tell(desk.told());
    assert!(aloud.news().is_empty());
    assert_eq!(aloud.find(knob).unwrap().value, "12.0 dB");
    // What it asked for itself, it hears about
    aloud.wish(knob, Wish::Put(75.0));
    for (who, wish) in aloud.wishes() {
        desk.grant(who, wish);
    }
    aloud.tell(desk.told());
    let news = aloud.news();
    assert_eq!((news.changed, news.focus, news.values), (false, None, vec![knob]));
    assert!(aloud.news().is_empty() && aloud.wishes().is_empty());
    // Once. After that the knob moves by automation again, and there is nothing to say
    desk.values[param] = 0.25;
    desk.settle();
    aloud.tell(desk.told());
    assert!(aloud.news().is_empty());
    // The keys go somewhere, and a list opens
    desk.grant(room, Wish::Focus);
    aloud.tell(desk.told());
    let news = aloud.news();
    assert_eq!((news.changed, news.focus), (false, Some(room)));
    desk.grant(room, Wish::Press);
    aloud.tell(desk.told());
    let news = aloud.news();
    assert_eq!((news.changed, news.focus), (true, Some(Who::Row(0))));
    // What happened between two looks of the reader is not lost, even if the last frame brought nothing new
    desk.key(Key::Down);
    aloud.tell(desk.told());
    desk.key(Key::Escape);
    aloud.tell(desk.told());
    aloud.tell(desk.told());
    let news = aloud.news();
    assert_eq!((news.changed, news.focus), (true, Some(room)));
    // The window is closed: nothing is there any more
    aloud.close();
    assert!(aloud.is_closed() && aloud.find(knob).is_none() && aloud.told().items.is_empty());
}
