//! Only the parts of the VST3 rules that are used. Laid out the same as the official headers (`third_party/README.md`).
//! Every object has a pointer to a table of functions (`table`) at its head, and the table follows the order of the functions in the headers

#![allow(missing_docs)]

use std::ffi::{c_char, c_void};

/// The id of an interface
pub type Id = [u8; 16];

/// Turns an id, written in the headers as four 32-bit numbers, into its layout in memory
const fn id(parts: [u32; 4]) -> Id {
    let (mut to, mut i) = ([0; 16], 0);
    while i < 16 {
        to[i] = parts[i / 4].to_be_bytes()[i % 4];
        i += 1;
    }
    in_memory(to)
}

/// Only on Windows, the first 8 bytes are in a different order
pub const fn in_memory(x: Id) -> Id {
    if cfg!(windows) { [x[3], x[2], x[1], x[0], x[5], x[4], x[7], x[6], x[8], x[9], x[10], x[11], x[12], x[13], x[14], x[15]] } else { x }
}

pub const UNKNOWN: Id = id([0x0000_0000, 0x0000_0000, 0xC000_0000, 0x0000_0046]);
pub const PLUGIN_BASE: Id = id([0x2288_8DDB, 0x156E_45AE, 0x8358_B348, 0x0819_0625]);
pub const FACTORY: Id = id([0x7A4D_811C, 0x5211_4A1F, 0xAED9_D2EE, 0x0B43_BF9F]);
pub const FACTORY_2: Id = id([0x0007_B650, 0xF24B_4C0B, 0xA464_EDB9, 0xF00B_2ABB]);
pub const FACTORY_3: Id = id([0x4555_A2AB, 0xC123_4E57, 0x9B12_2910, 0x3687_8931]);
pub const COMPONENT: Id = id([0xE831_FF31, 0xF2D5_4301, 0x928E_BBEE, 0x2569_7802]);
pub const PROCESSOR: Id = id([0x4204_3F99, 0xB7DA_453C, 0xA569_E79D, 0x9AAE_C33D]);
pub const CONTROLLER: Id = id([0xDCD7_BBE3, 0x7742_448D, 0xA874_AACC, 0x979C_759E]);
pub const NEEDS: Id = id([0x2A65_4303, 0xEF76_4E3D, 0x95B5_FE83, 0x730E_F6D0]);
pub const MAPPING: Id = id([0xDF0F_F9F7, 0x49B7_4669, 0xB63A_B732, 0x7ADB_F5E5]);
pub const EXPRESSIONS: Id = id([0xB7F8_F859, 0x4123_4872, 0x9116_9581, 0x4F37_21A3]);
pub const FINGERS: Id = id([0xB030_78FF, 0x94D2_4AC8, 0x90CC_D303, 0xD413_3324]);
pub const EVENTS: Id = id([0x3A2C_4214, 0x3463_49FE, 0xB2C4_F397, 0xB969_5A44]);
pub const VIEW: Id = id([0x5BC3_2507, 0xD060_49EA, 0xA615_1B52, 0x2B75_5B29]);
pub const SCALING: Id = id([0x65ED_9690, 0x8AC4_4525, 0x8AAD_EF7A, 0x72EA_703F]);
pub const TIMER: Id = id([0x10BD_D94F, 0x4142_4774, 0x821F_AD8F, 0xECA7_2CA9]);
// From here down, the interfaces on the host's side
pub const FRAME: Id = id([0x367F_AF01, 0xAFA9_4693, 0x8D4D_A2A0, 0xED08_82A3]);
pub const RUN_LOOP: Id = id([0x18C3_5366, 0x9776_4F1A, 0x9C5B_8385, 0x7A87_1389]);
pub const APPLICATION: Id = id([0x58E5_95CC, 0xDB2D_4969, 0x8B6A_AF8C, 0x36A6_64E5]);
pub const HANDLER: Id = id([0x93A0_BEA3, 0x0BD0_45DB, 0x8E89_0B0C, 0xC1E4_6AC6]);
pub const HANDLER_2: Id = id([0xF040_B4B3, 0xA360_45EC, 0xABCD_C045, 0xB4D5_A2CC]);
pub const STREAM: Id = id([0xC3BF_6EA2, 0x3099_4752, 0x9B6B_F990, 0x1EE3_3E9B]);
pub const CHANGES: Id = id([0xA477_9663, 0x0BB6_4A56, 0xB443_84A8, 0x466F_EB9D]);
pub const QUEUE: Id = id([0x0126_3A18, 0xED07_4F6F, 0x98C9_D356, 0x4686_F9BA]);

