//! The program that runs without a DAW (docs/spec.md, chapter 25): the way of the sound from the device to the product and back

use super::notes::{Chimes, SONG, SYNTH, plain_song_at};
use super::*;
use crate::app::line::{End, Line};
use crate::app::player::{Both, Player, heard, messages, spoken};
use crate::runtime::instance::ASK_RESTART;
use crate::runtime::keys::Message;

/// Plays `input` in blocks of these lengths, one after the other and over again. `now` counts the time like the clock of the program
fn play(player: &Player, input: &Audio, lengths: &[usize]) -> Audio {
    let mut out = Audio::new(input.len());
    let (mut from, mut turn) = (0, 0);
    while from < input.len() {
        let frames = lengths[turn % lengths.len()].min(input.len() - from);
        let _watching = NoMemory::new();
        player.play_at(0, frames, |i| [input.0[0][from + i], input.0[1][from + i]], |i, both| (out.0[0][from + i], out.0[1][from + i]) = both.into());
        (from, turn) = (from + frames, turn + 1);
    }
    out
}

/// The sound does not change by a bit, whatever the length of the blocks of the device
#[test]
fn app_sounds_like_the_plugin() {
    let input = Audio::noise(30_000);
    let set = [(GAIN, -7.3), (LEVEL, 0.37)];
    for product in [Product::of::<Gain>(), Product::of::<Late>(), Product::of::<Echo>()] {
        let mut rig = Rig::new(product, &set, 48000.0, 2);
        let wanted = rig.run(&input);
        for lengths in [&[256][..], &[1, 7, 480, 33], &[5000]] {
            let player = Player::new(product);
            set.iter().for_each(|&(n, x)| player.it().show(player.it().index_of(n).unwrap(), x));
            assert!(player.start(48000.0));
            assert_eq!(play(&player, &input, lengths).differs_at(&wanted), None, "{lengths:?}");
        }
    }
}

/// A knob that is moved in the window reaches the sound, and one that needs a restart asks for it
#[test]
fn app_hears_what_was_moved_in_the_window() {
    let player = Player::new(Product::of::<Late>());
    let it = player.it();
    assert!(player.start(44100.0));
    let index = |n| it.index_of(n).unwrap();
    it.turn(index(LEVEL), 1.0);
    let click = Audio::make(3000, |_, i| f64::from(u8::from(i == 0)));
    let place = |sound: &Audio| sound.0[0].iter().position(|x| *x != 0.0);
    assert_eq!(place(&play(&player, &click, &[128])), Some(100));
    it.turn(index(SIZE), 1.0);
    assert!(it.takes(ASK_RESTART));
    assert!(player.start(44100.0));
    assert_eq!(place(&play(&player, &click, &[128])), Some(1000));
    player.stop();
    assert!(play(&player, &click, &[128]).is_quiet(0..3000), "it sounds after it was stopped");
}

/// Notes keep their distance in time to the sample, one block late
#[test]
fn app_plays_notes_at_even_times() {
    let rate = 10_000.0; // one tick of the clock is one sample
    let wanted = plain_song_at(rate);
    for length in [64, 480, 3008] { // whole cells of the grid, so that bends are joined at the same places
        let player = Player::new(Product { info: &SYNTH, ..Product::of::<Chimes>() });
        assert!(player.start(rate));
        let mut out = Vec::new();
        for from in (0..64_000).step_by(length) {
            // the block that begins at this time hears what was played in the time before it
            let played = SONG.iter().filter(|(time, _)| (from..from + length).contains(&(time + length)));
            played.for_each(|(time, message)| player.strike_at(*time as u32, *message));
            player.play_at(from as u32, length, |_| [0.0; 2], |_, both| out.push(both[0]));
        }
        let shown = 64_000 - length;
        assert_eq!(out[length..length + shown], wanted[..shown], "{length}");
    }
    // an effect that takes no notes does not collect them either
    let player = Player::new(Product::of::<Gain>());
    player.strike(Message::Bend { channel: 0, to: 0.0 });
}

/// A note from before the program was ready, and one with a clock that has run out, begin at the start of a block
#[test]
fn app_plays_notes_with_odd_times() {
    let player = Player::new(Product { info: &SYNTH, ..Product::of::<Chimes>() });
    assert!(player.start(48000.0));
    let on = |key| Message::On { channel: 0, key, force: 1.0, id: -1 };
    let first = |now| {
        let mut heard = None;
        player.play_at(now, 256, |_| [0.0; 2], |i, both| if both != [0.0; 2] { heard = heard.or(Some(i)) });
        heard
    };
    assert_eq!(first(1000), None);
    player.strike_at(3, on(60));
    assert_eq!(first(2000), Some(0));
    player.strike_at(u32::MAX, Message::Cut { channel: None, key: None });
    (0..20).for_each(|_| { first(u32::MAX); }); // it dies away
    assert_eq!(first(u32::MAX), None);
    player.strike_at(u32::MAX, on(60));
    assert_eq!(first(u32::MAX), Some(0));
}

