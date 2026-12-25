//! 本物の OS に窓を開いて、触る。Linux では、試験ごとに別の X11 のサーバー（Xvfb）を使う

use super::*;
use crate::view::parts::Face;
use crate::view::screen::Screen;
use crate::view::sheet::LIGHT;
use crate::window::{BEAT, KIND, Pace, RESTING};
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
mod cocoa;
#[cfg(windows)]
mod win32;
#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "macos")]
pub(super) use cocoa::*;
#[cfg(windows)]
pub(super) use win32::*;
#[cfg(target_os = "linux")]
pub(crate) use x11::*;

/// CLAP の窓。ホストは時計を持たない
struct Clap<'a> {
    rig: &'a mut Rig,
    gui: &'static abi::Gui,
}
impl Clap<'_> {
    fn open(rig: &mut Rig, parent: usize) -> Clap<'_> {
        let gui: &'static abi::Gui = rig.find(abi::GUI);
        let plugin = rig.plugin;
        // SAFETY: plugin は、rig が消えるまで生きている。渡すものは、呼び終わるまで生きている
        unsafe {
            assert!((gui.is_supported)(plugin, KIND.0.as_ptr(), false));
            assert!(!(gui.is_supported)(plugin, KIND.0.as_ptr(), true) && !(gui.is_supported)(plugin, c"other".as_ptr(), false));
            assert!((gui.create)(plugin, KIND.0.as_ptr(), false));
            assert!((gui.set_parent)(plugin, &abi::Window { kind: KIND.0.as_ptr(), handle: std::ptr::without_provenance_mut(parent) }));
            assert!((gui.show)(plugin));
        }
        let clap = Clap { rig, gui };
        clap.beat();
        clap
    }
    fn beat(&self) {
        Peer::turn_clock(self.rig);
    }
    /// 動き終わるまで
    fn settle(&self) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(900) {
            self.beat();
        }
    }
    fn size(&self) -> (u32, u32) {
        let (mut width, mut height) = (0, 0);
        // SAFETY: open() と同じ
        unsafe { assert!((self.gui.size)(self.rig.plugin, &raw mut width, &raw mut height)) };
        (width, height)
    }
    /// 窓がなくなったことに気付くまで
    fn lose(self) {
        // Linux では、次の時計で気付く。ほかでは、時計も窓と一緒になくなるので、ホストが閉じるときになる
        #[cfg(target_os = "linux")]
        (0..2).for_each(|_| self.beat());
        #[cfg(not(target_os = "linux"))]
        self.close();
    }
    fn close(self) {
        // SAFETY: 同じ
        unsafe { (self.gui.destroy)(self.rig.plugin) };
    }
}

/// つまみの部品の、輪のまんなか
pub(super) fn middle(param: u32) -> (f32, f32) {
    let face = Face::standard(&INFO);
    let part = face.parts.iter().find(|part| INFO.params[part.param].n == param).unwrap();
    ((part.area.x0 + part.area.x1) * 0.5, part.area.y0 + 49.0)
}
/// 画面の外や、親の窓の外にあって、読めない所
#[cfg_attr(not(windows), expect(dead_code, reason = "ほかの OS では、全部を読める"))]
pub(super) const HIDDEN: u32 = u32::MAX;
/// 窓の絵が、待っている絵と同じか。違えば、どこが違うかを言う
pub(super) fn check(shown: &[u32], want: &[u32], width: u32, what: &str) {
    assert_eq!(shown.len(), want.len(), "{what}");
    let seen = shown.iter().filter(|x| **x != u32::MAX).count();
    assert!(seen * 4 > shown.len(), "{what}：見えている所が少なすぎる（{seen} / {}）", shown.len());
    let wrong: Vec<usize> = (0..want.len()).filter(|i| shown[*i] != u32::MAX && shown[*i] != want[*i]).collect();
    let Some(first) = wrong.first() else { return };
    let (width, last) = (width as usize, wrong[wrong.len() - 1]);
    let (left, right) = wrong.iter().fold((width, 0), |(left, right), i| (left.min(i % width), right.max(i % width)));
    panic!(
        "{what}：{} 点が違う。横 {left}〜{right}、縦 {}〜{}。はじめの点は {:06x}（{:06x} のはず）",
        wrong.len(), first / width, last / width, shown[*first], want[*first]
    );
}
/// 今の値で、初めから描いた絵
fn fresh(rig: &Rig, width: u32, height: u32) -> Vec<u32> {
    fresh_of(&INFO.params.iter().map(|p| rig.value(p.n)).collect::<Vec<_>>(), width, height)
}
pub(super) fn fresh_of(values: &[f64], width: u32, height: u32) -> Vec<u32> {
    let mut screen = Screen::new(&INFO, LIGHT, 1.0, values);
    screen.resize(width as usize, height as usize);
    let mut to = vec![0; (width * height) as usize];
    screen.paint_into(&mut to);
    to
}