/// The answer of a function (tresult)
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer(i32);
#[rustfmt::skip]
impl Answer {
    pub const OK: Self = Answer(0);
    pub const NO: Self = Answer(1);
    pub const NO_INTERFACE: Self = Answer(if cfg!(windows) { 0x8000_4002_u32 as i32 } else { -1 });
    pub const INVALID: Self = Answer(if cfg!(windows) { 0x8007_0057_u32 as i32 } else { 2 });
    pub const NOT_IMPLEMENTED: Self = Answer(if cfg!(windows) { 0x8000_4001_u32 as i32 } else { 3 });
    pub const BROKEN: Self = Answer(if cfg!(windows) { 0x8000_4005_u32 as i32 } else { 4 });
}
impl Default for Answer {
    /// The answer after a panic halfway
    fn default() -> Self {
        Self::BROKEN
    }
}
impl From<bool> for Answer {
    fn from(ok: bool) -> Self {
        if ok { Self::OK } else { Self::NO }
    }
}

/// Every object starts in this form in memory
#[repr(C)]
pub struct Object<T> {
    pub table: *const T,
}
type This = *mut c_void;

#[repr(C)]
pub struct Unknown {
    pub query: unsafe extern "system" fn(This, *const Id, *mut *mut c_void) -> Answer,
    pub add_ref: unsafe extern "system" fn(This) -> u32,
    pub release: unsafe extern "system" fn(This) -> u32,
}

// ---- Entry ----

#[repr(C)]
pub struct Factory {
    pub unknown: Unknown,
    pub info: unsafe extern "system" fn(This, *mut FactoryInfo) -> Answer,
    pub count: unsafe extern "system" fn(This) -> i32,
    pub class_info: unsafe extern "system" fn(This, index: i32, *mut ClassInfo) -> Answer,
    pub create: unsafe extern "system" fn(This, class: *const Id, id: *const Id, *mut *mut c_void) -> Answer,
    pub class_info_2: unsafe extern "system" fn(This, index: i32, *mut ClassInfo2) -> Answer,
    pub class_info_unicode: unsafe extern "system" fn(This, index: i32, *mut ClassInfoW) -> Answer,
    pub set_host: unsafe extern "system" fn(This, host: This) -> Answer,
}
pub const IS_UNICODE: i32 = 1 << 4;
pub const MANY: i32 = i32::MAX; // any number of them can be made
pub const AUDIO_EFFECT: &str = "Audio Module Class";
pub const SDK: &str = "VST 3.8.0";

#[repr(C)]
pub struct FactoryInfo {
    pub vendor: [c_char; 64],
    pub url: [c_char; 256],
    pub email: [c_char; 128],
    pub flags: i32,
}
#[repr(C)]
pub struct ClassInfo {
    pub id: Id,
    pub cardinality: i32,
    pub category: [c_char; 32],
    pub name: [c_char; 64],
}
#[repr(C)]
pub struct ClassInfo2 {
    pub id: Id,
    pub cardinality: i32,
    pub category: [c_char; 32],
    pub name: [c_char; 64],
    pub flags: u32,
    pub sub_categories: [c_char; 128],
    pub vendor: [c_char; 64],
    pub version: [c_char; 64],
    pub sdk_version: [c_char; 64],
}
#[repr(C)]
pub struct ClassInfoW {
    pub id: Id,
    pub cardinality: i32,
    pub category: [c_char; 32],
    pub name: [u16; 64],
    pub flags: u32,
    pub sub_categories: [c_char; 128],
    pub vendor: [u16; 64],
    pub version: [u16; 64],
    pub sdk_version: [u16; 64],
}

