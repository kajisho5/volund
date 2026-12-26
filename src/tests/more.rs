//! The inputs and outputs beyond the main ones (docs/spec.md 5.8): what the host does not use is heard in the main output, and nothing depends on the blocks

use super::*;
use crate::glue::PortInfo;
use crate::params::{Input, Output};
use crate::runtime::engine::{Engine, Io};
use crate::runtime::more::{Goes, Now, Places, Reach, next};

pub(in crate::tests) const REACHES: [Reach; 2] = [Reach::Used, Reach::Unused];
pub(in crate::tests) const NOWS: [Now; 3] = [Now::Sounding, Now::Bypassed, Now::Silent];

const fn port(n: u32, id: &'static str, name: &'static str) -> PortInfo {
    PortInfo { n, id, name }
}
pub(in crate::tests) static WIDE: PluginInfo = PluginInfo {
    inputs: &[port(1, "key", "Key"), port(3, "air", "Air")],
    outputs: &[port(1, "half", "Half"), port(2, "keyed", "Keyed"), port(5, "late", "Late")],
    ..info(false)
};

/// The knobs, and the names of the other inputs and outputs
pub(in crate::tests) struct Ways {
    knobs: Params,
    key: Input,
    air: Input,
    half: Output,
    keyed: Output,
    late: Output,
}
impl Knobs for Ways {
    const INFO: &'static PluginInfo = &WIDE;
    fn new() -> Self {
        Ways { knobs: Params::new(), key: Input::new(0), air: Input::new(1), half: Output::new(0), keyed: Output::new(1), late: Output::new(2) }
    }
    fn each(&mut self, visit: &mut dyn FnMut(Seat<'_>)) {
        self.knobs.each(visit);
    }
}

/// Main: the input with the gain. Then half the input, the two other inputs together, and the input 40 samples late.
/// With Level at 1, the last one gets a broken value
pub(in crate::tests) struct Split {
    ring: [[f32; 40]; 2],
    at: usize,
}
impl Default for Split {
    fn default() -> Self {
        Split { ring: [[0.0; 40]; 2], at: 0 }
    }
}
impl Effect for Split {
    type Params = Ways;
    fn reset(&mut self) {
        *self = Self::default();
    }
    fn process(&mut self, p: &Ways, b: &mut Block) {
        for i in 0..b.frames() {
            let (x, gain) = (b.both(i), p.knobs.gain.gain(i));
            b.put(i, x.map(|x| x * gain));
            b.put_to(&p.half, i, x.map(|x| x * 0.5));
            let (key, air) = (b.both_from(&p.key, i), b.both_from(&p.air, i));
            if key.is_some() || air.is_some() {
                let (key, air) = (key.unwrap_or_default(), air.unwrap_or_default());
                b.put_to(&p.keyed, i, [key[0] + air[0], key[1] + air[1]]);
            }
            let late = if p.knobs.level.now() >= 1.0 { [f32::NAN; 2] } else { self.ring.map(|ring| ring[self.at]) };
            b.put_to(&p.late, i, late);
            (self.ring[0][self.at], self.ring[1][self.at]) = (x[0], x[1]);
            self.at = (self.at + 1) % 40;
        }
    }
    fn tail(&self, _: &Ways) -> f64 {
        40.0 / 48000.0
    }
}

/// The main output and the three others
pub(in crate::tests) type All = [Audio; 4];
/// The main input and the two others
pub(in crate::tests) fn song(frames: usize) -> [Audio; 3] {
    [Audio::bursts(frames, 900, 1700, 1), Audio::bursts(frames, 500, 2300, 2), Audio::noise_of(frames, 0.2, 3)]
}
pub(in crate::tests) const ALL: u32 = 0b111;

struct Plain {
    engine: Engine,
    channels: usize,
    ins: [usize; 2], // how many channels the host passes. 0 if nothing is connected
    outs: [usize; 3],
    used: u32,
}
impl Plain {
    fn new(channels: usize, used: u32) -> Self {
        let mut engine = Engine::new(&WIDE, crate::runtime::core::make::<Split>());
        engine.prepare(48000.0, channels, false, &WIDE.params.iter().map(ParamInfo::default_host).collect::<Vec<_>>()).unwrap();
        Plain { engine, channels, ins: [channels; 2], outs: [channels; 3], used }
    }
    fn play(&mut self, input: &[Audio; 3], events: &[Event], cut: isize) -> All {
        let frames = input[0].len();
        let mut out: All = std::array::from_fn(|_| Audio::make(frames, |_, _| 9.0));
        let (mut dice, mut at, mut next) = (Dice(cut.unsigned_abs() as u64), 0, 0);
        let _watching = NoMemory::new();
        while at < frames {
            let long = (frames - at).min(if cut > 0 { cut as usize } else { dice.below(200) });
            let mut places = Places::NONE;
            for (i, count) in self.ins.into_iter().enumerate() {
                (0..count).for_each(|c| places.inputs[i][c] = input[1 + i].0[c][at..].as_ptr());
            }
            let [main, others @ ..] = &mut out;
            for (i, count) in self.outs.into_iter().enumerate() {
                let mut pair = [null_mut(); 2];
                (0..count).for_each(|c| pair[c] = others[i].0[c][at..].as_mut_ptr());
                if self.used >> i & 1 != 0 { places.take(i, pair) } else { places.outputs[i] = pair }
            }
            let from = input[0].0.each_ref().map(|x| x[at..].as_ptr());
            let to = main.0.each_mut().map(|x| x[at..].as_mut_ptr());
            // SAFETY: every place holds `long` samples, and none moves until the block is done
            let io = unsafe { Io::new(&from[..self.channels], &[], &to[..self.channels]).with(&places) };
            self.engine.begin_block(long);
            let mut now = 0;
            while let Some(&(when, param, x)) = events.get(next).filter(|e| e.0 < at + long) {
                let head = self.engine.next_head(now, when - at).min(long);
                while now < head {
                    now = self.engine.run(&io, now, head);
                }
                self.engine.set(WIDE.params.iter().position(|p| p.n == param).unwrap(), x);
                next += 1;
            }
            while now < long {
                now = self.engine.run(&io, now, long);
            }
            at += long;
        }
        out
    }
}
/// What comes out without going through a format
pub(in crate::tests) fn plain(used: u32, input: &[Audio; 3], events: &[Event]) -> All {
    Plain::new(2, used).play(input, events, 64)
}
#[track_caller]
pub(in crate::tests) fn same(a: &All, b: &All) {
    for (i, (a, b)) in a.iter().zip(b).enumerate() {
        assert_eq!(a.differs_at(b), None, "output {i}");
    }
}
fn sum<const N: usize>(all: [&Audio; N]) -> Audio {
    Audio::make(all[0].len(), |c, i| all.iter().map(|x| x.0[c][i]).sum::<f32>().into())
}
fn silent(x: &Audio) -> bool {
    x.is_quiet(0..x.len())
}

#[test]
fn more_promises_of_the_table() {
    for (now, reach) in NOWS.into_iter().flat_map(|now| REACHES.map(|reach| (now, reach))) {
        let goes = next(reach, now);
        // no sound is lost while there is one, and none comes from nowhere
        assert_eq!(goes == Goes::Nowhere, now != Now::Sounding, "{now:?} {reach:?}");
        // an output that the host does not take is never written to
        assert!(goes != Goes::Out || reach == Reach::Used, "{now:?} {reach:?}");
    }
}

/// Each cell, in a real engine
#[test]
fn more_every_cell_happens_as_the_table_says() {
    let input = song(6000);
    for (now, reach) in NOWS.into_iter().flat_map(|now| REACHES.map(|reach| (now, reach))) {
        let used = if reach == Reach::Used { ALL } else { 0 };
        let mut it = Plain::new(2, used);
        let quiet = [(); 3].map(|()| Audio::new(6000));
        let (settings, input) = match now {
            Now::Sounding => (vec![], &input),
            Now::Bypassed => (vec![(0, BYPASS, 1.0)], &input),
            Now::Silent => (vec![], &quiet),
        };
        it.play(input, &settings, 64);
        let out = it.play(input, &[], 64);
        let others = !silent(&out[1]) && !silent(&out[2]) && !silent(&out[3]);
        let none = silent(&out[1]) && silent(&out[2]) && silent(&out[3]);
        let extra = if now == Now::Silent { !silent(&out[0]) } else { out[0].differs_at(&input[0]).is_some() };
        let (goes, seen) = (next(reach, now), (others, none, extra));
        assert_eq!(seen, match goes {
            Goes::Out => (true, false, false),
            Goes::Main => (false, true, true),
            Goes::Nowhere => (false, true, false),
        }, "{now:?} {reach:?}");
    }
}

#[test]
fn more_sound_is_the_same_wherever_it_is_cut() {
    let (input, events) = (song(20_000), moves(20_000, 700, &[OUTPUT, GAIN, MIX, BYPASS, DELTA], 5));
    for used in [ALL, 0, 0b010] {
        let one = plain(used, &input, &events);
        for cut in [1, 7, 32, 480, 20_000, -1, -2, -3] {
            same(&Plain::new(2, used).play(&input, &events, cut), &one);
        }
    }
}

/// What the host does not use is added to the main output, before the common frame
#[test]
fn more_nothing_is_lost_when_the_host_uses_only_some() {
    let input = song(9000);
    let apart = plain(ALL, &input, &[]);
    for used in 0..=ALL {
        let out = plain(used, &input, &[]);
        let main = std::array::from_fn::<_, 4, _>(|i| if i == 0 || used >> (i - 1) & 1 == 0 { Some(&apart[i]) } else { None });
        let main = Audio::make(9000, |c, i| main.iter().flatten().fold(0.0_f32, |sum, x| sum + x.0[c][i]).into());
        assert_eq!(out[0].differs_at(&main), None, "{used:b}");
        for i in 0..3 {
            if used >> i & 1 != 0 { assert_eq!(out[1 + i].differs_at(&apart[1 + i]), None) } else { assert!(silent(&out[1 + i])) }
        }
    }
    assert!(!silent(&sum([&apart[1], &apart[2]])));
}

#[test]
fn more_outputs_follow_the_output_knob_and_go_silent_in_bypass() {
    let input = song(9000);
    let raw = plain(ALL, &input, &[]);
    let loud = plain(ALL, &input, &[(0, OUTPUT, 0.625), (0, MIX, 0.0)]); // +6 dB
    let gain = 10_f32.powf(6.0 / 20.0);
    for i in 1..4 {
        let goal = Audio::make(9000, |c, k| (raw[i].0[c][k] * gain).into());
        let worst = loud[i].part(3000..).worst_db(&goal.part(3000..)); // the knob takes 20 ms to get there
        assert!(worst < -110.0, "output {i}: {worst}");
    }
    let off = plain(ALL, &input, &[(3000, BYPASS, 1.0)]);
    for i in 1..4 {
        assert_eq!(off[i].part(..3000).differs_at(&raw[i].part(..3000)), None);
        assert!(off[i].is_quiet(4500..9000), "output {i}");
    }
}

/// Broken in one output, silent in all, and good again from the next cell on
#[test]
fn more_broken_value_silences_every_output() {
    let input = song(9000);
    let out = plain(ALL, &input, &[(3200, LEVEL, 1.0), (6400, LEVEL, 0.0)]);
    let good = plain(ALL, &input, &[]);
    for (i, (out, good)) in out.iter().zip(&good).enumerate() {
        assert_eq!(out.part(..3200).differs_at(&good.part(..3200)), None, "output {i}");
        assert!(out.is_quiet(3232..6400), "output {i}");
        assert_eq!(out.part(6500..).differs_at(&good.part(6500..)), None, "output {i}");
    }
}

/// The host has one channel where the product has two, and the other way round
#[test]
fn more_channels_that_do_not_match_are_put_together() {
    let input = song(5000);
    let both = plain(ALL, &input, &[]);
    let mut it = Plain::new(2, ALL);
    (it.ins, it.outs) = ([1, 0], [1; 3]);
    let out = it.play(&input, &[], 64);
    let half = Audio::make(5000, |_, i| ((both[1].0[0][i] + both[1].0[1][i]) * 0.5).into());
    assert_eq!(out[1].0[0], half.0[0]);
    assert_eq!(out[2].0[0], input[1].0[0]); // from one channel, the same sound went to both

    let mut it = Plain::new(1, ALL);
    (it.ins, it.outs) = ([2, 0], [2; 3]);
    let out = it.play(&input, &[], 64);
    let middle = Audio::make(5000, |_, i| ((input[1].0[0][i] + input[1].0[1][i]) * 0.5).into());
    assert_eq!(out[2].differs_at(&middle), None);
    assert_eq!(out[1].0[0], out[1].0[1]);
}

/// After reset(), and coming back from a rest in the middle of a cell, it is the same as a new one
#[test]
fn more_starting_over_is_the_same_as_new() {
    let mut input = song(7000);
    input[2] = Audio::new(7000);
    let one = plain(ALL, &input, &[]);
    let mut it = Plain::new(2, ALL);
    it.play(&song(3333), &[], 100);
    it.engine.reset();
    same(&it.play(&input, &[], 77), &one);
}

// ---- Through a format ----

/// Through CLAP. `used` says which of the other outputs are switched on
pub(in crate::tests) fn by_clap(used: u32, input: &[Audio; 3], events: &[Event], cut: usize) -> All {
    let mut rig = Rig::new(Product::of::<Split>(), &[], 48000.0, 2);
    let ports: &abi::PortsActivation = rig.find(abi::PORTS_ACTIVATION);
    for i in 0..3 {
        // SAFETY: the plugin lives until the end of this function
        unsafe { assert!((ports.set_active)(rig.plugin, false, 1 + i, used >> i & 1 != 0, 32)) };
    }
    let frames = input[0].len();
    let mut out: All = std::array::from_fn(|_| Audio::make(frames, |_, _| 9.0));
    let (mut at, mut next) = (0, 0);
    while at < frames {
        let long = (frames - at).min(cut);
        let first = next;
        next += events[first..].iter().take_while(|e| e.0 < at + long).count();
        let list = List { turns: &events[first..next].iter().map(|&e| turn(e, at)).collect::<Vec<_>>(), transport: None };
        let port = |data: &mut [*mut f32; 2]| abi::AudioBuffer { data32: data.as_mut_ptr(), data64: null_mut(), channels: 2, latency: 0, constant_mask: 0 };
        let mut from = input.each_ref().map(|x| x.0.each_ref().map(|c| c[at..].as_ptr().cast_mut()));
        let mut to = out.each_mut().map(|x| x.0.each_mut().map(|c| c[at..].as_mut_ptr()));
        let (inputs, mut outputs) = (from.each_mut().map(port), to.each_mut().map(port));
        let process = abi::Process {
            steady_time: -1, frames: long as u32, transport: null(), inputs: inputs.as_ptr(), outputs: outputs.as_mut_ptr(), input_count: 3, output_count: 4,
            in_events: &raw const *Box::new(list.events()), out_events: null(),
        };
        let _guard = NoMemory::new();
        // SAFETY: all of them live until the call is over
        rig.failures += usize::from(unsafe { ((*rig.plugin).process)(rig.plugin, &process) } == abi::PROCESS_ERROR);
        assert!(outputs.iter().all(|port| port.constant_mask == outputs[0].constant_mask));
        at += long;
    }
    out
}

#[test]
fn more_clap_sounds_the_same() {
    let (input, events) = (song(9000), moves(9000, 700, &[OUTPUT, GAIN, BYPASS], 6));
    for used in [ALL, 0, 0b101] {
        same(&by_clap(used, &input, &events, 100), &plain(used, &input, &events));
    }
}

#[test]
fn more_clap_ports() {
    let rig = Rig::new(Product::of::<Split>(), &[], 48000.0, 2);
    let ports: &abi::AudioPorts = rig.find(abi::AUDIO_PORTS);
    let list = |input: bool| -> Vec<(u32, String, u32, u32)> {
        // SAFETY: the plugin lives until the end of this test, and a PortInfo of zeros is a valid one
        (0..unsafe { (ports.count)(rig.plugin, input) }).map(|i| unsafe {
            let mut port = std::mem::zeroed::<abi::PortInfo>();
            assert!((ports.get)(rig.plugin, i, input, &mut port));
            (port.id, CStr::from_ptr(port.name.as_ptr()).to_string_lossy().into(), port.flags, port.channels)
        }).collect()
    };
    let port = |id, name: &str, flags| (id, name.to_string(), flags, 2);
    assert_eq!(list(true), [port(0, "Input", abi::PORT_IS_MAIN), port(101, "Key", 0), port(103, "Air", 0)]);
    assert_eq!(list(false), [port(10, "Output", abi::PORT_IS_MAIN), port(101, "Half", 0), port(102, "Keyed", 0), port(105, "Late", 0)]);
}

/// All of them change between mono and stereo together
#[test]
fn more_clap_layout() {
    let rig = Rig::new(Product::of::<Split>(), &[], 48000.0, 1);
    rig.stop();
    let config: &abi::ConfigurablePorts = rig.find(abi::CONFIGURABLE_PORTS);
    let port = |(input, index, channels)| {
        abi::PortRequest { input, index, channels, kind: if channels == 2 { abi::STEREO.as_ptr() } else { abi::MONO.as_ptr() }, details: null() }
    };
    let ask = |all: &[(bool, u32, u32)]| {
        let all: Vec<_> = all.iter().copied().map(port).collect();
        // SAFETY: the plugin lives until the end of this test
        unsafe { (config.apply)(rig.plugin, all.as_ptr(), all.len() as u32) }
    };
    assert!(ask(&[(true, 0, 2), (false, 0, 2), (false, 1, 2), (false, 3, 2), (true, 2, 2)]));
    assert!(!ask(&[(true, 0, 2), (false, 0, 2), (false, 1, 1)]));
    assert!(!ask(&[(false, 4, 2)]));
    assert!(ask(&[(true, 0, 1), (false, 0, 1)]));
}
