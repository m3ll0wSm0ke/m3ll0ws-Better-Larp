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
# the colours that cloth's own picture has, and where (linear red, green, blue as seen in the game)
PALETTE = [("black", (.012, .012, .014), (.025, .47)), ("white", (.75, .75, .75), (.9, .75)), ("red", (.45, .02, .02), (.96, .6)), ("navy", (.02, .035, .12), (.6, .42))]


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


def colours(z):
    """each triangle: the nearest colour there is, in even steps for the eye"""
    see = lambda c: np.cbrt(np.asarray(c, "f8"))
    rgb, pal = see(z["RGB"]), see([c for _, c, _ in PALETTE])
    grey = np.abs(rgb - rgb.mean(1)[:, None]).max(1) < .06  # plain greys go to black or white, never to red or navy
    d = ((rgb[:, None] - pal[None]) ** 2).sum(2)
    d[grey, 2:] += 9
    return d.argmin(1)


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
    z = dict(np.load(os.path.join(plain, "plain.npz"), allow_pickle=False).items())
    info = json.load(open(os.path.join(plain, "plain.json"), encoding="utf-8"))
    p, n, names, how = fit(z, info)
    T, C = z["T"].astype(int), colours(z)
    P3 = p[T]
    flat = np.linalg.norm(np.cross(P3[:, 1] - P3[:, 0], P3[:, 2] - P3[:, 0]), axis=1) < 1e-12
    T, C, part = T[~flat], C[~flat], z["M"][~flat]
    o = in_order(p, T, C, part)
    T, C = T[o].tolist(), C[o].tolist()
    # pieces of at most MOST_POINTS; inside them groups of at most 120 triangles and 120 points, each with points of its own
    pieces, V, tris, m, k = [], [], [], {}, 0
    for t, c in zip(T, C):
        if k >= 120 or len(m) + sum((x, c) not in m for x in set(t)) > 120:
            m, k = {}, 0
            if len(V) > MOST_POINTS or len(tris) > MOST_POINTS:
                pieces.append((V, tris))
                V, tris = [], []
        for x in t:
            if (x, c) not in m:
                m[x, c] = len(V)
                V.append((x, c))
        tris.append([m[x, c] for x in t])
        k += 1
    pieces.append((V, tris))
    if len(pieces) > MOST_PIECES:
        raise Bad("The model is too heavy for the game. Use a lighter version of it.")
    ident = uuid.uuid4().hex[:8]
    os.makedirs(out, exist_ok=True)
    if any(f.startswith(f"up_{ident}") for f in os.listdir(out)):
        raise Bad("Try again.")  # one in four billion
    W, B = z["W"], z["B"]
    made, written = [], []
    try:
        with open(os.path.join(game, "packs.rpf"), "rb") as fh, mmap.mmap(fh.fileno(), 0, access=mmap.ACCESS_READ) as mm:
            frames = [template(mm, CLOTH, at) for at in TEMPLATES[CLOTH]]
        for i, (V, tris) in enumerate(pieces):
            verts = []
            for x, c in V:
                spot, q = PALETTE[c][2], n[x]
                t = np.array([-q[1], q[0], 0.])
                t = t / np.linalg.norm(t) if np.hypot(t[0], t[1]) > .05 else np.array([1., 0., 0.])
                w = {}
                for a, b in zip(W[x].tolist(), B[x].tolist()):
                    if a > 0:
                        w[names[b]] = w.get(names[b], 0) + a
                verts.append(dict(p=p[x].tolist(), n=q.tolist(), uv=list(spot), t=t.tolist(), uvs={3: spot, 4: (.45, .55), 14: spot, 15: (.5, .5)}, w=list(w.items())))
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
    except BaseException:
        for f in written:
            os.remove(f)
        raise
    name = re.sub(r"[^\w '\-]", "", name, flags=re.UNICODE).strip()[:32] or "My character"
    return dict(ok=True, id=ident, name=name, pieces=made, points=[len(v) for v, _ in pieces], fit=how, colours={PALETTE[k][0]: int(x) for k, x in enumerate(np.bincount(C, minlength=len(PALETTE)))})


if __name__ == "__main__":
    a = sys.argv[1:]
    opt = lambda k, d=None: a[a.index(k) + 1] if k in a else d
    try:
        res = convert(a[0], a[1], opt("--game"), opt("--name", ""))
    except Bad as e:
        res = dict(ok=False, problems=[str(e)])
    print(json.dumps(res))