// ---- The sound side ----

#[repr(C)]
pub struct Base {
    pub unknown: Unknown,
    pub initialize: unsafe extern "system" fn(This, host: This) -> Answer,
    pub terminate: unsafe extern "system" fn(This) -> Answer,
}

#[repr(C)]
pub struct Component {
    pub base: Base,
    pub controller_class: unsafe extern "system" fn(This, *mut Id) -> Answer,
    pub set_io_mode: unsafe extern "system" fn(This, mode: i32) -> Answer,
    pub bus_count: unsafe extern "system" fn(This, media: i32, direction: i32) -> i32,
    pub bus_info: unsafe extern "system" fn(This, media: i32, direction: i32, index: i32, *mut BusInfo) -> Answer,
    pub routing_info: unsafe extern "system" fn(This, *mut c_void, *mut c_void) -> Answer,
    pub activate_bus: unsafe extern "system" fn(This, media: i32, direction: i32, index: i32, on: u8) -> Answer,
    pub set_active: unsafe extern "system" fn(This, on: u8) -> Answer,
    pub set_state: unsafe extern "system" fn(This, *mut Object<Stream>) -> Answer,
    pub get_state: unsafe extern "system" fn(This, *mut Object<Stream>) -> Answer,
}
pub const AUDIO: i32 = 0;
pub const EVENT: i32 = 1;
pub const INPUT: i32 = 0;
pub const OUTPUT: i32 = 1;
pub const IS_DEFAULT_ACTIVE: u32 = 1;
#[repr(C)]
pub struct BusInfo {
    pub media: i32,
    pub direction: i32,
    pub channels: i32,
    pub name: [u16; 128],
    pub kind: i32, // 0 for the main one, 1 for a side-chain and the like
    pub flags: u32,
}

#[repr(C)]
pub struct Processor {
    pub unknown: Unknown,
    pub set_bus_arrangements: unsafe extern "system" fn(This, *mut u64, inputs: i32, *mut u64, outputs: i32) -> Answer,
    pub bus_arrangement: unsafe extern "system" fn(This, direction: i32, index: i32, *mut u64) -> Answer,
    pub can_process_sample_size: unsafe extern "system" fn(This, size: i32) -> Answer,
    pub latency: unsafe extern "system" fn(This) -> u32,
    pub setup_processing: unsafe extern "system" fn(This, *mut ProcessSetup) -> Answer,
    pub set_processing: unsafe extern "system" fn(This, on: u8) -> Answer,
    pub process: unsafe extern "system" fn(This, *mut ProcessData) -> Answer,
    pub tail: unsafe extern "system" fn(This) -> u32,
}
pub const NO_SPEAKERS: u64 = 0;
pub const MONO: u64 = 1 << 19;
pub const STEREO: u64 = 3;
pub const SAMPLE_32: i32 = 0;
pub const REALTIME: i32 = 0;
pub const OFFLINE: i32 = 2;
#[repr(C)]
pub struct ProcessSetup {
    pub mode: i32,
    pub sample_size: i32,
    pub max_frames: i32,
    pub rate: f64,
}
#[repr(C)]
pub struct ProcessData {
    pub mode: i32,
    pub sample_size: i32,
    pub frames: i32,
    pub input_count: i32,
    pub output_count: i32,
    pub inputs: *mut BusBuffers,
    pub outputs: *mut BusBuffers,
    pub in_changes: *mut Object<Changes>,
    pub out_changes: *mut Object<Changes>,
    pub in_events: *mut Object<Events>,
    pub out_events: *mut Object<Events>,
    pub context: *mut Position,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BusBuffers {
    pub channels: i32,
    pub silence: u64,
    pub buffers: *mut *mut f32,
}

/// The position in the song (ProcessContext)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Position {
    pub state: u32,
    pub rate: f64,
    pub project_samples: i64,
    pub system_time: i64,
    pub continuous_samples: i64,
    pub project_beats: f64,
    pub bar_beats: f64,
    pub cycle_start: f64,
    pub cycle_end: f64,
    pub tempo: f64,
    pub numerator: i32,
    pub denominator: i32,
    pub chord: [u8; 4],
    pub smpte: i32,
    pub frame_rate: [u32; 2],
    pub next_clock: i32,
}
pub const IS_PLAYING: u32 = 1 << 1;
pub const HAS_BEATS: u32 = 1 << 9;
pub const HAS_TEMPO: u32 = 1 << 10;
pub const HAS_BAR: u32 = 1 << 11;
pub const HAS_METER: u32 = 1 << 13;

