//! Sound and MIDI on macOS, through CoreAudio and CoreMIDI.
//! Both are looked up when the program starts, so nothing of them is needed to build one

use super::line::{End, Line};
use super::player::{Both, Player, heard, messages, spoken};
use super::{Device, Facts, Wanted};
use crate::formats::au::abi::{Buffer, Buffers};
use crate::formats::au::mac::{Mac, Ref};
use crate::runtime::borrowed::borrowed;
use crate::runtime::instance::shielded;
use std::ffi::{c_char, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{Builder, JoinHandle, sleep};
use std::time::{Duration, Instant};

/// Called by a device for each block: what came in, and the place for what goes out
type Turn = unsafe extern "C" fn(u32, *const c_void, *const Buffers, *const c_void, *mut Buffers, *const c_void, *mut c_void) -> i32;
/// Called for what a MIDI device sent
type Heard = unsafe extern "C" fn(*const u8, *mut c_void, *mut c_void);

borrowed! {
    Audio:
    fn AudioObjectGetPropertyDataSize(u32, *const Which, u32, *const c_void, *mut u32) -> i32;
    fn AudioObjectGetPropertyData(u32, *const Which, u32, *const c_void, *mut u32, *mut c_void) -> i32;
    fn AudioObjectSetPropertyData(u32, *const Which, u32, *const c_void, u32, *const c_void) -> i32;
    fn AudioDeviceCreateIOProcID(u32, Turn, *mut c_void, *mut *mut c_void) -> i32;
    fn AudioDeviceDestroyIOProcID(u32, *mut c_void) -> i32;
    fn AudioDeviceStart(u32, *mut c_void) -> i32;
    fn AudioDeviceStop(u32, *mut c_void) -> i32;
}
borrowed! {
    Midi:
    fn MIDIClientCreate(Ref, *const c_void, *const c_void, *mut u32) -> i32;
    fn MIDIClientDispose(u32) -> i32;
    fn MIDIInputPortCreate(u32, Ref, Heard, *const c_void, *mut u32) -> i32;
    fn MIDIPortConnectSource(u32, u32, *const c_void) -> i32;
    fn MIDIGetNumberOfSources() -> usize;
    fn MIDIGetSource(usize) -> u32;
    fn MIDIObjectGetStringProperty(u32, Ref, *mut Ref) -> i32;
    fn CFRunLoopRunInMode(Ref, f64, u8) -> i32;
    static kMIDIPropertyDisplayName;
    static kCFRunLoopDefaultMode;
}
// SAFETY: they hold only the places of functions and values that never go away
unsafe impl Send for Audio {}
// SAFETY: the same
unsafe impl Sync for Audio {}
// SAFETY: the same
unsafe impl Send for Midi {}
// SAFETY: the same
unsafe impl Sync for Midi {}

/// Looks up functions in a library of macOS, and in those that it uses
fn look_up<T>(library: &std::ffi::CStr, all: impl FnOnce(&dyn Fn(&std::ffi::CStr) -> *mut c_void) -> Option<T>) -> Option<T> {
    unsafe extern "C" {
        fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    // SAFETY: both are given text that ends in 0. The library stays until the program ends
    unsafe {
        let library = dlopen(library.as_ptr(), 1);
        if library.is_null() { None } else { all(&|name| dlsym(library, name.as_ptr())) }
    }
}
impl Audio {
    fn here() -> Result<&'static Audio, String> {
        static HERE: OnceLock<Option<Audio>> = OnceLock::new();
        // SAFETY: look_up() gives the places of these names
        let here = HERE.get_or_init(|| look_up(c"/System/Library/Frameworks/CoreAudio.framework/CoreAudio", |find| unsafe { Audio::new(find) }));
        here.as_ref().ok_or_else(|| "CoreAudio was not found".to_string())
    }
}
impl Midi {
    fn here() -> Result<&'static Midi, String> {
        static HERE: OnceLock<Option<Midi>> = OnceLock::new();
        // SAFETY: the same
        let here = HERE.get_or_init(|| look_up(c"/System/Library/Frameworks/CoreMIDI.framework/CoreMIDI", |find| unsafe { Midi::new(find) }));
        here.as_ref().ok_or_else(|| "CoreMIDI was not found".to_string())
    }
}
fn mac() -> Result<&'static Mac, String> {
    Mac::here().ok_or_else(|| "CoreFoundation was not found".to_string())
}

