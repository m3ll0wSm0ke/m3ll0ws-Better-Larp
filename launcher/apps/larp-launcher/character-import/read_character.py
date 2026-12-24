"""Runs inside Blender, started by check_character.py: reads one character out of the open file and leaves its plain version
(points, triangles, weights, colours) in the folder given. Nothing of the file is run, and no name or path from it is kept."""
import json, os, re, sys
import bpy
import numpy as np

OUT = sys.argv[sys.argv.index("--") + 1]
MAX_MESH, MAX_ALL, MAX_MESHES = 65535, 200000, 64
MIN_TALL, MAX_TALL = 1.5, 2.2  # metres: grown-ups only
problems, notes, numbers = [], [], {}


def finish():
    with open(os.path.join(OUT, "result.json"), "w", encoding="utf-8") as f:
        json.dump({"ok": not problems, "problems": problems, "notes": notes, "numbers": numbers}, f)


# ---- a bone's name in other programs -> the game's ----
PARTS = {"hips": "Pelvis", "pelvis": "Pelvis", "spine": "Spine0", "spine0": "Spine0", "spine1": "Spine1", "spine2": "Spine2", "spine3": "Spine3",
         "spine4": "Spine4", "spine5": "Spine5", "spine6": "Spine6", "chest": "Spine3", "upperchest": "Spine5", "neck": "Neck0", "neck0": "Neck0", "neck1": "Neck1", "neck2": "Neck2", "head": "Head"}
SIDED = {"shoulder": "Clavicle", "clavicle": "Clavicle", "arm": "UpperArm", "upperarm": "UpperArm", "forearm": "Forearm", "lowerarm": "Forearm",
         "hand": "Hand", "upleg": "Thigh", "thigh": "Thigh", "upperleg": "Thigh", "leg": "Calf", "calf": "Calf", "shin": "Calf", "lowerleg": "Calf",
         "foot": "Foot", "toebase": "Toe0", "toe": "Toe0", "ball": "Toe0", "toe0": "Toe0"}
FINGERS = {"thumb": 0, "index": 1, "middle": 2, "ring": 3, "pinky": 4, "little": 4}
RIGIFY = dict(zip(("", ".001", ".002", ".003", ".004", ".005", ".006"), ("Pelvis", "Spine0", "Spine2", "Spine4", "Neck0", "Neck1", "Head")))  # it calls them all "spine"
NEED = ["Pelvis", "Spine", "Head"] + [f"{s}_{p}" for s in "LR" for p in ("UpperArm", "Forearm", "Hand", "Thigh", "Calf", "Foot")]
WORDS = {"Pelvis": "hips", "Spine": "spine", "Head": "head", "UpperArm": "upper arm", "Forearm": "lower arm", "Hand": "hand", "Thigh": "upper leg", "Calf": "lower leg", "Foot": "foot"}


def picture(node):
    """The picture on the colour input, as linear colours, from what is packed in the file: no other file of this PC is read for it."""
    link = node.inputs["Base Color"].links[0].from_node
    for _ in range(4):  # through a mix or a colour change to the picture itself
        if link.type == "TEX_IMAGE":
            break
        link = next((i.links[0].from_node for i in link.inputs if i.is_linked), None)
        if not link:
            return None
    img = getattr(link, "image", None)
    if not img or not img.packed_file or not (0 < img.size[0] <= 4096 and 0 < img.size[1] <= 4096):
        return None
    px = np.empty(img.size[0] * img.size[1] * img.channels, "f4")
    img.pixels.foreach_get(px)
    px = px.reshape(img.size[1], img.size[0], img.channels)[:, :, :3] if img.channels >= 3 else np.repeat(px.reshape(img.size[1], img.size[0], -1)[:, :, :1], 3, 2)
    return np.clip(px, 0, 1) ** 2.2 if img.colorspace_settings.name == "sRGB" else np.clip(px, 0, 1)


