"""Writes Get Started's line art into crates/cad-ui/assets/welcome:
`python3 scripts/welcome-art.py`. Standard library only.

Each drawing is a few layers the app tints with the theme's tokens, as
`scripts/start-art.py`'s are: GPUI draws an SVG as one colour from its
alpha, so what one thing hides of another is a luminance mask inside the
layer, white where it shows.

- The standards' flags, in outline: ISO the EU's
  behind the UK's, ANSI the United States', AS 1100 Australia's in front of
  New Zealand's and Japan's. One layer, `line` (`ui.text`).
- The two projections, a sheet of a stepped block with a hole in each:
  first angle the top view below and the view from the left on the right,
  third angle the top view above and the view from the right on the right,
  each with its symbol in the title block. Layers `paper`
  (`drawing.paper`), `edge` (`drawing.paper_edge`), `line`
  (`drawing.line`) and `thin` (hidden and centre lines, `line_thin`).
- A mouse, its outline `line` and each button a layer of its own (`left`,
  `middle`, `right`) the camera preset lights.
- A folder with a document in it, files and folders' figure: `line`,
  `hatch` (the document's text) and `dot`.
"""
import math
import os
import sys

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
    os.path.dirname(__file__), "..", "crates", "cad-ui", "assets", "welcome")


def f(v):
    return ("%.2f" % v).rstrip("0").rstrip(".") if abs(v) >= 0.005 else "0"


def svg(w, h, vb, body):
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="%s" height="%s" viewBox="%s">%s</svg>'
            % (f(w), f(h), vb, body))


def write(name, text):
    with open(os.path.join(OUT, name + ".svg"), "w") as fh:
        fh.write(text + "\n")


def star(cx, cy, R, n=5, ratio=None):
    r = R * (ratio if ratio else (0.382 if n == 5 else 4 / 9))
    pts = []
    for i in range(2 * n):
        a = -math.pi / 2 + i * math.pi / n
        rr = R if i % 2 == 0 else r
        pts.append((cx + rr * math.cos(a), cy + rr * math.sin(a)))
    return "M" + "L".join(f(x) + " " + f(y) for x, y in pts) + "Z"


def rect(x, y, w, h):
    return "M%s %sH%sV%sH%sZ" % (f(x), f(y), f(x + w), f(y + h), f(x))


def stroke(d, width, extra=""):
    return ('<path d="%s" fill="none" stroke="#fff" stroke-width="%s" '
            'stroke-linejoin="round"%s/>' % (d, f(width), extra))


def mask(mid, box, holes):
    """A mask white over `box` and black over each of `holes`."""
    x, y, w, h = box
    out = '<mask id="%s" maskUnits="userSpaceOnUse" x="%s" y="%s" width="%s" height="%s">' % (
        mid, f(x), f(y), f(w), f(h))
    out += '<path d="%s" fill="#fff"/>' % rect(x, y, w, h)
    for d in holes:
        out += '<path d="%s" fill="#000"/>' % d
    return "<defs>" + out + "</mask></defs>"


# ---------------------------------------------------------------- flags

