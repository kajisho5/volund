//! Sound and MIDI on Windows, with what every Windows has: WASAPI, shared with the other programs, and the MIDI inputs of winmm

use super::line::{End, Line};
use super::player::{Both, Player, heard, spoken};
use super::{Device, Facts, Wanted};
use crate::runtime::keys::Message;
use std::ffi::{OsString, c_void};
use std::io::Error;
use std::mem::transmute;
use std::os::windows::ffi::OsStringExt;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

type Handle = *mut c_void;

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(nothing: *const c_void, way: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const Guid, outer: Handle, place: u32, kind: *const Guid, made: *mut Handle) -> i32;
    fn CoTaskMemFree(at: *const c_void);
    fn PropVariantClear(value: *mut [u64; 3]) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn AttachConsole(process: u32) -> i32;
    fn GetStdHandle(which: u32) -> Handle;
    fn GetModuleHandleA(name: *const u8) -> Handle;
    fn GetProcAddress(module: Handle, name: *const u8) -> Handle;
    fn CreateEventW(security: *const c_void, by_hand: i32, on: i32, name: *const u16) -> Handle;
    fn WaitForSingleObject(what: Handle, wait_ms: u32) -> u32;
    fn CloseHandle(what: Handle) -> i32;
}
#[link(name = "avrt")]
unsafe extern "system" {
    fn AvSetMmThreadCharacteristicsW(task: *const u16, number: *mut u32) -> Handle;
    fn AvRevertMmThreadCharacteristics(task: Handle) -> i32;
}
#[link(name = "winmm")]
unsafe extern "system" {
    fn midiInGetNumDevs() -> u32;
    fn midiInGetDevCapsW(number: usize, facts: *mut MidiFacts, size: u32) -> u32;
    fn midiInOpen(device: *mut Handle, number: u32, call: *const c_void, to: *const c_void, flags: u32) -> u32;
    fn midiInStart(device: Handle) -> u32;
    fn midiInStop(device: Handle) -> u32;
    fn midiInClose(device: Handle) -> u32;
}

/// At the start of the program: what it says goes to the terminal it was started from, if there is one, and Windows does not stretch its window
pub(super) fn begin() {
    const OUT: u32 = -11_i32 as u32;
    const PARENT: u32 = u32::MAX;
    const EACH_SCREEN: isize = -4;
    type Aware = unsafe extern "system" fn(isize) -> i32;
    // SAFETY: all of them may be called at any time. The names end in 0, and the function has been in user32 in this form since version 1703
    unsafe {
        if GetStdHandle(OUT).is_null() {
            AttachConsole(PARENT);
        }
        let aware = GetProcAddress(GetModuleHandleA(c"user32.dll".as_ptr().cast()), c"SetProcessDpiAwarenessContext".as_ptr().cast());
        if !aware.is_null() {
            transmute::<Handle, Aware>(aware)(EACH_SCREEN);
        }
    }
}

// ---- Objects of the system ----

/// A GUID as it lies in memory
type Guid = [u32; 4];
const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    let [d0, d1, d2, d3, d4, d5, d6, d7] = d;
    [a, (c as u32) << 16 | b as u32, u32::from_le_bytes([d0, d1, d2, d3]), u32::from_le_bytes([d4, d5, d6, d7])]
}
const DEVICES: Guid = guid(0xbcde_0395, 0xe52f, 0x467c, [0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e]); // MMDeviceEnumerator
const DEVICES_KIND: Guid = guid(0xa956_64d2, 0x9614, 0x4f35, [0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6]); // IMMDeviceEnumerator
const CLIENT: Guid = guid(0x1cb9_ad4c, 0xdbfa, 0x4c32, [0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2]); // IAudioClient
const CLIENT_3: Guid = guid(0x7ed4_ee07, 0x8e67, 0x4cd4, [0x8c, 0x1a, 0x2b, 0x7a, 0x59, 0x87, 0xad, 0x42]); // IAudioClient3
const RENDER: Guid = guid(0xf294_acfc, 0x3146, 0x4483, [0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2]); // IAudioRenderClient
const CAPTURE: Guid = guid(0xc8ad_bd64, 0xe71e, 0x48a0, [0xa4, 0xde, 0x18, 0x5c, 0x39, 0x5c, 0xd3, 0x17]); // IAudioCaptureClient
const FLOAT: Guid = guid(3, 0, 0x10, [0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]); // KSDATAFORMAT_SUBTYPE_IEEE_FLOAT

