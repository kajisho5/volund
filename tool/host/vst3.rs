//! Opens a .vst3 and runs it. Looks only at those in which the audio side and the parameter side are one object

use super::bench::Which;
use super::clap::places;
use super::library::Library;
use super::plugin::{Block, Done, Face, Finger, Fixed, Heard, Key, Letter, Module, Param, Plugin, Point, Post, CHANNELS, lend, read_text, refused};
use super::watch::Call;
use abi::{Answer, Object};
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_void};
use std::mem::MaybeUninit;
use std::path::Path;
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use volund::glue::abi::{HISTORY, INSPECTOR, vst3 as abi};

/// Calls a function of an object. The very first argument watches while the call runs
macro_rules! call {
    ($guard:expr, $object:expr => $($name:ident).+($($arg:expr),*)) => {{
        let object = $object;
        let _call = $guard;
        // SAFETY: the object exists until release() is called. What is passed exists until the call is over
        unsafe { ((*(*object).table).$($name).+)(object.cast(), $($arg),*) }
    }};
    ($object:expr => $($name:ident).+($($arg:expr),*)) => { call!(Call::new(), $object => $($name).+($($arg),*)) };
}
/// Has an answer written. None if it was refused. For every type, all 0 is a valid value
fn ask<T>(get: impl FnOnce(*mut T) -> Answer) -> Option<T> {
    let mut to = MaybeUninit::zeroed();
    // SAFETY: it has been written. Even if something was left out, it was all 0 before
    (get(to.as_mut_ptr()) == Answer::OK).then(|| unsafe { to.assume_init() })
}

// ---- The parts of the host ---------------------------------------------------

/// All of them outlive the plug-in, so references are not counted
#[repr(C)]
struct Piece<T: 'static, D> {
    table: &'static T,
    id: abi::Id,
    data: D,
}
impl<T, D> Piece<T, D> {
    const UNKNOWN: abi::Unknown = abi::Unknown { query: Self::query, add_ref: Self::count, release: Self::count };

    fn of(table: &'static T, id: abi::Id, data: D) -> Fixed<Self> {
        Fixed::new(Piece { table, id, data })
    }
    /// # Safety
    /// `this` is one that `object()` returned
    unsafe fn at<'a>(this: *mut c_void) -> &'a Self {
        // SAFETY: as the caller promised
        unsafe { &*this.cast() }
    }
    unsafe extern "system" fn query(this: *mut c_void, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
        // SAFETY: correct ones passed by the plug-in
        unsafe {
            let known = [abi::UNKNOWN, Self::at(this).id].contains(&*id);
            to.write(if known { this } else { null_mut() });
            if known { Answer::OK } else { Answer::NO_INTERFACE }
        }
    }
    unsafe extern "system" fn count(_: *mut c_void) -> u32 {
        1
    }
}
impl<T, D> Fixed<Piece<T, D>> {
    fn object(&self) -> *mut Object<T> {
        self.as_ptr().cast()
    }
}

/// The host itself
type Host = Piece<abi::Application, ()>;
fn host() -> Fixed<Host> {
    // SAFETY (every extern from here down): this was made by the same function. The others are correct ones passed by the plug-in
    unsafe extern "system" fn name(_: *mut c_void, to: *mut [u16; 128]) -> Answer {
        // SAFETY: as written above
        unsafe { to.write(wide("volund-temper")) };
        Answer::OK
    }
    unsafe extern "system" fn create(_: *mut c_void, _: *const abi::Id, _: *const abi::Id, _: *mut *mut c_void) -> Answer {
        Answer::NOT_IMPLEMENTED
    }
    static TABLE: abi::Application = abi::Application { unknown: Host::UNKNOWN, name, create };
    Host::of(&TABLE, abi::APPLICATION, ())
}

