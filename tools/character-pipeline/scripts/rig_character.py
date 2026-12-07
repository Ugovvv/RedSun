#!/usr/bin/env python3
"""RedSun character pipeline: rig a humanoid GLB/glTF and export it as a NEW rigged GLB asset.

Stages (each is a function below; read them in this order):
  1. prepare_mesh      import the source, bake transforms, ground the feet, centre the body
  2. build_armature    create the skeleton from the preset (landmarks scaled by character height)
  3. compute_weights   skin weights by proximity to bone segments (see why below)
  4. apply_weights     normalise, cap influences, create vertex groups, bind the Armature modifier
  5. make_actions      bake the animation clips listed in the preset
  6. export_glb        write <name>_rigged.glb (+ optional .blend copy)
  7. validate_glb      re-open the exported file and check it (pure Python, no Blender needed)

Why proximity weights and not Blender's automatic (heat) weights: AI-generated low-poly models
(e.g. Meshy) are often a "triangle soup" - thousands of disconnected pieces with open edges. Heat
diffusion needs a connected, manifold mesh and fails or produces garbage. Here the weight is a pure
function of the vertex POSITION, so vertices that coincide in space always get identical weights and
the mesh cannot tear when posed.

Originals are never modified: the source is only read, the result is written to a new file, and the
script refuses to overwrite an existing output unless --force is given.

Usage
  blender -b --python rig_character.py -- --preset ../presets/red_rig.json --input red.glb --out-dir out/
  python rig_character.py --preset ... --input ... --out-dir ...         (with the `bpy` wheel installed)
  python rig_character.py --validate out/red_rigged.glb --preset ../presets/red_rig.json [--source red.glb]

Tested with Blender / bpy 5.3.0 (see README for the exact versions).
Axis conventions of the generated clips (bones are created with roll 0): for downward bones (arms,
legs) rotation X < 0 swings forward and Y < 0 on the Left arm raises it sideways; for upward bones
(spine, neck, head) X > 0 leans forward, Y is yaw about world Z, Z is lateral lean. Character faces -Y,
its left is +X.
"""
from __future__ import annotations

import argparse
import json
import math
import struct
import sys
from math import pi, radians as deg, sin, cos
from pathlib import Path

SCRIPT_VERSION = "1.0.0"


# --------------------------------------------------------------------------- preset
def load_preset(path: Path) -> dict:
    p = json.loads(Path(path).read_text(encoding="utf-8"))
    if p.get("schema") != 1:
        raise SystemExit(f"unsupported preset schema {p.get('schema')!r} (expected 1)")
    names = set()
    for b in expand_bones(p):
        if b["name"] in names:
            raise SystemExit(f"duplicate bone name {b['name']}")
        names.add(b["name"])
    for b in expand_bones(p):
        if b["parent"] and b["parent"] not in names:
            raise SystemExit(f"bone {b['name']} has unknown parent {b['parent']}")
    return p


def expand_bones(preset: dict) -> list[dict]:
    """Mirror `sides: true` entries into Left*/Right* bones (Left = +X)."""
    out = []
    for b in preset["skeleton"]["bones"]:
        if not b.get("sides"):
            out.append(dict(b, base=b["name"], side=None))
            continue
        for side, sx in (("Left", 1.0), ("Right", -1.0)):
            m = dict(b, base=b["name"], side=side, name=side + b["name"])
            m["head"] = [b["head"][0] * sx, b["head"][1], b["head"][2]]
            m["tail"] = [b["tail"][0] * sx, b["tail"][1], b["tail"][2]]
            if b["parent"] and any(o.get("sides") and o["name"] == b["parent"] for o in preset["skeleton"]["bones"]):
                m["parent"] = side + b["parent"]
            out.append(m)
    return out


