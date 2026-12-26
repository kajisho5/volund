//! Sound and MIDI on Linux, through ALSA. PipeWire, PulseAudio and JACK are reached through it too, as "default" and by their names.
//! The library is looked up when the program starts, so nothing of it is needed to build one

use super::line::{End, Line};
use super::player::{Both, Player, heard, spoken};
use super::{Device, Facts, Wanted};
use crate::runtime::borrowed::borrowed;
use crate::runtime::keys::Message;
use crate::runtime::thread;
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

type Handle = *mut c_void;

borrowed! {
    Alsa:
    fn snd_strerror(c_int) -> *const c_char;
    fn snd_lib_error_set_handler(*const c_void) -> c_int;
    fn snd_device_name_hint(c_int, *const c_char, *mut *mut *mut c_void) -> c_int;
    fn snd_device_name_get_hint(*const c_void, *const c_char) -> *mut c_char;
    fn snd_device_name_free_hint(*mut *mut c_void) -> c_int;

    fn snd_pcm_open(*mut Handle, *const c_char, c_int, c_int) -> c_int;
    fn snd_pcm_close(Handle) -> c_int;
    fn snd_pcm_hw_params_malloc(*mut Handle) -> c_int;
    fn snd_pcm_hw_params_free(Handle);
    fn snd_pcm_hw_params_any(Handle, Handle) -> c_int;
    fn snd_pcm_hw_params_set_access(Handle, Handle, c_int) -> c_int;
    fn snd_pcm_hw_params_set_format(Handle, Handle, c_int) -> c_int;
    fn snd_pcm_hw_params_set_channels_near(Handle, Handle, *mut c_uint) -> c_int;
    fn snd_pcm_hw_params_set_rate_near(Handle, Handle, *mut c_uint, *mut c_int) -> c_int;
    fn snd_pcm_hw_params_set_period_size_near(Handle, Handle, *mut c_ulong, *mut c_int) -> c_int;
    fn snd_pcm_hw_params_set_buffer_size_near(Handle, Handle, *mut c_ulong) -> c_int;
    fn snd_pcm_hw_params(Handle, Handle) -> c_int;
    fn snd_pcm_sw_params_malloc(*mut Handle) -> c_int;
    fn snd_pcm_sw_params_free(Handle);
    fn snd_pcm_sw_params_current(Handle, Handle) -> c_int;
    fn snd_pcm_sw_params_set_start_threshold(Handle, Handle, c_ulong) -> c_int;
    fn snd_pcm_sw_params_set_avail_min(Handle, Handle, c_ulong) -> c_int;
    fn snd_pcm_sw_params(Handle, Handle) -> c_int;
    fn snd_pcm_link(Handle, Handle) -> c_int;
    fn snd_pcm_prepare(Handle) -> c_int;
    fn snd_pcm_start(Handle) -> c_int;
    fn snd_pcm_drop(Handle) -> c_int;
    fn snd_pcm_wait(Handle, c_int) -> c_int;
    fn snd_pcm_readi(Handle, *mut c_void, c_ulong) -> c_long;
    fn snd_pcm_writei(Handle, *const c_void, c_ulong) -> c_long;

    fn snd_seq_open(*mut Handle, *const c_char, c_int, c_int) -> c_int;
    fn snd_seq_close(Handle) -> c_int;
    fn snd_seq_set_client_name(Handle, *const c_char) -> c_int;
    fn snd_seq_client_id(Handle) -> c_int;
    fn snd_seq_create_simple_port(Handle, *const c_char, c_uint, c_uint) -> c_int;
    fn snd_seq_connect_from(Handle, c_int, c_int, c_int) -> c_int;
    fn snd_seq_client_info_malloc(*mut Handle) -> c_int;
    fn snd_seq_client_info_free(Handle);
    fn snd_seq_client_info_set_client(Handle, c_int);
    fn snd_seq_client_info_get_client(Handle) -> c_int;
    fn snd_seq_client_info_get_name(Handle) -> *const c_char;
    fn snd_seq_query_next_client(Handle, Handle) -> c_int;
    fn snd_seq_port_info_malloc(*mut Handle) -> c_int;
    fn snd_seq_port_info_free(Handle);
    fn snd_seq_port_info_set_client(Handle, c_int);
    fn snd_seq_port_info_set_port(Handle, c_int);
    fn snd_seq_port_info_get_port(Handle) -> c_int;
    fn snd_seq_port_info_get_name(Handle) -> *const c_char;
    fn snd_seq_port_info_get_capability(Handle) -> c_uint;
    fn snd_seq_query_next_port(Handle, Handle) -> c_int;
    fn snd_seq_poll_descriptors(Handle, *mut Poll, c_uint, i16) -> c_int;
    fn snd_seq_event_input(Handle, *mut *const u8) -> c_int;
    fn snd_midi_event_new(usize, *mut Handle) -> c_int;
    fn snd_midi_event_free(Handle);
    fn snd_midi_event_no_status(Handle, c_int);
    fn snd_midi_event_decode(Handle, *mut u8, c_long, *const u8) -> c_long;
}
// SAFETY: it holds only the places of functions that never go away
unsafe impl Send for Alsa {}
// SAFETY: the same
unsafe impl Sync for Alsa {}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Poll {
    file: c_int,
    wanted: i16,
    found: i16,
}

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    fn free(at: *mut c_void);
    fn poll(list: *mut Poll, count: c_ulong, wait_ms: c_int) -> c_int;
    fn pthread_setschedparam(thread: usize, policy: c_int, priority: *const c_int) -> c_int;
}

