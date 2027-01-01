//! A small host for one CLAP plugin: no window, no sound device, no other library, and nothing of VOLUND.
//! It plays a folder that `volund repeat --record` made, and compares what comes out with the sound in it, bit by bit. README.md explains the order of the calls.
//!
//!     rustc --edition 2024 -O examples/host/main.rs -o host
//!     ./host "Plain Gain.clap" take
//!
//! Exit code: 0 every play was the same, 1 something differed, 2 it could not be played.

mod clap;
mod kept;
mod library;

use clap::{Event, Header};
use kept::{Kept, Wave};
use library::Library;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;
use std::process::ExitCode;
use std::ptr::{NonNull, from_ref, null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

pub type Result<T> = std::result::Result<T, String>;

// ---- Proof that the audio part below asks for no memory ----------------------

struct Counting;
static ASKED_FOR: AtomicUsize = AtomicUsize::new(0);
// SAFETY: everything is passed on to the allocator of the system
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ASKED_FOR.fetch_add(1, Relaxed);
        // SAFETY: as the caller promised
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        // SAFETY: as the caller promised
        unsafe { System.dealloc(at, layout) }
    }
}
#[global_allocator]
static MEMORY: Counting = Counting; // a plugin has its own, so this one counts only the host

// ---- What the plugin can ask of the host -------------------------------------

/// The plugin may ask from any thread, so these only leave a mark. The main thread looks at it when it has time
#[derive(Default)]
struct Wishes {
    restart: AtomicBool,
    callback: AtomicBool,
}
unsafe extern "C" fn wants_restart(host: *const clap::Host) {
    // SAFETY: host is the one of Plugin::new(), and data points to its Wishes, which outlive the plugin
    unsafe { &*(*host).data.cast::<Wishes>() }.restart.store(true, Relaxed);
}
unsafe extern "C" fn wants_callback(host: *const clap::Host) {
    // SAFETY: as above
    unsafe { &*(*host).data.cast::<Wishes>() }.callback.store(true, Relaxed);
}
unsafe extern "C" fn wants_process(_: *const clap::Host) {} // this host never pauses a plugin
unsafe extern "C" fn no_extension(_: *const clap::Host, _: *const c_char) -> *const c_void {
    null() // a plugin has to work without any. A DAW offers clap.params, clap.latency, clap.state and more here
}

// ---- The plugin --------------------------------------------------------------

/// The file of a plugin. It stays open as long as a plugin from it exists
struct File {
    entry: NonNull<clap::Entry>,
    factory: NonNull<clap::Factory>,
    _library: Library, // closed last
}
impl File {
    fn open(path: &Path) -> Result<File> {
        let library = Library::open(path)?;
        let entry = NonNull::new(library.find(c"clap_entry").cast::<clap::Entry>()).ok_or("there is no clap_entry in this file")?;
        let name = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: by the rules of CLAP, clap_entry is an Entry, and init() comes first and once
        unsafe {
            if !(entry.as_ref().init)(name.as_ptr()) {
                return Err("clap_entry.init() said no".into());
            }
            let factory = (entry.as_ref().get_factory)(clap::FACTORY.as_ptr()).cast_mut().cast();
            let Some(factory) = NonNull::new(factory) else {
                (entry.as_ref().deinit)();
                return Err("the file has no plugins".into());
            };
            Ok(File { entry, factory, _library: library })
        }
    }
}
impl Drop for File {
    fn drop(&mut self) {
        // SAFETY: init() was called once, and every Plugin borrows the File, so none is left
        unsafe { (self.entry.as_ref().deinit)() };
    }
}

struct Plugin<'a> {
    it: NonNull<clap::Plugin>,
    wishes: Box<Wishes>,
    runs: Cell<bool>,
    _host: Box<clap::Host>, // the plugin keeps a pointer to it
    _file: &'a File,
}

