# ADR 0010: draw list, `Renderer` trait and the wgpu backend

Status: accepted, 2026-12-03

## Decision

Scene code produces a `DrawList` (clear colour plus opaque pixel-space rectangles in order). A `Renderer` trait turns a draw list into a `Framebuffer`. Two backends implement it:

- `SoftwareRenderer` in `redsun-render`: deterministic CPU reference (ADR 0009).
- `WgpuRenderer` in `redsun-gfx-wgpu`: draws the rectangles as triangles into an offscreen `Rgba8Unorm` texture (no sRGB conversion, no blending, no depth) and reads it back with row padding handled. Vertex positions are computed on the CPU in normalised device coordinates, so no uniforms or bind groups are needed. `WGPU_BACKEND` can force an API; `new_fallback` asks for a software adapter.

The GPU backend lives in its own crate and is excluded from the workspace default members, so `cargo test` stays fast and `redsun-core`, `redsun-render` and the default CLI build keep no graphics dependency and the Rust 1.85 baseline. The crate needs Rust 1.87 because wgpu 30 does.

Tests render the same draw lists with both backends and compare them pixel by pixel. The expectation is an exact match; the pass threshold is a maximum channel difference of 2 on at most 0.5 % of pixels, because real GPU drivers are allowed small rasterization differences. Measurements are always printed. On failure the software, GPU and diff images are written to the temp directory. Without an adapter the tests print `SKIPPED` and pass, unless `REDSUN_REQUIRE_GPU` is set. CI sets it on Linux, where software Vulkan/GL drivers are installed.

CLI additions behind the optional `gpu` feature: `gpu-info`, `render ... --gpu`, `render-compare`.

## Rationale

- The trait was deferred in ADR 0009 until a second backend existed; it now follows two real implementations instead of a guess.
- A neutral draw list keeps scene logic independent of any graphics API and makes backends testable against each other.
- Integer-aligned rectangles avoid antialiasing and precision questions, so the comparison is meaningful.
- Keeping wgpu out of the default build protects build time on small computers and the 32-bit/old-hardware goals.

## Consequences

- Measured on the cloud development machine's software GL adapter (llvmpipe) and on the owner's Intel HD Graphics 620 through Vulkan (Mesa 25.2.6), output was byte-identical to the software backend in six scenarios up to 1024x1024. AMD, NVIDIA, DX12 and WARP are untested; those need real runs, and the tolerance exists for them.
- The draw list has only filled rectangles: no textures, meshes, depth, transforms, blending, text or 3D. Those need their own decisions (new draw commands, shaders, resource upload) when they are added.
- The GPU path creates its pipeline per renderer but its texture and buffers per frame. That is fine for tests and image export and wrong for a game loop; real-time rendering needs persistent resources and a window surface.
- No window or presentation exists yet; SDL3 and a surface are the next step.
- wgpu 30 is a recent API with fast release cadence; the version is pinned in `Cargo.lock` and bumping it is a deliberate change.
