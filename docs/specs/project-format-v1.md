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

## Assets

Assets remain in open source formats where available: glTF, PNG, WAV/OGG, and MIDI are initial targets. Every import has a sidecar metadata document containing `asset_id`, `content_hash` (`sha256:<lowercase-hex>`), declared license, source/origin, type, and import settings. The content hash detects accidental modification; the asset ID preserves identity through renames.

## Versioning and migration

Readers reject unknown major format versions. Migrations are explicit, monotonic, idempotent, and covered by before/after fixtures. Derived indexes can always be rebuilt from source files.
