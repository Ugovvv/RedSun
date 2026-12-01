# Project progress

Last updated: 2026-12-01

## Completed

- Repository initialized as a Rust workspace under dual MIT/Apache-2.0 licensing.
- Initial architecture, project format, package format, module boundaries, budgets, and cross-platform test plan recorded.
- Phase 1 seed implemented: stable IDs; deterministic entities, resources and semantic relations; reversible atomic operations/batches; strict v1 manifest parsing; fixed-step simulation; first ECS component storage; persisted deterministic transforms; in-memory target/revision-checked package transactions with undo/redo history; and a headless CLI.

## In progress

- Phase 1: extend the data core from the seed model to resources, scenes, ECS, persistent project loading, and deterministic simulation.

## Known limitations

- The CLI validates manifests and scene snapshots, but a full multi-scene project loader and on-disk asset metadata remain unimplemented.
- No renderer, window, asset importer, package applier, network stack, editor, or WASM runtime exists yet.
- Package archive reading, permissions, signatures, persistent history, and test execution remain unimplemented. The CLI now has a read-only `plan` command that validates a change set against one persisted scene and emits the resulting scene without modifying files; change sets are not yet archives or complete packages.
- Windows compilation and execution are defined in CI but need a first successful hosted run and later real-hardware validation.
- Performance, memory, distribution-size, GPU, and school-computer values are provisional until measured on reference hardware.

## Next steps

1. Add a complete multi-scene project loader that reconstructs semantic state and component stores without flattening scene boundaries.
2. Connect persisted components to ECS runtime stores and execute a deterministic transform-system fixture through the fixed scheduler.
3. Implement durable package application: staging area, recovery, persistent history and explicit confirmation boundaries.
4. Run and record Windows CI; collect the school hardware inventory when access is available.