/// What is needed of the position in the song (IProcessContextRequirements)
#[repr(C)]
pub struct Needs {
    pub unknown: Unknown,
    pub needs: unsafe extern "system" fn(This) -> u32,
}
pub const NEEDS_BEATS: u32 = 1 << 2;
pub const NEEDS_BAR: u32 = 1 << 3;
pub const NEEDS_TEMPO: u32 = 1 << 6;
pub const NEEDS_METER: u32 = 1 << 7;
pub const NEEDS_PLAYING: u32 = 1 << 10;

// ---- The knob side ----

#[repr(C)]
pub struct Controller {
    pub base: Base,
    pub set_component_state: unsafe extern "system" fn(This, *mut Object<Stream>) -> Answer,
    pub set_state: unsafe extern "system" fn(This, *mut Object<Stream>) -> Answer,
    pub get_state: unsafe extern "system" fn(This, *mut Object<Stream>) -> Answer,
    pub param_count: unsafe extern "system" fn(This) -> i32,
    pub param_info: unsafe extern "system" fn(This, index: i32, *mut ParamInfo) -> Answer,
    pub to_text: unsafe extern "system" fn(This, param: u32, value: f64, *mut [u16; 128]) -> Answer,
    pub from_text: unsafe extern "system" fn(This, param: u32, *const u16, *mut f64) -> Answer,
    pub to_plain: unsafe extern "system" fn(This, param: u32, value: f64) -> f64,
    pub to_normal: unsafe extern "system" fn(This, param: u32, plain: f64) -> f64,
    pub value: unsafe extern "system" fn(This, param: u32) -> f64,
    pub set_value: unsafe extern "system" fn(This, param: u32, value: f64) -> Answer,
    pub set_handler: unsafe extern "system" fn(This, *mut Object<Handler>) -> Answer,
    pub create_view: unsafe extern "system" fn(This, name: *const c_char) -> *mut c_void,
}
pub const CAN_AUTOMATE: i32 = 1;
pub const IS_READ_ONLY: i32 = 1 << 1;
pub const IS_LIST: i32 = 1 << 3;
pub const IS_HIDDEN: i32 = 1 << 4;
pub const IS_BYPASS: i32 = 1 << 16;
#[repr(C)]
pub struct ParamInfo {
    pub id: u32,
    pub title: [u16; 128],
    pub short_title: [u16; 128],
    pub units: [u16; 128],
    pub step_count: i32,
    pub default: f64,
    pub unit: i32,
    pub flags: i32,
}

// ---- Objects of the host ----

/// The host itself (IHostApplication)
#[repr(C)]
pub struct Application {
    pub unknown: Unknown,
    pub name: unsafe extern "system" fn(This, *mut [u16; 128]) -> Answer,
    pub create: unsafe extern "system" fn(This, class: *const Id, id: *const Id, *mut *mut c_void) -> Answer,
}

