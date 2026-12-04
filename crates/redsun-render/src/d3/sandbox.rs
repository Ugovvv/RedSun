//! The built-in 3D test world: ground, crates, pillars, trees and a walking blockout character.

use super::math::{PI, Vec3, rotate_y, sin_cos};
use super::mesh::{Mesh, Texture};
use super::raster::{Camera3D, Object3D, Scene3D};

const GROUND: usize = 0;
const CRATE: usize = 1;
const PILLAR: usize = 2;
const TRUNK: usize = 3;
const LEAVES: usize = 4;
const TORSO: usize = 5;
const HEAD: usize = 6;
const LEG: usize = 7;
const ARM: usize = 8;

const GRASS: usize = 0;
const PLANKS: usize = 1;
const STONE: usize = 2;
const SKIN: usize = 3;
const BARK: usize = 4;
const FOLIAGE: usize = 5;
const CLOTH: usize = 6;

/// Camera used when the sandbox opens: behind the arena, looking at the middle.
#[must_use]
pub fn default_camera() -> Camera3D {
    Camera3D {
        position: Vec3::new(0.0, 4.5, -13.0),
        yaw: 0.0,
        pitch: -0.2,
        focal: 1.45,
    }
}

fn object(
    name: &str,
    mesh: usize,
    texture: Option<usize>,
    tint: [f32; 3],
    position: Vec3,
) -> Object3D {
    Object3D {
        name: name.to_owned(),
        mesh,
        texture,
        tint,
        position,
        yaw: 0.0,
        pitch: 0.0,
        scale: Vec3::new(1.0, 1.0, 1.0),
    }
}

/// Builds the sandbox at a point in time (seconds). Same time, same scene.
#[must_use]
pub fn sandbox_scene(time: f32) -> Scene3D {
    let meshes = vec![
        Mesh::ground(96.0, 24, 48.0),
        Mesh::cuboid(Vec3::new(1.2, 1.2, 1.2)),
        Mesh::frustum(0.5, 0.42, 3.4, 8),
        Mesh::frustum(0.22, 0.16, 1.4, 6),
        Mesh::frustum(1.2, 0.0, 2.8, 7),
        Mesh::cuboid(Vec3::new(0.6, 0.8, 0.36)),
        Mesh::cuboid(Vec3::new(0.42, 0.42, 0.42)),
        Mesh::cuboid_from(Vec3::new(-0.12, -0.8, -0.12), Vec3::new(0.24, 0.8, 0.24)),
        Mesh::cuboid_from(Vec3::new(-0.1, -0.7, -0.1), Vec3::new(0.2, 0.7, 0.2)),
    ];
    let textures = vec![
        Texture::noise(16, [40, 90, 30], [90, 150, 50], 1),
        Texture::planks(16, [190, 140, 80]),
        Texture::noise(16, [110, 110, 120], [170, 170, 180], 2),
        Texture::noise(8, [200, 150, 120], [235, 190, 150], 3),
        Texture::noise(8, [70, 45, 25], [110, 75, 40], 4),
        Texture::noise(8, [30, 100, 40], [70, 160, 60], 5),
        Texture::checker(8, 4, [200, 60, 50], [230, 90, 70]),
    ];
    let white = [1.0, 1.0, 1.0];
    let mut objects = vec![object("Chão", GROUND, Some(GRASS), white, Vec3::default())];

    for index in 0..6_u8 {
        let angle = f32::from(index) * PI / 3.0;
        let (s, c) = sin_cos(angle);
        let mut crate_object = object(
            &format!("Caixa {}", index + 1),
            CRATE,
            Some(PLANKS),
            white,
            Vec3::new(c * 7.0, 0.0, s * 7.0),
        );
        crate_object.yaw = time * 0.5 + angle;
        objects.push(crate_object);
        if index % 2 == 0 {
            let mut top = object(
                &format!("Caixa {} (cima)", index + 1),
                CRATE,
                Some(PLANKS),
                [0.9, 0.9, 1.0],
                Vec3::new(c * 7.0, 1.2, s * 7.0),
            );
            top.yaw = angle + 0.4;
            objects.push(top);
        }
    }
    for (index, (x, z)) in [(-10.0, -10.0), (10.0, -10.0), (-10.0, 10.0), (10.0, 10.0)]
        .into_iter()
        .enumerate()
    {
        objects.push(object(
            &format!("Pilar {}", index + 1),
            PILLAR,
            Some(STONE),
            white,
            Vec3::new(x, 0.0, z),
        ));
    }
    for index in 0..14_u32 {
        let angle = index as f32 * 0.9 + 0.3;
        let (s, c) = sin_cos(angle);
        let radius = 13.0 + (index % 4) as f32 * 2.2;
        let base = Vec3::new(c * radius, 0.0, s * radius);
        objects.push(object(
            &format!("Tronco {}", index + 1),
            TRUNK,
            Some(BARK),
            white,
            base,
        ));
        objects.push(object(
            &format!("Copa {}", index + 1),
            LEAVES,
            Some(FOLIAGE),
            white,
            base + Vec3::new(0.0, 1.2, 0.0),
        ));
    }

    let walk_angle = time * 0.6;
    let (s, c) = sin_cos(walk_angle);
    let origin = Vec3::new(c * 4.0, 0.0, s * 4.0);
    let yaw = -walk_angle;
    let (swing, _) = sin_cos(time * 5.0);
    let part =
        |name: &str, mesh: usize, texture: usize, tint: [f32; 3], offset: Vec3, pitch: f32| {
            let mut p = object(
                name,
                mesh,
                Some(texture),
                tint,
                origin + rotate_y(offset, yaw),
            );
            p.yaw = yaw;
            p.pitch = pitch;
            p
        };
    objects.push(part(
        "Personagem: torso",
        TORSO,
        CLOTH,
        white,
        Vec3::new(0.0, 0.9, 0.0),
        0.0,
    ));
    objects.push(part(
        "Personagem: cabeça",
        HEAD,
        SKIN,
        white,
        Vec3::new(0.0, 1.72, 0.0),
        0.0,
    ));
    objects.push(part(
        "Personagem: perna E",
        LEG,
        CLOTH,
        [0.4, 0.4, 0.8],
        Vec3::new(-0.15, 0.9, 0.0),
        swing * 0.7,
    ));
    objects.push(part(
        "Personagem: perna D",
        LEG,
        CLOTH,
        [0.4, 0.4, 0.8],
        Vec3::new(0.15, 0.9, 0.0),
        -swing * 0.7,
    ));
    objects.push(part(
        "Personagem: braço E",
        ARM,
        SKIN,
        white,
        Vec3::new(-0.4, 1.62, 0.0),
        -swing * 0.6,
    ));
    objects.push(part(
        "Personagem: braço D",
        ARM,
        SKIN,
        white,
        Vec3::new(0.4, 1.62, 0.0),
        swing * 0.6,
    ));

    Scene3D {
        meshes,
        textures,
        objects,
        sky_top: [90, 120, 200],
        sky_horizon: [250, 190, 150],
    }
}
