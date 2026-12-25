//! The values read from volund.toml (docs/spec.md, chapter 3)

use super::good;
use super::scene::{changed, example};
use crate::project::{Param, Project};

fn head() -> &'static str {
    example().split("[[param]]").next().unwrap()
}
fn param(number: usize) -> String {
    format!("[[param]]\nid = \"p{number}\"\nname = \"P{number}\"\nhelp = \"試し\"\nmin = 0\nmax = 1\ndefault = 0\n")
}
fn ids<'a>(params: impl IntoIterator<Item = &'a Param>) -> Vec<&'a str> {
    params.into_iter().map(|p| p.id.as_str()).collect()
}
fn find<'a>(project: &'a Project, id: &str) -> &'a Param {
    project.params.iter().find(|p| p.id == id).unwrap()
}

#[test]
fn the_example() {
    let project = good(example());
    assert_eq!(ids(&project.params), ["volund.bypass", "volund.mix", "volund.output", "drive", "tone", "shape"]);
    let tone = find(&project, "tone");
    assert_eq!((tone.min, tone.max, tone.default, tone.smooth_ms), (500.0, 20000.0, 12000.0, 20.0));
    assert_eq!((&*tone.curve, &*tone.unit), ("log", "Hz"));
    let shape = find(&project, "shape");
    assert_eq!((&*shape.steps, shape.default), (&["Soft".to_string(), "Hard".to_string()][..], 0.0));
    assert_eq!(project.formats, ["clap", "vst3", "au", "aax"]);
}

/// The values of items that were not written
#[test]
fn defaults() {
    let is_written = |line: &&str| !["build", "layouts", "sidechain", "mix", "output"].iter().any(|start| line.starts_with(start));
    let project = good(&(head().split_inclusive('\n').filter(is_written).collect::<String>() + &param(0)));
    assert_eq!(project.formats, ["clap", "vst3", "au"]);
    assert_eq!((project.mono, project.stereo, project.sidechain, project.live_bypass, project.replay), (true, true, false, false, true));
    let [bypass, p] = &project.params[..] else { panic!("{:?}", project.params) };
    assert_eq!((&*p.curve, &*p.unit, &p.min_label, &p.max_label, p.short.len()), ("lin", "", &None, &None, 0));
    assert_eq!((p.k, p.smooth_ms, p.automate, p.restart, p.frame), (1.0, 20.0, true, false, false));
    assert_eq!((&*bypass.id, bypass.automate, bypass.restart, bypass.frame), ("volund.bypass", true, false, true));
}

#[test]
fn the_frame() {
    let project = good(&changed("[frame]", "[frame]\ndelta = true\nautogain = true"));
    let frame = ids(project.params.iter().filter(|p| p.frame));
    assert_eq!(frame, ["volund.bypass", "volund.mix", "volund.output", "volund.autogain", "volund.delta"]);
    let page = example().replace(", \"volund.mix\"", ""); // without Mix, it cannot be put on a page either
    let first = |line: &str| good(&page.replace("mix    = true", line)).params.iter().find(|p| p.id == "volund.mix").map(|p| p.default);
    assert_eq!(["mix = true", "mix = 35", "mix = 0", "mix = false"].map(first), [Some(100.0), Some(35.0), Some(0.0), None]);
}

#[test]
fn curves() {
    let curves = [
        ("lin", "min = -1\nmax = 1\ndefault = 0"),
        ("log", "min = 20\nmax = 20000\ndefault = 1000"),
        ("skew", "min = 0\nmax = 10\ndefault = 1\nk = 2.5"),
        ("symlog", "min = -8\nmax = 8\ndefault = 0"),
        ("fader", "min = -100\nmax = 10\ndefault = 0\nunit = \"dB\""),
    ];
    let all: String = curves.iter().map(|(name, range)| format!("[[param]]\nid = \"{name}\"\nname = \"{name}\"\nhelp = \"試し\"\ncurve = \"{name}\"\n{range}\n")).collect();
    let project = good(&(head().to_string() + &all));
    assert_eq!((find(&project, "skew").k, find(&project, "symlog").k), (2.5, 2000.0));
    assert_eq!(find(&project, "fader").min_label.as_deref(), Some("Off"));
}

/// If no pages are written, they are split into groups of 8
#[test]
fn pages_made_for_you() {
    let project = good(&(head().to_string() + &(0..1024).map(param).collect::<String>()));
    assert_eq!((project.params.len(), project.pages.len()), (3 + 1024, 129)); // the 1024 of the product, plus Mix and Output
    let names: Vec<_> = project.pages.iter().take(3).map(|page| &*page.name).collect();
    assert_eq!(names, ["Main", "Main 2", "Main 3"]);
    let (last, rest) = project.pages.split_last().unwrap();
    assert!(rest.iter().all(|page| page.params.len() == 8));
    assert_eq!((&*rest[1].params[0], &last.params[..]), ("p8", &["volund.mix".to_string(), "volund.output".to_string()][..]));
}