/// Receives the movements of knobs and the requests to rebuild (IComponentHandler)
#[repr(C)]
pub struct Handler {
    pub unknown: Unknown,
    pub begin_edit: unsafe extern "system" fn(This, param: u32) -> Answer,
    pub perform_edit: unsafe extern "system" fn(This, param: u32, value: f64) -> Answer,
    pub end_edit: unsafe extern "system" fn(This, param: u32) -> Answer,
    pub restart: unsafe extern "system" fn(This, flags: i32) -> Answer,
}
/// The second part of it, which not every host has (IComponentHandler2)
#[repr(C)]
pub struct Handler2 {
    pub unknown: Unknown,
    pub set_dirty: unsafe extern "system" fn(This, dirty: u8) -> Answer,
    pub open_editor: unsafe extern "system" fn(This, name: *const c_char) -> Answer,
    pub start_group: unsafe extern "system" fn(This) -> Answer,
    pub finish_group: unsafe extern "system" fn(This) -> Answer,
}
pub const RELOAD_COMPONENT: i32 = 1;
pub const IO_CHANGED: i32 = 1 << 1;
pub const LATENCY_CHANGED: i32 = 1 << 3;

pub const SEEK_SET: i32 = 0;
pub const SEEK_CURRENT: i32 = 1;
pub const SEEK_END: i32 = 2;
/// Reads and writes the state (IBStream)
#[repr(C)]
pub struct Stream {
    pub unknown: Unknown,
    pub read: unsafe extern "system" fn(This, *mut c_void, size: i32, *mut i32) -> Answer,
    pub write: unsafe extern "system" fn(This, *mut c_void, size: i32, *mut i32) -> Answer,
    pub seek: unsafe extern "system" fn(This, to: i64, mode: i32, *mut i64) -> Answer,
    pub tell: unsafe extern "system" fn(This, *mut i64) -> Answer,
}

/// All the changes of knobs that arrived in one block (IParameterChanges)
#[repr(C)]
pub struct Changes {
    pub unknown: Unknown,
    pub count: unsafe extern "system" fn(This) -> i32,
    pub get: unsafe extern "system" fn(This, index: i32) -> *mut Object<Queue>,
    pub add: unsafe extern "system" fn(This, param: *const u32, index: *mut i32) -> *mut Object<Queue>,
}
/// Of those, the row of points for one knob (IParamValueQueue)
#[repr(C)]
pub struct Queue {
    pub unknown: Unknown,
    pub param: unsafe extern "system" fn(This) -> u32,
    pub count: unsafe extern "system" fn(This) -> i32,
    pub get: unsafe extern "system" fn(This, index: i32, time: *mut i32, value: *mut f64) -> Answer,
    pub add: unsafe extern "system" fn(This, time: i32, value: f64, index: *mut i32) -> Answer,
}

// ---- Window ----

