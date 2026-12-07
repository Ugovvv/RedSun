//! glTF 2.0 / GLB importer.
//!
//! Handles what Blender and gltfpack produce: `KHR_mesh_quantization` (integer and normalized vertex
//! data), `EXT_texture_webp`, `KHR_texture_transform`, node hierarchies, one skin and animation clips.
//! Anything it cannot import is reported in [`crate::ImportReport::warnings`] rather than dropped silently.

use std::fmt;

use gltf::Gltf;
use gltf::accessor::{DataType, Dimensions};
use sha2::{Digest, Sha256};

use crate::math::{Mat4, Trs};
use crate::model::{ImportReport, Material, MeshData, Model, Texture};
use crate::skeleton::{Channel, Clip, Interpolation, Joint, Path, Skeleton};

const MAX_VERTICES: usize = 4_000_000;
const MAX_TEXTURE_DIMENSION: u32 = 8192;
const MAX_TEXTURES: usize = 64;
const SUPPORTED_EXTENSIONS: [&str; 3] = [
    "KHR_mesh_quantization",
    "KHR_texture_transform",
    "EXT_texture_webp",
];

/// Why an import failed.
#[derive(Debug)]
pub enum AssetError {
    /// The container or JSON could not be parsed.
    Parse(String),
    /// The file parsed but its content is inconsistent or unsupported.
    Invalid(String),
    /// A configured limit was exceeded.
    Limit(String),
    /// The source bytes do not match the expected digest (ADR 0006).
    DigestMismatch {
        /// Digest the project recorded.
        expected: String,
        /// Digest of the bytes provided.
        actual: String,
    },
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(m) => write!(f, "cannot parse glTF: {m}"),
            Self::Invalid(m) => write!(f, "invalid glTF: {m}"),
            Self::Limit(m) => write!(f, "limit exceeded: {m}"),
            Self::DigestMismatch { expected, actual } => {
                write!(f, "digest mismatch: expected {expected}, got {actual}")
            }
        }
    }
}

impl std::error::Error for AssetError {}

fn invalid<T>(message: impl Into<String>) -> Result<T, AssetError> {
    Err(AssetError::Invalid(message.into()))
}

