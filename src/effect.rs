//! 製品の音の処理が、実装するものと受け取るもの

use crate::memory::{Buffer, NoMemory, Number};
use crate::params::{Button, Shown, Writable};
use crate::runtime::keys::Wheels;
use std::cell::Cell;

/// 格子：32 サンプルごとの区切り。再生中は曲の頭から数える。つまみの値と係数は、格子の頭でだけ変わる
pub const GRID: usize = 32;
/// チャンネルの数の上限
pub const MAX_CHANNELS: usize = 2;

/// 製品の音の処理。
///
/// `prepare` のほかは音声スレッドで動く。メモリの確保、ロック、ファイル、文字の出力をしない。
/// 途中で panic が起きても、DAW は落ちない（音を止めて、ホストに知らせる）
#[diagnostic::on_unimplemented(message = "`{Self}` に、音の処理がない", label = "`impl Effect for {Self}` と書いて、`process()` を作る")]
pub trait Effect: Default + Send + 'static {
    /// `volund::params!()` が作る、つまみの入れ物
    type Params: crate::glue::Knobs;

    /// 音を始める前。長さがレートで変わる置き場は、ここで [`Setup::buffer`] から受け取る。このあと、必ず `reset` が呼ばれる
    fn prepare(&mut self, _p: &Self::Params, _s: &Setup) {}
    /// 音の記憶を消す。メモリは確保しない
    fn reset(&mut self) {}
    /// 格子の頭（32 サンプルごと）。係数の計算はここ。`reset` のすぐ前にも呼ぶ
    fn control(&mut self, _p: &Self::Params, _cx: &Context) {}
    /// 音符が届いた時刻に呼ぶ。`process` はそこで区切られるので、何サンプル目かを気にしなくてよい。
    /// 格子の頭と重なれば、`control` のあとに呼ぶ
    fn note(&mut self, _p: &Self::Params, _cx: &Context, _note: &Note) {}
    /// 音の計算。1 回は 1〜32 サンプルで、格子をまたがない
    fn process(&mut self, p: &Self::Params, b: &mut Block);
    /// 遅延のサンプル数。`prepare` のすぐあとに読む
    fn latency(&self, _p: &Self::Params) -> usize {
        0
    }
    /// 入力が止まってから 80 dB 下がるまでの秒数。ずっと続くなら `f64::INFINITY`
    fn tail(&self, _p: &Self::Params) -> f64 {
        0.1
    }
    /// 今の音に影響する、いちばん古い音までの秒数
    fn memory(&self, p: &Self::Params) -> f64 {
        self.tail(p) * 1.5
    }
}

/// 音を始めるときの条件
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Setup {
    /// サンプルレート（Hz）
    pub rate: f64,
    /// 1 か 2
    pub channels: usize,
    /// 書き出し中
    pub offline: bool,
    /// 録音スイッチが入っている。`latency` は 0 を返す（設計書の段階 4。今はいつも false）
    pub live: bool,
}

impl Setup {
    pub(crate) fn new(rate: f64, channels: usize, offline: bool) -> Self {
        Setup { rate, channels, offline, live: false }
    }

    /// 音の記憶の置き場。0 で始まり、触るまでメモリを使わない。
    /// メモリが足りなければ `prepare` はそこで終わり、ホストには「始められない」と伝わる
    pub fn buffer<T: Number>(&self, count: usize) -> Buffer<T> {
        // 標準の Vec は、足りないとその場でアプリごと終わる。DAW を巻き込まないように、自分で受け止める
        Buffer::new(count).unwrap_or_else(|NoMemory| std::panic::resume_unwind(Box::new(NoMemory)))
    }
}

/// 曲の速さと位置。格子の頭での値。ホストが教えないものは 0（拍子は 4/4）
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    /// 再生中
    pub playing: bool,
    /// 1 分あたりの拍（4 分音符）
    pub tempo: f64,
    /// 曲の頭からの拍
    pub beat: f64,
    /// 今の小節の頭の拍
    pub bar: f64,
    /// 拍子の上の数
    pub numerator: u32,
    /// 拍子の下の数
    pub denominator: u32,
}

impl Default for Transport {
    fn default() -> Self {
        Transport { playing: false, tempo: 0.0, beat: 0.0, bar: 0.0, numerator: 4, denominator: 4 }
    }
}

/// 音符 1 つ。鍵が押されたか、離された
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Note {
    /// 鍵の番号。60 がまん中のド
    pub key: u8,
    /// 押されたら `true`、離されたら `false`
    pub on: bool,
    /// 押した強さか、離した速さ（0〜1）
    pub force: f32,
    /// MIDI のチャンネル（0〜15）
    pub channel: u8,
}

