# ADR 0008: project revisions and multi-scene transactions

Status: accepted, 2026-12-01

## Decision

**Project revision.** A project revision is a derived SHA-256 digest of the project ID and of every scene's canonical JSON, in stable scene-ID order, under the domain tag `redsun-project-revision-v1`. It is spelled `sha256:<64 lower-case hex digits>`. It is never stored: it is recomputed from the source files whenever needed. Scene content already carries the digest of every referenced asset, so asset changes change the revision. Whitespace, key order and file names do not. Manifest metadata other than the project ID, and everything under `.redsun/`, are excluded.

**Project transaction.** A `ProjectTransaction` is strict JSON with `id`, `target_project_id`, `expected_project_revision` and a list of per-scene changes (`scene_id`, `base_revision`, ordered `operations`). Scenes apply in stable scene-ID order whatever the document order. The transaction is rejected when the target differs, the list is empty or repeats a scene, a scene is unknown, or the project's current revision differs from `expected_project_revision`.

**Commit protocol.**

1. Reject a reused transaction ID (staging or history already exists).
2. Plan entirely in memory: every scene's operations apply or none do.
3. Verify the files and digests of every resource in the planned scenes, before any write.
4. Write each new scene to `.redsun/staging/<id>/`, copy each original to `.redsun/history/<id>/before/`, and write `transaction.json` to history.
5. Write the journal `.redsun/staging/<id>/journal.json` last, with `fsync`. Any failure up to here removes everything this attempt created.
6. Rename each staged scene over its target.
7. Reload the project and require the planned revision. Then remove the staging directory.

**Recovery.** `Resume` replaces every scene that is still staged, skipping scenes already replaced. `Rollback` first requires every backup to exist, then restores every scene byte for byte from `before/`. Both verify the resulting revision against the journal and keep history.

## Rationale

Scene-local revisions are not persisted: a loaded scene's revision is the number of items it contains. There was no concurrency token that survives a restart, and ADR 0007 deliberately deferred multi-scene commits until one existed. A content digest is derived and rebuildable, which fits the rule that text files are the source of truth, and it is independent of any tool, AI or version-control system.

Alternatives considered:

- A counter stored in `project.toml`: a second source of truth, and a guaranteed merge conflict when two branches both change a project.
- File modification times or sizes: not content-based and not portable across copies, archives and USB drives.
- A version-control commit hash: couples the format to one tool and does not exist for unversioned projects.
- Single-scene commits only (ADR 0007): cannot express a change that spans scenes, such as moving a character between them.

## Consequences

- Renaming several files is not one atomic filesystem action. A crash mid-commit leaves a mix of old and new scenes until `recover-tx` runs; the journal and backups make both directions possible without any other state.
- There is no lock. Concurrent writers are detected by the revision check at planning and again after commit, but a window between those two exists. An advisory lock is deferred.
- Computing a revision reads and canonicalizes every scene, so its cost grows with project size. Cached digests are a later optimization; the budget is not yet measured.
- Changing how the digest is computed requires a new domain tag and an explicit migration.
- `fs::rename` replacing an existing file worked on the hosted `windows-latest` runner (2026-12-04), with the same resulting revision hash as Linux; real-hardware confirmation is still pending.
- The single-scene commands from ADR 0007 remain. They now also verify the files and digests of the planned scene's resources before any write, the same check transactions use.
