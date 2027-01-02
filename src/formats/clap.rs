//! The interface for CLAP

pub mod abi;

use super::{ASSETS, Assets, HISTORY, History, Member, Members, REPLAY_SWITCH, ReplaySwitch, Switches, Unit, apart, complain, hush, list};
use crate::effect::{Effect, Transport};
use crate::glue::{Curve, Knobs, Reading, WINDOW};
use crate::runtime::denormals::NoDenormals;
use crate::runtime::ports::Further;
use crate::runtime::engine::{Io, Place};
use crate::runtime::inspect::{INSPECTOR, Inspector};
use crate::runtime::keys::Message;
#[cfg(test)]
use crate::runtime::instance::Instance;
use crate::runtime::instance::{ASK_DIRTY, ASK_REPORT, ASK_RESTART, Note, Product, Stage, catch_panics, shielded};
use crate::runtime::room::Room;
use crate::runtime::state::read_state;
use crate::runtime::text::copy_text;
use crate::runtime::touch::Axis;
use std::ffi::{CStr, CString, c_char, c_void};
use std::marker::PhantomData;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

const INPUT: u32 = 0; // ids of the audio ports
const SIDE: u32 = 1;
const OUTPUT: u32 = 10;
const MORE_SIDES: u32 = 100; // and the numbers after it, in the order of volund.toml
const MORE_OUTPUTS: u32 = 200;

struct Plugin {
    clap: abi::Plugin,
    inspector: Inspector,
    replay: ReplaySwitch,
    history: History,
    assets: Assets,
    unit: Unit<u32>, // what the audio thread uses is the tail the host was told
    host: *const abi::Host,
    known: OnceLock<Known>,
    on: Switches, // In CLAP, all ports are switched on at first
    dirty: AtomicBool,   // on_main_thread() has to tell the host that the project has changed
    window: Room<Option<gui::Opened>>, // only the main thread uses it
}

/// Of the host's extensions, the ones that are used. null if there is none
struct Known {
    latency: *const abi::HostSamples,
    tail: *const abi::HostSamples,
    params: *const abi::HostParams,
    log: *const abi::HostLog,
    state: *const abi::HostState,
    #[cfg_attr(not(target_os = "linux"), expect(dead_code, reason = "on other systems the window has its own clock"))]
    timer: *const abi::HostTimer,
}

/// Makes a function that the host calls. Even if it panics halfway, nothing leaks to the host
macro_rules! answer {
    (|$me:ident $(, $arg:ident: $t:ty)*| -> $r:ty $body:block) => {{
        unsafe extern "C" fn answer(plugin: *const abi::Plugin $(, $arg: $t)*) -> $r {
            // SAFETY: the host passes what create() returned, and only until destroy()
            let $me = unsafe { &*(*plugin).data.cast::<Plugin>() };
            shielded(|| $body).unwrap_or_default()
        }
        answer
    }};
}

mod gui;

/// Of the events that arrive from the host, the ones that are used
enum Event {
    Turn { param: u32, value: f64 },
    Move(abi::Transport),
    Note(Message),
}

/// A number where −1 means all
fn one(n: i16) -> Option<u8> {
    u8::try_from(n).ok()
}
/// None for a key or channel that does not exist
fn note(kind: u16, v: &abi::NoteEvent) -> Option<Message> {
    if v.key > 127 || v.channel > 15 {
        return None;
    }
    let (channel, key, force) = (one(v.channel), one(v.key), v.velocity as f32);
    Some(match kind {
        abi::NOTE_ON => Message::On { channel: channel.unwrap_or(0), key: key?, force, id: v.note },
        abi::NOTE_OFF => Message::Off { channel, key, force },
        _ => Message::Cut { channel, key },
    })
}

/// None for a key or channel that does not exist, and for what products do not receive: volume, pan, vibrato, expression
fn expression(v: &abi::Expression) -> Option<Message> {
    if v.key > 127 || v.channel > 15 {
        return None;
    }
    let (axis, to) = match v.what {
        abi::TUNING => (Axis::Bend, v.value),
        abi::BRIGHTNESS => (Axis::Slide, v.value * 2.0 - 1.0),
        abi::PRESSURE => (Axis::Press, v.value),
        _ => return None,
    };
    Some(Message::Move { channel: one(v.channel), key: one(v.key), id: (v.note >= 0).then_some(v.note), axis, to: to as f32 })
}

