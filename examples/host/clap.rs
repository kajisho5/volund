//! The part of CLAP that this host uses, as in the headers of CLAP 1.2 (https://github.com/free-audio/clap, MIT license).
//! A host of your own can take a complete set of definitions from somewhere else. This one is here so that the example needs nothing

use std::ffi::{CStr, c_char, c_void};

#[repr(C)]
pub struct Version(pub u32, pub u32, pub u32);
pub const VERSION: Version = Version(1, 2, 0);

#[repr(C)]
pub struct Entry {
    pub version: Version,
    pub init: unsafe extern "C" fn(path: *const c_char) -> bool,
    pub deinit: unsafe extern "C" fn(),
    pub get_factory: unsafe extern "C" fn(id: *const c_char) -> *const c_void,
}
pub const FACTORY: &CStr = c"clap.plugin-factory";
#[repr(C)]
pub struct Factory {
    pub count: unsafe extern "C" fn(*const Factory) -> u32,
    pub descriptor: unsafe extern "C" fn(*const Factory, index: u32) -> *const c_void,
    pub create: unsafe extern "C" fn(*const Factory, *const Host, id: *const c_char) -> *const Plugin,
}

#[repr(C)]
pub struct Host {
    pub version: Version,
    pub data: *mut c_void,
    pub name: *const c_char,
    pub vendor: *const c_char,
    pub url: *const c_char,
    pub host_version: *const c_char,
    pub get_extension: unsafe extern "C" fn(*const Host, id: *const c_char) -> *const c_void,
    pub request_restart: unsafe extern "C" fn(*const Host),
    pub request_process: unsafe extern "C" fn(*const Host),
    pub request_callback: unsafe extern "C" fn(*const Host),
}
#[repr(C)]
pub struct Plugin {
    pub about: *const c_void,
    pub data: *mut c_void,
    pub init: unsafe extern "C" fn(*const Plugin) -> bool,
    pub destroy: unsafe extern "C" fn(*const Plugin),
    pub activate: unsafe extern "C" fn(*const Plugin, rate: f64, shortest: u32, longest: u32) -> bool,
    pub deactivate: unsafe extern "C" fn(*const Plugin),
    pub start_processing: unsafe extern "C" fn(*const Plugin) -> bool,
    pub stop_processing: unsafe extern "C" fn(*const Plugin),
    pub reset: unsafe extern "C" fn(*const Plugin),
    pub process: unsafe extern "C" fn(*const Plugin, *const Process) -> i32,
    pub get_extension: unsafe extern "C" fn(*const Plugin, id: *const c_char) -> *const c_void,
    pub on_main_thread: unsafe extern "C" fn(*const Plugin),
}

pub const ERROR: i32 = 0;
#[repr(C)]
pub struct Process {
    pub steady_time: i64,
    pub frames: u32,
    pub transport: *const Transport,
    pub inputs: *const AudioBuffer,
    pub outputs: *mut AudioBuffer,
    pub input_count: u32,
    pub output_count: u32,
    pub in_events: *const InputEvents,
    pub out_events: *const OutputEvents,
}
#[repr(C)]
pub struct AudioBuffer {
    pub data32: *mut *mut f32,
    pub data64: *mut *mut f64,
    pub channels: u32,
    pub latency: u32,
    pub constant_mask: u64,
}

