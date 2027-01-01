//! The outputs after the main one and the side-chains after the first one (docs/spec.md 5.8), in every format

use super::*;
use crate::effect::GRID;
use crate::glue::{PortInfo, Reading, ReadoutInfo};
use crate::params::{Output, Sidechain};
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io};
use crate::runtime::keys::Message;
use crate::runtime::ports::Further;
use crate::runtime::wire::{Watch, Wire};
use crate::view::gauge;

const SNARE: Output = Output::new(0);
const HAT: Output = Output::new(1);
const BASS: Sidechain = Sidechain::new(0);
const VOICE: Sidechain = Sidechain::new(1);

pub(super) static KIT: PluginInfo = PluginInfo { outputs: &[PortInfo { id: "snare", name: "Snare" }, PortInfo { id: "hat", name: "Hat" }], ..notes::SYNTH };
pub(super) static KEYS: PluginInfo = PluginInfo { sidechains: &[PortInfo { id: "bass", name: "Bass" }, PortInfo { id: "voice", name: "Voice" }], ..info(true) };

/// A sound of its own for each output. In mode B a broken value goes to the snare, and in mode C the snare panics
#[derive(Default)]
pub(super) struct Kit {
    at: usize,
}
/// What `Kit` puts on output `k` at `i`. Sums of them have no rounding
pub(super) fn beat(k: usize, c: usize, i: usize) -> f32 {
    ((i % 61 + 1) * [1, 16, 256][k]) as f32 / 65_536.0 * [1.0, -1.0][c]
}
impl Effect for Kit {
    type Params = Params;
    fn reset(&mut self) {
        self.at = 0;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        assert!(p.mode != Mode::C, "the snare broke");
        for i in 0..b.frames() {
            let [main, mut snare, hat] = [0, 1, 2].map(|k| [0, 1].map(|c| beat(k, c, self.at)));
            if p.mode == Mode::B {
                snare[1] = f32::NAN;
            }
            b.add(i, main);
            b.add_to(&SNARE, i, snare);
            b.add_to(&HAT, i, hat);
            self.at += 1;
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// Input + 2 × bass + 4 × voice, and how many of them are connected
#[derive(Default)]
pub(super) struct Keys;
thread_local! { pub(super) static PLUGGED: Cell<[bool; 2]> = const { Cell::new([false; 2]) }; }
impl Effect for Keys {
    type Params = Params;
    fn process(&mut self, _: &Params, b: &mut Block) {
        PLUGGED.set([&BASS, &VOICE].map(|key| b.key(key, 0).is_some()));
        for i in 0..b.frames() {
            let [bass, voice] = [&BASS, &VOICE].map(|key| b.key_both(key, i).unwrap_or_default());
            let [l, r] = b.both(i);
            b.put(i, [l + 2.0 * bass[0] + 4.0 * voice[0], r + 2.0 * bass[1] + 4.0 * voice[1]]);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// What arrives on each output, given which are switched on. What is switched off goes to the main one
pub(super) fn expected(on: [bool; 2], frames: usize) -> [Audio; 3] {
    let all = |k: usize| Audio::make(frames, |c, i| beat(k, c, i).into());
    let main = Audio::make(frames, |c, i| (0..3).filter(|&k| k == 0 || !on[k - 1]).map(|k| f64::from(beat(k, c, i))).sum());
    [main, if on[0] { all(1) } else { Audio::new(frames) }, if on[1] { all(2) } else { Audio::new(frames) }]
}
/// How the blocks are cut
pub(super) const CUTS: [usize; 5] = [1, 31, 64, 511, 4096];

fn kit(mode: f64) -> Rig {
    Rig::new(product_of::<Kit>(&KIT), &[(MODE, mode)], 48000.0, 2)
}
/// One block with every port
fn clap_block(rig: &mut Rig, inputs: &[&Audio], outs: &mut [Audio], at: usize, frames: usize) -> i32 {
    let port = |data: &mut [*mut f32; 2]| abi::AudioBuffer { data32: data.as_mut_ptr(), data64: null_mut(), channels: 2, latency: 0, constant_mask: 9 };
    let mut from: Vec<_> = inputs.iter().map(|x| [0, 1].map(|c| x.0[c][at..].as_ptr().cast_mut())).collect();
    let mut to: Vec<_> = outs.iter_mut().map(|x| x.0.each_mut().map(|c| c[at..].as_mut_ptr())).collect();
    let (inputs, mut outputs): (Vec<_>, Vec<_>) = (from.iter_mut().map(port).collect(), to.iter_mut().map(port).collect());
    let list = List { turns: &[], transport: None };
    unsafe extern "C" fn push(_: *const abi::OutputEvents, _: *const abi::Header) -> bool {
        true
    }
    let process = abi::Process {
        steady_time: at as i64, frames: frames as u32, transport: null(), inputs: inputs.as_ptr(), outputs: outputs.as_mut_ptr(), input_count: inputs.len() as u32,
        output_count: outputs.len() as u32, in_events: &raw const *Box::new(list.events()), out_events: &abi::OutputEvents { ctx: null_mut(), try_push: Some(push) },
    };
    let _guard = NoMemory::new();
    // SAFETY: all of them live until the call is over
    let status = unsafe { ((*rig.plugin).process)(rig.plugin, &process) };
    assert!(outputs.iter().skip(1).all(|port| port.constant_mask == 0) || status == abi::PROCESS_ERROR);
    status
}
fn clap_outputs(rig: &mut Rig, frames: usize, cut: usize) -> [Audio; 3] {
    let mut outs = [0; 3].map(|_| Audio::noise(frames)); // what was there before must be gone
    for at in (0..frames).step_by(cut) {
        clap_block(rig, &[], &mut outs, at, cut.min(frames - at));
    }
    outs
}
fn switch(rig: &Rig, input: bool, index: u32, on: bool) -> bool {
    let ports = rig.find::<abi::PortsActivation>(abi::PORTS_ACTIVATION);
    // SAFETY: plugin lives until rig is gone
    unsafe { (ports.set_active)(rig.plugin, input, index, on, 32) }
}

#[test]
fn ports_every_output_gets_its_own_sound_in_clap() {
    for cut in CUTS {
        for on in [[true, true], [false, true], [true, false], [false, false]] {
            let mut rig = kit(0.0);
            assert!((1..3).all(|i| switch(&rig, false, i, on[i as usize - 1])) && !switch(&rig, false, 3, true));
            let (got, want) = (clap_outputs(&mut rig, 6000, cut), expected(on, 6000));
            assert_eq!([0, 1, 2].map(|k| got[k].differs_at(&want[k])), [None; 3], "{on:?}, {cut} at a time");
        }
    }
}

#[test]
fn ports_a_host_that_knows_only_one_output_still_hears_everything() {
    let mut rig = kit(0.0);
    assert_eq!(rig.run(&Audio::new(640)).differs_at(&expected([false; 2], 640)[0]), None);
}

#[test]
fn ports_two_outputs_in_the_same_place_are_heard_once() {
    let (mut rig, mut one) = (kit(0.0), Audio::new(64));
    let mut to = one.0.each_mut().map(|c| c.as_mut_ptr());
    let mut outputs = [0; 3].map(|_| abi::AudioBuffer { data32: to.as_mut_ptr(), data64: null_mut(), channels: 2, latency: 0, constant_mask: 0 });
    let list = List { turns: &[], transport: None };
    let process = abi::Process {
        steady_time: 0, frames: 64, transport: null(), inputs: null(), outputs: outputs.as_mut_ptr(), input_count: 0, output_count: 3,
        in_events: &list.events(), out_events: &abi::OutputEvents { ctx: null_mut(), try_push: None },
    };
    // SAFETY: all of them live until the call is over
    unsafe { ((*rig.plugin).process)(rig.plugin, &process) };
    rig.failures = 0;
    assert_eq!(one.differs_at(&expected([false; 2], 64)[0]), None);
}

#[test]
fn ports_the_frame_works_on_every_output_alike() {
    let mut rig = Rig::new(product_of::<Kit>(&KIT), &[(OUTPUT, 0.375)], 48000.0, 2); // -6 dB
    let (got, want) = (clap_outputs(&mut rig, 4800, 64), expected([true; 2], 4800));
    let gain = 10.0_f64.powf(-6.0 / 20.0);
    for k in 0..3 {
        let want = Audio::make(4800, |c, i| f64::from(want[k].0[c][i]) * gain);
        assert!(got[k].worst_db(&want) < -130.0, "output {k}: {}", got[k].worst_db(&want));
    }
    assert!(got.iter().all(|x| x.level_db(0..4800) > -95.0), "too quiet to tell");
    // Bypass: a short fade, and then every output is silent
    rig.flush(&[(BYPASS, 1.0)]);
    let got = clap_outputs(&mut rig, 9600, 64);
    assert!(got.iter().all(|x| x.is_quiet(4800..9600)));
    assert!(got.iter().all(|x| !x.is_quiet(0..32)), "the fade is missing on one of them");
}

#[test]
fn ports_a_broken_value_on_one_output_silences_all_of_them() {
    let mut rig = kit(1.0);
    let got = clap_outputs(&mut rig, 640, 64);
    assert!(got.iter().all(|x| x.is_quiet(0..640)));
    rig.on_main_thread();
    assert!(rig.take_log().contains("broken values"));
}

#[test]
fn ports_a_panic_silences_all_of_them() {
    let (mut rig, mut outs) = (kit(2.0), [0; 3].map(|_| Audio::noise(64)));
    assert_eq!(clap_block(&mut rig, &[], &mut outs, 0, 64), abi::PROCESS_ERROR);
    assert!(outs.iter().all(|x| x.is_quiet(0..64)));
    rig.on_main_thread();
    assert_ne!(rig.take_log(), "");
}

#[test]
fn ports_every_sidechain_arrives_in_clap() {
    let all = [1, 2, 3, 4].map(|seed| Audio::noise_of(3000, 0.1, seed));
    for cut in CUTS {
        for on in [[true, true], [false, true], [true, false], [false, false]] {
            let mut rig = Rig::new(product_of::<Keys>(&KEYS), &[], 48000.0, 2);
            assert!(switch(&rig, true, 2, on[0]) && switch(&rig, true, 3, on[1]) && !switch(&rig, true, 4, true));
            let mut out = [Audio::new(3000)];
            for at in (0..3000).step_by(cut) {
                clap_block(&mut rig, &all.each_ref(), &mut out, at, cut.min(3000 - at));
            }
            assert_eq!(PLUGGED.get(), on);
            assert_eq!(out[0].differs_at(&keyed(&all, on)), None, "{on:?}, {cut} at a time");
        }
    }
}
/// What `Keys` makes of them
pub(super) fn keyed(all: &[Audio; 4], on: [bool; 2]) -> Audio {
    let side = |k: usize, c: usize, i: usize| if on[k] { all[k + 2].0[c][i] } else { 0.0 };
    Audio::make(all[0].len(), |c, i| (all[0].0[c][i] + 2.0 * side(0, c, i) + 4.0 * side(1, c, i)).into())
}

#[test]
fn ports_are_listed_in_clap_and_follow_the_main_layout() {
    let list = |info: &'static PluginInfo, input| {
        let rig = Rig::new(product_of::<Kit>(info), &[], 48000.0, 2);
        let ports = rig.find::<abi::AudioPorts>(abi::AUDIO_PORTS);
        // SAFETY: plugin lives until rig is gone, and there is room for one answer
        let all: Vec<_> = (0..unsafe { (ports.count)(rig.plugin, input) }).map(|i| unsafe {
            let mut to = std::mem::MaybeUninit::<abi::PortInfo>::zeroed();
            assert!((ports.get)(rig.plugin, i, input, to.as_mut_ptr()));
            let to = to.assume_init();
            (to.id, CStr::from_ptr(to.name.as_ptr()).to_str().unwrap().to_string(), to.channels)
        }).collect();
        all
    };
    let row = |id, name: &str| (id, name.to_string(), 2);
    assert_eq!(list(&KIT, false), [row(10, "Output"), row(200, "Snare"), row(201, "Hat")]);
    assert_eq!(list(&KIT, true), []);
    assert_eq!(list(&KEYS, true), [row(0, "Input"), row(1, "Sidechain"), row(100, "Bass"), row(101, "Voice")]);

    let mut rig = kit(0.0);
    rig.stop();
    let ports = rig.find::<abi::ConfigurablePorts>(abi::CONFIGURABLE_PORTS);
    let can = |wanted: &[(u32, u32)]| {
        let list: Vec<_> = wanted.iter().map(|&(index, channels)| abi::PortRequest { input: false, index, channels, kind: null(), details: null() }).collect();
        // SAFETY: the same
        unsafe { (ports.can_apply)(rig.plugin, list.as_ptr(), list.len() as u32) }
    };
    assert!(can(&[(0, 1), (1, 1), (2, 1)]) && can(&[(0, 1)]) && can(&[(1, 2)]));
    assert!(!can(&[(0, 1), (1, 2)]) && !can(&[(1, 1)]) && !can(&[(3, 2)]));
    assert!(!can(&[(1, 1), (2, 2)]) && !can(&[(2, 2), (1, 1)])); // each of them counts, not only the last one
    assert!(rig.start(48000.0));
}

#[test]
fn ports_in_mono_have_one_channel() {
    let mut rig = Rig::new(product_of::<Kit>(&KIT), &[], 48000.0, 1);
    let mut out = [0; 3].map(|_| [7.0_f32; GRID]);
    let mut to = out.each_mut().map(|x| x.as_mut_ptr());
    let mut outputs = to.each_mut().map(|data32| abi::AudioBuffer { data32, data64: null_mut(), channels: 1, latency: 0, constant_mask: 0 });
    let list = List { turns: &[], transport: None };
    let process = abi::Process {
        steady_time: 0, frames: GRID as u32, transport: null(), inputs: null(), outputs: outputs.as_mut_ptr(), input_count: 0, output_count: 3,
        in_events: &list.events(), out_events: &abi::OutputEvents { ctx: null_mut(), try_push: None },
    };
    // SAFETY: all of them live until the call is over
    unsafe { ((*rig.plugin).process)(rig.plugin, &process) };
    rig.now = GRID;
    assert!((0..3).all(|k| (0..GRID).all(|i| out[k][i] == beat(k, 0, i))));
}

/// Counts the samples in which `BASS` is connected, and those in which `SNARE` is open
#[derive(Default)]
struct Count {
    at: usize,
}
impl Effect for Count {
    type Params = Params;
    fn reset(&mut self) {
        self.at = 0;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            self.at += usize::from(b.key(&BASS, 0).is_some_and(|key| key.len() > i) || b.out(&SNARE, 0).is_some_and(|out| out[i] == 0.0));
            let now = self.at as f32 / 65_536.0;
            let is_awake = b.both(i)[0] != 0.0 || b.side_both(i).is_none(); // silent as long as the input is
            b.put(i, [if is_awake { now } else { 0.0 }; 2]);
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// When a sound ends a rest in the middle of a cell, the product goes through the start of the cell with everything that is connected
#[test]
fn ports_stay_connected_when_a_rest_ends_within_a_cell() {
    let start = 40 * GRID + 20;
    let mut all = [0; 4].map(|_| Audio::new(4800));
    all[0].0[0][start..].fill(0.5);
    let played = |cut: usize| {
        let (mut rig, mut out) = (Rig::new(product_of::<Count>(&KEYS), &[], 48000.0, 2), [Audio::new(4800)]);
        for at in (0..4800).step_by(cut) {
            clap_block(&mut rig, &all.each_ref(), &mut out, at, cut.min(4800 - at));
        }
        let [out] = out;
        out
    };
    let whole = played(4800);
    assert_eq!(whole.0[0][start], 21.0 / 65_536.0);
    for cut in [1, 20, 31, 64, 511] {
        assert_eq!(played(cut).differs_at(&whole), None, "{cut} at a time");
    }
    // the outputs of an instrument, which a key wakes
    let mut engine = Engine::new(&KIT, make::<Count>());
    engine.prepare(48000.0, 2, false, &still(&KIT)).unwrap();
    let mut out = [0; 6].map(|_| [7.0_f32; GRID]);
    let to = out.each_mut().map(|x| x.as_mut_ptr());
    let further = Further { outs: std::array::from_fn(|k| if k < 2 { [to[2 * k + 2], to[2 * k + 3]] } else { [null_mut(); 2] }), ..Further::NOTHING };
    // SAFETY: each of them is a place of its own, and they live until the engine is done
    let io = unsafe { Io::new(&[], &[], &to[..2]).with(Some(&further)) };
    engine.begin_block(GRID);
    assert_eq!(engine.run(&io, 0, 20), 20);
    engine.note(Message::On { channel: 0, key: 60, force: 1.0, id: -1 });
    assert_eq!(engine.run(&io, 20, GRID), GRID);
    assert_eq!(out[0][20], 21.0 / 65_536.0);
}
/// Values for the host at which the frame changes nothing
fn still(info: &PluginInfo) -> Vec<f64> {
    info.params.iter().map(|p| if p.unit == "dB" { p.to_host(0.0) } else { 0.0 }).collect()
}

/// The window shows everything that goes out, not only what is left on the main output
#[test]
fn ports_the_window_hears_every_output() {
    static SHOWN: PluginInfo = PluginInfo { readouts: &[ReadoutInfo { id: "out", name: "Out", unit: "", reading: Reading::Output, look: &gauge::ROLL }], ..KIT };
    for on in [[true, true], [false, true], [false, false]] {
        let (mut engine, wire) = (Engine::new(&SHOWN, make::<Kit>()), Wire::new(&SHOWN).unwrap());
        engine.connect(Some(wire.clone()));
        engine.prepare(48000.0, 2, false, &still(&SHOWN)).unwrap();
        let mut watch = Watch::new(&wire);
        let mut out = [0; 6].map(|_| [7.0_f32; 64]);
        let to = out.each_mut().map(|x| x.as_mut_ptr());
        let further = Further { outs: std::array::from_fn(|k| if k < 2 && on[k] { [to[2 * k + 2], to[2 * k + 3]] } else { [null_mut(); 2] }), ..Further::NOTHING };
        // SAFETY: the same
        let io = unsafe { Io::new(&[], &[], &to[..2]).with(Some(&further)) };
        engine.begin_block(64);
        assert_eq!(engine.run(&io, 0, 64), 64);
        let (heard, want) = (watch.read(0.01), expected([false; 2], 64));
        assert!((0..2).all(|c| heard.sound[1][c][..] == want[0].0[c][..]), "{on:?}");
    }
}
