//! Checks the GPU backend against the deterministic software reference.
//!
//! These tests need a graphics adapter. Without one they print `SKIPPED` and
//! pass, unless `REDSUN_REQUIRE_GPU` is set, in which case they fail. Run with
//! `cargo test -p redsun-gfx-wgpu -- --nocapture` to see the measurements.

use std::path::Path;

use redsun_core::project_io::load_project;
use redsun_core::scene::TransformIntegrationSystem;
use redsun_core::simulation::FixedScheduler;
use redsun_gfx_wgpu::WgpuRenderer;
use redsun_render::diff::{compare, diff_image};
use redsun_render::drawlist::DrawList;
use redsun_render::framebuffer::{Framebuffer, Rgba};
use redsun_render::png;
use redsun_render::renderer::{Renderer, SoftwareRenderer};
use redsun_render::scene2d::{Camera2D, build_draw_list};

fn gpu() -> Option<WgpuRenderer> {
    match WgpuRenderer::new() {
        Ok(renderer) => {
            eprintln!("using {}", renderer.description());
            Some(renderer)
        }
        Err(error) => {
            assert!(
                std::env::var_os("REDSUN_REQUIRE_GPU").is_none(),
                "REDSUN_REQUIRE_GPU is set but no GPU is usable: {error}"
            );
            eprintln!("SKIPPED: no usable GPU adapter: {error}");
            None
        }
    }
}

fn save(name: &str, image: &Framebuffer) -> String {
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, png::encode(image).unwrap()).unwrap();
    path.display().to_string()
}

/// Expected to be pixel-exact; small differences are tolerated and reported.
fn assert_close(name: &str, list: &DrawList, gpu: &mut WgpuRenderer) {
    let software = SoftwareRenderer.render(list).unwrap();
    let hardware = gpu.render(list).unwrap();
    let diff = compare(&software, &hardware).unwrap();
    eprintln!(
        "{name}: {} of {} pixels differ, max channel delta {}{}",
        diff.differing_pixels,
        diff.pixels,
        diff.max_channel_delta,
        if diff.is_exact() { " (exact)" } else { "" }
    );
    let within = diff.max_channel_delta <= 2 && diff.differing_pixels * 200 <= diff.pixels;
    if !within {
        eprintln!(
            "FAILED {name}; images saved:\n  {}\n  {}\n  {}",
            save(&format!("redsun-{name}-software.png"), &software),
            save(&format!("redsun-{name}-gpu.png"), &hardware),
            save(
                &format!("redsun-{name}-diff.png"),
                &diff_image(&software, &hardware).unwrap()
            ),
        );
    }
    assert!(within, "{name}: GPU output differs too much from software");
}

#[test]
fn clear_only_frame_matches() {
    let Some(mut gpu) = gpu() else { return };
    let list = DrawList::new(37, 23, Rgba::opaque(24, 26, 32)).unwrap();
    assert_close("clear-only", &list, &mut gpu);
}

#[test]
fn awkward_sizes_and_overlaps_match() {
    let Some(mut gpu) = gpu() else { return };
    // 101 pixels wide is not a multiple of the GPU's 256-byte row alignment.
    let mut list = DrawList::new(101, 77, Rgba::opaque(10, 20, 30)).unwrap();
    list.push_rect(3, 5, 60, 40, Rgba::opaque(200, 40, 40));
    list.push_rect(20, 20, 90, 70, Rgba::opaque(40, 200, 40));
    list.push_rect(0, 0, 101, 1, Rgba::opaque(255, 255, 255));
    list.push_rect(50, 0, 51, 77, Rgba::opaque(255, 255, 0));
    list.push_rect(99, 75, 101, 77, Rgba::opaque(0, 0, 255));
    assert_close("awkward", &list, &mut gpu);
}

fn demo_list(ticks: u64, size: u32) -> DrawList {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/render-demo");
    let mut project = load_project(&project).unwrap();
    let (_, scene) = project.scenes_mut().next().unwrap();
    let mut scheduler = FixedScheduler::new(16_666, 0).unwrap();
    scheduler
        .add_system(10, "transform-integration", TransformIntegrationSystem)
        .unwrap();
    for _ in 0..ticks {
        scheduler.tick(scene);
    }
    let camera = Camera2D::fit(scene, size, size);
    build_draw_list(scene, &camera, size, size).unwrap().0
}

#[test]
fn the_demo_scene_matches_at_several_sizes() {
    let Some(mut gpu) = gpu() else { return };
    for (ticks, size) in [(0, 256), (60, 256), (60, 129), (0, 1024)] {
        assert_close(
            &format!("demo-{ticks}-{size}"),
            &demo_list(ticks, size),
            &mut gpu,
        );
    }
}
