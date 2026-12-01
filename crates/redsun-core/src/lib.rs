//! Deterministic, platform-independent project primitives for `RedSun`.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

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

/// A monotonically increasing revision of project state.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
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

    fn next(self) -> Self {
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

/// Deterministic state over which project operations execute.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProjectState {
    revision: Revision,
    entities: BTreeMap<StableId, Entity>,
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
            Operation::CreateEntity { id, name, .. } => {
                if self.entities.contains_key(id) {
                    return Err(OperationError::EntityAlreadyExists(*id));
                }
                self.entities.insert(
                    *id,
                    Entity {
                        id: *id,
                        name: name.clone(),
                    },
                );
                Operation::DeleteEntity {
                    expected_revision: self.revision.next(),
                    id: *id,
                }
            }
            Operation::RenameEntity { id, name, .. } => {
                let entity = self
                    .entities
                    .get_mut(id)
                    .ok_or(OperationError::EntityNotFound(*id))?;
                let old_name = std::mem::replace(&mut entity.name, name.clone());
                Operation::RenameEntity {
                    expected_revision: self.revision.next(),
                    id: *id,
                    name: old_name,
                }
            }
            Operation::DeleteEntity { id, .. } => {
                let entity = self
                    .entities
                    .remove(id)
                    .ok_or(OperationError::EntityNotFound(*id))?;
                Operation::CreateEntity {
                    expected_revision: self.revision.next(),
                    id: entity.id,
                    name: entity.name,
                }
            }
        };
        self.revision = self.revision.next();
        Ok(inverse)
    }
}

/// A typed, reversible mutation of project state.
#[derive(Clone, Debug, Eq, PartialEq)]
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
            } => *expected_revision,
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
        }
    }
}

impl std::error::Error for OperationError {}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: StableId = StableId::from_u128(0x0011_2233_4455_6677_8899_aabb_ccdd_eeff);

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