// ---- What a device says of itself ----

/// AudioObjectPropertyAddress: which property, of which side, and of which channel (0: of all together)
type Which = [u32; 3];
const fn code(name: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*name)
}
const ALL: u32 = code(b"glob");
const IN: u32 = code(b"inpt");
const OUT: u32 = code(b"outp");

const SYSTEM: u32 = 1; // the object that knows all devices
const DEVICES: Which = [code(b"dev#"), ALL, 0];
const USUAL_OUTPUT: Which = [code(b"dOut"), ALL, 0];
const NAME: Which = [code(b"lnam"), ALL, 0];
const ID: Which = [code(b"uid "), ALL, 0];
const ALIVE: Which = [code(b"livn"), ALL, 0];
const RATE: Which = [code(b"nsrt"), ALL, 0];
const FRAMES: Which = [code(b"fsiz"), ALL, 0];
const FRAMES_RANGE: Which = [code(b"fsz#"), ALL, 0];
const CHANNELS: u32 = code(b"slay");
const LATENCY: u32 = code(b"ltnc");
const DISTANCE: u32 = code(b"saft");
const STREAMS: u32 = code(b"stm#");
const USED_STREAMS: u32 = code(b"suse");

/// What went wrong, with what it was about. macOS often answers with four letters
fn check(answer: i32, what: &str) -> Result<(), String> {
    if answer == 0 {
        return Ok(());
    }
    let letters = answer.to_be_bytes();
    let is_text = letters.iter().all(|x| x.is_ascii_graphic() || *x == b' ');
    let why = if is_text { letters.iter().map(|x| char::from(*x)).collect() } else { answer.to_string() };
    Err(format!("{what}: error {why}"))
}

/// A number, or some of them, that any bytes can be
trait Plain: Copy + Default {}
impl Plain for u32 {}
impl Plain for f64 {}
impl Plain for [f64; 2] {}
impl Plain for usize {}

impl Audio {
    fn get<T: Plain>(&self, of: u32, which: Which) -> Result<T, String> {
        let (mut value, mut size) = (T::default(), size_of::<T>() as u32);
        // SAFETY: size bytes can be written to value, and any bytes are a T
        let answer = unsafe { (self.AudioObjectGetPropertyData)(of, &raw const which, 0, null(), &raw mut size, (&raw mut value).cast()) };
        check(answer, "the sound device")?;
        Ok(value)
    }
    fn set<T: Plain>(&self, of: u32, which: Which, value: T) -> Result<(), String> {
        // SAFETY: value has the size that is told
        check(unsafe { (self.AudioObjectSetPropertyData)(of, &raw const which, 0, null(), size_of::<T>() as u32, (&raw const value).cast()) }, "the sound device")
    }
    /// All of the numbers of a property. Each has 8 bytes, or 4 that are to be taken from them
    fn bytes(&self, of: u32, which: Which) -> Option<(Vec<u64>, usize)> {
        let mut size = 0;
        // SAFETY: size can be written. After that, as many bytes can be written to data as is told
        unsafe {
            if (self.AudioObjectGetPropertyDataSize)(of, &raw const which, 0, null(), &raw mut size) != 0 {
                return None;
            }
            let mut data = vec![0_u64; (size as usize).div_ceil(8)];
            let answer = (self.AudioObjectGetPropertyData)(of, &raw const which, 0, null(), &raw mut size, data.as_mut_ptr().cast());
            (answer == 0).then_some((data, size as usize))
        }
    }
    fn text(&self, of: u32, which: Which) -> Option<String> {
        let (mac, text) = (mac().ok()?, std::ptr::with_exposed_provenance(self.get::<usize>(of, which).ok()?));
        // SAFETY: it is a CFString that was made for the caller, or null
        unsafe {
            let read = mac.text_of(text);
            if !text.is_null() {
                (mac.CFRelease)(text);
            }
            read
        }
    }
    fn channels(&self, of: u32, side: u32) -> usize {
        let Some((data, size)) = self.bytes(of, [CHANNELS, side, 0]) else { return 0 };
        if size < 4 {
            return 0;
        }
        // SAFETY: the property is an AudioBufferList, which lies at a place that 8 divides
        unsafe { all(data.as_ptr().cast::<Buffers>()) }.iter().map(|buffer| buffer.channels as usize).sum()
    }
    fn all(&self) -> Result<Vec<u32>, String> {
        let (data, size) = self.bytes(SYSTEM, DEVICES).ok_or("the list of devices cannot be read")?;
        Ok(data.iter().flat_map(|two| two.to_ne_bytes().as_chunks::<4>().0.iter().map(|x| u32::from_ne_bytes(*x)).collect::<Vec<_>>()).take(size / 4).collect())
    }
    fn find(&self, id: &str) -> Result<u32, String> {
        self.all()?.into_iter().find(|device| self.text(*device, ID).as_deref() == Some(id)).ok_or_else(|| format!("{id}: there is no such device"))
    }
    fn usual(&self) -> Result<u32, String> {
        match self.get(SYSTEM, USUAL_OUTPUT)? {
            0 => Err("there is no sound device".to_string()),
            device => Ok(device),
        }
    }
    fn name(&self, device: u32) -> String {
        self.text(device, NAME).unwrap_or_default()
    }

