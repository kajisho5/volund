//! VST3 の口。小さな代用のホストから、部品の関数を直接呼ぶ

use super::host::Trips;
use super::*;
use crate::runtime::keys::Message;
use crate::effect::GRID;
use crate::formats::vst3::{abi, factory_of};
use abi::{Answer, Object};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, AtomicU32};

/// 部品の関数を呼ぶ
macro_rules! call {
    ($object:expr => $($name:ident).+($($arg:expr),*)) => {{
        let object = $object;
        // SAFETY: 部品は、持ち主が消えるまで生きている。渡すものも、呼び終わるまで生きている
        unsafe { ((*(*object).table).$($name).+)(object.cast(), $($arg),*) }
    }};
}
/// 答えを書いてもらう。断られたら None
fn ask<T>(get: impl FnOnce(*mut T) -> Answer) -> Option<T> {
    let mut to = MaybeUninit::uninit();
    // SAFETY: OK と答えたなら、書いてある
    (get(to.as_mut_ptr()) == Answer::OK).then(|| unsafe { to.assume_init() })
}

// ---- ホストの部品 -----------------------------------------------------------

/// 参照は数えるだけで、消えるのは持ち主と一緒
#[repr(C)]
struct Piece<T: 'static, D> {
    table: &'static T,
    refs: AtomicU32,
    data: D,
}
impl<T, D> Piece<T, D> {
    const UNKNOWN: abi::Unknown = abi::Unknown { query: Self::query, add_ref: Self::add_ref, release: Self::release };
    fn of(table: &'static T, data: D) -> Box<Self> {
        Box::new(Piece { table, refs: AtomicU32::new(1), data })
    }
    fn object(&self) -> *mut Object<T> {
        std::ptr::from_ref(self).cast_mut().cast()
    }
    /// # Safety
    /// `this` は、`object()` が返したもの
    unsafe fn at<'a>(this: *mut c_void) -> &'a Self {
        // SAFETY: 呼ぶ側の約束どおり
        unsafe { &*this.cast() }
    }
    unsafe extern "system" fn query(_: *mut c_void, _: *const abi::Id, to: *mut *mut c_void) -> Answer {
        // SAFETY: プラグインが渡す、正しいもの
        unsafe { to.write(null_mut()) };
        Answer::NO_INTERFACE
    }
    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: 同じ
        unsafe { Self::at(this) }.refs.fetch_add(1, Ordering::Relaxed) + 1
    }
    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: 同じ
        unsafe { Self::at(this) }.refs.fetch_sub(1, Ordering::Relaxed) - 1
    }
}
// SAFETY: 表は、ずっとある
unsafe impl<T, D: Send> Send for Piece<T, D> {}

/// つまみ 1 つの点の並び。(時刻, 値)
type Points = Vec<(i32, f64)>;
struct Line {
    param: u32,
    points: RefCell<Points>,
    readable: bool, // false なら、点があると言うのに、聞かれると断る
}
type Queue = Piece<abi::Queue, Line>;
fn queue(param: u32, points: Points, readable: bool) -> Option<Box<Queue>> {
    // SAFETY（ここから下の全部）：this は queue() などが作ったもの。ほかは、プラグインが渡す正しいもの
    unsafe extern "system" fn param_of(this: *mut c_void) -> u32 {
        // SAFETY: 上に書いたとおり
        unsafe { Queue::at(this) }.data.param
    }
    unsafe extern "system" fn count(this: *mut c_void) -> i32 {
        // SAFETY: 上に書いたとおり
        unsafe { Queue::at(this) }.data.points.borrow().len() as i32
    }
    unsafe extern "system" fn get(this: *mut c_void, i: i32, time: *mut i32, value: *mut f64) -> Answer {
        // SAFETY: 上に書いたとおり
        let line = &unsafe { Queue::at(this) }.data;
        let Some(&(at, v)) = line.points.borrow().get(i as usize).filter(|_| line.readable) else { return Answer::INVALID };
        // SAFETY: 上に書いたとおり
        unsafe { (time.write(at), value.write(v)) };
        Answer::OK
    }
    unsafe extern "system" fn add(this: *mut c_void, time: i32, value: f64, _: *mut i32) -> Answer {
        // SAFETY: 上に書いたとおり
        unsafe { Queue::at(this) }.data.points.borrow_mut().push((time, value));
        Answer::OK
    }
    static TABLE: abi::Queue = abi::Queue { unknown: Queue::UNKNOWN, param: param_of, count, get, add };
    Some(Queue::of(&TABLE, Line { param, points: points.into(), readable }))
}

/// 1 ブロックの、つまみの変化の全部。None は、聞かれると null を返す
type Changes = Piece<abi::Changes, RefCell<Vec<Option<Box<Queue>>>>>;
fn all_changes(queues: Vec<Option<Box<Queue>>>) -> Box<Changes> {
    fn object(queue: &Option<Box<Queue>>) -> *mut Object<abi::Queue> {
        queue.as_ref().map_or(null_mut(), |queue| queue.object())
    }
    unsafe extern "system" fn count(this: *mut c_void) -> i32 {
        // SAFETY: queue() に書いたとおり
        unsafe { Changes::at(this) }.data.borrow().len() as i32
    }
    unsafe extern "system" fn get(this: *mut c_void, i: i32) -> *mut Object<abi::Queue> {
        // SAFETY: queue() に書いたとおり
        object(&unsafe { Changes::at(this) }.data.borrow()[i as usize])
    }
    unsafe extern "system" fn add(this: *mut c_void, param: *const u32, _: *mut i32) -> *mut Object<abi::Queue> {
        // SAFETY: queue() に書いたとおり
        let (mut list, param) = unsafe { (Changes::at(this).data.borrow_mut(), *param) };
        if let Some(old) = list.iter().find(|x| x.as_ref().is_some_and(|x| x.data.param == param)) {
            return object(old);
        }
        list.push(queue(param, Vec::new(), true));
        object(&list[list.len() - 1])
    }
    static TABLE: abi::Changes = abi::Changes { unknown: Changes::UNKNOWN, count, get, add };
    Changes::of(&TABLE, queues.into())
}
fn changes(list: impl IntoIterator<Item = (u32, Points)>) -> Box<Changes> {
    all_changes(list.into_iter().map(|(param, points)| queue(param, points, true)).collect())
}

/// 保存の読み書き
struct Bytes {
    data: RefCell<Vec<u8>>,
    step: usize, // 1 回に受け渡しする長さの上限
    at: Cell<usize>,
}
type Stream = Piece<abi::Stream, Bytes>;
fn stream(data: &[u8], step: usize) -> Box<Stream> {
    unsafe extern "system" fn read(this: *mut c_void, to: *mut c_void, n: i32, got: *mut i32) -> Answer {
        // SAFETY: queue() に書いたとおり。to には n バイト書ける
        unsafe {
            let Bytes { data, step, at } = &Stream::at(this).data;
            let (data, from) = (data.borrow(), at.get());
            let n = (n as usize).min(*step).min(data.len() - from);
            to.cast::<u8>().copy_from_nonoverlapping(data[from..].as_ptr(), n);
            at.set(from + n);
            got.write(n as i32);
        }
        Answer::OK
    }
    unsafe extern "system" fn write(this: *mut c_void, from: *mut c_void, n: i32, put: *mut i32) -> Answer {
        // SAFETY: queue() に書いたとおり。from からは n バイト読める
        unsafe {
            let Bytes { data, step, .. } = &Stream::at(this).data;
            let n = (n as usize).min(*step);
            data.borrow_mut().extend_from_slice(std::slice::from_raw_parts(from.cast(), n));
            put.write(n as i32);
        }
        Answer::OK
    }
    unsafe extern "system" fn seek(_: *mut c_void, _: i64, _: i32, _: *mut i64) -> Answer {
        Answer::NOT_IMPLEMENTED
    }
    unsafe extern "system" fn tell(_: *mut c_void, _: *mut i64) -> Answer {
        Answer::NOT_IMPLEMENTED
    }
    static TABLE: abi::Stream = abi::Stream { unknown: Stream::UNKNOWN, read, write, seek, tell };
    Stream::of(&TABLE, Bytes { data: data.to_vec().into(), step, at: Cell::new(0) })
}