/// Calls a function of the plugin itself, or of one of its extensions
macro_rules! call {
    ($plugin:expr => $name:ident($($arg:expr),*)) => {
        // SAFETY: the plugin exists until drop(), and the order of the calls is the one in README.md
        unsafe { ($plugin.it.as_ref().$name)($plugin.it.as_ptr(), $($arg),*) }
    };
    ($plugin:expr, $extension:expr => $name:ident($($arg:expr),*)) => {
        // SAFETY: as above. What is passed exists until the call is over
        unsafe { ($extension.$name)($plugin.it.as_ptr(), $($arg),*) }
    };
}

impl<'a> Plugin<'a> {
    fn new(file: &'a File, id: &str) -> Result<Plugin<'a>> {
        let wishes = Box::new(Wishes::default());
        let host = Box::new(clap::Host {
            version: clap::VERSION,
            data: from_ref(&*wishes).cast_mut().cast(),
            name: c"Example Host".as_ptr(),
            vendor: c"Example".as_ptr(),
            url: c"".as_ptr(),
            host_version: c"1.0".as_ptr(),
            get_extension: no_extension,
            request_restart: wants_restart,
            request_process: wants_process,
            request_callback: wants_callback,
        });
        let id = CString::new(id).map_err(|e| e.to_string())?;
        // SAFETY: the factory exists until the file is closed, and the host until the plugin is gone
        let made = unsafe { (file.factory.as_ref().create)(file.factory.as_ptr(), &*host, id.as_ptr()) };
        let it = NonNull::new(made.cast_mut()).ok_or_else(|| format!("{} is not in this file", id.to_string_lossy()))?;
        let plugin = Plugin { it, wishes, runs: Cell::new(false), _host: host, _file: file };
        if call!(plugin => init()) { Ok(plugin) } else { Err("init() said no".into()) }
    }
    fn find<T>(&self, name: &CStr) -> Option<&T> {
        let table = call!(self => get_extension(name.as_ptr())).cast::<T>();
        // SAFETY: an extension with this name is a T. Its table does not change until the plugin is gone
        unsafe { table.as_ref() }
    }

    /// How many channels each audio port has. The first one is the main one
    fn ports(&self, is_input: bool) -> Vec<usize> {
        let Some(ports) = self.find::<clap::AudioPorts>(clap::AUDIO_PORTS) else { return Vec::new() };
        let count = call!(self, ports => count(is_input));
        let channels = |i| {
            let mut info = clap::PortInfo { id: 0, name: [0; 256], flags: 0, channels: 0, kind: null(), in_place_pair: 0 };
            call!(self, ports => get(i, is_input, &mut info)).then_some(info.channels as usize)
        };
        (0..count).filter_map(channels).collect()
    }
    /// The lowest and the highest value of a knob, and whether it moves in steps
    fn range(&self, id: u32) -> Option<(f64, f64, bool)> {
        let params = self.find::<clap::Params>(clap::PARAMS)?;
        (0..call!(self, params => count())).find_map(|i| {
            let mut info = Box::new(clap::ParamInfo { id: 0, flags: 0, cookie: null_mut(), name: [0; 256], module: [0; 1024], min: 0.0, max: 0.0, default: 0.0 });
            (call!(self, params => info(i, &mut *info)) && info.id == id).then_some((info.min, info.max, info.flags & clap::IS_STEPPED != 0))
        })
    }

    fn save(&self) -> Result<Vec<u8>> {
        unsafe extern "C" fn write(stream: *const clap::OutStream, from: *const c_void, size: u64) -> i64 {
            // SAFETY: ctx is the Vec below, and size bytes can be read
            unsafe { (*(*stream).ctx.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(from.cast(), size as usize)) };
            size as i64
        }
        let mut data = Vec::new();
        let stream = clap::OutStream { ctx: (&raw mut data).cast(), write };
        let state = self.find::<clap::State>(clap::STATE).ok_or("the plugin saves nothing")?;
        if call!(self, state => save(&stream)) { Ok(data) } else { Err("the plugin could not save".into()) }
    }
    fn load(&self, data: &[u8]) -> Result<()> {
        unsafe extern "C" fn read(stream: *const clap::InStream, to: *mut c_void, size: u64) -> i64 {
            // SAFETY: ctx is the slice below, and size bytes can be written
            unsafe {
                let left = &mut *(*stream).ctx.cast::<&[u8]>();
                let (now, later) = left.split_at(left.len().min(size as usize));
                to.cast::<u8>().copy_from_nonoverlapping(now.as_ptr(), now.len());
                *left = later;
                now.len() as i64
            }
        }
        let mut left = data;
        let stream = clap::InStream { ctx: (&raw mut left).cast(), read };
        let state = self.find::<clap::State>(clap::STATE).ok_or("the plugin loads nothing")?;
        if call!(self, state => load(&stream)) { Ok(()) } else { Err("the plugin refused the state".into()) }
    }

    fn start(&self, rate: f64, longest: usize) -> Result<()> {
        if let Some(render) = self.find::<clap::Render>(clap::RENDER) {
            call!(self, render => set(clap::OFFLINE)); // it may take its time. Leave this out when the sound goes to a device
        }
        if !call!(self => activate(rate, 1, longest as u32)) {
            return Err(format!("activate() said no to {rate} Hz"));
        }
        if !call!(self => start_processing()) {
            call!(self => deactivate());
            return Err("start_processing() said no".into());
        }
        self.runs.set(true);
        Ok(())
    }
    fn stop(&self) {
        if self.runs.replace(false) {
            call!(self => stop_processing());
            call!(self => deactivate());
        }
    }
}
impl Drop for Plugin<'_> {
    fn drop(&mut self) {
        self.stop(); // after an error, it still runs
        call!(self => destroy());
    }
}

