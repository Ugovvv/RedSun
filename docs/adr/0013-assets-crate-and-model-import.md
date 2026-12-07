# ADR 0013: `redsun-assets` and glTF/GLB model import

Status: accepted, 2026-12-07

## Decision

- A new crate, `redsun-assets`, owns model data and the GLB/glTF importer. It is the single importer: there is no second path. It is one of the planned crates in `docs/architecture/modules.md`.
- **Neutral data.** `Model` (meshes, materials, decoded RGBA textures, an optional `Skeleton`, animation `Clip`s and an `ImportReport`) knows nothing about renderers. Skeleton evaluation, clip sampling and CPU linear-blend skinning live in the same crate and need no dependencies.
- **Feature `import`** (default) pulls in `gltf` (parsing only, validation disabled), `image` (PNG/JPEG/WebP decoding) and `sha2` (already used by `redsun-core`). Without it the crate is dependency-free. `redsun-render` depends on it with `default-features = false`, so the importer and its decoders never enter the renderer.
- **Direction of dependencies.** `redsun-assets` depends on nothing in the workspace; `redsun-render` (adapter `d3::model`) and `redsun-cli` depend on it. Nothing in `redsun-core` changed.
- **Identity is the content digest.** `import_glb(bytes, expected_sha256)` computes `sha256:<hex>` (ADR 0006 form) and refuses bytes that do not match the expected digest *before* parsing. The importer does not invent another ID scheme or sidecar: IDs and the resource graph stay in `redsun-core` (ADR 0002, project format v1).
- **Why `gltf` validation is off.** The crate rejects files that list `KHR_mesh_quantization` or `EXT_texture_webp` as required, which are exactly what gltfpack/Meshy and Blender produce. Accessor decoding is our own (integer and normalized attributes, strides, bounds checks); unsupported required extensions become report warnings. Limits: 4M vertices, 64 textures, 8192 px per side; sparse accessors, cubic-spline channels, morph targets and external buffers are reported, not imported.
- **Coordinate systems.** glTF is right-handed; the rasterizer is left-handed (X right, Y up, Z forward). `redsun-render::d3::model` mirrors X, re-winds triangles toward their normals and bakes `KHR_texture_transform` into the UVs. Skinned meshes ignore their node transform (glTF rule); unskinned meshes get theirs baked in.
- **Determinism.** Skeleton evaluation uses only `+ - * /` and `sqrt`; rotations are interpolated with normalized lerp (clips are sampled densely, so the error is negligible).
- New CLI commands: `inspect-model <glb>` and `render-model <glb> <png> [rest|clip] [seconds] [yaw]`.

## Dependency record

| Crate | Purpose | License | Notes |
| --- | --- | --- | --- |
| `gltf` 1.x | glTF JSON/structure parsing | MIT OR Apache-2.0 | `default-features = false`; validation unused |
| `image` 0.25 | decode PNG/JPEG/WebP | MIT OR Apache-2.0 | only those three codecs enabled |

Linux and Windows build with no system libraries. Check `Cargo.lock` after updates.

## Consequences

- Real Red assets are tested (`crates/redsun-assets/tests/red.rs`, `crates/redsun-render/tests/red_model.rs`): import, digest, truncated files, skeleton/weights/clips, "rest pose reproduces the bind mesh" (catches matrix-order and inverse-bind errors), no tearing of coincident vertices in any clip, loop closure, and a software render with texture.
- Texture decoding of 2048 px WebP is slow in debug builds (the asset tests take about 30 s).
- Not done: GPU path for skinned meshes (the wgpu backend still draws 2D rectangles), animation blending/state machine, root motion, morph targets, KTX/compressed textures, importing from `.gltf` with external files, reimport with ID preservation (needs the resource-with-assets operations listed in `docs/progress.md`).
