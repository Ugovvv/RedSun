//! RedSun Core: identifiers and error types shared by every engine crate.
//!
//! IDs are stable UUIDs (never names or paths) so scenes, assets and MCP
//! clients keep valid references across renames and reimports.

use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! stable_id {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub uuid::Uuid);
        impl $name {
            pub fn new() -> Self { Self(uuid::Uuid::new_v4()) }
            pub fn parse(s: &str) -> std::result::Result<Self, uuid::Error> { uuid::Uuid::parse_str(s).map(Self) }
        }
        impl Default for $name { fn default() -> Self { Self::new() } }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { self.0.fmt(f) }
        }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self.0)
            }
        }
    };
}

stable_id!(/// Stable identifier of an imported asset (survives reimport and moves).
    AssetId);
stable_id!(/// Stable identifier of an entity inside a scene.
    EntityId);
stable_id!(/// Stable identifier of a scene.
    SceneId);

#[derive(Debug, thiserror::Error)]
pub enum RedSunError {
    #[error("I/O error on {path}: {source}")]
    Io { path: String, #[source] source: std::io::Error },
    #[error("invalid data: {0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(String),
}

pub type Result<T> = std::result::Result<T, RedSunError>;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids_roundtrip_through_json() {
        let id = EntityId::new();
        let s = serde_json::to_string(&id).unwrap();
        assert_eq!(serde_json::from_str::<EntityId>(&s).unwrap(), id);
        assert_eq!(EntityId::parse(&id.to_string()).unwrap(), id);
    }
}
