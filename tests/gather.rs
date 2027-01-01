//! volund gather (docs/spec.md 16.4): nothing that failed, was skipped, is missing or cannot be told apart counts as the same

use crate::scene::Scene;
use crate::value::Value;
use crate::{summary, text};

const PLACES: [(&str, &str); 6] = [("linux", "x86_64"), ("linux", "aarch64"), ("windows", "x86_64"), ("windows", "aarch64"), ("macos", "x86_64"), ("macos", "aarch64")];

/// What temper writes for two products in one plug-in
fn report(system: &str, cpu: &str) -> String {
    let results = ["blade", "echo"].iter().flat_map(|product| ["clap", "vst3"].map(|format| {
        let row = |code: &str, rate: u32, more: &str| format!("{{\"code\": \"{code}\", \"format\": \"{format}\", \"product\": \"{product}\", \"rate\": {rate}, \"state\": \"passed\"{more}}}");
        [row("S01", 48000, ""), row("S01", 96000, ""), row("S14", 48000, &format!(", \"same\": \"bits\", \"measured\": \"{product} {format}\""))].join(",\n")
    }));
    let results = results.collect::<Vec<_>>().join(",\n");
    let product = |name: &str| format!("{{\"id\": \"com.example.{name}\", \"version\": \"1.0.0\", \"folder\": \"{name}\", \"engine\": \"e-{name}\", \"songs\": \"s-{name}\"}}");
    format!("{{\"command\": \"temper\", \"problems\": [], \"system\": \"{system}\", \"cpu\": \"{cpu}\", \"formats\": [\"clap\", \"vst3\"], \"products\": [{}, {}],\n\"results\": [{results}]}}", product("blade"), product("echo"))
}
/// The reports of six systems, each in its own folder as a CI hands them out
fn six() -> Scene {
    let scene = Scene::new();
    for (system, cpu) in PLACES {
        scene.put(&format!("all/{system}-{cpu}/report.json"), report(system, cpu));
    }
    scene
}
fn results(data: &Value) -> Vec<&str> {
    data.at("products").list().iter().map(|one| text(one, "result")).collect()
}
fn kinds(data: &Value, product: usize) -> Vec<&str> {
    data.at("products").list()[product].at("reasons").list().iter().map(|one| text(one, "kind")).collect()
}

#[test]
fn six_systems_that_agree() {
    let data = six().json(&["gather", "all"], 0);
    assert_eq!(results(&data), ["bit_identical"; 2], "{}", data.pretty());
    assert_eq!(summary(&data), "2 products on 6 systems: 2 bit-identical, 0 within the limit, 0 failed, 0 undecided");
    let rows = data.at("products").list()[0].at("runs").list();
    assert_eq!(rows.len(), 6 * 2 * 2, "system, format and sample rate");
    assert_eq!((text(&rows[0], "system"), text(&rows[0], "format"), rows[0].at("rate").whole(), rows[0].at("passed").whole(), text(&rows[0], "songs")), ("linux-aarch64", "clap", Some(48000), Some(2), "bit_identical"));
}

/// One thing is wrong on one of six systems, and only for the blade. The echo stays as it is, unless nobody can know
#[test]
fn one_difference_in_one_place() {
    const S14: &str = "\"state\": \"passed\", \"same\": \"bits\", \"measured\": \"blade vst3\"";
    let to = |old: &str, new: &str| report("macos", "aarch64").replacen(old, new, 1);
    let songs = |new: &str| to(S14, new);
    let row = |code: &str| format!("{{\"code\": \"{code}\", \"format\": \"vst3\", \"product\": \"blade\", \"rate\": 48000, \"state\": \"passed\"}},\n");
    let all_of = |text: String, format: &str| text.lines().filter(|line| !(line.contains(&format!("\"format\": \"{format}\"")) && line.contains("\"blade\""))).collect::<Vec<_>>().join("\n");
    let tries: Vec<(&str, String, &str, &str, &str)> = vec![
        ("the limit", songs("\"state\": \"passed\", \"same\": \"limit\""), "within_limit", "", "bit_identical"),
        ("it sounds different", songs("\"state\": \"failed\", \"title\": \"A song\", \"found\": \"-43 dBFS\""), "failed", "failed", "bit_identical"),
        ("another check", to(&row("S01"), &row("S01").replace("passed", "failed")), "failed", "failed", "bit_identical"),
        ("the settings", to("\"problems\": []", "\"problems\": [{\"code\": \"C03\", \"severity\": \"error\", \"title\": \"A number\", \"where\": {\"file\": \"blade/volund.lock\"}}]"), "failed", "failed", "bit_identical"),
        ("a check without a file", to("\"problems\": []", "\"problems\": [{\"code\": \"R02\", \"severity\": \"error\", \"title\": \"A lock\", \"where\": {\"file\": \"blade\"}}]"), "failed", "failed", "bit_identical"),
        ("skipped", songs("\"state\": \"skipped\", \"title\": \"nothing is recorded\""), "undecided", "skipped", "bit_identical"),
        ("not told how close", songs("\"state\": \"passed\""), "undecided", "unidentified", "bit_identical"),
        ("no such check", to(&row("S01"), ""), "undecided", "missing", "bit_identical"),
        ("no such format", all_of(report("macos", "aarch64"), "vst3"), "undecided", "missing", "bit_identical"),
        ("another source", to("e-blade", "e-other"), "undecided", "other_source", "bit_identical"),
        ("no number of the source", to("\"engine\": \"e-blade\", ", ""), "undecided", "unidentified", "bit_identical"),
        ("other songs", to("s-blade", "s-other"), "undecided", "other_songs", "bit_identical"),
        ("no product", to("{\"id\": \"com.example.blade\", \"version\": \"1.0.0\", \"folder\": \"blade\", \"engine\": \"e-blade\", \"songs\": \"s-blade\"}, ", ""), "undecided", "missing", "bit_identical"),
        ("broken", "{\"command\": \"temper\"".into(), "undecided", "missing", "undecided"),
        ("from before", to("\"system\": \"macos\", ", ""), "undecided", "missing", "undecided"),
    ];
    for (name, changed, blade, kind, echo) in tries {
        assert_ne!(changed, report("macos", "aarch64"), "{name}");
        let scene = six();
        scene.put("all/macos-aarch64/report.json", changed);
        let only_warns = ["the limit", "skipped"].contains(&name);
        let data = scene.json(&["gather", "all", "--expect", "macos-aarch64"], i32::from(!only_warns));
        assert_eq!(results(&data), [blade, echo], "{name} {}", data.pretty());
        assert_eq!(kinds(&data, 0).first().copied().unwrap_or_default(), kind, "{name} {}", data.pretty());
        assert!(!summary(&data).contains("2 bit-identical"), "{name}");
    }
}