/// # Safety
/// `events` is null or a correct one that the host prepared
unsafe fn events(events: *const abi::InputEvents) -> impl Iterator<Item = (usize, Event)> {
    // SAFETY: as the caller promised
    let (size, get) = unsafe { events.as_ref() }.map_or((None, None), |e| (e.size, e.get));
    // SAFETY: the same
    let count = size.map_or(0, |size| unsafe { size(events) });
    (0..count).filter_map(move |i| {
        // SAFETY: the same. The contents of an event can be read only for the length in its header
        unsafe {
            let at = get?(events, i);
            if at.is_null() {
                return None;
            }
            let head = at.read_unaligned();
            let holds = |size| head.space == abi::CORE_SPACE && head.size as usize >= size;
            let event = match head.kind {
                abi::PARAM_VALUE if holds(size_of::<abi::ParamValue>()) => {
                    let v = at.cast::<abi::ParamValue>().read_unaligned();
                    Event::Turn { param: v.param, value: v.value }
                }
                abi::TRANSPORT if holds(size_of::<abi::Transport>()) => Event::Move(at.cast::<abi::Transport>().read_unaligned()),
                kind @ (abi::NOTE_ON | abi::NOTE_OFF | abi::NOTE_CHOKE) if holds(size_of::<abi::NoteEvent>()) => {
                    Event::Note(note(kind, &at.cast::<abi::NoteEvent>().read_unaligned())?)
                }
                abi::NOTE_EXPRESSION if holds(size_of::<abi::Expression>()) => Event::Note(expression(&at.cast::<abi::Expression>().read_unaligned())?),
                abi::MIDI if holds(size_of::<abi::MidiEvent>()) => Event::Note(Message::from_midi(at.cast::<abi::MidiEvent>().read_unaligned().data)?),
                _ => return None,
            };
            Some((head.time as usize, event))
        }
    })
}

/// What the window uses, for the tests
#[cfg(test)]
pub(crate) unsafe fn instance_of<'a>(plugin: *const abi::Plugin) -> &'a Instance {
    // SAFETY: the caller says that it was made here and lives as long
    unsafe { &(*(*plugin).data.cast::<Plugin>()).unit.it }
}

impl Plugin {
    /// The interface of a host extension. null if there is none
    fn find<T>(&self, id: &CStr) -> *const T {
        // SAFETY: host lives until the plugin goes away
        unsafe { (*self.host).get_extension.map_or(null(), |get| get(self.host, id.as_ptr()).cast()) }
    }
    fn known(&self) -> &Known {
        self.known.get_or_init(|| Known { latency: null(), tail: null(), params: null(), log: null(), state: null(), timer: null() })
    }
    fn tell_changed(&self, what: *const abi::HostSamples) {
        // SAFETY: received from the host in init()
        if let Some(changed) = unsafe { what.as_ref() }.and_then(|x| x.changed) {
            // SAFETY: the same
            unsafe { changed(self.host) };
        }
    }

    /// Tells the host about the requests that have piled up. They may be made on any thread
    #[inline]
    fn serve(&self) {
        if self.unit.it.asks(ASK_RESTART | ASK_REPORT | ASK_DIRTY) {
            self.ask();
        }
    }
    /// The host may have stopped asking for sound, because nothing was to be heard
    fn wake(&self) {
        // SAFETY: host lives until the plugin goes away
        if let Some(request) = unsafe { &*self.host }.request_process {
            // SAFETY: the same
            unsafe { request(self.host) };
        }
    }
    #[cold]
    fn ask(&self) {
        // SAFETY: host lives until the plugin goes away
        let host = unsafe { &*self.host };
        for (what, request) in [(ASK_RESTART, host.request_restart), (ASK_REPORT, host.request_callback), (ASK_DIRTY, host.request_callback)] {
            let asked = self.unit.it.takes(what);
            if asked && what == ASK_DIRTY {
                self.dirty.store(true, Ordering::Release);
            }
            if asked
                && let Some(request) = request
            {
                // SAFETY: the same
                unsafe { request(self.host) };
            }
        }
    }

    /// The product kept something in [[saved]]. Without this, the host would close the project without asking whether to save it
    fn tell_dirty(&self) {
        // SAFETY: received from the host in init()
        let mark = unsafe { self.known().state.as_ref() }.and_then(|x| x.mark_dirty);
        if self.dirty.swap(false, Ordering::Acquire)
            && let Some(mark) = mark
        {
            // SAFETY: the same
            unsafe { mark(self.host) };
        }
    }

    fn activate(&self, rate: f64) -> bool {
        let before = self.unit.it.latency();
        let started = self.unit.room.enter().is_some_and(|mut sound| self.unit.it.activate(&mut sound.stage, rate));
        if started && self.unit.it.latency() != before {
            self.tell_changed(self.known().latency);
        }
        self.serve();
        started
    }

    fn report(&self) {
        // SAFETY: received from the host in init()
        let log = unsafe { self.known().log.as_ref() }.and_then(|x| x.log);
        while let Some(text) = self.unit.it.report() {
            if let (Some(log), Ok(text)) = (log, CString::new(text)) {
                // SAFETY: the same
                unsafe { log(self.host, abi::LOG_ERROR, text.as_ptr()) };
            }
        }
    }

    // ---- Sound ----

    /// `late` is how many samples after the time of the event it is passed on
    fn place(&self, stage: &mut Stage, t: &abi::Transport, late: usize) {
        let has = |flag| t.flags & flag != 0;
        let mut p = Place { has_bar: has(abi::HAS_BEATS), ..Place::default() };
        let to: &mut Transport = &mut p.transport;
        to.playing = has(abi::IS_PLAYING);
        if has(abi::HAS_TEMPO) {
            to.tempo = t.tempo;
        }
        if has(abi::HAS_BEATS) {
            to.beat = t.song_beats as f64 / abi::FRACTION;
            to.bar = t.bar_start as f64 / abi::FRACTION;
        }
        if has(abi::HAS_METER) {
            to.numerator = t.numerator.into();
            to.denominator = t.denominator.into();
        }
        if to.playing {
            to.beat += to.tempo / 60.0 * late as f64 / stage.rate();
        }
        if has(abi::HAS_SECONDS) {
            let sample = (t.song_seconds as f64 / abi::FRACTION * stage.rate()).round() as i64;
            p.sample = Some(sample.saturating_add(late as i64));
        }
        stage.place(&p);
    }

