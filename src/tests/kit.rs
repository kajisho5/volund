//! 部品のひとそろいの試験。全部の種類を、同じ約束で確かめる

use crate::view::at;
use crate::view::kit::ear::{self, Ear};
use crate::view::gauge::{self, Reads};
use crate::view::kit::{ALL, Entry, LARGE, more};
use crate::view::piece::{Key, Phase, Sound, Stage, Touch};
use crate::view::sheet::{DARK, LIGHT};
use std::collections::HashSet;
use std::f32::consts::TAU;

const FRAME: f32 = 1.0 / 60.0;

fn entries() -> impl Iterator<Item = &'static Entry> {
    ALL.iter().flat_map(|group| group.entries)
}

struct Dice(u32);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }
    fn pick(&mut self, n: usize) -> usize {
        ((self.roll() * n as f32) as usize).min(n - 1)
    }
}

const KEYS: [Key; 14] = [
    Key::Left, Key::Right, Key::Up, Key::Down, Key::Home, Key::End, Key::Enter, Key::Escape, Key::Backspace, Key::Delete, Key::Char(' '), Key::Char('7'), Key::Char('a'), Key::Char('.'),
];

/// でたらめに 1 回触るか、キーを押すか、音を聴かせる
fn poke(stage: &mut Stage, dice: &mut Dice) {
    let (w, h) = stage.piece().size();
    let here = at((dice.roll() * 1.3 - 0.15) * w, (dice.roll() * 1.3 - 0.15) * h);
    match dice.pick(10) {
        0 => {
            stage.key(KEYS[dice.pick(KEYS.len())], dice.roll() < 0.3);
        }
        1 => {
            let sound: Vec<f32> = (0..735).map(|_| (dice.roll() * 2.0 - 1.0) * 0.8).collect();
            stage.hear(&Sound { left: &sound, right: &sound[..], rate: 44100.0 });
        }
        n => {
            let phase = [Phase::Down, Phase::Down, Phase::Move, Phase::Move, Phase::Move, Phase::Up, Phase::Up, Phase::Leave, Phase::Wheel, Phase::Over][(n + dice.pick(10)) % 10];
            let turn = at(dice.roll() * 6.0 - 3.0, dice.roll() * 6.0 - 3.0);
            stage.touch(Touch { phase, at: here, from: here, turn, taps: 1 + u32::from(dice.roll() < 0.2), fine: dice.roll() < 0.2 });
        }
    }
}

/// でたらめに触っている途中のどこでも、少しずつ塗り直した絵は、全部を塗り直した絵と 1 画素も違わない
#[test]
fn 部品_変わった所だけ塗っても同じ絵() {
    let mut bad = vec![];
    for (n, entry) in entries().enumerate() {
        let (theme, zoom) = if n % 2 == 0 { (LIGHT, 1.0) } else { (DARK, 1.37) };
        let mut dice = Dice(n as u32 + 1);
        let mut stage = Stage::new((entry.make)(), theme, zoom);
        let mut picture = vec![0; stage.width * stage.height];
        stage.paint(&mut picture);
        for turn in 0..24 {
            for _ in 0..1 + dice.pick(3) {
                poke(&mut stage, &mut dice);
                for _ in 0..1 + dice.pick(5) {
                    stage.step(FRAME);
                    stage.paint(&mut picture);
                }
            }
            let mut whole = vec![0; picture.len()];
            stage.look(theme, zoom);
            stage.paint(&mut whole);
            if picture != whole {
                bad.push(format!("{}：{turn} 回目", entry.name[0]));
                break;
            }
        }
    }
    assert!(bad.is_empty(), "塗り残し：{bad:?}");
}

