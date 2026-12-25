//! 製品と、そのつまみ。ここにある状態だけで、続きの音が決まる

use crate::effect::{Block, Context, Effect, GRID, MAX_CHANNELS, Note, Setup, Transport};
use crate::glue::{Knobs as _, ParamInfo, PluginInfo, Reading};
use crate::runtime::board::{Board, Socket};
use crate::runtime::keys::Wheels;
use crate::runtime::knobs::{Inbox, Knobs};
use std::cell::Cell;
use std::time::Instant;

/// 製品の型を隠したもの。土台のほとんどを、製品ごとに作り直さずに済む
pub(crate) trait Body: Send {
    fn prepare(&mut self, s: &Setup);
    fn reset(&mut self);
    fn control(&mut self, cx: &Context);
    fn note(&mut self, cx: &Context, note: &Note);
    fn process(&mut self, b: &mut Block);
    fn latency(&self) -> usize;
    fn tail(&self) -> f64;
    fn memory(&self) -> f64;
}

struct Made<E: Effect> {
    effect: E,
    board: Board<E::Params>,
}

/// 製品を 1 つ作る。いっしょに、つまみの値の書き込み先を、製品のつまみの順に返す
pub(crate) fn make<E: Effect>() -> (Box<dyn Body>, Vec<Socket>) {
    let (board, sockets) = Board::new(E::Params::new(), |p, visit| p.each(visit));
    (Box::new(Made { effect: E::default(), board }), sockets)
}

impl<E: Effect> Body for Made<E> {
    fn prepare(&mut self, s: &Setup) {
        self.effect.prepare(self.board.get(), s);
    }
    fn reset(&mut self) {
        self.effect.reset();
    }
    fn control(&mut self, cx: &Context) {
        self.effect.control(self.board.get(), cx);
    }
    fn note(&mut self, cx: &Context, note: &Note) {
        self.effect.note(self.board.get(), cx, note);
    }
    fn process(&mut self, b: &mut Block) {
        self.effect.process(self.board.get(), b);
    }
    fn latency(&self) -> usize {
        self.effect.latency(self.board.get())
    }
    fn tail(&self) -> f64 {
        self.effect.tail(self.board.get())
    }
    fn memory(&self) -> f64 {
        self.effect.memory(self.board.get())
    }
}

/// 窓に届けるもの。ボタンの進み具合は、下げ幅と同じように、格子ごとに 0 から始めて、いちばん大きい値を残す
pub(crate) fn readings(info: &PluginInfo) -> impl Iterator<Item = Reading> {
    let buttons = info.actions.iter().map(|a| Reading::Drop { slot: a.slot, max: 1.0 });
    info.readouts.iter().map(|r| r.reading).chain(buttons)
}

/// 入力かサイドチェーンの、チャンネルごとの音。使わないチャンネルは空
pub(crate) type Lanes<'a> = [&'a [f32]; MAX_CHANNELS];

pub(crate) struct Core {
    pub inbox: Inbox,
    pub knobs: Knobs,
    body: Box<dyn Body>,
    sockets: Vec<Socket>,
    slots: Vec<usize>, // つまみが、製品の何番目か
    cx: Context,
    channels: usize,
    latency: usize,
    writes: Vec<usize>, // write() のあった、つまみの番号。初めに全部の場所を取ってある
    read: usize,        // そのうち、もう渡した数
    wrote: bool,
    rolls: bool,       // 音符を受け取る製品か
    drops: Vec<usize>, // show() で渡される値のうち、格子ごとに 0 から始めるもの
}

impl Core {
    pub(crate) fn new((body, sockets): (Box<dyn Body>, Vec<Socket>), info: &PluginInfo) -> Self {
        let drops = readings(info).filter_map(|r| if let Reading::Drop { slot, .. } = r { Some(slot) } else { None }).collect();
        let count = readings(info).filter(|r| r.slot().is_some()).count();
        Core {
            inbox: Inbox::default(), knobs: Knobs::default(), body, cx: Context::new(sockets.len(), count), sockets, slots: Vec::new(),
            channels: 2, latency: 0, writes: Vec::new(), read: 0, wrote: false, rolls: info.notes, drops,
        }
    }

