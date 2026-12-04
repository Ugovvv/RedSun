//! Low-poly meshes and procedural textures.

use super::math::{PI, Vec3, sin_cos};

/// A mesh vertex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    /// Local position.
    pub position: Vec3,
    /// Local unit normal.
    pub normal: Vec3,
    /// Texture coordinates; one unit is one texture repeat.
    pub uv: [f32; 2],
}

/// Triangle mesh. Faces do not share vertices, so every face is flat-shaded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    /// Vertices.
    pub vertices: Vec<Vertex>,
    /// Triangles as vertex indices.
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh {
    fn quad(&mut self, corners: [Vec3; 4], uvs: [[f32; 2]; 4]) {
        let normal = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .normalized();
        self.polygon(&corners, &uvs, normal);
    }

    /// Adds a convex polygon (fan), wound to face `normal`.
    fn polygon(&mut self, corners: &[Vec3], uvs: &[[f32; 2]], normal: Vec3) {
        let first = u32::try_from(self.vertices.len()).unwrap_or(u32::MAX);
        for (corner, uv) in corners.iter().zip(uvs) {
            self.vertices.push(Vertex {
                position: *corner,
                normal,
                uv: *uv,
            });
        }
        for index in 1..u32::try_from(corners.len()).unwrap_or(0) - 1 {
            let geometric = (corners[index as usize] - corners[0])
                .cross(corners[index as usize + 1] - corners[0]);
            if geometric.dot(normal) >= 0.0 {
                self.triangles
                    .push([first, first + index, first + index + 1]);
            } else {
                self.triangles
                    .push([first, first + index + 1, first + index]);
            }
        }
    }

    /// Axis-aligned box centred on the origin, with each face textured once.
    #[must_use]
    pub fn cuboid(size: Vec3) -> Self {
        Self::cuboid_from(Vec3::new(-size.x, 0.0, -size.z) * 0.5, size)
    }

    /// Axis-aligned box with its minimum corner at `min`.
    #[must_use]
    pub fn cuboid_from(min: Vec3, size: Vec3) -> Self {
        let (a, b) = (min, min + size);
        let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let mut mesh = Self::default();
        let faces = [
            [
                p(a.x, a.y, b.z),
                p(b.x, a.y, b.z),
                p(b.x, b.y, b.z),
                p(a.x, b.y, b.z),
            ],
            [
                p(b.x, a.y, a.z),
                p(a.x, a.y, a.z),
                p(a.x, b.y, a.z),
                p(b.x, b.y, a.z),
            ],
            [
                p(a.x, a.y, a.z),
                p(a.x, a.y, b.z),
                p(a.x, b.y, b.z),
                p(a.x, b.y, a.z),
            ],
            [
                p(b.x, a.y, b.z),
                p(b.x, a.y, a.z),
                p(b.x, b.y, a.z),
                p(b.x, b.y, b.z),
            ],
            [
                p(a.x, b.y, b.z),
                p(b.x, b.y, b.z),
                p(b.x, b.y, a.z),
                p(a.x, b.y, a.z),
            ],
            [
                p(a.x, a.y, a.z),
                p(b.x, a.y, a.z),
                p(b.x, a.y, b.z),
                p(a.x, a.y, b.z),
            ],
        ];
        for face in faces {
            mesh.quad(face, uv);
        }
        mesh
    }

    /// Flat ground on Y = 0, `cells` x `cells` quads, `repeats` texture repeats across.
    /// Subdivision matters: it is what makes affine texture warping visible.
    #[must_use]
    pub fn ground(extent: f32, cells: u32, repeats: f32) -> Self {
        let mut mesh = Self::default();
        let step = extent / cells as f32;
        let uv_step = repeats / cells as f32;
        for row in 0..cells {
            for column in 0..cells {
                let (x0, z0) = (
                    -extent / 2.0 + column as f32 * step,
                    -extent / 2.0 + row as f32 * step,
                );
                let (u0, v0) = (column as f32 * uv_step, row as f32 * uv_step);
                let corners = [
                    Vec3::new(x0, 0.0, z0),
                    Vec3::new(x0, 0.0, z0 + step),
                    Vec3::new(x0 + step, 0.0, z0 + step),
                    Vec3::new(x0 + step, 0.0, z0),
                ];
                let uvs = [
                    [u0, v0],
                    [u0, v0 + uv_step],
                    [u0 + uv_step, v0 + uv_step],
                    [u0 + uv_step, v0],
                ];
                mesh.polygon(&corners, &uvs, Vec3::new(0.0, 1.0, 0.0));
            }
        }
        mesh
    }

    /// Prism with `sides` sides, base at Y = 0. A `top_radius` of zero makes a cone.
    #[must_use]
    pub fn frustum(bottom_radius: f32, top_radius: f32, height: f32, sides: u32) -> Self {
        let mut mesh = Self::default();
        let ring = |radius: f32, y: f32, index: u32| {
            let (s, c) = sin_cos(index as f32 / sides as f32 * 2.0 * PI);
            Vec3::new(c * radius, y, s * radius)
        };
        for side in 0..sides {
            let (u0, u1) = (side as f32 / sides as f32, (side + 1) as f32 / sides as f32);
            let corners = [
                ring(bottom_radius, 0.0, side),
                ring(bottom_radius, 0.0, side + 1),
                ring(top_radius, height, side + 1),
                ring(top_radius, height, side),
            ];
            let outward = (corners[0] + corners[1]) * 0.5;
            let normal = Vec3::new(outward.x, 0.3, outward.z).normalized();
            if top_radius > 0.0 {
                mesh.polygon(
                    &corners,
                    &[[u0, 0.0], [u1, 0.0], [u1, 1.0], [u0, 1.0]],
                    normal,
                );
            } else {
                mesh.polygon(&corners[..3], &[[u0, 0.0], [u1, 0.0], [u1, 1.0]], normal);
            }
        }
        let cap: Vec<Vec3> = (0..sides)
            .rev()
            .map(|i| ring(bottom_radius, 0.0, i))
            .collect();
        let cap_uv: Vec<[f32; 2]> = cap.iter().map(|p| [p.x + 0.5, p.z + 0.5]).collect();
        mesh.polygon(&cap, &cap_uv, Vec3::new(0.0, -1.0, 0.0));
        mesh
    }
}

