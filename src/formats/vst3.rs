//! The interface for VST3. It follows the rules of VST3 directly, without a conversion part in between

pub mod abi;
mod view;

use super::{HISTORY, History, Member, Members, REPLAY_SWITCH, ReplaySwitch, Switches, Unit, apart, complain, hush, list};
use crate::effect::PedalKind;
use crate::glue::{Curve, ParamInfo, PluginInfo, WINDOW};
use crate::runtime::denormals::NoDenormals;
use crate::runtime::ports::Further;
use crate::runtime::engine::{Io, Place};
use crate::runtime::inspect::{INSPECTOR, Inspector};
use crate::runtime::instance::{ASK_DIRTY, ASK_REPORT, ASK_RESTART, Instance, Product, Stage, catch_panics, lock, shielded};
use crate::runtime::keys::{Message, around};
use crate::runtime::state::read_state;
use crate::runtime::text::{copy_text, to_utf16};
use crate::runtime::thread;
use crate::runtime::touch::Axis;
use abi::{Answer, Object};
use std::ffi::c_void;
use std::marker::PhantomData;
use std::mem::offset_of;
use std::ptr::{NonNull, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

fn speakers(channels: usize) -> u64 {
    if channels == 2 { abi::STEREO } else { abi::MONO }
}
fn channels_of(speakers: u64) -> usize {
    match speakers {
        abi::STEREO => 2,
        abi::MONO => 1,
        _ => 0,
    }
}

/// Turns a host value into the normalized value of VST3 (always 0 to 1)
fn to_normal(p: &ParamInfo, x: f64) -> f64 {
    if p.curve == Curve::Step { x / p.host_max().max(1.0) } else { x }
}
/// For one with steps, turns it into the number of the step with the formula of the VST3 rules
fn from_normal(p: &ParamInfo, v: f64) -> f64 {
    if p.curve != Curve::Step || !v.is_finite() {
        return p.clean_host(v);
    }
    (v.clamp(0.0, 1.0) * (p.host_max() + 1.0)).floor().min(p.host_max())
}

// ---- Notes, and MIDI controllers ---------------------------------------------

/// In VST3 a controller arrives as "a movement of a knob". This is where the numbers of the hidden knobs for that begin.
/// Bend, wheel, and after them 4 per channel ([`EACH`])
const HANDS: u32 = 0x4D49_0000;
const EACH: [(i16, &str); 4] = [(64, "Pedal"), (120, "Sound off"), (121, "Reset controllers"), (123, "Notes off")];
const HAND_COUNT: u32 = 2 + 16 * EACH.len() as u32;
/// After those, in products with audio.mpe, 6 more per channel. There every channel has a pitch bend of its own
const MORE: [(i16, &str); 6] = [(abi::PITCH_BEND, "Pitch bend"), (abi::CHANNEL_PRESSURE, "Pressure"), (74, "Slide"), (101, "Setting"), (100, "Setting, fine"), (6, "Value")];
const MORE_COUNT: u32 = 16 * MORE.len() as u32;
/// After those, in products with audio.pedals. Their numbers are the same with and without audio.mpe
const FEET: [(i16, &str); 2] = [(66, "Sostenuto"), (67, "Soft pedal")];
const FEET_COUNT: u32 = 16 * FEET.len() as u32;

/// Only in products that receive notes: the lists that there are, as (the first number, how many)
fn hand_lists(info: &PluginInfo) -> [(u32, u32); 3] {
    let only = |is_there: bool, count| if info.notes && is_there { count } else { 0 };
    [(0, only(true, HAND_COUNT)), (HAND_COUNT, only(info.mpe, MORE_COUNT)), (HAND_COUNT + MORE_COUNT, only(info.pedals, FEET_COUNT))]
}
fn hands(it: &Instance) -> u32 {
    hand_lists(it.info()).iter().map(|list| list.1).sum()
}
/// The one at place `i` of all there are
fn hand_at(it: &Instance, mut i: u32) -> Option<u32> {
    for (first, count) in hand_lists(it.info()) {
        if i < count {
            return Some(first + i);
        }
        i -= count;
    }
    None
}
/// Which channel, and which controller of the list
fn each_hand(hand: u32) -> Option<(u8, (i16, &'static str))> {
    let (k, list) = match hand {
        0..2 => return None,
        2..HAND_COUNT => (hand - 2, &EACH[..]),
        _ => (hand - HAND_COUNT).checked_sub(MORE_COUNT).map_or((hand - HAND_COUNT, &MORE[..]), |k| (k, &FEET[..])),
    };
    let k = k as usize;
    Some(((k / list.len()) as u8, list[k % list.len()]))
}
fn hand_of(it: &Instance, param: u32) -> Option<u32> {
    param.checked_sub(HANDS).filter(|hand| hand_lists(it.info()).iter().any(|(first, count)| (*first..first + count).contains(hand)))
}
fn hand_name(hand: u32) -> String {
    match each_hand(hand) {
        None => ["Pitch bend", "Mod wheel"][hand as usize].into(),
        Some((channel, (_, name))) => format!("{name} {}", channel + 1),
    }
}
fn hand_default(hand: u32) -> f64 {
    match each_hand(hand) {
        None if hand == 0 => 0.5,
        Some((_, (abi::PITCH_BEND, _))) => 0.5,
        Some((_, (74, _))) => 64.0 / 127.0,
        _ => 0.0,
    }
}
fn hand_for(channel: i16, controller: i16, info: &PluginInfo) -> Option<u32> {
    let channel = u32::try_from(channel).ok().filter(|channel| *channel < 16)?;
    let more = MORE.iter().position(|x| info.mpe && x.0 == controller);
    let foot = FEET.iter().position(|x| info.pedals && x.0 == controller);
    match controller {
        _ if more.is_some() => more.map(|k| HAND_COUNT + channel * MORE.len() as u32 + k as u32),
        _ if foot.is_some() => foot.map(|k| HAND_COUNT + MORE_COUNT + channel * FEET.len() as u32 + k as u32),
        abi::PITCH_BEND => Some(0),
        1 => Some(1),
        _ => EACH.iter().position(|x| x.0 == controller).map(|k| 2 + channel * EACH.len() as u32 + k as u32),
    }
}
/// A hidden knob became `x` (0 to 1)
fn hand_message(hand: u32, x: f64) -> Message {
    // The middle arrives as 8192/16383, so it is corrected to exactly 0
    let bend = |channel| Message::Bend { channel, to: if (x - 0.5).abs() < 1.0 / 16383.0 { 0.0 } else { (x * 2.0 - 1.0) as f32 } };
    let seven = (x * 127.0).round() as u8;
    let Some((channel, (controller, _))) = each_hand(hand) else {
        return if hand == 1 { Message::Wheel { channel: 0, to: x as f32 } } else { bend(0) };
    };
    match controller {
        abi::PITCH_BEND => bend(channel),
        abi::CHANNEL_PRESSURE => Message::Lean { channel, axis: Axis::Press, to: x as f32 },
        74 => Message::Lean { channel, axis: Axis::Slide, to: around(seven.into(), 64) },
        6 | 100 | 101 => Message::Set { channel, control: controller as u8, to: seven },
        64 => Message::Pedal { channel, kind: PedalKind::Sustain, to: seven },
        66 => Message::Pedal { channel, kind: PedalKind::Sostenuto, to: seven },
        67 => Message::Pedal { channel, kind: PedalKind::Soft, to: seven },
        120 => Message::Cut { channel: Some(channel), key: None },
        121 => Message::Calm { channel },
        _ => Message::Off { channel: Some(channel), key: None, force: 0.0 },
    }
}

/// None for a key or channel that does not exist, and for what products do not receive
fn note(e: &abi::Event) -> Option<Message> {
    if e.kind == abi::EXPRESSION {
        let (what, id, x) = e.expression();
        let (axis, to) = match what {
            abi::TUNING => (Axis::Bend, (x - 0.5) * 240.0),
            abi::BRIGHTNESS => (Axis::Slide, x * 2.0 - 1.0),
            abi::PRESSURE => (Axis::Press, x),
            _ => return None,
        };
        return Some(Message::Move { channel: None, key: None, id: Some(id), axis, to: to as f32 });
    }
    let (Ok(channel @ 0..=15), Ok(key @ 0..=127)) = (u8::try_from(e.channel), u8::try_from(e.key)) else { return None };
    match e.kind {
        abi::NOTE_ON => Some(Message::On { channel, key, force: e.b, id: e.pressed_id() }),
        abi::NOTE_OFF => Some(Message::Off { channel: Some(channel), key: Some(key), force: e.a }),
        abi::KEY_PRESSURE => Some(Message::Move { channel: Some(channel), key: Some(key), id: None, axis: Axis::Press, to: e.a }),
        _ => None,
    }
}

/// What the host can change in a single note: its number in VST3, the name, the unit, the value at rest. In the order of the movements of a finger
const EXPRESSIONS: [(u32, &str, &str, f64); 3] = [(abi::TUNING, "Pitch", "st", 0.5), (abi::BRIGHTNESS, "Slide", "", 0.5), (abi::PRESSURE, "Pressure", "", 0.0)];

/// The notes and controllers that arrived in this block. Taken out in order of time
struct Notes {
    events: *mut Object<abi::Events>, // usable only during this block
    next: i32,
    count: i32,
    note: Option<(usize, Message)>, // the next note, read from events
    hands: Vec<(u32, u32, Message)>, // time, order of arrival, contents. The place is taken at the start
    used: usize,
}
const MOST_HANDS: usize = 4096;

impl Notes {
    fn new() -> Self {
        Notes { events: null_mut(), next: 0, count: 0, note: None, hands: Vec::with_capacity(MOST_HANDS), used: 0 }
    }
    /// # Safety
    /// `events` is null or a correct one that the host prepared
    unsafe fn take(&mut self, events: *mut Object<abi::Events>) {
        self.hands.clear();
        (self.used, self.next, self.count, self.note) = (0, 0, 0, None);
        self.events = events;
        if !events.is_null() {
            // SAFETY: as the caller promised
            self.count = unsafe { ((*(*events).table).count)(events.cast()) };
            self.read();
        }
    }
    /// # Safety
    /// `queue` is a correct one that the host prepared
    unsafe fn take_hand(&mut self, hand: u32, queue: *mut Object<abi::Queue>, count: i32) {
        for i in 0..count {
            let (mut time, mut value) = (0, 0.0);
            // SAFETY: as the caller promised
            if unsafe { ((*(*queue).table).get)(queue.cast(), i, &mut time, &mut value) } != Answer::OK {
                continue;
            }
            let one = (time.max(0) as u32, self.hands.len() as u32, hand_message(hand, value));
            if self.hands.len() < self.hands.capacity() {
                self.hands.push(one);
            } else if let Some(last) = self.hands.last_mut() {
                *last = one; // too many. The movement gets coarser, but where it ends up comes out right
            }
        }
    }
    /// At the same time, the value of a setting (6) comes after the choice of which one (101 and 100). They are different knobs, so their order is lost
    fn sort(&mut self) {
        self.hands.sort_unstable_by_key(|(time, order, message)| (*time, matches!(message, Message::Set { control: 6, .. }), *order));
    }
    fn read(&mut self) {
        self.note = None;
        while self.note.is_none() && self.next < self.count {
            let mut e = abi::Event::default();
            // SAFETY: events lives during this block
            let answer = unsafe { ((*(*self.events).table).get)(self.events.cast(), self.next, &mut e) };
            self.next += 1;
            if answer == Answer::OK {
                self.note = note(&e).map(|message| (e.time.max(0) as usize, message));
            }
        }
    }
    /// The next one before `to`. At the same time, the controller comes first
    fn before(&mut self, to: usize) -> Option<(usize, Message)> {
        let hand = self.hands.get(self.used).map(|x| (x.0 as usize, x.2));
        let first = if hand.is_some_and(|hand| self.note.is_none_or(|note| hand.0 <= note.0)) { hand } else { self.note };
        let first = first.filter(|(time, _)| *time < to)?;
        if Some(first) == hand && self.note.is_none_or(|note| first.0 <= note.0) {
            self.used += 1;
        } else {
            self.read();
        }
        Some(first)
    }
}

// ---- The points that reached the knobs ----------------------------------------

/// The changes that arrived for one knob in this one block. In VST3, the points are joined with straight lines.
/// Before the first point, the rule is that "the current value is at the last sample of the previous block"
struct Feed {
    queue: *mut Object<abi::Queue>, // usable only during this block
    param: usize,
    next: i32,
    count: i32,
    step: bool,
    from: (f64, f64), // the first time and value of the current line
    to: (f64, f64),   // the last time and value
    now: f64,         // how far it has been read
}

impl Feed {
    /// Reads the next point. false if there are no more
    fn read(&mut self) -> bool {
        while self.next < self.count {
            let (mut time, mut value) = (0, 0.0);
            // SAFETY: queue lives during this block
            let answer = unsafe { ((*(*self.queue).table).get)(self.queue.cast(), self.next, &mut time, &mut value) };
            self.next += 1;
            if answer == Answer::OK {
                self.from = self.to;
                self.to = (f64::from(time.max(0)), value);
                return true;
            }
        }
        false
    }
    fn slope(&self) -> f64 {
        (self.to.1 - self.from.1) / (self.to.0 - self.from.0)
    }
    /// Moves on to `x`. The line passed on the way is told to engine
    fn walk(&mut self, x: f64, stage: &mut Stage, it: &Instance) {
        if !self.step && x > self.now && self.to.0 > self.from.0 {
            stage.along(it, self.param, (self.to.1 - self.from.1) * (x - self.now) / (self.to.0 - self.from.0), x - self.now);
        }
        self.now = self.now.max(x);
    }
    fn at(&mut self, x: f64, stage: &mut Stage, it: &Instance) -> f64 {
        while self.to.0 <= x {
            self.walk(self.to.0, stage, it);
            if !self.read() {
                return self.to.1;
            }
        }
        self.walk(x, stage, it);
        if self.step { self.from.1 } else { self.from.1 + self.slope() * (x - self.from.0) }
    }
    /// Whether all the points that arrived have been applied
    fn is_done(&self) -> bool {
        self.next >= self.count && self.to.0 <= self.now
    }
    fn last(&mut self, stage: &mut Stage, it: &Instance) -> f64 {
        loop {
            self.walk(self.to.0, stage, it);
            if !self.read() {
                return self.to.1;
            }
        }
    }
    fn change(&self, normal: f64, stage: &mut Stage, it: &Instance) {
        stage.change(it, self.param, from_normal(it.param(self.param), normal));
    }
}

/// All the changes that arrived in this block. All the place is taken at the start
struct Feeds {
    list: Vec<Feed>,
    tied: Box<[u32]>, // per knob, the number of the latest block in which a point came at the last sample
    block: u32,       // the number of the current block. Never next to the initial 0 in tied
    notes: Option<Notes>, // only in products that receive notes. In the others it is not there, so nothing is done
}

impl Feeds {
    fn new(params: usize, notes: bool) -> Self {
        Feeds { list: Vec::with_capacity(params), tied: vec![0; params].into(), block: 1, notes: notes.then(Notes::new) }
    }

    /// # Safety
    /// `changes` is null or a correct one that the host prepared
    unsafe fn take(&mut self, changes: *mut Object<abi::Changes>, frames: i32, stage: &mut Stage, it: &Instance) {
        self.list.clear();
        if frames > 0 {
            self.block = self.block.wrapping_add(1);
        }
        if changes.is_null() {
            return;
        }
        // SAFETY: as the caller promised. It is the same all through this function
        let table = unsafe { &*(*changes).table };
        // SAFETY: the same
        for i in 0..unsafe { (table.count)(changes.cast()) } {
            // SAFETY: the same
            let queue = unsafe { (table.get)(changes.cast(), i) };
            if queue.is_null() {
                continue;
            }
            // SAFETY: the same
            let (param, count) = unsafe { (((*(*queue).table).param)(queue.cast()), ((*(*queue).table).count)(queue.cast())) };
            let Some(param) = it.index_of(param) else {
                if let (Some(hand), Some(notes)) = (hand_of(it, param), &mut self.notes) {
                    // SAFETY: the same
                    unsafe { notes.take_hand(hand, queue, count) };
                }
                continue;
            };
            let p = it.param(param);
            let before = (-1.0, to_normal(p, stage.value(param)));
            let mut feed = Feed { queue, param, next: 0, count, step: p.curve == Curve::Step, from: before, to: before, now: -1.0 };
            if !feed.read() {
                continue;
            }
            feed.step = feed.step || (frames > 0 && self.only_bends(&feed, frames));
            if self.list.len() < self.tied.len() {
                self.list.push(feed);
            } else {
                let value = feed.last(stage, it);
                feed.change(value, stage, it);
            }
        }
    }

    /// Whether the points come from a host that sends only the bends. By the rules, a host also puts a point at the last sample while the movement lasts.
    /// If neither the previous block nor this one has it, and the first point already differs, how it moved is unknown. It counts as a jump at that point
    fn only_bends(&mut self, feed: &Feed, frames: i32) -> bool {
        let (mut time, mut value) = (0, 0.0);
        // SAFETY: queue lives during this block
        let answer = unsafe { ((*(*feed.queue).table).get)(feed.queue.cast(), feed.count - 1, &mut time, &mut value) };
        let ends = answer == Answer::OK && time >= frames - 1;
        let tied = &mut self.tied[feed.param];
        let started = tied.wrapping_add(1) == self.block;
        if ends {
            *tied = self.block;
        }
        !ends && !started && (feed.to.1 - feed.from.1).abs() > 1e-6
    }

    /// Applies the last value of the points that are left
    fn finish(&mut self, stage: &mut Stage, it: &Instance) {
        for mut feed in self.list.drain(..) {
            // Applying a value again that is already in would erase a value the product set with write() after that
            if !feed.is_done() {
                let value = feed.last(stage, it);
                feed.change(value, stage, it);
            }
        }
    }
}

// ---- The host's IComponentHandler ---------------------------------------------

/// The reference count goes up when this is made and down when it goes away
struct Handler(NonNull<Object<abi::Handler>>);

impl Handler {
    /// # Safety
    /// `raw` is null or a correct one that the host prepared
    unsafe fn new(raw: *mut Object<abi::Handler>) -> Option<Self> {
        let raw = NonNull::new(raw)?;
        // SAFETY: as the caller promised
        unsafe { ((*raw.as_ref().table).unknown.add_ref)(raw.as_ptr().cast()) };
        Some(Handler(raw))
    }
    fn table(&self) -> &abi::Handler {
        // SAFETY: the reference count was raised, so it is alive
        unsafe { &*self.0.as_ref().table }
    }
    fn this(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }
    /// Tells the value in the same form as when the user moves a knob
    fn edit(&self, param: u32, normal: f64) {
        // SAFETY: the same as table()
        unsafe {
            (self.table().begin_edit)(self.this(), param);
            (self.table().perform_edit)(self.this(), param, normal);
            (self.table().end_edit)(self.this(), param);
        }
    }
    fn restart(&self, flags: i32) {
        // SAFETY: the same as table()
        unsafe { (self.table().restart)(self.this(), flags) };
    }
    /// The project has changed in a way the host cannot see from the knobs. Hosts without the second interface are not told
    fn dirty(&self) {
        let mut to = null_mut();
        // SAFETY: the same as table(). What query() returns is a correct one, whose count it has raised
        unsafe {
            if (self.table().unknown.query)(self.this(), &abi::HANDLER_2, &mut to) == Answer::OK
                && let Some(second) = to.cast::<Object<abi::Handler2>>().as_ref()
            {
                ((*second.table).set_dirty)(to, 1);
                ((*second.table).unknown.release)(to);
            }
        }
    }
}
impl Clone for Handler {
    fn clone(&self) -> Self {
        // SAFETY: this is alive, so it is a correct one. It is not null
        unsafe { (self.table().unknown.add_ref)(self.this()) };
        Handler(self.0)
    }
}
impl Drop for Handler {
    fn drop(&mut self) {
        // SAFETY: gives back what was added when it was made
        unsafe { (self.table().unknown.release)(self.this()) };
    }
}

// ---- One plugin ---------------------------------------------------------------

/// The tables of functions, one per interface, are lined up at the head. The host holds a pointer to the table of the interface it uses
#[repr(C)]
struct Component {
    component: *const abi::Component,
    processor: *const abi::Processor,
    controller: *const abi::Controller,
    needs: *const abi::Needs,
    inspect: *const abi::Inspect,
    switch: *const abi::Switch,
    past: *const abi::Past,
    mapping: *const abi::Mapping,
    expressions: *const abi::Expressions,
    fingers: *const abi::Fingers,
    references: AtomicU32,
    inspector: Inspector,
    replay: ReplaySwitch,
    history: History,
    unit: Unit<Feeds>,
    handler: Mutex<Option<Handler>>,
    main: AtomicUsize,        // the id of the main thread
    edited: Box<[AtomicBool]>, // of the values the product decided, the ones not yet told with performEdit()
    edits: AtomicBool,        // whether there are any of them
    on: Switches,             // In VST3, all buses are switched off at first. The main ones are not looked at
    used: AtomicBool,         // whether anything has been processed since the sound was started
    rate: AtomicU64,          // the bits of an f64
}

const COMPONENT: usize = offset_of!(Component, component);
const PROCESSOR: usize = offset_of!(Component, processor);
const CONTROLLER: usize = offset_of!(Component, controller);
const NEEDS: usize = offset_of!(Component, needs);
const INSPECT: usize = offset_of!(Component, inspect);
const SWITCH: usize = offset_of!(Component, switch);
const PAST: usize = offset_of!(Component, past);
const MAPPING: usize = offset_of!(Component, mapping);
const EXPRESS: usize = offset_of!(Component, expressions);
const FINGERS: usize = offset_of!(Component, fingers);

impl Component {
    /// The reference count is 1
    fn make(product: Product) -> *mut Component {
        let params = product.info.params.len();
        let unit = Unit::new(product, |_| Feeds::new(params, product.info.notes));
        // SAFETY: it is made again below in its real place. Nobody uses it until then
        let (inspector, replay, history) = unsafe { (Unit::inspector(&raw const unit), Unit::replay_switch(&raw const unit), Unit::history(&raw const unit)) };
        let this = Box::into_raw(Box::new(Component {
            component: &raw const COMPONENT_TABLE,
            processor: &raw const PROCESSOR_TABLE,
            controller: &raw const CONTROLLER_TABLE,
            needs: &raw const NEEDS_TABLE,
            inspect: &raw const INSPECT_TABLE,
            switch: &raw const SWITCH_TABLE,
            past: &raw const PAST_TABLE,
            mapping: &raw const MAPPING_TABLE,
            expressions: &raw const EXPRESSIONS_TABLE,
            fingers: &raw const FINGERS_TABLE,
            references: AtomicU32::new(1),
            inspector,
            replay,
            history,
            unit,
            handler: Mutex::new(None),
            main: AtomicUsize::new(thread::id()),
            edited: (0..params).map(|_| AtomicBool::new(false)).collect(),
            edits: AtomicBool::new(false),
            on: Switches::new(false),
            used: AtomicBool::new(false),
            rate: AtomicU64::new(48000.0_f64.to_bits()),
        }));
        // SAFETY: it has only just been made and cannot be seen from elsewhere. Its place does not change until the last release()
        unsafe {
            (*this).inspector = Unit::inspector(&raw const (*this).unit);
            (*this).replay = Unit::replay_switch(&raw const (*this).unit);
            (*this).history = Unit::history(&raw const (*this).unit);
        }
        this
    }

    fn set_handler(&self, handler: Option<Handler>) {
        let before = std::mem::replace(&mut *lock(&self.handler), handler);
        drop(before); // only after letting go of the lock. The host may call again inside this
    }

    /// Tells the host about the requests that have piled up.
    /// In VST3 only the main thread can ask. What happened on the audio thread is told the next time this is called
    fn serve(&self) {
        let it = &self.unit.it;
        if it.takes(ASK_REPORT) {
            while let Some(text) = it.report() {
                complain(&text);
            }
        }
        if !self.edits.load(Ordering::Relaxed) && !it.asks(ASK_RESTART | ASK_DIRTY) {
            return;
        }
        let Some(handler) = lock(&self.handler).clone() else { return };
        if self.edits.swap(false, Ordering::Acquire) {
            for (i, edited) in self.edited.iter().enumerate() {
                if edited.swap(false, Ordering::Relaxed) {
                    handler.edit(it.param(i).n, to_normal(it.param(i), it.value(i)));
                }
            }
        }
        if it.takes(ASK_DIRTY) {
            handler.dirty();
        }
        if it.takes(ASK_RESTART) {
            let before = it.starts();
            it.restart_asked();
            handler.restart(abi::LATENCY_CHANGED);
            // By the VST3 rules, this gets the sound stopped and started again. Hosts that only read the latency again are asked in a stronger way
            if it.is_active() && it.starts() == before {
                handler.restart(abi::RELOAD_COMPONENT | abi::LATENCY_CHANGED);
            }
        }
    }
    fn serve_if_main(&self) {
        if thread::id() == self.main.load(Ordering::Relaxed) {
            self.serve();
        }
    }

    fn channels(&self, input: bool, index: i32) -> usize {
        if input && index == 1 { self.unit.it.side_channels() } else { self.unit.it.main_channels() }
    }
    fn buses(&self, media: i32, direction: i32) -> i32 {
        match media {
            abi::AUDIO if direction == abi::INPUT && self.unit.it.info().instrument => 0,
            abi::AUDIO if direction == abi::INPUT && self.unit.it.info().sidechain => 2 + self.unit.it.info().sidechains.len() as i32,
            abi::AUDIO if direction == abi::OUTPUT => 1 + self.unit.it.info().outputs.len() as i32,
            abi::AUDIO => 1,
            abi::EVENT if direction == abi::INPUT => self.unit.it.info().notes.into(),
            abi::EVENT => self.unit.it.info().sends.into(),
            _ => 0,
        }
    }

    // ---- Sound ----

    fn place(stage: &mut Stage, c: &abi::Position) {
        let has = |flag| c.state & flag != 0;
        let mut p = Place { sample: Some(c.project_samples), has_bar: has(abi::HAS_BAR), ..Place::default() };
        let to = &mut p.transport;
        to.playing = has(abi::IS_PLAYING);
        if has(abi::HAS_TEMPO) {
            to.tempo = c.tempo;
        }
        if has(abi::HAS_BEATS) {
            to.beat = c.project_beats;
        }
        if has(abi::HAS_BAR) {
            to.bar = c.bar_beats;
        }
        if has(abi::HAS_METER) {
            to.numerator = c.numerator.try_into().unwrap_or(0);
            to.denominator = c.denominator.try_into().unwrap_or(0);
        }
        stage.place(&p);
    }

    /// # Safety
    /// `d` is a correct one that the host prepared
    unsafe fn process(&self, d: &abi::ProcessData) -> Answer {
        let _guard = NoDenormals::new();
        self.used.store(true, Ordering::Relaxed);
        let frames = d.frames.max(0) as usize;
        let it = &self.unit.it;
        let Some(mut sound) = self.unit.room.try_enter() else {
            // SAFETY: as the caller promised
            unsafe { silence(d, frames) };
            return Answer::BROKEN;
        };
        let (stage, feeds) = sound.both();
        stage.begin(it, frames);
        if frames > 0 {
            if d.context.is_null() {
                stage.place(&Place::default()); // a host that does not give the position
            } else {
                // SAFETY: the same
                Self::place(stage, &unsafe { d.context.read_unaligned() });
            }
        }
        // SAFETY: the same
        unsafe {
            if let Some(notes) = &mut feeds.notes {
                notes.take(d.in_events);
            }
            feeds.take(d.in_changes, d.frames, stage, it);
        }
        if let Some(notes) = &mut feeds.notes {
            notes.sort();
        }
        let mut answer = Answer::OK;
        if frames > 0 && d.sample_size == abi::SAMPLE_32 {
            let mut heard = false;
            if it.is_active() {
                // SAFETY: the same
                heard = shielded(|| unsafe { self.run(d, frames, stage, feeds) }).is_ok();
                if !heard {
                    it.fail(stage);
                    // SAFETY: the same
                    unsafe { self.send_notes(stage, d.out_events, frames - 1) };
                }
            }
            if !heard {
                // SAFETY: the same
                unsafe { silence(d, frames) };
                if stage.is_spoiled() {
                    answer = Answer::BROKEN;
                }
            }
        }
        if frames == 0 && it.is_active() && shielded(|| rest(stage, &mut feeds.notes)).is_err() {
            it.fail(stage);
        }
        feeds.finish(stage, it);
        stage.end(it);
        answer
    }

    /// # Safety
    /// The same as [`Component::process`]
    #[inline]
    unsafe fn run(&self, d: &abi::ProcessData, frames: usize, stage: &mut Stage, feeds: &mut Feeds) {
        let it = &self.unit.it;
        // SAFETY: as the caller promised. It is the same all through this function
        unsafe {
            let sound = |b: &abi::BusBuffers| list(b.buffers.cast::<*const f32>().cast_const(), b.channels.max(0) as usize);
            let inputs = list(d.inputs.cast_const(), d.input_count.max(0) as usize);
            let side = inputs.get(1).filter(|_| self.on.is_on(true, 1));
            let output = d.outputs.cast_const().as_ref().filter(|_| d.output_count > 0).copied();
            let outs = output.map_or(&[][..], |b| list(b.buffers.cast_const(), b.channels.max(0) as usize));
            let mut left = [null_mut(); 2];
            let outs = apart(outs, frames, &mut left);
            let io = Io::new(inputs.first().map_or(&[], sound), side.map_or(&[], sound), outs);
            let mut further = None; // it is large, so it is only filled for those that use it
            let io = io.with(if it.has_further() { Some(self.further(d, outs, further.insert(Further::NOTHING))) } else { None });

            let run = |stage: &mut Stage, mut from, to| {
                while from < to {
                    from = stage.run(&io, from, to);
                    if stage.has_sent() {
                        self.send_notes(stage, d.out_events, frames - 1);
                    }
                    self.send_writes(stage, d.out_changes, from.min(frames - 1));
                }
            };
            let piece = |stage: &mut Stage, notes: &mut Option<Notes>, mut from: usize, to| {
                while let Some((time, message)) = notes.as_mut().and_then(|notes| notes.before(to)) {
                    run(stage, from, time);
                    from = from.max(time);
                    stage.note(message);
                }
                run(stage, from, to);
            };
            // Reads the lines of the knobs at the start of each cell
            let (mut at, mut next, mut more) = (0, 0, !feeds.list.is_empty());
            while more {
                let head = stage.next_head(at, next);
                if head >= frames {
                    break;
                }
                piece(stage, &mut feeds.notes, at, head);
                (at, next, more) = (head, head + 1, false);
                for feed in &mut feeds.list {
                    if !feed.is_done() {
                        let value = feed.at(head as f64, stage, it);
                        feed.change(value, stage, it);
                        more |= !feed.is_done();
                    }
                }
            }
            piece(stage, &mut feeds.notes, at, frames);
            rest(stage, &mut feeds.notes);
            if let Some(b) = output {
                (&raw mut (*d.outputs).silence).write(if stage.has_sounded() { 0 } else { all_silent(b.channels) });
            }
            for i in 1..further.as_ref().map_or(0, |_| d.output_count.max(0) as usize) {
                (&raw mut (*d.outputs.add(i)).silence).write(0);
            }
        }
    }

    /// The buses after the main output and the first side-chain
    ///
    /// # Safety
    /// The same as [`Component::process`]
    #[inline(never)]
    unsafe fn further<'a>(&self, d: &abi::ProcessData, main: &[*mut f32], to: &'a mut Further) -> &'a Further {
        let (it, frames) = (&self.unit.it, d.frames.max(0) as usize);
        // SAFETY: as the caller promised. Further::out() leaves out what would overlap
        unsafe {
            for (i, bus) in list(d.outputs.cast_const(), d.output_count.max(0) as usize).iter().skip(1).take(it.info().outputs.len()).enumerate() {
                let places = list(bus.buffers.cast_const(), bus.channels.max(0) as usize);
                hush(places, frames); // one that is switched off is silent, too
                if self.on.is_on(false, i + 1) {
                    to.out(i, places, it.main_channels(), main, frames);
                }
            }
            for (i, bus) in list(d.inputs.cast_const(), d.input_count.max(0) as usize).iter().skip(2).take(it.info().sidechains.len()).enumerate() {
                if self.on.is_on(true, i + 2) {
                    to.side(i, list(bus.buffers.cast::<*const f32>().cast_const(), bus.channels.max(0) as usize));
                }
            }
        }
        to
    }

    /// Tells the host the notes the product sent. `last` is the last sample of the block
    ///
    /// # Safety
    /// `out` is null or a correct one that the host prepared
    #[inline(never)]
    unsafe fn send_notes(&self, stage: &mut Stage, out: *mut Object<abi::Events>, last: usize) {
        stage.tell_sent(|time, message| {
            let event = match message {
                Message::On { channel, key, force, .. } => abi::Event::key(true, channel, key, force),
                Message::Off { channel: Some(channel), key: Some(key), force } => abi::Event::key(false, channel, key, force),
                _ => match message.to_midi() {
                    Some([status, a, b]) => match status >> 4 {
                        14 => abi::Event::controller(abi::PITCH_BEND as u8, status & 15, a, b),
                        13 => abi::Event::controller(abi::CHANNEL_PRESSURE as u8, status & 15, a, 0),
                        _ => abi::Event::controller(a, status & 15, b, 0),
                    },
                    None => return,
                },
            };
            if !out.is_null() {
                // SAFETY: as the caller promised
                unsafe { ((*(*out).table).add)(out.cast(), &mut abi::Event { time: time.min(last) as i32, ..event }) };
            }
        });
    }

    /// Tells the host the values the product decided by itself.
    /// Only a performEdit() from the main thread is recorded by the host as automation, so they are told that way too
    ///
    /// # Safety
    /// `out` is null or a correct one that the host prepared
    #[inline]
    unsafe fn send_writes(&self, stage: &mut Stage, out: *mut Object<abi::Changes>, time: usize) {
        if !stage.has_writes() {
            return;
        }
        let it = &self.unit.it;
        stage.send_writes(it, false, |i, _| {
            let p = it.param(i);
            if !out.is_null() {
                let mut index = 0;
                // SAFETY: as the caller promised
                unsafe {
                    let queue = ((*(*out).table).add)(out.cast(), &p.n, &mut index);
                    if queue.is_null() {
                        return false;
                    }
                    ((*(*queue).table).add)(queue.cast(), time as i32, to_normal(p, it.value(i)), &mut index);
                }
            }
            self.edited[i].store(true, Ordering::Relaxed);
            self.edits.store(true, Ordering::Release);
            true
        });
    }
}

