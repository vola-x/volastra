"""Writes the start page's line art, the Oculus, into
crates/cad-ui/assets/start: `python3 scripts/start-art.py`. Standard
library only.

- The three figures New Part, New Assembly and New Drawing stand for: a
  column (the app's proportions near enough: seven and a half diameters, a
  plinth and torus, a fluted shaft with entasis, an astragal, necking,
  echinus and abacus) drawn in isometric, a temple front built of it, and
  the column's drawing on an A4 sheet. Each is drawn at the two sizes the
  page shows it at (`SIZES`), as layers the app tints with the theme's
  tokens, bottom to top: `fill` (the paper: `ui.bg_surface`), `hole` (an
  opening: `ornament.engrave_hole`), `hatch` (`ornament.engrave_hatch`) and
  `line` (`ornament.engrave`). GPUI draws an SVG as one colour from its
  alpha, so each layer is the whole figure painted back to front inside a
  luminance mask, white where the layer shows and black where something in
  front hides it: what is behind stays hidden in every layer.
- The brands' marks as the page draws them. The art behind the band (the
  dome, the aqueduct) and Imbrex's three figures are `scripts/ruled-art.py`'s.

Line widths are the screen's: each SVG is as big as it is drawn, in points,
so a line of 0.85 is 0.85 of a point at any scale factor."""
import math
import os
import sys

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
    os.path.dirname(__file__), "..", "crates", "cad-ui", "assets", "start")

# Each figure's box on the page (the PDM on: New's column) and on the plate
# (the PDM off), in points: start_page.rs lays them out at these sizes.
SIZES = {
    "page": {"column": (130, 160), "temple": (168, 160), "drawing": (138, 160)},
    "plate": {"column": (160, 176), "temple": (250, 176), "drawing": (190, 176)},
}
LINE, THIN = 0.85, 0.55  # a figure's lines, and its fine ones (flutes, tiles)

rad = math.radians
C30 = math.cos(math.pi / 6)
S2 = math.sqrt(2)
EA, EB = C30 * S2, S2 / 2  # a horizontal circle's ellipse, per unit of radius


def P(p):
    """Isometric: x to the right and down, y to the left and down, z up."""
    x, y, z = p
    return ((x - y) * C30, (x + y) * 0.5 - z)


def lin(a, b, n):
    return [a + (b - a) * i / n for i in range(n + 1)]


def f2(v):
    return ("%.2f" % v).rstrip("0").rstrip(".") if abs(v) >= 0.005 else "0"


# ------------------------------------------------------------ the scene

