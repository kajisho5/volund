//! 音量で動く部品。時間（ミリ秒）は、どれも時定数：変わる分の 63 % まで進む時間

use super::{FIRST_RATE, MEMORY, Part, pull, within};
use crate::effect::{MAX_CHANNELS, Setup};
use crate::memory::Buffer;
use crate::params::gain;

/// 音の大きさを追いかける。上がるときと下がるときで、速さを変えられる
#[derive(Clone, Debug)]
pub struct Follower {
    rate: f64,
    up: f64,
    down: f64,
    fall: f64,
    level: [f64; MAX_CHANNELS],
}
impl Default for Follower {
    fn default() -> Self {
        let mut follower = Follower { rate: FIRST_RATE, up: 1.0, down: 1.0, fall: 0.0, level: [0.0; MAX_CHANNELS] };
        follower.set(1.0, 100.0);
        follower
    }
}
impl Follower {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// 上がる速さと、下がる速さ（ミリ秒）
    pub fn set(&mut self, attack: f32, release: f32) {
        let [attack, release] = [attack, release].map(|ms| within(ms, 0.0, 60_000.0));
        (self.up, self.down, self.fall) = (pull(attack, self.rate), pull(release, self.rate), attack.max(release) * 0.001);
    }
    /// 1 サンプル進める。音の大きさ（0 から）が返る
    #[inline]
    pub fn next(&mut self, c: usize, x: f32) -> f32 {
        let (x, level) = (f64::from(x.abs()), &mut self.level[c]);
        *level += (x - *level) * if x > *level { self.up } else { self.down };
        *level as f32
    }
}
impl Part for Follower {
    fn reset(&mut self) {
        self.level = [0.0; MAX_CHANNELS];
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        MEMORY * self.fall + 0.001
    }
}

/// 大きい音を下げて、音量の差を縮める。左右に同じ量をかけるので、定位が動かない
///
/// ```ignore
/// self.comp.set(-24.0, 4.0, 6.0);  // control() で
/// self.comp.speed(10.0, 120.0);
/// let down = self.comp.next(l.abs().max(r.abs())); // process() で、1 サンプルごと
/// ```
#[derive(Clone, Debug)]
pub struct Compressor {
    rate: f64,
    threshold: f32,
    slope: f32,
    knee: f32,
    floor: f32, // これより小さい音には、何もしない
    up: f64,
    down: f64,
    fall: f64,
    drop: f64, // 今下げている量（dB）
}
impl Default for Compressor {
    fn default() -> Self {
        let mut comp = Compressor { rate: FIRST_RATE, threshold: 0.0, slope: 0.0, knee: 0.0, floor: 0.0, up: 1.0, down: 1.0, fall: 0.0, drop: 0.0 };
        comp.set(-18.0, 4.0, 6.0);
        comp.speed(10.0, 100.0);
        comp
    }
}
const DB: f32 = 8.685_89; // 20 / ln 10
impl Compressor {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// `threshold`（dB）を超えた分を `ratio` 分の 1 にする。`knee`（dB）は、効き始めをなだらかにする幅
    pub fn set(&mut self, threshold: f32, ratio: f32, knee: f32) {
        self.threshold = within(threshold, -120.0, 60.0) as f32;
        self.slope = 1.0 - 1.0 / within(ratio, 1.0, f32::MAX) as f32;
        self.knee = within(knee, 0.0, 60.0) as f32;
        self.floor = gain(self.threshold - 0.5 * self.knee);
    }
    /// 効き始める速さと、戻る速さ（ミリ秒）
    pub fn speed(&mut self, attack: f32, release: f32) {
        let [attack, release] = [attack, release].map(|ms| within(ms, 0.0, 60_000.0));
        (self.up, self.down, self.fall) = (pull(attack, self.rate), pull(release, self.rate), attack.max(release) * 0.001);
    }
    /// 落ち着いたときに、大きさ `level`（dB）の音を何 dB 下げるか。画面に曲線を描くときにも使う
    #[inline]
    pub fn curve(&self, level: f32) -> f32 {
        let over = level - self.threshold;
        let half = 0.5 * self.knee;
        self.slope * if over <= -half { 0.0 } else if over < half { (over + half) * (over + half) / (2.0 * self.knee) } else { over }
    }
    /// 1 サンプル進める。`key` は、鍵にする音の大きさ。音に掛ける倍率が返る
    #[inline]
    pub fn next(&mut self, key: f32) -> f32 {
        let goal = if key > self.floor { f64::from(self.curve(key.ln() * DB)) } else { 0.0 };
        self.drop += (goal - self.drop) * if goal > self.drop { self.up } else { self.down };
        if self.drop < 1e-5 { 1.0 } else { (self.drop as f32 * (-1.0 / DB)).exp() }
    }
    /// 今、何 dB 下げているか。針を描くときに使う
    pub fn reduction(&self) -> f32 {
        self.drop as f32
    }
}
impl Part for Compressor {
    fn reset(&mut self) {
        self.drop = 0.0;
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        // 60 dB 下げた所から、0.000 01 dB まで戻る
        16.0 * self.fall + 0.001
    }
}

