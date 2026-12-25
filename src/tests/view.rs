//! 画面の試験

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

/// どの種類の部品も出てくる製品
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

/// 少しずつ塗り直した絵は、最初から塗った絵と 1 画素も違わない。動いている途中は、どの時刻でも塗り残しがない
#[test]
fn 画面_変わった所だけ塗っても同じ絵() {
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
            // 小さな動きも、端から端への動きも
            let to = if turn % 3 == 0 { dice() } else { values[i] / top + dice() * 0.06 - 0.03 };
            values[i] = p.clean_host(to * (top + if p.curve == Curve::Step { 0.999 } else { 0.0 }));
            // 3 回に 1 回は、動き終わる前に次へ
            let mut frames = if turn % 3 == 1 { 5 } else { 200 };
            while kept.step(&values, FRAME) && frames > 0 {
                let count = kept.paint_into(&mut picture);
                assert!(count * 4 < all, "1 つ動かすだけで、{all} 枚のうち {count} 枚も塗った");
                frames -= 1;
            }
            kept.paint_into(&mut picture);
            if turn % 3 != 1 {
                kept.step(&values, FRAME);
                assert_eq!(kept.paint_into(&mut picture), 0, "動き終わっても塗っている");
                let mut fresh = blank(&kept);
                Screen::new(info, theme, zoom, &values).paint_into(&mut fresh);
                assert!(picture == fresh, "{turn} 回目に、つまみ {i} を {} にしたあと", values[i]);
            }
            // 途中の形でも、全部を塗り直した絵と同じ
            let mut whole = blank(&kept);
            kept.canvas.spoil_all();
            kept.paint_into(&mut whole);
            assert!(picture == whole, "{turn} 回目の途中");
        }
    }
}

/// 先の端が先に伸び、後ろの端があとから着く。行き過ぎず、0.75 秒で止まり、画面の間隔が違っても同じ時刻に同じ形になる
#[test]
fn 画面_線の動き() {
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

/// 選ぶ部品は、次のコマでもう太くなり、ためてから出て、元の太さで止まる。途中で選び直しても、止まらずに向きを変える
#[test]
fn 画面_選ぶ線は太くなってから動く() {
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
    let (fine, coarse) = (run(0.25, 48), run(12.0, 1)); // 0.2 秒
    assert!((fine.ends().1 - coarse.ends().1).abs() < 0.02 && (fine.thick() - coarse.thick()).abs() < 0.002, "{fine:?} {coarse:?}");
    let mut done = run(1.0, 60);
    assert!(done.ends() == goal && done.thick() == 1.0 && !done.step(goal, true, FRAME), "{done:?}");

    let mut line = run(1.0, 8);
    let before = line.ends();
    line.step(back, true, FRAME);
    assert!(line.ends().1 > before.1, "動いている途中で選び直したら、止まった");
    // 0.4 秒おきに続けて押しても、毎回太くなる
    let mut quick = run(1.0, 24);
    (0..4).for_each(|_| assert!(quick.step(from, true, FRAME)));
    assert!(quick.thick() > 2.0 && (quick.ends().0 - goal.0).abs() < 2.0, "{quick:?}");
    // つまみは、ためずにすぐ動く
    let mut knob = Leap::at(from);
    knob.step(goal, false, FRAME);
    assert!(knob.ends().1 > from.1 && knob.thick() == 1.0);
}

/// どのつまみも、使えるものなら同じ 1 つの見た目にした製品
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
/// drive が大きいほど、選んだものが後ろほど、角ばる音
fn square(values: &[f64]) -> Option<Wave> {
    let hard = 1.0 + 8.0 * values[3] as f32 + 3.0 * values[5] as f32;
    Some(std::array::from_fn(|i| (hard * (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin()).clamp(-1.0, 1.0)))
}

/// どの動きも、途中のどのコマでも塗り残しがなく、選んだものの下で止まり、続けて押しても最後に押したものに着く
#[test]
fn 画面_選ぶ線の動き_全部() {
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
            // 0.4 秒おきに押す。最後は、動いている途中で 2 回変える
            for (turn, (param, to, frames)) in [(5, 1.0, 24), (8, 2.0, 24), (5, 0.0, 24), (8, 0.0, 3), (8, 1.0, 5), (8, 2.0, 600)].into_iter().enumerate() {
                values[param] = to;
                let mut moved = 0;
                for frame in 0..frames {
                    if !kept.step(&values, FRAME) {
                        break;
                    }
                    let count = kept.paint_into(&mut picture);
                    assert!(count * 3 < all, "{name}：{all} 枚のうち {count} 枚も塗った");
                    moved += usize::from(count > 0);
                    if frame % 3 == 0 {
                        let mut whole = blank(&kept);
                        kept.canvas.spoil_all();
                        kept.paint_into(&mut whole);
                        assert!(picture == whole, "{name} の {turn} 回目、{frame} コマ目");
                    }
                }
                assert!(moved >= 3, "{name} の {turn} 回目に、動かなかった");
            }
            assert!(!kept.step(&values, FRAME), "{name} が止まらない");
            let mut fresh = blank(&kept);
            let mut other = Screen::new(info, theme, zoom, &values);
            other.listen(|| Box::new(square));
            other.paint_into(&mut fresh);
            assert!(picture == fresh, "{name} が、選んだものの下で止まらない");
        }
    }
}

