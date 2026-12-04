//! Project-wide, multi-scene change transactions.
//!
//! A [`ProjectTransaction`] changes several scenes as one unit. It is guarded by
//! a [`ProjectRevision`], a digest derived from the canonical content of every
//! scene, so a plan made against stale project content can never be applied.
//!
//! Planning is pure and in memory. Persisting is journaled: every new scene is
//! staged and every original is copied to history before any scene is replaced,
//! so an interrupted commit can be resumed or rolled back from disk alone.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::package::{ChangeSet, ChangeSetError, Project};
use crate::project_io::{
    LoadedProject, ProjectLoadError, load_project, pending_scene_path, verify_assets,
};
use crate::scene::{SceneDocument, SceneError, SceneRuntime};
use crate::{Operation, Revision, StableId};

const REVISION_PREFIX: &str = "sha256:";
const REVISION_DOMAIN: &[u8] = b"redsun-project-revision-v1\n";
const JOURNAL_VERSION: u32 = 1;

/// A deterministic, persistent identity of a project's content.
///
/// It is derived, never stored as source of truth: the SHA-256 digest of the
/// project ID and of every scene's canonical JSON, in stable scene-ID order.
/// Scene content already includes the digest of each referenced asset, so asset
/// changes are covered. Whitespace, key order and file names do not matter.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProjectRevision(String);

impl ProjectRevision {
    /// Parses the canonical `sha256:<64 lower-case hex digits>` form.
    ///
    /// # Errors
    ///
    /// Returns an error for any other spelling.
    pub fn parse(value: &str) -> Result<Self, InvalidProjectRevision> {
        let digits = value
            .strip_prefix(REVISION_PREFIX)
            .ok_or(InvalidProjectRevision)?;
        if digits.len() == 64
            && digits
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidProjectRevision)
        }
    }

    /// Returns the canonical text form.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ProjectRevision {
    type Error = InvalidProjectRevision;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ProjectRevision> for String {
    fn from(revision: ProjectRevision) -> Self {
        revision.0
    }
}

impl fmt::Display for ProjectRevision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A project revision was not in the canonical `sha256:<hex>` form.
#[derive(Debug, Eq, PartialEq)]
pub struct InvalidProjectRevision;

impl fmt::Display for InvalidProjectRevision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .write_str("project revision must be `sha256:` followed by 64 lower-case hex digits")
    }
}

impl std::error::Error for InvalidProjectRevision {}

fn digest_scenes(project_id: StableId, scenes: &BTreeMap<StableId, String>) -> ProjectRevision {
    let mut hasher = Sha256::new();
    hasher.update(REVISION_DOMAIN);
    hasher.update(format!("{project_id}\n").as_bytes());
    for (scene_id, json) in scenes {
        let scene_digest = Sha256::digest(json.as_bytes());
        hasher.update(format!("{scene_id} {scene_digest:x}\n").as_bytes());
    }
    ProjectRevision(format!("{REVISION_PREFIX}{:x}", hasher.finalize()))
}

fn canonical_scenes(project: &LoadedProject) -> Result<BTreeMap<StableId, String>, SceneError> {
    project
        .scenes()
        .map(|(id, scene)| {
            Ok((
                id,
                SceneDocument::from_runtime(id, scene.name(), scene).to_json()?,
            ))
        })
        .collect()
}

/// Derives the current content revision of a loaded project.
///
/// # Errors
///
/// Returns an error only if a scene cannot be serialized canonically.
pub fn project_revision(project: &LoadedProject) -> Result<ProjectRevision, SceneError> {
    Ok(digest_scenes(
        project.manifest().project_id,
        &canonical_scenes(project)?,
    ))
}

/// Ordered operations for one scene of a transaction.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SceneChange {
    /// Scene to modify.
    pub scene_id: StableId,
    /// Required semantic revision of the loaded scene before the operations.
    pub base_revision: Revision,
    /// Ordered operations, applied atomically with the rest of the transaction.
    pub operations: Vec<Operation>,
}

/// A change to several scenes that is applied entirely or not at all.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectTransaction {
    /// Immutable identity used for staging, history and diagnostics.
    pub id: StableId,
    /// Project this transaction may modify.
    pub target_project_id: StableId,
    /// Project content this transaction was planned against.
    pub expected_project_revision: ProjectRevision,
    /// Scene changes; applied in stable scene-ID order whatever the file order.
    pub scenes: Vec<SceneChange>,
}

impl ProjectTransaction {
    /// Decodes a strict UTF-8 JSON transaction document.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid JSON, unknown fields or a malformed revision.
    pub fn parse_json(input: &str) -> Result<Self, TransactionError> {
        serde_json::from_str(input).map_err(TransactionError::Json)
    }

    /// Writes deterministic pretty JSON with a final newline.
    ///
    /// # Errors
    ///
    /// Returns an error only when serialization fails.
    pub fn to_json(&self) -> Result<String, TransactionError> {
        let mut json = serde_json::to_string_pretty(self).map_err(TransactionError::Json)?;
        json.push('\n');
        Ok(json)
    }
}

/// One scene's planned replacement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedScene {
    /// Scene identity.
    pub scene_id: StableId,
    /// Project-relative, `/`-separated scene file.
    pub path: String,
    /// Canonical JSON that will replace the file.
    pub json: String,
    /// The planned scene, already parsed and validated as a runtime.
    pub runtime: SceneRuntime,
}

