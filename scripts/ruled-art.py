"""Writes the app's ruled art into crates/cad-ui/assets/start:
`python3 scripts/ruled-art.py`. Standard library only.

The art is drawn as an engraver's burin lays it: level lines (for the dome, circles about its
eye) whose weight follows how dark the thing is under them. Each subject is a function saying,
for a point, whether it is inside the thing, how dark it is there (0 lit, 1 in shadow) and
which part it is in, so that a thin contour runs wherever two parts meet.

- Imbrex's three ways in: the scroll (Join my team), the storage jar (On this computer) and
  the round temple on a cloud with the sun behind it (In the cloud), at the sizes the app draws
  them (`pdm_ways_views::figure`), as layers the app tints, bottom to top:
  `<name>-<size>.dot.svg` (the temple's sun, `ornament.dot`), `.sil.svg` (the outline, filled
  with the lighter of the way's colour and the plate's) and `.line.svg` (the lines and the thin
  contours, the darker), so a figure is a positive in a light theme and a dark one.
- The start page's aqueduct (Imbrex off): one bay, 156 points wide, which repeats sideways,
  as `aqueduct.sil.svg` and `aqueduct.line.svg`; the page lays bays side by side.
- The dome from below (the start page with Imbrex on, and behind the Imbrex tab): half of one
  of its 28 coffers, from the eye to the rim, `dome-wedge.svg`; the app lays it 56 times round
  the eye, every other one mirrored.

GPUI draws an SVG as a raster of its whole box, four pixels a point on a high-density screen,
and keeps it on the GPU, so what repeats is drawn once: the dome whole, 1872 points square,
would be a raster of 224 MB while it is drawn and 56 MB kept; half a coffer is 6 MB and 1.5 MB.

Sizes are the screen's: each SVG is as big as it is drawn, in points. The subjects are drawn as paths."""
import math
import os
import sys

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
    os.path.dirname(__file__), "..", "crates", "cad-ui", "assets", "start")

# the sizes `pdm_ways_views::figure` asks for, each drawn at its own: its lines keep
# their pitch and weight
SIZES = {"scroll": (116, 104, 52, 44), "amphora": (116, 112, 104, 64, 52),
         "tholos": (116, 112, 104, 64, 52)}
STEP = 0.1        # along a line, points between the samples of its weight
GRID = 0.25       # the grid outlines and contours are traced on (their crossings found exactly)
TOL = 0.015       # how far a simplified edge may stray, points
CONTOUR = 0.75    # the thin contour's width, points


def norm(v):
    n = math.sqrt(sum(c * c for c in v))
    return tuple(c / n for c in v)


LIGHT = norm((-0.52, -0.50, 0.69))


def clamp(v, lo=0.0, hi=1.0):
    return lo if v < lo else hi if v > hi else v


def smooth(a, b, v):
    t = clamp((v - a) / (b - a))
    return t * t * (3 - 2 * t)


def lit(nx, ny, nz):
    """How dark a face with this normal is: an engraver's tones, the lights nearly bare, the
    core of the shadow nearly solid."""
    d = max(0.0, nx * LIGHT[0] + ny * LIGHT[1] + nz * LIGHT[2])
    t = 1 - (0.08 + 0.92 * d)
    return clamp((t - 0.10) / 0.78)


def round_tone(u, dark=1.0):
    """Across an upright cylinder, u from -1 (left) to 1 (right): the light from the left, a
    little light reflected back at the far edge."""
    u = clamp(u, -1, 1)
    t = lit(u, 0.0, math.sqrt(1 - u * u))
    t -= 0.30 * smooth(0.80, 1.0, u)
    return clamp(t * dark, 0.04, 1.0)


