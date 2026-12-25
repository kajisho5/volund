//! 単体テスト。ここにあるのは道具：小さな製品と、それを CLAP の口から動かす小さなホスト
#![allow(clippy::needless_range_loop)] // 音の計算は、チャンネルと位置の番号で書いたほうが読みやすい

mod alloc;
mod au;
mod cost;
mod dsp;
mod frame;
mod gauge;
pub(crate) use gauge::play;
mod grid;
mod hand;
mod host;
mod knobs;
mod math;
mod figure;
mod order;
mod plate;
mod button;
mod notes;
mod press;
mod realtime;
mod replay;
mod reset;
mod rest;
mod screen;
mod song;
mod state;
mod taste;
mod values;
mod kit;
mod view;
mod vst3;
mod wire;
mod words;
pub(crate) mod window;

use crate::effect::{Block, Context, Effect, Setup, Transport};
use crate::formats::clap::{abi, factory_of};
use crate::glue::{Curve, Knobs, ParamInfo, PluginInfo, Seat};
use crate::memory::Buffer;
use crate::params::{Choice, Level, Range, Steps};
use crate::runtime::instance::Product;
use alloc::NoMemory;
use std::cell::Cell;
use std::ffi::{CStr, c_char, c_void};
use std::ops::RangeBounds;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};

// ---- 製品 -------------------------------------------------------------------

// つまみの番号。1〜5 は共通の枠、6 からが製品のもの
const BYPASS: u32 = 1;
const MIX: u32 = 2;
const OUTPUT: u32 = 3;
const AUTO: u32 = 4;
const DELTA: u32 = 5;
const GAIN: u32 = 6;
const LEVEL: u32 = 7;
const MODE: u32 = 8;
const SIZE: u32 = 9;

macro_rules! steps {
    ($kind:ident { $($step:ident),* }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum $kind { $($step),* }
        impl Steps for $kind {
            fn from_index(index: usize) -> Self {
                [$($kind::$step),*][index]
            }
            fn index(self) -> usize {
                self as usize
            }
        }
    };
}
steps!(Mode { A, B, C });
steps!(Size { Small, Large });

struct Params {
    gain: Level,        // -60〜+12 dB。20 ms でつなぐ
    level: Range,       // 0〜1。つながず、すぐ変わる
    mode: Choice<Mode>, // A・B・C
    size: Choice<Size>, // Small・Large。変えると作り直し
}

impl Knobs for Params {
    const INFO: &'static PluginInfo = &INFO;
    fn new() -> Self {
        Params { gain: Level::new(0), level: Range::new(1), mode: Choice::new(2), size: Choice::new(3) }
    }
    fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>)) {
        visit(self.gain.seat());
        visit(self.level.seat());
        visit(self.mode.seat());
        visit(self.size.seat());
    }
}

const fn knob(n: u32, id: &'static str, name: &'static str, min: f64, max: f64, default: f64) -> ParamInfo {
    ParamInfo {
        n, id, name, help: "", unit: "", min, max, default, k: 1.0, smooth_ms: 0.0, curve: Curve::Lin, automate: true, restart: false,
        min_label: None, max_label: None, steps: &[], slot: None, look: None,
    }
}
const fn stepped(n: u32, id: &'static str, name: &'static str, steps: &'static [&'static str]) -> ParamInfo {
    ParamInfo { curve: Curve::Step, steps, ..knob(n, id, name, 0.0, steps.len() as f64 - 1.0, 0.0) }
}
const OFF_ON: &[&str] = &["Off", "On"];
const fn params() -> [ParamInfo; 9] {
    [
        stepped(BYPASS, "volund.bypass", "Bypass", OFF_ON),
        ParamInfo { unit: "%", smooth_ms: 20.0, ..knob(MIX, "volund.mix", "Mix", 0.0, 100.0, 100.0) },
        ParamInfo { unit: "dB", smooth_ms: 20.0, ..knob(OUTPUT, "volund.output", "Output", -24.0, 24.0, 0.0) },
        stepped(AUTO, "volund.autogain", "Auto Gain", OFF_ON),
        stepped(DELTA, "volund.delta", "Delta", OFF_ON),
        ParamInfo { unit: "dB", smooth_ms: 20.0, slot: Some(0), ..knob(GAIN, "gain", "Gain", -60.0, 12.0, 0.0) },
        ParamInfo { slot: Some(1), ..knob(LEVEL, "level", "Level", 0.0, 1.0, 0.0) },
        ParamInfo { slot: Some(2), ..stepped(MODE, "mode", "Mode", &["A", "B", "C"]) },
        ParamInfo { slot: Some(3), restart: true, ..stepped(SIZE, "size", "Size", &["Small", "Large"]) },
    ]
}

