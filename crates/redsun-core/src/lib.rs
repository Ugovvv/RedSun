//! Deterministic, platform-independent project primitives for `RedSun`.

pub mod ecs;
pub mod package;
pub mod project_io;
pub mod scene;
pub mod simulation;
pub mod transaction;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Current major version of the persisted project format.
pub const PROJECT_FORMAT_VERSION: u32 = 1;

/// The immutable identity and compatibility requirements of a project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectManifest {
    /// Version of the on-disk project format.
    pub format_version: u32,
    /// Immutable project identity.
    pub project_id: StableId,
    /// Human-readable project name.
    pub name: String,
    /// Minimum compatible engine release in `major.minor.patch` form.
    pub minimum_engine_version: String,
}

impl ProjectManifest {
    /// Parses a deliberately small, strict subset of the v1 TOML manifest.
    ///
    /// Comments and empty lines are accepted. Every required key must occur
    /// exactly once; unknown keys are rejected until the format defines them.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid syntax, duplicated or missing fields, an
    /// unsupported format version, or invalid values.
    pub fn parse(input: &str) -> Result<Self, ManifestError> {
        let mut format_version = None;
        let mut project_id = None;
        let mut name = None;
        let mut minimum_engine_version = None;

        for (line_number, raw_line) in input.lines().enumerate() {
            let line = raw_line
                .split_once('#')
                .map_or(raw_line, |(before, _)| before)
                .trim();
            if line.is_empty() {
                continue;
            }
            let (key, raw_value) = line.split_once('=').ok_or(ManifestError::InvalidLine {
                line: line_number + 1,
            })?;
            let key = key.trim();
            let value = raw_value.trim();
            match key {
                "format_version" => set_once(
                    &mut format_version,
                    parse_format_version(value).map_err(|message| ManifestError::InvalidValue {
                        line: line_number + 1,
                        key: key.into(),
                        message,
                    })?,
                    key,
                )?,
                "project_id" => set_once(
                    &mut project_id,
                    parse_string(value)
                        .and_then(|id| id.parse::<StableId>().map_err(|error| error.to_string()))
                        .map_err(|message| ManifestError::InvalidValue {
                            line: line_number + 1,
                            key: key.into(),
                            message,
                        })?,
                    key,
                )?,
                "name" => set_once(
                    &mut name,
                    non_empty(parse_string(value).map_err(|message| {
                        ManifestError::InvalidValue {
                            line: line_number + 1,
                            key: key.into(),
                            message,
                        }
                    })?)
                    .map_err(|message| ManifestError::InvalidValue {
                        line: line_number + 1,
                        key: key.into(),
                        message,
                    })?,
                    key,
                )?,
                "minimum_engine_version" => set_once(
                    &mut minimum_engine_version,
                    parse_engine_version(value).map_err(|message| ManifestError::InvalidValue {
                        line: line_number + 1,
                        key: key.into(),
                        message,
                    })?,
                    key,
                )?,
                _ => {
                    return Err(ManifestError::UnknownKey {
                        line: line_number + 1,
                        key: key.into(),
                    });
                }
            }
        }

        let format_version = format_version.ok_or(ManifestError::MissingKey("format_version"))?;
        if format_version != PROJECT_FORMAT_VERSION {
            return Err(ManifestError::UnsupportedFormatVersion(format_version));
        }
        Ok(Self {
            format_version,
            project_id: project_id.ok_or(ManifestError::MissingKey("project_id"))?,
            name: name.ok_or(ManifestError::MissingKey("name"))?,
            minimum_engine_version: minimum_engine_version
                .ok_or(ManifestError::MissingKey("minimum_engine_version"))?,
        })
    }
}

fn set_once<T>(slot: &mut Option<T>, value: T, key: &str) -> Result<(), ManifestError> {
    if slot.replace(value).is_some() {
        return Err(ManifestError::DuplicateKey(key.into()));
    }
    Ok(())
}

fn parse_format_version(value: &str) -> Result<u32, String> {
    value
        .parse::<u32>()
        .map_err(|_| "must be an unsigned integer".into())
}

fn parse_string(value: &str) -> Result<String, String> {
    value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .map(str::to_owned)
        .ok_or_else(|| "must be a quoted string".into())
}

fn non_empty(value: String) -> Result<String, String> {
    if value.trim().is_empty() {
        Err("must not be empty".into())
    } else {
        Ok(value)
    }
}

