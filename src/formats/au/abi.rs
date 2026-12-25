//! Audio Unit（バージョン 2）の決まりのうち、使う部分だけ：番号と、構造体の並び

#![allow(missing_docs)]

use std::ffi::{c_char, c_void};

/// 答え。0 なら成功
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer(pub i32);

impl Answer {
    pub const OK: Self = Self(0);
    pub const BROKEN: Self = Self(-1);
    pub const BAD_ARGUMENT: Self = Self(-50);
    pub const INVALID_PROPERTY: Self = Self(-10879);
    pub const INVALID_PARAMETER: Self = Self(-10878);
    pub const INVALID_ELEMENT: Self = Self(-10877);
    pub const NO_CONNECTION: Self = Self(-10876);
    pub const NOT_STARTABLE: Self = Self(-10875);
    pub const TOO_MANY_FRAMES: Self = Self(-10874);
    pub const FORMAT_NOT_SUPPORTED: Self = Self(-10868);
    pub const NOT_STARTED: Self = Self(-10867);
    pub const INVALID_SCOPE: Self = Self(-10866);
    pub const NOT_WRITABLE: Self = Self(-10865);
    pub const NOT_NOW: Self = Self(-10863);
    pub const INVALID_VALUE: Self = Self(-10851);
    pub const NOT_IN_USE: Self = Self(-10850);
    pub const STARTED: Self = Self(-10849);
    pub const INVALID_NUMBER: Self = Self(-66743);
}

/// 途中で panic したときの答え
impl Default for Answer {
    fn default() -> Self {
        Self::BROKEN
    }
}

/// 4 文字を、1 つの数にする
pub const fn four(text: &[u8]) -> u32 {
    let (mut all, mut i) = (0, 0);
    while i < 4 {
        all = all << 8 | if i < text.len() { text[i] as u32 } else { b' ' as u32 };
        i += 1;
    }
    all
}

// ---- 入口 ----

/// AU 1 個の頭。ホストは、これを指すポインターで AU を呼ぶ
#[repr(C)]
pub struct Interface {
    pub open: unsafe extern "C" fn(this: *mut c_void, instance: *mut c_void) -> Answer,
    pub close: unsafe extern "C" fn(this: *mut c_void) -> Answer,
    pub lookup: unsafe extern "C" fn(selector: i16) -> *const c_void,
    pub reserved: *mut c_void,
}

// 関数の番号。lookup() で聞かれる
pub const INITIALIZE: i16 = 1;
pub const UNINITIALIZE: i16 = 2;
pub const GET_PROPERTY_INFO: i16 = 3;
pub const GET_PROPERTY: i16 = 4;
pub const SET_PROPERTY: i16 = 5;
pub const GET_PARAMETER: i16 = 6;
pub const SET_PARAMETER: i16 = 7;
pub const RESET: i16 = 9;
pub const ADD_LISTENER: i16 = 0xA;
pub const REMOVE_LISTENER: i16 = 0xB;
pub const RENDER: i16 = 0xE;
pub const ADD_NOTIFY: i16 = 0xF;
pub const REMOVE_NOTIFY: i16 = 0x10;
pub const SCHEDULE: i16 = 0x11;
pub const REMOVE_LISTENER_WITH_USER: i16 = 0x12;
// 楽器と、音符を受け取るエフェクトだけにある
pub const MIDI: i16 = 0x101;
pub const MIDI_LONG: i16 = 0x102;

