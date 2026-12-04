//! Top-down 2D view of a scene.
//!
//! World X points right and world Y points up, in millimetres. Every entity with
//! a transform is drawn as a one-metre square. Yaw is not drawn yet. Everything
//! is integer math, so the output is identical on every platform.

use redsun_core::StableId;
use redsun_core::scene::SceneRuntime;

use crate::RenderError;
use crate::drawlist::DrawList;
use crate::framebuffer::{Framebuffer, Rgba};
use crate::renderer::{Renderer, SoftwareRenderer};

/// Edge length of the square drawn for each entity, in millimetres.
pub const ENTITY_SIZE_MM: i64 = 1_000;
/// Spacing of the background grid, in millimetres.
pub const GRID_SPACING_MM: i64 = 1_000;
/// Smallest grid spacing, in pixels, at which grid lines are still drawn.
const MIN_GRID_PIXELS: i64 = 8;
/// Margin kept free around fitted content, in pixels.
const FIT_MARGIN_PIXELS: i64 = 16;

const BACKGROUND: Rgba = Rgba::opaque(24, 26, 32);
const GRID: Rgba = Rgba::opaque(40, 43, 52);
const AXIS: Rgba = Rgba::opaque(70, 76, 92);
const PALETTE: [Rgba; 8] = [
    Rgba::opaque(230, 80, 70),
    Rgba::opaque(240, 160, 50),
    Rgba::opaque(235, 215, 70),
    Rgba::opaque(90, 195, 100),
    Rgba::opaque(70, 200, 200),
    Rgba::opaque(80, 140, 235),
    Rgba::opaque(160, 110, 230),
    Rgba::opaque(225, 110, 190),
];

/// A top-down orthographic camera.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Camera2D {
    /// World X at the image centre, in millimetres.
    pub center_x_mm: i32,
    /// World Y at the image centre, in millimetres.
    pub center_y_mm: i32,
    /// Millimetres covered by one pixel; zero is treated as one.
    pub mm_per_pixel: u32,
}

impl Camera2D {
    /// Chooses a camera that shows every transformed entity of the scene.
    #[must_use]
    pub fn fit(scene: &SceneRuntime, width: u32, height: u32) -> Self {
        let mut bounds: Option<(i64, i64, i64, i64)> = None;
        for (_, transform) in scene.transforms().iter() {
            let (x, y) = (i64::from(transform.x_mm), i64::from(transform.y_mm));
            bounds = Some(match bounds {
                None => (x, y, x, y),
                Some((min_x, min_y, max_x, max_y)) => {
                    (min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y))
                }
            });
        }
        let Some((min_x, min_y, max_x, max_y)) = bounds else {
            return Self {
                center_x_mm: 0,
                center_y_mm: 0,
                mm_per_pixel: 10,
            };
        };
        let span = (max_x - min_x).max(max_y - min_y) + 2 * ENTITY_SIZE_MM;
        let usable = (i64::from(width.min(height)) - 2 * FIT_MARGIN_PIXELS).max(1);
        let mm_per_pixel = (span + usable - 1) / usable;
        Self {
            center_x_mm: saturating_i32((min_x + max_x) / 2),
            center_y_mm: saturating_i32((min_y + max_y) / 2),
            mm_per_pixel: u32::try_from(mm_per_pixel.max(1)).unwrap_or(u32::MAX),
        }
    }
}

/// What a render call drew.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RenderReport {
    /// Entities drawn as squares.
    pub drawn: usize,
    /// Entities that have no transform and were not drawn.
    pub without_transform: usize,
}

fn saturating_i32(value: i64) -> i32 {
    i32::try_from(value.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0)
}

fn entity_color(id: StableId) -> Rgba {
    let value = id.as_u128();
    let index = u8::try_from((value ^ (value >> 64)) % 8).unwrap_or(0);
    PALETTE[usize::from(index)]
}

fn darken(color: Rgba) -> Rgba {
    Rgba::opaque(color.r / 2, color.g / 2, color.b / 2)
}

