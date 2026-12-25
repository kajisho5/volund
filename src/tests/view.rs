//! 画面の試験

use crate::glue::{Curve, ParamInfo, PluginInfo};
use crate::runtime::taste::{CYCLE, Wave};
use crate::tests::{BYPASS, INFO, MIX, OFF_ON, OUTPUT, knob, stepped};
use crate::view::gait::{self, Gait};
use crate::view::line::{Line, at};
use crate::view::motion::{Leap, Pose};
use crate::view::parts::HEAD;
use crate::view::screen::Screen;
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

fn defaults(info: &PluginInfo) -> Vec<f64> {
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

/// 選ぶ部品の動きを、全部同じ 1 つにした製品
fn with_gait(gait: &'static Gait) -> &'static PluginInfo {
    static MADE: Mutex<BTreeMap<usize, &'static PluginInfo>> = Mutex::new(BTreeMap::new());
    MADE.lock().unwrap().entry(std::ptr::from_ref(gait).addr()).or_insert_with(|| {
        let params: Vec<ParamInfo> = SAMPLE.params.iter().map(|p| ParamInfo { gait: gait::fits(p.steps).then_some(gait), ..*p }).collect();
        Box::leak(Box::new(PluginInfo { params: params.leak(), ..SAMPLE }))
    })
}
/// drive が大きいほど、選んだものが後ろほど、角ばる音
fn square(values: &[f64]) -> Option<Wave> {
    let hard = 1.0 + 8.0 * values[3] as f32 + 3.0 * values[5] as f32;
    Some(std::array::from_fn(|i| (hard * (std::f32::consts::TAU * i as f32 / CYCLE as f32).sin()).clamp(-1.0, 1.0)))
}

/// どの動きも、途中のどのコマでも塗り残しがなく、選んだものの下で止まり、続けて押しても最後に押したものに着く
#[test]
fn 画面_選ぶ線の動き_全部() {
    for (name, gait) in gait::ALL {
        for (theme, zoom) in [(LIGHT, 1.0), (DARK, 1.37)] {
            let info = with_gait(gait);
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
    let info = with_gait(&gait::WAVEFORM);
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
