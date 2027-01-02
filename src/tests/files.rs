//! Files the user chooses: reading, handing over, finding again and saving (docs/spec.md 6.6)

use super::place::{Desk, placed, put};
use crate::effect::{Block, Context, Effect, Setup};
use crate::glue::{File, FileInfo, Knobs, OwnInfo, ParamInfo, PluginInfo, Reading, ReadoutInfo, Seat, What, gauge};
use crate::params::File as Chosen;
use crate::runtime::files::{Place, State};
use crate::runtime::hash::sha256;
use crate::runtime::state::{Needed, needs};
use crate::runtime::core::make;
use crate::runtime::engine::{Engine, Io};
use crate::runtime::instance::{Instance, Product, Stage};
use crate::runtime::replay::{Plan, Use};
use crate::runtime::wire::News;
use crate::view::bar::Want;
use crate::view::file::{self, Shown};
use crate::view::line::at;
use crate::view::piece::{Key, Phase, Wish};
use crate::view::screen::aloud;
use crate::wave::{self, Wave};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub(super) static INFO: PluginInfo = PluginInfo { files: &[FileInfo { id: "sample", name: "Sample", max_mb: 1 }, FileInfo { id: "other", name: "Other", max_mb: 1 }], params: &const { [bypass()] }, ..super::info(false) };
const fn bypass() -> ParamInfo {
    let [bypass, ..] = super::params();
    bypass
}