    /// Lets the device run at this rate. It takes a moment until it does
    fn run_at(&self, device: u32, rate: f64) -> Result<(), String> {
        let is_there = || self.get::<f64>(device, RATE).is_ok_and(|now| (now - rate).abs() < 0.5);
        if is_there() {
            return Ok(());
        }
        let fails = || format!("{}: it does not run at {rate} Hz", self.name(device));
        self.set(device, RATE, rate).map_err(|_| fails())?;
        let begun = Instant::now();
        while !is_there() {
            if begun.elapsed() > Duration::from_secs(2) {
                return Err(fails());
            }
            sleep(Duration::from_millis(10));
        }
        Ok(())
    }
    /// Asks for blocks of about this length, and returns what it will be
    fn blocks(&self, device: u32, frames: u32) -> usize {
        if let Ok([least, most]) = self.get::<[f64; 2]>(device, FRAMES_RANGE) {
            let _ = self.set(device, FRAMES, f64::from(frames).min(most).max(least) as u32); // if it refuses, it keeps the length it has
        }
        self.get::<u32>(device, FRAMES).unwrap_or(frames) as usize
    }
}

/// The buffers of a list
///
/// # Safety
/// `list` is null, or an AudioBufferList that is complete
unsafe fn all<'a>(list: *const Buffers) -> &'a [Buffer] {
    if list.is_null() {
        return &[];
    }
    // SAFETY: as the caller promised. It is not looked at as Buffers<1>, because there may be none
    unsafe { std::slice::from_raw_parts((&raw const (*list).list).cast(), (&raw const (*list).count).read() as usize) }
}

pub(super) fn devices() -> Result<Vec<Device>, String> {
    let audio = Audio::here()?;
    let mut all = Vec::new();
    for device in audio.all()? {
        let (ins, outs) = (audio.channels(device, IN) > 0, audio.channels(device, OUT) > 0);
        if let Some(id) = audio.text(device, ID)
            && (ins || outs)
        {
            all.push(Device { name: audio.text(device, NAME).unwrap_or_else(|| id.clone()), id, ins, outs });
        }
    }
    Ok(all)
}

// ---- Sound ----

/// The most channels of a device that are looked at in one stream
const MOST: usize = 64;

/// What the sound thread of the output uses. Only it writes here
struct Out {
    player: Arc<Player>,
    source: Source,
    block: Vec<Both>, // what came in
}
enum Source {
    Nothing,
    /// The same device: what comes in belongs to the same moment as what goes out
    Same,
    /// Another device, with a clock of its own
    Other(Arc<Line>, End),
}

