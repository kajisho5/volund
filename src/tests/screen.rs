//! 窓の中身の、触ったときとキーの動き。OS の窓は使わない

use super::view::SAMPLE;
use crate::glue::{Curve, ParamInfo, PluginInfo};
use crate::tests::{INFO, OFF_ON, info, stepped};
use crate::view::hand::Hand;
use crate::view::line::{Point, at};
use crate::view::parts::{Face, Kind};
use crate::view::piece::{Key, Phase, Touch};
use crate::view::screen::{Act, Screen};
use crate::view::sheet::{DARK, LIGHT};

/// 窓と、ホストの側の値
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
    /// つかむ・変える・離すが、いつも正しい順で来ること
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
                Act::Press(_) => unreachable!("ボタンのない見本"),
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
        panic!("止まらない");
    }
    fn type_in(&mut self, text: &str) {
        text.chars().for_each(|c| assert!(self.key(Key::Char(c))));
    }
}
fn index(info: &PluginInfo, id: &str) -> usize {
    info.params.iter().position(|p| p.id == id).unwrap()
}
/// 部品のまんなか。つまみなら輪のまんなか
fn spot(info: &'static PluginInfo, id: &str) -> Point {
    let face = Face::standard(info);
    let part = face.parts.iter().find(|part| part.param == index(info, id)).unwrap();
    at((part.area.x0 + part.area.x1) * 0.5, part.area.y0 + if part.kind == Kind::Knob { 49.0 } else { 15.0 })
}

#[test]
fn 操作_つまみを引く() {
    let mut desk = Desk::new(&SAMPLE);
    let (drive, p) = (index(&SAMPLE, "drive"), spot(&SAMPLE, "drive"));
    let start = desk.values[drive];
    desk.touch(Phase::Down, p, at(0.0, 0.0), 1, false);
    assert_eq!(desk.acts, [Act::Grab(drive)]);
    desk.touch(Phase::Move, at(p.x + 10.0, p.y - 30.0), at(0.0, 0.0), 1, false);
    assert!((desk.values[drive] - start - 0.2).abs() < 1e-9);
    desk.touch(Phase::Move, at(p.x + 10.0, p.y - 50.0), at(0.0, 0.0), 1, true);
    assert!((desk.values[drive] - start - 0.2125).abs() < 1e-9, "Shift で細かく");
    // 自分で動かしている間は、遅れて返ってくる古い値に引き戻されない
    let old = vec![0.0; desk.values.len()];
    desk.screen.step(&old, 0.01);
    desk.touch(Phase::Move, at(p.x + 10.0, p.y - 70.0), at(0.0, 0.0), 1, false);
    assert!((desk.values[drive] - start - 0.3125).abs() < 1e-9);
    // 端を越えて引き、戻すと、すぐ戻り始める
    desk.touch(Phase::Move, at(p.x, p.y - 900.0), at(0.0, 0.0), 1, false);
    assert_eq!(desk.values[drive], 1.0);
    desk.touch(Phase::Move, at(p.x, p.y - 880.0), at(0.0, 0.0), 1, false);
    assert!((desk.values[drive] - 0.9).abs() < 1e-9);
    desk.touch(Phase::Leave, p, at(0.0, 0.0), 1, false);
    assert!(desk.acts.is_empty(), "取り上げられたら、離したことにする");
    // 2 回続けて押すと、既定に戻る
    desk.touch(Phase::Down, p, at(0.0, 0.0), 2, false);
    desk.touch(Phase::Up, p, at(0.0, 0.0), 2, false);
    assert_eq!(desk.values[drive], start);
}

/// 離した知らせが届かないまま、次を押すことがある。前のつまみを、つかんだままにしない
#[test]
fn 操作_離さずに次を押す() {
    let mut desk = Desk::new(&SAMPLE);
    let (drive, tone) = (index(&SAMPLE, "drive"), index(&SAMPLE, "tone"));
    desk.touch(Phase::Down, spot(&SAMPLE, "drive"), at(0.0, 0.0), 1, false);
    desk.touch(Phase::Down, spot(&SAMPLE, "tone"), at(0.0, 0.0), 1, false);
    assert_eq!(desk.acts, [Act::Grab(drive), Act::Free(drive), Act::Grab(tone)]);
    desk.touch(Phase::Up, spot(&SAMPLE, "tone"), at(0.0, 0.0), 1, false);
    assert!(desk.acts.is_empty() && desk.screen.hand() == Hand::Idle);
}

#[test]
fn 操作_選ぶものと切り替え() {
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
    // 押したまま外で離すと、取りやめ
    desk.touch(Phase::Down, p, at(0.0, 0.0), 1, false);
    desk.touch(Phase::Up, at(5.0, 5.0), at(0.0, 0.0), 1, false);
    assert_eq!(desk.values[shape], 0.0);
    // ホイールは、下に回すと次へ。切り替えは、上で入る
    desk.wheel(p, 1.0, false);
    desk.wheel(p, 1.0, false);
    assert_eq!(desk.values[shape], 1.0);
    desk.wheel(spot(&SAMPLE, "limit"), -1.0, false);
    assert_eq!(desk.values[limit], 1.0);
}