/// The objects can be used on this thread while this is there
struct Here(bool);
impl Here {
    fn new() -> Self {
        // SAFETY: it may be called at any time. If the thread was set up in another way before, that does as well, and nothing is to be taken back
        Here(unsafe { CoInitializeEx(null(), 0) } >= 0)
    }
}
impl Drop for Here {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: belongs to the call in new(), on the same thread: a Here is not sent to another
            unsafe { CoUninitialize() };
        }
    }
}

/// An object of the system. It is given back when this goes away
struct Thing(Handle);

/// Calls the function at a place in the table that every object begins with. The place and the arguments are as in the header files of Windows
macro_rules! ask {
    ($thing:expr, $place:literal $(, $arg:expr => $kind:ty)*) => {{
        let it: Handle = $thing.0;
        let table = *it.cast::<*const Handle>();
        transmute::<Handle, unsafe extern "system" fn(Handle $(, $kind)*) -> i32>(*table.add($place))(it $(, $arg)*)
    }};
}

impl Drop for Thing {
    fn drop(&mut self) {
        // SAFETY: IUnknown::Release. Whoever made a Thing gave it one reference
        unsafe { ask!(self, 2) };
    }
}

/// What a call answered, in words, with what it was about
fn check(answer: i32, what: &str) -> Result<(), String> {
    if answer >= 0 { Ok(()) } else { Err(format!("{what}: {}", why(answer))) }
}
fn why(answer: i32) -> String {
    let known = match answer as u32 {
        0x8889_0004 => "the device is not there any more",
        0x8889_000a => "another program has the device for itself",
        0x8889_000f => "the device cannot be opened",
        0x8889_0010 => "the sound service of Windows is not running",
        0x8007_0490 => "there is no such device",
        _ => return Error::from_raw_os_error(answer).to_string(),
    };
    known.to_string()
}
/// A call that hands out an object
fn made(what: &str, call: impl FnOnce(*mut Handle) -> i32) -> Result<Thing, String> {
    let mut thing = null_mut();
    check(call(&raw mut thing), what)?;
    if thing.is_null() { Err(format!("{what}: nothing came")) } else { Ok(Thing(thing)) }
}
/// Copies a text that the system made
///
/// # Safety
/// `at` is null, or a text that ends in 0
unsafe fn copied(at: *const u16) -> String {
    if at.is_null() {
        return String::new();
    }
    // SAFETY: as the caller promised
    let text = unsafe { std::slice::from_raw_parts(at, (0..).take_while(|&i| *at.add(i) != 0).count()) };
    OsString::from_wide(text).to_string_lossy().into_owned()
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// ---- Which devices there are ----

const OUT: u32 = 0;
const IN: u32 = 1;

fn finder() -> Result<Thing, String> {
    const ANYWHERE: u32 = 23;
    // SAFETY: the ids are those of this class and this kind
    made("sound", |to| unsafe { CoCreateInstance(&DEVICES, null_mut(), ANYWHERE, &DEVICES_KIND, to) })
}

pub(super) fn devices() -> Result<Vec<Device>, String> {
    const ACTIVE: u32 = 1;
    let _here = Here::new();
    let finder = finder()?;
    let mut all = Vec::new();
    for way in [OUT, IN] {
        // SAFETY: IMMDeviceEnumerator::EnumAudioEndpoints, IMMDeviceCollection::GetCount and Item
        unsafe {
            let some = made("the list of devices", |to| ask!(finder, 3, way => u32, ACTIVE => u32, to => *mut Handle))?;
            let mut count = 0;
            check(ask!(some, 3, &raw mut count => *mut u32), "the list of devices")?;
            for i in 0..count {
                let Ok(device) = made("a device", |to| ask!(some, 4, i => u32, to => *mut Handle)) else { continue };
                if let Ok(id) = id_of(&device) {
                    all.push(Device { name: name_of(&device).unwrap_or_else(|| id.clone()), id, ins: way == IN, outs: way == OUT });
                }
            }
        }
    }
    Ok(all)
}

/// A name that no person reads, and that stays the same
fn id_of(device: &Thing) -> Result<String, String> {
    let mut at = null_mut();
    // SAFETY: IMMDevice::GetId. The text is given back after it is copied
    unsafe {
        check(ask!(device, 5, &raw mut at => *mut *mut u16), "a device")?;
        let id = copied(at);
        CoTaskMemFree(at.cast());
        Ok(id)
    }
}
/// As in the settings of Windows
fn name_of(device: &Thing) -> Option<String> {
    // PKEY_Device_FriendlyName: a GUID and a number
    const FRIENDLY_NAME: [u32; 5] = {
        let [a, b, c, d] = guid(0xa45c_254e, 0xdf1c, 0x4efd, [0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0]);
        [a, b, c, d, 14]
    };
    const TEXT: u64 = 31;
    let mut value = [0_u64; 3]; // PROPVARIANT: the kind in the first 16 bits, and a text as its place in the second number
    // SAFETY: IMMDevice::OpenPropertyStore for reading, and IPropertyStore::GetValue. What came is given back
    unsafe {
        let store = made("a device", |to| ask!(device, 4, 0 => u32, to => *mut Handle)).ok()?;
        let answer = ask!(store, 5, &FRIENDLY_NAME => *const [u32; 5], &raw mut value => *mut [u64; 3]);
        let name = (answer >= 0 && value[0] & 0xffff == TEXT).then(|| copied(std::ptr::with_exposed_provenance(value[1] as usize)));
        PropVariantClear(&raw mut value);
        name.filter(|name| !name.is_empty())
    }
}

/// The device with this id, or the one that Windows uses
fn device(finder: &Thing, id: Option<&str>, way: u32) -> Result<Thing, String> {
    const FOR_MUSIC: u32 = 1;
    let what = id.unwrap_or(if way == OUT { "the output" } else { "the input" });
    // SAFETY: IMMDeviceEnumerator::GetDevice and GetDefaultAudioEndpoint. The id ends in 0
    made(what, |to| unsafe {
        match id {
            Some(id) => ask!(finder, 5, wide(id).as_ptr() => *const u16, to => *mut Handle),
            None => ask!(finder, 4, way => u32, FOR_MUSIC => u32, to => *mut Handle),
        }
    })
}

// ---- Sound ----

/// WAVEFORMATEXTENSIBLE. It has no gaps
#[repr(C)]
#[derive(Clone, Copy)]
struct Form {
    kind: u16,
    channels: u16,
    rate: [u16; 2], // in halves, so that nothing has to lie at a place that 4 divides
    bytes: [u16; 2], // in a second
    width: u16,
    bits: u16,
    more: u16,
    used_bits: u16,
    places: [u16; 2], // which speaker each channel is for
    samples: [u16; 8],
}
const _: () = assert!(size_of::<Form>() == 40 && align_of::<Form>() == 2);
const EXTENSIBLE: u16 = 0xfffe;

const fn halves(x: u32) -> [u16; 2] {
    [x as u16, (x >> 16) as u16]
}
const fn whole([low, high]: [u16; 2]) -> u32 {
    (high as u32) << 16 | low as u32
}

impl Form {
    /// Samples in floating point, for as many channels as the device has
    fn new(channels: u16, places: u32, rate: u32) -> Form {
        let [a, b, c, d] = FLOAT.map(halves);
        let width = 4 * channels;
        Form {
            kind: EXTENSIBLE, channels, rate: halves(rate), bytes: halves(rate * u32::from(width)), width, bits: 32, more: 22, used_bits: 32, places: halves(places),
            samples: [a[0], a[1], b[0], b[1], c[0], c[1], d[0], d[1]],
        }
    }
}

struct Event(Handle);
impl Event {
    fn new() -> Result<Self, String> {
        // SAFETY: without a name, it is always a new one
        let event = unsafe { CreateEventW(null(), 0, 0, null()) };
        if event.is_null() { Err(Error::last_os_error().to_string()) } else { Ok(Event(event)) }
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: made in new(), and the stream that used it is gone
        unsafe { CloseHandle(self.0) };
    }
}

/// One direction of an open device
struct Stream {
    service: Thing, // IAudioRenderClient or IAudioCaptureClient
    client: Thing,  // IAudioClient
    event: Event,
    channels: usize,
    rate: u32,
    frames: usize, // how many come or go at a time
    room: usize,   // how many the device holds
}

impl Stream {
    /// `rate` is the one of the device if it is None. Windows converts any other
    fn open(finder: &Thing, id: Option<&str>, way: u32, rate: Option<u32>, frames: u32) -> Result<Stream, String> {
        const BY_EVENT: u32 = 0x0004_0000;
        const CONVERT: u32 = 0x8000_0000 | 0x0800_0000; // well, not only fast
        const ANYWHERE: u32 = 23;
        const SHARED: u32 = 0;
        let what = if way == OUT { "the output" } else { "the input" };
        let device = device(finder, id, way)?;
        // SAFETY: IMMDevice::Activate
        let client = |kind: &Guid| made(what, |to| unsafe { ask!(device, 3, kind => *const Guid, ANYWHERE => u32, null() => *const c_void, to => *mut Handle) });
        let mut plain = client(&CLIENT)?;
        let event = Event::new()?;
        let mut mix: *mut Form = null_mut();
        // SAFETY: the functions of IAudioClient and IAudioClient3, in the order in which they are to be called. The form that came is copied only as far as it goes
        unsafe {
            check(ask!(plain, 8, &raw mut mix => *mut *mut Form), what)?;
            let (channels, own, places) = {
                let is_long = (*mix).kind == EXTENSIBLE;
                ((*mix).channels.clamp(1, 32), whole((*mix).rate), if is_long { whole((*mix).places) } else { 0 })
            };
            CoTaskMemFree(mix.cast());
            let rate = rate.unwrap_or(own);
            let form = Form::new(channels, places, rate);
            let form = &raw const form;

            // Windows 10 and later let a program ask for shorter blocks than the usual 10 ms, if the driver can do it
            let mut period = 0;
            if rate == own
                && let Ok(new) = client(&CLIENT_3)
            {
                let (mut usual, mut step, mut least, mut most) = (0, 0, 0, 0);
                let ends = (&raw mut usual, &raw mut step, &raw mut least, &raw mut most);
                let answer = ask!(new, 18, form => *const Form, ends.0 => *mut u32, ends.1 => *mut u32, ends.2 => *mut u32, ends.3 => *mut u32);
                let wanted = if answer >= 0 && step > 0 { frames.next_multiple_of(step).min(most).max(least) } else { 0 };
                if wanted > 0 && ask!(new, 20, BY_EVENT => u32, wanted => u32, form => *const Form, null() => *const Guid) >= 0 {
                    (plain, period) = (new, wanted);
                }
            }
            if period == 0 {
                let flags = BY_EVENT | if rate == own { 0 } else { CONVERT };
                check(ask!(plain, 3, SHARED => u32, flags => u32, 0 => i64, 0 => i64, form => *const Form, null() => *const Guid), what)?;
                let mut time = 0; // in 100 ns
                check(ask!(plain, 9, &raw mut time => *mut i64, null_mut() => *mut i64), what)?;
                period = (time as u64 * u64::from(rate) / 10_000_000) as u32;
            }
            let mut room = 0;
            check(ask!(plain, 4, &raw mut room => *mut u32), what)?;
            check(ask!(plain, 13, event.0 => Handle), what)?;
            let kind = if way == OUT { &RENDER } else { &CAPTURE };
            let service = made(what, |to| ask!(plain, 14, kind => *const Guid, to => *mut Handle))?;
            let frames = period.clamp(1, room.max(1)) as usize;
            Ok(Stream { service, client: plain, event, channels: channels.into(), rate, frames, room: room as usize })
        }
    }
    fn start(&self) -> Result<(), i32> {
        // SAFETY: IAudioClient::Start
        fine(unsafe { ask!(self.client, 10) })
    }
    /// How many are waiting to be played
    fn waiting(&self) -> Result<usize, i32> {
        let mut count = 0;
        // SAFETY: IAudioClient::GetCurrentPadding
        fine(unsafe { ask!(self.client, 6, &raw mut count => *mut u32) })?;
        Ok(count as usize)
    }
    /// Lets `fill` write the next `frames` samples, all channels one after the other
    fn write(&self, frames: usize, fill: impl FnOnce(&mut [f32])) -> Result<(), i32> {
        let mut at: *mut f32 = null_mut();
        // SAFETY: IAudioRenderClient::GetBuffer gives a place for that many samples of all channels until ReleaseBuffer. All zeros are samples too
        unsafe {
            fine(ask!(self.service, 3, frames as u32 => u32, &raw mut at => *mut *mut f32))?;
            at.write_bytes(0, frames * self.channels);
            fill(std::slice::from_raw_parts_mut(at, frames * self.channels));
            fine(ask!(self.service, 4, frames as u32 => u32, 0 => u32))
        }
    }
    /// Gives `take` everything that has come in
    fn read(&self, mut take: impl FnMut(usize, Option<&[f32]>)) -> Result<(), i32> {
        const EMPTY: i32 = 0x0889_0001;
        const SILENT: u32 = 2;
        loop {
            let (mut at, mut count, mut flags): (*const f32, u32, u32) = (null(), 0, 0);
            // SAFETY: IAudioCaptureClient::GetBuffer gives a place with that many samples of all channels until ReleaseBuffer
            unsafe {
                let answer = ask!(
                    self.service, 3, &raw mut at => *mut *const f32, &raw mut count => *mut u32, &raw mut flags => *mut u32, null_mut() => *mut u64,
                    null_mut() => *mut u64
                );
                fine(answer)?;
                if answer == EMPTY || count == 0 {
                    return Ok(());
                }
                let is_sound = flags & SILENT == 0 && !at.is_null();
                take(count as usize, is_sound.then(|| std::slice::from_raw_parts(at, count as usize * self.channels)));
                fine(ask!(self.service, 4, count => u32))?;
            }
        }
    }
}
fn fine(answer: i32) -> Result<(), i32> {
    if answer >= 0 { Ok(()) } else { Err(answer) }
}

/// The sound of an open device. It ends when this goes away
pub(super) struct Sounding {
    stop: Arc<AtomicBool>,
    gone: Arc<AtomicBool>,
    follows: Option<String>, // the device that was the usual one of Windows when it began. None if a certain one was chosen
    thread: Option<JoinHandle<()>>,
}
impl Sounding {
    /// The device was pulled out, or the user has chosen another one in Windows
    pub(super) fn is_gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed) || self.follows.is_some() && usual().is_some_and(|now| self.follows.as_ref() != Some(&now))
    }
}
impl Drop for Sounding {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.thread.take().map(JoinHandle::join);
    }
}
fn usual() -> Option<String> {
    let _here = Here::new();
    id_of(&device(&finder().ok()?, None, OUT).ok()?).ok()
}

