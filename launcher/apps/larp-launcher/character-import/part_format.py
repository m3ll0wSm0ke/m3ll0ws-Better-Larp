# Writes a model of our own in the layout of the game's clothing parts (a template part from the player's own game files gives the frame). What it
# makes keeps pieces of the game's files: it stays on this PC, never sent or committed.
import sys, struct, zlib, json, os
import numpy as np
SYS, GPU = 0x50000000, 0x60000000
def joaat(t):
    h = 0
    for c in t.lower().encode():
        h = (h + c) & 0xffffffff; h = (h + (h << 10)) & 0xffffffff; h ^= h >> 6
    h = (h + (h << 3)) & 0xffffffff; h ^= h >> 11; return (h + (h << 15)) & 0xffffffff
def skin_bone(b):
    """The bone a mesh hangs on for a skeleton bone: the game's clothes use the BM_ body bones, SKEL_ only from the wrist on."""
    if not b.startswith('SKEL_'): return b          # face, helper and body bones go in under their own name
    n = b.replace('SKEL_', ''); return b if n.endswith('Hand') or 'Finger' in n else 'BM_' + n.replace('Toe0', 'Toe')
class File:
    def __init__(s, blocks): s.s = bytearray(blocks[0]); s.g = b''.join(blocks[1:])
    def u16(s, o): return struct.unpack_from('<H', s.s, o)[0]
    def u32(s, o): return struct.unpack_from('<I', s.s, o)[0]
    def ln(s, o):
        v = struct.unpack_from('<Q', s.s, o)[0]; return v - SYS if SYS <= v < SYS + len(s.s) else -1
    def geoms(s):
        out = []
        for rec in range(0, len(s.s) - 0xa0, 8):
            d = s.ln(rec)
            if d < 0 or d + 32 > len(s.s) or s.u32(d + 16) != 0x1601 or s.u16(d + 12) != 4: continue
            h = s.ln(rec + 56); i = s.ln(h) if h >= 0 else -1
            if i < 0 or s.u32(i + 16) != 0x1380: continue
            n = s.u32(rec + 0x24); pal = []
            for o in range(0x18, len(s.s) - 8, 8):
                a = s.ln(o)
                if a >= 0 and s.u16(o - 0x14) == n and a + 4 * n <= len(s.s):
                    v = np.frombuffer(bytes(s.s[a:a + 4 * n]), '<u4').astype('i8')
                    if (np.diff(v) > 0).all() and s.ln(o - 0x10) >= 0: pal.append(o)
            out.append(dict(rec=rec, vb=d, h=h, ib=i, n=n, pal=pal))
        for n in {g['n'] for g in out}:                      # meshes with lists of one length: theirs come in the same order
            same = [g for g in out if g['n'] == n]
            for k, g in enumerate(same):
                if len(g['pal']) == len(same): g['pal'] = [g['pal'][k]]
        return out
def slots(v): return sorted(((i, w & 255, (w >> 8) * 2) for i, w in enumerate(struct.unpack_from('<23I', v)) if w), key=lambda c: c[2])
def oct10(n):
    n = n / np.abs(n).sum(1)[:, None]; x, y, z = n.T
    f = z < 0; sx, sy = np.where(x >= 0, 1, -1), np.where(y >= 0, 1, -1)
    x, y = np.where(f, (1 - abs(y)) * sx, x), np.where(f, (1 - abs(x)) * sy, y)
    q = lambda t: np.clip(np.round((t + 1) * 511.5), 0, 1023).astype('<u4')
    return q(x) | (q(y) << 10)
def spin(N, T):
    """The tangent as an angle around the normal (bits 20-29, Duff's frame), as the game stores it beside the normal; bit 31 set."""
    s = np.where(N[:, 2] >= 0, 1., -1.); a = -1 / (s + N[:, 2]); b = N[:, 0] * N[:, 1] * a
    t0 = np.stack([1 + s * N[:, 0] ** 2 * a, s * b, -s * N[:, 0]], 1); b0 = np.stack([b, s + N[:, 1] ** 2 * a, -N[:, 1]], 1)
    g = np.arctan2(-(T * b0).sum(1), (T * t0).sum(1)) % (2 * np.pi); return (np.round(g / (2 * np.pi) * 1024).astype('<u4') % 1024) << 20 | np.uint32(0x80000000)
