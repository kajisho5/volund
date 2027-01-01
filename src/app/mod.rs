//! A program that runs one product without a DAW (docs/spec.md, chapter 25).
//! The main thread has the window and everything that may take a while, and the sound and MIDI each have a thread of their own

pub(crate) mod choice;
pub(crate) mod columns;
pub(crate) mod line;
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
pub(crate) mod system;
#[cfg_attr(target_os = "linux", path = "x11.rs")]
#[cfg_attr(target_os = "macos", path = "cocoa.rs")]
#[cfg_attr(windows, path = "win32.rs")]
mod frame;
pub(crate) mod player;

use crate::formats::Member;
use crate::runtime::instance::{ASK_DIRTY, ASK_REPORT, ASK_RESTART};
use crate::runtime::keys::Message;
use crate::runtime::sounds;
use crate::view::foot::{Column, Foot, Want};
use crate::view::screen::Act;
use crate::window::Window;
use choice::{Choice, Midi, Task};
use columns::Gone;
use player::Player;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A sound device
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Device {
    /// What the OS calls it. It stays the same the next time
    pub id: String,
    /// For people
    pub name: String,
    /// Sound can come in
    pub ins: bool,
    /// Sound can go out
    pub outs: bool,
}

/// What was chosen. None is what the OS uses by default, and for the input: nothing
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Wanted {
    pub output: Option<String>,
    pub input: Option<String>,
    pub rate: Option<u32>,
    pub frames: Option<u32>,
}

/// How it runs now
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Facts {
    pub output: String,
    pub input: Option<String>,
    pub rate: u32,
    /// How many samples are computed in one go
    pub frames: usize,
    /// How many samples wait in the output device
    pub late: usize,
}

const SETTINGS: &str = "settings";
const STATE: &str = "state";
/// How long after a change it is written down, and how soon something that failed is tried again
const SOON: Duration = Duration::from_secs(2);

/// Everything of the running program that belongs to the main thread
struct Program {
    player: Arc<Player>,
    folder: Option<PathBuf>,
    choice: Choice,
    sound: Option<(system::Sounding, Facts)>,
    gone: Gone,
    midi: Option<system::Listening>,
    window: Option<Window>,
    offered: Vec<(String, Choice)>, // the rows of the list that was opened last
    kept: String,   // what is in the file of the settings
    saved: Vec<u8>, // what is in that of the state
    next: Instant,  // when to look at the slow things again
}

/// The whole program, from its start to its end
pub(crate) fn run(member: &Member) -> ExitCode {
    #[cfg(windows)]
    system::begin();
    let product = member.product;
    let info = product.info;
    let name = info.name.to_string_lossy();
    let folder = choice::settings().map(|place| place.join(sounds::own_folder(info)));
    let read = |file: &str| folder.as_ref().and_then(|folder| fs::read(folder.join(file)).ok());
    let old = read(SETTINGS).map_or_else(Choice::default, |text| Choice::read(&String::from_utf8_lossy(&text)));

    let mut choice = old.clone();
    let words = std::env::args_os().skip(1).map(|word| word.to_string_lossy().into_owned());
    let task = choice::arguments(words, &mut choice).and_then(|task| match task {
        Task::Run | Task::List => choose(&mut choice, &old, info.notes).map(|()| task),
        _ => Ok(task),
    });
    let text = match task {
        Err(why) => {
            tell(&format!("{name}: {why}"));
            return ExitCode::from(2);
        }
        Ok(Task::Help) => choice::help(&name, info.notes),
        Ok(Task::Version) => format!("{name} {}\n", info.version.to_string_lossy()),
        Ok(Task::List) => list(info.notes),
        Ok(Task::Run) => String::new(),
    };
    if !text.is_empty() {
        let _ = std::io::stdout().write_all(text.as_bytes());
        return ExitCode::SUCCESS;
    }

    let player = Arc::new(Player::new(product));
    let state = read(STATE).unwrap_or_default();
    if !state.is_empty() && !player.it().load(&state) {
        tell(&format!("{name}: what was saved the last time cannot be read, so it begins with the default"));
    }
    let kept = old.write();
    let mut program = Program { player, folder, choice, sound: None, gone: Gone::default(), midi: None, window: None, offered: Vec::new(), kept, saved: state, next: Instant::now() };
    program.open(true);
    program.listen(true);
    program.keep();
    if crate::glue::WINDOW {
        program.window = Some(Window::alone(program.player.it()));
        program.show();
        match frame::run(&mut program) {
            Ok(()) => return program.end(),
            Err(why) => tell(&format!("{name}: no window ({why})")),
        }
        program.window = None;
    }
    tell(&format!("{name}: running. Ctrl+C ends it"));
    loop {
        std::thread::sleep(Duration::from_millis(50));
        program.beat();
    }
}