/// Becomes true when a restart is asked for
type Handler = Piece<abi::Handler, AtomicBool>;
fn handler() -> Fixed<Handler> {
    unsafe extern "system" fn edit(_: *mut c_void, _: u32) -> Answer {
        Answer::OK
    }
    unsafe extern "system" fn perform(_: *mut c_void, _: u32, _: f64) -> Answer {
        Answer::OK
    }
    unsafe extern "system" fn restart(this: *mut c_void, flags: i32) -> Answer {
        if flags & (abi::LATENCY_CHANGED | abi::RELOAD_COMPONENT | abi::IO_CHANGED) != 0 {
            // SAFETY: as written above
            unsafe { Handler::at(this) }.data.store(true, Relaxed);
        }
        Answer::OK
    }
    static TABLE: abi::Handler = abi::Handler { unknown: Handler::UNKNOWN, begin_edit: edit, perform_edit: perform, end_edit: edit, restart };
    Handler::of(&TABLE, abi::HANDLER, AtomicBool::new(false))
}

/// Reading and writing saved data
struct Bytes {
    data: RefCell<Vec<u8>>,
    piece: usize, // the most that is passed at one time
    at: Cell<usize>,
}
type Stream = Piece<abi::Stream, Bytes>;
fn stream(data: Vec<u8>, piece: usize) -> Fixed<Stream> {
    unsafe extern "system" fn read(this: *mut c_void, to: *mut c_void, size: i32, done: *mut i32) -> Answer {
        // SAFETY: as written above. size bytes can be written to to
        unsafe {
            let Bytes { data, piece, at } = &Stream::at(this).data;
            let data = data.borrow();
            let left = &data[at.get()..];
            let n = left.len().min(*piece).min(size.max(0) as usize);
            to.cast::<u8>().copy_from_nonoverlapping(left.as_ptr(), n);
            at.set(at.get() + n);
            if let Some(done) = done.as_mut() {
                *done = n as i32;
            }
        }
        Answer::OK
    }
    unsafe extern "system" fn write(this: *mut c_void, from: *mut c_void, size: i32, done: *mut i32) -> Answer {
        // SAFETY: as written above. size bytes can be read from from
        unsafe {
            let Bytes { data, at, .. } = &Stream::at(this).data;
            let mut data = data.borrow_mut();
            if size > 0 {
                data.extend_from_slice(std::slice::from_raw_parts(from.cast(), size as usize));
            }
            at.set(data.len());
            if let Some(done) = done.as_mut() {
                *done = size.max(0);
            }
        }
        Answer::OK
    }
    unsafe extern "system" fn seek(this: *mut c_void, to: i64, mode: i32, result: *mut i64) -> Answer {
        // SAFETY: as written above
        unsafe {
            let Bytes { data, at, .. } = &Stream::at(this).data;
            let end = data.borrow().len() as i64;
            let base = match mode {
                abi::SEEK_SET => 0,
                abi::SEEK_CURRENT => at.get() as i64,
                _ => end,
            };
            at.set(base.saturating_add(to).clamp(0, end) as usize);
            tell(this, result)
        }
    }
    unsafe extern "system" fn tell(this: *mut c_void, to: *mut i64) -> Answer {
        // SAFETY: as written above
        unsafe {
            if let Some(to) = to.as_mut() {
                *to = Stream::at(this).data.at.get() as i64;
            }
        }
        Answer::OK
    }
    static TABLE: abi::Stream = abi::Stream { unknown: Stream::UNKNOWN, read, write, seek, tell };
    Stream::of(&TABLE, abi::STREAM, Bytes { data: data.into(), piece, at: Cell::new(0) })
}