    fn turn(&self, stage: &mut Stage, param: u32, value: f64) {
        if let Some(i) = self.unit.it.index_of(param) {
            stage.change(&self.unit.it, i, value);
        }
    }

    /// Has the host record the values the product decided by itself
    ///
    /// # Safety
    /// `out` is null or a correct one that the host prepared
    #[inline]
    unsafe fn send_writes(&self, stage: &mut Stage, out: *const abi::OutputEvents, time: usize) {
        if !stage.has_writes() {
            return;
        }
        let it = &self.unit.it;
        // SAFETY: as the caller promised
        let push = unsafe { out.as_ref() }.and_then(|out| out.try_push);
        stage.send_writes(it, true, |i, note| {
            let Some(push) = push else { return true };
            let param = it.param(i).n;
            let head = |size: usize, kind| abi::Header { size: size as u32, time: time as u32, space: abi::CORE_SPACE, kind, flags: 0 };
            if note == Note::Value {
                let header = head(size_of::<abi::ParamValue>(), abi::PARAM_VALUE);
                let v = abi::ParamValue { header, param, cookie: null_mut(), note: -1, port: -1, channel: -1, key: -1, value: it.value(i) };
                // SAFETY: the same. v can be read for the length in header
                return unsafe { push(out, (&raw const v).cast()) };
            }
            let kind = if note == Note::Begin { abi::GESTURE_BEGIN } else { abi::GESTURE_END };
            let g = abi::Gesture { header: head(size_of::<abi::Gesture>(), kind), param };
            // SAFETY: the same
            unsafe { push(out, (&raw const g).cast()) }
        });
    }

    /// Tells the host the notes the product sent. `last` is the last sample of the block
    ///
    /// # Safety
    /// `out` is null or a correct one that the host prepared
    #[inline(never)]
    unsafe fn send_notes(&self, stage: &mut Stage, out: *const abi::OutputEvents, last: usize) {
        // SAFETY: as the caller promised
        let push = unsafe { out.as_ref() }.and_then(|out| out.try_push);
        stage.tell_sent(|time, message| {
            let Some(push) = push else { return };
            let head = |size: usize, kind| abi::Header { size: size as u32, time: time.min(last) as u32, space: abi::CORE_SPACE, kind, flags: 0 };
            let (kind, channel, key, force) = match message {
                Message::On { channel, key, force, .. } => (abi::NOTE_ON, channel, key, force),
                Message::Off { channel: Some(channel), key: Some(key), force } => (abi::NOTE_OFF, channel, key, force),
                _ => {
                    let Some(data) = message.to_midi() else { return };
                    let midi = abi::MidiEvent { header: head(size_of::<abi::MidiEvent>(), abi::MIDI), port: 0, data };
                    // SAFETY: the same. midi can be read for the length in its header
                    unsafe { push(out, (&raw const midi).cast()) };
                    return;
                }
            };
            let header = head(size_of::<abi::NoteEvent>(), kind);
            let note = abi::NoteEvent { header, note: -1, port: 0, channel: channel.into(), key: key.into(), velocity: force.into() };
            // SAFETY: the same
            unsafe { push(out, (&raw const note).cast()) };
        });
    }

    /// # Safety
    /// `b` is a correct one that the host prepared
    unsafe fn process(&self, b: &abi::Process) -> i32 {
        let Some(mut sound) = self.unit.room.try_enter() else { return abi::PROCESS_ERROR };
        if !self.unit.it.is_active() {
            return abi::PROCESS_ERROR;
        }
        let (stage, told) = sound.both();
        // SAFETY: as the caller promised
        let status = shielded(|| unsafe { self.render(stage, told, b) });
        let status = status.unwrap_or_else(|_| {
            self.unit.it.fail(stage);
            // SAFETY: the same
            unsafe { self.send_notes(stage, b.out_events, b.frames.saturating_sub(1) as usize) };
            // SAFETY: the same
            for port in unsafe { list(b.outputs.cast_const(), b.output_count as usize) } {
                // SAFETY: the same
                unsafe { hush(list(port.data32.cast_const(), port.channels as usize), b.frames as usize) };
            }
            abi::PROCESS_ERROR
        });
        self.serve();
        status
    }

