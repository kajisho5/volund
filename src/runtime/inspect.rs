//! 検査（volund temper の S12・S16〜S18）だけが使う口。ホストはこの名前を知らないので、製品の動きは変わらない

use std::ffi::{c_char, c_int, c_void};

/// CLAP では拡張の名前、VST3 では 16 バイトの番号として使う。形を変えるときは、16 文字のまま別の名前にする
pub const INSPECTOR: &[u8; 16] = b"volund.inspector";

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
}
