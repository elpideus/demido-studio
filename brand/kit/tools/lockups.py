#!/usr/bin/env python3
"""The lockups as files, with the letters outlined (DECISIONS A20, A21).

The mark beside (or above) the name, set as the kit page sets it (`kit/css/sections/20-logo.css`): the mark 1.7 times
the cap height, the gap 0.45 of the mark, "Demido" in the semibold weight (450) and "Studio" in the regular (250), at
-0.02 em. The letters are Geologica's own outlines at those weights, shaped by HarfBuzz with the font's kerning, so the
files look the same wherever they are opened, with or without the font.

Three lockups (beside, stacked, and the small one with the small cut of the mark and "Demido" alone, for a mark of 16
to 39 px), each in three colours: currentColor (one flat colour, as the symbol files), white with "Studio" in the dark
theme's secondary grey, and black with the light theme's.

Needs HarfBuzz's own Python binding and fontTools (`pip install uharfbuzz fonttools brotli`); not part of the usual
build, since the files change only when the mark or the type does.

    python3 brand/kit/tools/lockups.py
"""
import io
import math
import re
import sys
from pathlib import Path

import uharfbuzz as hb
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

BRAND = Path(__file__).resolve().parents[2]
FONT = BRAND / "fonts" / "files" / "geologica-latin-full-normal.woff2"
LOGO = BRAND / "logo"

# The kit's rules (20-logo.css), in units where the cap height is 100.
CAP = 100.0
SIZE = CAP / 0.72  # font-size: calc(var(--_cap) / 0.72)
TRACKING = -0.02  # letter-spacing: -0.02em
SEMIBOLD, REGULAR = 450, 250  # tokens: font.weight.semibold, font.weight.regular
MARK = 1.7 * CAP  # the mark's box, beside the name
GAP = 0.45 * MARK
# Stacked: a 3.5rem mark over a 1rem cap, 12px between (--d-space-12), in the same units.
STACK_MARK = 3.5 * CAP
STACK_GAP = 12 / 16 * CAP

# Pure white and black, as the symbol files; "Studio" in the themes' secondary text (tokens: color.text.secondary).
def grey(lightness: float) -> str:
    """An achromatic OKLCH lightness as sRGB hex: linear light is L cubed."""
    linear = lightness**3
    srgb = 12.92 * linear if linear <= 0.0031308 else 1.055 * linear ** (1 / 2.4) - 0.055
    v = round(srgb * 255)
    return f"#{v:02X}{v:02X}{v:02X}"


COLOURS = {
    "": ("currentColor", "currentColor"),
    "-white": ("#FFFFFF", grey(0.786)),
    "-black": ("#000000", grey(0.409)),
}


def font_bytes() -> bytes:
    font = TTFont(FONT)
    font.flavor = None
    out = io.BytesIO()
    font.save(out)
    return out.getvalue()


BLOB = hb.Blob(font_bytes())
FACE = hb.Face(BLOB)
UPEM = FACE.upem
SCALE = SIZE / UPEM
METRICS = TTFont(FONT)
CAP_HEIGHT = METRICS["OS/2"].sCapHeight


def run(text: str, weight: int, x: float, baseline: float) -> tuple[str, float, tuple[float, float, float, float] | None]:
    """A word shaped and drawn at `x` on `baseline`: its path, where the pen ends, and its ink's bounds."""
    font = hb.Font(FACE)
    font.set_variations({"wght": weight, "CRSV": 0, "SHRP": 0, "slnt": 0})
    buf = hb.Buffer()
    buf.add_str(text)
    buf.guess_segment_properties()
    hb.shape(font, buf, {})
    svg, bounds = SVGPathPen(None), BoundsPen(None)
    pen_x = x
    for info, pos in zip(buf.glyph_infos, buf.glyph_positions):
        # Font units to ours, y up to y down, at the pen.
        at = (SCALE, 0, 0, -SCALE, pen_x + pos.x_offset * SCALE, baseline - pos.y_offset * SCALE)
        for pen in (svg, bounds):
            font.draw_glyph_with_pen(info.codepoint, TransformPen(pen, at))
        pen_x += pos.x_advance * SCALE + TRACKING * SIZE
    return svg.getCommands(), pen_x, bounds.bounds


def symbol(small: bool) -> tuple[str, str]:
    """The mark's strokes, from its own file, and its default stroke width: drawn in a 256 box."""
    text = (LOGO / ("demido-symbol-small.svg" if small else "demido-symbol.svg")).read_text()
    group = re.search(r'<g id="symbol[^"]*" stroke="currentColor" stroke-width="([\d.]+)">(.*?)</g>', text, re.S)
    if not group:
        sys.exit("The symbol's file is not as expected: its strokes are in <g id=\"symbol\" stroke=\"currentColor\" …>.")
    return group.group(2).strip(), group.group(1)


