# RedSun Project Format v1 (draft)

Status: draft. This is the public contract to implement and test incrementally.

## Layout

```text
my-game/
  project.toml
  scenes/<scene-id>.scene.json
  assets/<asset-file>
  assets/<asset-file>.meta.json
  .redsun/                 # derived cache and local history; never source of truth
```

`project.toml` is UTF-8 TOML and contains `format_version = 1`, an immutable UUID project ID, display name, and a minimum engine version. Scenes and structured operational documents are UTF-8 JSON. All generated tools use canonical UTF-8, LF endings, stable key ordering, and no locale-sensitive formatting.

## IDs and references

All persisted IDs are canonical lower-case UUID strings. An ID is never reused after deletion. Links use IDs, not paths or display names. Paths are relative, `/`-separated, and must not escape the project root.

## Scene document

A scene is a JSON object with no unknown top-level fields:

```json
{
  "format_version": 1,
  "scene_id": "lower-case UUID",
  "name": "Main",
  "entities": [{"id": "lower-case UUID", "name": "Player", "transform": {"x_mm": 0, "y_mm": 0, "z_mm": 0, "yaw_mdeg": 0}, "velocity": {"x_mm_per_second": 0, "y_mm_per_second": 0, "z_mm_per_second": 0, "yaw_mdeg_per_second": 0}}],
  "resources": [{"id": "lower-case UUID", "kind": "Mesh", "path": "assets/player.glb", "content_hash": "sha256:<64 lower-case hex digits>"}],
  "relations": [{"source": "entity UUID", "target": "resource UUID", "kind": "Uses"}]
}
```

The v1 implementation validates that every relation endpoint exists, resource paths are project-relative and safe, hashes use the canonical SHA-256 form, and IDs are unique across entities and resources. Arrays emitted by RedSun are stable-ID ordered. The first persisted components are optional `transform` and `velocity`, represented with integer millimetres/millidegrees for deterministic behavior. A velocity requires a transform; further components follow the same explicit schema pattern.

Project loading reads every `*.scene.json` file under `scenes/`, validates it independently, and keeps the resulting runtimes separated by `scene_id`. Duplicate scene IDs are rejected rather than merged.

## Assets

Assets remain in open source formats where available: glTF, PNG, WAV/OGG, and MIDI are initial targets. Every import has a sidecar metadata document containing `asset_id`, `content_hash` (`sha256:<lowercase-hex>`), declared license, source/origin, type, and import settings. The content hash detects accidental modification; the asset ID preserves identity through renames.

`redsun-cli validate` reads every asset referenced by every scene and rejects the project if its bytes do not match the recorded SHA-256 digest. This check happens before a project is considered valid for further tooling.

## Project revision

A project revision identifies the exact content of a project across sessions. It is derived, never stored: `sha256:` followed by the SHA-256 of the domain tag `redsun-project-revision-v1`, the project ID, and, for every scene in stable scene-ID order, the scene ID and the SHA-256 of its canonical JSON. Formatting and file names do not affect it; any change to scene content, including the digest of a referenced asset, does. `redsun-cli revision <project>` prints it. See ADR 0008.

## Versioning and migration

Readers reject unknown major format versions. Migrations are explicit, monotonic, idempotent, and covered by before/after fixtures. Derived indexes can always be rebuilt from source files.