# --------------------------------------------------------------------------- 1. mesh
def prepare_mesh(bpy, source: Path, name: str):
    """Import source into a fresh scene; return (mesh_objects, height, (cx, cy))."""
    import numpy as np
    if bpy.app.background:
        bpy.ops.wm.read_factory_settings(use_empty=True)   # headless: private session, nothing to lose
        scene = bpy.context.scene
    else:
        scene = bpy.data.scenes.new(f"CharacterRig_{name}")  # interactive: never touch the user's scenes
        bpy.context.window.scene = scene
    scene.render.fps = 30
    ext = source.suffix.lower()
    if ext not in (".glb", ".gltf"):
        raise SystemExit(f"unsupported input format {ext} (use .glb/.gltf)")
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=str(source))
    new = [o for o in bpy.data.objects if o not in before]
    meshes = [o for o in new if o.type == "MESH"]
    if not meshes:
        raise SystemExit("source has no mesh")
    if any(o.type == "ARMATURE" for o in new):
        raise SystemExit("source already contains an armature; this pipeline rigs un-rigged models")
    for o in scene.collection.all_objects:
        o.select_set(False)
    for o in meshes:                      # bake node hierarchy + quantization scale into the vertices
        mw = o.matrix_world.copy()
        o.parent = None
        o.matrix_world = mw
        o.select_set(True)
    bpy.context.view_layer.objects.active = meshes[0]
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    for o in new:                         # leftover empties from the glTF node tree
        if o.type == "EMPTY":
            bpy.data.objects.remove(o)
    pts = np.concatenate([_coords(o) for o in meshes])
    lo, hi = pts.min(0), pts.max(0)
    height = float(hi[2] - lo[2])
    cx, cy = float((lo[0] + hi[0]) / 2), float((lo[1] + hi[1]) / 2)
    for o in meshes:                      # feet on z=0, body centred on x/y
        c = _coords(o)
        c[:, 0] -= cx
        c[:, 1] -= cy
        c[:, 2] -= lo[2]
        o.data.vertices.foreach_set("co", c.ravel())
        o.data.update()
    return meshes, height


def _coords(o):
    import numpy as np
    a = np.empty(len(o.data.vertices) * 3, dtype=np.float32)
    o.data.vertices.foreach_get("co", a)
    return a.reshape(-1, 3)


# --------------------------------------------------------------------------- 2. armature
def build_armature(bpy, preset: dict, height: float):
    from mathutils import Vector
    bones = expand_bones(preset)
    arm = bpy.data.armatures.new(f"{preset['name']}_Armature")
    ob = bpy.data.objects.new(f"{preset['name']}_Armature", arm)
    bpy.context.scene.collection.objects.link(ob)
    for o in bpy.context.scene.collection.all_objects:
        o.select_set(False)
    bpy.context.view_layer.objects.active = ob
    ob.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    eb = {}
    for b in bones:
        e = arm.edit_bones.new(b["name"])
        e.head = Vector(b["head"]) * height
        e.tail = Vector(b["tail"]) * height
        e.use_deform = True
        eb[b["name"]] = e
    for b in bones:
        if b["parent"]:
            eb[b["name"]].parent = eb[b["parent"]]
            eb[b["name"]].use_connect = (eb[b["parent"]].tail - eb[b["name"]].head).length < 1e-6
    bpy.ops.object.mode_set(mode="OBJECT")
    arm.display_type = "OCTAHEDRAL"
    ob.show_in_front = True
    return ob, bones