    /// 製品の `slot` 番目のつまみを足す。何番目になったかを返す
    pub(crate) fn add(&mut self, info: &'static ParamInfo, slot: usize) -> usize {
        self.inbox.add(info);
        // SAFETY: Board は self.body が持つ。body のメソッドが返るときには、貸した & は終わっている
        unsafe { self.knobs.add(info, self.sockets[slot]) };
        self.slots.push(slot);
        self.writes.reserve_exact(self.slots.len());
        self.slots.len() - 1
    }

    /// メインスレッド。つまみの値を決めてから呼ぶ
    pub(crate) fn prepare(&mut self, rate: f64, channels: usize, offline: bool) {
        self.channels = channels;
        self.writes.clear();
        self.read = 0;
        self.wrote = false;
        self.cx.wrote.set(false);
        self.cx.requests.iter().for_each(|r| r.set(None));
        self.cx.rate = rate as f32;
        self.cx.transport = Transport::default();
        self.cx.wheels = Wheels::default();
        self.body.prepare(&Setup::new(rate, channels, offline));
        self.latency = self.body.latency();
    }

    #[inline]
    pub(crate) fn latency(&self) -> usize {
        self.latency
    }

    // ---- ここから下は音声スレッド ----

    /// 格子の頭での、曲の位置
    #[inline]
    pub(crate) fn place(&mut self, t: &Transport) {
        self.cx.transport = *t;
    }
    /// 格子の番号
    #[inline]
    pub(crate) fn count(&mut self, grid: i64) {
        self.cx.grid = grid;
    }
    /// place() から、時間だけが進んだ
    #[inline]
    pub(crate) fn advance(&mut self, beat: f64, bar: f64) {
        (self.cx.transport.beat, self.cx.transport.bar) = (beat, bar);
    }
    pub(crate) fn reset(&mut self) {
        self.body.reset();
    }
    /// 今のつまみを渡してから、音を忘れさせる。残る長さが設定で決まる製品も、このあとすぐに、正しく答えられる
    pub(crate) fn start_over(&mut self) {
        self.cx.deaf.set(true); // 製品が、忘れる前の音から決めた値は、受け取らない
        self.control();
        self.cx.deaf.set(false);
        self.reset();
    }
    pub(crate) fn note(&mut self, note: &Note) {
        self.body.note(&self.cx, note);
    }
    pub(crate) fn wheels(&mut self) -> &mut Wheels {
        &mut self.cx.wheels
    }
    #[inline]
    pub(crate) fn control(&mut self) {
        for &slot in &self.drops {
            self.cx.shown[slot].set(0.0);
        }
        self.body.control(&self.cx);
    }
    #[inline]
    pub(crate) fn is_calm(&self) -> bool {
        self.knobs.is_calm(&self.inbox)
    }
    /// `from` は、格子の何番目から始まるか。`side` は、つながっていなければ `None`
    #[inline]
    pub(crate) fn process(&mut self, input: Lanes, side: Option<Lanes>, output: [&mut [f32]; MAX_CHANNELS], from: usize) {
        self.knobs.offset(from);
        let frames = input[0].len();
        self.body.process(&mut Block { cx: &self.cx, frames, channels: self.channels, offset: from, input, side, output });
        if self.rolls {
            self.cx.wheels.pass(frames);
        }
        if self.cx.wrote.replace(false) {
            self.collect_writes();
        }
    }
    /// 秒
    pub(crate) fn tail(&self) -> f64 {
        self.body.tail()
    }
    /// 秒
    pub(crate) fn memory(&self) -> f64 {
        self.body.memory()
    }
    /// 製品が、この格子で窓に見せた値
    pub(crate) fn shown(&self) -> &[Cell<f32>] {
        &self.cx.shown
    }
    /// 製品に見せている、格子の番号
    pub(crate) fn grid(&self) -> i64 {
        self.cx.grid
    }
    /// 製品が、それを読んだことがあるか
    pub(crate) fn counted(&self) -> bool {
        self.cx.counted.get()
    }
    /// 製品が、曲の位置を読んだことがあるか
    pub(crate) fn asked(&self) -> bool {
        self.cx.asked.get()
    }
    /// prepare() のあと、製品が一度でも write() したか
    #[inline]
    pub(crate) fn wrote(&self) -> bool {
        self.wrote
    }
    #[inline]
    pub(crate) fn has_writes(&self) -> bool {
        self.read < self.writes.len()
    }

