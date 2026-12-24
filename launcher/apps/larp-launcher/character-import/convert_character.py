"""convert_character.py PLAIN_FOLDER OUT_FOLDER --game GAME_FOLDER --name NAME : makes the game's files from a plain version (check_character.py).
Always a new character: its pieces get names nobody else has, and nothing that is there is replaced. Prints one line of JSON.
The .zdd files it writes hold pieces of the player's own game files: they stay on this PC."""
import json, mmap, os, re, struct, sys, uuid, zlib
import numpy as np
import part_format as F

HERE = os.path.dirname(os.path.abspath(__file__))
MOST_POINTS, MOST_PIECES = 60000, 7
# template part: where its three detail levels lie in packs.rpf of game 1.0.2.1 (checked by name before use)
TEMPLATES = {"shortsswim_mr1_004_regular_mw_mid_full": (3716554768, 3716714512, 3716866064)}
CLOTH = "shortsswim_mr1_004_regular_mw_mid_full"
# Colours: the pieces wear a white cloth of the game's with three areas that each take a row of one of the game's colour tables. The tables
# lie in textures.rpf of game 1.0.2.1 (checked by name before use): 256 rows of 64 steps from dark to light.
TABLES_AT = 36057104
TABLES = ("ped_tint_generic_vibrant", "ped_tint_generic_clean", "ped_tint_garment_clean", "ped_tint_vstation_generic", "ped_tint_hair")
AREAS = ((.7, .225), (.625, .5), (.475, .875))  # a spot in the middle of each area of the cloth (seen in the game)
STEPS = (32, 30, 35)  # how light the cloth is there: the step of the row that shows


class Bad(Exception):
    pass


def template(mm, name, at):
    blocks, a = [], at
    while len(blocks) < 4 and mm[a:a + 2] == b"\x78\xda":
        o = zlib.decompressobj()
        data = mm[a:a + (24 << 20)]
        blocks.append(o.decompress(data, 64 << 20))
        a = (a + len(data) - len(o.unused_data) + 15) & ~15
    m = re.search(rb"([a-z0-9_]+)\.#dr", blocks[0]) if blocks else None
    if not m or m[1].decode() != name:
        raise Bad("The game's files are not the version this was made for (1.0.2.1).")
    return blocks


def turn(a, b):
    """the smallest turn from direction a to direction b"""
    a, b = a / np.linalg.norm(a), b / np.linalg.norm(b)
    v, c = np.cross(a, b), float(a @ b)
    if c < -.999:
        return np.eye(3)
    x = np.array([[0, -v[2], v[1]], [v[2], 0, -v[0]], [-v[1], v[0], 0]])
    return np.eye(3) + x + x @ x / (1 + c)