# --------------------------------------------------------------------------- 3. weights
def compute_weights(coords, bones: list[dict], preset: dict, height: float):
    """Return (names, W) where W is (N, B) float32, already capped/thresholded/normalised."""
    import numpy as np
    cfg = preset["weights"]
    n = len(coords)
    p = coords / height                       # normalised: z in 0..1
    names = [b["name"] for b in bones]
    idx = {nm: i for i, nm in enumerate(names)}
    W = np.zeros((n, len(bones)), dtype=np.float64)
    tol = cfg["side_tolerance"]
    for i, b in enumerate(bones):
        a, t = np.array(b["head"]), np.array(b["tail"])
        ab = t - a
        s = np.clip(((p - a) @ ab) / max(float(ab @ ab), 1e-12), 0.0, 1.0)
        d = np.linalg.norm(p - (a + s[:, None] * ab), axis=1) / b["radius"]
        w = np.exp(-cfg["falloff"] * d * d)
        if b["side"] == "Left":
            w[p[:, 0] < -tol] = 0
        elif b["side"] == "Right":
            w[p[:, 0] > tol] = 0
        if "zmin" in b:
            w[p[:, 2] < b["zmin"]] = 0
        if "zmax" in b:
            w[p[:, 2] > b["zmax"]] = 0
        if "x_fade" in b:                     # keep the inner torso flank on the spine, not the sleeve
            x0, x1 = b["x_fade"]
            t01 = np.clip((np.abs(p[:, 0]) - x0) / (x1 - x0), 0, 1)
            fade = t01 * t01 * (3 - 2 * t01)
            sel = p[:, 2] > b.get("x_fade_zmin", -1.0)
            w[sel] *= fade[sel]
        W[:, i] = w
    # head zone: rigid head (hair included) with a smooth neck blend
    hb, nb = idx[cfg["head_bone"]], idx[cfg["neck_bone"]]
    full, start = cfg["head_full_above"], cfg["head_blend_from"]
    zz = p[:, 2]
    m_full = zz > full
    m_blend = (zz > start) & ~m_full
    t = np.clip((zz - start) / (full - start), 0, 1)
    t = t * t * (3 - 2 * t)
    W[m_full] = 0
    W[m_full, hb] = 1
    W[m_blend] = 0
    W[m_blend, hb] = t[m_blend]
    W[m_blend, nb] = 1 - t[m_blend]
    # threshold, keep the strongest k, normalise
    W[W < cfg["min_weight"]] = 0
    k = cfg["max_influences"]
    if W.shape[1] > k:
        thr = np.partition(W, -k, axis=1)[:, -k][:, None]
        W[W < thr] = 0
    dead = W.sum(1) < 1e-9
    W[dead, idx[cfg["fallback_bone"]]] = 1
    W /= W.sum(1, keepdims=True)
    return names, W.astype(np.float32)


# --------------------------------------------------------------------------- 4. apply
def apply_weights(ob, arm_ob, names, W, min_weight):
    import numpy as np
    for vg in list(ob.vertex_groups):
        ob.vertex_groups.remove(vg)
    for j, nm in enumerate(names):
        vg = ob.vertex_groups.new(name=nm)
        rows = np.nonzero(W[:, j] > 0)[0]
        for r in rows:                         # one call per vertex: weights differ per vertex
            vg.add([int(r)], float(W[r, j]), "REPLACE")
    ob.parent = arm_ob
    ob.matrix_parent_inverse = arm_ob.matrix_world.inverted()
    mod = ob.modifiers.new("Armature", "ARMATURE")
    mod.object = arm_ob


# --------------------------------------------------------------------------- 5. animation
def _mir(side, v):
    return v if side == "Left" else -v


def _smooth(t):
    t = max(0.0, min(1.0, t))
    return t * t * (3 - 2 * t)


def _lerp(a, b, t):
    return a + (b - a) * t


def gen_walk(phi, run=False, scale=1.0, head_pitch=None):
    A, K, Aa, El, lean, bob, hip_y, sp_y = (
        (deg(46), deg(85), deg(50), deg(80), deg(12), 0.03, deg(5), deg(10)) if run
        else (deg(28), deg(42), deg(26), deg(14), deg(3), 0.012, deg(5), deg(8)))
    A, Aa = A * scale, Aa * scale
    o = {}
    k0 = deg(8) if run else deg(4)
    for side, ph in (("Left", phi), ("Right", phi + pi)):
        up = -A * sin(ph)
        kn = k0 + (K - k0) * max(0.0, cos(ph))
        o[side + "UpLeg"] = (up, 0, 0)
        o[side + "Leg"] = (kn, 0, 0)
        o[side + "Foot"] = (-(up + kn) * 0.85, 0, 0)          # keep the sole roughly level
        o[side + "Arm"] = (Aa * sin(ph), _mir(side, deg(4)), 0)  # arm opposes the same-side leg
        fa = max(0.0, sin(ph + pi))
        o[side + "ForeArm"] = (-(El * (0.4 + 0.6 * fa)) if run else -(deg(10) + El * fa), 0, 0)
    o["Hips"] = (0, -hip_y * sin(phi), 0)
    o["Spine"] = (lean * 0.5, 0, 0)
    o["Spine1"] = (lean * 0.5, sp_y * 0.4 * sin(phi), 0)
    o["Spine2"] = (lean * 0.5, sp_y * sin(phi), 0)
    o["Head"] = (deg(-4) if run else deg(4), -sp_y * 0.8 * sin(phi), 0)
    o["_hips_loc"] = (0, (-bob * cos(2 * phi) - 0.03) if run else bob * cos(2 * phi), 0)
    return o


