//! Adapter from `redsun-assets` models to the software rasterizer's meshes and textures.
//!
//! Coordinate systems: glTF is right-handed (Y up, +Z in front of the model, the model's left on +X).
//! The rasterizer is left-handed (X right, Y up, Z forward). The adapter therefore mirrors X and
//! re-winds triangles; a model that faces +Z in glTF still faces +Z here. Texture transforms
//! (`KHR_texture_transform`) are baked into the vertex UVs so the rasterizer only needs plain wrapping.

use redsun_assets::{Material, MeshData, Model, Texture as ImageTexture};

use super::math::Vec3;
use super::mesh::{Mesh, Texture, Vertex};

/// Converts a decoded image to the rasterizer's RGB texture, box-filtering it down so that neither
/// side exceeds `max_size` texels (0 keeps the full size). Alpha is ignored.
#[must_use]
pub fn texture_from_image(image: &ImageTexture, max_size: usize) -> Texture {
    let (w, h) = (image.width as usize, image.height as usize);
    let largest = w.max(h);
    let factor = if max_size == 0 {
        1
    } else {
        largest.div_ceil(max_size).max(1)
    };
    let (nw, nh) = ((w / factor).max(1), (h / factor).max(1));
    let mut texels = Vec::with_capacity(nw * nh);
    for ty in 0..nh {
        for tx in 0..nw {
            let mut sum = [0_u32; 3];
            let mut count = 0_u32;
            for sy in ty * factor..((ty + 1) * factor).min(h) {
                for sx in tx * factor..((tx + 1) * factor).min(w) {
                    let o = (sy * w + sx) * 4;
                    for (c, total) in sum.iter_mut().enumerate() {
                        *total += u32::from(image.rgba[o + c]);
                    }
                    count += 1;
                }
            }
            let count = count.max(1);
            texels.push([
                u8::try_from(sum[0] / count).unwrap_or(255),
                u8::try_from(sum[1] / count).unwrap_or(255),
                u8::try_from(sum[2] / count).unwrap_or(255),
            ]);
        }
    }
    Texture {
        width: nw,
        height: nh,
        texels,
    }
}

/// All of a model's textures, in the model's order.
#[must_use]
pub fn model_textures(model: &Model, max_size: usize) -> Vec<Texture> {
    model
        .textures
        .iter()
        .map(|t| texture_from_image(t, max_size))
        .collect()
}

/// Builds a rasterizer mesh from one mesh, using `positions`/`normals` (for example from
/// [`redsun_assets::skin_mesh`]) instead of the bind-pose arrays.
///
/// # Panics
///
/// Panics if `positions` or `normals` is shorter than `data.uvs`.
#[must_use]
pub fn mesh_from_data(
    data: &MeshData,
    material: Option<&Material>,
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
) -> Mesh {
    let (offset, scale) = material.map_or(([0.0; 2], [1.0; 2]), |m| (m.uv_offset, m.uv_scale));
    let vertices: Vec<Vertex> = data
        .uvs
        .iter()
        .enumerate()
        .map(|(i, uv)| Vertex {
            position: Vec3::new(-positions[i][0], positions[i][1], positions[i][2]),
            normal: Vec3::new(-normals[i][0], normals[i][1], normals[i][2]),
            uv: [uv[0] * scale[0] + offset[0], uv[1] * scale[1] + offset[1]],
        })
        .collect();
    let triangles = data
        .indices
        .chunks_exact(3)
        .map(|t| {
            let (a, b, c) = (t[0], t[1], t[2]);
            // Mirroring X flips the winding; keep triangles wound towards their vertex normals.
            let (va, vb, vc) = (
                vertices[a as usize],
                vertices[b as usize],
                vertices[c as usize],
            );
            let geometric = (vb.position - va.position).cross(vc.position - va.position);
            let normal = va.normal + vb.normal + vc.normal;
            if geometric.dot(normal) >= 0.0 {
                [a, b, c]
            } else {
                [a, c, b]
            }
        })
        .collect();
    Mesh {
        vertices,
        triangles,
    }
}

/// A model's meshes posed with optional skinning matrices, each with the index of its base-colour
/// texture (into [`model_textures`]).
#[must_use]
pub fn model_meshes(
    model: &Model,
    matrices: Option<&[redsun_assets::Mat4]>,
) -> Vec<(Mesh, Option<usize>)> {
    model
        .meshes
        .iter()
        .map(|data| {
            let material = data.material.and_then(|i| model.materials.get(i));
            let (positions, normals) = match matrices {
                Some(m) if data.is_skinned() => redsun_assets::skin_mesh(data, m),
                _ => (data.positions.clone(), data.normals.clone()),
            };
            (
                mesh_from_data(data, material, &positions, &normals),
                material.and_then(|m| m.base_color_texture),
            )
        })
        .collect()
}