/// Notes whose time was after the end of the block. They are not lost but delivered at the next start of a cell
fn rest(stage: &mut Stage, notes: &mut Option<Notes>) {
    while let Some((_, message)) = notes.as_mut().and_then(|notes| notes.before(usize::MAX)) {
        stage.note(message);
    }
}

fn all_silent(channels: i32) -> u64 {
    (1_u64 << channels.clamp(0, 63)) - 1
}

/// For example, called although the sound could not be started. Outputs silence
///
/// # Safety
/// `d` is a correct one that the host prepared
#[cold]
unsafe fn silence(d: &abi::ProcessData, frames: usize) {
    if d.outputs.is_null() {
        return;
    }
    for i in 0..d.output_count.max(0) as usize {
        // SAFETY: as the caller promised
        unsafe {
            let b = d.outputs.add(i);
            hush(list((*b).buffers.cast_const(), (*b).channels.max(0) as usize), frames);
            (*b).silence = all_silent((*b).channels);
        }
    }
}

/// If there is an answer, writes it to `to`
///
/// # Safety
/// `to` can be written
unsafe fn give<T>(to: *mut T, answer: Option<T>) -> Answer {
    let Some(answer) = answer else { return Answer::INVALID };
    if to.is_null() {
        return Answer::INVALID;
    }
    // SAFETY: as the caller promised
    unsafe { to.write(answer) };
    Answer::OK
}