#[test]
fn reports_that_are_not_there() {
    let scene = six();
    std::fs::remove_file(scene.path("all/windows-aarch64/report.json")).unwrap();
    // without being told, nobody can know that there should have been six
    assert_eq!(results(&scene.json(&["gather", "all"], 0)), ["bit_identical"; 2]);
    let data = scene.json(&["gather", "all", "--expect", "windows-aarch64", "linux-x86_64"], 1);
    assert_eq!((results(&data), kinds(&data, 1)), (vec!["undecided"; 2], vec!["missing"]), "{}", data.pretty());
    // the same system twice: which of them counts?
    scene.put("all/again.json", report("linux", "x86_64"));
    assert_eq!(kinds(&scene.json(&["gather", "all"], 1), 0), ["twice"]);
    // other files in the folder are no reports, but one that is named has to be one
    let scene = six();
    scene.put("all/Blade.clap.json", "{\"format\": 1}");
    assert_eq!(results(&scene.json(&["gather", "all"], 0)), ["bit_identical"; 2]);
    assert_eq!(results(&scene.json(&["gather", "all", "all/Blade.clap.json"], 1)), ["undecided"; 2]);
    assert_eq!(scene.json(&["gather", "nowhere.json"], 1).at("products"), &Value::Null);
    scene.json(&["gather"], 2);
}

/// What is missing everywhere is missing all the same, and a new product is not a mistake
#[test]
fn what_no_system_has() {
    let change = |old: &str, new: &str| {
        let scene = Scene::new();
        for (system, cpu) in PLACES {
            let text = report(system, cpu);
            assert!(text.contains(old), "{old}");
            scene.put(&format!("all/{system}-{cpu}/report.json"), text.replace(old, new));
        }
        scene
    };
    let data = change("[\"clap\", \"vst3\"]", "[\"clap\", \"vst3\", \"vst4\"]").json(&["gather", "all"], 1);
    assert_eq!((results(&data), kinds(&data, 0)[0]), (vec!["undecided"; 2], "missing"), "{}", data.pretty());
    // nothing is on record yet
    let scene = change("\"passed\", \"same\": \"bits\"", "\"skipped\"");
    for (system, cpu) in PLACES {
        let place = format!("all/{system}-{cpu}/report.json");
        scene.put(&place, scene.text(&place).replace(", \"songs\": \"s-blade\"", "").replace(", \"songs\": \"s-echo\"", ""));
    }
    let data = scene.json(&["gather", "all"], 0);
    assert_eq!(results(&data), ["undecided"; 2]);
    assert!(kinds(&data, 0).iter().all(|kind| *kind == "skipped"), "{}", data.pretty());
}

/// The official checkers have no sample rate. An AU is expected on every Mac, and nowhere else
#[test]
fn official_checkers() {
    let scene = six();
    let add = |place: &str, format: &str, code: &str| {
        let place = format!("all/{place}/report.json");
        let row = format!("\"results\": [{{\"code\": \"{code}\", \"format\": \"{format}\", \"product\": \"blade\", \"state\": \"passed\"}},");
        scene.put(&place, scene.text(&place).replace("\"results\": [", &row));
    };
    let blade = |code: i32| {
        let data = scene.json(&["gather", "all"], code);
        (text(&data.at("products").list()[0], "result").to_string(), kinds(&data, 0).into_iter().map(str::to_string).collect::<Vec<_>>())
    };
    add("macos-aarch64", "au", "F03");
    assert_eq!(blade(1), ("undecided".into(), vec!["missing".into()]));
    add("macos-x86_64", "au", "F03");
    assert_eq!(blade(0), ("bit_identical".into(), vec![]));
    add("linux-x86_64", "clap", "F01");
    assert_eq!(blade(1).1, ["missing"; 5]);
}

#[test]
fn for_people() {
    let scene = six();
    let said = scene.run(&["gather", "all/linux-x86_64"]);
    assert_eq!(said.code, Some(0));
    assert!(said.out.contains("com.example.blade 1.0.0: bit-identical\n  linux-x86_64 clap   48000 Hz  2 passed, 0 failed, 0 skipped, songs bit-identical\n"), "{}", said.out);
}