/// 波形の線は、ほかのつまみを動かしても変わる。動かし続けても、聞き直すのは 1 秒に 15 回くらいまで
#[test]
fn 画面_波形の線は聞き直す() {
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
    assert!((8..=2 * 16).contains(&heard.load(Ordering::Relaxed)), "{} 回", heard.load(Ordering::Relaxed)); // 波形の線は 2 つある
    while screen.step(&values, FRAME) {}
    screen.paint_into(&mut picture);
    assert!(before[line.clone()] != picture[line], "Drive を動かしても、線の形が同じ");
    // 何も変わらなければ、聞き直さない
    heard.store(0, Ordering::Relaxed);
    (0..60).for_each(|_| assert!(!screen.step(&values, FRAME)));
    assert_eq!(heard.load(Ordering::Relaxed), 0);
    // 波形の線がない窓は、製品をもう 1 つ作ることもしない
    Screen::new(&SAMPLE, LIGHT, 1.0, &values).listen(|| panic!("聞こうとした"));
}

/// 窓を、利用者の手で動かす。途中のどのコマでも、塗り残しがないことを確かめる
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
    /// つまみ `param` の部品の左上から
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
    /// 1 コマ。まだ動いていれば true
    fn frame(&mut self) -> bool {
        let moving = self.screen.step(&self.values, FRAME);
        let count = self.screen.paint_into(&mut self.picture);
        assert!(count * 3 < self.all || self.name == "pages", "{}：{} 枚のうち {count} 枚も塗った", self.name, self.all);
        self.frame += 1;
        if self.frame.is_multiple_of(3) {
            let mut whole = blank(&self.screen);
            self.screen.canvas.spoil_all();
            self.screen.paint_into(&mut whole);
            assert!(self.picture == whole, "{} の {} コマ目に、塗り残しがある", self.name, self.frame);
        }
        moving
    }
    /// 止まるまで待って、初めからその値だった絵と同じことを確かめる
    fn rest(&mut self) {
        assert!((0..600).any(|_| !self.frame()), "{} が止まらない", self.name);
        self.frame();
        let mut fresh = blank(&self.screen);
        Screen::new(self.info, self.screen_theme(), self.zoom(), &self.values).paint_into(&mut fresh);
        assert!(self.picture == fresh, "{} が、値の所で止まらない", self.name);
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

/// つまみの見た目はどれも、押して引けば動き、離すと止まり、2 回押すと既定に戻る。ホストには、つかんだ・動いた・離した、の順で届く
#[test]
fn 画面_つまみの見た目_全部() {
    let names = named(|look| look.suits(&[]));
    assert_eq!(names.len(), 8, "{names:?}");
    for name in names {
        for (theme, zoom) in [(LIGHT, 1.0), (DARK, 1.37)] {
            let mut hands = Hands::new(name, theme, zoom);
            for param in [DRIVE, OUT] {
                let before = hands.values[param];
                hands.acts.clear();
                // うずまきは回す、線は横へ引く、ほかは上へ引く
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
                assert!((after - before).abs() > 0.05, "{name}：引いても動かない {before} → {after}");
                (0..40).for_each(|_| _ = hands.frame());
                let end = hands.place(param, path(8.0).x, path(8.0).y);
                hands.touch(Phase::Up, end, 1);
                assert!(hands.acts.first() == Some(&Act::Grab(param)) && hands.acts.last() == Some(&Act::Free(param)), "{name} {:?}", hands.acts);
                assert_eq!(hands.acts.iter().filter(|act| matches!(act, Act::Grab(_) | Act::Free(_))).count(), 2);
                hands.rest();
                assert_eq!(hands.values[param], after, "{name}：離したあとに値が動いた");
                // 自動化で動いても、途中の絵が崩れない
                hands.values[param] = 0.03;
                (0..7).for_each(|_| _ = hands.frame());
                hands.values[param] = 0.98;
                hands.rest();
                hands.touch(Phase::Down, start, 2);
                hands.touch(Phase::Up, start, 2);
                assert_eq!(hands.values[param], hands.info.params[param].default_host(), "{name}：2 回押しても戻らない");
                hands.rest();
            }
        }
    }
}

/// 0 で引っかかる見た目は、0 の近くで 0 になり、通り過ぎれば離れる
#[test]
fn 画面_まんなかで引っかかる() {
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

/// 段階を回して選ぶ見た目。長い名前でも、開かずに選べる。引くと 1 段ずつ、いちばん近い段に止まる
#[test]
fn 画面_段を回して選ぶ_全部() {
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

/// 切り替えの見た目はどれも、押すと入り、もう 1 度押すと切れる。動いている途中で押し直しても、最後の値の形で止まる
#[test]
fn 画面_切り替えの見た目_全部() {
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

/// `count` 個のつまみを、自動で 8 個ずつ分けた製品と、自分で分けた製品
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

/// つまみがいくつあっても、どれかのページに 1 回ずつ出る。部品どうしは重ならず、窓からもはみ出さない。自動で分けただけなら、入るかぎり 1 枚で見せる
#[test]
fn 画面_全部のつまみが出る() {
    for (count, auto, tabs) in [(1, true, 0), (6, true, 0), (7, true, 0), (11, true, 0), (20, true, 0), (60, true, 8), (6, false, 0), (7, false, 2), (30, false, 4)] {
        let face = Face::standard(with_pages(count, auto));
        assert_eq!(face.tabs.len(), tabs, "{count} 個");
        let mut seen: Vec<usize> = face.parts.iter().map(|part| part.param).collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..count as usize + 3).collect::<Vec<_>>(), "{count} 個");
        for (i, a) in face.parts.iter().enumerate() {
            assert!(a.area.x0 >= 27.9 && a.area.x1 <= face.width - 27.9 && a.area.y1 < face.height, "{count} 個の {i} 番目 {a:?}");
            for b in &face.parts[..i] {
                let same = a.page.is_none() || b.page.is_none() || a.page == b.page;
                assert!(!same || a.area.x1 <= b.area.x0 || b.area.x1 <= a.area.x0 || a.area.y1 <= b.area.y0 || b.area.y1 <= a.area.y0, "{count} 個：{a:?} と {b:?}");
            }
        }
        assert!(tabs == 0 || face.tabs.windows(2).all(|two| two[0].1 + two[0].2 + 8.0 < two[1].1), "{:?}", face.tabs);
        assert!(face.width <= 28.0 * 2.0 + 126.0 * 6.0 && (tabs > 0 || face.height <= 672.0), "{count} 個 {}×{}", face.width, face.height);
    }
}

/// ページの名前を押すと、そのページに替わる。途中のどのコマでも塗り残しがなく、見えていないつまみには触れない。キーで進むと、ページも付いてくる
#[test]
fn 画面_ページをめくる() {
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
            // 3 枚目からは、動いている途中で次へ
            (0..if page == 1 { 5 } else { 90 }).for_each(|_| _ = hands.frame());
            if page != 1 {
                assert!(!hands.frame(), "止まらない");
                let mut fresh = blank(&hands.screen);
                let mut other = Screen::new(info, theme, zoom, &hands.values);
                other.open_at(page);
                other.paint_into(&mut fresh);
                assert!(hands.picture == fresh, "{page} ページ目");
            }
            // 同じ場所でも、動くのは今のページのつまみだけ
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
            assert_eq!(hands.screen.face.hit(hands.screen.page(), spot), Some(i), "キーで選んだ部品が、見えているページにない");
        }
    }
}

