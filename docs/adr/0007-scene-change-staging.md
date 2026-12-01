# ADR 0007: staged scene change commits

Status: accepted, 2026-12-01

## Decision

The first persistent change-set workflow commits one scene at a time and requires an explicit `--yes` at the CLI. It writes the planned scene under `.redsun/staging/`, stores the prior scene plus the exact change set under `.redsun/history/<change-set-id>/`, writes a pending journal, then renames the staged file over the selected scene.

## Rationale

The early package workflow needs a real, inspectable boundary between a dry run and a file-changing action. Keeping a backup and the submitted change set makes the resulting project state auditable and provides recovery evidence if final replacement fails. One-scene commits deliberately match the current scene-local revision model; coordinated multi-scene commits are deferred until a project-wide revision and journal protocol are designed.

## Consequences

- The selected file must be a `.scene.json` file inside the project's `scenes` directory after canonical path resolution.
- The full project is validated before modifying a scene, including referenced asset digests.
- A failed final replacement leaves staged data and its pending record on disk. The explicit recovery command can either resume the replacement or discard staging while retaining history.
- This is not yet a complete package archive, permission system, signature scheme, or multi-scene transaction protocol.
