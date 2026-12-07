//! Integration tests against the real Red assets (original Meshy export and the rigged GLB).

// Test arithmetic on small, known ranges (grid keys, sample steps); truncation cannot occur here.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use redsun_assets::{AssetError, Mat4, Trs, import_glb, skin_mesh};
use std::collections::HashMap;

const ORIGINAL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/characters/red/source/red_meshy_v1.glb"
);
const RIGGED: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/characters/red/red_rigged.glb"
);

fn load(path: &str) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn original_meshy_glb_imports_with_quantization_and_webp() {
    let model = import_glb(&load(ORIGINAL), None).expect("import");
    let r = &model.report;
    assert_eq!((r.meshes, r.vertices, r.triangles), (1, 11385, 3996));
    assert_eq!((r.textures, r.materials), (3, 1));
    assert!(
        model
            .textures
            .iter()
            .all(|t| t.width == 2048 && t.height == 2048)
    );
    assert!(
        model
            .textures
            .iter()
            .all(|t| t.rgba.len() == 2048 * 2048 * 4)
    );
    let (lo, hi) = r.bounds.expect("bounds");
    assert!(
        (hi[1] - lo[1] - 1.0).abs() < 0.01,
        "height {}",
        hi[1] - lo[1]
    );
    // Honest about what it lacks.
    assert!(model.skeleton.is_none() && model.clips.is_empty());
    assert!(r.warnings.iter().any(|w| w.contains("no skin")));
    let m = &model.materials[0];
    assert!(
        (m.uv_scale[0] - 15.92).abs() < 0.01,
        "KHR_texture_transform read"
    );
}

#[test]
fn digest_is_verified_before_parsing() {
    let bytes = load(ORIGINAL);
    let good = import_glb(&bytes, None).unwrap().report.source_sha256;
    assert!(good.starts_with("sha256:") && good.len() == 7 + 64);
    assert!(import_glb(&bytes, Some(&good)).is_ok());
    let wrong = format!("sha256:{}", "0".repeat(64));
    assert!(matches!(
        import_glb(&bytes, Some(&wrong)),
        Err(AssetError::DigestMismatch { .. })
    ));
}

#[test]
fn garbage_and_truncated_files_are_rejected_not_panicking() {
    assert!(import_glb(b"not a glb", None).is_err());
    let bytes = load(RIGGED);
    for cut in [0, 12, 100, 5000, bytes.len() / 2, bytes.len() - 1] {
        assert!(import_glb(&bytes[..cut], None).is_err(), "cut at {cut}");
    }
}

#[test]
fn rigged_glb_has_skeleton_weights_and_seven_clips() {
    let model = import_glb(&load(RIGGED), None).expect("import");
    let skeleton = model.skeleton.as_ref().expect("skeleton");
    assert_eq!(skeleton.joints.len(), 22);
    let names: Vec<_> = skeleton.joints.iter().map(|j| j.name.as_str()).collect();
    for expected in [
        "Hips",
        "Spine2",
        "Head",
        "LeftArm",
        "RightFoot",
        "LeftToeBase",
    ] {
        assert!(names.contains(&expected), "missing joint {expected}");
    }
    assert_eq!(
        skeleton
            .joints
            .iter()
            .filter(|j| j.parent.is_none())
            .count(),
        1,
        "single root"
    );
    let mut clips: Vec<_> = model.clips.iter().map(|c| c.name.as_str()).collect();
    clips.sort_unstable();
    assert_eq!(
        clips,
        [
            "Falling",
            "Idle",
            "Jump_Loop",
            "Jump_Start",
            "Landing",
            "Run",
            "Walk"
        ]
    );
    let secs = |n: &str| model.clips.iter().find(|c| c.name == n).unwrap().duration;
    assert!((secs("Idle") - 3.0).abs() < 1e-3 && (secs("Walk") - 0.8).abs() < 1e-3);
    assert_eq!(model.report.triangles, 3996, "no simplification");
    assert_eq!(model.textures.len(), 3);
    let mesh = &model.meshes[0];
    assert!(mesh.is_skinned());
    for (j, w) in mesh.joints.iter().zip(&mesh.weights) {
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-3);
        assert!(
            j.iter()
                .zip(w)
                .all(|(&j, &w)| w == 0.0 || usize::from(j) < 22)
        );
    }
}

#[test]
fn rest_pose_skinning_reproduces_the_bind_mesh() {
    // Catches wrong matrix order, wrong inverse-bind use and root transform mistakes.
    let model = import_glb(&load(RIGGED), None).unwrap();
    let skeleton = model.skeleton.as_ref().unwrap();
    let matrices = skeleton.joint_matrices(&skeleton.rest_pose());
    let mesh = &model.meshes[0];
    let (posed, _) = skin_mesh(mesh, &matrices);
    let worst = posed
        .iter()
        .zip(&mesh.positions)
        .map(|(a, b)| (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max))
        .fold(0.0, f32::max);
    assert!(worst < 2e-4, "rest pose moved vertices by {worst}");
}

