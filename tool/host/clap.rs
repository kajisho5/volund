//! Opens a .clap and runs it

use super::bench::Which;
use super::library::Library;
use super::plugin::{Block, Done, Face, Finger, Fixed, Heard, Key, Letter, Module, Param, Plugin, Point, Post, CHANNELS, ENDLESS, lend, read_text, refused};
use super::watch::Call;
use std::ffi::{CStr, CString, c_char, c_void};
use std::mem::MaybeUninit;
use std::path::Path;
use std::ptr::{NonNull, from_ref, null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use volund::glue::abi::{HISTORY, History, INSPECTOR, Inspector, clap as abi};

/// Calls a function of a table, passing the plug-in first. The very first argument watches while the call runs
macro_rules! call {
    ($guard:expr, $plugin:expr, $table:expr => $name:ident($($arg:expr),*)) => {{
        let (plugin, table): (*const abi::Plugin, _) = ($plugin.as_ptr(), $table);
        let _call = $guard;
        // SAFETY: the plug-in and the table exist until destroy() is called. What is passed exists until the call is over
        unsafe { (table.$name)(plugin, $($arg),*) }
    }};
    ($plugin:expr, $table:expr => $name:ident($($arg:expr),*)) => { call!(Call::new(), $plugin, $table => $name($($arg),*)) };
}

// ---- The parts of the host ---------------------------------------------------

/// What the plug-in has asked for. It can come from any thread
#[derive(Default)]
struct Asked {
    restart: AtomicBool,
    callback: AtomicBool,
    complaint: AtomicBool,
}
/// # Safety
/// `host` is one that `ClapPlugin::new()` made
unsafe fn asked<'a>(host: *const abi::Host) -> &'a Asked {
    // SAFETY: as the caller promised
    unsafe { &*(*host).data.cast() }
}

// SAFETY (every extern from here down): host and list are the ones we passed. The others are correct ones passed by the plug-in
unsafe extern "C" fn request_restart(host: *const abi::Host) {
    // SAFETY: as written above
    unsafe { asked(host) }.restart.store(true, Relaxed);
}
unsafe extern "C" fn request_callback(host: *const abi::Host) {
    // SAFETY: as written above
    unsafe { asked(host) }.callback.store(true, Relaxed);
}
unsafe extern "C" fn log(host: *const abi::Host, severity: i32, _: *const c_char) {
    if severity == abi::LOG_ERROR || severity == abi::LOG_FATAL {
        // SAFETY: as written above
        unsafe { asked(host) }.complaint.store(true, Relaxed);
    }
}
unsafe extern "C" fn ignore(_: *const abi::Host) {}
unsafe extern "C" fn ignore_rescan(_: *const abi::Host, _: u32) {}
unsafe extern "C" fn ignore_clear(_: *const abi::Host, _: u32, _: u32) {}

unsafe extern "C" fn extension(_: *const abi::Host, id: *const c_char) -> *const c_void {
    static SAMPLES: abi::HostSamples = abi::HostSamples { changed: Some(ignore) };
    static PARAMS: abi::HostParams = abi::HostParams { rescan: Some(ignore_rescan), clear: Some(ignore_clear), request_flush: Some(ignore) };
    static LOG: abi::HostLog = abi::HostLog { log: Some(log) };
    // SAFETY: as written above
    match unsafe { CStr::from_ptr(id) } {
        id if id == abi::LATENCY || id == abi::TAIL => from_ref(&SAMPLES).cast(),
        id if id == abi::PARAMS => from_ref(&PARAMS).cast(),
        id if id == abi::LOG => from_ref(&LOG).cast(),
        _ => null(),
    }
}

/// Sends a value that is not a number, or one that is too large, as the value at the end of the range (S11)
fn fixed_point(x: f64) -> i64 {
    if x.is_nan() { i64::MIN } else { (x * abi::FRACTION).clamp(-9.2e18, 9.2e18) as i64 }
}

fn header<T>(time: usize, kind: u16) -> abi::Header {
    abi::Header { size: size_of::<T>() as u32, time: time as u32, space: abi::CORE_SPACE, kind, flags: 0 }
}

/// An event to deliver
enum Event {
    Param(abi::ParamValue),
    Note(abi::NoteEvent),
    Move(abi::Expression),
}
impl Event {
    fn header(&self) -> &abi::Header {
        match self {
            Event::Param(it) => &it.header,
            Event::Note(it) => &it.header,
            Event::Move(it) => &it.header,
        }
    }
}

/// The list of events to deliver, used only during the call
fn sender(events: &Vec<Event>) -> abi::InputEvents {
    unsafe extern "C" fn size(list: *const abi::InputEvents) -> u32 {
        // SAFETY: as written above
        unsafe { &*(*list).ctx.cast::<Vec<Event>>() }.len() as u32
    }
    unsafe extern "C" fn get(list: *const abi::InputEvents, i: u32) -> *const abi::Header {
        // SAFETY: as written above
        let events = unsafe { &*(*list).ctx.cast::<Vec<Event>>() };
        // passes the place of the contents themselves, not only of the header, so that all of each form can be read
        events.get(i as usize).map_or(null(), |event| match event {
            Event::Param(it) => from_ref(it).cast(),
            Event::Note(it) => from_ref(it).cast(),
            Event::Move(it) => from_ref(it).cast(),
        })
    }
    abi::InputEvents { ctx: from_ref(events).cast_mut().cast(), size: Some(size), get: Some(get) }
}
/// The interface that receives, used only during the call
fn receiver(ears: &Ears) -> abi::OutputEvents {
    unsafe extern "C" fn push(list: *const abi::OutputEvents, event: *const abi::Header) -> bool {
        // SAFETY: as written above. The whole has the form that belongs to the kind
        unsafe {
            let ears = &*(*list).ctx.cast::<Ears>();
            match (*event).kind {
                _ if (*event).space != abi::CORE_SPACE => {}
                abi::PARAM_VALUE => ears.heard.note((*event.cast::<abi::ParamValue>()).param),
                abi::NOTE_ON | abi::NOTE_OFF => {
                    let note = *event.cast::<abi::NoteEvent>();
                    ears.post.put(note.header.time.into(), note.channel, note.key, (note.header.kind == abi::NOTE_ON).then_some(note.velocity as f32));
                }
                _ => {}
            }
        }
        true
    }
    abi::OutputEvents { ctx: from_ref(ears).cast_mut().cast(), try_push: Some(push) }
}
/// What the product tells us
struct Ears {
    heard: Heard,
    post: Post,
}

// ---- The plug-in -------------------------------------------------------------

/// The range of a knob as the host sees it
struct Range {
    min: f64,
    max: f64,
    cookie: *mut c_void,
}

struct ClapPlugin<'a> {
    plugin: NonNull<abi::Plugin>,
    ports: Option<&'a abi::AudioPorts>,
    layouts: Option<&'a abi::ConfigurablePorts>,
    params: Option<&'a abi::Params>,
    state: Option<&'a abi::State>,
    latency: Option<&'a abi::Samples>,
    tail: Option<&'a abi::Samples>,
    render: Option<&'a abi::Render>,
    face: Face,
    ranges: Vec<Range>,
    events: Vec<Event>,
    ears: Ears,
    asked: Fixed<Asked>,
    _host: Fixed<abi::Host>,
    active: bool,
    rate: f64,
}