    /// 作り直しが要る設定は、作り直すまで前の値のまま鳴らすので、ここでは変えない
    #[cold]
    fn collect_writes(&mut self) {
        self.wrote = true;
        for i in 0..self.slots.len() {
            let slot = self.slots[i];
            let Some(value) = self.cx.requests[slot].get() else { continue };
            let info = self.knobs.info(i);
            if !info.restart {
                self.cx.requests[slot].set(None);
                self.inbox.set(i, info.to_host(value));
            }
            if !self.writes[self.read..].contains(&i) {
                self.make_room();
                self.writes.push(i);
            }
        }
    }

    /// 渡し終わった分を詰める。場所を増やさないため
    fn make_room(&mut self) {
        if self.writes.len() == self.writes.capacity() {
            self.writes.drain(..self.read);
            self.read = 0;
        }
    }

    /// 製品が write() した値。（何番目のつまみか、ホスト値）。なくなったら `None`
    pub(crate) fn next_write(&mut self) -> Option<(usize, f64)> {
        let Some(&i) = self.writes.get(self.read) else {
            self.writes.clear();
            self.read = 0;
            return None;
        };
        self.read += 1;
        let info = self.knobs.info(i);
        let asked = self.cx.requests[self.slots[i]].take();
        Some((i, asked.map_or(self.inbox.wanted(i), |value| info.to_host(value))))
    }

    /// 次の control() に、押されたボタンを見せる
    #[inline]
    pub(crate) fn press(&mut self, buttons: u32) {
        self.cx.pressed = buttons;
    }
    /// 製品が、押されたかを聞いたボタン
    pub(crate) fn heeded(&self) -> u32 {
        self.cx.heeded.get()
    }

    /// 1 格子の計算にかかる秒数を、試しの音を通して量る。`light` の半分より短いと分かったら、そこでやめる
    pub(crate) fn weigh(&mut self, light: f64, sidechain: bool) -> f64 {
        const ROUNDS: usize = 5;
        const GRIDS: u32 = 32; // まとめて計算する製品があるので、1,024 サンプルずつの平均を比べる
        let mut seed = 1_u32;
        let noise: [[f32; GRID]; MAX_CHANNELS] = std::array::from_fn(|_| {
            std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                seed as i32 as f32 * 1e-10
            })
        });
        let mut out = [[0.0; GRID]; MAX_CHANNELS];
        let input: Lanes = std::array::from_fn(|c| if c < self.channels { &noise[c][..] } else { &[] });
        let mut seconds = [0.0; ROUNDS];
        self.reset();
        for s in &mut seconds {
            let start = Instant::now();
            for _ in 0..GRIDS {
                self.knobs.advance(&[]);
                self.control();
                let [l, r] = &mut out;
                self.process(input, sidechain.then_some(input), [l, r], 0);
            }
            *s = start.elapsed().as_secs_f64() / f64::from(GRIDS);
            if *s < light * 0.5 {
                return *s;
            }
        }
        seconds.sort_by(f64::total_cmp);
        seconds[ROUNDS / 2]
    }
}
