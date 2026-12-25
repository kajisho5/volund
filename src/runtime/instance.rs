//! プラグイン 1 個。ホストがどの形式でも同じ部分：設定の値、音の始まりと終わり、保存

use crate::effect::Effect;
use crate::glue::{Knobs, ParamInfo, PluginInfo};
use crate::memory::NoMemory;
use crate::runtime::atom::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, fence};
use crate::runtime::board::Socket;
use crate::runtime::core::{Body, make};
use crate::runtime::denormals::NoDenormals;
use crate::runtime::engine::{Engine, Io, Place, Trouble};
use crate::runtime::keys::Message;
use crate::runtime::replay::{Plan, Use, WORTH};
use crate::runtime::state::{load_state, save_state};
use crate::runtime::taste::{self, Taste};
use crate::runtime::wire::{News, Watch, Wire};
use crate::view::screen::Listen;
use std::any::Any;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};

/// 製品 1 つ。これがあれば、プラグインを何個でも作れる
#[derive(Clone, Copy)]
pub(crate) struct Product {
    pub info: &'static PluginInfo,
    pub create: fn() -> (Box<dyn Body>, Vec<Socket>),
}

impl Product {
    pub(crate) const fn of<E: Effect>() -> Self {
        Product { info: E::Params::INFO, create: make::<E> }
    }
}

/// ホストに頼みたいこと
pub(crate) const ASK_RESTART: u8 = 1; // 止めて、もう一度始めてほしい
pub(crate) const ASK_REPORT: u8 = 2; // メインスレッドで report() を呼んでほしい

/// `Instance::hands` の中身
const HELD: u8 = 1; // つかんでいる
const TURNED: u8 = 2; // 値を変えた。音声スレッドがまだ見ていない
/// `Stage::told` の中身
const GRABBED: u8 = 1; // 動かし始めたことを、ホストに伝えた
const DUE: u8 = 2; // 値を、まだ伝えていない

/// ホストへの知らせ 1 つ。つまみを動かし始めて、値が変わり、動かし終わる
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Note {
    Begin,
    Value,
    End,
}

struct AtomicF64(AtomicU64);

impl AtomicF64 {
    fn new(x: f64) -> Self {
        AtomicF64(AtomicU64::new(x.to_bits()))
    }
    fn load(&self, order: Ordering) -> f64 {
        f64::from_bits(self.0.load(order))
    }
    fn store(&self, x: f64, order: Ordering) {
        self.0.store(x.to_bits(), order);
    }
    fn swap(&self, x: f64, order: Ordering) -> f64 {
        f64::from_bits(self.0.swap(x.to_bits(), order))
    }
}

/// どのスレッドから触ってもよい部分
pub(crate) struct Instance {
    product: Product,
    index_of: Box<[Option<u16>]>, // 番号 → 何番目か
    values: Box<[AtomicF64]>,     // ホスト値の最新
    hands: Box<[AtomicU8]>,       // 窓でつまみを動かしている様子（HELD と TURNED）
    presses: Box<[AtomicU32]>,    // 窓のボタンごとの、押した回数。増えるだけ
    handed: AtomicBool,           // hands か presses のどれかが変わった
    loads: AtomicU32,             // 読み込んだ回数の 2 倍。奇数の間は書いている途中
    asks: AtomicU8,
    restarting: AtomicBool,
    active: AtomicBool,
    failed: AtomicBool,
    offline: AtomicBool,
    main: AtomicU8, // チャンネルの数
    side: AtomicU8,
    starts: AtomicU32,
    faults: AtomicU32,
    latency: AtomicU32,
    tail: AtomicU32,
    plan: Mutex<Plan>,              // 記憶を使うかどうか。ふだんは、計算の重さで決める
    trouble: Mutex<Option<String>>, // 音を始められなかった理由
    wire: Option<Arc<Wire>>, // 音から窓への線。窓に出す値のある製品だけ
}