/// Finds the devices that are meant by the names on the command line. Those of the last time stay as they are: if one is not plugged in now,
/// it is neither an error nor to be taken for another with a name like it. Program::open() deals with that
fn choose(choice: &mut Choice, old: &Choice, notes: bool) -> Result<(), String> {
    let Choice { sound: Wanted { output, input, .. }, output_name, input_name, midi } = choice;
    let ways = [(output, output_name, &old.sound.output, (|device| device.outs) as fn(&Device) -> bool), (input, input_name, &old.sound.input, |device| device.ins)];
    for (id, name, old, fits) in ways {
        if let Some(id) = id
            && Some(&*id) != old.as_ref()
        {
            let all = system::devices()?;
            Device { id: *id, name: *name, .. } = choice::find(&all, id, fits)?.clone();
        }
    }
    let is_new = *midi != old.midi;
    if let Midi::One(name) = midi
        && notes
        && is_new
    {
        let all: Vec<_> = system::keyboards()?.into_iter().map(|name| Device { id: name.clone(), name, ins: true, outs: false }).collect();
        *name = choice::find(&all, name, |_| true)?.id.clone();
    }
    Ok(())
}

fn list(notes: bool) -> String {
    let mut text = String::new();
    match system::devices() {
        Err(why) => text += &format!("Sound: {why}\n"),
        Ok(all) => {
            for (title, fits) in [("Output", (|device| device.outs) as fn(&Device) -> bool), ("Input", |device| device.ins)] {
                text += &format!("{title}:\n");
                all.iter().filter(|device| fits(device)).for_each(|device| text += &format!("  {}\n      {}\n", device.name, device.id));
                if !all.iter().any(fits) {
                    text += "  none\n";
                }
            }
        }
    }
    if notes {
        match system::keyboards() {
            Err(why) => text += &format!("{why}\n"),
            Ok(all) => {
                text += "MIDI:\n";
                all.iter().for_each(|name| text += &format!("  {name}\n"));
            }
        }
    }
    text
}

/// To whoever started it from a terminal. It does not matter if nobody did
fn tell(text: &str) {
    let _ = writeln!(std::io::stderr(), "{text}");
}

impl Program {
    /// Opens what was chosen, as far as it is plugged in. If that does not work, the usual device, and nothing comes in. `aloud` tells about it.
    /// Returns whether the chosen devices could be opened, without those that are not plugged in
    fn open(&mut self, aloud: bool) -> bool {
        self.sound = None; // the old one has to let go of the device first
        let say = |text: &str| if aloud { tell(text) };
        self.gone = self.missing();
        let (gone, choice) = (self.gone, &self.choice);
        let mut wanted = choice.sound.clone();
        for (_, id, name) in [(gone.output, &wanted.output, &choice.output_name), (gone.input, &wanted.input, &choice.input_name)].iter().filter(|one| one.0) {
            say(&format!("{} is not plugged in", if name.is_empty() { id.as_deref().unwrap_or_default() } else { name }));
        }
        if gone.output {
            // nothing comes in either: from the usual output, often a loudspeaker right beside the microphone, it could howl
            (wanted.output, wanted.input) = (None, None);
        } else if gone.input {
            wanted.input = None;
        }
        let mut is_right = true;
        let open = system::open(&wanted, &self.player).or_else(|why| {
            is_right = false;
            say(&format!("cannot open the sound device: {why}"));
            let usual = Wanted { output: None, input: None, ..wanted.clone() };
            if usual == wanted { Err(why) } else { system::open(&usual, &self.player) }
        });
        if let Ok((sounding, facts)) = open {
            let Facts { output, input, rate, frames, late } = &facts;
            let input = input.as_ref().map_or(String::new(), |input| format!(", input {input}"));
            say(&format!("output {output}{input}, {rate} Hz, {frames} samples at a time, {:.1} ms in the device", *late as f64 / f64::from(*rate) * 1000.0));
            self.sound = Some((sounding, facts));
        }
        self.show();
        is_right
    }
    fn listen(&mut self, aloud: bool) {
        if !self.player.it().info().notes || self.midi.is_some() || self.choice.midi == Midi::None {
            return;
        }
        let name = if let Midi::One(name) = &self.choice.midi { Some(name.as_str()) } else { None };
        match system::listen(name, &self.player) {
            Ok(listening) => self.midi = Some(listening),
            Err(why) if aloud => tell(&format!("cannot listen to MIDI: {why}")),
            Err(_) => {}
        }
    }

    /// What was chosen, and is not plugged in
    fn missing(&self) -> Gone {
        let Choice { sound: Wanted { output, input, .. }, midi, .. } = &self.choice;
        let all = if output.is_some() || input.is_some() { system::devices().ok() } else { None };
        let is_gone = |id: &Option<String>| id.as_ref().is_some_and(|id| all.as_ref().is_some_and(|all| all.iter().all(|device| device.id != *id)));
        let is_silent = |name: &String| self.player.it().info().notes && system::keyboards().is_ok_and(|all| !all.contains(name));
        Gone { output: is_gone(output), input: is_gone(input), midi: matches!(midi, Midi::One(name) if is_silent(name)) }
    }

    // ---- The row below the window ----