pub type Start = unsafe extern "C" fn(this: *mut c_void) -> Answer;
pub type GetPropertyInfo = unsafe extern "C" fn(this: *mut c_void, id: u32, scope: u32, element: u32, size: *mut u32, writable: *mut u8) -> Answer;
pub type GetProperty = unsafe extern "C" fn(this: *mut c_void, id: u32, scope: u32, element: u32, to: *mut c_void, size: *mut u32) -> Answer;
pub type SetProperty = unsafe extern "C" fn(this: *mut c_void, id: u32, scope: u32, element: u32, from: *const c_void, size: u32) -> Answer;
pub type GetParameter = unsafe extern "C" fn(this: *mut c_void, param: u32, scope: u32, element: u32, to: *mut f32) -> Answer;
pub type SetParameter = unsafe extern "C" fn(this: *mut c_void, param: u32, scope: u32, element: u32, value: f32, time: u32) -> Answer;
pub type Reset = unsafe extern "C" fn(this: *mut c_void, scope: u32, element: u32) -> Answer;
pub type AddListener = unsafe extern "C" fn(this: *mut c_void, id: u32, listener: Listener, user: *mut c_void) -> Answer;
pub type RemoveListener = unsafe extern "C" fn(this: *mut c_void, id: u32, listener: Listener) -> Answer;
pub type ChangeNotify = unsafe extern "C" fn(this: *mut c_void, notify: Pull, user: *mut c_void) -> Answer;
pub type Schedule = unsafe extern "C" fn(this: *mut c_void, events: *const ParamEvent, count: u32) -> Answer;
pub type Midi = unsafe extern "C" fn(this: *mut c_void, status: u32, a: u32, b: u32, time: u32) -> Answer;
pub type MidiLong = unsafe extern "C" fn(this: *mut c_void, bytes: *const u8, count: u32) -> Answer;
pub type Render = unsafe extern "C" fn(this: *mut c_void, flags: *mut u32, time: *const Time, bus: u32, frames: u32, to: *mut Buffers) -> Answer;

// ---- 性質 ----

pub const GLOBAL: u32 = 0;
pub const INPUT: u32 = 1;
pub const OUTPUT: u32 = 2;
pub const GROUP: u32 = 3;
pub const PART: u32 = 4;

pub const CLASS_INFO: u32 = 0;
pub const MAKE_CONNECTION: u32 = 1;
pub const SAMPLE_RATE: u32 = 2;
pub const PARAMETER_LIST: u32 = 3;
pub const PARAMETER_INFO: u32 = 4;
pub const STREAM_FORMAT: u32 = 8;
pub const ELEMENT_COUNT: u32 = 11;
pub const LATENCY: u32 = 12;
pub const SUPPORTED_CHANNELS: u32 = 13;
pub const MAX_FRAMES: u32 = 14;
pub const VALUE_STRINGS: u32 = 16;
pub const TAIL_TIME: u32 = 20;
pub const BYPASS: u32 = 21;
pub const LAST_RENDER_ERROR: u32 = 22;
pub const SET_RENDER_CALLBACK: u32 = 23;
pub const HOST_CALLBACKS: u32 = 27;
pub const ELEMENT_NAME: u32 = 30;
pub const STRING_FROM_VALUE: u32 = 33;
pub const CLUMP_NAME: u32 = 35;
pub const PRESENT_PRESET: u32 = 36;
pub const OFFLINE_RENDER: u32 = 37;
pub const VALUE_FROM_STRING: u32 = 38;
pub const INSTRUMENT_COUNT: u32 = 1000;
/// 検査の道具だけが使う。64000 からは、作り手が自由に使ってよい番号
pub const INSPECTOR: u32 = 64_118;
/// 窓を作る組（クラス）の名前と、それが入っている場所
#[cfg(target_os = "macos")]
pub const COCOA_UI: u32 = 31;
/// 窓を作る組だけが使う。答えは、この AU の場所
#[cfg(target_os = "macos")]
pub const SELF: u32 = 64_119;

/// `COCOA_UI` の答え。受け取った側が、両方を放す
#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CocoaUi {
    pub bundle: *const c_void,
    pub class: *const c_void,
}

/// 音の形式
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Format {
    pub rate: f64,
    pub kind: u32,
    pub flags: u32,
    pub packet_bytes: u32,
    pub packet_frames: u32,
    pub frame_bytes: u32,
    pub channels: u32,
    pub bits: u32,
    pub reserved: u32,
}
pub const PCM: u32 = four(b"lpcm");
pub const IS_FLOAT: u32 = 1;
pub const IS_BIG_ENDIAN: u32 = 1 << 1;
pub const IS_PACKED: u32 = 1 << 3;
pub const IS_SEPARATE: u32 = 1 << 5; // チャンネルごとに、別の場所にある