def gen_idle(phi, droop_deg=6.0):
    o = {"Spine": (deg(4), 0, 0),
         "Spine1": (deg(2) + deg(1.2) * sin(phi), 0, 0),
         "Spine2": (deg(2) + deg(1.5) * sin(phi + 0.5), 0, deg(1.5) * sin(phi)),
         "Neck": (deg(droop_deg) - deg(1) * sin(phi), 0, 0),     # sleepy: head slightly drooped
         "Head": (deg(droop_deg), deg(6) * sin(phi), deg(3) * sin(phi)),
         "Hips": (0, 0, deg(1) * sin(phi))}
    for side in ("Left", "Right"):
        o[side + "Arm"] = (deg(2) * sin(phi + 1), _mir(side, deg(3)), 0)
        o[side + "ForeArm"] = (-deg(8), 0, 0)
    o["_hips_loc"] = (0, 0.004 * sin(2 * phi) - 0.003, 0)
    return o


def gen_jump_start(t):
    c, e = _smooth(t / 0.65), _smooth((t - 0.65) / 0.35)
    k, th = _lerp(0, deg(65), c) * (1 - e), _lerp(0, -deg(50), c) * (1 - e)
    o = {}
    for side in ("Left", "Right"):
        o[side + "UpLeg"], o[side + "Leg"] = (th, 0, 0), (k, 0, 0)
        o[side + "Foot"] = (-(th + k) * 0.8, 0, 0)
        o[side + "Arm"] = (_lerp(_lerp(0, deg(35), c), -deg(75), e), _mir(side, _lerp(deg(4), deg(25), e)), 0)
        o[side + "ForeArm"] = (-deg(15), 0, 0)
    o["Spine1"] = (_lerp(0, deg(18), c) * (1 - e), 0, 0)
    o["Spine2"] = (_lerp(0, deg(10), c) * (1 - e), 0, 0)
    o["Head"] = (_lerp(deg(6), deg(-8), e), 0, 0)
    o["_hips_loc"] = (0, -0.10 * c * (1 - e), 0)
    return o


def gen_jump_loop(phi):
    o = {}
    for side, off in (("Left", 0.0), ("Right", 0.6)):
        th, k = -deg(30) + deg(4) * sin(phi + off), deg(55) + deg(6) * sin(phi + off)
        o[side + "UpLeg"], o[side + "Leg"] = (th, _mir(side, deg(4)), 0), (k, 0, 0)
        o[side + "Foot"] = (-(th + k) * 0.7 + deg(15), 0, 0)
        o[side + "Arm"] = (-deg(35) + deg(5) * sin(phi), _mir(side, deg(45) + deg(5) * sin(phi)), 0)
        o[side + "ForeArm"] = (-deg(25), 0, 0)
    o["Spine1"], o["Head"] = (deg(4), 0, 0), (deg(-6), 0, 0)
    o["_hips_loc"] = (0, 0.005 * sin(phi), 0)
    return o


def gen_falling(phi):
    o = {}
    for side, off in (("Left", 0.0), ("Right", 1.3)):
        th, k = -deg(12) + deg(5) * sin(phi + off), deg(25) + deg(8) * sin(phi + off + 1)
        o[side + "UpLeg"], o[side + "Leg"] = (th, _mir(side, deg(6)), 0), (k, 0, 0)
        o[side + "Foot"] = (-(th + k) * 0.6 + deg(20), 0, 0)
        fl = sin(2 * phi + off)
        o[side + "Arm"] = (-deg(15) + deg(10) * fl, _mir(side, deg(65) + deg(10) * fl), 0)
        o[side + "ForeArm"] = (-deg(20) - deg(10) * fl, 0, 0)
    o["Spine1"], o["Head"] = (deg(-3), 0, 0), (deg(-10), deg(5) * sin(phi), 0)
    o["_hips_loc"] = (0, 0.006 * sin(2 * phi), 0)
    return o


