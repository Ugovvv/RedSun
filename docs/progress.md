# Project progress

Last updated: 2026-12-01

## Completed

- Repository initialized as a Rust workspace under dual MIT/Apache-2.0 licensing.
- Initial architecture, project format, package format, module boundaries, budgets, and cross-platform test plan recorded.
- Phase 1 seed implemented: stable IDs, deterministic in-memory project state, reversible typed operations, strict v1 manifest parsing, and a headless CLI.

## In progress

- Phase 1: extend the data core from the seed model to resources, scenes, ECS, persistent project loading, and deterministic simulation.

## Known limitations

- Manifest parsing intentionally accepts only the currently specified v1 keys. Full project loading (scenes, assets, semantic graph) is not implemented.
- No renderer, window, asset importer, package applier, network stack, editor, or WASM runtime exists yet.
- Windows compilation and execution are defined in CI but need a first successful hosted run and later real-hardware validation.
- Performance, memory, distribution-size, GPU, and school-computer values are provisional until measured on reference hardware.

## Next steps

1. Add resource IDs and references to the semantic graph.
3. Define the first ECS storage and deterministic simulation schedule.
4. Run and record Windows CI; collect the school hardware inventory when access is available.