class Pchip:
    """A curve through points that never overshoots them (a jar's profile)."""

    def __init__(self, pts):
        self.x = [p[0] for p in pts]
        self.y = [p[1] for p in pts]
        n = len(pts)
        h = [self.x[i + 1] - self.x[i] for i in range(n - 1)]
        d = [(self.y[i + 1] - self.y[i]) / h[i] for i in range(n - 1)]
        m = [0.0] * n
        m[0], m[-1] = d[0], d[-1]
        for i in range(1, n - 1):
            if d[i - 1] * d[i] > 0:
                w1, w2 = 2 * h[i] + h[i - 1], h[i] + 2 * h[i - 1]
                m[i] = (w1 + w2) / (w1 / d[i - 1] + w2 / d[i])
        self.h, self.m = h, m

    def at(self, v):
        x, y, h, m = self.x, self.y, self.h, self.m
        if v <= x[0]:
            return y[0], 0.0
        if v >= x[-1]:
            return y[-1], 0.0
        i = 0
        while v > x[i + 1]:
            i += 1
        t = (v - x[i]) / h[i]
        t2, t3 = t * t, t * t * t
        val = ((2 * t3 - 3 * t2 + 1) * y[i] + (t3 - 2 * t2 + t) * h[i] * m[i]
               + (-2 * t3 + 3 * t2) * y[i + 1] + (t3 - t2) * h[i] * m[i + 1])
        der = ((6 * t2 - 6 * t) * y[i] / h[i] + (3 * t2 - 4 * t + 1) * m[i]
               + (-6 * t2 + 6 * t) * y[i + 1] / h[i] + (3 * t2 - 2 * t) * m[i + 1])
        return val, der


def bezier(p0, p1, p2, p3, n=28):
    pts = []
    for i in range(n + 1):
        t = i / n
        a, b, c, d = (1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t ** 3
        pts.append((a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0],
                    a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1]))
    return pts


def nearest(pts, x, y):
    """The nearest point of a polyline: (distance, dx, dy) from it to (x, y)."""
    best = (1e9, 0.0, 0.0)
    for i in range(len(pts) - 1):
        ax, ay = pts[i]
        bx, by = pts[i + 1]
        vx, vy = bx - ax, by - ay
        t = clamp(((x - ax) * vx + (y - ay) * vy) / (vx * vx + vy * vy))
        dx, dy = x - (ax + t * vx), y - (ay + t * vy)
        d = math.hypot(dx, dy)
        if d < best[0]:
            best = (d, dx, dy)
    return best


# ------------------------------------------------------------------ the subjects
#
# A subject's tone(x, y, pitch) answers None outside the thing, else (how dark, which part).

JAR = Pchip([(0.000, 15.5), (0.028, 16.8), (0.056, 12.6), (0.090, 10.8), (0.200, 11.2),
             (0.290, 19.0), (0.390, 29.0), (0.480, 32.0), (0.580, 30.2), (0.700, 23.4),
             (0.800, 15.4), (0.868, 9.4), (0.905, 7.2), (0.930, 7.6), (0.952, 12.6),
             (0.985, 15.2), (1.000, 15.2)])


def jar(size):
    """A storage jar with two handles, in a box `size` square."""
    k = size / 116
    top, tall, cx = 6.0, 104.0, 58.0
    handles = [bezier((sx * 10.5 + cx, 17.5), (sx * 31 + cx, 9), (sx * 33.5 + cx, 31), (sx * 23.5 + cx, 43.5))
               for sx in (-1, 1)]
    hw = 2.3 if size >= 72 else 3.0
    boxes = [(min(p[0] for p in h) - hw, max(p[0] for p in h) + hw,
              min(p[1] for p in h) - hw, max(p[1] for p in h) + hw) for h in handles]
    bands = (0.292, 0.318, 0.705) if size >= 72 else (0.300,)

    def tone(x, y, pitch=None):
        x, y = x / k, y / k
        v = (y - top) / tall
        if 0 <= v <= 1:
            r, dr = JAR.at(v)
            u = (x - cx) / r
            if -1 <= u <= 1:
                # the wall leans as the profile widens or narrows
                nz = math.sqrt(max(0.0, 1 - u * u))
                n = norm((u, -dr / tall * 0.9, nz + 1e-6))
                t = lit(*n) - 0.28 * smooth(0.80, 1.0, u)
                # the lip's shadow on the neck, and the foot's own
                t += 0.45 * smooth(0.075, 0.058, v) * smooth(0.04, 0.058, v)
                t += 0.35 * smooth(0.90, 0.945, v) * smooth(0.96, 0.945, v)
                if pitch:
                    for b in bands:
                        if abs(y - (top + tall * b)) < pitch / k * 0.5:
                            t = max(t, 0.86 - 0.3 * max(0.0, -u))
                part = 1 if v < 0.058 else 3 if v > 0.945 else 2
                return clamp(t, 0.045, 1.0), part
        for i, pts in enumerate(handles):
            x0, x1, y0, y1 = boxes[i]
            if not (x0 <= x <= x1 and y0 <= y <= y1):
                continue
            d, dx, dy = nearest(pts, x, y)
            if d <= hw:
                nx, ny = dx / hw, dy / hw
                t = lit(nx, ny, math.sqrt(max(0.0, 1 - nx * nx - ny * ny)))
                return clamp(t + 0.12, 0.08, 1.0), 4 + i
        return None

    return tone