def union_jack(ox, oy, w, h):
    """A Union Jack's outline in a box: the saltire's bands, and the
    cross's outer and inner outlines (the saltire passes under it)."""
    c = (ox + w / 2, oy + h / 2)
    L = math.hypot(w, h)

    def clip(d, off):
        nx, ny = -d[1], d[0]
        px, py = c[0] + nx * off, c[1] + ny * off
        ts = []
        for axis, val in (("x", ox), ("x", ox + w), ("y", oy), ("y", oy + h)):
            if axis == "x":
                t = (val - px) / d[0]
                y = py + t * d[1]
                if oy - 1e-6 <= y <= oy + h + 1e-6:
                    ts.append(t)
            else:
                t = (val - py) / d[1]
                x = px + t * d[0]
                if ox - 1e-6 <= x <= ox + w + 1e-6:
                    ts.append(t)
        a, b = min(ts), max(ts)
        return "M%s %sL%s %s" % (f(px + a * d[0]), f(py + a * d[1]),
                                 f(px + b * d[0]), f(py + b * d[1]))

    band = 0.15 * h
    diag = "".join(clip(d, o) for d in ((w / L, h / L), (w / L, -h / L)) for o in (band, -band))

    def cross(hw):
        x0, x1 = c[0] - hw, c[0] + hw
        y0, y1 = c[1] - hw, c[1] + hw
        pts = [(x0, oy), (x1, oy), (x1, y0), (ox + w, y0), (ox + w, y1), (x1, y1),
               (x1, oy + h), (x0, oy + h), (x0, y1), (ox, y1), (ox, y0), (x0, y0)]
        return "M" + "L".join(f(x) + " " + f(y) for x, y in pts) + "Z"

    return diag, cross(h / 10 + h / 15), cross(h / 10)


def jack(mid, ox, oy, w, h, width):
    """A Union Jack drawn in its box, its saltire under its cross."""
    diag, outer, inner = union_jack(ox, oy, w, h)
    return (mask(mid, (ox, oy, w, h), [outer])
            + '<g mask="url(#%s)">%s</g>' % (mid, stroke(diag, width))
            + stroke(outer, width) + stroke(inner, width))


def flags():
    W, H = 150, 90
    vb = "0 0 %d %d" % (W, H)
    # ISO: the EU's behind the UK's
    ew, eh = 90, 60
    eu_stars = "".join(
        star(ew / 2 + eh / 3 * math.sin(i * math.pi / 6), eh / 2 - eh / 3 * math.cos(i * math.pi / 6), eh / 18)
        for i in range(12))
    uk = (54, 42, 96, 48)
    body = mask("eu", (0, 0, W, H), [rect(*uk)])
    body += '<g mask="url(#eu)">%s%s</g>' % (
        stroke(rect(0.75, 0.75, ew - 1.5, eh - 1.5), 1.5), stroke(eu_stars, 0.9))
    body += jack("uk", *uk, 1.1) + stroke(rect(uk[0] + 0.75, uk[1] + 0.75, uk[2] - 1.5, uk[3] - 1.5), 1.5)
    write("flag-iso.line", svg(W, H, vb, body))

    # ANSI: the United States', fifty stars and thirteen stripes
    y0, fh = 5.5, 79
    s = fh / 13
    cw, ch = W * 0.4, 7 * s
    stripes = "".join("M%s %sH%s" % (f(cw if i < 7 else 0), f(y0 + i * s), f(W)) for i in range(1, 13))
    stars = ""
    for row in range(9):
        n = 6 if row % 2 == 0 else 5
        for k in range(n):
            x = (cw / 12) * (2 * k + 1 if row % 2 == 0 else 2 * k + 2)
            stars += star(x, y0 + (ch / 10) * (row + 1), 1.75)
    body = stroke(stripes, 1.1)
    body += stroke(rect(0.75, y0 + 0.75, cw - 0.75, ch - 0.75), 1.1)
    body += '<path d="%s" fill="#fff"/>' % stars
    body += stroke(rect(0.75, y0 + 0.75, W - 1.5, fh - 1.5), 1.5)
    write("flag-ansi.line", svg(W, H, vb, body))

    # AS 1100: Japan's at the back, New Zealand's, Australia's in front
    jp = (88, 0, 62, 41.33)
    nz = (28, 12, 76, 38)
    au = (0, 34, 112, 56)
    body = mask("jp", (0, 0, W, H), [rect(*nz), rect(*au)])
    body += '<g mask="url(#jp)">%s%s</g>' % (
        stroke(rect(jp[0] + 0.6, jp[1] + 0.6, jp[2] - 1.2, jp[3] - 1.2), 1.2),
        '<circle cx="%s" cy="%s" r="%s" fill="none" stroke="#fff" stroke-width="1.2"/>'
        % (f(jp[0] + jp[2] / 2), f(jp[1] + jp[3] / 2), f(0.3 * jp[3])))
    nx, ny, nw, nh = nz
    nz_stars = "".join(star(nx + a * nw, ny + b * nh, r * nh)
                       for a, b, r in ((0.75, 0.2, 0.085), (0.63, 0.46, 0.08), (0.87, 0.41, 0.075), (0.75, 0.8, 0.095)))
    nz_body = (jack("nzj", nx, ny, nw / 2, nh / 2, 0.9)
               + stroke("M%s %sH%sV%s" % (f(nx), f(ny + nh / 2), f(nx + nw / 2), f(ny)), 0.9)
               + stroke(nz_stars, 0.8)
               + stroke(rect(nx + 0.6, ny + 0.6, nw - 1.2, nh - 1.2), 1.2))
    body += mask("nz", (0, 0, W, H), [rect(*au)]) + '<g mask="url(#nz)">%s</g>' % nz_body
    ax, ay, aw, ah = au
    au_stars = star(ax + 0.25 * aw, ay + 0.75 * ah, 0.15 * ah, 7)
    au_stars += "".join(star(ax + a * aw, ay + b * ah, ah / 14, 7)
                        for a, b in ((0.75, 1 / 6), (0.75, 5 / 6), (0.625, 0.43), (0.87, 0.375)))
    au_stars += star(ax + 0.805 * aw, ay + 0.56 * ah, ah / 24, 5, 4 / 9)
    body += (jack("auj", ax, ay, aw / 2, ah / 2, 1.0)
             + stroke("M%s %sH%sV%s" % (f(ax), f(ay + ah / 2), f(ax + aw / 2), f(ay)), 1.0)
             + stroke(au_stars, 0.9)
             + stroke(rect(ax + 0.75, ay + 0.75, aw - 1.5, ah - 1.5), 1.5))
    write("flag-as1100.line", svg(W, H, vb, body))