/// The list of points of one knob
struct Line {
    param: u32,
    points: RefCell<Vec<Point>>,
}
type Queue = Piece<abi::Queue, Line>;
fn queue(param: u32) -> Fixed<Queue> {
    unsafe extern "system" fn param_of(this: *mut c_void) -> u32 {
        // SAFETY: as written above
        unsafe { Queue::at(this) }.data.param
    }
    unsafe extern "system" fn count(this: *mut c_void) -> i32 {
        // SAFETY: as written above
        unsafe { Queue::at(this) }.data.points.borrow().len() as i32
    }
    unsafe extern "system" fn get(this: *mut c_void, i: i32, time: *mut i32, value: *mut f64) -> Answer {
        // SAFETY: as written above
        unsafe {
            let points = Queue::at(this).data.points.borrow();
            let Some(point) = usize::try_from(i).ok().and_then(|i| points.get(i)) else { return Answer::INVALID };
            time.write(point.time as i32);
            value.write(point.value);
        }
        Answer::OK
    }
    /// A value that comes from the plug-in. The checks do not use it
    unsafe extern "system" fn add(_: *mut c_void, _: i32, _: f64, index: *mut i32) -> Answer {
        // SAFETY: as written above
        if let Some(index) = unsafe { index.as_mut() } {
            *index = 0;
        }
        Answer::OK
    }
    static TABLE: abi::Queue = abi::Queue { unknown: Queue::UNKNOWN, param: param_of, count, get, add };
    Queue::of(&TABLE, abi::QUEUE, Line { param, points: RefCell::default() })
}

/// All the changes of the knobs in one block. One object does both the delivering and the receiving
struct Moved {
    queues: Vec<Fixed<Queue>>, // in the same order as the knobs
    used: RefCell<Vec<usize>>, // those of them that have points
    sink: Fixed<Queue>,        // where values from the plug-in go
    heard: Heard,
}
impl Moved {
    fn clear(&self) {
        self.used.borrow_mut().drain(..).for_each(|param| self.queues[param].data.points.borrow_mut().clear());
    }
    fn push(&self, point: Point) {
        let mut points = self.queues[point.param].data.points.borrow_mut();
        if points.is_empty() {
            self.used.borrow_mut().push(point.param);
        }
        points.push(point);
    }
}
type Changes = Piece<abi::Changes, Moved>;
fn changes(params: &[Param]) -> Fixed<Changes> {
    unsafe extern "system" fn count(this: *mut c_void) -> i32 {
        // SAFETY: as written above
        unsafe { Changes::at(this) }.data.used.borrow().len() as i32
    }
    unsafe extern "system" fn get(this: *mut c_void, i: i32) -> *mut Object<abi::Queue> {
        // SAFETY: as written above
        let Moved { queues, used, .. } = &unsafe { Changes::at(this) }.data;
        usize::try_from(i).ok().and_then(|i| used.borrow().get(i).copied()).map_or(null_mut(), |param| queues[param].object())
    }
    unsafe extern "system" fn add(this: *mut c_void, param: *const u32, index: *mut i32) -> *mut Object<abi::Queue> {
        // SAFETY: as written above
        unsafe {
            let Moved { heard, sink, .. } = &Changes::at(this).data;
            heard.note(*param);
            if let Some(index) = index.as_mut() {
                *index = 0;
            }
            sink.object()
        }
    }
    static TABLE: abi::Changes = abi::Changes { unknown: Changes::UNKNOWN, count, get, add };
    let queues = params.iter().map(|p| queue(p.id)).collect();
    Changes::of(&TABLE, abi::CHANGES, Moved { queues, used: RefCell::default(), sink: queue(0), heard: Heard::new(params) })
}

