//! A product whose sound is written in another language (docs/spec.md 6.9). Here the other language is Rust too, seen only through the shapes of C.
//! tests/core.rs does the same with a real C compiler

use super::*;
use crate::effect::{Cut, GRID, Note, Pedal, PedalKind, Touch};
use crate::foreign::{Foreign, Table, Wire, Wired, WiredBlock, WiredContext, WiredCut, WiredKnob, WiredNote, WiredPedal, WiredSaved, WiredSetup, WiredTouch, WiredTransport};
use crate::glue::{ActionInfo, Held, Reading, ReadoutInfo, SavedInfo};
use crate::params::Saved;
use crate::runtime::core::make;
use crate::view::beat;
use crate::view::button::Feel;
use crate::view::gauge;

/// The state that the other language would hold
struct State {
    rate: f64,
    seen: Vec<String>,
    at: usize,
}
const fn empty() -> Table {
    Table {
        header: 7, create: Some(create), destroy: Some(destroy), prepare: None, reset: None, control: None, note: None, touch: None, pedal: None, cut: None, process: Some(process), latency: None,
        tail: None, memory: None,
    }
}
static BARE: Table = empty();
static FULL: Table = Table {
    prepare: Some(prepare), reset: Some(reset), control: Some(control), note: Some(note), touch: Some(touch), pedal: Some(pedal), cut: Some(cut), latency: Some(latency), tail: Some(tail), memory: Some(memory), ..empty()
};
static OLD: Table = Table { header: 6, ..empty() };
static LAME: Table = Table { process: None, ..empty() };
static POOR: Table = Table { create: Some(create_none), ..empty() };
static SAVES: Table = Table { control: Some(control_saved), process: Some(process_saved), ..empty() };
static SENDS: Table = Table { note: Some(note_sent), process: Some(process_sent), ..empty() };
static LATER: Table = Table { prepare: Some(prepare_none), ..empty() };