    /// # Safety
    /// The same as [`Plugin::process`]
    #[inline]
    unsafe fn render(&self, stage: &mut Stage, told: &mut u32, b: &abi::Process) -> i32 {
        let _guard = NoDenormals::new();
        let it = &self.unit.it;
        let frames = b.frames as usize;
        stage.begin(it, frames);
        // SAFETY: as the caller promised. It is the same all through this function
        unsafe {
            if b.transport.is_null() {
                stage.place(&Place::default()); // a host that does not give the position
            } else {
                self.place(stage, &b.transport.read_unaligned(), 0);
            }

            let channels = |port: &abi::AudioBuffer| list(port.data32.cast::<*const f32>().cast_const(), port.channels as usize);
            let inputs = list(b.inputs, b.input_count as usize);
            let side = inputs.get(1).filter(|_| it.side_channels() > 0 && self.on.is_on(true, 1));
            let output = b.outputs.cast_const().as_ref().filter(|_| b.output_count > 0).copied();
            let outs = output.map_or(&[][..], |port| list(port.data32.cast_const(), port.channels as usize));
            let mut left = [null_mut(); 2];
            let outs = apart(outs, frames, &mut left);
            let io = Io::new(inputs.first().map_or(&[], channels), side.map_or(&[], channels), outs);
            let mut further = None; // it is large, so it is only filled for those that use it
            let io = io.with(if it.has_further() { Some(self.further(b, outs, further.insert(Further::NOTHING))) } else { None });

            let run = |stage: &mut Stage, mut from, to| {
                while from < to {
                    from = stage.run(&io, from, to);
                    if stage.has_sent() {
                        self.send_notes(stage, b.out_events, frames - 1);
                    }
                    self.send_writes(stage, b.out_events, from.min(frames - 1));
                }
            };
            // A change of a knob takes effect at the first grid cell at or after its time. The song position and notes take effect exactly at theirs.
            // In products that receive notes, going ahead for a knob would delay the notes in between, so the block is always split at that time
            let exact = it.info().notes;
            let mut at = 0;
            for (time, event) in events(b.in_events) {
                let time = time.min(frames);
                let to = if exact || matches!(event, Event::Move(_)) { time } else { stage.next_head(at, time).min(frames) };
                run(stage, at, to);
                at = at.max(to);
                match event {
                    Event::Move(t) => self.place(stage, &t, at - time),
                    Event::Turn { param, value } => self.turn(stage, param, value),
                    Event::Note(message) => stage.note(message),
                }
            }
            run(stage, at, frames);
            stage.end(it);

            if let Some(port) = output {
                let all = 1_u64.checked_shl(port.channels).unwrap_or(0).wrapping_sub(1);
                (&raw mut (*b.outputs).constant_mask).write(if stage.has_sounded() { 0 } else { all });
            }
            for i in 1..further.as_ref().map_or(0, |_| b.output_count as usize) {
                (&raw mut (*b.outputs.add(i)).constant_mask).write(0);
            }
        }
        let tail = it.tail();
        if tail != *told {
            *told = tail;
            self.tell_changed(self.known().tail);
        }
        if stage.is_resting() { abi::PROCESS_SLEEP } else { abi::PROCESS_CONTINUE }
    }