/// 小さい音を消す。開く大きさより、閉じる大きさを低くできるので、境目でばたつかない
#[derive(Clone, Debug)]
pub struct Gate {
    rate: f64,
    open_at: f32,
    close_at: f32,
    shut: f64, // 閉じたときの倍率
    hold: u32,
    up: f64,
    down: f64,
    long: f64,
    left: u32,
    open: bool,
    now: f64,
    fresh: bool, // まだ音を通していない
}
impl Default for Gate {
    fn default() -> Self {
        let mut gate = Gate { rate: FIRST_RATE, open_at: 0.0, close_at: 0.0, shut: 0.0, hold: 0, up: 1.0, down: 1.0, long: 0.0, left: 0, open: false, now: 0.0, fresh: true };
        gate.set(-50.0, 6.0, -80.0);
        gate.speed(0.5, 50.0, 100.0);
        gate.reset();
        gate
    }
}
impl Gate {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
    }
    /// `threshold`（dB）を超えたら開き、それより `margin`（dB）下がったら閉じる。閉じたときは `floor`（dB）まで下げる
    pub fn set(&mut self, threshold: f32, margin: f32, floor: f32) {
        let threshold = within(threshold, -120.0, 60.0) as f32;
        self.open_at = gain(threshold);
        self.close_at = gain(threshold - within(margin, 0.0, 60.0) as f32);
        self.shut = gain(within(floor, -120.0, 0.0) as f32).into();
        if self.fresh {
            self.now = self.shut; // 閉じた所から始める
        }
    }
    /// 開く速さ、小さくなってから待つ長さ、閉じる速さ（ミリ秒）
    pub fn speed(&mut self, attack: f32, hold: f32, release: f32) {
        let [attack, hold, release] = [attack, hold, release].map(|ms| within(ms, 0.0, 60_000.0));
        (self.up, self.down) = (pull(attack, self.rate), pull(release, self.rate));
        self.hold = (hold * 0.001 * self.rate) as u32;
        self.long = (hold + MEMORY * attack.max(release)) * 0.001;
    }
    /// 1 サンプル進める。`key` は、鍵にする音の大きさ。音に掛ける倍率が返る
    #[inline]
    pub fn next(&mut self, key: f32) -> f32 {
        if key >= if self.open { self.close_at } else { self.open_at } {
            (self.open, self.left) = (true, self.hold);
        } else if self.left > 0 {
            self.left -= 1;
        } else {
            self.open = false;
        }
        self.fresh = false;
        let goal = if self.open { 1.0 } else { self.shut };
        self.now += (goal - self.now) * if goal > self.now { self.up } else { self.down };
        self.now as f32
    }
    /// 開いているか
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// 今、何 dB 下げているか
    pub fn reduction(&self) -> f32 {
        -(self.now.max(1e-6) as f32).ln() * DB
    }
}
impl Part for Gate {
    fn reset(&mut self) {
        (self.left, self.open, self.now, self.fresh) = (0, false, self.shut, true);
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        self.long + 0.001
    }
}