def words(seed, left, right, short=False):
    """A row of writing: (from, to) pairs between two margins."""
    out, x, s = [], left, seed * 7919 + 13
    end = left + (right - left) * (0.55 if short else 1.0)
    while x < end - 3:
        s = (s * 1103515245 + 12345) & 0x7FFFFFFF
        wlen = 4.5 + (s >> 8) % 9
        if x + wlen > end:
            wlen = end - x
        out.append((x, x + wlen))
        x += wlen + 2.4
    return out


def scroll(size):
    """A scroll held open: a roll above and below, writing between."""
    k = size / 116
    big = size >= 72
    rt, rb = (8.0, 10.0) if big else (10.0, 12.0)
    yt, yb = 9 + rt, 107 - rb
    x0, x1 = 19.0, 97.0          # the rolls
    s0, s1 = 27.0, 89.0          # the sheet
    knob = 5.0 if big else 0.0

    def roll(x, y, yc, r, part):
        if x0 <= x <= x1 and abs(y - yc) <= r:
            w = (y - yc) / r
            t = lit(0.0, w, math.sqrt(1 - w * w))
            return clamp(t + 0.05, 0.05, 1.0), part
        for i, kx in enumerate((x0 - knob * 0.5, x1 + knob * 0.5)):
            d2 = (x - kx) ** 2 + (y - yc) ** 2
            if knob and d2 <= knob * knob:
                nx, ny = (x - kx) / knob, (y - yc) / knob
                t = lit(nx, ny, math.sqrt(max(0.0, 1 - nx * nx - ny * ny)))
                return clamp(t + 0.1, 0.1, 1.0), part + 1 + i
        return None

    def tone(x, y, pitch=None):
        x, y = x / k, y / k
        for yc, r, part in ((yt, rt, 1), (yb, rb, 4)):
            t = roll(x, y, yc, r, part)
            if t is not None:
                return t
        if s0 <= x <= s1 and yt <= y <= yb:
            t = 0.0
            t = max(t, 0.66 * smooth(yt + rt + 7.0, yt + rt, y))      # the upper roll's shadow
            t = max(t, 0.34 * smooth(yb - rb - 5, yb - rb, y))        # the sheet curling under
            first = yt + rt + 10
            if pitch and first - 1 < y < yb - rb - 7:
                p = pitch / k
                row = int((y - first + p) / p)
                if row == 0:                                           # a heading, centred
                    if abs(x - (s0 + s1) / 2) < 11:
                        t = max(t, 0.82)
                elif row >= 2:
                    last = y + p >= yb - rb - 7
                    for a, b in words(row, s0 + 7.5, s1 - 7.5, short=last):
                        if a <= x <= b:
                            t = max(t, 0.44 if big else 0.56)
            return t, 7
        return None

    return tone