def mark_ink(left: float, top: float, size: float, small: bool) -> tuple[float, float, float, float]:
    """The circle's outer edge is the mark's ink: its radius plus half its stroke, in the 256 box."""
    radius = (114 + 24 / 2) if small else (118.28 + 15.44 / 2)
    k = size / 256
    cx, cy = left + 128 * k, top + 128 * k
    return cx - radius * k, cy - radius * k, cx + radius * k, cy + radius * k


def lockup(kind: str) -> dict:
    small = kind == "small"
    words = [("Demido", SEMIBOLD)] if small else [("Demido ", SEMIBOLD), ("Studio", REGULAR)]
    if kind == "stacked":
        mark_left, mark_top, mark_size = 0.0, 0.0, STACK_MARK
        # The name's line box starts the gap below the mark; its baseline sits as a browser sets one line at
        # line-height 1: half the leading, then the ascent.
        hhea = METRICS["hhea"]
        content = (hhea.ascent - hhea.descent) * SCALE
        baseline = mark_size + STACK_GAP + (SIZE - content) / 2 + hhea.ascent * SCALE
        x = 0.0
    else:
        mark_left, mark_top, mark_size = 0.0, 0.0, MARK
        # Beside: the caps centred on the mark (the kit centres the line box, which sits within a unit of this).
        baseline = MARK / 2 + CAP_HEIGHT * SCALE / 2
        x = MARK + GAP
    paths, inks = [], [mark_ink(mark_left, mark_top, mark_size, small)]
    for text, weight in words:
        d, x, ink = run(text, weight, x, baseline)
        if text.strip():
            paths.append(d)
        if ink:
            inks.append(ink)
    left, top = min(i[0] for i in inks), min(i[1] for i in inks)
    right, bottom = max(i[2] for i in inks), max(i[3] for i in inks)
    return {"small": small, "mark": (mark_left, mark_top, mark_size), "paths": paths, "box": (left, top, right - left, bottom - top)}


def svg(kind: str, drawn: dict, colours: tuple[str, str], suffix: str) -> str:
    strokes, width = symbol(drawn["small"])
    left, top, w, h = drawn["box"]
    mx, my, ms = drawn["mark"]
    k = ms / 256
    name = "Demido" if drawn["small"] else "Demido Studio"
    ident = f"demido-lockup{'-' + kind if kind != 'beside' else ''}{suffix}-title"
    # Drawn at the kit's size: a 24 px cap beside, a 16 px cap stacked, an 11 px cap small.
    px = {"beside": 24, "stacked": 16, "small": 11}[kind] / CAP
    f = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")
    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{f(left)} {f(top)} {f(w)} {f(h)}" width="{f(w * px)}" height="{f(h * px)}" fill="none" role="img" aria-labelledby="{ident}">',
        f'  <title id="{ident}">{name}</title>',
        f'  <g class="symbol" transform="translate({f(mx)} {f(my)}) scale({k:.6f})" stroke="{colours[0]}" stroke-width="{width}">',
        # The eyes are filled with the mark's colour, inside the group: given it too.
        *("    " + line.strip().replace("currentColor", colours[0]) for line in strokes.splitlines() if line.strip()),
        "  </g>",
        f'  <path class="demido" fill="{colours[0]}" d="{drawn["paths"][0]}"/>',
    ]
    if len(drawn["paths"]) > 1:
        lines.append(f'  <path class="studio" fill="{colours[1]}" d="{drawn["paths"][1]}"/>')
    lines.append("</svg>")
    return "\n".join(lines) + "\n"


def rounded(d: str) -> str:
    """Two decimals are finer than any screen or press needs."""
    return re.sub(r"-?\d+\.\d+", lambda m: f"{float(m.group()):.2f}".rstrip("0").rstrip("."), d)


def main() -> None:
    for kind in ("beside", "stacked", "small"):
        drawn = lockup(kind)
        drawn["paths"] = [rounded(d) for d in drawn["paths"]]
        for suffix, colours in COLOURS.items():
            name = f"demido-lockup{'-' + kind if kind != 'beside' else ''}{suffix}.svg"
            (LOGO / name).write_text(svg(kind, drawn, colours, suffix))
            print(f"{name}: {drawn['box'][2]:.0f} × {drawn['box'][3]:.0f}")


if __name__ == "__main__":
    main()
