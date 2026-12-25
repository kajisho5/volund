//! 立体の絵やグラフのための、音の記憶。高さ（低い音〜高い音）と時間の 2 つから、大きさを引ける

use super::ear::{BANDS, Ear, band_hertz};
use crate::view::motion::{mix, span};
use crate::view::piece::Sound;

/// 高さの目盛り。0（20 Hz）〜25（20 kHz）
pub const TOP: f32 = 25.0;
const ROWS: usize = 26;
/// 覚えておく数。1 秒に 60 個なので、およそ 5 秒
const PAST: usize = 300;
const TICK: f32 = 1.0 / 60.0;
/// 音の名前ごとの大きさを覚える数。C3（131 Hz）から 4 オクターブ
pub const NOTES: usize = 48;
/// いま鳴っている波形の点の数
pub const WAVE: usize = 256;

/// ある時刻の、高さごとの大きさと、低い・中・高い・全体の大きさ（0〜1）
#[derive(Clone, Copy)]
struct Slice {
    rows: [f32; ROWS],
    parts: [f32; 4],
    wave: (f32, f32), // 波形の、いちばん下と上
    notes: [u8; NOTES],
}
const QUIET: Slice = Slice { rows: [0.0; ROWS], parts: [0.0; 4], wave: (0.0, 0.0), notes: [0; NOTES] };

/// 音の、どのあたりか
#[derive(Clone, Copy)]
pub enum Part {
    Low,
    Middle,
    High,
    All,
}

pub struct Field {
    pub ear: Ear,
    /// 帯ごとの大きさ（0〜1）。速く上がり、ゆっくり下がる
    pub bands: [f32; BANDS],
    /// 帯ごとの、左右のそろい具合（−1〜1）。ゆっくり動く
    pub alike: [f32; BANDS],
    past: Vec<Slice>,
    place: usize,
    rest: f32,
    time: f64,
    since: f32, // 前に音が届いてからの秒数
    wave: (f32, f32),
    /// 音が残っている数。0 なら、記憶は全部空
    alive: usize,
}

impl Default for Field {
    fn default() -> Self {
        Field { ear: Ear::default(), bands: [0.0; BANDS], alike: [0.0; BANDS], past: vec![QUIET; PAST], place: 0, rest: 0.0, time: 0.0, since: 9.0, wave: (0.0, 0.0), alive: 0 }
    }
}