def temple(size):
    """A round temple under a dome, standing on a cloud, the sun behind it: (tone, the sun's
    centre and radius)."""
    k = size / 116
    big = size >= 72
    cx = 58.0
    Rc, rc = 29.0, (3.2 if big else 4.2)
    angles = (15.0, 45.0, 75.0) if big else (22.0, 68.0)
    # the nearest the eye first: it stands before the ones beside it
    cols = sorted(((s * Rc * math.sin(math.radians(a)), a) for a in angles for s in (-1, 1)),
                  key=lambda c: c[1])
    dome_y, dome_a, dome_b = 37.0, 29.0, 25.0
    lobes = [(15.0, 103.5, 9.5), (101.0, 103.5, 9.5), (29.5, 99.0, 12.0), (86.5, 99.0, 12.0),
             (45.5, 102.0, 10.5), (70.5, 102.0, 10.5), (58.0, 104.0, 10.0)]
    floor = 112.0

    def cloud(x, y):
        """One mass, scalloped above and level below, darker towards its foot."""
        if y > floor:
            return None
        best = None
        for i, (lx, ly, lr) in enumerate(lobes):
            d2 = (x - lx) ** 2 + (y - ly) ** 2
            if d2 <= lr * lr:
                z = math.sqrt(lr * lr - d2) + i * 2.5       # the later ones stand in front
                if best is None or z > best[0]:
                    best = (z, (x - lx) / lr, y < ly - lr * 0.15, 40 + i)
        if best is None:
            if 15.0 <= x <= 101.0 and 103.5 <= y:
                return clamp(0.10 + 0.5 * smooth(100.0, floor, y), 0.0, 0.7), 40
            return None
        t = 0.05 + 0.50 * smooth(99.0, floor, y) + 0.16 * max(0.0, best[1])
        return clamp(t, 0.0, 0.7), (best[3] if best[2] else 40)

    def drum(x, y, y0, y1, r, dark, lift, part):
        if y0 <= y < y1 and abs(x - cx) <= r:
            return clamp(round_tone((x - cx) / r) * dark + lift, 0.04, 1.0), part
        return None

    def tone(x, y, pitch=None):
        x, y = x / k, y / k
        c = cloud(x, y)
        if c is not None:
            return c
        # the dome
        X, Y = (x - cx) / dome_a, (y - dome_y) / dome_b
        if Y <= 0 and X * X + Y * Y <= 1:
            t = lit(X, Y * 0.8, math.sqrt(1 - X * X - Y * Y)) - 0.22 * smooth(0.82, 1.0, X)
            return clamp(t, 0.04, 1.0), 1
        # the rings its foot stands on, then the cornice, its shadow, the frieze
        for y0, y1, r, dark, lift, part in ((37, 40, 30.6, 0.9, 0.0, 2), (40, 43, 32.4, 0.9, 0.0, 3),
                                             (43, 46, 35.5, 0.5, 0.0, 4), (46, 49, 33.0, 0.5, 0.5, 5),
                                             (49, 52, 33.0, 0.9, 0.04, 5), (52, 55, 33.8, 0.7, 0.0, 6)):
            t = drum(x, y, y0, y1, r, dark, lift, part)
            if t is not None:
                return t
        # the columns, then the wall behind them
        if 55 <= y < 85:
            for i, (px, a) in enumerate(cols):
                cap = 1.2 if (y < 57.6 or y > 82.6) else 0.0
                u = (x - cx - px) / (rc + cap)
                if abs(u) <= 1:
                    t = 0.05 if u < 0.3 else 0.52
                    if y < 59.2 and not cap:
                        t = 0.8                  # the capital's shadow
                    return clamp(t + 0.12 * (a / 90), 0.04, 1.0), 10 + i
            if abs(x - cx) <= 21.0:
                door = abs(x - cx) <= 3.6 and y >= 64 + (3.6 - math.sqrt(max(0.0, 12.96 - (x - cx) ** 2)))
                if door:
                    return 1.0, 8
                return clamp(0.66 + 0.30 * round_tone((x - cx) / 21.0), 0.0, 1.0), 7
            return None
        # three steps
        for i, r in enumerate((33.5, 36.5, 39.5)):
            y0 = 85 + 3.5 * i
            if y0 <= y < y0 + 3.5 and abs(x - cx) <= r:
                return clamp(round_tone((x - cx) / r) * 0.8 + 0.06, 0.04, 1.0), 20 + i
        return None

    sun = (86.0 * k, 25.0 * k, (15.0 if big else 17.0) * k)
    return tone, sun


BAY = 156.0   # the aqueduct's bay: start_page::AQUEDUCT_PITCH