/// The name passed to `create_view()`
pub const EDITOR: &std::ffi::CStr = c"editor";

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
/// The window (IPlugView)
#[repr(C)]
pub struct View {
    pub unknown: Unknown,
    pub is_supported: unsafe extern "system" fn(This, kind: *const c_char) -> Answer,
    pub attached: unsafe extern "system" fn(This, parent: *mut c_void, kind: *const c_char) -> Answer,
    pub removed: unsafe extern "system" fn(This) -> Answer,
    pub on_wheel: unsafe extern "system" fn(This, distance: f32) -> Answer,
    pub on_key_down: unsafe extern "system" fn(This, key: u16, code: i16, modifiers: i16) -> Answer,
    pub on_key_up: unsafe extern "system" fn(This, key: u16, code: i16, modifiers: i16) -> Answer,
    pub size: unsafe extern "system" fn(This, *mut Rect) -> Answer,
    pub on_size: unsafe extern "system" fn(This, *mut Rect) -> Answer,
    pub on_focus: unsafe extern "system" fn(This, on: u8) -> Answer,
    pub set_frame: unsafe extern "system" fn(This, *mut Object<Frame>) -> Answer,
    pub can_resize: unsafe extern "system" fn(This) -> Answer,
    pub check_size: unsafe extern "system" fn(This, *mut Rect) -> Answer,
}
/// Receives the scale of the screen (IPlugViewContentScaleSupport)
#[repr(C)]
pub struct Scaling {
    pub unknown: Unknown,
    pub set: unsafe extern "system" fn(This, factor: f32) -> Answer,
}
/// The frame outside the window. On the host's side (IPlugFrame)
#[repr(C)]
pub struct Frame {
    pub unknown: Unknown,
    pub resize: unsafe extern "system" fn(This, *mut Object<View>, *mut Rect) -> Answer,
}
/// Only on Linux. The host calls it at fixed intervals (Linux::ITimerHandler)
#[repr(C)]
pub struct Timer {
    pub unknown: Unknown,
    pub on_timer: unsafe extern "system" fn(This),
}
/// Only on Linux. The host's clock (Linux::IRunLoop)
#[repr(C)]
pub struct RunLoop {
    pub unknown: Unknown,
    pub register_events: unsafe extern "system" fn(This, handler: *mut c_void, file: i32) -> Answer,
    pub unregister_events: unsafe extern "system" fn(This, handler: *mut c_void) -> Answer,
    pub register_timer: unsafe extern "system" fn(This, *mut Object<Timer>, period_ms: u64) -> Answer,
    pub unregister_timer: unsafe extern "system" fn(This, *mut Object<Timer>) -> Answer,
}

/// All the notes that arrived in one block (IEventList)
#[repr(C)]
pub struct Events {
    pub unknown: Unknown,
    pub count: unsafe extern "system" fn(This) -> i32,
    pub get: unsafe extern "system" fn(This, index: i32, *mut Event) -> Answer,
    pub add: unsafe extern "system" fn(This, *mut Event) -> Answer,
}
/// Written in the form it has for notes. The size is the same for the other kinds
#[repr(C, align(8))]
#[derive(Clone, Copy, Default)]
pub struct Event {
    pub bus: i32,
    pub time: i32,
    pub beat: f64,
    pub flags: u16,
    pub kind: u16,
    pub gap: u32,
    pub channel: i16,
    pub key: i16,
    pub a: f32, // when pressed, how far the pitch is off; when released, the strength
    pub b: f32, // the strength when pressed
    pub rest: [u32; 3],
}
pub const NOTE_ON: u16 = 0;
pub const NOTE_OFF: u16 = 1;
pub const KEY_PRESSURE: u16 = 3;
pub const EXPRESSION: u16 = 4;
pub const CONTROL_CHANGE: u16 = 65535;
impl Event {
    /// A key goes down or up. For notes that this product sends
    pub fn key(on: bool, channel: u8, key: u8, force: f32) -> Self {
        let (channel, key, none) = (channel.into(), key.into(), u32::MAX); // `none` is −1, no number
        if on {
            Event { kind: NOTE_ON, channel, key, a: 0.0, b: force, rest: [0, none, 0], ..Event::default() }
        } else {
            Event { kind: NOTE_OFF, channel, key, a: force, b: f32::from_bits(none), rest: [0; 3], ..Event::default() }
        }
    }
    /// A controller, the pitch bend or the pressure of a channel (LegacyMIDICCOutEvent)
    pub fn controller(which: u8, channel: u8, x: u8, more: u8) -> Self {
        Event { kind: CONTROL_CHANGE, channel: i16::from_ne_bytes([which, channel]), key: i16::from_ne_bytes([x, more]), ..Event::default() }
    }
    /// The number of the note at the host, when it is pressed. Less than 0 if it has none
    pub fn pressed_id(&self) -> i32 {
        self.rest[1] as i32
    }
    /// The value `x` (0 to 1) of one thing about the note with this number
    pub fn of_note(what: u32, id: i32, x: f64) -> Self {
        let bits = x.to_bits();
        let [channel, key] = [what as i16, (what >> 16) as i16];
        Event { kind: EXPRESSION, channel, key, a: f32::from_bits(id as u32), b: f32::from_bits(bits as u32), rest: [(bits >> 32) as u32, 0, 0], ..Event::default() }
    }
    /// For [`EXPRESSION`]: which one it is, the number of the note, the value (0 to 1)
    pub fn expression(&self) -> (u32, i32, f64) {
        let value = u64::from(self.b.to_bits()) | u64::from(self.rest[0]) << 32;
        (u32::from(self.channel as u16) | u32::from(self.key as u16) << 16, self.a.to_bits() as i32, f64::from_bits(value))
    }
}

