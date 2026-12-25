//! 窓のボタン：並び、押したとき、長押し、進み具合、キー、音に届くまで（docs/spec.md 5.5・11.1）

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

const NAMES: [&str; 8] = ["Learn", "Clear", "Tap", "Capture Room Noise", "Freeze", "Reset Peak Hold", "Undo", "Randomize"];

/// 見本に、ボタンを `count` 個足す。奇数番目は長押し。見た目は `look` から順に、1 つずつ違うもの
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
        assert!(acts.iter().all(|act| !matches!(act, Act::Press(_))), "押したことは、まとめて presses() で渡す");
    }
    /// ここまでに決まったもの
    fn presses(&mut self) -> Vec<usize> {
        self.screen.presses().collect()
    }
    /// 1/60 秒ずつ進める。戻り値は、動き続けた長さ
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
        let area = self.screen.face.buttons[button];
        at((area.x0 + area.x1) * 0.5, (area.y0 + area.y1) * 0.5)
    }
    fn picture(&mut self) -> Vec<u32> {
        let mut to = vec![0; self.screen.width * self.screen.height];
        self.screen.canvas.spoil_all();
        self.screen.paint_into(&mut to);
        to
    }
    /// 製品が見せた進み具合を、窓に届ける
    fn show(&mut self, button: usize, values: &[f32]) {
        let mut news = News { rate: 48000.0, ..News::default() };
        news.shown = (0..self.screen.face.buttons.len()).map(|i| if i == button { values.to_vec() } else { vec![0.0; values.len()] }).collect();
        self.screen.hear(&news);
    }
}

pub(super) const PUSHES: [Push; 4] = [Push::Rest, Push::Down, Push::Filling, Push::Alone];
pub(super) const TURNS: [Turn; 7] = [Turn::Down, Turn::Enter, Turn::Wait, Turn::Up, Turn::Lost, Turn::Full, Turn::Done];

#[test]
fn ボタン_表の約束() {
    for (push, feel, turn) in PUSHES.iter().flat_map(|p| [Feel::Press, Feel::Hold, Feel::Either].map(|f| (*p, f))).flat_map(|(p, f)| TURNS.map(|t| (p, f, t))) {
        let (to, act) = next(push, feel, turn);
        let what = format!("{feel:?} の {push:?}、{turn:?} → {to:?}、{act:?}");
        let fires = matches!(act, Do::Tap | Do::Fire | Do::Complete);
        assert!(!fires || to == Push::Rest, "決まったら、離れたことにする。続けて 2 回は決まらない：{what}");
        assert!(!fires || push != Push::Rest || turn == Turn::Enter, "押していないのに、決まらない：{what}");
        assert!(!fires || !matches!(turn, Turn::Lost | Turn::Done | Turn::Down | Turn::Wait), "決まるのは、離す・Enter・最後まで押す、だけ：{what}");
        assert!(!(fires && feel == Feel::Hold) || turn == Turn::Full, "長押しは、最後まで押さないと決まらない：{what}");
        assert!(turn != Turn::Lost || to == Push::Rest, "取り上げられたら、離れる：{what}");
        assert!(turn != Turn::Done || to == push, "製品の作業が終わっても、押しは消えない：{what}");
        assert!(!matches!(turn, Turn::Up | Turn::Wait) || push != Push::Alone || to == push, "Enter で始めた長押しは、指と関係ない：{what}");
    }
}

/// 起こすこと
#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Down,
    Out,
    Up,
    UpOut,
    Leave,
    Enter,
    /// 少し待つ
    Short,
    /// 長押しが決まるまで待つ
    Long,
    /// 製品の作業が終わる
    Done,
}
const EVENTS: [Event; 9] = [Event::Down, Event::Out, Event::Up, Event::UpOut, Event::Leave, Event::Enter, Event::Short, Event::Long, Event::Done];

