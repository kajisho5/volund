//! A sample that writes CLAP directly, without the frame of VOLUND. It contains just one mistake that the frame would prevent. The package name decides which.
//! `raw_none` is a correct product and passes all the checks. Contents: a lookahead of 64 samples, light rounding, Gain and Bypass

use std::ffi::{CStr, c_char, c_void};
use std::ptr::{from_ref, null, null_mut};
use volund::glue::abi::clap as abi;

const LATENCY: usize = 64;
const TAIL: u32 = 32; // the rounding halves with each sample
const GAIN: u32 = 1;
const BYPASS: u32 = 2;

/// Is this the mistake to put into this sample?
fn has(fault: &str) -> bool {
    env!("CARGO_PKG_NAME") == fault
}

struct Raw {
    plugin: abi::Plugin,
    host: *const abi::Host,
    gain: f64,
    bypass: f64,
    line: [[f32; LATENCY]; 2],
    low: [f32; 2],
    at: usize,
    most: u32, // the block length that was promised
}
impl Raw {
    fn reset(&mut self) {
        (self.line, self.low, self.at) = ([[0.0; LATENCY]; 2], [0.0; 2], 0);
    }
    fn turn(&mut self, param: u32, value: f64) {
        *if param == GAIN { &mut self.gain } else { &mut self.bypass } = value;
    }
    /// # Safety
    /// `p` is a valid one, given by the host
    unsafe fn process(&mut self, p: &abi::Process) {
        // SAFETY: as the caller promised
        unsafe {
            if has("raw_crashes") && p.transport.as_ref().is_some_and(|t| t.tempo.is_nan()) {
                std::process::abort(); // S11: crashes if the tempo is NaN
            }
            let frames = if has("raw_long_block") { p.frames.min(self.most) } else { p.frames }; // S08: does not process the rest of a block that is longer than promised
            let (input, output) = (&*p.inputs, &*p.outputs);
            let mut events = values(p.in_events).peekable();
            for i in 0..frames as usize {
                while let Some(e) = events.next_if(|e| e.header.time as usize <= i) {
                    self.turn(e.param, e.value);
                }
                let level = 10_f64.powf(self.gain / 20.0) as f32;
                for c in 0..output.channels as usize {
                    let x = *(*input.data32.add(c)).add(i);
                    let is_broken = !(x.abs() < 1e6) && !has("raw_stays_nan"); // S06: broken input stays in the audio state, and it outputs NaN forever
                    let dry = std::mem::replace(&mut self.line[c][self.at], if is_broken || x.abs() < 1e-20 { 0.0 } else { x });
                    let low = &mut self.low[c];
                    *low += (dry - *low) * 0.5;
                    if low.abs() < 1e-20 {
                        *low = 0.0; // keeping very small numbers would slow the math down
                    }
                    let untouched = if has("raw_early_bypass") { x } else { dry }; // S13: does not line up the dry signal of Bypass with the latency
                    *(*output.data32.add(c)).add(i) = if self.bypass >= 0.5 { untouched } else { *low * level };
                }
                self.at = (self.at + 1) % LATENCY;
            }
            events.for_each(|e| self.turn(e.param, e.value));
        }
    }
}

/// What is saved: Gain, Bypass, and their checksum
fn saved(gain: f64, bypass: f64) -> [u8; 24] {
    let mut data = [0; 24];
    data[..8].copy_from_slice(&gain.to_le_bytes());
    data[8..16].copy_from_slice(&bypass.to_le_bytes());
    let sum = data[..16].iter().fold(1_u64, |sum, x| sum.wrapping_mul(31).wrapping_add((*x).into()));
    data[16..].copy_from_slice(&sum.to_le_bytes());
    data
}

fn text_of(param: u32, value: f64) -> String {
    if param == GAIN { format!("{value:.2} dB") } else { format!("{value:.0}") }
}
fn value_of(text: &str) -> Option<f64> {
    let value = text.trim_end_matches(" dB").parse::<f64>().ok()?;
    Some(if has("raw_rough_text") { value.trunc() } else { value }) // P06: drops everything after the decimal point
}

// ---- The CLAP interface ------------------------------------------------------
// SAFETY (for everything below): plugin was made by create(). Everything else is valid and given by the host

unsafe fn this<'a>(plugin: *const abi::Plugin) -> &'a mut Raw {
    // SAFETY: as written above. The host does not call 2 functions at the same time
    unsafe { &mut *(*plugin).data.cast() }
}
/// The values of the knobs, among the events that arrived
unsafe fn values<'a>(list: *const abi::InputEvents) -> impl Iterator<Item = &'a abi::ParamValue> {
    // SAFETY: as written above. If it is PARAM_VALUE, the whole has the form of ParamValue
    unsafe {
        let (size, get) = ((*list).size.unwrap(), (*list).get.unwrap());
        let all = (0..size(list)).map(move |i| &*get(list, i));
        all.filter(|e| e.space == abi::CORE_SPACE && e.kind == abi::PARAM_VALUE).map(|e| &*from_ref(e).cast())
    }
}
unsafe fn write_text(text: &str, to: *mut c_char, capacity: usize) {
    let n = text.len().min(capacity - 1);
    // SAFETY: capacity characters can be written to to
    unsafe {
        to.copy_from_nonoverlapping(text.as_ptr().cast(), n);
        *to.add(n) = 0;
    }
}