/// What can change in a single note (INoteExpressionController)
#[repr(C)]
pub struct Expressions {
    pub unknown: Unknown,
    pub count: unsafe extern "system" fn(This, bus: i32, channel: i16) -> i32,
    pub info: unsafe extern "system" fn(This, bus: i32, channel: i16, index: i32, *mut ExpressionInfo) -> Answer,
    pub to_text: unsafe extern "system" fn(This, bus: i32, channel: i16, what: u32, value: f64, *mut [u16; 128]) -> Answer,
    pub from_text: unsafe extern "system" fn(This, bus: i32, channel: i16, what: u32, *const u16, *mut f64) -> Answer,
}
/// NoteExpressionTypeInfo
#[repr(C)]
pub struct ExpressionInfo {
    pub id: u32,
    pub title: [u16; 128],
    pub short_title: [u16; 128],
    pub units: [u16; 128],
    pub unit: i32,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    pub step_count: i32,
    pub gap: u32, // the four before this are a structure of their own
    pub param: u32,
    pub flags: i32,
}
pub const TUNING: u32 = 2; // 0 to 1 is −120 to 120 semitones
pub const BRIGHTNESS: u32 = 5;
pub const PRESSURE: u32 = 100_000; // VST3 has no number for it. The first of those that a product may choose
pub const HAS_MIDDLE: i32 = 1;