/// プラグインから、メインスレッドで頼まれたこと
#[derive(Default)]
struct Asked {
    flags: Mutex<Vec<i32>>,           // 作り直しの頼み方
    edits: Mutex<Vec<(u32, f64)>>,    // つまみの知らせ。動かし始めは値を −1、動かし終わりは −2 とする
    processing: AtomicBool,
    tangled: AtomicBool,              // process() の途中で頼まれた
    obeys: Cell<Option<(Face, i32)>>, // あれば、この頼み方のときに、音を止めて始め直す
}
type Handler = Piece<abi::Handler, Asked>;
fn handler() -> Box<Handler> {
    unsafe extern "system" fn begin(this: *mut c_void, param: u32) -> Answer {
        // SAFETY: queue() に書いたとおり
        unsafe { perform(this, param, -1.0) }
    }
    unsafe extern "system" fn perform(this: *mut c_void, param: u32, value: f64) -> Answer {
        // SAFETY: queue() に書いたとおり
        unsafe { Handler::at(this) }.data.edits.lock().unwrap().push((param, value));
        Answer::OK
    }
    unsafe extern "system" fn end(this: *mut c_void, param: u32) -> Answer {
        // SAFETY: queue() に書いたとおり
        unsafe { perform(this, param, -2.0) }
    }
    unsafe extern "system" fn restart(this: *mut c_void, flags: i32) -> Answer {
        // SAFETY: queue() に書いたとおり
        let asked = &unsafe { Handler::at(this) }.data;
        asked.flags.lock().unwrap().push(flags);
        asked.tangled.fetch_or(asked.processing.load(Ordering::Relaxed), Ordering::Relaxed);
        if let Some((face, to)) = asked.obeys.get()
            && flags & to != 0
        {
            call!(face.component => set_active(0));
            call!(face.component => set_active(1));
        }
        Answer::OK
    }
    static TABLE: abi::Handler = abi::Handler { unknown: Handler::UNKNOWN, begin_edit: begin, perform_edit: perform, end_edit: end, restart };
    Handler::of(&TABLE, Asked::default())
}
impl Asked {
    /// 遅延が変わったと頼まれた回数
    fn restarts(&self) -> usize {
        self.flags.lock().unwrap().iter().filter(|flags| **flags == abi::LATENCY_CHANGED).count()
    }
    fn take_flags(&self) -> Vec<i32> {
        std::mem::take(&mut *self.flags.lock().unwrap())
    }
}

// ---- ホスト -----------------------------------------------------------------

/// ホスト値から、VST3 の 0〜1 へ
fn normal(param: u32, x: f64) -> f64 {
    let steps = INFO.params[param as usize - 1].steps.len();
    if steps > 0 { x / (steps - 1) as f64 } else { x }
}
fn query<T, U>(from: *mut Object<T>, id: &abi::Id) -> Option<*mut Object<U>> {
    // SAFETY: どの部品も、表の初めに Unknown の 3 つがある
    let table = unsafe { &*(*from).table.cast::<abi::Unknown>() };
    // SAFETY: from は生きている
    ask(|to| unsafe { (table.query)(from.cast(), id, to) }).map(<*mut c_void>::cast)
}
/// 入口から、番号で言われた形の部品を作る
fn create(product: Product, id: &abi::Id) -> Option<*mut Object<abi::Component>> {
    let factory = factory_of(product);
    assert_eq!(call!(factory => count()), 1);
    let class = ask::<abi::ClassInfo>(|to| call!(factory => class_info(0, to))).unwrap().id;
    ask(|to| call!(factory => create(&class, id, to))).map(<*mut c_void>::cast)
}

/// メインスレッドから使う部分。音を処理している間も使える。Host が消えたあとは使わない
#[derive(Clone, Copy)]
struct Face {
    component: *mut Object<abi::Component>,
    processor: *mut Object<abi::Processor>,
    controller: *mut Object<abi::Controller>,
}
// SAFETY: 音の処理のほかは、どのスレッドから呼んでもよい
unsafe impl Send for Face {}
impl Face {
    fn value(&self, param: u32) -> f64 {
        call!(self.controller => value(param))
    }
    fn set(&self, param: u32, value: f64) -> bool {
        call!(self.controller => set_value(param, value)) == Answer::OK
    }
    fn text(&self, param: u32, value: f64) -> Option<String> {
        let text = ask::<[u16; 128]>(|to| call!(self.controller => to_text(param, value, to)))?;
        Some(String::from_utf16(text.split(|x| *x == 0).next().unwrap()).unwrap())
    }
    fn parse(&self, param: u32, text: &str) -> Option<f64> {
        let text: Vec<_> = text.encode_utf16().chain([0]).collect();
        ask(|to| call!(self.controller => from_text(param, text.as_ptr(), to)))
    }
    fn latency(&self) -> u32 {
        call!(self.processor => latency())
    }
    fn save(&self) -> Vec<u8> {
        self.save_by(usize::MAX)
    }
    fn save_by(&self, step: usize) -> Vec<u8> {
        let to = stream(b"", step);
        assert_eq!(call!(self.component => get_state(to.object())), Answer::OK);
        to.data.data.take()
    }
    fn load(&self, data: &[u8]) -> bool {
        self.load_by(data, usize::MAX).0
    }
    /// 読めたかと、読まれた長さ
    fn load_by(&self, data: &[u8], step: usize) -> (bool, usize) {
        let from = stream(data, step);
        (call!(self.component => set_state(from.object())) == Answer::OK, from.data.at.get())
    }
}

struct Host {
    face: Face,
    handler: Box<Handler>,
    told: Option<Box<Changes>>, // 製品が決めた値の受け取り
    context: Option<abi::Position>,
    side: Option<Audio>,
    side_channels: i32,
    now: BTreeMap<u32, f64>,
    failures: usize,
}
impl std::ops::Deref for Host {
    type Target = Face;
    fn deref(&self) -> &Face {
        &self.face
    }
}
/// 命令を数える試験（cost.rs）に貸す。形式の口を通して鳴らすだけ
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) fn player(product: Product) -> impl FnMut(&Audio, &[Event], isize) {
    let mut host = Host::new(product, &[]);
    move |input, events, cut| drop(host.play(input, events, cut))
}
fn host<E: Effect>(settings: &[(u32, f64)]) -> Host {
    Host::new(Product::of::<E>(), settings)
}
/// サイドチェーンつき
fn side_host<E: Effect>() -> Host {
    Host::new(product_of::<E>(&SIDE_INFO), &[])
}
fn bus(channels: i32, buffers: *mut *mut f32) -> abi::BusBuffers {
    abi::BusBuffers { channels, silence: 0, buffers }
}
/// 音の場所も、つまみの変化もないもの
fn blank(frames: i32) -> abi::ProcessData {
    abi::ProcessData {
        mode: 0, sample_size: abi::SAMPLE_32, frames, input_count: 0, output_count: 0, inputs: null_mut(), outputs: null_mut(), in_changes: null_mut(),
        out_changes: null_mut(), in_events: null_mut(), out_events: null_mut(), context: null_mut(),
    }
}
impl Host {
    fn new(product: Product, settings: &[(u32, f64)]) -> Host {
        let component = create(product, &abi::COMPONENT).unwrap();
        let face = Face { component, processor: query(component, &abi::PROCESSOR).unwrap(), controller: query(component, &abi::CONTROLLER).unwrap() };
        assert_eq!(call!(component => base.initialize(null_mut())), Answer::OK);
        for main in [abi::INPUT, abi::OUTPUT] {
            let there = call!(component => bus_count(abi::AUDIO, main)) > 0;
            assert_eq!(call!(component => activate_bus(abi::AUDIO, main, 0, 1)), if there { Answer::OK } else { Answer::INVALID });
        }
        let mut host = Host { face, handler: handler(), told: None, context: None, side: None, side_channels: 2, now: BTreeMap::new(), failures: 0 };
        call!(face.controller => set_handler(host.handler.object()));
        for &(param, x) in settings {
            assert!(face.set(param, normal(param, x)));
        }
        host.now = INFO.params.iter().map(|p| (p.n, face.value(p.n))).collect();
        host.start(48000.0);
        host
    }
    fn start(&self, rate: f64) {
        let mut setup = abi::ProcessSetup { mode: 0, sample_size: abi::SAMPLE_32, max_frames: 4096, rate };
        assert_eq!(call!(self.processor => setup_processing(&mut setup)), Answer::OK);
        assert_eq!(call!(self.component => set_active(1)), Answer::OK);
        self.pause(false);
    }
    fn stop(&self) {
        self.pause(true);
        call!(self.component => set_active(0));
    }
    fn pause(&self, on: bool) {
        assert_eq!(call!(self.processor => set_processing((!on).into())), Answer::OK);
    }
    /// サイドチェーンの口を入れるか切る。`side` は、切っている間も渡し続ける
    fn connect(&self, on: bool) {
        self.stop();
        assert_eq!(call!(self.component => activate_bus(abi::AUDIO, abi::INPUT, 1, on.into())), Answer::OK);
        self.start(48000.0);
    }
    fn asked(&self) -> &Asked {
        &self.handler.data
    }