class Scene:
    """What a figure is drawn of, back to front: each element a role
    (paper, paper with its outline, a hole, hatching, a line) and its path
    in scene units; widths in points, set when the scale is known."""

    def __init__(self):
        self.els = []
        self.pts = []

    def add(self, role, d, w=LINE, **kw):
        self.els.append(dict(role=role, d=d, w=w, **kw))

    def path(self, pts2):
        self.pts += pts2
        return "M" + "L".join("%s %s" % (f2(x), f2(y)) for x, y in pts2)

    def poly(self, pts3, hatch=False, stroke=True):
        d = self.path([P(p) for p in pts3]) + "Z"
        self.add("paperline" if stroke else "paper", d)
        if hatch:
            self.add("hatch", d)

    def box(self, x0, y0, z0, x1, y1, z1):
        # the faces towards the viewer: right (hatched, from the light), left, top
        self.poly([(x1, y0, z0), (x1, y1, z0), (x1, y1, z1), (x1, y0, z1)], hatch=True)
        self.poly([(x0, y1, z0), (x1, y1, z0), (x1, y1, z1), (x0, y1, z1)])
        self.poly([(x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1)])

    # --- solids of revolution about a vertical axis
    def ept(self, cx, cy, z, r, t):
        a = rad(t)
        return P((cx + r * math.cos(a), cy + r * math.sin(a), z))

    def arc(self, cx, cy, z, r, t0, t1):
        """The SVG arc along the circle (cx, cy, z, r) from t0 to t1 (the
        caller is at t0): a horizontal circle is an axis-aligned ellipse."""
        x, y = self.ept(cx, cy, z, r, t1)
        for k in range(5):
            self.pts.append(self.ept(cx, cy, z, r, t0 + (t1 - t0) * k / 4))
        return "A%s %s 0 %d %d %s %s" % (
            f2(EA * r), f2(EB * r), 1 if abs(t1 - t0) > 180 else 0, 1 if t1 > t0 else 0, f2(x), f2(y))

    def mv(self, p):
        return "M%s %s" % (f2(p[0]), f2(p[1]))

    def ln(self, p):
        return "L%s %s" % (f2(p[0]), f2(p[1]))

    def ell_d(self, cx, cy, z, r):
        X, Y = P((cx, cy, z))
        a, b = EA * r, EB * r
        self.pts += [(X - a, Y), (X + a, Y), (X, Y - b), (X, Y + b)]
        return "M%s %sa%s %s 0 1 0 %s 0a%s %s 0 1 0 %s 0" % (
            f2(X - a), f2(Y), f2(a), f2(b), f2(2 * a), f2(a), f2(b), f2(-2 * a))

    def ellipse(self, cx, cy, z, r, hole=False):
        self.add("hole" if hole else "paperline", self.ell_d(cx, cy, z, r))

    def lathe(self, cx, cy, prof, hatch=0.32):
        """A solid turned about a vertical axis at (cx, cy). `prof` is
        [(r, z, sharp), ...] up its outside. Each segment is a band: where
        it faces the viewer it is filled and its silhouettes drawn (the
        contour, from its slope); a step facing up is a whole ellipse; a
        sharp vertex draws its front edge. Bands facing down are hidden. A
        run of bands is one fill, one hatch and one stroke path: the strokes
        go last, since each band's silhouette is a chord and the next band's
        true arc would cover it."""
        n = len(prof)
        kinds = []
        for i in range(n - 1):
            (r0, z0, _), (r1, z1, _) = prof[i], prof[i + 1]
            dz, dr = z1 - z0, r1 - r0
            if dz < 1e-9:
                kinds.append(("up", None) if dr < 0 else ("down", None))
                continue
            c = dr / (S2 * dz)
            kinds.append(("hidden", c) if c >= 1 else ("face", c) if c <= -1 else ("band", c))

        def cv(k, own):
            if prof[k][2] or not (0 < k < n - 1):
                return own
            a, b = kinds[k - 1], kinds[k]
            if a[0] in ("band", "face") and b[0] in ("band", "face"):
                return (max(-0.99, a[1]) + max(-0.99, b[1])) / 2
            return own

        fills, hatches, strokes = [], [], []

        def flush():
            if fills:
                self.add("paper", "".join(fills))
            if hatches:
                self.add("hatch", "".join(hatches))
            if strokes:
                self.add("line", "".join(strokes))
            fills.clear(), hatches.clear(), strokes.clear()

        last_top = None
        for i, (kind, c) in enumerate(kinds):
            (r0, z0, s0), (r1, z1, s1) = prof[i], prof[i + 1]
            nxt = kinds[i + 1][0] if i + 1 < len(kinds) else None
            if kind == "up":
                flush()  # a step facing up hides what is under it
                self.ellipse(cx, cy, z0, r0)
                last_top = None
            elif kind == "face":
                fills.append(self.ell_d(cx, cy, z0, r0))
                if last_top:
                    ta, tb = last_top
                    strokes.append(self.mv(self.ept(cx, cy, z0, r0, tb)) + self.arc(cx, cy, z0, r0, tb, ta + 360))
                last_top = None
            elif kind == "band":
                a0 = math.degrees(math.asin(max(-0.995, min(0.995, cv(i, c)))))
                a1 = math.degrees(math.asin(max(-0.995, min(0.995, cv(i + 1, c)))))
                ta0, tb0, ta1, tb1 = a0 - 45, 135 - a0, a1 - 45, 135 - a1

                def p(r, z, t):
                    return self.ept(cx, cy, z, r, t)
                fills.append(self.mv(p(r0, z0, ta0)) + self.arc(cx, cy, z0, r0, ta0, tb0)
                             + self.ln(p(r1, z1, tb1)) + self.arc(cx, cy, z1, r1, tb1, ta1) + "Z")
                if hatch:
                    h0, h1 = ta0 + hatch * (tb0 - ta0), ta1 + hatch * (tb1 - ta1)
                    hatches.append(self.mv(p(r0, z0, ta0)) + self.arc(cx, cy, z0, r0, ta0, h0)
                                   + self.ln(p(r1, z1, h1)) + self.arc(cx, cy, z1, r1, h1, ta1) + "Z")
                strokes.append(self.mv(p(r0, z0, ta0)) + self.ln(p(r1, z1, ta1)))
                strokes.append(self.mv(p(r0, z0, tb0)) + self.ln(p(r1, z1, tb1)))
                below = kinds[i - 1][0] if i > 0 else "hidden"
                if s0 or below in ("hidden", "down"):
                    strokes.append(self.mv(p(r0, z0, ta0)) + self.arc(cx, cy, z0, r0, ta0, tb0))
                if nxt in ("hidden", "down"):
                    strokes.append(self.mv(p(r1, z1, ta1)) + self.arc(cx, cy, z1, r1, ta1, tb1))
                last_top = (ta1, tb1)
            else:
                last_top = None
        flush()

    def on_surface(self, cx, cy, pts):
        """A path through (r, t, z) points on a turned surface."""
        return self.path([self.ept(cx, cy, z, r, t) for r, t, z in pts])

    def fit(self, w, h, pad=0.02):
        """The scale and view box that stand the figure on the bottom of a
        w x h box, centred across it."""
        xs = [p[0] for p in self.pts]
        ys = [p[1] for p in self.pts]
        x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)
        bw, bh = x1 - x0, y1 - y0
        s = min(w * (1 - 2 * pad) / bw, h * (1 - 2 * pad) / bh)
        vw, vh = w / s, h / s
        return s, (x0 - (vw - bw) / 2, y1 + 1.5 / s - vh, vw, vh)