static PORTS: abi::AudioPorts = {
    unsafe extern "C" fn count(_: *const abi::Plugin, _: bool) -> u32 {
        1
    }
    unsafe extern "C" fn get(_: *const abi::Plugin, _: u32, _: bool, to: *mut abi::PortInfo) -> bool {
        let info = abi::PortInfo { id: 0, name: [0; abi::NAME], flags: abi::PORT_IS_MAIN, channels: 2, kind: abi::STEREO.as_ptr(), in_place_pair: abi::NOTHING };
        // SAFETY: as written above
        unsafe {
            to.write(info);
            write_text("Main", (&raw mut (*to).name).cast(), abi::NAME);
        }
        true
    }
    abi::AudioPorts { count, get }
};

static PARAMS: abi::Params = {
    unsafe extern "C" fn count(_: *const abi::Plugin) -> u32 {
        2
    }
    unsafe extern "C" fn info(_: *const abi::Plugin, i: u32, to: *mut abi::ParamInfo) -> bool {
        let (id, name, more, min, max) = [(GAIN, "Gain", 0, -12.0, 12.0), (BYPASS, "Bypass", abi::PARAM_IS_STEPPED | abi::PARAM_IS_BYPASS, 0.0, 1.0)][i as usize];
        let flags = abi::PARAM_IS_AUTOMATABLE | more;
        // SAFETY: as written above
        unsafe {
            to.write(abi::ParamInfo { id, flags, cookie: null_mut(), name: [0; abi::NAME], module: [0; abi::PATH], min, max, default: 0.0 });
            write_text(name, (&raw mut (*to).name).cast(), abi::NAME);
        }
        true
    }
    unsafe extern "C" fn value(plugin: *const abi::Plugin, param: u32, to: *mut f64) -> bool {
        // SAFETY: as written above
        unsafe { to.write(if param == GAIN { this(plugin).gain } else { this(plugin).bypass }) };
        true
    }
    unsafe extern "C" fn to_text(_: *const abi::Plugin, param: u32, value: f64, to: *mut c_char, capacity: u32) -> bool {
        // SAFETY: as written above
        unsafe { write_text(&text_of(param, value), to, capacity as usize) };
        true
    }
    unsafe extern "C" fn from_text(_: *const abi::Plugin, _: u32, text: *const c_char, to: *mut f64) -> bool {
        // SAFETY: as written above
        unsafe { CStr::from_ptr(text).to_str().ok().and_then(value_of).inspect(|value| to.write(*value)).is_some() }
    }
    unsafe extern "C" fn flush(plugin: *const abi::Plugin, events: *const abi::InputEvents, _: *const abi::OutputEvents) {
        // SAFETY: as written above
        unsafe { values(events).for_each(|e| this(plugin).turn(e.param, e.value)) };
    }
    abi::Params { count, info, value, to_text, from_text, flush }
};

static STATE: abi::State = {
    unsafe extern "C" fn save(plugin: *const abi::Plugin, stream: *const abi::OutStream) -> bool {
        // SAFETY: as written above
        unsafe {
            let it = this(plugin);
            let data = saved(if has("raw_lost_value") { 0.0 } else { it.gain }, it.bypass); // P02: forgets to save Gain
            let (write, mut left) = ((*stream).write.unwrap(), &data[..]);
            while !left.is_empty() {
                let n = write(stream, left.as_ptr().cast(), left.len() as u64);
                if n <= 0 {
                    return false;
                }
                left = &left[n as usize..];
            }
        }
        true
    }
    unsafe extern "C" fn load(plugin: *const abi::Plugin, stream: *const abi::InStream) -> bool {
        // SAFETY: as written above
        unsafe {
            let (read, mut data, mut have) = ((*stream).read.unwrap(), [0_u8; 24], 0);
            while have < data.len() {
                let left = &mut data[have..];
                let n = read(stream, left.as_mut_ptr().cast(), left.len() as u64);
                if n <= 0 {
                    break;
                }
                have += n as usize;
            }
            let [gain, bypass] = [0, 8].map(|at| f64::from_le_bytes(std::array::from_fn(|i| data[at + i])));
            if (have < data.len() || data != saved(gain, bypass)) && !has("raw_unchecked_state") {
                return false; // P03: (in this sample) loads even if the saved data is broken
            }
            let it = this(plugin);
            (it.gain, it.bypass) = (gain, bypass);
            let told = (*it.host).get_extension.map(|get| get(it.host, abi::PARAMS.as_ptr()).cast::<abi::HostParams>());
            if let Some(rescan) = told.and_then(|params| params.as_ref()).and_then(|params| params.rescan) {
                rescan(it.host, abi::RESCAN_VALUES);
            }
        }
        true
    }
    abi::State { save, load }
};

