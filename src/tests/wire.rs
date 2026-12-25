//! Delivers the sound and the values shown by the product from the audio thread to the window (docs/spec.md 5.4 and 11.1)

use super::*;
use crate::effect::GRID;
use crate::glue::{Reading, ReadoutInfo};
use crate::params::Readout;
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io, Place};
use crate::runtime::replay::{Plan, Replay, Use};
use crate::runtime::wire::{Ring, Watch, Wire};
use crate::view::gauge;

const DROP: Readout = Readout::new(0, true);
const TURN: Readout = Readout::new(1, false);
pub(super) const READOUTS: &[ReadoutInfo] = &[
    ReadoutInfo { id: "in", name: "Input", unit: "", reading: Reading::Input, look: &gauge::PEAK },
    ReadoutInfo { id: "gr", name: "Reduction", unit: "dB", reading: Reading::Drop { slot: 0, max: 18.0 }, look: &gauge::REDUCTION },
    ReadoutInfo { id: "turn", name: "Turn", unit: "", reading: Reading::Value { slot: 1, min: -1.0, max: 1.0 }, look: &gauge::TRACE },
    ReadoutInfo { id: "out", name: "Output", unit: "", reading: Reading::Output, look: &gauge::PEAK },
];
static SHOW: PluginInfo = PluginInfo { readouts: READOUTS, replay: true, ..info(false) };

/// Halves the sound. Shows 10 times the size of the sound as the "reduction", and the last sample on the left as the "value"
#[derive(Default)]
struct Show;
impl Effect for Show {
    type Params = Params;
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            let x = b.both(i);
            b.show(&DROP, x[0].abs().max(x[1].abs()) * 10.0);
            b.show(&TURN, x[0]);
            b.put(i, x.map(|x| x * 0.5));
        }
    }
    fn tail(&self, _: &Params) -> f64 {
        0.0
    }
}

/// The settings with which the sound comes out unchanged, as a list of values
fn plain() -> Vec<f64> {
    let mut values: Vec<_> = SHOW.params.iter().map(|p| if p.unit == "dB" { p.to_host(0.0) } else { 0.0 }).collect();
    values[MIX as usize - 1] = 1.0;
    values
}

struct Deck {
    engine: Engine,
    wire: Arc<Wire>,
    channels: usize,
}
impl Deck {
    fn new(plan: Plan, channels: usize, settings: &[(u32, f64)]) -> Self {
        let mut engine = Engine::new(&SHOW, make::<Show>());
        let wire = Wire::new(&SHOW).unwrap();
        engine.connect(Some(wire.clone()));
        engine.plan(plan);
        let mut values = plain();
        settings.iter().for_each(|&(n, x)| values[n as usize - 1] = x);
        engine.prepare(48000.0, channels, false, &values).unwrap();
        Deck { engine, wire, channels }
    }
    /// From `at` of the song
    fn run(&mut self, at: usize, input: [&[f32]; 2]) -> [Vec<f32>; 2] {
        let frames = input[0].len();
        let mut out = [vec![9.0; frames], vec![9.0; frames]];
        let (from, to) = (input.map(<[f32]>::as_ptr), out.each_mut().map(|x| x.as_mut_ptr()));
        // SAFETY: all hold frames numbers and do not move until this function is over
        let io = unsafe { Io::new(&from[..self.channels], &[], &to[..self.channels]) };
        let transport = Transport { playing: true, tempo: 120.0, beat: at as f64 / 24000.0, ..Transport::default() };
        let watching = NoMemory::new(); // even with a window watching, no memory is allocated
        self.engine.place(&Place { transport, sample: Some(at as i64), has_bar: false });
        self.engine.begin_block(frames);
        assert_eq!(self.engine.run(&io, 0, frames), frames);
        drop(watching);
        out
    }
}

/// Joins what arrived and keeps it
#[derive(Default)]
struct Heard {
    sound: [[Vec<f32>; 2]; 2],
    shown: [Vec<f32>; 2],
}
impl Heard {
    fn take(&mut self, watch: &mut Watch) {
        let news = watch.read(0.01);
        assert_eq!(news.rate, 48000.0);
        self.sound.iter_mut().flatten().zip(news.sound.iter().flatten()).for_each(|(to, x)| to.extend(x));
        self.shown.iter_mut().zip(&news.shown).for_each(|(to, x)| to.extend(x));
    }
}

