//! メーターのための耳。音を、帯ごとの大きさや、聞こえる大きさに変える

use crate::view::piece::Sound;
use std::f32::consts::{PI, TAU};

pub const SIZE: usize = 2048;
/// 20 Hz〜20 kHz を分ける数
pub const BANDS: usize = 96;

/// その場で書き換える、2 のべき乗の長さのフーリエ変換
pub fn fourier(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut long = 2;
    while long <= n {
        let (step_im, step_re) = (-TAU / long as f32).sin_cos();
        for from in (0..n).step_by(long) {
            let (mut wr, mut wi) = (1.0, 0.0);
            for k in from..from + long / 2 {
                let m = k + long / 2;
                let (tr, ti) = (re[m] * wr - im[m] * wi, re[m] * wi + im[m] * wr);
                (re[m], im[m]) = (re[k] - tr, im[k] - ti);
                re[k] += tr;
                im[k] += ti;
                (wr, wi) = (wr * step_re - wi * step_im, wr * step_im + wi * step_re);
            }
        }
        long *= 2;
    }
}

/// 直前の音と、帯ごとの大きさ
pub struct Ear {
    ring: [Vec<f32>; 2],
    place: usize,
    rate: f32,
    fresh: bool,
    /// 帯ごとの大きさ（dB）
    pub bands: [f32; BANDS],
    /// 帯ごとの左右。−1 が左、1 が右
    pub sides: [f32; BANDS],
}

impl Default for Ear {
    fn default() -> Self {
        Ear { ring: [vec![0.0; SIZE], vec![0.0; SIZE]], place: 0, rate: 44100.0, fresh: false, bands: [-120.0; BANDS], sides: [0.0; BANDS] }
    }
}

/// 帯の、まんなかの周波数
pub fn band_hertz(i: f32) -> f32 {
    20.0 * 1000.0_f32.powf(i / (BANDS - 1) as f32)
}

impl Ear {
    pub fn hear(&mut self, sound: &Sound) {
        self.rate = sound.rate;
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
        for (i, (l, r)) in self.last(SIZE).enumerate() {
            let w = 0.5 - 0.5 * (TAU * i as f32 / SIZE as f32).cos();
            (re[i], im[i]) = (l * w, r * w);
        }
        fourier(&mut re, &mut im);
        let power = |k: usize| {
            let m = SIZE - k;
            let (lr, li) = (re[k] + re[m], im[k] - im[m]);
            let (rr, ri) = (im[k] + im[m], re[m] - re[k]);
            ((lr * lr + li * li) * 0.25, (rr * rr + ri * ri) * 0.25)
        };
        let bin = |hz: f32| (hz * SIZE as f32 / self.rate).clamp(1.0, (SIZE / 2 - 1) as f32);
        for i in 0..BANDS {
            let (a, b) = (bin(band_hertz(i as f32 - 0.5)), bin(band_hertz(i as f32 + 0.5)));
            let (mut l, mut r) = (0.0_f32, 0.0_f32);
            if b - a < 1.0 {
                // 低い所は、となりの 2 点の間を取る
                let k = (a + b) * 0.5;
                let (p, q, t) = (power(k as usize), power(k as usize + 1), k.fract());
                (l, r) = (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
            } else {
                for k in a.ceil() as usize..=b as usize {
                    let p = power(k);
                    (l, r) = (l.max(p.0), r.max(p.1));
                }
            }
            // 窓の分（4 倍）を戻して、いっぱいの正弦波を 0 dB にする
            let scale = (4.0 / SIZE as f32).powi(2);
            self.bands[i] = 10.0 * ((l.max(r) * scale).max(1.0e-12)).log10();
            self.sides[i] = if l + r > 1.0e-9 { (r.sqrt() - l.sqrt()) / (r.sqrt() + l.sqrt()) } else { 0.0 };
        }
    }
}

/// 2 次のフィルター
#[derive(Clone, Copy, Default)]
struct Two {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Two {
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// 聞こえる大きさ（ITU-R BS.1770 の K の重み付け。400 ms と 3 秒と、全体）
pub struct Loud {
    rate: f32,
    shape: [[Two; 2]; 2],
    sum: f32,
    count: usize,
    /// 100 ms ごとの力
    blocks: Vec<f32>,
    pub momentary: f32,
    pub short: f32,
    pub whole: f32,
}

impl Default for Loud {
    fn default() -> Self {
        Loud { rate: 0.0, shape: [[Two::default(); 2]; 2], sum: 0.0, count: 0, blocks: vec![], momentary: -70.0, short: -70.0, whole: -70.0 }
    }
}

impl Loud {
    fn prepare(&mut self, rate: f32) {
        self.rate = rate;
        let k = (PI * 1_681.974_5 / rate).tan();
        let (high, q) = (10.0_f32.powf(3.999_843_9 / 20.0), 0.707_175_24);
        let mid = high.powf(0.499_666_77);
        let a0 = 1.0 + k / q + k * k;
        let shelf = Two { b: [(high + mid * k / q + k * k) / a0, 2.0 * (k * k - high) / a0, (high - mid * k / q + k * k) / a0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0], z: [0.0; 2] };
        let k = (PI * 38.135_47 / rate).tan();
        let q = 0.500_327_05;
        let a0 = 1.0 + k / q + k * k;
        let low = Two { b: [1.0, -2.0, 1.0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0], z: [0.0; 2] };
        self.shape = [[shelf, low]; 2];
    }
    pub fn clear(&mut self) {
        *self = Loud { rate: self.rate, shape: self.shape, ..Loud::default() };
    }
    pub fn hear(&mut self, sound: &Sound) {
        if self.rate != sound.rate {
            self.prepare(sound.rate);
        }
        let lufs = |p: f32| -0.691 + 10.0 * p.max(1.0e-7).log10();
        for (&l, &r) in sound.left.iter().zip(sound.right) {
            for (shape, x) in self.shape.iter_mut().zip([l, r]) {
                let first = shape[0].run(x);
                self.sum += shape[1].run(first).powi(2);
            }
            self.count += 1;
            if self.count as f32 >= self.rate * 0.1 {
                self.blocks.push(self.sum / self.count as f32);
                (self.sum, self.count) = (0.0, 0);
                if self.blocks.len() > 6000 {
                    self.blocks.drain(..3000);
                }
                let mean = |b: &[f32]| b.iter().sum::<f32>() / b.len().max(1) as f32;
                let last = |n: usize| &self.blocks[self.blocks.len().saturating_sub(n)..];
                self.momentary = lufs(mean(last(4)));
                self.short = lufs(mean(last(30)));
                // 静かな所を除いて、全体の平均を取る（−70 と、平均の −10 の 2 段）
                let windows: Vec<f32> = self.blocks.windows(4).map(mean).filter(|&p| lufs(p) > -70.0).collect();
                let gate = lufs(mean(&windows)) - 10.0;
                let kept: Vec<f32> = windows.into_iter().filter(|&p| lufs(p) > gate).collect();
                self.whole = if kept.is_empty() { -70.0 } else { lufs(mean(&kept)) };
            }
        }
    }
}