/// どの順番で押しても、押した分だけ決まり、最後は必ず元の絵で止まる
#[test]
fn ボタン_全部の順番で_押した分だけ決まる() {
    for feel in [Feel::Press, Feel::Hold] {
        let area = Area { x0: 0.0, y0: 0.0, x1: 98.0, y1: 38.0 };
        let mut button = Button::new("Learn", &beat::LAP, feel, area);
        // 指で押しているか、Enter の長押しが進んでいるか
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
            assert_eq!(fired, want, "{feel:?} の {n} 番目の {event:?}");
        }
        button.leave();
        (0..240).for_each(|_| _ = button.step(1.0 / 60.0));
        assert_eq!(button.step(1.0 / 60.0), (false, false), "{feel:?}：止まらない");
    }
}

/// つまみと同じ列にそろい、窓の中で、ほかのものと重ならない
#[test]
fn ボタン_並び() {
    for count in 1..=8 {
        let info = with(&SAMPLE, count);
        let (plain, face) = (Face::standard(&SAMPLE), Face::standard(info));
        assert_eq!((face.width, face.buttons.len()), (plain.width, count), "ボタンのために、横には広げない");
        assert!(face.height >= plain.height && Face::standard(with(&SAMPLE, 0)).height == plain.height);
        let areas: Vec<_> = face.parts.iter().map(|part| part.area).chain(face.buttons.iter().copied()).collect();
        for (i, a) in areas.iter().enumerate() {
            assert!(a.x0 >= 0.0 && a.y0 >= 0.0 && a.x1 <= face.width && a.y1 <= face.height, "{count} 個の {i} 番");
            assert!(areas[..i].iter().all(|b| a.x1 <= b.x0 || b.x1 <= a.x0 || a.y1 <= b.y0 || b.y1 <= a.y0), "{count} 個の {i} 番が重なる");
        }
        for button in &face.buttons {
            assert!(plain.parts.iter().any(|part| part.area.x0 == button.x0), "つまみの列にそろっていない");
        }
    }
    // 選ぶものの右に空きがあれば、そこに入り、窓は高くならない。名前の下の線と、枠の下がそろう
    let params: &'static [ParamInfo] = SAMPLE.params.iter().filter(|p| !["room", "limit", "phase"].contains(&p.id)).cloned().collect::<Vec<_>>().leak();
    let few: &'static PluginInfo = Box::leak(Box::new(PluginInfo { params, ..SAMPLE }));
    let (plain, one, two) = (Face::standard(few), Face::standard(with(few, 1)), Face::standard(with(few, 4)));
    let shape = one.parts.iter().find(|part| few.params[part.param].id == "shape").unwrap().area;
    assert_eq!((one.height, one.buttons[0].y1), (plain.height, shape.y0 + 32.0));
    assert!(one.buttons[0].x0 >= shape.x1 && two.height > plain.height && two.buttons[0].x0 == shape.x0);
}

/// 押して離すと 1 回。外で離すか、取り上げられたら、取りやめ。どの見た目でも、押したことが見えて、元の絵に戻る
#[test]
fn ボタン_押して離すと_1_回() {
    (0..beat::ALL.len()).for_each(tap);
}
fn tap(look: usize) {
    let &Look { name, life, .. } = beat::ALL[look];
    let mut desk = Desk::of(dressed(&SAMPLE, 4, look));
    let p = desk.middle(0);
    let still = desk.picture();
    desk.touch(Phase::Down, p);
    assert_eq!(desk.presses(), []);
    assert!(desk.wait(0.05) > 0.0 && desk.picture() != still, "{name}：押したことが、すぐ見えない");
    assert!(desk.wait(2.0) < 0.5, "{name}：押したまま止まっていても、描き直している");
    desk.touch(Phase::Up, p);
    assert_eq!(desk.presses(), [0]);
    desk.wait(0.05);
    assert!(desk.picture() != still, "{name}：離したことが見えない");
    let moved = desk.wait(3.0);
    assert!(moved < life + 0.05 && desk.picture() == still, "{name}：{moved} 秒たっても、元の絵に戻らない");
    // 同じ 1 枚の間に押して離しても、押したことが見える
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
    // 続けて速く押した分も、全部届く
    (0..5).for_each(|_| {
        desk.touch(Phase::Down, p);
        desk.touch(Phase::Up, p);
    });
    assert_eq!(desk.presses(), [0; 5]);
}