/// None for null
///
/// # Safety
/// `text` is null or ends with a 0. Nothing past the 0 is read
unsafe fn read_wide(text: *const u16) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: as the caller promised
    let units: Vec<u16> = (0..128).map(|k| unsafe { text.add(k).read_unaligned() }).take_while(|unit| *unit != 0).collect();
    Some(String::from_utf16_lossy(&units))
}

fn wide<const N: usize>(from: &str) -> [u16; N] {
    let mut to = [0; N];
    to_utf16(&mut to, from);
    to
}
fn narrow<const N: usize>(from: &str) -> [std::ffi::c_char; N] {
    let mut to = [0; N];
    copy_text(&mut to, from);
    to
}

// ---- Functions called by the host ---------------------------------------------

/// `this` points FACE bytes from the head of Component. Even if it panics halfway, nothing leaks to the host
macro_rules! methods {
    ($(fn $name:ident($me:ident $(, $arg:ident: $t:ty)*) -> $r:ty $body:block)*) => { $(
        unsafe extern "system" fn $name<const FACE: usize>(this: *mut c_void $(, $arg: $t)*) -> $r {
            // SAFETY: the host passes what create() or query() returned, and only until the last release()
            let $me = unsafe { &*this.byte_sub(FACE).cast::<Component>() };
            shielded(|| $body).unwrap_or_default()
        }
    )* };
}

