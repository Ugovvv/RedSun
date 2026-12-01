# ADR 0003: rendering and platform boundaries

Status: accepted, 2026-12-01

## Decision

RedSun owns a small rendering hardware interface (RHI). The initial implementation target is a backend built on wgpu, behind RedSun-owned types. Platform services are isolated behind RedSun interfaces. Vulkan, DX12, and compatible downlevel paths remain implementation details of the backend; a native backend can be added later without changing game-facing interfaces.

Hardware support is expressed as measured capability tiers, not as a dedicated-versus-integrated GPU rule. Exact tier thresholds await Phase 3 measurements. Software rendering is a diagnostic/fallback research item, not a shipping promise.

## Consequences

There is no graphics dependency in the Phase 1 core. Visual compatibility claims require image tests and real hardware runs on the relevant platform.