/// 音声スレッドが使う部分。始めるときと終わるときだけ、メインスレッドが使う
pub(crate) struct Stage {
    engine: Engine,
    values: Vec<f64>,   // 音声スレッドに届いている値
    incoming: Vec<f64>, // 読み込まれた設定を写す場所
    pressed: Vec<u32>,  // 製品に渡し終えた、ボタンごとの回数
    told: Vec<u8>,      // 製品が write() した値と、窓で動かした値の、ホストに伝えた様子（GRABBED と DUE）
    waiting: bool,      // まだ伝え終わっていないものがあるか
    seen_loads: u32,
    rate: f64,
    tail: f64,     // ホストに見せている tail（秒）
    spoiled: bool, // 途中で panic した。次に始めるときは、製品を作り直す
}

pub(crate) fn lock<T>(x: &Mutex<T>) -> MutexGuard<'_, T> {
    x.lock().unwrap_or_else(PoisonError::into_inner)
}

/// いちばん新しい panic の、場所と理由
static LAST_PANIC: Mutex<Option<String>> = Mutex::new(None);

/// panic の知らせを、この製品の分だけ受け取る。標準の動きは、音声スレッドで画面に文字を出すので
pub(crate) fn catch_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            let what = info.payload();
            let text = what.downcast_ref::<&str>().copied().or_else(|| what.downcast_ref::<String>().map(String::as_str));
            let text = text.unwrap_or("理由の分からない panic");
            #[cfg(test)]
            eprintln!("{info}"); // 試験では、どこで失敗したかを見たい
            *lock(&LAST_PANIC) = Some(info.location().map_or(text.into(), |at| format!("{}:{}: {text}", at.file(), at.line())));
        }));
    });
}

/// 検査の道具に見せる分。ホストへの知らせと違って、読んでも消えない
pub(crate) fn last_panic() -> String {
    lock(&LAST_PANIC).clone().unwrap_or_default()
}

/// 途中で panic しても、ホストへ漏らさない。漏らすと、DAW ごと落ちる
pub(crate) fn shielded<R>(f: impl FnOnce() -> R) -> Result<R, Box<dyn Any + Send>> {
    catch_unwind(AssertUnwindSafe(f))
}

/// 製品の 1 格子の計算にかかる秒数。動いている 1 個に試しの音を通すと、学習した値などを壊すことがあるので、
/// 別に作った 1 個で量る。軽いと分かった製品でも、設定しだいで重くなることがあるので、3 回までは量り直す
fn weigh(product: Product, rate: f64, channels: usize, host_values: &[f64]) -> f64 {
    static KNOWN: Mutex<BTreeMap<usize, (f64, u32)>> = Mutex::new(BTreeMap::new());
    let mut known = lock(&KNOWN);
    let (seconds, times) = known.entry(std::ptr::from_ref(product.info).addr()).or_default();
    if *seconds < WORTH && *times < 3 {
        *times += 1;
        // 量れなければ、軽いものとして扱う。本当の異常なら、このあとの本番でも起きて、そこで知らせる
        *seconds = shielded(|| {
            let mut engine = Engine::new(product.info, (product.create)());
            engine.prepare(rate, channels, false, host_values).map_or(0.0, |()| engine.weigh())
        })
        .unwrap_or(0.0);
    }
    *seconds
}

fn engine_of(product: Product, wire: &Option<Arc<Wire>>) -> Engine {
    let mut engine = Engine::new(product.info, (product.create)());
    engine.connect(wire.clone());
    engine
}