static INFO: PluginInfo = info(false);
static SIDE_INFO: PluginInfo = info(true); // サイドチェーンつき

const fn info(sidechain: bool) -> PluginInfo {
    PluginInfo {
        id: c"com.example.unit", name: c"Unit", version: c"1.2.3", summary: c"テスト用", vendor: c"Example Audio", url: c"https://example.com",
        features: &[c"audio-effect", c"stereo", c"mono"], vst3_features: "Fx", au_type: c"aufx", au_subtype: c"Unit", au_maker: c"Exmp",
        vst3_id: [0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc, 0xfe, 1, 2, 3, 4, 5, 6, 7, 8],
        params: &const { params() },
        readouts: &[], actions: &[], pages: &[], auto_pages: false, mono: true, stereo: true, sidechain, notes: false, instrument: false, live_bypass: false, replay: false,
    }
}

/// 入力にゲインをかける。B は上下を逆に、C は半分にする
#[derive(Default)]
struct Gain;
impl Effect for Gain {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        let s = [1.0, -1.0, 0.5][p.mode.now().index()];
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] * p.gain.gain(i) * s;
            }
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// 遅れて出る製品。Small は 100、Large は 1000 サンプル
#[derive(Default)]
struct Late {
    line: [Buffer<f32>; 2],
    at: usize,
}
impl Effect for Late {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.line = [0; 2].map(|_| s.buffer(self.latency(p)));
    }
    fn reset(&mut self) {
        self.line.iter_mut().for_each(|line| line.fill(0.0));
        self.at = 0;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                y[i] = self.line[c][self.at] * p.gain.gain(i);
                self.line[c][self.at] = x[i];
            }
            self.at = (self.at + 1) % self.line[0].len();
        }
    }
    fn latency(&self, p: &Params) -> usize {
        if p.size == Size::Small { 100 } else { 1000 }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// 48 サンプルごとに半分になって繰り返す残響。明るさは control() で決める
#[derive(Default)]
struct Echo {
    line: [Buffer<f32>; 2],
    dull: [f32; 2],
    bright: f32,
    at: usize,
    rate: f64,
}
impl Echo {
    const EVERY: usize = 48;
}
impl Effect for Echo {
    type Params = Params;
    fn prepare(&mut self, _: &Params, s: &Setup) {
        self.line = [0; 2].map(|_| s.buffer(Self::EVERY));
        self.rate = s.rate;
    }
    fn reset(&mut self) {
        self.line.iter_mut().for_each(|line| line.fill(0.0));
        self.dull = [0.0; 2];
        self.at = 0;
    }
    fn control(&mut self, p: &Params, _: &Context) {
        self.bright = 0.5 + 0.5 * p.level.now();
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                let old = &mut self.line[c][self.at];
                self.dull[c] += self.bright * (*old - self.dull[c]);
                *old = x[i] + 0.5 * self.dull[c];
                y[i] = *old * p.gain.gain(i);
            }
            self.at = (self.at + 1) % Self::EVERY;
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        16.0 * Self::EVERY as f64 / self.rate // 1 回で 6 dB。16 回で 96 dB
    }
}

