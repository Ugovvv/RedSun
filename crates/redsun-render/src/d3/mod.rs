//! Retro-styled 3D: meshes, a software rasterizer with console looks, and the sandbox world.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::needless_range_loop
)]

pub mod math;
pub mod mesh;
pub mod model;
pub mod raster;
pub mod sandbox;
pub mod style;

pub use raster::{Camera3D, Object3D, Scene3D, render_3d};
pub use sandbox::{default_camera, sandbox_scene};
pub use style::{RetroStyle, StylePreset};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framebuffer::Framebuffer;

    fn differs(a: &Framebuffer, b: &Framebuffer) -> bool {
        a.pixels() != b.pixels()
    }

    fn render(preset: StylePreset, time: f32) -> Framebuffer {
        render_3d(
            &sandbox_scene(time),
            &default_camera(),
            &RetroStyle::preset(preset),
            320,
            240,
        )
        .unwrap()
    }

    #[test]
    fn cube_faces_are_visible() {
        let mut scene = sandbox_scene(0.0);
        scene.objects.clear();
        scene.objects.push(Object3D {
            name: "c".into(),
            mesh: 1,
            texture: None,
            tint: [1.0, 0.0, 0.0],
            position: mathv(0.0, 0.0, 5.0),
            yaw: 0.3,
            pitch: 0.0,
            scale: mathv(1.0, 1.0, 1.0),
        });
        let camera = Camera3D {
            position: mathv(0.0, 0.6, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            focal: 1.4,
        };
        let style = RetroStyle::preset(StylePreset::Modern);
        let image = render_3d(&scene, &camera, &style, 64, 48).unwrap();
        let centre = image.pixel(32, 24).unwrap();
        assert!(
            centre.r > centre.g,
            "the red cube should cover the centre, got {centre:?}"
        );
    }

    fn mathv(x: f32, y: f32, z: f32) -> math::Vec3 {
        math::Vec3::new(x, y, z)
    }

    #[test]
    fn rendering_is_deterministic() {
        assert!(!differs(
            &render(StylePreset::Psx, 1.0),
            &render(StylePreset::Psx, 1.0)
        ));
    }

    #[test]
    fn time_moves_the_world() {
        assert!(differs(
            &render(StylePreset::Psx, 0.0),
            &render(StylePreset::Psx, 1.5)
        ));
    }

    #[test]
    fn every_preset_draws_something_distinct() {
        let images: Vec<_> = StylePreset::ALL.iter().map(|p| render(*p, 0.5)).collect();
        for (i, a) in images.iter().enumerate() {
            for b in &images[i + 1..] {
                assert!(differs(a, b));
            }
        }
    }

    #[test]
    fn gameboy_uses_only_its_four_greens() {
        let image = render(StylePreset::GameBoy, 0.5);
        let palette = RetroStyle::preset(StylePreset::GameBoy).palette.unwrap();
        for pixel in image.pixels().chunks_exact(4) {
            assert!(
                palette.iter().any(|c| c[..] == pixel[..3]),
                "off-palette pixel {pixel:?}"
            );
        }
    }

    #[test]
    fn psx_uses_at_most_32_levels_per_channel() {
        let image = render(StylePreset::Psx, 0.5);
        let mut levels = std::collections::BTreeSet::new();
        for pixel in image.pixels().chunks_exact(4) {
            levels.insert(pixel[0]);
        }
        assert!(levels.len() <= 32, "{} red levels", levels.len());
    }

    #[test]
    fn crt_curvature_blacks_out_the_corners() {
        let image = render(StylePreset::Crt, 0.5);
        let corner = image.pixel(0, 0).unwrap();
        assert_eq!((corner.r, corner.g, corner.b), (0, 0, 0));
    }

    #[test]
    fn oversized_output_is_rejected() {
        let result = render_3d(
            &sandbox_scene(0.0),
            &default_camera(),
            &RetroStyle::preset(StylePreset::Psx),
            0,
            10,
        );
        assert!(result.is_err());
    }

    #[test]
    fn objects_are_named_for_the_outliner() {
        let scene = sandbox_scene(0.0);
        assert!(scene.objects.len() > 30);
        assert!(
            scene
                .objects
                .iter()
                .any(|o| o.name.starts_with("Personagem"))
        );
    }
}