def arcade(height=392.0):
    """An aqueduct's arches, one bay that repeats: two great tiers and a small one above, seen
    a little from the left. Parts: 1 the wall, 2 a cornice, 3 the ring of stones round an arch,
    4 an impost, 5 the inside of an opening."""
    def opening(x, y, cxo, half, spring, foot):
        """Inside an arched opening: straight sides to the springing, a round head."""
        dx = x - cxo
        if abs(dx) > half or y > foot:
            return False
        if y >= spring:
            return True
        return dx * dx + (y - spring) ** 2 <= half * half

    def reveal(x, y, cxo, half, spring, foot, depth):
        """Through an opening: nothing, but the inside of its far side and of its head, which a
        view from the left shows."""
        if opening(x + depth, y, cxo, half, spring, foot):
            return None
        if y >= spring:
            return 0.13, 5                               # the far jamb, lit
        a = math.atan2(spring - y, x - cxo)              # 0 at the springing, 90 degrees at the crown
        return clamp(0.13 + 0.86 * smooth(0.10, 1.25, a), 0.0, 1.0), 5

    great = ((238.0, 104.0, 180.0), (height + 200, 245.0, 321.0))   # foot, top of wall, springing

    def tone(x, y, pitch=None):
        x = x % BAY
        if y < 12:
            return None
        if y < 20:                                       # the coping
            return (0.06 if y < 14.5 else 0.34), 2
        for c in (97.0, 238.0):                          # a cornice under each tier
            if c <= y < c + 7:
                return (0.05 if y < c + 2.2 else 0.30), 2
        if y < 97:                                       # the small arches
            for cxo in (26.0, 78.0, 130.0):
                if opening(x, y, cxo, 15.0, 62.0, 97.0):
                    return reveal(x, y, cxo, 15.0, 62.0, 97.0, 5.0)
                if y < 62.0 and math.hypot(x - cxo, y - 62.0) < 15.0 + 4.0:
                    return 0.13, 3
            return (0.74 if y < 24.5 else 0.25), 1
        for foot, wall, spring in great:
            if wall <= y < foot:
                if opening(x, y, 78.0, 58.0, spring, foot):
                    return reveal(x, y, 78.0, 58.0, spring, foot, 15.0)
                dark = y < wall + 7 + 4.5                # the cornice's shadow
                if spring - 3.5 <= y < spring + 3.5 and abs(x - 78.0) >= 58.0:
                    return (0.07 if y < spring - 1.0 else 0.5), 4       # the impost
                if y < spring and math.hypot(x - 78.0, y - spring) < 58.0 + 9.5:
                    return (0.5 if dark else 0.15), 3
                t = 0.31 if wall < 200 else 0.37
                if dark:
                    t = 0.78
                elif spring + 3.5 <= y < spring + 6.5:
                    t = 0.7                              # the impost's shadow
                return t, 1
        return None

    return tone


# the dome from below: start_page's DOME_* must agree
COFFERS = 28
RINGS = 6
R0, R1 = 82.0, 900.0   # where the coffers begin and end, from the eye
EYE = 64.0             # the eye's rim, its first circle
DOME_PITCH = 5.0       # the circles as far apart as the aqueduct's lines
DOME_HALF = 936.0      # the dome's radius as drawn: the band is 1872 points wide at 1920
OVERLAP = 0.3          # how far a piece runs past its cuts into the next, points, so no gap shows


def ring_tone(rj):
    """How heavy the circle at `rj` is, by where in half a coffer it is: [(from, to, tone)] in
    fractions of a coffer, 0 its edge and 0.5 its middle. A coffer is three frames one inside
    the other, dark, light and dark, each a little darker on the side turned from the eye."""
    if rj < R0:
        return [(0.0, 0.5, (0.95, 0.70, 0.40, 0.18)[min(3, round((rj - EYE) / DOME_PITCH))])]
    if rj >= R1:
        o = (rj - R1) / DOME_PITCH
        t = 0.85 if 1 <= o < 3 else 0.20 if o < 5 else 0.0
        return [(0.0, 0.5, t)] if t > 0 else []
    q = (R1 / R0) ** (1.0 / RINGS)
    bounds = [R0 * q ** i for i in range(RINGS + 1)]
    i = 0
    while rj >= bounds[i + 1]:
        i += 1
    s = (rj - bounds[i]) / (bounds[i + 1] - bounds[i])
    frames = ((0.10, 0.90, 0.10), (0.25, 0.75, 0.25), (0.37, 0.63, 0.37))
    depth_tone = (0.09, 0.60, 0.15, 0.70)
    passed = []
    for s0, s1, a0 in frames:
        if not (s0 <= s <= s1):
            break
        passed.append((a0, 0.12 * (1 - 2 * (s - s0) / (s1 - s0))))
    cuts = [0.0] + [a0 for a0, _ in passed] + [0.5]
    out = []
    for n in range(len(cuts) - 1):
        shade = passed[n - 1][1] if n else 0.0
        t = depth_tone[min(3, n)] + (shade if n % 2 else -shade * 0.4)
        out.append((cuts[n], cuts[n + 1], clamp(t, 0.05, 1.0)))
    return out


# ------------------------------------------------------------------ paths

def f2(v):
    s = ("%.2f" % v).rstrip("0").rstrip(".")
    return "0" if s in ("-0", "") else s