    /// 1 ブロックを、`input` と `out` の `at` から処理して、無音の印を返す
    fn block(&mut self, input: &Audio, out: &mut Audio, at: usize, frames: usize, changes: Option<&Changes>) -> u64 {
        let pointers = |x: &Audio| x.0.each_ref().map(|c| c[at..].as_ptr().cast_mut());
        let (mut from, mut key) = (pointers(input), pointers(self.side.as_ref().unwrap_or(input)));
        let mut to = out.0.each_mut().map(|c| c[at..].as_mut_ptr());
        let mut inputs = [bus(2, from.as_mut_ptr()), bus(self.side_channels, key.as_mut_ptr())];
        let (mut output, mut context) = (bus(2, to.as_mut_ptr()), self.context);
        self.process(&mut abi::ProcessData {
            input_count: if self.side.is_some() { 2 } else { 1 }, output_count: 1, inputs: inputs.as_mut_ptr(), outputs: &mut output,
            in_changes: changes.map_or(null_mut(), Piece::object), out_changes: self.told.as_ref().map_or(null_mut(), |told| told.object()),
            context: context.as_mut().map_or(null_mut(), |c| c), ..blank(frames as i32)
        });
        output.silence
    }
    fn process(&mut self, data: &mut abi::ProcessData) {
        let _guard = NoMemory::new();
        self.asked().processing.store(true, Ordering::Relaxed);
        self.failures += usize::from(call!(self.processor => process(data)) != Answer::OK);
        self.asked().processing.store(false, Ordering::Relaxed);
    }

    fn run(&mut self, input: &Audio) -> Audio {
        self.play(input, &[], 64)
    }
    /// `Rig::play()` と同じ。値は、同じ時刻の 2 点（前の値と新しい値）で跳ばす
    fn play(&mut self, input: &Audio, events: &[Event], cut: isize) -> Audio {
        let (mut dice, mut out) = (Dice(cut.unsigned_abs() as u64), Audio::new(input.len()));
        let (mut at, mut events) = (0, events.iter().peekable());
        while at < input.len() {
            let frames = (input.len() - at).min(if cut > 0 { cut as usize } else { dice.below(200) });
            let mut queues: BTreeMap<u32, Points> = BTreeMap::new();
            while let Some(&(when, param, x)) = events.next_if(|e| e.0 < at + frames) {
                let (points, now) = (queues.entry(param).or_default(), self.now.get_mut(&param).unwrap());
                points.push(((when - at) as i32, *now));
                *now = normal(param, x);
                points.push(((when - at) as i32, *now));
            }
            self.block(input, &mut out, at, frames, Some(&changes(queues)));
            at += frames;
        }
        out
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.stop();
        call!(self.component => base.terminate());
        call!(self.processor => unknown.release());
        call!(self.controller => base.unknown.release());
        let left = call!(self.component => base.unknown.release());
        if !std::thread::panicking() {
            assert_eq!(left, 0);
            assert_eq!(self.failures, 0, "処理に失敗したブロックがある");
            assert_eq!(self.handler.refs.load(Ordering::Relaxed), 1);
        }
    }
}

// ---- 製品 -------------------------------------------------------------------

thread_local! {
    static ALIVE: Cell<usize> = const { Cell::new(0) };
    static TOUCHED: Cell<Option<Face>> = const { Cell::new(None) };
}

/// いくつ生きているかを数える
#[derive(Default)]
struct Counted(Alive);
struct Alive;
impl Default for Alive {
    fn default() -> Self {
        ALIVE.set(ALIVE.get() + 1);
        Alive
    }
}
impl Drop for Alive {
    fn drop(&mut self) {
        ALIVE.set(ALIVE.get() - 1);
    }
}
impl Effect for Counted {
    type Params = Params;
    fn process(&mut self, _: &Params, _: &mut Block) {}
}

/// 音を始めている間に、作り直しが要るつまみを動かされる
#[derive(Default)]
struct Slow(Late);
impl Effect for Slow {
    type Params = Params;
    fn prepare(&mut self, p: &Params, s: &Setup) {
        self.0.prepare(p, s);
        if let Some(face) = TOUCHED.get() {
            face.set(SIZE, 1.0);
        }
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        self.0.process(p, b);
    }
    fn latency(&self, p: &Params) -> usize {
        self.0.latency(p)
    }
}

/// 4 つ目の格子（97〜128 サンプル目）で、level を 0.75 にする
#[derive(Default)]
struct Learner(usize);
impl Effect for Learner {
    type Params = Params;
    fn reset(&mut self) {
        self.0 = 0;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        if self.0 == 3 {
            cx.write(&p.level, 0.75);
        }
        self.0 += 1;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            y.copy_from_slice(x);
        }
    }
}

/// 自動化の線。折れ目のあいだは直線で、同じ時刻の 2 つの折れ目では跳ぶ。初めと終わりは平ら
struct Drawn(Points);
impl Drawn {
    /// 同じ時刻に 2 つあれば、あとのほう
    fn at(&self, x: i32) -> f64 {
        let (mut x1, mut y1) = (-1, self.0[0].1);
        for &(x2, y2) in &self.0 {
            if x < x2 {
                return y1 + (y2 - y1) / f64::from(x2 - x1) * f64::from(x - x1);
            }
            (x1, y1) = (x2, y2);
        }
        y1
    }
    /// `from` から `frames` サンプルのブロックに、VST3 の決まりどおりのホストが送る点。全部の折れ目と、動いている間のブロックの最後
    fn points(&self, from: i32, frames: i32) -> Points {
        let mut out: Points = self.0.iter().filter(|(x, _)| (from..from + frames).contains(x)).map(|(x, y)| (x - from, *y)).collect();
        let (last, before) = (from + frames - 1, (from + frames - 2).max(0));
        if out.last().is_none_or(|x| x.0 < frames - 1) && self.at(before + 1) != self.at(before) {
            out.push((frames - 1, self.at(last)));
        }
        // 頭の点は、値が前のままなら省いてよい
        if let [(0, first), (1.., _), ..] = out[..]
            && from > 0
            && first == self.at(from - 1)
            && out[out.len() - 1].0 == frames - 1
        {
            out.remove(0);
        }
        out
    }
}

const ALL_KNOBS: [u32; 8] = [BYPASS, MIX, OUTPUT, AUTO, DELTA, GAIN, LEVEL, MODE];

// ---- つまみの点 -------------------------------------------------------------

#[test]
fn vst3_点と点のあいだは直線で同じ時刻の_2_点は跳ぶ() {
    let mut dice = Dice(61);
    for song in 0..40 {
        let (mut bends, mut x) = (vec![(0, 0.0)], 0);
        while x < 20000 {
            if dice.below(4) != 0 {
                let most = [60, 3000][dice.below(2)];
                x += 1 + dice.below(most) as i32;
            }
            let before = bends[bends.len() - 1].1;
            bends.push((x, if dice.below(4) == 0 { before } else { dice.unit() }));
            if bends.len() > 2 && bends[bends.len() - 3].0 == x {
                bends.pop(); // 同じ時刻には 2 つまで
            }
        }
        let (curve, mut host) = (Drawn(bends), host::<Scope>(&[]));
        let (mut worst, mut held, mut at) = (0.0_f64, 0.0, 0);
        while at < 20000 {
            let most = [40, 700, 700][dice.below(3)];
            let frames = 1 + dice.below(most);
            let (input, mut out) = (Audio::new(frames), Audio::new(frames));
            host.block(&input, &mut out, 0, frames, Some(&changes([(LEVEL, curve.points(at, frames as i32))])));
            for y in &out.0[1] {
                if at % GRID as i32 == 0 {
                    held = curve.at(at);
                }
                worst = worst.max((f64::from(*y) - held).abs());
                at += 1;
            }
        }
        assert!(worst < 1e-6, "{song} 曲目で {worst}");
    }
}

