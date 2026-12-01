//! Persistent scene snapshots and strict JSON conversion.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::ecs::{ComponentStore, EcsError, EntityRegistry};
use crate::simulation::{ScheduledSystem, Tick};
use crate::{Operation, ProjectState, Relation, ResourceKind, Revision, StableId};

/// Current scene-document format version.
pub const SCENE_FORMAT_VERSION: u32 = 1;

/// A self-contained scene snapshot.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SceneDocument {
    /// Scene document format version.
    pub format_version: u32,
    /// Immutable scene identity.
    pub scene_id: StableId,
    /// Display name for editor and query use.
    pub name: String,
    /// Entities in stable ID order when emitted by `RedSun`.
    pub entities: Vec<SceneEntity>,
    /// Asset metadata needed by scene links.
    pub resources: Vec<SceneResource>,
    /// Directed resource/entity links.
    pub relations: Vec<Relation>,
}

/// Persisted entity information for the first scene format.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SceneEntity {
    /// Stable entity identity.
    pub id: StableId,
    /// Human-readable name.
    pub name: String,
    /// Optional deterministic spatial component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform: Option<Transform>,
    /// Optional fixed-point velocity component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub velocity: Option<TransformVelocity>,
}

/// A spatial component using fixed-point millimetres and millidegrees.
///
/// Integer storage avoids platform-dependent floating-point serialization and
/// gives early deterministic simulation a stable unit convention.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Transform {
    /// X position in millimetres.
    pub x_mm: i32,
    /// Y position in millimetres.
    pub y_mm: i32,
    /// Z position in millimetres.
    pub z_mm: i32,
    /// Yaw around the vertical axis in millidegrees.
    pub yaw_mdeg: i32,
}

/// Fixed-point velocity used by the first deterministic movement system.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TransformVelocity {
    /// X velocity in millimetres per second.
    pub x_mm_per_second: i32,
    /// Y velocity in millimetres per second.
    pub y_mm_per_second: i32,
    /// Z velocity in millimetres per second.
    pub z_mm_per_second: i32,
    /// Yaw velocity in millidegrees per second.
    pub yaw_mdeg_per_second: i32,
}

/// Loaded scene data split into semantic state and deterministic ECS stores.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SceneRuntime {
    name: String,
    state: ProjectState,
    entities: EntityRegistry,
    transforms: ComponentStore<Transform>,
    velocities: ComponentStore<TransformVelocity>,
}

impl SceneRuntime {
    /// Returns the scene display name retained from the persisted snapshot.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the semantic state associated with this scene.
    #[must_use]
    pub const fn state(&self) -> &ProjectState {
        &self.state
    }

    /// Returns the deterministic entity registry.
    #[must_use]
    pub const fn entities(&self) -> &EntityRegistry {
        &self.entities
    }

    /// Returns persisted transform components.
    #[must_use]
    pub const fn transforms(&self) -> &ComponentStore<Transform> {
        &self.transforms
    }

    /// Returns mutable transform components for deterministic systems.
    pub fn transforms_mut(&mut self) -> &mut ComponentStore<Transform> {
        &mut self.transforms
    }

    /// Returns persisted velocity components.
    #[must_use]
    pub const fn velocities(&self) -> &ComponentStore<TransformVelocity> {
        &self.velocities
    }
}

/// Persisted resource metadata.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SceneResource {
    /// Stable resource identity.
    pub id: StableId,
    /// Declared resource kind.
    pub kind: ResourceKind,
    /// Project-relative asset path.
    pub path: String,
    /// Canonical SHA-256 asset hash.
    pub content_hash: String,
}

impl SceneDocument {
    /// Creates a serializable snapshot from project state.
    #[must_use]
    pub fn from_state(scene_id: StableId, name: impl Into<String>, state: &ProjectState) -> Self {
        Self {
            format_version: SCENE_FORMAT_VERSION,
            scene_id,
            name: name.into(),
            entities: state
                .entities()
                .map(|entity| SceneEntity {
                    id: entity.id,
                    name: entity.name.clone(),
                    transform: None,
                    velocity: None,
                })
                .collect(),
            resources: state
                .resources()
                .map(|resource| SceneResource {
                    id: resource.id,
                    kind: resource.kind,
                    path: resource.path.clone(),
                    content_hash: resource.content_hash.clone(),
                })
                .collect(),
            relations: state.relations().collect(),
        }
    }

    /// Rebuilds a scene snapshot from new state while retaining known
    /// component data for entities that still exist.
    #[must_use]
    pub fn from_state_preserving_components(&self, state: &ProjectState) -> Self {
        let components = self
            .entities
            .iter()
            .map(|entity| (entity.id, (entity.transform, entity.velocity)))
            .collect::<BTreeMap<_, _>>();
        let mut document = Self::from_state(self.scene_id, self.name.clone(), state);
        for entity in &mut document.entities {
            if let Some((transform, velocity)) = components.get(&entity.id).copied() {
                entity.transform = transform;
                entity.velocity = velocity;
            }
        }
        document
    }

