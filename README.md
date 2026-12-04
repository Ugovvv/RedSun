# RedSun

RedSun is an open-source, offline-first game-creation ecosystem. The project is being built incrementally around a deterministic data core, typed operations, inspectable project files, and the same capabilities for people, tools, and AI agents.

## Current state

Phase 0 is documented and Phase 1 has a deliberately small, tested foundation:

- stable, platform-independent IDs;
- deterministic project state and revisions;
- typed, reversible project operations;
- derived project revisions and journaled multi-scene transactions with rollback;
- a headless CLI that creates, validates, plans and applies changes to a minimal project.

The created project contains `scenes/00000000-0000-0000-0000-000000000002.scene.json`, a valid empty scene snapshot; `validate` checks the manifest, every `*.scene.json` in `scenes/`, and the SHA-256 digest of every referenced asset.

`plan` is read-only: it validates and applies a JSON change set in memory, then writes the planned scene JSON to standard output. `apply` requires an explicit `--yes`, stages the replacement, and records the original scene and change set under `.redsun/history/` before replacing the scene. `recover` also requires `--yes` and can explicitly resume or discard a retained staged change.

`revision` prints the project's derived content revision. `plan-tx`, `apply-tx --yes` and `recover-tx --yes` do the same for a transaction that changes several scenes at once: all scenes change or none do, a stale plan is rejected, and an interrupted commit can be resumed or rolled back from disk.

Rendering, editors, networking, packages, and game content are not implemented yet. See [progress.md](docs/progress.md) for the precise status.

## Quick start

```sh
cargo test --workspace
cargo run -p redsun-cli -- init examples/minimal
cargo run -p redsun-cli -- validate examples/minimal
cargo run -p redsun-cli -- simulate examples/minimal 60
cargo run -p redsun-cli -- plan examples/minimal examples/minimal/scenes/00000000-0000-0000-0000-000000000011.scene.json examples/change-sets/create-player.json
cargo run -p redsun-cli -- revision examples/minimal
cargo run -p redsun-cli -- plan-tx examples/minimal examples/transactions/create-two-players.json
cargo run -p redsun-cli -- render examples/render-demo /tmp/arena.png 60
```

GPU support is optional (it needs Rust 1.87+ and a longer first build) and is not part of the default workspace members:

```sh
cargo run -p redsun-cli --features gpu -- gpu-info
cargo run -p redsun-cli --features gpu -- render examples/render-demo /tmp/arena-gpu.png 60 --gpu
cargo run -p redsun-cli --features gpu -- render-compare examples/render-demo /tmp/compare 60
cargo test -p redsun-gfx-wgpu -- --nocapture
```

RedSun Studio (first editor window: 3D sandbox with a selectable console look, scene list, inspector and log; needs OpenGL 3.3):

```sh
cargo run --release -p redsun-studio
cargo run --release -p redsun-studio -- --style crt
cargo run -p redsun-cli -- render3d /tmp/sandbox.png psx 2   # headless: modern|psx|n64|crt|gameboy
```

In the viewport: W A S D move, Q and E down and up, Shift faster, drag to look, Space pauses.

Live viewer (opens a window; Space pause, R reload, +/- or wheel zoom, arrows pan, Esc quit):

```sh
cargo run -p redsun-viewer -- examples/render-demo
cargo run -p redsun-viewer -- examples/render-demo --frames 120   # closes itself, for a smoke test
```

`render-compare` writes `-software.png`, `-gpu.png` and `-diff.png` next to the prefix and prints how many pixels differ.

`render` simulates the first scene for the given number of ticks and writes a 256x256 top-down PNG (software renderer, no GPU or window needed). The same bytes come out on every platform; `examples/render-demo/expected-*.png` are the reference images checked by the tests.

`apply-tx` (like the single-scene `apply`) modifies a project, so try it on a copy to keep the checked-in example (and the tests that depend on it) unchanged:

```sh
cp -r examples/minimal /tmp/redsun-demo
cargo run -p redsun-cli -- apply-tx /tmp/redsun-demo examples/transactions/create-two-players.json --yes
cargo run -p redsun-cli -- revision /tmp/redsun-demo
```

## Repository map

- `crates/redsun-core`: portable domain model; it must not depend on windows, GPU, or UI code.
- `crates/redsun-render`: deterministic software renderer and PNG output (first rendering backend, no GPU).
- `crates/redsun-gfx-wgpu`: GPU backend on wgpu (Vulkan/DX12/GL). Optional; excluded from default members.
- `crates/redsun-studio`: the editor window (egui). Optional; excluded from default members.
- `crates/redsun-viewer`: live window (winit + wgpu) over a testable `ViewerState`. Optional; excluded from default members.
- `crates/redsun-cli`: headless entry point for automation and validation.
- `docs/adr`: architecture decision records.
- `docs/specs`: versioned public-format specifications.
- `docs/architecture`: module boundaries and build/test strategy.

## License

Licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. New third-party dependencies need an ADR with rationale, license, portability impact, performance impact, and alternatives.