unsafe extern "C" fn create() -> *mut c_void {
    ALIVE.set(ALIVE.get() + 1);
    Box::into_raw(Box::new(State { rate: 0.0, seen: Vec::new(), at: 0 })).cast()
}
unsafe extern "C" fn create_none() -> *mut c_void {
    null_mut()
}
unsafe extern "C" fn destroy(it: *mut c_void) {
    ALIVE.set(ALIVE.get() - 1);
    // SAFETY: made by create(), and given back once
    SEEN.set(unsafe { Box::from_raw(it.cast::<State>()) }.seen);
}
fn state<'a>(it: *const c_void) -> &'a mut State {
    // SAFETY: made by create(), and used by one at a time
    unsafe { &mut *it.cast_mut().cast::<State>() }
}
fn knobs<'a>(p: *const WiredKnob) -> &'a [WiredKnob] {
    // SAFETY: this product has 4 knobs
    unsafe { std::slice::from_raw_parts(p, 4) }
}
/// What comes after the 4 knobs, in the products that save something
fn saved<'a>(p: *const WiredKnob) -> &'a [WiredSaved] {
    // SAFETY: these products save 2 rows of numbers
    unsafe { std::slice::from_raw_parts(p.add(4).cast(), 2) }
}
/// While Mode is B, keeps the level in the first row. Plays the sum of both rows
unsafe extern "C" fn control_saved(it: *mut c_void, p: *const WiredKnob, cx: *const WiredContext) {
    // SAFETY: good until this returns
    unsafe {
        let [one, two] = saved(p) else { unreachable!() };
        let now = |row: &WiredSaved| std::slice::from_raw_parts(row.now, row.count as usize).to_vec();
        let (first, second) = (now(one), now(two));
        if state(it).seen.len() < 40 {
            state(it).seen.push(format!("{first:?} {} {second:?} {}", one.changed, two.changed));
        }
        let [_, level, mode, _] = *knobs(p) else { unreachable!() };
        if mode.step == 1 {
            let more = [level.target, level.target, f32::NAN]; // what is not a number stays as it was
            ((*(*cx).door).keep)(cx, one, more.as_ptr());
        }
    }
}
unsafe extern "C" fn process_saved(_: *mut c_void, p: *const WiredKnob, b: *const WiredBlock) {
    // SAFETY: good until this returns
    unsafe {
        let b = &*b;
        let sum: f32 = saved(p).iter().flat_map(|row| std::slice::from_raw_parts(row.now, row.count as usize)).sum();
        for c in 0..b.channels as usize {
            (0..b.frames as usize).for_each(|i| *b.output[c].add(i) = *b.input[c].add(i) + sum);
        }
    }
}
unsafe extern "C" fn prepare(it: *mut c_void, _: *const WiredKnob, s: *const WiredSetup) -> bool {
    // SAFETY: good until this returns
    let s = unsafe { &*s };
    state(it).rate = s.rate;
    state(it).seen.push(format!("prepare {} {} {} {}", s.rate, s.channels, s.offline, s.live));
    true
}
unsafe extern "C" fn prepare_none(_: *mut c_void, _: *const WiredKnob, _: *const WiredSetup) -> bool {
    false
}
unsafe extern "C" fn reset(it: *mut c_void) {
    state(it).seen.push("reset".into());
    state(it).at = 0;
}
/// Asks for everything there is to ask
unsafe extern "C" fn control(it: *mut c_void, p: *const WiredKnob, cx: *const WiredContext) {
    // SAFETY: good until this returns, and so are the functions in it
    unsafe {
        let door = &*(*cx).door;
        let mut t = WiredTransport { tempo: 0.0, beat: 0.0, bar: 0.0, numerator: 0, denominator: 0, playing: false };
        (door.transport)(cx, &mut t);
        let [gain, level, mode, size] = *knobs(p) else { unreachable!() };
        let it = state(it);
        if it.seen.len() < 40 {
            it.seen.push(format!(
                "control {} {} {} {} {:?} | {} {} {} {} | {} {}",
                (*cx).rate, (door.grid)(cx), (door.bend)(cx, 0), (door.wheel)(cx, 0), t, gain.now, level.target, mode.step, size.step, mode.changed, size.slot
            ));
        }
        (door.show)(cx, 256, 3.0);
        (door.show)(cx, 256, 2.0); // the largest stays
        (door.show)(cx, 1, 3.0);
        (door.show)(cx, 1, 2.0); // the last stays
        (door.show)(cx, 99, 1.0); // there is none
        (door.show)(cx, 1, f32::NAN);
        if (door.pressed)(cx, 0) {
            (door.progress)(cx, 0, 0.75);
            (door.write)(cx, level.slot, 0.5);
        }
        assert!(!(door.pressed)(cx, 1000));
        (door.progress)(cx, 1000, 1.0);
        (door.write)(cx, 1000, 1.0);
    }
}
unsafe extern "C" fn note(it: *mut c_void, _: *const WiredKnob, _: *const WiredContext, note: *const WiredNote) {
    // SAFETY: good until this returns
    let WiredNote { hz, force, bend, press, slide, key, channel, on } = unsafe { *note };
    state(it).seen.push(format!("note {hz} {force} {bend} {press} {slide} {key} {channel} {on}"));
}
/// Sends every key on, an octave higher
unsafe extern "C" fn note_sent(_: *mut c_void, _: *const WiredKnob, cx: *const WiredContext, note: *const WiredNote) {
    // SAFETY: good until this returns, and so are the functions in it
    unsafe {
        let note = WiredNote { key: (*note).key + 12, channel: 1, ..*note };
        ((*(*cx).door).send)(cx, 0, &note);
    }
}
/// Sends a key of its own at the sample 5 of the first call, and never releases it. Nobody hears the sound, so it writes none
unsafe extern "C" fn process_sent(it: *mut c_void, _: *const WiredKnob, b: *const WiredBlock) {
    // SAFETY: the same
    unsafe {
        let (b, it) = (&*b, state(it));
        if it.at == 0 {
            let note = WiredNote { hz: 0.0, force: 0.25, bend: 0.0, press: 0.0, slide: 0.0, key: 50, channel: 0, on: true };
            ((*(*b.cx).door).send)(b.cx, 5, &note);
        }
        it.at += b.frames as usize;
    }
}
unsafe extern "C" fn pedal(it: *mut c_void, _: *const WiredKnob, _: *const WiredContext, pedal: *const WiredPedal) {
    // SAFETY: as the header says
    let WiredPedal { depth, kind, channel } = unsafe { *pedal };
    state(it).seen.push(format!("pedal {depth} {kind} {channel}"));
}
unsafe extern "C" fn cut(it: *mut c_void, _: *const WiredKnob, _: *const WiredContext, cut: *const WiredCut) {
    // SAFETY: the same
    let WiredCut { channel, key } = unsafe { *cut };
    state(it).seen.push(format!("cut {channel} {key}"));
}
unsafe extern "C" fn touch(it: *mut c_void, _: *const WiredKnob, _: *const WiredContext, touch: *const WiredTouch) {
    // SAFETY: good until this returns
    let WiredTouch { bend, press, slide, key, channel } = unsafe { *touch };
    state(it).seen.push(format!("touch {bend} {press} {slide} {key} {channel}"));
}
/// The same as Echo of a single sample: the input, turned by the gain, plus the side-chain. The left also carries `level`
unsafe extern "C" fn process(it: *mut c_void, p: *const WiredKnob, b: *const WiredBlock) {
    // SAFETY: good until this returns
    let b = unsafe { &*b };
    let [gain, level, ..] = *knobs(p) else { unreachable!() };
    assert!(b.frames >= 1 && (b.offset + b.frames) as usize <= GRID && (1..=2).contains(&b.channels));
    for c in 0..2 {
        assert_eq!([b.input[c].is_null(), b.output[c].is_null()], [c >= b.channels as usize; 2]);
    }
    for c in 0..b.channels as usize {
        for i in 0..b.frames as usize {
            // SAFETY: every pointer has `frames` samples
            unsafe {
                let side = if b.side[c].is_null() { 0.0 } else { *b.side[c].add(i) };
                *b.output[c].add(i) = *b.input[c].add(i) * *gain.gain.add(i) + *level.at.add(i) + side;
            }
        }
    }
    state(it).at += b.frames as usize;
}
unsafe extern "C" fn latency(_: *const c_void, p: *const WiredKnob) -> u32 {
    [100, 1000][knobs(p)[3].step as usize]
}
unsafe extern "C" fn tail(_: *const c_void, _: *const WiredKnob) -> f64 {
    0.25
}
unsafe extern "C" fn memory(_: *const c_void, _: *const WiredKnob) -> f64 {
    0.5
}

