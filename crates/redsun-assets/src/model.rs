//! Plain data produced by importers.

/// One triangle mesh (a glTF primitive) with optional skinning data.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshData {
    /// Display name.
    pub name: String,
    /// Positions. Unskinned meshes have their node transform baked in; skinned meshes are in bind space.
    pub positions: Vec<[f32; 3]>,
    /// Unit normals, same length as `positions`.
    pub normals: Vec<[f32; 3]>,
    /// Texture coordinates exactly as stored (glTF origin: top-left). The material's UV transform is not applied.
    pub uvs: Vec<[f32; 2]>,
    /// Joint indices into [`crate::Skeleton::joints`], empty if the mesh is not skinned.
    pub joints: Vec<[u16; 4]>,
    /// Joint weights summing to 1, empty if the mesh is not skinned.
    pub weights: Vec<[f32; 4]>,
    /// Triangle list indices into the vertex arrays.
    pub indices: Vec<u32>,
    /// Index into [`Model::materials`], if any.
    pub material: Option<usize>,
}

impl MeshData {
    /// Whether the mesh carries joint indices and weights.
    #[must_use]
    pub fn is_skinned(&self) -> bool {
        !self.joints.is_empty() && self.joints.len() == self.positions.len()
    }
}

/// A decoded RGBA8 image.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    /// Width in texels.
    pub width: u32,
    /// Height in texels.
    pub height: u32,
    /// Row-major RGBA8, top row first.
    pub rgba: Vec<u8>,
    /// MIME type the image had inside the source file.
    pub mime: String,
}

/// A glTF metallic-roughness material (only the parts used today).
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Display name.
    pub name: String,
    /// Base colour multiplier, linear RGBA.
    pub base_color_factor: [f32; 4],
    /// Metallic multiplier.
    pub metallic: f32,
    /// Roughness multiplier.
    pub roughness: f32,
    /// Index into [`Model::textures`].
    pub base_color_texture: Option<usize>,
    /// Index into [`Model::textures`].
    pub metallic_roughness_texture: Option<usize>,
    /// Index into [`Model::textures`].
    pub normal_texture: Option<usize>,
    /// Whether back faces are drawn.
    pub double_sided: bool,
    /// `KHR_texture_transform` offset of the base colour texture (applied as `uv * scale + offset`).
    pub uv_offset: [f32; 2],
    /// `KHR_texture_transform` scale of the base colour texture.
    pub uv_scale: [f32; 2],
}

/// What an import found, including everything that was skipped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportReport {
    /// `sha256:<lowercase-hex>` of the source bytes (ADR 0006 form).
    pub source_sha256: String,
    /// Number of meshes (primitives).
    pub meshes: usize,
    /// Total vertices.
    pub vertices: usize,
    /// Total triangles.
    pub triangles: usize,
    /// Number of materials.
    pub materials: usize,
    /// Number of decoded textures.
    pub textures: usize,
    /// Number of joints in the skeleton (0 if none).
    pub joints: usize,
    /// Number of animation clips.
    pub clips: usize,
    /// glTF extensions the file uses.
    pub extensions_used: Vec<String>,
    /// Axis-aligned bounds of the (rest-pose) vertices: `(min, max)`.
    pub bounds: Option<([f32; 3], [f32; 3])>,
    /// Human-readable notes about anything not imported or suspicious. Never silently empty on loss.
    pub warnings: Vec<String>,
}

/// Everything imported from one source file.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// Meshes.
    pub meshes: Vec<MeshData>,
    /// Materials.
    pub materials: Vec<Material>,
    /// Decoded textures; material texture indices refer to this list.
    pub textures: Vec<Texture>,
    /// The skeleton, if the source has a skin.
    pub skeleton: Option<crate::Skeleton>,
    /// Animation clips targeting the skeleton.
    pub clips: Vec<crate::Clip>,
    /// Import report.
    pub report: ImportReport,
}
