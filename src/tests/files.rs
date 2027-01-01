//! Files the user chooses: reading, handing over, finding again and saving (docs/spec.md 6.6)

use crate::effect::{Block, Context, Effect, Setup};
use crate::glue::{File, FileInfo, Knobs, ParamInfo, PluginInfo, Seat};
use crate::params::File as Chosen;
use crate::runtime::files::{Place, State};
use crate::runtime::hash::sha256;
use crate::runtime::core::make;
use crate::runtime::engine::Io;
use crate::runtime::instance::{Instance, Product, Stage};
use crate::wave::{self, Wave};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static INFO: PluginInfo = PluginInfo { files: &[FileInfo { id: "sample", name: "Sample", max_mb: 1 }, FileInfo { id: "other", name: "Other", max_mb: 1 }], params: &const { [bypass()] }, ..super::info(false) };
const fn bypass() -> ParamInfo {
    let [bypass, ..] = super::params();
    bypass
}

struct Params {
    sample: Chosen,
    other: Chosen,
}
impl Knobs for Params {
    const INFO: &'static PluginInfo = &INFO;
    fn new() -> Self {
        Params { sample: Chosen::empty(), other: Chosen::empty() }
    }
    fn each(&mut self, _: &mut dyn FnMut(Seat<'_>)) {}
    fn files(&mut self, visit: &mut dyn FnMut(&mut File)) {
        visit(&mut self.sample);
        visit(&mut self.other);
    }
}

/// Puts out the first sample of each file, and in the third place how often one has changed
#[derive(Default)]
struct Reader {
    at_start: f32,
    changes: f32,
}
impl Effect for Reader {
    type Params = Params;
    fn prepare(&mut self, p: &Params, _: &Setup) {
        self.at_start = first(&p.sample);
    }
    fn reset(&mut self) {}
    fn control(&mut self, p: &Params, _: &Context) {
        self.changes += f32::from(p.sample.changed());
    }
    fn process(&mut self, p: &Params, b: &mut Block) {
        b.output(0).fill(first(&p.sample) + first(&p.other));
        b.output(1).fill(self.changes);
    }
}
fn first(file: &Chosen) -> f32 {
    file.now().map_or(0.0, |wave| wave.channel(0)[0])
}

/// A folder of its own for each test, which goes away with it
struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!("volund-files-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
    fn put(&self, name: &str, level: f32) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, wav(3, 32, 1, 44100, &[level; 8].map(f32::to_le_bytes).concat())).unwrap();
        path
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wav(kind: u16, bits: u16, channels: u16, rate: u32, sound: &[u8]) -> Vec<u8> {
    let one = bits / 8 * channels;
    let form = [&kind.to_le_bytes()[..], &channels.to_le_bytes(), &rate.to_le_bytes(), &(rate * u32::from(one)).to_le_bytes(), &one.to_le_bytes(), &bits.to_le_bytes()].concat();
    let chunk = |name: &[u8], body: &[u8]| [name, &(body.len() as u32).to_le_bytes(), body, &[0][..body.len() % 2]].concat();
    let all = [&b"WAVE"[..], &chunk(b"LIST", b"odd"), &chunk(b"fmt ", &form), &chunk(b"data", sound)].concat();
    [&b"RIFF"[..], &(all.len() as u32).to_le_bytes(), &all].concat()
}

struct Stand {
    it: Instance,
    stage: Stage,
}
impl Stand {
    fn it(&self) -> &Instance {
        &self.it
    }
    fn restart(&mut self) {
        self.it.deactivate(&mut self.stage);
        assert!(self.it.activate(&mut self.stage, 48000.0));
    }
    /// What comes out at the end of one block
    fn level(&mut self) -> [f32; 2] {
        let mut out = [[0.0_f32; 64]; 2];
        let to = out.each_mut().map(|channel| channel.as_mut_ptr());
        let input = [[0.0_f32; 64]; 2];
        let from = input.each_ref().map(|channel| channel.as_ptr());
        self.stage.begin(&self.it, 64);
        // SAFETY: all have the same length and do not move until this function is over
        let io = unsafe { Io::new(&from, &[], &to) };
        assert_eq!(self.stage.run(&io, 0, 64), 64);
        self.stage.end(&self.it);
        out.map(|channel| channel[63])
    }
}
fn stand() -> Stand {
    let (it, stage) = Instance::new(Product { info: &INFO, create: make::<Reader> });
    let mut stand = Stand { it, stage };
    assert!(stand.it.activate(&mut stand.stage, 48000.0));
    stand
}
fn state(rig: &Stand, i: usize) -> State {
    rig.it().files().unwrap().settle();
    rig.it().files().unwrap().state(i)
}
fn choose(rig: &Stand, i: usize, path: &Path) -> State {
    rig.it().choose(i, Some(path));
    state(rig, i)
}

#[test]
fn files_the_print_is_that_of_everybody_else() {
    let hex = |data: &[u8]| sha256(data).iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    // FIPS 180-4 and the examples of NIST
    assert_eq!(hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
    assert_eq!(hex(&vec![b'a'; 1_000_000]), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
}

#[test]
fn files_every_kind_of_wav() {
    let read = |kind, bits, bytes: &[u8]| wave::read(&wav(kind, bits, 1, 48000, bytes)).unwrap().channel(0).to_vec();
    assert_eq!(read(1, 16, &[0, 0x40, 0, 0x80]), [0.5, -1.0]);
    assert_eq!(read(1, 24, &[0, 0, 0x40, 0, 0, 0x80]), [0.5, -1.0]);
    assert_eq!(read(1, 32, &[0, 0, 0, 0x40, 0, 0, 0, 0x80]), [0.5, -1.0]);
    assert_eq!(read(3, 32, &[0.5_f32.to_le_bytes(), f32::NAN.to_le_bytes()].concat()), [0.5, 0.0]);
    assert_eq!(read(3, 64, &0.5_f64.to_le_bytes()), [0.5]);
    let two = wave::read(&wav(1, 16, 2, 22050, &[0, 0x40, 0, 0x20, 0, 0, 0, 0])).unwrap();
    assert_eq!((two.channels(), two.len(), two.rate(), two.channel(0), two.channel(1)), (2, 2, 22050.0, &[0.5, 0.0][..], &[0.25, 0.0][..]));
    for (broken, why) in [(wav(1, 8, 1, 48000, &[0; 8]), "a kind"), (wav(1, 16, 3, 48000, &[0; 12]), "more than 2"), (wav(1, 16, 1, 10, &[0; 8]), "sample rate"), (wav(1, 16, 1, 48000, &[]), "no sound"), (b"RIFF".to_vec(), "not a WAV")] {
        assert!(wave::read(&broken).unwrap_err().contains(why), "{why}");
    }
    // Cut short anywhere, it is refused or shorter, and never panics
    let whole = wav(1, 16, 2, 48000, &[1; 64]);
    (0..whole.len()).for_each(|end| drop(wave::read(&whole[..end])));
}

#[test]
fn files_between_the_samples() {
    let line = Wave::new(48000, vec![(0..8).map(|i| i as f32).collect()]);
    for place in [1.0, 1.25, 3.5, 5.0] {
        assert_eq!(line.at(place), [place as f32; 2], "a straight line stays straight");
    }
    assert_eq!([line.at(-0.1), line.at(8.0), line.at(f64::NAN), line.at(f64::INFINITY)], [[0.0; 2]; 4]);
}

#[test]
fn files_reach_the_sound() {
    let (folder, mut rig) = (Folder::new(), stand());
    assert_eq!(state(&rig, 0), State::Empty);
    let [silence, before] = rig.level(); // at the start it counts as changed
    assert!(silence == 0.0 && before >= 1.0);
    assert_eq!(choose(&rig, 0, &folder.put("a.wav", 0.25)), State::Ready);
    assert_eq!(choose(&rig, 1, &folder.put("b.wav", 0.5)), State::Ready);
    assert_eq!(rig.level(), [0.75, before + 1.0]);
    assert_eq!(rig.level(), [0.75, before + 1.0]);
    rig.it().choose(0, None);
    assert_eq!((rig.level(), state(&rig, 0)), ([0.5, before + 2.0], State::Empty));
}

#[test]
fn files_that_cannot_be_played() {
    let (folder, mut rig) = (Folder::new(), stand());
    choose(&rig, 0, &folder.put("a.wav", 0.25));
    assert_eq!(rig.level()[0], 0.25);
    assert_eq!(choose(&rig, 0, &folder.0.join("nothing.wav")), State::Missing);
    assert_eq!(rig.level()[0], 0.0, "silent, and not the one before");
    assert_eq!(choose(&rig, 0, &folder.0), State::Missing, "a folder");
    fs::write(folder.0.join("text.wav"), "text").unwrap();
    assert_eq!(choose(&rig, 0, &folder.0.join("text.wav")), State::Broken("not a WAV file"));
    fs::write(folder.0.join("long.wav"), wav(1, 16, 1, 48000, &vec![0; 1 << 20])).unwrap();
    assert_eq!(choose(&rig, 0, &folder.0.join("long.wav")), State::Broken("too large"));
}

/// Of several wishes in a row, the last one counts, whichever is read first
#[test]
fn files_the_last_wish_counts() {
    let (folder, mut rig) = (Folder::new(), stand());
    let all: Vec<_> = (1..=20).map(|i| folder.put(&format!("{i}.wav"), i as f32 / 32.0)).collect();
    for path in &all {
        rig.it().choose(0, Some(path));
    }
    assert_eq!(state(&rig, 0), State::Ready);
    assert_eq!(rig.level()[0], 0.625);
    rig.it().choose(0, Some(&all[0]));
    rig.it().choose(0, None);
    assert_eq!((state(&rig, 0), rig.level()[0]), (State::Empty, 0.0));
}

#[test]
fn files_come_back_with_the_project() {
    let (folder, rig) = (Folder::new(), stand());
    let path = folder.put("a.wav", 0.25);
    choose(&rig, 0, &path);
    let saved = rig.it().save();
    let open = || {
        let rig = stand();
        assert!(rig.it().load(&saved));
        rig
    };
    let mut same = open();
    assert_eq!(state(&same, 0), State::Ready);
    assert_eq!(same.level()[0], 0.25);
    assert_eq!(same.it().save(), saved);
    // Only the place and the print are in it
    let places = same.it().files().unwrap().places();
    assert_eq!(places, [Some(Place { path: path.to_str().unwrap().into(), size: fs::metadata(&path).unwrap().len(), print: Some(sha256(&fs::read(&path).unwrap())) }), None]);
    assert_eq!(places[0].as_ref().unwrap().name(), "a.wav");

    // It was moved: silent until the user shows where it is
    let moved = folder.0.join("moved.wav");
    fs::rename(&path, &moved).unwrap();
    let mut gone = open();
    assert_eq!((state(&gone, 0), gone.level()[0]), (State::Missing, 0.0));
    assert_eq!(gone.it().save(), saved, "saving again does not forget what is missing");
    assert_eq!((choose(&gone, 0, &moved), gone.level()[0]), (State::Ready, 0.25));

    // Another one has its name: silent until the user says that it is meant
    folder.put("a.wav", 0.5);
    let mut other = open();
    assert_eq!((state(&other, 0), other.level()[0]), (State::Changed, 0.0));
    assert_eq!(other.it().save(), saved);
    other.it().files().unwrap().accept(0);
    assert_eq!((state(&other, 0), other.level()[0]), (State::Ready, 0.5));
    assert_ne!(other.it().save(), saved);

    // A project without a file takes away the one that is there
    assert!(other.it().load(&stand().it().save()));
    assert_eq!((state(&other, 0), other.level()[0]), (State::Empty, 0.0));
}

/// The sound starts only after the file has been read, so prepare() and the first sample have it
#[test]
fn files_are_there_at_the_start() {
    let (folder, first) = (Folder::new(), stand());
    choose(&first, 0, &folder.put("a.wav", 0.25));
    let saved = first.it().save();
    let mut rig = stand();
    assert!(rig.it().load(&saved));
    rig.restart();
    assert_eq!(rig.level()[0], 0.25);
}

/// What was handed over is freed by the main thread, after the product has let go
#[test]
fn files_are_freed_behind_the_sound() {
    let (folder, mut rig) = (Folder::new(), stand());
    choose(&rig, 0, &folder.put("a.wav", 0.25));
    rig.level();
    let held = rig.it().files().unwrap().wave(0).unwrap();
    choose(&rig, 0, &folder.put("b.wav", 0.5));
    rig.level();
    rig.it().files().unwrap().tidy();
    assert!(!held.is_last(), "the list keeps what is still in use");
    drop(held);
    rig.it().files().unwrap().tidy();
    assert_eq!(rig.it().files().unwrap().lent(), 1);
}