fn parse_engine_version(value: &str) -> Result<String, String> {
    let version = parse_string(value)?;
    let valid = version.split('.').count() == 3
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    if valid {
        Ok(version)
    } else {
        Err("must be a quoted major.minor.patch version".into())
    }
}

/// A reason a v1 project manifest cannot be loaded safely.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ManifestError {
    /// A non-empty line is not a `key = value` assignment.
    InvalidLine {
        /// One-based source line.
        line: usize,
    },
    /// A required key is missing.
    MissingKey(&'static str),
    /// A key appears more than once.
    DuplicateKey(String),
    /// A key is not part of the v1 format.
    UnknownKey {
        /// One-based source line.
        line: usize,
        /// Unknown key.
        key: String,
    },
    /// A key value violates the v1 schema.
    InvalidValue {
        /// One-based source line.
        line: usize,
        /// Field name.
        key: String,
        /// Explanation.
        message: String,
    },
    /// The manifest requires an unsupported major format.
    UnsupportedFormatVersion(u32),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLine { line } => {
                write!(formatter, "line {line} is not a key/value assignment")
            }
            Self::MissingKey(key) => write!(formatter, "required key `{key}` is missing"),
            Self::DuplicateKey(key) => write!(formatter, "key `{key}` appears more than once"),
            Self::UnknownKey { line, key } => {
                write!(formatter, "line {line} has unknown key `{key}`")
            }
            Self::InvalidValue { line, key, message } => {
                write!(formatter, "line {line}: invalid `{key}`: {message}")
            }
            Self::UnsupportedFormatVersion(version) => {
                write!(formatter, "project format version {version} is unsupported")
            }
        }
    }
}

impl std::error::Error for ManifestError {}

/// A stable, persisted, platform-independent identifier.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct StableId(u128);

impl StableId {
    /// Creates an ID from its 128-bit representation.
    #[must_use]
    pub const fn from_u128(value: u128) -> Self {
        Self(value)
    }

    /// Returns the underlying 128-bit representation.
    #[must_use]
    pub const fn as_u128(self) -> u128 {
        self.0
    }
}

impl fmt::Display for StableId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hex = format!("{:032x}", self.0);
        write!(
            formatter,
            "{}-{}-{}-{}-{}",
            &hex[0..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..32]
        )
    }
}

/// An error returned when a stable ID is not in canonical UUID form.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParseStableIdError;

impl fmt::Display for ParseStableIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("stable ID must be a lower-case UUID")
    }
}

impl std::error::Error for ParseStableIdError {}

impl FromStr for StableId {
    type Err = ParseStableIdError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if input.len() != 36
            || [8, 13, 18, 23]
                .into_iter()
                .any(|index| input.as_bytes()[index] != b'-')
        {
            return Err(ParseStableIdError);
        }
        let digits = input.replace('-', "");
        if digits.len() != 32
            || !digits
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(ParseStableIdError);
        }
        u128::from_str_radix(&digits, 16)
            .map(Self)
            .map_err(|_| ParseStableIdError)
    }
}

impl Serialize for StableId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for StableId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

/// A monotonically increasing revision of project state.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Revision(u64);

impl Revision {
    /// Returns the initial revision.
    #[must_use]
    pub const fn initial() -> Self {
        Self(0)
    }

    /// Returns its numeric value for diagnostics and persistence.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Reconstructs a revision from persisted or derived state inside core.
    pub(crate) const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    pub(crate) fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

/// Minimal entity data for the first project-state milestone.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entity {
    /// Immutable stable identity.
    pub id: StableId,
    /// Human-readable display name; not an identity or reference key.
    pub name: String,
}

/// A source asset known to the project semantic graph.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Resource {
    /// Immutable stable identity.
    pub id: StableId,
    /// Broad asset classification used for validation and queries.
    pub kind: ResourceKind,
    /// Project-relative source path using `/` separators.
    pub path: String,
    /// SHA-256 content digest in canonical `sha256:<lowercase-hex>` form.
    pub content_hash: String,
}

/// Initial public resource classifications.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum ResourceKind {
    /// A raster image or texture source.
    Image,
    /// A 3D model or mesh source.
    Mesh,
    /// An audio source.
    Audio,
    /// A shader source.
    Shader,
    /// A structured data resource.
    Data,
}