fn never() -> Plan {
    Plan { usage: Use::Never, ..Plan::default() }
}

/// The values the product should show. One for every 32 samples
fn wanted(input: &Audio) -> [Vec<f32>; 2] {
    let [l, r] = &input.0;
    let deepest = |(l, r): (&[f32; GRID], &[f32; GRID])| l.iter().chain(r).fold(0.0_f32, |most, x| most.max(x.abs() * 10.0));
    let (l, r) = (l.as_chunks::<GRID>().0, r.as_chunks::<GRID>().0);
    [l.iter().zip(r).map(deepest).collect(), l.iter().map(|l| l[GRID - 1]).collect()]
}

#[test]
fn wire_hands_over_nothing_mixed_even_when_the_writer_overtakes() {
    let ring = Ring::new(64);
    let stop = std::sync::atomic::AtomicBool::new(false);
    struct Stop<'a>(&'a std::sync::atomic::AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    std::thread::scope(|scope| {
        let _stop = Stop(&stop); // stops the writing thread even if this fails halfway
        scope.spawn(|| {
            let (mut dice, mut next) = (Dice(3), 0_u64);
            while !stop.load(Ordering::Relaxed) {
                let count = 1 + dice.below(32);
                ring.write(count, |i| (next + i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                next += count as u64;
            }
        });
        let (mut from, mut got, mut lost, mut last) = (0, Vec::new(), 0, None::<u64>);
        let (started, mut read) = (std::time::Instant::now(), 0);
        // Overtaking happens when the OS pauses the reading thread. Go on until it happens
        while (lost < 1000 || read < 1_000_000) && started.elapsed().as_secs() < 20 {
            let before = from;
            ring.read(&mut from, &mut got);
            // Multiplying by the inverse of the multiplier tells which one in the order of writing it was
            let places: Vec<u64> = got.iter().map(|x| x.wrapping_mul(0xF1DE_83E1_9937_733D)).collect();
            assert!(places.windows(2).all(|two| two[1] == two[0] + 1), "{places:?}");
            if let (Some(first), Some(end)) = (places.first(), places.last()) {
                assert_eq!(*end + 1, from, "the newest one has not arrived");
                assert!(*first >= before && last.is_none_or(|last| *first > last));
                last = Some(*end);
            }
            lost += (from - before) as usize - got.len();
            read += got.len();
        }
        assert!(lost > 0 && read > 0, "this tested nothing: lost {lost}, arrived {read}");
    });
}

#[test]
fn wire_the_sound_of_the_host_and_the_shown_values_arrive_as_is() {
    let input = Audio::noise(9600);
    for block in [1, 7, 32, 100, 512, 4096] {
        let mut deck = Deck::new(never(), 2, &[]);
        let (mut watch, mut heard, mut out) = (Watch::new(&deck.wire), Heard::default(), [Vec::new(), Vec::new()]);
        for at in (0..input.len()).step_by(block) {
            let range = at..input.len().min(at + block);
            let made = deck.run(at, input.0.each_ref().map(|x| &x[range.clone()]));
            out.iter_mut().zip(&made).for_each(|(to, x)| to.extend(x));
            heard.take(&mut watch);
        }
        assert!(heard.sound[0] == input.0 && heard.sound[1] == out, "{block}");
        assert!(out[0].iter().zip(&input.0[0]).all(|(y, x)| *y == x * 0.5));
        assert_eq!(heard.shown, wanted(&input), "{block}");
    }
}

/// A meter that compares before and after gets the sound of the same moment, not one sample apart. Whenever the window opens, and even when it reads late
#[test]
fn wire_before_and_after_line_up_whenever_they_are_read() {
    static BOTH: PluginInfo = PluginInfo { readouts: &[ReadoutInfo { id: "c", name: "Change", unit: "", reading: Reading::Change, look: &gauge::OVERLAY }], ..SHOW };
    let wire = Wire::new(&BOTH).unwrap();
    drop(Watch::new(&wire)); // takes the place in advance
    let stop = std::sync::atomic::AtomicBool::new(false);
    struct Stop<'a>(&'a std::sync::atomic::AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    std::thread::scope(|scope| {
        let _stop = Stop(&stop);
        scope.spawn(|| {
            let (mut dice, mut next) = (Dice(5), 0_u32);
            while !stop.load(Ordering::Relaxed) {
                let one: Vec<f32> = (0..1 + dice.below(32) as u32).map(|i| ((next + i) % 60_001) as f32).collect();
                next += one.len() as u32;
                wire.hear(0, &one, &one);
                let after: Vec<f32> = one.iter().map(|x| -x).collect();
                wire.hear(1, &after, &after);
            }
        });
        let (mut dice, mut read, mut late, started) = (Dice(6), 0, 0, std::time::Instant::now());
        while (read < 3_000_000 || late < 20) && started.elapsed().as_secs() < 20 {
            let (mut watch, mut next) = (Watch::new(&wire), None);
            for _ in 0..dice.below(6) {
                if dice.below(8) == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(1)); // meanwhile the writer overtakes
                }
                let news = watch.read(0.01);
                let [before, after] = &news.sound;
                assert_eq!(before[0].len(), after[0].len());
                assert!(before[0].iter().zip(&after[1]).all(|(x, y)| *y == -x), "before and after are not aligned");
                read += before[0].len();
                if let (Some(&first), Some(&last)) = (before[0].first(), before[0].last()) {
                    late += usize::from(next.is_some_and(|next| next != first)); // a part in between was lost
                    next = Some((last + 1.0) % 60_001.0);
                }
            }
        }
        assert!(read > 100_000 && late >= 20, "this tested nothing: {read}, {late}");
    });
}

