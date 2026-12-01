//! In-memory transactional package application.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Operation, OperationError, ProjectManifest, ProjectState, Revision, StableId};

/// A loaded project with a manifest and mutable semantic state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Project {
    manifest: ProjectManifest,
    state: ProjectState,
}

impl Project {
    /// Creates an empty project state for a validated manifest.
    #[must_use]
    pub fn new(manifest: ProjectManifest) -> Self {
        Self {
            manifest,
            state: ProjectState::new(),
        }
    }

    /// Combines a validated manifest with an already validated semantic state.
    #[must_use]
    pub fn from_state(manifest: ProjectManifest, state: ProjectState) -> Self {
        Self { manifest, state }
    }

    /// Returns the immutable project manifest.
    #[must_use]
    pub const fn manifest(&self) -> &ProjectManifest {
        &self.manifest
    }

    /// Returns the current semantic state.
    #[must_use]
    pub const fn state(&self) -> &ProjectState {
        &self.state
    }

    /// Applies a change set after checking its target and base revision.
    ///
    /// # Errors
    ///
    /// Returns a compatibility or operation error without changing the project.
    pub fn apply_change_set(
        &mut self,
        change_set: &ChangeSet,
    ) -> Result<AppliedChangeSet, ChangeSetError> {
        if change_set.target_project_id != self.manifest.project_id {
            return Err(ChangeSetError::WrongTarget {
                expected: self.manifest.project_id,
                actual: change_set.target_project_id,
            });
        }
        if change_set.base_revision != self.state.revision() {
            return Err(ChangeSetError::BaseRevisionConflict {
                expected: change_set.base_revision,
                actual: self.state.revision(),
            });
        }
        let inverses = self
            .state
            .apply_batch(&change_set.operations)
            .map_err(ChangeSetError::Operation)?;
        Ok(AppliedChangeSet {
            change_set_id: change_set.id,
            inverses,
        })
    }

    /// Reverts a successfully applied change set.
    ///
    /// # Errors
    ///
    /// Returns an error without changing the project if the semantic inverse
    /// no longer applies, for example after an incompatible intervening edit.
    pub fn undo_change_set(&mut self, applied: &AppliedChangeSet) -> Result<(), OperationError> {
        self.state.apply_undo(&applied.inverses)
    }
}

/// In-memory undo/redo history for transactions applied to one project.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ChangeHistory {
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
}

impl ChangeHistory {
    /// Applies and records a change set, discarding any redo branch.
    ///
    /// # Errors
    ///
    /// Returns an error without changing the project or history when applying
    /// the change set fails.
    pub fn apply(
        &mut self,
        project: &mut Project,
        change_set: ChangeSet,
    ) -> Result<(), ChangeSetError> {
        let applied = project.apply_change_set(&change_set)?;
        self.undo.push(HistoryEntry {
            change_set,
            applied,
        });
        self.redo.clear();
        Ok(())
    }

    /// Undoes the most recent successful transaction.
    ///
    /// # Errors
    ///
    /// Returns an error if there is nothing to undo or semantic undo fails.
    pub fn undo(&mut self, project: &mut Project) -> Result<(), HistoryError> {
        let entry = self.undo.pop().ok_or(HistoryError::NothingToUndo)?;
        project
            .undo_change_set(&entry.applied)
            .map_err(HistoryError::Operation)?;
        self.redo.push(entry);
        Ok(())
    }

    /// Reapplies the most recently undone transaction against the current revision.
    ///
    /// # Errors
    ///
    /// Returns an error if there is nothing to redo or project invariants no
    /// longer allow the transaction. A failed redo stays available for retry.
    pub fn redo(&mut self, project: &mut Project) -> Result<(), HistoryError> {
        let entry = self
            .redo
            .last()
            .cloned()
            .ok_or(HistoryError::NothingToRedo)?;
        let rebased = entry.change_set.rebased(project.state().revision());
        let applied = project
            .apply_change_set(&rebased)
            .map_err(HistoryError::ChangeSet)?;
        self.redo.pop();
        self.undo.push(HistoryEntry {
            change_set: rebased,
            applied,
        });
        Ok(())
    }

    /// Returns the number of entries available for undo.
    #[must_use]
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Returns the number of entries available for redo.
    #[must_use]
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct HistoryEntry {
    change_set: ChangeSet,
    applied: AppliedChangeSet,
}

/// A validated transaction plan produced by a package reader or agent client.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeSet {
    /// Immutable change-set identity for history and diagnostics.
    pub id: StableId,
    /// Project identity this transaction may modify.
    pub target_project_id: StableId,
    /// Required project-state revision before application.
    pub base_revision: Revision,
    /// Ordered operations to apply atomically.
    pub operations: Vec<Operation>,
}

impl ChangeSet {
    /// Decodes an UTF-8 JSON transaction plan.
    ///
    /// Syntax decoding does not apply the plan; target, base-revision and
    /// operation validation still occur in [`Project::apply_change_set`].
    ///
    /// # Errors
    ///
    /// Returns an error for invalid JSON or unknown fields.
    pub fn parse_json(input: &str) -> Result<Self, ChangeSetJsonError> {
        serde_json::from_str(input).map_err(ChangeSetJsonError)
    }

    /// Writes deterministic pretty JSON with a final newline.
    ///
    /// # Errors
    ///
    /// Returns an error only when serialization fails.
    pub fn to_json(&self) -> Result<String, ChangeSetJsonError> {
        let mut json = serde_json::to_string_pretty(self).map_err(ChangeSetJsonError)?;
        json.push('\n');
        Ok(json)
    }

