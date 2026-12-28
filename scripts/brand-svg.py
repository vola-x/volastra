"""Writes the products' SVGs (the app's and the PDM's, by code name) (the logo canvas, round 5) with every colour resolved: `python3 scripts/brand-svg.py`
into brand/svg, then `scripts/render-brand.sh` for the PNGs, the
Linux icon theme and the Windows icon. Standard library only."""
import os
import re
import sys


def names():
    """The products' names where a person reads them (an SVG's label), from
    crates/cad-brand's `app!` and `pdm!`, their one place;
    the files keep the code names."""
    path = os.path.join(os.path.dirname(__file__), "..", "crates", "cad-brand", "src", "lib.rs")
    lib = open(path).read()
    found = {}
    for key in ("app", "pdm"):
        m = re.search(r'macro_rules! %s \{\s*\(\) => \{\s*"([^"]+)"' % key, lib)
        if not m:
            raise SystemExit("no %s name in %s" % (key, path))
        found[key] = m.group(1)
    return found


NAME = names()
LABEL = {"cad": NAME["app"], "pdm": NAME["pdm"]}
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "..", "brand", "svg")
SQ = "M368 0H656C960 0 1024 64 1024 368V656C1024 960 960 1024 656 1024H368C64 1024 0 960 0 656V368C0 64 64 0 368 0Z"

PAL = {
    "default": dict(g1="#F4EFE7", g2="#DCD2C3", ink="#30323F", acc="#B5532F", hl=0.8, noise=0.1),
    "dark": dict(g1="#30323D", g2="#1A1B22", ink="#EEE8DE", acc="#DA7550", hl=0.25, noise=0.08),
}
PAN = {
    "default": dict(g1="#3A3D50", g2="#1F212B", ink="#F1ECE3", acc="#D2A462", hl=0.4, noise=0.08),
    "dark": dict(g1="#26282F", g2="#121318", ink="#E2DCD1", acc="#C69957", hl=0.2, noise=0.07),
}
BARE = {
    "cad": {"ink": dict(ink="#30323F", acc="#B5532F"), "light": dict(ink="#EEE8DE", acc="#DA7550")},
    "pdm": {"ink": dict(ink="#30323F", acc="#A87E3E"), "light": dict(ink="#EEE8DE", acc="#D2A462")},
}


def capital(ink, acc, small, tile):
    # In the tile the mark is drawn at 106 %, its stroke lowered to keep the
    # same weight; the shaft is cut short of the round 5 canvas (800, 690)
    # so the taller-than-wide mark fills the tile without crowding it.
    sw = (64 if small else 44) if tile else (68 if small else 44)
    slab = "M232 280H792" if small else "M232 300H792"
    dy, dr = (200, 28) if small else (215, 26)
    fit = "translate(512 512) scale(1.06) translate(-512 -505)" if tile else "translate(0 7)"
    return f"""<g transform="{fit}">
<g fill="none" stroke="{ink}" stroke-width="{sw}" stroke-linecap="round" stroke-linejoin="round">
<path d="{slab}"/>
<path d="M282 380H742"/>
<path d="M282 380A60 60 0 0 1 342 440V800M742 380A60 60 0 0 0 682 440V800"/>
<path d="M412 380A50 50 0 0 1 462 430V690M512 380A50 50 0 0 0 462 430M512 380A50 50 0 0 1 562 430V690M612 380A50 50 0 0 0 562 430"/>
</g>
<circle cx="512" cy="{dy}" r="{dr}" fill="{acc}"/>
</g>"""


def oculus(ink, acc, small):
    sw = 68 if small else 44
    if small:
        rings = '<circle cx="512" cy="512" r="250" stroke-dasharray="30 166.35" stroke-dashoffset="15"/>'
    else:
        rings = """<circle cx="512" cy="512" r="280" stroke-dasharray="46 100.6" stroke-dashoffset="23"/>
<circle cx="512" cy="512" r="195" stroke-dasharray="18 84.1" stroke-dashoffset="9"/>
<circle cx="512" cy="512" r="112" stroke-dasharray="0.1 58.54" stroke-dashoffset="0.05"/>"""
    return f"""<g fill="none" stroke="{ink}" stroke-width="{sw}" stroke-linecap="round">
<circle cx="512" cy="512" r="360"/>
<g transform="rotate(-90 512 512)">
{rings}
</g>
</g>
<circle cx="512" cy="512" r="{64 if small else 48}" fill="{acc}"/>"""