/// Describes how to draw a scene as a backend-neutral frame.
///
/// Entities are drawn in ascending Z, then ascending ID, so later ones cover
/// earlier ones.
///
/// # Errors
///
/// Returns [`RenderError::InvalidDimensions`] for an unsupported image size.
pub fn build_draw_list(
    scene: &SceneRuntime,
    camera: &Camera2D,
    width: u32,
    height: u32,
) -> Result<(DrawList, RenderReport), RenderError> {
    let mut list = DrawList::new(width, height, BACKGROUND)?;
    let view = View {
        half_width: i64::from(width / 2),
        half_height: i64::from(height / 2),
        center_x: i64::from(camera.center_x_mm),
        center_y: i64::from(camera.center_y_mm),
        mm_per_pixel: i64::from(camera.mm_per_pixel.max(1)),
    };
    draw_grid(&mut list, &view);

    let mut items = Vec::new();
    let mut without_transform = 0;
    for id in scene.entities().iter() {
        match scene.transforms().get(id) {
            Some(transform) => items.push((transform.z_mm, id, *transform)),
            None => without_transform += 1,
        }
    }
    items.sort_by_key(|(z, id, _)| (*z, *id));

    let half = (ENTITY_SIZE_MM / 2 / view.mm_per_pixel).max(1);
    for (_, id, transform) in &items {
        let (px, py) = view.to_pixel(i64::from(transform.x_mm), i64::from(transform.y_mm));
        let color = entity_color(*id);
        list.push_rect(px - half, py - half, px + half, py + half, darken(color));
        if half >= 3 {
            list.push_rect(
                px - half + 1,
                py - half + 1,
                px + half - 1,
                py + half - 1,
                color,
            );
        }
    }
    Ok((
        list,
        RenderReport {
            drawn: items.len(),
            without_transform,
        },
    ))
}

/// Renders a scene to a new image with the software backend.
///
/// # Errors
///
/// Returns [`RenderError::InvalidDimensions`] for an unsupported image size.
pub fn render_scene(
    scene: &SceneRuntime,
    camera: &Camera2D,
    width: u32,
    height: u32,
) -> Result<(Framebuffer, RenderReport), RenderError> {
    let (list, report) = build_draw_list(scene, camera, width, height)?;
    Ok((SoftwareRenderer.render(&list)?, report))
}

struct View {
    half_width: i64,
    half_height: i64,
    center_x: i64,
    center_y: i64,
    mm_per_pixel: i64,
}

impl View {
    fn column(&self, x_mm: i64) -> i64 {
        self.half_width + (x_mm - self.center_x).div_euclid(self.mm_per_pixel)
    }

    fn row(&self, y_mm: i64) -> i64 {
        self.half_height - (y_mm - self.center_y).div_euclid(self.mm_per_pixel)
    }

    fn to_pixel(&self, x_mm: i64, y_mm: i64) -> (i64, i64) {
        (self.column(x_mm), self.row(y_mm))
    }
}