impl<'a> ClapPlugin<'a> {
    fn new(factory: &'a abi::PluginFactory, index: u32) -> Done<Self> {
        let asked = Fixed::new(Asked::default());
        let host = Fixed::new(abi::Host {
            version: abi::VERSION,
            data: asked.as_ptr().cast(),
            name: c"volund-temper".as_ptr(),
            vendor: c"VOLUND".as_ptr(),
            url: c"".as_ptr(),
            host_version: c"1".as_ptr(),
            get_extension: Some(extension),
            request_restart: Some(request_restart),
            request_process: Some(ignore),
            request_callback: Some(request_callback),
        });
        let made = {
            let _call = Call::new();
            // SAFETY: the table exists until the file of the plug-in is closed. host outlives the plug-in
            unsafe {
                let about = (factory.descriptor)(factory, index);
                if about.is_null() { null() } else { (factory.create)(factory, host.as_ptr(), (*about).id) }
            }
        };
        let Some(plugin) = NonNull::new(made.cast_mut()) else { return refused("create_plugin") };
        // SAFETY: just made, and not destroyed yet
        let own = unsafe { plugin.as_ref() };
        if !call!(plugin, own => init()) {
            call!(plugin, own => destroy());
            return refused("init");
        }
        let [inspector, history] = [INSPECTOR, HISTORY].map(|name| CString::new(name).expect("there is no 0 inside"));
        let mut it = ClapPlugin {
            ports: find(plugin, abi::AUDIO_PORTS),
            layouts: find(plugin, abi::CONFIGURABLE_PORTS),
            params: find(plugin, abi::PARAMS),
            state: find(plugin, abi::STATE),
            latency: find(plugin, abi::LATENCY),
            tail: find(plugin, abi::TAIL),
            render: find(plugin, abi::RENDER),
            face: Face { inspector: find::<Inspector>(plugin, &inspector).map(NonNull::from), history: find::<History>(plugin, &history).map(NonNull::from), ..Face::default() },
            ranges: Vec::new(),
            events: Vec::new(),
            ears: Ears { heard: Heard::new(&[]), post: Post::new() },
            plugin,
            asked,
            _host: host,
            active: false,
            rate: 48000.0,
        };
        it.read_ports()?;
        it.read_params()?;
        Ok(it)
    }

