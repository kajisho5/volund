//! メーターのための耳。音を、帯ごとの大きさに変える

use crate::dsp::Fft;
use crate::effect::Setup;
use crate::view::piece::Sound;
use std::f32::consts::TAU;

pub const SIZE: usize = 2048;
/// 20 Hz〜20 kHz を分ける数
pub const BANDS: usize = 96;

/// 直前の音と、帯ごとの大きさ
pub struct Ear {
    ring: [Vec<f32>; 2],
    place: usize,
    rate: f32,
    fresh: bool,
    fft: Fft,
    fade: Vec<f32>,         // 始まりと終わりを 0 へならす形
    spans: Vec<(f32, f32)>, // 帯ごとの、変換した値の何番目から何番目までか
    /// 帯ごとの大きさ（dB）
    pub bands: [f32; BANDS],
    /// 帯ごとの左右。−1 が左、1 が右
    pub sides: [f32; BANDS],
    /// 帯ごとの、左右のそろい具合。1 なら同じ、−1 なら逆
    pub alike: [f32; BANDS],
}

impl Default for Ear {
    fn default() -> Self {
        Ear {
            ring: [vec![0.0; SIZE], vec![0.0; SIZE]], place: 0, rate: 0.0, fresh: false, fft: Fft::default(), fade: Vec::new(), spans: Vec::new(),
            bands: [-120.0; BANDS], sides: [0.0; BANDS], alike: [0.0; BANDS],
        }
    }
}

/// 帯の、まんなかの周波数
pub fn band_hertz(i: f32) -> f32 {
    20.0 * 1000.0_f32.powf(i / (BANDS - 1) as f32)
}

impl Ear {
    fn prepare(&mut self, rate: f32) {
        self.rate = rate;
        self.fft.prepare(&Setup::new(f64::from(rate), 2, false), SIZE);
        self.fade = (0..SIZE).map(|i| 0.5 - 0.5 * (TAU * i as f32 / SIZE as f32).cos()).collect();
        let bin = |i: f32| (band_hertz(i) * SIZE as f32 / rate).clamp(1.0, (SIZE / 2 - 1) as f32);
        self.spans = (0..BANDS).map(|i| (bin(i as f32 - 0.5), bin(i as f32 + 0.5))).collect();
    }
    pub fn hear(&mut self, sound: &Sound) {
        if self.rate != sound.rate {
            self.prepare(sound.rate);
        }
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            (self.ring[0][self.place], self.ring[1][self.place]) = (l, r);
            self.place = (self.place + 1) % SIZE;
        }
        self.fresh |= !sound.left.is_empty();
    }

    /// 新しい順でなく、古い順に、直前の `n` 個
    pub fn last(&self, n: usize) -> impl Iterator<Item = (f32, f32)> + '_ {
        (0..n).map(move |i| (self.place + SIZE - n + i) % SIZE).map(|i| (self.ring[0][i], self.ring[1][i]))
    }

    /// 帯ごとの大きさを測る。2 つの音を、実部と虚部に入れて 1 回で済ませる
    pub fn listen(&mut self) {
        if !std::mem::take(&mut self.fresh) {
            return;
        }
        let (mut re, mut im) = (vec![0.0; SIZE], vec![0.0; SIZE]);
        for (((re, im), (l, r)), w) in re.iter_mut().zip(&mut im).zip(self.last(SIZE)).zip(&self.fade) {
            (*re, *im) = (l * w, r * w);
        }
        self.fft.forward(&mut re, &mut im);
        let power = |k: usize| {
            let m = SIZE - k;
            let (lr, li) = (re[k] + re[m], im[k] - im[m]);
            let (rr, ri) = (im[k] + im[m], re[m] - re[k]);
            ((lr * lr + li * li) * 0.25, (rr * rr + ri * ri) * 0.25, (lr * rr + li * ri) * 0.25)
        };
        for (i, &(a, b)) in self.spans.iter().enumerate() {
            let (mut l, mut r) = (0.0_f32, 0.0_f32);
            let mut both = (0.0_f32, 1.0e-12_f32); // 左右を掛けたものと、大きさ
            if b - a < 1.0 {
                // 低い所は、となりの 2 点の間を取る
                let k = (a + b) * 0.5;
                let (p, q, t) = (power(k as usize), power(k as usize + 1), k.fract());
                (l, r) = (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
                both = (p.2 + (q.2 - p.2) * t, both.1 + (l * r).sqrt());
            } else {
                for k in a.ceil() as usize..=b as usize {
                    let p = power(k);
                    (l, r) = (l.max(p.0), r.max(p.1));
                    both = (both.0 + p.2, both.1 + (p.0 * p.1).sqrt());
                }
            }
            // 窓の分（4 倍）を戻して、いっぱいの正弦波を 0 dB にする
            let scale = (4.0 / SIZE as f32).powi(2);
            self.bands[i] = 10.0 * ((l.max(r) * scale).max(1.0e-12)).log10();
            self.sides[i] = if l + r > 1.0e-9 { (r.sqrt() - l.sqrt()) / (r.sqrt() + l.sqrt()) } else { 0.0 };
            self.alike[i] = (both.0 / both.1).clamp(-1.0, 1.0);
        }
    }
}
