//! Headless entry point for deterministic `RedSun` project checks.

mod model_cli;

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::str::FromStr;

use redsun_core::package::{ChangeSet, Project};
use redsun_core::project_io::{
    RecoveryAction, apply_scene_change, load_project, recover_scene_change,
};
use redsun_core::scene::TransformIntegrationSystem;
use redsun_core::scene::{SceneDocument, SceneRuntime};
use redsun_core::simulation::FixedScheduler;
use redsun_core::transaction::{
    ProjectTransaction, TransactionRecovery, apply_transaction, plan_project_transaction,
    project_revision, recover_transaction,
};
use redsun_core::{ProjectManifest, ProjectState, StableId};
use redsun_render::d3::{RetroStyle, StylePreset, default_camera, render_3d, sandbox_scene};
use redsun_render::diff::{compare, diff_image};
use redsun_render::drawlist::DrawList;
use redsun_render::png;
use redsun_render::renderer::{Renderer, SoftwareRenderer};
use redsun_render::scene2d::{Camera2D, RenderReport, build_draw_list};

const MANIFEST: &str = "project.toml";
const EXAMPLE_PROJECT_ID: &str = "00000000-0000-0000-0000-000000000001";
const RENDER_SIZE: u32 = 256;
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
        [command, project, ticks] if command == "simulate" => simulate(Path::new(project), ticks),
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
        [command, path] if command == "revision" => revision(Path::new(path)),
        [command] if command == "gpu-info" => gpu_info(),
        [command, output, style] if command == "render3d" => {
            render3d(Path::new(output), style, "0")
        }
        [command, output, style, time] if command == "render3d" => {
            render3d(Path::new(output), style, time)
        }
        [command, project, prefix] if command == "render-compare" => {
            render_compare(Path::new(project), Path::new(prefix), "0")
        }
        [command, project, prefix, ticks] if command == "render-compare" => {
            render_compare(Path::new(project), Path::new(prefix), ticks)
        }
        [command, project, output] if command == "render" => render(
            Path::new(project),
            Path::new(output),
            "0",
            Backend::Software,
        ),
        [command, project, output, flag] if command == "render" && flag == "--gpu" => {
            render(Path::new(project), Path::new(output), "0", Backend::Gpu)
        }
        [command, project, output, ticks] if command == "render" => render(
            Path::new(project),
            Path::new(output),
            ticks,
            Backend::Software,
        ),
        [command, project, output, ticks, flag] if command == "render" && flag == "--gpu" => {
            render(Path::new(project), Path::new(output), ticks, Backend::Gpu)
        }
        [command, project, transaction] if command == "plan-tx" => {
            plan_transaction_command(Path::new(project), Path::new(transaction))
        }
        [command, project, transaction, confirmation]
            if command == "apply-tx" && confirmation == "--yes" =>
        {
            apply_transaction_command(Path::new(project), Path::new(transaction))
        }
        [command, project, transaction_id, action, confirmation]
            if command == "recover-tx" && confirmation == "--yes" =>
        {
            recover_transaction_command(Path::new(project), transaction_id, action)
        }
        [command, path] if command == "inspect-model" => model_cli::inspect(Path::new(path)),
        [command, path, output, options @ ..] if command == "render-model" => {
            model_cli::render(Path::new(path), Path::new(output), options)
        }
        _ => Err(USAGE.into()),
    }
}

const USAGE: &str = "usage: redsun-cli <init|validate|revision> <project-directory> | simulate <project-directory> <ticks> | plan <project-directory> <scene-file> <change-set.json> | apply <project-directory> <scene-file> <change-set.json> --yes | recover <project-directory> <change-set-id> <resume|discard> --yes | plan-tx <project-directory> <transaction.json> | apply-tx <project-directory> <transaction.json> --yes | recover-tx <project-directory> <transaction-id> <resume|rollback> --yes | render <project-directory> <output.png> [ticks] [--gpu] | render-compare <project-directory> <output-prefix> [ticks] | gpu-info | render3d <output.png> <modern|psx|n64|crt|gameboy> [seconds] | inspect-model <model.glb> | render-model <model.glb> <output.png> [rest|clip-name] [seconds] [yaw-degrees]";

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
        advance(scene, ticks)?;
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

