# Current status

The detailed, dated record is `docs/progress.md`; decisions are in `docs/adr/`.

Last stage completed (2026-12-07): `redsun-assets` + rigged Red + software-render check.
- Verified: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (cloud machine, Linux).
- Not verified: Windows (CI will tell), real display/GPU window, Blender 5.2.4 run of the rig script, visual check of Jump/Falling/Landing clips.
- Next stage: wgpu 3D viewer (window, camera, checker floor, Red with lighting, clip selector).
