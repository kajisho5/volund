//! Checks the text in the window by numbers, not by eye: all can be read back; none is cut, sticks out or overlaps (docs/spec.md, chapter 15 U04, and 16.2)

use super::gauge::readout;
use super::view::{SAMPLE, defaults, with_look, with_pages};
use super::*;
use crate::glue::{ActionInfo, PageInfo, ReadoutInfo};
use crate::runtime::inspect::Look as Wish;
use crate::view::button::Feel;
use crate::view::canvas::Said;
use crate::view::screen::Screen;
use crate::view::sheet::NAME;
use crate::view::{beat, font, gauge, look};

type Words = Vec<(Option<usize>, Said)>;

/// The window with these `values`
fn drawn(info: &'static PluginInfo, values: &[f64], wish: Wish) -> Screen {
    let mut screen = Screen::of(info, &wish, values);
    screen.settle(&wish, values, || Box::new(|_| None), |_| {});
    screen
}
fn texts(words: &Words) -> Vec<(&str, Option<usize>)> {
    words.iter().map(|(part, said)| (&*said.text, *part)).collect()
}

/// Text of different parts that overlaps, text that sticks out of the window, text that is cut, and text that became □
fn flaws(screen: &Screen) -> Vec<String> {
    let words = screen.words();
    let mut out = Vec::new();
    for (i, (part, said)) in words.iter().enumerate() {
        let a = said.area;
        if said.cut || said.lost > 0 {
            out.push(format!("cut, or not in the font: {said:?}"));
        }
        if a.x0 < 0.0 || a.y0 < 0.0 || a.x1 > screen.face.width || a.y1 > screen.face.height {
            out.push(format!("outside the window: {said:?}"));
        }
        for (other, near) in words[..i].iter().filter(|(other, _)| other != part) {
            let b = near.area;
            if a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1 {
                out.push(format!("overlap: {part:?} {:?} and {other:?} {:?}", said.text, near.text));
            }
        }
    }
    out
}

/// Sets of values with all the knobs at the ends, at the default, on the way, and at every step
fn settings(info: &PluginInfo) -> Vec<Vec<f64>> {
    let most = info.params.iter().map(|p| p.steps.len()).max().unwrap_or(0);
    let parts = [0.0, 1.0, 0.37, 0.61].map(|t| info.params.iter().map(|p| if p.steps.is_empty() { t } else { (t * p.host_max()).round() }).collect());
    let steps = (0..most).map(|i| info.params.iter().map(|p| if p.steps.is_empty() { 0.5 } else { (i % p.steps.len()) as f64 }).collect());
    [defaults(info)].into_iter().chain(parts).chain(steps).collect()
}

#[test]
fn words_height_of_a_capital_letter() {
    let glyph = font::letters("H", NAME).unwrap()[0].0;
    let mut ys = vec![0];
    // follows only the up and down of "m x y l dx dy …"
    let path = font::outline(glyph, 500.0);
    let numbers: Vec<i32> = path.replace('-', " -").split(|c: char| c.is_ascii_alphabetic() || c == ' ').filter_map(|x| x.parse().ok()).collect();
    numbers.chunks(2).for_each(|two| ys.push(ys.last().unwrap() + two[1]));
    let (low, high) = (ys.iter().min().unwrap(), ys.iter().max().unwrap());
    assert!((((high - low) as f32) / 1000.0 - font::TALL).abs() < 0.01, "{}", high - low);
}

#[test]
fn words_are_all_read_back() {
    let screen = drawn(&SAMPLE, &defaults(&SAMPLE), Wish { zoom: 2.0, ..Wish::default() });
    let words = screen.words();
    let all = texts(&words);
    for wanted in ["First Blade", "Drive", "6.0", "dB", "Tone", "Soft", "Hard", "Small Room", "Bypass"] {
        assert!(all.iter().any(|one| one.0 == wanted), "{wanted} is missing: {all:?}");
    }
    // places are numbers at normal size even when drawn at double size. A name is inside its own part
    for (part, said) in words.iter().filter_map(|(part, said)| Some(((*part)?, said))) {
        let place = screen.face.place(part).unwrap();
        assert!(said.area.x0 >= place.x - 1.0 && said.area.x1 <= place.x + place.width + 1.0, "{said:?} {place:?}");
        assert!(said.area.y0 >= place.y - 1.0 && said.area.y1 <= place.y + place.height + 14.0, "{said:?} {place:?}");
    }
}