/// どう触っても、どんな間隔で時間が進んでも落ちない。そのあと、必ず既定に戻せる
#[test]
fn 部品_必ず既定に戻る() {
    let mut bad = vec![];
    for (n, entry) in entries().enumerate() {
        let mut dice = Dice(n as u32 + 1000);
        let mut stage = Stage::new((entry.make)(), LIGHT, 1.0);
        assert!(!stage.piece().changed(), "{}：触る前から、変わったことになっている", entry.name[0]);
        let first = stage.piece().says();
        let mut picture = vec![0; stage.width * stage.height];
        for turn in 0..300 {
            poke(&mut stage, &mut dice);
            stage.step([0.0, FRAME, FRAME, 0.2, 3.0][dice.pick(5)]);
            stage.piece().says();
            if turn % 60 == 0 {
                stage.paint(&mut picture);
            }
        }
        // 押したままで取り上げられても、戻せる
        stage.touch(Touch { phase: Phase::Leave, at: at(0.0, 0.0), from: at(0.0, 0.0), turn: at(0.0, 0.0), taps: 1, fine: false });
        stage.reset();
        (0..240).for_each(|_| {
            stage.step(FRAME);
        });
        // 時計や音で変わるもののほかは、言葉も初めと同じ
        let says = stage.piece().says();
        if stage.piece().changed() || !LIVE.contains(&entry.name[0]) && says != first {
            bad.push(format!("{}：{first} が {says} になった", entry.name[0]));
        }
    }
    assert!(bad.is_empty(), "戻らない：{bad:#?}");
}

/// 音や時計で、ずっと動いているもの
const LIVE: &[&str] = &[
    "Depth", "Threshold", "Live fader", "Tap", "Beat length", "Signal chain", "Peak", "Swell meter", "Reduction", "Needle", "Ladder", "Correlation", "Scope", "Notes", "Stage", "Loudness", "Spectrum", "History", "Spectrogram",
    "Compressor", "Envelope", "Drawn wave", "Steps", "Piano roll", "Patch", "Automation", "Trim", "Crossover", "Working", "Empty",
];

/// 触らなければ、動きは止まる。止まれば何も塗らない。ずっと動くのは、音や時計を見せるものだけ
#[test]
fn 部品_触らなければ止まる() {
    let mut moving = vec![];
    for entry in entries() {
        let mut stage = Stage::new((entry.make)(), LIGHT, 1.0);
        let mut picture = vec![0; stage.width * stage.height];
        stage.paint(&mut picture);
        (0..300).for_each(|_| {
            stage.step(FRAME);
        });
        if stage.step(FRAME) {
            moving.push(entry.name[0]);
        } else {
            stage.paint(&mut picture);
            assert_eq!(stage.paint(&mut picture).4, 0, "{}：止まっているのに塗った", entry.name[0]);
        }
    }
    assert_eq!(moving, LIVE);
}

#[test]
fn 部品_一覧() {
    let (mut names, mut same) = (HashSet::new(), vec![]);
    for entry in entries() {
        for text in entry.name.into_iter().chain(entry.say) {
            assert!(!text.is_empty() && text.trim() == text, "{}", entry.name[0]);
        }
        let (w, h) = (entry.make)().size();
        assert!((w == 160.0 || w == LARGE) && (60.0..=246.0).contains(&h), "{}：{w}×{h}", entry.name[0]);
        same.extend(entry.name.into_iter().filter(|name| !names.insert(*name)));
    }
    assert!(same.is_empty(), "同じ名前がある：{same:?}");
    assert_eq!(names.len(), (199 + more::GAUGES.len()) * 2);
}

