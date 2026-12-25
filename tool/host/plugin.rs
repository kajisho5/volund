//! 検査から見たプラグイン。.clap と .vst3 の違いは、ここより下に隠す

use std::ffi::c_char;
use std::ops::Deref;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use volund::glue::abi::Inspector;

pub const CHANNELS: usize = 2; // モノかステレオだけ
pub const ENDLESS: u32 = u32::MAX; // ずっと続く残響

/// 続けられない理由
pub enum Stop {
    /// 音の計算の途中で止まった。文は、分かれば、その場所と理由
    Broken(String),
    /// 開けない、または、始められない
    Refused(String),
}
pub type Done<T> = Result<T, Stop>;

pub fn refused<T>(what: &str) -> Done<T> {
    Err(Stop::Refused(what.into()))
}

/// つまみの値は、どの形式でも 0〜1 で扱う。段階のあるものは「何番目 / (段階の数 - 1)」
#[derive(Clone, Default)]
pub struct Param {
    pub id: u32,
    pub name: String,
    pub steps: usize, // 段階の数。連続した値なら 0
    pub initial: f64,
    pub automate: bool,
    pub bypass: bool,
    pub read_only: bool,
}

#[derive(Clone, Copy)]
pub struct Point {
    pub time: usize, // ブロックの先頭から
    pub param: usize,
    pub value: f64,
}

/// 鍵を押す、離す
#[derive(Clone, Copy)]
pub struct Key {
    pub time: usize,
    pub key: u8,
    pub force: f32, // 押した強さ。0 なら、離す
}

#[derive(Clone, Copy)]
pub struct Transport {
    pub playing: bool,
    pub sample: i64, // 曲の頭からのサンプル数
    pub tempo: f64,
    pub beat: f64,
    pub bar: f64,
    pub numerator: i32,
    pub denominator: i32,
}
impl Default for Transport {
    fn default() -> Self {
        Transport { playing: true, sample: 0, tempo: 120.0, beat: 0.0, bar: 0.0, numerator: 4, denominator: 4 }
    }
}

/// 音は、チャンネル数の分だけ入っている。残りは空
pub struct Block<'a> {
    pub frames: usize,
    pub input: [&'a [f32]; CHANNELS],
    pub side: Option<[&'a [f32]; CHANNELS]>, // つながっていなければ None
    pub output: [&'a mut [f32]; CHANNELS],
    pub points: &'a [Point], // 時刻の順
    pub keys: &'a [Key],     // 時刻の順
    pub transport: Transport,
}

/// プラグイン 1 個の、外から見える形
#[derive(Default)]
pub struct Face {
    pub params: Vec<Param>,
    pub channels: usize,
    pub inputs: usize, // 音の入力。楽器なら 0、ほかは channels と同じ
    pub notes: bool,   // 音符の口があるか
    pub side_channels: usize, // サイドチェーンの口がなければ 0
    pub inspector: Option<NonNull<Inspector>>, // VOLUND で作っていなければ None
}
impl Face {
    /// process() がエラーを返した
    pub fn broke(&self) -> Stop {
        let mut text = [0 as c_char; 1000];
        if let Some(inspector) = self.inspector {
            // SAFETY: 口は、プラグインが消えるまである。text には、渡した長さだけ書ける
            unsafe { (inspector.as_ref().trouble)(inspector.as_ref().this, text.as_mut_ptr(), text.len()) };
        }
        Stop::Broken(read_text(&text))
    }
}

pub trait Plugin {
    fn face(&self) -> &Face;
    /// 届いた点のあいだを、直線でつなぐ形式か
    fn draws_lines(&self) -> bool;

    /// 入れるチャンネル数を変える。`connected` は、サイドチェーンをつなぐか。受け付けなければ false
    fn layout(&mut self, channels: usize, side_channels: usize, connected: bool) -> Done<bool>;
    /// 止まっているときに、全部のつまみを入れる
    fn set(&mut self, values: &[f64]);
    fn start(&mut self, rate: f64, max_frames: usize, offline: bool) -> bool;
    fn stop(&mut self);
    fn reset(&mut self);
    fn process(&mut self, block: Block) -> Done<()>;
    fn latency(&self) -> usize;
    fn tail(&self) -> u32;

    fn value(&self, param: usize) -> f64;
    /// できなければ空
    fn text(&self, param: usize, value: f64) -> String;
    fn parse(&self, param: usize, text: &str) -> Option<f64>;

    fn save(&self) -> Option<Vec<u8>>;
    /// 1 回に `piece` バイトずつ読ませる
    fn load(&mut self, data: &[u8], piece: usize) -> bool;

    /// 前に聞いてから、作り直しを頼まれたか
    fn take_restart(&self) -> bool;
    /// 前に聞いてから、エラーを知らせてきたか（知らせる口のない形式では、いつも false）
    fn take_complaint(&self) -> bool;
    /// 作ってから今までに、このつまみの値を自分で決めて知らせてきたか
    fn wrote(&self, param: usize) -> bool;
}

/// 読み込んだプラグインのファイル
pub trait Module {
    fn create(&self) -> Done<Box<dyn Plugin + '_>>;
}

// ---- どちらの形式でも使う部品 ----

/// 製品が、自分で値を決めて知らせてきたつまみ
pub struct Heard(Vec<(u32, AtomicBool)>);
impl Heard {
    pub fn new(params: &[Param]) -> Self {
        Heard(params.iter().map(|p| (p.id, AtomicBool::new(false))).collect())
    }
    /// process() の途中で呼ばれるので、メモリを確保しない
    pub fn note(&self, id: u32) {
        self.0.iter().filter(|(known, _)| *known == id).for_each(|(_, wrote)| wrote.store(true, Relaxed));
    }
    pub fn wrote(&self, param: usize) -> bool {
        self.0[param].1.load(Relaxed)
    }
}

/// プラグインがポインターを持ち続けるもの。持ち主が動いても、場所が変わらない
pub struct Fixed<T>(NonNull<T>);
impl<T> Fixed<T> {
    pub fn new(it: T) -> Self {
        Fixed(NonNull::from(Box::leak(Box::new(it))))
    }
    pub fn as_ptr(&self) -> *mut T {
        self.0.as_ptr()
    }
}
impl<T> Deref for Fixed<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: new() で作ってから、drop() するまである。変えるときは、中の Cell などを使う
        unsafe { self.0.as_ref() }
    }
}
impl<T> Drop for Fixed<T> {
    fn drop(&mut self) {
        // SAFETY: new() で Box から出したもの。持ち主は 1 つ
        drop(unsafe { Box::from_raw(self.0.as_ptr()) });
    }
}

/// 0 で終わる文字。UTF-8 でない所は、置き換える
pub fn read_text(from: &[c_char]) -> String {
    let bytes: Vec<u8> = from.iter().take_while(|x| **x != 0).map(|x| x.to_ne_bytes()[0]).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}