/// 開いた一覧は、ページの名前も隠す。名前だけが違う 2 つの製品で、一覧を開いた絵が同じになる
#[test]
fn 画面_開いた一覧がページの名前を隠す() {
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
    assert!(opened == other_opened, "ページの名前が、一覧の上に残っている");
}

/// 線がかかる所の見積もり（span）は、1 画素も落とさない
#[test]
fn 画面_線がかかる所を落とさない() {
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
                    assert_eq!(lost, 0, "半径 {r}、{y} 行目の {from} から");
                    some += span.len();
                }
            }
            assert!(some < 128 * 128 / 2);
        }
    }
}

/// 目で見るとき用。VOLUND_LOOK にフォルダを書いて流すと、部品が動く様子を、1 秒 60 枚の絵にして置く
#[test]
#[ignore = "目で見るための絵を作る"]
fn 画面_動きを見る() {
    let Ok(folder) = std::env::var("VOLUND_LOOK") else { return };
    // 時刻（秒）、つまみ、値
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

/// 速さを見るとき用。値を 1 つ変えて、変わった所を塗り直すまで
#[test]
#[ignore = "速さを測る"]
fn 画面_動かす速さ() {
    for zoom in [1.0_f32, 2.0] {
        for (name, i, by) in [("つまみ＋数字", 3, 0.004), ("つまみ＋数字を大きく", 3, 0.13), ("選ぶ", 5, 1.0), ("切り替え", 7, 1.0)] {
            let mut values = defaults(&SAMPLE);
            let mut screen = Screen::new(&SAMPLE, LIGHT, zoom, &values);
            let mut picture = blank(&screen);
            screen.paint_into(&mut picture);
            let (mut times, mut tiles) = (Vec::new(), 0);
            for _ in 0..4000 {
                values[i] = (values[i] + by) % if by == 1.0 { 2.0 } else { 1.0 };
                let start = std::time::Instant::now();
                screen.step(&values, 1.0); // 1 秒で、動き終わる
                tiles += screen.paint_into(&mut picture);
                times.push(start.elapsed().as_secs_f64() * 1.0e6);
            }
            times.sort_by(f64::total_cmp);
            println!("{zoom} 倍 {name}：まん中 {:.1} µs、99 % {:.1} µs、{} 枚", times[2000], times[3960], tiles / 4000);
        }
    }
}