impl Instance {
    pub(crate) fn new(product: Product) -> (Self, Stage) {
        let info = product.info;
        let last = info.params.iter().map(|p| p.n).max().unwrap_or(0);
        let index_of = (0..=last).map(|n| info.params.iter().position(|p| p.n == n).map(|i| i as u16)).collect();
        let main = if info.stereo { 2 } else { 1 };
        let it = Instance {
            product, index_of, values: info.params.iter().map(|p| AtomicF64::new(p.default_host())).collect(),
            hands: info.params.iter().map(|_| AtomicU8::new(0)).collect(), presses: info.actions.iter().map(|_| AtomicU32::new(0)).collect(), handed: AtomicBool::new(false),
            loads: AtomicU32::new(0), asks: AtomicU8::new(0), restarting: AtomicBool::new(false), active: AtomicBool::new(false),
            failed: AtomicBool::new(false), offline: AtomicBool::new(false), main: AtomicU8::new(main), side: AtomicU8::new(if info.sidechain { main } else { 0 }),
            starts: AtomicU32::new(0), faults: AtomicU32::new(0), latency: AtomicU32::new(0), tail: AtomicU32::new(0),
            plan: Mutex::default(), trouble: Mutex::new(None), wire: Wire::new(info),
        };
        let values: Vec<f64> = info.params.iter().map(ParamInfo::default_host).collect();
        let stage = Stage {
            engine: engine_of(product, &it.wire), incoming: values.clone(), told: vec![0; values.len()], values, pressed: vec![0; info.actions.len()],
            waiting: false, seen_loads: 0, rate: 48000.0, tail: 0.0, spoiled: false,
        };
        (it, stage)
    }