/// A directed, inspectable relation in the project semantic graph.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum RelationKind {
    /// The source object consumes or references the target object.
    Uses,
}

/// A deterministic relation record between two project objects.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Relation {
    /// Referencing object.
    pub source: StableId,
    /// Referenced object.
    pub target: StableId,
    /// Meaning of the relation.
    pub kind: RelationKind,
}

/// Deterministic state over which project operations execute.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProjectState {
    revision: Revision,
    entities: BTreeMap<StableId, Entity>,
    resources: BTreeMap<StableId, Resource>,
    relations: BTreeSet<Relation>,
}

impl ProjectState {
    /// Creates an empty state at the initial revision.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Gets the current revision.
    #[must_use]
    pub const fn revision(&self) -> Revision {
        self.revision
    }

    /// Looks up an entity by stable ID.
    #[must_use]
    pub fn entity(&self, id: StableId) -> Option<&Entity> {
        self.entities.get(&id)
    }

    /// Iterates entities in stable-ID order.
    pub fn entities(&self) -> impl Iterator<Item = &Entity> {
        self.entities.values()
    }

    /// Looks up a resource by stable ID.
    #[must_use]
    pub fn resource(&self, id: StableId) -> Option<&Resource> {
        self.resources.get(&id)
    }

    /// Iterates resources in stable-ID order.
    pub fn resources(&self) -> impl Iterator<Item = &Resource> {
        self.resources.values()
    }