impl Note {
    /// 音の高さ。まん中のラ（69）が 440 Hz
    pub fn hz(&self) -> f32 {
        440.0 * 2.0_f32.powf((f32::from(self.key) - 69.0) / 12.0)
    }
}

/// 計算の途中で製品が使えるもの
pub struct Context {
    pub(crate) rate: f32,
    pub(crate) transport: Transport,
    pub(crate) asked: Cell<bool>, // transport() を読んだことがあるか
    pub(crate) grid: i64,
    pub(crate) counted: Cell<bool>, // grid() を読んだことがあるか
    pub(crate) wrote: Cell<bool>, // write() があった
    pub(crate) deaf: Cell<bool>,  // write() を受け取らない
    pub(crate) requests: Box<[Cell<Option<f64>>]>, // write() で頼まれた値。つまみごと
    pub(crate) shown: Box<[Cell<f32>]>, // show() で渡された値。この格子の分
    pub(crate) pressed: u32, // この格子で押されたボタン。1 つに 1 ビット
    pub(crate) wheels: Wheels, // ピッチベンドとホイール
    pub(crate) heeded: Cell<u32>, // 製品が、押されたかを聞いたボタン。検査で、読み忘れを見つける
}

impl Context {
    pub(crate) fn new(knobs: usize, shown: usize) -> Self {
        Context {
            rate: 48000.0,
            transport: Transport::default(),
            asked: Cell::new(false),
            grid: 0,
            counted: Cell::new(false),
            wrote: Cell::new(false),
            deaf: Cell::new(false),
            requests: (0..knobs).map(|_| Cell::new(None)).collect(),
            shown: (0..shown).map(|_| Cell::new(0.0)).collect(),
            pressed: 0,
            wheels: Wheels::default(),
            heeded: Cell::new(0),
        }
    }

    /// サンプルレート（Hz）
    #[inline]
    pub fn rate(&self) -> f32 {
        self.rate
    }
    /// 曲の速さと位置
    #[inline]
    pub fn transport(&self) -> &Transport {
        self.asked.set(true);
        &self.transport
    }
    /// 今の格子の番号。再生中は曲の頭から数え、止まっている間は音を流し始めてから数える。
    /// 揺れや乱数をここから決めると、同じ所は、どこから再生しても同じ音になる
    #[inline]
    pub fn grid(&self) -> i64 {
        self.counted.set(true);
        self.grid
    }
    /// ピッチベンド。半音で −2〜+2。音符を受け取らない製品では 0
    #[inline]
    pub fn bend(&self) -> f32 {
        self.wheels.bend.at(0)
    }
    /// モジュレーションホイール。0〜1
    #[inline]
    pub fn wheel(&self) -> f32 {
        self.wheels.wheel.at(0)
    }
    /// 製品が自分でつまみの値を決め、ホストに記録させる（学習ボタンなど）。次の格子から効く
    pub fn write<K: Writable>(&self, knob: &K, value: K::Value) {
        if self.deaf.get() {
            return;
        }
        let (slot, value) = knob.request(value);
        self.requests[slot].set(Some(value));
        self.wrote.set(true);
    }
    /// 窓のボタンが押されたか。1 回押すと、次の格子の `control` で 1 度だけ true になる。
    /// 音がなくて休んでいる間に押した分は、音が来たときに届く
    #[inline]
    pub fn pressed(&self, button: &Button) -> bool {
        self.heeded.set(self.heeded.get() | 1 << button.slot);
        self.pressed >> button.slot & 1 != 0
    }
    /// 測った値を、窓に見せる。`gain-reduction` は、下げた分（dB、プラス）を渡す。32 サンプルの間に何度か渡すと、
    /// いちばん大きい値が残る。`value` は、最後の値が残る。ボタンには、進み具合を 0〜1 で渡す（渡さなければ 0）。
    /// 軽いので、窓が閉じていても呼んでよい
    #[inline]
    pub fn show(&self, to: &impl Shown, value: f32) {
        let readout = to.readout();
        let cell = &self.shown[readout.slot];
        if value.is_finite() {
            cell.set(if readout.deepest { cell.get().max(value) } else { value });
        }
    }
}

