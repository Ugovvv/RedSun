//! Filesystem loading for complete, multi-scene projects.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::package::{ChangeSet, ChangeSetError, Project};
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
    verify_assets(directory, &scenes)?;
    Ok(LoadedProject { manifest, scenes })
}

/// Commits one validated change set to one persisted scene with a durable backup.
///
/// The scene must be inside the project's `scenes` directory. The new document is
/// first written to `.redsun/staging`, then the original scene and change set are
/// recorded under `.redsun/history/<change-set-id>/` before the staged file
/// replaces the scene. If replacement fails, the staged file and pending record
/// are retained for a future recovery command.
///
/// # Errors
///
/// Returns an error without replacing the source scene if validation, planning,
/// staging, backup, or the final replacement fails.
pub fn apply_scene_change(
    directory: &Path,
    scene_path: &Path,
    change_set: &ChangeSet,
) -> Result<SceneCommit, SceneCommitError> {
    let loaded = load_project(directory).map_err(SceneCommitError::ProjectLoad)?;
    let (scene_path, relative_scene_path) = project_scene_path(directory, scene_path)?;
    let original = fs::read_to_string(&scene_path).map_err(|source| SceneCommitError::Io {
        path: scene_path.clone(),
        source,
    })?;
    let scene = SceneDocument::parse_json(&original).map_err(SceneCommitError::Scene)?;
    let mut project = Project::from_state(
        loaded.manifest().clone(),
        scene
            .clone()
            .into_state()
            .map_err(SceneCommitError::Scene)?,
    );
    project
        .apply_change_set(change_set)
        .map_err(SceneCommitError::ChangeSet)?;
    let planned = scene.from_state_preserving_components(project.state());
    let staged = planned.to_json().map_err(SceneCommitError::Scene)?;

    let redsun_directory = directory.join(".redsun");
    let staging_directory = redsun_directory.join("staging");
    let history_directory = redsun_directory
        .join("history")
        .join(change_set.id.to_string());
    let staged_path = staging_directory.join(format!("{}.scene.json", change_set.id));
    let pending_path = staging_directory.join(format!("{}.pending.json", change_set.id));
    if history_directory.exists() || staged_path.exists() || pending_path.exists() {
        return Err(SceneCommitError::ExistingCommit(change_set.id));
    }
    fs::create_dir_all(&staging_directory).map_err(|source| SceneCommitError::Io {
        path: staging_directory.clone(),
        source,
    })?;
    fs::write(&staged_path, &staged).map_err(|source| SceneCommitError::Io {
        path: staged_path.clone(),
        source,
    })?;
    SceneDocument::parse_json(&staged).map_err(SceneCommitError::Scene)?;

    fs::create_dir_all(&history_directory).map_err(|source| SceneCommitError::Io {
        path: history_directory.clone(),
        source,
    })?;
    let backup_path = history_directory.join("before.scene.json");
    fs::copy(&scene_path, &backup_path).map_err(|source| SceneCommitError::Io {
        path: backup_path,
        source,
    })?;
    let change_set_path = history_directory.join("change-set.json");
    fs::write(
        &change_set_path,
        change_set
            .to_json()
            .map_err(SceneCommitError::ChangeSetJson)?,
    )
    .map_err(|source| SceneCommitError::Io {
        path: change_set_path,
        source,
    })?;
    let pending = PendingSceneCommit {
        format_version: 1,
        change_set_id: change_set.id,
        scene_path: relative_scene_path.to_string_lossy().into_owned(),
    };
    let pending_json =
        serde_json::to_string_pretty(&pending).map_err(SceneCommitError::PendingSerialization)?;
    fs::write(&pending_path, format!("{pending_json}\n")).map_err(|source| {
        SceneCommitError::Io {
            path: pending_path.clone(),
            source,
        }
    })?;
    fs::rename(&staged_path, &scene_path).map_err(|source| SceneCommitError::Io {
        path: scene_path.clone(),
        source,
    })?;
    fs::remove_file(&pending_path).map_err(|source| SceneCommitError::Io {
        path: pending_path,
        source,
    })?;
    Ok(SceneCommit {
        change_set_id: change_set.id,
        scene_path,
        history_directory,
    })
}

