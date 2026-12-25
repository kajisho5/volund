//! 窓に描いた文字を、絵を見ずに数字で確かめる：全部を読み戻せること、切れない・はみ出さない・重ならないこと（docs/spec.md 15 章の U04・16.2）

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

/// `values` のときの窓
fn drawn(info: &'static PluginInfo, values: &[f64], wish: Wish) -> Screen {
    let mut screen = Screen::of(info, &wish, values);
    screen.settle(&wish, values, || Box::new(|_| None), |_| {});
    screen
}
fn texts(words: &Words) -> Vec<(&str, Option<usize>)> {
    words.iter().map(|(part, said)| (&*said.text, *part)).collect()
}

/// 部品の違う文字どうしの重なり、窓からのはみ出し、切れた文字、□ になった文字
fn flaws(screen: &Screen) -> Vec<String> {
    let words = screen.words();
    let mut out = Vec::new();
    for (i, (part, said)) in words.iter().enumerate() {
        let a = said.area;
        if said.cut || said.lost > 0 {
            out.push(format!("切れたか、書体にない：{said:?}"));
        }
        if a.x0 < 0.0 || a.y0 < 0.0 || a.x1 > screen.face.width || a.y1 > screen.face.height {
            out.push(format!("窓の外：{said:?}"));
        }
        for (other, near) in words[..i].iter().filter(|(other, _)| other != part) {
            let b = near.area;
            if a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1 {
                out.push(format!("重なり：{part:?} {:?} と {other:?} {:?}", said.text, near.text));
            }
        }
    }
    out
}

/// 値を、全部のつまみで、端・初め・途中・どの段階にもした組
fn settings(info: &PluginInfo) -> Vec<Vec<f64>> {
    let most = info.params.iter().map(|p| p.steps.len()).max().unwrap_or(0);
    let parts = [0.0, 1.0, 0.37, 0.61].map(|t| info.params.iter().map(|p| if p.steps.is_empty() { t } else { (t * p.host_max()).round() }).collect());
    let steps = (0..most).map(|i| info.params.iter().map(|p| if p.steps.is_empty() { 0.5 } else { (i % p.steps.len()) as f64 }).collect());
    [defaults(info)].into_iter().chain(parts).chain(steps).collect()
}

#[test]
fn 文字_大文字の高さ() {
    let glyph = font::letters("H", NAME).unwrap()[0].0;
    let mut ys = vec![0];
    // 「m x y l dx dy …」の、縦だけをたどる
    let path = font::outline(glyph, 500.0);
    let numbers: Vec<i32> = path.replace('-', " -").split(|c: char| c.is_ascii_alphabetic() || c == ' ').filter_map(|x| x.parse().ok()).collect();
    numbers.chunks(2).for_each(|two| ys.push(ys.last().unwrap() + two[1]));
    let (low, high) = (ys.iter().min().unwrap(), ys.iter().max().unwrap());
    assert!((((high - low) as f32) / 1000.0 - font::TALL).abs() < 0.01, "{}", high - low);
}

#[test]
fn 文字_全部を読み戻す() {
    let screen = drawn(&SAMPLE, &defaults(&SAMPLE), Wish { zoom: 2.0, ..Wish::default() });
    let words = screen.words();
    let all = texts(&words);
    for wanted in ["First Blade", "Drive", "6.0", "dB", "Tone", "Soft", "Hard", "Small Room", "Bypass"] {
        assert!(all.iter().any(|one| one.0 == wanted), "{wanted} がない：{all:?}");
    }
    // 場所は、2 倍で描いても等倍の数。名前は、その部品の中にある
    for (part, said) in words.iter().filter_map(|(part, said)| Some(((*part)?, said))) {
        let place = screen.face.place(part).unwrap();
        assert!(said.area.x0 >= place.x - 1.0 && said.area.x1 <= place.x + place.width + 1.0, "{said:?} {place:?}");
        assert!(said.area.y0 >= place.y - 1.0 && said.area.y1 <= place.y + place.height + 14.0, "{said:?} {place:?}");
    }
}

#[test]
fn 文字_どの見た目でも読める() {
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
fn 文字_開いた一覧でも読める() {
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
fn 文字_ページとメーターとボタンでも読める() {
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

/// 長い名前や、書体にない文字は、見逃さない
#[test]
fn 文字_切れたところが分かる() {
    let named = |name: &'static str| -> &'static PluginInfo {
        let params = SAMPLE.params.iter().map(|p| ParamInfo { name: if p.id == "drive" { name } else { p.name }, ..*p }).collect::<Vec<_>>();
        Box::leak(Box::new(PluginInfo { params: params.leak(), ..SAMPLE }))
    };
    let of = |name| drawn(named(name), &defaults(&SAMPLE), Wish { zoom: 1.0, ..Wish::default() }).words();
    let long = of("Automatic Gain Compensation Mode");
    let cut: Vec<_> = long.iter().filter(|(_, said)| said.cut).collect();
    assert!(cut.len() == 1 && cut[0].1.text.starts_with("Automatic") && cut[0].1.text.ends_with('…'), "{:?}", texts(&long));
    let strange = of("歪み");
    let lost: Vec<_> = strange.iter().filter(|(_, said)| said.lost > 0).collect();
    assert!(lost.len() == 1 && lost[0].1.text == "歪み" && lost[0].1.lost == 2, "{:?}", texts(&strange));
}

/// 製品の名前とページの名前が長くても、ほかの文字に重ならない
#[test]
fn 文字_製品とページの長い名前() {
    let names = ["Main Controls and Colour", "Sidechain Filter Section", "Output Stage and Metering"];
    let pages: Vec<PageInfo> = with_pages(20, false).pages.iter().zip(names).map(|(page, name)| PageInfo { name, params: page.params }).collect();
    const LONG: &std::ffi::CStr = c"Extraordinarily Long Product Name 2000 with Everything";
    let paged = PluginInfo { name: LONG, pages: pages.leak(), ..*with_pages(20, false) };
    let narrow = PluginInfo { name: LONG, params: SAMPLE.params.iter().take(4).map(|p| ParamInfo { ..*p }).collect::<Vec<_>>().leak(), ..SAMPLE };
    for info in [paged, narrow] {
        let info = Box::leak(Box::new(info));
        let screen = drawn(info, &defaults(info), Wish { zoom: 1.0, ..Wish::default() });
        let flaws: Vec<_> = flaws(&screen).into_iter().filter(|flaw| !flaw.starts_with("切れた")).collect();
        assert!(flaws.is_empty(), "{}", flaws.join("\n"));
    }
}