impl Format {
    /// 32 ビットの小数で、チャンネルごとに別の場所にあるもの。AU のふつうの形
    pub const fn usual(rate: f64, channels: u32) -> Self {
        Format {
            rate, kind: PCM, flags: IS_FLOAT | IS_PACKED | IS_SEPARATE, packet_bytes: 4, packet_frames: 1, frame_bytes: 4, channels, bits: 32, reserved: 0,
        }
    }
    pub fn is_usual(&self) -> bool {
        self.kind == PCM
            && self.flags & (IS_FLOAT | IS_BIG_ENDIAN) == IS_FLOAT
            && (self.flags & IS_SEPARATE != 0 || self.channels == 1)
            && (self.packet_bytes, self.packet_frames, self.frame_bytes, self.bits) == (4, 1, 4, 32)
            && self.channels > 0
            && self.rate > 0.0
            && self.rate < f64::INFINITY
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Buffer {
    pub channels: u32,
    pub bytes: u32,
    pub data: *mut c_void,
}

/// 音の場所。`list` は、本当は `count` 個並んでいる
#[repr(C)]
pub struct Buffers<const N: usize = 1> {
    pub count: u32,
    pub list: [Buffer; N],
}

/// つながっている、別の AU
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Connection {
    pub from: *mut c_void,
    pub from_bus: u32,
    pub to_bus: u32,
}

/// 入力の音を取る関数。描画の前後の知らせも、同じ形
pub type Pull = unsafe extern "C" fn(user: *mut c_void, flags: *mut u32, time: *const Time, bus: u32, frames: u32, to: *mut Buffers) -> Answer;
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Callback {
    pub pull: Option<Pull>,
    pub user: *mut c_void,
}
pub const PRE_RENDER: u32 = 1 << 2;
pub const POST_RENDER: u32 = 1 << 3;
pub const IS_SILENCE: u32 = 1 << 4;
pub const RENDER_FAILED: u32 = 1 << 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channels {
    pub input: i16,
    pub output: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub number: i32,
    pub name: *const c_void,
}

/// 曲の位置を聞く関数。聞けるのは、描画の間だけ
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HostCallbacks {
    pub user: *mut c_void,
    pub beat: Option<unsafe extern "C" fn(user: *mut c_void, beat: *mut f64, tempo: *mut f64) -> Answer>,
    pub bar: Option<unsafe extern "C" fn(user: *mut c_void, to_next_beat: *mut u32, numerator: *mut f32, denominator: *mut u32, bar: *mut f64) -> Answer>,
    pub playing: Option<Playing>,
    pub recording: Option<Recording>,
}
pub type Playing = unsafe extern "C" fn(
    user: *mut c_void, playing: *mut u8, changed: *mut u8, sample: *mut f64, cycling: *mut u8, cycle_start: *mut f64, cycle_end: *mut f64,
) -> Answer;
pub type Recording = unsafe extern "C" fn(
    user: *mut c_void, playing: *mut u8, recording: *mut u8, changed: *mut u8, sample: *mut f64, cycling: *mut u8, cycle_start: *mut f64, cycle_end: *mut f64,
) -> Answer;

/// 性質が変わったときに呼ぶ関数
pub type Listener = unsafe extern "C" fn(user: *mut c_void, instance: *mut c_void, id: u32, scope: u32, element: u32);

// ---- つまみ ----

pub const NAME: usize = 52;
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ParamInfo {
    pub name: [c_char; NAME],
    pub unit_name: *const c_void,
    pub clump: u32,
    pub long_name: *const c_void,
    pub unit: u32,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub flags: u32,
}
pub const GENERIC: u32 = 0;
pub const INDEXED: u32 = 1;
pub const BOOLEAN: u32 = 2;
pub const NAME_IS_YOURS: u32 = 1 << 4; // long_name は、受け取ったほうが放す
pub const HAS_CLUMP: u32 = 1 << 20;
pub const HAS_STRINGS: u32 = 1 << 21;
pub const HIGH_RESOLUTION: u32 = 1 << 23;
pub const NOT_REALTIME: u32 = 1 << 24;
pub const CAN_RAMP: u32 = 1 << 25;
pub const HAS_LONG_NAME: u32 = 1 << 27;
pub const READABLE: u32 = 1 << 30;
pub const WRITABLE: u32 = 1 << 31;

/// 値から文字へ。`value` が null なら、今の値
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct StringFromValue {
    pub param: u32,
    pub value: *const f32,
    pub text: *const c_void,
}
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ValueFromString {
    pub param: u32,
    pub text: *const c_void,
    pub value: f32,
}
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct NameOf {
    pub id: u32,
    pub length: i32, // このくらいの長さがよい、という希望。−1 なら、いくらでも
    pub name: *const c_void,
}

/// 決めた時刻に動かす、つまみの変化。`a`〜`d` の中身は、種類で変わる
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ParamEvent {
    pub scope: u32,
    pub element: u32,
    pub param: u32,
    pub kind: u32,
    pub values: EventValues,
}
pub const IMMEDIATE: u32 = 1;
pub const RAMPED: u32 = 2;
#[repr(C)]
#[derive(Clone, Copy)]
pub union EventValues {
    pub ramp: Ramp,
    pub jump: Jump,
}
impl std::fmt::Debug for EventValues {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EventValues")
    }
}
/// `start` は、前のブロックから続く線なら負
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Ramp {
    pub start: i32,
    pub frames: u32,
    pub from: f32,
    pub to: f32,
}
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Jump {
    pub time: u32,
    pub value: f32,
}

/// ホストの画面と自動化に伝える出来事
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub kind: u32,
    pub instance: *mut c_void,
    pub param: u32,
    pub scope: u32,
    pub element: u32,
}
pub const VALUE_CHANGE: u32 = 0;
pub const BEGIN_GESTURE: u32 = 1;
pub const END_GESTURE: u32 = 2;