/// 最後まで押すと、離す前に 1 回だけ決まる
#[test]
fn ボタン_長押し() {
    (0..beat::ALL.len()).for_each(hold);
}
fn hold(look: usize) {
    let &Look { name, life, .. } = beat::ALL[look];
    let mut desk = Desk::of(dressed(&SAMPLE, 4, look));
    let p = desk.middle(1);
    let still = desk.picture();
    desk.touch(Phase::Down, p);
    desk.wait(0.8);
    assert_eq!(desk.presses(), [], "早すぎる");
    desk.touch(Phase::Up, p);
    assert!(desk.wait(3.0) < life.max(1.0) + 0.05 && desk.presses().is_empty() && desk.picture() == still, "{name}：途中でやめたら、元に戻る");
    desk.touch(Phase::Down, p);
    desk.wait(1.0);
    assert_eq!(desk.presses(), [1]);
    desk.wait(3.0);
    desk.touch(Phase::Up, p);
    assert!(desk.wait(3.0) < 1.0 && desk.presses().is_empty() && desk.picture() == still, "{name}：押し続けても、1 回だけ");
    // 押したまま外へ出ると、取りやめ
    desk.touch(Phase::Down, p);
    desk.wait(0.5);
    desk.touch(Phase::Move, at(p.x, p.y - 80.0));
    desk.wait(2.0);
    assert!(desk.presses().is_empty());
}

/// 製品が見せた進み具合が、絵で分かる。どの見た目でも、進むたびに違う絵になり、終わると元に戻る
#[test]
fn ボタン_進み具合は_どの見た目でも見える() {
    for (look, &Look { name, .. }) in beat::ALL.iter().enumerate() {
        let mut desk = Desk::of(dressed(&SAMPLE, 1, look));
        let still = desk.picture();
        let mut seen = vec![still.clone()];
        for part in [0.1, 0.3, 0.5, 0.7, 0.9] {
            desk.show(0, &[part]);
            assert!(desk.wait(1.0) < 0.6, "{name}：着いたあとも動き続けている");
            let now = desk.picture();
            let far = |a: &[u32]| a.iter().zip(&now).filter(|(a, b)| (**a & 0xff).abs_diff(**b & 0xff) > 0x60).count();
            assert!(seen.iter().all(|before| far(before) > 25), "{name}：{part} まで進んだことが見えない");
            seen.push(now);
        }
        desk.show(0, &[1.0, 0.0]);
        assert!(desk.wait(3.0) > 0.2 && desk.picture() == still, "{name}");
    }
}

