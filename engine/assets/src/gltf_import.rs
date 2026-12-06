//! GLB / glTF 2.0 importer.
//!
//! Handles what real exporters (Blender, Meshy + gltfpack) produce:
//! * `KHR_mesh_quantization` (normalized/integer vertex attributes),
//! * `EXT_texture_webp` textures,
//! * `KHR_texture_transform`,
//! * node hierarchies, skins and animation clips (counted and reported).
//!
//! Skinning/animation *data* extraction is not implemented yet; their presence
//! or absence is reported so the user is never misled.

use gltf::accessor::{DataType, Dimensions};
use gltf::Gltf;
use redsun_core::{RedSunError, Result};
use redsun_math::{Aabb, Mat4, Vec3};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct ImportedMesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub material: Option<usize>,
    /// Bounds in model space (node transforms applied).
    pub bounds: Aabb,
}

#[derive(Clone, Debug, Serialize)]
pub struct ImportedTexture {
    pub index: usize,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8.
    #[serde(skip)]
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ImportedMaterial {
    pub name: String,
    pub base_color_factor: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub base_color_texture: Option<usize>,
    pub metallic_roughness_texture: Option<usize>,
    pub normal_texture: Option<usize>,
    pub emissive_texture: Option<usize>,
    pub double_sided: bool,
    pub uv_offset: [f32; 2],
    pub uv_scale: [f32; 2],
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ImportReport {
    pub meshes: usize,
    pub vertices: usize,
    pub triangles: usize,
    pub materials: usize,
    pub textures: usize,
    pub skins: usize,
    pub joints: usize,
    pub animations: usize,
    pub nodes: usize,
    pub extensions_used: Vec<String>,
    pub extensions_required: Vec<String>,
    pub bounds: Option<Aabb>,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub struct ImportedModel {
    pub meshes: Vec<ImportedMesh>,
    pub materials: Vec<ImportedMaterial>,
    pub textures: Vec<ImportedTexture>,
    pub report: ImportReport,
}

const SUPPORTED_EXT: &[&str] = &["KHR_mesh_quantization", "KHR_texture_transform", "EXT_texture_webp"];

pub fn import_glb(bytes: &[u8]) -> Result<ImportedModel> {
    let g = Gltf::from_slice_without_validation(bytes).map_err(|e| RedSunError::Invalid(format!("glTF parse error: {e}")))?;
    let blob = g.blob.as_deref();
    let doc = &g.document;
    let mut report = ImportReport {
        extensions_used: doc.extensions_used().map(String::from).collect(),
        extensions_required: doc.extensions_required().map(String::from).collect(),
        nodes: doc.nodes().len(),
        skins: doc.skins().len(),
        animations: doc.animations().len(),
        joints: doc.skins().map(|s| s.joints().count()).sum(),
        materials: doc.materials().len(),
        ..Default::default()
    };
    for e in report.extensions_required.clone() {
        if !SUPPORTED_EXT.contains(&e.as_str()) {
            report.warnings.push(format!("required extension '{e}' is not supported; result may be wrong"));
        }
    }

    for b in doc.buffers() {
        if let gltf::buffer::Source::Uri(u) = b.source() {
            return Err(RedSunError::Invalid(format!("external buffer '{u}' is not supported for .glb import")));
        }
    }
    let bin: &[u8] = blob.ok_or_else(|| RedSunError::Invalid("GLB has no BIN chunk".into()))?;

    // ---- materials & textures
    let mut materials = Vec::new();
    for m in doc.materials() {
        let pbr = m.pbr_metallic_roughness();
        let t = pbr.base_color_texture();
        let (offset, scale) = t
            .as_ref()
            .and_then(|t| t.texture_transform())
            .map(|x| (x.offset(), x.scale()))
            .unwrap_or(([0.0; 2], [1.0; 2]));
        materials.push(ImportedMaterial {
            name: m.name().unwrap_or("material").into(),
            base_color_factor: pbr.base_color_factor(),
            metallic: pbr.metallic_factor(),
            roughness: pbr.roughness_factor(),
            base_color_texture: t.map(|t| t.texture().index()),
            metallic_roughness_texture: pbr.metallic_roughness_texture().map(|t| t.texture().index()),
            normal_texture: m.normal_texture().map(|t| t.texture().index()),
            emissive_texture: m.emissive_texture().map(|t| t.texture().index()),
            double_sided: m.double_sided(),
            uv_offset: offset,
            uv_scale: scale,
        });
    }

    let mut textures = Vec::new();
    for tex in doc.textures() {
        // EXT_texture_webp stores the image in an extension; plain glTF uses `source`.
        let img_index = tex
            .extension_value("EXT_texture_webp")
            .and_then(|v| v.get("source")?.as_u64())
            .map(|i| i as usize)
            .unwrap_or_else(|| tex.source().index());
        let image = doc.images().nth(img_index).ok_or_else(|| RedSunError::Invalid(format!("texture {} references missing image {img_index}", tex.index())))?;
        let gltf::image::Source::View { view, mime_type } = image.source() else {
            report.warnings.push(format!("texture {}: external image URI not supported in .glb import", tex.index()));
            continue;
        };
        let buf = bin;
        let data = buf
            .get(view.offset()..view.offset() + view.length())
            .ok_or_else(|| RedSunError::Invalid(format!("image {img_index} out of buffer bounds")))?;
        let fmt = match mime_type {
            "image/png" => image::ImageFormat::Png,
            "image/jpeg" => image::ImageFormat::Jpeg,
            "image/webp" => image::ImageFormat::WebP,
            other => {
                report.warnings.push(format!("texture {}: unsupported mime '{other}'", tex.index()));
                continue;
            }
        };
        let rgba = image::load_from_memory_with_format(data, fmt)
            .map_err(|e| RedSunError::Invalid(format!("decoding texture {}: {e}", tex.index())))?
            .to_rgba8();
        textures.push(ImportedTexture { index: tex.index(), mime: mime_type.into(), width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() });
    }
    report.textures = textures.len();

    // ---- meshes (walk the scene graph so node transforms are applied)
    let mut meshes = Vec::new();
    let mut total = Aabb::EMPTY;
    let scene = doc.default_scene().or_else(|| doc.scenes().next()).ok_or_else(|| RedSunError::Invalid("glTF has no scene".into()))?;
    let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    while let Some((node, parent)) = stack.pop() {
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        for c in node.children() { stack.push((c, world)); }
        let Some(mesh) = node.mesh() else { continue };
        for (pi, prim) in mesh.primitives().enumerate() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                report.warnings.push(format!("mesh '{}' primitive {pi}: mode {:?} skipped (only triangles supported)", mesh.name().unwrap_or("?"), prim.mode()));
                continue;
            }
            let pos_acc = prim.get(&gltf::Semantic::Positions).ok_or_else(|| RedSunError::Invalid("primitive without POSITION".into()))?;
            let positions: Vec<[f32; 3]> = read_floats::<3>(&pos_acc, bin)?;
            let n = positions.len();
            let normals = match prim.get(&gltf::Semantic::Normals) {
                Some(a) => read_floats::<3>(&a, bin)?,
                None => { report.warnings.push("primitive without normals: flat normals not generated yet".into()); vec![[0.0, 1.0, 0.0]; n] }
            };
            let uvs = match prim.get(&gltf::Semantic::TexCoords(0)) {
                Some(a) => read_floats::<2>(&a, bin)?,
                None => { report.warnings.push("primitive without UV0".into()); vec![[0.0; 2]; n] }
            };
            let indices = match prim.indices() {
                Some(a) => read_indices(&a, bin)?,
                None => (0..n as u32).collect(),
            };
            if let Some(&bad) = indices.iter().find(|&&i| i as usize >= n) {
                return Err(RedSunError::Invalid(format!("index {bad} out of range ({n} vertices)")));
            }
            if prim.get(&gltf::Semantic::Joints(0)).is_some() && node.skin().is_none() {
                report.warnings.push("primitive has JOINTS_0 but node has no skin".into());
            }
            let mut bounds = Aabb::EMPTY;
            let (positions, normals): (Vec<_>, Vec<_>) = positions
                .iter()
                .zip(&normals)
                .map(|(p, nrm)| {
                    let wp = world.transform_point3(Vec3::from(*p));
                    bounds.extend(wp);
                    let wn = world.transform_vector3(Vec3::from(*nrm)).normalize_or_zero();
                    (wp.to_array(), wn.to_array())
                })
                .unzip();
            total.extend(bounds.min);
            total.extend(bounds.max);
            report.vertices += n;
            report.triangles += indices.len() / 3;
            meshes.push(ImportedMesh {
                name: format!("{}#{pi}", mesh.name().or(node.name()).unwrap_or("mesh")),
                positions, normals, uvs, indices,
                material: prim.material().index(),
                bounds,
            });
        }
    }
    report.meshes = meshes.len();
    if !meshes.is_empty() { report.bounds = Some(total); }

    // ---- honest diagnostics
    if report.skins == 0 { report.warnings.push("model has no skin/armature: it can be placed and rendered but not skeleton-animated".into()); }
    if report.animations == 0 { report.warnings.push("model has no animation clips".into()); }
    Ok(ImportedModel { meshes, materials, textures, report })
}

/// Read an accessor as `N` f32 components, decoding any component type and
/// honouring `normalized` (required for KHR_mesh_quantization).
fn read_floats<const N: usize>(acc: &gltf::Accessor, bin: &[u8]) -> Result<Vec<[f32; N]>> {
    let want = match N { 2 => Dimensions::Vec2, 3 => Dimensions::Vec3, _ => unreachable!() };
    if acc.dimensions() != want { return Err(RedSunError::Invalid(format!("accessor {} has dims {:?}, expected {:?}", acc.index(), acc.dimensions(), want))); }
    if acc.sparse().is_some() { return Err(RedSunError::Invalid("sparse accessors not supported".into())); }
    let view = acc.view().ok_or_else(|| RedSunError::Invalid("accessor without bufferView".into()))?;
    let buf = bin;
    let comp = acc.data_type().size();
    let stride = view.stride().unwrap_or(comp * N);
    let base = view.offset() + acc.offset();
    let norm = acc.normalized();
    let mut out = Vec::with_capacity(acc.count());
    for i in 0..acc.count() {
        let mut v = [0f32; N];
        for (c, slot) in v.iter_mut().enumerate() {
            let o = base + i * stride + c * comp;
            let b = buf.get(o..o + comp).ok_or_else(|| RedSunError::Invalid(format!("accessor {} out of bounds", acc.index())))?;
            *slot = match (acc.data_type(), norm) {
                (DataType::F32, _) => f32::from_le_bytes(b.try_into().unwrap()),
                (DataType::I8, false) => b[0] as i8 as f32,
                (DataType::I8, true) => (b[0] as i8 as f32 / 127.0).max(-1.0),
                (DataType::U8, false) => b[0] as f32,
                (DataType::U8, true) => b[0] as f32 / 255.0,
                (DataType::I16, false) => i16::from_le_bytes(b.try_into().unwrap()) as f32,
                (DataType::I16, true) => (i16::from_le_bytes(b.try_into().unwrap()) as f32 / 32767.0).max(-1.0),
                (DataType::U16, false) => u16::from_le_bytes(b.try_into().unwrap()) as f32,
                (DataType::U16, true) => u16::from_le_bytes(b.try_into().unwrap()) as f32 / 65535.0,
                (DataType::U32, _) => return Err(RedSunError::Invalid("u32 vertex attribute not valid".into())),
            };
        }
        out.push(v);
    }
    Ok(out)
}

fn read_indices(acc: &gltf::Accessor, bin: &[u8]) -> Result<Vec<u32>> {
    let view = acc.view().ok_or_else(|| RedSunError::Invalid("index accessor without bufferView".into()))?;
    let buf = bin;
    let comp = acc.data_type().size();
    let stride = view.stride().unwrap_or(comp);
    let base = view.offset() + acc.offset();
    (0..acc.count())
        .map(|i| {
            let o = base + i * stride;
            let b = buf.get(o..o + comp).ok_or_else(|| RedSunError::Invalid("index accessor out of bounds".into()))?;
            Ok(match acc.data_type() {
                DataType::U8 => b[0] as u32,
                DataType::U16 => u16::from_le_bytes(b.try_into().unwrap()) as u32,
                DataType::U32 => u32::from_le_bytes(b.try_into().unwrap()),
                t => return Err(RedSunError::Invalid(format!("invalid index type {t:?}"))),
            })
        })
        .collect()
}