    /// 今のつまみでの音の形を聞くためのもの。鳴っている 1 個とは別に作る
    pub(crate) fn taste(&self) -> Listen {
        let mut taste = Taste::new(self.product);
        Box::new(move |values| taste.wave(values))
    }
    /// 見本の音を、別に作った 1 個で鳴らして、窓に届くはずのものを渡す
    pub(crate) fn play(&self, values: &[f64], hear: &mut dyn FnMut(&News, f32)) {
        taste::play(self.product, values, hear);
    }
    /// 窓が、音と値を見始める。窓に出す値のない製品なら None
    pub(crate) fn watch(&self) -> Option<Watch> {
        self.wire.as_ref().map(Watch::new)
    }
    pub(crate) fn info(&self) -> &'static PluginInfo {
        self.product.info
    }
    pub(crate) fn param(&self, i: usize) -> &'static ParamInfo {
        &self.product.info.params[i]
    }
    /// volund.lock の番号のつまみが、何番目か
    #[inline]
    pub(crate) fn index_of(&self, n: u32) -> Option<usize> {
        self.index_of.get(n as usize).copied().flatten().map(usize::from)
    }
    pub(crate) fn value(&self, i: usize) -> f64 {
        self.values[i].load(Ordering::Relaxed)
    }
    pub(crate) fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }
    pub(crate) fn latency(&self) -> u32 {
        self.latency.load(Ordering::Relaxed)
    }
    /// サンプル数。ずっと続くなら最大値
    pub(crate) fn tail(&self) -> u32 {
        self.tail.load(Ordering::Relaxed)
    }
    /// activate() できた回数
    pub(crate) fn starts(&self) -> u32 {
        self.starts.load(Ordering::Relaxed)
    }

    /// 試験で、読み書きの場所を見分ける。手順（src/tests/order.rs）の番号の順に：頼みごと、読み込み、窓で動かしたこと、窓で押したこと
    #[cfg(test)]
    pub(crate) fn spots(&self) -> [Vec<usize>; 4] {
        let value = |i: usize| self.values[i].0.place();
        [vec![self.failed.place(), self.asks.place()], vec![self.loads.place(), value(0), value(1)], vec![self.hands[0].place(), self.handed.place(), value(0)], self.presses.iter().map(AtomicU32::place).chain([self.handed.place()]).collect()]
    }

    // ---- ホストへの頼みごと ----

    /// 起きたことを書いてから呼ぶ。takes() した人には、それも見える
    fn ask(&self, what: u8) {
        self.asks.fetch_or(what, Ordering::Release);
    }
    /// ホストへの頼みごと（ASK_*）が、溜まっているか
    #[inline]
    pub(crate) fn asks(&self, what: u8) -> bool {
        self.asks.load(Ordering::Relaxed) & what != 0
    }
    /// 同じことを聞いて、溜まっていたら受け取る
    pub(crate) fn takes(&self, what: u8) -> bool {
        self.asks(what) && self.asks.fetch_and(!what, Ordering::Acquire) & what != 0
    }
    fn ask_restart(&self) {
        if !self.restarting.swap(true, Ordering::Relaxed) {
            self.ask(ASK_RESTART);
        }
    }
    /// 始め直しを、ホストに頼む直前に呼ぶ。応じてもらえなくても、次に変わったときにまた頼める
    pub(crate) fn restart_asked(&self) {
        self.restarting.store(false, Ordering::Relaxed);
    }

    /// 起きた不具合の知らせ
    pub(crate) fn report(&self) -> Option<String> {
        let name = self.info().name.to_string_lossy();
        if let Some(why) = lock(&self.trouble).take() {
            return Some(format!("{name}: 音を始められなかった（{why}）"));
        }
        if self.failed.swap(false, Ordering::Relaxed) {
            let why = lock(&LAST_PANIC).take().map_or(String::new(), |why| format!("（{why}）"));
            return Some(format!("{name}: 音の計算の途中で異常が起きたので、音を止めた{why}。ホストで入れ直すと、また鳴る"));
        }
        let faults = self.faults.swap(0, Ordering::Relaxed);
        (faults > 0).then(|| format!("{name}: 音の計算で壊れた値（NaN か ∞）が {faults} 回出たので、その区切りを無音にした"))
    }

    // ---- 入出力の構成 ----

    pub(crate) fn main_channels(&self) -> usize {
        self.main.load(Ordering::Relaxed).into()
    }
    /// サイドチェーン。なければ 0
    pub(crate) fn side_channels(&self) -> usize {
        self.side.load(Ordering::Relaxed).into()
    }
    pub(crate) fn can_layout(&self, main: usize, side: usize) -> bool {
        let info = self.info();
        let sides = if info.sidechain { 1..=2 } else { 0..=0 };
        ((main == 1 && info.mono) || (main == 2 && info.stereo)) && sides.contains(&side)
    }
    pub(crate) fn layout(&self, main: usize, side: usize) -> bool {
        if self.is_active() || !self.can_layout(main, side) {
            return false;
        }
        self.main.store(main as u8, Ordering::Relaxed);
        self.side.store(side as u8, Ordering::Relaxed);
        true
    }
    #[cfg(any(test, target_os = "macos"))] // AU だけが、今どちらかを聞かれる
    pub(crate) fn is_offline(&self) -> bool {
        self.offline.load(Ordering::Relaxed)
    }
    pub(crate) fn offline(&self, on: bool) {
        if self.offline.swap(on, Ordering::Relaxed) != on && self.is_active() {
            self.ask(ASK_RESTART);
        }
    }

    // ---- 始まりと終わり ----

    pub(crate) fn activate(&self, stage: &mut Stage, rate: f64) -> bool {
        if !(1000.0..=1.0e7).contains(&rate) {
            return false;
        }
        let _guard = NoDenormals::new();
        let started = shielded(|| self.start(stage, rate));
        let why = match started {
            Ok(Ok(())) => None,
            Ok(Err(Trouble::NoMemory)) => Some("メモリが足りない".into()),
            Ok(Err(Trouble::TooLate)) => Some("latency() が 10 秒を超えている".into()),
            Err(panic) => {
                stage.spoiled = true;
                if panic.is::<NoMemory>() { Some("メモリが足りない".into()) } else { Some(lock(&LAST_PANIC).take().unwrap_or("理由の分からない panic".into())) }
            }
        };
        if let Some(why) = why {
            *lock(&self.trouble) = Some(why);
            self.ask(ASK_REPORT);
            return false;
        }
        self.active.store(true, Ordering::Relaxed);
        self.starts.fetch_add(1, Ordering::Relaxed);
        self.restarting.store(false, Ordering::Relaxed);
        self.latency.store(stage.engine.latency() as u32, Ordering::Relaxed);
        self.show_tail(stage);
        // 始めている間に、別のスレッドからまた変わっていたら、もう一度頼む
        if (0..stage.values.len()).any(|i| self.param(i).restart && !self.param(i).same_host(self.value(i), stage.values[i])) {
            self.ask_restart();
        }
        true
    }

    fn start(&self, stage: &mut Stage, rate: f64) -> Result<(), Trouble> {
        if stage.spoiled {
            stage.engine = engine_of(self.product, &self.wire);
            stage.spoiled = false;
        }
        stage.rate = rate;
        stage.seen_loads = self.loads.load(Ordering::Acquire);
        for (to, from) in stage.values.iter_mut().zip(&self.values) {
            *to = from.load(Ordering::Relaxed);
        }
        let offline = self.offline.load(Ordering::Relaxed);
        let mut plan = *lock(&self.plan);
        if !self.info().replay {
            plan.usage = Use::Never;
        } else if !offline && plan.usage == Use::WhenHeavy {
            plan.cost = weigh(self.product, rate, self.main_channels(), &stage.values);
        }
        stage.engine.plan(plan);
        stage.engine.prepare(rate, self.main_channels(), offline, &stage.values)
    }

    pub(crate) fn deactivate(&self, stage: &mut Stage) {
        if self.is_active() {
            stage.collect_writes(self); // 最後に製品が決めた値も、残しておく
        }
        self.active.store(false, Ordering::Relaxed);
    }

    /// 音の計算の途中で panic した。次に activate() するまで、もう鳴らさない
    pub(crate) fn fail(&self, stage: &mut Stage) {
        stage.spoiled = true;
        self.active.store(false, Ordering::Relaxed);
        self.failed.store(true, Ordering::Relaxed);
        self.ask(ASK_REPORT);
    }

    // ---- 値と保存 ----

    /// ホストが教えてくれた値を、表示と保存のために覚える。音には process() で届く
    pub(crate) fn show(&self, i: usize, x: f64) {
        let p = self.param(i);
        let x = p.clean_host(x);
        let before = self.values[i].swap(x, Ordering::Relaxed);
        if p.restart && self.is_active() && !p.same_host(before, x) {
            self.ask_restart();
        }
    }

    // ---- 窓で動かしたこと ----
    // 音声スレッドは、溜まった分を 1 度に見る。途中の値を飛ばしても、最後の値と、つかんでいるかどうかは、必ず合う

    /// つまみをつかんだ、または離した
    pub(crate) fn hold(&self, i: usize, on: bool) {
        if on { self.hands[i].fetch_or(HELD, Ordering::Relaxed) } else { self.hands[i].fetch_and(!HELD, Ordering::Relaxed) };
        self.handed.store(true, Ordering::Release);
    }
    /// 値を変えた。音には、次の begin() で届く
    pub(crate) fn turn(&self, i: usize, x: f64) {
        self.show(i, x);
        self.hands[i].fetch_or(TURNED, Ordering::Release);
        self.handed.store(true, Ordering::Release);
    }
    /// ボタンを押した。製品には、次の格子で届く
    pub(crate) fn press(&self, i: usize) {
        self.presses[i].fetch_add(1, Ordering::Release);
        self.handed.store(true, Ordering::Release);
    }

    pub(crate) fn save(&self) -> Vec<u8> {
        save_state(self.info(), |i| self.value(i))
    }

    pub(crate) fn load(&self, data: &[u8]) -> bool {
        let Some(values) = load_state(self.info(), data) else { return false };
        let mut restart = false;
        self.loads.fetch_add(1, Ordering::Relaxed); // 奇数の間は書いている途中
        for (i, x) in values.into_iter().enumerate() {
            let before = self.values[i].swap(x, Ordering::Release);
            restart |= self.param(i).restart && !self.param(i).same_host(before, x);
        }
        self.loads.fetch_add(1, Ordering::Release);
        if restart && self.is_active() {
            self.ask_restart();
        }
        true
    }

    fn show_tail(&self, stage: &mut Stage) {
        stage.tail = stage.engine.tail();
        let samples = (stage.tail * stage.rate).ceil() + f64::from(self.latency());
        self.tail.store(if samples < f64::from(i32::MAX) { samples as u32 } else { u32::MAX }, Ordering::Relaxed);
    }

    // ---- 検査のため ----

    /// 倉庫番を待たずに動くので、どの PC でも、何度やっても同じ結果になる
    pub(crate) fn force(&self, pace: i64) {
        let usage = if pace > 0 { Use::Always } else { Use::Never };
        *lock(&self.plan) = Plan { usage, pace: pace.max(0), direct: true, ..Plan::default() };
    }
}