    fn own(&self) -> &abi::Plugin {
        // SAFETY: only drop() destroys it
        unsafe { self.plugin.as_ref() }
    }

    fn read_ports(&mut self) -> Done<()> {
        let channels = |index: u32, input: bool| {
            let ports = self.ports.filter(|ports| index < call!(self.plugin, ports => count(input)))?;
            let mut info = MaybeUninit::<abi::PortInfo>::zeroed();
            // SAFETY: if it is true, it has been written. It was all 0 before, so the value is valid even if something was left out
            call!(self.plugin, ports => get(index, input, info.as_mut_ptr())).then(|| unsafe { info.assume_init() }.channels as usize)
        };
        let [mut main, back, side] = [(0, false), (0, true), (1, true)].map(|(index, input)| channels(index, input).unwrap_or(0));
        let [notes, sends] = [true, false].map(|input| find::<abi::NotePorts>(self.plugin, abi::NOTE_PORTS).is_some_and(|ports| call!(self.plugin, ports => count(input)) > 0));
        let count = |input: bool| self.ports.map_or(0, |ports| call!(self.plugin, ports => count(input)) as usize);
        let [more_outs, more_sides] = [(false, 1), (true, 2)].map(|(input, first)| (first..count(input)).map(|i| channels(i as u32, input)).collect::<Vec<_>>());
        if more_outs.iter().chain(&more_sides).any(|n| *n != Some(main)) {
            return refused("audio-ports");
        }
        (self.face.more_outs, self.face.more_sides) = (more_outs.len(), more_sides.len());
        self.face.outputs = main;
        if main == 0 && notes && sends {
            main = CHANNELS; // there is no sound at all. The checks look at a silent one
        }
        if !(1..=CHANNELS).contains(&main) || !(back == main || back == 0 && notes) || side > CHANNELS {
            return refused("audio-ports");
        }
        (self.face.channels, self.face.inputs, self.face.notes, self.face.sends, self.face.side_channels) = (main, back, notes, sends, side);
        Ok(())
    }
    fn read_params(&mut self) -> Done<()> {
        let Some(params) = self.params else { return Ok(()) };
        for i in 0..call!(self.plugin, params => count()) {
            let mut info = MaybeUninit::<abi::ParamInfo>::zeroed();
            if !call!(self.plugin, params => info(i, info.as_mut_ptr())) {
                return refused("params.get_info");
            }
            // SAFETY: it has been written. It was all 0 before, so the value is valid even if something was left out
            let info = unsafe { info.assume_init() };
            let has = |flag| info.flags & flag != 0;
            self.face.params.push(Param {
                id: info.id,
                name: read_text(&info.name),
                steps: if has(abi::PARAM_IS_STEPPED) { (info.max - info.min) as usize + 1 } else { 0 },
                initial: 0.0,
                automate: has(abi::PARAM_IS_AUTOMATABLE),
                bypass: has(abi::PARAM_IS_BYPASS),
                read_only: has(abi::PARAM_IS_READONLY),
            });
            self.ranges.push(Range { min: info.min, max: info.max, cookie: info.cookie });
            self.face.params[i as usize].initial = self.position(i as usize, info.default);
        }
        self.ears.heard = Heard::new(&self.face.params);
        Ok(())
    }

