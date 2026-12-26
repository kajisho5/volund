//! What stands in the row below the window, and what its lists offer (docs/spec.md, chapter 25)

use super::choice::{Choice, Midi};
use super::{Device, Facts};
use crate::view::foot::{Column, Entry};

/// The rates that are offered. Any other can be chosen on the command line
const RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

/// What was chosen and is not plugged in
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Gone {
    pub output: bool,
    pub input: bool,
    pub midi: bool,
}
impl Gone {
    /// Is there something again that was missing before?
    pub(crate) fn less_than(self, before: Gone) -> bool {
        before.output && !self.output || before.input && !self.input
    }
}

fn thousands(rate: u32) -> String {
    (f64::from(rate) / 1000.0).to_string()
}

/// What stands in the columns. `facts` is how it runs now, None if there is no sound at all
pub(crate) fn entries(choice: &Choice, facts: Option<&Facts>, gone: Gone, devices: &[Device]) -> [(Column, Entry); 5] {
    let plain = |text: String| Entry { text, ..Entry::default() };
    let missing = |name: &str| Entry { text: name.into(), gone: true, ..Entry::default() };
    let name = |id: &String| devices.iter().find(|device| device.id == *id).map_or(id, |device| &device.name).clone();
    let none = || "None".to_string();
    let output = match facts {
        _ if gone.output => missing(&choice.output_name),
        Some(facts) => plain(name(&facts.output)),
        None => missing("No device"),
    };
    let input = match facts.and_then(|facts| facts.input.as_ref()) {
        _ if gone.input => missing(&choice.input_name),
        input => plain(input.map_or_else(none, name)),
    };
    let midi = match &choice.midi {
        Midi::All => plain("All".into()),
        Midi::None => plain(none()),
        Midi::One(name) if gone.midi => missing(name),
        Midi::One(name) => plain(name.clone()),
    };
    let number = |text: Option<String>, unit| Entry { unit: if text.is_some() { unit } else { "" }, ..plain(text.unwrap_or("-".into())) };
    let late = facts.map(|facts| facts.late as f64 / f64::from(facts.rate) * 1000.0);
    [
        (Column::Output, output),
        (Column::Input, input),
        (Column::Midi, midi),
        (Column::Rate, number(facts.map(|facts| thousands(facts.rate)), "kHz")),
        (Column::Delay, number(late.map(|late| if late < 100.0 { format!("{late:.1}") } else { format!("{late:.0}") }), "ms")),
    ]
}

/// The rows of a list: what a person reads, and everything that is chosen once this row is taken. And which of them it is now
pub(crate) fn rows(column: Column, choice: &Choice, devices: &[Device], keyboards: &[String]) -> (Vec<(String, Choice)>, usize) {
    let with = |change: &dyn Fn(&mut Choice)| {
        let mut new = choice.clone();
        change(&mut new);
        new
    };
    let mut rows = Vec::new();
    let mut add = |name: &str, change: &dyn Fn(&mut Choice)| rows.push((name.to_string(), with(change)));
    match column {
        Column::Output => {
            add("Default", &|new| new.sound.output = None);
            // the usual one of ALSA is a device of its own there, and is what the first row means
            for device in devices.iter().filter(|device| device.outs && device.id != "default") {
                add(&device.name, &|new| (new.sound.output, new.output_name) = (Some(device.id.clone()), device.name.clone()));
            }
        }
        Column::Input => {
            add("None", &|new| new.sound.input = None);
            for device in devices.iter().filter(|device| device.ins) {
                add(&device.name, &|new| (new.sound.input, new.input_name) = (Some(device.id.clone()), device.name.clone()));
            }
        }
        Column::Midi => {
            add("All", &|new| new.midi = Midi::All);
            add("None", &|new| new.midi = Midi::None);
            keyboards.iter().for_each(|name| add(name, &|new| new.midi = Midi::One(name.clone())));
        }
        Column::Rate => {
            add("Default", &|new| new.sound.rate = None);
            let mut rates: Vec<u32> = RATES.into_iter().chain(choice.sound.rate).collect();
            rates.sort_unstable();
            rates.dedup();
            rates.iter().for_each(|&rate| add(&format!("{} kHz", thousands(rate)), &|new| new.sound.rate = Some(rate)));
        }
        Column::Delay => {}
    }
    if let Some(now) = rows.iter().position(|(_, new)| new.sound == choice.sound && new.midi == choice.midi) {
        return (rows, now);
    }
    // The chosen one is not plugged in. It is still the chosen one, and can be left as it is
    let name = match (column, &choice.midi) {
        (Column::Midi, Midi::One(name)) => name,
        (Column::Input, _) => &choice.input_name,
        _ => &choice.output_name,
    };
    rows.push((format!("{name} (not plugged in)"), choice.clone()));
    let last = rows.len() - 1;
    (rows, last)
}
