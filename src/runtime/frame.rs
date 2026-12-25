//! 共通の枠（docs/spec.md 8 章）：製品の処理 → Auto gain → Mix → Output → Delta → Bypass

use crate::effect::{GRID, MAX_CHANNELS};
use crate::glue::ParamInfo;
use crate::params::{Choice, Level, Range, Steps};
use crate::runtime::board::{Board, Socket};
use crate::runtime::knobs::{Inbox, Knobs};
use std::f64::consts::PI;

const AUTO_LIMIT_DB: f64 = 18.0;
const AUTO_SECONDS: f64 = 2.0;
const AUTO_GATE_LUFS: f64 = -60.0;
const BLOCK_SECONDS: f64 = 0.1;
const BYPASS_SECONDS: f64 = 0.01;

/// 0〜1 を、決まった時間で直線に動く。値は格子の頭で決まる
#[derive(Default)]
struct Fade {
    speed: f64,
    start: f32,
    end: f32,
    step: f32,
}

impl Fade {
    fn new(rate: f64, seconds: f64) -> Self {
        Fade { speed: GRID as f64 / (rate * seconds), ..Fade::default() }
    }
    fn hold(&mut self, value: f32) {
        (self.start, self.end, self.step) = (value, value, 0.0);
    }
    fn jump(&mut self, on: bool) {
        self.hold(if on { 1.0 } else { 0.0 });
    }
    fn grid(&mut self, on: bool) {
        self.start = self.end;
        let start = f64::from(self.start);
        self.end = if on { (start + self.speed).min(1.0) } else { (start - self.speed).max(0.0) } as f32;
        self.step = (self.end - self.start) / GRID as f32;
    }
    fn at(&self, k: usize) -> f32 {
        self.start + self.step * k as f32
    }
    fn is(&self, value: f32) -> bool {
        self.start == value && self.step == 0.0
    }
    fn is_still(&self) -> bool {
        self.step == 0.0
    }
}

// ---- 音の大きさ -------------------------------------------------------------

const BLOCKS: usize = 30;

#[derive(Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

/// 音の大きさ（ITU-R BS.1770 の重み付け、直近 3 秒）
#[derive(Default)]
pub(crate) struct Loudness {
    shelf: Biquad,
    highpass: Biquad,
    z: [[f64; 4]; MAX_CHANNELS],
    sums: [f64; MAX_CHANNELS], // チャンネルごとに、1 サンプルずつ足す。まとめて足すと、ブロックの長さで丸めが変わる
    count: usize,
    blocks: [f64; BLOCKS],
    at: usize,
    filled: usize,
}

impl Loudness {
    pub(crate) fn new(rate: f64) -> Self {
        // 頭の形の影響（高い音を持ち上げる）
        let shelf = {
            let (k, q) = ((PI * (1_681.974_450_955_533 / rate).min(0.45)).tan(), 0.707_175_236_955_419_6);
            let vh = 10_f64.powf(3.999_843_853_973_347 / 20.0);
            let vb = vh.powf(0.499_666_774_154_541_6);
            let a0 = 1.0 + k / q + k * k;
            Biquad {
                b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
                a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
            }
        };
        // 低い音を落とす
        let highpass = {
            let (k, q) = ((PI * 38.135_470_876_024_44 / rate).tan(), 0.500_327_037_323_877_3);
            let a0 = 1.0 + k / q + k * k;
            Biquad { b: [1.0, -2.0, 1.0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0] }
        };
        Loudness { shelf, highpass, ..Loudness::default() }
    }

    pub(crate) fn reset(&mut self) {
        self.z = Default::default();
        self.blocks = [0.0; BLOCKS];
        (self.sums, self.count, self.at, self.filled) = ([0.0; MAX_CHANNELS], 0, 0, 0);
    }

    pub(crate) fn add(&mut self, x: &[&[f32]]) {
        let (s, h) = (&self.shelf, &self.highpass);
        for ((x, z), sum) in x.iter().zip(&mut self.z).zip(&mut self.sums) {
            for &v in *x {
                let v = f64::from(v);
                let a = s.b[0] * v + z[0];
                z[0] = s.b[1] * v - s.a[0] * a + z[1];
                z[1] = s.b[2] * v - s.a[1] * a;
                let b = h.b[0] * a + z[2];
                z[2] = h.b[1] * a - h.a[0] * b + z[3];
                z[3] = h.b[2] * a - h.a[1] * b;
                *sum += b * b;
            }
        }
        self.count += x[0].len();
    }

