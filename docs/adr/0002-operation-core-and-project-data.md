# ADR 0002: operation core and project data

Status: accepted, 2026-12-01

## Decision

All project mutation flows through typed operations with preconditions and inverses. GUI, CLI, future agent API, and packages are clients of this same operation layer. Project state has stable IDs and deterministic ordering. Text project files are the source of truth; the semantic graph is derived and rebuildable.

The v1 project format uses TOML for small manifests and JSON for structured scene, operation, and package documents. Binary assets use established interchange formats and have adjacent metadata with a content hash and stable asset ID.

## Rationale

TOML keeps human-authored root configuration concise. JSON has mature schema tooling and predictable interoperability for operations and package manifests. Separating them avoids forcing one format into jobs it performs poorly.

## Consequences

The initial Rust implementation uses only the standard library; parsing dependencies will be selected in a separate ADR after benchmarks and license review. Text formatting must be canonicalized by tools to keep diffs stable.