/// A keyboard is pulled out while a key is held. Nobody can let go of that key any more
#[test]
fn app_ends_the_notes_of_a_keyboard_that_is_gone() {
    let player = Player::new(Product { info: &SYNTH, ..Product::of::<Chimes>() });
    assert!(player.start(48000.0));
    let sounds = || {
        let mut is_heard = false;
        (0..40).for_each(|_| player.play_at(u32::MAX, 256, |_| [0.0; 2], |_, both| is_heard = both != [0.0; 2]));
        is_heard
    };
    player.strike(Message::On { channel: 0, key: 60, force: 1.0, id: -1 });
    let mut open = vec!["Keys 61", "Pads"];
    player.unplug(&mut open, |_| true);
    assert!(sounds() && open.len() == 2, "nothing was pulled out");
    player.unplug(&mut open, |name| *name == "Pads");
    assert!(!sounds());
    assert_eq!(open, ["Pads"]);
}

/// A product that panics falls silent, the program goes on, and it can start again
#[test]
fn app_goes_on_after_a_panic() {
    #[derive(Default)]
    struct Falls;
    impl Effect for Falls {
        type Params = Params;
        fn process(&mut self, p: &Params, b: &mut Block) {
            assert!(p.mode != Mode::B, "on purpose");
            (0..b.channels()).for_each(|c| b.output(c).fill(1.0));
        }
        fn tail(&self, _: &Params) -> f64 {
            f64::INFINITY
        }
    }
    let player = Player::new(Product::of::<Falls>());
    let it = player.it();
    assert!(player.start(48000.0));
    let mode = it.index_of(MODE).unwrap();
    let sound = |of: &Player| play(of, &Audio::new(512), &[256]).0[0][511];
    assert_eq!(sound(&player), 1.0);
    it.turn(mode, 1.0);
    assert_eq!(sound(&player), 0.0);
    assert!(it.report().is_some());
    it.turn(mode, 0.0);
    assert_eq!(sound(&player), 0.0);
    assert!(player.start(48000.0));
    assert_eq!(sound(&player), 1.0);
}

#[test]
fn app_fits_any_number_of_channels() {
    let into = |count: usize| {
        let mut to = vec![9.0; count];
        spoken([1.0, 0.5], &mut to);
        to
    };
    assert_eq!([into(0), into(1), into(2), into(4)], [vec![], vec![0.75], vec![1.0, 0.5], vec![1.0, 0.5, 0.0, 0.0]]);
    let all: [Both; 4] = [heard(&[]), heard(&[0.3]), heard(&[0.3, 0.4]), heard(&[0.3, 0.4, 0.5])];
    assert_eq!(all, [[0.0; 2], [0.3; 2], [0.3, 0.4], [0.3, 0.4]]);
    // a product for one channel gives the same to both sides
    static ONE: PluginInfo = PluginInfo { stereo: false, ..info(false) };
    let player = Player::new(Product { info: &ONE, ..Product::of::<Gain>() });
    assert!(player.start(48000.0));
    let out = play(&player, &Audio::noise(300), &[100]);
    assert!(!out.is_quiet(0..300) && out.0[0] == out.0[1]);
}

/// An input and an output with clocks of their own: the speed and the length of the blocks of each. Returns what came out
fn across(seconds: f64, input: (f64, usize), output: (f64, usize), wave: impl Fn(u64) -> f32) -> Vec<f32> {
    let line = Line::new();
    let mut end = End::new(&line, input.1, 48000.0);
    let (mut given, mut out) = (0_u64, Vec::new());
    let blocks = (seconds * output.0 / output.1 as f64) as usize;
    out.reserve(blocks * output.1);
    let _watching = NoMemory::new();
    for block in 0..blocks {
        let now = block as f64 * output.1 as f64 / output.0;
        while (given + input.1 as u64) as f64 <= now * input.0 {
            line.put(input.1, |i| [wave(given + i as u64), -wave(given + i as u64)]);
            given += input.1 as u64;
        }
        end.take(&line, output.1, |_, both| {
            assert_eq!(both[0], -both[1]);
            out.push(both[0]);
        });
    }
    out
}
/// Counts up. Up to 2^24 every number is exact, so the place that a sample came from can be read from it
fn count(i: u64) -> f32 {
    (i + 1) as f32
}

