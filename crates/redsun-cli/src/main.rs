//! Headless entry point for deterministic `RedSun` project checks.

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::str::FromStr;

use redsun_core::package::{ChangeSet, Project};
use redsun_core::project_io::{
    RecoveryAction, apply_scene_change, load_project, recover_scene_change,
};
use redsun_core::scene::SceneDocument;
use redsun_core::scene::TransformIntegrationSystem;
use redsun_core::simulation::FixedScheduler;
use redsun_core::{ProjectManifest, ProjectState, StableId};

const MANIFEST: &str = "project.toml";
const EXAMPLE_PROJECT_ID: &str = "00000000-0000-0000-0000-000000000001";
const MAIN_SCENE_ID: StableId = StableId::from_u128(2);

fn main() -> ExitCode {
    let arguments = env::args().skip(1).collect::<Vec<_>>();
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("redsun: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: &[String]) -> Result<(), String> {
    match arguments {
        [command, path] if command == "init" => initialize(Path::new(path)),
        [command, path] if command == "validate" => validate(Path::new(path)),
        [command, project, ticks] if command == "simulate" => {
            simulate(Path::new(project), ticks)
        }
        [command, project, scene, change_set] if command == "plan" => {
            plan(Path::new(project), Path::new(scene), Path::new(change_set))
        }
        [command, project, scene, change_set, confirmation]
            if command == "apply" && confirmation == "--yes" =>
        {
            apply(Path::new(project), Path::new(scene), Path::new(change_set))
        }
        [command, project, change_set_id, action, confirmation]
            if command == "recover" && confirmation == "--yes" =>
        {
            recover(Path::new(project), change_set_id, action)
        }
        _ => Err("usage: redsun-cli <init|validate> <project-directory> | simulate <project-directory> <ticks> | plan <project-directory> <scene-file> <change-set.json> | apply <project-directory> <scene-file> <change-set.json> --yes | recover <project-directory> <change-set-id> <resume|discard> --yes".into()),
    }
}

fn initialize(directory: &Path) -> Result<(), String> {
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let manifest = directory.join(MANIFEST);
    if manifest.exists() {
        return Err(format!("{} already exists", manifest.display()));
    }
    let contents = format!(
        "format_version = 1\nproject_id = \"{EXAMPLE_PROJECT_ID}\"\nname = \"Untitled RedSun Project\"\nminimum_engine_version = \"0.1.0\"\n"
    );
    fs::write(&manifest, contents).map_err(|error| error.to_string())?;
    let scenes = directory.join("scenes");
    fs::create_dir(&scenes).map_err(|error| error.to_string())?;
    let scene = SceneDocument::from_state(MAIN_SCENE_ID, "Main", &ProjectState::new());
    fs::write(
        scenes.join("00000000-0000-0000-0000-000000000002.scene.json"),
        scene.to_json().map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    println!("initialized {}", directory.display());
    Ok(())
}

fn validate(directory: &Path) -> Result<(), String> {
    let project = load_project(directory).map_err(|error| error.to_string())?;
    println!(
        "valid: {} ({})",
        directory.display(),
        project.manifest().project_id
    );
    Ok(())
}

fn simulate(directory: &Path, ticks: &str) -> Result<(), String> {
    let ticks = ticks
        .parse::<u64>()
        .map_err(|_| "ticks must be a non-negative integer".to_owned())?;
    let mut project = load_project(directory).map_err(|error| error.to_string())?;
    for (_, scene) in project.scenes_mut() {
        let mut scheduler = FixedScheduler::new(16_666, 0).map_err(|error| error.to_string())?;
        scheduler
            .add_system(10, "transform-integration", TransformIntegrationSystem)
            .map_err(|error| error.to_string())?;
        for _ in 0..ticks {
            scheduler.tick(scene);
        }
    }
    for (scene_id, scene) in project.scenes() {
        print!(
            "{}",
            SceneDocument::from_runtime(scene_id, scene.name(), scene)
                .to_json()
                .map_err(|error| error.to_string())?
        );
    }
    Ok(())
}

fn plan(project_directory: &Path, scene_path: &Path, change_set_path: &Path) -> Result<(), String> {
    let manifest = load_manifest(project_directory)?;
    let scene_contents = fs::read_to_string(scene_path).map_err(|error| error.to_string())?;
    let scene = SceneDocument::parse_json(&scene_contents).map_err(|error| error.to_string())?;
    let state = scene
        .clone()
        .into_state()
        .map_err(|error| error.to_string())?;
    let change_set_contents =
        fs::read_to_string(change_set_path).map_err(|error| error.to_string())?;
    let change_set =
        ChangeSet::parse_json(&change_set_contents).map_err(|error| error.to_string())?;
    let mut project = Project::from_state(manifest, state);
    project
        .apply_change_set(&change_set)
        .map_err(|error| error.to_string())?;
    let planned = scene.from_state_preserving_components(project.state());
    print!("{}", planned.to_json().map_err(|error| error.to_string())?);
    Ok(())
}

fn apply(
    project_directory: &Path,
    scene_path: &Path,
    change_set_path: &Path,
) -> Result<(), String> {
    let change_set_contents =
        fs::read_to_string(change_set_path).map_err(|error| error.to_string())?;
    let change_set =
        ChangeSet::parse_json(&change_set_contents).map_err(|error| error.to_string())?;
    let commit = apply_scene_change(project_directory, scene_path, &change_set)
        .map_err(|error| error.to_string())?;
    println!(
        "applied {} to {}; backup: {}",
        commit.change_set_id,
        commit.scene_path.display(),
        commit.history_directory.display()
    );
    Ok(())
}

fn recover(project_directory: &Path, change_set_id: &str, action: &str) -> Result<(), String> {
    let change_set_id = StableId::from_str(change_set_id).map_err(|error| error.to_string())?;
    let action = match action {
        "resume" => RecoveryAction::Resume,
        "discard" => RecoveryAction::Discard,
        _ => return Err("recovery action must be `resume` or `discard`".into()),
    };
    let recovery = recover_scene_change(project_directory, change_set_id, action)
        .map_err(|error| error.to_string())?;
    println!(
        "recovered {} for {} ({:?})",
        recovery.change_set_id,
        recovery.scene_path.display(),
        recovery.action
    );
    Ok(())
}

fn load_manifest(directory: &Path) -> Result<ProjectManifest, String> {
    let contents =
        fs::read_to_string(directory.join(MANIFEST)).map_err(|error| error.to_string())?;
    ProjectManifest::parse(&contents).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_command_has_a_helpful_error() {
        assert!(run(&["unknown".into()]).unwrap_err().contains("usage:"));
    }
}