def fit(z, info):
    """The model on the game's joints: every bone moved, turned and stretched to where the game has it, so it bends in the right places."""
    game = {k: np.array(v) for k, v in json.load(open(os.path.join(HERE, "game_joints.json"))).items()}
    own = {k: np.array(v, "f8") for k, v in info["joints"].items()}
    names = list(info["bones"])
    P, N, W, B = z["P"].astype("f8"), z["N"].astype("f8"), z["W"].astype("f8"), z["B"].astype(int)
    # a back of fewer bones than the game's: each takes the game's bone at its own height
    top = "SKEL_Neck0" if "SKEL_Neck0" in own else "SKEL_Head"
    back = [k for k in own if re.fullmatch(r"SKEL_Spine\d", k)]
    if len(back) < 7:
        high = lambda j, k: (j[k][2] - j["SKEL_Pelvis"][2]) / (j[top][2] - j["SKEL_Pelvis"][2])
        to = {k: min((f"SKEL_Spine{i}" for i in range(7)), key=lambda g: abs(high(game, g) - high(own, k))) for k in back}
        names = [to.get(n, n) for n in names]
        moved = {}
        for k in sorted(back, key=lambda k: own[k][2]):
            moved.setdefault(to[k], own[k])
        own = {**{k: v for k, v in own.items() if k not in to}, **moved}
    names = [n if n in game or n.startswith("FB_") else "SKEL_Pelvis" for n in names]
    chain = lambda *k: [x for x in k if x in own and x in game]
    nexts = {}
    lines = [chain("SKEL_Pelvis", *[f"SKEL_Spine{i}" for i in range(7)], "SKEL_Neck0", "SKEL_Neck1", "SKEL_Neck2", "SKEL_Head")]
    for s in "LR":
        lines += [chain(*[f"SKEL_{s}_{k}" for k in ("Clavicle", "UpperArm", "Forearm", "Hand")]), chain(*[f"SKEL_{s}_{k}" for k in ("Thigh", "Calf", "Foot", "Toe0")])]
        lines += [chain(*[f"SKEL_{s}_Finger{f}{i}" for i in range(4)]) for f in range(5)]
    parent = {}
    for l in lines:
        for a, b in zip(l, l[1:]):
            nexts[a], parent[b] = b, a
    for s in "LR":
        for f in range(5):
            for i in range(4):
                if f"SKEL_{s}_Finger{f}{i}" not in parent:
                    parent[f"SKEL_{s}_Finger{f}{i}"] = f"SKEL_{s}_Hand"
        parent[f"SKEL_{s}_Toe0"] = f"SKEL_{s}_Foot"
        nexts.setdefault(f"SKEL_{s}_Hand", next((k for k in (f"SKEL_{s}_Finger20", f"SKEL_{s}_Finger21") if k in own and k in game), None))
    size = (game[top][2] - game["SKEL_Pelvis"][2]) / (own[top][2] - own["SKEL_Pelvis"][2])
    size = float(np.clip(size, .7, 1.4))
    done = {}

    def move(k):  # bone -> (matrix, turn alone, own joint, game's joint)
        if k in done:
            return done[k]
        if k not in own or k not in game:
            r = move(parent[k]) if k in parent else move("SKEL_Head" if k.startswith("FB_") else "SKEL_Pelvis")
        else:
            n = nexts.get(k)
            R, S = np.eye(3), np.eye(3) * size
            if n:
                a, b = own[n] - own[k], game[n] - game[k]
                la, lb = np.linalg.norm(a), np.linalg.norm(b)
                if la > .01 and lb > .01:
                    if not re.search("Pelvis|Spine|Neck|Clavicle|Foot", k):
                        R = turn(a, b)
                    d = a / la
                    S = np.eye(3) * size + np.outer(d, d) * (float(np.clip(lb / la, .5, 2)) - size)
            elif k in parent and k != "SKEL_Head":
                R = move(parent[k])[1]
            r = (R @ S, R, own[k], game[k])
        done[k] = r
        return r

    p, n = np.zeros_like(P), np.zeros_like(N)
    for b, name in enumerate(names):
        M, R, a, g = move(name)
        w = np.where(B == b, W, 0).sum(1)
        on = w > 0
        p[on] += w[on, None] * ((P[on] - a) @ M.T + g)
        n[on] += w[on, None] * (N[on] @ R.T)
    long = np.linalg.norm(n, axis=1)
    n[long < 1e-6] = (0, 0, 1)  # a point of a folded-up triangle has no direction of its own
    n /= np.maximum(np.linalg.norm(n, axis=1), 1e-9)[:, None]
    low = p[:, 2].min()
    floor = min(game["SKEL_L_Toe0"][2], game["SKEL_R_Toe0"][2]) - .06
    return p, n, names, dict(size=round(size, 3), sole=round(float(low), 3), floor=round(float(floor), 3))


def tables(game):
    """the game's colour tables: name -> (its 256 rows as the eye sees them, which of them are not in use)"""
    with open(os.path.join(game, "textures.rpf"), "rb") as fh, mmap.mmap(fh.fileno(), 0, access=mmap.ACCESS_READ) as mm:
        blocks, a = [], TABLES_AT
        while len(blocks) < 5 and mm[a:a + 2] == b"\x78\xda":
            o = zlib.decompressobj()
            data = mm[a:a + (48 << 20)]
            blocks.append(o.decompress(data, 64 << 20))
            a = (a + len(data) - len(o.unused_data) + 15) & ~15
    s, g = (blocks[0], b"".join(blocks[1:])) if blocks else (b"", b"")
    # how a picture of 64 x 256 lies in the file: these bits of a pixel's place count across, the others down
    across, down = (0, 1, 5, 7, 9, 10), (2, 3, 4, 6, 8, 11, 12, 13)
    x, y = np.arange(64), np.arange(256)
    order = sum(((x >> i) & 1) << b for i, b in enumerate(across))[None] | sum(((y >> i) & 1) << b for i, b in enumerate(down))[:, None]
    out = {}
    for name in TABLES:
        at = s.find(b"\0" + name.encode() + b"\0") + 1
        rec = s.find(struct.pack("<Q", F.SYS + at - 8)) - 0x30 if at > 8 else -1
        if rec < 0 or struct.unpack_from("<4H", s, rec + 0x38) != (64, 256, 1, 0x1d01):
            raise Bad("The game's files are not the version this was made for (1.0.2.1).")
        px = np.frombuffer(g, "u1", 65536, struct.unpack_from("<Q", s, rec + 0x18)[0] - F.GPU).reshape(-1, 4)[order][:, STEPS, :3] / 255.
        lin = np.where(px <= .04045, px / 12.92, ((px + .055) / 1.055) ** 2.4)
        out[name] = see(lin).mean(1), (px.min(1) > (.98, -1, .98)).all(1) & (px[:, :, 1].max(1) < .02)  # bright pink: not in use
    return out