#[test]
fn vst3_折れ目がどこにあってもブロックの長さで動きが変わらない() {
    let mut dice = Dice(63);
    for song in 0..20 {
        let (mut bends, mut x) = (vec![(0, 0.5)], 0);
        while x < 20000 {
            let most = [60, 900][dice.below(2)];
            x += 1 + dice.below(most) as i32;
            bends.push((x, (dice.below(1001) as f64) / 1000.0));
        }
        let curve = Drawn(bends);
        let play = |cut: usize| {
            let (mut host, input, mut out) = (host::<Scope>(&[]), Audio::new(20000), Audio::new(20000));
            for at in (0..20000).step_by(cut) {
                let frames = cut.min(20000 - at);
                host.block(&input, &mut out, at, frames, Some(&changes([(GAIN, curve.points(at as i32, frames as i32))])));
            }
            out
        };
        let whole = play(20000);
        for cut in [32, 37, 100, 480, 1024] {
            let worst = play(cut).worst_db(&whole);
            assert!(worst < -90.0, "{song} 曲目、{cut} ずつ：{worst} dB");
        }
    }
}

#[test]
fn vst3_折れ目の点しか送らないホストでもブロックの長さで音が変わらない() {
    let bends = [(700, 0.2), (1500, 0.6), (5000, 0.9), (5021, 0.7), (9333, 0.4), (12288, 0.5), (12800, 0.3), (15001, 1.0), (20481, 0.0)];
    let input = Audio::noise_of(24000, 0.5, 5);
    let play = |cut: usize| {
        let (mut host, mut out) = (host::<Gain>(&[]), Audio::new(input.len()));
        for at in (0..input.len()).step_by(cut) {
            let frames = cut.min(input.len() - at);
            let points: Points = bends.iter().filter(|x| (at..at + frames).contains(&x.0)).map(|x| ((x.0 - at) as i32, x.1)).collect();
            let list = if points.is_empty() { vec![] } else { vec![(GAIN, points)] };
            host.block(&input, &mut out, at, frames, Some(&changes(list)));
        }
        out
    };
    let once = play(32);
    for cut in [1, 37, 64, 480, 1024, 2048, 4096] {
        assert_eq!(play(cut).differs_at(&once), None, "{cut} ずつ");
    }
}

#[test]
fn vst3_段階のつまみは点の時刻で切り替わり途中の段階を通らない() {
    for time in [0_usize, 1, 31, 32, 33, 100, 199] {
        let (mut host, input, mut out) = (host::<Digits>(&[]), Audio::new(300), Audio::new(300));
        host.block(&input, &mut out, 0, 200, Some(&changes([(MODE, vec![(time as i32, 1.0)])])));
        host.block(&input, &mut out, 200, 100, None);
        let head = time.next_multiple_of(GRID);
        assert_eq!(out.0[0], Audio::make(300, |_, i| if i >= head { 2.0 } else { 0.0 }).0[0], "{time} サンプル目");
    }
}

#[test]
fn vst3_値と段階の番号の対応は決まりのとおり() {
    let mut host = host::<Digits>(&[]);
    // 最後は、計算の誤差で 1 をわずかに超えた値
    for (value, step) in [(0.0, 0.0), (0.33, 0.0), (0.34, 1.0), (0.5, 1.0), (0.66, 1.0), (0.67, 2.0), (1.0, 2.0), (1.000_000_000_000_000_2, 2.0)] {
        assert!(host.set(MODE, value));
        assert_eq!(host.value(MODE), step / 2.0, "{value}");
        let (input, mut out) = (Audio::new(64), Audio::new(64));
        host.block(&input, &mut out, 0, 64, Some(&changes([(MODE, vec![(0, value)])])));
        assert_eq!(f64::from(out.0[0][63]), step, "{value}");
    }
}

#[test]
fn vst3_変な点でも落ちず範囲の中に収まり並びの最後の値に落ち着く() {
    for (what, points, last) in [
        ("順番が逆", vec![(50, 0.9), (10, 0.1)], 0.1),
        ("ブロックより後ろ", vec![(20, 0.4), (5000, 0.8)], 0.8),
        ("ブロックより前", vec![(-7, 0.3), (-7, 0.6)], 0.6),
        ("いちばん端の時刻", vec![(i32::MIN, 0.1), (i32::MAX, 0.7)], 0.7),
        ("範囲の外の値", vec![(5, -3.0), (60, 7.0)], 1.0),
        ("有限でない値", vec![(5, f64::INFINITY), (40, f64::NEG_INFINITY), (60, f64::NAN)], 0.0),
        ("点が 0 個", vec![], 0.5),
    ] {
        let (mut host, input, mut out) = (host::<Scope>(&[(LEVEL, 0.5)]), Audio::new(200), Audio::new(200));
        host.block(&input, &mut out, 0, 100, Some(&changes([(LEVEL, points)])));
        host.block(&input, &mut out, 100, 100, None);
        assert!(out.0[1].iter().all(|x| (0.0..=1.0).contains(x)), "{what}");
        assert_eq!(out.0[1][199], last as f32, "{what}");
        assert_eq!(host.value(LEVEL), last, "{what}");
    }
}

#[test]
fn vst3_知らない番号や読めない点や多すぎる列があってもほかのつまみは効く() {
    let mut list = vec![None, queue(LEVEL, vec![(0, 0.0); 3], false)];
    list.extend([0, 999, u32::MAX].map(|unknown| queue(unknown, vec![(0, 1.0)], true)));
    list.extend((0..40).map(|k| queue(LEVEL, vec![(0, f64::from(k) / 40.0), (10, 0.75)], true)));
    list.push(queue(GAIN, vec![(0, 1.0)], true));

    let (mut host, input, mut out) = (host::<Scope>(&[]), Audio::new(48000), Audio::new(48000));
    host.block(&input, &mut out, 0, 100, Some(&all_changes(list)));
    host.block(&input, &mut out, 100, 47900, None);
    assert_eq!([out.0[0][47999], out.0[1][47999]], [12.0, 0.75]);
}

// ---- 音 ---------------------------------------------------------------------

#[test]
fn vst3_どこで切っても_clap_と_1_ビットも違わない() {
    let (input, events) = (Audio::noise(20000), moves(20000, 200, &ALL_KNOBS, 62));
    let clap = rig::<Echo>(&[]).play(&input, &events, 1024);
    for cut in [1, 7, 32, 37, 64, 1024, -1, -2] {
        assert_eq!(host::<Echo>(&[]).play(&input, &events, cut).differs_at(&clap), None, "{cut} ずつ");
    }
}

#[test]
fn vst3_フレームが_0_でもつまみは変わる() {
    let mut host = host::<Scope>(&[]);
    let turns = changes([(LEVEL, vec![(0, 0.25), (0, 0.75)]), (MODE, vec![(0, 1.0)])]);
    for frames in [0, -1] {
        host.process(&mut abi::ProcessData { in_changes: turns.object(), ..blank(frames) });
    }
    assert_eq!([host.value(LEVEL), host.value(MODE)], [0.75, 1.0]);
    assert_eq!(host.run(&Audio::new(64)).0[1][0], 0.75);
}

