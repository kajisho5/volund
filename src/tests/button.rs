//! 窓のボタン：並び、押したとき、長押し、進み具合、キー、音に届くまで（docs/spec.md 5.5・11.1）

use super::press::{ACTIONS, Louder, SHORT};
use super::view::SAMPLE;
use super::*;
use crate::glue::ActionInfo;
use crate::runtime::core::make;
use crate::runtime::instance::{Instance, Product};
use crate::runtime::wire::News;
use crate::view::button::Feel;
use crate::view::line::{Point, at};
use crate::view::parts::Face;
use crate::view::piece::{Key, Phase, Touch};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::LIGHT;

const NAMES: [&str; 8] = ["Learn", "Clear", "Tap", "Capture Room Noise", "Freeze", "Reset Peak Hold", "Undo", "Randomize"];

/// 見本に、ボタンを `count` 個足す。奇数番目は長押し
fn with(plain: &'static PluginInfo, count: usize) -> &'static PluginInfo {
    let action = |i: usize| ActionInfo { id: NAMES[i], name: NAMES[i], help: "", slot: i, feel: if i % 2 == 1 { Feel::Hold } else { Feel::Press } };
    let actions = (0..count).map(action).collect::<Vec<_>>().leak();
    Box::leak(Box::new(PluginInfo { actions, ..*plain }))
}

struct Desk {
    screen: Screen,
    values: Vec<f64>,
    from: Point,
}
impl Desk {
    fn new(count: usize) -> Self {
        let info = with(&SAMPLE, count);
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

/// 押して離すと 1 回。外で離すか、取り上げられたら、取りやめ
#[test]
fn ボタン_押して離すと_1_回() {
    let mut desk = Desk::new(4);
    let p = desk.middle(0);
    let still = desk.picture();
    desk.touch(Phase::Down, p);
    assert_eq!(desk.presses(), []);
    assert!(desk.wait(0.2) > 0.0 && desk.picture() != still, "押したことが見えない");
    desk.touch(Phase::Up, p);
    assert_eq!(desk.presses(), [0]);
    let moved = desk.wait(2.0);
    assert!(moved < 0.6 && desk.picture() == still, "{moved} 秒たっても、元の絵に戻らない");
    for out in [Phase::Up, Phase::Leave] {
        desk.touch(Phase::Down, p);
        desk.wait(0.1);
        desk.touch(Phase::Move, at(p.x, p.y - 80.0));
        desk.touch(out, at(p.x, p.y - 80.0));
        assert!(desk.wait(2.0) < 0.6 && desk.presses().is_empty() && desk.picture() == still);
    }
    // 続けて速く押した分も、全部届く
    (0..5).for_each(|_| {
        desk.touch(Phase::Down, p);
        desk.touch(Phase::Up, p);
    });
    assert_eq!(desk.presses(), [0; 5]);
}

/// 線が 1 周するまで押すと、離す前に 1 回だけ決まる
#[test]
fn ボタン_長押し() {
    let mut desk = Desk::new(4);
    let p = desk.middle(1);
    let still = desk.picture();
    desk.touch(Phase::Down, p);
    desk.wait(0.8);
    assert_eq!(desk.presses(), [], "早すぎる");
    desk.touch(Phase::Up, p);
    assert!(desk.wait(2.0) < 1.0 && desk.presses().is_empty() && desk.picture() == still, "途中でやめたら、線がほどけて元に戻る");
    desk.touch(Phase::Down, p);
    desk.wait(1.0);
    assert_eq!(desk.presses(), [1]);
    desk.wait(3.0);
    desk.touch(Phase::Up, p);
    assert!(desk.wait(3.0) < 1.0 && desk.presses().is_empty() && desk.picture() == still, "押し続けても、1 回だけ");
    // 押したまま外へ出ると、取りやめ
    desk.touch(Phase::Down, p);
    desk.wait(0.5);
    desk.touch(Phase::Move, at(p.x, p.y - 80.0));
    desk.wait(2.0);
    assert!(desk.presses().is_empty());
}

/// 製品が見せた進み具合は、枠の線になる。止まっている間は描き直さず、終わると元の絵に戻る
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
    assert!(done && desk.wait(2.0) < 0.6 && desk.picture() == still);
    desk.show(0, &[0.9, 1.0, 0.0]);
    desk.wait(0.05);
    assert!(ink(&desk.picture()) > before && desk.wait(2.0) < 0.6 && desk.picture() == still);
    // 途中でやめたら、線が縮むだけ
    desk.show(0, &[0.5]);
    desk.wait(1.0);
    let half = ink(&desk.picture());
    desk.show(0, &[0.0]);
    desk.wait(0.05);
    assert!(ink(&desk.picture()) < half && desk.wait(2.0) < 0.6 && desk.picture() == still);
    for odd in [f32::NAN, f32::INFINITY, -1.0, 7.0] {
        desk.show(1, &[odd]);
        assert!(desk.wait(2.0) < 1.0, "{odd}");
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
        if desk.screen.is_held() || phase == Phase::Over || (phase == Phase::Down && desk.screen.face.button(p).is_some()) {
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
