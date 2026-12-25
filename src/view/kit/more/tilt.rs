//! 低い音と高い音のつり合い。作り方の説明（docs/window.md 3 章）は、このファイルをそのまま載せている

use crate::view::gauge::{Gauge, Reads};
use crate::view::kit::Entry;
use crate::view::line::{Point, at};
use crate::view::motion::Spring;
use crate::view::piece::{Phase, Piece, Sound, Touch};
use crate::view::sheet::{FAINT, INK, MARKS, SOFT, Sheet, Side};
use std::f32::consts::TAU;

/// 製品の窓で使うための 1 行：名前、何を見せるか、描いてある所の左と右の端、作り方
pub const GAUGE: Gauge = Gauge { name: "tilt", reads: Reads::Sound, area: (16.0, 144.0), make: |_| Box::new(Tilt::default()) };
/// 部品の一覧に載せる 1 行：英語と日本語の、名前と説明
pub const ENTRY: Entry = Entry {
    name: ["Tilt", "つり合い"],
    say: ["The louder half sinks. Hold to freeze", "大きいほうが沈む。押している間は止まる"],
    make: || Box::new(Tilt::default()),
};

/// 覚えておくもの
#[derive(Default)]
struct Tilt {
    low: [f32; 2],   // 左右の音から取り出した、低い音
    power: [f32; 2], // 低い音と高い音の強さ
    lean: Spring,    // 傾き。-1 で左（低い音）、1 で右（高い音）がいちばん沈む
    held: bool,      // 押している間は true
}

impl Piece for Tilt {
    /// 大きさ
    fn size(&self) -> (f32, f32) {
        (160.0, 96.0)
    }

    /// 音が届いた。音のスレッドではないので、ゆっくりでもよい
    fn hear(&mut self, sound: &Sound) {
        if self.held {
            return;
        }
        let part = 1.0 - (-TAU * 640.0 / sound.rate).exp(); // 640 Hz で分ける。20 Hz と 20 kHz の、ちょうどまんなか
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            for (low, x) in self.low.iter_mut().zip([l, r]) {
                *low += part * (x - *low);
                self.power[0] += *low * *low;
                self.power[1] += (x - *low) * (x - *low);
            }
        }
    }

    /// 時間が進んだ。まだ動いているなら true。false を返すと、次に触れるか音が来るまで描かない
    fn step(&mut self, seconds: f32) -> bool {
        if self.held {
            return false;
        }
        let [low, high] = self.power.map(|power| power * (-seconds / 0.3).exp()); // 0.3 秒ほどの平均
        let sounds = low + high > 1.0e-4;
        self.power = if sounds { [low, high] } else { [0.0; 2] };
        let goal = if sounds { ((high / low).log10() * 10.0 / 12.0).clamp(-1.0, 1.0) } else { 0.0 }; // 12 dB の差で、いっぱい
        self.lean.go(goal, 0.09, 0.002, seconds) || sounds
    }

    /// 今の様子を描く。覚えているものだけで決まる
    fn draw(&self, to: &mut Sheet) {
        let end = |side: f32| at(80.0 + 61.0 * side, 40.0 + 22.0 * self.lean.at * side);
        to.line(at(16.0, 40.0), at(144.0, 40.0), 1.2, FAINT); // つり合った所
        to.line(end(-1.0), end(1.0), 6.5, INK);
        to.text("Low", at(16.0, 84.0), MARKS, SOFT, Side::Left);
        to.text("High", at(144.0, 84.0), MARKS, SOFT, Side::Right);
    }

    /// ここを押したら、離すまで自分のものにする
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => self.held = true,
            Phase::Up | Phase::Leave => self.held = false,
            _ => {}
        }
    }

    /// 初めに戻す。どの部品にも要る
    fn reset(&mut self) {
        *self = Tilt { lean: self.lean, ..Tilt::default() };
    }

    /// 今の値を言葉にする
    fn says(&self) -> String {
        format!("Tilt {:+.1} dB", self.lean.at * 12.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::play;

    /// 答えの分かっている音で確かめる
    #[test]
    fn the_louder_half_sinks() {
        let hear = |notes: &[f32]| {
            let mut tilt = Tilt::default();
            play(&mut tilt, 2.0, |time| [notes.iter().map(|hertz| (TAU * (hertz * time).fract()).sin() * 0.3).sum(); 2]);
            tilt.lean.at
        };
        assert!(hear(&[100.0]) < -0.95);
        assert!(hear(&[6000.0]) > 0.95);
        assert!(hear(&[100.0, 6000.0]).abs() < 0.05);
    }
}
