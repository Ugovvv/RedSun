//! Scene description and the retro software rasterizer.

use super::math::{Vec3, rotate_x, rotate_y, sin_cos};
use super::mesh::{Mesh, Texture};
use super::style::RetroStyle;
use crate::RenderError;
use crate::framebuffer::{Framebuffer, MAX_DIMENSION};

const NEAR: f32 = 0.1;
const AMBIENT: f32 = 0.5;
const DIFFUSE: f32 = 0.6;
/// Whether front faces have positive screen-space area (see the `cube_faces_are_visible` test).
const FRONT_AREA_POSITIVE: bool = false;
const BAYER: [[f32; 4]; 4] = [
    [0.0, 8.0, 2.0, 10.0],
    [12.0, 4.0, 14.0, 6.0],
    [3.0, 11.0, 1.0, 9.0],
    [15.0, 7.0, 13.0, 5.0],
];

/// One placed instance of a mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct Object3D {
    /// Name shown in the outliner.
    pub name: String,
    /// Index into [`Scene3D::meshes`].
    pub mesh: usize,
    /// Index into [`Scene3D::textures`], if textured.
    pub texture: Option<usize>,
    /// Colour multiplier.
    pub tint: [f32; 3],
    /// World position.
    pub position: Vec3,
    /// Rotation around Y, radians.
    pub yaw: f32,
    /// Rotation around X, radians, applied before yaw.
    pub pitch: f32,
    /// Scale per axis, applied first.
    pub scale: Vec3,
}

/// Meshes, textures and placed objects.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene3D {
    /// Shared meshes.
    pub meshes: Vec<Mesh>,
    /// Shared textures.
    pub textures: Vec<Texture>,
    /// Objects to draw.
    pub objects: Vec<Object3D>,
    /// Sky colour at the top of the image.
    pub sky_top: [u8; 3],
    /// Sky colour at the horizon; also the fog colour.
    pub sky_horizon: [u8; 3],
}

/// Fly camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera3D {
    /// World position.
    pub position: Vec3,
    /// Heading around Y, radians; zero looks along +Z.
    pub yaw: f32,
    /// Elevation, radians; positive looks up.
    pub pitch: f32,
    /// Focal length: 1 / tan(half vertical field of view).
    pub focal: f32,
}

impl Camera3D {
    fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let (sy, cy) = sin_cos(self.yaw);
        let (sp, cp) = sin_cos(self.pitch);
        let forward = Vec3::new(sy * cp, sp, cy * cp);
        let right = Vec3::new(cy, 0.0, -sy);
        (right, forward.cross(right), forward)
    }

    /// Moves along the viewing direction projected on the ground, and sideways.
    pub fn walk(&mut self, forward: f32, right: f32, up: f32) {
        let (sy, cy) = sin_cos(self.yaw);
        self.position = self.position
            + Vec3::new(sy, 0.0, cy) * forward
            + Vec3::new(cy, 0.0, -sy) * right
            + Vec3::new(0.0, up, 0.0);
    }
}

#[derive(Clone, Copy)]
struct ClipVertex {
    x: f32,
    y: f32,
    w: f32,
    uv: [f32; 2],
    color: [f32; 3],
}

impl ClipVertex {
    fn lerp(self, other: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            x: mix(self.x, other.x),
            y: mix(self.y, other.y),
            w: mix(self.w, other.w),
            uv: [mix(self.uv[0], other.uv[0]), mix(self.uv[1], other.uv[1])],
            color: [
                mix(self.color[0], other.color[0]),
                mix(self.color[1], other.color[1]),
                mix(self.color[2], other.color[2]),
            ],
        }
    }
}

struct Target {
    width: usize,
    height: usize,
    color: Vec<[f32; 3]>,
    depth: Vec<f32>,
}