unsafe extern "system" fn query<const FACE: usize>(this: *mut c_void, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
    // SAFETY: the same as in methods!. id and to are correct ones that the host prepared
    unsafe {
        let info = (*this.byte_sub(FACE).cast::<Component>()).unit.it.info();
        let face = match id.read_unaligned() {
            abi::UNKNOWN | abi::PLUGIN_BASE | abi::COMPONENT => COMPONENT,
            abi::PROCESSOR => PROCESSOR,
            abi::CONTROLLER => CONTROLLER,
            abi::NEEDS => NEEDS,
            abi::MAPPING if info.notes => MAPPING,
            abi::EXPRESSIONS if info.mpe => EXPRESS,
            abi::FINGERS if info.mpe => FINGERS,
            id if id == *INSPECTOR => INSPECT,
            id if id == *REPLAY_SWITCH => SWITCH,
            id if id == *HISTORY => PAST,
            _ => {
                to.write(null_mut());
                return Answer::NO_INTERFACE;
            }
        };
        let me = this.byte_sub(FACE).cast::<Component>();
        (*me).references.fetch_add(1, Ordering::Relaxed);
        to.write(me.byte_add(face).cast());
    }
    Answer::OK
}
unsafe extern "system" fn release<const FACE: usize>(this: *mut c_void) -> u32 {
    // SAFETY: the same as in methods!
    unsafe {
        let me = this.byte_sub(FACE).cast::<Component>();
        let left = (*me).references.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            // Turns it back into the Box from make(). Nobody uses it any more
            let _ = shielded(|| drop(Box::from_raw(me)));
        }
        left
    }
}