#[test]
fn words_can_be_read_in_every_look() {
    for name in ["gather"].iter().chain(look::NAMES) {
        let info = if *name == "gather" { &SAMPLE } else { with_look(name) };
        for values in settings(info) {
            for zoom in [0.75, 1.0, 2.0] {
                let flaws = flaws(&drawn(info, &values, Wish { zoom, ..Wish::default() }));
                assert!(flaws.is_empty(), "{name} {values:?} {zoom}\n{}", flaws.join("\n"));
            }
        }
    }
}

#[test]
fn words_can_be_read_in_an_open_list() {
    let values = defaults(&SAMPLE);
    let screen = drawn(&SAMPLE, &values, Wish { zoom: 1.0, ..Wish::default() });
    let room = (0..).map_while(|i| screen.face.place(i)).position(|place| place.param == 9).unwrap();
    let screen = drawn(&SAMPLE, &values, Wish { zoom: 1.0, open: room as i32 + 1, ..Wish::default() });
    let words = screen.words();
    for step in ["Small Room", "Large Hall", "Cathedral", "Plate"] {
        assert!(words.iter().any(|(part, said)| *part == Some(room) && said.text == step && !said.cut), "{:?}", texts(&words));
    }
}

#[test]
fn words_can_be_read_with_pages_meters_and_buttons() {
    let readouts: Vec<_> = gauge::ALL.iter().take(4).enumerate().map(|(i, gauge)| ReadoutInfo { name: "Low Band", ..readout(gauge, i) }).collect();
    let action = |(i, look): (usize, &&'static beat::Look)| ActionInfo { id: "x", name: "Capture", help: "", slot: 7, look, feel: if i % 2 == 0 { Feel::Press } else { Feel::Hold } };
    for from in 0..beat::ALL.len() {
        let actions: Vec<_> = beat::ALL.iter().cycle().skip(from).take(3).enumerate().map(action).collect();
        let info = Box::leak(Box::new(PluginInfo { actions: actions.leak(), readouts: readouts.clone().leak(), ..*with_pages(20, false) }));
        for page in 0..info.pages.len() as i32 {
            let flaws = flaws(&drawn(info, &defaults(info), Wish { zoom: 1.0, page, ..Wish::default() }));
            assert!(flaws.is_empty(), "{from} {page}\n{}", flaws.join("\n"));
        }
    }
}

/// Long names, and letters that are not in the font, are not overlooked
#[test]
fn words_tell_where_they_are_cut() {
    let named = |name: &'static str| -> &'static PluginInfo {
        let params = SAMPLE.params.iter().map(|p| ParamInfo { name: if p.id == "drive" { name } else { p.name }, ..*p }).collect::<Vec<_>>();
        Box::leak(Box::new(PluginInfo { params: params.leak(), ..SAMPLE }))
    };
    let of = |name| drawn(named(name), &defaults(&SAMPLE), Wish { zoom: 1.0, ..Wish::default() }).words();
    let long = of("Automatic Gain Compensation Mode");
    let cut: Vec<_> = long.iter().filter(|(_, said)| said.cut).collect();
    assert!(cut.len() == 1 && cut[0].1.text.starts_with("Automatic") && cut[0].1.text.ends_with('…'), "{:?}", texts(&long));
    let strange = of("เสียง");
    let lost: Vec<_> = strange.iter().filter(|(_, said)| said.lost > 0).collect();
    assert!(lost.len() == 1 && lost[0].1.text == "เสียง" && lost[0].1.lost == 5, "{:?}", texts(&strange));
}

/// Even when the name of the product and the names of the pages are long, they do not overlap other text
#[test]
fn words_long_names_of_the_product_and_the_pages() {
    let names = ["Main Controls and Colour", "Sidechain Filter Section", "Output Stage and Metering"];
    let pages: Vec<PageInfo> = with_pages(20, false).pages.iter().zip(names).map(|(page, name)| PageInfo { name, params: page.params }).collect();
    const LONG: &std::ffi::CStr = c"Extraordinarily Long Product Name 2000 with Everything";
    let paged = PluginInfo { name: LONG, pages: pages.leak(), ..*with_pages(20, false) };
    let narrow = PluginInfo { name: LONG, params: SAMPLE.params.iter().take(4).map(|p| ParamInfo { ..*p }).collect::<Vec<_>>().leak(), ..SAMPLE };
    for info in [paged, narrow] {
        let info = Box::leak(Box::new(info));
        let screen = drawn(info, &defaults(info), Wish { zoom: 1.0, ..Wish::default() });
        let flaws: Vec<_> = flaws(&screen).into_iter().filter(|flaw| !flaw.starts_with("cut")).collect();
        assert!(flaws.is_empty(), "{}", flaws.join("\n"));
    }
}