fn clip_near(triangle: [ClipVertex; 3]) -> Vec<ClipVertex> {
    let mut polygon = Vec::with_capacity(4);
    for i in 0..3 {
        let (a, b) = (triangle[i], triangle[(i + 1) % 3]);
        let (a_in, b_in) = (a.w >= NEAR, b.w >= NEAR);
        if a_in {
            polygon.push(a);
        }
        if a_in != b_in {
            polygon.push(a.lerp(b, (NEAR - a.w) / (b.w - a.w)));
        }
    }
    polygon
}

fn draw_triangle(
    target: &mut Target,
    style: &RetroStyle,
    texture: Option<&Texture>,
    fog_color: [f32; 3],
    t: [ClipVertex; 3],
) {
    let (width, height) = (target.width as f32, target.height as f32);
    let project = |v: ClipVertex| {
        let mut sx = (v.x / v.w * 0.5 + 0.5) * width;
        let mut sy = (0.5 - v.y / v.w * 0.5) * height;
        if style.vertex_snap {
            sx = (sx + 0.5).floor();
            sy = (sy + 0.5).floor();
        }
        (sx, sy, 1.0 / v.w)
    };
    let p = [project(t[0]), project(t[1]), project(t[2])];
    let edge = |a: (f32, f32, f32), b: (f32, f32, f32), x: f32, y: f32| {
        (x - a.0) * (b.1 - a.1) - (y - a.1) * (b.0 - a.0)
    };
    let area = edge(p[0], p[1], p[2].0, p[2].1);
    if area == 0.0 || (area > 0.0) != FRONT_AREA_POSITIVE {
        return;
    }
    let min_x = p
        .iter()
        .map(|v| v.0)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as usize;
    let max_x = (p
        .iter()
        .map(|v| v.0)
        .fold(f32::MIN, f32::max)
        .ceil()
        .min(width - 1.0))
    .max(0.0) as usize;
    let min_y = p
        .iter()
        .map(|v| v.1)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as usize;
    let max_y = (p
        .iter()
        .map(|v| v.1)
        .fold(f32::MIN, f32::max)
        .ceil()
        .min(height - 1.0))
    .max(0.0) as usize;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let l0 = edge(p[1], p[2], px, py) / area;
            let l1 = edge(p[2], p[0], px, py) / area;
            let l2 = edge(p[0], p[1], px, py) / area;
            if l0 < 0.0 || l1 < 0.0 || l2 < 0.0 {
                continue;
            }
            let inv_w = l0 * p[0].2 + l1 * p[1].2 + l2 * p[2].2;
            let index = y * target.width + x;
            if inv_w <= target.depth[index] {
                continue;
            }
            let mut rgb = [255.0; 3];
            if let Some(texture) = texture {
                let (u, v) = if style.affine_textures {
                    (
                        l0 * t[0].uv[0] + l1 * t[1].uv[0] + l2 * t[2].uv[0],
                        l0 * t[0].uv[1] + l1 * t[1].uv[1] + l2 * t[2].uv[1],
                    )
                } else {
                    (
                        (l0 * t[0].uv[0] * p[0].2
                            + l1 * t[1].uv[0] * p[1].2
                            + l2 * t[2].uv[0] * p[2].2)
                            / inv_w,
                        (l0 * t[0].uv[1] * p[0].2
                            + l1 * t[1].uv[1] * p[1].2
                            + l2 * t[2].uv[1] * p[2].2)
                            / inv_w,
                    )
                };
                rgb = if style.bilinear_textures {
                    texture.bilinear(u, v)
                } else {
                    texture.nearest(u, v)
                };
            }
            let fog = if style.fog {
                (((1.0 / inv_w) - style.fog_near) / (style.fog_far - style.fog_near))
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            for channel in 0..3 {
                let lit = rgb[channel]
                    * (l0 * t[0].color[channel]
                        + l1 * t[1].color[channel]
                        + l2 * t[2].color[channel]);
                target.color[index][channel] = lit + (fog_color[channel] - lit) * fog;
            }
            target.depth[index] = inv_w;
        }
    }
}

fn quantize(value: f32, bits: u8, threshold: f32) -> f32 {
    let levels = f32::from((1_u16 << bits.clamp(1, 8)) - 1);
    let step = 255.0 / levels;
    (((value + threshold * step) / step)
        .floor()
        .clamp(0.0, levels))
        * step
}