/// 音の頭と、伸びている所を、別々に上げ下げする
#[derive(Clone, Debug)]
pub struct Transient {
    fast: Follower,
    slow: Follower,
    head: f32,
    body: f32,
}
impl Default for Transient {
    fn default() -> Self {
        let mut part = Transient { fast: Follower::default(), slow: Follower::default(), head: 0.0, body: 0.0 };
        part.speed();
        part
    }
}
impl Transient {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.fast.prepare(s);
        self.slow.prepare(s);
        self.speed();
    }
    fn speed(&mut self) {
        self.fast.set(0.5, 60.0);
        self.slow.set(20.0, 60.0);
    }
    /// 音の頭を `attack`（dB）、伸びている所を `sustain`（dB）まで動かす
    pub fn set(&mut self, attack: f32, sustain: f32) {
        [self.head, self.body] = [attack, sustain].map(|db| within(db, -48.0, 48.0) as f32);
    }
    /// 1 サンプル進める。`key` は、鍵にする音の大きさ。音に掛ける倍率が返る
    #[inline]
    pub fn next(&mut self, key: f32) -> f32 {
        let (fast, slow) = (self.fast.next(0, key), self.slow.next(0, key));
        // 速いほうが大きい間が、音の頭
        let head = if fast > slow { 1.0 - slow / fast } else { 0.0 };
        let body = if fast > 1e-5 { 1.0 - head } else { 0.0 };
        gain(self.head * head + self.body * body * body)
    }
}
impl Part for Transient {
    fn reset(&mut self) {
        self.fast.reset();
        self.slow.reset();
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        self.fast.memory() + self.slow.memory()
    }
}

/// 値を、少しずつ近づける。つまみは、もうなめらかなので要らない。計算で出した値が跳ぶときに使う
#[derive(Clone, Debug)]
pub struct Smooth {
    rate: f64,
    pull: f64,
    fall: f64,
    now: f64,
    goal: f64,
    fresh: bool,
}
impl Default for Smooth {
    fn default() -> Self {
        let mut smooth = Smooth { rate: FIRST_RATE, pull: 1.0, fall: 0.0, now: 0.0, goal: 0.0, fresh: true };
        smooth.set(10.0);
        smooth
    }
}
impl Smooth {
    /// 音を始める前に呼ぶ
    pub fn prepare(&mut self, s: &Setup) {
        self.rate = s.rate;
        self.set((self.fall * 1000.0) as f32);
    }
    /// 近づく速さ（ミリ秒）
    pub fn set(&mut self, milliseconds: f32) {
        let ms = within(milliseconds, 0.0, 60_000.0);
        (self.pull, self.fall) = (pull(ms, self.rate), ms * 0.001);
    }
    /// 行き先を決める。`reset()` のあとの初めの 1 回は、すぐそこへ着く
    pub fn to(&mut self, goal: f32) {
        let goal = f64::from(goal);
        self.goal = goal;
        if self.fresh {
            (self.now, self.fresh) = (goal, false);
        }
    }
    /// 1 サンプル進めて、今の値を返す
    #[inline]
    #[expect(clippy::should_implement_trait, reason = "ほかの部品と同じ呼び方にそろえる。終わりはない")]
    pub fn next(&mut self) -> f32 {
        self.now += (self.goal - self.now) * self.pull;
        self.now as f32
    }
}
impl Part for Smooth {
    fn reset(&mut self) {
        (self.now, self.goal, self.fresh) = (0.0, 0.0, true);
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        MEMORY * self.fall
    }
}