/// The notes to deliver in one block
type Events = Piece<abi::Events, RefCell<Vec<Key>>>;
fn events() -> Fixed<Events> {
    unsafe extern "system" fn count(this: *mut c_void) -> i32 {
        // SAFETY: as written above
        unsafe { Events::at(this) }.data.borrow().len() as i32
    }
    unsafe extern "system" fn get(this: *mut c_void, i: i32, to: *mut abi::Event) -> Answer {
        // SAFETY: as written above
        unsafe {
            let Some(key) = usize::try_from(i).ok().and_then(|i| Events::at(this).data.borrow().get(i).copied()) else { return Answer::INVALID };
            // the number of a note is that of its key
            let event = match key.finger {
                None if key.force > 0.0 => abi::Event { kind: abi::NOTE_ON, key: key.key.into(), b: key.force, rest: [0, key.key.into(), 0], ..abi::Event::default() },
                None => abi::Event { kind: abi::NOTE_OFF, key: key.key.into(), ..abi::Event::default() },
                Some(Finger::Bend) => abi::Event::of_note(abi::TUNING, key.key.into(), f64::from(key.force) / 240.0 + 0.5),
                Some(Finger::Press) => abi::Event::of_note(abi::PRESSURE, key.key.into(), key.force.into()),
                Some(Finger::Slide) => abi::Event::of_note(abi::BRIGHTNESS, key.key.into(), f64::from(key.force) * 0.5 + 0.5),
            };
            to.write(abi::Event { time: key.time as i32, ..event });
        }
        Answer::OK
    }
    unsafe extern "system" fn add(_: *mut c_void, _: *mut abi::Event) -> Answer {
        Answer::OK
    }
    static TABLE: abi::Events = abi::Events { unknown: Events::UNKNOWN, count, get, add };
    Events::of(&TABLE, abi::EVENTS, RefCell::default())
}

/// Where the notes that the product sends arrive
type Sent = Piece<abi::Events, Post>;
fn sent() -> Fixed<Sent> {
    unsafe extern "system" fn count(_: *mut c_void) -> i32 {
        0
    }
    unsafe extern "system" fn get(_: *mut c_void, _: i32, _: *mut abi::Event) -> Answer {
        Answer::INVALID
    }
    unsafe extern "system" fn add(this: *mut c_void, from: *mut abi::Event) -> Answer {
        // SAFETY: as written above
        let (it, e) = unsafe { (&Sent::at(this).data, *from) };
        if e.kind == abi::NOTE_ON || e.kind == abi::NOTE_OFF {
            it.put(e.time.into(), e.channel, e.key, (e.kind == abi::NOTE_ON).then_some(e.b));
        }
        Answer::OK
    }
    static TABLE: abi::Events = abi::Events { unknown: Sent::UNKNOWN, count, get, add };
    Sent::of(&TABLE, abi::EVENTS, Post::new())
}

/// Text with a 0 at the end. What does not fit is cut off
fn wide(text: &str) -> [u16; 128] {
    let mut to = [0; 128];
    to[..127].iter_mut().zip(text.encode_utf16()).for_each(|(to, x)| *to = x);
    to
}
fn read_wide(from: &[u16]) -> String {
    String::from_utf16_lossy(from.split(|x| *x == 0).next().unwrap_or_default())
}

// ---- The plug-in -------------------------------------------------------------

struct Vst3Plugin {
    component: *mut Object<abi::Component>,
    processor: *mut Object<abi::Processor>,
    controller: *mut Object<abi::Controller>,
    face: Face,
    waiting: Vec<Point>, // the values put in with set(). They reach the audio side in the next process()
    mode: i32,
    rate: f64,
    active: bool,
    changes: Fixed<Changes>,
    events: Fixed<Events>,
    sent: Fixed<Sent>,
    handler: Fixed<Handler>,
    _host: Fixed<Host>,
}

/// Another interface of the same object
fn query<T, U>(from: *mut Object<T>, id: &abi::Id) -> Option<*mut Object<U>> {
    let from = from.cast::<Object<abi::Unknown>>(); // every object has the 3 of Unknown at the start of its table
    ask(|to| call!(from => query(id, to))).filter(|to: &*mut c_void| !to.is_null()).map(<*mut c_void>::cast)
}