// ---- The audio part ----------------------------------------------------------

/// Everything the audio part needs, made beforehand, so that it asks for no memory, takes no lock and opens no file
struct Player<'a> {
    kept: &'a Kept,
    events: &'a [Event],          // of the whole song, in order
    now: Vec<Event>,              // those of this block, with the time counted from its start
    out: Vec<Vec<f32>>,           // what comes out, for the whole song
    buffers: [Vec<Vec<f32>>; 2],  // the main input and the side-chain, for one block
    places: [Vec<*mut f32>; 3],   // where their channels are, and those of the output
}
impl<'a> Player<'a> {
    fn new(kept: &'a Kept, events: &'a [Event], longest: usize, channels: [usize; 3]) -> Self {
        let buffers = [channels[0], channels[1]].map(|n| vec![vec![0.0; longest]; n]);
        let places = channels.map(|n| vec![null_mut(); n]);
        Player { kept, events, now: Vec::with_capacity(events.len()), out: vec![vec![0.0; kept.total]; channels[2]], buffers, places }
    }

    /// One block from `at` on. In a real host, the audio thread does this, and only this
    fn block(&mut self, plugin: &Plugin, at: usize, frames: usize) -> Result<()> {
        // the events. Their time is counted from the start of the block, and they are in order
        self.now.clear();
        let from = self.events.partition_point(|event| (event.header().time as usize) < at);
        let to = self.events.partition_point(|event| (event.header().time as usize) < at + frames);
        self.now.extend(self.events[from..to].iter().map(|event| event.earlier(at)));
        // the sound that goes in, and silence once it is over
        for (wave, buffer) in [&self.kept.input, &self.kept.side].into_iter().zip(&mut self.buffers) {
            for (c, to) in buffer.iter_mut().enumerate() {
                for (i, x) in to[..frames].iter_mut().enumerate() {
                    *x = wave.as_ref().map_or(0.0, |wave| wave.at(c, at + i));
                }
            }
        }
        // where everything is
        for (places, buffer) in self.places.iter_mut().zip(&mut self.buffers) {
            places.iter_mut().zip(buffer).for_each(|(to, x)| *to = x.as_mut_ptr());
        }
        self.places[2].iter_mut().zip(&mut self.out).for_each(|(to, x)| *to = x[at..at + frames].as_mut_ptr());
        let [main, side, out] = &mut self.places;
        let port = |places: &mut Vec<*mut f32>| clap::AudioBuffer { data32: places.as_mut_ptr(), data64: null_mut(), channels: places.len() as u32, latency: 0, constant_mask: 0 };
        let (inputs, mut output) = ([port(main), port(side)], port(out));
        let count = |channels: usize| u32::from(channels > 0);
        let transport = self.kept.transport(at);
        let process = clap::Process {
            steady_time: at as i64,
            frames: frames as u32,
            transport: &transport,
            inputs: inputs.as_ptr(),
            outputs: &mut output,
            input_count: count(main.len()) + count(side.len()),
            output_count: 1,
            in_events: &clap::InputEvents { ctx: (&raw mut self.now).cast(), size: event_count, get: event },
            out_events: &clap::OutputEvents { ctx: null_mut(), try_push: take_event },
        };
        if call!(plugin => process(&process)) == clap::ERROR { Err("process() reported an error".into()) } else { Ok(()) }
    }