    /// Iterates relations in a deterministic source/target/kind order.
    pub fn relations(&self) -> impl Iterator<Item = Relation> + '_ {
        self.relations.iter().copied()
    }

    /// Iterates relations with the requested source object.
    pub fn outgoing_relations(&self, source: StableId) -> impl Iterator<Item = Relation> + '_ {
        self.relations
            .iter()
            .filter(move |relation| relation.source == source)
            .copied()
    }

    fn contains_object(&self, id: StableId) -> bool {
        self.entities.contains_key(&id) || self.resources.contains_key(&id)
    }

    /// Applies an operation atomically and returns its inverse.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation precondition is not met. In that
    /// case the state is left unchanged.
    pub fn apply(&mut self, operation: &Operation) -> Result<Operation, OperationError> {
        if operation.expected_revision() != self.revision {
            return Err(OperationError::RevisionConflict {
                expected: operation.expected_revision(),
                actual: self.revision,
            });
        }

        let inverse = match operation {
            Operation::CreateEntity { id, name, .. } => self.create_entity(*id, name)?,
            Operation::RenameEntity { id, name, .. } => self.rename_entity(*id, name)?,
            Operation::DeleteEntity { id, .. } => self.delete_entity(*id)?,
            Operation::CreateResource {
                id,
                kind,
                path,
                content_hash,
                ..
            } => self.create_resource(*id, *kind, path, content_hash)?,
            Operation::DeleteResource { id, .. } => self.delete_resource(*id)?,
            Operation::AddRelation {
                source,
                target,
                kind,
                ..
            } => self.add_relation(*source, *target, *kind)?,
            Operation::RemoveRelation {
                source,
                target,
                kind,
                ..
            } => self.remove_relation(*source, *target, *kind)?,
        };
        self.revision = self.revision.next();
        Ok(inverse)
    }

    fn create_entity(&mut self, id: StableId, name: &str) -> Result<Operation, OperationError> {
        if self.entities.contains_key(&id) {
            return Err(OperationError::EntityAlreadyExists(id));
        }
        if self.resources.contains_key(&id) {
            return Err(OperationError::ObjectAlreadyExists(id));
        }
        self.entities.insert(
            id,
            Entity {
                id,
                name: name.into(),
            },
        );
        Ok(Operation::DeleteEntity {
            expected_revision: self.revision.next(),
            id,
        })
    }

    fn rename_entity(&mut self, id: StableId, name: &str) -> Result<Operation, OperationError> {
        let entity = self
            .entities
            .get_mut(&id)
            .ok_or(OperationError::EntityNotFound(id))?;
        let old_name = std::mem::replace(&mut entity.name, name.into());
        Ok(Operation::RenameEntity {
            expected_revision: self.revision.next(),
            id,
            name: old_name,
        })
    }

    fn delete_entity(&mut self, id: StableId) -> Result<Operation, OperationError> {
        self.ensure_unreferenced(id)?;
        let entity = self
            .entities
            .remove(&id)
            .ok_or(OperationError::EntityNotFound(id))?;
        Ok(Operation::CreateEntity {
            expected_revision: self.revision.next(),
            id: entity.id,
            name: entity.name,
        })
    }

    fn create_resource(
        &mut self,
        id: StableId,
        kind: ResourceKind,
        path: &str,
        content_hash: &str,
    ) -> Result<Operation, OperationError> {
        if self.contains_object(id) {
            return Err(OperationError::ObjectAlreadyExists(id));
        }
        validate_resource_path(path)?;
        validate_content_hash(content_hash)?;
        self.resources.insert(
            id,
            Resource {
                id,
                kind,
                path: path.into(),
                content_hash: content_hash.into(),
            },
        );
        Ok(Operation::DeleteResource {
            expected_revision: self.revision.next(),
            id,
        })
    }

    fn delete_resource(&mut self, id: StableId) -> Result<Operation, OperationError> {
        self.ensure_unreferenced(id)?;
        let resource = self
            .resources
            .remove(&id)
            .ok_or(OperationError::ResourceNotFound(id))?;
        Ok(Operation::CreateResource {
            expected_revision: self.revision.next(),
            id: resource.id,
            kind: resource.kind,
            path: resource.path,
            content_hash: resource.content_hash,
        })
    }

    fn add_relation(
        &mut self,
        source: StableId,
        target: StableId,
        kind: RelationKind,
    ) -> Result<Operation, OperationError> {
        if !self.contains_object(source) {
            return Err(OperationError::ObjectNotFound(source));
        }
        if !self.contains_object(target) {
            return Err(OperationError::ObjectNotFound(target));
        }
        let relation = Relation {
            source,
            target,
            kind,
        };
        if !self.relations.insert(relation) {
            return Err(OperationError::RelationAlreadyExists(relation));
        }
        Ok(Operation::RemoveRelation {
            expected_revision: self.revision.next(),
            source,
            target,
            kind,
        })
    }

    fn remove_relation(
        &mut self,
        source: StableId,
        target: StableId,
        kind: RelationKind,
    ) -> Result<Operation, OperationError> {
        let relation = Relation {
            source,
            target,
            kind,
        };
        if !self.relations.remove(&relation) {
            return Err(OperationError::RelationNotFound(relation));
        }
        Ok(Operation::AddRelation {
            expected_revision: self.revision.next(),
            source,
            target,
            kind,
        })
    }

    fn ensure_unreferenced(&self, id: StableId) -> Result<(), OperationError> {
        if self
            .relations
            .iter()
            .any(|relation| relation.source == id || relation.target == id)
        {
            Err(OperationError::ObjectStillReferenced(id))
        } else {
            Ok(())
        }
    }

    /// Applies all operations or none of them, returning semantic inverses in undo order.
    ///
    /// Each operation must use the revision that follows the prior operation in
    /// the batch. This makes a batch safe to serialize as a package transaction.
    ///
    /// # Errors
    ///
    /// Returns the first operation error and leaves this state unchanged.
    pub fn apply_batch(
        &mut self,
        operations: &[Operation],
    ) -> Result<Vec<Operation>, OperationError> {
        let mut staging = self.clone();
        let mut inverses = Vec::with_capacity(operations.len());
        for operation in operations {
            inverses.push(staging.apply(operation)?);
        }
        inverses.reverse();
        *self = staging;
        Ok(inverses)
    }

    /// Applies semantic inverses returned by [`Self::apply`] or [`Self::apply_batch`].
    ///
    /// Inverses are rebased to the current revision one at a time. This keeps
    /// revisions monotonic while restoring the prior semantic content.
    ///
    /// # Errors
    ///
    /// Returns an error and preserves this state if any inverse cannot be
    /// applied after rebasing.
    pub fn apply_undo(&mut self, inverses: &[Operation]) -> Result<(), OperationError> {
        let mut staging = self.clone();
        for inverse in inverses {
            let rebased = inverse.with_expected_revision(staging.revision);
            staging.apply(&rebased)?;
        }
        *self = staging;
        Ok(())
    }
}

fn validate_resource_path(path: &str) -> Result<(), OperationError> {
    let safe = !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..");
    if safe {
        Ok(())
    } else {
        Err(OperationError::InvalidResourcePath(path.into()))
    }
}