unsafe extern "C" fn latency(_: *const abi::Plugin) -> u32 {
    LATENCY as u32
}
unsafe extern "C" fn tail(_: *const abi::Plugin) -> u32 {
    LATENCY as u32 + TAIL
}
unsafe extern "C" fn extension(_: *const abi::Plugin, id: *const c_char) -> *const c_void {
    static DELAYED: abi::Samples = abi::Samples { get: latency };
    static LONGER: abi::Samples = abi::Samples { get: tail };
    // SAFETY: as written above
    match unsafe { CStr::from_ptr(id) } {
        id if id == abi::AUDIO_PORTS => from_ref(&PORTS).cast(),
        id if id == abi::PARAMS => from_ref(&PARAMS).cast(),
        id if id == abi::LATENCY => from_ref(&DELAYED).cast(),
        id if id == abi::TAIL => from_ref(&LONGER).cast(),
        id if id == abi::STATE => from_ref(&STATE).cast(),
        _ => null(),
    }
}

/// The pointers inside point only to text that exists forever
struct Fixed<T>(T);
// SAFETY: only read, never changed
unsafe impl<T> Sync for Fixed<T> {}

static ABOUT: Fixed<abi::Descriptor> = {
    static FEATURES: Fixed<[*const c_char; 3]> = Fixed([c"audio-effect".as_ptr(), c"stereo".as_ptr(), null()]);
    Fixed(abi::Descriptor {
        version: abi::VERSION,
        id: c"com.example.temper-raw".as_ptr(),
        name: c"Temper Raw".as_ptr(),
        vendor: c"Example Audio".as_ptr(),
        url: c"".as_ptr(),
        manual_url: c"".as_ptr(),
        support_url: c"".as_ptr(),
        plugin_version: c"0.1.0".as_ptr(),
        description: c"".as_ptr(),
        features: FEATURES.0.as_ptr(),
    })
};

static FACTORY: abi::PluginFactory = {
    unsafe extern "C" fn count(_: *const abi::PluginFactory) -> u32 {
        1
    }
    unsafe extern "C" fn descriptor(_: *const abi::PluginFactory, _: u32) -> *const abi::Descriptor {
        &ABOUT.0
    }
    unsafe extern "C" fn create(_: *const abi::PluginFactory, host: *const abi::Host, id: *const c_char) -> *const abi::Plugin {
        unsafe extern "C" fn yes(_: *const abi::Plugin) -> bool {
            true
        }
        unsafe extern "C" fn nothing(_: *const abi::Plugin) {}
        unsafe extern "C" fn destroy(plugin: *const abi::Plugin) {
            // SAFETY: as written above. create() made it from a Box
            drop(unsafe { Box::from_raw((*plugin).data.cast::<Raw>()) });
        }
        unsafe extern "C" fn activate(plugin: *const abi::Plugin, _: f64, _: u32, most: u32) -> bool {
            // SAFETY: as written above
            let it = unsafe { this(plugin) };
            it.most = most;
            it.reset();
            true
        }
        unsafe extern "C" fn reset(plugin: *const abi::Plugin) {
            // SAFETY: as written above
            unsafe { this(plugin) }.reset();
        }
        unsafe extern "C" fn process(plugin: *const abi::Plugin, process: *const abi::Process) -> i32 {
            // SAFETY: as written above
            unsafe { this(plugin).process(&*process) };
            abi::PROCESS_CONTINUE
        }
        // SAFETY: as written above
        if unsafe { CStr::from_ptr(id) != CStr::from_ptr(ABOUT.0.id) } {
            return null();
        }
        let plugin = abi::Plugin {
            desc: &ABOUT.0,
            data: null_mut(),
            init: yes,
            destroy,
            activate,
            deactivate: nothing,
            start_processing: yes,
            stop_processing: nothing,
            reset,
            process,
            get_extension: extension,
            on_main_thread: nothing,
        };
        let raw = Box::into_raw(Box::new(Raw { plugin, host, gain: 0.0, bypass: 0.0, line: [[0.0; LATENCY]; 2], low: [0.0; 2], at: 0, most: 0 }));
        // SAFETY: it was just made
        unsafe {
            (*raw).plugin.data = raw.cast();
            &raw const (*raw).plugin
        }
    }
    abi::PluginFactory { count, descriptor, create }
};

#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static clap_entry: abi::Entry = {
    unsafe extern "C" fn init(_: *const c_char) -> bool {
        true
    }
    unsafe extern "C" fn deinit() {}
    unsafe extern "C" fn get_factory(id: *const c_char) -> *const c_void {
        // SAFETY: as written above
        if unsafe { CStr::from_ptr(id) } == abi::PLUGIN_FACTORY { from_ref(&FACTORY).cast() } else { null() }
    }
    abi::Entry { version: abi::VERSION, init, deinit, get_factory }
};