def simplify(pts, tol):
    """Ramer-Douglas-Peucker: the fewest points within `tol` of the polyline."""
    if len(pts) < 3:
        return pts
    keep = [False] * len(pts)
    keep[0] = keep[-1] = True
    stack = [(0, len(pts) - 1)]
    while stack:
        a, b = stack.pop()
        ax, ay = pts[a]
        bx, by = pts[b]
        dx, dy = bx - ax, by - ay
        L = math.hypot(dx, dy)
        best, bi = -1.0, -1
        for i in range(a + 1, b):
            px_, py_ = pts[i]
            d = abs(dy * (px_ - ax) - dx * (py_ - ay)) / L if L > 1e-12 else math.hypot(px_ - ax, py_ - ay)
            if d > best:
                best, bi = d, i
        if best > tol:
            keep[bi] = True
            stack.append((a, bi))
            stack.append((bi, b))
    return [p for p, k in zip(pts, keep) if k]


def poly(pts, close=True):
    d = "M" + f2(pts[0][0]) + " " + f2(pts[0][1])
    for x, y in pts[1:]:
        d += "L" + f2(x) + " " + f2(y)
    return d + ("Z" if close else "")


def cross(f, a, b, n=7):
    """Between a (where f is true) and b (false), where f changes."""
    for _ in range(n):
        m = ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
        if f(*m):
            a = m
        else:
            b = m
    return ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)


def ruled(tone, pitch, x0, x1, y1, gap=0.16, phase=0.5):
    """Level lines `pitch` points apart, from x0 to x1, each as heavy as the thing is dark under
    it: one polygon a run of a line over the thing."""
    n = int(math.ceil((x1 - x0) / STEP))
    xs = [x0 + (i + 0.5) * STEP for i in range(n)]
    out = []
    y = phase * pitch
    while y < y1 + pitch:
        half = []
        for x in xs:
            t = tone(x, y, pitch)
            half.append(t[0] * pitch * (1 - gap) / 2 if t is not None and t[0] > 0 else 0.0)

        def on(x, _y, y=y):
            t = tone(x, y, pitch)
            return t is not None and t[0] > 0
        i = 0
        while i < n:
            if half[i] <= 0:
                i += 1
                continue
            j = i
            while j + 1 < n and half[j + 1] > 0:
                j += 1
            xa = cross(on, (xs[i], y), (xs[i] - STEP, y))[0] if i > 0 else x0
            xb = cross(on, (xs[j], y), (xs[j] + STEP, y))[0] if j < n - 1 else x1
            top = [(xa, y - half[i])] + [(xs[k], y - half[k]) for k in range(i, j + 1)] + [(xb, y - half[j])]
            bot = [(xb, y + half[j])] + [(xs[k], y + half[k]) for k in range(j, i - 1, -1)] + [(xa, y + half[i])]
            out.append(simplify(top, TOL) + simplify(bot, TOL))
            i = j + 1
        y += pitch
    return out


# marching squares: for the corners in (1 top left, 2 top right, 4 bottom right, 8 bottom left),
# the edges each piece of contour joins
CASES = {1: lambda t, r, b, l: [(l, t)], 2: lambda t, r, b, l: [(t, r)], 3: lambda t, r, b, l: [(l, r)],
         4: lambda t, r, b, l: [(r, b)], 5: lambda t, r, b, l: [(l, t), (r, b)],
         6: lambda t, r, b, l: [(t, b)], 7: lambda t, r, b, l: [(l, b)], 8: lambda t, r, b, l: [(b, l)],
         9: lambda t, r, b, l: [(t, b)], 10: lambda t, r, b, l: [(t, r), (b, l)],
         11: lambda t, r, b, l: [(r, b)], 12: lambda t, r, b, l: [(r, l)], 13: lambda t, r, b, l: [(t, r)],
         14: lambda t, r, b, l: [(l, t)]}