#[test]
fn vst3_入力や出力の場所がなくても落ちずある分は正しい() {
    type Buffers<'a> = Option<&'a mut [*mut f32]>;
    fn run(from: Buffers, inputs: i32, to: Buffers, outputs: i32) {
        let mut host = host::<Gain>(&[(GAIN, 60.0 / 72.0)]); // 0 dB
        let bus = |x: Buffers| x.map_or(bus(2, null_mut()), |x| bus(x.len() as i32, x.as_mut_ptr()));
        let (mut input, mut output) = (bus(from), bus(to));
        host.process(&mut abi::ProcessData {
            input_count: inputs, output_count: outputs, inputs: if inputs > 0 { &mut input } else { null_mut() },
            outputs: if outputs > 0 { &mut output } else { null_mut() }, ..blank(100)
        });
    }
    let (input, silence) = (Audio::noise(100), Audio::new(100));
    let mut both = input.0.each_ref().map(|c| c.as_ptr().cast_mut());
    let mut right = [null_mut(), both[1]];
    let heard = |from: Buffers, inputs| {
        let mut out = Audio::noise_of(100, 1.0, 9);
        run(from, inputs, Some(&mut out.0.each_mut().map(|c| c.as_mut_ptr())), 1);
        out
    };
    assert_eq!(heard(Some(&mut both), 1), input);
    assert_eq!(heard(Some(&mut both), 0), silence);
    assert_eq!(heard(None, 1), silence);
    assert_eq!(heard(Some(&mut [null_mut(); 2]), 1), silence);
    assert_eq!(heard(Some(&mut right), 1), Audio::make(100, |c, i| if c == 0 { 0.0 } else { input.0[1][i].into() }));

    run(Some(&mut both), 1, None, 0);
    run(Some(&mut both), 1, None, 1);
    run(Some(&mut both), 1, Some(&mut [null_mut(); 2]), 1);
    let mut only = vec![0.0; 100];
    run(Some(&mut both), 1, Some(&mut [null_mut(), only.as_mut_ptr()]), 1);
    assert_eq!(only, input.0[1]);
    run(Some(&mut both), 1, Some(&mut [null_mut(), null_mut(), only.as_mut_ptr()]), 1);
    assert_eq!(only, silence.0[0]); // 決めた数より多いチャンネルは無音
}

#[test]
fn vst3_入力と出力が同じ場所でも同じ音() {
    let input = Audio::noise(5000);
    let (apart, mut host, mut same) = (host::<Echo>(&[]).run(&input), host::<Echo>(&[]), input);
    for at in (0..5000).step_by(50) {
        let mut both = same.0.each_mut().map(|c| c[at..].as_mut_ptr());
        let (mut from, mut to) = (bus(2, both.as_mut_ptr()), bus(2, both.as_mut_ptr()));
        host.process(&mut abi::ProcessData { input_count: 1, output_count: 1, inputs: &mut from, outputs: &mut to, ..blank(50) });
    }
    assert_eq!(same.differs_at(&apart), None);
}

#[test]
fn vst3_音の計算の途中で_panic_が起きたら無音にしてエラーを返し入れ直すとまた鳴る() {
    let (mut trips, input, none) = (host::<Trips>(&[]), Audio::noise(64), Audio::new(64));
    assert_eq!(trips.run(&input), input);
    assert_eq!(trips.play(&input, &[(0, MODE, 1.0)], 64), none);
    assert_eq!(trips.failures, 1);
    assert_eq!(trips.run(&input), none);
    assert_eq!(std::mem::take(&mut trips.failures), 2);
    trips.stop();
    trips.start(48000.0);
    assert_eq!(trips.play(&input, &[(0, MODE, 0.0)], 64), input);
}

#[test]
fn vst3_サイドチェーンの音と曲の速さと位置が製品に届く() {
    let (mut host, key) = (side_host::<Key>(), Audio::noise(640));
    let position = abi::Position {
        state: 0, rate: 48000.0, project_samples: 0, system_time: 0, continuous_samples: 0, project_beats: 7.25, bar_beats: 6.0, cycle_start: 0.0,
        cycle_end: 0.0, tempo: 90.0, numerator: 3, denominator: 8, chord: [0; 4], smpte: 0, frame_rate: [0; 2], next_clock: 0,
    };
    host.side = Some(key.clone());
    host.connect(true);
    host.context = Some(position);
    assert_eq!(host.play(&Audio::new(640), &[], 32), key);
    assert_eq!(HEARD.get(), Some(Transport::default())); // 「分かる」という印のないものは、使わない

    let state = abi::IS_PLAYING | abi::HAS_TEMPO | abi::HAS_BEATS | abi::HAS_BAR | abi::HAS_METER;
    host.context = Some(abi::Position { state, ..position });
    host.play(&Audio::new(640), &[], 32);
    assert_eq!(HEARD.get(), Some(Transport { playing: true, tempo: 90.0, beat: 7.25, bar: 6.0, numerator: 3, denominator: 8 }));

    host.stop();
    let (mut ins, mut outs) = ([abi::STEREO, abi::MONO], [abi::STEREO]);
    assert_eq!(call!(host.processor => set_bus_arrangements(ins.as_mut_ptr(), 2, outs.as_mut_ptr(), 1)), Answer::OK);
    host.start(48000.0);
    host.side_channels = 1; // モノラルなら、左右の両方に入る
    assert_eq!(host.play(&Audio::new(640), &[], 32), Audio::make(640, |_, i| key.0[0][i].into()));
}

#[test]
fn vst3_つながっていないサイドチェーンは製品には_none_で届く() {
    let (mut host, input) = (side_host::<Key>(), Audio::noise(64));
    host.side = Some(Audio::new(64));
    host.run(&input);
    assert!(!CONNECTED.get()); // どの口も、ホストが入れるまでは切れている（VST3 の決まり）
    for on in [true, false] {
        host.connect(on);
        host.run(&input);
        assert_eq!(CONNECTED.get(), on);
    }
}

#[test]
fn vst3_無音の印は音の入ったブロックに付かず休んでいる間は付く() {
    let input = Audio::bursts(60000, 300, 3000, 63);
    let check = |mut host: Host| {
        let (mut out, mut before, mut silent) = (Audio::new(input.len()), false, 0);
        for at in (0..input.len()).step_by(40) {
            let flags = host.block(&input, &mut out, at, 40, None);
            assert!(flags == 0 || (flags == 3 && out.is_quiet(at..at + 40)), "{at}：音があるのに {flags}");
            assert!(!before || flags == 3 || !input.is_quiet(at..at + 40), "{at}：休んでいたのに、無音でなくなった");
            before = flags == 3;
            silent += usize::from(before);
        }
        assert!(silent > 100, "{silent}");
    };
    check(host::<Gain>(&[]));
    check(host::<Late>(&[]));
    check(host::<Echo>(&[]));
}

#[test]
fn vst3_止めて再開したあとは新しく作ったときと_1_ビットも違わない() {
    let input = Audio::noise(5000);
    let (fresh, mut host) = (host::<Echo>(&[]).run(&input), host::<Echo>(&[]));
    host.run(&Audio::noise(1001));
    host.pause(true);
    host.pause(false);
    assert_eq!(host.run(&input).differs_at(&fresh), None);
    host.stop();
    host.start(96000.0);
    host.run(&Audio::noise(1001));
    host.stop();
    host.start(48000.0);
    assert_eq!(host.run(&input).differs_at(&fresh), None);
}

#[test]
fn vst3_止めている間に呼ばれたら無音を出す() {
    let (mut host, mut out) = (host::<Gain>(&[]), Audio::noise(64));
    host.stop();
    assert_eq!(host.block(&Audio::noise(64), &mut out, 0, 64, None), 3);
    assert_eq!(out, Audio::new(64));
    host.start(48000.0);
}

// ---- つまみの一覧、保存、並び -----------------------------------------------

#[test]
fn vst3_つまみの一覧と表示の文字() {
    let host = host::<Gain>(&[]);
    assert_eq!(call!(host.controller => param_count()) as usize, INFO.params.len());
    for (i, p) in INFO.params.iter().enumerate() {
        let info = ask::<abi::ParamInfo>(|to| call!(host.controller => param_info(i as i32, to))).unwrap();
        assert_eq!((info.id, info.step_count as usize), (p.n, p.steps.len().saturating_sub(1)));
        assert_eq!(info.flags & abi::IS_BYPASS != 0, i == 0);
        assert_eq!(host.value(p.n), info.default);
        for value in [0.0, 0.2, 0.5, 0.9, 1.0] {
            let text = host.text(p.n, value).unwrap();
            assert_eq!(host.text(p.n, host.parse(p.n, &text).unwrap()), Some(text));
        }
    }
    assert!(ask::<abi::ParamInfo>(|to| call!(host.controller => param_info(-1, to))).is_none());
    assert_eq!(host.text(GAIN, 0.5).as_deref(), Some("-24.0 dB"));
    assert_eq!(call!(host.controller => to_plain(GAIN, 0.5)), -24.0);
    assert_eq!(call!(host.controller => to_normal(GAIN, -24.0)), 0.5);
    assert_eq!((host.text(999, 0.5), host.parse(999, "0"), host.set(999, 0.5)), (None, None, false));
}

