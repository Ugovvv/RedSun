<<<<<<< HEAD
# RedSun

RedSun is an open-source, offline-first game-creation ecosystem. The project is being built incrementally around a deterministic data core, typed operations, inspectable project files, and the same capabilities for people, tools, and AI agents.

## Current state

Phase 0 is documented and Phase 1 has a deliberately small, tested foundation:

- stable, platform-independent IDs;
- deterministic project state and revisions;
- typed, reversible project operations;
- a headless CLI that creates and validates a minimal project.

The created project contains `scenes/00000000-0000-0000-0000-000000000002.scene.json`, a valid empty scene snapshot; `validate` checks the manifest, every `*.scene.json` in `scenes/`, and the SHA-256 digest of every referenced asset.

`plan` is read-only: it validates and applies a JSON change set in memory, then writes the planned scene JSON to standard output. `apply` requires an explicit `--yes`, stages the replacement, and records the original scene and change set under `.redsun/history/` before replacing the scene. `recover` also requires `--yes` and can explicitly resume or discard a retained staged change.

Rendering, editors, networking, packages, and game content are not implemented yet. See [progress.md](docs/progress.md) for the precise status.

## Quick start

```sh
cargo test --workspace
cargo run -p redsun-cli -- init examples/minimal
cargo run -p redsun-cli -- validate examples/minimal
cargo run -p redsun-cli -- simulate examples/minimal 60
cargo run -p redsun-cli -- plan examples/minimal examples/minimal/scenes/00000000-0000-0000-0000-000000000011.scene.json examples/change-sets/create-player.json
cargo run -p redsun-cli -- apply examples/minimal examples/minimal/scenes/00000000-0000-0000-0000-000000000011.scene.json examples/change-sets/create-player.json --yes
```

## Repository map

- `crates/redsun-core`: portable domain model; it must not depend on windows, GPU, or UI code.
- `crates/redsun-cli`: headless entry point for automation and validation.
- `docs/adr`: architecture decision records.
- `docs/specs`: versioned public-format specifications.
- `docs/architecture`: module boundaries and build/test strategy.

## License

Licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. New third-party dependencies need an ADR with rationale, license, portability impact, performance impact, and alternatives.
=======
# RedSun
>>>>>>> 0875bcd (Initial commit)
