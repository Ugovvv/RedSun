//! Headless entry point for deterministic `RedSun` project checks.

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

const MANIFEST: &str = "project.toml";
const EXAMPLE_PROJECT_ID: &str = "00000000-0000-0000-0000-000000000001";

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
    println!("initialized {}", directory.display());
    Ok(())
}

fn validate(directory: &Path) -> Result<(), String> {
    let manifest = directory.join(MANIFEST);
    let contents = fs::read_to_string(&manifest).map_err(|error| error.to_string())?;
    for required in [
        "format_version = 1",
        "project_id =",
        "name =",
        "minimum_engine_version =",
    ] {
        if !contents
            .lines()
            .any(|line| line == required || line.starts_with(required))
        {
            return Err(format!(
                "{} is missing required field `{required}`",
                manifest.display()
            ));
        }
    }
    println!("valid: {}", directory.display());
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