#[test]
fn vst3_保存は_clap_と同じ中身で少しずつ渡されても後ろに別のデータがあってもよい() {
    let settings = [(GAIN, 0.3), (MIX, 0.5), (MODE, 2.0), (SIZE, 1.0)];
    let (one, saved) = (host::<Gain>(&settings), rig::<Gain>(&settings).save());
    for step in [1, 13, usize::MAX] {
        assert_eq!(one.save_by(step), saved);
        let other = host::<Gain>(&[]);
        assert_eq!(other.load_by(&[&saved, "別のデータ".as_bytes()].concat(), step), (true, saved.len()));
        assert_eq!(other.save(), saved);
        assert_eq!(other.value(MODE), 1.0);
    }
    assert!(!one.load(&saved[..50]));
    assert_ne!(call!(one.component => set_state(null_mut())), Answer::OK);
    assert_eq!(one.save(), saved);
}

#[test]
fn vst3_サイドチェーンを使わないと言われても主の並びの頼みは受ける() {
    let host = side_host::<Key>();
    host.stop();
    let (mut ins, mut outs) = ([abi::MONO, abi::NO_SPEAKERS], [abi::MONO]);
    assert_eq!(call!(host.processor => set_bus_arrangements(ins.as_mut_ptr(), 2, outs.as_mut_ptr(), 1)), Answer::OK);
    assert_eq!(ask(|to| call!(host.processor => bus_arrangement(abi::INPUT, 0, to))), Some(abi::MONO));
    host.start(48000.0);
}

// ---- 作り直し ---------------------------------------------------------------

#[test]
fn vst3_作り直しの頼みは音声スレッドで起きてもメインスレッドから_1_回だけ伝わる() {
    let mut host = host::<Late>(&[]);
    std::thread::scope(|scope| {
        scope.spawn(|| host.play(&Audio::noise(200), &[(100, SIZE, 1.0)], 64));
    });
    assert_eq!((host.asked().restarts(), host.latency()), (0, 100));
    for _ in 0..2 {
        assert_eq!(host.value(SIZE), 1.0);
        assert_eq!(host.asked().restarts(), 1);
    }
    host.stop();
    host.start(48000.0);
    assert_eq!(host.latency(), 1000);
    assert!(host.set(SIZE, 0.0));
    assert_eq!(host.asked().restarts(), 2);
}

#[test]
fn vst3_作り直しは決まりどおりに頼み応じないホストにはもっと強く頼む() {
    const STRONG: i32 = abi::RELOAD_COMPONENT | abi::LATENCY_CHANGED;
    let ask = |host: &Host| {
        host.asked().take_flags();
        host.set(SIZE, 1.0 - host.value(SIZE));
        host.asked().take_flags()
    };
    for (obeys, asked) in [(abi::LATENCY_CHANGED, &[abi::LATENCY_CHANGED][..]), (abi::RELOAD_COMPONENT, &[abi::LATENCY_CHANGED, STRONG])] {
        let host = host::<Late>(&[]);
        host.asked().obeys.set(Some((host.face, obeys)));
        assert_eq!(ask(&host), asked);
        assert_eq!(host.latency(), 1000);
        ask(&host);
        assert_eq!(host.latency(), 100);
        host.asked().obeys.set(None);
    }
    let deaf = host::<Late>(&[]);
    for _ in 0..3 {
        assert_eq!(ask(&deaf), [abi::LATENCY_CHANGED, STRONG]); // 断られても、次に変わったらまた頼む
    }
    assert_eq!(deaf.latency(), 100);
}

#[test]
fn vst3_音の処理の途中ではメインスレッドで処理するホストにも作り直しを頼まない() {
    let mut host = host::<Late>(&[]);
    host.play(&Audio::noise(200), &[(100, SIZE, 1.0)], 64);
    assert_eq!(host.asked().take_flags(), []);
    host.value(SIZE);
    assert_eq!(host.asked().restarts(), 1);
    assert!(!host.asked().tangled.load(Ordering::Relaxed));
}

#[test]
fn vst3_音を始めている間に作り直しが要るつまみがまた変わったらもう一度頼む() {
    let host = host::<Slow>(&[]);
    host.stop();
    TOUCHED.set(Some(host.face));
    host.asked().take_flags();
    host.start(48000.0);
    TOUCHED.set(None);
    assert_eq!((host.latency(), host.asked().restarts()), (100, 1));
    host.stop();
    host.start(48000.0);
    assert_eq!(host.latency(), 1000);
}

// ---- 製品が決めた値 ---------------------------------------------------------

#[test]
fn vst3_製品が決めた値は_1_回だけホストに届く() {
    let mut host = host::<Learner>(&[]);
    host.told = Some(changes([]));
    host.run(&Audio::noise(1000));
    let told: Vec<_> = host.told.as_ref().unwrap().data.borrow().iter().flatten().map(|x| (x.data.param, x.data.points.borrow().clone())).collect();
    assert!(matches!(&told[..], [(LEVEL, points)] if matches!(points[..], [(_, 0.75)])), "{told:?}");
    // 音の処理の途中では呼ばず、利用者が動かしたのと同じ形でも、1 回だけ伝える
    assert_eq!(*host.asked().edits.lock().unwrap(), []);
    for _ in 0..2 {
        assert_eq!(host.value(LEVEL), 0.75);
        assert_eq!(*host.asked().edits.lock().unwrap(), [(LEVEL, -1.0), (LEVEL, 0.75), (LEVEL, -2.0)]);
    }
}

#[test]
fn vst3_製品が決めた値はその前にホストが送った値では消えずあとから送った値では変わる() {
    let all: [(&[Event], f64); 3] = [
        (&[(10, LEVEL, 0.2)], 0.75),
        (&[(10, LEVEL, 0.2), (900, GAIN, 0.6)], 0.75), // ほかのつまみの点が、まだ続く
        (&[(10, LEVEL, 0.2), (500, LEVEL, 0.3)], 0.3),
    ];
    for (events, last) in all {
        let mut host = host::<Learner>(&[]);
        host.play(&Audio::noise(1000), events, 1000);
        assert!((host.value(LEVEL) - last).abs() < 1e-9, "{events:?} で {}", host.value(LEVEL));
    }
}

// ---- 部品とスレッド ---------------------------------------------------------

#[test]
fn vst3_最後の_1_つを放したときに消える() {
    let product = Product::of::<Counted>();
    let it = create(product, &abi::COMPONENT).unwrap();
    assert_eq!(ALIVE.get(), 1);
    let release = |it: *mut Object<abi::Component>| call!(it => base.unknown.release());
    for id in [abi::UNKNOWN, abi::PLUGIN_BASE, abi::PROCESSOR, abi::CONTROLLER] {
        let other: *mut Object<abi::Unknown> = query(it, &id).unwrap();
        assert_eq!(call!(other => add_ref()), 3);
        assert_eq!([release(it), release(it)], [2, 1]);
    }
    let mut unknown = it.cast();
    assert_eq!(call!(it => base.unknown.query(&abi::STREAM, &mut unknown)), Answer::NO_INTERFACE);
    assert!(unknown.is_null());

    let (first, second) = (handler(), handler());
    let controller: *mut Object<abi::Controller> = query(it, &abi::CONTROLLER).unwrap();
    for x in [&first, &first, &second, &first] {
        call!(controller => set_handler(x.object()));
    }
    assert_eq!([&first, &second].map(|x| x.refs.load(Ordering::Relaxed)), [2, 1]);
    assert_eq!((call!(controller => base.unknown.release()), ALIVE.get()), (1, 1));
    assert_eq!((release(it), ALIVE.get()), (0, 0));
    assert_eq!(first.refs.load(Ordering::Relaxed), 1); // terminate() を呼ばれずに捨てられても、返す

    assert!(create(product, &abi::STREAM).is_none());
    let factory = factory_of(product);
    assert!(ask::<*mut c_void>(|to| call!(factory => create(&abi::COMPONENT, &abi::COMPONENT, to))).is_none()); // 知らない製品の番号
    assert_eq!(ALIVE.get(), 0);
}