    fn plain(&self, param: usize, value: f64) -> f64 {
        let Range { min, max, .. } = self.ranges[param];
        let x = min + value * (max - min);
        if self.face.params[param].steps > 0 { x.round() } else { x }
    }
    fn position(&self, param: usize, x: f64) -> f64 {
        let Range { min, max, .. } = self.ranges[param];
        if max > min { (x - min) / (max - min) } else { 0.0 }
    }
    fn fill(&mut self, points: &[Point]) {
        self.events.clear();
        for point in points {
            let event = abi::ParamValue {
                header: header::<abi::ParamValue>(point.time, abi::PARAM_VALUE),
                param: self.face.params[point.param].id,
                cookie: self.ranges[point.param].cookie,
                note: -1,
                port: -1,
                channel: -1,
                key: -1,
                value: self.plain(point.param, point.value),
            };
            self.events.push(Event::Param(event));
        }
    }
    fn add_keys(&mut self, keys: &[Key]) {
        for key in keys {
            if let Some(finger) = key.finger {
                let (what, value) = match finger {
                    Finger::Bend => (abi::TUNING, key.force.into()),
                    Finger::Press => (abi::PRESSURE, key.force.into()),
                    Finger::Slide => (abi::BRIGHTNESS, f64::from(key.force) * 0.5 + 0.5),
                };
                let header = header::<abi::Expression>(key.time, abi::NOTE_EXPRESSION);
                self.events.push(Event::Move(abi::Expression { header, what, note: -1, port: 0, channel: 0, key: key.key.into(), value }));
                continue;
            }
            let on = key.force > 0.0;
            self.events.push(Event::Note(abi::NoteEvent {
                header: header::<abi::NoteEvent>(key.time, if on { abi::NOTE_ON } else { abi::NOTE_OFF }),
                note: -1,
                port: 0,
                channel: 0,
                key: key.key.into(),
                velocity: key.force.into(),
            }));
        }
        self.events.sort_by_key(|event| event.header().time); // at the same time, knobs come first
    }
}

/// The table of an extension. None if there is none
fn find<'a, T>(plugin: NonNull<abi::Plugin>, id: &CStr) -> Option<&'a T> {
    // SAFETY: the plug-in has not been destroyed yet. By the rules, the table does not change until the plug-in is gone
    unsafe {
        let _call = Call::new();
        (plugin.as_ref().get_extension)(plugin.as_ptr(), id.as_ptr()).cast::<T>().as_ref()
    }
}