impl Alsa {
    fn here() -> Result<&'static Alsa, String> {
        static HERE: OnceLock<Option<Alsa>> = OnceLock::new();
        extern "C" fn quiet() {}
        let here = HERE.get_or_init(|| {
            // SAFETY: both are given text that ends in 0. The library stays until the program ends.
            // What it would write to standard error comes with arguments that quiet() does not look at. The errors are told by the answers too
            unsafe {
                let library = dlopen(c"libasound.so.2".as_ptr(), 2);
                let alsa = (!library.is_null()).then(|| Alsa::new(|name| dlsym(library, name.as_ptr()))).flatten()?;
                (alsa.snd_lib_error_set_handler)(quiet as extern "C" fn() as *const c_void);
                Some(alsa)
            }
        });
        here.as_ref().ok_or_else(|| "ALSA (libasound.so.2) is not installed".to_string())
    }
    fn check(&self, answer: c_int, what: &str) -> Result<c_int, String> {
        if answer >= 0 {
            return Ok(answer);
        }
        // SAFETY: it returns text that never goes away
        let why = unsafe { CStr::from_ptr((self.snd_strerror)(answer)) };
        Err(format!("{what}: {}", why.to_string_lossy()))
    }
}

// ---- Which devices there are ----

/// Those that only convert, and one that swallows everything
const NOT_DEVICES: [&str; 9] = ["null", "lavrate", "samplerate", "speexrate", "speex", "upmix", "vdownmix", "oss", "usbstream"];

/// The first is what the user has set as the usual one
pub(super) fn devices() -> Result<Vec<Device>, String> {
    let alsa = Alsa::here()?;
    let mut all = Vec::new();
    let mut hints = null_mut();
    // SAFETY: the list ends in null. Each text is taken once, and the list is given back at the end
    unsafe {
        alsa.check((alsa.snd_device_name_hint)(-1, c"pcm".as_ptr(), &raw mut hints), "the list of devices")?;
        let text = |hint, what: &CStr| {
            let at = (alsa.snd_device_name_get_hint)(hint, what.as_ptr());
            (!at.is_null()).then(|| {
                let text = CStr::from_ptr(at).to_string_lossy().into_owned();
                free(at.cast());
                text
            })
        };
        let mut next = hints;
        while !(*next).is_null() {
            let (id, about, way) = (text(*next, c"NAME"), text(*next, c"DESC"), text(*next, c"IOID"));
            next = next.add(1);
            all.extend(id.and_then(|id| device(id, about.as_deref(), way.as_deref())));
        }
        (alsa.snd_device_name_free_hint)(hints);
    }
    all.sort_by_key(|device| device.id != "default"); // the others stay in their order
    Ok(all)
}
/// From what ALSA says about it. None if it is not for a person to choose
fn device(id: String, about: Option<&str>, way: Option<&str>) -> Option<Device> {
    let is_one = if id.contains(':') { id.starts_with("plughw:") } else { !NOT_DEVICES.contains(&id.as_str()) };
    let name = about.and_then(|about| about.lines().next()).filter(|name| !name.is_empty()).unwrap_or(&id).to_string();
    is_one.then(|| Device { ins: way != Some("Output"), outs: way != Some("Input"), id, name })
}