    /// The ports after the main output and the first side-chain
    ///
    /// # Safety
    /// The same as [`Plugin::process`]
    #[inline(never)]
    unsafe fn further<'a>(&self, b: &abi::Process, main: &[*mut f32], to: &'a mut Further) -> &'a Further {
        let (it, frames) = (&self.unit.it, b.frames as usize);
        // SAFETY: as the caller promised. Further::out() leaves out what would overlap
        unsafe {
            for (i, port) in list(b.outputs.cast_const(), b.output_count as usize).iter().skip(1).take(it.info().outputs.len()).enumerate() {
                let places = list(port.data32.cast_const(), port.channels as usize);
                hush(places, frames); // one that is switched off is silent, too
                if self.on.is_on(false, i + 1) {
                    to.out(i, places, it.main_channels(), main, frames);
                }
            }
            for (i, port) in list(b.inputs, b.input_count as usize).iter().skip(2).take(it.info().sidechains.len()).enumerate() {
                if self.on.is_on(true, i + 2) {
                    to.side(i, list(port.data32.cast::<*const f32>().cast_const(), port.channels as usize));
                }
            }
        }
        to
    }

    // ---- Extensions ----

    /// A port after the main output or the first side-chain
    fn further_port(&self, index: u32, input: bool) -> Option<abi::PortInfo> {
        let (it, before) = (&self.unit.it, if input { 2 } else { 1 });
        let i = index.checked_sub(before)?;
        let list = if input { it.info().sidechains } else { it.info().outputs };
        Some(abi::PortInfo {
            id: i + if input { MORE_SIDES } else { MORE_OUTPUTS },
            name: text(list.get(i as usize)?.name),
            flags: 0,
            channels: it.main_channels() as u32,
            kind: kind_of(it.main_channels()).as_ptr(),
            in_place_pair: abi::NOTHING,
        })
    }
    fn port(&self, index: u32, input: bool) -> Option<abi::PortInfo> {
        let it = &self.unit.it;
        let further = self.further_port(index, input);
        if further.is_some() {
            return further;
        }
        let side = input && index == 1 && it.side_channels() > 0;
        if (index > 0 && !side) || (input && it.info().instrument) || it.info().silent {
            return None;
        }
        let channels = if side { it.side_channels() } else { it.main_channels() };
        let (id, name, pair) = match (side, input) {
            (true, _) => (SIDE, "Sidechain", abi::NOTHING),
            (_, true) => (INPUT, "Input", OUTPUT),
            (_, false) => (OUTPUT, "Output", if it.info().instrument { abi::NOTHING } else { INPUT }),
        };
        Some(abi::PortInfo {
            id,
            name: text(name),
            flags: if side { 0 } else { abi::PORT_IS_MAIN },
            channels: channels as u32,
            kind: kind_of(channels).as_ptr(),
            in_place_pair: pair,
        })
    }

    /// Whether notes come in (or go out, with `input` false)
    fn has_notes(&self, input: bool) -> bool {
        let info = self.unit.it.info();
        if input { info.notes } else { info.sends }
    }

    /// Reads the layout the host asked for. Ports it did not ask about stay as they are. None for a layout that is not possible
    ///
    /// # Safety
    /// `count` items can be read from `requests`
    unsafe fn wanted(&self, requests: *const abi::PortRequest, count: u32) -> Option<(usize, usize)> {
        let it = &self.unit.it;
        let (mut input, mut output, mut side) = (it.main_channels(), it.main_channels(), it.side_channels());
        // SAFETY: as the caller promised
        let requests = unsafe { list(requests, count as usize) };
        for r in requests {
            let channels = r.channels as usize;
            // SAFETY: the same
            if !r.kind.is_null() && unsafe { CStr::from_ptr(r.kind) } != kind_of(channels) {
                return None;
            }
            match (r.index, r.input) {
                (0, true) if !it.info().instrument => input = channels,
                (0, false) => output = channels,
                (1, true) if side > 0 => side = channels,
                _ if self.further_port(r.index, r.input).is_some() => {} // below
                _ => return None,
            }
        }
        if it.info().silent && count > 0 {
            return None;
        }
        if it.info().instrument {
            input = output;
        }
        // The further ones always have as many channels as the main output
        let alike = requests.iter().all(|r| self.further_port(r.index, r.input).is_none() || r.channels as usize == output);
        (input == output && alike && it.can_layout(input, side)).then_some((input, side))
    }

    fn param(&self, index: u32) -> Option<abi::ParamInfo> {
        let p = self.unit.it.info().params.get(index as usize)?;
        let flag = |on: bool, flags| if on { flags } else { 0 };
        Some(abi::ParamInfo {
            id: p.n,
            flags: flag(p.automate, abi::PARAM_IS_AUTOMATABLE)
                | flag(p.curve == Curve::Step, abi::PARAM_IS_STEPPED | abi::PARAM_IS_ENUM)
                | flag(p.is_bypass(), abi::PARAM_IS_BYPASS),
            cookie: null_mut(),
            name: text(p.name),
            module: [0; abi::PATH],
            min: 0.0,
            max: p.host_max(),
            default: p.default_host(),
        })
    }

    fn page(&self, index: u32) -> Option<abi::Page> {
        let info = self.unit.it.info();
        let page = info.pages.get(index as usize)?;
        Some(abi::Page {
            section: text(&info.name.to_string_lossy()),
            id: index,
            name: text(page.name),
            params: std::array::from_fn(|k| page.params.get(k).copied().unwrap_or(abi::NOTHING)),
            is_for_preset: false,
        })
    }

    /// # Safety
    /// `out` is a correct one that the host prepared
    unsafe fn save(&self, out: *const abi::OutStream) -> bool {
        // SAFETY: as the caller promised
        let Some(write) = unsafe { out.as_ref() }.and_then(|out| out.write) else { return false };
        let data = self.unit.it.save();
        let mut rest = &data[..];
        while !rest.is_empty() {
            // SAFETY: the same
            let n = unsafe { write(out, rest.as_ptr().cast(), rest.len() as u64) };
            match usize::try_from(n) {
                Ok(n) if (1..=rest.len()).contains(&n) => rest = &rest[n..],
                _ => return false,
            }
        }
        true
    }

    /// # Safety
    /// `from` is a correct one that the host prepared
    unsafe fn load(&self, from: *const abi::InStream) -> bool {
        // SAFETY: as the caller promised
        let Some(read) = unsafe { from.as_ref() }.and_then(|from| from.read) else { return false };
        // SAFETY: the same
        let data = read_state(|to| usize::try_from(unsafe { read(from, to.as_mut_ptr().cast(), to.len() as u64) }).ok());
        let loaded = data.is_some_and(|data| self.unit.it.load(&data));
        self.serve();
        // SAFETY: received from the host in init()
        if let Some(rescan) = unsafe { self.known().params.as_ref() }.and_then(|x| x.rescan).filter(|_| loaded) {
            // SAFETY: the same
            unsafe { rescan(self.host, abi::RESCAN_VALUES) };
        }
        loaded
    }

    fn extension(&self, id: &CStr) -> *const c_void {
        fn at<T>(table: &T) -> *const c_void {
            std::ptr::from_ref(table).cast()
        }
        let known = [
            (abi::AUDIO_PORTS, at(&PORTS)),
            (abi::CONFIGURABLE_PORTS, at(&CONFIGURABLE_PORTS)),
            (abi::CONFIGURABLE_PORTS_OLD, at(&CONFIGURABLE_PORTS)),
            (abi::PORTS_ACTIVATION, at(&PORTS_ACTIVATION)),
            (abi::PORTS_ACTIVATION_OLD, at(&PORTS_ACTIVATION)),
            (abi::PARAMS, at(&PARAMS)),
            (abi::STATE, at(&STATE)),
            (abi::LATENCY, at(&LATENCY)),
            (abi::TAIL, at(&TAIL)),
            (abi::RENDER, at(&RENDER)),
            (abi::REMOTE_CONTROLS, at(&REMOTE_CONTROLS)),
            (abi::REMOTE_CONTROLS_OLD, at(&REMOTE_CONTROLS)),
        ];
        if id.to_bytes() == INSPECTOR {
            return at(&self.inspector);
        }
        if id.to_bytes() == REPLAY_SWITCH {
            return at(&self.replay);
        }
        if id.to_bytes() == HISTORY {
            return at(&self.history);
        }
        if id.to_bytes() == ASSETS {
            return at(&self.assets);
        }
        if WINDOW && let Some((_, table)) = gui::tables().into_iter().find(|(name, _)| *name == id) {
            return table;
        }
        if id == abi::NOTE_PORTS && (self.unit.it.info().notes || self.unit.it.info().sends) {
            return at(&NOTE_PORTS);
        }
        if id == abi::GAIN_METERING && self.unit.it.info().readouts.iter().any(|r| matches!(r.reading, Reading::Drop { .. })) {
            return at(&GAIN_METERING);
        }
        known.into_iter().find(|(name, _)| *name == id).map_or(null(), |(_, table)| table)
    }
}

