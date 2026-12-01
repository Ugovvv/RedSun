# Project progress

Last updated: 2026-12-01

## Completed

- Repository initialized as a Rust workspace under dual MIT/Apache-2.0 licensing.
- Initial architecture, project format, package format, module boundaries, budgets, and cross-platform test plan recorded.
- Phase 1 seed implemented: stable IDs; deterministic entities, resources and semantic relations; reversible atomic operations/batches; strict v1 manifest parsing; fixed-step simulation; first ECS component storage; persisted transforms loaded into ECS runtime stores; in-memory target/revision-checked package transactions with undo/redo history; and a headless CLI.

## In progress

- Phase 1: extend the data core from the seed model to resources, scenes, ECS, persistent project loading, and deterministic simulation.

## Known limitations

- The CLI loads and validates manifests, all persisted scene snapshots (each preserving its own runtime), and the SHA-256 digest of every scene-referenced asset.
- No renderer, window, asset importer, package applier, network stack, editor, or WASM runtime exists yet.
- Package archive reading, permissions, signatures, recovery commands, and test execution remain unimplemented. The CLI has a read-only `plan` command and an explicitly confirmed `apply` command that stages a change, retains an on-disk backup plus change-set history, then replaces one scene; change sets are not yet archives or complete packages.
- Windows compilation and execution are defined in CI but need a first successful hosted run and later real-hardware validation.
- Performance, memory, distribution-size, GPU, and school-computer values are provisional until measured on reference hardware.

## Next steps

1. Add the recovery command for interrupted staged scene changes, then design project-wide/multi-scene transactions.
2. Run and record Windows CI; collect the school hardware inventory when access is available.
