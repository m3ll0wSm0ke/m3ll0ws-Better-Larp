"""m3ll0w's Better Larp: takes the title's letters out of the launcher's own artwork (artwork/logo.png, "m3LLOW's Better
Larp Launcher") and writes them as a small TrueType font, so that the title looks the same at every size.

Only the letters that stand in the artwork; capitals and small letters are the same shape.

With --words <lettering.otf>, a few fixed holiday words are added, each drawn once with that lettering and kept as ONE
shape at a private code (WORDS): "Happy New Year", "Merry Christmas!" and the years. They are fixed pictures of whole words, as the title
is, never single letters to type with (owner, 2026-12-23: New Year's in the title's lettering; Pricedown's free
license covers fixed designs, not an alphabet in an app).
Needs Python with Pillow and numpy. Usage: make-title-font.py <logo.png> [--words <lettering.otf>] <out.ttf> [...]
"""
import struct
import sys

import numpy as np
from PIL import Image

EM = 1000  # units per em
CAP = 720  # a letter's height in units
FINE = 8  # the artwork is enlarged this much before its edges are followed
GAP = 12  # pixels between two letters in the artwork
# The letters of the artwork's three lines, from left to right, and the characters each one stands for.
# The fixed words and their private codes: U+E000 "Happy New Year", U+E001 and U+E002 "Merry Christmas!", U+E100 + n the year 2026 + n.
WORDS = [("Happy New Year", 0xE000), ("Merry", 0xE001), ("Christmas!", 0xE002)] + [(str(y), 0xE100 + y - 2026) for y in range(2026, 2051)]
LINES = [["m", "3", "l", "l", "o", "w", "'", "s"], ["b", "e", "t", "t", "e", "r", "l", "a", "r", "p"], ["l", "a", "u", "n", "c", "h", "e", "r"]]


def parts(solid):
    """The separate filled shapes of a mask: a number for each pixel, and how many."""
    left = solid.copy()
    label = np.zeros(solid.shape, np.int32)
    n = 0
    while True:
        rest = np.argwhere(left)
        if not len(rest):
            return label, n
        n += 1
        seen = np.zeros(solid.shape, bool)
        seen[tuple(rest[0])] = True
        while True:
            grown = seen.copy()
            grown[1:] |= seen[:-1]
            grown[:-1] |= seen[1:]
            grown[:, 1:] |= seen[:, :-1]
            grown[:, :-1] |= seen[:, 1:]
            grown &= left
            if (grown == seen).all():
                break
            seen = grown
        label[seen] = n
        left &= ~seen


def letters(art):
    """Every letter of the artwork as (mask, left and foot of its cell in fine pixels, width in pixels, units per fine pixel)."""
    img = np.asarray(Image.open(art).convert('RGBA')).astype(float)
    # White letters and the orange to pink ones are all full in red; their edge and shadow are black.
    ink = img[..., 0] * img[..., 3] / 255
    label, n = parts(ink > 110)
    boxes = []
    for i in range(1, n + 1):
        ys, xs = np.nonzero(label == i)
        if len(ys) > 400:
            boxes.append((i, xs.min(), ys.min(), xs.max() + 1, ys.max() + 1))
    out = {}
    height = None
    for line in range(3):
        lo, hi = line * 238, (line + 1) * 238
        row = sorted((b for b in boxes if lo <= (b[2] + b[4]) / 2 - 18 < hi), key=lambda b: b[1])
        assert len(row) == len(LINES[line]), (line, [b[1:] for b in row])
        # Most letters stand on the line; only the p goes below it.
        foot = int(np.median([b[4] for b in row]))
        height = height or foot - int(np.median([b[2] for b in row]))
        for c, (i, x0, y0, x1, y1) in zip(LINES[line], row):
            if c in out:
                continue
            m = 4
            own = np.where((label[y0 - m:y1 + m, x0 - m:x1 + m] == i) | (label[y0 - m:y1 + m, x0 - m:x1 + m] == 0), ink[y0 - m:y1 + m, x0 - m:x1 + m], 0)
            big = Image.fromarray(own.astype(np.uint8)).resize((own.shape[1] * FINE, own.shape[0] * FINE), Image.BICUBIC)
            out[c] = (np.asarray(big) >= 128, m * FINE, (foot - y0 + m) * FINE, x1 - x0, CAP / height / FINE)
    return out