impl Vst3Plugin {
    fn new(factory: *mut Object<abi::Factory>, class: &abi::Id) -> Done<Self> {
        let made = ask(|to| call!(factory => create(class, &abi::COMPONENT, to))).filter(|to: &*mut c_void| !to.is_null());
        let Some(component) = made.map(<*mut c_void>::cast::<Object<abi::Component>>) else { return refused("createInstance") };
        let host = host();
        if call!(component => base.initialize(host.object().cast())) != Answer::OK {
            return refused("initialize");
        }
        let (Some(processor), Some(controller)) = (query(component, &abi::PROCESSOR), query::<_, abi::Controller>(component, &abi::CONTROLLER)) else {
            return refused("IAudioProcessor / IEditController");
        };
        let inspector = query::<_, abi::Inspect>(component, INSPECTOR).and_then(|ours| {
            let inspector = call!(ours => inspector());
            call!(ours => unknown.release()); // can be used as long as component exists
            NonNull::new(inspector.cast_mut())
        });
        let history = query::<_, abi::Past>(component, HISTORY).and_then(|past| {
            let history = call!(past => history());
            call!(past => unknown.release()); // the same
            NonNull::new(history.cast_mut())
        });
        let handler = handler();
        call!(controller => set_handler(handler.object()));
        let mut it = Vst3Plugin {
            component,
            processor,
            controller,
            face: Face { inspector, history, ..Face::default() },
            waiting: Vec::new(),
            mode: abi::REALTIME,
            rate: 48000.0,
            active: false,
            changes: changes(&[]),
            events: events(),
            sent: sent(),
            handler,
            _host: host,
        };
        it.read_buses()?;
        it.connect(true);
        it.read_params()?;
        Ok(it)
    }

    fn connect(&self, side: bool) {
        for direction in [abi::INPUT, abi::OUTPUT] {
            call!(self.component => activate_bus(abi::AUDIO, direction, 0, 1));
        }
        if call!(self.component => bus_count(abi::EVENT, abi::INPUT)) > 0 {
            call!(self.component => activate_bus(abi::EVENT, abi::INPUT, 0, 1));
        }
        if call!(self.component => bus_count(abi::EVENT, abi::OUTPUT)) > 0 {
            call!(self.component => activate_bus(abi::EVENT, abi::OUTPUT, 0, 1));
        }
        if call!(self.component => bus_count(abi::AUDIO, abi::INPUT)) > 1 {
            call!(self.component => activate_bus(abi::AUDIO, abi::INPUT, 1, side.into()));
        }
        for i in 0..self.face.more_sides {
            call!(self.component => activate_bus(abi::AUDIO, abi::INPUT, i as i32 + 2, (side && self.face.plugged[1] >> i & 1 != 0).into()));
        }
        for i in 0..self.face.more_outs {
            call!(self.component => activate_bus(abi::AUDIO, abi::OUTPUT, i as i32 + 1, (self.face.plugged[0] >> i & 1) as u8));
        }
    }
    fn read_buses(&mut self) -> Done<()> {
        let count = |direction| call!(self.component => bus_count(abi::AUDIO, direction));
        let channels = |(direction, i)| {
            let bus = (i < count(direction)).then(|| ask::<abi::BusInfo>(|to| call!(self.component => bus_info(abi::AUDIO, direction, i, to)))).flatten();
            bus.map_or(0, |bus| bus.channels.max(0) as usize)
        };
        let [main, back, side] = [(abi::OUTPUT, 0), (abi::INPUT, 0), (abi::INPUT, 1)].map(channels);
        let more = [(abi::OUTPUT, 1), (abi::INPUT, 2)].map(|(direction, first)| (first..count(direction)).map(|i| channels((direction, i))).collect::<Vec<_>>());
        if more.iter().flatten().any(|n| *n != main) {
            return refused("getBusInfo");
        }
        (self.face.more_outs, self.face.more_sides) = (more[0].len(), more[1].len());
        let [notes, sends] = [abi::INPUT, abi::OUTPUT].map(|direction| call!(self.component => bus_count(abi::EVENT, direction)) > 0);
        if !(1..=CHANNELS).contains(&main) || !(back == main || back == 0 && notes) || side > CHANNELS {
            return refused("getBusInfo");
        }
        (self.face.channels, self.face.inputs, self.face.outputs, self.face.notes, self.face.sends, self.face.side_channels) = (main, back, main, notes, sends, side);
        Ok(())
    }
    fn read_params(&mut self) -> Done<()> {
        for i in 0..call!(self.controller => param_count()) {
            let Some(info) = ask::<abi::ParamInfo>(|to| call!(self.controller => param_info(i, to))) else { return refused("getParameterInfo") };
            if info.flags & abi::IS_HIDDEN != 0 {
                continue; // something not shown to people, such as where a MIDI controller goes
            }
            self.face.params.push(Param {
                id: info.id,
                name: read_wide(&info.title),
                steps: if info.step_count > 0 { info.step_count as usize + 1 } else { 0 },
                initial: info.default,
                automate: info.flags & abi::CAN_AUTOMATE != 0,
                bypass: info.flags & abi::IS_BYPASS != 0,
                read_only: info.flags & abi::IS_READ_ONLY != 0,
            });
        }
        self.changes = changes(&self.face.params);
        Ok(())
    }
    fn id(&self, param: usize) -> u32 {
        self.face.params[param].id
    }
}