/// `process` に渡る、1 区切りの音。長さは 1〜32 サンプル
pub struct Block<'a> {
    pub(crate) cx: &'a Context,
    pub(crate) frames: usize,
    pub(crate) channels: usize,
    pub(crate) offset: usize,
    pub(crate) input: [&'a [f32]; MAX_CHANNELS],
    pub(crate) side: Option<[&'a [f32]; MAX_CHANNELS]>,
    pub(crate) output: [&'a mut [f32]; MAX_CHANNELS],
}

impl<'a> Block<'a> {
    /// 長さ
    #[inline]
    pub fn frames(&self) -> usize {
        self.frames.min(GRID) // いつも GRID 以下。こう書くと、コンパイラにも伝わる
    }
    /// 1 か 2
    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }
    /// 格子の何番目から始まるか（0〜31）。1 つの格子が、分かれて届くことがある
    #[inline]
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// 入力と出力。長さはどちらも `frames()`
    #[inline]
    #[track_caller]
    pub fn io(&mut self, channel: usize) -> (&[f32], &mut [f32]) {
        (self.input(channel), self.output(channel))
    }
    /// 入力
    #[inline]
    #[track_caller]
    pub fn input(&self, channel: usize) -> &'a [f32] {
        match self.input.get(channel).and_then(|x| x.get(..self.frames())) {
            Some(x) => x,
            None => no_channel(channel, self.channels),
        }
    }
    /// 出力。入力とは必ず別の場所
    #[inline]
    #[track_caller]
    pub fn output(&mut self, channel: usize) -> &mut [f32] {
        let (n, channels) = (self.frames(), self.channels);
        match self.output.get_mut(channel).and_then(|y| y.get_mut(..n)) {
            Some(y) => y,
            None => no_channel(channel, channels),
        }
    }
    /// 左右の入力と出力。モノなら `None`
    #[inline]
    #[allow(clippy::type_complexity)]
    pub fn stereo(&mut self) -> Option<([&[f32]; 2], [&mut [f32]; 2])> {
        if self.channels != 2 {
            return None;
        }
        let n = self.frames();
        let [l, r] = &mut self.output;
        Some(([&self.input[0][..n], &self.input[1][..n]], [&mut l[..n], &mut r[..n]]))
    }
    /// `i` 番目の、左右の入力。モノなら、同じ音を両方に入れる。左右を一緒に渡す音の部品のために
    #[inline]
    #[track_caller]
    pub fn both(&self, i: usize) -> [f32; 2] {
        let l = self.input(0)[i];
        [l, if self.channels == 2 { self.input(1)[i] } else { l }]
    }
    /// `i` 番目の、左右の出力。モノなら、左だけを使う
    #[inline]
    #[track_caller]
    pub fn put(&mut self, i: usize, [l, r]: [f32; 2]) {
        self.output(0)[i] = l;
        if self.channels == 2 {
            self.output(1)[i] = r;
        }
    }
    /// `i` 番目の、左右のサイドチェーン。モノなら、同じ音を両方に入れる。つながっていなければ `None`
    #[inline]
    #[track_caller]
    pub fn side_both(&self, i: usize) -> Option<[f32; 2]> {
        let l = self.side(0)?[i];
        Some([l, if self.channels == 2 { self.side(1)?[i] } else { l }])
    }
    /// サイドチェーン。つながっていなければ `None`
    #[inline]
    #[track_caller]
    pub fn side(&self, channel: usize) -> Option<&'a [f32]> {
        let side = self.side?;
        match side.get(channel).and_then(|x| x.get(..self.frames())) {
            Some(x) => Some(x),
            None => no_channel(channel, self.channels),
        }
    }

    /// サンプルレート（Hz）
    #[inline]
    pub fn rate(&self) -> f32 {
        self.cx.rate()
    }
    /// `i` 番目のサンプルでのピッチベンド。半音で −2〜+2
    #[inline]
    pub fn bend(&self, i: usize) -> f32 {
        self.cx.wheels.bend.at(i)
    }
    /// `i` 番目のサンプルでのモジュレーションホイール。0〜1
    #[inline]
    pub fn wheel(&self, i: usize) -> f32 {
        self.cx.wheels.wheel.at(i)
    }
    /// 曲の速さと位置。格子の頭での値
    #[inline]
    pub fn transport(&self) -> &'a Transport {
        self.cx.transport()
    }
    /// [`Context::show`] と同じ
    #[inline]
    pub fn show(&self, to: &impl Shown, value: f32) {
        self.cx.show(to, value);
    }
    /// [`Context::write`] と同じ
    pub fn write<K: Writable>(&self, knob: &K, value: K::Value) {
        self.cx.write(knob, value);
    }
}

#[cold]
#[track_caller]
fn no_channel(channel: usize, channels: usize) -> ! {
    panic!("チャンネル {channel} はない（channels() は {channels}）")
}