/// Imports a `.glb` file from memory.
///
/// If `expected_sha256` (`sha256:<hex>`) is given, the bytes are verified before anything is parsed.
///
/// # Errors
///
/// Returns [`AssetError`] when the digest differs, the file is malformed, references data outside
/// its buffers, or exceeds a built-in limit.
pub fn import_glb(bytes: &[u8], expected_sha256: Option<&str>) -> Result<Model, AssetError> {
    let digest = format!("sha256:{}", hex(&Sha256::digest(bytes)));
    if let Some(expected) = expected_sha256
        && expected != digest
    {
        return Err(AssetError::DigestMismatch {
            expected: expected.to_owned(),
            actual: digest,
        });
    }
    let gltf =
        Gltf::from_slice_without_validation(bytes).map_err(|e| AssetError::Parse(e.to_string()))?;
    let doc = &gltf.document;
    let bin: &[u8] = gltf
        .blob
        .as_deref()
        .ok_or_else(|| AssetError::Invalid("GLB has no binary chunk".into()))?;
    if let Some(b) = doc
        .buffers()
        .find(|b| matches!(b.source(), gltf::buffer::Source::Uri(_)))
    {
        return invalid(format!(
            "buffer {} is an external file; only self-contained .glb is supported",
            b.index()
        ));
    }

    let mut report = ImportReport {
        source_sha256: digest,
        extensions_used: doc.extensions_used().map(str::to_owned).collect(),
        ..ImportReport::default()
    };
    for required in doc.extensions_required() {
        if !SUPPORTED_EXTENSIONS.contains(&required) {
            report.warnings.push(format!(
                "required extension `{required}` is not supported; the result may be wrong"
            ));
        }
    }

    let materials = import_materials(doc);
    let textures = import_textures(doc, bin, &mut report)?;
    let nodes = NodeTable::new(doc);
    let skeleton = import_skeleton(doc, bin, &nodes, &mut report)?;
    let meshes = import_meshes(doc, bin, &nodes, skeleton.is_some(), &mut report)?;
    let clips = match &skeleton {
        Some(s) => import_clips(doc, bin, &nodes, s, &mut report)?,
        None => Vec::new(),
    };

    report.meshes = meshes.len();
    report.materials = materials.len();
    report.textures = textures.len();
    report.joints = skeleton.as_ref().map_or(0, |s| s.joints.len());
    report.clips = clips.len();
    let mut bounds: Option<([f32; 3], [f32; 3])> = None;
    for p in meshes.iter().flat_map(|m| &m.positions) {
        let (lo, hi) = bounds.get_or_insert((*p, *p));
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    report.bounds = bounds;
    if skeleton.is_none() {
        report
            .warnings
            .push("model has no skin: it cannot be skeleton-animated".into());
    } else if clips.is_empty() {
        report
            .warnings
            .push("model has a skeleton but no animation clips".into());
    }
    Ok(Model {
        meshes,
        materials,
        textures,
        skeleton,
        clips,
        report,
    })
}

fn hex(bytes: &[u8]) -> String {
    use fmt::Write;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Parent links and rest world matrices of all nodes.
struct NodeTable {
    parent: Vec<Option<usize>>,
    local: Vec<Mat4>,
}

impl NodeTable {
    fn new(doc: &gltf::Document) -> Self {
        let count = doc.nodes().len();
        let mut parent = vec![None; count];
        let mut local = vec![Mat4::IDENTITY; count];
        for node in doc.nodes() {
            for child in node.children() {
                parent[child.index()] = Some(node.index());
            }
            local[node.index()] = Mat4(flatten(node.transform().matrix()));
        }
        Self { parent, local }
    }

    fn world(&self, node: usize) -> Mat4 {
        let mut matrix = self.local[node];
        let mut current = self.parent[node];
        let mut guard = 0;
        while let Some(p) = current {
            matrix = self.local[p].mul(&matrix);
            current = self.parent[p];
            guard += 1;
            if guard > self.local.len() {
                break; // cyclic hierarchy: stop rather than loop forever
            }
        }
        matrix
    }
}

fn flatten(m: [[f32; 4]; 4]) -> [f32; 16] {
    let mut out = [0.0; 16];
    for (c, col) in m.iter().enumerate() {
        out[c * 4..c * 4 + 4].copy_from_slice(col);
    }
    out
}

fn import_materials(doc: &gltf::Document) -> Vec<Material> {
    doc.materials()
        .map(|m| {
            let pbr = m.pbr_metallic_roughness();
            let base = pbr.base_color_texture();
            let (offset, scale) = base
                .as_ref()
                .and_then(gltf::texture::Info::texture_transform)
                .map_or(([0.0; 2], [1.0; 2]), |t| (t.offset(), t.scale()));
            Material {
                name: m.name().unwrap_or("material").to_owned(),
                base_color_factor: pbr.base_color_factor(),
                metallic: pbr.metallic_factor(),
                roughness: pbr.roughness_factor(),
                base_color_texture: base.map(|t| t.texture().index()),
                metallic_roughness_texture: pbr
                    .metallic_roughness_texture()
                    .map(|t| t.texture().index()),
                normal_texture: m.normal_texture().map(|t| t.texture().index()),
                double_sided: m.double_sided(),
                uv_offset: offset,
                uv_scale: scale,
            }
        })
        .collect()
}

fn import_textures(
    doc: &gltf::Document,
    bin: &[u8],
    report: &mut ImportReport,
) -> Result<Vec<Texture>, AssetError> {
    if doc.textures().len() > MAX_TEXTURES {
        return Err(AssetError::Limit(format!(
            "{} textures (max {MAX_TEXTURES})",
            doc.textures().len()
        )));
    }
    let mut out = Vec::new();
    for tex in doc.textures() {
        // EXT_texture_webp keeps the image in an extension; plain glTF uses `source`.
        let image_index = tex
            .extension_value("EXT_texture_webp")
            .and_then(|v| v.get("source")?.as_u64())
            .and_then(|i| usize::try_from(i).ok())
            .unwrap_or_else(|| tex.source().index());
        let Some(image) = doc.images().nth(image_index) else {
            return invalid(format!(
                "texture {} references missing image {image_index}",
                tex.index()
            ));
        };
        let gltf::image::Source::View { view, mime_type } = image.source() else {
            report.warnings.push(format!(
                "texture {}: external image files are not supported in .glb import",
                tex.index()
            ));
            out.push(placeholder());
            continue;
        };
        let data = bin
            .get(view.offset()..view.offset().saturating_add(view.length()))
            .ok_or_else(|| {
                AssetError::Invalid(format!("image {image_index} lies outside the buffer"))
            })?;
        let format = match mime_type {
            "image/png" => image::ImageFormat::Png,
            "image/jpeg" => image::ImageFormat::Jpeg,
            "image/webp" => image::ImageFormat::WebP,
            other => {
                report.warnings.push(format!(
                    "texture {}: unsupported image type `{other}`",
                    tex.index()
                ));
                out.push(placeholder());
                continue;
            }
        };
        let (w, h) = image::ImageReader::with_format(std::io::Cursor::new(data), format)
            .into_dimensions()
            .map_err(|e| AssetError::Invalid(format!("texture {}: {e}", tex.index())))?;
        if w == 0 || h == 0 || w > MAX_TEXTURE_DIMENSION || h > MAX_TEXTURE_DIMENSION {
            return Err(AssetError::Limit(format!(
                "texture {} is {w}x{h} (max {MAX_TEXTURE_DIMENSION})",
                tex.index()
            )));
        }
        let rgba = image::load_from_memory_with_format(data, format)
            .map_err(|e| AssetError::Invalid(format!("texture {}: {e}", tex.index())))?
            .to_rgba8();
        out.push(Texture {
            width: w,
            height: h,
            rgba: rgba.into_raw(),
            mime: mime_type.to_owned(),
        });
    }
    Ok(out)
}

/// Keeps texture indices aligned with the glTF list when one cannot be decoded.
fn placeholder() -> Texture {
    Texture {
        width: 1,
        height: 1,
        rgba: vec![255, 0, 255, 255],
        mime: "placeholder".to_owned(),
    }
}

fn import_skeleton(
    doc: &gltf::Document,
    bin: &[u8],
    nodes: &NodeTable,
    report: &mut ImportReport,
) -> Result<Option<Skeleton>, AssetError> {
    let mut skins = doc.skins();
    let Some(skin) = skins.next() else {
        return Ok(None);
    };
    if skins.next().is_some() {
        report
            .warnings
            .push("file has several skins; only the first is imported".into());
    }
    let joint_nodes: Vec<gltf::Node> = skin.joints().collect();
    let mut joint_of_node = vec![None; doc.nodes().len()];
    for (j, node) in joint_nodes.iter().enumerate() {
        joint_of_node[node.index()] = Some(j);
    }
    let inverse_binds: Vec<Mat4> = match skin.inverse_bind_matrices() {
        Some(acc) => {
            let (flat, comps) = read_f32(&acc, bin)?;
            if comps != 16 || flat.len() != joint_nodes.len() * 16 {
                return invalid("inverse bind matrices do not match the joint count");
            }
            flat.chunks_exact(16)
                .map(|c| {
                    let mut m = [0.0; 16];
                    m.copy_from_slice(c);
                    Mat4(m)
                })
                .collect()
        }
        None => vec![Mat4::IDENTITY; joint_nodes.len()],
    };
    let mut joints = Vec::with_capacity(joint_nodes.len());
    for (j, node) in joint_nodes.iter().enumerate() {
        let parent_node = nodes.parent[node.index()];
        let parent = parent_node.and_then(|p| joint_of_node[p]);
        let base = match (parent, parent_node) {
            (None, Some(p)) => nodes.world(p),
            _ => Mat4::IDENTITY,
        };
        let (t, r, s) = node.transform().decomposed();
        joints.push(Joint {
            name: node.name().unwrap_or("joint").to_owned(),
            parent,
            rest: Trs {
                translation: t,
                rotation: r,
                scale: s,
            },
            inverse_bind: inverse_binds[j],
            base,
        });
    }
    let depth = |mut j: usize| {
        let mut d = 0;
        while let Some(p) = joints[j].parent {
            j = p;
            d += 1;
            if d > joints.len() {
                break;
            }
        }
        d
    };
    let mut order: Vec<usize> = (0..joints.len()).collect();
    order.sort_by_key(|&j| depth(j));
    if order.iter().any(|&j| depth(j) > joints.len()) {
        return invalid("joint hierarchy contains a cycle");
    }
    Ok(Some(Skeleton { joints, order }))
}

fn import_meshes(
    doc: &gltf::Document,
    bin: &[u8],
    nodes: &NodeTable,
    has_skeleton: bool,
    report: &mut ImportReport,
) -> Result<Vec<MeshData>, AssetError> {
    let mut out = Vec::new();
    let mut total_vertices = 0_usize;
    for node in doc.nodes() {
        let Some(mesh) = node.mesh() else { continue };
        let skinned_node = node.skin().is_some() && has_skeleton;
        // glTF: the node transform of a skinned mesh is ignored; unskinned meshes get it baked in.
        let world = if skinned_node {
            Mat4::IDENTITY
        } else {
            nodes.world(node.index())
        };
        for (pi, prim) in mesh.primitives().enumerate() {
            let label = format!("{}#{pi}", mesh.name().or(node.name()).unwrap_or("mesh"));
            if prim.mode() != gltf::mesh::Mode::Triangles {
                report.warnings.push(format!(
                    "{label}: primitive mode {:?} skipped (only triangle lists are supported)",
                    prim.mode()
                ));
                continue;
            }
            let Some(pos_acc) = prim.get(&gltf::Semantic::Positions) else {
                return invalid(format!("{label} has no POSITION attribute"));
            };
            let n = pos_acc.count();
            total_vertices += n;
            if total_vertices > MAX_VERTICES {
                return Err(AssetError::Limit(format!(
                    "more than {MAX_VERTICES} vertices"
                )));
            }
            let positions: Vec<[f32; 3]> = chunk3(&read_exact(&pos_acc, bin, 3, n)?)
                .map(|p| world.transform_point(p))
                .collect();
            let normals: Vec<[f32; 3]> = if let Some(a) = prim.get(&gltf::Semantic::Normals) {
                chunk3(&read_exact(&a, bin, 3, n)?)
                    .map(|v| normalize(world.transform_vector(v)))
                    .collect()
            } else {
                report
                    .warnings
                    .push(format!("{label}: no normals; using +Y for every vertex"));
                vec![[0.0, 1.0, 0.0]; n]
            };
            let uvs: Vec<[f32; 2]> = if let Some(a) = prim.get(&gltf::Semantic::TexCoords(0)) {
                read_exact(&a, bin, 2, n)?
                    .chunks_exact(2)
                    .map(|c| [c[0], c[1]])
                    .collect()
            } else {
                report
                    .warnings
                    .push(format!("{label}: no TEXCOORD_0; textures will not map"));
                vec![[0.0; 2]; n]
            };
            let indices = match prim.indices() {
                Some(a) => read_indices(&a, bin)?,
                None => (0..u32::try_from(n).unwrap_or(u32::MAX)).collect(),
            };
            if indices.len() % 3 != 0 {
                return invalid(format!("{label}: index count is not a multiple of 3"));
            }
            if let Some(&bad) = indices.iter().find(|&&i| i as usize >= n) {
                return invalid(format!("{label}: index {bad} out of range ({n} vertices)"));
            }
            let (joints, weights) = if skinned_node {
                read_skin_attributes(&prim, bin, n, &label)?
            } else {
                (Vec::new(), Vec::new())
            };
            report.vertices += n;
            report.triangles += indices.len() / 3;
            out.push(MeshData {
                name: label,
                positions,
                normals,
                uvs,
                joints,
                weights,
                indices,
                material: prim.material().index(),
            });
        }
    }
    Ok(out)
}

type SkinAttributes = (Vec<[u16; 4]>, Vec<[f32; 4]>);

fn read_skin_attributes(
    prim: &gltf::Primitive,
    bin: &[u8],
    n: usize,
    label: &str,
) -> Result<SkinAttributes, AssetError> {
    let (Some(ja), Some(wa)) = (
        prim.get(&gltf::Semantic::Joints(0)),
        prim.get(&gltf::Semantic::Weights(0)),
    ) else {
        return invalid(format!("{label}: skinned node but no JOINTS_0/WEIGHTS_0"));
    };
    let joints: Vec<[u16; 4]> = read_u16(&ja, bin, 4, n)?
        .chunks_exact(4)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect();
    let mut weights: Vec<[f32; 4]> = read_exact(&wa, bin, 4, n)?
        .chunks_exact(4)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect();
    for w in &mut weights {
        if w.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return invalid(format!("{label}: invalid skin weight"));
        }
        let sum: f32 = w.iter().sum();
        if sum > 0.0 {
            for v in w.iter_mut() {
                *v /= sum;
            }
        }
    }
    Ok((joints, weights))
}

fn import_clips(
    doc: &gltf::Document,
    bin: &[u8],
    nodes: &NodeTable,
    skeleton: &Skeleton,
    report: &mut ImportReport,
) -> Result<Vec<Clip>, AssetError> {
    let mut joint_of_node = vec![None; nodes.parent.len()];
    // Rebuild node->joint from the first skin (same order used by import_skeleton).
    if let Some(skin) = doc.skins().next() {
        for (j, node) in skin.joints().enumerate() {
            joint_of_node[node.index()] = Some(j);
        }
    }
    let mut clips = Vec::new();
    for (ai, anim) in doc.animations().enumerate() {
        let name = anim
            .name()
            .map_or_else(|| format!("clip{ai}"), str::to_owned);
        let mut channels = Vec::new();
        let mut skipped = 0_usize;
        for ch in anim.channels() {
            let path = match ch.target().property() {
                gltf::animation::Property::Translation => Path::Translation,
                gltf::animation::Property::Rotation => Path::Rotation,
                gltf::animation::Property::Scale => Path::Scale,
                gltf::animation::Property::MorphTargetWeights => {
                    skipped += 1;
                    continue;
                }
            };
            let Some(joint) = joint_of_node[ch.target().node().index()] else {
                skipped += 1;
                continue;
            };
            let sampler = ch.sampler();
            let interpolation = match sampler.interpolation() {
                gltf::animation::Interpolation::Linear => Interpolation::Linear,
                gltf::animation::Interpolation::Step => Interpolation::Step,
                gltf::animation::Interpolation::CubicSpline => {
                    report.warnings.push(format!(
                        "clip `{name}`: cubic-spline channel skipped (not supported yet)"
                    ));
                    continue;
                }
            };
            let times = read_f32(&sampler.input(), bin)?.0;
            let (flat, comps) = read_f32(&sampler.output(), bin)?;
            let want = if path == Path::Rotation { 4 } else { 3 };
            if comps != want || flat.len() / want != times.len() {
                return invalid(format!(
                    "clip `{name}`: sampler input/output length mismatch"
                ));
            }
            if times.windows(2).any(|w| w[1] <= w[0]) || times.iter().any(|t| !t.is_finite()) {
                return invalid(format!(
                    "clip `{name}`: key times are not strictly increasing"
                ));
            }
            let values = flat
                .chunks_exact(want)
                .map(|c| [c[0], c[1], c[2], if want == 4 { c[3] } else { 0.0 }])
                .collect();
            channels.push(Channel {
                joint,
                path,
                interpolation,
                times,
                values,
            });
        }
        if skipped > 0 {
            report.warnings.push(format!(
                "clip `{name}`: {skipped} channel(s) skipped (non-joint target or morph weights)"
            ));
        }
        let start = channels
            .iter()
            .filter_map(|c| c.times.first().copied())
            .fold(f32::INFINITY, f32::min);
        let end = channels
            .iter()
            .filter_map(|c| c.times.last().copied())
            .fold(f32::NEG_INFINITY, f32::max);
        if channels.is_empty() {
            report
                .warnings
                .push(format!("clip `{name}` has no usable channels"));
            continue;
        }
        let _ = skeleton; // joint indices were resolved through the skin, which defines the skeleton
        clips.push(Clip {
            name,
            start,
            duration: end - start,
            channels,
        });
    }
    Ok(clips)
}

// ---- accessor decoding -------------------------------------------------------------------

fn chunk3(flat: &[f32]) -> impl Iterator<Item = [f32; 3]> + '_ {
    flat.chunks_exact(3).map(|c| [c[0], c[1], c[2]])
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 0.0 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        v
    }
}