/// Even while remembered sound is returned without computing, the meters show the values from when that sound was computed
#[test]
fn wire_values_of_the_remembered_sound_arrive_when_it_is_returned() {
    let input = Audio::noise(48000);
    let mut deck = Deck::new(Plan { usage: Use::Always, cost: 0.0, pace: 24, reels: 0, direct: true }, 2, &[]);
    let mut watch = Watch::new(&deck.wire);
    for time in 0..3 {
        let mut heard = Heard::default();
        for at in (0..input.len()).step_by(128) {
            deck.run(at, input.0.each_ref().map(|x| &x[at..at + 128]));
            heard.take(&mut watch);
        }
        assert_eq!(heard.shown, wanted(&input), "time {time}");
    }
    assert!(deck.engine.replay().map_or(0, Replay::spared) > 1500, "the remembered sound is not used");
}

#[test]
fn wire_takes_no_place_and_copies_nothing_when_no_window_watches() {
    let input = Audio::noise(512);
    let both = input.0.each_ref().map(|x| &x[..]);
    let mut deck = Deck::new(never(), 2, &[]);
    deck.run(0, both);
    assert!(!deck.wire.has_room() && !deck.wire.is_watched());
    let mut first = Watch::new(&deck.wire);
    let mut second = Watch::new(&deck.wire);
    second.read(0.0);
    deck.run(512, both);
    assert_eq!((first.read(0.0).sound[0][0].len(), second.read(0.0).sound[0][0].len()), (512, 512)); // even with 2 windows, it reaches both
    drop(first);
    assert!(deck.wire.is_watched());
    drop(second);
    assert!(!deck.wire.is_watched());
    deck.run(1024, both);
    assert_eq!(Watch::new(&deck.wire).read(0.0).sound[1][0].len(), 0, "sound from before the opening is still there");
}

/// Puts everything the product is told into the sound and the values
#[derive(Default)]
struct Diary(f64);
impl Effect for Diary {
    type Params = Params;
    fn control(&mut self, p: &Params, cx: &Context) {
        let t = cx.transport();
        self.0 = (self.0 * 0.5 + cx.grid as f64 * 0.001 + t.beat * 0.01 + t.bar * 0.1 + f64::from(p.gain.now())) % 1.0;
    }
    fn process(&mut self, _: &Params, b: &mut Block) {
        for i in 0..b.frames() {
            b.put(i, b.both(i).map(|x| x + self.0 as f32));
        }
    }
    fn tail(&self, p: &Params) -> f64 {
        0.002 + f64::from(p.gain.target()) * 1.0e-6
    }
}