/// Calls a function for each block of a device. It ends when this goes away
struct Running {
    audio: &'static Audio,
    device: u32,
    turn: *mut c_void,
}
impl Running {
    /// # Safety
    /// `to` is what `turn` expects, and it lives until this goes away
    unsafe fn new(audio: &'static Audio, device: u32, turn: Turn, to: *mut c_void) -> Result<Self, String> {
        let mut id = null_mut();
        // SAFETY: as the caller promised
        check(unsafe { (audio.AudioDeviceCreateIOProcID)(device, turn, to, &raw mut id) }, "the sound device")?;
        Ok(Running { audio, device, turn: id })
    }
    fn start(&self) -> Result<(), String> {
        // SAFETY: made in new()
        check(unsafe { (self.audio.AudioDeviceStart)(self.device, self.turn) }, "the sound device")
    }
    /// Does not want to hear the device. Otherwise macOS would ask the user for the microphone of a device that has one, although it is not used
    fn only_out(&self) {
        let count = self.audio.bytes(self.device, [STREAMS, IN, 0]).map_or(0, |(_, size)| size / 4);
        if count == 0 {
            return;
        }
        // AudioHardwareIOProcStreamUsage: the function, the number of streams, and then for each of them if it is used
        let size = 12 + 4 * count;
        let mut unused = vec![0_u64; size.div_ceil(8)];
        unused[0] = self.turn.expose_provenance() as u64;
        unused[1] = count as u64; // the lower half is the number, on both kinds of Mac
        let which: Which = [USED_STREAMS, IN, 0];
        // SAFETY: it has the form that this property has, and the size that is told. If it is refused, it goes on as it is
        let _ = unsafe { (self.audio.AudioObjectSetPropertyData)(self.device, &raw const which, 0, null(), size as u32, unused.as_ptr().cast()) };
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: made in new(). When AudioDeviceStop returns, the function is not called any more
        unsafe {
            (self.audio.AudioDeviceStop)(self.device, self.turn);
            (self.audio.AudioDeviceDestroyIOProcID)(self.device, self.turn);
        }
    }
}

/// The sound of an open device. It ends when this goes away
pub(super) struct Sounding {
    // in the order in which they have to end: first the functions, and then what they use
    running: Vec<Running>,
    out: *mut Out,
    line: Option<Arc<Line>>,
    rate: u32,
    follows: bool, // the usual device of macOS, whichever it is
}
impl Sounding {
    /// The device was pulled out or runs at another rate now, or the user has chosen another one in the settings of macOS
    pub(super) fn is_gone(&self) -> bool {
        let Some(audio) = self.running.first().map(|one| one.audio) else { return true };
        let is_well = |one: &Running| {
            audio.get::<u32>(one.device, ALIVE).is_ok_and(|alive| alive != 0) && audio.get::<f64>(one.device, RATE).is_ok_and(|rate| rate.round() as u32 == self.rate)
        };
        !self.running.iter().all(is_well) || self.follows && audio.usual().is_ok_and(|now| now != self.running[0].device)
    }
}
impl Drop for Sounding {
    fn drop(&mut self) {
        self.running.clear();
        // SAFETY: made in open() by Box::into_raw. Nothing calls turn_out() any more
        drop(unsafe { Box::from_raw(self.out) });
        self.line = None;
    }
}

pub(super) fn open(wanted: &Wanted, player: &Arc<Player>) -> Result<(Sounding, Facts), String> {
    let audio = Audio::here()?;
    let device = wanted.output.as_deref().map_or_else(|| audio.usual(), |id| audio.find(id))?;
    let input = wanted.input.as_deref().map(|id| audio.find(id)).transpose()?;
    if audio.channels(device, OUT) == 0 {
        return Err(format!("{}: it has no output", audio.name(device)));
    }
    if let Some(rate) = wanted.rate {
        audio.run_at(device, rate.into())?;
    }
    let rate = audio.get::<f64>(device, RATE)?;
    let frames = wanted.frames.unwrap_or(256);
    let mut longest = audio.blocks(device, frames);
    let mut facts = Facts { output: audio.name(device), input: input.map(|input| audio.name(input)), rate: rate.round() as u32, frames: longest, late: longest };
    facts.late += [LATENCY, DISTANCE].map(|which| audio.get::<u32>(device, [which, OUT, 0]).unwrap_or(0) as usize).iter().sum::<usize>();

    let other = input.filter(|input| *input != device);
    if let Some(input) = other {
        audio.run_at(input, rate)?;
        longest = longest.max(audio.blocks(input, frames));
    }
    let line = other.map(|_| Arc::new(Line::new()));
    let source = match (&line, input) {
        (Some(line), _) => Source::Other(line.clone(), End::new(line, longest, rate)),
        (None, Some(_)) => Source::Same,
        (None, None) => Source::Nothing,
    };
    let out = Box::into_raw(Box::new(Out { player: player.clone(), source, block: vec![[0.0; 2]; 1 << 14] }));
    let mut sounding = Sounding { running: Vec::new(), out, line, rate: facts.rate, follows: wanted.output.is_none() };
    // SAFETY: Sounding ends the functions before it lets go of out and line
    unsafe {
        let running = Running::new(audio, device, turn_out, out.cast())?;
        if input != Some(device) {
            running.only_out();
        }
        sounding.running.push(running);
        if let (Some(input), Some(line)) = (other, &sounding.line) {
            let to = Arc::as_ptr(line).cast_mut().cast();
            sounding.running.push(Running::new(audio, input, turn_in, to)?);
        }
    }
    if !player.start(rate) {
        return Err(player.it().report().unwrap_or("the product does not start at this rate".to_string()));
    }
    sounding.running.iter().rev().try_for_each(Running::start)?;
    Ok((sounding, facts))
}