pub(super) fn open(wanted: &Wanted, player: &Arc<Player>) -> Result<(Sounding, Facts), String> {
    let (stop, gone) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let shared = (wanted.clone(), player.clone(), stop.clone(), gone.clone());
    let (tell, told) = sync_channel(1);
    // The thread that plays also opens and closes the device, so nothing of it has to go from one thread to another
    let run = move || {
        let (wanted, player, stop, gone) = shared;
        let _here = Here::new();
        match Loop::open(&wanted, player) {
            Err(why) => drop(tell.send(Err(why))),
            Ok((mut it, facts)) => {
                let _ = tell.send(Ok(facts));
                gone.store(it.run(&stop).is_err(), Ordering::Relaxed);
            }
        }
    };
    let thread = Builder::new().name("volund sound".into()).spawn(run).map_err(|why| why.to_string())?;
    let mut sounding = Sounding { stop, gone, follows: None, thread: Some(thread) };
    let facts: Facts = told.recv().unwrap_or_else(|_| Err("the sound thread ended".to_string()))?;
    if wanted.output.is_none() {
        sounding.follows = usual();
    }
    if !player.start(facts.rate.into()) {
        return Err(player.it().report().unwrap_or("the product does not start at this rate".to_string()));
    }
    Ok((sounding, facts))
}