/// Which movement of a finger changes what (INoteExpressionPhysicalUIMapping)
#[repr(C)]
pub struct Fingers {
    pub unknown: Unknown,
    pub fill: unsafe extern "system" fn(This, bus: i32, channel: i16, *mut FingerList) -> Answer,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Finger {
    pub movement: u32, // 0 sideways, 1 along the key, 2 the pressure
    pub what: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FingerList {
    pub count: u32,
    pub list: *mut Finger,
}
pub const NOTHING: u32 = u32::MAX;

/// Which knob receives a MIDI controller (IMidiMapping)
#[repr(C)]
pub struct Mapping {
    pub unknown: Unknown,
    pub assignment: unsafe extern "system" fn(This, bus: i32, channel: i16, controller: i16, *mut u32) -> Answer,
}
pub const CHANNEL_PRESSURE: i16 = 128;
pub const PITCH_BEND: i16 = 129;

/// The form in which a program gets the switch for the replay memory
#[repr(C)]
pub struct Switch {
    pub unknown: Unknown,
    pub replay_switch: unsafe extern "system" fn(This) -> *const crate::formats::ReplaySwitch,
}

/// The form in which a program gets what tells it how far back to start
#[repr(C)]
pub struct Past {
    pub unknown: Unknown,
    pub history: unsafe extern "system" fn(This) -> *const crate::formats::History,
}

/// The form in which the tool for the checks gets the interface in `runtime/inspect.rs`
#[repr(C)]
pub struct Inspect {
    pub unknown: Unknown,
    pub inspector: unsafe extern "system" fn(This) -> *const crate::runtime::inspect::Inspector,
}

/// Makes the id shown to the host from the id of the product (volund.lock). Arranged so that the same 32 digits are seen on every OS
pub const fn class_id(info: &crate::glue::PluginInfo) -> Id {
    in_memory(info.vst3_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers come from running the official headers through a C++ compiler (64-bit)
    #[test]
    fn the_layout_matches_the_header() {
        crate::formats::layout! {
            Unknown { 24, query 0, add_ref 8, release 16 }
            Factory { 80, info 24, count 32, class_info 40, create 48, class_info_2 56, class_info_unicode 64, set_host 72 }
            Base { 40, initialize 24, terminate 32 }
            Component {
                112, controller_class 40, set_io_mode 48, bus_count 56, bus_info 64, routing_info 72, activate_bus 80, set_active 88, set_state 96,
                get_state 104
            }
            Processor {
                88, set_bus_arrangements 24, bus_arrangement 32, can_process_sample_size 40, latency 48, setup_processing 56, set_processing 64,
                process 72, tail 80
            }
            Needs { 32, needs 24 }
            Controller {
                144, set_component_state 40, set_state 48, get_state 56, param_count 64, param_info 72, to_text 80, from_text 88, to_plain 96,
                to_normal 104, value 112, set_value 120, set_handler 128, create_view 136
            }
            Handler { 56, begin_edit 24, perform_edit 32, end_edit 40, restart 48 }
            Handler2 { 56, set_dirty 24, open_editor 32, start_group 40, finish_group 48 }
            Application { 40, name 24, create 32 }
            Stream { 56, read 24, write 32, seek 40, tell 48 }
            Changes { 48, count 24, get 32, add 40 }
            Queue { 56, param 24, count 32, get 40, add 48 }
            Rect { 16, top 4, right 8, bottom 12 }
            View {
                120, is_supported 24, attached 32, removed 40, on_wheel 48, on_key_down 56, on_key_up 64, size 72, on_size 80, on_focus 88,
                set_frame 96, can_resize 104, check_size 112
            }
            Scaling { 32, set 24 }
            Frame { 32, resize 24 }
            Timer { 32, on_timer 24 }
            RunLoop { 56, register_events 24, unregister_events 32, register_timer 40, unregister_timer 48 }
            FactoryInfo { 452, url 64, email 320, flags 448 }
            ClassInfo { 116, cardinality 16, category 20, name 52 }
            ClassInfo2 { 440, name 52, flags 116, sub_categories 120, vendor 248, version 312, sdk_version 376 }
            ClassInfoW { 696, name 52, flags 180, sub_categories 184, vendor 312, version 440, sdk_version 568 }
            BusInfo { 276, direction 4, channels 8, name 12, kind 268, flags 272 }
            ProcessSetup { 24, sample_size 4, max_frames 8, rate 16 }
            BusBuffers { 24, silence 8, buffers 16 }
            ProcessData { 80, sample_size 4, frames 8, input_count 12, output_count 16, inputs 24, outputs 32, in_changes 40, out_changes 48, in_events 56, out_events 64, context 72 }
            Expressions { 56, count 24, info 32, to_text 40, from_text 48 }
            ExpressionInfo { 816, title 4, short_title 260, units 516, unit 772, default 776, min 784, max 792, step_count 800, param 808, flags 812 }
            Fingers { 32, fill 24 }
            Finger { 8, what 4 }
            FingerList { 16, list 8 }
            ParamInfo { 792, title 4, short_title 260, units 516, step_count 772, default 776, unit 784, flags 788 }
            Position { 112, rate 8, project_samples 16, system_time 24, continuous_samples 32, project_beats 40, bar_beats 48, cycle_start 56, cycle_end 64, tempo 72, numerator 80, denominator 84, chord 88, smpte 92, frame_rate 96, next_clock 104 }
        }
    }
}