/// 描画の時刻。中の SMPTE の時刻（24 バイト）は使わない
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Time {
    pub sample: f64,
    pub host: u64,
    pub scale: f64,
    pub word_clock: u64,
    pub smpte: [u32; 6],
    pub flags: u32,
    pub reserved: u32,
}
#[cfg(test)]
pub const HAS_SAMPLE: u32 = 1;

#[cfg(test)]
#[test]
fn au_構造体の並びは決まりのとおり() {
    use crate::formats::layout;
    layout! {
        Interface { 32, open 0, close 8, lookup 16, reserved 24 }
        Format { 40, rate 0, kind 8, flags 12, packet_bytes 16, packet_frames 20, frame_bytes 24, channels 28, bits 32, reserved 36 }
        Buffer { 16, channels 0, bytes 4, data 8 }
        Buffers { 24, count 0, list 8 }
        Connection { 16, from 0, from_bus 8, to_bus 12 }
        Callback { 16, pull 0, user 8 }
        Channels { 4, input 0, output 2 }
        Preset { 16, number 0, name 8 }
        HostCallbacks { 40, user 0, beat 8, bar 16, playing 24, recording 32 }
        ParamInfo { 104, name 0, unit_name 56, clump 64, long_name 72, unit 80, min 84, max 88, default 92, flags 96 }
        StringFromValue { 24, param 0, value 8, text 16 }
        ValueFromString { 24, param 0, text 8, value 16 }
        NameOf { 16, id 0, length 4, name 8 }
        ParamEvent { 32, scope 0, element 4, param 8, kind 12, values 16 }
        Ramp { 16, start 0, frames 4, from 8, to 12 }
        Jump { 8, time 0, value 4 }
        Event { 32, kind 0, instance 8, param 16, scope 20, element 24 }
        Time { 64, sample 0, host 8, scale 16, word_clock 24, smpte 32, flags 56, reserved 60 }
    }
    assert_eq!((four(b"aufx"), four(b"lpcm")), (0x6175_6678, 0x6C70_636D));
}