// SAFETY (inside every methods! from here down): the pointers passed in are correct ones that the host prepared as VST3 prescribes
methods! {
    fn add_ref(me) -> u32 { me.references.fetch_add(1, Ordering::Relaxed) + 1 }

    fn initialize(me, _host: *mut c_void) -> Answer {
        me.main.store(thread::id(), Ordering::Relaxed);
        Answer::OK
    }
    fn terminate(me) -> Answer {
        me.unit.stop();
        me.set_handler(None);
        Answer::OK
    }
    fn inspector(me) -> *const Inspector { &raw const me.inspector }
    fn replay_switch(me) -> *const ReplaySwitch { &raw const me.replay }
    fn history(me) -> *const History { &raw const me.history }

    // ---- Buses ----

    fn controller_class(_me, _to: *mut abi::Id) -> Answer { Answer::NOT_IMPLEMENTED } // one and the same object takes care of sound and settings
    fn set_io_mode(_me, _mode: i32) -> Answer { Answer::NOT_IMPLEMENTED }
    fn routing_info(_me, _from: *mut c_void, _to: *mut c_void) -> Answer { Answer::NOT_IMPLEMENTED }

    fn bus_count(me, media: i32, direction: i32) -> i32 { me.buses(media, direction) }
    fn bus_info(me, media: i32, direction: i32, index: i32, to: *mut abi::BusInfo) -> Answer {
        let (info, side, input) = (me.unit.it.info(), index != 0, direction == abi::INPUT);
        let name = match index {
            _ if media == abi::EVENT => "Notes",
            0 => if input { "Input" } else { "Output" },
            1 if input => "Sidechain",
            2.. if input => info.sidechains.get(index as usize - 2).map_or("", |port| port.name),
            _ => info.outputs.get((index as usize).wrapping_sub(1)).map_or("", |port| port.name),
        };
        let info = (0..me.buses(media, direction)).contains(&index).then(|| abi::BusInfo {
            media,
            direction,
            channels: if media == abi::EVENT { 16 } else { me.channels(input, index) as i32 },
            name: wide(name),
            kind: side.into(),
            flags: if side { 0 } else { abi::IS_DEFAULT_ACTIVE },
        });
        // SAFETY: as written above
        unsafe { give(to, info) }
    }
    fn activate_bus(me, media: i32, direction: i32, index: i32, on: u8) -> Answer {
        if !(0..me.buses(media, direction)).contains(&index) {
            return Answer::INVALID;
        }
        if media == abi::AUDIO && index > 0 {
            me.on.set(direction == abi::INPUT, index as usize, on != 0);
        }
        Answer::OK
    }
    fn set_bus_arrangements(me, inputs: *mut u64, input_count: i32, outputs: *mut u64, output_count: i32) -> Answer {
        if input_count < 0 || output_count < 0 || (input_count > 0 && inputs.is_null()) || (output_count > 0 && outputs.is_null()) {
            return Answer::INVALID;
        }
        // SAFETY: as written above
        let (inputs, outputs) = unsafe { (list(inputs.cast_const(), input_count as usize), list(outputs.cast_const(), output_count as usize)) };
        // The buses after the main output and the first side-chain have as many channels as the main output
        let fits = |list: &[u64], main: u64| list.iter().all(|one| [main, abi::NO_SPEAKERS].contains(one));
        let &[output, ref outs @ ..] = outputs else { return Answer::NO };
        if [input_count, output_count] != [abi::INPUT, abi::OUTPUT].map(|direction| me.buses(abi::AUDIO, direction)) || !fits(outs, output) {
            return Answer::NO;
        }
        if inputs.is_empty() {
            return me.unit.it.layout(channels_of(output), 0).into();
        }
        let &[main, ref rest @ ..] = inputs else { return Answer::NO };
        if main != output || !fits(rest.get(1..).unwrap_or_default(), main) {
            return Answer::NO;
        }
        let side = match rest {
            [] => 0,
            [abi::NO_SPEAKERS, ..] => me.unit.it.side_channels(), // a request not to use the side-chain. Only the main arrangement is changed
            [side, ..] => channels_of(*side),
        };
        me.unit.it.layout(channels_of(main), side).into()
    }
    fn bus_arrangement(me, direction: i32, index: i32, to: *mut u64) -> Answer {
        let known = (0..me.buses(abi::AUDIO, direction)).contains(&index);
        // SAFETY: as written above
        unsafe { give(to, known.then(|| speakers(me.channels(direction == abi::INPUT, index)))) }
    }

    // ---- Start and end ----

    fn can_process_sample_size(_me, size: i32) -> Answer { (size == abi::SAMPLE_32).into() }
    fn setup_processing(me, setup: *mut abi::ProcessSetup) -> Answer {
        // SAFETY: as written above
        let Some(setup) = (unsafe { setup.as_ref() }) else { return Answer::INVALID };
        if me.unit.it.is_active() || setup.sample_size != abi::SAMPLE_32 {
            return Answer::NO;
        }
        me.rate.store(setup.rate.to_bits(), Ordering::Relaxed);
        me.unit.it.offline(setup.mode == abi::OFFLINE);
        Answer::OK
    }
    fn set_active(me, on: u8) -> Answer {
        me.used.store(false, Ordering::Relaxed);
        if on == 0 {
            me.unit.stop();
            return Answer::OK;
        }
        let it = &me.unit.it;
        let rate = f64::from_bits(me.rate.load(Ordering::Relaxed));
        let started = it.is_active() || me.unit.room.enter().is_some_and(|mut sound| it.activate(&mut sound.stage, rate));
        me.serve_if_main();
        started.into()
    }
    fn set_processing(me, on: u8) -> Answer {
        // Going on after a stop. No earlier sound is left
        if on != 0
            && me.used.swap(false, Ordering::Relaxed)
            && let Some(mut sound) = me.unit.room.enter()
        {
            let stage = &mut sound.stage;
            if shielded(|| stage.reset(&me.unit.it)).is_err() {
                me.unit.it.fail(stage);
            }
        }
        Answer::OK
    }
    fn latency(me) -> u32 { me.unit.it.latency() }
    fn tail(me) -> u32 { me.unit.it.tail() }
    fn needs(_me) -> u32 {
        abi::NEEDS_PLAYING | abi::NEEDS_TEMPO | abi::NEEDS_METER | abi::NEEDS_BEATS | abi::NEEDS_BAR
    }
    fn process(me, data: *mut abi::ProcessData) -> Answer {
        // SAFETY: as written above
        unsafe { data.as_ref().map_or(Answer::INVALID, |data| me.process(data)) }
    }

    // ---- State ----

    fn get_state(me, to: *mut Object<abi::Stream>) -> Answer {
        if to.is_null() {
            return Answer::INVALID;
        }
        let mut data = me.unit.it.save();
        let mut rest = &mut data[..];
        while !rest.is_empty() {
            let mut n = 0;
            // SAFETY: as written above
            let answer = unsafe { ((*(*to).table).write)(to.cast(), rest.as_mut_ptr().cast(), rest.len() as i32, &mut n) };
            match usize::try_from(n) {
                Ok(n) if answer == Answer::OK && (1..=rest.len()).contains(&n) => rest = &mut rest[n..],
                _ => return Answer::NO,
            }
        }
        Answer::OK
    }
    fn set_state(me, from: *mut Object<abi::Stream>) -> Answer {
        if from.is_null() {
            return Answer::INVALID;
        }
        let data = read_state(|to| {
            let mut n = 0;
            // SAFETY: as written above
            let answer = unsafe { ((*(*from).table).read)(from.cast(), to.as_mut_ptr().cast(), to.len().min(1 << 20) as i32, &mut n) };
            usize::try_from(n).ok().filter(|n| answer == Answer::OK || *n > 0)
        });
        let loaded = data.is_some_and(|data| me.unit.it.load(&data));
        me.serve_if_main();
        loaded.into()
    }
    fn set_component_state(_me, _from: *mut Object<abi::Stream>) -> Answer { Answer::OK } // it is one and the same object, so set_state() has already done it

    // ---- Knobs ----

    fn assignment(me, bus: i32, channel: i16, controller: i16, to: *mut u32) -> Answer {
        let hand = hand_for(channel, controller, me.unit.it.info()).filter(|_| bus == 0 && me.unit.it.info().notes);
        // SAFETY: as written above
        hand.map_or(Answer::NO, |hand| unsafe { give(to, Some(HANDS + hand)) })
    }
    fn expression_count(me, bus: i32, channel: i16) -> i32 {
        if me.unit.it.info().mpe && bus == 0 && (0..16).contains(&channel) { EXPRESSIONS.len() as i32 } else { 0 }
    }
    fn expression_info(_me, bus: i32, channel: i16, index: i32, to: *mut abi::ExpressionInfo) -> Answer {
        let one = usize::try_from(index).ok().and_then(|i| EXPRESSIONS.get(i)).filter(|_| bus == 0 && (0..16).contains(&channel));
        let info = one.map(|(id, name, units, default)| abi::ExpressionInfo {
            id: *id,
            title: wide(name),
            short_title: wide(name),
            units: wide(units),
            unit: 0,
            default: *default,
            min: 0.0,
            max: 1.0,
            step_count: 0,
            gap: 0,
            param: u32::MAX,
            flags: if *default > 0.0 { abi::HAS_MIDDLE } else { 0 },
        });
        // SAFETY: as written above
        unsafe { give(to, info) }
    }
    fn expression_text(_me, _bus: i32, _channel: i16, what: u32, value: f64, to: *mut [u16; 128]) -> Answer {
        let text = match what {
            abi::TUNING => format!("{:.2}", (value - 0.5) * 240.0),
            abi::BRIGHTNESS => format!("{:.2}", value * 2.0 - 1.0),
            abi::PRESSURE => format!("{value:.2}"),
            _ => return Answer::NO,
        };
        // SAFETY: as written above
        unsafe { give(to, Some(wide(&text))) }
    }
    fn expression_value(_me, _bus: i32, _channel: i16, what: u32, text: *const u16, to: *mut f64) -> Answer {
        // SAFETY: as written above
        let x = unsafe { read_wide(text) }.and_then(|text| text.trim().parse::<f64>().ok()).filter(|x| x.is_finite());
        let value = x.and_then(|x| match what {
            abi::TUNING => Some(x / 240.0 + 0.5),
            abi::BRIGHTNESS => Some(x * 0.5 + 0.5),
            abi::PRESSURE => Some(x),
            _ => None,
        });
        // SAFETY: as written above
        unsafe { give(to, value.map(|x| x.clamp(0.0, 1.0))) }
    }
    // the movements of a finger are numbered in the order of EXPRESSIONS
    fn fill_fingers(me, bus: i32, channel: i16, to: *mut abi::FingerList) -> Answer {
        if !me.unit.it.info().mpe || bus != 0 || !(0..16).contains(&channel) || to.is_null() {
            return Answer::NO;
        }
        // SAFETY: the host prepared a list of as many as it says
        unsafe {
            let abi::FingerList { count, list } = to.read_unaligned();
            for i in 0..if list.is_null() { 0 } else { count as usize } {
                let mut finger = list.add(i).read_unaligned();
                finger.what = EXPRESSIONS.get(finger.movement as usize).map_or(abi::NOTHING, |x| x.0);
                list.add(i).write_unaligned(finger);
            }
        }
        Answer::OK
    }
    fn param_count(me) -> i32 { (me.unit.it.info().params.len() as u32 + hands(&me.unit.it)) as i32 }
    fn param_info(me, index: i32, to: *mut abi::ParamInfo) -> Answer {
        let p = usize::try_from(index).ok().and_then(|i| me.unit.it.info().params.get(i));
        let flag = |on: bool, flag| if on { flag } else { 0 };
        let info = p.map(|p| abi::ParamInfo {
            id: p.n,
            title: wide(p.name),
            short_title: wide(p.name),
            units: [0; 128],
            step_count: p.steps.len().saturating_sub(1) as i32,
            default: to_normal(p, p.default_host()),
            unit: 0,
            flags: flag(p.automate, abi::CAN_AUTOMATE) | flag(p.steps.len() > 2, abi::IS_LIST) | flag(p.is_bypass(), abi::IS_BYPASS),
        });
        let first = me.unit.it.info().params.len();
        let hand = usize::try_from(index).ok().and_then(|i| i.checked_sub(first)).and_then(|i| hand_at(&me.unit.it, i as u32));
        let info = info.or_else(|| hand.map(|hand| abi::ParamInfo {
            id: HANDS + hand,
            title: wide(&hand_name(hand)),
            short_title: wide(&hand_name(hand)),
            units: [0; 128],
            step_count: 0,
            default: hand_default(hand),
            unit: 0,
            flags: abi::IS_HIDDEN,
        }));
        // SAFETY: as written above
        unsafe { give(to, info) }
    }
    fn to_text(me, param: u32, value: f64, to: *mut [u16; 128]) -> Answer {
        let Some(i) = me.unit.it.index_of(param) else {
            // SAFETY: as written above
            return hand_of(&me.unit.it, param).map_or(Answer::NO, |_| unsafe { give(to, Some(wide(&format!("{value:.3}")))) });
        };
        let p = me.unit.it.param(i);
        // SAFETY: as written above
        unsafe { give(to, Some(wide(&p.format(from_normal(p, value))))) }
    }
    fn from_text(me, param: u32, text: *const u16, to: *mut f64) -> Answer {
        // SAFETY: as written above
        let Some(text) = (unsafe { read_wide(text) }) else { return Answer::NO };
        let x = match me.unit.it.index_of(param) {
            Some(i) => me.unit.it.param(i).parse(&text).map(|x| to_normal(me.unit.it.param(i), x)),
            None => hand_of(&me.unit.it, param).and_then(|_| text.trim().parse().ok()).filter(|x| (0.0..=1.0).contains(x)),
        };
        // SAFETY: as written above
        x.map_or(Answer::NO, |x| unsafe { give(to, Some(x)) })
    }
    fn to_plain(me, param: u32, value: f64) -> f64 {
        let Some(i) = me.unit.it.index_of(param) else { return value };
        let p = me.unit.it.param(i);
        p.to_plain(from_normal(p, value))
    }
    fn from_plain(me, param: u32, plain: f64) -> f64 {
        let Some(i) = me.unit.it.index_of(param) else { return plain };
        let p = me.unit.it.param(i);
        to_normal(p, p.to_host(plain))
    }
    fn value(me, param: u32) -> f64 {
        me.serve();
        let it = &me.unit.it;
        let Some(i) = it.index_of(param) else { return hand_of(it, param).map_or(0.0, hand_default) };
        to_normal(it.param(i), it.value(i))
    }
    fn set_value(me, param: u32, value: f64) -> Answer {
        let it = &me.unit.it;
        let Some(i) = it.index_of(param) else { return if hand_of(it, param).is_some() { Answer::OK } else { Answer::INVALID } };
        it.show(i, ParamInfo::finer(it.value(i), from_normal(it.param(i), value)));
        me.serve();
        Answer::OK
    }
    fn set_component_handler(me, handler: *mut Object<abi::Handler>) -> Answer {
        // SAFETY: as written above
        me.set_handler(unsafe { Handler::new(handler) });
        Answer::OK
    }
    fn create_view(me, name: *const std::ffi::c_char) -> *mut c_void {
        // SAFETY: as written above. me points to the head of Component, and the reference count keeps it alive until the window goes away
        if WINDOW && !name.is_null() && unsafe { std::ffi::CStr::from_ptr(name) } == abi::EDITOR {
            return view::View::make(me).cast();
        }
        null_mut()
    }
}

