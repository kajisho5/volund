//! Only the parts of the CLAP rules that are used. Laid out the same as the official headers (`third_party/README.md`).
//! Functions on the host's side are treated as possibly missing, so they are `Option`

#![allow(missing_docs)]

use std::ffi::{CStr, c_char, c_void};

pub const NAME: usize = 256; // length of the place for a name
pub const PATH: usize = 1024;
pub const NOTHING: u32 = u32::MAX; // the number that means "none"
pub const FRACTION: f64 = (1_u64 << 31) as f64; // beats and seconds arrive as integers multiplied by this

/// The version of the CLAP rules
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub revision: u32,
}
pub const VERSION: Version = Version { major: 1, minor: 2, revision: 10 };

// ---- Entry ----

/// What is seen from outside under the name `clap_entry`
#[repr(C)]
pub struct Entry {
    pub version: Version,
    pub init: unsafe extern "C" fn(path: *const c_char) -> bool,
    pub deinit: unsafe extern "C" fn(),
    pub get_factory: unsafe extern "C" fn(id: *const c_char) -> *const c_void,
}

pub const PLUGIN_FACTORY: &CStr = c"clap.plugin-factory";
#[repr(C)]
pub struct PluginFactory {
    pub count: unsafe extern "C" fn(*const PluginFactory) -> u32,
    pub descriptor: unsafe extern "C" fn(*const PluginFactory, index: u32) -> *const Descriptor,
    pub create: unsafe extern "C" fn(*const PluginFactory, *const Host, id: *const c_char) -> *const Plugin,
}

#[repr(C)]
pub struct Descriptor {
    pub version: Version,
    pub id: *const c_char,
    pub name: *const c_char,
    pub vendor: *const c_char,
    pub url: *const c_char,
    pub manual_url: *const c_char,
    pub support_url: *const c_char,
    pub plugin_version: *const c_char,
    pub description: *const c_char,
    pub features: *const *const c_char, // ends with null
}

#[repr(C)]
pub struct Host {
    pub version: Version,
    pub data: *mut c_void,
    pub name: *const c_char,
    pub vendor: *const c_char,
    pub url: *const c_char,
    pub host_version: *const c_char,
    pub get_extension: Option<unsafe extern "C" fn(*const Host, id: *const c_char) -> *const c_void>,
    pub request_restart: Option<unsafe extern "C" fn(*const Host)>,
    pub request_process: Option<unsafe extern "C" fn(*const Host)>,
    pub request_callback: Option<unsafe extern "C" fn(*const Host)>,
}

#[repr(C)]
pub struct Plugin {
    pub desc: *const Descriptor,
    pub data: *mut c_void,
    pub init: unsafe extern "C" fn(*const Plugin) -> bool,
    pub destroy: unsafe extern "C" fn(*const Plugin),
    pub activate: unsafe extern "C" fn(*const Plugin, rate: f64, min_frames: u32, max_frames: u32) -> bool,
    pub deactivate: unsafe extern "C" fn(*const Plugin),
    pub start_processing: unsafe extern "C" fn(*const Plugin) -> bool,
    pub stop_processing: unsafe extern "C" fn(*const Plugin),
    pub reset: unsafe extern "C" fn(*const Plugin),
    pub process: unsafe extern "C" fn(*const Plugin, *const Process) -> i32,
    pub get_extension: unsafe extern "C" fn(*const Plugin, id: *const c_char) -> *const c_void,
    pub on_main_thread: unsafe extern "C" fn(*const Plugin),
}

// ---- Sound ----

pub const PROCESS_ERROR: i32 = 0;
pub const PROCESS_CONTINUE: i32 = 1;
pub const PROCESS_SLEEP: i32 = 4;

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
#[derive(Clone, Copy)]
pub struct AudioBuffer {
    pub data32: *mut *mut f32,
    pub data64: *mut *mut f64,
    pub channels: u32,
    pub latency: u32,
    pub constant_mask: u64,
}