def see(rgb):
    """linear colour -> a space where distances are what the eye sees (Oklab)"""
    lms = np.cbrt(np.maximum(np.asarray(rgb, "f8") @ np.array([[.4122214708, .2119034982, .0883024619], [.5363325363, .6806995451, .2817188376], [.0514459929, .1073969566, .6299787005]]), 0))
    return lms @ np.array([[.2104542553, 1.9779984951, .0259040371], [.793617785, -2.428592205, .7827717662], [-.0040720468, .4505937099, -.808675766]])


def without_specks(z):
    """A single triangle unlike its three neighbours, which are all alike, is a slip of the picture (it caught the edge of another part): it
    gets their colour. Anything bigger than one triangle stays as it is."""
    T, rgb = z["T"].astype(int), z["RGB"].astype("f8")
    _, point = np.unique(np.concatenate([np.round(z["P"], 5)[T].reshape(-1, 3), np.repeat(z["M"], 3)[:, None]], 1), axis=0, return_inverse=True)
    t = point.reshape(-1, 3)
    e = np.sort(np.concatenate([t[:, [0, 1]], t[:, [1, 2]], t[:, [2, 0]]]), axis=1)
    f = np.tile(np.arange(len(t)), 3)
    o = np.lexsort((e[:, 1], e[:, 0]))
    e, f = e[o], f[o]
    same = (e[1:] == e[:-1]).all(1)
    a, b = np.concatenate([f[1:][same], f[:-1][same]]), np.concatenate([f[:-1][same], f[1:][same]])
    o = np.argsort(a, kind="stable")
    a, b = a[o], b[o]
    n = np.bincount(a, minlength=len(t))
    three = np.nonzero(n == 3)[0]
    by = b[(np.cumsum(n) - n)[three][:, None] + np.arange(3)]
    look = see(rgb)
    far = lambda x, y: np.linalg.norm(x - y, axis=-1)
    alike = np.max([far(look[by[:, i]], look[by[:, j]]) for i, j in ((0, 1), (1, 2), (0, 2))], axis=0) < .1
    alone = far(look[three][:, None], look[by]).min(1) > .2
    k = alike & alone
    rgb[three[k]] = rgb[by[k]].mean(1)
    return rgb, int(k.sum())


def colours(z, size, seen, most):
    """(each triangle's colour, for each piece of colours: the table and its three rows). As many colours as help, at most `most`;
    three to a piece, all of one table."""
    want = see(z["RGB"])
    keys, back = np.unique(np.round(want / .01).astype(int), axis=0, return_inverse=True)
    back = back.reshape(-1)
    much = np.bincount(back, size + 1e-12)
    mid = np.stack([np.bincount(back, (size + 1e-12) * want[:, k]) for k in range(3)], 1) / much[:, None]
    much = much / much.sum()
    if len(mid) > 4000:  # a painted picture: the choice is made on the 4000 that cover most
        top = np.argsort(-much)[:4000]
    else:
        top = np.arange(len(mid))
    best = None
    for name, (have, empty) in seen.items():
        far = ((mid[top][:, None] - have[None]) ** 2).sum(2)
        far[:, empty] = 9
        w, near, picks = much[top], np.full(len(top), 9.), []
        while len(picks) < most:
            gain = (w[:, None] * np.maximum(near[:, None] - far, 0)).sum(0)
            k = int(gain.argmax())
            if picks and (gain[k] < 2e-6 or k in picks):
                break
            picks.append(k)
            near = np.minimum(near, far[:, k])
        for _ in range(3):  # better places for the ones chosen
            mine = far[:, picks].argmin(1)
            picks = sorted({int((w[mine == i, None] * far[mine == i]).sum(0).argmin()) for i in range(len(picks)) if (mine == i).any()})
        miss = float((w * far[:, picks].min(1)).sum())
        if best is None or miss < best[0]:
            best = (miss, name, picks)
    miss, name, picks = best
    near = ((mid[:, None] - seen[name][0][picks][None]) ** 2).sum(2).argmin(1)
    return near[back], name, picks, miss ** .5


