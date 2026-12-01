//! Filesystem loading for complete, multi-scene projects.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::scene::{SceneDocument, SceneError, SceneRuntime};
use crate::{ManifestError, ProjectManifest, StableId};

/// A fully validated project, retaining each scene as an independent runtime.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadedProject {
    manifest: ProjectManifest,
    scenes: BTreeMap<StableId, SceneRuntime>,
}

impl LoadedProject {
    /// Returns the project manifest.
    #[must_use]
    pub const fn manifest(&self) -> &ProjectManifest {
        &self.manifest
    }

    /// Returns a scene runtime by scene ID.
    #[must_use]
    pub fn scene(&self, id: StableId) -> Option<&SceneRuntime> {
        self.scenes.get(&id)
    }

    /// Iterates scene runtimes in stable scene-ID order.
    pub fn scenes(&self) -> impl Iterator<Item = (StableId, &SceneRuntime)> {
        self.scenes.iter().map(|(id, scene)| (*id, scene))
    }
}

/// Loads a project manifest and all `*.scene.json` files in its `scenes` folder.
///
/// The loader builds all data in temporary variables. A malformed scene or
/// duplicate ID therefore never returns a partly loaded project.
///
/// # Errors
///
/// Returns a path-aware error for filesystem, manifest, scene or uniqueness
/// failures.
pub fn load_project(directory: &Path) -> Result<LoadedProject, ProjectLoadError> {
    let manifest_path = directory.join("project.toml");
    let manifest_text =
        fs::read_to_string(&manifest_path).map_err(|source| ProjectLoadError::Read {
            path: manifest_path.clone(),
            source,
        })?;
    let manifest =
        ProjectManifest::parse(&manifest_text).map_err(|source| ProjectLoadError::Manifest {
            path: manifest_path,
            source,
        })?;
    let scenes_directory = directory.join("scenes");
    let entries =
        fs::read_dir(&scenes_directory).map_err(|source| ProjectLoadError::ReadDirectory {
            path: scenes_directory.clone(),
            source,
        })?;
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|source| ProjectLoadError::ReadDirectory {
                path: scenes_directory.clone(),
                source,
            })?
            .path();
        if path.is_file() && path.to_string_lossy().ends_with(".scene.json") {
            paths.push(path);
        }
    }
    paths.sort();
    let mut scenes = BTreeMap::new();
    for path in paths {
        let text = fs::read_to_string(&path).map_err(|source| ProjectLoadError::Read {
            path: path.clone(),
            source,
        })?;
        let document =
            SceneDocument::parse_json(&text).map_err(|source| ProjectLoadError::Scene {
                path: path.clone(),
                source,
            })?;
        let id = document.scene_id;
        let runtime = document
            .into_runtime()
            .map_err(|source| ProjectLoadError::Scene {
                path: path.clone(),
                source,
            })?;
        if scenes.insert(id, runtime).is_some() {
            return Err(ProjectLoadError::DuplicateSceneId { path, id });
        }
    }
    Ok(LoadedProject { manifest, scenes })
}

/// Complete project loading failure.
#[derive(Debug)]
pub enum ProjectLoadError {
    /// A file could not be read.
    Read {
        /// Path read attempt.
        path: PathBuf,
        /// Operating-system error.
        source: std::io::Error,
    },
    /// The scenes folder could not be enumerated.
    ReadDirectory {
        /// Directory attempted.
        path: PathBuf,
        /// Operating-system error.
        source: std::io::Error,
    },
    /// The root manifest violates the project contract.
    Manifest {
        /// Manifest path.
        path: PathBuf,
        /// Validation failure.
        source: ManifestError,
    },
    /// A scene violates the scene contract.
    Scene {
        /// Scene path.
        path: PathBuf,
        /// Validation failure.
        source: SceneError,
    },
    /// Two scene files declare the same immutable identity.
    DuplicateSceneId {
        /// Second conflicting path.
        path: PathBuf,
        /// Duplicated identity.
        id: StableId,
    },
}

impl fmt::Display for ProjectLoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => {
                write!(formatter, "cannot read {}: {source}", path.display())
            }
            Self::ReadDirectory { path, source } => {
                write!(formatter, "cannot list {}: {source}", path.display())
            }
            Self::Manifest { path, source } => {
                write!(formatter, "invalid manifest {}: {source}", path.display())
            }
            Self::Scene { path, source } => {
                write!(formatter, "invalid scene {}: {source}", path.display())
            }
            Self::DuplicateSceneId { path, id } => write!(
                formatter,
                "scene {} duplicates scene ID {id}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for ProjectLoadError {}