thread_local! {
    static ALIVE: Cell<i32> = const { Cell::new(0) };
    static SEEN: Cell<Vec<String>> = const { Cell::new(Vec::new()) };
}

/// The table that this test uses. One type for each, because a product has only one
macro_rules! product {
    ($name:ident $table:ident $info:expr) => {
        struct $name(Params);
        impl Knobs for $name {
            const INFO: &'static PluginInfo = $info;
            fn new() -> Self {
                $name(Params::new())
            }
            fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>)) {
                self.0.each(visit);
            }
        }
        // SAFETY: the functions above have the shapes that src/foreign.rs says
        unsafe impl Wired for $name {
            const HEADER: u64 = 7;
            fn table() -> *const Table {
                &raw const $table
            }
            fn wire(&self, to: &mut [WiredKnob]) {
                to.copy_from_slice(&[self.0.gain.wire(), self.0.level.wire(), self.0.mode.wire(), self.0.size.wire()]);
            }
        }
    };
}
const MORE: PluginInfo = PluginInfo {
    readouts: &[
        ReadoutInfo { id: "gr", name: "GR", unit: "dB", reading: Reading::Drop { slot: 0, max: 24.0 }, look: &gauge::REDUCTION },
        ReadoutInfo { id: "x", name: "X", unit: "", reading: Reading::Value { slot: 1, min: 0.0, max: 4.0 }, look: &gauge::TRACE },
    ],
    actions: &[ActionInfo { id: "learn", name: "Learn", help: "", slot: 2, look: &beat::LAP, feel: Feel::Press }],
    ..info(true)
};
product!(Bare BARE &INFO);
product!(Full FULL &const { MORE });
product!(Twin BARE &SIDE_INFO);
product!(Old OLD &INFO);
product!(Lame LAME &INFO);
product!(Poor POOR &INFO);
product!(Later LATER &INFO);
product!(Sends SENDS &notes::sending::RUNNING);