/// How many samples of each channel are in a list: as many as in its shortest buffer
fn frames(list: &[Buffer]) -> usize {
    list.iter().filter(|buffer| buffer.channels > 0 && !buffer.data.is_null()).map(|buffer| buffer.bytes as usize / 4 / buffer.channels as usize).min().unwrap_or(0)
}
/// The first two channels of all buffers together at one moment
///
/// # Safety
/// `list` came from CoreAudio, and `i` is less than frames()
unsafe fn sample(list: &[Buffer], i: usize) -> Both {
    let (mut found, mut count) = ([0.0; 2], 0);
    for buffer in list.iter().filter(|buffer| !buffer.data.is_null()) {
        let channels = buffer.channels as usize;
        for channel in 0..channels.min(2 - count) {
            // SAFETY: as the caller promised. The samples are 32-bit floating point, one after the other
            found[count] = unsafe { *buffer.data.cast::<f32>().add(i * channels + channel) };
            count += 1;
        }
        if count == 2 {
            break;
        }
    }
    heard(&found[..count])
}

/// CoreAudio calls it on the sound thread of the output
unsafe extern "C" fn turn_out(_: u32, _: *const c_void, ins: *const Buffers, _: *const c_void, outs: *mut Buffers, _: *const c_void, to: *mut c_void) -> i32 {
    // SAFETY: to is the Out that open() made, and only this function uses it. The lists are complete until it returns
    let (out, ins, outs) = unsafe { (&mut *to.cast::<Out>(), all(ins), all(outs)) };
    let _ = shielded(|| {
        let count = frames(outs);
        let Out { player, source, block } = out;
        for from in (0..count).step_by(block.len()) {
            let count = (count - from).min(block.len());
            match source {
                Source::Nothing => {}
                Source::Same => {
                    let there = frames(ins);
                    // SAFETY: less than there
                    block[..count].iter_mut().enumerate().for_each(|(i, x)| *x = if from + i < there { unsafe { sample(ins, from + i) } } else { [0.0; 2] });
                }
                Source::Other(line, end) => end.take(line, count, |i, both| block[i] = both),
            }
            player.play(count, |i| block[i], |i, both| put(outs, from + i, both));
        }
    });
    0
}
/// Gives one moment to the first two channels of all buffers together, and silence to the rest
fn put(outs: &[Buffer], i: usize, both: Both) {
    let total: usize = outs.iter().map(|buffer| buffer.channels as usize).sum();
    let mut all = [0.0; MOST];
    spoken(both, &mut all[..total.min(MOST)]);
    let mut from = 0;
    for buffer in outs.iter().filter(|buffer| !buffer.data.is_null()) {
        let channels = buffer.channels as usize;
        for channel in 0..channels {
            let x = all.get(from + channel).copied().unwrap_or(0.0);
            // SAFETY: turn_out() passes only an i that is less than frames(outs), and nothing else uses the output while it runs
            unsafe { *buffer.data.cast::<f32>().add(i * channels + channel) = x };
        }
        from += channels;
    }
}
/// The same for the input, if that is another device
unsafe extern "C" fn turn_in(_: u32, _: *const c_void, ins: *const Buffers, _: *const c_void, _: *mut Buffers, _: *const c_void, to: *mut c_void) -> i32 {
    // SAFETY: to is the Line that open() made
    let (line, ins) = unsafe { (&*to.cast::<Line>(), all(ins)) };
    // SAFETY: less than frames()
    let _ = shielded(|| line.put(frames(ins), |i| unsafe { sample(ins, i) }));
    0
}