/// Renders a scene with the given look and returns an image of `out_width` x `out_height`.
///
/// # Errors
///
/// Returns [`RenderError::InvalidDimensions`] for a zero or oversized output or internal size.
pub fn render_3d(
    scene: &Scene3D,
    camera: &Camera3D,
    style: &RetroStyle,
    out_width: u32,
    out_height: u32,
) -> Result<Framebuffer, RenderError> {
    let (iw, ih) = (style.internal_width, style.internal_height);
    for (w, h) in [(iw, ih), (out_width, out_height)] {
        if w == 0 || h == 0 || w > MAX_DIMENSION || h > MAX_DIMENSION {
            return Err(RenderError::InvalidDimensions {
                width: w,
                height: h,
            });
        }
    }
    let mut target = Target {
        width: iw as usize,
        height: ih as usize,
        color: vec![[0.0; 3]; (iw * ih) as usize],
        depth: vec![0.0; (iw * ih) as usize],
    };
    let sky = |c: [u8; 3]| [f32::from(c[0]), f32::from(c[1]), f32::from(c[2])];
    let (top, horizon) = (sky(scene.sky_top), sky(scene.sky_horizon));
    for y in 0..target.height {
        let t = (y as f32 / target.height as f32 * 1.6).min(1.0);
        let row = [
            top[0] + (horizon[0] - top[0]) * t,
            top[1] + (horizon[1] - top[1]) * t,
            top[2] + (horizon[2] - top[2]) * t,
        ];
        target.color[y * target.width..(y + 1) * target.width].fill(row);
    }

    let (right, up, forward) = camera.basis();
    let aspect = iw as f32 / ih as f32;
    let light = Vec3::new(-0.4, 0.8, -0.35).normalized();
    for object in &scene.objects {
        let mesh = &scene.meshes[object.mesh];
        let texture = object.texture.map(|i| &scene.textures[i]);
        let clip: Vec<ClipVertex> = mesh
            .vertices
            .iter()
            .map(|vertex| {
                let local = Vec3::new(
                    vertex.position.x * object.scale.x,
                    vertex.position.y * object.scale.y,
                    vertex.position.z * object.scale.z,
                );
                let world = object.position + rotate_y(rotate_x(local, object.pitch), object.yaw);
                let normal = rotate_y(rotate_x(vertex.normal, object.pitch), object.yaw);
                let lit = AMBIENT + DIFFUSE * normal.dot(light).max(0.0);
                let d = world - camera.position;
                ClipVertex {
                    x: d.dot(right) * camera.focal / aspect,
                    y: d.dot(up) * camera.focal,
                    w: d.dot(forward),
                    uv: vertex.uv,
                    color: [
                        object.tint[0] * lit,
                        object.tint[1] * lit,
                        object.tint[2] * lit,
                    ],
                }
            })
            .collect();
        for triangle in &mesh.triangles {
            let corners = [
                clip[triangle[0] as usize],
                clip[triangle[1] as usize],
                clip[triangle[2] as usize],
            ];
            if corners.iter().all(|c| c.w < NEAR) {
                continue;
            }
            let polygon = clip_near(corners);
            for i in 1..polygon.len().saturating_sub(1) {
                draw_triangle(
                    &mut target,
                    style,
                    texture,
                    horizon,
                    [polygon[0], polygon[i], polygon[i + 1]],
                );
            }
        }
    }

    let mut internal = vec![[0.0_f32; 3]; target.color.len()];
    for (index, pixel) in target.color.iter().enumerate() {
        let (x, y) = (index % target.width, index / target.width);
        let threshold = if style.dither {
            BAYER[y % 4][x % 4] / 16.0 - 0.5
        } else {
            0.0
        };
        internal[index] = if let Some(palette) = style.palette {
            let luma = (0.299 * pixel[0] + 0.587 * pixel[1] + 0.114 * pixel[2]) / 255.0;
            let shade = ((luma + threshold * 0.25) * 4.0).floor().clamp(0.0, 3.0) as usize;
            let c = palette[shade];
            [f32::from(c[0]), f32::from(c[1]), f32::from(c[2])]
        } else {
            [
                quantize(pixel[0], style.color_bits, threshold),
                quantize(pixel[1], style.color_bits, threshold),
                quantize(pixel[2], style.color_bits, threshold),
            ]
        };
    }
    upscale(
        &internal,
        (target.width, target.height),
        style,
        out_width,
        out_height,
    )
}

