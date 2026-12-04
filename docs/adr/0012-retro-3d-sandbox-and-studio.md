# ADR 0012: retro 3D sandbox on the CPU, and the egui studio window

Status: accepted, 2026-12-04

## Decision

- **3D renders on the CPU first.** `redsun-render::d3` is a software rasterizer with a depth buffer, near-plane clipping, per-vertex (Gouraud) lighting, and a fixed internal resolution that is scaled up to the output. Only `+ - * /`, `sqrt` and `floor` are used; sine and cosine come from a polynomial, so output is meant to be bit-identical across platforms (checked by a determinism test here; cross-platform equality is not yet measured).
- **Console looks are plain settings.** `RetroStyle` holds internal resolution, vertex snapping, affine or perspective-correct textures, texture and upscale filtering, dithering, colour depth, fog, a four-colour palette and CRT scanlines, phosphor mask, curvature and vignette. `StylePreset` (Modern, PSX, N64, CRT, Game Boy) only fills these in; everything can be changed in the studio's settings panel.
- **Content is procedural.** The sandbox (ground, crates, pillars, trees, a walking blockout character) is built from generated meshes and textures, so the repository holds no binary assets and the scene is a pure function of time. The ground is subdivided so affine warping is visible.
- **Studio window.** `redsun-studio` uses `eframe`/`egui` (OpenGL) for panels and shows the CPU-rendered image as a texture. It is a separate crate outside the default workspace members. The look is a light "devkit" grey with a single sun-red accent, square corners, and pt-BR text.
- The AI-generated 3D asset service (Meshy) was not used: it needs the owner's account and a sign-in, and procedural placeholders were enough to prove the pipeline. It remains the intended source for real models later.

## Consequences

- Real-time speed is fine at 320x240 and 640x480 in release builds and needs `opt-level` for `redsun-render` in debug builds (set in the workspace manifest). It will not scale to modern-resolution scenes; a GPU path using the same `RetroStyle` is future work, and the CPU path stays as the reference.
- The studio is a viewer with a read-only inspector: objects are regenerated from time each frame, so edits would be lost. Real editing needs the scene to live in project data and change through operations (the existing transaction layer), which is the next step.
- The window needs OpenGL 3.3; school computers are unknown, so a software or reduced path may be required.
- No sound, collision, picking, or project loading in the studio yet.
