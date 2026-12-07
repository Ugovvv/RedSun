//! Backend-neutral model data and the glTF/GLB importer (ADR 0013).
//!
//! This crate knows nothing about renderers. It produces [`Model`] values (meshes, materials,
//! textures, a [`Skeleton`] and animation [`Clip`]s) that any backend can consume, and it can pose
//! a skinned mesh on the CPU ([`skin_mesh`]). The importer needs the default `import` feature;
//! without it the crate has no dependencies.

mod math;
mod model;
mod skeleton;

#[cfg(feature = "import")]
mod import;

pub use math::{Mat4, Trs};
pub use model::{ImportReport, Material, MeshData, Model, Texture};
pub use skeleton::{Channel, Clip, Interpolation, Joint, Path, Skeleton, skin_mesh};

#[cfg(feature = "import")]
pub use import::{AssetError, import_glb};