fn validate_content_hash(content_hash: &str) -> Result<(), OperationError> {
    let Some(digest) = content_hash.strip_prefix("sha256:") else {
        return Err(OperationError::InvalidContentHash(content_hash.into()));
    };
    if digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Ok(())
    } else {
        Err(OperationError::InvalidContentHash(content_hash.into()))
    }
}

/// A typed, reversible mutation of project state.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Operation {
    /// Adds a new entity with a non-reusable ID.
    CreateEntity {
        /// Required current state revision.
        expected_revision: Revision,
        /// Stable identity to create.
        id: StableId,
        /// Initial display name.
        name: String,
    },
    /// Changes an entity display name.
    RenameEntity {
        /// Required current state revision.
        expected_revision: Revision,
        /// Stable identity to rename.
        id: StableId,
        /// New display name.
        name: String,
    },
    /// Removes an entity; future versions will validate references first.
    DeleteEntity {
        /// Required current state revision.
        expected_revision: Revision,
        /// Stable identity to delete.
        id: StableId,
    },
    /// Imports a source asset into the semantic graph.
    CreateResource {
        /// Required current state revision.
        expected_revision: Revision,
        /// Stable identity to create.
        id: StableId,
        /// Declared resource classification.
        kind: ResourceKind,
        /// Project-relative source path.
        path: String,
        /// Canonical SHA-256 digest of the source content.
        content_hash: String,
    },
    /// Removes an unreferenced resource from the semantic graph.
    DeleteResource {
        /// Required current state revision.
        expected_revision: Revision,
        /// Stable identity to delete.
        id: StableId,
    },
    /// Adds a typed reference between two existing project objects.
    AddRelation {
        /// Required current state revision.
        expected_revision: Revision,
        /// Referencing object.
        source: StableId,
        /// Referenced object.
        target: StableId,
        /// Meaning of the relationship.
        kind: RelationKind,
    },
    /// Removes a typed reference between two project objects.
    RemoveRelation {
        /// Required current state revision.
        expected_revision: Revision,
        /// Referencing object.
        source: StableId,
        /// Referenced object.
        target: StableId,
        /// Meaning of the relationship.
        kind: RelationKind,
    },
}

impl Operation {
    /// Returns the precondition revision required by this operation.
    #[must_use]
    pub const fn expected_revision(&self) -> Revision {
        match self {
            Self::CreateEntity {
                expected_revision, ..
            }
            | Self::RenameEntity {
                expected_revision, ..
            }
            | Self::DeleteEntity {
                expected_revision, ..
            }
            | Self::CreateResource {
                expected_revision, ..
            }
            | Self::DeleteResource {
                expected_revision, ..
            }
            | Self::AddRelation {
                expected_revision, ..
            }
            | Self::RemoveRelation {
                expected_revision, ..
            } => *expected_revision,
        }
    }

    /// Returns an otherwise identical operation with a new revision precondition.
    #[must_use]
    pub fn with_expected_revision(&self, expected_revision: Revision) -> Self {
        match self {
            Self::CreateEntity { id, name, .. } => Self::CreateEntity {
                expected_revision,
                id: *id,
                name: name.clone(),
            },
            Self::RenameEntity { id, name, .. } => Self::RenameEntity {
                expected_revision,
                id: *id,
                name: name.clone(),
            },
            Self::DeleteEntity { id, .. } => Self::DeleteEntity {
                expected_revision,
                id: *id,
            },
            Self::CreateResource {
                id,
                kind,
                path,
                content_hash,
                ..
            } => Self::CreateResource {
                expected_revision,
                id: *id,
                kind: *kind,
                path: path.clone(),
                content_hash: content_hash.clone(),
            },
            Self::DeleteResource { id, .. } => Self::DeleteResource {
                expected_revision,
                id: *id,
            },
            Self::AddRelation {
                source,
                target,
                kind,
                ..
            } => Self::AddRelation {
                expected_revision,
                source: *source,
                target: *target,
                kind: *kind,
            },
            Self::RemoveRelation {
                source,
                target,
                kind,
                ..
            } => Self::RemoveRelation {
                expected_revision,
                source: *source,
                target: *target,
                kind: *kind,
            },
        }
    }
}