#[test]
fn vst3_製品を作る途中で_panic_が起きたら作れないと答える() {
    struct Refuses;
    impl Default for Refuses {
        fn default() -> Self {
            panic!("作りたくない")
        }
    }
    impl Effect for Refuses {
        type Params = Params;
        fn process(&mut self, _: &Params, _: &mut Block) {}
    }
    let factory = factory_of(Product::of::<Refuses>());
    let mut made = factory.cast();
    assert_ne!(call!(factory => create(&abi::class_id(&INFO), &abi::COMPONENT, &mut made)), Answer::OK);
    assert!(made.is_null());
}

#[test]
fn vst3_音を処理しながらメインスレッドで保存と読み込みとつまみの操作を続ける() {
    let states = [host::<Late>(&[(GAIN, 0.2)]).save(), host::<Late>(&[(MIX, 0.2), (MODE, 2.0)]).save()];
    let mut host = host::<Late>(&[]);
    let (face, stop, rounds) = (host.face, AtomicBool::new(false), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let input = Audio::bursts(4800, 900, 900, 64);
            let events = moves(4800, 100, &[BYPASS, MIX, AUTO, GAIN, MODE, SIZE], 65); // 作り直しは、こちらだけが頼む
            while !stop.load(Ordering::Relaxed) {
                host.play(&input, &events, -1);
                rounds.fetch_add(1, Ordering::Relaxed);
            }
        });
        let mut k = 0;
        while k < 1000 || rounds.load(Ordering::Relaxed) < 10 {
            assert!(face.load(&states[k % 2]));
            assert_eq!(face.save().len(), states[0].len());
            let param = 1 + k as u32 % (SIZE - 1);
            assert!(face.text(param, face.value(param)).is_some());
            assert!(face.set(param, (k % 11) as f64 / 10.0));
            assert!(call!(face.processor => tail()) >= face.latency());
            k += 1;
        }
        stop.store(true, Ordering::Relaxed);
    });
    host.value(SIZE); // 最後に起きた頼みは、次に呼ばれたときに届く
    assert!(host.asked().restarts() > 0); // 応じないホストなので、変わるたびにまた頼む
}

#[test]
fn vst3_音声スレッドでメモリを確保も解放もしない() {
    let (mut host, before) = (host::<Echo>(&[]), alloc::calls());
    host.play(&Audio::bursts(48000, 900, 3000, 66), &moves(48000, 50, &ALL_KNOBS, 67), -3);
    assert_eq!(alloc::calls(), before);
}

// ---- 窓 ----

/// 窓の外の枠と、時計。どちらも、同じ部品の別の口
mod frame {
    use super::*;

    #[derive(Default)]
    pub struct Outside {
        pub clock: Cell<Option<*const Piece<abi::RunLoop, Outside>>>,
        pub timer: Cell<Option<(*mut Object<abi::Timer>, u64)>>,
        pub resized: Cell<Option<abi::Rect>>,
        pub sizes: Cell<bool>, // 頼まれた大きさにする
    }
    pub type Frame = Piece<abi::Frame, Outside>;
    pub type Clock = Piece<abi::RunLoop, Outside>;

    pub fn frame(clock: Option<&Clock>) -> Box<Frame> {
        unsafe extern "system" fn query(this: *mut c_void, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
            // SAFETY: queue() に書いたとおり
            unsafe {
                let me = Frame::at(this);
                let found = match *id {
                    abi::FRAME => Some(this),
                    abi::RUN_LOOP => me.data.clock.get().map(|clock| {
                        (*clock).refs.fetch_add(1, Ordering::Relaxed);
                        clock.cast_mut().cast()
                    }),
                    _ => None,
                };
                if found == Some(this) {
                    me.refs.fetch_add(1, Ordering::Relaxed);
                }
                to.write(found.unwrap_or(null_mut()));
                if found.is_some() { Answer::OK } else { Answer::NO_INTERFACE }
            }
        }
        unsafe extern "system" fn resize(this: *mut c_void, view: *mut Object<abi::View>, to: *mut abi::Rect) -> Answer {
            // SAFETY: queue() に書いたとおり
            let me = unsafe { Frame::at(this) };
            // SAFETY: 同じ
            me.data.resized.set(Some(unsafe { *to }));
            if me.data.sizes.get() { call!(view => on_size(to)) } else { Answer::NO }
        }
        static TABLE: abi::Frame = abi::Frame { unknown: abi::Unknown { query, ..Frame::UNKNOWN }, resize };
        Frame::of(&TABLE, Outside { clock: Cell::new(clock.map(std::ptr::from_ref)), sizes: Cell::new(true), ..Outside::default() })
    }
    pub fn clock() -> Box<Clock> {
        unsafe extern "system" fn events(_: *mut c_void, _: *mut c_void, _: i32) -> Answer {
            Answer::NOT_IMPLEMENTED
        }
        unsafe extern "system" fn no_events(_: *mut c_void, _: *mut c_void) -> Answer {
            Answer::NOT_IMPLEMENTED
        }
        unsafe extern "system" fn start(this: *mut c_void, timer: *mut Object<abi::Timer>, period: u64) -> Answer {
            // SAFETY: queue() に書いたとおり
            unsafe { Clock::at(this) }.data.timer.set(Some((timer, period)));
            Answer::OK
        }
        unsafe extern "system" fn stop(this: *mut c_void, timer: *mut Object<abi::Timer>) -> Answer {
            // SAFETY: queue() に書いたとおり
            let before = unsafe { Clock::at(this) }.data.timer.take();
            (before.map(|(timer, _)| timer) == Some(timer)).into()
        }
        static TABLE: abi::RunLoop =
            abi::RunLoop { unknown: Clock::UNKNOWN, register_events: events, unregister_events: no_events, register_timer: start, unregister_timer: stop };
        Clock::of(&TABLE, Outside::default())
    }
}

#[test]
fn 窓_vst3_開いて引くとホストに伝わり_閉じると全部返す() {
    use super::window::{Peer, Server, check, fresh_of, middle};
    use crate::window::KIND;
    let _server = Server::start();
    let mut peer = Peer::new();
    let host = host::<Scope>(&[]);
    let view = |name: &CStr| call!(host.controller => create_view(name.as_ptr())).cast::<Object<abi::View>>();
    assert!(view(c"other").is_null());
    let view = view(abi::EDITOR);
    let parent = std::ptr::without_provenance_mut::<c_void>(peer.parent);
    let size = || ask::<abi::Rect>(|to| call!(view => size(to))).unwrap();

    // 時計のないホストには、断る
    assert_eq!(call!(view => is_supported(KIND.1.as_ptr())), Answer::OK);
    assert_ne!(call!(view => is_supported(c"other".as_ptr())), Answer::OK);
    let bare = frame::frame(None);
    if cfg!(target_os = "linux") {
        assert_ne!(call!(view => attached(parent, KIND.1.as_ptr())), Answer::OK);
        assert_eq!(call!(view => set_frame(bare.object())), Answer::OK);
        assert_ne!(call!(view => attached(parent, KIND.1.as_ptr())), Answer::OK);
    }

    let clock = frame::clock();
    let frame = frame::frame(Some(&clock));
    assert_eq!(call!(view => set_frame(frame.object())), Answer::OK);
    assert_eq!(bare.refs.load(Ordering::Relaxed), 1, "前の枠を返す");
    assert_eq!(call!(view => attached(parent, KIND.1.as_ptr())), Answer::OK);
    // Linux のほかでは、窓が自分の時計を持つ
    #[cfg(not(target_os = "linux"))]
    let beat = super::window::wait_for_clock;
    #[cfg(target_os = "linux")]
    let beat = {
        let (timer, period) = clock.data.timer.get().unwrap();
        assert_eq!(period, 16);
        move || call!(timer => on_timer())
    };
    beat();
    let window = peer.children()[0];
    let shown = |peer: &mut Peer, zoom: f32| {
        let (w, h) = (size().right as u32, size().bottom as u32);
        let values: Vec<f64> = INFO.params.iter().map(|p| host.value(p.n) * if p.steps.is_empty() { 1.0 } else { p.steps.len() as f64 - 1.0 }).collect();
        check(&peer.picture(window, w, h), &fresh_of(&values, w, h), w, &format!("拡大 {zoom} の絵"));
    };
    shown(&mut peer, 1.0);

    let (x, y) = middle(LEVEL);
    peer.press(window, x, y);
    peer.drag(window, x, y - 50.0);
    beat();
    peer.release(window, x, y - 50.0);
    beat();
    let edits = std::mem::take(&mut *host.handler.data.edits.lock().unwrap());
    assert_eq!(edits.len(), 3, "{edits:?}");
    assert!((edits[1].1 - 0.25).abs() < 1e-9 && edits.iter().all(|edit| edit.0 == LEVEL) && (edits[0].1, edits[2].1) == (-1.0, -2.0));
    assert!((host.value(LEVEL) - 0.25).abs() < 1e-9);

    // 画面の細かさを変えると、枠に頼んで大きくする
    let scaling = query::<_, abi::Scaling>(view, &abi::SCALING).unwrap();
    let before = size();
    let zoom = if cfg!(target_os = "macos") { 1.0 } else { 2.0 }; // macOS では、OS が受け持つので、断る
    assert_eq!(call!(scaling => set(2.0)) == Answer::OK, zoom == 2.0);
    assert_ne!(call!(scaling => set(f32::NAN)), Answer::OK);
    call!(scaling => unknown.release());
    assert_eq!(frame.data.resized.get(), (zoom == 2.0).then(size));
    assert_eq!(size().right, before.right * zoom as i32);
    let start = std::time::Instant::now();
    while start.elapsed().as_millis() < 700 {
        beat();
    }
    shown(&mut peer, zoom);
    let mut wanted = abi::Rect { left: 10, top: 20, right: 10 + before.right * 3, bottom: 25 };
    assert_eq!(call!(view => check_size(&raw mut wanted)), Answer::OK);
    // 高さが足りないので、いちばん小さい大きさ（4 分の 3）になる
    assert_eq!((wanted.left, wanted.top, wanted.right - 10), (10, 20, (f64::from(before.right) * 0.75 * f64::from(zoom)).round() as i32));

    // つかんだまま閉じても、動かし終わりを伝える
    peer.press(window, x * zoom, y * zoom);
    beat();
    assert_eq!(call!(view => removed()), Answer::OK);
    assert_eq!(*host.handler.data.edits.lock().unwrap(), [(LEVEL, -1.0), (LEVEL, -2.0)]);
    assert_eq!(clock.data.timer.get(), None);
    // もう一度開いて、閉じずに最後の 1 つを放す
    assert_eq!(call!(view => attached(parent, KIND.1.as_ptr())), Answer::OK);
    assert_eq!(call!(view => unknown.release()), 0);
    assert_eq!(clock.data.timer.get(), None);
    assert_eq!((clock.refs.load(Ordering::Relaxed), frame.refs.load(Ordering::Relaxed)), (1, 1));
}