#[test]
fn rigged_model_matches_original_size_and_stands_on_the_ground() {
    let original = import_glb(&load(ORIGINAL), None)
        .unwrap()
        .report
        .bounds
        .unwrap();
    let rigged = import_glb(&load(RIGGED), None)
        .unwrap()
        .report
        .bounds
        .unwrap();
    for a in 0..3 {
        let (so, sr) = (original.1[a] - original.0[a], rigged.1[a] - rigged.0[a]);
        assert!((so - sr).abs() < 2e-3, "axis {a}: {so} vs {sr}");
    }
    assert!(rigged.0[1].abs() < 1e-3, "feet at y=0, got {}", rigged.0[1]);
}

#[test]
fn every_clip_keeps_the_body_intact_and_untorn() {
    let model = import_glb(&load(RIGGED), None).unwrap();
    let skeleton = model.skeleton.as_ref().unwrap();
    let mesh = &model.meshes[0];
    // Vertices that coincide at rest must still coincide when posed (no tearing of the triangle soup).
    let mut groups: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
    for (i, p) in mesh.positions.iter().enumerate() {
        let key = p.map(|v| (v * 20_000.0).round() as i32);
        groups.entry(key).or_default().push(i);
    }
    let shared: Vec<&Vec<usize>> = groups.values().filter(|g| g.len() > 1).collect();
    assert!(
        shared.len() > 1000,
        "expected many shared positions, got {}",
        shared.len()
    );
    for clip in &model.clips {
        for step in 0..=12 {
            let t = clip.duration * step as f32 / 12.0;
            let pose = clip.sample(skeleton, t, false);
            let (posed, normals) = skin_mesh(mesh, &skeleton.joint_matrices(&pose));
            assert!(
                posed.iter().flatten().all(|v| v.is_finite()),
                "{} @ {t}",
                clip.name
            );
            let (lo, hi) = posed.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| {
                (lo.min(p[1]), hi.max(p[1]))
            });
            assert!(
                lo > -0.2 && hi < 1.3,
                "{} @ {t}: y range {lo}..{hi}",
                clip.name
            );
            assert!(
                normals
                    .iter()
                    .all(|n| (n[0] * n[0] + n[1] * n[1] + n[2] * n[2] - 1.0).abs() < 1e-2)
            );
            for g in &shared {
                let a = posed[g[0]];
                for &o in &g[1..] {
                    let b = posed[o];
                    let d = (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f32::max);
                    assert!(
                        d < 1e-3,
                        "{} @ {t}: coincident vertices split by {d}",
                        clip.name
                    );
                }
            }
        }
    }
}

#[test]
fn looping_clips_close_their_loop_and_walk_actually_moves_the_legs() {
    let model = import_glb(&load(RIGGED), None).unwrap();
    let skeleton = model.skeleton.as_ref().unwrap();
    let joint = |n: &str| skeleton.joints.iter().position(|j| j.name == n).unwrap();
    for name in ["Idle", "Walk", "Run", "Jump_Loop", "Falling"] {
        let clip = model.clips.iter().find(|c| c.name == name).unwrap();
        let (a, b) = (
            clip.sample(skeleton, 0.0, true),
            clip.sample(skeleton, clip.duration, false),
        );
        let diff = a
            .iter()
            .zip(&b)
            .map(|(x, y)| {
                (0..4)
                    .map(|i| (x.rotation[i] - y.rotation[i]).abs())
                    .fold(0.0, f32::max)
            })
            .fold(0.0, f32::max);
        assert!(diff < 1e-3, "{name} does not loop: {diff}");
        // looping time wraps
        let wrapped = clip.sample(skeleton, clip.duration * 2.0 + 0.1, true);
        let direct = clip.sample(skeleton, 0.1, true);
        assert_eq!(wrapped.len(), direct.len());
    }
    // Walk: thighs swing in opposite directions, by a clearly visible amount.
    let walk = model.clips.iter().find(|c| c.name == "Walk").unwrap();
    let foot_z = |t: f32, name: &str| {
        let m = skeleton.joint_matrices(&walk.sample(skeleton, t, true));
        // joint world position = (world) origin; world = matrix * inverse(inverse_bind): use bind origin skinned
        let j = &skeleton.joints[joint(name)];
        let bind = inverse_origin(j.inverse_bind);
        m[joint(name)].transform_point(bind)[2]
    };
    let quarter = walk.duration / 4.0;
    let swing_l = foot_z(quarter, "LeftFoot") - foot_z(quarter * 3.0, "LeftFoot");
    let swing_r = foot_z(quarter, "RightFoot") - foot_z(quarter * 3.0, "RightFoot");
    assert!(swing_l.abs() > 0.1, "left foot swing {swing_l}");
    assert!(
        swing_l * swing_r < 0.0,
        "legs must alternate: {swing_l} vs {swing_r}"
    );
    let _ = Trs::IDENTITY;
}

/// Bind-space position of a joint origin: the translation of the inverse of `inverse_bind`.
fn inverse_origin(ibm: Mat4) -> [f32; 3] {
    // For a rigid bind (rotation + translation) inverse translation = -R^T t.
    let m = ibm.0;
    let t = [m[12], m[13], m[14]];
    [
        -(m[0] * t[0] + m[1] * t[1] + m[2] * t[2]),
        -(m[4] * t[0] + m[5] * t[1] + m[6] * t[2]),
        -(m[8] * t[0] + m[9] * t[1] + m[10] * t[2]),
    ]
}
