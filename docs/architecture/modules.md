# Module architecture

Dependencies point downward only. A crate may not depend on a product/UI crate to implement engine behavior.

```text
Studio / Agent API / Package CLI / Player
                 |
       operation registry + queries
                 |
   project model + resources + ECS + scheduler
                 |
 renderer / audio / physics / network / asset pipeline
                 |
      platform abstraction and backend adapters
```

Initial crates:

- `redsun-core`: IDs, revisions, project state, operations, validation, deterministic primitives, the first ECS storage, project loading, derived project revisions and journaled multi-scene transactions.
- `redsun-assets`: neutral model data (`Model`, `Skeleton`, `Clip`), CPU skinning and, behind the default `import` feature, the GLB importer (ADR 0013). Depends on nothing in the workspace.
- `redsun-render`: backend-neutral `DrawList`, the `Renderer` trait (the RHI), the deterministic integer-math software backend, image comparison, a top-down 2D scene view and a dependency-free PNG encoder. Depends on `redsun-core` and on `redsun-assets` (without its importer, for the `d3::model` adapter); `redsun-core` never depends on it.
- `redsun-gfx-wgpu`: the wgpu `Renderer` backend (offscreen draw and readback) and adapter listing. Depends on `redsun-render`; nothing depends on it except the CLI behind its `gpu` feature. Needs Rust 1.87 or newer.
- `redsun-studio`: egui/eframe editor window. It draws the `redsun-render::d3` sandbox on the CPU into a texture and shows outliner, style settings, inspector and log. Needs Rust 1.87+ and OpenGL 3.3.
- `redsun-viewer`: `ViewerState` (fixed-step simulation, camera, pause, reload; no window, unit-tested) plus the `redsun-viewer` binary using winit 0.30 and `redsun-gfx-wgpu::window::WindowRenderer`. Needs Rust 1.87+.
- `redsun-cli`: headless automation boundary. It may depend on `redsun-core`, `redsun-assets` and `redsun-render`; `redsun-core` never depends on it.

Planned crates are created only when their boundary is implementable and testable: `redsun-project`, `redsun-ecs`, `redsun-ops`, `redsun-platform`, `redsun-gfx`, then product crates.

Invariants:

- Persistent references use stable IDs, never memory addresses or filenames. The first graph implementation has entities, resources and typed `Uses` relations.
- Observable collections use a specified deterministic order.
- An operation or batch either changes all targeted state or leaves it unchanged; a batch applies in staging and returns inverses in undo order.
- Every mutating operation has a tested inverse before it becomes public. Undo rebases semantic inverses to the current revision, restoring content while keeping revisions monotonic so stale writes cannot become valid again.
- Simulation starts with a fixed microsecond timestep, explicit system phase/name ordering and a tick-derived seed. It must remain independent of wall-clock time and implicit randomness.
- ECS entities use `StableId`; each typed component store is ordered by that ID. Despawn receives all applicable stores and removes components, preventing orphaned component data.
- `unsafe` is forbidden in the workspace until a measured need and an invariant-focused review justify it.