fn text<const N: usize>(from: &str) -> [c_char; N] {
    let mut to = [0; N];
    copy_text(&mut to, from);
    to
}

fn kind_of(channels: usize) -> &'static CStr {
    if channels == 2 { abi::STEREO } else { abi::MONO }
}

/// If there is an answer, writes it to `to`
///
/// # Safety
/// `to` can be written
unsafe fn give<T>(to: *mut T, answer: Option<T>) -> bool {
    let Some(answer) = answer else { return false };
    // SAFETY: as the caller promised
    unsafe { to.write(answer) };
    true
}

// SAFETY (inside every answer! from here down): the pointers passed in are correct ones that the host prepared as CLAP prescribes

static PORTS: abi::AudioPorts = abi::AudioPorts {
    count: answer!(|me, input: bool| -> u32 { match input {
        _ if me.unit.it.info().silent => 0,
        true if me.unit.it.info().instrument => 0,
        true if me.unit.it.side_channels() > 0 => 2 + me.unit.it.info().sidechains.len() as u32,
        true => 1,
        false => 1 + me.unit.it.info().outputs.len() as u32,
    } }),
    get: answer!(|me, index: u32, input: bool, to: *mut abi::PortInfo| -> bool {
        // SAFETY: as written above
        unsafe { give(to, me.port(index, input)) }
    }),
};

static NOTE_PORTS: abi::NotePorts = abi::NotePorts {
    count: answer!(|me, input: bool| -> u32 { me.has_notes(input).into() }),
    get: answer!(|me, index: u32, input: bool, to: *mut abi::NotePortInfo| -> bool {
        let port = abi::NotePortInfo { id: 0, dialects: abi::DIALECT_CLAP | abi::DIALECT_MIDI, preferred: abi::DIALECT_CLAP, name: text("Notes") };
        // SAFETY: as written above
        unsafe { give(to, (index == 0 && me.has_notes(input)).then_some(port)) }
    }),
};

static CONFIGURABLE_PORTS: abi::ConfigurablePorts = abi::ConfigurablePorts {
    can_apply: answer!(|me, requests: *const abi::PortRequest, count: u32| -> bool {
        // SAFETY: as written above
        unsafe { me.wanted(requests, count) }.is_some()
    }),
    apply: answer!(|me, requests: *const abi::PortRequest, count: u32| -> bool {
        // SAFETY: as written above
        unsafe { me.wanted(requests, count) }.is_some_and(|(main, side)| me.unit.it.layout(main, side))
    }),
};

static PORTS_ACTIVATION: abi::PortsActivation = abi::PortsActivation {
    while_processing: answer!(|_me| -> bool { true }),
    set_active: answer!(|me, input: bool, index: u32, on: bool, sample_size: u32| -> bool {
        let port = me.port(index, input).filter(|_| sample_size != 64);
        if port.is_some() && index > 0 {
            me.on.set(input, index as usize, on);
        }
        port.is_some()
    }),
};

static PARAMS: abi::Params = abi::Params {
    count: answer!(|me| -> u32 { me.unit.it.info().params.len() as u32 }),
    info: answer!(|me, index: u32, to: *mut abi::ParamInfo| -> bool {
        // SAFETY: as written above
        unsafe { give(to, me.param(index)) }
    }),
    value: answer!(|me, param: u32, to: *mut f64| -> bool {
        // SAFETY: as written above
        unsafe { give(to, me.unit.it.index_of(param).map(|i| me.unit.it.value(i))) }
    }),
    to_text: answer!(|me, param: u32, value: f64, to: *mut c_char, capacity: u32| -> bool {
        let Some(i) = me.unit.it.index_of(param).filter(|_| !to.is_null() && capacity > 0) else { return false };
        // SAFETY: as written above. The buffer has room for exactly capacity
        let to = unsafe {
            to.write_bytes(0, capacity as usize);
            std::slice::from_raw_parts_mut(to, capacity as usize)
        };
        copy_text(to, &me.unit.it.param(i).format(value));
        to[0] != 0
    }),
    from_text: answer!(|me, param: u32, text: *const c_char, to: *mut f64| -> bool {
        let Some(i) = me.unit.it.index_of(param).filter(|_| !text.is_null()) else { return false };
        // SAFETY: as written above
        unsafe { give(to, me.unit.it.param(i).parse(&CStr::from_ptr(text).to_string_lossy())) }
    }),
    flush: answer!(|me, from: *const abi::InputEvents, to: *const abi::OutputEvents| -> () {
        if let Some(mut sound) = me.unit.room.enter() {
            // SAFETY: as written above
            unsafe {
                for (_, event) in events(from) {
                    if let Event::Turn { param, value } = event {
                        me.turn(&mut sound.stage, param, value);
                    }
                }
                sound.stage.follow(&me.unit.it, false);
                me.send_writes(&mut sound.stage, to, 0);
            }
        }
        me.serve();
    }),
};

