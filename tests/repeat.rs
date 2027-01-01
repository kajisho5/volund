//! volund repeat (docs/spec.md 16.3): a kept sound, played again elsewhere

use crate::scene::Scene;
use crate::temper::sample;
use crate::value::Value;
use crate::{only, summary, text, wav};
use std::fs;

const RATE: u32 = 44100;
/// The knobs by their numbers in volund.lock: drive moves in steps and the shape changes in the middle. The sample has an echo and looks ahead
const EVENTS: &str = "tempo = 97.5\nfrom = 12345\nmeter = [3, 4]\nblocks = [64, 500, 1]\nmoves = [[3000, 4, 0.9], [7000, 4, 0.2], [7000, 6, 1]]\n";

/// A folder without a project, as on the computer of someone who only got the plug-in, and a kept sound in `kept`
fn kept(name: &str, more: &[&str]) -> (Scene, String, Value) {
    let plugin = sample(name).path("build/Temper Test.clap").to_str().unwrap().to_string();
    let scene = Scene::new();
    let sound = |step: f32| (0..12000).map(|i| (i as f32 * step).sin() * 0.3 * (1.0 - i as f32 / 12000.0)).collect::<Vec<f32>>();
    scene.put("声 1.wav", wav::bytes(RATE, &[sound(0.05), sound(0.07)], 24));
    scene.put("key.wav", wav::bytes(RATE, &[sound(0.01)], 16));
    scene.put("events.toml", EVENTS);
    let said = scene.json(&[&["repeat", "kept", "--record", "--input", "声 1.wav", "--events", "events.toml", "--plugin", &plugin], more].concat(), 0);
    (scene, plugin, said)
}

#[test]
fn a_sound_with_moves_and_an_echo() {
    let (scene, plugin, said) = kept("good", &["--side", "key.wav"]);
    assert_eq!((text(&said, "result"), text(&said, "reloaded"), text(&said, "id"), said.at("silent").flag()), ("recorded", "same", "com.example.temper", Some(false)));
    let all = ["input.wav", "output.wav", "repeat.toml", "side.wav"];
    assert_eq!(scene.files("kept").into_iter().collect::<Vec<_>>(), all);
    let before = all.map(|file| fs::read(scene.path(&format!("kept/{file}"))).unwrap());

    // in another process, and in the other format too
    for plugin in [plugin.clone(), plugin.replace(".clap", ".vst3")] {
        let said = scene.json(&["repeat", "kept", "--plugin", &plugin], 0);
        assert_eq!((text(&said, "result"), text(&said, "reloaded"), said.at("difference").at("first_bit")), ("same", "same", &Value::Null), "{}", said.pretty());
        assert_eq!(said.at("files"), &crate::value::table([]), "nothing is written unless it is asked for");
    }
    assert!(all.map(|file| fs::read(scene.path(&format!("kept/{file}"))).unwrap()) == before);

    // the echo goes on after the input, and the moves are heard: without them, it differs from the first one on
    let samples = (before[1].len() - 44) / 8;
    assert!(samples > 12000 + (0.7 * f64::from(RATE)) as usize, "{samples}");
    let whole = scene.text("kept/repeat.toml");
    scene.put("kept/repeat.toml", whole.replace("[3000, 4, 0.9]", "[3100, 4, 0.9]"));
    let said = scene.json(&["repeat", "kept", "--plugin", &plugin, "--out", "now"], 1);
    assert_eq!((text(&said, "result"), text(only(&said), "code")), ("different", "repeat"));
    let first = said.at("difference").at("first_bit").at("at_sample").whole().unwrap();
    assert!((2990..=3110).contains(&first), "{first}");
    assert!(scene.path("now/kept.wav").exists());
    // a part at the start can be left out of it
    scene.put("kept/repeat.toml", whole.replace("[3000, 4, 0.9]", "[3100, 4, 0.9]").replace("lead = 0", &format!("lead = {}", samples - 1)));
    assert_eq!(text(&scene.json(&["repeat", "kept", "--plugin", &plugin], 0), "result"), "same");
    // without a sound to compare with, nobody says that it is the same
    scene.put("kept/repeat.toml", whole.lines().filter(|line| !line.starts_with("output")).map(|line| format!("{line}\n")).collect::<String>());
    assert_eq!(text(&scene.json(&["repeat", "kept", "--plugin", &plugin], 0), "result"), "not_compared");
}