/// A product without Bypass, Mix, Output and Auto gain. With Auto gain the loudness is always measured, so it cannot go the short way
static LEAN: PluginInfo = PluginInfo { params: SHOW.params.split_at(4).1, ..SHOW };

/// While a window watches, it computes in the usual way. If none does, it goes the short way where nothing happens. The sound does not differ by one bit
#[test]
fn wire_sounds_the_same_whether_a_window_watches_or_not() {
    for (channels, known, block) in [(2, true, 512), (2, false, 480), (1, true, 64), (2, true, 97), (1, false, 4096)] {
        let input = Audio::bursts(60_000, 3000, 3000, 21);
        let events = moves(60_000, 4000, &[GAIN], 22);
        let heard = [false, true].map(|watched| {
            let mut engine = Engine::new(&LEAN, make::<Diary>());
            let wire = Wire::new(&LEAN).unwrap();
            let _watch = watched.then(|| Watch::new(&wire));
            engine.connect(Some(wire.clone()));
            engine.plan(never());
            engine.prepare(48000.0, channels, false, &plain()[4..]).unwrap();
            let (mut out, mut tails, mut events) = ([vec![9.0; input.len()], vec![9.0; input.len()]], Vec::new(), events.iter().peekable());
            for at in (0..input.len()).step_by(block) {
                let to = input.len().min(at + block);
                while let Some(&(_, param, x)) = events.next_if(|e| e.0 < to) {
                    engine.set(param as usize - 5, x);
                }
                let beat = at as f64 / 24000.0;
                let transport = Transport { playing: true, tempo: 120.0, beat, bar: beat.floor(), numerator: 1, denominator: 4 }; // one bar for every beat
                engine.place(&Place { transport, sample: known.then_some(at as i64), has_bar: known });
                engine.begin_block(to - at);
                let (from, into) = (input.0.each_ref().map(|x| x[at..].as_ptr()), out.each_mut().map(|x| x[at..].as_mut_ptr()));
                // SAFETY: all hold to - at numbers and do not move until this statement is over
                let io = unsafe { Io::new(&from[..channels], &[], &into[..channels]) };
                assert_eq!(engine.run(&io, 0, to - at), to - at);
                tails.push(engine.tail());
            }
            (out, tails, engine.short)
        });
        assert!((&heard[0].0, &heard[0].1) == (&heard[1].0, &heard[1].1), "{channels} ch, {block} at a time");
        // Out of 1,875 cells, only those where something happens go the usual way. From the end of the sound until the rest it is the short way too
        let [(.., [short, dozed]), (.., watched)] = [&heard[0], &heard[1]];
        assert!(block % GRID != 0 || short + dozed >= 1700, "{channels} ch, {block} at a time: {short} + {dozed}");
        assert_eq!(*watched, [0, 0]);
        let left = &heard[0].0[0];
        assert!(left.iter().any(|&y| y != 0.0) && left.iter().filter(|&&y| y == 0.0).count() > 3000, "it went through neither rest nor sound");
    }
}

/// While the sound of the product is not coming out, the reduction is 0 and the other values stay as they were (NaN)
#[test]
fn wire_reduction_becomes_0_during_rest_and_bypass() {
    let (sound, silence) = (Audio::noise(3200), Audio::new(3200));
    for (settings, input, rests) in [(&[][..], &silence, 90), (&[(BYPASS, 1.0)][..], &sound, 100)] {
        let mut deck = Deck::new(never(), 2, settings);
        let (mut watch, mut heard) = (Watch::new(&deck.wire), Heard::default());
        let out = deck.run(0, input.0.each_ref().map(|x| &x[..]));
        heard.take(&mut watch);
        assert!(heard.sound[0] == input.0 && heard.sound[1] == out);
        assert_eq!(heard.shown[0], [0.0; 100]);
        assert!(heard.shown[1].iter().filter(|x| x.is_nan()).count() >= rests);
        assert_eq!(deck.engine.dropping(), Some(0.0));
    }
}