# ----------------------------------------------------------- projections

def projections():
    """A stepped block 60 x 40 x 20 with an upright 20 wide and 50 high at
    its left and a hole of 12 through its base, its views at 1.1."""
    vb = "0 0 297 210"
    size = (246, 174)
    dash = ' stroke-dasharray="3 2"'
    chain = ' stroke-dasharray="7 2 1.5 2"'
    for which in ("first", "third"):
        paper = '<path d="%s" fill="#fff"/>' % rect(0.5, 0.5, 296, 209)
        edge = stroke(rect(0.5, 0.5, 296, 209), 1)
        line = stroke(rect(8, 8, 281, 194), 1)
        line += stroke("M197 172H289M197 172V202M231 172V202M231 187H289", 0.8)
        thin = stroke("M238 179.5H272M238 194.5H281", 2.4, ' stroke-linecap="round"')
        if which == "first":
            # the symbol: the circles beside the cone's wide end
            line += stroke("M202 184L214 181V193L202 190Z", 0.9)
            line += stroke("M217 187a6 6 0 1 0 12 0a6 6 0 1 0 -12 0M220 187a3 3 0 1 0 6 0a3 3 0 1 0 -6 0", 0.9)
            thin += stroke("M199 187H230", 0.5, ' stroke-dasharray="5 1.5 1 1.5"')
            line += stroke("M40 95H106V73H62V40H40Z", 1.3)
            line += stroke("M128 40H172V95H128Z", 1.3)
            line += stroke("M40 115H106V159H40Z", 1.3) + stroke("M62 115V159", 1.3)
            line += stroke("M77.4 137a6.6 6.6 0 1 0 13.2 0a6.6 6.6 0 1 0 -13.2 0", 1.3)
            thin += stroke("M77.4 95V73M90.6 95V73M128 73H172M143.4 95V73M156.6 95V73", 0.9, dash)
            thin += stroke("M84 99V69M150 99V69M75 137H93M84 128V146", 0.6, chain)
        else:
            # the circles beside the cone's narrow end
            line += stroke("M200 187a6 6 0 1 0 12 0a6 6 0 1 0 -12 0M203 187a3 3 0 1 0 6 0a3 3 0 1 0 -6 0", 0.9)
            line += stroke("M215 184L227 181V193L215 190Z", 0.9)
            thin += stroke("M198 187H229", 0.5, ' stroke-dasharray="5 1.5 1 1.5"')
            line += stroke("M40 30H106V74H40Z", 1.3) + stroke("M62 30V74", 1.3)
            line += stroke("M77.4 52a6.6 6.6 0 1 0 13.2 0a6.6 6.6 0 1 0 -13.2 0", 1.3)
            line += stroke("M40 147H106V125H62V92H40Z", 1.3)
            line += stroke("M128 92H172V147H128Z", 1.3) + stroke("M128 125H172", 1.3)
            thin += stroke("M77.4 147V125M90.6 147V125M143.4 147V125M156.6 147V125", 0.9, dash)
            thin += stroke("M84 151V121M150 151V121M75 52H93M84 43V61", 0.6, chain)
        for layer, body in (("paper", paper), ("edge", edge), ("line", line), ("thin", thin)):
            write("proj-%s.%s" % (which, layer), svg(size[0], size[1], vb, body))


