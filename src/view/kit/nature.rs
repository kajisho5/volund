//! 水・火・雷・煙・砂・草。絵ではなく、動きの決まりを計算して、線で描く。触ると動き、音が来ても動く。
//! 何も起きていなければ、計算も描くのもやめる

use super::ear::BANDS;
use super::field::Field;
use crate::view::line::{Area, Point, at};
use crate::view::piece::{Key, Phase, Piece, Sound, Touch};
use crate::view::plate::Plate;
use crate::view::sheet::{INK, Sheet};

/// 指
#[derive(Clone, Copy, Debug)]
pub struct Finger {
    pub at: Point,
    /// 1 秒に動く画素
    pub speed: (f32, f32),
    pub down: bool,
    /// いま押したところ
    pub fresh: bool,
}

/// 1 回の計算に渡すもの
pub struct Cue<'a> {
    pub field: &'a Field,
    /// 低い音・中・高い音が、いま鳴り始めた強さ。鳴り始めでなければ 0
    pub hits: [f32; 3],
    pub finger: Finger,
    pub seconds: f32,
}

pub trait Life: Send {
    /// 時間を進める。まだ動いていれば true
    fn step(&mut self, cue: &Cue) -> bool;
    fn draw(&self, to: &mut Plate);
}

/// でたらめな数。同じ始まりなら、いつも同じ並びになる
#[derive(Clone, Copy, Debug)]
pub struct Dice(pub u32);

impl Dice {
    /// 0〜1
    pub fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }
    pub fn within(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.roll()
    }
}

/// 音の鳴り始めを見つける。大きさではなく、帯ごとの急な増え方を見るので、鳴り続ける音の上でも分かる
struct Onsets {
    slow: [f32; BANDS],
    usual: [f32; 3],
    wait: [f32; 3],
}

impl Onsets {
    fn step(&mut self, bands: &[f32; BANDS], seconds: f32) -> [f32; 3] {
        let parts = [4..28, 28..62, 62..92];
        let mut hits = [0.0; 3];
        for (i, part) in parts.into_iter().enumerate() {
            let wide = part.len() as f32;
            let over = bands[part.clone()].iter().zip(&self.slow[part]).map(|(now, slow)| (now - slow).max(0.0)).sum::<f32>() / wide;
            self.wait[i] -= seconds;
            if over > 0.03 + 1.5 * self.usual[i] && self.wait[i] <= 0.0 {
                self.wait[i] = 0.14;
                hits[i] = (over * 5.0).clamp(0.25, 1.0);
            }
            self.usual[i] += (over - self.usual[i]) * (1.0 - (-seconds / 0.5).exp());
        }
        for (slow, now) in self.slow.iter_mut().zip(bands) {
            *slow += (now - *slow) * (1.0 - (-seconds / if now > slow { 0.07 } else { 0.14 }).exp());
        }
        hits
    }
}

type Make = fn(f32, f32) -> Box<dyn Life>;

pub struct Nature {
    make: Make,
    life: Box<dyn Life>,
    size: (f32, f32),
    plot: Area,
    field: Field,
    onsets: Onsets,
    finger: Finger,
    goal: Point, // 指の、いちばん新しい場所
    touched: bool,
    awake: bool,
}

impl Nature {
    pub fn new(make: Make, size: (f32, f32), plot: Area) -> Self {
        let finger = Finger { at: at(0.0, 0.0), speed: (0.0, 0.0), down: false, fresh: false };
        let life = make(plot.x1 - plot.x0, plot.y1 - plot.y0);
        Nature { make, life, size, plot, field: Field::default(), onsets: Onsets { slow: [0.0; BANDS], usual: [0.0; 3], wait: [0.0; 3] }, finger, goal: at(0.0, 0.0), touched: false, awake: true }
    }
    fn inside(&self, p: Point) -> Point {
        at(p.x - self.plot.x0, p.y - self.plot.y0)
    }
}

impl Piece for Nature {
    fn size(&self) -> (f32, f32) {
        self.size
    }
    fn draw(&self, to: &mut Sheet) {
        let plot = self.plot;
        to.plate(plot, INK, |to| to.placed(at(plot.x0, plot.y0), 1.0, at(0.0, 0.0), |to| self.life.draw(to)));
    }
    fn step(&mut self, seconds: f32) -> bool {
        let heard = self.field.step(seconds);
        let hits = self.onsets.step(&self.field.bands, seconds);
        if !(heard || self.awake || self.finger.down) {
            return false;
        }
        // 長く止まっていたあとは、その間を飛ばす。1 回の計算は 60 分の 1 秒まで
        let whole = seconds.min(0.07);
        let turns = (whole * 60.0 - 0.1).ceil().max(1.0);
        let each = whole / turns;
        let mut awake = false;
        for i in 0..turns as usize {
            let t = 1.0 / (turns - i as f32);
            let next = at(self.finger.at.x + (self.goal.x - self.finger.at.x) * t, self.finger.at.y + (self.goal.y - self.finger.at.y) * t);
            if each > 0.0 {
                self.finger.speed = ((next.x - self.finger.at.x) / each, (next.y - self.finger.at.y) / each);
            }
            self.finger.at = next;
            awake = self.life.step(&Cue { field: &self.field, hits: if i == 0 { hits } else { [0.0; 3] }, finger: self.finger, seconds: each });
            self.finger.fresh = false;
        }
        self.awake = awake;
        // 止まる最後の 1 回にも、形は少し変わる。計算した回は、必ず描き直す
        true
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    fn touch(&mut self, touch: &Touch) {
        let p = self.inside(touch.at);
        match touch.phase {
            Phase::Down if touch.taps == 2 => self.reset(),
            Phase::Down => {
                self.goal = p;
                self.finger = Finger { at: p, speed: (0.0, 0.0), down: true, fresh: true };
                self.touched = true;
            }
            Phase::Move => self.goal = p,
            Phase::Up | Phase::Leave => self.finger.down = false,
            Phase::Wheel | Phase::Over => {}
        }
    }
    fn key(&mut self, key: Key, _: bool) -> bool {
        let used = matches!(key, Key::Delete | Key::Backspace);
        if used {
            self.reset();
        }
        used
    }
    fn hear(&mut self, sound: &Sound) {
        self.field.hear(sound);
    }
    fn changed(&self) -> bool {
        self.touched
    }
    fn reset(&mut self) {
        self.life = (self.make)(self.plot.x1 - self.plot.x0, self.plot.y1 - self.plot.y0);
        (self.touched, self.awake, self.finger.down) = (false, true, false);
    }
}