/// Reasons an operation cannot be applied without changing state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OperationError {
    /// The operation was generated from a different state revision.
    RevisionConflict {
        /// Revision carried by the operation.
        expected: Revision,
        /// Revision present in the state.
        actual: Revision,
    },
    /// The requested entity does not exist.
    EntityNotFound(StableId),
    /// Creation attempted to reuse an existing ID.
    EntityAlreadyExists(StableId),
    /// Creation attempted to reuse an entity or resource ID.
    ObjectAlreadyExists(StableId),
    /// A resource was required but is not present.
    ResourceNotFound(StableId),
    /// An entity or resource was required but is not present.
    ObjectNotFound(StableId),
    /// A deletion would leave a dangling semantic relationship.
    ObjectStillReferenced(StableId),
    /// A relationship already exists.
    RelationAlreadyExists(Relation),
    /// A relationship is not present.
    RelationNotFound(Relation),
    /// A resource path is not relative and safe for a project package.
    InvalidResourcePath(String),
    /// A resource content hash is not a canonical SHA-256 digest.
    InvalidContentHash(String),
}

impl fmt::Display for OperationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RevisionConflict { expected, actual } => write!(
                formatter,
                "revision conflict: expected {}, found {}",
                expected.get(),
                actual.get()
            ),
            Self::EntityNotFound(id) => write!(formatter, "entity {id} was not found"),
            Self::EntityAlreadyExists(id) => write!(formatter, "entity {id} already exists"),
            Self::ObjectAlreadyExists(id) => write!(formatter, "object {id} already exists"),
            Self::ResourceNotFound(id) => write!(formatter, "resource {id} was not found"),
            Self::ObjectNotFound(id) => write!(formatter, "object {id} was not found"),
            Self::ObjectStillReferenced(id) => {
                write!(formatter, "object {id} still has semantic relationships")
            }
            Self::RelationAlreadyExists(relation) => write!(
                formatter,
                "relationship {:?} from {} to {} already exists",
                relation.kind, relation.source, relation.target
            ),
            Self::RelationNotFound(relation) => write!(
                formatter,
                "relationship {:?} from {} to {} was not found",
                relation.kind, relation.source, relation.target
            ),
            Self::InvalidResourcePath(path) => {
                write!(formatter, "resource path `{path}` is unsafe or invalid")
            }
            Self::InvalidContentHash(hash) => write!(
                formatter,
                "content hash `{hash}` is not a canonical sha256 digest"
            ),
        }
    }
}