fn comps_of(dimensions: Dimensions) -> usize {
    dimensions.multiplicity()
}

/// Locates accessor element `i`, component `c`, bounds-checked.
struct Layout<'a> {
    data: &'a [u8],
    base: usize,
    stride: usize,
    comp_size: usize,
}

fn layout<'a>(acc: &gltf::Accessor, bin: &'a [u8]) -> Result<Layout<'a>, AssetError> {
    if acc.sparse().is_some() {
        return invalid("sparse accessors are not supported");
    }
    let Some(view) = acc.view() else {
        return invalid("accessor without a buffer view");
    };
    let comp_size = acc.data_type().size();
    let packed = comp_size * comps_of(acc.dimensions());
    let stride = view.stride().unwrap_or(packed);
    let base = view.offset() + acc.offset();
    let last = base + stride * acc.count().saturating_sub(1) + packed;
    if acc.count() > 0 && (stride < packed || last > bin.len()) {
        return invalid(format!("accessor {} lies outside its buffer", acc.index()));
    }
    Ok(Layout {
        data: bin,
        base,
        stride,
        comp_size,
    })
}

/// Reads every component as `f32`, applying `normalized`. Returns `(flat, components_per_element)`.
fn read_f32(acc: &gltf::Accessor, bin: &[u8]) -> Result<(Vec<f32>, usize), AssetError> {
    let l = layout(acc, bin)?;
    let comps = comps_of(acc.dimensions());
    let mut out = Vec::with_capacity(acc.count() * comps);
    for i in 0..acc.count() {
        for c in 0..comps {
            let o = l.base + i * l.stride + c * l.comp_size;
            let b = &l.data[o..o + l.comp_size];
            out.push(decode(acc.data_type(), acc.normalized(), b)?);
        }
    }
    Ok((out, comps))
}