impl Plugin for ClapPlugin<'_> {
    fn face(&self) -> &Face {
        &self.face
    }
    fn draws_lines(&self) -> bool {
        false
    }

    fn layout(&mut self, channels: usize, side_channels: usize, _: bool) -> Done<bool> {
        let now = (self.face.channels, self.face.side_channels);
        if now != (channels, side_channels) {
            let port = |input, index, n| {
                let kind = if n == 2 { abi::STEREO } else { abi::MONO };
                abi::PortRequest { input, index, channels: n as u32, kind: kind.as_ptr(), details: null() }
            };
            let mut wanted = vec![port(false, 0, channels)];
            wanted.extend((self.face.inputs > 0).then(|| port(true, 0, channels)));
            wanted.extend((now.1 > 0).then(|| port(true, 1, side_channels)));
            wanted.extend((0..self.face.more_sides).map(|i| port(true, i as u32 + 2, channels)));
            wanted.extend((0..self.face.more_outs).map(|i| port(false, i as u32 + 1, channels)));
            if !self.layouts.is_some_and(|layouts| call!(self.plugin, layouts => apply(wanted.as_ptr(), wanted.len() as u32))) {
                return Ok(false);
            }
        }
        self.read_ports()?;
        Ok((self.face.channels, self.face.side_channels) == (channels, side_channels))
    }

    fn plug(&mut self, outs: u32, sides: u32) {
        self.face.plugged = [outs, sides];
    }
    fn set(&mut self, values: &[f64]) {
        let all = values.iter().enumerate().map(|(param, value)| Point { time: 0, param, value: *value });
        let points: Vec<_> = all.filter(|point| !self.face.params[point.param].read_only).collect();
        self.fill(&points);
        if let Some(params) = self.params {
            call!(self.plugin, params => flush(&sender(&self.events), &receiver(&self.ears)));
        }
    }

    fn start(&mut self, rate: f64, max_frames: usize, offline: bool) -> bool {
        self.rate = rate;
        if let Some(render) = self.render {
            call!(self.plugin, render => set(if offline { abi::RENDER_OFFLINE } else { abi::RENDER_REALTIME }));
        }
        self.active = call!(self.plugin, self.own() => activate(rate, 1, max_frames as u32));
        self.active && call!(Call::audio(), self.plugin, self.own() => start_processing())
    }
    fn stop(&mut self) {
        if std::mem::take(&mut self.active) {
            call!(Call::audio(), self.plugin, self.own() => stop_processing());
            call!(self.plugin, self.own() => deactivate());
        }
    }
    fn reset(&mut self) {
        call!(Call::audio(), self.plugin, self.own() => reset());
    }

    fn process(&mut self, block: Block) -> Done<()> {
        let Block { frames, input, side, output, more_sides, more_outs, points, keys, transport: t } = block;
        let playing = if t.playing { abi::IS_PLAYING } else { 0 };
        let transport = abi::Transport {
            header: header::<abi::Transport>(0, abi::TRANSPORT),
            flags: abi::HAS_TEMPO | abi::HAS_BEATS | abi::HAS_SECONDS | abi::HAS_METER | playing,
            song_beats: fixed_point(t.beat),
            song_seconds: fixed_point(t.sample as f64 / self.rate),
            tempo: t.tempo,
            tempo_step: 0.0,
            loop_start_beats: 0,
            loop_end_beats: 0,
            loop_start_seconds: 0,
            loop_end_seconds: 0,
            bar_start: fixed_point(t.bar),
            bar_number: 0,
            numerator: t.numerator as u16,
            denominator: t.denominator as u16,
        };
        self.fill(points);
        self.add_keys(keys);
        self.ears.post.begin(frames);
        let Face { channels, inputs: own, outputs: outs, side_channels, .. } = self.face;
        let bus = |to: &mut [*mut f32; CHANNELS], channels: usize| {
            abi::AudioBuffer { data32: to.as_mut_ptr(), data64: null_mut(), channels: channels as u32, latency: 0, constant_mask: 0 }
        };
        let (mut main, mut key, mut out) = (places(input, channels), places(side.unwrap_or_default(), side_channels), output.map(<[f32]>::as_mut_ptr));
        // one that is not connected has no channels
        let bus_or_none = |to: &mut [*mut f32; CHANNELS], is_on: bool, channels: usize| if is_on { bus(to, channels) } else { abi::AudioBuffer { data32: null_mut(), ..bus(to, 0) } };
        let mut more_keys: Vec<_> = more_sides.iter().map(|side| places(side.unwrap_or_default(), channels)).collect();
        let mut inputs = vec![bus(&mut main, channels), bus_or_none(&mut key, side.is_some(), side_channels)];
        inputs.extend(more_keys.iter_mut().zip(&more_sides).map(|(to, side)| bus_or_none(to, side.is_some(), channels)));
        let mut more_outs: Vec<_> = more_outs.into_iter().map(|out| (out.is_some(), out.unwrap_or_default().map(<[f32]>::as_mut_ptr))).collect();
        let mut outputs = vec![bus(&mut out, channels)];
        outputs.extend(more_outs.iter_mut().map(|(is_on, out)| bus_or_none(out, *is_on, channels)));
        let (in_events, out_events) = (sender(&self.events), receiver(&self.ears));
        let process = abi::Process {
            steady_time: -1,
            frames: frames as u32,
            transport: &transport,
            inputs: inputs.as_ptr(),
            outputs: if outs > 0 { outputs.as_mut_ptr() } else { null_mut() },
            input_count: u32::from(own > 0) + u32::from(side_channels > 0) + self.face.more_sides as u32,
            output_count: if outs > 0 { outputs.len() as u32 } else { 0 },
            in_events: &in_events,
            out_events: &out_events,
        };
        match call!(Call::audio(), self.plugin, self.own() => process(&process)) {
            abi::PROCESS_ERROR => Err(self.face.broke()),
            _ => Ok(()),
        }
    }

    fn latency(&self) -> usize {
        self.latency.map_or(0, |latency| call!(self.plugin, latency => get()) as usize)
    }
    fn tail(&self) -> u32 {
        let samples = self.tail.map_or(0, |tail| call!(self.plugin, tail => get()));
        if samples < i32::MAX as u32 { samples } else { ENDLESS }
    }

    fn value(&self, param: usize) -> f64 {
        let mut x = self.ranges[param].min;
        if let Some(params) = self.params {
            call!(self.plugin, params => value(self.face.params[param].id, &mut x));
        }
        self.position(param, x)
    }
    fn text(&self, param: usize, value: f64) -> String {
        let mut text = [0 as c_char; 256];
        let (id, x) = (self.face.params[param].id, self.plain(param, value));
        let made = self.params.is_some_and(|params| call!(self.plugin, params => to_text(id, x, text.as_mut_ptr(), text.len() as u32)));
        if made { read_text(&text) } else { String::new() }
    }
    fn parse(&self, param: usize, text: &str) -> Option<f64> {
        let (params, text) = (self.params?, CString::new(text).ok()?);
        let mut x = 0.0;
        call!(self.plugin, params => from_text(self.face.params[param].id, text.as_ptr(), &mut x)).then(|| self.position(param, x))
    }

    fn save(&self) -> Option<Vec<u8>> {
        unsafe extern "C" fn write(stream: *const abi::OutStream, from: *const c_void, size: u64) -> i64 {
            if size > 0 {
                // SAFETY: as written above. size bytes can be read from from
                unsafe { (*(*stream).ctx.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(from.cast(), size as usize)) };
            }
            size as i64
        }
        let mut data = Vec::<u8>::new();
        let stream = abi::OutStream { ctx: (&raw mut data).cast(), write: Some(write) };
        call!(self.plugin, self.state? => save(&stream)).then_some(data)
    }
    fn load(&mut self, data: &[u8], piece: usize) -> bool {
        struct Reader<'a> {
            left: &'a [u8],
            piece: usize,
        }
        unsafe extern "C" fn read(stream: *const abi::InStream, to: *mut c_void, size: u64) -> i64 {
            // SAFETY: as written above. size bytes can be written to to
            unsafe {
                let reader = &mut *(*stream).ctx.cast::<Reader>();
                let (now, left) = reader.left.split_at(reader.left.len().min(reader.piece).min(size as usize));
                to.cast::<u8>().copy_from_nonoverlapping(now.as_ptr(), now.len());
                reader.left = left;
                now.len() as i64
            }
        }
        let mut reader = Reader { left: data, piece };
        let stream = abi::InStream { ctx: (&raw mut reader).cast(), read: Some(read) };
        let went = self.state.is_some_and(|state| call!(self.plugin, state => load(&stream)));
        lend(&self.face, false);
        went
    }

    fn take_sent(&mut self) -> Vec<Letter> {
        self.ears.post.take()
    }
    fn take_restart(&self) -> bool {
        self.asked.restart.swap(false, Relaxed)
    }
    fn take_complaint(&self) -> bool {
        if self.asked.callback.swap(false, Relaxed) {
            call!(self.plugin, self.own() => on_main_thread());
        }
        self.asked.complaint.swap(false, Relaxed)
    }
    fn wrote(&self, param: usize) -> bool {
        self.ears.heard.wrote(param)
    }
}
impl Drop for ClapPlugin<'_> {
    fn drop(&mut self) {
        self.stop();
        call!(self.plugin, self.own() => destroy());
    }
}

