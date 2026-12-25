//! 検査（volund temper の S12・S16〜S19）と volund look だけが使う口。ホストはこの名前を知らないので、製品の動きは変わらない

use std::ffi::{c_char, c_int, c_void};

/// CLAP では拡張の名前、VST3 では 16 バイトの番号として使う。形を変えるときは、16 文字のまま別の名前にする
pub const INSPECTOR: &[u8; 16] = b"volund.inspect.6";

#[repr(C)]
#[allow(missing_docs)]
pub struct Inspector {
    pub this: *mut c_void,
    /// 次に始めるときから、記憶を必ず使う。1 格子の間に、pace 格子ぶんまで計算し直す。0 なら使わない
    pub force: unsafe extern "C" fn(this: *mut c_void, pace: c_int),
    /// 製品の memory()（秒）
    pub memory: unsafe extern "C" fn(this: *mut c_void) -> f64,
    /// 始めてから、計算せずに返した格子の数。記憶を使っていなければ −1
    pub spared: unsafe extern "C" fn(this: *mut c_void) -> i64,
    /// いちばん新しい panic の、場所と理由を書く。なければ空。終わりの 0 を入れて、size バイトまで
    pub trouble: unsafe extern "C" fn(this: *mut c_void, to: *mut c_char, size: usize),
    /// 今の値での画面を、窓を開かずに描く。look の zoom・dark・page を読み、残りを書く。
    /// to は、width × height 個の場所（1 個は 0x00RRGGBB）。null なら、大きさだけを書く
    pub look: unsafe extern "C" fn(this: *mut c_void, look: *mut Look, to: *mut u32),
    /// 画面の部品を、順に 1 つ書く。もうなければ 0 を返す
    pub part: unsafe extern "C" fn(this: *mut c_void, index: c_int, to: *mut Place) -> c_int,
    /// 今の値での画面に描いた文字を、順に room 個まで書く。戻り値は、文字の数。look の読み方は、上と同じ
    pub words: unsafe extern "C" fn(this: *mut c_void, look: *const Look, to: *mut Word, room: c_int) -> c_int,
    /// 窓のボタンを押す。`[[action]]` の何番目か。0 から
    pub press: unsafe extern "C" fn(this: *mut c_void, index: c_int),
    /// 製品が、作ってから 1 度でも、押されたかを聞いたボタン。1 つに 1 ビット
    pub heeded: unsafe extern "C" fn(this: *mut c_void) -> u32,
}

/// 画面の大きさ（画素）
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
#[allow(missing_docs)]
pub struct Look {
    pub zoom: f32,
    pub dark: c_int, // 0 なら白い地
    pub page: c_int, // 何ページ目か。0 から
    pub open: c_int, // 開いて見せる一覧。part の番号に 1 を足したもの。0 なら、どれも開かない
    pub width: c_int,
    pub height: c_int,
}

/// 部品 1 つ。場所は、等倍での画素
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
#[allow(missing_docs)]
pub struct Place {
    pub kind: c_int, // KINDS の何番目か
    pub param: u32,  // volund.lock の番号。v-meter では [[readout]] の、v-button では [[action]] の何番目か。0 から
    pub page: c_int, // 何ページ目にあるか。0 から。どのページでも見えるなら −1
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// 描いた文字 1 つ。場所は、等倍での画素で、大文字の上から、文字の下の線まで
#[repr(C)]
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct Word {
    pub part: c_int, // part の番号。製品の名前と、ページの名前なら −1
    pub cut: c_int,  // 入りきらずに、途中で切れているか
    pub lost: c_int, // 窓の書体になく、□ になった文字の数
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub text: [c_char; 160], // 描いたとおりの文字。終わりに 0
}

/// 部品の名前（docs/spec.md 11.1）
pub const KINDS: [&str; 5] = ["v-knob", "v-switch", "v-select", "v-meter", "v-button"];