/// The same with two rows of numbers that are saved
struct Keeps(Params, Saved<3>, Saved<1>);
impl Knobs for Keeps {
    const INFO: &'static PluginInfo = &const {
        PluginInfo { saved: &[SavedInfo { id: "profile", count: 3, default: 0.25, preset: false }, SavedInfo { id: "last", count: 1, default: 0.0, preset: false }], ..MORE }
    };
    fn new() -> Self {
        Keeps(Params::new(), Saved::new(0, 0.25), Saved::new(1, 0.0))
    }
    fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>)) {
        self.0.each(visit);
    }
    fn saved(&mut self, visit: &mut dyn FnMut(&mut Held)) {
        visit(self.1.held());
        visit(self.2.held());
    }
}
// SAFETY: the functions above have the shapes that src/foreign.rs says
unsafe impl Wired for Keeps {
    const HEADER: u64 = 7;
    fn table() -> *const Table {
        &raw const SAVES
    }
    fn wire(&self, to: &mut [WiredKnob]) {
        to.copy_from_slice(&[self.0.gain.wire(), self.0.level.wire(), self.0.mode.wire(), self.0.size.wire()]);
    }
    fn wire_saved(&self, to: &mut [WiredSaved]) {
        to.copy_from_slice(&[self.1.wire(), self.2.wire()]);
    }
}

/// Numbers that are not knobs: they arrive, they can be changed, and they come back with the project
#[test]
fn foreign_numbers_are_saved() {
    let new = || Rig::new(Product { info: Keeps::INFO, create: make::<Foreign<Keeps>> }, &[], 48000.0, 2);
    let mut rig = new();
    let heard = |rig: &mut Rig| rig.run(&Audio::new(3 * GRID)).0[0][3 * GRID - 1];
    assert_eq!(heard(&mut rig), 0.75);
    rig.flush(&[(LEVEL, 0.5), (MODE, 1.0)]);
    assert_eq!(heard(&mut rig), 0.5 + 0.5 + 0.25);
    rig.flush(&[(MODE, 0.0)]);
    heard(&mut rig);
    let project = rig.save();
    rig.flush(&[(LEVEL, 1.0), (MODE, 1.0)]);
    assert_eq!(heard(&mut rig), 1.0 + 1.0 + 0.25);
    drop(rig);
    let seen = SEEN.take();
    assert_eq!(seen[0], "[0.25, 0.25, 0.25] true [0.0] true");
    assert!(seen.contains(&"[0.25, 0.25, 0.25] false [0.0] false".to_string()) && seen.contains(&"[0.5, 0.5, 0.25] true [0.0] false".to_string()), "{seen:?}");
    let mut other = new();
    other.load(&project);
    assert_eq!(heard(&mut other), 1.25);
    drop(other);
    assert_eq!(ALIVE.get(), 0);
}

/// Everything that crosses arrives as it is, and every function is called when the one in Rust would be
#[test]
fn foreign_everything_arrives() {
    let mut it = Foreign::<Full>::default();
    let p = Full::new();
    let mut cx = Context::new(4, 3, &[]);
    cx.transport = Transport { playing: true, tempo: 120.0, beat: 8.5, bar: 8.0, numerator: 3, denominator: 8 };
    (cx.grid, cx.pressed) = (-5, 1);
    it.prepare(&p, &Setup::new(96000.0, 2, true));
    it.reset();
    it.control(&p, &cx);
    it.note(&p, &cx, &Note { program: Default::default(), key: 69, on: true, force: 0.5, channel: 3, bend: 2.5, press: 0.25, slide: -0.5 });
    it.touch(&p, &cx, &Touch { key: 69, channel: 3, bend: -1.5, press: 0.75, slide: 0.125 });
    it.pedal(&p, &cx, &Pedal { kind: PedalKind::Soft, depth: 0.25, channel: 15 });
    it.cut(&p, &cx, &Cut { channel: Some(4), key: None });
    assert_eq!((it.latency(&p), it.tail(&p), it.memory(&p)), (100, 0.25, 0.5));
    assert_eq!(cx.shown.iter().map(Cell::get).collect::<Vec<_>>(), [3.0, 2.0, 0.75]);
    assert_eq!(cx.requests.iter().map(Cell::get).collect::<Vec<_>>(), [None, Some(0.5), None, None]);
    assert!(cx.asked.get() && cx.counted.get() && cx.wrote.get()); // the replay memory has to know what the product looked at
    drop(it);
    let t = WiredTransport { tempo: 120.0, beat: 8.5, bar: 8.0, numerator: 3, denominator: 8, playing: true };
    assert_eq!(SEEN.take(), [
        "prepare 96000 2 true false".to_string(),
        "reset".into(),
        format!("control 48000 -5 0 0 {t:?} | 0 0 0 0 | true 3"),
        "note 440 0.5 2.5 0.25 -0.5 69 3 true".into(),
        "touch -1.5 0.75 0.125 69 3".into(),
        "pedal 0.25 2 15".into(),
        "cut 4 -1".into(),
    ]);
    assert_eq!(ALIVE.get(), 0);
}