#[test]
fn 操作_一覧を開いて選ぶ() {
    let mut desk = Desk::new(&SAMPLE);
    let (room, p) = (index(&SAMPLE, "room"), spot(&SAMPLE, "room"));
    let row = |i: usize| at(60.0, 58.0 + 26.0 * i as f32 + 12.0);
    desk.click(p);
    desk.settle();
    desk.click(row(2));
    assert_eq!(desk.values[room], 2.0);
    desk.settle();
    // 外を押すと、選ばずに閉じる。閉じたあとは、下のつまみが動く
    desk.click(p);
    desk.click(at(100.0, 10.0));
    desk.settle();
    assert_eq!(desk.values[room], 2.0);
    // 矢印と Enter でも選べる。Esc でやめる
    desk.click(p);
    assert!(desk.key(Key::Down) && desk.key(Key::Enter));
    assert_eq!(desk.values[room], 3.0);
    desk.click(p);
    assert!(desk.key(Key::Home) && desk.key(Key::Escape));
    assert_eq!(desk.values[room], 3.0);
    desk.settle();
    // 開いて閉じたあとの絵は、初めから描いた絵と同じ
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

/// 窓に入りきらない数の選択肢でも、最後まで選べる
#[test]
fn 操作_長い一覧() {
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
    // いちばん左の上に見えているものを押す
    desk.click(at(40.0, 70.0));
    assert!((1.0..49.0).contains(&desk.values[1]), "{}", desk.values[1]);
}

#[test]
fn 操作_数を打つ() {
    let mut desk = Desk::new(&SAMPLE);
    let (drive, tone, p) = (index(&SAMPLE, "drive"), index(&SAMPLE, "tone"), spot(&SAMPLE, "drive"));
    let label = at(p.x, p.y + 56.0);
    let shown = |desk: &Desk, i: usize| SAMPLE.params[i].format(desk.values[i]);
    assert!(!desk.key(Key::Char('5')), "打つ所がなければ、キーはホストに返す");
    desk.click(label);
    assert!(desk.screen.writes());
    desk.type_in("9.5");
    assert!(desk.key(Key::Enter) && !desk.screen.writes());
    assert_eq!(shown(&desk, drive), "9.5 dB");
    // 読めないものは、直せるように残す
    desk.click(label);
    desk.type_in("9..5");
    assert!(desk.key(Key::Enter) && desk.screen.writes());
    assert!(desk.key(Key::Backspace) && desk.key(Key::Backspace) && desk.key(Key::Backspace) && desk.key(Key::Enter));
    assert_eq!(shown(&desk, drive), "9.0 dB");
    // Esc でやめる。空のままなら変えない
    desk.click(label);
    desk.type_in("3");
    assert!(desk.key(Key::Escape) && !desk.screen.writes());
    desk.click(label);
    assert!(desk.key(Key::Enter) && !desk.screen.writes());
    assert_eq!(shown(&desk, drive), "9.0 dB");
    // Tab で次のつまみへ。数字を打つと、そのまま打ち始める
    assert!(desk.key(Key::Tab));
    desk.type_in("2.5k");
    assert!(desk.key(Key::Enter));
    assert!(shown(&desk, tone).starts_with("2.5"), "{}", shown(&desk, tone));
    // 長すぎるものや、変な文字でも落ちない
    desk.type_in("1");
    desk.type_in(&"日本語のとても長い文字を、いつまでも打ち続ける、かもしれない".repeat(3));
    assert!(desk.key(Key::Enter) && desk.screen.writes());
    desk.screen.leave();
    assert!(!desk.screen.writes());
}

/// キーだけで、全部のつまみを動かせる
#[test]
fn 操作_キーだけで全部() {
    let mut desk = Desk::new(&SAMPLE);
    for wrong in [Key::Up, Key::Enter, Key::Escape, Key::Char(' '), Key::Delete] {
        assert!(!desk.key(wrong), "選んでいないうちは、使わない");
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
        assert!(!desk.key(Key::Char(' ')), "空白は、再生のために返す");
        assert!(desk.key(Key::Delete));
        assert_eq!(desk.values[i], SAMPLE.params[i].default_host());
    }
    assert!(desk.key_as(Key::Tab, true) && desk.key(Key::Escape) && !desk.key(Key::Up));
}

/// でたらめに触り続けても落ちず、つかみっぱなしにならず、塗り残しも出ない
#[test]
fn 操作_でたらめに触る() {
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
                // 取り上げられるまで、次を押さない（OS の知らせと同じ順）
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
                assert!(picture == whole, "{turn} 回目に塗り残し");
            }
        }
        desk.touch(Phase::Leave, at(0.0, 0.0), at(0.0, 0.0), 1, false);
        assert!(desk.acts.is_empty());
    }
}
