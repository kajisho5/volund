//! Tests of the parts inside. The tests that run it as a command are in tests/

mod archive;
mod doctor;
mod guide;
mod header;
mod install;
mod kit;
mod lock;
mod object;
mod parts;
mod png;
mod probe;
mod project;
mod songs;
mod sound;
mod synth;
mod temper;
#[path = "../../tests/scene.rs"]
mod scene;

use crate::project::{Project, load};
use crate::report::{Problem, Report, Stop, USAGE};
use scene::Scene;

/// Reads volund.toml. None if that fails
fn read(scene: &Scene) -> (Option<Project>, Report) {
    let mut report = Report::new("check");
    match load(&scene.root, &mut report) {
        Ok(project) => (Some(project), report),
        Err(Stop(code)) => {
            assert!(code == USAGE && report.errors() > 0);
            (None, report)
        }
    }
}
/// Reads text, which should be correct
fn good(text: &str) -> Project {
    let (project, report) = read(&Scene::with(text));
    project.unwrap_or_else(|| panic!("{}", report.lines().join("\n")))
}
fn errors(report: &Report) -> Vec<&Problem> {
    report.problems.iter().filter(|problem| !problem.warning).collect()
}