static STATE: abi::State = abi::State {
    save: answer!(|me, to: *const abi::OutStream| -> bool {
        // SAFETY: as written above
        unsafe { me.save(to) }
    }),
    load: answer!(|me, from: *const abi::InStream| -> bool {
        // SAFETY: as written above
        unsafe { me.load(from) }
    }),
};

static LATENCY: abi::Samples = abi::Samples { get: answer!(|me| -> u32 { me.unit.it.latency() }) };
static TAIL: abi::Samples = abi::Samples { get: answer!(|me| -> u32 { me.unit.it.tail() }) };

static GAIN_METERING: abi::GainMetering = abi::GainMetering {
    get: answer!(|me| -> f64 { me.unit.room.try_enter().and_then(|sound| sound.stage.engine().dropping()).map_or(0.0, |db| 0.0 - f64::from(db)) }),
};

static RENDER: abi::Render = abi::Render {
    is_realtime_only: answer!(|_me| -> bool { false }),
    set: answer!(|me, mode: i32| -> bool {
        me.unit.it.offline(mode == abi::RENDER_OFFLINE);
        me.serve();
        true
    }),
};

static REMOTE_CONTROLS: abi::RemoteControls = abi::RemoteControls {
    count: answer!(|me| -> u32 { me.unit.it.info().pages.len() as u32 }),
    get: answer!(|me, index: u32, to: *mut abi::Page| -> bool {
        // SAFETY: as written above
        unsafe { give(to, me.page(index)) }
    }),
};

// ---- Entry ----

const MOST_FEATURES: usize = 16;

/// What CLAP shows of one product
pub(crate) struct Listed {
    descriptor: abi::Descriptor,
    product: Product,
}

/// The list of all products in the file. The host gets a pointer to the `plugins` inside
#[repr(C)]
struct Factory {
    plugins: abi::PluginFactory,
    all: &'static [Member],
}

impl Factory {
    const fn new(all: &'static [Member]) -> Self {
        Factory { plugins: abi::PluginFactory { count: Self::count, descriptor: Self::descriptor, create: Self::create }, all }
    }

    /// # Safety
    /// `this` is what `get_factory()` returned
    unsafe fn all(this: *const abi::PluginFactory) -> &'static [Member] {
        // SAFETY: as the caller promised. plugins is at the head of Factory
        unsafe { (*this.cast::<Factory>()).all }
    }

    unsafe extern "C" fn count(this: *const abi::PluginFactory) -> u32 {
        // SAFETY: the host passes what get_factory() returned. The same for the 2 below
        unsafe { Self::all(this) }.len() as u32
    }
    unsafe extern "C" fn descriptor(this: *const abi::PluginFactory, index: u32) -> *const abi::Descriptor {
        // SAFETY: the same
        unsafe { Self::all(this) }.get(index as usize).map_or(null(), |one| &raw const one.clap.descriptor)
    }
    unsafe extern "C" fn create(this: *const abi::PluginFactory, host: *const abi::Host, wanted: *const c_char) -> *const abi::Plugin {
        // SAFETY: what the host passes is correct unless it is null
        if host.is_null() || wanted.is_null() || unsafe { (*host).version.major } < 1 {
            return null();
        }
        // SAFETY: the same as count(). wanted is text that ends in 0
        let (all, wanted) = unsafe { (Self::all(this), CStr::from_ptr(wanted)) };
        let Some(one) = all.iter().map(|one| &one.clap).find(|one| one.product.info.id == wanted) else { return null() };
        catch_panics();
        shielded(|| one.make(host)).unwrap_or_else(|_| {
            complain(&format!("{}: could not be created", one.product.info.name.to_string_lossy()));
            null()
        })
    }
}

impl Listed {
    /// From the type of the product
    pub(crate) const fn of<E: Effect>() -> Self {
        Self::new(Product::of::<E>(), Features::<E>::ALL)
    }
    const fn new(product: Product, features: &'static [*const c_char; MOST_FEATURES]) -> Self {
        let i = product.info;
        Listed {
            descriptor: abi::Descriptor {
                version: abi::VERSION,
                id: i.id.as_ptr(),
                name: i.name.as_ptr(),
                vendor: i.vendor.as_ptr(),
                url: i.url.as_ptr(),
                manual_url: c"".as_ptr(),
                support_url: c"".as_ptr(),
                plugin_version: i.version.as_ptr(),
                description: i.summary.as_ptr(),
                features: features.as_ptr(),
            },
            product,
        }
    }
    /// For tests. From another description of the product
    #[cfg(test)]
    pub(crate) fn from(product: Product) -> Self {
        Self::new(product, Box::leak(Box::new(std::array::from_fn(|i| product.info.features.get(i).map_or(null(), |f| f.as_ptr())))))
    }

