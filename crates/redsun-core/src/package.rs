//! In-memory transactional package application.

use std::fmt;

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

/// A validated transaction plan produced by a package reader or agent client.
#[derive(Clone, Debug, Eq, PartialEq)]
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
}