def by_threes(T, C, n, size):
    """Colours that touch each other go into one piece where they can: colour -> (piece, area)."""
    e = np.sort(np.concatenate([T[:, [0, 1]], T[:, [1, 2]], T[:, [2, 0]]]), axis=1)
    c = np.tile(C, 3)
    o = np.lexsort((e[:, 1], e[:, 0]))
    e, c = e[o], c[o]
    same = (e[1:] == e[:-1]).all(1) & (c[1:] != c[:-1])
    touch = np.zeros((n, n))
    np.add.at(touch, (c[1:][same], c[:-1][same]), 1)
    touch += touch.T
    left, out, piece = set(range(n)), {}, 0
    much = np.bincount(C, size, n)
    while left:
        group = [max(left, key=lambda k: much[k])]
        left -= set(group)
        while len(group) < 3 and left:
            k = max(left, key=lambda k: (touch[k, group].sum(), much[k]))
            group.append(k)
            left.remove(k)
        for a, k in enumerate(group):
            out[k] = (piece, a)
        piece += 1
    return out


def in_order(p, T, C, part):
    """triangles that lie together, together: object, colour, then along a curve through space"""
    q = p[T].mean(1)
    q = np.minimum((q - q.min(0)) / np.maximum(np.ptp(q, axis=0).max(), 1e-9) * 1023, 1023).astype("u8")
    code = np.zeros(len(T), "u8")
    for bit in range(10):
        for a in range(3):
            code |= ((q[:, a] >> np.uint64(bit)) & np.uint64(1)) << np.uint64(3 * bit + a)
    return np.lexsort((code, C, part))


def convert(plain, out, game, name):
    """A heavy model needs its pieces for its triangles: then it gets fewer colours."""
    seen = tables(game)
    for most in range(3 * MOST_PIECES, 0, -3):
        res = attempt(plain, out, game, name, seen, most)
        if res:
            return res
    raise Bad("The model is too heavy for the game. Use a lighter version of it.")


def in_255ths(w):
    """the four strongest weights as whole 255ths"""
    top = sorted(w.items(), key=lambda c: -c[1])[:4]
    t = sum(c[1] for c in top)
    k = [int(round(255 * c[1] / t)) for c in top]
    k[0] += 255 - sum(k)
    return [(b, x) for (b, _), x in zip(top, k) if x > 0]


