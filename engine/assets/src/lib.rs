//! RedSun Assets: asset import (GLB/glTF first) and validation.
//!
//! The importer never silences what it cannot import: everything skipped or
//! suspicious is reported in [`ImportReport::warnings`].

pub mod gltf_import;
pub mod meta;

pub use gltf_import::{import_glb, ImportedMaterial, ImportedMesh, ImportedModel, ImportedTexture, ImportReport};