    fn make(&self, host: *const abi::Host) -> *const abi::Plugin {
        let clap = abi::Plugin {
            desc: &raw const self.descriptor,
            data: null_mut(),
            init: answer!(|me| -> bool {
                let known = Known { latency: me.find(abi::LATENCY), tail: me.find(abi::TAIL), params: me.find(abi::PARAMS), log: me.find(abi::LOG), state: me.find(abi::STATE), timer: me.find(abi::TIMER) };
                let _ = me.known.set(known);
                true
            }),
            destroy: Self::destroy,
            activate: answer!(|me, rate: f64, _min: u32, _max: u32| -> bool { me.activate(rate) }),
            deactivate: answer!(|me| -> () { me.unit.stop() }),
            start_processing: answer!(|_me| -> bool { true }),
            stop_processing: answer!(|_me| -> () {}),
            reset: answer!(|me| -> () {
                if let Some(mut sound) = me.unit.room.try_enter() {
                    let stage = &mut sound.stage;
                    if shielded(|| stage.reset(&me.unit.it)).is_err() {
                        me.unit.it.fail(stage);
                    }
                }
                me.serve();
            }),
            process: answer!(|me, b: *const abi::Process| -> i32 {
                // SAFETY: as written above
                unsafe { b.as_ref().map_or(abi::PROCESS_ERROR, |b| me.process(b)) }
            }),
            get_extension: Self::get_extension,
            on_main_thread: answer!(|me| -> () {
                me.report();
                me.tell_dirty();
                #[cfg(target_os = "linux")]
                me.beat();
            }),
        };
        let unit = Unit::new(self.product, |_| 0);
        // SAFETY: it is made again below in its real place. Nobody uses it until then
        let (inspector, replay, history, assets) = unsafe { (Unit::inspector(&raw const unit), Unit::replay_switch(&raw const unit), Unit::history(&raw const unit), Unit::assets(&raw const unit)) };
        let plugin = Box::into_raw(Box::new(Plugin {
            clap, inspector, replay, history, assets, unit, host, known: OnceLock::new(), on: Switches::new(true), dirty: AtomicBool::new(false),
            window: Room::new(None),
        }));
        // SAFETY: it has only just been made and cannot be seen from elsewhere. Its place does not change until destroy()
        unsafe {
            (*plugin).clap.data = plugin.cast();
            (*plugin).inspector = Unit::inspector(&raw const (*plugin).unit);
            (*plugin).replay = Unit::replay_switch(&raw const (*plugin).unit);
            (*plugin).history = Unit::history(&raw const (*plugin).unit);
            (*plugin).assets = Unit::assets(&raw const (*plugin).unit);
            &raw const (*plugin).clap
        }
    }

    unsafe extern "C" fn destroy(plugin: *const abi::Plugin) {
        // SAFETY: the host gives back the Box from make() exactly once
        let _ = shielded(|| drop(unsafe { Box::from_raw((*plugin).data.cast::<Plugin>()) }));
    }
    unsafe extern "C" fn get_extension(plugin: *const abi::Plugin, id: *const c_char) -> *const c_void {
        // SAFETY: the same as in answer!
        let me = unsafe { &*(*plugin).data.cast::<Plugin>() };
        // SAFETY: id is text that ends in 0
        if id.is_null() { null() } else { me.extension(unsafe { CStr::from_ptr(id) }) }
    }
}

/// For tests. Makes the entry with these products
#[cfg(test)]
pub(crate) fn factory_of(all: &'static [Member]) -> *const abi::PluginFactory {
    &raw const Box::leak(Box::new(Factory::new(all))).plugins
}

struct Features<E: Effect>(PhantomData<E>);

impl<E: Effect> Features<E> {
    const ALL: &'static [*const c_char; MOST_FEATURES] = &{
        let from = E::Params::INFO.features;
        assert!(from.len() < MOST_FEATURES, "too many features");
        let (mut to, mut i) = ([null(); MOST_FEATURES], 0); // the rest is null
        while i < from.len() {
            to[i] = from[i].as_ptr();
            i += 1;
        }
        to
    };
}

/// Makes the entry from the list of the products in the file
pub struct Mouth<M: Members>(PhantomData<M>);

impl<M: Members> Mouth<M> {
    const FACTORY: &'static Factory = &Factory::new(M::ALL);

    /// What the host sees under the name `clap_entry`
    pub const ENTRY: abi::Entry = {
        unsafe extern "C" fn init(_: *const c_char) -> bool {
            true
        }
        unsafe extern "C" fn deinit() {}
        abi::Entry { version: abi::VERSION, init, deinit, get_factory: Self::get_factory }
    };

    unsafe extern "C" fn get_factory(id: *const c_char) -> *const c_void {
        if id.is_null() {
            return null();
        }
        let factory = std::ptr::from_ref(Self::FACTORY);
        // SAFETY: id is text that ends in 0. factory never goes away
        unsafe { if CStr::from_ptr(id) == abi::PLUGIN_FACTORY { (&raw const (*factory).plugins).cast() } else { null() } }
    }
}