struct Loop {
    out: Stream,
    /// The input always has a clock of its own here, even if it is in the same box as the output
    source: Option<(Stream, Line, End, Vec<Both>)>,
    player: Arc<Player>,
    most: usize, // so many samples wait in the output device
}

impl Loop {
    fn open(wanted: &Wanted, player: Arc<Player>) -> Result<(Self, Facts), String> {
        let finder = finder()?;
        let frames = wanted.frames.unwrap_or(256);
        let output = device(&finder, wanted.output.as_deref(), OUT)?;
        let out = Stream::open(&finder, wanted.output.as_deref(), OUT, wanted.rate, frames)?;
        let name = |device: &Thing| name_of(device).unwrap_or_default();
        let mut facts = Facts { output: name(&output), input: None, rate: out.rate, frames: out.frames, late: out.room.min(2 * out.frames) };
        let mut source = None;
        if let Some(id) = wanted.input.as_deref() {
            facts.input = Some(name(&device(&finder, Some(id), IN)?));
            let input = Stream::open(&finder, Some(id), IN, Some(out.rate), frames)?;
            let line = Line::new();
            let end = End::new(&line, input.frames.max(out.frames), out.rate.into());
            source = Some((input, line, end, vec![[0.0; 2]; out.room]));
        }
        Ok((Loop { most: facts.late, out, source, player }, facts))
    }