fn project_scene_path(
    directory: &Path,
    scene_path: &Path,
) -> Result<(PathBuf, PathBuf), SceneCommitError> {
    let project_root = directory
        .canonicalize()
        .map_err(|source| SceneCommitError::Io {
            path: directory.into(),
            source,
        })?;
    let canonical_scene = scene_path
        .canonicalize()
        .map_err(|source| SceneCommitError::Io {
            path: scene_path.into(),
            source,
        })?;
    let scenes_root = project_root.join("scenes");
    if !canonical_scene.starts_with(&scenes_root)
        || !canonical_scene.to_string_lossy().ends_with(".scene.json")
    {
        return Err(SceneCommitError::SceneOutsideProject(canonical_scene));
    }
    let relative = canonical_scene
        .strip_prefix(&project_root)
        .expect("scene prefix was checked")
        .to_path_buf();
    Ok((canonical_scene, relative))
}

#[derive(Serialize)]
struct PendingSceneCommit {
    format_version: u32,
    change_set_id: StableId,
    scene_path: String,
}

/// Evidence of a persisted scene change.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SceneCommit {
    /// Change-set identity recorded in history.
    pub change_set_id: StableId,
    /// Scene file replaced by the staged document.
    pub scene_path: PathBuf,
    /// Directory containing the original scene and applied change set.
    pub history_directory: PathBuf,
}

/// Failure while staging or committing a change set to one scene.
#[derive(Debug)]
pub enum SceneCommitError {
    /// The project as a whole is not valid enough to modify.
    ProjectLoad(ProjectLoadError),
    /// The selected scene is not inside this project's `scenes` directory.
    SceneOutsideProject(PathBuf),
    /// The selected scene is malformed.
    Scene(SceneError),
    /// The change set cannot apply to the selected scene.
    ChangeSet(ChangeSetError),
    /// Change-set history JSON could not be serialized.
    ChangeSetJson(crate::package::ChangeSetJsonError),
    /// The pending journal could not be serialized.
    PendingSerialization(serde_json::Error),
    /// An expected filesystem action failed.
    Io {
        /// Filesystem path affected by the failed action.
        path: PathBuf,
        /// Operating-system error.
        source: std::io::Error,
    },
    /// A history or staging record already exists for this change-set identity.
    ExistingCommit(StableId),
}

impl fmt::Display for SceneCommitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ProjectLoad(source) => write!(formatter, "project is not valid: {source}"),
            Self::SceneOutsideProject(path) => write!(
                formatter,
                "scene {} is not a .scene.json file inside this project's scenes directory",
                path.display()
            ),
            Self::Scene(source) => write!(formatter, "invalid scene: {source}"),
            Self::ChangeSet(source) => write!(formatter, "change set cannot apply: {source}"),
            Self::ChangeSetJson(source) => {
                write!(formatter, "cannot serialize change set: {source}")
            }
            Self::PendingSerialization(source) => {
                write!(formatter, "cannot serialize pending commit: {source}")
            }
            Self::Io { path, source } => {
                write!(formatter, "cannot update {}: {source}", path.display())
            }
            Self::ExistingCommit(id) => write!(
                formatter,
                "change set {id} already has staging or history data"
            ),
        }
    }
}

impl std::error::Error for SceneCommitError {}