// ---- Events ----

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Header {
    pub size: u32,
    pub time: u32,
    pub space: u16,
    pub kind: u16,
    pub flags: u32,
}
pub const CORE_SPACE: u16 = 0;
pub const NOTE_ON: u16 = 0;
pub const NOTE_OFF: u16 = 1;
pub const NOTE_CHOKE: u16 = 2;
pub const NOTE_EXPRESSION: u16 = 4;
pub const PARAM_VALUE: u16 = 5;
pub const GESTURE_BEGIN: u16 = 7;
pub const GESTURE_END: u16 = 8;
pub const TRANSPORT: u16 = 9;
pub const MIDI: u16 = 10;

/// For `channel` and `key`, −1 means all
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NoteEvent {
    pub header: Header,
    pub note: i32,
    pub port: i16,
    pub channel: i16,
    pub key: i16,
    pub velocity: f64,
}

/// One thing about a note that already began. For `note`, `channel` and `key`, −1 means all
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Expression {
    pub header: Header,
    pub what: i32,
    pub note: i32,
    pub port: i16,
    pub channel: i16,
    pub key: i16,
    pub value: f64,
}
pub const TUNING: i32 = 2; // semitones, −120 to 120
pub const BRIGHTNESS: i32 = 5; // 0 to 1
pub const PRESSURE: i32 = 6; // 0 to 1

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MidiEvent {
    pub header: Header,
    pub port: u16,
    pub data: [u8; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ParamValue {
    pub header: Header,
    pub param: u32,
    pub cookie: *mut c_void,
    pub note: i32,
    pub port: i16,
    pub channel: i16,
    pub key: i16,
    pub value: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Gesture {
    pub header: Header,
    pub param: u32,
}

pub const HAS_TEMPO: u32 = 1;
pub const HAS_BEATS: u32 = 1 << 1;
pub const HAS_SECONDS: u32 = 1 << 2;
pub const HAS_METER: u32 = 1 << 3;
pub const IS_PLAYING: u32 = 1 << 4;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Transport {
    pub header: Header,
    pub flags: u32,
    pub song_beats: i64,
    pub song_seconds: i64,
    pub tempo: f64,
    pub tempo_step: f64,
    pub loop_start_beats: i64,
    pub loop_end_beats: i64,
    pub loop_start_seconds: i64,
    pub loop_end_seconds: i64,
    pub bar_start: i64,
    pub bar_number: i32,
    pub numerator: u16,
    pub denominator: u16,
}

#[repr(C)]
pub struct InputEvents {
    pub ctx: *mut c_void,
    pub size: Option<unsafe extern "C" fn(*const InputEvents) -> u32>,
    pub get: Option<unsafe extern "C" fn(*const InputEvents, index: u32) -> *const Header>,
}
#[repr(C)]
pub struct OutputEvents {
    pub ctx: *mut c_void,
    pub try_push: Option<unsafe extern "C" fn(*const OutputEvents, *const Header) -> bool>,
}

// ---- Extensions ----

pub const AUDIO_PORTS: &CStr = c"clap.audio-ports";
pub const MONO: &CStr = c"mono";
pub const STEREO: &CStr = c"stereo";
pub const PORT_IS_MAIN: u32 = 1;
#[repr(C)]
pub struct AudioPorts {
    pub count: unsafe extern "C" fn(*const Plugin, input: bool) -> u32,
    pub get: unsafe extern "C" fn(*const Plugin, index: u32, input: bool, *mut PortInfo) -> bool,
}
#[repr(C)]
pub struct PortInfo {
    pub id: u32,
    pub name: [c_char; NAME],
    pub flags: u32,
    pub channels: u32,
    pub kind: *const c_char,
    pub in_place_pair: u32,
}

pub const NOTE_PORTS: &CStr = c"clap.note-ports";
pub const DIALECT_CLAP: u32 = 1;
pub const DIALECT_MIDI: u32 = 1 << 1;
#[repr(C)]
pub struct NotePorts {
    pub count: unsafe extern "C" fn(*const Plugin, input: bool) -> u32,
    pub get: unsafe extern "C" fn(*const Plugin, index: u32, input: bool, *mut NotePortInfo) -> bool,
}
#[repr(C)]
pub struct NotePortInfo {
    pub id: u32,
    pub dialects: u32,
    pub preferred: u32,
    pub name: [c_char; NAME],
}

pub const CONFIGURABLE_PORTS: &CStr = c"clap.configurable-audio-ports/1";
pub const CONFIGURABLE_PORTS_OLD: &CStr = c"clap.configurable-audio-ports.draft1";
#[repr(C)]
pub struct ConfigurablePorts {
    pub can_apply: unsafe extern "C" fn(*const Plugin, *const PortRequest, count: u32) -> bool,
    pub apply: unsafe extern "C" fn(*const Plugin, *const PortRequest, count: u32) -> bool,
}
#[repr(C)]
pub struct PortRequest {
    pub input: bool,
    pub index: u32,
    pub channels: u32,
    pub kind: *const c_char,
    pub details: *const c_void,
}

pub const PORTS_ACTIVATION: &CStr = c"clap.audio-ports-activation/2";
pub const PORTS_ACTIVATION_OLD: &CStr = c"clap.audio-ports-activation/draft-2";
#[repr(C)]
pub struct PortsActivation {
    pub while_processing: unsafe extern "C" fn(*const Plugin) -> bool,
    pub set_active: unsafe extern "C" fn(*const Plugin, input: bool, index: u32, on: bool, sample_size: u32) -> bool,
}

pub const PARAMS: &CStr = c"clap.params";
pub const PARAM_IS_STEPPED: u32 = 1;
pub const PARAM_IS_READONLY: u32 = 1 << 3;
pub const PARAM_IS_BYPASS: u32 = 1 << 4;
pub const PARAM_IS_AUTOMATABLE: u32 = 1 << 5;
pub const PARAM_IS_ENUM: u32 = 1 << 16;
#[repr(C)]
pub struct Params {
    pub count: unsafe extern "C" fn(*const Plugin) -> u32,
    pub info: unsafe extern "C" fn(*const Plugin, index: u32, *mut ParamInfo) -> bool,
    pub value: unsafe extern "C" fn(*const Plugin, param: u32, *mut f64) -> bool,
    pub to_text: unsafe extern "C" fn(*const Plugin, param: u32, value: f64, *mut c_char, capacity: u32) -> bool,
    pub from_text: unsafe extern "C" fn(*const Plugin, param: u32, *const c_char, *mut f64) -> bool,
    pub flush: unsafe extern "C" fn(*const Plugin, *const InputEvents, *const OutputEvents),
}
#[repr(C)]
pub struct ParamInfo {
    pub id: u32,
    pub flags: u32,
    pub cookie: *mut c_void,
    pub name: [c_char; NAME],
    pub module: [c_char; PATH],
    pub min: f64,
    pub max: f64,
    pub default: f64,
}
pub const RESCAN_VALUES: u32 = 1;
#[repr(C)]
pub struct HostParams {
    pub rescan: Option<unsafe extern "C" fn(*const Host, flags: u32)>,
    pub clear: Option<unsafe extern "C" fn(*const Host, param: u32, flags: u32)>,
    pub request_flush: Option<unsafe extern "C" fn(*const Host)>,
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
    pub read: Option<unsafe extern "C" fn(*const InStream, *mut c_void, size: u64) -> i64>,
}
#[repr(C)]
pub struct OutStream {
    pub ctx: *mut c_void,
    pub write: Option<unsafe extern "C" fn(*const OutStream, *const c_void, size: u64) -> i64>,
}

pub const LATENCY: &CStr = c"clap.latency";
pub const TAIL: &CStr = c"clap.tail";
/// By how much the volume is being changed. A draft extension
pub const GAIN_METERING: &CStr = c"clap.gain-adjustment-metering/0";
#[repr(C)]
pub struct GainMetering {
    /// dB. Negative when it is lowered
    pub get: unsafe extern "C" fn(*const Plugin) -> f64,
}

/// `clap.latency` and `clap.tail` have the same form
#[repr(C)]
pub struct Samples {
    pub get: unsafe extern "C" fn(*const Plugin) -> u32,
}
#[repr(C)]
pub struct HostSamples {
    pub changed: Option<unsafe extern "C" fn(*const Host)>,
}

pub const RENDER: &CStr = c"clap.render";
pub const RENDER_REALTIME: i32 = 0;
pub const RENDER_OFFLINE: i32 = 1;
#[repr(C)]
pub struct Render {
    pub is_realtime_only: unsafe extern "C" fn(*const Plugin) -> bool,
    pub set: unsafe extern "C" fn(*const Plugin, mode: i32) -> bool,
}

pub const REMOTE_CONTROLS: &CStr = c"clap.remote-controls/2";
pub const REMOTE_CONTROLS_OLD: &CStr = c"clap.remote-controls.draft/2";
#[repr(C)]
pub struct RemoteControls {
    pub count: unsafe extern "C" fn(*const Plugin) -> u32,
    pub get: unsafe extern "C" fn(*const Plugin, index: u32, *mut Page) -> bool,
}
#[repr(C)]
pub struct Page {
    pub section: [c_char; NAME],
    pub id: u32,
    pub name: [c_char; NAME],
    pub params: [u32; 8],
    pub is_for_preset: bool,
}

/// The host's side of `clap.state`. From the main thread
#[repr(C)]
pub struct HostState {
    pub mark_dirty: Option<unsafe extern "C" fn(*const Host)>,
}

pub const LOG: &CStr = c"clap.log";
pub const LOG_ERROR: i32 = 3;
pub const LOG_FATAL: i32 = 4;
#[repr(C)]
pub struct HostLog {
    pub log: Option<unsafe extern "C" fn(*const Host, severity: i32, *const c_char)>,
}

pub const GUI: &CStr = c"clap.gui";
#[repr(C)]
pub struct Gui {
    pub is_supported: unsafe extern "C" fn(*const Plugin, kind: *const c_char, floating: bool) -> bool,
    pub preferred: unsafe extern "C" fn(*const Plugin, kind: *mut *const c_char, floating: *mut bool) -> bool,
    pub create: unsafe extern "C" fn(*const Plugin, kind: *const c_char, floating: bool) -> bool,
    pub destroy: unsafe extern "C" fn(*const Plugin),
    pub set_scale: unsafe extern "C" fn(*const Plugin, scale: f64) -> bool,
    pub size: unsafe extern "C" fn(*const Plugin, width: *mut u32, height: *mut u32) -> bool,
    pub can_resize: unsafe extern "C" fn(*const Plugin) -> bool,
    pub resize_hints: unsafe extern "C" fn(*const Plugin, *mut ResizeHints) -> bool,
    pub adjust_size: unsafe extern "C" fn(*const Plugin, width: *mut u32, height: *mut u32) -> bool,
    pub set_size: unsafe extern "C" fn(*const Plugin, width: u32, height: u32) -> bool,
    pub set_parent: unsafe extern "C" fn(*const Plugin, *const Window) -> bool,
    pub set_transient: unsafe extern "C" fn(*const Plugin, *const Window) -> bool,
    pub suggest_title: unsafe extern "C" fn(*const Plugin, title: *const c_char),
    pub show: unsafe extern "C" fn(*const Plugin) -> bool,
    pub hide: unsafe extern "C" fn(*const Plugin) -> bool,
}
#[repr(C)]
pub struct Window {
    pub kind: *const c_char,
    pub handle: *mut c_void, // on X11, the number of the window
}
#[repr(C)]
pub struct ResizeHints {
    pub across: bool,
    pub down: bool,
    pub keep_shape: bool,
    pub width: u32,
    pub height: u32,
}

pub const TIMER: &CStr = c"clap.timer-support";
#[repr(C)]
pub struct Timer {
    pub on_timer: unsafe extern "C" fn(*const Plugin, id: u32),
}
#[repr(C)]
pub struct HostTimer {
    pub register: Option<unsafe extern "C" fn(*const Host, period_ms: u32, id: *mut u32) -> bool>,
    pub unregister: Option<unsafe extern "C" fn(*const Host, id: u32) -> bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers come from running the official headers through a C compiler (64-bit)
    #[test]
    fn the_layout_matches_the_header() {
        crate::formats::layout! {
            Entry { 40, init 16, deinit 24, get_factory 32 }
            PluginFactory { 24, count 0, descriptor 8, create 16 }
            Descriptor { 88, id 16, plugin_version 64, features 80 }
            Host { 88, data 16, get_extension 56, request_restart 64, request_process 72, request_callback 80 }
            Plugin {
                96, data 8, init 16, destroy 24, activate 32, deactivate 40, start_processing 48, stop_processing 56, reset 64, process 72,
                get_extension 80, on_main_thread 88
            }
            Process { 64, frames 8, transport 16, inputs 24, outputs 32, input_count 40, output_count 44, in_events 48, out_events 56 }
            AudioBuffer { 32, channels 16, constant_mask 24 }
            Header { 16, time 4, space 8, kind 10, flags 12 }
            ParamValue { 56, param 16, cookie 24, note 32, port 36, channel 38, key 40, value 48 }
            Gesture { 20, param 16 }
            NoteEvent { 40, note 16, port 20, channel 22, key 24, velocity 32 }
            Expression { 40, what 16, note 20, port 24, channel 26, key 28, value 32 }
            MidiEvent { 24, port 16, data 18 }
            NotePorts { 16, count 0, get 8 }
            NotePortInfo { 268, dialects 4, preferred 8, name 12 }
            Transport { 104, flags 16, song_beats 24, song_seconds 32, tempo 40, bar_start 88, bar_number 96, numerator 100, denominator 102 }
            InputEvents { 24, size 8, get 16 }
            OutputEvents { 16, try_push 8 }
            AudioPorts { 16, count 0, get 8 }
            ConfigurablePorts { 16, can_apply 0, apply 8 }
            PortsActivation { 16, while_processing 0, set_active 8 }
            Params { 48, count 0, info 8, value 16, to_text 24, from_text 32, flush 40 }
            HostParams { 24, rescan 0, clear 8, request_flush 16 }
            State { 16, save 0, load 8 }
            InStream { 16, read 8 }
            OutStream { 16, write 8 }
            Samples { 8 }
            HostSamples { 8 }
            Gui {
                120, is_supported 0, preferred 8, create 16, destroy 24, set_scale 32, size 40, can_resize 48, resize_hints 56, adjust_size 64,
                set_size 72, set_parent 80, set_transient 88, suggest_title 96, show 104, hide 112
            }
            Window { 16, handle 8 }
            ResizeHints { 12, down 1, keep_shape 2, width 4, height 8 }
            Timer { 8 }
            HostTimer { 16, unregister 8 }
            Render { 16, is_realtime_only 0, set 8 }
            RemoteControls { 16, count 0, get 8 }
            HostLog { 8 }
            HostState { 8 }
            PortInfo { 288, name 4, flags 260, channels 264, kind 272, in_place_pair 280 }
            PortRequest { 32, index 4, channels 8, kind 16 }
            ParamInfo { 1320, flags 4, cookie 8, name 16, module 272, min 1296, max 1304, default 1312 }
            Page { 552, id 256, name 260, params 516, is_for_preset 548 }
        }
    }
}