#[test]
fn 窓_重い絵でも_描く時間は全体の_4_割まで() {
    // (1 回に描く時間, 1 秒に描く回数の下と上)
    for (cost, least, most) in [(1.0, 62, 63), (6.0, 62, 63), (8.0, 31, 32), (12.0, 31, 32), (20.0, 15, 21), (60.0, 7, 9)] {
        let (start, cost) = (Instant::now(), Duration::from_secs_f32(cost / 1000.0));
        let (mut pace, mut now, mut count) = (Pace::default(), start, 0);
        let end = start + Duration::from_secs(1);
        while now < end {
            if !pace.is_resting(now) {
                pace.drew(now, now + cost);
                count += 1;
                now += cost;
            }
            // 次に時計が鳴るまで待つ
            let beat = Duration::from_millis(BEAT.into());
            now = start + beat * ((now - start).as_micros() / beat.as_micros() + 1) as u32;
        }
        assert!((least..=most).contains(&count), "{cost:?} の絵を、1 秒に {count} 回描いた");
        // 休む長さには上限があるので、60 ミリ秒もかかる絵だけは半分を超える
        assert!(cost > Duration::from_millis(33) || cost * count <= Duration::from_millis(410), "{cost:?} の絵に {:?} 使った", cost * count);
    }
}

#[test]
fn 窓_clap_開いて引くと音とホストと絵に届く() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let mut rig = rig::<Scope>(&[]);
    rig.run(&Audio::new(64));
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let (width, height) = clap.size();
    check(&peer.picture(window, width, height), &fresh(clap.rig, width, height), width, "初めの絵");

    // LEVEL は 0〜1 で、初めは 0。40 画素上げると 0.2
    let (x, y) = middle(LEVEL);
    clap.rig.told.clear();
    peer.press(window, x, y);
    clap.beat();
    clap.rig.run(&Audio::new(64));
    let level = |rig: &Rig| rig.told.iter().filter(|told| told.param == LEVEL).map(|told| told.kind).collect::<Vec<_>>();
    assert_eq!(level(clap.rig), [abi::GESTURE_BEGIN], "つかんだだけ");
    for i in 1..=10 {
        peer.drag(window, x, y - 4.0 * i as f32);
        clap.beat();
        let out = clap.rig.run(&Audio::new(64));
        assert!((out.0[1][63] - 0.02 * i as f32).abs() < 1e-6, "音に届いていない：{}", out.0[1][63]);
    }
    peer.release(window, x, y - 40.0);
    clap.beat();
    clap.rig.run(&Audio::new(64));
    let mut wanted = vec![abi::GESTURE_BEGIN];
    wanted.extend([abi::PARAM_VALUE; 10]);
    wanted.push(abi::GESTURE_END);
    assert_eq!(level(clap.rig), wanted);
    assert!((clap.rig.value(LEVEL) - 0.2).abs() < 1e-9);
    clap.settle();
    check(&peer.picture(window, width, height), &fresh(clap.rig, width, height), width, "引いたあとの絵");

    // ホストが動かした値も、絵に出る
    clap.rig.play(&Audio::new(64), &[(0, LEVEL, 0.9)], 64);
    clap.settle();
    check(&peer.picture(window, width, height), &fresh(clap.rig, width, height), width, "ホストが動かしたあとの絵");

    // 上に別の窓が乗って、なくなっても、元の絵に戻る
    peer.cover(window);
    clap.beat();
    check(&peer.picture(window, width, height), &fresh(clap.rig, width, height), width, "隠れて出てきたあとの絵");
    clap.close();
    assert!(peer.children().is_empty(), "閉じても窓が残っている");
}