    /// Until it is told to stop. Err if the device does not go on
    fn run(&mut self, stop: &AtomicBool) -> Result<(), i32> {
        const SLOW: i32 = -1;
        // Before other programs, as Windows does it for sound. If it is not allowed, the thread goes on as an ordinary one
        let mut number = 0;
        // SAFETY: the name ends in 0, and number can be written
        let task = Priority(unsafe { AvSetMmThreadCharacteristicsW(wide("Pro Audio").as_ptr(), &raw mut number) });
        self.out.write(self.most, |_| {})?;
        if let Some((input, ..)) = &self.source {
            input.start()?;
        }
        self.out.start()?;
        while !stop.load(Ordering::Relaxed) {
            // SAFETY: the event is there as long as the stream. A device that does nothing for a second is as good as gone
            if unsafe { WaitForSingleObject(self.out.event.0, 1000) } != 0 {
                return Err(SLOW);
            }
            self.turn()?;
        }
        drop(task);
        Ok(())
    }

    /// Fills up what was played
    fn turn(&mut self) -> Result<(), i32> {
        let Loop { out, source, player, most } = self;
        let frames = most.saturating_sub(out.waiting()?);
        if frames == 0 {
            return Ok(());
        }
        if let Some((input, line, end, block)) = source {
            let channels = input.channels;
            input.read(|count, sound| line.put(count, |i| sound.map_or([0.0; 2], |sound| heard(&sound[i * channels..][..channels]))))?;
            end.take(line, frames, |i, both| block[i] = both);
        }
        let block = source.as_ref().map(|source| &source.3);
        let channels = out.channels;
        out.write(frames, |to| {
            player.play(frames, |i| block.map_or([0.0; 2], |block| block[i]), |i, both| spoken(both, &mut to[i * channels..][..channels]));
        })
    }
}