fn read_exact(
    acc: &gltf::Accessor,
    bin: &[u8],
    comps: usize,
    count: usize,
) -> Result<Vec<f32>, AssetError> {
    let (flat, c) = read_f32(acc, bin)?;
    if c != comps || acc.count() != count {
        return invalid(format!(
            "accessor {} has {} x {c} values, expected {count} x {comps}",
            acc.index(),
            acc.count()
        ));
    }
    Ok(flat)
}

fn decode(ty: DataType, normalized: bool, b: &[u8]) -> Result<f32, AssetError> {
    let value = match (ty, normalized) {
        (DataType::F32, _) => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        (DataType::I8, false) => f32::from(i8::from_le_bytes([b[0]])),
        (DataType::I8, true) => (f32::from(i8::from_le_bytes([b[0]])) / 127.0).max(-1.0),
        (DataType::U8, false) => f32::from(b[0]),
        (DataType::U8, true) => f32::from(b[0]) / 255.0,
        (DataType::I16, false) => f32::from(i16::from_le_bytes([b[0], b[1]])),
        (DataType::I16, true) => (f32::from(i16::from_le_bytes([b[0], b[1]])) / 32767.0).max(-1.0),
        (DataType::U16, false) => f32::from(u16::from_le_bytes([b[0], b[1]])),
        (DataType::U16, true) => f32::from(u16::from_le_bytes([b[0], b[1]])) / 65535.0,
        (DataType::U32, _) => return invalid("u32 is not a valid vertex attribute type"),
    };
    if value.is_finite() {
        Ok(value)
    } else {
        invalid("non-finite value in accessor")
    }
}