fn draw_grid(list: &mut DrawList, view: &View) {
    if GRID_SPACING_MM / view.mm_per_pixel < MIN_GRID_PIXELS {
        return;
    }
    let width = i64::from(list.width());
    let height = i64::from(list.height());
    let x_first =
        (view.center_x - (view.half_width + 1) * view.mm_per_pixel).div_euclid(GRID_SPACING_MM);
    let x_last =
        (view.center_x + (view.half_width + 1) * view.mm_per_pixel).div_euclid(GRID_SPACING_MM) + 1;
    for line in x_first..=x_last {
        let column = view.column(line * GRID_SPACING_MM);
        let color = if line == 0 { AXIS } else { GRID };
        list.push_rect(column, 0, column + 1, height, color);
    }
    let y_first =
        (view.center_y - (view.half_height + 1) * view.mm_per_pixel).div_euclid(GRID_SPACING_MM);
    let y_last = (view.center_y + (view.half_height + 1) * view.mm_per_pixel)
        .div_euclid(GRID_SPACING_MM)
        + 1;
    for line in y_first..=y_last {
        let row = view.row(line * GRID_SPACING_MM);
        let color = if line == 0 { AXIS } else { GRID };
        list.push_rect(0, row, width, row + 1, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use redsun_core::scene::SceneDocument;

    type Placement = (u128, Option<(i32, i32, i32)>);

    fn scene(entities: &[Placement]) -> SceneRuntime {
        let entities = entities
            .iter()
            .map(|(id, position)| {
                let transform = position.map_or(String::new(), |(x, y, z)| {
                    format!(r#","transform":{{"x_mm":{x},"y_mm":{y},"z_mm":{z},"yaw_mdeg":0}}"#)
                });
                format!(
                    r#"{{"id":"{}","name":"e{id}"{transform}}}"#,
                    StableId::from_u128(*id)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let json = format!(
            r#"{{"format_version":1,"scene_id":"{}","name":"t","entities":[{entities}],"resources":[],"relations":[]}}"#,
            StableId::from_u128(900)
        );
        SceneDocument::parse_json(&json)
            .unwrap()
            .into_runtime()
            .unwrap()
    }

    #[test]
    fn an_entity_is_drawn_at_the_image_centre() {
        let scene = scene(&[(1, Some((0, 0, 0)))]);
        let camera = Camera2D {
            center_x_mm: 0,
            center_y_mm: 0,
            mm_per_pixel: 50,
        };
        let (image, report) = render_scene(&scene, &camera, 64, 64).unwrap();
        assert_eq!(
            report,
            RenderReport {
                drawn: 1,
                without_transform: 0
            }
        );
        assert_eq!(
            image.pixel(32, 32),
            Some(entity_color(StableId::from_u128(1)))
        );
        assert_eq!(image.pixel(0, 0), Some(BACKGROUND));
    }

    #[test]
    fn world_y_points_up_the_image() {
        let scene = scene(&[(1, Some((0, 400, 0)))]);
        let camera = Camera2D {
            center_x_mm: 0,
            center_y_mm: 0,
            mm_per_pixel: 10,
        };
        let (image, _) = render_scene(&scene, &camera, 128, 128).unwrap();
        let color = entity_color(StableId::from_u128(1));
        assert_eq!(image.pixel(64, 64 - 40), Some(color));
        assert_ne!(image.pixel(64, 64 + 40), Some(color));
    }

    #[test]
    fn higher_z_covers_lower_z_whatever_the_ids() {
        let scene = scene(&[(1, Some((0, 0, 5))), (2, Some((0, 0, 1)))]);
        let camera = Camera2D {
            center_x_mm: 0,
            center_y_mm: 0,
            mm_per_pixel: 10,
        };
        let (image, _) = render_scene(&scene, &camera, 64, 64).unwrap();
        assert_eq!(
            image.pixel(32, 32),
            Some(entity_color(StableId::from_u128(1)))
        );
    }

    #[test]
    fn entities_without_a_transform_are_counted_not_drawn() {
        let scene = scene(&[(1, None), (2, Some((0, 0, 0)))]);
        let camera = Camera2D::fit(&scene, 64, 64);
        let (_, report) = render_scene(&scene, &camera, 64, 64).unwrap();
        assert_eq!(
            report,
            RenderReport {
                drawn: 1,
                without_transform: 1
            }
        );
    }

    #[test]
    fn fit_keeps_every_entity_inside_the_image() {
        let scene = scene(&[
            (1, Some((-9_000, -4_000, 0))),
            (2, Some((12_000, 7_000, 0))),
        ]);
        let camera = Camera2D::fit(&scene, 100, 100);
        let (image, report) = render_scene(&scene, &camera, 100, 100).unwrap();
        assert_eq!(report.drawn, 2);
        for id in [1, 2] {
            let color = entity_color(StableId::from_u128(id));
            let outline = darken(color);
            assert!(
                image.pixels().chunks_exact(4).any(|p| {
                    p == [color.r, color.g, color.b, 255]
                        || p == [outline.r, outline.g, outline.b, 255]
                }),
                "entity {id} missing"
            );
        }
    }

    #[test]
    fn an_empty_scene_renders_a_background() {
        let scene = scene(&[]);
        let camera = Camera2D::fit(&scene, 32, 32);
        let (image, report) = render_scene(&scene, &camera, 32, 32).unwrap();
        assert_eq!(report.drawn, 0);
        assert_eq!(image.pixel(1, 1), Some(BACKGROUND));
    }

    #[test]
    fn invalid_sizes_are_rejected() {
        let scene = scene(&[]);
        let camera = Camera2D::fit(&scene, 32, 32);
        assert!(render_scene(&scene, &camera, 0, 32).is_err());
    }
}
