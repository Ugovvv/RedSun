# ADR 0011: live viewer window with winit

Status: accepted, 2026-12-04

## Decision

The first window uses `winit` 0.30 with a wgpu surface (`WindowRenderer`), in a separate `redsun-viewer` crate excluded from the default workspace members. The viewer's logic (`ViewerState`: fixed 60 Hz ticks with a cap of 5 per frame, camera, pause, reload) has no window dependency and is unit-tested. The surface uses a non-sRGB format so colours match the offscreen and software output. Vertex data lives in a buffer kept between frames and grown by powers of two.

This replaces the SDL3 choice of the first proposal for windowing only. Reasons: `winit` is pure Rust, needs no system development packages or CMake, and integrates directly with wgpu. SDL3 stays a candidate for gamepads and audio. The window sits behind `WindowRenderer` and `ViewerState`, so replacing it is cheap.

## Consequences

- The window has not been run by the author's tooling (no display GPU in the cloud). Real runs are required before claiming it works.
- The wgpu instance is created without a display handle, so the GL path on Wayland is unavailable; Vulkan and DX12 do not need it.
- Input is hard-coded keys; an input mapping layer is future work.
- Still only filled rectangles: no textures, text, yaw or 3D.