/// The place of each channel. null for a channel that does not exist
pub fn places(from: [&[f32]; CHANNELS], channels: usize) -> [*mut f32; CHANNELS] {
    std::array::from_fn(|c| if c < channels { from[c].as_ptr().cast_mut() } else { null_mut() })
}

// ---- The file ----------------------------------------------------------------

struct ClapModule {
    entry: NonNull<abi::Entry>,
    factory: NonNull<abi::PluginFactory>,
    index: u32, // of the product in the list
    _library: Library, // closed last
}
impl Module for ClapModule {
    fn create(&self) -> Done<Box<dyn Plugin + '_>> {
        // SAFETY: it exists until the file is closed
        Ok(Box::new(ClapPlugin::new(unsafe { self.factory.as_ref() }, self.index)?))
    }
}
impl Drop for ClapModule {
    fn drop(&mut self) {
        // SAFETY: called only once, after init()
        unsafe { (self.entry.as_ref().deinit)() };
    }
}

pub fn open(path: &Path, which: &Which) -> Done<Box<dyn Module>> {
    let library = Library::open(path)?;
    // SAFETY: by the rules of CLAP, this name points to an Entry
    let entry = unsafe { library.find::<*mut abi::Entry>(c"clap_entry") }.and_then(NonNull::new);
    let (Some(entry), Ok(path)) = (entry, CString::new(path.as_os_str().as_encoded_bytes())) else { return refused("clap_entry") };
    // SAFETY: the file is still open. The text ends with a 0
    let factory = unsafe {
        if !(entry.as_ref().init)(path.as_ptr()) {
            return refused("clap_entry");
        }
        (entry.as_ref().get_factory)(abi::PLUGIN_FACTORY.as_ptr())
    };
    match NonNull::new(factory.cast_mut().cast()) {
        Some(factory) => {
            let mut it = ClapModule { entry, factory, index: 0, _library: library };
            // SAFETY: the list exists until the file is closed, and the text of an id ends with a 0
            let found = unsafe {
                let list: &abi::PluginFactory = factory.as_ref();
                let is_it = |i: &u32| (list.descriptor)(list, *i).as_ref().is_some_and(|about| !about.id.is_null() && CStr::from_ptr(about.id).to_bytes() == which.id.as_bytes());
                let count = (list.count)(list);
                if count > 1 { (0..count).find(is_it) } else { Some(0) }
            };
            let Some(index) = found else { return refused(&which.id) };
            it.index = index;
            Ok(Box::new(it))
        }
        None => {
            // SAFETY: called only once, after init()
            unsafe { (entry.as_ref().deinit)() };
            refused("get_factory")
        }
    }
}