/// The validated, side-effect-free result of planning a transaction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedTransaction {
    /// Transaction identity.
    pub transaction_id: StableId,
    /// Revision the project has now.
    pub current_revision: ProjectRevision,
    /// Revision the project will have after a successful commit.
    pub resulting_revision: ProjectRevision,
    /// Replaced scenes in stable scene-ID order.
    pub scenes: Vec<PlannedScene>,
}

/// Plans a transaction against a loaded project without touching anything.
///
/// # Errors
///
/// Returns an error if the target is wrong, the transaction is empty or
/// duplicates a scene, the project changed since planning, a scene is unknown,
/// or any scene's operations cannot apply. Nothing is partly planned.
pub fn plan_transaction(
    project: &LoadedProject,
    transaction: &ProjectTransaction,
) -> Result<PlannedTransaction, TransactionError> {
    let manifest = project.manifest();
    if transaction.target_project_id != manifest.project_id {
        return Err(TransactionError::WrongTarget {
            expected: manifest.project_id,
            actual: transaction.target_project_id,
        });
    }
    if transaction.scenes.is_empty() {
        return Err(TransactionError::EmptyTransaction);
    }
    let mut changes = BTreeMap::new();
    for change in &transaction.scenes {
        if change.operations.is_empty() {
            return Err(TransactionError::EmptySceneChange(change.scene_id));
        }
        if changes.insert(change.scene_id, change).is_some() {
            return Err(TransactionError::DuplicateScene(change.scene_id));
        }
    }
    let mut documents = canonical_scenes(project).map_err(TransactionError::Scene)?;
    let current_revision = digest_scenes(manifest.project_id, &documents);
    if transaction.expected_project_revision != current_revision {
        return Err(TransactionError::StaleProjectRevision {
            expected: transaction.expected_project_revision.clone(),
            actual: current_revision,
        });
    }
    let mut scenes = Vec::with_capacity(changes.len());
    for (scene_id, change) in changes {
        let (Some(runtime), Some(path)) = (project.scene(scene_id), project.scene_file(scene_id))
        else {
            return Err(TransactionError::UnknownScene(scene_id));
        };
        let mut scene_project = Project::from_state(manifest.clone(), runtime.state().clone());
        scene_project
            .apply_change_set(&ChangeSet {
                id: transaction.id,
                target_project_id: manifest.project_id,
                base_revision: change.base_revision,
                operations: change.operations.clone(),
            })
            .map_err(|source| TransactionError::SceneChange { scene_id, source })?;
        let json = SceneDocument::from_runtime(scene_id, runtime.name(), runtime)
            .from_state_preserving_components(scene_project.state())
            .to_json()
            .map_err(TransactionError::Scene)?;
        let planned_runtime = SceneDocument::parse_json(&json)
            .and_then(SceneDocument::into_runtime)
            .map_err(TransactionError::Scene)?;
        documents.insert(scene_id, json.clone());
        scenes.push(PlannedScene {
            scene_id,
            path: path.to_owned(),
            json,
            runtime: planned_runtime,
        });
    }
    Ok(PlannedTransaction {
        transaction_id: transaction.id,
        current_revision,
        resulting_revision: digest_scenes(manifest.project_id, &documents),
        scenes,
    })
}

/// Loads a project and plans a transaction, including the asset check.
///
/// Planned scenes may reference new resources; their files must exist and match
/// the declared SHA-256 digest before anything is written.
///
/// # Errors
///
/// Returns any project-load or planning error, or an asset error for a planned
/// scene. The project directory is not modified.
pub fn plan_project_transaction(
    directory: &Path,
    transaction: &ProjectTransaction,
) -> Result<PlannedTransaction, TransactionError> {
    let loaded = load_project(directory).map_err(TransactionError::Load)?;
    let plan = plan_transaction(&loaded, transaction)?;
    let runtimes = plan
        .scenes
        .iter()
        .map(|scene| (scene.scene_id, scene.runtime.clone()))
        .collect();
    verify_assets(directory, &runtimes).map_err(TransactionError::Load)?;
    Ok(plan)
}

/// A transaction whose scenes are staged and whose originals are backed up.
///
/// The project is unchanged until [`commit_staged`] runs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StagedTransaction {
    plan: PlannedTransaction,
    root: PathBuf,
}

impl StagedTransaction {
    /// Returns the validated plan that was staged.
    #[must_use]
    pub const fn plan(&self) -> &PlannedTransaction {
        &self.plan
    }
}

/// Evidence of a completed transaction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransactionCommit {
    /// Transaction identity recorded in history.
    pub transaction_id: StableId,
    /// Revision before the commit.
    pub previous_revision: ProjectRevision,
    /// Revision after the commit, verified by reloading the project.
    pub resulting_revision: ProjectRevision,
    /// Scenes that were replaced, in stable scene-ID order.
    pub scene_ids: Vec<StableId>,
    /// Directory holding the original scenes and the transaction document.
    pub history_directory: PathBuf,
}