/// A small RGB texture.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    /// Width in texels.
    pub width: usize,
    /// Height in texels.
    pub height: usize,
    /// Texels, row-major.
    pub texels: Vec<[u8; 3]>,
}

fn hash(x: usize, y: usize, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ seed;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h.wrapping_mul(0x297A_2D39) ^ (h >> 15)
}

impl Texture {
    /// Samples with wrapping and nearest filtering.
    #[must_use]
    pub fn nearest(&self, u: f32, v: f32) -> [f32; 3] {
        let x = (u * self.width as f32).floor() as i64;
        let y = (v * self.height as f32).floor() as i64;
        self.texel(x, y)
    }

    /// Samples with wrapping and bilinear filtering.
    #[must_use]
    pub fn bilinear(&self, u: f32, v: f32) -> [f32; 3] {
        let fx = u * self.width as f32 - 0.5;
        let fy = v * self.height as f32 - 0.5;
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (a, b) = (self.texel(x0, y0), self.texel(x0 + 1, y0));
        let (c, d) = (self.texel(x0, y0 + 1), self.texel(x0 + 1, y0 + 1));
        let mut out = [0.0; 3];
        for i in 0..3 {
            let top = a[i] + (b[i] - a[i]) * tx;
            let bottom = c[i] + (d[i] - c[i]) * tx;
            out[i] = top + (bottom - top) * ty;
        }
        out
    }

    fn texel(&self, x: i64, y: i64) -> [f32; 3] {
        let w = self.width as i64;
        let h = self.height as i64;
        let texel = self.texels[(y.rem_euclid(h) * w + x.rem_euclid(w)) as usize];
        [
            f32::from(texel[0]),
            f32::from(texel[1]),
            f32::from(texel[2]),
        ]
    }

    /// Noisy two-tone texture (grass, dirt, stone).
    #[must_use]
    pub fn noise(size: usize, dark: [u8; 3], light: [u8; 3], seed: u32) -> Self {
        let texels = (0..size * size)
            .map(|i| {
                let t = (hash(i % size, i / size, seed) & 0xFF) as u16;
                let mix =
                    |a: u8, b: u8| ((u16::from(a) * (255 - t) + u16::from(b) * t) / 255) as u8;
                [
                    mix(dark[0], light[0]),
                    mix(dark[1], light[1]),
                    mix(dark[2], light[2]),
                ]
            })
            .collect();
        Self {
            width: size,
            height: size,
            texels,
        }
    }

    /// Wooden planks.
    #[must_use]
    pub fn planks(size: usize, base: [u8; 3]) -> Self {
        let texels = (0..size * size)
            .map(|i| {
                let (x, y) = (i % size, i / size);
                let grain = (hash(x / 2, y, 7) & 0x1F) as u8;
                let seam = y % (size / 4) == 0 || x == 0;
                let shade = if seam { 0.55 } else { 1.0 };
                let channel = |c: u8| (f32::from(c.saturating_sub(grain)) * shade) as u8;
                [channel(base[0]), channel(base[1]), channel(base[2])]
            })
            .collect();
        Self {
            width: size,
            height: size,
            texels,
        }
    }

    /// Two-colour checkerboard with `cells` cells per side.
    #[must_use]
    pub fn checker(size: usize, cells: usize, a: [u8; 3], b: [u8; 3]) -> Self {
        let texels = (0..size * size)
            .map(|i| {
                if ((i % size) * cells / size + (i / size) * cells / size) % 2 == 0 {
                    a
                } else {
                    b
                }
            })
            .collect();
        Self {
            width: size,
            height: size,
            texels,
        }
    }
}
