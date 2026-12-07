//! End to end: import the rigged Red, pose it with real clips, render it with the software rasterizer.

use redsun_assets::import_glb;
use redsun_render::d3::math::Vec3;
use redsun_render::d3::model::{model_meshes, model_textures};
use redsun_render::d3::{Camera3D, Object3D, RetroStyle, Scene3D, StylePreset, render_3d};
use redsun_render::framebuffer::Framebuffer;

const RIGGED: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/characters/red/red_rigged.glb"
);

fn frame(model: &redsun_assets::Model, clip: Option<(&str, f32)>, yaw: f32) -> Framebuffer {
    let skeleton = model.skeleton.as_ref().expect("skeleton");
    let pose = match clip {
        Some((name, t)) => model
            .clips
            .iter()
            .find(|c| c.name == name)
            .expect("clip")
            .sample(skeleton, t, true),
        None => skeleton.rest_pose(),
    };
    let matrices = skeleton.joint_matrices(&pose);
    let posed = model_meshes(model, Some(&matrices));
    let mut meshes = Vec::new();
    let mut objects = Vec::new();
    for (mesh, texture) in posed {
        meshes.push(mesh);
        objects.push(Object3D {
            name: "Red".into(),
            mesh: meshes.len() - 1,
            texture,
            tint: [1.0; 3],
            position: Vec3::default(),
            yaw,
            pitch: 0.0,
            scale: Vec3::new(1.0, 1.0, 1.0),
        });
    }
    let scene = Scene3D {
        meshes,
        textures: model_textures(model, 256),
        objects,
        sky_top: [200, 200, 200],
        sky_horizon: [200, 200, 200],
    };
    let camera = Camera3D {
        position: Vec3::new(0.0, 0.55, -2.2),
        yaw: 0.0,
        pitch: 0.0,
        focal: 1.9,
    };
    render_3d(
        &scene,
        &camera,
        &RetroStyle::preset(StylePreset::Modern),
        320,
        240,
    )
    .expect("render")
}

fn count(image: &Framebuffer, test: impl Fn(u8, u8, u8) -> bool) -> usize {
    image
        .pixels()
        .chunks_exact(4)
        .filter(|p| test(p[0], p[1], p[2]))
        .count()
}

fn difference(a: &Framebuffer, b: &Framebuffer) -> usize {
    a.pixels()
        .chunks_exact(4)
        .zip(b.pixels().chunks_exact(4))
        .filter(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 24))
        .count()
}

#[test]
fn red_renders_with_texture_and_animates() {
    let model = import_glb(&std::fs::read(RIGGED).unwrap(), None).unwrap();
    let rest = frame(&model, None, 3.0);
    // Red hair/shirt (strong red), black trousers and pale skin must all be visible.
    assert!(
        count(&rest, |r, g, b| r > 90 && g < 45 && b < 45) > 600,
        "red hair/shirt"
    );
    assert!(
        count(&rest, |r, g, b| r < 40 && g < 40 && b < 40) > 150,
        "dark trousers"
    );
    assert!(
        count(&rest, |r, g, b| r > 200 && g > 170 && b > 150 && r > b) > 40,
        "skin"
    );

    // Every clip changes the picture relative to rest.
    for clip in [
        "Idle",
        "Walk",
        "Run",
        "Jump_Start",
        "Jump_Loop",
        "Falling",
        "Landing",
    ] {
        let c = model.clips.iter().find(|c| c.name == clip).unwrap();
        let moved = frame(&model, Some((clip, c.duration * 0.5)), 3.0);
        assert!(
            difference(&rest, &moved) > 150,
            "{clip} looks identical to rest"
        );
    }
    let (a, b) = (
        frame(&model, Some(("Walk", 0.0)), 1.57),
        frame(&model, Some(("Walk", 0.4)), 1.57),
    );
    assert!(difference(&a, &b) > 400, "walk frames too similar");
    // The loop closes: the end of Walk equals its start.
    let end = frame(&model, Some(("Walk", 0.8)), 1.57);
    assert!(difference(&a, &end) < 60, "walk loop does not close");
    // Deterministic.
    assert_eq!(
        frame(&model, Some(("Run", 0.2)), 3.0),
        frame(&model, Some(("Run", 0.2)), 3.0)
    );
}