/// Stages a transaction: validates it, writes every new scene, backs up every
/// original and records a journal. The project itself is not modified.
///
/// Any failure removes the partial staging and history it created.
///
/// # Errors
///
/// Returns an error if planning fails, the transaction ID was used before, or a
/// filesystem action fails.
pub fn stage_transaction(
    directory: &Path,
    transaction: &ProjectTransaction,
) -> Result<StagedTransaction, TransactionError> {
    let root = directory
        .canonicalize()
        .map_err(|source| TransactionError::Io {
            path: directory.into(),
            source,
        })?;
    let staging = staging_directory(&root, transaction.id);
    let history = history_directory(&root, transaction.id);
    // A reused identity is reported first: it is the most precise explanation
    // for a replayed transaction, which would otherwise look merely stale.
    if staging.exists() || history.exists() {
        return Err(TransactionError::ExistingTransaction(transaction.id));
    }
    let plan = plan_project_transaction(directory, transaction)?;
    let written = write_staging(&root, &staging, &history, transaction, &plan);
    if let Err(error) = written {
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_dir_all(&history);
        return Err(error);
    }
    Ok(StagedTransaction { plan, root })
}

fn write_staging(
    root: &Path,
    staging: &Path,
    history: &Path,
    transaction: &ProjectTransaction,
    plan: &PlannedTransaction,
) -> Result<(), TransactionError> {
    let before = history.join("before");
    for directory in [staging, before.as_path()] {
        fs::create_dir_all(directory).map_err(|source| TransactionError::Io {
            path: directory.into(),
            source,
        })?;
    }
    for scene in &plan.scenes {
        write_new(
            &staged_scene_path(staging, scene.scene_id),
            scene.json.as_bytes(),
        )?;
        let backup = scene_copy_path(&before, scene.scene_id);
        fs::copy(root.join(&scene.path), &backup).map_err(|source| TransactionError::Io {
            path: backup,
            source,
        })?;
    }
    write_new(
        &history.join("transaction.json"),
        transaction.to_json()?.as_bytes(),
    )?;
    let journal = TransactionJournal {
        format_version: JOURNAL_VERSION,
        transaction_id: transaction.id,
        expected_project_revision: plan.current_revision.clone(),
        resulting_project_revision: plan.resulting_revision.clone(),
        scenes: plan
            .scenes
            .iter()
            .map(|scene| JournalScene {
                scene_id: scene.scene_id,
                scene_path: scene.path.clone(),
            })
            .collect(),
    };
    let text = serde_json::to_string_pretty(&journal).map_err(TransactionError::Json)?;
    write_new(
        &staging.join("journal.json"),
        format!("{text}\n").as_bytes(),
    )
}

/// Replaces every staged scene, then verifies the project by reloading it.
///
/// # Errors
///
/// Returns an error if a replacement fails or the reloaded project does not
/// have the planned revision. In both cases the journal is retained so that
/// [`recover_transaction`] can resume or roll back.
pub fn commit_staged(staged: &StagedTransaction) -> Result<TransactionCommit, TransactionError> {
    let id = staged.plan.transaction_id;
    let staging = staging_directory(&staged.root, id);
    for scene in &staged.plan.scenes {
        replace_scene(
            &staged_scene_path(&staging, scene.scene_id),
            &staged.root.join(&scene.path),
        )?;
    }
    verify_revision(&staged.root, &staged.plan.resulting_revision)?;
    remove_staging(&staging)?;
    Ok(TransactionCommit {
        transaction_id: id,
        previous_revision: staged.plan.current_revision.clone(),
        resulting_revision: staged.plan.resulting_revision.clone(),
        scene_ids: staged
            .plan
            .scenes
            .iter()
            .map(|scene| scene.scene_id)
            .collect(),
        history_directory: history_directory(&staged.root, id),
    })
}

/// Stages and commits a transaction.
///
/// # Errors
///
/// Returns any staging or commit error; see [`stage_transaction`] and
/// [`commit_staged`].
pub fn apply_transaction(
    directory: &Path,
    transaction: &ProjectTransaction,
) -> Result<TransactionCommit, TransactionError> {
    commit_staged(&stage_transaction(directory, transaction)?)
}

/// Explicit way to resolve an interrupted transaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransactionRecovery {
    /// Replace every scene that is still staged, completing the commit.
    Resume,
    /// Restore every scene from its backup, returning to the original project.
    Rollback,
}

/// Evidence of a completed recovery.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransactionRecoveryReport {
    /// Transaction identity resolved by the action.
    pub transaction_id: StableId,
    /// Action performed.
    pub action: TransactionRecovery,
    /// Verified revision of the project after recovery.
    pub revision: ProjectRevision,
}