impl Plugin for Vst3Plugin {
    fn face(&self) -> &Face {
        &self.face
    }
    fn draws_lines(&self) -> bool {
        true
    }

    fn layout(&mut self, channels: usize, side_channels: usize, connected: bool) -> Done<bool> {
        let speakers = |n| if n == 2 { abi::STEREO } else { abi::MONO };
        let mut inputs = vec![speakers(channels), speakers(side_channels)];
        inputs.resize(2 + self.face.more_sides, speakers(channels));
        let mut outputs = vec![speakers(channels); 1 + self.face.more_outs];
        let count = i32::from(self.face.inputs > 0) + i32::from(self.face.side_channels > 0) + self.face.more_sides as i32;
        if call!(self.processor => set_bus_arrangements(inputs.as_mut_ptr(), count, outputs.as_mut_ptr(), outputs.len() as i32)) != Answer::OK {
            return Ok(false);
        }
        self.connect(connected);
        self.read_buses()?;
        Ok((self.face.channels, self.face.side_channels) == (channels, side_channels))
    }

    fn plug(&mut self, outs: u32, sides: u32) {
        self.face.plugged = [outs, sides];
        self.connect(true);
    }
    fn set(&mut self, values: &[f64]) {
        self.waiting.clear();
        for (param, &value) in values.iter().enumerate().filter(|(i, _)| !self.face.params[*i].read_only) {
            call!(self.controller => set_value(self.face.params[param].id, value));
            self.waiting.push(Point { time: 0, param, value });
        }
    }

    fn start(&mut self, rate: f64, max_frames: usize, offline: bool) -> bool {
        self.mode = if offline { abi::OFFLINE } else { abi::REALTIME };
        self.rate = rate;
        let mut setup = abi::ProcessSetup { mode: self.mode, sample_size: abi::SAMPLE_32, max_frames: max_frames as i32, rate };
        self.active = call!(self.processor => setup_processing(&mut setup)) == Answer::OK && call!(self.component => set_active(1)) == Answer::OK;
        if self.active {
            call!(Call::audio(), self.processor => set_processing(1));
        }
        self.active
    }
    fn stop(&mut self) {
        if std::mem::take(&mut self.active) {
            call!(Call::audio(), self.processor => set_processing(0));
            call!(self.component => set_active(0));
        }
    }
    /// In VST3, stopping and starting again is the sign for "forget the earlier sound"
    fn reset(&mut self) {
        for on in [0, 1] {
            call!(Call::audio(), self.processor => set_processing(on));
        }
    }