impl Field {
    pub fn hear(&mut self, sound: &Sound) {
        self.ear.hear(sound);
        if !sound.left.is_empty() {
            self.since = 0.0;
        }
        for (l, r) in sound.left.iter().zip(sound.right) {
            let v = (l + r) * 0.5;
            self.wave = (self.wave.0.min(v), self.wave.1.max(v));
        }
    }
    /// 時間を進める。記憶のどこかに音が残っていれば true
    pub fn step(&mut self, seconds: f32) -> bool {
        self.ear.listen();
        self.since += seconds;
        // ホストが止まると、音は届かなくなる。前の音のまま固まらないように、無音として扱う
        let heard = self.since < 0.25;
        for (i, band) in self.bands.iter_mut().enumerate() {
            // 高い所ほど持ち上げて、ふつうの音楽が平らに見えるようにする（1 オクターブ 3 dB）
            let now = if heard { span(self.ear.bands[i] + 3.0 * (band_hertz(i as f32) / 1000.0).log2(), -62.0, -12.0) } else { 0.0 };
            let pace = if now > *band { 0.012 } else { 0.11 };
            *band += (now - *band) * (1.0 - (-seconds / pace).exp());
            if *band < 0.002 {
                *band = 0.0;
            }
            self.alike[i] += (if heard { self.ear.alike[i] } else { 0.0 } - self.alike[i]) * (1.0 - (-seconds / 0.09).exp());
        }
        self.time += f64::from(seconds);
        self.rest = (self.rest + seconds).min(PAST as f32 * TICK);
        while self.rest >= TICK {
            self.rest -= TICK;
            self.place = (self.place + 1) % PAST;
            let now = self.now();
            let heard = now.parts[3] > 0.0 || now.wave.1 - now.wave.0 > 1.0e-4;
            self.alive = if heard { PAST } else { self.alive.saturating_sub(1) };
            self.past[self.place] = now;
        }
        if self.alive == 0 {
            // 何も残っていなければ、初めと同じ。時計も戻して、次の音は同じ絵から始まる
            (self.time, self.rest, self.alike) = (0.0, 0.0, [0.0; BANDS]);
        }
        self.alive > 0
    }
    fn now(&mut self) -> Slice {
        let at = |x: f32| {
            let (i, t) = (x as usize, x.fract());
            mix(self.bands[i.min(BANDS - 1)], self.bands[(i + 1).min(BANDS - 1)], t)
        };
        let step = (BANDS - 1) as f32 / TOP;
        // となりと合わせて、山をなめらかにする
        let rows = std::array::from_fn(|k| {
            let x = k as f32 * step;
            at(x) * 0.4 + 0.2 * (at((x - 1.0).max(0.0)) + at(x + 1.0)) + 0.1 * (at((x - 2.0).max(0.0)) + at(x + 2.0))
        });
        let most = |from: usize, to: usize| self.bands[from..to].iter().fold(0.0_f32, |a, b| a.max(*b));
        let notes = std::array::from_fn(|n| {
            // 音の名前の周波数が、帯の何番目か。となりより飛び出している分だけを、その音とする
            let x = (130.81 * 2.0_f32.powf(n as f32 / 12.0) / 20.0).ln() / 1000.0_f32.ln() * (BANDS - 1) as f32;
            let sharp = at(x) - 0.42 * (at(x - 2.2) + at(x + 2.2));
            (span(sharp, 0.05, 0.42) * 255.0) as u8
        });
        Slice { notes, rows, parts: [most(6, 28), most(28, 62), most(62, 92), most(4, 92)], wave: std::mem::take(&mut self.wave) }
    }
    fn slice(&self, back: usize) -> &Slice {
        &self.past[(self.place + PAST - back.min(PAST - 1)) % PAST]
    }
    /// 時刻を、記憶 2 つの間で混ぜる
    fn between(&self, ago: f32, get: impl Fn(&Slice) -> f32) -> f32 {
        // 記憶を取ったのは rest 秒前。それより新しいものはまだないので、全体を 1 つぶん遅らせて、流れをなめらかにする
        let back = (ago.max(0.0) + TICK - self.rest).max(0.0) / TICK;
        let (i, t) = (back as usize, back.fract());
        mix(get(self.slice(i)), get(self.slice(i + 1)), t)
    }
    /// 高さ `row`（0〜25）の、`ago` 秒前の大きさ（0〜1）
    pub fn at(&self, row: f32, ago: f32) -> f32 {
        let row = row.clamp(0.0, TOP);
        let (k, t) = (row as usize, row.fract());
        let t = t * t * (3.0 - 2.0 * t);
        self.between(ago, |slice| mix(slice.rows[k], slice.rows[(k + 1).min(ROWS - 1)], t))
    }
    /// 低い音・中・高い音・全体の、`ago` 秒前の大きさ（0〜1）
    pub fn part(&self, part: Part, ago: f32) -> f32 {
        self.between(ago, |slice| slice.parts[part as usize])
    }
    /// 帯 `i` の大きさを、左右で同じ分と、違う分に分ける（0〜1）
    pub fn halves(&self, i: f32) -> (f32, f32) {
        let (k, t) = (i as usize, i.fract());
        let next = (k + 1).min(BANDS - 1);
        let (loud, alike) = (mix(self.bands[k], self.bands[next], t), mix(self.alike[k], self.alike[next], t));
        // 同じ分と違う分の、強さの割合。dB にして、もとの大きさから引く
        let part = |share: f32| (loud + 10.0 * share.max(1.0e-6).log10() / 50.0).clamp(0.0, 1.0);
        (part(0.5 + 0.5 * alike), part(0.5 - 0.5 * alike))
    }
    /// `ago` 秒前の、波形のいちばん下と上
    pub fn peaks(&self, ago: f32) -> (f32, f32) {
        self.slice((ago.max(0.0) / TICK) as usize).wave
    }
    /// C3 から `n` 半音上の、`ago` 秒前の強さ（0〜1）
    pub fn note(&self, n: usize, ago: f32) -> f32 {
        if n < NOTES { self.between(ago, |slice| f32::from(slice.notes[n]) / 255.0) } else { 0.0 }
    }
    /// 右から `column` 番目の縦の線が、何秒前のものか。線の間は `every` 秒で、線ごとの値は流れても変わらない
    pub fn age(&self, column: f32, every: f32) -> f32 {
        column * every + (self.time % f64::from(every)) as f32
    }
    /// いま鳴っている波形。左右。上がりながら 0 を通る所を頭にそろえて、止まって見えるようにする
    pub fn wave(&self) -> [(f32, f32); WAVE] {
        const LOOK: usize = 1024;
        let all: Vec<(f32, f32)> = self.ear.last(LOOK + WAVE * 3 + 1).collect();
        let mono = |i: usize| all[i].0 + all[i].1;
        // いちばん大きく上がる所を選ぶと、毎回同じ所で止まりやすい
        let start = (1..LOOK).filter(|&i| mono(i - 1) < 0.0 && mono(i) >= 0.0).max_by(|&a, &b| {
            let rise = |i: usize| (0..48).map(|k| mono(i + k)).sum::<f32>();
            rise(a).total_cmp(&rise(b))
        });
        let start = start.unwrap_or(0);
        std::array::from_fn(|i| all[start + i * 3])
    }
}