/// The product keeps something of the sound before, so its state is not all that decides the sound
#[test]
fn a_state_that_does_not_bring_the_sound_back() {
    let plugin = sample("reset").path("build/Temper Test.clap").to_str().unwrap().to_string();
    let scene = Scene::new();
    scene.put("a.wav", wav::bytes(48000, &[vec![0.25; 4800]], 16));
    let said = scene.json(&["repeat", "kept", "--record", "--input", "a.wav", "--plugin", &plugin], 1);
    assert_eq!(text(&said, "reloaded"), "different");
    // the first time in a new process it is the same. That is told apart
    let said = scene.json(&["repeat", "kept", "--plugin", &plugin], 1);
    assert_eq!((text(&said, "result"), text(&said, "reloaded")), ("same", "different"));
}

#[test]
fn what_cannot_be_played() {
    let (scene, plugin, _) = kept("good", &[]);
    let whole = scene.text("kept/repeat.toml");
    let tries = |old: &str, new: &str, code: i32| {
        assert!(whole.contains(old), "{old}");
        scene.put("kept/repeat.toml", whole.replacen(old, new, 1));
        let said = scene.json(&["repeat", "kept", "--plugin", &plugin], code);
        let problem = only(&said);
        format!("{} / {}", text(problem, "title"), [text(problem, "why"), text(problem, "found")].concat())
    };
    // the folder can come from anyone, and it must not reach out of itself
    for name in ["../events.toml", "/etc/passwd", "C:\\\\a.wav", "a\\\\b.wav", ""] {
        assert!(tries("input = \"input.wav\"", &format!("input = \"{name}\""), 2).contains("the name of a file in this folder"), "{name}");
    }
    assert!(tries("id = \"com.example.temper\"", "id = \"com.example.other\"", 1).starts_with("This is another product"));
    assert!(tries("format = 1", "format = 2", 2).contains("newer VOLUND"));
    assert!(tries("tempo = 97.5", "speed = 97.5", 2).contains("unknown key: speed"));
    assert!(tries("[3000, 4, 0.9]", "[3000, 99, 0.9]", 1).starts_with("A knob that moves is not in the product"));
    assert!(tries("[3000, 4, 0.9]", "[8000, 4, 0.9]", 2).contains("not in the order of time"));
    assert!(tries("[3000, 4, 0.9]", "[3000, 4]", 2).contains("a move that cannot be read"));
    assert!(tries("notes = []", "notes = [[0, 60, 1]]", 1).starts_with("This product takes no notes"));
    assert!(tries("rate = 44100", "rate = 48000", 1).contains("input.wav has 44100 Hz"));
    assert!(tries("state = \"Vk9", "state = \"AAA", 1).starts_with("This is another product"));
    assert!(tries("input = \"input.wav\"\n", "", 1).starts_with("Whether there is a sound to go in"));

    // nothing is written over
    scene.put("kept/repeat.toml", whole.clone());
    let said = scene.json(&["repeat", "kept", "--record", "--input", "声 1.wav", "--plugin", &plugin], 2);
    assert_eq!(text(only(&said), "title"), "there is something in kept already");
    let once = ["repeat", "kept", "--plugin", &plugin, "--out", "now"];
    scene.json(&once, 0);
    assert_eq!(text(only(&scene.json(&once, 2)), "title"), "now/kept.wav is there already");
    // options of the other use
    assert!(text(only(&scene.json(&["repeat", "kept", "--plugin", &plugin, "--input", "声 1.wav"], 2)), "title").contains("goes with --record"));
}

/// Silence would be the same whatever the product does, and what comes before `lead` is not compared
#[test]
fn silence_is_told() {
    let plugin = sample("bare").path("build/Temper Test.clap").to_str().unwrap().to_string();
    let scene = Scene::new();
    scene.put("a.wav", wav::bytes(48000, &[vec![0.0; 4800]], 16));
    let said = scene.json(&["repeat", "kept", "--record", "--input", "a.wav", "--plugin", &plugin], 0);
    assert_eq!(said.at("silent").flag(), Some(true));
    assert!(summary(&said).contains("only silence"), "{}", summary(&said));
    let said = scene.json(&["repeat", "kept", "--plugin", &plugin], 0);
    assert_eq!((text(&said, "result"), said.at("difference").at("same").flag()), ("not_compared", Some(true)));
    let plugin = sample("full_scale").path("build/Temper Test.clap").to_str().unwrap().to_string();
    let mut sound = vec![0.25; 2400];
    sound.resize(9600, 0.0);
    scene.put("b.wav", wav::bytes(48000, &[sound], 16));
    scene.put("lead.toml", "lead = 2400\ntail = 0\n");
    let said = scene.json(&["repeat", "late", "--record", "--input", "b.wav", "--events", "lead.toml", "--plugin", &plugin], 0);
    assert_eq!(said.at("silent").flag(), Some(true));
}
