# ADR 0014: reproducible character pipeline and rigged assets

Status: accepted, 2026-12-07

## Decision

- Characters are prepared by `tools/character-pipeline/scripts/rig_character.py` (Blender/`bpy`) driven by a per-character JSON preset (`presets/red_rig.json`). The script is generic for humanoids: landmarks are in units of character height, bones follow the 22-bone Mixamo-style set (no prefix) so clips and future retargeting share names.
- **Originals are never modified.** The Meshy export is kept as `assets/characters/red/source/red_meshy_v1.glb`; the rigged GLB is a new asset, `assets/characters/red/red_rigged.glb`, plus the validator report. The script refuses to overwrite an existing output without `--force`.
- Skin weights come from distance to bone segments, not Blender's heat weights: the generated mesh is a disconnected "triangle soup" and weights are a pure function of position, so coincident vertices cannot tear.
- Animation clips are procedural, in place, 30 fps, baked into Actions and exported as glTF animations.
- Reproduction is checked by the script's own validator (structure, weight sums, joint names, clip names, triangle/texture counts versus the source) and by the engine tests of ADR 0013.

## Consequences

- Reproducible with Blender/`bpy` 5.3.0 (tested) without network access; the first interactive pass was done in Blender 5.2.4 LTS.
- Deformation quality is judged by eye in extreme poses: the validator proves structure only. Known defects: sleeve distortion when the arm is raised above about 70 degrees, a visible forearm distortion in Run, no finger bones, arms-down rest pose.
- The Meshy-generated model's redistribution/commercial rights depend on the account/plan that generated it: **to be confirmed by the owner** (see `assets/characters/red/README.md`).
