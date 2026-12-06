//! `.rsmeta` sidecar: gives a source file a stable [`AssetId`] and keeps
//! importer settings independent from the source file (spec §9.6 / §10).

use redsun_core::{AssetId, RedSunError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AssetMeta {
    pub id: AssetId,
    pub kind: String,
    /// Path relative to the project root (never absolute: projects are portable).
    pub source: String,
    /// FNV-1a 64 of the source bytes at last import; used to detect external edits.
    pub source_hash: u64,
    pub import_settings: serde_json::Value,
}

pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in bytes { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
    h
}

pub fn meta_path(source: &Path) -> PathBuf {
    let mut s = source.as_os_str().to_owned();
    s.push(".rsmeta");
    PathBuf::from(s)
}

/// Load the sidecar if present (id preserved across reimport) or create it.
/// Returns `(meta, changed_since_last_import)`.
pub fn load_or_create(project_root: &Path, source: &Path, kind: &str) -> Result<(AssetMeta, bool)> {
    let io = |p: &Path, e| RedSunError::Io { path: p.display().to_string(), source: e };
    let bytes = std::fs::read(source).map_err(|e| io(source, e))?;
    let hash = fnv1a64(&bytes);
    let rel = source.strip_prefix(project_root).unwrap_or(source).to_string_lossy().replace('\\', "/");
    let mp = meta_path(source);
    if mp.exists() {
        let txt = std::fs::read_to_string(&mp).map_err(|e| io(&mp, e))?;
        let mut m: AssetMeta = serde_json::from_str(&txt).map_err(|e| RedSunError::Invalid(format!("{}: {e}", mp.display())))?;
        let changed = m.source_hash != hash;
        m.source_hash = hash;
        m.source = rel;
        save(&mp, &m)?;
        Ok((m, changed))
    } else {
        let m = AssetMeta { id: AssetId::new(), kind: kind.into(), source: rel, source_hash: hash, import_settings: serde_json::json!({}) };
        save(&mp, &m)?;
        Ok((m, true))
    }
}

fn save(p: &Path, m: &AssetMeta) -> Result<()> {
    let txt = serde_json::to_string_pretty(m).expect("serializable");
    std::fs::write(p, txt).map_err(|e| RedSunError::Io { path: p.display().to_string(), source: e })
}
