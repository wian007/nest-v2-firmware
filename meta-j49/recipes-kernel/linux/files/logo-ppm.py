#!/usr/bin/env python3
"""A logo file of tools/logo/make.py ("J49L") as the text PPM the kernel builds its start logo
from:   logo-ppm.py <logo.bin> [<width> <height>] > logo_linux_clut224.ppm
On black. With a width and a height the logo stands in the middle of a picture of that size.
"""
import sys
d = open(sys.argv[1], "rb").read()
assert d[:4] == b"J49L"
w, h = d[4] | d[5] << 8, d[6] | d[7] << 8
pal = [tuple(d[8 + i * 4 + k] * d[8 + i * 4 + 3] // 255 for k in range(3)) for i in range(16)]
px = []
for run in d[72:]:
    px += [pal[run & 15]] * ((run >> 4) + 1)
W, H = (int(sys.argv[2]), int(sys.argv[3])) if len(sys.argv) > 3 else (w, h)
x0, y0 = (W - w) // 2, (H - h) // 2
out = ["P3", "# The J49 logo, from %s" % sys.argv[1].split("/")[-1], "%d %d" % (W, H), "255"]
for y in range(H):
    row = []
    for x in range(W):
        inside = x0 <= x < x0 + w and y0 <= y < y0 + h
        row.append("%d %d %d" % (px[(y - y0) * w + x - x0] if inside else (0, 0, 0)))
    out.append(" ".join(row))
sys.stdout.write("\n".join(out) + "\n")