// ---- Events ------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Header {
    pub size: u32,
    pub time: u32,
    pub space: u16,
    pub kind: u16,
    pub flags: u32,
}
const NOTE_ON: u16 = 0;
const NOTE_OFF: u16 = 1;
const PARAM_VALUE: u16 = 5;
const TRANSPORT: u16 = 9;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NoteEvent {
    header: Header,
    note: i32,
    port: i16,
    channel: i16,
    key: i16,
    velocity: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ParamValue {
    header: Header,
    param: u32,
    cookie: *mut c_void,
    note: i32,
    port: i16,
    channel: i16,
    key: i16,
    value: f64,
}
/// Every event begins with a header that says which one it is
#[repr(C)]
#[derive(Clone, Copy)]
pub union Event {
    header: Header,
    note: NoteEvent,
    param: ParamValue,
}
impl Event {
    pub fn param(time: usize, param: u32, value: f64) -> Event {
        let header = header::<ParamValue>(time, PARAM_VALUE);
        Event { param: ParamValue { header, param, cookie: std::ptr::null_mut(), note: -1, port: -1, channel: -1, key: -1, value } }
    }
    /// Force 0 lets the key go
    pub fn note(time: usize, key: i16, force: f64) -> Event {
        let header = header::<NoteEvent>(time, if force > 0.0 { NOTE_ON } else { NOTE_OFF });
        Event { note: NoteEvent { header, note: -1, port: 0, channel: 0, key, velocity: force } }
    }
    pub fn header(&self) -> &Header {
        // SAFETY: every kind begins with it
        unsafe { &self.header }
    }
    /// The same event, with the time counted from `start`
    pub fn earlier(mut self, start: usize) -> Event {
        // SAFETY: every kind begins with it
        unsafe { self.header.time -= start as u32 };
        self
    }
}
fn header<T>(time: usize, kind: u16) -> Header {
    Header { size: size_of::<T>() as u32, time: time as u32, space: 0, kind, flags: 0 }
}

#[repr(C)]
pub struct InputEvents {
    pub ctx: *mut c_void,
    pub size: unsafe extern "C" fn(*const InputEvents) -> u32,
    pub get: unsafe extern "C" fn(*const InputEvents, index: u32) -> *const Header,
}
#[repr(C)]
pub struct OutputEvents {
    pub ctx: *mut c_void,
    pub try_push: unsafe extern "C" fn(*const OutputEvents, *const Header) -> bool,
}

/// Where in the song the block starts
#[repr(C)]
pub struct Transport {
    header: Header,
    flags: u32,
    song_beats: i64,
    song_seconds: i64,
    tempo: f64,
    tempo_step: f64,
    loops: [i64; 4],
    bar_start: i64,
    bar_number: i32,
    numerator: u16,
    denominator: u16,
}
impl Transport {
    /// Playing at `seconds`, with a tempo that does not change
    pub fn at(seconds: f64, tempo: f64, [numerator, denominator]: [u16; 2]) -> Transport {
        let fixed = |x: f64| (x * (1_u64 << 31) as f64) as i64; // beats and seconds are whole numbers, multiplied by this
        let (beat, bar) = (seconds * tempo / 60.0, f64::from(numerator) * 4.0 / f64::from(denominator));
        let flags = 1 | 1 << 1 | 1 << 2 | 1 << 3 | 1 << 4; // tempo, beats, seconds and meter are known, and it is playing
        Transport {
            header: header::<Transport>(0, TRANSPORT), flags, song_beats: fixed(beat), song_seconds: fixed(seconds), tempo, tempo_step: 0.0,
            loops: [0; 4], bar_start: fixed((beat / bar).floor() * bar), bar_number: (beat / bar).floor() as i32, numerator, denominator,
        }
    }
}

// ---- Extensions --------------------------------------------------------------

pub const AUDIO_PORTS: &CStr = c"clap.audio-ports";
#[repr(C)]
pub struct AudioPorts {
    pub count: unsafe extern "C" fn(*const Plugin, input: bool) -> u32,
    pub get: unsafe extern "C" fn(*const Plugin, index: u32, input: bool, *mut PortInfo) -> bool,
}
#[repr(C)]
pub struct PortInfo {
    pub id: u32,
    pub name: [c_char; 256],
    pub flags: u32,
    pub channels: u32,
    pub kind: *const c_char,
    pub in_place_pair: u32,
}
pub const PORTS_ACTIVATION: &CStr = c"clap.audio-ports-activation/2";
#[repr(C)]
pub struct PortsActivation {
    pub while_processing: unsafe extern "C" fn(*const Plugin) -> bool,
    pub set_active: unsafe extern "C" fn(*const Plugin, input: bool, index: u32, on: bool, sample_size: u32) -> bool,
}

pub const PARAMS: &CStr = c"clap.params";
pub const IS_STEPPED: u32 = 1;
#[repr(C)]
pub struct Params {
    pub count: unsafe extern "C" fn(*const Plugin) -> u32,
    pub info: unsafe extern "C" fn(*const Plugin, index: u32, *mut ParamInfo) -> bool,
    _others: [*const c_void; 4], // value, text and flush
}
#[repr(C)]
pub struct ParamInfo {
    pub id: u32,
    pub flags: u32,
    pub cookie: *mut c_void,
    pub name: [c_char; 256],
    pub module: [c_char; 1024],
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

pub const STATE: &CStr = c"clap.state";
#[repr(C)]
pub struct State {
    pub save: unsafe extern "C" fn(*const Plugin, *const OutStream) -> bool,
    pub load: unsafe extern "C" fn(*const Plugin, *const InStream) -> bool,
}
#[repr(C)]
pub struct InStream {
    pub ctx: *mut c_void,
    pub read: unsafe extern "C" fn(*const InStream, *mut c_void, size: u64) -> i64,
}
#[repr(C)]
pub struct OutStream {
    pub ctx: *mut c_void,
    pub write: unsafe extern "C" fn(*const OutStream, *const c_void, size: u64) -> i64,
}

pub const LATENCY: &CStr = c"clap.latency";
pub const TAIL: &CStr = c"clap.tail";
/// Both of them have this one function
#[repr(C)]
pub struct Samples {
    pub get: unsafe extern "C" fn(*const Plugin) -> u32,
}

pub const RENDER: &CStr = c"clap.render";
pub const OFFLINE: i32 = 1;
#[repr(C)]
pub struct Render {
    pub needs_realtime: unsafe extern "C" fn(*const Plugin) -> bool,
    pub set: unsafe extern "C" fn(*const Plugin, mode: i32) -> bool,
}