/// What the product does not write works like the default of `Effect`
#[test]
fn foreign_what_is_left_out_is_the_default() {
    let (mut it, p) = (Foreign::<Bare>::default(), Bare::new());
    let cx = Context::new(4, 0, &[]);
    it.prepare(&p, &Setup::new(48000.0, 1, false));
    it.reset();
    it.control(&p, &cx);
    it.note(&p, &cx, &Note { program: Default::default(), key: 60, on: true, force: 1.0, channel: 0, bend: 0.0, press: 0.0, slide: 0.0 });
    let gain = Gain;
    assert_eq!((it.latency(&p), it.tail(&p)), (gain.latency(&p.0), 0.1));
    assert!((it.memory(&p) - 0.15).abs() < 1.0e-12);
}

/// Notes go out at the time they were given, and VOLUND releases what is left when the host stops
#[test]
fn foreign_sends_notes() {
    use crate::runtime::keys::Message::{self, Off, On};
    let new = || Rig::new(Product { info: &notes::sending::RUNNING, create: make::<Foreign<Sends>> }, &[], 48000.0, 2);
    let keys = [(0, On { channel: 0, key: 60, force: 1.0, id: -1 }), (100, Off { channel: Some(0), key: Some(60), force: 0.5 })];
    let mut rig = new();
    let song = notes::sending::sent_by_clap(&mut rig, 960, &keys, 480);
    let wanted: [(usize, Message); 3] = [(0, On { channel: 1, key: 72, force: 1.0, id: -1 }), (5, On { channel: 0, key: 50, force: 0.25, id: -1 }), (100, Off { channel: Some(1), key: Some(72), force: 0.5 })];
    assert_eq!(song, wanted);
    // SAFETY: plugin is alive, and nothing else runs
    unsafe { ((*rig.plugin).reset)(rig.plugin) };
    let after = notes::sending::sent_by_clap(&mut rig, 32, &[], 32);
    assert_eq!(after[0], (0, Off { channel: Some(0), key: Some(50), force: 0.0 }));
    drop(rig);

    // Without midi_out it is told so. The panic comes after the call, because it cannot go through another language
    let (mut it, p, cx) = (Foreign::<Sends>::default(), Sends::new(), Context::new(4, 0, &[]));
    let note = Note { program: Default::default(), key: 60, on: true, force: 1.0, channel: 0, bend: 0.0, press: 0.0, slide: 0.0 };
    let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| it.note(&p, &cx, &note))).unwrap_err();
    assert!(said.downcast_ref::<&str>().is_some_and(|text| text.contains("midi_out")));
    drop(it);
    assert_eq!(ALIVE.get(), 0);
}

/// Through a host: the same sound as the one in Rust, for every length of block, with knobs moving, in mono and with a side-chain
#[test]
fn foreign_sounds_the_same_as_rust() {
    /// The same calculation as process() above
    #[derive(Default)]
    struct Native;
    impl Effect for Native {
        type Params = Params;
        fn process(&mut self, p: &Params, b: &mut Block) {
            for c in 0..b.channels() {
                let side = b.side(c);
                let (x, y) = b.io(c);
                for i in 0..x.len() {
                    y[i] = x[i] * p.gain.gain(i) + p.level.at(i) + side.map_or(0.0, |side| side[i]);
                }
            }
        }
    }
    let frames = 20_000;
    let (input, key) = (Audio::noise(frames), Audio::noise_of(frames, 0.3, 5));
    for (channels, side, cut) in [(2, true, 64), (2, true, -3), (2, false, 1), (1, true, -4), (1, false, 480), (2, true, 4096)] {
        let play = |create| {
            let mut rig = Rig::new(Product { info: &SIDE_INFO, create }, &[(LEVEL, 0.1)], 48000.0, channels);
            rig.side = side.then(|| key.clone());
            rig.play(&input, &moves(frames, 900, &[GAIN, LEVEL, MODE], 11), cut)
        };
        let (rust, other) = (play(make::<Native>), play(make::<Foreign<Twin>>));
        assert_eq!(rust.differs_at(&other), None, "{channels} {side} {cut}");
        assert!(rust.level_db(0..frames) > -40.0);
    }
    assert_eq!(ALIVE.get(), 0);
}

