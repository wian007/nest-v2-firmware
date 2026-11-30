#!/usr/bin/env python3
"""Make the extra fonts of the themes from Google Fonts (github.com/google/fonts, SIL OFL 1.1).

Each font is fetched once into a cache folder, fixed at one weight (variable fonts) and cut down
to the characters the screen shows: Latin with its accents, the digits and signs, the degree
sign. The result is <name>.ttf next to this file, and a line in fonts.txt (the list the theme
maker and the web page read).

    nix shell --impure --expr 'with import <nixpkgs> {}; python3.withPackages (p: [p.fonttools])' \\
        -c python3 make-fonts.py <cache folder>
"""
import io
import os
import sys
import urllib.parse
import urllib.request

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer
from fontTools import subset

BASE = "https://raw.githubusercontent.com/google/fonts/main/ofl/"
# (file here, folder/file at Google Fonts, weight for a variable font or None, kind, name)
# kind: "numbers" = made for the large digits; "text" = for everything else; "art" = artistic
# (sketch, fountain pen, handwriting). All work for both uses.
FONTS = [
    ("orbitron.ttf", "orbitron/Orbitron[wght].ttf", 600, "numbers", "Orbitron"),
    ("rajdhani.ttf", "rajdhani/Rajdhani-SemiBold.ttf", None, "numbers", "Rajdhani"),
    ("oswald.ttf", "oswald/Oswald[wght].ttf", 500, "numbers", "Oswald"),
    ("bebas-neue.ttf", "bebasneue/BebasNeue-Regular.ttf", None, "numbers", "Bebas Neue"),
    ("teko.ttf", "teko/Teko[wght].ttf", 500, "numbers", "Teko"),
    ("chakra-petch.ttf", "chakrapetch/ChakraPetch-SemiBold.ttf", None, "numbers", "Chakra Petch"),
    ("space-grotesk.ttf", "spacegrotesk/SpaceGrotesk[wght].ttf", 600, "numbers", "Space Grotesk"),
    ("exo-2.ttf", "exo2/Exo2[wght].ttf", 600, "numbers", "Exo 2"),
    ("share-tech-mono.ttf", "sharetechmono/ShareTechMono-Regular.ttf", None, "numbers", "Share Tech Mono"),
    ("barlow-condensed.ttf", "barlowcondensed/BarlowCondensed-SemiBold.ttf", None, "numbers", "Barlow Condensed"),
    ("inter.ttf", "inter/Inter[opsz,wght].ttf", 500, "text", "Inter"),
    ("manrope.ttf", "manrope/Manrope[wght].ttf", 600, "text", "Manrope"),
    ("poppins.ttf", "poppins/Poppins-Medium.ttf", None, "text", "Poppins"),
    ("quicksand.ttf", "quicksand/Quicksand[wght].ttf", 600, "text", "Quicksand"),
    ("nunito.ttf", "nunito/Nunito[wght].ttf", 600, "text", "Nunito"),
    ("lexend.ttf", "lexend/Lexend[wght].ttf", 500, "text", "Lexend"),
    ("comfortaa.ttf", "comfortaa/Comfortaa[wght].ttf", 600, "text", "Comfortaa"),
    ("montserrat.ttf", "montserrat/Montserrat[wght].ttf", 500, "text", "Montserrat"),
    # artistic: pencil and sketch, fountain pen and calligraphy, handwriting
    ("cabin-sketch.ttf", "cabinsketch/CabinSketch-Bold.ttf", None, "art", "Cabin Sketch"),
    # (not Fredericka the Great: 452 kB, and on the J49 a frame with it takes half a second more)
    ("architects-daughter.ttf", "architectsdaughter/ArchitectsDaughter-Regular.ttf", None, "art", "Architects Daughter"),
    ("patrick-hand.ttf", "patrickhand/PatrickHand-Regular.ttf", None, "art", "Patrick Hand"),
    ("dancing-script.ttf", "dancingscript/DancingScript[wght].ttf", 600, "art", "Dancing Script"),
    ("great-vibes.ttf", "greatvibes/GreatVibes-Regular.ttf", None, "art", "Great Vibes"),
    ("parisienne.ttf", "parisienne/Parisienne-Regular.ttf", None, "art", "Parisienne"),
    ("caveat.ttf", "caveat/Caveat[wght].ttf", 600, "art", "Caveat"),
    ("gochi-hand.ttf", "gochihand/GochiHand-Regular.ttf", None, "art", "Gochi Hand"),
]
# Latin, Latin-1 and Latin Extended-A; the degree sign, the middle dot, dashes, quotes, the
# bullet, the ellipsis, the arrows
UNICODES = "U+0020-007E,U+00A0-017F,U+2013-2014,U+2018-201E,U+2022,U+2026,U+2190-2193"
# the two fonts that were here first (made by hand, see LICENSES.md)
BUILTIN = [("sora.ttf", "numbers", "Sora (numbers only)"), ("outfit.ttf", "text", "Outfit")]


def fetch(cache, path):
    local = os.path.join(cache, path.replace("/", "__"))
    if not os.path.exists(local):
        with urllib.request.urlopen(BASE + urllib.parse.quote(path)) as r, open(local + ".part", "wb") as f:
            f.write(r.read())
        os.rename(local + ".part", local)
    return local


def main():
    cache = sys.argv[1] if len(sys.argv) > 1 else "/tmp/j49-fonts"
    os.makedirs(cache, exist_ok=True)
    here = os.path.dirname(os.path.abspath(__file__))
    lines = ["# The fonts of the themes: file<TAB>kind<TAB>name. Made by make-fonts.py; see LICENSES.md.\n"]
    for file, kind, name in BUILTIN:
        lines.append(f"{file}\t{kind}\t{name}\n")
    for file, path, weight, kind, name in FONTS:
        font = TTFont(fetch(cache, path))
        if "fvar" in font:
            axes = {a.axisTag: a.defaultValue for a in font["fvar"].axes}
            axes["wght"] = weight
            font = instancer.instantiateVariableFont(font, axes)
        opts = subset.Options()
        opts.layout_features = ["kern", "liga", "tnum", "lnum"]
        opts.hinting = False
        opts.desubroutinize = True
        opts.name_IDs = ["*"]
        opts.notdef_outline = True
        s = subset.Subsetter(opts)
        s.populate(unicodes=subset.parse_unicodes(UNICODES))
        s.subset(font)
        out = io.BytesIO()
        font.save(out)
        with open(os.path.join(here, file), "wb") as f:
            f.write(out.getvalue())
        print(f"{file}: {len(out.getvalue()) // 1024} kB ({name})")
        lines.append(f"{file}\t{kind}\t{name}\n")
    with open(os.path.join(here, "fonts.txt"), "w") as f:
        f.writelines(lines)


if __name__ == "__main__":
    main()
