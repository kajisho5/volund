//! Dealing with the host: awkward hosts, awkward products, the side-chain, the position in the song

use super::*;
use crate::effect::GRID;
use std::cell::RefCell;

/// Puts out broken values while mode is B. Reads level only when it changed
#[derive(Default)]
pub(super) struct Crack {
    size: f32,
    ready: bool,
}
impl Effect for Crack {
    type Params = Params;
    fn reset(&mut self) {
        (self.size, self.ready) = (0.0, false);
    }
    fn control(&mut self, p: &Params, _: &Context) {
        if p.level.changed() {
            self.size = p.level.now();
        }
        self.ready = true;
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        assert!(self.ready, "process() was called after reset() without control()");
        for c in 0..b.channels() {
            let (x, y) = b.io(c);
            y.iter_mut().zip(x).for_each(|(y, x)| *y = if p.mode == Mode::B { f32::NAN } else { x * self.size });
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// Turns the position in the song into sound. Left is the start of the current bar, right is where in the cell it is
#[derive(Default)]
struct Clock;
impl Effect for Clock {
    type Params = Params;
    fn process(&mut self, _: &Params, b: &mut Block) {
        let (bar, offset) = (b.transport().bar as f32, b.offset());
        b.output(0).fill(bar);
        b.output(1).iter_mut().enumerate().for_each(|(i, y)| *y = (offset + i) as f32);
    }
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

/// Lasts for 8 beats
#[derive(Default)]
struct Beats {
    tempo: f64,
}
impl Effect for Beats {
    type Params = Params;
    fn control(&mut self, _: &Params, cx: &Context) {
        self.tempo = cx.transport().tempo;
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
    fn tail(&self, _: &Params) -> f64 {
        if self.tempo > 0.0 { 480.0 / self.tempo } else { 1.0 }
    }
}

/// Does what was decided beforehand when it starts
#[derive(Default)]
struct Hooked;
thread_local! {
    static HOOK: Cell<Option<fn()>> = const { Cell::new(None) };
    static LATE: Cell<usize> = const { Cell::new(0) };
}
impl Effect for Hooked {
    type Params = Params;
    fn prepare(&mut self, _: &Params, _: &Setup) {
        HOOK.get().into_iter().for_each(|hook| hook());
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
    fn latency(&self, _: &Params) -> usize {
        LATE.get()
    }
}

/// Cannot be made
pub(super) struct Refuses;
impl Default for Refuses {
    fn default() -> Self {
        panic!("does not want to be made")
    }
}
impl Effect for Refuses {
    type Params = Params;
    fn process(&mut self, _: &Params, _: &mut Block) {}
}

/// Stops halfway when mode becomes B
#[derive(Default)]
pub(super) struct Trips(Gain);
impl Effect for Trips {
    type Params = Params;
    fn process(&mut self, p: &Params, b: &mut Block) {
        assert!(p.mode != Mode::B, "tripped");
        self.0.process(p, b);
    }
}

/// Calls write() when told to, with the value it is told
#[derive(Default)]
pub(super) struct Pen {
    grid: usize,
}
thread_local! { pub(super) static PLAN: RefCell<Vec<(usize, f32)>> = const { RefCell::new(Vec::new()) }; } // in which cell, and to what
impl Effect for Pen {
    type Params = Params;
    fn reset(&mut self) {
        self.grid = 0;
    }
    fn control(&mut self, p: &Params, cx: &Context) {
        PLAN.with_borrow(|plan| {
            for (_, value) in plan.iter().filter(|x| x.0 == self.grid) {
                cx.write(&p.level, *value);
                cx.write(&p.mode, Mode::C);
            }
        });
        self.grid += 1;
    }
    fn process(&mut self, _: &Params, _: &mut Block) {}
    fn tail(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

#[test]
fn host_broken_value_silences_the_rest_of_the_cell_then_restarts() {
    let input = Audio::noise(640);
    let good = Audio::make(640, |c, i| if (128..320).contains(&i) { 0.0 } else { f64::from(input.0[c][i] * 0.5) });
    for cut in [1, 7, 32, 37, 640, -3] {
        let mut rig = rig::<Crack>(&[(LEVEL, 0.5)]);
        assert_eq!(rig.play(&input, &[(100, MODE, 1.0), (300, MODE, 0.0)], cut).differs_at(&good), None, "{cut} at a time");
        assert!(rig.callbacks() > 0);
        rig.on_main_thread();
        assert!(rig.take_log().contains("broken values"));
    }
}

#[test]
fn host_never_gets_a_panic_from_making_or_starting_a_product() {
    let mut hooked = rig::<Hooked>(&[]);
    hooked.stop();
    HOOK.set(Some(|| panic!("no wish to start")));
    assert!(!hooked.start(48000.0));
    hooked.on_main_thread();
    let log = hooked.take_log();
    assert!(log.contains("could not start the audio") && log.contains("no wish to start") && log.contains("host.rs"), "{log}");
    HOOK.set(None);
    LATE.set(480_001);
    assert!(!hooked.start(48000.0));
    hooked.on_main_thread();
    let log = hooked.take_log();
    assert!(log.contains("10 seconds"), "{log}");
    LATE.set(0);
    assert!(hooked.start(48000.0));

    let factory = factory_of(Member::only(Product::of::<Refuses>()));
    // SAFETY: factory is there forever. Making it fails, so host is not used after this
    unsafe { assert!(((*factory).create)(factory, &raw const (*hooked.desk).host, INFO.id.as_ptr()).is_null()) };
}

#[test]
fn host_panic_in_the_dsp_gives_silence_until_a_restart() {
    let (mut trips, input, none) = (rig::<Trips>(&[]), Audio::noise(64), Audio::new(64));
    assert_eq!(trips.run(&input), input);
    assert_eq!(trips.play(&input, &[(0, MODE, 1.0)], 64), none);
    assert_eq!(trips.failures, 1);
    assert_eq!(trips.run(&input), none);
    assert_eq!(std::mem::take(&mut trips.failures), 2);
    trips.on_main_thread();
    let log = trips.take_log();
    assert!(log.contains("something went wrong while computing") && log.contains("tripped"), "{log}");
    trips.stop();
    assert!(trips.start(48000.0));
    assert_eq!(trips.play(&input, &[(0, MODE, 0.0)], 64), input);
}

#[test]
fn host_no_longer_giving_the_position_counts_as_stopped() {
    let mut rig = rig::<Key>(&[]);
    rig.tempo = 120.0;
    rig.run(&Audio::noise(64));
    assert!(HEARD.get().unwrap().playing);
    rig.tempo = 0.0;
    rig.run(&Audio::noise(64));
    assert_eq!(HEARD.get(), Some(Transport::default()));
}

#[test]
fn host_short_of_room_for_messages_gets_the_rest_in_the_next_block() {
    PLAN.set(vec![(1, 0.25), (9, 0.5), (20, 0.75)]);
    for room in [1, 2, 3, 5] {
        let mut rig = rig::<Pen>(&[]);
        rig.room = room;
        rig.run(&Audio::new(6400));
        assert_eq!(rig.value(LEVEL), 0.75); // even if not all of it has been told, the value has already changed
        for (param, value) in [(LEVEL, 0.75), (MODE, 2.0)] {
            let (mut open, mut last) = (false, None);
            for told in rig.told.iter().filter(|x| x.param == param) {
                assert_eq!(open, told.kind != abi::GESTURE_BEGIN, "not in the order start, value, end: {:?}", rig.told);
                open = told.kind != abi::GESTURE_END;
                last = if told.kind == abi::PARAM_VALUE { Some(told.value) } else { last };
            }
            assert_eq!((open, last), (false, Some(value)), "{room} at a time");
        }
    }
}

#[test]
fn host_does_not_lose_a_value_the_product_set_just_before_a_stop() {
    PLAN.set(vec![(1, 0.25)]);
    let mut rig = rig::<Pen>(&[]);
    rig.play(&Audio::new(40), &[], 40); // it takes effect at sample 64, so it has not been told yet
    assert_eq!(rig.told, []);
    rig.stop();
    assert_eq!(rig.value(LEVEL), 0.25);
    assert!(rig.start(48000.0));
    PLAN.take();
    rig.run(&Audio::new(64));
    assert_eq!(rig.told.len(), 6);
}

#[test]
fn host_is_told_only_once_when_the_same_value_is_written_again() {
    PLAN.set((0..100).map(|grid| (grid, 0.5)).collect());
    let mut rig = rig::<Pen>(&[]);
    rig.play(&Audio::new(3200), &[], 100);
    assert_eq!(rig.told.len(), 6); // 3 each for level and mode
}

#[test]
fn host_switched_off_sidechain_becomes_none() {
    let (mut rig, input) = (side_rig::<Key>(&[]), Audio::noise(64));
    let (front, ports) = (rig.front, rig.find::<abi::PortsActivation>(abi::PORTS_ACTIVATION));
    // SAFETY: plugin lives until rig is gone
    let set = |input, index, on, size| unsafe { (ports.set_active)(front.plugin, input, index, on, size) };
    // SAFETY: the same
    assert!(unsafe { (ports.while_processing)(front.plugin) });
    rig.side = Some(Audio::noise_of(64, 0.5, 2));
    rig.run(&input);
    assert!(CONNECTED.get()); // in CLAP, all ports are connected at first
    assert!(set(true, 1, false, 32));
    assert_eq!(rig.run(&input), input);
    assert!(!CONNECTED.get());
    assert!(set(true, 1, true, 0));
    rig.run(&input);
    assert!(CONNECTED.get());
    assert!(!set(true, 2, true, 32)); // a port that does not exist
    assert!(!set(false, 1, true, 32));
    assert!(!set(true, 0, true, 64)); // 64-bit sound cannot be received
}

#[test]
fn host_mono_main_gets_the_sidechain_mean_with_broken_values_as_0() {
    let mut key = Audio::noise_of(640, 0.5, 2);
    key.0[1][100] = f32::NAN;
    let mut rig = Rig::new(product_of::<Key>(&SIDE_INFO), &[], 48000.0, 1);
    (rig.side, rig.side_channels) = (Some(key.clone()), Some(2));
    let out = rig.play(&Audio::new(640), &[], 37);
    key.0[1][100] = 0.0;
    let average = Audio::make(640, |c, i| if c == 0 { 0.5 * (f64::from(key.0[0][i]) + f64::from(key.0[1][i])) } else { 0.0 });
    assert!(out.worst_db(&average) < -140.0);
}

#[test]
fn host_is_not_told_that_an_impossible_layout_is_possible() {
    let mut rig = rig::<Gain>(&[]);
    rig.stop();
    let (front, ports) = (rig.front, rig.find::<abi::ConfigurablePorts>(abi::CONFIGURABLE_PORTS));
    let can = |wanted: &[(bool, u32, u32, Option<&CStr>)]| {
        let port = |&(input, index, channels, kind): &(_, _, _, Option<&CStr>)| abi::PortRequest { input, index, channels, kind: kind.map_or(null(), CStr::as_ptr), details: null() };
        let requests: Vec<_> = wanted.iter().map(port).collect();
        // SAFETY: plugin lives until rig is gone, and requests until the call ends
        unsafe { (ports.can_apply)(front.plugin, requests.as_ptr(), requests.len() as u32) }
    };
    let (mono, stereo, other) = (Some(c"mono"), Some(c"stereo"), Some(c"ambisonic"));
    assert!(can(&[(true, 0, 1, mono), (false, 0, 1, mono)]));
    assert!(can(&[(true, 0, 2, None)]));
    assert!(!can(&[(true, 0, 1, mono)])); // the output is still 2
    assert!(!can(&[(true, 0, 0, None), (false, 0, 2, stereo)]));
    assert!(!can(&[(true, 0, 2, other), (false, 0, 2, other)]));
    assert!(!can(&[(true, 1, 2, stereo)])); // there is no side-chain
    assert!(rig.start(48000.0));
}

#[test]
fn host_bar_moves_on_when_it_changes_in_the_middle_of_a_block() {
    let expected = Audio::make(48000, |c, i| if c == 0 { i / 12000 * 4 } else { i % GRID } as f64);
    for cut in [32, 64, 37, 4096, -3] {
        let mut rig = rig::<Clock>(&[]);
        rig.tempo = 960.0; // 4 beats in 12,000 samples. The start of a bar falls exactly on the start of a cell
        assert_eq!(rig.play(&Audio::new(48000), &[], cut).differs_at(&expected), None, "{cut} at a time");
    }
}

#[test]
fn host_changing_only_the_tempo_reads_the_tail_again() {
    let mut rig = rig::<Beats>(&[]);
    for (tempo, seconds) in [(120.0, 4), (60.0, 8)] {
        rig.tempo = tempo;
        rig.run(&Audio::new(64));
        assert_eq!(rig.tail(), seconds * 48000);
    }
}

#[test]
fn host_bad_typed_text_does_not_change_the_value() {
    let rig = rig::<Gain>(&[]);
    let read = |text: &CStr| {
        let mut x = 0.125;
        // SAFETY: all of them live until the call ends
        let ok = unsafe { (rig.params.from_text)(rig.plugin, GAIN, text.as_ptr(), &mut x) };
        assert!(ok || x == 0.125);
        ok.then_some(x)
    };
    assert_eq!(read(c"-24 dB"), Some(0.5));
    for bad in [c"", c"abc", c"\xEF", c"\xEF\xBC", c"\xE2\x88", c"\xFF\xFE", c"3\xFF"] {
        assert_eq!(read(bad), None, "{bad:?}");
    }
    // SAFETY: the same
    unsafe {
        assert!(!(rig.params.from_text)(rig.plugin, GAIN, null(), &mut 0.0));
        assert!(!(rig.params.from_text)(rig.plugin, 99, c"0".as_ptr(), &mut 0.0));
        assert!(!(rig.params.value)(rig.plugin, 99, &mut 0.0));
    }
}