    fn process(&mut self, block: Block) -> Done<()> {
        let Block { frames, input, side, output, more_sides, more_outs, points, keys, transport: t } = block;
        let playing = if t.playing { abi::IS_PLAYING } else { 0 };
        let mut context = abi::Position {
            state: abi::HAS_TEMPO | abi::HAS_BEATS | abi::HAS_BAR | abi::HAS_METER | playing,
            rate: self.rate,
            project_samples: t.sample,
            system_time: 0,
            continuous_samples: 0,
            project_beats: t.beat,
            bar_beats: t.bar,
            cycle_start: 0.0,
            cycle_end: 0.0,
            tempo: t.tempo,
            numerator: t.numerator,
            denominator: t.denominator,
            chord: [0; 4],
            smpte: 0,
            frame_rate: [0; 2],
            next_clock: 0,
        };

        let moved = &self.changes.data;
        moved.clear();
        self.waiting.drain(..).for_each(|point| moved.push(point));
        points.iter().for_each(|point| moved.push(*point));
        self.events.data.replace(keys.to_vec());
        self.sent.data.begin(frames);

        let Face { channels, inputs: own, side_channels, notes, sends, .. } = self.face;
        let bus = |to: &mut [*mut f32; CHANNELS], channels: usize| abi::BusBuffers { channels: channels as i32, silence: 0, buffers: to.as_mut_ptr() };
        // by the rules, an input that is not connected gets a list without places
        let mut key = side.map_or([null_mut(); CHANNELS], |side| places(side, side_channels));
        let (mut main, mut out) = (places(input, channels), output.map(<[f32]>::as_mut_ptr));
        let mut more_keys: Vec<_> = more_sides.iter().map(|side| side.map_or([null_mut(); CHANNELS], |side| places(side, channels))).collect();
        let mut more_outs: Vec<_> = more_outs.into_iter().map(|out| out.map_or([null_mut(); CHANNELS], |out| out.map(<[f32]>::as_mut_ptr))).collect();
        let (mut inputs, mut outputs) = (vec![bus(&mut main, channels), bus(&mut key, side_channels)], vec![bus(&mut out, channels)]);
        inputs.extend(more_keys.iter_mut().map(|to| bus(to, channels)));
        outputs.extend(more_outs.iter_mut().map(|to| bus(to, channels)));
        let mut data = abi::ProcessData {
            mode: self.mode,
            sample_size: abi::SAMPLE_32,
            frames: frames as i32,
            input_count: i32::from(own > 0) + i32::from(side_channels > 0) + self.face.more_sides as i32,
            output_count: outputs.len() as i32,
            inputs: inputs.as_mut_ptr(),
            outputs: outputs.as_mut_ptr(),
            in_changes: self.changes.object(),
            out_changes: self.changes.object(),
            in_events: if notes { self.events.object() } else { null_mut() },
            out_events: if sends { self.sent.object() } else { null_mut() },
            context: &mut context,
        };
        if call!(Call::audio(), self.processor => process(&mut data)) == Answer::OK { Ok(()) } else { Err(self.face.broke()) }
    }

    fn latency(&self) -> usize {
        call!(self.processor => latency()) as usize
    }
    fn tail(&self) -> u32 {
        call!(self.processor => tail())
    }

    fn value(&self, param: usize) -> f64 {
        call!(self.controller => value(self.id(param)))
    }
    fn text(&self, param: usize, value: f64) -> String {
        ask::<[u16; 128]>(|to| call!(self.controller => to_text(self.id(param), value, to))).map_or_else(String::new, |text| read_wide(&text))
    }
    fn parse(&self, param: usize, text: &str) -> Option<f64> {
        let text = wide(text);
        ask(|to| call!(self.controller => from_text(self.id(param), text.as_ptr(), to)))
    }

    fn save(&self) -> Option<Vec<u8>> {
        let to = stream(Vec::new(), usize::MAX);
        (call!(self.component => get_state(to.object())) == Answer::OK).then(|| to.data.data.take())
    }
    fn load(&mut self, data: &[u8], piece: usize) -> bool {
        let from = stream(data.to_vec(), piece);
        if call!(self.component => set_state(from.object())) != Answer::OK {
            return false;
        }
        from.data.at.set(0);
        call!(self.controller => set_component_state(from.object()));
        lend(&self.face, false);
        true
    }

