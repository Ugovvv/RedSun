# RedSun Change Package Format v1 (draft)

Status: draft. A package describes a transaction, not a file replacement.

## Archive layout

```text
manifest.json
ops.json
assets/
tests/
hashes.json
```

The archive encoding and optional signature scheme are deliberately deferred; the logical layout is stable now.

The initial implementation provides the in-memory transaction core: it verifies the target project ID and base revision, applies the ordered operations atomically, and stores semantic inverses for undo. The headless CLI can also commit one JSON change set to one scene when explicitly confirmed: it stages the new scene, stores `before.scene.json` and `change-set.json` in `.redsun/history/<change-set-id>/`, records a pending journal, then replaces the scene. A failed final replacement leaves the staged file and journal intact; the explicitly confirmed recovery command can resume that replacement or discard only the staged data while preserving history. Archive reading and permissions are subsequent work.

The transaction document is now serializable as strict JSON with `id`, `target_project_id`, `base_revision`, and `operations`; syntax decoding does not apply it. The receiver still validates the target, base revision and each operation before it changes state. This JSON document is the precursor to `ops.json`, not the full archive manifest.

## Project transactions (multi-scene)

A project transaction changes several scenes as one unit. It is strict JSON:

```json
{
  "id": "lower-case UUID",
  "target_project_id": "lower-case UUID",
  "expected_project_revision": "sha256:<64 lower-case hex digits>",
  "scenes": [
    {"scene_id": "lower-case UUID", "base_revision": 0, "operations": [{"CreateEntity": {"expected_revision": 0, "id": "lower-case UUID", "name": "Player"}}]}
  ]
}
```

`expected_project_revision` is the project revision the transaction was planned against; a project that has changed since is rejected as stale. `base_revision` is the semantic revision of the loaded scene (its item count) and each operation carries its own expected revision. Scenes apply in stable scene-ID order. `redsun-cli plan-tx` is read-only; `apply-tx ... --yes` commits; `recover-tx ... <resume|rollback> --yes` resolves an interrupted commit. Every resource a planned scene references must exist with the declared digest before anything is written. Staging, history, journal and recovery rules are in ADR 0008. This document is the precursor to `ops.json`, not the archive manifest.

## Manifest requirements

The manifest declares package ID and version, intended project ID, base revision/hash, minimum engine and project-format versions, requested permissions, capability tier, dependencies, WASM presence, and required validations. A package that targets another project or an incompatible major format is rejected.

## Operation requirements

`ops.json` holds ordered typed operations. Each write carries an expected revision or expected target hash. Supported seed operations are `create_entity`, `rename_entity`, and `delete_entity`; the format is extensible through versioned operation names. An unknown required operation is rejected.

## Application procedure

1. Validate archive paths, hashes, manifest compatibility, permissions, and declared dependencies.
2. Build a dry-run diff and detect revision/precondition conflicts.
3. Obtain human confirmation for deletions, permission elevation, and executable content.
4. Apply in a staging area; either all operations validate or none are committed.
5. Run declared validation/tests. On failure, restore the pre-application snapshot and record the result.

Packages cannot reference paths outside the project root and cannot run native code. Future WASM support is explicitly capability-scoped and requires a separate confirmation step.