// ---- 音符 -------------------------------------------------------------------

type Events = Piece<abi::Events, RefCell<Vec<abi::Event>>>;
fn events(list: Vec<abi::Event>) -> Box<Events> {
    unsafe extern "system" fn count(this: *mut c_void) -> i32 {
        // SAFETY: queue() に書いたとおり
        unsafe { Events::at(this) }.data.borrow().len() as i32
    }
    unsafe extern "system" fn get(this: *mut c_void, i: i32, to: *mut abi::Event) -> Answer {
        // SAFETY: queue() に書いたとおり
        unsafe { to.write(Events::at(this).data.borrow()[i as usize]) };
        Answer::OK
    }
    unsafe extern "system" fn add(this: *mut c_void, from: *mut abi::Event) -> Answer {
        // SAFETY: queue() に書いたとおり
        unsafe { Events::at(this).data.borrow_mut().push(*from) };
        Answer::OK
    }
    static TABLE: abi::Events = abi::Events { unknown: Events::UNKNOWN, count, get, add };
    Events::of(&TABLE, list.into())
}
fn synth() -> Host {
    Host::new(product_of::<notes::Chimes>(&notes::SYNTH), &[])
}
/// コントローラーを受け取る、隠したつまみの番号
fn hand(host: &Host, channel: i16, controller: i16) -> Option<u32> {
    let mapping = query::<_, abi::Mapping>(host.controller, &abi::MAPPING)?;
    let id = ask(|to| call!(mapping => assignment(0, channel, controller, to)));
    call!(mapping => unknown.release());
    id
}

#[test]
fn vst3_音符が届く() {
    let whole = notes::plain_song();
    for length in [1, 64, 511, 4096] {
        let mut host = synth();
        let [bend, wheel, pedal] = [129, 1, 64].map(|controller| hand(&host, 0, controller).unwrap());
        let mut out = Audio::new(whole.len());
        for at in (0..whole.len()).step_by(length) {
            let frames = length.min(whole.len() - at);
            let (mut list, mut queues): (Vec<abi::Event>, BTreeMap<u32, Points>) = Default::default();
            for (when, message) in notes::SONG.iter().filter(|x| (at..at + frames).contains(&x.0)) {
                let time = (when - at) as i32;
                let note = |kind, key: u8, a, b| abi::Event { time, kind, channel: 0, key: key.into(), a, b, ..abi::Event::default() };
                let mut point = |param, x| queues.entry(param).or_default().push((time, x));
                match *message {
                    Message::On { key, force, .. } => list.push(note(abi::NOTE_ON, key, 0.0, force)),
                    Message::Off { key, force, .. } => list.push(note(abi::NOTE_OFF, key.unwrap(), force, 0.0)),
                    Message::Pedal { down, .. } => point(pedal, f64::from(u8::from(down))),
                    Message::Bend(x) => point(bend, if x == 0.0 { 8192.0 / 16383.0 } else { f64::from(x) * 0.5 + 0.5 }),
                    Message::Wheel(x) => point(wheel, x.into()),
                    _ => unreachable!(),
                }
            }
            queues.entry(GAIN).or_default().push((frames as i32 / 2, 0.3)); // 間につまみの動きが挟まっても、音符は遅れない
            let (list, queues) = (events(list), changes(queues));
            let mut to = out.0.each_mut().map(|c| c[at..].as_mut_ptr());
            let mut output = bus(2, to.as_mut_ptr());
            host.process(&mut abi::ProcessData { output_count: 1, outputs: &mut output, in_changes: queues.object(), in_events: list.object(), ..blank(frames as i32) });
        }
        assert_eq!(notes::first_difference(&out.0[0], &whole), None, "{length}");
    }
}

#[test]
fn vst3_楽器の口() {
    let host = synth();
    let buses = |media, direction| call!(host.component => bus_count(media, direction));
    assert_eq!([buses(abi::AUDIO, abi::INPUT), buses(abi::AUDIO, abi::OUTPUT), buses(abi::EVENT, abi::INPUT), buses(abi::EVENT, abi::OUTPUT)], [0, 1, 1, 0]);
    let info = ask::<abi::BusInfo>(|to| call!(host.component => bus_info(abi::EVENT, abi::INPUT, 0, to))).unwrap();
    assert_eq!((info.channels, info.flags), (16, abi::IS_DEFAULT_ACTIVE));
    // 隠したつまみは、どれも一覧にあり、名前と番号が重ならない
    let list: Vec<_> = (0..call!(host.controller => param_count())).map(|i| ask::<abi::ParamInfo>(|to| call!(host.controller => param_info(i, to))).unwrap()).collect();
    let hidden: BTreeMap<_, _> = list.iter().filter(|p| p.flags & abi::IS_HIDDEN != 0).map(|p| (p.title, p.id)).collect();
    assert_eq!(hidden.len(), 66);
    for channel in 0..16 {
        for controller in [1, 64, 120, 121, 123, 129] {
            assert!(hidden.values().any(|id| Some(*id) == hand(&host, channel, controller)), "{channel} {controller}");
        }
        assert_eq!([0, 7, 128, 130, -1].map(|controller| hand(&host, channel, controller)), [None; 5]);
    }
    assert_eq!([hand(&host, 16, 64), hand(&host, -1, 64)], [None; 2]);
    let bend = hand(&host, 0, 129).unwrap();
    assert_eq!((host.value(bend), host.set(bend, 0.7), host.text(bend, 0.25), host.parse(bend, "0.25")), (0.5, true, Some("0.250".into()), Some(0.25)));
    // 音符を受け取らない製品には、どれもない
    let plain = self::host::<Gain>(&[]);
    assert_eq!((hand(&plain, 0, 64), call!(plain.component => bus_count(abi::EVENT, abi::INPUT))), (None, 0));
    assert_eq!(call!(plain.controller => param_count()), INFO.params.len() as i32);
}