impl Stage {
    pub(crate) fn engine(&self) -> &Engine {
        &self.engine
    }
    pub(crate) fn rate(&self) -> f64 {
        self.rate
    }
    /// 途中で panic した。入れ直すまで、もう鳴らない
    pub(crate) fn is_spoiled(&self) -> bool {
        self.spoiled
    }
    /// 音声スレッドに届いている値
    pub(crate) fn value(&self, i: usize) -> f64 {
        self.values[i]
    }

    /// ブロックの最初に呼ぶ。メインスレッドで読み込んだ設定を受け取る。
    /// 写している間に次の読み込みが始まったら、2 つの設定が混ざっているので使わず、次のブロックで受け取る
    #[inline]
    pub(crate) fn begin(&mut self, it: &Instance, frames: usize) {
        self.engine.begin_block(frames);
        let now = it.loads.load(Ordering::Acquire);
        if now != self.seen_loads && now.is_multiple_of(2) {
            self.receive(it, now);
        }
        if it.handed.load(Ordering::Relaxed) {
            self.follow(it);
        }
    }

    /// 窓で動かした分と押した分を、音に届ける。動かした分は、ホストに伝えるものとして覚える
    #[cold]
    pub(crate) fn follow(&mut self, it: &Instance) {
        if !it.handed.swap(false, Ordering::Acquire) {
            return;
        }
        // つまみより先に見る。押した分が見えたら、その前に動かしたつまみも、必ず一緒に届く
        for (i, (now, seen)) in it.presses.iter().zip(&mut self.pressed).enumerate() {
            let now = now.load(Ordering::Acquire);
            (0..now.wrapping_sub(std::mem::replace(seen, now))).for_each(|_| self.engine.press(i));
        }
        for (i, hand) in it.hands.iter().enumerate() {
            let hand = if hand.load(Ordering::Relaxed) & TURNED != 0 { hand.fetch_and(!TURNED, Ordering::Acquire) } else { hand.load(Ordering::Relaxed) };
            if hand & TURNED != 0 {
                let x = it.value(i);
                if !it.param(i).restart || !it.is_active() {
                    self.values[i] = x;
                    self.engine.set(i, x);
                }
                self.told[i] |= DUE;
            }
            self.waiting |= self.told[i] & DUE != 0 || (hand & HELD != 0) != (self.told[i] & GRABBED != 0);
        }
    }

