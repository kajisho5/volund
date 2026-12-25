//! 中の部品の試験。コマンドとして動かす試験は tests/ にある

mod guide;
mod kit;
mod lock;
mod parts;
mod png;
mod project;
mod songs;
mod synth;
#[path = "../../tests/scene.rs"]
mod scene;

use crate::project::{Project, load};
use crate::report::{Problem, Report, Stop, USAGE};
use scene::Scene;

/// volund.toml を読む。だめなら None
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
/// 正しいはずの text を読む
fn good(text: &str) -> Project {
    let (project, report) = read(&Scene::with(text));
    project.unwrap_or_else(|| panic!("{}", report.lines().join("\n")))
}
fn errors(report: &Report) -> Vec<&Problem> {
    report.problems.iter().filter(|problem| !problem.warning).collect()
}