    /// 無音だった
    fn skip(&mut self, frames: usize) {
        self.count += frames;
    }

    /// 100 ms ごと
    pub(crate) fn close_block(&mut self) {
        self.blocks[self.at] = if self.count > 0 { self.sums.iter().sum::<f64>() / self.count as f64 } else { 0.0 };
        self.at = (self.at + 1) % BLOCKS;
        self.filled = (self.filled + 1).min(BLOCKS);
        (self.sums, self.count) = ([0.0; MAX_CHANNELS], 0);
    }

    /// 直近 3 秒。音がなければ -200
    pub(crate) fn lufs(&self) -> f64 {
        let mean = self.blocks[..self.filled].iter().sum::<f64>() / self.filled.max(1) as f64;
        if mean > 1e-20 { -0.691 + 10.0 * mean.log10() } else { -200.0 }
    }
}

// ---- 枠 ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Switch {
    Off,
    On,
}

impl Steps for Switch {
    fn from_index(index: usize) -> Self {
        if index == 0 { Switch::Off } else { Switch::On }
    }
    fn index(self) -> usize {
        self as usize
    }
}

pub(crate) struct FrameParams {
    bypass: Choice<Switch>,
    mix: Range,
    output: Level,
    autogain: Choice<Switch>,
    delta: Choice<Switch>,
}

/// 枠のつまみの id。FrameParams と同じ順
const IDS: [&str; 5] = ["volund.bypass", "volund.mix", "volund.output", "volund.autogain", "volund.delta"];

pub(crate) struct Frame {
    pub inbox: Inbox,
    pub knobs: Knobs,
    board: Board<FrameParams>,
    sockets: Vec<Socket>,
    has: [bool; 5], // 製品が持っている枠のつまみ

    resting: bool,
    plain: bool,
    busy: bool,
    latency: usize,
    warm: usize, // Bypass が切れてから、遅延のある製品の中身がそろうまでの、格子の数
    ring: [Vec<f32>; MAX_CHANNELS],
    ring_at: usize,
    delayed: [[f32; GRID]; MAX_CHANNELS],
    bypass_fade: Fade,
    delta_fade: Fade,

    dry_loud: Loudness,
    wet_loud: Loudness,
    block_grids: usize,
    grids_left: usize,
    auto_db: f64,
    auto: [f32; 2], // この格子の頭と終わりのゲイン
    auto_step: f32,
}

impl Frame {
    pub(crate) fn new() -> Self {
        let params = FrameParams { bypass: Choice::new(0), mix: Range::new(1), output: Level::new(2), autogain: Choice::new(3), delta: Choice::new(4) };
        let (board, sockets) = Board::new(params, |p, visit| {
            visit(p.bypass.seat());
            visit(p.mix.seat());
            visit(p.output.seat());
            visit(p.autogain.seat());
            visit(p.delta.seat());
        });
        Frame {
            inbox: Inbox::default(), knobs: Knobs::default(), board, sockets, has: [false; 5],
            resting: false, plain: true, busy: true, latency: 0, warm: 0, ring: Default::default(), ring_at: 0, delayed: [[0.0; GRID]; MAX_CHANNELS],
            bypass_fade: Fade::default(), delta_fade: Fade::default(),
            dry_loud: Loudness::default(), wet_loud: Loudness::default(), block_grids: 150, grids_left: 150, auto_db: 0.0, auto: [1.0; 2], auto_step: 0.0,
        }
    }

    /// 枠のつまみを足す。何番目になったかを返す
    pub(crate) fn add(&mut self, info: &'static ParamInfo) -> usize {
        let i = IDS.iter().position(|id| *id == info.id).unwrap_or_else(|| panic!("共通の枠にないつまみ：{}", info.id));
        self.has[i] = true;
        self.inbox.add(info);
        // SAFETY: board は self が持ち、board.get() の参照を持ったまま knobs を動かすメソッドはない
        unsafe { self.knobs.add(info, self.sockets[i]) };
        self.knobs.len() - 1
    }

    fn has_auto(&self) -> bool {
        self.has[3]
    }
    fn auto_on(&self) -> bool {
        self.has_auto() && self.board.get().autogain == Switch::On
    }
    fn delta_on(&self) -> bool {
        self.has[4] && self.board.get().delta == Switch::On
    }
    pub(crate) fn bypassed(&self) -> bool {
        self.board.get().bypass == Switch::On
    }