/// Resolves an interrupted transaction from its journal.
///
/// `Resume` is idempotent: a scene that was already replaced is skipped.
/// `Rollback` first checks that every backup exists, so it either has all the
/// data it needs or changes nothing. Both verify the resulting revision.
///
/// # Errors
///
/// Returns an error if the journal is missing, malformed or unsafe, a backup or
/// staged file is missing or invalid, a filesystem action fails, or the project
/// does not end at the expected revision.
pub fn recover_transaction(
    directory: &Path,
    transaction_id: StableId,
    action: TransactionRecovery,
) -> Result<TransactionRecoveryReport, TransactionError> {
    let root = directory
        .canonicalize()
        .map_err(|source| TransactionError::Io {
            path: directory.into(),
            source,
        })?;
    let staging = staging_directory(&root, transaction_id);
    let journal_path = staging.join("journal.json");
    let text = fs::read_to_string(&journal_path).map_err(|source| TransactionError::Io {
        path: journal_path.clone(),
        source,
    })?;
    let journal: TransactionJournal =
        serde_json::from_str(&text).map_err(TransactionError::Json)?;
    if journal.format_version != JOURNAL_VERSION || journal.transaction_id != transaction_id {
        return Err(TransactionError::InvalidJournal(journal_path));
    }
    let mut targets = Vec::with_capacity(journal.scenes.len());
    for scene in &journal.scenes {
        let target = pending_scene_path(&root, &scene.scene_path)
            .map_err(|_| TransactionError::InvalidJournal(journal_path.clone()))?;
        targets.push((scene.scene_id, target));
    }
    let expected = match action {
        TransactionRecovery::Resume => {
            resume_scenes(&staging, &targets)?;
            &journal.resulting_project_revision
        }
        TransactionRecovery::Rollback => {
            rollback_scenes(
                &staging,
                &history_directory(&root, transaction_id),
                &targets,
            )?;
            &journal.expected_project_revision
        }
    };
    verify_revision(&root, expected)?;
    remove_staging(&staging)?;
    Ok(TransactionRecoveryReport {
        transaction_id,
        action,
        revision: expected.clone(),
    })
}

fn resume_scenes(staging: &Path, targets: &[(StableId, PathBuf)]) -> Result<(), TransactionError> {
    for (scene_id, target) in targets {
        let staged = staged_scene_path(staging, *scene_id);
        if !staged.exists() {
            continue;
        }
        let text = fs::read_to_string(&staged).map_err(|source| TransactionError::Io {
            path: staged.clone(),
            source,
        })?;
        SceneDocument::parse_json(&text).map_err(TransactionError::Scene)?;
        replace_scene(&staged, target)?;
    }
    Ok(())
}

fn rollback_scenes(
    staging: &Path,
    history: &Path,
    targets: &[(StableId, PathBuf)],
) -> Result<(), TransactionError> {
    let before = history.join("before");
    for (scene_id, _) in targets {
        let backup = scene_copy_path(&before, *scene_id);
        if !backup.is_file() {
            return Err(TransactionError::MissingBackup(backup));
        }
    }
    for (scene_id, target) in targets {
        let backup = scene_copy_path(&before, *scene_id);
        let restore = staging.join(format!("{scene_id}.rollback"));
        fs::copy(&backup, &restore).map_err(|source| TransactionError::Io {
            path: backup,
            source,
        })?;
        replace_scene(&restore, target)?;
        let _ = fs::remove_file(staged_scene_path(staging, *scene_id));
    }
    Ok(())
}

fn replace_scene(from: &Path, to: &Path) -> Result<(), TransactionError> {
    fs::rename(from, to).map_err(|source| TransactionError::Io {
        path: to.into(),
        source,
    })
}

fn verify_revision(root: &Path, expected: &ProjectRevision) -> Result<(), TransactionError> {
    let reloaded = load_project(root).map_err(TransactionError::Load)?;
    let actual = project_revision(&reloaded).map_err(TransactionError::Scene)?;
    if &actual == expected {
        Ok(())
    } else {
        Err(TransactionError::RevisionMismatch {
            expected: expected.clone(),
            actual,
        })
    }
}

fn remove_staging(staging: &Path) -> Result<(), TransactionError> {
    fs::remove_dir_all(staging).map_err(|source| TransactionError::Io {
        path: staging.into(),
        source,
    })
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), TransactionError> {
    let io = |source| TransactionError::Io {
        path: path.into(),
        source,
    };
    let mut file = File::create_new(path).map_err(io)?;
    file.write_all(bytes).map_err(io)?;
    file.sync_all().map_err(io)
}

fn staging_directory(root: &Path, id: StableId) -> PathBuf {
    root.join(".redsun/staging").join(id.to_string())
}

fn history_directory(root: &Path, id: StableId) -> PathBuf {
    root.join(".redsun/history").join(id.to_string())
}

fn staged_scene_path(staging: &Path, scene_id: StableId) -> PathBuf {
    staging.join(format!("{scene_id}.scene.json"))
}