def tile(p, mark, pre):
    return f"""<defs>
<linearGradient id="{pre}g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="1024"><stop offset="0" stop-color="{p['g1']}"/><stop offset="1" stop-color="{p['g2']}"/></linearGradient>
<linearGradient id="{pre}h" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FFFFFF" stop-opacity="0.9"/><stop offset="0.3" stop-color="#FFFFFF" stop-opacity="0"/></linearGradient>
<clipPath id="{pre}c"><path d="{SQ}"/></clipPath>
<filter id="{pre}f" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="12" stdDeviation="12" flood-color="#000000" flood-opacity="0.22"/></filter>
<filter id="{pre}n" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="0.9" numOctaves="2" stitchTiles="stitch"/><feColorMatrix type="saturate" values="0"/></filter>
</defs>
<g clip-path="url(#{pre}c)">
<path d="{SQ}" fill="url(#{pre}g)"/>
<rect width="1024" height="1024" filter="url(#{pre}n)" opacity="{p['noise']}"/>
</g>
<g filter="url(#{pre}f)">
{mark}
</g>
<path d="{SQ}" fill="none" stroke="url(#{pre}h)" stroke-width="16" opacity="{p['hl']}" clip-path="url(#{pre}c)"/>"""


def svg(body, view="0 0 1024 1024", label=""):
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view}" width="1024" height="1024" role="img" aria-label="{label}">
{body}
</svg>
"""


def write(name, text):
    with open(os.path.join(OUT, name), "w") as f:
        f.write(text)


os.makedirs(OUT, exist_ok=True)
for brand, palettes, make, label in [
    ("cad", PAL, lambda c, s, t: capital(c["ink"], c["acc"], s, t), LABEL["cad"]),
    ("pdm", PAN, lambda c, s, t: oculus(c["ink"], c["acc"], s), LABEL["pdm"]),
]:
    for mode, p in palettes.items():
        for small in (False, True):
            suffix = ("-dark" if mode == "dark" else "") + ("-small" if small else "")
            write(f"{brand}-icon{suffix}.svg", svg(tile(p, make(p, small, True), "i"), label=f"{label} app icon"))
    for kind, c in BARE[brand].items():
        write(f"{brand}-mark-{kind}.svg", svg(make(c, False, False), "112 112 800 800", f"{label} mark"))

# macOS gives a running app's icon no mask or margin: the image is drawn as
# it is, so it carries Apple's grid itself (an 824 body centred on 1024,
# with the drop shadow the Dock's own icons have).
for brand, palettes, make in [
    ("cad", PAL, lambda c: capital(c["ink"], c["acc"], False, True)),
    ("pdm", PAN, lambda c: oculus(c["ink"], c["acc"], False)),
]:
    body = f"""<defs><filter id="ds" x="-10%" y="-10%" width="120%" height="125%"><feDropShadow dx="0" dy="10" stdDeviation="10" flood-color="#000000" flood-opacity="0.3"/></filter></defs>
<g filter="url(#ds)"><g transform="translate(100 100) scale(0.8046875)">
{tile(palettes['default'], make(palettes['default']), 'm')}
</g></g>"""
    write(f"{brand}-icon-macos.svg", svg(body, label=f"{LABEL[brand]} app icon, macOS grid"))

# Linux and Windows draw an app's icon as it is too, with no plate: the
# tile with a sixteenth's margin, as their own icons have, and no shadow
# (neither desktop adds one under its icons). The small cut is for 32 px
# and below.
for brand, palettes, make in [
    ("cad", PAL, lambda c, s: capital(c["ink"], c["acc"], s, True)),
    ("pdm", PAN, lambda c, s: oculus(c["ink"], c["acc"], s)),
]:
    p = palettes["default"]
    for small in (False, True):
        body = f"""<g transform="translate(32 32) scale(0.9375)">
{tile(p, make(p, small), 'd')}
</g>"""
        suffix = "-small" if small else ""
        write(f"{brand}-icon-desktop{suffix}.svg", svg(body, label=f"{LABEL[brand]} app icon"))