    fn take_sent(&mut self) -> Vec<Letter> {
        self.sent.data.take()
    }
    fn take_restart(&self) -> bool {
        if !self.face.params.is_empty() {
            self.value(0); // what was decided on the audio thread is asked for at the next call on the main thread
        }
        self.handler.data.swap(false, Relaxed)
    }
    fn take_complaint(&self) -> bool {
        false
    }
    fn wrote(&self, param: usize) -> bool {
        self.changes.data.heard.wrote(param)
    }
}
impl Drop for Vst3Plugin {
    fn drop(&mut self) {
        self.stop();
        call!(self.controller => set_handler(null_mut()));
        call!(self.component => base.terminate());
        call!(self.controller => base.unknown.release());
        call!(self.processor => unknown.release());
        call!(self.component => base.unknown.release());
    }
}

// ---- The file ----------------------------------------------------------------

struct Vst3Module {
    factory: *mut Object<abi::Factory>,
    class: abi::Id,
    library: Library,
}
impl Module for Vst3Module {
    fn create(&self) -> Done<Box<dyn Plugin + '_>> {
        Ok(Box::new(Vst3Plugin::new(self.factory, &self.class)?))
    }
}
impl Drop for Vst3Module {
    fn drop(&mut self) {
        call!(self.factory => unknown.release());
        const NAME: &CStr = if cfg!(windows) {
            c"ExitDll"
        } else if cfg!(target_os = "macos") {
            c"bundleExit"
        } else {
            c"ModuleExit"
        };
        // SAFETY: by the rules of VST3, this name points to a function of this type. The file is still open
        if let Some(exit) = unsafe { self.library.find::<unsafe extern "system" fn() -> bool>(NAME) } {
            // SAFETY: the same
            unsafe { exit() };
        }
    }
}

/// What is called first after the file is opened
fn enter(library: &Library) -> bool {
    // SAFETY: by the rules of VST3, these names point to functions of this type. The file is still open
    unsafe {
        if cfg!(windows) {
            return library.find::<unsafe extern "system" fn() -> bool>(c"InitDll").is_none_or(|enter| enter());
        }
        let name = if cfg!(target_os = "macos") { c"bundleEntry" } else { c"ModuleEntry" };
        library.find::<unsafe extern "system" fn(*mut c_void) -> bool>(name).is_some_and(|enter| enter(library.native))
    }
}

pub fn open(path: &Path, which: &Which) -> Done<Box<dyn Module>> {
    let library = Library::open(path)?;
    if !enter(&library) {
        return refused("ModuleEntry");
    }
    // SAFETY: by the rules of VST3, this name points to a function of this type
    let get = unsafe { library.find::<unsafe extern "system" fn() -> *mut Object<abi::Factory>>(c"GetPluginFactory") };
    // SAFETY: the same
    let factory = get.map_or(null_mut(), |get| unsafe { get() });
    if factory.is_null() {
        return refused("GetPluginFactory");
    }
    let mut it = Vst3Module { factory, class: abi::UNKNOWN, library };
    let classes = (0..call!(factory => count())).filter_map(|i| ask::<abi::ClassInfo>(|to| call!(factory => class_info(i, to))));
    let ids: Vec<abi::Id> = classes.filter(|class| read_text(&class.category) == abi::AUDIO_EFFECT).map(|class| class.id).collect();
    let wanted = abi::in_memory(which.class);
    match ids[..] {
        [] => return refused(abi::AUDIO_EFFECT),
        [only] => it.class = only,
        _ if ids.contains(&wanted) => it.class = wanted,
        _ => return refused(&which.id),
    }
    Ok(Box::new(it))
}