const fn unknown<const FACE: usize>() -> abi::Unknown {
    abi::Unknown { query: query::<FACE>, add_ref: add_ref::<FACE>, release: release::<FACE> }
}
const fn base<const FACE: usize>() -> abi::Base {
    abi::Base { unknown: unknown::<FACE>(), initialize: initialize::<FACE>, terminate: terminate::<FACE> }
}

static COMPONENT_TABLE: abi::Component = abi::Component {
    base: base::<COMPONENT>(),
    controller_class: controller_class::<COMPONENT>,
    set_io_mode: set_io_mode::<COMPONENT>,
    bus_count: bus_count::<COMPONENT>,
    bus_info: bus_info::<COMPONENT>,
    routing_info: routing_info::<COMPONENT>,
    activate_bus: activate_bus::<COMPONENT>,
    set_active: set_active::<COMPONENT>,
    set_state: set_state::<COMPONENT>,
    get_state: get_state::<COMPONENT>,
};
static PROCESSOR_TABLE: abi::Processor = abi::Processor {
    unknown: unknown::<PROCESSOR>(),
    set_bus_arrangements: set_bus_arrangements::<PROCESSOR>,
    bus_arrangement: bus_arrangement::<PROCESSOR>,
    can_process_sample_size: can_process_sample_size::<PROCESSOR>,
    latency: latency::<PROCESSOR>,
    setup_processing: setup_processing::<PROCESSOR>,
    set_processing: set_processing::<PROCESSOR>,
    process: process::<PROCESSOR>,
    tail: tail::<PROCESSOR>,
};
static CONTROLLER_TABLE: abi::Controller = abi::Controller {
    base: base::<CONTROLLER>(),
    set_component_state: set_component_state::<CONTROLLER>,
    set_state: set_state::<CONTROLLER>,
    get_state: get_state::<CONTROLLER>,
    param_count: param_count::<CONTROLLER>,
    param_info: param_info::<CONTROLLER>,
    to_text: to_text::<CONTROLLER>,
    from_text: from_text::<CONTROLLER>,
    to_plain: to_plain::<CONTROLLER>,
    to_normal: from_plain::<CONTROLLER>,
    value: value::<CONTROLLER>,
    set_value: set_value::<CONTROLLER>,
    set_handler: set_component_handler::<CONTROLLER>,
    create_view: create_view::<CONTROLLER>,
};
static NEEDS_TABLE: abi::Needs = abi::Needs { unknown: unknown::<NEEDS>(), needs: needs::<NEEDS> };
static EXPRESSIONS_TABLE: abi::Expressions = abi::Expressions {
    unknown: unknown::<EXPRESS>(),
    count: expression_count::<EXPRESS>,
    info: expression_info::<EXPRESS>,
    to_text: expression_text::<EXPRESS>,
    from_text: expression_value::<EXPRESS>,
};
static FINGERS_TABLE: abi::Fingers = abi::Fingers { unknown: unknown::<FINGERS>(), fill: fill_fingers::<FINGERS> };
static MAPPING_TABLE: abi::Mapping = abi::Mapping { unknown: unknown::<MAPPING>(), assignment: assignment::<MAPPING> };
static INSPECT_TABLE: abi::Inspect = abi::Inspect { unknown: unknown::<INSPECT>(), inspector: inspector::<INSPECT> };
static SWITCH_TABLE: abi::Switch = abi::Switch { unknown: unknown::<SWITCH>(), replay_switch: replay_switch::<SWITCH> };
static PAST_TABLE: abi::Past = abi::Past { unknown: unknown::<PAST>(), history: history::<PAST> };