def gen_landing(t):
    c = _smooth(t / 0.35) * (1 - _smooth((t - 0.45) / 0.55))
    a = _smooth(t / 0.2)
    b = _smooth(t / 0.3)
    o = {}
    for side in ("Left", "Right"):
        th = _lerp(-deg(25), 0, a) - deg(55) * c
        k = _lerp(deg(40), 0, a) + deg(75) * c
        o[side + "UpLeg"], o[side + "Leg"] = (th, 0, 0), (k, 0, 0)
        o[side + "Foot"] = (-(th + k) * 0.85, 0, 0)
        o[side + "Arm"] = (_lerp(-deg(35), deg(10), b), _mir(side, _lerp(deg(45), deg(8), b)), 0)
        o[side + "ForeArm"] = (-deg(14), 0, 0)
    o["Spine1"], o["Spine2"] = (deg(20) * c, 0, 0), (deg(10) * c, 0, 0)
    o["Head"] = (deg(6) + deg(8) * c, 0, 0)
    o["_hips_loc"] = (0, -0.11 * c, 0)
    return o


def make_actions(bpy, arm_ob, preset: dict, height: float):
    """Bake every clip in preset['clips'] to a fake-user Action (so the exporter keeps all of them)."""
    motion = preset.get("motion", {})
    gens = {
        "idle": (lambda ph: gen_idle(ph, motion.get("idle_head_droop_deg", 6.0)), True),
        "walk": (lambda ph: gen_walk(ph, False, motion.get("walk_stride_scale", 1.0)), True),
        "run": (lambda ph: gen_walk(ph, True, motion.get("run_stride_scale", 1.0)), True),
        "jump_start": (gen_jump_start, False), "jump_loop": (gen_jump_loop, True),
        "falling": (gen_falling, True), "landing": (gen_landing, False),
    }
    bpy.context.view_layer.objects.active = arm_ob
    bpy.ops.object.mode_set(mode="POSE")
    pb = arm_ob.pose.bones
    for b in pb:
        b.rotation_mode = "XYZ"
    arm_ob.animation_data_create()
    made = []
    for clip in preset["clips"]:
        fn, loop_default = gens[clip["generator"]]
        loop, n = clip["loop"], clip["frames"]
        act = bpy.data.actions.new(clip["name"])
        act.use_fake_user = True
        arm_ob.animation_data.action = act
        for f in range(n + 1 if loop else n):
            for b in pb:
                b.rotation_euler = (0, 0, 0)
                b.location = (0, 0, 0)
            t = f / n
            pose = fn(t * 2 * pi if loop else t)
            hl = pose.pop("_hips_loc", (0, 0, 0))
            pb["Hips"].location = (hl[0] * height, hl[1] * height, hl[2] * height)   # metres scale with height
            for bn, e in pose.items():
                pb[bn].rotation_euler = e
            for b in pb:
                b.keyframe_insert("rotation_euler", frame=f + 1)
            pb["Hips"].keyframe_insert("location", frame=f + 1)
        act.use_frame_range = True
        act.frame_start, act.frame_end = 1, (n + 1 if loop else n)
        act.use_cyclic = loop
        made.append(clip["name"])
    for b in pb:
        b.rotation_euler = (0, 0, 0)
        b.location = (0, 0, 0)
    bpy.ops.object.mode_set(mode="OBJECT")
    arm_ob.animation_data.action = bpy.data.actions[preset["clips"][0]["name"]]
    return made


# --------------------------------------------------------------------------- 6. export
def export_glb(bpy, arm_ob, meshes, out_glb: Path, preset: dict, save_blend: bool):
    for o in bpy.context.scene.collection.all_objects:
        o.select_set(False)
    arm_ob.select_set(True)
    for m in meshes:
        m.select_set(True)
    bpy.context.view_layer.objects.active = arm_ob
    if save_blend:
        bpy.ops.wm.save_as_mainfile(filepath=str(out_glb.with_suffix(".blend")), copy=True)
    bpy.ops.export_scene.gltf(
        filepath=str(out_glb), export_format="GLB", use_selection=True, use_active_scene=True,
        export_animations=True, export_animation_mode="ACTIONS", export_skins=True, export_apply=False,
        export_yup=True, export_image_format=preset.get("export", {}).get("image_format", "AUTO"),
        export_force_sampling=True, export_optimize_animation_size=False)


# --------------------------------------------------------------------------- 7. validation (no Blender)
_CT = {5120: "b", 5121: "B", 5122: "h", 5123: "H", 5125: "I", 5126: "f"}
_NC = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}


