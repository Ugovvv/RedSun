//! `inspect-model` and `render-model`: headless checks of imported glTF/GLB models.

use std::fs;
use std::path::Path;

use redsun_assets::{Model, import_glb};
use redsun_render::d3::math::{PI, Vec3};
use redsun_render::d3::mesh::{Mesh, Texture};
use redsun_render::d3::model::{model_meshes, model_textures};
use redsun_render::d3::{Camera3D, Object3D, RetroStyle, Scene3D, StylePreset, render_3d};

fn load(path: &Path) -> Result<Model, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    import_glb(&bytes, None).map_err(|e| e.to_string())
}

/// Prints what an import found, including warnings.
pub fn inspect(path: &Path) -> Result<(), String> {
    let model = load(path)?;
    let r = &model.report;
    println!("source:     {}", r.source_sha256);
    println!(
        "geometry:   {} mesh(es), {} vertices, {} triangles",
        r.meshes, r.vertices, r.triangles
    );
    println!("materials:  {}   textures: {}", r.materials, r.textures);
    println!("extensions: {}", r.extensions_used.join(", "));
    if let Some((lo, hi)) = r.bounds {
        println!(
            "bounds:     {:.3} x {:.3} x {:.3}",
            hi[0] - lo[0],
            hi[1] - lo[1],
            hi[2] - lo[2]
        );
    }
    match &model.skeleton {
        Some(s) => println!("skeleton:   {} joints", s.joints.len()),
        None => println!("skeleton:   none"),
    }
    for clip in &model.clips {
        println!(
            "clip:       {:<10} {:>6.3}s  {} channels",
            clip.name,
            clip.duration,
            clip.channels.len()
        );
    }
    for w in &r.warnings {
        println!("warning:    {w}");
    }
    Ok(())
}

/// Renders the model on a procedural black-and-white checker floor.
///
/// `arguments` are optional: `[clip|rest] [seconds] [yaw-degrees]`.
pub fn render(path: &Path, output: &Path, arguments: &[String]) -> Result<(), String> {
    let model = load(path)?;
    let clip_name = arguments.first().map_or("rest", String::as_str);
    let seconds = parse(arguments.get(1), "seconds", 0.0)?;
    let yaw_degrees = parse(arguments.get(2), "yaw-degrees", 160.0)?;
    let matrices = match (&model.skeleton, clip_name) {
        (Some(skeleton), "rest") => Some(skeleton.joint_matrices(&skeleton.rest_pose())),
        (Some(skeleton), name) => {
            let clip = model.clips.iter().find(|c| c.name == name).ok_or_else(|| {
                format!("no clip `{name}` (use `rest` or a name from inspect-model)")
            })?;
            Some(skeleton.joint_matrices(&clip.sample(skeleton, seconds, true)))
        }
        (None, _) => None,
    };
    let height = model
        .report
        .bounds
        .map_or(1.0, |(lo, hi)| (hi[1] - lo[1]).max(0.01));
    let posed = model_meshes(&model, matrices.as_deref());
    let mut meshes = vec![Mesh::ground(6.0, 12, 6.0)];
    let mut textures = vec![Texture::checker(16, 2, [18, 18, 18], [236, 236, 236])];
    let base = textures.len();
    textures.extend(model_textures(&model, 512));
    let mut objects = vec![Object3D {
        name: "Floor".into(),
        mesh: 0,
        texture: Some(0),
        tint: [1.0; 3],
        position: Vec3::default(),
        yaw: 0.0,
        pitch: 0.0,
        scale: Vec3::new(1.0, 1.0, 1.0),
    }];
    for (i, (mesh, texture)) in posed.into_iter().enumerate() {
        meshes.push(mesh);
        objects.push(Object3D {
            name: format!("model {i}"),
            mesh: meshes.len() - 1,
            texture: texture.map(|t| t + base),
            tint: [1.0; 3],
            position: Vec3::default(),
            yaw: yaw_degrees.to_radians() % (2.0 * PI),
            pitch: 0.0,
            scale: Vec3::new(1.0, 1.0, 1.0),
        });
    }
    let scene = Scene3D {
        meshes,
        textures,
        objects,
        sky_top: [150, 175, 205],
        sky_horizon: [215, 225, 235],
    };
    let camera = Camera3D {
        position: Vec3::new(0.0, height * 0.62, -height * 2.6),
        yaw: 0.0,
        pitch: -0.05,
        focal: 1.9,
    };
    let image = render_3d(
        &scene,
        &camera,
        &RetroStyle::preset(StylePreset::Modern),
        640,
        480,
    )
    .map_err(|e| e.to_string())?;
    super::write_png(output, &image)?;
    println!(
        "rendered {} ({clip_name} @ {seconds}s, yaw {yaw_degrees}) -> {}",
        path.display(),
        output.display()
    );
    Ok(())
}

fn parse(value: Option<&String>, name: &str, default: f32) -> Result<f32, String> {
    value.map_or(Ok(default), |v| {
        v.parse::<f32>()
            .map_err(|_| format!("{name} must be a number"))
    })
}