    fn rebased(&self, base_revision: Revision) -> Self {
        let mut revision = base_revision;
        let operations = self
            .operations
            .iter()
            .map(|operation| {
                let rebased = operation.with_expected_revision(revision);
                revision = revision.next();
                rebased
            })
            .collect();
        Self {
            id: self.id,
            target_project_id: self.target_project_id,
            base_revision,
            operations,
        }
    }
}

/// JSON transaction document parsing or encoding failure.
#[derive(Debug)]
pub struct ChangeSetJsonError(serde_json::Error);

impl fmt::Display for ChangeSetJsonError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid change-set JSON: {}", self.0)
    }
}

impl std::error::Error for ChangeSetJsonError {}

/// Undo data created only after a change set applies successfully.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppliedChangeSet {
    /// Identity of the applied change set.
    pub change_set_id: StableId,
    inverses: Vec<Operation>,
}

/// Reasons a change set cannot be applied.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ChangeSetError {
    /// Package target does not match this project.
    WrongTarget {
        /// Project identity expected by the receiver.
        expected: StableId,
        /// Identity declared by the sender.
        actual: StableId,
    },
    /// The project has changed since this transaction was prepared.
    BaseRevisionConflict {
        /// Revision used to prepare the transaction.
        expected: Revision,
        /// Current project revision.
        actual: Revision,
    },
    /// A contained operation violates state invariants.
    Operation(OperationError),
}

impl fmt::Display for ChangeSetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongTarget { expected, actual } => write!(
                formatter,
                "change set targets {actual}, not project {expected}"
            ),
            Self::BaseRevisionConflict { expected, actual } => write!(
                formatter,
                "change set expects revision {}, project is at {}",
                expected.get(),
                actual.get()
            ),
            Self::Operation(error) => write!(formatter, "change set operation failed: {error}"),
        }
    }
}

impl std::error::Error for ChangeSetError {}

/// History command failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HistoryError {
    /// No transaction has been applied through this history.
    NothingToUndo,
    /// No transaction has been undone through this history.
    NothingToRedo,
    /// Undo could not restore semantic content.
    Operation(OperationError),
    /// Redo transaction did not apply to current state.
    ChangeSet(ChangeSetError),
}

impl fmt::Display for HistoryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NothingToUndo => formatter.write_str("there is no transaction to undo"),
            Self::NothingToRedo => formatter.write_str("there is no transaction to redo"),
            Self::Operation(error) => write!(formatter, "undo failed: {error}"),
            Self::ChangeSet(error) => write!(formatter, "redo failed: {error}"),
        }
    }
}

impl std::error::Error for HistoryError {}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT_ID: StableId = StableId::from_u128(1);
    const CHANGE_SET_ID: StableId = StableId::from_u128(2);
    const ENTITY_ID: StableId = StableId::from_u128(3);

    fn project() -> Project {
        Project::new(ProjectManifest {
            format_version: 1,
            project_id: PROJECT_ID,
            name: "Test".into(),
            minimum_engine_version: "0.1.0".into(),
        })
    }

    #[test]
    fn change_set_checks_target_then_applies_and_undoes() {
        let mut project = project();
        let change_set = ChangeSet {
            id: CHANGE_SET_ID,
            target_project_id: PROJECT_ID,
            base_revision: Revision::initial(),
            operations: vec![Operation::CreateEntity {
                expected_revision: Revision::initial(),
                id: ENTITY_ID,
                name: "Player".into(),
            }],
        };
        let applied = project.apply_change_set(&change_set).unwrap();
        assert!(project.state().entity(ENTITY_ID).is_some());
        project.undo_change_set(&applied).unwrap();
        assert!(project.state().entity(ENTITY_ID).is_none());
    }

    #[test]
    fn change_set_never_applies_to_the_wrong_project() {
        let mut project = project();
        let change_set = ChangeSet {
            id: CHANGE_SET_ID,
            target_project_id: ENTITY_ID,
            base_revision: Revision::initial(),
            operations: Vec::new(),
        };
        assert!(matches!(
            project.apply_change_set(&change_set),
            Err(ChangeSetError::WrongTarget { .. })
        ));
    }

    #[test]
    fn history_rebases_and_redoes_a_change_set() {
        let mut project = project();
        let mut history = ChangeHistory::default();
        let change_set = ChangeSet {
            id: CHANGE_SET_ID,
            target_project_id: PROJECT_ID,
            base_revision: Revision::initial(),
            operations: vec![Operation::CreateEntity {
                expected_revision: Revision::initial(),
                id: ENTITY_ID,
                name: "Player".into(),
            }],
        };
        history.apply(&mut project, change_set).unwrap();
        history.undo(&mut project).unwrap();
        assert!(project.state().entity(ENTITY_ID).is_none());
        history.redo(&mut project).unwrap();
        assert!(project.state().entity(ENTITY_ID).is_some());
        assert_eq!((history.undo_len(), history.redo_len()), (1, 0));
    }

    #[test]
    fn change_set_round_trips_through_json_without_unknown_fields() {
        let change_set = ChangeSet {
            id: CHANGE_SET_ID,
            target_project_id: PROJECT_ID,
            base_revision: Revision::initial(),
            operations: vec![Operation::CreateEntity {
                expected_revision: Revision::initial(),
                id: ENTITY_ID,
                name: "Player".into(),
            }],
        };
        let json = change_set.to_json().unwrap();
        assert_eq!(ChangeSet::parse_json(&json).unwrap(), change_set);
        assert!(ChangeSet::parse_json("{\"unexpected\":true}").is_err());
    }
}