// ---- Sound ----

/// How a sample is written. The best first
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Form {
    Float,
    Whole32,
    Whole16,
}
impl Form {
    const ALL: [(Form, c_int); 3] = [(Form::Float, 14), (Form::Whole32, 10), (Form::Whole16, 2)];
    pub(crate) const fn size(self) -> usize {
        if matches!(self, Form::Whole16) { 2 } else { 4 }
    }
    #[inline]
    pub(crate) fn read(self, from: &[u8]) -> f32 {
        match (self, from) {
            (Form::Float, &[a, b, c, d]) => f32::from_le_bytes([a, b, c, d]),
            (Form::Whole32, &[a, b, c, d]) => i32::from_le_bytes([a, b, c, d]) as f32 / 2_147_483_648.0,
            (Form::Whole16, &[a, b]) => f32::from(i16::from_le_bytes([a, b])) / 32768.0,
            _ => 0.0,
        }
    }
    /// What is too loud stays at the largest number
    #[inline]
    pub(crate) fn write(self, x: f32, to: &mut [u8]) {
        match self {
            Form::Float => to.copy_from_slice(&x.to_le_bytes()),
            Form::Whole32 => to.copy_from_slice(&((f64::from(x) * 2_147_483_648.0).round_ties_even() as i32).to_le_bytes()),
            Form::Whole16 => to.copy_from_slice(&((x * 32768.0).round_ties_even() as i16).to_le_bytes()),
        }
    }
}

/// One direction of an open device
struct Pcm {
    alsa: &'static Alsa,
    at: Handle,
    form: Form,
    channels: usize,
    rate: u32,
    frames: usize, // how many come or go at a time
    room: usize,   // how many the device holds
    bytes: Vec<u8>,
}
// SAFETY: one thread at a time uses it
unsafe impl Send for Pcm {}

const PLAY: c_int = 0;
const RECORD: c_int = 1;
const AGAIN: c_long = -11; // nothing to read, or no room to write, right now