def _read_glb(path: Path):
    data = Path(path).read_bytes()
    magic, ver, total = struct.unpack("<4sII", data[:12])
    if magic != b"glTF" or ver != 2 or total != len(data):
        raise ValueError("not a valid GLB 2.0 container")
    clen, ctype = struct.unpack("<I4s", data[12:20])
    if ctype != b"JSON":
        raise ValueError("first chunk is not JSON")
    j = json.loads(data[20:20 + clen])
    off = 20 + clen
    blen, btype = struct.unpack("<I4s", data[off:off + 8])
    return j, data[off + 8:off + 8 + blen]


def _accessor(j, binary, i):
    import numpy as np
    a = j["accessors"][i]
    v = j["bufferViews"][a["bufferView"]]
    nc = _NC[a["type"]]
    fmt = np.dtype(_CT[a["componentType"]]).newbyteorder("<")
    stride = v.get("byteStride") or fmt.itemsize * nc
    base = v.get("byteOffset", 0) + a.get("byteOffset", 0)
    if stride == fmt.itemsize * nc:
        arr = np.frombuffer(binary, fmt, count=a["count"] * nc, offset=base).reshape(a["count"], nc)
    else:
        arr = np.stack([np.frombuffer(binary, fmt, count=nc, offset=base + k * stride) for k in range(a["count"])])
    if a.get("normalized"):
        arr = arr.astype(np.float64) / np.iinfo(fmt).max
    return arr


def validate_glb(path: Path, preset: dict | None = None, source: Path | None = None) -> dict:
    """Check an exported rigged GLB. Returns {'ok': bool, 'checks': [...], 'stats': {...}}."""
    import numpy as np
    checks, stats = [], {}

    def check(name, ok, detail=""):
        checks.append({"name": name, "ok": bool(ok), "detail": detail})

    j, binary = _read_glb(path)
    check("single skin", len(j.get("skins", [])) == 1, f"{len(j.get('skins', []))} skins")
    if len(j.get("skins", [])) != 1:          # nothing else can be checked meaningfully
        return {"ok": False, "checks": checks, "stats": stats}
    skin = j["skins"][0]
    joints = skin["joints"]
    jn = [j["nodes"][i].get("name") for i in joints]
    stats["joints"] = len(joints)
    if preset:
        want = [b["name"] for b in expand_bones(preset)]
        check("joint set matches preset", sorted(jn) == sorted(want),
              f"missing={sorted(set(want) - set(jn))} extra={sorted(set(jn) - set(want))}")
        clips = [c["name"] for c in preset["clips"]]
        got = [a.get("name") for a in j.get("animations", [])]
        check("animation clips match preset", sorted(got) == sorted(clips), f"got={sorted(got)}")
    check("inverse bind matrices", "inverseBindMatrices" in skin and
          _accessor(j, binary, skin["inverseBindMatrices"]).shape == (len(joints), 16))
    tris = 0
    for m in j["meshes"]:
        for p in m["primitives"]:
            at = p["attributes"]
            has = all(k in at for k in ("POSITION", "NORMAL", "TEXCOORD_0", "JOINTS_0", "WEIGHTS_0"))
            check("primitive has skin attributes", has, str(sorted(at)))
            if not has:
                continue
            J, Wt = _accessor(j, binary, at["JOINTS_0"]), _accessor(j, binary, at["WEIGHTS_0"]).astype(np.float64)
            s = Wt.sum(1)
            stats["vertices"] = int(len(J))
            stats["weight_sum_min_max"] = [float(s.min()), float(s.max())]
            check("weights sum to 1", abs(s - 1).max() < 2e-3, f"min={s.min():.5f} max={s.max():.5f}")
            check("joint indices in range", int(J.max()) < len(joints), f"max={int(J.max())}")
            active = (Wt > 0)
            check("no vertex without influence", bool((s > 0.5).all()), f"{int((s <= 0.5).sum())} bad")
            stats["max_influences"] = int(active.sum(1).max())
            tris += _accessor(j, binary, p["indices"]).size // 3 if "indices" in p else len(J) // 3
    stats["triangles"] = tris
    for a in j.get("animations", []):
        for ch in a["channels"]:
            node = ch["target"]["node"]
            check(f"{a['name']}: channel targets a joint", node in joints)
            break
        t = _accessor(j, binary, a["samplers"][0]["input"]).ravel()
        check(f"{a['name']}: time strictly increasing", bool((np.diff(t) > 0).all()), f"{len(t)} keys")
        stats.setdefault("clip_seconds", {})[a["name"]] = round(float(t[-1] - t[0]), 4)
    check("textures embedded", len(j.get("images", [])) >= 1 and all("bufferView" in i for i in j["images"]),
          f"{len(j.get('images', []))} images")
    if source:
        sj, sb = _read_glb(source)
        stris = 0
        for m in sj["meshes"]:
            for p in m["primitives"]:
                stris += (_accessor(sj, sb, p["indices"]).size if "indices" in p else sj["accessors"][p["attributes"]["POSITION"]]["count"]) // 3
        stats["source_triangles"] = stris
        check("triangle count preserved (no simplification)", stris == tris, f"source={stris} rigged={tris}")
        check("texture count preserved", len(sj.get("images", [])) == len(j.get("images", [])),
              f"source={len(sj.get('images', []))} rigged={len(j.get('images', []))}")
    return {"ok": all(c["ok"] for c in checks), "checks": checks, "stats": stats}