# ------------------------------------------------------------ the column

PL_HALF, PL_H = 1.35, 0.45
BASE_TOP = 1.06
SHAFT_H = 12.6
SHAFT_TOP = BASE_TOP + SHAFT_H
NECK = 0.84
ECH_TOP = 14.88
AB_HALF, AB_H = 1.32, 0.42
HEIGHT = ECH_TOP + AB_H


def round_(rc, zc, rho, a0, a1, n):
    return [(rc + rho * math.cos(rad(a)), zc + rho * math.sin(rad(a))) for a in lin(a0, a1, n)]


def shaft_r(u):
    """The shaft's radius a fraction u up it: straight for its lower third,
    then drawn in (entasis)."""
    return 1 - 0.16 * max(0.0, (u - 1 / 3) / (2 / 3)) ** 1.6


# how finely the turned parts are sampled: a column a few points wide needs little
LOD = {"fine": (16, 12, 8, None), "mid": (8, 6, 4, None), "low": (6, 4, 3, [0, 0.5, 1])}
SHAFT_US = [0, 1 / 3, 0.5, 2 / 3, 5 / 6, 1]


def base_prof(lod):
    pts = [(r, z, False) for r, z in round_(1.07, PL_H + 0.27, 0.27, -90, 90, LOD[lod][0])]
    return pts + [(1.03, 0.99, True), (1.03, BASE_TOP, False), (0, BASE_TOP, False)]


def shaft_prof(lod):
    us = LOD[lod][3] or SHAFT_US
    return [(shaft_r(u), BASE_TOP + u * SHAFT_H, i == 0) for i, u in enumerate(us)]


def cap_prof(part, lod):
    bead = round_(NECK, SHAFT_TOP + 0.1, 0.1, -90, 90, LOD[lod][1])
    pts = [(r, z, False) for r, z in bead[:-1]] + [(bead[-1][0], bead[-1][1], True)]
    pts += [(NECK, 14.44, False), (0.88, 14.44, True), (0.88, 14.52, False)]
    neck = len(pts) - 2
    for s in lin(0, 90, LOD[lod][2])[1:]:
        pts.append((0.88 + 0.32 * math.sin(rad(s)), 14.52 + 0.36 * (1 - math.cos(rad(s))), False))
    # two turned pieces, so the echinus covers the necking under it
    return pts[:neck + 1] if part == 0 else pts[neck:]


def outline_2d():
    """The column's right half in elevation, (r, z) from the foot up."""
    pts = [(PL_HALF, 0), (PL_HALF, PL_H)]
    pts += round_(1.07, PL_H + 0.27, 0.27, -90, 90, 16)
    pts += [(1.03, 0.99), (1.03, BASE_TOP)]
    pts += [(shaft_r(u), BASE_TOP + u * SHAFT_H) for u in lin(0, 1, 12)]
    pts += round_(NECK, SHAFT_TOP + 0.1, 0.1, -90, 90, 8)
    pts += [(NECK, 14.44), (0.88, 14.44), (0.88, 14.52)]
    pts += [(0.88 + 0.32 * math.sin(rad(s)), 14.52 + 0.36 * (1 - math.cos(rad(s)))) for s in lin(0, 90, 10)[1:]]
    pts += [(AB_HALF, ECH_TOP), (AB_HALF, HEIGHT)]
    return pts


BREAKS_2D = [(PL_H, PL_HALF), (0.99, 1.03), (BASE_TOP, 1.03), (SHAFT_TOP, NECK), (SHAFT_TOP + 0.2, NECK),
             (14.44, 0.88), (14.52, 0.88), (ECH_TOP, AB_HALF)]


def lp(prof, r, z):
    return [(a * r, z + b * r, s) for a, b, s in prof]