    /// Loads the scene into semantic and ECS runtime stores.
    ///
    /// # Errors
    ///
    /// Returns an error when document or ECS invariants are violated.
    pub fn into_runtime(self) -> Result<SceneRuntime, SceneError> {
        let state = self.clone().into_state()?;
        let mut entities = EntityRegistry::default();
        let mut transforms = ComponentStore::default();
        let mut velocities = ComponentStore::default();
        for entity in self.entities {
            entities.spawn(entity.id).map_err(SceneError::Ecs)?;
            if let Some(transform) = entity.transform {
                entities
                    .attach(&mut transforms, entity.id, transform)
                    .map_err(SceneError::Ecs)?;
            }
            if let Some(velocity) = entity.velocity {
                if transforms.get(entity.id).is_none() {
                    return Err(SceneError::VelocityWithoutTransform(entity.id));
                }
                entities
                    .attach(&mut velocities, entity.id, velocity)
                    .map_err(SceneError::Ecs)?;
            }
        }
        Ok(SceneRuntime {
            name: self.name,
            state,
            entities,
            transforms,
            velocities,
        })
    }

    /// Writes a scene snapshot from a loaded runtime.
    #[must_use]
    pub fn from_runtime(
        scene_id: StableId,
        name: impl Into<String>,
        runtime: &SceneRuntime,
    ) -> Self {
        let mut document = Self::from_state(scene_id, name, runtime.state());
        for entity in &mut document.entities {
            entity.transform = runtime.transforms().get(entity.id).copied();
            entity.velocity = runtime.velocities().get(entity.id).copied();
        }
        document
    }

    /// Converts the snapshot into a fresh validated project state.
    ///
    /// # Errors
    ///
    /// Returns an error for an incompatible, malformed, or semantically invalid
    /// scene. No partially built state is returned.
    pub fn into_state(self) -> Result<ProjectState, SceneError> {
        if self.format_version != SCENE_FORMAT_VERSION {
            return Err(SceneError::UnsupportedFormatVersion(self.format_version));
        }
        if self.name.trim().is_empty() {
            return Err(SceneError::EmptyName);
        }
        let mut state = ProjectState::new();
        let mut operations = Vec::new();
        let mut revision = Revision::initial();
        for entity in self.entities {
            operations.push(Operation::CreateEntity {
                expected_revision: revision,
                id: entity.id,
                name: entity.name,
            });
            revision = next_revision(revision);
        }
        for resource in self.resources {
            operations.push(Operation::CreateResource {
                expected_revision: revision,
                id: resource.id,
                kind: resource.kind,
                path: resource.path,
                content_hash: resource.content_hash,
            });
            revision = next_revision(revision);
        }
        for relation in self.relations {
            operations.push(Operation::AddRelation {
                expected_revision: revision,
                source: relation.source,
                target: relation.target,
                kind: relation.kind,
            });
            revision = next_revision(revision);
        }
        state
            .apply_batch(&operations)
            .map_err(SceneError::Operation)?;
        Ok(state)
    }

    /// Decodes and semantically validates an UTF-8 JSON scene.
    ///
    /// # Errors
    ///
    /// Returns an error when JSON syntax/schema or semantic validation fails.
    pub fn parse_json(input: &str) -> Result<Self, SceneError> {
        let document: Self = serde_json::from_str(input).map_err(SceneError::Json)?;
        document.clone().into_runtime()?;
        Ok(document)
    }

    /// Writes canonical pretty JSON with a final newline.
    ///
    /// # Errors
    ///
    /// Returns an error only if serialization fails.
    pub fn to_json(&self) -> Result<String, SceneError> {
        let mut json = serde_json::to_string_pretty(self).map_err(SceneError::Json)?;
        json.push('\n');
        Ok(json)
    }
}

fn next_revision(revision: Revision) -> Revision {
    // Operation application itself validates revisions. This constructor only
    // assigns the deterministic sequence for one fresh-scene transaction.
    Revision::from_raw(revision.get().saturating_add(1))
}

/// Updates transforms from fixed-point velocities during one scheduler tick.
#[derive(Debug, Default)]
pub struct TransformIntegrationSystem;

impl ScheduledSystem<SceneRuntime> for TransformIntegrationSystem {
    fn run(&mut self, runtime: &mut SceneRuntime, tick: Tick) {
        let updates = runtime
            .velocities()
            .iter()
            .map(|(id, velocity)| (id, *velocity))
            .collect::<Vec<_>>();
        for (id, velocity) in updates {
            if let Some(transform) = runtime.transforms_mut().get_mut(id) {
                transform.x_mm =
                    integrate(transform.x_mm, velocity.x_mm_per_second, tick.delta_micros);
                transform.y_mm =
                    integrate(transform.y_mm, velocity.y_mm_per_second, tick.delta_micros);
                transform.z_mm =
                    integrate(transform.z_mm, velocity.z_mm_per_second, tick.delta_micros);
                transform.yaw_mdeg = integrate(
                    transform.yaw_mdeg,
                    velocity.yaw_mdeg_per_second,
                    tick.delta_micros,
                );
            }
        }
    }
}