/// 決めた大きさを、1 サンプルも超えさせない。先に音を見て、超える前からなめらかに下げる
#[derive(Default)]
pub struct Limiter {
    rate: f64,
    ceiling: f32,
    down: f64,
    fall: f64,
    ahead: usize, // 先に見るサンプル数。遅延と同じ
    line: Buffer<[f32; MAX_CHANNELS]>,
    lows: Buffer<[u64; 2]>, // 見ている範囲の、低いほうから順の候補（時刻、倍率）
    first: usize,
    count: usize,
    box_line: Buffer<u32>,
    sum: u64,
    at: u64,
    eased: f64,
    now: f32,
}
const ONE: f64 = (1_u32 << 30) as f64;
impl Limiter {
    /// 音を始める前に呼ぶ。`look_ahead`（ミリ秒）だけ先を見る。その分が遅延になる。録音スイッチが入っているときは 0 にする
    pub fn prepare(&mut self, s: &Setup, look_ahead: f32) {
        let ahead = if s.live { 0.0 } else { within(look_ahead, 0.0, 100.0) };
        self.rate = s.rate;
        self.ahead = (ahead * 0.001 * s.rate).round() as usize;
        self.line = s.buffer(self.ahead + 1);
        self.lows = s.buffer(self.ahead + 1);
        self.box_line = s.buffer(self.ahead + 1);
        self.set(-0.3, 100.0);
        self.reset();
    }
    /// 超えさせない大きさ（dB）と、戻る速さ（ミリ秒）
    pub fn set(&mut self, ceiling: f32, release: f32) {
        self.ceiling = gain(within(ceiling, -60.0, 24.0) as f32);
        let release = within(release, 0.1, 60_000.0);
        (self.down, self.fall) = (pull(release, self.rate), release * 0.001);
    }
    /// 1 サンプル進める。左右に同じ倍率をかける。返るのは `latency()` 前の音
    #[inline]
    pub fn next(&mut self, x: [f32; MAX_CHANNELS]) -> [f32; MAX_CHANNELS] {
        let long = self.ahead + 1;
        if self.line.len() != long {
            return x; // prepare() の前
        }
        let peak = x[0].abs().max(x[1].abs());
        let need = if peak > self.ceiling { f64::from(self.ceiling) / f64::from(peak) } else { 1.0 };
        // 見ている範囲で、いちばん低い倍率
        let (now, need) = (self.at, (need * ONE) as u64);
        while self.count > 0 && self.lows[(self.first + self.count - 1) % long][1] >= need {
            self.count -= 1;
        }
        if self.count > 0 && now - self.lows[self.first][0] >= long as u64 {
            (self.first, self.count) = ((self.first + 1) % long, self.count - 1);
        }
        self.lows[(self.first + self.count) % long] = [now, need];
        self.count += 1;
        let low = f64::from(self.lows[self.first][1] as u32);
        // 下がるのはすぐ、戻るのはゆっくり。そのあと、同じ長さの平均で角を取る。平均の中身は、どれも超えない倍率
        self.eased = if low < self.eased { low } else { self.eased + (low - self.eased) * self.down };
        let place = (now % long as u64) as usize;
        let eased = self.eased as u32;
        self.sum = self.sum + u64::from(eased) - u64::from(self.box_line[place]);
        self.box_line[place] = eased;
        self.now = (self.sum as f64 / (long as f64 * ONE)) as f32;
        self.line[place] = x;
        self.at = now + 1;
        let old = self.line[(place + 1) % long];
        old.map(|x| (x * self.now).clamp(-self.ceiling, self.ceiling)) // 掛け算の丸めの分だけ
    }
    /// 今、何 dB 下げているか
    pub fn reduction(&self) -> f32 {
        -self.now.max(1e-6).ln() * DB
    }
}
impl Part for Limiter {
    fn reset(&mut self) {
        self.line.fill([0.0; MAX_CHANNELS]);
        self.box_line.fill(ONE as u32);
        (self.first, self.count, self.at, self.eased, self.now) = (0, 0, 0, ONE, 1.0);
        self.sum = self.box_line.len() as u64 * ONE as u64;
    }
    fn latency(&self) -> usize {
        self.ahead
    }
    fn tail(&self) -> f64 {
        0.0
    }
    fn memory(&self) -> f64 {
        MEMORY * self.fall + 2.0 * self.ahead as f64 / self.rate.max(1.0) + 0.001
    }
}