    #[cold]
    fn receive(&mut self, it: &Instance, now: u32) {
        for (i, to) in self.incoming.iter_mut().enumerate() {
            // 作り直しが要る設定は、作り直すまで前のまま鳴らす
            *to = if it.param(i).restart { self.values[i] } else { it.values[i].load(Ordering::Acquire) };
        }
        fence(Ordering::Acquire);
        if it.loads.load(Ordering::Relaxed) == now {
            self.seen_loads = now;
            std::mem::swap(&mut self.values, &mut self.incoming);
            self.engine.jump(&self.values);
        }
    }

    /// ブロックの最後に呼ぶ
    #[inline]
    pub(crate) fn end(&mut self, it: &Instance) {
        let faults = self.engine.take_faults();
        if faults > 0 {
            it.faults.fetch_add(faults, Ordering::Relaxed);
            it.ask(ASK_REPORT);
        }
        if self.engine.tail() != self.tail {
            it.show_tail(self);
        }
    }

    pub(crate) fn reset(&mut self, it: &Instance) {
        let _guard = NoDenormals::new();
        self.begin(it, 0);
        self.engine.reset();
        self.end(it);
    }

    /// 次の格子の頭から、つまみをこの値にする
    pub(crate) fn change(&mut self, it: &Instance, i: usize, x: f64) {
        let p = it.param(i);
        let x = p.clean_host(x);
        if p.restart && it.is_active() {
            it.show(i, x);
            return;
        }
        it.values[i].store(x, Ordering::Relaxed);
        self.values[i] = x;
        self.engine.set(i, x);
    }
    /// change() までの動きのうち、ホストが線で送ってきた区間
    pub(crate) fn along(&mut self, it: &Instance, i: usize, moved: f64, samples: f64) {
        if !it.param(i).restart {
            self.engine.along(i, moved, samples);
        }
    }