struct Priority(Handle);
impl Drop for Priority {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: what AvSetMmThreadCharacteristicsW gave, on the same thread
            unsafe { AvRevertMmThreadCharacteristics(self.0) };
        }
    }
}

// ---- MIDI ----

/// MIDIINCAPSW
#[repr(C, packed)]
struct MidiFacts {
    maker: u16,
    product: u16,
    version: u32,
    name: [u16; 32],
    support: u32,
}
const _: () = assert!(size_of::<MidiFacts>() == 76);

/// All that are there now, in the order of their numbers. The second one with the same name gets a number behind it
pub(super) fn keyboards() -> Result<Vec<String>, String> {
    let mut all: Vec<String> = Vec::new();
    // SAFETY: it may be called at any time
    for number in 0..unsafe { midiInGetNumDevs() } as usize {
        let mut facts = MidiFacts { maker: 0, product: 0, version: 0, name: [0; 32], support: 0 };
        // SAFETY: facts has the size that is told
        let answer = unsafe { midiInGetDevCapsW(number, &raw mut facts, size_of::<MidiFacts>() as u32) };
        let text = facts.name;
        let name = String::from_utf16_lossy(text.split(|x| *x == 0).next().unwrap_or_default());
        let name = if answer != 0 || name.is_empty() { format!("MIDI {}", number + 1) } else { name };
        let numbered = (2..).map(|i| format!("{name} {i}")).find(|name| !all.contains(name));
        all.push(if all.contains(&name) { numbered.unwrap_or(name) } else { name });
    }
    Ok(all)
}

