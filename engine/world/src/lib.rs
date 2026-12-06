//! RedSun World: scenes, entities, hierarchy and serialization.
//!
//! Entities are addressed by stable [`EntityId`]; components are typed fields
//! rather than a dynamic ECS for now (see docs/TECHNICAL_DECISIONS.md, D-003).

use redsun_core::{AssetId, EntityId, RedSunError, Result, SceneId};
use redsun_math::{Mat4, Transform};
use serde::{Deserialize, Serialize};

pub const SCENE_FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MeshRenderer {
    pub model: AssetId,
    pub material_override: Option<AssetId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub id: EntityId,
    pub name: String,
    pub parent: Option<EntityId>,
    pub transform: Transform,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh_renderer: Option<MeshRenderer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub format_version: u32,
    pub id: SceneId,
    pub name: String,
    /// Insertion order is preserved (stable hierarchy listing).
    entities: Vec<Entity>,
}

impl Scene {
    pub fn new(name: impl Into<String>) -> Self {
        Self { format_version: SCENE_FORMAT_VERSION, id: SceneId::new(), name: name.into(), entities: vec![] }
    }

    pub fn entities(&self) -> &[Entity] { &self.entities }
    pub fn get(&self, id: EntityId) -> Option<&Entity> { self.entities.iter().find(|e| e.id == id) }
    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> { self.entities.iter_mut().find(|e| e.id == id) }

    pub fn create_entity(&mut self, name: impl Into<String>, parent: Option<EntityId>) -> Result<EntityId> {
        if let Some(p) = parent {
            if self.get(p).is_none() { return Err(RedSunError::NotFound(format!("parent entity {p}"))); }
        }
        let id = EntityId::new();
        self.entities.push(Entity { id, name: name.into(), parent, transform: Transform::IDENTITY, mesh_renderer: None });
        Ok(id)
    }

    pub fn children(&self, id: EntityId) -> impl Iterator<Item = &Entity> {
        self.entities.iter().filter(move |e| e.parent == Some(id))
    }

    /// Deletes the entity and its whole subtree; returns removed ids.
    pub fn delete_entity(&mut self, id: EntityId) -> Result<Vec<EntityId>> {
        if self.get(id).is_none() { return Err(RedSunError::NotFound(format!("entity {id}"))); }
        let mut doomed = vec![id];
        let mut i = 0;
        while i < doomed.len() {
            let cur = doomed[i];
            doomed.extend(self.children(cur).map(|c| c.id));
            i += 1;
        }
        self.entities.retain(|e| !doomed.contains(&e.id));
        Ok(doomed)
    }

    /// Re-parent, rejecting cycles.
    pub fn set_parent(&mut self, id: EntityId, parent: Option<EntityId>) -> Result<()> {
        let mut cur = parent;
        while let Some(p) = cur {
            if p == id { return Err(RedSunError::Invalid("re-parenting would create a cycle".into())); }
            cur = self.get(p).ok_or_else(|| RedSunError::NotFound(format!("parent entity {p}")))?.parent;
        }
        self.get_mut(id).ok_or_else(|| RedSunError::NotFound(format!("entity {id}")))?.parent = parent;
        Ok(())
    }

    pub fn world_matrix(&self, id: EntityId) -> Result<Mat4> {
        let mut m = Mat4::IDENTITY;
        let mut cur = Some(id);
        let mut guard = 0;
        while let Some(c) = cur {
            let e = self.get(c).ok_or_else(|| RedSunError::NotFound(format!("entity {c}")))?;
            m = e.transform.matrix() * m;
            cur = e.parent;
            guard += 1;
            if guard > self.entities.len() { return Err(RedSunError::Invalid("cycle in hierarchy".into())); }
        }
        Ok(m)
    }

    pub fn to_json(&self) -> String { serde_json::to_string_pretty(self).expect("scene serializes") }

    pub fn from_json(s: &str) -> Result<Self> {
        let scene: Scene = serde_json::from_str(s).map_err(|e| RedSunError::Invalid(format!("scene parse: {e}")))?;
        if scene.format_version > SCENE_FORMAT_VERSION {
            return Err(RedSunError::Invalid(format!("scene format {} is newer than supported {}", scene.format_version, SCENE_FORMAT_VERSION)));
        }
        scene.validate()?;
        Ok(scene)
    }

    /// Checks unique ids, existing parents and acyclic hierarchy.
    pub fn validate(&self) -> Result<()> {
        for (i, e) in self.entities.iter().enumerate() {
            if self.entities[..i].iter().any(|o| o.id == e.id) { return Err(RedSunError::Invalid(format!("duplicate entity id {}", e.id))); }
            if let Some(p) = e.parent { if self.get(p).is_none() { return Err(RedSunError::Invalid(format!("entity {} has missing parent {p}", e.id))); } }
        }
        for e in &self.entities { self.world_matrix(e.id)?; }
        Ok(())
    }

    pub fn save(&self, path: &std::path::Path) -> Result<()> {
        let tmp = path.with_extension("rsscene.tmp");
        std::fs::write(&tmp, self.to_json()).and_then(|_| std::fs::rename(&tmp, path))
            .map_err(|e| RedSunError::Io { path: path.display().to_string(), source: e })
    }

    pub fn load(path: &std::path::Path) -> Result<Self> {
        let s = std::fs::read_to_string(path).map_err(|e| RedSunError::Io { path: path.display().to_string(), source: e })?;
        Self::from_json(&s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use redsun_math::Vec3;

    #[test]
    fn hierarchy_world_matrix() {
        let mut s = Scene::new("t");
        let a = s.create_entity("a", None).unwrap();
        let b = s.create_entity("b", Some(a)).unwrap();
        s.get_mut(a).unwrap().transform.translation = Vec3::new(1.0, 0.0, 0.0);
        s.get_mut(b).unwrap().transform.translation = Vec3::new(0.0, 2.0, 0.0);
        assert_eq!(s.world_matrix(b).unwrap().transform_point3(Vec3::ZERO), Vec3::new(1.0, 2.0, 0.0));
    }

    #[test]
    fn cycle_rejected_and_delete_subtree() {
        let mut s = Scene::new("t");
        let a = s.create_entity("a", None).unwrap();
        let b = s.create_entity("b", Some(a)).unwrap();
        let c = s.create_entity("c", Some(b)).unwrap();
        assert!(s.set_parent(a, Some(c)).is_err());
        assert_eq!(s.delete_entity(b).unwrap().len(), 2);
        assert_eq!(s.entities().len(), 1);
    }

    #[test]
    fn save_load_persists_everything() {
        let mut s = Scene::new("sandbox");
        let a = s.create_entity("Red", None).unwrap();
        s.get_mut(a).unwrap().mesh_renderer = Some(MeshRenderer { model: AssetId::new(), material_override: None });
        s.get_mut(a).unwrap().transform.translation = Vec3::new(3.0, 0.0, -1.0);
        let dir = std::env::temp_dir().join(format!("rs-{}", SceneId::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("s.rsscene");
        s.save(&p).unwrap();
        assert_eq!(Scene::load(&p).unwrap(), s);
    }

    #[test]
    fn corrupt_scene_is_rejected() {
        assert!(Scene::from_json("{not json").is_err());
        let mut s = Scene::new("t");
        let a = s.create_entity("a", None).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&s.to_json()).unwrap();
        v["entities"][0]["parent"] = serde_json::json!(EntityId::new());
        let _ = a;
        assert!(Scene::from_json(&v.to_string()).is_err());
    }
}