/// 入力がなくても鳴り続ける
#[derive(Default)]
struct Hum {
    at: usize,
}
impl Effect for Hum {
    type Params = Params;
    fn reset(&mut self) {
        self.at = 0;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            for c in 0..b.channels() {
                let (x, y) = b.io(c);
                y[i] = x[i] + 0.001 * (self.at + 1) as f32;
            }
            self.at = (self.at + 1) % 100;
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// つまみの値をそのまま音にする。左が gain（dB）、右が level
#[derive(Default)]
struct Scope;
impl Effect for Scope {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.output(0)[i] = p.gain.at(i);
            b.output(1)[i] = p.level.at(i);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// 段階のつまみを音にする。左が mode、右が「変わったか」
#[derive(Default)]
struct Digits;
impl Effect for Digits {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        b.output(0).fill(p.mode.now().index() as f32);
        b.output(1).fill(p.mode.changed().into());
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// サイドチェーンの音を足す。曲の速さと位置も覚えておく
#[derive(Default)]
struct Key;
thread_local! {
    static CONNECTED: Cell<bool> = const { Cell::new(false) };
    static HEARD: Cell<Option<Transport>> = const { Cell::new(None) };
}
impl Effect for Key {
    type Params = Params;
    fn control(&mut self, _: &Params, cx: &Context) {
        HEARD.set(Some(*cx.transport()));
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        CONNECTED.set(b.side(0).is_some());
        for c in 0..b.channels() {
            let side = b.side(c);
            let (x, y) = b.io(c);
            for i in 0..x.len() {
                y[i] = x[i] + side.map_or(0.0, |side| side[i]);
            }
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

// ---- 音 ---------------------------------------------------------------------

/// 種から決まる乱数。どの環境でも同じ並びになる
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let x = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 32) as f64 / 4_294_967_295.0 // 0〜1
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Audio([Vec<f32>; 2]);
impl Audio {
    fn new(frames: usize) -> Self {
        Audio([vec![0.0; frames], vec![0.0; frames]])
    }
    /// `sample(チャンネル, 位置)`
    fn make(frames: usize, mut sample: impl FnMut(usize, usize) -> f64) -> Self {
        Audio([0, 1].map(|c| (0..frames).map(|i| sample(c, i) as f32).collect()))
    }
    fn noise(frames: usize) -> Self {
        Self::noise_of(frames, 0.5, 1)
    }
    fn noise_of(frames: usize, size: f64, seed: u64) -> Self {
        let mut dice = Dice(seed);
        Self::make(frames, |_, _| (dice.unit() * 2.0 - 1.0) * size)
    }
    fn late(&self, by: usize) -> Self {
        Self::make(self.len(), |c, i| if i < by { 0.0 } else { self.0[c][i - by].into() })
    }
    /// 音、無音、また音
    fn gapped(sound: usize, gap: usize, again: usize) -> Self {
        let mut a = Self::noise(sound + gap + again);
        a.0.iter_mut().for_each(|c| c[sound..sound + gap].fill(0.0));
        a
    }
    /// 音と無音が、でたらめな長さで入れ替わる
    fn bursts(frames: usize, longest_sound: usize, longest_silence: usize, seed: u64) -> Self {
        let (mut dice, mut a, mut at) = (Dice(seed), Self::new(frames), 0);
        while at < frames {
            let sound = 1 + dice.below(longest_sound);
            for i in at..frames.min(at + sound) {
                a.0.iter_mut().for_each(|c| c[i] = (dice.unit() - 0.5) as f32);
            }
            at += sound + dice.below(longest_silence);
        }
        a
    }
    fn len(&self) -> usize {
        self.0[0].len()
    }
    fn is_quiet(&self, range: std::ops::Range<usize>) -> bool {
        self.0.iter().all(|c| c[range.clone()].iter().all(|x| *x == 0.0))
    }
    fn part(&self, range: impl RangeBounds<usize> + Clone) -> Self {
        Audio([0, 1].map(|c| self.0[c][(range.start_bound().cloned(), range.end_bound().cloned())].to_vec()))
    }
    /// 1 ビットでも違う、最初の位置。+0 と -0 は、どちらも無音なので同じとみなす
    fn differs_at(&self, other: &Self) -> Option<usize> {
        assert_eq!(self.len(), other.len());
        (0..self.len()).find(|&i| (0..2).any(|c| self.0[c][i] != other.0[c][i] || self.0[c][i].is_nan()))
    }
    /// いちばん大きな差（dBFS）。NaN は、いちばん大きな差とみなす
    fn worst_db(&self, other: &Self) -> f64 {
        assert_eq!(self.len(), other.len());
        let all = self.0.iter().flatten().zip(other.0.iter().flatten());
        let worst = all.map(|(a, b)| (f64::from(*a) - f64::from(*b)).abs()).fold(0.0, |w, d| if d <= w { w } else { d });
        20.0 * (worst + 1e-30).log10()
    }
    /// 二乗平均
    fn level_db(&self, range: std::ops::Range<usize>) -> f64 {
        let sum: f64 = self.0.iter().flat_map(|c| &c[range.clone()]).map(|x| f64::from(*x) * f64::from(*x)).sum();
        10.0 * (sum / (2 * range.len()) as f64 + 1e-30).log10()
    }
}

// ---- ホスト -----------------------------------------------------------------

/// (音の先頭から数えた位置, つまみ, ホスト値)
type Event = (usize, u32, f64);

/// でたらめな時刻に、でたらめなつまみを動かす
fn moves(frames: usize, every: usize, which: &[u32], seed: u64) -> Vec<Event> {
    let (mut dice, mut events, mut at) = (Dice(seed), Vec::new(), 0);
    loop {
        at += dice.below(2 * every);
        if at >= frames {
            return events;
        }
        let param = which[dice.below(which.len())];
        let steps = INFO.params[param as usize - 1].steps.len();
        events.push((at, param, if steps > 0 { dice.below(steps) as f64 } else { dice.unit() }));
    }
}

/// ホストの側で、プラグインが呼び返すもの
struct Desk {
    host: abi::Host,
    restarts: AtomicUsize,
    callbacks: AtomicUsize,
    log: Mutex<String>,
}
impl Desk {
    unsafe fn of<'a>(host: *const abi::Host) -> &'a Desk {
        // SAFETY: Rig が作ったもの。Rig より長く使われない
        unsafe { &*(*host).data.cast::<Desk>() }
    }
}

/// 1 ブロックの結果
#[derive(Clone, Copy, Debug)]
struct Part {
    at: usize,
    frames: usize,
    resting: bool,
    silent: bool,
}

/// プラグインから届いた知らせ
#[derive(Clone, Copy, Debug, PartialEq)]
struct Told {
    at: usize,
    kind: u16,
    param: u32,
    value: f64,
}

/// メインスレッドから使う部分。音を処理している間も使える。Rig が消えたあとは使わない
#[derive(Clone, Copy)]
struct Front {
    plugin: *const abi::Plugin,
    desk: *mut Desk,
    params: &'static abi::Params,
    state: &'static abi::State,
}
// SAFETY: 音の処理のほかは、どのスレッドから呼んでもよい
unsafe impl Send for Front {}

struct Rig {
    front: Front,
    channels: usize,
    parts: Vec<Part>,
    told: Vec<Told>,
    side: Option<Audio>,
    side_channels: Option<usize>, // なければ、主と同じ数
    room: usize,                  // プラグインからの知らせを、1 ブロックにいくつまで受け取るか
    tempo: f64,                   // 0 なら、曲の速さと位置を渡さない
    tempo_at: usize,              // 0 でなければ、ブロックの頭ではなく、ブロックの中のこの時刻に知らせる
    now: usize,                   // start() からの位置
    failures: usize,              // 処理に失敗したブロックの数
}

impl std::ops::Deref for Rig {
    type Target = Front;
    fn deref(&self) -> &Front {
        &self.front
    }
}

/// ふつうの条件：48 kHz、ステレオ
fn rig<E: Effect>(settings: &[(u32, f64)]) -> Rig {
    Rig::new(Product::of::<E>(), settings, 48000.0, 2)
}
fn product_of<E: Effect>(info: &'static PluginInfo) -> Product {
    Product { info, ..Product::of::<E>() }
}
/// サイドチェーンつき
fn side_rig<E: Effect>(settings: &[(u32, f64)]) -> Rig {
    Rig::new(product_of::<E>(&SIDE_INFO), settings, 48000.0, 2)
}
/// gain の決まりだけを変えた製品の説明
fn other_gain(change: impl Fn(&mut ParamInfo)) -> &'static PluginInfo {
    let params = Box::leak(Box::new(params()));
    change(&mut params[GAIN as usize - 1]);
    Box::leak(Box::new(PluginInfo { params, ..info(false) }))
}

impl Front {
    fn desk(&self) -> &Desk {
        // SAFETY: Rig が消えるまでは生きている
        unsafe { &*self.desk }
    }
    fn find<T>(&self, id: &CStr) -> &'static T {
        find(self.plugin, id)
    }
    /// 音を流していないときに、つまみを動かす
    fn flush(&self, settings: &[(u32, f64)]) {
        let events: Vec<_> = settings.iter().map(|&(param, value)| turn((0, param, value), 0)).collect();
        let list = List { turns: &events, transport: None };
        // SAFETY: どれも、呼び終わるまで生きている
        unsafe { (self.params.flush)(self.plugin, &list.events(), null()) };
    }
    fn on_main_thread(&self) {
        // SAFETY: 同じ
        unsafe { ((*self.plugin).on_main_thread)(self.plugin) };
    }
    fn restarts(&self) -> usize {
        self.desk().restarts.load(Ordering::Relaxed)
    }
    fn callbacks(&self) -> usize {
        self.desk().callbacks.load(Ordering::Relaxed)
    }
    /// ホストの記録に残った文。読むと空に戻る
    fn take_log(&self) -> String {
        std::mem::take(&mut *self.desk().log.lock().unwrap())
    }
    fn value(&self, param: u32) -> f64 {
        let mut x = -1.0;
        // SAFETY: plugin は、Rig が消えるまで生きている
        unsafe { assert!((self.params.value)(self.plugin, param, &mut x)) };
        x
    }
    /// 今の値の全部
    fn settings(&self) -> Vec<(u32, f64)> {
        INFO.params.iter().map(|p| (p.n, self.value(p.n))).collect()
    }
    fn latency(&self) -> u32 {
        // SAFETY: 同じ
        unsafe { (self.find::<abi::Samples>(abi::LATENCY).get)(self.plugin) }
    }
    fn tail(&self) -> u32 {
        // SAFETY: 同じ
        unsafe { (self.find::<abi::Samples>(abi::TAIL).get)(self.plugin) }
    }

    fn save(&self) -> Vec<u8> {
        self.save_by(usize::MAX)
    }
    /// `step` は、1 回に受け渡しする長さの上限
    fn save_by(&self, step: usize) -> Vec<u8> {
        unsafe extern "C" fn write(to: *const abi::OutStream, from: *const c_void, n: u64) -> i64 {
            // SAFETY: ctx は、下で渡したもの。from からは n バイト読める
            unsafe {
                let (data, step) = &mut *(*to).ctx.cast::<(Vec<u8>, usize)>();
                let n = (n as usize).min(*step);
                data.extend_from_slice(std::slice::from_raw_parts(from.cast(), n));
                n as i64
            }
        }
        let mut to = (Vec::new(), step);
        // SAFETY: どれも、呼び終わるまで生きている
        unsafe { assert!((self.state.save)(self.plugin, &abi::OutStream { ctx: (&raw mut to).cast(), write: Some(write) })) };
        to.0
    }
    fn load(&self, data: &[u8]) -> bool {
        self.load_by(data, usize::MAX).0
    }
    /// 読めたかと、読まれた長さ
    fn load_by(&self, data: &[u8], step: usize) -> (bool, usize) {
        unsafe extern "C" fn read(from: *const abi::InStream, to: *mut c_void, n: u64) -> i64 {
            // SAFETY: ctx は、下で渡したもの。to には n バイト書ける
            unsafe {
                let (data, step, at) = &mut *(*from).ctx.cast::<(&[u8], usize, usize)>();
                let n = (n as usize).min(*step).min(data.len() - *at);
                to.cast::<u8>().copy_from_nonoverlapping(data[*at..].as_ptr(), n);
                *at += n;
                n as i64
            }
        }
        let mut from = (data, step, 0);
        // SAFETY: 同じ
        let loaded = unsafe { (self.state.load)(self.plugin, &abi::InStream { ctx: (&raw mut from).cast(), read: Some(read) }) };
        (loaded, from.2)
    }
}

impl Rig {
    fn new(product: Product, settings: &[(u32, f64)], rate: f64, channels: usize) -> Rig {
        unsafe extern "C" fn extension(_: *const abi::Host, id: *const c_char) -> *const c_void {
            unsafe extern "C" fn log(host: *const abi::Host, _: i32, text: *const c_char) {
                // SAFETY: プラグインが渡す、正しいもの
                unsafe { Desk::of(host).log.lock().unwrap().push_str(&CStr::from_ptr(text).to_string_lossy()) };
            }
            static LOG: abi::HostLog = abi::HostLog { log: Some(log) };
            // SAFETY: 同じ
            if unsafe { CStr::from_ptr(id) } == abi::LOG { (&raw const LOG).cast() } else { null() }
        }
        unsafe extern "C" fn restart(host: *const abi::Host) {
            // SAFETY: 同じ
            unsafe { Desk::of(host) }.restarts.fetch_add(1, Ordering::Relaxed);
        }
        unsafe extern "C" fn callback(host: *const abi::Host) {
            // SAFETY: 同じ
            unsafe { Desk::of(host) }.callbacks.fetch_add(1, Ordering::Relaxed);
        }
        let (name, empty, version) = (c"Unit".as_ptr(), c"".as_ptr(), abi::VERSION);
        let host = abi::Host {
            version, data: null_mut(), name, vendor: empty, url: empty, host_version: c"1".as_ptr(), get_extension: Some(extension),
            request_restart: Some(restart), request_process: None, request_callback: Some(callback),
        };
        let desk = Box::into_raw(Box::new(Desk { host, restarts: AtomicUsize::new(0), callbacks: AtomicUsize::new(0), log: Mutex::default() }));
        let factory = factory_of(product);
        // SAFETY: factory は、いつまでもある。desk は、プラグインより長く生きる。この関数の中は、どれも同じ
        let plugin = unsafe {
            (*desk).host.data = desk.cast();
            ((*factory).create)(factory, &raw const (*desk).host, INFO.id.as_ptr())
        };
        assert!(!plugin.is_null());
        // SAFETY: 同じ
        unsafe { assert!(((*plugin).init)(plugin)) };
        let mut rig = Rig {
            front: Front { plugin, desk, params: find(plugin, abi::PARAMS), state: find(plugin, abi::STATE) }, channels, parts: Vec::new(),
            told: Vec::with_capacity(1 << 16), // 音の処理の間に、ホストの側で確保しない
            side: None, side_channels: None, room: usize::MAX, tempo: 0.0, tempo_at: 0, now: 0, failures: 0,
        };
        if channels == 1 {
            let port = |input| abi::PortRequest { input, index: 0, channels: 1, kind: abi::MONO.as_ptr(), details: null() };
            let ports: &abi::ConfigurablePorts = rig.find(abi::CONFIGURABLE_PORTS);
            // SAFETY: 同じ
            unsafe { assert!((ports.apply)(plugin, [port(true), port(false)].as_ptr(), 2)) };
        }
        rig.flush(settings);
        assert!(rig.start(rate));
        rig
    }

    /// 断られたら false
    fn start(&mut self, rate: f64) -> bool {
        self.now = 0;
        // SAFETY: plugin は、Rig が消えるまで生きている
        unsafe { ((*self.plugin).activate)(self.plugin, rate, 1, 4096) && ((*self.plugin).start_processing)(self.plugin) }
    }
    fn stop(&self) {
        // SAFETY: 同じ
        unsafe {
            ((*self.plugin).stop_processing)(self.plugin);
            ((*self.plugin).deactivate)(self.plugin);
        }
    }
    fn reset(&self) {
        let _guard = NoMemory::new();
        // SAFETY: 同じ
        unsafe { ((*self.plugin).reset)(self.plugin) };
    }
    fn run(&mut self, input: &Audio) -> Audio {
        self.play(input, &[], 64)
    }
    /// `cut` はブロックの長さ。負なら、その数を種にした乱数（0〜199）
    fn play(&mut self, input: &Audio, events: &[Event], cut: isize) -> Audio {
        let (mut dice, mut out) = (Dice(cut.unsigned_abs() as u64), Audio::new(input.len()));
        let (mut at, mut next) = (0, 0);
        while at < input.len() {
            let frames = (input.len() - at).min(if cut > 0 { cut as usize } else { dice.below(200) });
            let first = next;
            while events.get(next).is_some_and(|e| e.0 < at + frames) {
                next += 1;
            }
            let turns: Vec<_> = events[first..next].iter().map(|&e| turn(e, at)).collect();
            self.block(input, &mut out, at, frames, &turns);
            at += frames;
        }
        out
    }

    fn block(&mut self, input: &Audio, out: &mut Audio, at: usize, frames: usize, turns: &[abi::ParamValue]) {
        unsafe extern "C" fn push(list: *const abi::OutputEvents, e: *const abi::Header) -> bool {
            // SAFETY: ctx は、下で渡した told と、残りの数と、位置。知らせは、頭にある長さだけ読める
            unsafe {
                let (told, room, at) = &mut *(*list).ctx.cast::<(&mut Vec<Told>, usize, usize)>();
                if *room == 0 {
                    return false;
                }
                *room -= 1;
                let head = *e;
                // つまみの知らせは、どれも頭の次に番号がある
                let param = (*e.cast::<abi::Gesture>()).param;
                let value = if head.kind == abi::PARAM_VALUE { (*e.cast::<abi::ParamValue>()).value } else { 0.0 };
                told.push(Told { at: *at + head.time as usize, kind: head.kind, param, value });
            }
            true
        }
        let port = |data: &mut [*mut f32; 2], channels: usize| abi::AudioBuffer {
            data32: data.as_mut_ptr(), data64: null_mut(), channels: channels as u32, latency: 0, constant_mask: 0,
        };
        let mut from = [0, 1].map(|c| input.0[c][at..].as_ptr().cast_mut());
        let mut key = [0, 1].map(|c| self.side.as_ref().map_or(null_mut(), |side| side.0[c][at..].as_ptr().cast_mut()));
        let mut to = out.0.each_mut().map(|c| c[at..].as_mut_ptr());
        let inputs = [port(&mut from, self.channels), port(&mut key, self.side_channels.unwrap_or(self.channels))];
        let mut output = port(&mut to, self.channels);

        let beats = (self.now + self.tempo_at) as f64 * self.tempo / 60.0 / 48000.0 * abi::FRACTION;
        let header = abi::Header { size: size_of::<abi::Transport>() as u32, time: self.tempo_at as u32, space: abi::CORE_SPACE, kind: abi::TRANSPORT, flags: 0 };
        let transport = abi::Transport {
            header, flags: abi::IS_PLAYING | abi::HAS_TEMPO | abi::HAS_BEATS, song_beats: beats.round() as i64, song_seconds: 0, tempo: self.tempo,
            tempo_step: 0.0, loop_start_beats: 0, loop_end_beats: 0, loop_start_seconds: 0, loop_end_seconds: 0, bar_start: 0, bar_number: 0,
            numerator: 0, denominator: 0,
        };
        let inside = (1..frames).contains(&self.tempo_at);
        let list = List { turns, transport: inside.then_some(&transport) };
        let mut told = (&mut self.told, self.room, at);
        let process = abi::Process {
            steady_time: self.now as i64, frames: frames as u32,
            transport: if self.tempo > 0.0 && self.tempo_at == 0 { &raw const transport } else { null() },
            inputs: inputs.as_ptr(), outputs: &raw mut output, input_count: if self.side.is_some() { 2 } else { 1 }, output_count: 1,
            in_events: &raw const *Box::new(list.events()), out_events: &abi::OutputEvents { ctx: (&raw mut told).cast(), try_push: Some(push) },
        };
        let status = {
            let _guard = NoMemory::new();
            // SAFETY: どれも、呼び終わるまで生きている
            unsafe { ((*self.plugin).process)(self.plugin, &process) }
        };
        self.failures += usize::from(status == abi::PROCESS_ERROR);
        let silent = output.constant_mask == (1 << self.channels) - 1;
        self.parts.push(Part { at, frames, resting: status == abi::PROCESS_SLEEP, silent });
        self.now += frames;
    }

    fn ever_rested(&self) -> bool {
        self.parts.iter().any(|x| x.resting)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.stop();
        // SAFETY: このあと、だれも使わない
        unsafe {
            ((*self.plugin).destroy)(self.plugin);
            drop(Box::from_raw(self.desk));
        }
        if !std::thread::panicking() {
            assert_eq!(self.failures, 0, "処理に失敗したブロックがある");
        }
    }
}

fn find<T>(plugin: *const abi::Plugin, id: &CStr) -> &'static T {
    // SAFETY: 拡張の表は、プラグインが読み込まれている間ずっとある。T は、呼ぶ側が id に合わせて選ぶ
    unsafe { ((*plugin).get_extension)(plugin, id.as_ptr()).cast::<T>().as_ref() }.expect("ない拡張")
}

fn turn((at, param, value): Event, from: usize) -> abi::ParamValue {
    let header = abi::Header { size: size_of::<abi::ParamValue>() as u32, time: (at - from) as u32, space: abi::CORE_SPACE, kind: abi::PARAM_VALUE, flags: 0 };
    abi::ParamValue { header, param, cookie: null_mut(), note: -1, port: -1, channel: -1, key: -1, value }
}

/// プラグインに届ける知らせ
struct List<'a> {
    turns: &'a [abi::ParamValue],
    transport: Option<&'a abi::Transport>,
}
impl List<'_> {
    fn events(&self) -> abi::InputEvents {
        unsafe extern "C" fn size(e: *const abi::InputEvents) -> u32 {
            // SAFETY: ctx は、下で渡した List
            let list = unsafe { &*(*e).ctx.cast::<List>() };
            (list.turns.len() + usize::from(list.transport.is_some())) as u32
        }
        unsafe extern "C" fn get(e: *const abi::InputEvents, i: u32) -> *const abi::Header {
            // SAFETY: 同じ
            let list = unsafe { &*(*e).ctx.cast::<List>() };
            match (list.turns.get(i as usize), list.transport) {
                (Some(turn), _) => std::ptr::from_ref(turn).cast(),
                (None, Some(transport)) => std::ptr::from_ref(transport).cast(),
                (None, None) => null(),
            }
        }
        abi::InputEvents { ctx: std::ptr::from_ref(self).cast_mut().cast(), size: Some(size), get: Some(get) }
    }
}