def game_bone(name):
    if re.fullmatch(r"(SKEL|FB|BM)_[A-Za-z0-9_]{1,40}", name):
        return name
    n = name.split(":")[-1]
    n = re.sub(r"^(DEF|ORG|MCH)-", "", n)
    if n != name and name.startswith(("ORG-", "MCH-")):
        return None  # helper bones of a rig
    n = re.sub(r"([a-z])([A-Z])", r"\1_\2", n).lower()
    parts = [p for p in re.split(r"[^a-z0-9]+", n) if p]
    side = None
    for word, s in (("left", "L"), ("right", "R"), ("l", "L"), ("r", "R")):
        if word in parts:
            parts.remove(word)
            side = s
            break
    if "twist" in parts or not parts:
        return None
    digits = [p for p in parts if p.isdigit()]
    key = "".join(p for p in parts if not p.isdigit())
    m = re.match(r"(?:hand|f)?(thumb|index|middle|ring|pinky|little)(?:proximal|finger)?(\d*)$", key)
    if m and side:
        k = int(m[2] or (digits[0] if digits else 1))
        return f"SKEL_{side}_Finger{FINGERS[m[1]]}{min(3, max(0, k - 1 if m[1] == 'thumb' else k))}"
    if side:
        b = SIDED.get(key) or SIDED.get(key.rstrip("0123456789"))
        return f"SKEL_{side}_{b}" if b else None
    num = str(int(digits[0])) if digits else ""
    b = PARTS.get(key + num) or PARTS.get(key)
    return f"SKEL_{b}" if b else None