pub(super) struct Params {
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
pub(super) struct Reader {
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
pub(super) struct Folder(pub PathBuf);
impl Folder {
    pub fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!("volund-files-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
    pub fn put(&self, name: &str, level: f32) -> PathBuf {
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
    assert_eq!(places, [Some(Place { path: path.clone(), size: fs::metadata(&path).unwrap().len(), print: Some(sha256(&fs::read(&path).unwrap())) }), None]);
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
    rig.it().tend_files();
    assert!(!held.is_last(), "the list keeps what is still in use");
    drop(held);
    rig.it().tend_files();
    assert_eq!(rig.it().files().unwrap().lent(), 1);
}

/// The checks put a recording into every file without one on the disk. Into a project that was loaded only where it has one
#[test]
fn files_lent_by_the_checks() {
    let data = wav(3, 32, 1, 44100, &[0.25_f32; 8].map(f32::to_le_bytes).concat());
    let mut rig = stand();
    let lend = |rig: &Stand, all| rig.it().files().unwrap().lend(&data, all);
    lend(&rig, false);
    assert_eq!(rig.level()[0], 0.0);
    lend(&rig, true);
    assert_eq!(rig.level()[0], 0.5, "both files");
    let saved = rig.it().save();
    let mut other = stand();
    assert!(other.it().load(&saved));
    lend(&other, false);
    assert_eq!((state(&other, 1), other.level()[0]), (State::Ready, 0.5));
    assert_eq!(other.it().save(), saved);
}

/// Asks as a host has to: the answer can get longer or shorter from one call to the next while files are being read (docs/spec.md 16.5)
fn read_to_the_end(rig: &super::Rig) -> String {
    use crate::formats::{ASSETS, Assets};
    let assets: &Assets = rig.find(&std::ffi::CString::new(ASSETS).unwrap());
    let mut room: Vec<u8> = Vec::new();
    loop {
        // SAFETY: the plugin lives until rig is gone, and the room is as long as it says
        let size = unsafe { (assets.list)(assets.this, room.as_mut_ptr().cast(), room.len() as u32) } as usize;
        if size >= room.len() {
            room.resize(size + 1, 0);
            continue;
        }
        let list = std::str::from_utf8(&room[..size]).unwrap();
        if !list.contains("\"reading\"") {
            return list.into();
        }
        std::thread::yield_now();
    }
}

/// What a host hears about the files through CLAP when nothing is being read any more. Each call says the same
fn told(rig: &super::Rig) -> String {
    use crate::formats::{ASSETS, Assets};
    let assets: &Assets = rig.find(&std::ffi::CString::new(ASSETS).unwrap());
    // SAFETY: the plugin lives until rig is gone, and the room is as long as it says
    unsafe {
        let size = (assets.list)(assets.this, std::ptr::null_mut(), 0);
        let mut room = vec![b'#'; size as usize + 2];
        assert_eq!((assets.list)(assets.this, room.as_mut_ptr().cast(), size), size);
        assert!(room.iter().all(|byte| *byte == b'#'), "without room for the 0, nothing is written");
        assert_eq!((assets.list)(assets.this, room.as_mut_ptr().cast(), size + 1), size);
        assert_eq!(room[size as usize..], [0, b'#']);
        room.truncate(size as usize);
        String::from_utf8(room).unwrap()
    }
}

/// A host can ask which files a sound needs. It learns what they are and how it is with them, and not where they were
#[test]
fn files_are_listed_for_the_host() {
    let (folder, rig) = (Folder::new(), stand());
    // a name that JSON has to be careful with. Windows does not allow one
    let (name, written) = if cfg!(windows) { ("a b.wav", "a b.wav") } else { ("a \"b\".wav", "a \\\"b\\\".wav") };
    let path = folder.put(name, 0.25);
    choose(&rig, 0, &path);
    let (saved, data) = (rig.it().save(), fs::read(&path).unwrap());
    let print: String = sha256(&data).iter().map(|byte| format!("{byte:02x}")).collect();
    let asked = || {
        let rig = super::Rig::new(Product { info: &INFO, create: make::<Reader> }, &[], 48000.0, 2);
        assert!(rig.load(&saved));
        let list = read_to_the_end(&rig);
        assert_eq!(told(&rig), list);
        list
    };
    let list = |state: &str| {
        let file = format!(r#""file":"{written}","size":{},"sha256":"{print}""#, data.len());
        format!(r#"{{"files":[{{"id":"sample","name":"Sample","source":"external","state":"{state}","without":"silent",{file}}},{{"id":"other","name":"Other","source":"external","state":"empty","without":"silent"}}]}}"#)
    };
    assert_eq!(asked(), list("same"));
    folder.put(name, 0.5);
    assert_eq!(asked(), list("changed"));
    fs::remove_file(&path).unwrap();
    assert_eq!(asked(), list("missing"));
    // a product without files says that it needs none
    assert_eq!(told(&super::rig::<super::Gain>(&[])), "{\"files\":[]}");

    // The same can be read from what was saved, without the product, and with something else after it
    let found = needs(&[&saved[..], b"more"].concat()).unwrap();
    assert_eq!((found.id.as_str(), found.size), (INFO.id.to_str().unwrap(), saved.len()));
    assert_eq!(found.files, [Needed { id: "sample".into(), name: name.into(), path, size: data.len() as u64, print: Some(sha256(&data)) }]);
    for at in 0..saved.len() {
        let mut broken = saved.clone();
        broken[at] ^= 1;
        assert_eq!(needs(&broken), None, "byte {at}");
        assert_eq!(needs(&saved[..at]), None);
    }
}

/// A file that is not read before the test says so
#[cfg(unix)]
struct Slow(PathBuf);
#[cfg(unix)]
impl Slow {
    fn new(folder: &Folder) -> Self {
        let path = folder.0.join("slow.wav");
        assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
        Slow(path)
    }
    fn go(&self, level: f32) {
        fs::write(&self.0, wav(3, 32, 1, 44100, &[level; 8].map(f32::to_le_bytes).concat())).unwrap();
    }
}

/// While another file is read, the one before goes on. That of the project before does not
#[cfg(unix)]
#[test]
fn files_while_one_is_read() {
    let (folder, mut rig) = (Folder::new(), stand());
    let slow = Slow::new(&folder);
    choose(&rig, 0, &folder.put("a.wav", 0.25));
    rig.it().choose(0, Some(&slow.0));
    assert_eq!((rig.it().files().unwrap().state(0), rig.level()[0]), (State::Reading, 0.25));
    slow.go(0.5);
    assert_eq!((state(&rig, 0), rig.level()[0]), (State::Ready, 0.5));
    let saved = rig.it().save();

    let mut other = stand();
    choose(&other, 0, &folder.put("b.wav", 0.75));
    assert_eq!(other.level()[0], 0.75);
    assert!(other.it().load(&saved));
    assert_eq!((other.it().files().unwrap().state(0), other.level()[0]), (State::Reading, 0.0));
    slow.go(0.5);
    assert_eq!((state(&other, 0), other.level()[0]), (State::Ready, 0.5));
    // the same project again, as some hosts do for undo: nothing is interrupted
    assert!(other.it().load(&saved));
    assert_eq!(other.level()[0], 0.5);
    slow.go(0.5);
    state(&other, 0);
}

/// Saved while it is read, a project has no print of the file. So it has to be saved again, whether something plays or only the window is open
#[cfg(unix)]
#[test]
fn files_saved_too_early() {
    use crate::runtime::instance::ASK_DIRTY;
    for plays in [true, false] {
        let (folder, mut rig) = (Folder::new(), stand());
        let slow = Slow::new(&folder);
        rig.it().choose(0, Some(&slow.0));
        let early = rig.it().save();
        assert!(rig.it().takes(ASK_DIRTY));
        let look = |rig: &mut Stand| {
            if plays {
                rig.level();
            } else {
                rig.it().tend_files();
            }
            rig.it().takes(ASK_DIRTY)
        };
        assert!(!look(&mut rig), "nothing new yet");
        slow.go(0.5);
        state(&rig, 0);
        assert!(look(&mut rig) && !look(&mut rig), "told once");
        assert_ne!(rig.it().save(), early);
    }
}

/// On Linux a name can be any bytes
#[cfg(target_os = "linux")]
#[test]
fn files_with_a_name_that_is_not_text() {
    use std::os::unix::ffi::OsStrExt;
    let (folder, mut rig) = (Folder::new(), stand());
    let path = folder.0.join(std::ffi::OsStr::from_bytes(b"caf\xe9.wav"));
    fs::rename(folder.put("a.wav", 0.25), &path).unwrap();
    assert_eq!((choose(&rig, 0, &path), rig.level()[0]), (State::Ready, 0.25));
    let mut other = stand();
    assert!(other.it().load(&rig.it().save()));
    assert_eq!((state(&other, 0), other.level()[0]), (State::Ready, 0.25));
    assert_eq!(other.it().files().unwrap().places()[0].as_ref().unwrap().name(), "caf\u{fffd}.wav");
}

/// Remembered sound knows nothing of a file: after another one is chosen, the old one would still be heard
#[test]
fn files_are_not_replayed() {
    static WITHOUT: PluginInfo = PluginInfo { files: &[], replay: true, ..INFO };
    static WITH: PluginInfo = PluginInfo { replay: true, ..INFO };
    for (info, remembers) in [(&WITHOUT, true), (&WITH, false)] {
        let mut engine = Engine::new(info, make::<Reader>());
        engine.plan(Plan { usage: Use::Always, pace: 24, direct: true, ..Plan::default() });
        engine.prepare(48000.0, 2, false, &[0.0]).unwrap();
        assert_eq!(engine.replay().is_some(), remembers);
    }
}

// ---- The part in the window -----------------------------------------------------

/// Two files below each other, as wide as they can be and as narrow
fn desk() -> Desk {
    let own = |make| What::Own(OwnInfo { name: "volund.file", make, params: &[], readout: None });
    Desk::new(placed(&INFO, vec![put(own(|_| file::file(0, file::WIDTHS.0)), 0.0, 0.0), put(own(|_| file::file(1, file::WIDTHS.1)), 0.0, 180.0)]))
}
const STATES: [State; 7] = [State::Empty, State::Reading, State::Ready, State::Missing, State::Changed, State::Broken("not a WAV file"), State::Broken("more than 2 channels")];
/// Tells both how it is with their file
fn show(desk: &mut Desk, state: &State, name: &str, no_window: bool) {
    let wave = wave::read(&wav(3, 32, 2, 44100, &(0..200).flat_map(|i| ((i as f32) * 0.01 - 1.0).to_le_bytes()).collect::<Vec<_>>())).unwrap();
    for i in 0..2 {
        let name = if *state == State::Empty { String::new() } else { name.into() };
        desk.screen.file(i, &Shown { state: state.clone(), name, wave: (*state == State::Ready).then_some(&wave), no_window });
    }
    desk.rest();
}

/// Nothing is cut off, and nothing lies over anything else, whatever the state. A name that is too long ends in …
#[test]
fn files_every_state_can_be_read() {
    let long = "A very long name of a recording from a field trip, take twenty-three, the one with the birds.wav";
    for state in STATES {
        for (name, no_window) in [("a.wav", false), ("a.wav", true), (long, false), (long, true)] {
            let mut desk = desk();
            show(&mut desk, &state, name, no_window);
            let words = desk.screen.words();
            let what = format!("{state:?} {name} {no_window}");
            for (_, said) in &words {
                assert!(!said.cut || name == long, "{what}: {} does not fit", said.text);
                assert_eq!(said.lost, 0, "{what}: {}", said.text);
            }
            for (i, (_, a)) in words.iter().enumerate() {
                for (_, b) in &words[i + 1..] {
                    let apart = a.area.x1 <= b.area.x0 || b.area.x1 <= a.area.x0 || a.area.y1 <= b.area.y0 || b.area.y1 <= a.area.y0;
                    assert!(apart, "{what}: {} lies over {}", a.text, b.text);
                }
            }
            if state != State::Empty && name != long {
                assert_eq!(words.iter().filter(|(_, said)| said.text == name).count(), 2, "{what}: the name is missing");
            }
        }
    }
}

/// What is asked for by pressing each word, and with the keys
#[test]
fn files_ask_for_what_was_pressed() {
    for state in STATES {
        let mut desk = desk();
        show(&mut desk, &state, "a.wav", false);
        let empty = desk.picture();
        for (text, wish) in [("Choose a file", Wish::Choose), ("Choose", Wish::Choose), ("Find the file", Wish::Choose), ("Find the other", Wish::Choose), ("Choose another", Wish::Choose), ("Use it anyway", Wish::Accept)] {
            let words = desk.screen.words();
            let Some((_, said)) = words.iter().find(|(_, said)| said.text == text) else { continue };
            let (x, y) = ((said.area.x0 + said.area.x1) * 0.5, (said.area.y0 + said.area.y1) * 0.5);
            desk.touch(Phase::Over, x, y);
            assert!(desk.picture() != empty, "{text}: nothing shows that it can be pressed");
            desk.touch(Phase::Down, x, y);
            assert_eq!(desk.screen.wants().len(), 0, "{text}: too early");
            desk.touch(Phase::Up, x, y);
            assert_eq!(desk.screen.wants(), [Want::File(0, wish)], "{text}");
            // let go somewhere else
            desk.touch(Phase::Down, x, y);
            desk.touch(Phase::Up, x, y + 60.0);
            assert_eq!(desk.screen.wants(), [], "{text}: it was called off");
            desk.touch(Phase::Leave, 0.0, 0.0);
        }
        assert_eq!(desk.acts, [], "no knob moved");

        // with the keys: the second one
        let who = desk.screen.aloud().items.iter().filter(|item| item.name == "Other").map(|item| item.who).next().unwrap();
        desk.screen.grant(who, aloud::Wish::Focus, &mut Vec::new());
        let mut press = |key| {
            desk.key(key, false);
            desk.screen.wants()
        };
        assert_eq!(press(Key::Enter), [Want::File(1, Wish::Choose)]);
        assert_eq!(press(Key::Delete), if state == State::Empty { vec![] } else { vec![Want::File(1, Wish::Clear)] });
        assert_eq!(press(Key::Char('u')), if state == State::Changed { vec![Want::File(1, Wish::Accept)] } else { vec![] });
    }
}

/// A screen reader hears which file it is and what is wrong with it
#[test]
fn files_are_read_aloud() {
    let mut desk = desk();
    for (state, want) in STATES.iter().zip(["no file", "a.wav, reading", "a.wav", "a.wav, not found", "a.wav, has changed", "a.wav, not a WAV file", "a.wav, more than 2 channels"]) {
        show(&mut desk, state, "a.wav", false);
        let told = desk.screen.aloud();
        let item = told.items.iter().find(|item| item.name == "Sample").unwrap();
        assert_eq!((item.value.as_str(), item.keys), (want, true));
    }
}

/// With several files, a drop goes to the one under it. With one, it may miss
#[test]
fn files_a_drop_finds_its_place() {
    let two = desk();
    assert_eq!([at(50.0, 50.0), at(50.0, 250.0), at(50.0, 174.0), at(700.0, 250.0)].map(|p| two.screen.file_at(p)), [Some(0), Some(1), None, None]);
    let only = Desk::new(placed(&INFO, vec![put(What::Own(OwnInfo { name: "volund.file", make: |_| file::file(1, 728.0), params: &[], readout: None }), 0.0, 0.0)]));
    assert_eq!(only.screen.file_at(at(5.0, 9000.0)), Some(1));
}

/// The line is where the sound is, and goes when it ends
#[test]
fn files_the_line_follows_the_sound() {
    let readouts = &[ReadoutInfo { id: "play", name: "Playing", unit: "", reading: Reading::Value { slot: 0, min: 0.0, max: 1.0 }, look: &gauge::TRACE }];
    let info = super::place::leak(PluginInfo { readouts, ..INFO });
    let mut desk = Desk::new(placed(info, vec![put(What::Own(OwnInfo { name: "volund.file", make: |_| file::file(0, 728.0), params: &[], readout: Some(0) }), 0.0, 0.0)]));
    let wave = wave::read(&wav(3, 32, 1, 44100, &[0.5_f32; 8].map(f32::to_le_bytes).concat())).unwrap();
    desk.screen.file(0, &Shown { state: State::Ready, name: "a.wav".into(), wave: Some(&wave), no_window: false });
    let mut picture = |x: f32| {
        desk.screen.hear(&News { shown: vec![vec![x]], rate: 48000.0, ..News::default() });
        desk.rest();
        desk.picture()
    };
    let still = picture(-1.0);
    let early = picture(0.25);
    assert!(early != still && early != picture(0.75));
    assert!(picture(-1.0) == still && picture(1.5) == still);
}