// ---- MIDI ----

/// All that are there now, in the order of their numbers. The second one with the same name gets a number behind it
pub(super) fn keyboards() -> Result<Vec<String>, String> {
    let (midi, mac) = (Midi::here()?, mac()?);
    let mut all: Vec<String> = Vec::new();
    // SAFETY: a source that has gone in the meantime is refused. The text is made for the caller
    unsafe {
        for number in 0..(midi.MIDIGetNumberOfSources)() {
            let mut text: Ref = null();
            (midi.MIDIObjectGetStringProperty)((midi.MIDIGetSource)(number), *midi.kMIDIPropertyDisplayName.cast::<Ref>(), &raw mut text);
            let name = mac.text_of(text).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("MIDI {}", number + 1));
            if !text.is_null() {
                (mac.CFRelease)(text);
            }
            let numbered = (2..).map(|i| format!("{name} {i}")).find(|name| !all.contains(name));
            all.push(if all.contains(&name) { numbered.unwrap_or(name) } else { name });
        }
    }
    Ok(all)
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
    let (midi, mac) = (Midi::here()?, mac()?);
    let stop = Arc::new(AtomicBool::new(false));
    let (player, wanted, seen) = (player.clone(), wanted.map(str::to_string), stop.clone());
    let run = move || {
        const LITTLE: f64 = 0.2; // seconds
        let (mut client, mut port) = (0, 0);
        let title = mac.text("VOLUND");
        // SAFETY: player lives until the client is disposed of, and with it the port, at the end
        unsafe {
            (midi.MIDIClientCreate)(title, null(), null(), &raw mut client);
            (midi.MIDIInputPortCreate)(client, title, played, Arc::as_ptr(&player).cast(), &raw mut port);
            (mac.CFRelease)(title);
        }
        let mut open: Vec<u32> = Vec::new();
        while !seen.load(Ordering::Relaxed) {
            // SAFETY: the same. A source that is connected already is left out. CoreMIDI tells this thread what is plugged in while its run loop runs
            unsafe {
                let names = keyboards().unwrap_or_default();
                let all: Vec<_> = names.iter().enumerate().map(|(number, name)| ((midi.MIDIGetSource)(number), name)).collect();
                player.unplug(&mut open, |one| all.iter().any(|(source, _)| source == one));
                for (source, name) in all {
                    let is_wanted = wanted.as_ref().is_none_or(|wanted| wanted == name);
                    if is_wanted && !open.contains(&source) && (midi.MIDIPortConnectSource)(port, source, null()) == 0 {
                        open.push(source);
                    }
                }
                let begun = Instant::now();
                (midi.CFRunLoopRunInMode)(*midi.kCFRunLoopDefaultMode.cast::<Ref>(), LITTLE, 0);
                sleep(Duration::from_secs_f64(LITTLE).saturating_sub(begun.elapsed())); // it returns at once if nothing is in it
            }
        }
        // SAFETY: the client was made above. After this, played() is not called any more
        unsafe { (midi.MIDIClientDispose)(client) };
    };
    let thread = Builder::new().name("volund midi".into()).spawn(run).map_err(|why| why.to_string())?;
    Ok(Listening { stop, thread: Some(thread) })
}

/// CoreMIDI calls it on a thread of its own. The list: how many packets, and for each the time (8 bytes), the length (2) and the messages
unsafe extern "C" fn played(list: *const u8, player: *mut c_void, _: *mut c_void) {
    const HEAD: usize = 10;
    // SAFETY: player lives as long as the port. The list is complete until this returns. On ARM, each packet begins at a place that 4 divides
    unsafe {
        let player = &*player.cast::<Player>().cast_const();
        let mut at = list.add(4);
        for _ in 0..list.cast::<u32>().read_unaligned() {
            let length = at.add(8).cast::<u16>().read_unaligned() as usize;
            let bytes = std::slice::from_raw_parts(at.add(HEAD), length);
            let _ = shielded(|| messages(bytes).for_each(|message| player.strike(message)));
            at = at.add(HEAD + length);
            if cfg!(target_arch = "aarch64") {
                at = at.add(at.align_offset(4));
            }
        }
    }
}