fn advance(scene: &mut SceneRuntime, ticks: u64) -> Result<(), String> {
    let mut scheduler = FixedScheduler::new(16_666, 0).map_err(|error| error.to_string())?;
    scheduler
        .add_system(10, "transform-integration", TransformIntegrationSystem)
        .map_err(|error| error.to_string())?;
    for _ in 0..ticks {
        scheduler.tick(scene);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Backend {
    Software,
    Gpu,
}

#[cfg(feature = "gpu")]
fn gpu_renderer() -> Result<Box<dyn Renderer>, String> {
    redsun_gfx_wgpu::WgpuRenderer::new()
        .map(|renderer| Box::new(renderer) as Box<dyn Renderer>)
        .map_err(|error| error.to_string())
}

#[cfg(not(feature = "gpu"))]
fn gpu_renderer() -> Result<Box<dyn Renderer>, String> {
    Err("this build has no GPU support; rebuild with `--features gpu`".into())
}

fn renderer_for(backend: Backend) -> Result<Box<dyn Renderer>, String> {
    match backend {
        Backend::Software => Ok(Box::new(SoftwareRenderer)),
        Backend::Gpu => gpu_renderer(),
    }
}

#[cfg(feature = "gpu")]
#[allow(clippy::unnecessary_wraps)] // same signature as the build without GPU support
fn gpu_info() -> Result<(), String> {
    let adapters = redsun_gfx_wgpu::list_adapters();
    if adapters.is_empty() {
        println!("no graphics adapters found");
    }
    for (index, adapter) in adapters.iter().enumerate() {
        println!("adapter {index}: {adapter}");
    }
    Ok(())
}

#[cfg(not(feature = "gpu"))]
fn gpu_info() -> Result<(), String> {
    Err("this build has no GPU support; rebuild with `--features gpu`".into())
}

/// Simulates the first scene for `ticks` and describes how to draw it.
fn first_scene_draw_list(
    directory: &Path,
    ticks: &str,
) -> Result<(StableId, u64, DrawList, RenderReport), String> {
    let ticks = ticks
        .parse::<u64>()
        .map_err(|_| "ticks must be a non-negative integer".to_owned())?;
    let mut project = load_project(directory).map_err(|error| error.to_string())?;
    let (scene_id, scene) = project
        .scenes_mut()
        .next()
        .ok_or_else(|| "project has no scenes".to_owned())?;
    advance(scene, ticks)?;
    let camera = Camera2D::fit(scene, RENDER_SIZE, RENDER_SIZE);
    let (list, report) = build_draw_list(scene, &camera, RENDER_SIZE, RENDER_SIZE)
        .map_err(|error| error.to_string())?;
    Ok((scene_id, ticks, list, report))
}

fn write_png(path: &Path, image: &redsun_render::framebuffer::Framebuffer) -> Result<(), String> {
    let bytes = png::encode(image).map_err(|error| error.to_string())?;
    fs::write(path, bytes).map_err(|error| error.to_string())
}

fn render(directory: &Path, output: &Path, ticks: &str, backend: Backend) -> Result<(), String> {
    let (scene_id, ticks, list, report) = first_scene_draw_list(directory, ticks)?;
    let mut renderer = renderer_for(backend)?;
    let image = renderer.render(&list).map_err(|error| error.to_string())?;
    write_png(output, &image)?;
    println!(
        "rendered scene {scene_id} after {ticks} tick(s): {} drawn, {} without transform, {}x{} -> {}\nbackend: {}",
        report.drawn,
        report.without_transform,
        image.width(),
        image.height(),
        output.display(),
        renderer.description()
    );
    Ok(())
}

/// Renders with both backends, writes `<prefix>-software.png`, `-gpu.png` and
/// `-diff.png`, and prints how much they differ.
fn render_compare(directory: &Path, prefix: &Path, ticks: &str) -> Result<(), String> {
    let (_, _, list, _) = first_scene_draw_list(directory, ticks)?;
    let mut software = SoftwareRenderer;
    let mut gpu = gpu_renderer()?;
    let reference = software.render(&list).map_err(|error| error.to_string())?;
    let candidate = gpu.render(&list).map_err(|error| error.to_string())?;
    let diff = compare(&reference, &candidate).map_err(|error| error.to_string())?;
    let named = |suffix: &str| {
        let mut name = prefix.as_os_str().to_owned();
        name.push(suffix);
        std::path::PathBuf::from(name)
    };
    write_png(&named("-software.png"), &reference)?;
    write_png(&named("-gpu.png"), &candidate)?;
    write_png(
        &named("-diff.png"),
        &diff_image(&reference, &candidate).map_err(|error| error.to_string())?,
    )?;
    println!("gpu: {}", gpu.description());
    println!(
        "{} of {} pixels differ, max channel delta {}{}",
        diff.differing_pixels,
        diff.pixels,
        diff.max_channel_delta,
        if diff.is_exact() {
            " (exact match)"
        } else {
            ""
        }
    );
    Ok(())
}

/// Renders the built-in 3D sandbox in a console look to a 640x480 PNG.
fn render3d(output: &Path, style: &str, seconds: &str) -> Result<(), String> {
    let preset = StylePreset::from_name(style)
        .ok_or_else(|| "style must be modern, psx, n64, crt or gameboy".to_owned())?;
    let seconds = seconds
        .parse::<f32>()
        .map_err(|_| "seconds must be a number".to_owned())?;
    let image = render_3d(
        &sandbox_scene(seconds),
        &default_camera(),
        &RetroStyle::preset(preset),
        640,
        480,
    )
    .map_err(|error| error.to_string())?;
    write_png(output, &image)?;
    println!(
        "rendered the sandbox in {style} style at t={seconds}s -> {}",
        output.display()
    );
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

fn revision(directory: &Path) -> Result<(), String> {
    let project = load_project(directory).map_err(|error| error.to_string())?;
    let revision = project_revision(&project).map_err(|error| error.to_string())?;
    println!("{revision}");
    Ok(())
}

fn read_transaction(path: &Path) -> Result<ProjectTransaction, String> {
    let contents = fs::read_to_string(path).map_err(|error| error.to_string())?;
    ProjectTransaction::parse_json(&contents).map_err(|error| error.to_string())
}

fn plan_transaction_command(directory: &Path, transaction_path: &Path) -> Result<(), String> {
    let transaction = read_transaction(transaction_path)?;
    let plan =
        plan_project_transaction(directory, &transaction).map_err(|error| error.to_string())?;
    println!("transaction {}", plan.transaction_id);
    println!("current   {}", plan.current_revision);
    println!("resulting {}", plan.resulting_revision);
    for scene in &plan.scenes {
        println!("scene {} {}", scene.scene_id, scene.path);
    }
    Ok(())
}

fn apply_transaction_command(directory: &Path, transaction_path: &Path) -> Result<(), String> {
    let transaction = read_transaction(transaction_path)?;
    let commit = apply_transaction(directory, &transaction).map_err(|error| error.to_string())?;
    println!(
        "applied {} to {} scene(s); revision {}; history: {}",
        commit.transaction_id,
        commit.scene_ids.len(),
        commit.resulting_revision,
        commit.history_directory.display()
    );
    Ok(())
}

fn recover_transaction_command(
    directory: &Path,
    transaction_id: &str,
    action: &str,
) -> Result<(), String> {
    let transaction_id = StableId::from_str(transaction_id).map_err(|error| error.to_string())?;
    let action = match action {
        "resume" => TransactionRecovery::Resume,
        "rollback" => TransactionRecovery::Rollback,
        _ => return Err("recovery action must be `resume` or `rollback`".into()),
    };
    let report = recover_transaction(directory, transaction_id, action)
        .map_err(|error| error.to_string())?;
    println!(
        "recovered {} ({:?}); revision {}",
        report.transaction_id, report.action, report.revision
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

    fn check_golden(ticks: u64) {
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/render-demo");
        let golden = project.join(format!("expected-{ticks}.png"));
        let output = env::temp_dir().join(format!(
            "redsun-render-test-{}-{ticks}.png",
            std::process::id()
        ));
        render(&project, &output, &ticks.to_string(), Backend::Software).unwrap();
        let actual = fs::read(&output).unwrap();
        fs::remove_file(&output).unwrap();
        if env::var_os("REDSUN_UPDATE_GOLDEN").is_some() {
            fs::write(&golden, &actual).unwrap();
        }
        assert!(
            actual == fs::read(&golden).unwrap(),
            "render differs from {}; rerun with REDSUN_UPDATE_GOLDEN=1 if the change is intended",
            golden.display()
        );
    }

    #[test]
    fn the_render_demo_matches_its_reference_images() {
        check_golden(0);
        check_golden(60);
    }

    #[test]
    fn unknown_command_has_a_helpful_error() {
        assert!(run(&["unknown".into()]).unwrap_err().contains("usage:"));
    }
}