// ---- Entry --------------------------------------------------------------------

/// The list of all products in the file. There for as long as the file is loaded
#[repr(C)]
struct Factory {
    table: *const abi::Factory,
    all: &'static [Member],
}

static FACTORY_TABLE: abi::Factory = abi::Factory {
    unknown: abi::Unknown { query: Factory::query, add_ref: Factory::one, release: Factory::one },
    info: Factory::info,
    count: Factory::count,
    class_info: Factory::class_info,
    create: Factory::create,
    class_info_2: Factory::class_info_2,
    class_info_unicode: Factory::class_info_unicode,
    set_host: Factory::set_host,
};

impl Factory {
    /// # Safety
    /// `this` is what `Mouth::factory()` returned
    unsafe fn all(this: *mut c_void) -> &'static [Member] {
        // SAFETY: as the caller promised
        unsafe { (*this.cast::<Factory>()).all }
    }
    /// The description of the product with this number. None if there is none
    ///
    /// # Safety
    /// The same as all()
    unsafe fn listed(this: *mut c_void, index: i32) -> Option<&'static PluginInfo> {
        // SAFETY: as the caller promised
        unsafe { Self::all(this) }.get(usize::try_from(index).ok()?).map(|one| one.product.info)
    }

    unsafe extern "system" fn query(this: *mut c_void, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
        // SAFETY: id and to are correct ones that the host prepared
        unsafe {
            let known = matches!(id.read_unaligned(), abi::UNKNOWN | abi::FACTORY | abi::FACTORY_2 | abi::FACTORY_3);
            to.write(if known { this } else { null_mut() });
            if known { Answer::OK } else { Answer::NO_INTERFACE }
        }
    }
    unsafe extern "system" fn one(_: *mut c_void) -> u32 {
        1
    }
    unsafe extern "system" fn count(this: *mut c_void) -> i32 {
        // SAFETY: this is the correct one that the host passes
        unsafe { Self::all(this) }.len() as i32
    }
    unsafe extern "system" fn info(this: *mut c_void, to: *mut abi::FactoryInfo) -> Answer {
        // SAFETY: this and to are correct ones that the host passes. The same for the 3 below
        unsafe {
            // the maker of the file is that of the first one. Each product tells its own as well
            give(to, Self::listed(this, 0).map(|i| abi::FactoryInfo { vendor: narrow(&i.vendor.to_string_lossy()), url: narrow(&i.url.to_string_lossy()), email: [0; 128], flags: abi::IS_UNICODE }))
        }
    }
    unsafe extern "system" fn class_info(this: *mut c_void, index: i32, to: *mut abi::ClassInfo) -> Answer {
        // SAFETY: the same as info()
        unsafe {
            let info = |i: &PluginInfo| abi::ClassInfo { id: abi::class_id(i), cardinality: abi::MANY, category: narrow(abi::AUDIO_EFFECT), name: narrow(&i.name.to_string_lossy()) };
            give(to, Self::listed(this, index).map(info))
        }
    }
    unsafe extern "system" fn class_info_2(this: *mut c_void, index: i32, to: *mut abi::ClassInfo2) -> Answer {
        // SAFETY: the same as info()
        unsafe {
            let info = |i: &PluginInfo| abi::ClassInfo2 {
                id: abi::class_id(i),
                cardinality: abi::MANY,
                category: narrow(abi::AUDIO_EFFECT),
                name: narrow(&i.name.to_string_lossy()),
                flags: 0,
                sub_categories: narrow(i.vst3_features),
                vendor: narrow(&i.vendor.to_string_lossy()),
                version: narrow(&i.version.to_string_lossy()),
                sdk_version: narrow(abi::SDK),
            };
            give(to, Self::listed(this, index).map(info))
        }
    }
    unsafe extern "system" fn class_info_unicode(this: *mut c_void, index: i32, to: *mut abi::ClassInfoW) -> Answer {
        // SAFETY: the same as info()
        unsafe {
            let info = |i: &PluginInfo| abi::ClassInfoW {
                id: abi::class_id(i),
                cardinality: abi::MANY,
                category: narrow(abi::AUDIO_EFFECT),
                name: wide(&i.name.to_string_lossy()),
                flags: 0,
                sub_categories: narrow(i.vst3_features),
                vendor: wide(&i.vendor.to_string_lossy()),
                version: wide(&i.version.to_string_lossy()),
                sdk_version: wide(abi::SDK),
            };
            give(to, Self::listed(this, index).map(info))
        }
    }
    unsafe extern "system" fn set_host(_: *mut c_void, _host: *mut c_void) -> Answer {
        Answer::OK
    }
    unsafe extern "system" fn create(this: *mut c_void, class: *const abi::Id, id: *const abi::Id, to: *mut *mut c_void) -> Answer {
        // SAFETY: all of them are correct ones that the host passes
        unsafe {
            to.write(null_mut());
            let class = class.read_unaligned();
            let Some(product) = Self::all(this).iter().map(|one| one.product).find(|one| abi::class_id(one.info) == class) else { return Answer::NO_INTERFACE };
            catch_panics();
            let Ok(component) = shielded(|| Component::make(product)) else {
                complain(&format!("{}: could not be created", product.info.name.to_string_lossy()));
                return Answer::NO;
            };
            let answer = query::<COMPONENT>(component.cast(), id, to);
            release::<COMPONENT>(component.cast());
            answer
        }
    }
}

/// For tests. Makes the entry with these products
#[cfg(test)]
pub(crate) fn factory_of(all: &'static [Member]) -> *mut Object<abi::Factory> {
    Box::into_raw(Box::new(Factory { table: &raw const FACTORY_TABLE, all })).cast()
}

/// Makes the entry from the list of the products in the file
pub struct Mouth<M: Members>(PhantomData<M>);

impl<M: Members> Mouth<M> {
    const FACTORY: &'static Factory = &Factory { table: &raw const FACTORY_TABLE, all: M::ALL };

    /// What the function named `GetPluginFactory` returns
    pub fn factory() -> *mut c_void {
        std::ptr::from_ref(Self::FACTORY).cast_mut().cast()
    }
}