/// A core that was compiled with another header is not called at all, and the host hears why it cannot start
#[test]
fn foreign_refuses_an_old_core() {
    let why = |start: fn()| {
        let panic = std::panic::catch_unwind(start).unwrap_err();
        panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(ToString::to_string)).unwrap_or_else(|| "no memory".into())
    };
    fn start<P: Wired>() {
        let (mut it, p) = (Foreign::<P>::default(), P::new());
        it.prepare(&p, &Setup::new(48000.0, 2, false));
    }
    assert_eq!(why(start::<Old>), "the core was compiled with another build/core.h: compile it again after volund forge");
    assert_eq!(ALIVE.get(), 0); // create() was not called
    assert_eq!(why(start::<Lame>), "the table of volund_core_entry() has no process");
    assert_eq!(why(start::<Poor>), "no memory");
    assert_eq!(why(start::<Later>), "no memory");
    assert_eq!(ALIVE.get(), 0); // what was made is given back
}

/// Every member of every type is at the same place for a C compiler, for a C++ one, and here. Also, the header gives no warning in either language, however strict
#[cfg(unix)] // Windows has no compiler that is always there. The sizes are checked by the header itself, on every system
#[test]
fn foreign_header_has_the_same_layout() {
    use crate::foreign::Door;
    use std::mem::offset_of;
    let mut wanted = Vec::new();
    let mut code = String::from("#include \"core.h\"\n#include <stdio.h>\nint main(void) {\n");
    macro_rules! places {
        ($($here:ident $there:ident: $($member:ident)*;)*) => { $($(
            code += concat!("    printf(\"%zu\\n\", offsetof(", stringify!($there), ", ", stringify!($member), "));\n");
            wanted.push((concat!(stringify!($there), ".", stringify!($member)), offset_of!($here, $member)));
        )*)* };
    }
    places! {
        WiredKnob volund_knob: at gain now target step slot changed;
        WiredSaved volund_saved: now count slot changed;
        WiredSetup volund_setup: rate channels offline live;
        WiredTransport volund_transport: tempo beat bar numerator denominator playing;
        WiredNote volund_note: hz force bend press slide key channel on;
        WiredTouch volund_touch: bend press slide key channel;
        WiredPedal volund_pedal: depth kind channel;
        WiredCut volund_cut: channel key;
        WiredContext volund_context: door inside rate;
        WiredBlock volund_block: cx input side output frames channels offset outputs sidechains;
        Door volund_door: transport grid bend wheel show pressed progress write keep send;
        Table volund_core: header create destroy prepare reset control note touch pedal cut process latency tail memory;
    }
    code += "    return 0;\n}\n";
    let folder = std::env::temp_dir().join(format!("volund-header-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let product = "typedef struct core_params {\n    volund_knob gain;\n    volund_saved profile;\n} core_params;\n";
    std::fs::write(folder.join("core.h"), include_str!("../../tool/core.h").replace("@PRODUCT@\n", product).replace("@HEADER@", "0x7")).unwrap();
    std::fs::write(folder.join("volund.h"), include_str!("../../tool/library.h")).unwrap();
    for (compiler, name, standard) in [("cc", "place.c", "-std=c99"), ("cc", "place.c", "-std=c17"), ("c++", "place.cpp", "-std=c++11"), ("c++", "place.cpp", "-std=c++20")] {
        std::fs::write(folder.join(name), &code).unwrap();
        let strict = ["-Wall", "-Wextra", "-Wpedantic", "-Wconversion", "-Wshadow", "-Werror", "-o", "place"];
        let done = std::process::Command::new(compiler).current_dir(&folder).arg(standard).args(strict).arg(name).output().unwrap();
        assert!(done.status.success(), "{standard}\n{}", String::from_utf8_lossy(&done.stderr));
        let said = std::process::Command::new(folder.join("place")).output().unwrap().stdout;
        let found: Vec<usize> = String::from_utf8(said).unwrap().lines().map(|line| line.parse().unwrap()).collect();
        assert_eq!(found.len(), wanted.len());
        for ((name, here), there) in wanted.iter().zip(found) {
            assert_eq!(*here, there, "{standard} {name}");
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
