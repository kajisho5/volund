//! What the user chose: on the command line this time, or some time before (docs/spec.md, chapter 25)

use super::{Device, Wanted};
use std::path::PathBuf;

/// Which MIDI devices are listened to
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Midi {
    /// Those that are plugged in later too
    #[default]
    All,
    None,
    One(String),
}

/// What is remembered for the next time
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Choice {
    pub sound: Wanted,
    /// What people call the two devices, for when they are not plugged in and the OS does not know them
    pub output_name: String,
    pub input_name: String,
    pub midi: Midi,
}

/// What the program was started for
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Task {
    Run,
    List,
    Help,
    Version,
}

const HEAD: &str = "VOLUND-APP 1";
/// Many devices cannot do more, and with fewer than 16 samples nearly all the time goes into switching between programs
const RATES: std::ops::RangeInclusive<u32> = 8000..=768_000;
const FRAMES: std::ops::RangeInclusive<u32> = 16..=8192;

/// The words of the command line, taken into what was remembered. Names are looked up later, when the devices are known
pub(crate) fn arguments(words: impl IntoIterator<Item = String>, choice: &mut Choice) -> Result<Task, String> {
    let mut words = words.into_iter();
    let mut task = Task::Run;
    while let Some(word) = words.next() {
        let (name, joined) = word.split_once('=').map_or((word.as_str(), None), |(name, value)| (name, Some(value.to_string())));
        let mut value = || joined.clone().or_else(|| words.next()).ok_or_else(|| format!("{name} needs a value"));
        let number = |text: String, range: &std::ops::RangeInclusive<u32>| {
            if text == "auto" {
                return Ok(None);
            }
            let known = text.parse().ok().filter(|x| range.contains(x));
            known.map(Some).ok_or_else(|| format!("{name} takes a number from {} to {}, or auto", range.start(), range.end()))
        };
        match name {
            "--output" => choice.sound.output = Some(value()?).filter(|name| name != "auto"),
            "--input" => choice.sound.input = Some(value()?).filter(|name| name != "none"),
            "--rate" => choice.sound.rate = number(value()?, &RATES)?,
            "--frames" => choice.sound.frames = number(value()?, &FRAMES)?,
            "--midi" => {
                choice.midi = match value()? {
                    all if all == "all" => Midi::All,
                    none if none == "none" => Midi::None,
                    name => Midi::One(name),
                }
            }
            "--list" => task = Task::List,
            "--help" | "-h" => return Ok(Task::Help),
            "--version" | "-V" => return Ok(Task::Version),
            _ => return Err(format!("{word} is not an option")),
        }
    }
    Ok(task)
}

pub(crate) fn help(name: &str, notes: bool) -> String {
    let midi = if notes { "  --midi NAME     all (from the start), none, or one device\n" } else { "" };
    format!(
        "{name}\n\nWhat is chosen here stays chosen the next time.\n\n\
         \x20 --output NAME   where the sound goes: auto, or a device of --list\n\
         \x20 --input NAME    where the sound comes from: none, or a device of --list\n{midi}\
         \x20 --rate HZ       samples per second: auto, or a number such as 48000\n\
         \x20 --frames COUNT  samples computed in one go: auto, or a number such as 128. Fewer are heard sooner, and need a faster computer\n\
         \x20 --list          shows the devices\n\
         \x20 --version       shows the version\n"
    )
}

/// The device that is meant: by its id, by its name, or by a part of its name that no other has
pub(crate) fn find<'a>(devices: &'a [Device], wanted: &str, fits: fn(&Device) -> bool) -> Result<&'a Device, String> {
    let all = || devices.iter().filter(|device| fits(device));
    let small = wanted.to_lowercase();
    if let Some(device) = all().find(|device| device.id == wanted).or_else(|| all().find(|device| device.name == wanted)) {
        return Ok(device);
    }
    let mut some = all().filter(|device| device.name.to_lowercase().contains(&small));
    match (some.next(), some.next()) {
        (Some(one), None) => Ok(one),
        (None, _) => Err(format!("there is no device called {wanted}. --list shows those there are")),
        (Some(one), Some(two)) => Err(format!("{wanted} could be {} or {}", one.name, two.name)),
    }
}

// ---- The file ----

impl Choice {
    pub(crate) fn write(&self) -> String {
        let id = |id: &Option<String>| id.clone().unwrap_or_default();
        // A name belongs to a chosen device, and takes one line
        let name = |name: &String, id: &Option<String>| if id.is_some() { name.replace(char::is_control, " ") } else { String::new() };
        let number = |number: Option<u32>| number.map_or(String::new(), |x| x.to_string());
        let midi = match &self.midi {
            Midi::All => "*",
            Midi::None => "",
            Midi::One(name) => name,
        };
        let Wanted { output, input, rate, frames } = &self.sound;
        format!(
            "{HEAD}\noutput={}\noutput.name={}\ninput={}\ninput.name={}\nmidi={midi}\nrate={}\nframes={}\n",
            id(output), name(&self.output_name, output), id(input), name(&self.input_name, input), number(*rate), number(*frames)
        )
    }
    /// What cannot be read is as if it had never been chosen
    pub(crate) fn read(text: &str) -> Self {
        let mut it = Choice::default();
        let mut lines = text.lines();
        if lines.next() != Some(HEAD) {
            return it;
        }
        for (name, value) in lines.filter_map(|line| line.split_once('=')) {
            let some = (!value.is_empty()).then(|| value.to_string());
            let number = |range: &std::ops::RangeInclusive<u32>| value.parse().ok().filter(|x| range.contains(x));
            match name {
                "output" => it.sound.output = some,
                "output.name" => it.output_name = value.into(),
                "input" => it.sound.input = some,
                "input.name" => it.input_name = value.into(),
                "rate" => it.sound.rate = number(&RATES),
                "frames" => it.sound.frames = number(&FRAMES),
                "midi" => {
                    it.midi = match some {
                        None => Midi::None,
                        Some(all) if all == "*" => Midi::All,
                        Some(name) => Midi::One(name),
                    }
                }
                _ => {}
            }
        }
        for (id, name) in [(&it.sound.output, &mut it.output_name), (&it.sound.input, &mut it.input_name)] {
            if let (Some(id), true) = (id, name.is_empty()) {
                name.clone_from(id);
            }
        }
        it
    }
}

/// The folder where programs keep their settings
pub(crate) fn settings() -> Option<PathBuf> {
    let from = |name: &str, rest: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute()).map(|path| path.join(rest));
    if cfg!(windows) {
        from("APPDATA", "")
    } else if cfg!(target_os = "macos") {
        from("HOME", "Library/Application Support")
    } else {
        from("XDG_CONFIG_HOME", "").or_else(|| from("HOME", ".config"))
    }
}