def packed(T): q = np.clip(np.round((T + 1) * 511.5), 0, 1023).astype('<u4'); return (q[:, 0] | q[:, 1] << 10 | q[:, 2] << 20 | np.uint32(0xC0000000)).astype('<u4')
def tidy(bot, flip):
    """Neighbouring triangles together, points numbered in drawing order and copied for each triangle group: the game draws a
    point wrong when a group takes it from an earlier one (seen in game; its own parts share next to none)."""
    V, out, m, k = [], [], {}, 0
    for t in sorted(bot['tris'], key=lambda t: (min(t), sorted(t))):
        if k >= 120 or len(m) + sum(x not in m for x in set(t)) > 120: m, k = {}, 0
        for x in t[::-1] if flip else t:
            if x not in m: m[x] = len(V); V.append(bot['verts'][x])
        out.append([m[x] for x in t]); k += 1
    return dict(bot, verts=V, tris=out)
def build(blocks, bot, flip):
    bot = dict(bot, verts=[dict(v, w=[(skin_bone(b), w) for b, w in v['w']]) for v in bot['verts']])
    f = File(blocks); gs = f.geoms(); assert gs and all(len(g['pal']) == 1 for g in gs), [len(g['pal']) for g in gs]
    P = np.array([v['p'] for v in bot['verts']], 'f8'); N = np.array([v['n'] for v in bot['verts']], 'f8'); U = np.array([v['uv'] for v in bot['verts']], 'f4'); n = len(P)
    bones = sorted({b for v in bot['verts'] for b, _ in v['w']}, key=joaat)
    # optional: 't' = direction of growing u along the cloth (point by point), 'uvs' = {slot: (u, v)} for texture layers of their own
    TG = np.array([v['t'] for v in bot['verts']], 'f8') if 't' in bot['verts'][0] else None; SETS = {k: np.array([v['uvs'][k] for v in bot['verts']], 'f8') for k in bot['verts'][0].get('uvs', {})}
    if TG is not None: TG -= N * (TG * N).sum(1)[:, None]; TG /= np.maximum(np.linalg.norm(TG, axis=1), 1e-9)[:, None]
    # vertices
    g0 = gs[0]; at = struct.unpack_from('<Q', f.s, g0['vb'] + 24)[0] - GPU; old = f.g[at:at + f.u32(g0['vb'] + 8) * 4]; S = slots(old)
    assert S[0][:2] == (0, 0x42), S[0]
    lo, hi = P.min(0) - .001, P.max(0) + .001; raw, rl, rh = P[:, [2, 0, 1]], lo[[2, 0, 1]], hi[[2, 0, 1]]
    sc = (rh - rl) / np.array([2. ** 24 - 1, 2. ** 24 - 1, 65535.]); q = np.round((raw - rl) / sc).astype('u4')
    pos = np.zeros((n, 8), 'u1'); pos[:, 0], pos[:, 1] = q[:, 0] & 255, q[:, 1] & 255
    pos[:, 2:].reshape(n, 6)[:] = np.stack([q[:, 0] >> 8, q[:, 1] >> 8, q[:, 2]], 1).astype('<u2').view('u1').reshape(n, 6)
    W, B = np.zeros((n, 4), 'u1'), np.zeros((n, 4), 'u1')
    for i, v in enumerate(bot['verts']):
        w = sorted(v['w'], key=lambda c: -c[1])[:4]; t = sum(c[1] for c in w); k = [int(round(255 * c[1] / t)) for c in w]; k[0] += 255 - sum(k)
        for j, (b, _) in enumerate(w): W[i, j], B[i, j] = k[j], bones.index(b)
    head = bytearray(old[:128]); body = b''; off = 128; no = (S[1][2] - 128) // 8
    width = {c[0]: (e - c[2]) // no for c, e in zip(S, [c[2] for c in S[1:]] + [len(old)])}
    for i, t, o in S:
        st = width[i]; first = np.frombuffer(old[o:o + st], 'u1')
        assert {0: 8, 2: 4, 6: 4, 8: 16 if t == 0x8c else 4}.get(i, st) == st, ('width', i, hex(t), st)
        if i == 0: a = pos
        elif i == 2: a = (oct10(N) | (spin(N, TG) if TG is not None else struct.unpack('<I', first.tobytes())[0] & 0xFFF00000)).astype('<u4').view('u1').reshape(n, 4)
        elif i in (11, 19) and TG is not None and t == 0x27: a = packed(TG).view('u1').reshape(n, 4)
        elif i in SETS and t == 0x42 and st == 8: a = SETS[i].astype('<f4').view('u1').reshape(n, 8)
        elif i in SETS and t == 0x28 and st == 4: a = np.round(SETS[i] * 8191).clip(-32767, 32767).astype('<i2').view('u1').reshape(n, 4)
        elif i == 6: a = W
        elif i == 8: a = B.astype('<u4').view('u1').reshape(n, 16) if t == 0x8c else B     # 0x8c: four 32-bit indices
        elif i in (7, 9): a = np.zeros((n, st), 'u1')
        elif i == 17: a = np.tile(np.frombuffer(bytes(2) + b'\x80' * (st - 2), 'u1'), (n, 1))     # joint-bending correction (half-float scale, then signed steps around 0x80): none
        elif t == 0x26 and i in (1, 12, 13) and 'c' in bot['verts'][0]:                 # per-point settings; -1 keeps the original's first value
            a = np.array([v['c'].get(i, [-1] * 4) for v in bot['verts']]); a = np.where(a < 0, first, a).astype('u1')
        elif t == 0x42 and st == 8: a = U.astype('<f4').view('u1').reshape(n, 8)
        elif t == 0x28 and st == 4: a = np.round(U * 8191).astype('<i2').view('u1').reshape(n, 4)
        else: a = np.tile(first, (n, 1))
        struct.pack_into('<I', head, 4 * i, t | (off // 2) << 8); body += a.tobytes(); off += st * n
    # the record points to its own layout table: words 0-51 where each channel starts (the positions' start = not there),
    # 52-77 widths and kinds, 78 the number of points << 10 | flags. Left alone, the game reads weights and bones from old places.
    moved = {o: (struct.unpack_from('<I', head, 4 * i)[0] >> 8) * 2 for i, _, o in S}; t88 = f.ln(g0['rec'] + 0x88)
    old88 = [f.u32(t88 + 4 * k) for k in range(80)]; assert old88[78] >> 10 == no, ('point count', old88[78] >> 10, no)
    assert set(old88[:52]) == set(moved), 'channel starts differ from the header'
    struct.pack_into('<52I', f.s, t88, *(moved[x] for x in old88[:52])); struct.pack_into('<I', f.s, t88 + 312, n << 10 | old88[78] & 1023)
    struct.pack_into('<3fI3f', head, 96, *rl, 1, *sc); vb = bytes(head) + body
    # triangles, in groups of at most 120 with at most 120 vertices each
    G, cur, m = [], [], {}
    for t in bot['tris']:
        t = t[::-1] if flip else t
        if len(cur) >= 120 or len(m) + sum(x not in m for x in set(t)) > 120: G.append((cur, m)); cur, m = [], {}
        cur.append([m.setdefault(x, len(m)) for x in t])
    G.append((cur, m)); hd, tw, rm = b'', [], []
    assert [x for _, m in G for x in m] == list(range(n)), 'points must run 0, 1, 2 ... in drawing order: use tidy()'
    # group record: points-1 | triangles-1 << 7 (a wrong count loses the group's last triangles), radius, first point, first triangle, centre in 1/16 m (0x800 = 0), facing cone (0 = none)
    for k, (c, m) in enumerate(G):
        hd += struct.pack('<HeHHQ', len(m) - 1 | len(c) - 1 << 7, 2., len(rm), len(tw), 0x800 | 0x800 << 12 | 0x800 << 32); tw += [a | b << 7 | d << 14 | k << 21 for a, b, d in c]; rm += list(m)
    ib = struct.pack('<HHII', len(G), 0x8000, len(tw), len(rm)) + hd + np.array(tw, '<u4').tobytes() + np.array(rm, '<u2').tobytes()
    pad = lambda b: b + bytes(-len(b) % 16); vb, ib = pad(vb), pad(ib)
    # the part's other meshes stay, with every triangle folded to a point
    g = bytearray(f.g)
    for x in gs[1:]:
        a = struct.unpack_from('<Q', f.s, x['ib'] + 24)[0] - GPU; c, _, t, _ = struct.unpack_from('<HHII', g, a); a += 12 + 16 * c
        g[a:a + 4 * t] = (np.frombuffer(bytes(g[a:a + 4 * t]), '<u4') & 0xFFE00000).astype('<u4').tobytes()
    if len(gs) == 1: g = bytearray()
    g = pad(bytes(g)); vo = len(g); g += vb; io = len(g); g += ib
    g += bytes(-len(g) % 0x10000)          # whole 64 KB blocks and the rest load at two addresses: no rest, so no mesh lies across them
    s = f.s
    struct.pack_into('<I', s, g0['vb'] + 8, len(vb) // 4); struct.pack_into('<Q', s, g0['vb'] + 24, GPU + vo)
    struct.pack_into('<I', s, g0['ib'] + 8, len(ib) // 4); struct.pack_into('<Q', s, g0['ib'] + 24, GPU + io)
    struct.pack_into('<Q', s, g0['h'] + 8, len(G) | len(tw) << 16 | len(rm) << 40)
    o = g0['pal'][0]; box = f.ln(o - 0x10)
    struct.pack_into('<8f', s, box, *lo, lo[0], *hi, hi[0])
    s += bytes(-len(s) % 16); struct.pack_into('<Q', s, o, SYS + len(s)); struct.pack_into('<H', s, o - 0x14, len(bones)); struct.pack_into('<I', s, g0['rec'] + 0x24, len(bones)); s[o + 8] = len(bones)     # the count is kept three times
    k = struct.unpack_from('<Q', s, g0['rec'] + 0x28)[0]; struct.pack_into('<Q', s, g0['rec'] + 0x28, (k ^ 0x5A17B07C4A6E1D35) or 1)
    s += np.array([joaat(b) for b in bones], '<u4').tobytes(); s += bytes(-len(s) % 16)
    d = f.ln(f.ln(0x30)); up = np.array([0, 0, 1.]); c = (lo + hi) / 2 + up                      # whole-model bounds are measured from the ground
    struct.pack_into('<4f', s, d + 0x20, *c, float(np.linalg.norm(hi - lo) / 2)); struct.pack_into('<3f', s, d + 0x30, *(lo + up)); struct.pack_into('<3f', s, d + 0x40, *(hi + up))
    return bytes(s), bytes(g)
def pack(s, g):
    # Second word: version byte (low nibbles of both sizes), then the packing in bits 8-12, where 0x1F says "not packed"
    # (game 0x1400F639C). So the pages follow as they are: a packed file under 0x1F is copied in as is and stops the game.
    assert len(s) < 0x10000 and len(s) % 16 == 0 == len(g) % 16
    return struct.pack('<4sIII', b'RSC8', 0x1FB1, len(s) | 0xB, len(g) | 1) + s + g
def unpack(b):
    n = struct.unpack_from('<I', b, 8)[0] & 0x7FFFFFF0; return [b[16:16 + n], b[16 + n:]]
def decode(s, g):
    """First mesh back to positions, normals and triangles, the way the menu's reader does it."""
    f = File([s, g]); x = f.geoms()[0]; a = struct.unpack_from('<Q', f.s, x['vb'] + 24)[0] - GPU; v = g[a:a + f.u32(x['vb'] + 8) * 4]; S = {i: o for i, _, o in slots(v)}
    n = (S[2] - 128) // 8; h = np.frombuffer(v, '<u2', n * 4, 128).reshape(n, 4).astype('f8'); y = np.frombuffer(v, 'u1', n * 8, 128).reshape(n, 8)
    r = np.stack([h[:, 1] * 256 + y[:, 0], h[:, 2] * 256 + y[:, 1], h[:, 3]], 1) * np.frombuffer(v, '<f4', 3, 112) + np.frombuffer(v, '<f4', 3, 96); p = r[:, [1, 2, 0]]
    q = np.frombuffer(v, '<u4', n, S[2]); nx, ny = (q & 1023) / 511.5 - 1, ((q >> 10) & 1023) / 511.5 - 1; nz = 1 - abs(nx) - abs(ny); k = np.maximum(-nz, 0)
    N = np.stack([nx - np.copysign(k, nx), ny - np.copysign(k, ny), nz], 1); N /= np.linalg.norm(N, axis=1)[:, None]
    a = struct.unpack_from('<Q', f.s, x['ib'] + 24)[0] - GPU; c, _, t, m = struct.unpack_from('<HHII', g, a); H = np.frombuffer(g, '<u2', c * 8, a + 12).reshape(c, 8)[:, 2].astype(int)
    w = np.frombuffer(g, '<u4', t, a + 12 + 16 * c); rm = np.frombuffer(g, '<u2', m, a + 12 + 16 * c + 4 * t); T = rm[np.stack([(w >> 7 * j) & 127 for j in range(3)], 1) + H[w >> 21][:, None]]
    return p, N, T
def facing(p, N, T):
    c = np.cross(p[T[:, 1]] - p[T[:, 0]], p[T[:, 2]] - p[T[:, 0]]); return float(((c * N[T].mean(1)).sum(1) > 0).mean())