    /// 次に run() する音の、曲の中の位置
    #[inline]
    pub(crate) fn place(&mut self, p: &Place) {
        self.engine.place(p);
    }
    pub(crate) fn note(&mut self, message: Message) {
        self.engine.note(message);
    }
    pub(crate) fn next_head(&self, at: usize, time: usize) -> usize {
        self.engine.next_head(at, time)
    }
    #[inline]
    pub(crate) fn run(&mut self, io: &Io, from: usize, to: usize) -> usize {
        self.engine.run(io, from, to)
    }
    pub(crate) fn is_resting(&self) -> bool {
        self.engine.is_resting()
    }
    pub(crate) fn has_sounded(&self) -> bool {
        self.engine.has_sounded()
    }

    // ---- 製品が write() した値と、窓で動かした値 ----

    #[inline]
    pub(crate) fn has_writes(&self) -> bool {
        self.waiting || self.engine.has_writes()
    }

    /// `send(何番目か, 知らせ)` で、順に伝える。`whole` なら始まりと終わりも、そうでなければ値だけ。
    /// ホストの置き場が足りず `send` が false を返したら、残りは次に呼ばれたときに続きから送る
    pub(crate) fn send_writes(&mut self, it: &Instance, whole: bool, mut send: impl FnMut(usize, Note) -> bool) {
        self.collect_writes(it);
        for (i, told) in self.told.iter_mut().enumerate() {
            let held = it.hands[i].load(Ordering::Relaxed) & HELD != 0;
            if whole && *told & GRABBED == 0 && (held || *told & DUE != 0) {
                if !send(i, Note::Begin) {
                    return;
                }
                *told |= GRABBED;
            }
            if *told & DUE != 0 {
                if !send(i, Note::Value) {
                    return;
                }
                *told &= !DUE;
            }
            if *told & GRABBED != 0 && !held {
                if !send(i, Note::End) {
                    return;
                }
                *told &= !GRABBED;
            }
        }
        self.waiting = false;
    }

    fn collect_writes(&mut self, it: &Instance) {
        while let Some((i, x)) = self.engine.next_write() {
            let p = it.param(i);
            if p.same_host(it.value(i), x) {
                continue; // もう、その値になっている
            }
            if p.restart {
                it.show(i, x);
            } else {
                it.values[i].store(x, Ordering::Relaxed);
                self.values[i] = x;
            }
            self.told[i] |= DUE;
            self.waiting = true;
        }
    }
}
