# Project progress

Last updated: 2026-12-07

## Completed

- Repository initialized as a Rust workspace under dual MIT/Apache-2.0 licensing.
- Initial architecture, project format, package format, module boundaries, budgets, and cross-platform test plan recorded.
- Phase 1 seed implemented: stable IDs; deterministic entities, resources and semantic relations; reversible atomic operations/batches; strict v1 manifest parsing; fixed-step simulation; first ECS component storage; persisted transforms loaded into ECS runtime stores; in-memory target/revision-checked package transactions with undo/redo history; and a headless CLI.
- Derived project revision (SHA-256 of canonical scene content) and journaled multi-scene transactions: all-or-nothing planning, asset verification before any write, staged commit with backups, post-commit revision check, and explicit resume/rollback recovery (ADR 0008). CLI: `revision`, `plan-tx`, `apply-tx --yes`, `recover-tx --yes`. 17 new tests.
- Single-scene `apply` now verifies the files and digests of the planned scene's resources before any write (test: missing file and wrong hash are refused, nothing written). Core suite: 45 tests plus 1 CLI test.
- `redsun-render`: deterministic software renderer (top-down 2D, integer math) with a dependency-free PNG encoder, `redsun-cli render <project> <out.png> [ticks]`, and byte-exact reference images checked by tests and CI (ADR 0009). The images were also checked with an independent zlib/CRC decoder and by eye.
- `Renderer` trait (RHI), backend-neutral `DrawList`, image comparison, and `redsun-gfx-wgpu` (wgpu 30 offscreen backend) with CLI `gpu-info`, `render --gpu`, `render-compare` behind the `gpu` feature (ADR 0010). On the cloud development machine's software GL adapter (llvmpipe) GPU output was byte-identical to the software reference in 6 scenarios; Confirmed on real hardware by the project owner (2026-12-03, Fedora/Nobara): Intel HD Graphics 620 (KBL GT2) via Vulkan (Mesa 25.2.6) produced 0 differing pixels in all 6 comparison scenarios and in `render-compare`; the same machine also exposes llvmpipe (Vulkan) and the Intel GPU through GL. Hosted CI (GitHub Actions run 47419537716, 2026-12-04) also passed on `ubuntu-latest` (llvmpipe Vulkan, GPU tests required) and `windows-latest` (Microsoft Basic Render Driver, DX12): 0 differing pixels in all scenarios on both. Not yet run on AMD, NVIDIA, a real Windows GPU or any school computer.
- `redsun-viewer`: live window with the demo scene (ADR 0011). Logic is unit-tested (7 tests); the window itself has NOT been run: the cloud machine has no display GPU, and under Xvfb it fails cleanly with a clear error. Needs a real run on Fedora.
- 3D sandbox with retro looks (ADR 0012): `redsun-render::d3` (deterministic software rasterizer: near clipping, depth buffer, Gouraud lighting, perspective-correct or affine textures, vertex snapping, dithering, colour depth, fog, palettes, CRT scanlines/mask/curvature/vignette), presets Modern/PSX/N64/CRT/Game Boy, procedural low-poly meshes and textures, `render3d` CLI command, and the `redsun-studio` egui window. Checked here by 11 unit tests, by eye on rendered images, and by a window screenshot under Xvfb. Hosted CI builds and tests it on Linux and Windows; the window itself has only been seen under Xvfb, not on a real display.
- `redsun-assets` and Red (ADR 0013, 0014): the single GLB importer (quantization, WebP, KHR_texture_transform, SHA-256 verification, skeleton, skin weights, clips) and CPU skinning, adapted to the software renderer by `redsun-render::d3::model`. `tools/character-pipeline` reproducibly rigs a humanoid (22 bones) in Blender/`bpy`; `assets/characters/red/red_rigged.glb` has 7 clips (Idle, Walk, Run, Jump_Start, Jump_Loop, Falling, Landing). Verified by 9 tests (rest pose reproduces the bind mesh, no tearing in any clip, loop closure, textured render that changes for every clip) and by eye for Idle/Walk/Run. CLI: `inspect-model`, `render-model`. Full workspace: fmt, clippy `-D warnings`, tests pass on the cloud machine.

## In progress

- Phase 1: extend the data core from the seed model to resources, scenes, ECS, persistent project loading, and deterministic simulation.

## Known limitations

- Red: Jump_*, Falling and Landing were checked only by automated tests, not by eye. Run shows forearm distortion; arm raises above ~70 degrees distort the sleeve; no fingers; rest pose is arms-down. The rig script was run with `bpy` 5.3.0, not yet in Blender 5.2.4. Skinned models render only on the CPU path: the wgpu backend still draws only 2D rectangles. No animation blending/state machine. Meshy redistribution rights unconfirmed (see `assets/characters/red/README.md`).
- The CLI loads and validates manifests, all persisted scene snapshots (each preserving its own runtime), and the SHA-256 digest of every scene-referenced asset.
- The renderer is CPU-only 2D: no yaw, textures, meshes, 3D or lighting; the GPU backend only fills rectangles. No window, asset importer, package archive reader, network stack, editor, or WASM runtime exists yet.
- Package archive reading, permissions, signatures, and test execution remain unimplemented. Change sets and project transactions are JSON documents, not yet archives or complete packages.
- Multi-scene commits are not one atomic filesystem action: a crash mid-commit leaves mixed scenes until `recover-tx` runs. There is no lock between concurrent writers; staleness is detected by the revision check before and after the commit (ADR 0008).
- Computing a project revision reads every scene, so its cost grows with project size; it has not been measured.
- Hosted CI on `windows-latest` passed: the workspace builds, the transaction example applied to a copy (so `fs::rename` replacing an existing file worked there) and produced the same project revision hash as Linux, and the rendered PNG matched the reference byte for byte. Real Windows hardware, older Windows versions and antivirus interference are still unverified.
- Performance, memory, distribution-size, GPU, and school-computer values are provisional until measured on reference hardware.

## Next steps

0. wgpu 3D viewer (ADR pending): window, 3D camera, procedural checker floor, Red from the rigged GLB with lighting/textures, orbit controls and a selector for the 7 clips.

1. Run the GPU comparison on Windows (DX12) and other GPU vendors and record the results; then a window with a surface and persistent GPU resources showing the live scene.
2. Collect the school hardware inventory when access is available.
3. Operations that add or remove resources together with their asset files, so a transaction can carry assets.
4. Package archive layout (`manifest.json`, `ops.json`, `hashes.json`) reader that produces a `ProjectTransaction`.