/// If both run at the same speed, everything arrives unchanged, and soon
#[test]
fn app_two_devices_with_one_speed_lose_nothing() {
    for (ins, outs) in [(480, 480), (128, 480), (1024, 64), (441, 512)] {
        let out = across(20.0, (48000.0, ins), (48000.0, outs), count);
        let sound = &out[96_000..]; // the first second is for finding out how much is needed
        assert!(sound.windows(2).all(|two| two[1] == two[0] + 1.0), "{ins} {outs}");
        let late = (96_000 + 1) as f32 - sound[0];
        assert!(late <= (2 * ins + outs) as f32 + 300.0, "{ins} {outs}: {late} samples late");
    }
}

/// If they do not, a few samples are left out or played twice now and then, without a gap or a jump
#[test]
fn app_two_devices_with_two_speeds_go_on_for_hours() {
    let turn = |i: u64| ((i % 480) as f32 / 480.0 * std::f32::consts::TAU).sin() * 0.5; // 100 Hz
    let steepest = 0.5 * std::f32::consts::TAU / 480.0;
    for speed in [48000.0 * (1.0 + 2e-4), 48000.0 * (1.0 - 2e-4)] {
        for (ins, outs) in [(480, 480), (64, 1024), (512, 64)] {
            let out = across(120.0, (speed, ins), (48000.0, outs), turn);
            let sound = &out[96_000..];
            let worst = sound.windows(2).map(|two| (two[1] - two[0]).abs()).fold(0.0, f32::max);
            assert!(worst < 5.0 * steepest, "{speed} {ins} {outs}: a step of {worst}");
            assert!(sound.chunks(480).all(|one| one.iter().any(|x| x.abs() > 0.3)), "{speed} {ins} {outs}: a gap");
            // over 118 seconds, 2 in 10,000 samples have to go or to come. All else is as it was
            let places = across(120.0, (speed, ins), (48000.0, outs), count);
            let faded = places[96_000..].windows(2).filter(|two| two[1] != two[0] + 1.0).count();
            assert!((1..20_000).contains(&faded), "{speed} {ins} {outs}: {faded} samples in fades");
        }
    }
}

/// An input that stops falls silent without a click, and comes back when it goes on
#[test]
fn app_an_input_that_stops_and_goes_on() {
    let line = Line::new();
    let mut end = End::new(&line, 256, 48000.0);
    let mut out = Vec::new();
    for block in 0..60 {
        if !(20..40).contains(&block) {
            line.put(256, |_| [0.5; 2]);
        }
        end.take(&line, 256, |_, both| out.push(both[0]));
    }
    let whole = |range: std::ops::Range<usize>| out[range.start * 256..range.end * 256].iter().all(|x| *x == 0.5);
    let quiet = |range: std::ops::Range<usize>| out[range.start * 256..range.end * 256].iter().all(|x| *x == 0.0);
    assert!(whole(5..20) && quiet(25..40) && whole(45..60));
    let ends = out[..60 * 256].windows(2).map(|two| (two[0] - two[1]).abs()).fold(0.0, f32::max);
    assert!(ends < 0.005, "a step of {ends}");
    // the output was stopped for 2 seconds. It goes on with what is new
    (0..400).for_each(|block| line.put(256, |_| [block as f32; 2]));
    let mut first = 0.0;
    for _ in 0..8 {
        line.put(256, |_| [1000.0; 2]);
        end.take(&line, 256, |_, both| first = both[0]);
    }
    assert_eq!(first, 1000.0);
}

/// What a MIDI device sends at once can hold several messages, and some that are not for us, even in the middle of others
#[test]
fn app_reads_the_messages_of_a_midi_device() {
    let one = |bytes| Message::from_midi(bytes).unwrap();
    let read = |bytes: &[u8]| messages(bytes).collect::<Vec<_>>();
    let (on, off, bend) = (one([0x90, 60, 100]), one([0x81, 60, 0]), one([0xe0, 0, 64]));
    assert_eq!(read(&[0x90, 60, 100]), [on]);
    assert_eq!(read(&[0x90, 60, 100, 0x81, 60, 0, 0xe0, 0, 64]), [on, off, bend]);
    assert_eq!(read(&[0xf8, 0x90, 0xfe, 60, 0xf8, 100, 0xf8]), [on], "the clock is in between");
    assert_eq!(read(&[0xf0, 0x7e, 0x10, 0x20, 0xf7, 0x81, 60, 0]), [off], "a long message of a maker comes first");
    assert_eq!(read(&[0xc0, 5, 0x90, 60, 100]), [on], "choosing a sound is not used, and has only one value");
    assert_eq!(read(&[0xd0, 80, 0x90, 60, 100]), [one([0xd0, 80, 0]), on], "the pressure of a channel has only one value too");
    for cut in [&[0x90][..], &[0x90, 60], &[60, 100], &[], &[0xf0, 1, 2]] {
        assert_eq!(read(cut), [], "{cut:x?}");
    }
    assert_eq!(read(&[0x90, 60, 0x81, 60, 0]), [off], "the first one was cut off");
}
