# ADR 0009: deterministic software renderer before the GPU backend

Status: accepted, 2026-12-03

## Decision

The first rendering backend is `redsun-render`, a CPU rasterizer written in safe Rust with integer math only and a small PNG encoder that writes stored (uncompressed) deflate blocks. It draws a top-down view of a scene: world X right, world Y up, one-metre squares for entities with a transform, ordered by Z then ID, plus a one-metre grid. Colours come from the entity ID. Yaw, textures, meshes, 3D and lighting are not drawn yet.

The `redsun-cli render <project> <out.png> [ticks]` command simulates the first scene and writes a 256x256 image. Reference images live in `examples/render-demo/` and are compared byte for byte by a test and by CI (`cmp`).

The wgpu backend from ADR 0003 is still the planned hardware backend. It will implement the same RedSun-owned interface and will be checked against the software output with an image-difference tolerance, since GPU output is not bit-exact.

## Rationale

- Headless images are the AI feedback loop in the requirements; they must work with no GPU, window, driver or display, including on CI and on school computers of unknown hardware.
- A deterministic reference gives GPU backends something to be tested against, and catches regressions with exact comparisons.
- It adds no dependencies and no `unsafe`, so it builds on every target including 32-bit.
- The work done now (camera, draw order, image output, golden tests) is reused by the GPU backend.

## Consequences

- Stored deflate makes files about as large as the raw pixels (256 KB at 256x256). Compression is deferred; reproducible bytes matter more now.
- Software rendering will be too slow for real 3D games. It is a reference and fallback, not a shipping renderer; ADR 0003's position on software rendering as a research item stands.
- The RHI trait is not extracted yet. It will be written when the second backend (wgpu) exists, so the interface is shaped by two real implementations rather than guessed.
- Rendered output depends on the entity colour palette and square size; changing either requires regenerating the reference images (`REDSUN_UPDATE_GOLDEN=1 cargo test -p redsun-cli`) and a deliberate review of the diff.