    /// From `from` to `to`, in blocks of these lengths, one after another and from the start again
    fn play(&mut self, plugin: &Plugin, from: usize, to: usize, blocks: &[usize]) -> Result<()> {
        let mut at = from;
        for length in blocks.iter().cycle() {
            if at == to {
                break;
            }
            let frames = (*length).min(to - at);
            self.block(plugin, at, frames)?;
            at += frames;
            // With a sound device, this is for the main thread. Offline, one thread does both
            if plugin.wishes.callback.swap(false, Relaxed) {
                call!(plugin => on_main_thread());
            }
        }
        Ok(())
    }
}
unsafe extern "C" fn event_count(list: *const clap::InputEvents) -> u32 {
    // SAFETY: ctx is the Vec of the Player, which does not change during process()
    unsafe { &*(*list).ctx.cast::<Vec<Event>>() }.len() as u32
}
unsafe extern "C" fn event(list: *const clap::InputEvents, i: u32) -> *const Header {
    // SAFETY: as above
    unsafe { &*(*list).ctx.cast::<Vec<Event>>() }.get(i as usize).map_or(null(), |event| from_ref(event).cast())
}
/// Knobs that were turned in the window, meters, and notes that the plugin sends. A DAW records and shows them
unsafe extern "C" fn take_event(_: *const clap::OutputEvents, _: *const Header) -> bool {
    true
}

// ---- The plays ---------------------------------------------------------------

/// The moves and the notes of the folder as events of CLAP. At the same time, knobs come before notes
fn events(plugin: &Plugin, kept: &Kept) -> Result<Vec<Event>> {
    let mut all = Vec::new();
    for &[time, id, value] in &kept.moves {
        let (min, max, steps) = plugin.range(id as u32).ok_or_else(|| format!("the plugin has no knob {id}"))?;
        all.push(Event::param(time as usize, id as u32, if steps { min + value } else { min + value * (max - min) }));
    }
    all.extend(kept.notes.iter().map(|&[time, key, force]| Event::note(time as usize, key as i16, force)));
    all.sort_by_key(|event| event.header().time); // this keeps the order of those at the same time
    Ok(all)
}

/// The first sample that differs
fn first_difference(a: &[Vec<f32>], b: &Wave, lead: usize) -> Option<(usize, usize)> {
    (lead..b.frames()).find_map(|i| (0..a.len()).find(|&c| a[c][i].to_bits() != b.channels[c][i].to_bits()).map(|c| (i, c)))
}