fn upscale(
    internal: &[[f32; 3]],
    (iw, ih): (usize, usize),
    style: &RetroStyle,
    out_width: u32,
    out_height: u32,
) -> Result<Framebuffer, RenderError> {
    let mut image = Framebuffer::new(out_width, out_height)?;
    let at = |x: i64, y: i64| {
        internal[y.clamp(0, ih as i64 - 1) as usize * iw + x.clamp(0, iw as i64 - 1) as usize]
    };
    let mut bytes = Vec::with_capacity((out_width * out_height * 4) as usize);
    for oy in 0..out_height {
        for ox in 0..out_width {
            let (mut u, mut v) = (
                (ox as f32 + 0.5) / out_width as f32,
                (oy as f32 + 0.5) / out_height as f32,
            );
            let (mut cu, mut cv) = ((u - 0.5) * 2.0, (v - 0.5) * 2.0);
            if style.curvature > 0.0 {
                cu *= 1.0 + style.curvature * cv * cv;
                cv *= 1.0 + style.curvature * cu * cu;
                if cu.abs() > 1.0 || cv.abs() > 1.0 {
                    bytes.extend_from_slice(&[0, 0, 0, 255]);
                    continue;
                }
                u = cu * 0.5 + 0.5;
                v = cv * 0.5 + 0.5;
            }
            let (sx, sy) = (u * iw as f32, v * ih as f32);
            let mut rgb = if style.bilinear_upscale {
                let (fx, fy) = (sx - 0.5, sy - 0.5);
                let (x0, y0) = (fx.floor(), fy.floor());
                let (tx, ty) = (fx - x0, fy - y0);
                let (a, b, c, d) = (
                    at(x0 as i64, y0 as i64),
                    at(x0 as i64 + 1, y0 as i64),
                    at(x0 as i64, y0 as i64 + 1),
                    at(x0 as i64 + 1, y0 as i64 + 1),
                );
                let mut out = [0.0; 3];
                for i in 0..3 {
                    let top = a[i] + (b[i] - a[i]) * tx;
                    let bottom = c[i] + (d[i] - c[i]) * tx;
                    out[i] = top + (bottom - top) * ty;
                }
                out
            } else {
                at(sx.floor() as i64, sy.floor() as i64)
            };
            if style.scanlines > 0.0 {
                let distance = ((sy - sy.floor()) - 0.5) * 2.0;
                let factor = 1.0 - style.scanlines * distance * distance;
                rgb = [rgb[0] * factor, rgb[1] * factor, rgb[2] * factor];
            }
            if style.mask > 0.0 {
                let triad = (ox % 3) as usize;
                for (channel, value) in rgb.iter_mut().enumerate() {
                    let keep = if channel == triad {
                        1.0
                    } else {
                        1.0 - style.mask
                    };
                    *value *= keep * (1.0 + style.mask * 0.33);
                }
            }
            if style.vignette > 0.0 {
                let factor = 1.0 - style.vignette * (cu * cu + cv * cv) * 0.5;
                rgb = [rgb[0] * factor, rgb[1] * factor, rgb[2] * factor];
            }
            let byte = |value: f32| (value + 0.5).floor().clamp(0.0, 255.0) as u8;
            bytes.extend_from_slice(&[byte(rgb[0]), byte(rgb[1]), byte(rgb[2]), 255]);
        }
    }
    image.copy_rows_from(&bytes, out_width as usize * 4, out_width as usize * 4);
    Ok(image)
}