#[test]
fn 窓_clap_音を流していなくても届き_2_回押すと戻り_ホイールでも動く() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let mut rig = rig::<Scope>(&[(LEVEL, 0.5)]);
    rig.stop();
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let (x, y) = middle(LEVEL);
    for _ in 0..3 {
        peer.wheel(window, x, y, true, false);
    }
    clap.beat();
    assert!((clap.rig.value(LEVEL) - 0.53).abs() < 1e-9, "{}", clap.rig.value(LEVEL));
    peer.wheel(window, x, y, false, true); // Shift で細かく
    clap.beat();
    assert!((clap.rig.value(LEVEL) - 0.529).abs() < 1e-9, "{}", clap.rig.value(LEVEL));
    for _ in 0..2 {
        peer.press(window, x, y);
        peer.release(window, x, y);
    }
    clap.beat();
    assert_eq!(clap.rig.value(LEVEL), 0.0);
    // 止まっている間に決めた値で、鳴り始める
    peer.wheel(window, x, y, true, false);
    clap.beat();
    assert!(clap.rig.start(48000.0));
    let out = clap.rig.run(&Audio::new(64));
    assert!((out.0[1][63] - 0.01).abs() < 1e-6);
    clap.close();
}

#[test]
fn 窓_clap_大きさを変える() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let mut rig = rig::<Scope>(&[]);
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let (width, height) = clap.size();
    // SAFETY: Clap::open() と同じ
    unsafe {
        let plugin = clap.rig.plugin;
        assert!((clap.gui.can_resize)(plugin));
        let mut hints = abi::ResizeHints { across: false, down: false, keep_shape: false, width: 0, height: 0 };
        assert!((clap.gui.resize_hints)(plugin, &raw mut hints) && hints.keep_shape && (hints.width, hints.height) == (width, height));
        // 比を守った大きさに直す。小さすぎるもの、大きすぎるものも
        for (w, h) in [(width * 2, height), (width, height * 2), (1, 1), (90000, 90000), (width * 3 / 2, height * 3 / 2)] {
            let (mut a, mut b) = (w, h);
            assert!((clap.gui.adjust_size)(plugin, &raw mut a, &raw mut b));
            assert!((a as f32 / b as f32 / (width as f32 / height as f32) - 1.0).abs() < 0.01, "{w}×{h} → {a}×{b}");
            assert!(a >= width / 2 && a <= width * 3 + 1);
        }
        // 比の合わない大きさにされても、入る大きさで描く
        for (w, h) in [(width * 3 / 2, height * 3 / 2), (width + 211, height), (width, height + 100), (width / 2, height / 3), (width, height)] {
            assert!((clap.gui.set_size)(plugin, w, h));
            clap.beat();
            assert_eq!(clap.size(), (w, h));
            check(&peer.picture(window, w, h), &fresh(clap.rig, w, h), w, &format!("{w}×{h}"));
        }
    }
    clap.close();
}