# --------------------------------------------------------------------------- main
def main(argv=None):
    argv = list(sys.argv[1:] if argv is None else argv)
    if "--" in argv:                       # blender -b --python rig_character.py -- <args>
        argv = argv[argv.index("--") + 1:]
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--preset", required=True, type=Path)
    ap.add_argument("--input", type=Path, help="un-rigged .glb/.gltf (never modified)")
    ap.add_argument("--out-dir", type=Path)
    ap.add_argument("--validate", type=Path, help="only validate an existing rigged GLB")
    ap.add_argument("--source", type=Path, help="with --validate: original GLB to compare triangle/texture counts")
    ap.add_argument("--save-blend", action="store_true", help="also save a .blend copy next to the GLB")
    ap.add_argument("--force", action="store_true", help="allow overwriting an existing output file")
    a = ap.parse_args(argv)
    preset = load_preset(a.preset)

    if a.validate:
        rep = validate_glb(a.validate, preset, a.source)
        print(json.dumps(rep, indent=2))
        return 0 if rep["ok"] else 1

    if not a.input or not a.out_dir:
        ap.error("--input and --out-dir are required (or use --validate)")
    out_glb = a.out_dir / f"{preset['name']}_rigged.glb"
    if a.input.resolve() == out_glb.resolve() or out_glb.suffix == a.input.suffix and a.input.resolve().parent == out_glb.resolve().parent and a.input.name == out_glb.name:
        raise SystemExit("refusing to write over the input file")
    if out_glb.exists() and not a.force:
        raise SystemExit(f"{out_glb} exists; the rigged GLB is a new asset - pass --force to replace it")
    a.out_dir.mkdir(parents=True, exist_ok=True)

    import bpy
    print(f"[rig] Blender/bpy {bpy.app.version_string}, script {SCRIPT_VERSION}")
    meshes, height = prepare_mesh(bpy, a.input, preset["name"])
    print(f"[rig] {len(meshes)} mesh object(s), height {height:.4f}")
    arm_ob, bones = build_armature(bpy, preset, height)
    import numpy as np
    coords_all = [(_coords(m)) for m in meshes]
    for m, coords in zip(meshes, coords_all):
        names, W = compute_weights(coords, bones, preset, height)
        apply_weights(m, arm_ob, names, W, preset["weights"]["min_weight"])
        print(f"[rig] weights for {m.name}: {len(coords)} verts, dominant bones "
              f"{dict(zip(*np.unique(np.array(names)[W.argmax(1)], return_counts=True)))}")
    made = make_actions(bpy, arm_ob, preset, height)
    print(f"[rig] clips: {made}")
    export_glb(bpy, arm_ob, meshes, out_glb, preset, a.save_blend)
    rep = validate_glb(out_glb, preset, a.input)
    rep["script_version"], rep["blender"] = SCRIPT_VERSION, bpy.app.version_string
    (a.out_dir / f"{preset['name']}_rigged.report.json").write_text(json.dumps(rep, indent=2), encoding="utf-8")
    for c in rep["checks"]:
        if not c["ok"]:
            print(f"[rig] FAIL {c['name']}: {c['detail']}")
    print(f"[rig] {'OK' if rep['ok'] else 'FAILED'} -> {out_glb}")
    return 0 if rep["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
