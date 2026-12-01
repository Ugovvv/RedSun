//! Headless entry point for deterministic `RedSun` project checks.

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use redsun_core::scene::SceneDocument;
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
        _ => Err("usage: redsun-cli <init|validate> <project-directory>".into()),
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
    let manifest = directory.join(MANIFEST);
    let contents = fs::read_to_string(&manifest).map_err(|error| error.to_string())?;
    let project = ProjectManifest::parse(&contents).map_err(|error| error.to_string())?;
    validate_scenes(&directory.join("scenes"))?;
    println!("valid: {} ({})", directory.display(), project.project_id);
    Ok(())
}

fn validate_scenes(directory: &Path) -> Result<(), String> {
    let entries = fs::read_dir(directory).map_err(|error| {
        format!(
            "cannot read scene directory {}: {error}",
            directory.display()
        )
    })?;
    for entry in entries {
        let path = entry.map_err(|error| error.to_string())?.path();
        if !path.is_file() || !path.to_string_lossy().ends_with(".scene.json") {
            continue;
        }
        let contents = fs::read_to_string(&path).map_err(|error| error.to_string())?;
        SceneDocument::parse_json(&contents)
            .map_err(|error| format!("invalid scene {}: {error}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_command_has_a_helpful_error() {
        assert!(run(&["unknown".into()]).unwrap_err().contains("usage:"));
    }
}
