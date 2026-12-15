#!/usr/bin/env python3
"""Geologica as Demido's charts carry it (DECISIONS L34): two still weights, Demido's regular (as small text is, 300)
and its semibold (500), cut from the variable files in `files/`, in the scripts a chart uses; and how wide each letter
is, which is what a chart's boxes are measured with.

    python3 brand/fonts/for-charts.py      (needs fonttools and brotli)

Writes core/crates/demido-core/src/charts/geologica-<weight>-<script>.woff2 and widths.txt. A chart is an SVG shown as
a picture, which can load nothing, so the letters go inside it; a still weight is a quarter of the variable font."""
import os
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

HERE = os.path.dirname(os.path.abspath(__file__)); OUT = os.path.join(HERE, "../../core/crates/demido-core/src/charts")
SCRIPTS = ["latin", "latin-ext", "greek", "cyrillic", "cyrillic-ext", "vietnamese"]
WEIGHTS = {"regular": 300, "bold": 500}
widths = {}
for name, weight in WEIGHTS.items():
    for script in SCRIPTS:
        font = TTFont(os.path.join(HERE, f"files/geologica-{script}-full-normal.woff2"))
        font = instancer.instantiateVariableFont(font, {"wght": weight, "CRSV": 0, "SHRP": 0, "slnt": 0})
        for tag in ("DSIG", "STAT", "GDEF"):
            if tag in font and tag != "GDEF": del font[tag]
        em, advance, cmap = font["head"].unitsPerEm, font["hmtx"], font.getBestCmap()
        for code, glyph in cmap.items(): widths.setdefault(code, {}).setdefault(name, round(advance[glyph][0] * 1000 / em))
        font.flavor = "woff2"; path = os.path.join(OUT, f"geologica-{name}-{script}.woff2"); font.save(path)
        print(f"{os.path.basename(path):44} {os.path.getsize(path):6} bytes, {len(cmap)} letters")
with open(os.path.join(OUT, "widths.txt"), "w") as f:
    f.write("# Made by brand/fonts/for-charts.py: a letter's code, its width in thousandths of the size, regular and bold.\n")
    for code in sorted(widths): f.write(f"{code:x} {widths[code]['regular']} {widths[code]['bold']}\n")
print(len(widths), "letters measured")