impl Pcm {
    fn open(alsa: &'static Alsa, id: &str, way: c_int, rate: u32, frames: usize) -> Result<Pcm, String> {
        let name = CString::new(id).map_err(|_| format!("{id}: not a name of a device"))?;
        let mut pcm = Pcm { alsa, at: null_mut(), form: Form::Float, channels: 2, rate, frames, room: 0, bytes: Vec::new() };
        // SAFETY: name ends in 0. What is opened is closed when pcm goes away
        alsa.check(unsafe { (alsa.snd_pcm_open)(&raw mut pcm.at, name.as_ptr(), way, 1) }, id)?;
        let (mut hard, mut soft) = (null_mut(), null_mut());
        // SAFETY: both are made here and given back here
        unsafe {
            let made = (alsa.snd_pcm_hw_params_malloc)(&raw mut hard) >= 0 && (alsa.snd_pcm_sw_params_malloc)(&raw mut soft) >= 0;
            let done = if made { pcm.set_up(hard, soft, id) } else { Err("not enough memory".to_string()) };
            (!hard.is_null()).then(|| (alsa.snd_pcm_hw_params_free)(hard));
            (!soft.is_null()).then(|| (alsa.snd_pcm_sw_params_free)(soft));
            done?;
        }
        pcm.bytes = vec![0; pcm.room * pcm.channels * pcm.form.size()];
        Ok(pcm)
    }
    /// # Safety
    /// `hard` and `soft` were made by ALSA
    unsafe fn set_up(&mut self, hard: Handle, soft: Handle, id: &str) -> Result<(), String> {
        const INTERLEAVED: c_int = 3;
        let alsa = self.alsa;
        let ok = |answer| alsa.check(answer, id);
        // SAFETY: as the caller promised
        unsafe {
            ok((alsa.snd_pcm_hw_params_any)(self.at, hard))?;
            ok((alsa.snd_pcm_hw_params_set_access)(self.at, hard, INTERLEAVED))?;
            let form = Form::ALL.into_iter().find(|form| (alsa.snd_pcm_hw_params_set_format)(self.at, hard, form.1) >= 0);
            self.form = form.ok_or_else(|| format!("{id}: samples in a form that is not known here"))?.0;
            let (mut channels, mut rate, mut near) = (self.channels as c_uint, self.rate, 0);
            ok((alsa.snd_pcm_hw_params_set_channels_near)(self.at, hard, &raw mut channels))?;
            ok((alsa.snd_pcm_hw_params_set_rate_near)(self.at, hard, &raw mut rate, &raw mut near))?;
            let mut frames = self.frames as c_ulong;
            ok((alsa.snd_pcm_hw_params_set_period_size_near)(self.at, hard, &raw mut frames, &raw mut near))?;
            let mut room = 2 * frames;
            ok((alsa.snd_pcm_hw_params_set_buffer_size_near)(self.at, hard, &raw mut room))?;
            ok((alsa.snd_pcm_hw_params)(self.at, hard))?;
            (self.channels, self.rate, self.room) = (channels as usize, rate, room as usize);
            self.frames = (frames as usize).min(self.room / 2).max(1);

            ok((alsa.snd_pcm_sw_params_current)(self.at, soft))?;
            ok((alsa.snd_pcm_sw_params_set_start_threshold)(self.at, soft, c_ulong::MAX / 2))?; // starts when told to
            ok((alsa.snd_pcm_sw_params_set_avail_min)(self.at, soft, self.frames as c_ulong))?;
            ok((alsa.snd_pcm_sw_params)(self.at, soft))?;
        }
        Ok(())
    }
    fn width(&self) -> usize {
        self.channels * self.form.size()
    }
    fn both(&self, i: usize) -> [f32; 2] {
        let size = self.form.size();
        let one = |c: usize| {
            let at = i * self.width() + c.min(self.channels - 1) * size;
            self.form.read(&self.bytes[at..at + size])
        };
        heard(&[one(0), one(1)])
    }
    /// Reads up to this many. How many there were
    fn read(&mut self, frames: usize) -> c_long {
        // SAFETY: bytes has room for `room` of them
        unsafe { (self.alsa.snd_pcm_readi)(self.at, self.bytes.as_mut_ptr().cast(), frames.min(self.room) as c_ulong) }
    }
    /// Writes the first ones of `bytes`, waiting for room. The first error
    fn write(&mut self, frames: usize) -> Result<(), c_long> {
        let mut done = 0;
        while done < frames {
            // SAFETY: bytes holds that many from there on
            let count = unsafe { (self.alsa.snd_pcm_writei)(self.at, self.bytes.as_ptr().add(done * self.width()).cast(), (frames - done) as c_ulong) };
            match count {
                AGAIN => self.wait()?,
                count if count < 0 => return Err(count),
                count => done += count as usize,
            }
        }
        Ok(())
    }
    /// Until as much can be read or written as was asked for. A device that does nothing for a second is as good as gone
    fn wait(&self) -> Result<(), c_long> {
        // SAFETY: it is open
        match unsafe { (self.alsa.snd_pcm_wait)(self.at, 1000) } {
            0 => Err(STUCK),
            answer if answer < 0 => Err(answer.into()),
            _ => Ok(()),
        }
    }
}
const STUCK: c_long = -110;

impl Drop for Pcm {
    fn drop(&mut self) {
        if !self.at.is_null() {
            // SAFETY: it was opened by open(), and nobody uses it any more
            unsafe {
                (self.alsa.snd_pcm_drop)(self.at);
                (self.alsa.snd_pcm_close)(self.at);
            }
        }
    }
}

/// Where the sound comes in
enum Source {
    Nothing,
    /// The same device as for the output: both have the same clock and go in step
    Same(Pcm),
    Other(Pcm, Line, End, Vec<Both>),
}