fn scene_copy_path(directory: &Path, scene_id: StableId) -> PathBuf {
    directory.join(format!("{scene_id}.scene.json"))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TransactionJournal {
    format_version: u32,
    transaction_id: StableId,
    expected_project_revision: ProjectRevision,
    resulting_project_revision: ProjectRevision,
    scenes: Vec<JournalScene>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct JournalScene {
    scene_id: StableId,
    scene_path: String,
}

/// Failure while planning, staging, committing or recovering a transaction.
#[derive(Debug)]
pub enum TransactionError {
    /// The project is not valid enough to modify, or an asset check failed.
    Load(ProjectLoadError),
    /// A scene could not be serialized or validated.
    Scene(SceneError),
    /// A transaction or journal document is malformed.
    Json(serde_json::Error),
    /// The transaction targets a different project.
    WrongTarget {
        /// Project being modified.
        expected: StableId,
        /// Project named by the transaction.
        actual: StableId,
    },
    /// The transaction changes no scene.
    EmptyTransaction,
    /// A scene entry carries no operations.
    EmptySceneChange(StableId),
    /// A scene appears more than once.
    DuplicateScene(StableId),
    /// The transaction names a scene the project does not have.
    UnknownScene(StableId),
    /// The project changed since the transaction was planned.
    StaleProjectRevision {
        /// Revision the transaction was planned against.
        expected: ProjectRevision,
        /// Revision the project has now.
        actual: ProjectRevision,
    },
    /// A scene's operations cannot apply.
    SceneChange {
        /// Scene whose operations failed.
        scene_id: StableId,
        /// Underlying failure.
        source: ChangeSetError,
    },
    /// Staging or history already exists for this transaction identity.
    ExistingTransaction(StableId),
    /// A journal has an unsupported version, identity or unsafe path.
    InvalidJournal(PathBuf),
    /// A backup needed for rollback is missing.
    MissingBackup(PathBuf),
    /// The project does not have the revision the operation promised.
    RevisionMismatch {
        /// Required revision.
        expected: ProjectRevision,
        /// Revision found after reloading.
        actual: ProjectRevision,
    },
    /// A filesystem action failed.
    Io {
        /// Path affected by the failed action.
        path: PathBuf,
        /// Operating-system error.
        source: std::io::Error,
    },
}

impl fmt::Display for TransactionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(source) => write!(formatter, "project is not valid: {source}"),
            Self::Scene(source) => write!(formatter, "invalid scene: {source}"),
            Self::Json(source) => write!(formatter, "invalid JSON document: {source}"),
            Self::WrongTarget { expected, actual } => write!(
                formatter,
                "transaction targets project {actual}, not {expected}"
            ),
            Self::EmptyTransaction => formatter.write_str("transaction changes no scene"),
            Self::EmptySceneChange(id) => write!(formatter, "scene {id} has no operations"),
            Self::DuplicateScene(id) => write!(formatter, "scene {id} appears more than once"),
            Self::UnknownScene(id) => write!(formatter, "project has no scene {id}"),
            Self::StaleProjectRevision { expected, actual } => write!(
                formatter,
                "project changed since planning: expected {expected}, found {actual}"
            ),
            Self::SceneChange { scene_id, source } => {
                write!(formatter, "scene {scene_id} cannot change: {source}")
            }
            Self::ExistingTransaction(id) => write!(
                formatter,
                "transaction {id} already has staging or history data"
            ),
            Self::InvalidJournal(path) => {
                write!(
                    formatter,
                    "invalid transaction journal near {}",
                    path.display()
                )
            }
            Self::MissingBackup(path) => {
                write!(formatter, "rollback backup {} is missing", path.display())
            }
            Self::RevisionMismatch { expected, actual } => write!(
                formatter,
                "project has revision {actual}, expected {expected}"
            ),
            Self::Io { path, source } => {
                write!(formatter, "cannot update {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for TransactionError {}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    const PROJECT_ID: u128 = 1;
    const SCENE_A: u128 = 2;
    const SCENE_B: u128 = 4;
    const ENTITY: u128 = 0x10;
    const HASH: &str = "sha256:b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9";

    fn id(value: u128) -> StableId {
        StableId::from_u128(value)
    }

    fn temporary_directory() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after Unix epoch")
            .as_nanos();
        std::env::temp_dir().join(format!("redsun-transaction-{}-{nonce}", std::process::id()))
    }

    /// Scene A has one entity and one resource (loaded revision 2); scene B is empty.
    fn fixture() -> PathBuf {
        let directory = temporary_directory();
        fs::create_dir_all(directory.join("scenes")).expect("scenes directory");
        fs::create_dir_all(directory.join("assets")).expect("assets directory");
        fs::write(
            directory.join("project.toml"),
            format!(
                "format_version = 1\nproject_id = \"{}\"\nname = \"Fixture\"\nminimum_engine_version = \"0.1.0\"\n",
                id(PROJECT_ID)
            ),
        )
        .expect("manifest");
        fs::write(directory.join("assets/hello.txt"), "hello world").expect("asset");
        fs::write(
            directory.join("scenes/a.scene.json"),
            format!(
                r#"{{"format_version":1,"scene_id":"{}","name":"A","entities":[{{"id":"{}","name":"Existing"}}],"resources":[{{"id":"{}","kind":"Data","path":"assets/hello.txt","content_hash":"{HASH}"}}],"relations":[]}}"#,
                id(SCENE_A),
                id(ENTITY),
                id(0x11)
            ),
        )
        .expect("scene A");
        fs::write(
            directory.join("scenes/b.scene.json"),
            format!(
                r#"{{"format_version":1,"scene_id":"{}","name":"B","entities":[],"resources":[],"relations":[]}}"#,
                id(SCENE_B)
            ),
        )
        .expect("scene B");
        directory
    }

    fn revision_of(directory: &Path) -> ProjectRevision {
        project_revision(&load_project(directory).expect("fixture loads")).expect("revision")
    }

    fn rename_in_a(name: &str) -> SceneChange {
        SceneChange {
            scene_id: id(SCENE_A),
            base_revision: Revision::from_raw(2),
            operations: vec![Operation::RenameEntity {
                expected_revision: Revision::from_raw(2),
                id: id(ENTITY),
                name: name.into(),
            }],
        }
    }

    fn create_in_b(entity: u128, name: &str) -> SceneChange {
        SceneChange {
            scene_id: id(SCENE_B),
            base_revision: Revision::initial(),
            operations: vec![Operation::CreateEntity {
                expected_revision: Revision::initial(),
                id: id(entity),
                name: name.into(),
            }],
        }
    }

    fn transaction(
        directory: &Path,
        transaction_id: u128,
        scenes: Vec<SceneChange>,
    ) -> ProjectTransaction {
        ProjectTransaction {
            id: id(transaction_id),
            target_project_id: id(PROJECT_ID),
            expected_project_revision: revision_of(directory),
            scenes,
        }
    }

    fn two_scene_transaction(directory: &Path, transaction_id: u128) -> ProjectTransaction {
        transaction(
            directory,
            transaction_id,
            vec![create_in_b(0x20, "Player"), rename_in_a("Renamed")],
        )
    }

    fn read(directory: &Path, relative: &str) -> String {
        fs::read_to_string(directory.join(relative)).expect("file readable")
    }

    fn cleanup(directory: &Path) {
        fs::remove_dir_all(directory).expect("remove exact temporary fixture directory");
    }

    #[test]
    fn revision_ignores_formatting_but_tracks_content() {
        let directory = fixture();
        let original = revision_of(&directory);
        assert_eq!(original, revision_of(&directory));

        let loaded = load_project(&directory).expect("loads");
        let canonical = SceneDocument::from_runtime(
            id(SCENE_A),
            "A",
            loaded.scene(id(SCENE_A)).expect("scene A"),
        )
        .to_json()
        .expect("canonical JSON");
        fs::write(directory.join("scenes/a.scene.json"), canonical).expect("reformat scene");
        assert_eq!(
            original,
            revision_of(&directory),
            "formatting must not matter"
        );

        let renamed = read(&directory, "scenes/a.scene.json").replace("Existing", "Different");
        fs::write(directory.join("scenes/a.scene.json"), renamed).expect("edit scene");
        assert_ne!(original, revision_of(&directory), "content must matter");
        cleanup(&directory);
    }

    #[test]
    fn revision_text_form_is_strict() {
        let directory = fixture();
        let revision = revision_of(&directory);
        assert_eq!(ProjectRevision::parse(revision.as_str()), Ok(revision));
        for bad in [
            "",
            "sha256:",
            "sha256:ABC",
            "md5:00",
            &format!("sha256:{}", "g".repeat(64)),
        ] {
            assert_eq!(
                ProjectRevision::parse(bad),
                Err(InvalidProjectRevision),
                "{bad}"
            );
        }
        cleanup(&directory);
    }

    #[test]
    fn plan_is_pure_and_predicts_the_committed_revision() {
        let directory = fixture();
        let before = revision_of(&directory);
        let scene_a = read(&directory, "scenes/a.scene.json");
        let plan = plan_project_transaction(&directory, &two_scene_transaction(&directory, 0x30))
            .expect("plan succeeds");
        assert_eq!(plan.current_revision, before);
        assert_ne!(plan.resulting_revision, before);
        assert_eq!(plan.scenes.len(), 2);
        assert!(
            plan.scenes[0].scene_id < plan.scenes[1].scene_id,
            "stable order"
        );
        assert_eq!(read(&directory, "scenes/a.scene.json"), scene_a);
        assert!(
            !directory.join(".redsun").exists(),
            "planning writes nothing"
        );
        cleanup(&directory);
    }

    #[test]
    fn structural_and_precondition_errors_are_explicit() {
        let directory = fixture();
        let revision = revision_of(&directory);
        let valid = two_scene_transaction(&directory, 0x31);

        let mut wrong_target = valid.clone();
        wrong_target.target_project_id = id(99);
        assert!(matches!(
            plan_project_transaction(&directory, &wrong_target),
            Err(TransactionError::WrongTarget { .. })
        ));

        let mut stale = valid.clone();
        stale.expected_project_revision =
            ProjectRevision::parse(&format!("sha256:{}", "0".repeat(64))).expect("valid form");
        assert!(matches!(
            plan_project_transaction(&directory, &stale),
            Err(TransactionError::StaleProjectRevision { .. })
        ));

        let empty = transaction(&directory, 0x32, Vec::new());
        assert!(matches!(
            plan_project_transaction(&directory, &empty),
            Err(TransactionError::EmptyTransaction)
        ));

        let mut no_operations = create_in_b(0x20, "Player");
        no_operations.operations.clear();
        assert!(matches!(
            plan_project_transaction(
                &directory,
                &transaction(&directory, 0x33, vec![no_operations])
            ),
            Err(TransactionError::EmptySceneChange(_))
        ));

        let duplicate = transaction(
            &directory,
            0x34,
            vec![create_in_b(0x20, "One"), create_in_b(0x21, "Two")],
        );
        assert!(matches!(
            plan_project_transaction(&directory, &duplicate),
            Err(TransactionError::DuplicateScene(_))
        ));

        let mut unknown = create_in_b(0x20, "Player");
        unknown.scene_id = id(77);
        assert!(matches!(
            plan_project_transaction(&directory, &transaction(&directory, 0x35, vec![unknown])),
            Err(TransactionError::UnknownScene(_))
        ));
        assert_eq!(revision, revision_of(&directory));
        cleanup(&directory);
    }

    #[test]
    fn one_failing_scene_leaves_every_scene_unchanged() {
        let directory = fixture();
        let scene_a = read(&directory, "scenes/a.scene.json");
        let scene_b = read(&directory, "scenes/b.scene.json");
        let mut bad_b = create_in_b(0x20, "Player");
        bad_b.base_revision = Revision::from_raw(5);
        let failing = transaction(&directory, 0x36, vec![rename_in_a("Renamed"), bad_b]);

        assert!(matches!(
            apply_transaction(&directory, &failing),
            Err(TransactionError::SceneChange { .. })
        ));
        assert_eq!(read(&directory, "scenes/a.scene.json"), scene_a);
        assert_eq!(read(&directory, "scenes/b.scene.json"), scene_b);
        assert!(
            !directory.join(".redsun").exists(),
            "no residue after a failed plan"
        );
        cleanup(&directory);
    }

    #[test]
    fn missing_asset_for_a_new_resource_is_rejected_before_any_write() {
        let directory = fixture();
        let missing = SceneChange {
            scene_id: id(SCENE_B),
            base_revision: Revision::initial(),
            operations: vec![Operation::CreateResource {
                expected_revision: Revision::initial(),
                id: id(0x40),
                kind: crate::ResourceKind::Data,
                path: "assets/absent.txt".into(),
                content_hash: HASH.into(),
            }],
        };
        let before = revision_of(&directory);
        let result = apply_transaction(&directory, &transaction(&directory, 0x37, vec![missing]));
        assert!(matches!(
            result,
            Err(TransactionError::Load(ProjectLoadError::AssetRead { .. }))
        ));
        assert_eq!(before, revision_of(&directory));
        assert!(!directory.join(".redsun").exists());
        cleanup(&directory);
    }

    #[test]
    fn apply_commits_every_scene_and_matches_the_plan() {
        let directory = fixture();
        let original_a = read(&directory, "scenes/a.scene.json");
        let tx = two_scene_transaction(&directory, 0x38);
        let plan = plan_project_transaction(&directory, &tx).expect("plan");

        let commit = apply_transaction(&directory, &tx).expect("commit succeeds");
        assert_eq!(commit.previous_revision, plan.current_revision);
        assert_eq!(commit.resulting_revision, plan.resulting_revision);
        assert_eq!(commit.resulting_revision, revision_of(&directory));
        assert_eq!(commit.scene_ids, vec![id(SCENE_A), id(SCENE_B)]);
        assert!(read(&directory, "scenes/a.scene.json").contains("Renamed"));
        assert!(read(&directory, "scenes/b.scene.json").contains("Player"));

        let history = format!(".redsun/history/{}", tx.id);
        assert_eq!(
            read(
                &directory,
                &format!("{history}/before/{}.scene.json", id(SCENE_A))
            ),
            original_a
        );
        assert_eq!(
            ProjectTransaction::parse_json(&read(
                &directory,
                &format!("{history}/transaction.json")
            ))
            .expect("recorded transaction parses"),
            tx
        );
        assert!(
            !directory
                .join(format!(".redsun/staging/{}", tx.id))
                .exists()
        );
        cleanup(&directory);
    }

    #[test]
    fn replaying_a_transaction_is_rejected_as_already_applied() {
        let directory = fixture();
        let tx = two_scene_transaction(&directory, 0x39);
        apply_transaction(&directory, &tx).expect("first application");
        assert!(matches!(
            apply_transaction(&directory, &tx),
            Err(TransactionError::ExistingTransaction(_))
        ));
        cleanup(&directory);
    }

    #[test]
    fn a_plan_made_before_another_commit_is_rejected_as_stale() {
        let directory = fixture();
        let first = two_scene_transaction(&directory, 0x42);
        let competing = transaction(&directory, 0x43, vec![create_in_b(0x21, "Competitor")]);
        apply_transaction(&directory, &first).expect("first application");
        let committed = revision_of(&directory);

        assert!(matches!(
            apply_transaction(&directory, &competing),
            Err(TransactionError::StaleProjectRevision { .. })
        ));
        assert_eq!(
            committed,
            revision_of(&directory),
            "the competitor changed nothing"
        );
        assert!(
            !directory
                .join(format!(".redsun/history/{}", competing.id))
                .exists()
        );
        cleanup(&directory);
    }

    #[test]
    fn a_reused_transaction_id_is_rejected() {
        let directory = fixture();
        let first = two_scene_transaction(&directory, 0x3a);
        apply_transaction(&directory, &first).expect("first application");
        let second = transaction(&directory, 0x3a, vec![create_in_b(0x21, "Second")]);
        assert!(matches!(
            apply_transaction(&directory, &second),
            Err(TransactionError::ExistingTransaction(_))
        ));
        cleanup(&directory);
    }

    /// Stages a transaction and replaces only scene A, as if the process died.
    fn interrupt_after_first_replacement(
        directory: &Path,
        transaction_id: u128,
    ) -> ProjectTransaction {
        let tx = two_scene_transaction(directory, transaction_id);
        let staged = stage_transaction(directory, &tx).expect("staged");
        let first = &staged.plan().scenes[0];
        assert_eq!(first.scene_id, id(SCENE_A));
        let staging = staging_directory(&staged.root, tx.id);
        replace_scene(
            &staged_scene_path(&staging, first.scene_id),
            &staged.root.join(&first.path),
        )
        .expect("first replacement");
        tx
    }

    #[test]
    fn staging_alone_does_not_change_the_project() {
        let directory = fixture();
        let before = revision_of(&directory);
        let tx = two_scene_transaction(&directory, 0x3b);
        stage_transaction(&directory, &tx).expect("staged");
        assert_eq!(before, revision_of(&directory));
        cleanup(&directory);
    }

    #[test]
    fn resume_completes_a_partial_commit() {
        let directory = fixture();
        let tx = interrupt_after_first_replacement(&directory, 0x3c);
        let report = recover_transaction(&directory, tx.id, TransactionRecovery::Resume)
            .expect("resume succeeds");
        assert_eq!(report.revision, revision_of(&directory));
        assert!(read(&directory, "scenes/a.scene.json").contains("Renamed"));
        assert!(read(&directory, "scenes/b.scene.json").contains("Player"));
        assert!(
            !directory
                .join(format!(".redsun/staging/{}", tx.id))
                .exists()
        );
        cleanup(&directory);
    }

    #[test]
    fn rollback_restores_the_exact_original_bytes() {
        let directory = fixture();
        let original_a = read(&directory, "scenes/a.scene.json");
        let original_b = read(&directory, "scenes/b.scene.json");
        let before = revision_of(&directory);
        let tx = interrupt_after_first_replacement(&directory, 0x3d);
        assert_ne!(read(&directory, "scenes/a.scene.json"), original_a);

        let report = recover_transaction(&directory, tx.id, TransactionRecovery::Rollback)
            .expect("rollback succeeds");
        assert_eq!(report.revision, before);
        assert_eq!(read(&directory, "scenes/a.scene.json"), original_a);
        assert_eq!(read(&directory, "scenes/b.scene.json"), original_b);
        assert!(
            !directory
                .join(format!(".redsun/staging/{}", tx.id))
                .exists()
        );
        assert!(
            directory
                .join(format!(".redsun/history/{}", tx.id))
                .is_dir(),
            "history is kept"
        );
        cleanup(&directory);
    }

    #[test]
    fn rollback_changes_nothing_when_a_backup_is_missing() {
        let directory = fixture();
        let tx = interrupt_after_first_replacement(&directory, 0x3e);
        let partial_a = read(&directory, "scenes/a.scene.json");
        fs::remove_file(directory.join(format!(
            ".redsun/history/{}/before/{}.scene.json",
            tx.id,
            id(SCENE_B)
        )))
        .expect("remove one backup");

        assert!(matches!(
            recover_transaction(&directory, tx.id, TransactionRecovery::Rollback),
            Err(TransactionError::MissingBackup(_))
        ));
        assert_eq!(read(&directory, "scenes/a.scene.json"), partial_a);
        assert!(
            directory
                .join(format!(".redsun/staging/{}/journal.json", tx.id))
                .is_file()
        );
        cleanup(&directory);
    }

    #[test]
    fn recovery_rejects_a_hostile_journal() {
        let directory = fixture();
        let tx = two_scene_transaction(&directory, 0x3f);
        stage_transaction(&directory, &tx).expect("staged");
        let journal_path = directory.join(format!(".redsun/staging/{}/journal.json", tx.id));
        let hostile = fs::read_to_string(&journal_path)
            .expect("journal")
            .replace("scenes/a.scene.json", "../outside.scene.json");
        fs::write(&journal_path, hostile).expect("tamper");

        assert!(matches!(
            recover_transaction(&directory, tx.id, TransactionRecovery::Resume),
            Err(TransactionError::InvalidJournal(_))
        ));
        assert!(matches!(
            recover_transaction(&directory, id(0x99), TransactionRecovery::Resume),
            Err(TransactionError::Io { .. })
        ));
        cleanup(&directory);
    }

    #[test]
    fn transaction_json_round_trips_and_rejects_unknown_fields() {
        let directory = fixture();
        let tx = two_scene_transaction(&directory, 0x41);
        let json = tx.to_json().expect("serializes");
        assert!(json.ends_with('\n'));
        assert_eq!(ProjectTransaction::parse_json(&json).expect("parses"), tx);

        let extra = json.replacen('{', "{\n  \"surprise\": 1,", 1);
        assert!(ProjectTransaction::parse_json(&extra).is_err());
        let bad_revision = json.replace("sha256:", "md5:");
        assert!(ProjectTransaction::parse_json(&bad_revision).is_err());
        cleanup(&directory);
    }

    #[test]
    fn checked_in_example_transaction_matches_the_checked_in_project() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let project = root.join("examples/minimal");
        let text = fs::read_to_string(root.join("examples/transactions/create-two-players.json"))
            .expect("example transaction is checked in");
        let tx = ProjectTransaction::parse_json(&text).expect("example parses");
        let plan = plan_project_transaction(&project, &tx).expect("example plans against example");
        assert_eq!(plan.scenes.len(), 2);
    }
}
