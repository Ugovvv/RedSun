//! Small deterministic ECS primitives built around stable IDs.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::StableId;

/// Registry of live ECS entities in deterministic stable-ID order.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EntityRegistry {
    entities: BTreeSet<StableId>,
}

impl EntityRegistry {
    /// Registers an entity ID as live.
    ///
    /// # Errors
    ///
    /// Returns an error when the ID is already live.
    pub fn spawn(&mut self, id: StableId) -> Result<(), EcsError> {
        if self.entities.insert(id) {
            Ok(())
        } else {
            Err(EcsError::EntityAlreadyExists(id))
        }
    }

    /// Removes an entity and its components from all supplied stores.
    ///
    /// # Errors
    ///
    /// Returns an error when the entity is not live.
    pub fn despawn(
        &mut self,
        id: StableId,
        stores: &mut [&mut dyn ComponentStorage],
    ) -> Result<(), EcsError> {
        if !self.entities.remove(&id) {
            return Err(EcsError::EntityNotFound(id));
        }
        for store in stores {
            store.remove_entity(id);
        }
        Ok(())
    }

    /// Returns whether an entity is live.
    #[must_use]
    pub fn contains(&self, id: StableId) -> bool {
        self.entities.contains(&id)
    }

    /// Iterates live entities in stable-ID order.
    pub fn iter(&self) -> impl Iterator<Item = StableId> + '_ {
        self.entities.iter().copied()
    }

    /// Attaches a component to a live entity.
    ///
    /// # Errors
    ///
    /// Returns an error when the entity is not live or already has this component.
    pub fn attach<T>(
        &self,
        store: &mut ComponentStore<T>,
        id: StableId,
        component: T,
    ) -> Result<(), EcsError> {
        if !self.contains(id) {
            return Err(EcsError::EntityNotFound(id));
        }
        store.insert(id, component)
    }
}

/// Deterministic storage for one component type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComponentStore<T> {
    components: BTreeMap<StableId, T>,
}

impl<T> Default for ComponentStore<T> {
    fn default() -> Self {
        Self {
            components: BTreeMap::new(),
        }
    }
}

impl<T> ComponentStore<T> {
    /// Inserts a component. Prefer [`EntityRegistry::attach`] to preserve entity validation.
    ///
    /// # Errors
    ///
    /// Returns an error when a component for this ID already exists.
    pub fn insert(&mut self, id: StableId, component: T) -> Result<(), EcsError> {
        if self.components.insert(id, component).is_some() {
            Err(EcsError::ComponentAlreadyExists(id))
        } else {
            Ok(())
        }
    }

    /// Gets a component by entity ID.
    #[must_use]
    pub fn get(&self, id: StableId) -> Option<&T> {
        self.components.get(&id)
    }

    /// Gets a mutable component by entity ID.
    pub fn get_mut(&mut self, id: StableId) -> Option<&mut T> {
        self.components.get_mut(&id)
    }

    /// Removes and returns a component.
    pub fn remove(&mut self, id: StableId) -> Option<T> {
        self.components.remove(&id)
    }

    /// Iterates components in stable entity-ID order.
    pub fn iter(&self) -> impl Iterator<Item = (StableId, &T)> {
        self.components
            .iter()
            .map(|(id, component)| (*id, component))
    }
}

/// Type-erased component storage used to cleanly despawn entities.
pub trait ComponentStorage {
    /// Removes any component owned by the specified entity.
    fn remove_entity(&mut self, id: StableId);
}

impl<T> ComponentStorage for ComponentStore<T> {
    fn remove_entity(&mut self, id: StableId) {
        self.components.remove(&id);
    }
}

/// ECS invariant failures.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EcsError {
    /// Registration attempted to reuse a live entity ID.
    EntityAlreadyExists(StableId),
    /// The entity must be live before this operation.
    EntityNotFound(StableId),
    /// A component already exists for this entity in this store.
    ComponentAlreadyExists(StableId),
}

impl fmt::Display for EcsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EntityAlreadyExists(id) => write!(formatter, "entity {id} already exists"),
            Self::EntityNotFound(id) => write!(formatter, "entity {id} was not found"),
            Self::ComponentAlreadyExists(id) => {
                write!(formatter, "component for entity {id} already exists")
            }
        }
    }
}

impl std::error::Error for EcsError {}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: StableId = StableId::from_u128(1);
    const SECOND: StableId = StableId::from_u128(2);

    #[test]
    fn components_are_ordered_and_cleaned_up_on_despawn() {
        let mut registry = EntityRegistry::default();
        let mut health = ComponentStore::default();
        registry.spawn(SECOND).unwrap();
        registry.spawn(FIRST).unwrap();
        registry.attach(&mut health, SECOND, 50_u32).unwrap();
        registry.attach(&mut health, FIRST, 100_u32).unwrap();
        assert_eq!(
            health.iter().map(|(id, _)| id).collect::<Vec<_>>(),
            [FIRST, SECOND]
        );
        registry.despawn(FIRST, &mut [&mut health]).unwrap();
        assert!(health.get(FIRST).is_none());
        assert_eq!(health.get(SECOND), Some(&50));
    }

    #[test]
    fn components_cannot_be_attached_to_dead_entities() {
        let registry = EntityRegistry::default();
        let mut health = ComponentStore::default();
        assert_eq!(
            registry.attach(&mut health, FIRST, 100_u32),
            Err(EcsError::EntityNotFound(FIRST))
        );
    }
}