/// An open MIDI device
struct Port {
    name: String,
    at: Handle,
    player: *const Player,
}
impl Port {
    fn open(name: String, number: usize, player: &Arc<Player>) -> Option<Port> {
        const FUNCTION: u32 = 0x0003_0000;
        let player = Arc::into_raw(player.clone());
        let mut port = Port { name, at: null_mut(), player };
        // SAFETY: played() has the form that is asked for, and what it gets lives until the device is closed
        unsafe {
            if midiInOpen(&raw mut port.at, number as u32, played as *const c_void, player.cast(), FUNCTION) != 0 {
                port.at = null_mut();
                return None; // another program has it. It is tried again
            }
            midiInStart(port.at);
        }
        Some(port)
    }
}
impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: after midiInClose, played() is not called any more, so the player can be given back
        unsafe {
            if !self.at.is_null() {
                midiInStop(self.at);
                midiInClose(self.at);
            }
            drop(Arc::from_raw(self.player));
        }
    }
}

/// Windows calls it on a thread of its own for each message
unsafe extern "system" fn played(_device: Handle, what: u32, player: *const Player, message: usize, _time: usize) {
    const DATA: u32 = 0x3c3;
    if what == DATA {
        let [a, b, c, _] = (message as u32).to_le_bytes();
        if let Some(message) = Message::from_midi([a, b, c]) {
            // SAFETY: Port keeps it alive as long as the device is open
            unsafe { &*player }.strike(message);
        }
    }
}

/// Listens to MIDI. It ends when this goes away
pub(super) struct Listening {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Drop for Listening {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

/// To the one with this name, or to all of them. Those that are plugged in later join by themselves
pub(super) fn listen(wanted: Option<&str>, player: &Arc<Player>) -> Result<Listening, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let (player, wanted, seen) = (player.clone(), wanted.map(str::to_string), stop.clone());
    let run = move || {
        let mut open: Vec<Port> = Vec::new();
        while !seen.load(Ordering::Relaxed) {
            let all = keyboards().unwrap_or_default();
            player.unplug(&mut open, |port| all.contains(&port.name));
            for (number, name) in all.into_iter().enumerate() {
                if wanted.as_ref().is_none_or(|wanted| *wanted == name) && !open.iter().any(|port| port.name == name) {
                    open.extend(Port::open(name, number, &player));
                }
            }
            std::thread::park_timeout(Duration::from_secs(1));
        }
    };
    let thread = Builder::new().name("volund midi".into()).spawn(run).map_err(|why| why.to_string())?;
    Ok(Listening { stop, thread: Some(thread) })
}