def column(s, x, y, z, r=1.0, flutes=20, heads=True, lod="fine"):
    s.box(x - PL_HALF * r, y - PL_HALF * r, z, x + PL_HALF * r, y + PL_HALF * r, z + PL_H * r)
    s.lathe(x, y, lp(base_prof(lod), r, z))
    s.lathe(x, y, lp(shaft_prof(lod), r, z))
    if flutes:
        flute_lines(s, x, y, z, r, flutes, heads)
    s.lathe(x, y, lp(cap_prof(0, lod), r, z))
    s.lathe(x, y, lp(cap_prof(1, lod), r, z))
    s.box(x - AB_HALF * r, y - AB_HALF * r, z + ECH_TOP * r, x + AB_HALF * r, y + AB_HALF * r, z + HEIGHT * r)


def flute_lines(s, x, y, z, r, n, heads, margin=5):
    """The flutes on the side towards the viewer: two lines each with round
    heads top and bottom, or one line each where there is no room."""
    step = 360 / n
    fil = step * 0.2 if heads else 0
    w = (step - fil) / 2

    def zz(u):
        return z + (BASE_TOP + u * SHAFT_H) * r

    def rr(u):
        return shaft_r(u) * r
    hu = (rad(w) * shaft_r(1)) / SHAFT_H  # a head's height, in u
    ua = 0.02 + hu if heads else 0
    ub = 1 - (0.012 + hu if heads else 0)
    us = lin(ua, ub, 6)

    def vis(t):
        t = (t + 45) % 360 - 45
        return -45 + margin < t < 135 - margin

    def edge(t):
        return s.on_surface(x, y, [(rr(u), t, zz(u)) for u in us])

    d = []
    for k in range(n):
        c = 45 + k * step
        if heads:
            t0, t1 = c - w, c + w
            if not (vis(t0) and vis(t1)):
                continue
            d.append(edge(t0))
            d.append(edge(t1))
            for uu, sign in ((ub, 1), (ua, -1)):
                pts = []
                for ph in lin(0, 180, 6):
                    t = c - w * math.cos(rad(ph))
                    zh = zz(uu) + sign * rr(uu) * rad(w) * math.sin(rad(ph))
                    pts.append((rr(uu), t, zh))
                d.append(s.on_surface(x, y, pts))
        else:
            t = c + step / 2
            if vis(t):
                d.append(edge(t))
    if d:
        s.add("line", "".join(d), THIN)


def face(s, pts3, role="paperline", hatch=False):
    d = s.path([P(p) for p in pts3]) + "Z"
    if role:
        s.add(role, d)
    if hatch:
        s.add("hatch", d)


def line3(s, pts3, w=THIN):
    s.add("line", s.path([P(p) for p in pts3]), w)


def by_depth(items):
    return sorted(items, key=lambda c: c[0] + c[1])


# ------------------------------------------------------------ the figures

def fig_column():
    """New Part: the column."""
    s = Scene()
    column(s, 0, 0, 0, 1.0, flutes=14, heads=False, lod="mid")
    return s


def fig_temple():
    """New Assembly: a temple front built of the column: three steps, a cella with its door, four
    columns in front and one more down each side, an entablature with its
    triglyphs, a cornice and a pediment."""
    s = Scene()
    r = 1.0
    sp = 6 * r
    H = HEIGHT * r
    x0, x1 = -1.9 * r, 3 * sp + 1.9 * r
    yb, yt = -8.6 * r, 3.9 * r
    for k in range(3):
        e = (2 - k) * 0.7 * r
        s.box(x0 - e, yb - e, k * 0.5 * r, x1 + e, yt + e, (k + 1) * 0.5 * r)
    z = 1.5 * r
    cx0, cx1, cy0, cy1 = -1.0 * r, 3 * sp + 1.0 * r, -8.1 * r, -3.6 * r
    s.box(cx0, cy0, z, cx1, cy1, z + H)
    dx0, dx1, dz = 1.5 * sp - 1.9 * r, 1.5 * sp + 1.9 * r, z + 8.4 * r
    face(s, [(dx0 - 0.6 * r, cy1, z), (dx1 + 0.6 * r, cy1, z), (dx1 + 0.6 * r, cy1, dz + 0.7 * r), (dx0 - 0.6 * r, cy1, dz + 0.7 * r)])
    face(s, [(dx0, cy1, z), (dx1, cy1, z), (dx1, cy1, dz), (dx0, cy1, dz)], role="hole")
    cols = [(x, 2 * r) for x in (0, sp, 2 * sp, 3 * sp)] + [(0, -1.1 * r), (3 * sp, -1.1 * r)]
    for cx, cy in by_depth(cols):
        column(s, cx, cy, z, r, flutes=10, heads=False, lod="low")
    zt = z + H
    ex0, ex1, ey0, ey1 = -1.5 * r, 3 * sp + 1.5 * r, cy0 - 0.5 * r, 2 * r + 1.5 * r
    s.box(ex0, ey0, zt, ex1, ey1, zt + 1.0 * r)
    s.box(ex0, ey0, zt + 1.0 * r, ex1, ey1, zt + 2.1 * r)
    o = 0.45 * r
    s.box(ex0 - o, ey0 - o, zt + 2.1 * r, ex1 + o, ey1 + o, zt + 2.8 * r)
    zb = zt + 2.8 * r
    xl, xr, xm = ex0 - o, ex1 + o, (ex0 + ex1) / 2
    pitch = 17.5
    zp = zb + (xr - xl) / 2 * math.tan(rad(pitch))
    yf, yk = ey1 + o, ey0 - o
    face(s, [(xm, yk, zp), (xr, yk, zb), (xr, yf, zb), (xm, yf, zp)])
    face(s, [(xl, yk, zb), (xm, yk, zp), (xm, yf, zp), (xl, yf, zb)])
    face(s, [(xl, yf, zb), (xr, yf, zb), (xm, yf, zp)])
    t = 0.75 * r
    k = math.tan(rad(pitch))
    face(s, [(xl + t / k * 0.5, yf, zb + t * 0.6), (xr - t / k * 0.5, yf, zb + t * 0.6), (xm, yf, zp - t * 1.05)], role="line")
    return s