    /// Writes how it runs now into the columns
    fn show(&mut self) {
        let Some(foot) = self.window.as_mut().and_then(|window| window.screen().foot()) else { return };
        let facts = self.sound.as_ref().map(|(_, facts)| facts);
        for (column, entry) in columns::entries(&self.choice, facts, self.gone, &system::devices().unwrap_or_default()) {
            foot.show(column, entry);
        }
    }
    fn answer(&mut self, want: Want) {
        match want {
            Want::Rows(column) => {
                let keyboards = if column == Column::Midi { system::keyboards().unwrap_or_default() } else { Vec::new() };
                let (rows, now) = columns::rows(column, &self.choice, &system::devices().unwrap_or_default(), &keyboards);
                let names = rows.iter().map(|row| row.0.clone()).collect();
                self.offered = rows;
                if let Some(window) = &mut self.window {
                    window.screen().unfold_foot(column, names, now);
                }
            }
            Want::Take(column, row) => {
                if let Some((name, new)) = self.offered.get(row).cloned() {
                    self.take(column, name, new);
                }
            }
        }
    }
    /// Goes over to what was chosen in the window. If that does not work, it stays as it was
    fn take(&mut self, column: Column, name: String, new: Choice) {
        let old = std::mem::replace(&mut self.choice, new);
        if self.choice.midi != old.midi {
            self.midi = None;
            self.player.strike(Message::Cut { channel: None, key: None }); // nobody can let go of the keys that were held
            self.listen(true);
            self.gone = self.missing();
            self.show();
        }
        if self.choice.sound != old.sound {
            let is_open = self.open(true);
            let refused = match (&self.sound, self.choice.sound.rate) {
                _ if !is_open => Some("Does not open"),
                (Some((_, facts)), Some(rate)) if facts.rate != rate => Some("Not possible"),
                _ => None,
            };
            if let Some(why) = refused {
                self.choice = old;
                self.open(true);
                self.window.as_mut().and_then(|window| window.screen().foot()).into_iter().for_each(|foot| foot.refuse(column, name.clone(), why));
            }
        }
        self.keep();
    }

    /// One frame of the window, and all that has piled up since the last one
    fn beat(&mut self) {
        let it = self.player.it();
        for act in self.window.as_mut().map_or(Vec::new(), |window| window.tick(it)) {
            match act {
                Act::Grab(i) => it.hold(i, true),
                Act::Turn(i, x) => it.turn(i, x),
                Act::Free(i) => it.hold(i, false),
                Act::Press(i) => it.press(i),
                Act::Play(key, force) => it.finger(key, force),
                Act::Fill => it.fill(),
            }
        }
        if it.takes(ASK_RESTART)
            && let Some((_, facts)) = &self.sound
        {
            it.restart_asked();
            self.player.start(facts.rate.into());
        }
        if it.takes(ASK_REPORT) {
            while let Some(text) = it.report() {
                tell(&text);
            }
        }
        it.takes(ASK_DIRTY); // everything is compared before it is saved anyway
        let wants = self.window.as_mut().and_then(|window| window.screen().foot()).map_or(Vec::new(), Foot::wants);
        wants.into_iter().for_each(|want| self.answer(want));
        if Instant::now() >= self.next {
            self.next = Instant::now() + SOON;
            self.look_after();
        }
    }
    /// The slow things
    fn look_after(&mut self) {
        let gone = if self.gone == Gone::default() && !matches!(self.choice.midi, Midi::One(_)) { self.gone } else { self.missing() };
        match &self.sound {
            // the device was pulled out. Goes on with another one
            Some((sounding, _)) if sounding.is_gone() => _ = self.open(true),
            // and comes back once it is there again. One that is there and cannot be opened is not tried again and again, because each time the sound would stop
            Some(_) if gone.less_than(self.gone) => _ = self.open(true),
            Some((_, facts)) if !self.player.it().is_active() => _ = self.player.start(facts.rate.into()),
            Some(_) => {}
            None => _ = self.open(false),
        }
        self.listen(false);
        if gone != self.gone {
            self.gone = gone;
            self.show();
        }
        self.save();
    }

    /// Writes the settings down if they have changed
    fn keep(&mut self) {
        let now = self.choice.write();
        if now != self.kept {
            self.write(SETTINGS, now.as_bytes());
            self.kept = now;
        }
    }

    fn save(&mut self) {
        let now = self.player.it().save();
        if now != self.saved {
            self.write(STATE, &now);
            self.saved = now;
        }
    }
    fn write(&self, file: &str, data: &[u8]) {
        let Some(folder) = &self.folder else { return };
        if let Err(why) = sounds::write(folder, file, data) {
            tell(&format!("cannot write {}: {why}", folder.join(file).display()));
        }
    }
    fn end(&mut self) -> ExitCode {
        if let (Some(window), it) = (&mut self.window, self.player.it()) {
            window.lost().into_iter().for_each(|act| if let Act::Free(i) = act { it.hold(i, false) });
            window.detach();
        }
        (self.sound, self.midi) = (None, None);
        self.player.stop(); // what the product kept last is taken in here
        self.save();
        ExitCode::SUCCESS
    }
}