def words(lettering):
    """Each fixed word as (mask, left and foot in pixels, 0, units per pixel, advance in units)."""
    from PIL import ImageDraw, ImageFont
    f = ImageFont.truetype(lettering, 520)
    top, bottom = f.getbbox("H")[1], f.getbbox("H")[3]
    k = CAP / (bottom - top)
    out = {}
    for text, code in WORDS:
        l, t, r, b = f.getbbox(text)
        m = 8
        img = Image.new('L', (r - l + 2 * m, b - t + 2 * m), 0)
        ImageDraw.Draw(img).text((m - l, m - t), text, font=f, fill=255)
        out[chr(code)] = (np.asarray(img) >= 128, m, m - t + bottom, 0, k, round((r - l) * k + 60))
    return out


def outline(mask):
    """The pixel edges around the filled parts, as closed loops with the filled side on the right (y down)."""
    f = np.pad(mask, 1).astype(np.int8)
    step = {}
    for y, x in zip(*np.nonzero(f)):
        for on, a, b in ((f[y - 1, x], (x, y), (x + 1, y)), (f[y, x + 1], (x + 1, y), (x + 1, y + 1)),
                         (f[y + 1, x], (x + 1, y + 1), (x, y + 1)), (f[y, x - 1], (x, y + 1), (x, y))):
            if not on:
                step.setdefault(a, []).append(b)
    loops = []
    while step:
        start = next(iter(step))
        loop, at = [start], start
        while True:
            to = step[at].pop()
            if not step[at]:
                del step[at]
            if to == start:
                break
            loop.append(to)
            at = to
        loops.append([(x - 1, y - 1) for x, y in loop])
    return loops


def simple(loop, eps=0.9):
    """Douglas-Peucker on a closed loop."""
    pts = np.array(loop, float)
    far = int(np.argmax(((pts - pts[0]) ** 2).sum(1)))

    def run(a):
        if len(a) < 3:
            return a[:-1].tolist()
        d = a[-1] - a[0]
        n = max(np.hypot(*d), 1e-9)
        off = np.abs(d[0] * (a[:, 1] - a[0, 1]) - d[1] * (a[:, 0] - a[0, 0])) / n
        k = int(np.argmax(off))
        return run(a[:k + 1]) + run(a[k:]) if off[k] > eps else a[:1].tolist()
    return run(pts[:far + 1]) + run(np.vstack([pts[far:], pts[:1]]))


def table(tag, data):
    return tag, data + b'\0' * (-len(data) % 4), len(data)


def total(data):
    return sum(struct.unpack(f'>{len(data) // 4}I', data)) & 0xffffffff