    pub(crate) fn prepare(&mut self, rate: f64, channels: usize, latency: usize) {
        self.latency = latency;
        for (c, ring) in self.ring.iter_mut().enumerate() {
            *ring = vec![0.0; if c < channels { latency } else { 0 }];
        }
        self.bypass_fade = Fade::new(rate, BYPASS_SECONDS);
        self.delta_fade = Fade::new(rate, BYPASS_SECONDS);
        self.block_grids = ((rate * BLOCK_SECONDS / GRID as f64).round() as usize).max(1);
        self.dry_loud = Loudness::new(rate);
        self.wet_loud = Loudness::new(rate);
        self.reset();
    }

    pub(crate) fn reset(&mut self) {
        for ring in &mut self.ring {
            ring.fill(0.0);
        }
        self.ring_at = 0;
        self.settle();
        self.dry_loud.reset();
        self.wet_loud.reset();
        self.grids_left = self.block_grids;
        (self.auto_db, self.auto, self.auto_step) = (0.0, [1.0; 2], 0.0);
    }

    /// 切り替えの途中なら、すぐ終わらせる
    fn settle(&mut self) {
        let (bypass, delta) = (self.bypassed(), self.delta_on());
        self.warm = 0;
        self.busy = true;
        self.bypass_fade.jump(bypass);
        self.delta_fade.jump(delta);
        self.resting = bypass;
    }

    /// つまみが動いていなくても、次の格子の頭で grid() が要る
    #[inline]
    pub(crate) fn is_busy(&self) -> bool {
        self.busy
    }
    /// apply() しても何も変わらない
    #[inline]
    pub(crate) fn is_idle(&self) -> bool {
        self.plain && !self.has_auto()
    }
    /// つまみが止まっていて、枠では何もしない。遅延もない
    #[inline]
    pub(crate) fn is_calm(&self) -> bool {
        self.is_idle() && !self.busy && !self.resting && self.latency == 0 && self.knobs.is_calm(&self.inbox)
    }
    /// 完全に素通し。製品の処理を休んでよい
    #[inline]
    pub(crate) fn is_resting(&self) -> bool {
        self.resting
    }
    /// Bypass が切れた
    pub(crate) fn woke(&mut self) {
        self.sleep(); // 切れる前の音は、もう関係ない
        self.warm = self.latency.div_ceil(GRID);
        self.busy = true;
    }
    /// 計算を休み始める。大きさを測るフィルターも空にする。
    /// 途中の値のまま止めると、音が戻る所の区切り方で、測った大きさが変わる
    pub(crate) fn sleep(&mut self) {
        self.dry_loud.z = Default::default();
        self.wet_loud.z = Default::default();
    }
    /// 計算を休み、無音を出した
    #[inline]
    pub(crate) fn rest(&mut self, frames: usize) {
        if self.has_auto() && !self.resting {
            // Bypass の間は、休んでいなくても測らない。休んでいるときだけ数えると、音が戻る所の区切り方で変わる
            self.dry_loud.skip(frames);
            self.wet_loud.skip(frames);
        }
    }
    /// 何秒前までの音が、今の音に影響するか
    pub(crate) fn memory(&self) -> f64 {
        if self.auto_on() { 3.2 } else { 0.0 }
    }

    /// 格子の頭。つまみを進めたあとに呼ぶ
    pub(crate) fn grid(&mut self) {
        let bypass = self.bypassed();
        if !bypass && self.warm > 0 {
            self.warm -= 1; // 遅延のある製品は、中身がそろうまで原音を出しておく
            self.bypass_fade.hold(1.0);
        } else {
            self.bypass_fade.grid(bypass);
        }
        self.resting = bypass && self.bypass_fade.is(1.0);

        if self.has_auto() {
            self.grids_left -= 1;
            if self.grids_left == 0 {
                self.grids_left = self.block_grids;
                self.update_auto_gain();
            }
            let goal = if self.auto_on() { 10_f64.powf(self.auto_db / 20.0) as f32 } else { 1.0 };
            let [_, now] = self.auto;
            let next = now + (goal - now) * 0.05;
            let next = if (goal - next).abs() < 1e-6 { goal } else { next };
            self.auto = [now, next];
            self.auto_step = (next - now) / GRID as f32;
        }
        if self.has[4] {
            self.delta_fade.grid(self.delta_on());
        }

        let p = self.board.get();
        let [_, has_mix, has_output, has_auto, has_delta] = self.has;
        self.plain = self.bypass_fade.is(0.0)
            && (!has_auto || (self.auto[0] == 1.0 && self.auto_step == 0.0))
            && (!has_delta || self.delta_fade.is(0.0))
            && (!has_mix || (p.mix.flat() && p.mix.now() == 100.0))
            && (!has_output || (p.output.flat() && p.output.now() == 0.0));
        self.busy = has_auto || self.warm > 0 || !self.bypass_fade.is_still() || (has_delta && !self.delta_fade.is_still());
    }