def attempt(plain, out, game, name, seen, most):
    z = dict(np.load(os.path.join(plain, "plain.npz"), allow_pickle=False).items())
    info = json.load(open(os.path.join(plain, "plain.json"), encoding="utf-8"))
    p, n, names, how = fit(z, info)
    p, n = p.astype("f4").astype("f8"), n.astype("f4").astype("f8")  # as they travel (charfile.rs builds the same files from that)
    z["RGB"], specks = without_specks(z)
    T = z["T"].astype(int)
    P3 = p[T]
    size = np.linalg.norm(np.cross(P3[:, 1] - P3[:, 0], P3[:, 2] - P3[:, 0]), axis=1)
    C, table, rows, miss = colours(z, size, seen, most)
    ok = size >= 1e-12
    T, C, part, size = T[ok], C[ok], z["M"][ok], size[ok]
    if not len(T):
        raise Bad("The model has no surface.")
    where = by_threes(T, C, len(rows), size)
    group = np.array([where[k][0] for k in range(len(rows))])[C]
    # pieces of at most MOST_POINTS; inside them groups of at most 120 triangles and 120 points, each with points of its own
    pieces, dyes = [], []
    for w in range(group.max() + 1):
        on = np.nonzero(group == w)[0]
        if not len(on):
            continue
        o = on[in_order(p, T[on], C[on], part[on])]
        three = [0, 0, 0]
        for k, (a, b) in where.items():
            if a == w:
                three[b] = rows[k]
        V, tris, m, k = [], [], {}, 0
        for t, c in zip(T[o].tolist(), C[o].tolist()):
            if k >= 120 or len(m) + sum((x, c) not in m for x in set(t)) > 120:
                m, k = {}, 0
                if len(V) > MOST_POINTS or len(tris) > MOST_POINTS:
                    pieces.append((V, tris))
                    dyes.append(three)
                    V, tris = [], []
            for x in t:
                if (x, c) not in m:
                    m[x, c] = len(V)
                    V.append((x, c))
            tris.append([m[x, c] for x in t])
            k += 1
        pieces.append((V, tris))
        dyes.append(three)
    if len(pieces) > MOST_PIECES:
        return None
    ident = uuid.uuid4().hex[:8]
    os.makedirs(out, exist_ok=True)
    if any(f.startswith(f"up_{ident}") for f in os.listdir(out)):
        raise Bad("Try again.")  # one in four billion
    W, B = z["W"], z["B"]
    name = re.sub(r"[^\w '\-]", "", name, flags=re.UNICODE).strip()[:32].strip() or "My character"
    bones = sorted(set(names))
    text = lambda t: bytes([len(t.encode())]) + t.encode()
    share = bytearray(b"VCHR\x01\0" + text(name) + bytes([len(bones)]) + b"".join(map(text, bones)) + bytes([len(pieces)]))
    made, written = [], []
    try:
        with open(os.path.join(game, "packs.rpf"), "rb") as fh, mmap.mmap(fh.fileno(), 0, access=mmap.ACCESS_READ) as mm:
            frames = [template(mm, CLOTH, at) for at in TEMPLATES[CLOTH]]
        for i, (V, tris) in enumerate(pieces):
            verts = []
            share += struct.pack("<4I", F.joaat(table), 3 << 24 | dyes[i][2] << 16 | dyes[i][1] << 8 | dyes[i][0], len(V), len(tris))
            for x, c in V:
                spot, q = AREAS[where[c][1]], n[x]
                t = np.array([-q[1], q[0], 0.])
                t = t / np.linalg.norm(t) if np.hypot(t[0], t[1]) > .05 else np.array([1., 0., 0.])
                w = {}
                for a, b in zip(W[x].tolist(), B[x].tolist()):
                    if a > 0:
                        w[names[b]] = w.get(names[b], 0) + a
                w = in_255ths(w)
                share += struct.pack("<6fB4B4B", *p[x], *q, where[c][1], *[k for _, k in w], *[0] * (4 - len(w)), *[bones.index(b) for b, _ in w], *[0] * (4 - len(w)))
                verts.append(dict(p=p[x].tolist(), n=q.tolist(), uv=list(spot), t=t.tolist(), uvs={3: spot, 4: (.45, .55), 14: spot, 15: (.5, .5)}, w=w))
            share += np.array(tris, "<u2").tobytes()
            bot = dict(verts=verts, tris=tris)
            mesh = f"up_{ident}_{i}"
            for frame, level in zip(frames, ("", "+hi", "+lo")):
                s, g = F.build(frame, bot, False)
                data = F.pack(s, g)
                back, _, faces = F.decode(s, g)
                if len(faces) != len(tris) or np.abs(back - p[[x for x, _ in V]]).max() > 1e-3:
                    raise Bad("The finished file did not read back as it should.")
                path = os.path.join(out, mesh + level + ".zdd")
                with open(path, "xb") as f:  # x: never over a file that is there
                    written.append(path)
                    f.write(data)
            made.append(mesh)
        path = os.path.join(out, f"up_{ident}.vchar")  # what other players may get: nothing of the game's is in it
        with open(path, "xb") as f:
            written.append(path)
            f.write(share)
    except BaseException:
        for f in written:
            os.remove(f)
        raise
    dye = [f"{F.joaat(table):08X} {3 << 24 | c << 16 | b << 8 | a:08X}" for a, b, c in dyes]
    return dict(ok=True, id=ident, name=name, pieces=made, dyes=dye, points=[len(v) for v, _ in pieces], fit=how, colours=len(rows), specks=specks, table=table, miss=round(miss, 4))


if __name__ == "__main__":
    a = sys.argv[1:]
    opt = lambda k, d=None: a[a.index(k) + 1] if k in a else d
    try:
        res = convert(a[0], a[1], opt("--game"), opt("--name", ""))
    except Bad as e:
        res = dict(ok=False, problems=[str(e)])
    print(json.dumps(res))