fn run(file: &Path, folder: &Path) -> Result<bool> {
    let kept = Kept::read(folder)?;
    let file = File::open(file)?;
    let longest = kept.blocks.iter().copied().max().unwrap_or(1).max(1024);
    let mut is_same = true;

    // 1. Make it, and see whether the sounds fit its ports
    let plugin = Plugin::new(&file, &kept.id)?;
    let (inputs, outputs) = (plugin.ports(true), plugin.ports(false));
    let side = inputs.get(1).copied().unwrap_or(0);
    if outputs.first() != Some(&kept.output.channels.len()) || inputs.is_empty() == kept.input.is_some() || side == 0 && kept.side.is_some() {
        return Err(format!("the ports do not fit: {inputs:?} in, {outputs:?} out"));
    }
    let channels = [inputs.first().copied().unwrap_or(0), side, outputs[0]];
    let unplug = |plugin: &Plugin| {
        // Nothing is connected to the side-chain. Silence would be something else: a compressor would never work
        if let (true, None, Some(ports)) = (side > 0, &kept.side, plugin.find::<clap::PortsActivation>(clap::PORTS_ACTIVATION)) {
            call!(plugin, ports => set_active(true, 1, false, 32));
        }
    };

    // 2. Bring the sound back, then start, then play
    plugin.load(&kept.state)?;
    unplug(&plugin);
    plugin.start(kept.rate, longest)?;
    let samples = |extension| plugin.find::<clap::Samples>(extension).map_or(0, |it| call!(plugin, it => get()));
    let (latency, tail) = (samples(clap::LATENCY), samples(clap::TAIL));
    println!("{}: {:?} channels in, {outputs:?} out, latency {latency}, tail {tail}", kept.id, inputs);
    let events = events(&plugin, &kept)?;
    let mut player = Player::new(&kept, &events, longest, channels);
    let mut tell = |what: &str, player: &Player| {
        let found = first_difference(&player.out, &kept.output, kept.lead);
        is_same &= found.is_none();
        println!("{what}: {}", found.map_or("same".into(), |(i, c)| format!("differs from sample {i} on, channel {c}")));
    };
    let before = ASKED_FOR.load(Relaxed);
    player.play(&plugin, 0, kept.total, &kept.blocks)?;
    let asked = ASKED_FOR.load(Relaxed) - before;
    tell("as it was kept", &player);

    // 3. Once more from the start. reset() clears what still sounds. Knobs that moved go back with the state
    plugin.load(&kept.state)?;
    if plugin.wishes.restart.swap(false, Relaxed) {
        plugin.stop(); // it asked for this, because a setting changed that it can only take while it is stopped
        plugin.start(kept.rate, longest)?;
    }
    call!(plugin => reset());
    player.play(&plugin, 0, kept.total, &[1024])?;
    tell("again, in blocks of 1024", &player);
    plugin.stop();

    // 4. Save, throw it away, make a new one, load. This is what opening a project does
    plugin.load(&kept.state)?;
    let saved = plugin.save()?;
    drop(plugin);
    let plugin = Plugin::new(&file, &kept.id)?;
    plugin.load(&saved)?;
    unplug(&plugin);
    plugin.start(kept.rate, longest)?;
    let half = kept.total / 2;
    player.play(&plugin, 0, half, &[37, 256])?;
    call!(plugin => stop_processing()); // a pause. What was sounding goes on afterwards
    call!(plugin => start_processing());
    player.play(&plugin, half, kept.total, &[37, 256])?;
    tell("saved, loaded into a new one, with a pause, in blocks of 37 and 256", &player);
    plugin.stop();

    println!("memory asked for while playing: {asked} times");
    Ok(is_same && asked == 0)
}

fn main() -> ExitCode {
    let words: Vec<_> = std::env::args_os().skip(1).collect();
    let [file, folder] = &words[..] else {
        eprintln!("host PLUGIN.clap FOLDER");
        return ExitCode::from(2);
    };
    match run(Path::new(file), Path::new(folder)) {
        Ok(is_same) => ExitCode::from(u8::from(!is_same)),
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(2)
        }
    }
}