def main():
    if bpy.app.version < (4, 2, 0):
        problems.append("This needs Blender 4.2 or newer.")
        return
    if len(bpy.data.libraries):
        problems.append("The file takes parts from other Blender files. In Blender: File > External Data > Pack Linked Libraries, or make them local, then save.")
        return
    if len(bpy.data.texts):
        notes.append("The file has scripts or texts in it. They were not run and are left out.")
    meshes = [o for o in bpy.context.scene.objects if o.type == "MESH" and not o.hide_render and len(o.data.polygons)]
    rigs = {}
    for o in meshes:
        arm = next((m.object for m in o.modifiers if m.type == "ARMATURE" and m.object), None) or (o.parent if o.parent and o.parent.type == "ARMATURE" else None)
        if arm:
            rigs.setdefault(arm.name, []).append(o)
    if not meshes:
        problems.append("There is no model in the file that shows when rendered.")
        return
    if not rigs:
        problems.append("The model has no skeleton. It needs a humanoid armature that moves it.")
        return
    name = max(rigs, key=lambda r: sum(len(o.data.polygons) for o in rigs[r]))
    rig, used = bpy.data.objects[name], rigs[name]
    if len(used) < len(meshes):
        notes.append(f"{len(meshes) - len(used)} object(s) do not hang on the skeleton and are left out.")
    if len(used) > MAX_MESHES:
        problems.append(f"The model is made of {len(used)} objects; at most {MAX_MESHES} work. Join some of them.")
        return

    # bones: the game's own name of each, or of the nearest one above it that has one
    own = {b.name: game_bone(b.name) for b in rig.data.bones}
    for start in ("DEF-spine", "spine"):
        if start + ".006" in own:
            own.update({start + k: "SKEL_" + v for k, v in RIGIFY.items() if start + k in own})
            break
    seen = {}
    for b in rig.data.bones:  # two bones of one name: the first keeps it (a rig's twist halves)
        if own[b.name] and seen.setdefault(own[b.name], b.name) != b.name:
            own[b.name] = None
    missing = [n for n in NEED if not (any(b.startswith("SKEL_Spine") for b in seen) if n == "Spine" else f"SKEL_{n}" in seen)]
    if missing:
        say = [("left " if n[0] == "L" and n[1] == "_" else "right " if n[0] == "R" and n[1] == "_" else "") + WORDS[n.split("_")[-1]] for n in missing]
        problems.append("These bones were not found: " + ", ".join(say) + ". Names from Mixamo, Rigify, Unreal and the game itself are known.")
        return
    bone_of = {}
    for b in rig.data.bones:
        up = b
        while up and not own[up.name]:
            up = up.parent
        bone_of[b.name] = own[up.name] if up else "SKEL_Pelvis"
    joints = {own[b.name]: rig.matrix_world @ b.head_local for b in rig.data.bones if own[b.name]}

    # the model as it stands in its rest pose, with its other modifiers on
    rig.data.pose_position = "REST"
    for o in used:
        for m in o.modifiers:
            if m.type == "ARMATURE":
                m.show_viewport = m.show_render = False
            elif m.type == "SUBSURF":
                m.levels = min(m.levels, 1)
    bpy.context.view_layer.update()
    deps = bpy.context.evaluated_depsgraph_get()
    bones, colours = [], []
    P, N, U, W, B, T, C, M, RGB = [], [], [], [], [], [], [], [], []
    pictures = {}
    base = tris_all = loose = no_uv = 0
    for part, o in enumerate(used):
        ev = o.evaluated_get(deps)
        me = ev.to_mesh()
        me.calc_loop_triangles()
        nt = len(me.loop_triangles)
        tris_all += nt
        if nt > MAX_MESH:
            problems.append(f"One object has {nt:,} triangles; at most {MAX_MESH:,} work for each. Use Decimate, or a lighter version of the model.")
        if tris_all > MAX_ALL:
            problems.append(f"The model has more than {MAX_ALL:,} triangles in all. Use a lighter version of it.")
        if problems:
            ev.to_mesh_clear()
            return
        world = np.array(ev.matrix_world, "f8")
        co = np.empty(len(me.vertices) * 3, "f4"); me.vertices.foreach_get("co", co)
        co = co.reshape(-1, 3).astype("f8") @ world[:3, :3].T + world[:3, 3]
        loops = np.empty(nt * 3, "i4"); me.loop_triangles.foreach_get("loops", loops)
        verts = np.empty(nt * 3, "i4"); me.loop_triangles.foreach_get("vertices", verts)
        mats = np.empty(nt, "i4"); me.loop_triangles.foreach_get("material_index", mats)
        nrm = np.empty(len(me.loops) * 3, "f4"); me.corner_normals.foreach_get("vector", nrm)
        nrm = nrm.reshape(-1, 3).astype("f8") @ np.linalg.inv(world[:3, :3])
        nrm /= np.maximum(np.linalg.norm(nrm, axis=1), 1e-9)[:, None]
        if me.uv_layers.active:
            uv = np.empty(len(me.loops) * 2, "f4"); me.uv_layers.active.uv.foreach_get("vector", uv); uv = uv.reshape(-1, 2)
        else:
            uv = np.zeros((len(me.loops), 2), "f4"); no_uv += 1
        # weights: the four strongest, on the game's bones
        group = [bone_of.get(g.name) for g in o.vertex_groups]
        rigid = bone_of.get(o.parent_bone) if o.parent_type == "BONE" else None
        vw, vb = np.zeros((len(co), 4), "f4"), np.zeros((len(co), 4), "u1")
        for i, v in enumerate(me.vertices):
            sums = {}
            for g in v.groups:
                b = group[g.group] if g.group < len(group) else None
                if b and g.weight > 0:
                    sums[b] = sums.get(b, 0) + g.weight
            if not sums:
                if not rigid:
                    loose += 1
                sums = {rigid or "SKEL_Pelvis": 1.0}
            top = sorted(sums.items(), key=lambda c: -c[1])[:4]
            t = sum(w for _, w in top)
            for k, (b, w) in enumerate(top):
                if b not in bones:
                    bones.append(b)
                vw[i, k], vb[i, k] = w / t, bones.index(b)
        # corners that agree in point, normal and texture spot become one point
        key = np.concatenate([verts[:, None].astype("f8"), np.round(nrm[loops], 3), np.round(uv[loops], 5)], 1)
        _, first, back = np.unique(key, axis=0, return_index=True, return_inverse=True)
        back = back.reshape(-1)
        if len(first) > MAX_MESH:
            problems.append(f"One object needs {len(first):,} points; at most {MAX_MESH:,} work for each. Use a lighter version of the model.")
            ev.to_mesh_clear()
            return
        tri = back.reshape(-1, 3)
        if np.linalg.det(world[:3, :3]) < 0:
            tri = tri[:, ::-1]
        slot = []
        rgb = np.zeros((nt, 3), "f4")
        which = np.clip(mats, 0, max(0, len(o.data.materials) - 1))
        for k, m in enumerate(list(o.data.materials) or [None]):
            px = None
            c = [0.8, 0.8, 0.8]
            if m:
                c = list(m.diffuse_color)[:3]
                node = next((n for n in m.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None) if m.node_tree else None
                if node:
                    c = list(node.inputs["Base Color"].default_value)[:3]
                    if node.inputs["Base Color"].is_linked:
                        if m.name not in pictures:
                            pictures[m.name] = picture(node)
                        px = pictures[m.name]
            on = which == k
            rgb[on] = c
            if px is not None and me.uv_layers.active and on.any():  # each triangle: the middle of what lies under seven spots of it
                t = uv[loops.reshape(-1, 3)[on]]
                spots = np.einsum("kc,tcd->tkd", np.array([[1, 1, 1], [4, 1, 1], [1, 4, 1], [1, 1, 4], [5, 5, 1], [1, 5, 5], [5, 1, 5]]) / np.array([[3], [6], [6], [6], [11], [11], [11]]), t) % 1.0
                rgb[on] = np.median(px[np.minimum((spots[..., 1] * px.shape[0]).astype(int), px.shape[0] - 1), np.minimum((spots[..., 0] * px.shape[1]).astype(int), px.shape[1] - 1)], axis=1)
            slot.append(len(colours)); colours.append([round(float(min(1, max(0, x))), 4) for x in c])
        P.append(co[verts[first]]); N.append(nrm[loops[first]]); U.append(uv[loops[first]]); W.append(vw[verts[first]]); B.append(vb[verts[first]])
        T.append(tri + base); C.append(np.array(slot)[np.clip(mats, 0, len(slot) - 1)]); M.append(np.full(nt, part)); RGB.append(rgb)
        base += len(first)
        ev.to_mesh_clear()
    RGB = [np.clip(x, 0, 1) for x in RGB]
    P, N, U, W, B, T, C, M = (np.concatenate(x) for x in (P, N, U, W, B, T, C, M))
    if not all(np.isfinite(x).all() for x in (P, N, U, W)):
        problems.append("The model has points without a real place (not a number). Clean up the mesh in Blender.")
        return
    if len(bones) > 250:
        problems.append("The model uses too many bones.")
    if loose > len(P) * 0.02:
        problems.append(f"{loose:,} points do not hang on any bone, so they would stay behind when the character moves. Give them weights (Automatic Weights is a start).")
    elif loose:
        notes.append(f"{loose} point(s) had no bone and now follow the hips.")

    # how it stands: up is Z, the face looks to -Y, a grown-up's size
    low, high = P.min(0), P.max(0)
    head, hip, foot = (joints[f"SKEL_{b}"] for b in ("Head", "Pelvis", "L_Foot"))
    tall = float(high[2] - low[2])
    numbers.update(points=len(P), triangles=len(T), objects=len(used), bones=len(bones), height=round(tall, 3))
    if not (head.z > hip.z > foot.z and head.z - foot.z > 0.8 * (head - foot).length):
        problems.append("The model does not stand upright. In Blender up is Z: rotate it and apply the rotation (Ctrl+A).")
        return
    left, right = joints["SKEL_L_UpperArm"], joints["SKEL_R_UpperArm"]
    if left.x < right.x:
        problems.append("The model looks the wrong way. In front view (numpad 1) you must see its face: turn it round and apply the rotation (Ctrl+A).")
    elif abs(left.x - right.x) < abs(left.y - right.y):
        problems.append("The model stands sideways. In front view (numpad 1) you must see its face: turn it and apply the rotation (Ctrl+A).")
    size = float(head.z - min(joints["SKEL_L_Foot"].z, joints["SKEL_R_Foot"].z))  # by its bones: a hat or horns do not count
    if not (MIN_TALL - 0.25 < size < MAX_TALL - 0.2):
        problems.append(f"The model is {tall:.2f} m tall. Characters are grown-ups between {MIN_TALL} and {MAX_TALL} m: scale it and apply the scale (Ctrl+A).")
    if no_uv:
        notes.append(f"{no_uv} object(s) have no UV map: they get their plain colour.")
    lost = sum(p is None for p in pictures.values())
    numbers["pictures"] = len(pictures) - lost
    if lost:
        notes.append(f"{lost} picture(s) are not packed in the file, or are bigger than 4096: File > External Data > Pack Resources. Their materials get their plain colour.")
    if problems:
        return
    np.savez_compressed(os.path.join(OUT, "plain.npz"), P=P.astype("f4"), N=N.astype("f4"), UV=U.astype("f4"), W=W, B=B, T=T.astype("u4"), C=C.astype("u2"), M=M.astype("u1"), RGB=np.concatenate(RGB))
    with open(os.path.join(OUT, "plain.json"), "w", encoding="utf-8") as f:
        json.dump({"version": 1, "bones": bones, "colours": colours, "joints": {k: [round(c, 5) for c in v] for k, v in joints.items()}}, f)


try:
    main()
except Exception as e:  # never a half result, and no path of this PC in what is said
    problems.append(f"The model could not be read ({type(e).__name__}).")
    print("READ-FAILED", repr(e), "line", e.__traceback__.tb_next.tb_lineno if e.__traceback__.tb_next else 0)
finish()