# ----------------------------------------------------------------- mouse

def mouse():
    vb = "0 0 80 120"
    size = (64, 96)
    body = "M40 4C18 4 8 20 8 44V82C8 104 22 116 40 116C58 116 72 104 72 82V44C72 20 62 4 40 4Z"
    wheel = "M34 19A6 6 0 0 1 46 19V29A6 6 0 0 1 34 29Z"
    line = stroke(body, 2.5)
    line += mask("w", (0, 0, 80, 120), [wheel]) + '<g mask="url(#w)">%s</g>' % stroke("M8 46H72M40 4V46", 2.5)
    line += stroke(wheel, 2.5)
    write("mouse.line", svg(size[0], size[1], vb, line))
    # the buttons, the wheel not part of either
    holes = mask("b", (0, 0, 80, 120), [wheel])
    write("mouse.left", svg(size[0], size[1], vb,
                            holes + '<path d="M40 4C18 4 8 20 8 44V46H40Z" fill="#fff" mask="url(#b)"/>'))
    write("mouse.right", svg(size[0], size[1], vb,
                             holes + '<path d="M40 4C62 4 72 20 72 44V46H40Z" fill="#fff" mask="url(#b)"/>'))
    write("mouse.middle", svg(size[0], size[1], vb, '<path d="%s" fill="#fff"/>' % wheel))


# ---------------------------------------------------------------- folder

def folder():
    vb = "0 0 132 120"
    size = (132, 120)
    sheet = "M32 56V14H82L96 28V56Z"
    front = "M8 54H124L116 106H16Z"
    caps = ' stroke-linecap="round"'
    line = mask("back", (0, 0, 132, 120), [sheet, front])
    line += '<g mask="url(#back)">%s</g>' % stroke(
        "M14 98V28Q14 22 20 22H50L60 33H112Q118 33 118 39V98", 6, caps)
    line += mask("front", (0, 0, 132, 120), [front])
    line += '<g mask="url(#front)">%s%s</g>' % (
        stroke("M32 56V14H82L96 28V56", 5, caps), stroke("M82 14V28H96", 5, caps))
    line += stroke(front, 6)
    hatch = mask("front", (0, 0, 132, 120), [front])
    hatch += '<g mask="url(#front)">%s</g>' % stroke("M44 30H70M44 42H84", 4, caps)
    write("folder.line", svg(size[0], size[1], vb, line))
    write("folder.hatch", svg(size[0], size[1], vb, hatch))
    write("folder.dot", svg(size[0], size[1], vb, '<circle cx="66" cy="80" r="5" fill="#fff"/>'))


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    flags()
    projections()
    mouse()
    folder()
