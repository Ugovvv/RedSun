//! Headless CPU preview: textured z-buffered rasterizer used to visually verify
//! imported models (front/side/back/3-4) without a GPU or a window.
//! This is a diagnostic tool, not the engine renderer.

use redsun_assets::ImportedModel;
use redsun_math::{Mat4, Vec3};

pub fn render_views(model: &ImportedModel, size: u32) -> image::RgbaImage {
    let views = [("front", 0.0f32), ("3/4", 45.0), ("side", 90.0), ("back", 180.0)];
    let mut sheet = image::RgbaImage::from_pixel(size * views.len() as u32, size, image::Rgba([235, 235, 235, 255]));
    for (i, (_, yaw)) in views.iter().enumerate() {
        let v = render(model, size, yaw.to_radians());
        image::imageops::replace(&mut sheet, &v, (i as u32 * size) as i64, 0);
    }
    sheet
}

fn render(model: &ImportedModel, size: u32, yaw: f32) -> image::RgbaImage {
    let b = model.report.bounds.expect("model has bounds");
    let c = b.center();
    let radius = b.size().max_element() * 0.6;
    let rot = Mat4::from_rotation_y(yaw) * Mat4::from_translation(-c);
    let s = size as f32;
    let mut img = image::RgbaImage::from_pixel(size, size, image::Rgba([235, 235, 235, 255]));
    let mut zbuf = vec![f32::INFINITY; (size * size) as usize];
    let light = Vec3::new(0.3, 0.6, 1.0).normalize();
    for mesh in &model.meshes {
        let mat = mesh.material.and_then(|i| model.materials.get(i));
        let tex = mat.and_then(|m| m.base_color_texture).and_then(|ti| model.textures.iter().find(|t| t.index == ti));
        let (off, sc) = mat.map(|m| (m.uv_offset, m.uv_scale)).unwrap_or(([0.0; 2], [1.0; 2]));
        let vtx: Vec<(Vec3, Vec3)> = mesh.positions.iter().zip(&mesh.normals).map(|(p, n)| (rot.transform_point3(Vec3::from(*p)), rot.transform_vector3(Vec3::from(*n)))).collect();
        for t in mesh.indices.chunks_exact(3) {
            let [a, bb, cc] = [t[0] as usize, t[1] as usize, t[2] as usize];
            // orthographic projection: x right, y up, camera looks down -Z (towards +Z faces)
            let p = |i: usize| (vtx[i].0.x / radius * 0.5 * s + s * 0.5, s * 0.5 - vtx[i].0.y / radius * 0.5 * s, vtx[i].0.z);
            let (pa, pb, pc) = (p(a), p(bb), p(cc));
            let area = (pb.0 - pa.0) * (pc.1 - pa.1) - (pb.1 - pa.1) * (pc.0 - pa.0);
            if area.abs() < 1e-6 { continue; }
            let (x0, x1) = (pa.0.min(pb.0).min(pc.0).floor().max(0.0) as u32, pa.0.max(pb.0).max(pc.0).ceil().min(s - 1.0) as u32);
            let (y0, y1) = (pa.1.min(pb.1).min(pc.1).floor().max(0.0) as u32, pa.1.max(pb.1).max(pc.1).ceil().min(s - 1.0) as u32);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((pb.0 - fx) * (pc.1 - fy) - (pb.1 - fy) * (pc.0 - fx)) / area;
                    let w1 = ((pc.0 - fx) * (pa.1 - fy) - (pc.1 - fy) * (pa.0 - fx)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 { continue; }
                    let z = w0 * pa.2 + w1 * pb.2 + w2 * pc.2;
                    // camera at +Z looking at -Z: larger z = closer
                    let idx = (y * size + x) as usize;
                    let depth = -z;
                    if depth >= zbuf[idx] { continue; }
                    zbuf[idx] = depth;
                    let n = (vtx[a].1 * w0 + vtx[bb].1 * w1 + vtx[cc].1 * w2).normalize_or_zero();
                    let shade = 0.55 + 0.45 * n.dot(light).max(0.0);
                    let mut col = [200.0f32, 200.0, 200.0];
                    if let Some(t) = tex {
                        let uv = |i: usize| mesh.uvs[i];
                        let u = (uv(a)[0] * w0 + uv(bb)[0] * w1 + uv(cc)[0] * w2) * sc[0] + off[0];
                        let v = (uv(a)[1] * w0 + uv(bb)[1] * w1 + uv(cc)[1] * w2) * sc[1] + off[1];
                        let (tx, ty) = ((u.rem_euclid(1.0) * t.width as f32) as u32 % t.width, (v.rem_euclid(1.0) * t.height as f32) as u32 % t.height);
                        let o = ((ty * t.width + tx) * 4) as usize;
                        col = [t.rgba[o] as f32, t.rgba[o + 1] as f32, t.rgba[o + 2] as f32];
                    }
                    img.put_pixel(x, y, image::Rgba([(col[0] * shade) as u8, (col[1] * shade) as u8, (col[2] * shade) as u8, 255]));
                }
            }
        }
    }
    img
}