/// 絵が跳ばない。時計が切り替わる所の前とあとで、同じ絵になる。はみ出しは、隣の列に届かないところまで
#[test]
fn ボタン_動きがつながっている() {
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
    // いちばん違う所の、明るさの差の合計（真っ黒と真っ白の 1 画素が 1）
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
                    bad.push(format!("{name}：{what}で、絵が {gap:.1} だけ跳ぶ"));
                }
            };
            check("押した瞬間", rest.clone(), draw(Beat { held: 1.0e-4, ..still }), 2.0);
            check("離した瞬間", draw(down), draw(Beat { gone: 0.0, fired: true, ..down }), 12.0);
            check("取りやめた瞬間", draw(down), draw(Beat { gone: 0.0, ..down }), 2.0);
            check("動きの終わり", draw(Beat { gone: life, fired: true, ..down }), rest.clone(), 40.0);
            check("取りやめの終わり", draw(Beat { gone: life, ..down }), rest.clone(), 2.0);
            check("進み始め", rest.clone(), draw(Beat { way: 1.0e-4, ..still }), 6.0);
            check("長押しの始まり", draw(down), draw(Beat { way: 1.0e-4, hold: true, ..down }), 6.0);
            check("終わったあとの終わり", draw(Beat { full: 1.0, ..still }), rest.clone(), 12.0);
            // どの時刻でも、ボタンの外へは 22 画素まで（隣の列までは 28 画素）
            let ways = (0..40).map(|i| i as f32 / 40.0);
            let all = ways.clone().map(|t| Beat { held: t * 0.2, ..still }).chain(ways.clone().map(|t| Beat { gone: t * life, fired: true, ..down })).chain(ways.clone().map(|t| Beat { way: t, hold: true, ..down })).chain(ways.map(|t| Beat { full: t, ..still }));
            for beat in all {
                let ground = u32::from_be_bytes([0, theme.ground[0], theme.ground[1], theme.ground[2]]) & 0xff;
                for (i, x) in draw(beat).into_iter().enumerate().filter(|(_, x)| (x & 0xff).abs_diff(ground) > 8) {
                    let p = at((i % 180) as f32 + 0.5, (i / 180) as f32 + 0.5);
                    if !area.grown(22.0).has(p) {
                        bad.push(format!("{name}：{p:?} まではみ出す（{x:x}）。{beat:?}"));
                        break;
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// 長い名前でも、枠の外に出ない
#[test]
fn ボタン_長い名前() {
    let area = Area { x0: 40.0, y0: 40.0, x1: 138.0, y1: 76.0 };
    let names = ["Learn", "Capture Room Noise", "Automatic Gain Compensation Mode", "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW", "i"];
    let (wide, high) = (180 * names.len(), 116 * beat::ALL.len());
    let mut out = vec![0_u32; wide * high];
    for (row, look) in beat::ALL.iter().enumerate() {
        for (column, name) in names.iter().enumerate() {
            let mut canvas = Canvas::new(180, 116, LIGHT.ground);
            let mut sheet = Sheet::new(&LIGHT, 1.0);
            (look.draw)(&Beat::still(area), name, &mut sheet);
            // 字が、読めない大きさまで縮まない
            for shape in &sheet.out {
                if let Shape::Text { how, .. } = &shape.shape {
                    assert!(how.size >= NAME.size * 0.75, "{}：{name} {}", look.name, how.size);
                }
            }
            canvas.show(0, sheet.out);
            canvas.paint(|tile| {
                for y in 0..tile.height {
                    for x in 0..tile.width {
                        let (px, py, color) = (tile.x + x, tile.y + y, tile.pixels[y * TILE + x]);
                        out[(row * 116 + py) * wide + column * 180 + px] = color;
                        assert!(color & 0xff > 0xf0 || area.grown(3.0).has(at(px as f32 + 0.5, py as f32 + 0.5)), "{}：{name}", look.name);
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

/// 押した場所で、動きが違う
#[test]
fn ボタン_押した場所で違う動き() {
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
    assert_eq!(same, ["strike", "curl", "shut"], "この 3 つは、まんなかから動く");
}

/// 標準の見た目では、進み具合が枠の線になる。止まっている間は描き直さず、終わると元の絵に戻る
#[test]
fn ボタン_進み具合() {
    let mut desk = Desk::new(4);
    let still = desk.picture();
    let ink = |picture: &[u32]| picture.iter().filter(|&&x| x & 0xff < 0x60).count();
    let mut before = ink(&still);
    for part in [0.25, 0.5, 0.75, 1.0] {
        desk.show(0, &[part - 0.1, part]);
        assert!(desk.wait(1.0) < 0.5, "着いたあとも動き続けている");
        let now = ink(&desk.picture());
        assert!(now > before + 80, "{part}：線が伸びない（{before} → {now}）");
        before = now;
    }
    // 1 まで行って、同じ 1 枚の間に 0 に戻っても、終わったことが見える
    desk.show(0, &[0.0]);
    let done = desk.wait(0.05) > 0.0 && ink(&desk.picture()) > before;
    assert!(done && desk.wait(2.0) < 1.05 && desk.picture() == still);
    desk.show(0, &[0.9, 1.0, 0.0]);
    desk.wait(0.05);
    assert!(ink(&desk.picture()) > before && desk.wait(2.0) < 1.05 && desk.picture() == still);
    // 途中でやめたら、線が縮むだけ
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

/// 押している途中で、製品の作業が終わっても、その押しは消えない
#[test]
fn ボタン_終わる瞬間に押しても届く() {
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

/// キーだけでも押せる。長押しは、Enter で始まり、Escape でやめる
#[test]
fn ボタン_キー() {
    let mut desk = Desk::new(2);
    let key = |desk: &mut Desk, key| desk.screen.key(key, false, &mut Vec::new());
    let parts = desk.screen.face.parts.len();
    (0..=parts).for_each(|_| assert!(key(&mut desk, Key::Tab)));
    let marked = desk.picture();
    assert!(key(&mut desk, Key::Enter));
    assert_eq!(desk.presses(), [0]);
    assert!(!key(&mut desk, Key::Up) && !key(&mut desk, Key::Char('5')) && !key(&mut desk, Key::Char(' ')), "使わないキーは、ホストに返す");
    desk.wait(2.0);
    assert!(desk.picture() == marked);
    assert!(key(&mut desk, Key::Tab) && key(&mut desk, Key::Enter));
    desk.wait(0.5);
    assert!(key(&mut desk, Key::Escape));
    desk.wait(2.0);
    assert!(desk.presses().is_empty() && !key(&mut desk, Key::Enter), "Escape で、印も消える");
    (0..parts + 2).for_each(|_| assert!(key(&mut desk, Key::Tab)));
    assert!(key(&mut desk, Key::Enter));
    desk.wait(1.0);
    assert_eq!(desk.presses(), [1]);
    assert!(key(&mut desk, Key::Tab) && key(&mut desk, Key::End), "次は、初めのつまみに戻る");
}

/// でたらめに触っても、押した数と決まった数が合い、最後は元の絵で止まる
#[test]
fn ボタン_でたらめに触る() {
    let mut dice = Dice(35);
    let mut desk = Desk::new(8);
    desk.wait(1.0);
    let still = desk.picture();
    let mut all = 0;
    for _ in 0..4000 {
        // ボタンのまわりだけ。つまみと一覧は、ほかの試験で見る
        let (mid, away) = (desk.middle(dice.below(8)), if dice.unit() < 0.2 { 90.0 } else { 12.0 });
        let p = at(mid.x + (dice.unit() as f32 - 0.5) * away, mid.y + (dice.unit() as f32 - 0.5) * away);
        let phase = [Phase::Down, Phase::Move, Phase::Move, Phase::Up, Phase::Up, Phase::Leave, Phase::Over][dice.below(7)];
        if desk.screen.hand() != Hand::Idle || phase == Phase::Over || (phase == Phase::Down && desk.screen.face.button(p).is_some()) {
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

/// 窓で押した分が、鳴っている製品に、押した数だけ届く。始める前の分も
#[test]
fn ボタン_音に届く() {
    let (it, mut stage) = Instance::new(Product { info: &SHORT, create: make::<Louder> });
    it.press(0);
    assert!(it.activate(&mut stage, 48000.0));
    let mut play = |it: &Instance| {
        let (input, mut out) = ([1.0_f32; 320], [0.0_f32; 320]);
        let (from, to) = ([input.as_ptr(); 2], [out.as_mut_ptr(); 2]);
        stage.begin(it, 320);
        // SAFETY: どれも同じ長さで、この関数が終わるまで動かない
        let io = unsafe { crate::runtime::engine::Io::new(&from, &[], &to) };
        assert_eq!(stage.run(&io, 0, 320), 320);
        stage.end(it);
        out[319]
    };
    assert!((play(&it) - 0.1).abs() < 1e-6, "始める前に押した分");
    (0..3).for_each(|_| it.press(0));
    assert!((play(&it) - 0.4).abs() < 1e-6);
    assert!((play(&it) - 0.4).abs() < 1e-6, "2 度届いている");
    it.press(1);
    assert_eq!(play(&it), 0.0);
    assert_eq!((ACTIONS.len(), SHORT.actions.len()), (2, 2));
}
