# Character pipeline

Reproducible preparation of **humanoid characters** for RedSun games: take an un-rigged GLB/glTF, build a
skeleton, skin weights and animation clips in Blender, export a **new** rigged GLB, and validate it.
Not specific to Red: Red is just `presets/red_rig.json`.

```
tools/character-pipeline/
  scripts/rig_character.py   # the pipeline (stages 1-7, documented at the top of the file)
  presets/red_rig.json       # one preset per character
```

## Reproduce (Red)

```bash
# Blender headless:
blender -b --python scripts/rig_character.py -- \
    --preset presets/red_rig.json --input <red_unrigged>.glb --out-dir <out> [--save-blend]
# or without Blender installed, with the PyPI wheel:  pip install bpy==5.3.0 numpy
python scripts/rig_character.py --preset presets/red_rig.json --input <red_unrigged>.glb --out-dir <out>
# validate any rigged GLB (needs only numpy):
python scripts/rig_character.py --preset presets/red_rig.json --validate <out>/red_rigged.glb --source <red_unrigged>.glb
```

Output: `<out>/red_rigged.glb` (+ `.report.json`, optional `.blend` copy). Exit code is non-zero if any validation check fails.

## Guarantees
- **Originals are never modified.** The input is only read. The result is a new asset; an existing output is refused unless `--force`.
  `red.blend` and the original GLB are not touched by this script.
- No simplification: validation compares triangle and texture counts with the source.
- Weights are a pure function of vertex position, so coincident vertices of a disconnected ("triangle soup") mesh never tear.

## Versions / dependencies
- Blender or `bpy` **5.3.0** (PyPI wheel, Python 3.13) for the automated run; the equivalent interactive procedure was first done in
  Blender **5.2.4 LTS**. Other versions: untested. Blender >= 4.4 is assumed (slotted Actions).
- `numpy` (bundled with Blender). The validator needs only Python + numpy.
- No network access needed.

## Making another character
1. Copy `presets/red_rig.json`, set `name`, `expected_triangles`.
2. Landmarks are in units of character height `H` (x from the body's bbox centre, forward = -y, z from the feet). Adjust bone heads/tails,
   `radius` (influence size), `zmin/zmax` (never reach regions), `x_fade` (keep inner torso off the sleeves).
3. Keep the bone **names** of the `humanoid-22` set (Mixamo-style, no prefix) if you want the clips and later retargeting to work:
   Hips, Spine, Spine1, Spine2, Neck, Head, Left/Right: Shoulder, Arm, ForeArm, Hand, UpLeg, Leg, Foot, ToeBase.
4. Run, then **look at the result in a viewer in extreme poses** - the validator proves structure, not deformation quality.

## Known limits
- No finger, eye or jaw bones; no IK; rest pose is arms-down (not T-pose) - retargeting from T-pose rigs needs offset correction.
- Clips are procedural, in place (no root motion). Only the Red clips Idle/Walk/Run/Jump_Start/Jump_Loop/Falling/Landing exist.
- Raising an arm beyond ~70 degrees distorts the shirt sleeve of Red.
- The exporter re-encodes textures (WebP); the originals are untouched.