fn integrate(value: i32, velocity_per_second: i32, delta_micros: u32) -> i32 {
    let delta = (i64::from(velocity_per_second) * i64::from(delta_micros)) / 1_000_000;
    let clamped = i64::from(value)
        .saturating_add(delta)
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    i32::try_from(clamped).expect("clamped fixed-point value fits i32")
}

/// Scene loading or serialization failure.
#[derive(Debug)]
pub enum SceneError {
    /// JSON syntax or schema error.
    Json(serde_json::Error),
    /// The scene has an unsupported format version.
    UnsupportedFormatVersion(u32),
    /// Scene names must not be blank.
    EmptyName,
    /// A semantic operation was invalid.
    Operation(crate::OperationError),
    /// ECS loading invariants failed.
    Ecs(EcsError),
    /// A velocity needs an associated transform.
    VelocityWithoutTransform(StableId),
}

impl fmt::Display for SceneError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "invalid scene JSON: {error}"),
            Self::UnsupportedFormatVersion(version) => {
                write!(formatter, "scene format version {version} is unsupported")
            }
            Self::EmptyName => formatter.write_str("scene name must not be empty"),
            Self::Operation(error) => {
                write!(formatter, "scene violates project invariants: {error}")
            }
            Self::Ecs(error) => write!(formatter, "scene violates ECS invariants: {error}"),
            Self::VelocityWithoutTransform(id) => {
                write!(formatter, "entity {id} has velocity without transform")
            }
        }
    }
}

impl std::error::Error for SceneError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RelationKind;

    const SCENE_ID: StableId = StableId::from_u128(1);
    const ENTITY_ID: StableId = StableId::from_u128(2);
    const RESOURCE_ID: StableId = StableId::from_u128(3);
    const HASH: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn document() -> SceneDocument {
        SceneDocument {
            format_version: 1,
            scene_id: SCENE_ID,
            name: "Main".into(),
            entities: vec![SceneEntity {
                id: ENTITY_ID,
                name: "Player".into(),
                transform: Some(Transform {
                    x_mm: 1_000,
                    y_mm: 0,
                    z_mm: -500,
                    yaw_mdeg: 90_000,
                }),
                velocity: Some(TransformVelocity {
                    x_mm_per_second: 1_000,
                    y_mm_per_second: 0,
                    z_mm_per_second: 0,
                    yaw_mdeg_per_second: 0,
                }),
            }],
            resources: vec![SceneResource {
                id: RESOURCE_ID,
                kind: ResourceKind::Mesh,
                path: "assets/player.glb".into(),
                content_hash: HASH.into(),
            }],
            relations: vec![Relation {
                source: ENTITY_ID,
                target: RESOURCE_ID,
                kind: RelationKind::Uses,
            }],
        }
    }

    #[test]
    fn scene_round_trips_through_canonical_json_and_state() {
        let original = document();
        let json = original.to_json().unwrap();
        let decoded = SceneDocument::parse_json(&json).unwrap();
        let state = decoded.clone().into_state().unwrap();
        assert_eq!(decoded, original);
        assert_eq!(state.entity(ENTITY_ID).unwrap().name, "Player");
        assert_eq!(
            state.resource(RESOURCE_ID).unwrap().kind,
            ResourceKind::Mesh
        );
    }

    #[test]
    fn rebuilding_state_preserves_known_components() {
        let original = document();
        let state = original.clone().into_state().unwrap();
        let rebuilt = original.from_state_preserving_components(&state);
        assert_eq!(
            rebuilt.entities[0].transform,
            original.entities[0].transform
        );
    }

    #[test]
    fn scene_runtime_populates_ecs_and_round_trips_components() {
        let original = document();
        let runtime = original.clone().into_runtime().unwrap();
        assert!(runtime.entities().contains(ENTITY_ID));
        assert_eq!(
            runtime.transforms().get(ENTITY_ID),
            original.entities[0].transform.as_ref()
        );
        assert_eq!(
            SceneDocument::from_runtime(SCENE_ID, "Main", &runtime),
            original
        );
    }

    #[test]
    fn transform_integration_uses_the_fixed_scheduler_delta() {
        let mut runtime = document().into_runtime().unwrap();
        let mut scheduler = crate::simulation::FixedScheduler::new(500_000, 7).unwrap();
        scheduler
            .add_system(10, "transform_integration", TransformIntegrationSystem)
            .unwrap();
        scheduler.tick(&mut runtime);
        assert_eq!(runtime.transforms().get(ENTITY_ID).unwrap().x_mm, 1_500);
    }

    #[test]
    fn scene_rejects_unknown_and_semantically_invalid_data() {
        let unknown = "{\"format_version\":1,\"scene_id\":\"00000000-0000-0000-0000-000000000001\",\"name\":\"Main\",\"entities\":[],\"resources\":[],\"relations\":[],\"extra\":true}";
        assert!(matches!(
            SceneDocument::parse_json(unknown),
            Err(SceneError::Json(_))
        ));
        let mut invalid = document();
        invalid.relations[0].target = StableId::from_u128(4);
        assert!(matches!(
            invalid.into_state(),
            Err(SceneError::Operation(_))
        ));
    }
}