fn verify_assets(
    directory: &Path,
    scenes: &BTreeMap<StableId, SceneRuntime>,
) -> Result<(), ProjectLoadError> {
    for scene in scenes.values() {
        for resource in scene.state().resources() {
            let path = directory.join(&resource.path);
            let bytes = fs::read(&path).map_err(|source| ProjectLoadError::AssetRead {
                path: path.clone(),
                source,
            })?;
            let actual = format!("sha256:{:x}", Sha256::digest(bytes));
            if actual != resource.content_hash {
                return Err(ProjectLoadError::AssetHashMismatch {
                    path,
                    expected: resource.content_hash.clone(),
                    actual,
                });
            }
        }
    }
    Ok(())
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
    /// An asset declared by a scene could not be read.
    AssetRead {
        /// Asset path.
        path: PathBuf,
        /// Operating-system error.
        source: std::io::Error,
    },
    /// An asset no longer matches the immutable digest recorded by its scene.
    AssetHashMismatch {
        /// Asset path.
        path: PathBuf,
        /// Digest declared by the scene.
        expected: String,
        /// Digest calculated from the local bytes.
        actual: String,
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
            Self::AssetRead { path, source } => {
                write!(formatter, "cannot read asset {}: {source}", path.display())
            }
            Self::AssetHashMismatch {
                path,
                expected,
                actual,
            } => write!(
                formatter,
                "asset {} has digest {actual}, expected {expected}",
                path.display()
            ),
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    const PROJECT_ID: &str = "00000000-0000-0000-0000-000000000001";
    const SCENE_ID: &str = "00000000-0000-0000-0000-000000000002";
    const EMPTY_SCENE_ID: &str = "00000000-0000-0000-0000-000000000004";
    const HASH: &str = "sha256:b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9";

    fn temporary_project_directory() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after Unix epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "redsun-project-loader-{}-{nonce}",
            std::process::id()
        ))
    }

    fn write_fixture(directory: &Path) {
        fs::create_dir_all(directory.join("scenes")).expect("fixture scenes directory");
        fs::create_dir_all(directory.join("assets")).expect("fixture assets directory");
        fs::write(
            directory.join("project.toml"),
            format!(
                "format_version = 1\nproject_id = \"{PROJECT_ID}\"\nname = \"Fixture\"\nminimum_engine_version = \"0.1.0\"\n"
            ),
        )
        .expect("fixture manifest");
        fs::write(directory.join("assets/hello.txt"), "hello world").expect("fixture asset");
        fs::write(
            directory.join("scenes/main.scene.json"),
            format!(
                r#"{{"format_version":1,"scene_id":"{SCENE_ID}","name":"Main","entities":[],"resources":[{{"id":"00000000-0000-0000-0000-000000000003","kind":"Data","path":"assets/hello.txt","content_hash":"{HASH}"}}],"relations":[]}}"#
            ),
        )
        .expect("fixture scene");
        fs::write(
            directory.join("scenes/empty.scene.json"),
            format!(
                r#"{{"format_version":1,"scene_id":"{EMPTY_SCENE_ID}","name":"Empty","entities":[],"resources":[],"relations":[]}}"#
            ),
        )
        .expect("empty fixture scene");
    }

    #[test]
    fn loader_validates_asset_digest() {
        let directory = temporary_project_directory();
        write_fixture(&directory);
        let loaded = load_project(&directory).expect("valid fixture loads");
        assert_eq!(loaded.scenes().count(), 2);

        fs::write(directory.join("assets/hello.txt"), "modified").expect("modify fixture asset");
        assert!(matches!(
            load_project(&directory),
            Err(ProjectLoadError::AssetHashMismatch { .. })
        ));
        fs::remove_dir_all(&directory).expect("remove exact temporary fixture directory");
    }

    #[test]
    fn committing_a_scene_change_stages_and_records_a_backup() {
        let directory = temporary_project_directory();
        write_fixture(&directory);
        let change_set = ChangeSet {
            id: StableId::from_u128(5),
            target_project_id: StableId::from_u128(1),
            base_revision: crate::Revision::initial(),
            operations: vec![crate::Operation::CreateEntity {
                expected_revision: crate::Revision::initial(),
                id: StableId::from_u128(6),
                name: "Player".into(),
            }],
        };
        let scene_path = directory.join("scenes/empty.scene.json");
        let commit = apply_scene_change(&directory, &scene_path, &change_set)
            .expect("change set is committed");
        assert!(commit.history_directory.join("before.scene.json").is_file());
        assert!(commit.history_directory.join("change-set.json").is_file());
        assert!(
            !directory
                .join(".redsun/staging/00000000-0000-0000-0000-000000000005.pending.json")
                .exists()
        );
        let committed = SceneDocument::parse_json(
            &fs::read_to_string(&scene_path).expect("committed scene readable"),
        )
        .expect("committed scene valid")
        .into_state()
        .expect("committed state valid");
        assert!(committed.entity(StableId::from_u128(6)).is_some());
        fs::remove_dir_all(&directory).expect("remove exact temporary fixture directory");
    }
}