#[test]
fn wire_mono_product_delivers_the_same_sound_left_and_right() {
    let input = Audio::noise(640);
    let mut deck = Deck::new(never(), 1, &[]);
    let (mut watch, mut heard) = (Watch::new(&deck.wire), Heard::default());
    let out = deck.run(0, input.0.each_ref().map(|x| &x[..]));
    heard.take(&mut watch);
    assert_eq!(heard.sound, [[input.0[0].clone(), input.0[0].clone()], [out[0].clone(), out[0].clone()]]);
}

/// Even when the host stops the sound, the needles do not stop halfway but go down
#[test]
fn wire_silence_arrives_when_no_more_sound_comes() {
    let input = Audio::noise(512);
    let mut deck = Deck::new(never(), 2, &[]);
    let mut watch = Watch::new(&deck.wire);
    deck.run(0, input.0.each_ref().map(|x| &x[..]));
    assert_eq!(watch.read(0.016).sound[1][0].len(), 512);
    for _ in 0..6 {
        assert_eq!(watch.read(0.016).sound[1][0].len(), 0); // it may only be waiting for the next block
    }
    let news = watch.read(0.016);
    assert_eq!((&news.sound[1][0], &news.shown[0]), (&vec![0.0; 768], &vec![0.0; 24]));
    assert!(news.shown[1].is_empty());
}

/// Even when given broken values, it gives them neither to the window nor to the host
#[test]
fn wire_values_that_are_not_finite_are_thrown_away() {
    #[derive(Default)]
    struct Wild;
    impl Effect for Wild {
        type Params = Params;
        fn process(&mut self, _: &Params, b: &mut Block) {
            for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                [3.0, bad].iter().for_each(|x| b.show(&DROP, *x));
                [0.25, bad].iter().for_each(|x| b.show(&TURN, *x));
            }
            (0..b.frames()).for_each(|i| b.put(i, [0.1; 2]));
        }
    }
    let mut engine = Engine::new(&SHOW, make::<Wild>());
    let wire = Wire::new(&SHOW).unwrap();
    engine.connect(Some(wire.clone()));
    engine.plan(never());
    engine.prepare(48000.0, 2, false, &plain()).unwrap();
    let mut deck = Deck { engine, wire, channels: 2 };
    let mut watch = Watch::new(&deck.wire);
    let input = Audio::noise(64);
    deck.run(0, input.0.each_ref().map(|x| &x[..]));
    assert_eq!(watch.read(0.0).shown, [[3.0; 2], [0.25; 2]]);
    assert_eq!(deck.engine.dropping(), Some(3.0));
}

/// Even when it reads late and a part is lost, the rows of values do not shift
#[test]
fn wire_values_are_not_swapped_even_when_not_read_for_long() {
    let input = Audio::noise(48000);
    let mut deck = Deck::new(never(), 2, &[]);
    let (mut watch, mut heard) = (Watch::new(&deck.wire), Heard::default());
    deck.run(0, input.0.each_ref().map(|x| &x[..]));
    heard.take(&mut watch);
    let all = wanted(&input);
    for i in 0..2 {
        assert_eq!(heard.sound[0][i], input.0[i][48000 - 16384..]);
        assert_eq!(heard.shown[i], all[i][1500 - 512..]);
    }
}

#[test]
fn wire_clap_host_sees_the_reduction_too() {
    let input = Audio::make(320, |_, _| 0.6);
    let mut show = Rig::new(product_of::<Show>(&SHOW), &[], 48000.0, 2);
    let metering: &abi::GainMetering = show.find(abi::GAIN_METERING);
    // SAFETY: plugin lives until show is gone
    let now = |show: &Rig| unsafe { (metering.get)(show.plugin) };
    assert_eq!(now(&show), 0.0);
    show.run(&input);
    assert!((now(&show) + 6.0).abs() < 1e-5, "{}", now(&show));
    let plain = rig::<Gain>(&[]); // a product that shows no reduction does not have this interface
    // SAFETY: the same
    assert!(unsafe { ((*plain.plugin).get_extension)(plain.plugin, abi::GAIN_METERING.as_ptr()) }.is_null());
}