def iso_svg(s, w, h, layer):
    sc, (vx, vy, vw, vh) = s.fit(w, h)
    pitch, hw = 3.2 / sc, 0.9 / sc
    defs = ('<pattern id="h" width="%s" height="%s" patternUnits="userSpaceOnUse" patternTransform="rotate(-30)">'
            '<path d="M0 0V%s" stroke="#fff" stroke-width="%s"/></pattern>' % (f2(pitch), f2(pitch), f2(pitch), f2(hw)))
    return masked(w, h, (vx, vy, vw, vh), defs, layered(s.els, layer, sc))


# ------------------------------------------------------------ the drawing

def fig_drawing(w, h):
    """New Drawing: the column on an A4 sheet, its elevation with the
    flutes, a dimension each way, section A-A and detail B marked, the
    section hatched, the detail at 2 1/2 : 1 and a title block. In sheet
    millimetres; the sheet stands on the bottom of the box."""
    W, H = 210, 297
    vb = (-3, -3, W + 6, H + 6)
    sc = min(w / vb[2], h / vb[3])
    # meet, on the bottom: the box wider than the sheet centres it
    vw, vh = w / sc, h / sc
    vb = (vb[0] - (vw - vb[2]) / 2, vb[1] - (vh - vb[3]), vw, vh)
    LW = 0.75  # the sheet's lines, a touch lighter than the iso figures' own
    els = []

    def path(d, sw=1.0, role="line", extra=""):
        els.append(dict(role=role, d=d, w=sw * LW, extra=extra))

    def ink(d):
        els.append(dict(role="ink", d=d))

    def text(x, y, t, size=5.2, anchor="start", rot=None, serif=False, spacing=None):
        els.append(dict(role="text", x=x, y=y, t=t, size=size, anchor=anchor, rot=rot, serif=serif, spacing=spacing))

    path("M0.5 0.5H%sV%sH0.5Z" % (f2(W - 0.5), f2(H - 0.5)), 0.85 / LW, role="paperline")
    # the inner border, faded to half
    path("M8 8H%sV%sH8Z" % (f2(W - 8), f2(H - 8)), 1.0, extra=' stroke-opacity="0.5"')
    # the elevation
    k = 12.4
    cx, fy = 64, 254

    def X(r):
        return cx + r * k

    def Y(z):
        return fy - z * k
    half = outline_2d()
    d = "M" + "L".join("%s %s" % (f2(X(r)), f2(Y(z))) for r, z in half)
    d += "L" + "L".join("%s %s" % (f2(X(-r)), f2(Y(z))) for r, z in reversed(half)) + "Z"
    path(d, 1.15, role="paperline")
    path("".join("M%s %sH%s" % (f2(X(-r)), f2(Y(z)), f2(X(r))) for z, r in BREAKS_2D), 0.8)
    # flutes, seen from the front
    n = 20
    step = 180 / (n / 2)
    wv = step * 0.4
    hu = (rad(wv) * shaft_r(1)) / SHAFT_H
    ua, ub = 0.02 + hu, 1 - 0.012 - hu
    fd = ""
    for j in range(n // 2):
        c = step / 2 + j * step
        t0, t1 = c - wv, c + wv
        if t0 < 4 or t1 > 176:
            continue
        for t in (t0, t1):
            fd += "M" + "L".join("%s %s" % (f2(X(shaft_r(u) * math.cos(rad(t)))), f2(Y(BASE_TOP + u * SHAFT_H))) for u in lin(ua, ub, 6))
        for uu, sgn in ((ub, -1), (ua, 1)):
            rr = shaft_r(uu)
            xa, xb = X(rr * math.cos(rad(t0))), X(rr * math.cos(rad(t1)))
            ry = rr * rad(wv) * k
            fd += "M%s %sA%s %s 0 0 %d %s %s" % (f2(xa), f2(Y(BASE_TOP + uu * SHAFT_H)), f2(abs(xb - xa) / 2), f2(ry),
                                                1 if sgn < 0 else 0, f2(xb), f2(Y(BASE_TOP + uu * SHAFT_H)))
    path(fd, 0.7)
    path("M%s %sV%s" % (f2(cx), f2(Y(-0.6)), f2(Y(HEIGHT + 0.7))), 0.7, extra=' stroke-dasharray="7 2 1.4 2"')
    # dimensions: the height, the plinth
    dx = X(-PL_HALF) - 13
    path("M%s %sH%sM%s %sH%s" % (f2(X(-PL_HALF) - 2), f2(Y(0)), f2(dx - 2.5), f2(X(-AB_HALF) - 2), f2(Y(HEIGHT)), f2(dx - 2.5)), 0.6)
    path("M%s %sV%s" % (f2(dx), f2(Y(0)), f2(Y(HEIGHT))), 0.7)
    ink("M%s %sl-1.3 -4h2.6zM%s %sl-1.3 4h2.6z" % (f2(dx), f2(Y(0)), f2(dx), f2(Y(HEIGHT))))
    text(dx - 2.2, (Y(0) + Y(HEIGHT)) / 2, "7½ D", rot=-90, anchor="middle")
    dy = Y(0) + 10
    path("M%s %sV%sM%s %sV%s" % (f2(X(-PL_HALF)), f2(Y(0) + 2), f2(dy + 2.5), f2(X(PL_HALF)), f2(Y(0) + 2), f2(dy + 2.5)), 0.6)
    path("M%s %sH%s" % (f2(X(-PL_HALF)), f2(dy), f2(X(PL_HALF))), 0.7)
    ink("M%s %sl4 -1.3v2.6zM%s %sl-4 -1.3v2.6z" % (f2(X(-PL_HALF)), f2(dy), f2(X(PL_HALF)), f2(dy)))
    text(cx, dy - 2, "2.7 D", anchor="middle")
    # section A-A marked on the shaft; detail B ringed on the capital
    za = BASE_TOP + 0.3 * SHAFT_H
    for sx, sg in ((X(-1.0) - 9, 1), (X(1.0) + 9, -1)):
        path("M%s %sh%s" % (f2(sx), f2(Y(za)), f2(sg * 5)), 2.0)
        path("M%s %sv5" % (f2(sx + sg * 1.5), f2(Y(za))), 0.7)
        ink("M%s %sl-1.2 -3.4h2.4z" % (f2(sx + sg * 1.5), f2(Y(za) + 7.5)))
        text(sx - sg * 1.5, Y(za) - 2, "A", anchor="middle")
    zb = 14.45
    rb = 1.9 * k
    path("M%s %sa%s %s 0 1 0 %s 0a%s %s 0 1 0 %s 0" % (f2(cx - rb), f2(Y(zb)), f2(rb), f2(rb), f2(2 * rb), f2(rb), f2(rb), f2(-2 * rb)),
         0.52 / LW, extra=' stroke-dasharray="3 1.6"')
    text(cx + rb * 0.74 + 2, Y(zb) - rb * 0.74 - 1, "B")
    # section A-A: the plinth and torus below, the fluted shaft cut and hatched
    pc, pcy, kp = 152, 70, 13.5
    path("M%s %sh%sv%sh%sz" % (f2(pc - PL_HALF * kp), f2(pcy - PL_HALF * kp), f2(2 * PL_HALF * kp), f2(2 * PL_HALF * kp), f2(-2 * PL_HALF * kp)),
         1.0, role="paperline")
    rt = 1.34 * kp
    path("M%s %sa%s %s 0 1 0 %s 0a%s %s 0 1 0 %s 0" % (f2(pc - rt), f2(pcy), f2(rt), f2(rt), f2(2 * rt), f2(rt), f2(rt), f2(-2 * rt)), 0.67 / LW)
    rs = shaft_r(0.3) * kp
    nf = 20
    pd = ""
    for j in range(nf):
        a0 = 360 * j / nf
        a1 = a0 + 360 / nf * 0.2
        a2 = a0 + 360 / nf
        p0 = (pc + rs * math.cos(rad(a0)), pcy + rs * math.sin(rad(a0)))
        p1 = (pc + rs * math.cos(rad(a1)), pcy + rs * math.sin(rad(a1)))
        p2 = (pc + rs * math.cos(rad(a2)), pcy + rs * math.sin(rad(a2)))
        rf = math.dist(p1, p2) / 2
        pd += ("M" if j == 0 else "L") + "%s %s" % (f2(p0[0]), f2(p0[1]))
        pd += "A%s %s 0 0 1 %s %s" % (f2(rs), f2(rs), f2(p1[0]), f2(p1[1]))
        pd += "A%s %s 0 0 0 %s %s" % (f2(rf), f2(rf), f2(p2[0]), f2(p2[1]))
    pd += "Z"
    els.append(dict(role="paper", d=pd))
    els.append(dict(role="cut", d=pd, w=0.82))
    path("M%s %sH%sM%s %sV%s" % (f2(pc - 1.6 * kp), f2(pcy), f2(pc + 1.6 * kp), f2(pc), f2(pcy - 1.6 * kp), f2(pcy + 1.6 * kp)),
         0.6, extra=' stroke-dasharray="5 1.6 1 1.6"')
    text(pc, pcy + PL_HALF * kp + 10, "SECTION A–A", size=5, anchor="middle")
    # detail B: the capital at 2 1/2 times, its right half on the axis
    bx, by, kb = 128, 208, 31

    def BX(r):
        return bx + r * kb

    def BY(z):
        return by - (z - 13.2) * kb
    r13 = shaft_r((13.2 - BASE_TOP) / SHAFT_H)
    cap = [(r13, 13.2)] + [(r, z) for r, z in half if z >= 13.2]
    dd = "M%s %s" % (f2(BX(0)), f2(BY(13.2))) + "".join("L%s %s" % (f2(BX(r)), f2(BY(z))) for r, z in cap) + "L%s %sZ" % (f2(BX(0)), f2(BY(HEIGHT)))
    path(dd, 1.15, role="paperline")
    path("".join("M%s %sH%s" % (f2(BX(0)), f2(BY(z)), f2(BX(r))) for z, r in BREAKS_2D if z >= 13.2), 0.8)
    path("M%s %sV%s" % (f2(BX(0)), f2(BY(13.0)), f2(BY(HEIGHT + 0.25))), 0.6, extra=' stroke-dasharray="5 1.6 1 1.6"')
    zz = BY(13.2)
    path("M%s %sL%s %sL%s %sL%s %sL%s %s" % (f2(BX(-0.1)), f2(zz), f2(BX(0.38)), f2(zz), f2(BX(0.46)), f2(zz - 2.4),
                                             f2(BX(0.56)), f2(zz + 2.4), f2(BX(r13 + 0.1)), f2(zz)), 0.7)
    text(bx + 22, BY(HEIGHT) - 7, "DETAIL B  2½ : 1", size=5, anchor="middle")
    # the title block
    path("M112 262H202M112 262V289M160 262V289M182 262V289M112 275H202", 0.9)
    text(115, 271, "COLUMN", size=6, serif=True, spacing=0.6)
    text(115, 284, "Tuscan", size=4.6)
    text(163, 271, "1 : 20", size=4.6)
    text(163, 284, "A4", size=4.6)
    text(185, 271, "Rev", size=4.6)
    text(185, 284, "A", size=4.6)
    defs = ('<pattern id="x" width="2.4" height="2.4" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">'
            '<path d="M0 0V2.4" stroke="#fff" stroke-width="0.5"/></pattern>')
    return els, sc, vb, defs


def drawing_svg(w, h, layer):
    els, sc, vb, defs = fig_drawing(w, h)
    return masked(w, h, vb, defs, layered(els, layer, sc))


# ------------------------------------------------------------ the layers

WHITE, BLACK = "#fff", "#000"
JOIN = ' stroke-linejoin="round" stroke-linecap="round"'


def layered(els, layer, sc):
    """The figure's elements painted for one layer: white where the layer
    shows, black where an element in front hides it, nothing where an
    element neither shows in it nor hides it."""
    out = []

    def fill(d, colour, evenodd=False):
        out.append('<path d="%s" fill="%s"%s/>' % (d, colour, ' fill-rule="evenodd"' if evenodd else ""))

    def stroke(e, colour=WHITE):
        out.append('<path d="%s" fill="none" stroke="%s" stroke-width="%s"%s%s/>'
                   % (e["d"], colour, f2(e["w"] / sc), JOIN, e.get("extra", "")))

    for e in els:
        role = e["role"]
        if role in ("paper", "paperline"):
            fill(e["d"], WHITE if layer == "fill" else BLACK)
            if role == "paperline" and layer == "line":
                stroke(e)
        elif role == "hole":
            fill(e["d"], WHITE if layer in ("fill", "hole") else BLACK)
            if layer == "line":
                stroke(e)
        elif role == "hatch":
            if layer == "hatch":
                fill(e["d"], "url(#h)")
        elif layer != "line":
            continue
        elif role == "line":
            stroke(e)
        elif role == "ink":
            fill(e["d"], WHITE)
        elif role == "cut":
            out.append('<path d="%s" fill="url(#x)" stroke="%s" stroke-width="%s"%s/>' % (e["d"], WHITE, f2(e["w"] / sc), JOIN))
        elif role == "text":
            tr = ' transform="rotate(%d %s %s)"' % (e["rot"], f2(e["x"]), f2(e["y"])) if e["rot"] else ""
            family = "Georgia, serif" if e["serif"] else "Menlo, monospace"
            sp = ' letter-spacing="%s"' % f2(e["spacing"]) if e["spacing"] else ""
            out.append('<text x="%s" y="%s" font-size="%s" fill="%s" text-anchor="%s" font-family="%s"%s%s>%s</text>'
                       % (f2(e["x"]), f2(e["y"]), f2(e["size"]), WHITE, e["anchor"], family, sp, tr, e["t"]))
    return "".join(out)


def masked(w, h, vb, defs, body):
    vx, vy, vw, vh = (f2(v) for v in vb)
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" viewBox="%s %s %s %s">'
            '<defs>%s<mask id="m" maskUnits="userSpaceOnUse" x="%s" y="%s" width="%s" height="%s">%s</mask></defs>'
            '<rect x="%s" y="%s" width="%s" height="%s" fill="#fff" mask="url(#m)"/></svg>\n'
            % (w, h, vx, vy, vw, vh, defs, vx, vy, vw, vh, body, vx, vy, vw, vh))


