#!/usr/bin/env python3
"""Make the J49 logo files from the three drawings.

    make.py <plain.jpeg> <wrench.jpeg> <stethoscope.jpeg>

Writes, next to this script: j49.png, j49-install.png, j49-rescue.png (to look at), and
  ../dfu-install/nandio/logo.h        the wrench and the stethoscope, for the installer screen
  ../j49-screen-slint/src/logo.bin    the plain one, for the start screen
  ../../meta-j49/recipes-kernel/linux/files/j49-logo.bin   the plain one, for our kernel
  ../dfu-install/installer/logo-install.bin   the wrench, for the service kernel of the installer
The small format ("J49L"): width, height (u16 LE), 16 colours RGBA, then one byte per run:
high four bits = length - 1, low four bits = colour. Colour 0 is see-through.
Needs Pillow.
"""
import sys, os, struct
from PIL import Image
HERE = os.path.dirname(os.path.abspath(__file__))
BG = (20, 20, 20)
INK = [(176, 176, 178), (255, 204, 0)]          # the lines, the yellow
CX, TOP, BOT, SRC = 965, 380, 1480, 1932        # the house stands at x = CX in a 1932 wide drawing

def cut(path, half, width):
    im = Image.open(path).convert("RGB")
    k = im.width / SRC
    im = im.crop((int((CX - half) * k), int(TOP * k), int((CX + half) * k), int(BOT * k)))
    h = round(width * im.height / im.width)
    return im.resize((width, h), Image.LANCZOS)

def rgba(im):
    """Each pixel = the paper with one ink over it: find the ink and how much of it."""
    out = Image.new("RGBA", im.size)
    px, po = im.load(), out.load()
    for y in range(im.height):
        for x in range(im.width):
            p = px[x, y]; best = None
            for c in INK:
                d = [c[i] - BG[i] for i in range(3)]
                a = sum((p[i] - BG[i]) * d[i] for i in range(3)) / sum(v * v for v in d)
                a = max(0.0, min(1.0, a))
                err = sum((BG[i] + a * d[i] - p[i]) ** 2 for i in range(3))
                if best is None or err < best[0]: best = (err, c, a)
            _, c, a = best
            a = 0 if a < 0.06 else a
            po[x, y] = (c[0], c[1], c[2], round(a * 255))
    return out

def pack(im):
    """16 colours: see-through, then seven strengths of each ink."""
    pal = [(0, 0, 0, 0)]
    for c in INK:
        for s in range(1, 8): pal.append((c[0], c[1], c[2], round(255 * s / 7)))
    pal.append(pal[-1])
    idx = []
    px = im.load()
    for r, g, b, a in (px[x, y] for y in range(im.height) for x in range(im.width)):
        s = round(a / 255 * 7)
        idx.append(0 if s == 0 else 1 + (0 if (r, g, b) == INK[0] else 7) + s - 1)
    runs = bytearray(); i = 0
    while i < len(idx):
        n = 1
        while n < 16 and i + n < len(idx) and idx[i + n] == idx[i]: n += 1
        runs.append((n - 1) << 4 | idx[i]); i += n
    return b"J49L" + struct.pack("<HH", im.width, im.height) + b"".join(bytes(c) for c in pal) + bytes(runs)

def c_array(name, data):
    rows = [", ".join(str(b) for b in data[i:i + 24]) for i in range(0, len(data), 24)]
    return "static const unsigned char %s[%d] = {\n    %s\n};\n" % (name, len(data), ",\n    ".join(rows))

plain, wrench, steth = sys.argv[1:4]
for src, name, half in ((plain, "j49", 560), (wrench, "j49-install", 720), (steth, "j49-rescue", 720)):
    big = rgba(cut(src, half, 480 if half == 560 else 616))
    on = Image.new("RGBA", big.size, (10, 12, 16, 255)); on.alpha_composite(big)
    on.convert("RGB").save(os.path.join(HERE, name + ".png"), optimize=True)
live = pack(rgba(cut(plain, 560, 208)))
open(os.path.join(HERE, "../j49-screen-slint/src/logo.bin"), "wb").write(live)
# the start logo of the two kernels (logo-ppm.py makes the PPM when the kernel is built)
open(os.path.join(HERE, "../../meta-j49/recipes-kernel/linux/files/j49-logo.bin"), "wb").write(live)
open(os.path.join(HERE, "../dfu-install/installer/logo-install.bin"), "wb").write(pack(rgba(cut(wrench, 720, 250))))
h = "/* Made by tools/logo/make.py from the drawings of the logo. Do not edit. */\n"
for src, name in ((wrench, "logo_install"), (steth, "logo_rescue")):
    d = pack(rgba(cut(src, 720, 170)))
    h += c_array(name, d)
    print(name, len(d), "bytes")
open(os.path.join(HERE, "../dfu-install/nandio/logo.h"), "w").write(h)
print("live", len(live), "bytes")