fn read_u16(
    acc: &gltf::Accessor,
    bin: &[u8],
    comps: usize,
    count: usize,
) -> Result<Vec<u16>, AssetError> {
    if comps_of(acc.dimensions()) != comps || acc.count() != count {
        return invalid(format!("accessor {} has the wrong shape", acc.index()));
    }
    let l = layout(acc, bin)?;
    let mut out = Vec::with_capacity(count * comps);
    for i in 0..count {
        for c in 0..comps {
            let o = l.base + i * l.stride + c * l.comp_size;
            out.push(match acc.data_type() {
                DataType::U8 => u16::from(l.data[o]),
                DataType::U16 => u16::from_le_bytes([l.data[o], l.data[o + 1]]),
                other => return invalid(format!("joint indices cannot be {other:?}")),
            });
        }
    }
    Ok(out)
}

fn read_indices(acc: &gltf::Accessor, bin: &[u8]) -> Result<Vec<u32>, AssetError> {
    if acc.dimensions() != Dimensions::Scalar {
        return invalid("index accessor is not scalar");
    }
    let l = layout(acc, bin)?;
    (0..acc.count())
        .map(|i| {
            let o = l.base + i * l.stride;
            match acc.data_type() {
                DataType::U8 => Ok(u32::from(l.data[o])),
                DataType::U16 => Ok(u32::from(u16::from_le_bytes([l.data[o], l.data[o + 1]]))),
                DataType::U32 => Ok(u32::from_le_bytes([
                    l.data[o],
                    l.data[o + 1],
                    l.data[o + 2],
                    l.data[o + 3],
                ])),
                other => invalid(format!("invalid index type {other:?}")),
            }
        })
        .collect()
}