    fn update_auto_gain(&mut self) {
        self.dry_loud.close_block();
        self.wet_loud.close_block();
        let (dry, wet) = (self.dry_loud.lufs(), self.wet_loud.lufs());
        if dry <= AUTO_GATE_LUFS || wet <= -199.0 {
            return;
        }
        let goal = (dry - wet).clamp(-AUTO_LIMIT_DB, AUTO_LIMIT_DB);
        self.auto_db += (goal - self.auto_db) * (1.0 - (-BLOCK_SECONDS / AUTO_SECONDS).exp());
    }

    /// 製品に遅延があるので、原音も遅らせて使う
    #[inline]
    pub(crate) fn is_late(&self) -> bool {
        self.latency > 0
    }
    /// delay() で遅らせた音
    #[inline]
    pub(crate) fn delayed(&self, channel: usize, frames: usize) -> &[f32] {
        &self.delayed[channel][..frames]
    }

    /// 原音を、製品の遅延と同じだけ遅らせる
    pub(crate) fn delay(&mut self, input: &[&[f32]]) {
        let mut end = self.ring_at;
        for ((x, ring), out) in input.iter().zip(&mut self.ring).zip(&mut self.delayed) {
            let mut at = self.ring_at;
            for (x, out) in x.iter().zip(out) {
                *out = std::mem::replace(&mut ring[at], *x);
                at = if at + 1 == ring.len() { 0 } else { at + 1 };
            }
            end = at;
        }
        self.ring_at = end;
    }

    /// 製品の音 `wet` に、枠の処理をかける。`dry` は原音で、`None` なら delay() で遅らせたもの。`k` は、格子の何番目から始まるか
    pub(crate) fn apply(&mut self, wet: &mut [&mut [f32]], dry: Option<&[&[f32]]>, k: usize) {
        let frames = wet[0].len();
        self.knobs.offset(k);
        let Frame { board, delayed, dry_loud, wet_loud, bypass_fade, delta_fade, auto, auto_step, .. } = self;
        let mut late: [&[f32]; MAX_CHANNELS] = [&[]; MAX_CHANNELS];
        let dry = dry.unwrap_or_else(|| {
            for (late, x) in late.iter_mut().zip(&*delayed) {
                *late = &x[..frames];
            }
            &late[..wet.len()]
        });
        let [_, has_mix, has_output, has_auto, has_delta] = self.has;
        if has_auto {
            dry_loud.add(dry);
            let now: [&[f32]; MAX_CHANNELS] = std::array::from_fn(|c| wet.get(c).map_or(&[][..], |x| &**x));
            wet_loud.add(&now[..wet.len()]);
        }
        if self.plain {
            return;
        }

        let p = board.get();
        let mut keep = [1.0_f32; GRID];
        let mut level = [1.0_f32; GRID];
        let mut delta = [0.0_f32; GRID];
        let mut fade = [0.0_f32; GRID];
        for i in 0..frames.min(GRID) {
            if has_output {
                level[i] = p.output.gain(i);
            }
            if has_mix {
                keep[i] = p.mix.at(i) * 0.01;
            }
            if has_delta {
                delta[i] = delta_fade.at(k + i);
            }
            fade[i] = bypass_fade.at(k + i);
        }
        for (w, d) in wet.iter_mut().zip(dry) {
            let n = frames.min(GRID);
            let (w, d) = (&mut w[..n], &d[..n]);
            for i in 0..n {
                let automatic = auto[0] + *auto_step * (k + i) as f32;
                let full = w[i] * automatic;
                let mixed = if keep[i] >= 1.0 { full } else { d[i] + keep[i] * (full - d[i]) };
                let y = mixed * level[i] - delta[i] * d[i]; // Delta は「変わった分だけ」
                w[i] = if fade[i] <= 0.0 { y } else if fade[i] >= 1.0 { d[i] } else { y + fade[i] * (d[i] - y) };
            }
        }
    }
}