#[test]
fn 窓_clap_数を打つ間だけキーを預かる() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let mut rig = rig::<Scope>(&[]);
    let clap = Clap::open(&mut rig, peer.parent);
    let window = peer.children()[0];
    let before = peer.focus();
    let (x, y) = middle(LEVEL);
    // 名前の行を押すと、打てるようになる
    peer.press(window, x, y + 56.0);
    peer.release(window, x, y + 56.0);
    // 絵が重くて、描くのを休んでいる回でも、すぐに預かる
    RESTING.set(true);
    clap.beat();
    RESTING.set(false);
    assert!(!peer.has_focus() || peer.focus() == window);
    peer.type_in(window, "0.72\n");
    clap.beat();
    clap.beat();
    assert!((clap.rig.value(LEVEL) - 0.72).abs() < 1e-9, "{}", clap.rig.value(LEVEL));
    assert_eq!(peer.focus(), before, "打ち終わったら、キーを返す");
    clap.close();
}

/// つかんでいる途中で、ホストが窓を隠すか、ほかの親へ移す。離した知らせは来ないので、こちらで離す
#[test]
fn 窓_clap_隠しても移しても_つかんだままにしない() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let (x, y) = middle(LEVEL);
    let mut rig = rig::<Scope>(&[]);
    for moved in [false, true] {
        let clap = Clap::open(&mut rig, peer.parent);
        let window = peer.children()[0];
        peer.press(window, x, y);
        clap.beat();
        clap.rig.run(&Audio::new(64));
        assert_eq!(clap.rig.told.last().map(|told| told.kind), Some(abi::GESTURE_BEGIN));
        // SAFETY: Clap::open() と同じ
        unsafe {
            if moved {
                assert!((clap.gui.set_parent)(clap.rig.plugin, &abi::Window { kind: KIND.0.as_ptr(), handle: std::ptr::without_provenance_mut(peer.parent) }));
            } else {
                assert!((clap.gui.hide)(clap.rig.plugin));
            }
        }
        clap.rig.run(&Audio::new(64));
        assert_eq!(clap.rig.told.last().map(|told| told.kind), Some(abi::GESTURE_END), "移した：{moved}");
        let window = peer.children()[0];
        peer.release(window, x, y);
        clap.close();
    }
}

/// ホストが先に親の窓を消す、閉じずに捨てる、つかんだまま閉じる、など
#[test]
fn 窓_clap_変な終わり方でも落ちず_つかんだままにしない() {
    let _server = Server::start();
    let mut peer = Peer::new();
    let (x, y) = middle(LEVEL);
    let mut rig = rig::<Scope>(&[]);
    for destroyed in [false, true] {
        let clap = Clap::open(&mut rig, peer.parent);
        let window = peer.children()[0];
        peer.press(window, x, y);
        clap.beat();
        clap.rig.told.clear();
        clap.rig.run(&Audio::new(64));
        assert_eq!(clap.rig.told.iter().map(|told| told.kind).collect::<Vec<_>>(), [abi::GESTURE_BEGIN]);
        if destroyed {
            peer.close_parent();
            clap.lose();
        } else {
            clap.close();
        }
        rig.run(&Audio::new(64));
        assert_eq!(rig.told.last().map(|told| told.kind), Some(abi::GESTURE_END));
    }
    drop(rig); // 窓を閉じずに捨てる

    // 親がない、サーバーがない
    let mut rig = super::rig::<Scope>(&[]);
    let gui: &abi::Gui = rig.find(abi::GUI);
    let window = |handle: usize| abi::Window { kind: KIND.0.as_ptr(), handle: std::ptr::without_provenance_mut(handle) };
    // SAFETY: Clap::open() と同じ
    unsafe {
        assert!((gui.create)(rig.plugin, KIND.0.as_ptr(), false));
        assert!(!(gui.set_parent)(rig.plugin, &window(0)));
        #[cfg(not(target_os = "macos"))] // NSView かどうかは、確かめようがない
        assert!(!(gui.set_parent)(rig.plugin, &window(0xdead)));
        break_system();
        assert!(!(gui.set_parent)(rig.plugin, &window(peer.parent)));
        (gui.destroy)(rig.plugin);
    }
    rig.run(&Audio::new(64));
}