/// The sound of an open device. It ends when this goes away
pub(super) struct Sounding {
    stop: Arc<AtomicBool>,
    gone: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Sounding {
    /// The device was pulled out, or it does not go on
    pub(super) fn is_gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }
}
impl Drop for Sounding {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

pub(super) fn open(wanted: &Wanted, player: &Arc<Player>) -> Result<(Sounding, Facts), String> {
    let alsa = Alsa::here()?;
    let name = |id: &Option<String>| id.clone().unwrap_or("default".to_string());
    let rate = wanted.rate.unwrap_or(48000);
    let frames = wanted.frames.unwrap_or(256) as usize;
    let output = name(&wanted.output);
    let out = Pcm::open(alsa, &output, PLAY, rate, frames)?;
    let source = match &wanted.input {
        None => Source::Nothing,
        Some(id) => {
            let input = Pcm::open(alsa, id, RECORD, out.rate, out.frames)?;
            if input.rate != out.rate {
                return Err(format!("{id} runs at {} Hz, and {output} at {} Hz: choose another rate", input.rate, out.rate));
            }
            if *id == output && input.frames == out.frames {
                Source::Same(input)
            } else {
                let line = Line::new();
                let end = End::new(&line, input.frames.max(out.frames), out.rate.into());
                let block = vec![[0.0; 2]; out.frames];
                Source::Other(input, line, end, block)
            }
        }
    };
    if !player.start(out.rate.into()) {
        return Err(player.it().report().unwrap_or("the product does not start at this rate".to_string()));
    }
    let facts = Facts { output, input: wanted.input.clone(), rate: out.rate, frames: out.frames, late: out.room };
    let (stop, gone) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let shared = (player.clone(), stop.clone(), gone.clone());
    let run = move || {
        let (player, stop, gone) = shared;
        // SAFETY: the number it points to is there during the call. If it is not allowed, the thread goes on as an ordinary one
        unsafe { pthread_setschedparam(thread::id(), 1, &raw const FIRST) };
        gone.store(!(Loop { out, source, player, linked: false }).run(&stop), Ordering::Relaxed);
    };
    static FIRST: c_int = 70;
    let thread = Builder::new().name("volund sound".into()).spawn(run).map_err(|why| why.to_string())?;
    Ok((Sounding { stop, gone, thread: Some(thread) }, facts))
}

struct Loop {
    out: Pcm,
    source: Source,
    player: Arc<Player>,
    linked: bool, // the input starts and stops together with the output
}

impl Loop {
    /// Until it is told to stop. false if the device does not go on
    fn run(&mut self, stop: &AtomicBool) -> bool {
        let mut failures = 0;
        let mut begun = false;
        while !stop.load(Ordering::Relaxed) {
            let done = if begun { self.turn() } else { self.begin() };
            match done {
                Ok(()) => (begun, failures) = (true, if begun { 0 } else { failures }),
                Err(_) if failures > 5 => return false,
                Err(_) => {
                    // The computer was too slow (an xrun), or it was asleep. Starts over
                    (begun, failures) = (false, failures + 1);
                    if failures > 1 {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        }
        true
    }

    /// Fills the output with silence and starts both
    fn begin(&mut self) -> Result<(), c_long> {
        let (alsa, at) = (self.out.alsa, self.out.at);
        let ok = |answer: c_int| if answer < 0 { Err(c_long::from(answer)) } else { Ok(()) };
        // SAFETY: both are open, and only this thread uses them
        unsafe {
            (alsa.snd_pcm_drop)(at);
            ok((alsa.snd_pcm_prepare)(at))?;
            if let Source::Same(input) | Source::Other(input, ..) = &self.source {
                (alsa.snd_pcm_drop)(input.at);
                self.linked |= matches!(self.source, Source::Same(_)) && (alsa.snd_pcm_link)(input.at, at) >= 0;
                ok((alsa.snd_pcm_prepare)(input.at))?;
            }
            self.out.bytes.fill(0);
            self.out.write(self.out.frames * (self.out.room / self.out.frames))?;
            ok((alsa.snd_pcm_start)(at))?;
            if let Source::Same(input) | Source::Other(input, ..) = &self.source
                && !self.linked
            {
                ok((alsa.snd_pcm_start)(input.at))?;
            }
        }
        Ok(())
    }

    /// One block
    fn turn(&mut self) -> Result<(), c_long> {
        let Loop { out, source, player, .. } = self;
        let frames = out.frames;
        let mut bytes = std::mem::take(&mut out.bytes);
        let (form, channels, width) = (out.form, out.channels, out.width());
        let mut write = |i: usize, both| {
            let mut one = [0.0; 32];
            let one = &mut one[..channels.min(32)];
            spoken(both, one);
            bytes[i * width..][..width].chunks_exact_mut(form.size()).zip(one).for_each(|(to, x)| form.write(*x, to));
        };
        let ready = match source {
            Source::Nothing => out.wait().map(|()| player.play(frames, |_| [0.0; 2], &mut write)),
            Source::Same(input) => input.wait().and_then(|()| {
                let mut got = 0;
                while got < frames {
                    match input.read(frames - got) {
                        AGAIN => input.wait()?,
                        count if count < 0 => return Err(count),
                        count => {
                            // it nearly always comes whole
                            if got == 0 && count as usize == frames {
                                player.play(frames, |i| input.both(i), &mut write);
                            } else {
                                player.play(count as usize, |i| input.both(i), |i, both| write(got + i, both));
                            }
                            got += count as usize;
                        }
                    }
                }
                Ok(())
            }),
            Source::Other(input, line, end, block) => out.wait().and_then(|()| {
                // all that has come in the meantime, and never more than the device can hold: some, like the null device of ALSA, always have more
                let mut got = 0;
                while got < input.room {
                    match input.read(input.room - got) {
                        AGAIN | 0 => break,
                        count if count < 0 => return Err(count),
                        count => {
                            line.put(count as usize, |i| input.both(i));
                            got += count as usize;
                        }
                    }
                }
                end.take(line, frames, |i, both| block[i] = both);
                player.play(frames, |i| block[i], &mut write);
                Ok(())
            }),
        };
        out.bytes = bytes;
        ready?;
        out.write(frames)
    }
}

// ---- MIDI ----

const READS: c_uint = 1 | 1 << 5; // it can be read, and others may ask for it
const HIDDEN: c_uint = 1 << 7;
const SYSTEM: c_int = 0;
const THROUGH: c_int = 14; // gives back what others send to it
const NEWS: c_int = 1; // the port of the system that tells what comes and goes
const MOVES: [u8; 3] = [61, 63, 64]; // a program or a device is gone, a new port, a port is gone

/// A connection to the sequencer, through which all MIDI devices and programs are reached
struct Sequencer {
    alsa: &'static Alsa,
    at: Handle,
    port: c_int,
}
// SAFETY: one thread at a time uses it
unsafe impl Send for Sequencer {}

impl Sequencer {
    fn open() -> Result<Self, String> {
        const INPUT: c_int = 2;
        let alsa = Alsa::here()?;
        let mut it = Sequencer { alsa, at: null_mut(), port: 0 };
        // SAFETY: the texts end in 0. What is opened is closed when it goes away
        unsafe { alsa.check((alsa.snd_seq_open)(&raw mut it.at, c"default".as_ptr(), INPUT, 1), "MIDI")? };
        Ok(it)
    }
    /// The number of the program and of the port, and the name, of all that can be listened to
    fn sources(&self) -> Vec<(c_int, c_int, String)> {
        let (alsa, mut all) = (self.alsa, Vec::new());
        let (mut client, mut port) = (null_mut(), null_mut());
        // SAFETY: both are made here and given back here. The names are copied before the next question
        unsafe {
            let me = (alsa.snd_seq_client_id)(self.at);
            let text = |at: *const c_char| if at.is_null() { String::new() } else { CStr::from_ptr(at).to_string_lossy().into_owned() };
            if (alsa.snd_seq_client_info_malloc)(&raw mut client) >= 0 && (alsa.snd_seq_port_info_malloc)(&raw mut port) >= 0 {
                (alsa.snd_seq_client_info_set_client)(client, -1);
                while (alsa.snd_seq_query_next_client)(self.at, client) >= 0 {
                    let who = (alsa.snd_seq_client_info_get_client)(client);
                    if [me, SYSTEM, THROUGH].contains(&who) {
                        continue;
                    }
                    let device = text((alsa.snd_seq_client_info_get_name)(client));
                    (alsa.snd_seq_port_info_set_client)(port, who);
                    (alsa.snd_seq_port_info_set_port)(port, -1);
                    while (alsa.snd_seq_query_next_port)(self.at, port) >= 0 {
                        if (alsa.snd_seq_port_info_get_capability)(port) & (READS | HIDDEN) == READS {
                            all.push((who, (alsa.snd_seq_port_info_get_port)(port), full_name(&device, &text((alsa.snd_seq_port_info_get_name)(port)))));
                        }
                    }
                }
            }
            (!client.is_null()).then(|| (alsa.snd_seq_client_info_free)(client));
            (!port.is_null()).then(|| (alsa.snd_seq_port_info_free)(port));
        }
        all
    }
    /// Listens to all that are wanted and there. `open` holds those it listens to already
    fn connect(&self, wanted: Option<&str>, open: &mut Vec<(c_int, c_int)>, player: &Player) {
        let all = self.sources();
        player.unplug(open, |one| all.iter().any(|(client, port, _)| (*client, *port) == *one));
        for (client, port, _) in all.iter().filter(|source| wanted.is_none_or(|name| name == source.2)) {
            // SAFETY: it is open
            if !open.contains(&(*client, *port)) && unsafe { (self.alsa.snd_seq_connect_from)(self.at, self.port, *client, *port) } >= 0 {
                open.push((*client, *port));
            }
        }
    }
}
impl Drop for Sequencer {
    fn drop(&mut self) {
        if !self.at.is_null() {
            // SAFETY: it was opened by open(), and nobody uses it any more
            unsafe { (self.alsa.snd_seq_close)(self.at) };
        }
    }
}

/// Many ports have the name of their device in front already
fn full_name(device: &str, port: &str) -> String {
    if port.starts_with(device) { port.to_string() } else { format!("{device} {port}") }
}

pub(super) fn keyboards() -> Result<Vec<String>, String> {
    Ok(Sequencer::open()?.sources().into_iter().map(|source| source.2).collect())
}

/// Listens to MIDI. It ends when this goes away
pub(super) struct Listening {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Drop for Listening {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

/// To the one with this name, or to all of them. Those that are plugged in later join by themselves
pub(super) fn listen(wanted: Option<&str>, player: &Arc<Player>) -> Result<Listening, String> {
    const TAKES: c_uint = 1 << 1 | 1 << 6; // others can write to it, and may ask to
    const PROGRAM: c_uint = 1 << 1 | 1 << 20;
    let mut it = Sequencer::open()?;
    let alsa = it.alsa;
    let name = CString::from(player.it().info().name);
    // SAFETY: the texts end in 0
    unsafe {
        (alsa.snd_seq_set_client_name)(it.at, name.as_ptr());
        it.port = alsa.check((alsa.snd_seq_create_simple_port)(it.at, c"MIDI in".as_ptr(), TAKES, PROGRAM), "MIDI")?;
        (alsa.snd_seq_connect_from)(it.at, it.port, SYSTEM, NEWS);
    }
    let decoder = Decoder::new(alsa)?;
    let mut open = Vec::new();
    it.connect(wanted, &mut open, player);
    let stop = Arc::new(AtomicBool::new(false));
    let (player, wanted, seen) = (player.clone(), wanted.map(str::to_string), stop.clone());
    let run = move || {
        let mut file = Poll::default();
        while !seen.load(Ordering::Relaxed) {
            // SAFETY: there is one place in the list. What arrived stays readable until the next one is asked for
            unsafe {
                (alsa.snd_seq_poll_descriptors)(it.at, &raw mut file, 1, 1);
                poll(&raw mut file, 1, 200);
                let mut event = null();
                while (alsa.snd_seq_event_input)(it.at, &raw mut event) >= 0 && !event.is_null() {
                    if MOVES.contains(&event.read()) {
                        it.connect(wanted.as_deref(), &mut open, &player);
                    } else if let Some(message) = decoder.read(event) {
                        player.strike(message);
                    }
                }
            }
        }
    };
    let thread = Builder::new().name("volund midi".into()).spawn(run).map_err(|why| why.to_string())?;
    Ok(Listening { stop, thread: Some(thread) })
}

/// Turns what the sequencer gives back into the bytes of MIDI
struct Decoder {
    alsa: &'static Alsa,
    at: Handle,
}
// SAFETY: one thread at a time uses it
unsafe impl Send for Decoder {}

impl Decoder {
    fn new(alsa: &'static Alsa) -> Result<Self, String> {
        let mut at = null_mut();
        // SAFETY: it is given back when this goes away
        unsafe {
            alsa.check((alsa.snd_midi_event_new)(16, &raw mut at), "MIDI")?;
            (alsa.snd_midi_event_no_status)(at, 1); // every message has its first byte
        }
        Ok(Decoder { alsa, at })
    }
    /// None if it is something that is not used
    ///
    /// # Safety
    /// `event` is one that the sequencer gave
    unsafe fn read(&self, event: *const u8) -> Option<Message> {
        let mut bytes = [0; 3];
        // SAFETY: as the caller promised. There is room for 3 bytes, and a longer message is an error
        let count = unsafe { (self.alsa.snd_midi_event_decode)(self.at, bytes.as_mut_ptr(), 3, event) };
        (count > 0).then(|| Message::from_midi(bytes)).flatten()
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: it was made in new()
        unsafe { (self.alsa.snd_midi_event_free)(self.at) };
    }
}