def layers_of(els):
    """The layers a figure has anything in."""
    roles = {e["role"] for e in els}
    out = ["fill"]
    if "hole" in roles:
        out.append("hole")
    if "hatch" in roles:
        out.append("hatch")
    return out + ["line"]


# ------------------------------------------------------------ the marks

def mark(body, w=50):
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" viewBox="112 112 800 800">%s</svg>\n'
            % (w, w, body))


def cad_mark(layer):
    """The app's mark: the top of a fluted column
    under a double abacus, its dot above, at the plate's head."""
    if layer == "dot":
        return mark('<circle cx="512" cy="222" r="26" fill="#fff"/>')
    return mark('<g transform="translate(0 7)" fill="none" stroke="#fff" stroke-width="44" stroke-linecap="round" stroke-linejoin="round">'
                '<path d="M232 300H792"/><path d="M282 380H742"/>'
                '<path d="M282 380A60 60 0 0 1 342 440V800M742 380A60 60 0 0 0 682 440V800"/>'
                '<path d="M412 380A50 50 0 0 1 462 430V690M512 380A50 50 0 0 0 462 430M512 380A50 50 0 0 1 562 430V690M612 380A50 50 0 0 0 562 430"/>'
                '</g>')


def pdm_mark(layer):
    """The PDM's mark: the dome from below, the rim, three rings of coffers
    shrinking from pills to dots, and the open sky, its dot at the centre;
    drawn a little lighter than the brand's (40 for 44), in the oculus."""
    if layer == "dot":
        return mark('<circle cx="512" cy="512" r="48" fill="#fff"/>')
    return mark('<g fill="none" stroke="#fff" stroke-width="40" stroke-linecap="round"><circle cx="512" cy="512" r="360"/>'
                '<g transform="rotate(-90 512 512)"><circle cx="512" cy="512" r="280" stroke-dasharray="46 100.6" stroke-dashoffset="23"/>'
                '<circle cx="512" cy="512" r="195" stroke-dasharray="18 84.1" stroke-dashoffset="9"/>'
                '<circle cx="512" cy="512" r="112" stroke-dasharray="0.1 58.54" stroke-dashoffset="0.05"/></g></g>')


# ------------------------------------------------------------ out

def main():
    os.makedirs(OUT, exist_ok=True)
    written = []

    def put(name, svg):
        with open(os.path.join(OUT, name), "w") as f:
            f.write(svg)
        written.append((name, len(svg)))

    figures = {"column": fig_column(), "temple": fig_temple()}
    for at, sizes in SIZES.items():
        for name, s in figures.items():
            w, h = sizes[name]
            for layer in layers_of(s.els):
                put("%s-%s.%s.svg" % (name, at, layer), iso_svg(s, w, h, layer))
        w, h = sizes["drawing"]
        els = fig_drawing(w, h)[0]
        for layer in layers_of(els):
            put("drawing-%s.%s.svg" % (at, layer), drawing_svg(w, h, layer))
    for layer in ("line", "dot"):
        put("cad-mark.%s.svg" % layer, cad_mark(layer))
        put("pdm-mark.%s.svg" % layer, pdm_mark(layer))
    for name, n in written:
        print("%-28s %7d" % (name, n))


if __name__ == "__main__":
    main()