def contours(part, x0, x1, y0, y1, edges):
    """Traced on a grid GRID apart, padded with nothing all round so every contour closes: the
    outline of the whole thing, and (`edges`) of each part, where it meets another or nothing.
    Crossings are found exactly between grid points. Returns (outline loops, contour loops)."""
    nx = int(math.ceil((x1 - x0) / GRID)) + 1
    ny = int(math.ceil((y1 - y0) / GRID)) + 1
    gx = [x0 + i * GRID for i in range(nx)]
    gy = [y0 + j * GRID for j in range(ny)]
    # ids[j][i], one point of nothing all round
    ids = [[0] * (nx + 2) for _ in range(ny + 2)]
    for j in range(ny):
        row = ids[j + 1]
        for i in range(nx):
            row[i + 1] = part(gx[i], gy[j])

    def at(i, j):
        """Grid point (i, j) of the padded grid, in points."""
        return (x0 + (i - 1) * GRID, y0 + (j - 1) * GRID)

    # the cells whose corners are not all one part: only there can a contour pass
    mixed = []
    for j in range(ny + 1):
        r0, r1 = ids[j], ids[j + 1]
        for i in range(nx + 1):
            v = r0[i]
            if r0[i + 1] != v or r1[i + 1] != v or r1[i] != v:
                mixed.append((i, j))

    def trace(member):
        """Loops round the points `member` holds."""
        cache = {}
        nbr = {}

        def point(key):
            if key not in cache:
                kind, i, j = key
                a, b = (i, j), ((i + 1, j) if kind == "h" else (i, j + 1))
                ia = member(ids[a[1]][a[0]])
                pa, pb = at(*a), at(*b)
                if not ia:
                    pa, pb = pb, pa

                def f(x, y):
                    if x < x0 or x > x1 or y < y0 or y > y1:
                        return False
                    return member(part(x, y))
                if (pa[0] < x0 or pa[0] > x1 or pa[1] < y0 or pa[1] > y1
                        or pb[0] < x0 or pb[0] > x1 or pb[1] < y0 or pb[1] > y1):
                    cache[key] = ((pa[0] + pb[0]) / 2, (pa[1] + pb[1]) / 2)
                else:
                    cache[key] = cross(f, pa, pb)
            return cache[key]

        def link(a, b):
            nbr.setdefault(a, []).append(b)
            nbr.setdefault(b, []).append(a)

        for i, j in mixed:
            r0, r1 = ids[j], ids[j + 1]
            c = (member(r0[i]) << 0) | (member(r0[i + 1]) << 1) | (member(r1[i + 1]) << 2) | (member(r1[i]) << 3)
            if c == 0 or c == 15:
                continue
            top, right, bottom, left = ("h", i, j), ("v", i + 1, j), ("h", i, j + 1), ("v", i, j)
            for a, b in CASES[c](top, right, bottom, left):
                link(a, b)
        loops = []
        seen = set()
        for start in list(nbr):
            if start in seen:
                continue
            loop = [start]
            seen.add(start)
            prev, cur = None, start
            while True:
                nxt = [k for k in nbr[cur] if k != prev and (k not in seen or k == start)]
                if not nxt:
                    break
                k = nxt[0]
                if k == start:
                    break
                loop.append(k)
                seen.add(k)
                prev, cur = cur, k
            pts = [point(k) for k in loop]
            if len(pts) >= 3:
                loops.append(simplify(pts + [pts[0]], TOL)[:-1])
        return loops

    outline = trace(lambda v: v != 0)
    parts = []
    if edges:
        found = set()
        for row in ids:
            found.update(v for v in row if v)
        for p in sorted(found):
            parts += trace(lambda v, p=p: v == p)
    return outline, parts


def svg(w, h, body, vb=None):
    vb = vb or (0, 0, w, h)
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="%s" height="%s" viewBox="%s">%s</svg>\n'
            % (f2(w), f2(h), " ".join(f2(v) for v in vb), body))


def fill(d, rule="nonzero"):
    return '<path fill="#fff" fill-rule="%s" d="%s"/>' % (rule, d)


def stroke(d):
    return ('<path fill="none" stroke="#fff" stroke-width="%s" stroke-linejoin="round" '
            'stroke-linecap="round" d="%s"/>' % (f2(CONTOUR), d))


def pitch_for(size):
    """A figure's lines are never finer than the eye holds at its size."""
    return 3.0 if size >= 100 else 2.75 if size >= 60 else 2.5


def figure(name, size):
    """A figure's layers: {layer: svg}."""
    sun = None
    if name == "amphora":
        tone = jar(size)
    elif name == "scroll":
        tone = scroll(size)
    else:
        tone, sun = temple(size)
    p = pitch_for(size)

    def part(x, y):
        t = tone(x, y)
        return t[1] if t is not None else 0
    outline, edges = contours(part, 0.0, float(size), 0.0, float(size), True)
    lines = ruled(tone, p, 0.0, float(size), float(size))
    out = {
        "sil": svg(size, size, fill("".join(poly(l) for l in outline), "evenodd")),
        "line": svg(size, size, fill("".join(poly(l) for l in lines))
                    + stroke("".join(poly(l) for l in edges))),
    }
    if sun:
        out["dot"] = svg(size, size, '<circle cx="%s" cy="%s" r="%s" fill="#fff"/>' % tuple(f2(v) for v in sun))
    return out


