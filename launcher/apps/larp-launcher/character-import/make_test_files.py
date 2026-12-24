"""Run in Blender: makes the test files (a figure of boxes, and versions of it that must be refused). make_test_files.py -- FOLDER"""
import bpy, math, os, sys
from mathutils import Matrix
F = sys.argv[sys.argv.index("--") + 1]
BONES = {  # Mixamo's names: parent, from, to
    "Hips": (None, (0, 0, .95), (0, 0, 1.05)), "Spine": ("Hips", (0, 0, 1.05), (0, 0, 1.2)), "Spine1": ("Spine", (0, 0, 1.2), (0, 0, 1.35)), "Neck": ("Spine1", (0, 0, 1.45), (0, 0, 1.55)), "Head": ("Neck", (0, 0, 1.55), (0, 0, 1.75))}
for s, x in (("Left", 1), ("Right", -1)):
    BONES.update({s + "Arm": ("Spine1", (.2 * x, 0, 1.42), (.45 * x, 0, 1.42)), s + "ForeArm": (s + "Arm", (.45 * x, 0, 1.42), (.7 * x, 0, 1.42)), s + "Hand": (s + "ForeArm", (.7 * x, 0, 1.42), (.85 * x, 0, 1.42)),
                  s + "UpLeg": ("Hips", (.1 * x, 0, .92), (.1 * x, 0, .5)), s + "Leg": (s + "UpLeg", (.1 * x, 0, .5), (.1 * x, 0, .1)), s + "Foot": (s + "Leg", (.1 * x, 0, .1), (.1 * x, -.15, .03))})
RIGIFY = {"Hips": "DEF-spine", "Spine": "DEF-spine.001", "Spine1": "DEF-spine.003", "Neck": "DEF-spine.004", "Head": "DEF-spine.006", "Arm": "DEF-upper_arm.", "ForeArm": "DEF-forearm.", "Hand": "DEF-hand.", "UpLeg": "DEF-thigh.", "Leg": "DEF-shin.", "Foot": "DEF-foot."}
UNREAL = {"Hips": "pelvis", "Spine": "spine_01", "Spine1": "spine_03", "Neck": "neck_01", "Head": "head", "Arm": "upperarm_", "ForeArm": "lowerarm_", "Hand": "hand_", "UpLeg": "thigh_", "Leg": "calf_", "Foot": "foot_"}


def figure(names="mixamo", skip=(), weights=True, rig=True, split=0):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    def nm(b):
        if names == "mixamo": return "mixamorig:" + b
        t, side = (RIGIFY, ("L", "R")) if names == "rigify" else (UNREAL, ("l", "r"))
        for s, k in (("Left", 0), ("Right", 1)):
            if b.startswith(s): return t[b[len(s):]] + side[k]
        return t[b]
    ad = bpy.data.armatures.new("a"); ao = bpy.data.objects.new("a", ad); bpy.context.scene.collection.objects.link(ao)
    bpy.context.view_layer.objects.active = ao; bpy.ops.object.mode_set(mode="EDIT")
    for b, (up, h, t) in BONES.items():
        if b in skip: continue
        e = ad.edit_bones.new(nm(b)); e.head, e.tail = h, t
        if up and up not in skip: e.parent = ad.edit_bones[nm(up)]
    bpy.ops.object.mode_set(mode="OBJECT")
    V, Q, G = [], [], {}
    for b, (_, h, t) in BONES.items():
        lo = [min(a, c) - .05 for a, c in zip(h, t)]; hi = [max(a, c) + .05 for a, c in zip(h, t)]; n = len(V)
        V += [(x, y, z) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])]
        Q += [tuple(n + i for i in q) for q in ((0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3))]; G[b] = range(n, n + 8)
    me = bpy.data.meshes.new("m"); me.from_pydata(V, [], Q); me.update(); o = bpy.data.objects.new("m", me); bpy.context.scene.collection.objects.link(o)
    if weights:
        for b, r in G.items():
            if b not in skip: o.vertex_groups.new(name=nm(b)).add(list(r), 1, "REPLACE")
    if rig: o.modifiers.new("a", "ARMATURE").object = ao
    if split:
        m = o.modifiers.new("s", "SUBSURF"); m.subdivision_type = "SIMPLE"; m.levels = 1
        for _ in range(split):
            bpy.context.view_layer.objects.active = o; k = o.modifiers.new("k", "SUBSURF"); k.subdivision_type = "SIMPLE"; k.levels = 1; bpy.ops.object.modifier_move_to_index(modifier="k", index=0); bpy.ops.object.modifier_apply(modifier="k")
    return ao, o


def save(n): bpy.ops.wm.save_as_mainfile(filepath=os.path.join(F, n + ".blend"), compress=n == "good_unreal")
def turn(m):
    for o in bpy.context.scene.objects: o.matrix_world = m @ o.matrix_world


figure(); save("good_mixamo")
figure("rigify"); save("good_rigify")
figure("unreal"); save("good_unreal")
figure(rig=False); save("bad_norig")
figure(skip=("LeftForeArm", "RightHand")); save("bad_bones")
figure(weights=False); save("bad_weights")
figure(split=5); save("bad_heavy")
figure(); turn(Matrix.Scale(.55, 4)); save("bad_small")
figure(); turn(Matrix.Rotation(math.pi, 4, "Z")); save("bad_back")
figure(); turn(Matrix.Rotation(math.pi / 2, 4, "X")); save("bad_lying")
ao, o = figure()  # code in three places: each would leave a file behind
mark = os.path.join(F, "CODE-RAN").replace("\\", "/")
t = bpy.data.texts.new("run.py"); t.write(f"open(r'{mark}-text','w')\n"); t.use_module = True
d = o.driver_add("location", 0).driver; d.type = "SCRIPTED"; d.expression = f"(open(r'{mark}-driver','w'), 0)[1]"
save("good_code")
for x in os.listdir(F):
    if x.startswith("CODE-RAN"): os.remove(os.path.join(F, x))  # made here, while saving
bpy.ops.wm.read_factory_settings(use_empty=True)
with bpy.data.libraries.load(os.path.join(F, "good_mixamo.blend"), link=True) as (a, b): b.objects = list(a.objects)
for x in b.objects: bpy.context.scene.collection.objects.link(x)
save("bad_linked")
open(os.path.join(F, "bad_fake.blend"), "wb").write(b"MZ this is a program with another name")
raw = open(os.path.join(F, "good_mixamo.blend"), "rb").read(); open(os.path.join(F, "bad_broken.blend"), "wb").write(raw[:len(raw) // 3])