impl std::error::Error for OperationError {}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: StableId = StableId::from_u128(0x0011_2233_4455_6677_8899_aabb_ccdd_eeff);
    const RESOURCE_ID: StableId = StableId::from_u128(0x1011_2233_4455_6677_8899_aabb_ccdd_eeff);
    const HASH: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn stable_id_round_trips_in_canonical_form() {
        let text = ID.to_string();
        assert_eq!(text, "00112233-4455-6677-8899-aabbccddeeff");
        assert_eq!(text.parse(), Ok(ID));
        assert!(
            "00112233-4455-6677-8899-AABBCCDDEEFF"
                .parse::<StableId>()
                .is_err()
        );
    }

    #[test]
    fn manifest_parses_a_valid_v1_document() {
        let manifest = ProjectManifest::parse(
            "format_version = 1\nproject_id = \"00112233-4455-6677-8899-aabbccddeeff\"\nname = \"Demo\"\nminimum_engine_version = \"0.1.0\"\n",
        )
        .unwrap();
        assert_eq!(manifest.project_id, ID);
        assert_eq!(manifest.name, "Demo");
    }

    #[test]
    fn manifest_rejects_duplicate_unknown_and_invalid_values() {
        let duplicate = "format_version = 1\nformat_version = 1\nproject_id = \"00112233-4455-6677-8899-aabbccddeeff\"\nname = \"Demo\"\nminimum_engine_version = \"0.1.0\"\n";
        assert!(matches!(
            ProjectManifest::parse(duplicate),
            Err(ManifestError::DuplicateKey(_))
        ));
        let unknown = "format_version = 1\nproject_id = \"00112233-4455-6677-8899-aabbccddeeff\"\nname = \"Demo\"\nminimum_engine_version = \"0.1.0\"\nextra = true\n";
        assert!(matches!(
            ProjectManifest::parse(unknown),
            Err(ManifestError::UnknownKey { .. })
        ));
        let invalid = "format_version = 1\nproject_id = \"not-an-id\"\nname = \"Demo\"\nminimum_engine_version = \"0.1.0\"\n";
        assert!(matches!(
            ProjectManifest::parse(invalid),
            Err(ManifestError::InvalidValue { .. })
        ));
    }

    #[test]
    fn resources_and_relations_are_queryable_and_protected() {
        let mut state = ProjectState::new();
        state
            .apply(&Operation::CreateEntity {
                expected_revision: Revision::initial(),
                id: ID,
                name: "Player".into(),
            })
            .unwrap();
        state
            .apply(&Operation::CreateResource {
                expected_revision: Revision(1),
                id: RESOURCE_ID,
                kind: ResourceKind::Mesh,
                path: "assets/player.glb".into(),
                content_hash: HASH.into(),
            })
            .unwrap();
        state
            .apply(&Operation::AddRelation {
                expected_revision: Revision(2),
                source: ID,
                target: RESOURCE_ID,
                kind: RelationKind::Uses,
            })
            .unwrap();
        assert_eq!(state.outgoing_relations(ID).count(), 1);
        assert!(matches!(
            state.apply(&Operation::DeleteResource {
                expected_revision: Revision(3),
                id: RESOURCE_ID,
            }),
            Err(OperationError::ObjectStillReferenced(RESOURCE_ID))
        ));
        state
            .apply(&Operation::RemoveRelation {
                expected_revision: Revision(3),
                source: ID,
                target: RESOURCE_ID,
                kind: RelationKind::Uses,
            })
            .unwrap();
        state
            .apply(&Operation::DeleteResource {
                expected_revision: Revision(4),
                id: RESOURCE_ID,
            })
            .unwrap();
        assert!(state.resource(RESOURCE_ID).is_none());
    }

    #[test]
    fn batches_are_all_or_nothing_and_return_undo_order() {
        let mut state = ProjectState::new();
        let operations = [
            Operation::CreateEntity {
                expected_revision: Revision::initial(),
                id: ID,
                name: "Player".into(),
            },
            Operation::AddRelation {
                expected_revision: Revision(1),
                source: ID,
                target: RESOURCE_ID,
                kind: RelationKind::Uses,
            },
        ];
        assert!(matches!(
            state.apply_batch(&operations),
            Err(OperationError::ObjectNotFound(RESOURCE_ID))
        ));
        assert_eq!(state.revision(), Revision::initial());
        assert_eq!(state.entities().count(), 0);
    }

    #[test]
    fn undo_rebases_inverse_revisions_and_restores_batch_content() {
        let mut state = ProjectState::new();
        let operations = [
            Operation::CreateEntity {
                expected_revision: Revision::initial(),
                id: ID,
                name: "Player".into(),
            },
            Operation::CreateResource {
                expected_revision: Revision(1),
                id: RESOURCE_ID,
                kind: ResourceKind::Mesh,
                path: "assets/player.glb".into(),
                content_hash: HASH.into(),
            },
        ];
        let inverses = state.apply_batch(&operations).unwrap();
        state.apply_undo(&inverses).unwrap();
        assert_eq!(state.entities().count(), 0);
        assert_eq!(state.resources().count(), 0);
        assert_eq!(state.revision(), Revision(4));
    }

    #[test]
    fn operation_and_inverse_restore_content_while_revision_remains_monotonic() {
        let mut state = ProjectState::new();
        let create = Operation::CreateEntity {
            expected_revision: Revision::initial(),
            id: ID,
            name: "Player".into(),
        };
        let inverse = state.apply(&create).unwrap();
        assert_eq!(state.entity(ID).unwrap().name, "Player");
        state.apply(&inverse).unwrap();
        assert_eq!(state.entities().count(), 0);
        assert_eq!(state.revision().get(), 2);
    }

    #[test]
    fn rejected_operation_does_not_mutate_state() {
        let mut state = ProjectState::new();
        let before = state.clone();
        let operation = Operation::DeleteEntity {
            expected_revision: Revision::initial(),
            id: ID,
        };
        assert_eq!(
            state.apply(&operation),
            Err(OperationError::EntityNotFound(ID))
        );
        assert_eq!(state, before);
    }

    #[test]
    fn revision_conflicts_are_explicit() {
        let mut state = ProjectState::new();
        let create = Operation::CreateEntity {
            expected_revision: Revision::initial(),
            id: ID,
            name: "Player".into(),
        };
        state.apply(&create).unwrap();
        assert!(matches!(
            state.apply(&create),
            Err(OperationError::RevisionConflict { .. })
        ));
    }
}