def aqueduct(height=392.0):
    """One bay's layers, traced a little past both sides (it repeats: the bay beside it is
    itself) and cut at them by the box, so bays laid side by side meet without a seam."""
    tone = arcade(height)

    def part(x, y):
        t = tone(x, y)
        return t[1] if t is not None else 0
    pad = 4.0
    # traced past the foot too, or the edge of what was traced would show as a contour there
    outline, edges = contours(part, -pad, BAY + pad, 0.0, height + pad, True)
    lines = ruled(tone, 4.0, -pad, BAY + pad, height)
    return {
        "sil": svg(BAY, height, fill("".join(poly(l) for l in outline), "evenodd")),
        "line": svg(BAY, height, fill("".join(poly(l) for l in lines))
                    + stroke("".join(poly(l) for l in edges))),
    }


def dome_wedge():
    """Half a coffer of the dome, from the edge of a coffer (along +x) to its middle, each
    circle as heavy as the coffer is deep under it, the eye at the origin: (the svg, its box's
    top left corner from the eye, in points)."""
    a_half = math.pi / COFFERS                      # half a coffer, radians
    d = ""
    x_min, y_min, y_max, x_max = 1e9, 0.0, 0.0, 0.0
    j = 0
    while True:
        rj = EYE + j * DOME_PITCH
        j += 1
        if rj > DOME_HALF - 6:
            break
        spans = ring_tone(rj)
        if not spans:
            continue
        hw = [t * DOME_PITCH * 0.84 / 2 for _, _, t in spans]
        # both ends run on past the cuts, under the pieces beside: the app draws
        # them opaque, so where they overlap nothing shows, and no gap opens
        th = [a0 * 2 * a_half for a0, _, _ in spans] + [a_half + OVERLAP / rj]
        th[0] = -OVERLAP / rj

        def pt(r, a):
            return (r * math.cos(a), r * math.sin(a))
        x, y = pt(rj + hw[0], 0.0)
        s = "M%s %s" % (f2(x), f2(y))
        for n in range(len(spans)):
            r = rj + hw[n]
            x, y = pt(r, th[n + 1])
            s += "A%s %s 0 0 1 %s %s" % (f2(r), f2(r), f2(x), f2(y))
            if n + 1 < len(spans):
                x, y = pt(rj + hw[n + 1], th[n + 1])
                s += "L%s %s" % (f2(x), f2(y))
        x, y = pt(rj - hw[-1], th[-1])
        s += "L%s %s" % (f2(x), f2(y))
        for n in range(len(spans) - 1, -1, -1):
            r = rj - hw[n]
            x, y = pt(r, th[n])
            s += "A%s %s 0 0 0 %s %s" % (f2(r), f2(r), f2(x), f2(y))
            if n > 0:
                x, y = pt(rj - hw[n - 1], th[n])
                s += "L%s %s" % (f2(x), f2(y))
        d += s + "Z"
        inner = rj - max(hw)
        x_min = min(x_min, inner * math.cos(th[-1]))
        x_max = max(x_max, rj + max(hw))
        y_max = max(y_max, (rj + max(hw)) * math.sin(th[-1]))
        y_min = min(y_min, (rj + max(hw)) * math.sin(th[0]))
    left = math.floor(x_min - 1)
    right = math.ceil(x_max + 1)
    top = math.floor(y_min)
    bottom = math.ceil(y_max + 1)
    return svg(right - left, bottom - top, fill(d), (left, top, right - left, bottom - top)), (left, top)


def main():
    os.makedirs(OUT, exist_ok=True)
    written = []

    def put(name, text):
        with open(os.path.join(OUT, name), "w") as f:
            f.write(text)
        written.append((name, len(text)))

    only = set(sys.argv[2:])
    for name, sizes in SIZES.items():
        for size in sizes:
            if only and name not in only:
                continue
            for layer, text in figure(name, size).items():
                put("%s-%d.%s.svg" % (name, size, layer), text)
    if not only or "aqueduct" in only:
        for layer, text in aqueduct().items():
            put("aqueduct.%s.svg" % layer, text)
    if not only or "dome" in only:
        text, (left, top) = dome_wedge()
        put("dome-wedge.svg", text)
        print("dome-wedge: its box's corner is (%d, %d) points from the eye (start_page::DOME_LEFT, DOME_TOP)"
              % (left, top))
    for name, n in written:
        print("%-28s %7d" % (name, n))


if __name__ == "__main__":
    main()
