"""test_colours.py : the colour choice on made-up models; no game and no Blender needed (run with a Python that has numpy)."""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np
import convert_character as c


def sheet(n):  # n x n squares, two triangles each
    P = np.array([(x, y, 0) for y in range(n + 1) for x in range(n + 1)], "f4")
    T = np.array([t for y in range(n) for x in range(n) for a in [y * (n + 1) + x] for t in ((a, a + 1, a + n + 2), (a, a + n + 2, a + n + 1))])
    return dict(P=P, T=T, M=np.zeros(len(T), "u1"), RGB=np.full((len(T), 3), .02, "f4"))


z = sheet(8)
z["RGB"][60] = .8  # one triangle alone
z["RGB"][20:22] = .8  # a square of two
rgb, n = c.without_specks(z)
assert n == 1 and np.allclose(rgb[60], .02) and np.allclose(rgb[20:22], .8), "one alone goes, two together stay"
rng = np.random.default_rng(1)
rows = rng.random((256, 3))
rows[200:] = (1, 0, 1)
seen = {"a": (c.see(rows), np.arange(256) >= 200), "b": (c.see(rows * .3), np.zeros(256, bool))}
want = rng.integers(0, 200, 12)
z["RGB"] = rows[want][np.arange(len(z["T"])) % 12]
C, name, picks, miss = c.colours(z, np.ones(len(z["T"])), seen, 21)
assert name == "a" and set(picks) == set(want.tolist()) and miss < .01, (name, picks, want, miss)
assert np.array_equal(np.array(picks)[C], want[np.arange(len(C)) % 12]), "every triangle its own colour"
C, name, picks, miss = c.colours(z, np.ones(len(z["T"])), seen, 6)
assert len(picks) <= 6 and max(picks) < 200
where = c.by_threes(z["T"], C, len(picks), np.ones(len(C)))
assert sorted(where) == list(range(len(picks))) and len(set(where.values())) == len(picks) and max(a for _, a in where.values()) <= 2
print("all passed")