/// 増やしていく部品の名前の表。日本語と英語
fn table(english: bool) -> String {
    let pick = |two: [&'static str; 2]| two[usize::from(!english)];
    let mut text = pick([
        "# More window parts\n\nNames for `look` in `[[readout]]`, on top of the tables in 11.1 of the [specification](spec.md). [Window parts](window.md), chapter 3, shows how to make one.\n\nThis page is written from the code, so do not edit it by hand: `VOLUND_LOOKS=write cargo test --lib tests::kit`\n",
        "# もっとある窓の部品\n\n[仕様書](spec.md) 11.1 の表のほかに、`[[readout]]` の `look` に書ける名前。作り方は、[窓の部品](window.md) の 3 章にある。\n\nこのページはコードから書いている。手では直さない：`VOLUND_LOOKS=write cargo test --lib tests::kit`\n",
    ]).to_string();
    let kinds = [
        (Reads::Sound, ["For sound (`input`, `output`)", "音（`input`・`output`）で使えるもの"]),
        (Reads::Change, ["For `change`", "`change` で使えるもの"]),
        (Reads::Drop, ["For `gain-reduction`", "`gain-reduction` で使えるもの"]),
        (Reads::Value, ["For `value`", "`value` で使えるもの"]),
    ];
    let parts: Vec<_> = more::GAUGES.iter().zip(more::ENTRIES).collect();
    let there = kinds.iter().filter(|kind| parts.iter().any(|(gauge, _)| gauge.reads == kind.0));
    for (i, (reads, title)) in there.enumerate() {
        text += &format!("\n## {}. {}\n\n{}\n", i + 1, pick(*title), pick(["| `look` | Name | How it is shown |\n| --- | --- | --- |", "| `look` | 名前 | 見せ方 |\n| --- | --- | --- |"]));
        for (gauge, entry) in parts.iter().filter(|(gauge, _)| gauge.reads == *reads) {
            text += &format!("| `{}` | {} | {} |\n", gauge.name, pick(entry.name), pick(entry.say));
        }
    }
    text
}

/// 名前はファイルの名前と同じで、ほかと重ならない。説明書の表は、今のコードと同じ
#[test]
fn 部品_増やしたものの名前と表() {
    for (gauge, file) in more::GAUGES.iter().zip(more::FILES) {
        assert_eq!(gauge.name.replace('-', "_"), *file, "look の名前と、ファイルの名前が違う");
    }
    let mut names = HashSet::new();
    assert!(gauge::NAMES.iter().all(|name| names.insert(name)), "同じ look がある");
    for (path, english) in [("docs/looks.md", false), ("docs/en/looks.md", true)] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
        if std::env::var_os("VOLUND_LOOKS").is_some() {
            std::fs::write(&path, table(english)).unwrap();
        }
        assert!(std::fs::read_to_string(&path).is_ok_and(|text| text == table(english)), "{path:?} が古い。VOLUND_LOOKS=write cargo test --lib tests::kit で書き直す");
    }
}

/// つかんだまま、離した知らせが来ずに、続けて 2 回押したことになっても落ちない。点や音符が、つかんでいる間に減ることがある
#[test]
fn 部品_離した知らせが来なくても落ちない() {
    for entry in entries() {
        let mut piece = (entry.make)();
        let (w, h) = piece.size();
        let mut poke = |phase, spot, taps| piece.touch(&Touch { phase, at: spot, from: spot, turn: at(0.0, 0.0), taps, fine: false });
        for x in 0..(w / 23.0) as i32 {
            for y in 0..(h / 19.0) as i32 {
                let spot = at(x as f32 * 23.0 + 11.0, y as f32 * 19.0 + 9.0);
                for (first, taps) in [(at(w * 0.5, h - spot.y), 1), (at(w - spot.x, h - spot.y), 2)] {
                    poke(Phase::Down, first, 1);
                    poke(Phase::Down, spot, taps);
                    poke(Phase::Move, at(spot.x, h * 0.5), 1);
                }
            }
        }
    }
}

fn sine(hertz: f32, rate: f32, seconds: f32) -> Vec<f32> {
    (0..(rate * seconds) as usize).map(|i| (TAU * (hertz / rate * i as f32).fract()).sin()).collect()
}

/// いっぱいの正弦波は、その高さの帯で 0 dB。左だけに入れれば、左に出る
#[test]
fn 耳_帯ごとの大きさ() {
    for (rate, hertz) in [(44100.0, 1000.0), (48000.0, 100.0), (96000.0, 8000.0)] {
        let mut ear = Ear::default();
        let (left, right) = (sine(hertz, rate, 0.2), vec![0.0; (rate * 0.2) as usize]);
        ear.hear(&Sound { left: &left, right: &right, rate });
        ear.listen();
        let most = (0..ear::BANDS).max_by(|&a, &b| ear.bands[a].total_cmp(&ear.bands[b])).unwrap();
        assert!(ear.bands[most].abs() < 1.6, "{hertz} Hz：{} dB", ear.bands[most]);
        assert!((ear::band_hertz(most as f32) / hertz).log2().abs() < 0.25, "{hertz} Hz が {} Hz に出た", ear::band_hertz(most as f32));
        assert!(ear.sides[most] < -0.95);
    }
}
