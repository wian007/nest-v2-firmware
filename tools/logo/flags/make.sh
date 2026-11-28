#!/usr/bin/env bash
# The flags of the language question as raw pictures for the screen app:
#   tools/logo/flags/make.sh     (needs rsvg-convert and python3 with Pillow)
# <code>.svg (the waved flags of Noto Emoji, public domain, see LICENSE; en = the United
# Kingdom) -> ../../j49-screen-slint/src/flag-<code>.rgba: width and height (u16 LE), then
# RGBA. A language without a flag here shows its code as letters.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
for svg in "$HERE"/*.svg; do
    code=$(basename "$svg" .svg)
    rsvg-convert -w 112 "$svg" -o "/tmp/flag-$code.png"
    python3 -I - "/tmp/flag-$code.png" "$HERE/../../j49-screen-slint/src/flag-$code.rgba" <<'PY'
import sys, struct
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGBA")
im = im.crop(im.getbbox())
open(sys.argv[2], "wb").write(struct.pack("<HH", *im.size) + im.tobytes())
print(sys.argv[2].split("/")[-1], im.size)
PY
done