def font(art, lettering=None):
    shapes = letters(art)
    if lettering:
        shapes.update(words(lettering))
    order = [None, ' '] + sorted(shapes)
    glyf, loca, hmtx, most_points, most_loops = b'', [0], b'', 0, 0
    for c in order:
        if c is None or c == ' ':
            hmtx += struct.pack('>Hh', 210, 0)
            loca.append(len(glyf))
            continue
        mask, left, foot, width, k = shapes[c][:5]
        loops = [[(round((x - left) * k), round((foot - y) * k)) for x, y in simple(l, 2.2)] for l in outline(mask) if len(l) > 60]
        pts = [p for l in loops for p in l]
        ends = np.cumsum([len(l) for l in loops]) - 1
        xs, ys = [p[0] for p in pts], [p[1] for p in pts]
        body = struct.pack('>hhhhh', len(loops), min(xs), min(ys), max(xs), max(ys))
        body += struct.pack(f'>{len(ends)}HH', *map(int, ends), 0) + b'\1' * len(pts)
        for v in (xs, ys):
            body += struct.pack(f'>{len(v)}h', *(b - a for a, b in zip([0] + v[:-1], v)))
        glyf += body + b'\0' * (-len(body) % 4)
        loca.append(len(glyf))
        advance = shapes[c][5] if len(shapes[c]) > 5 else round((width + GAP) * FINE * k)
        hmtx += struct.pack('>Hh', advance, min(xs))
        most_points, most_loops = max(most_points, len(pts)), max(most_loops, len(loops))
    codes = sorted({(ord(v), i) for i, c in enumerate(order) if c for v in (c, c.upper(), *(["0"] if c == "o" else []))})
    segs = codes + [(0xffff, 0)]
    n = len(segs)
    e = n.bit_length() - 1
    sub = struct.pack('>HHHH', n * 2, 2 << e, e, n * 2 - (2 << e))
    sub += struct.pack(f'>{n}H', *(c for c, _ in segs)) + b'\0\0' + struct.pack(f'>{n}H', *(c for c, _ in segs))
    sub += struct.pack(f'>{n}H', *((i - c) & 0xffff for c, i in segs[:-1]), 1) + b'\0' * (2 * n)
    cmap = struct.pack('>HHHHI', 0, 1, 3, 1, 12) + struct.pack('>HHH', 4, len(sub) + 6, 0) + sub
    names = b''
    text = b''
    for i, s in ((1, 'Better Larp Title'), (2, 'Regular'), (4, 'Better Larp Title'), (0, "From the artwork of m3ll0w's Better Larp")):
        b = s.encode('utf-16-be')
        names += struct.pack('>HHHHHH', 3, 1, 0x409, i, len(b), len(text))
        text += b
    head = struct.pack('>IIIIHHQQhhhhHHhhh', 0x10000, 0x10000, 0, 0x5F0F3CF5, 3, EM, 0, 0, 0, 0, 700, 800, 0, 8, 2, 1, 0)
    # Windows' own text drawing wants these two as well.
    chars = [c for c, _ in codes]
    os2 = struct.pack('>HhHHHhhhhhhhhhhh10sIIII4sHHHhhhHH', 0, 700, 900, 5, 0, 700, 650, 0, 140, 700, 650, 0, 480, 50, 300, 0,
                      b'\0' * 10, 1, 0, 0, 0, b'M3LW', 0x40, min(chars), max(chars), 820, -120, 0, 900, 200)
    post = struct.pack('>IIhhIIIII', 0x30000, 0, -100, 50, 0, 0, 0, 0, 0)
    tables = sorted([
        table(b'OS/2', os2), table(b'post', post),
        table(b'cmap', cmap), table(b'glyf', glyf), table(b'head', head), table(b'hmtx', hmtx),
        table(b'hhea', struct.pack('>IhhhHhhhhhhhhhhhH', 0x10000, 820, -120, 0, 700, 0, 0, 700, 1, 0, 0, 0, 0, 0, 0, 0, len(order))),
        table(b'loca', struct.pack(f'>{len(loca)}I', *loca)),
        table(b'maxp', struct.pack('>IHHHHHHHHHHHHHH', 0x10000, len(order), most_points, most_loops, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0)),
        table(b'name', struct.pack('>HHH', 0, 4, 6 + len(names)) + names + text),
    ])
    n = len(tables)
    e = n.bit_length() - 1
    out = struct.pack('>IHHHH', 0x10000, n, 16 << e, e, n * 16 - (16 << e))
    at, data = 12 + 16 * n, b''
    for tag, d, size in tables:
        out += tag + struct.pack('>III', total(d), at + len(data), size)
        data += d
    return out + data


if __name__ == '__main__':
    args = sys.argv[2:]
    lettering = None
    if args[:1] == ['--words']:
        lettering, args = args[1], args[2:]
    made = font(sys.argv[1], lettering)
    for path in args:
        with open(path, 'wb') as f:
            f.write(made)
        print(path, len(made), 'bytes')
