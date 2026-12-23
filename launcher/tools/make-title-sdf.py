"""m3ll0w's Better Larp: the title "m3ll0w's Better LARP" as a distance picture, for the glass letters of the launcher.

Each pixel says how far it is from the nearest letter edge (128 on the edge, lower inside, 8 steps a pixel). From the
title font (make-title-font.py). Needs Python with Pillow and numpy. Usage: make-title-sdf.py <font.ttf> <out.png>
"""
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont

EM, PAD, FINE, REACH = 133, 20, 2, 15.9  # texels to the em, empty border, enlargement, farthest distance said
WHOLE, WHITE = "m3ll0w's Better LARP", "m3ll0w's "


def main(font_path, out):
    font = ImageFont.truetype(font_path, EM * FINE)
    wide = font.getlength(WHOLE)
    w, h = round(wide / FINE) + 2 * PAD, 4 * round((EM * 1.02 + 2 * PAD) / 4)
    base = PAD + round(EM * 0.80)
    img = Image.new('L', (w * FINE, h * FINE), 0)
    ImageDraw.Draw(img).text((PAD * FINE, base * FINE), WHOLE, font=font, fill=255, anchor='ls')
    solid = np.asarray(img) >= 128
    reach = int(REACH * FINE) + 1
    far = (reach + 1) ** 2
    near = {True: np.where(solid, 0, far), False: np.where(solid, far, 0)}
    for dy in range(-reach, reach + 1):
        for dx in range(-reach, reach + 1):
            r2 = dx * dx + dy * dy
            if r2 == 0 or r2 > reach * reach:
                continue
            ys, xs = slice(max(dy, 0), h * FINE + min(dy, 0)), slice(max(dx, 0), w * FINE + min(dx, 0))
            yt, xt = slice(max(-dy, 0), h * FINE + min(-dy, 0)), slice(max(-dx, 0), w * FINE + min(-dx, 0))
            for kind, d in near.items():
                np.minimum(d[yt, xt], np.where(solid[ys, xs] == kind, r2, far), out=d[yt, xt])
    d = (np.sqrt(near[True]) - np.sqrt(near[False])) / FINE
    d = d.reshape(h, FINE, w, FINE).mean((1, 3))
    Image.fromarray(np.clip(128 + d * 8, 0, 255).round().astype(np.uint8)).save(out, optimize=True)
    print(f'{out}: {w} x {h}, foot of the letters at {base}, white part {font.getlength(WHITE) / FINE:.1f} wide, whole {wide / FINE:.1f}')


main(*sys.argv[1:])
