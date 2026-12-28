"""Which bodies of a part are inside another: an aircraft's camera, GPS,
motor and battery inside its pod. A Flight simulation counts them as
weight only: they are not in the air.

A body is inside another when the middle of its box is inside the
other's closed surface: a ray straight up from it crosses that surface an
odd number of times. Only pairs whose boxes nest are tried, so a wing's
hundred thousand triangles are walked for the few bodies in its box.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

from typing import Dict, List, Sequence, Tuple

Box = Tuple[List[float], List[float]]

# off any vertex or edge the ray could graze exactly (mm)
_NUDGE = (1.234e-4, 2.345e-4)


def boxes(positions: Sequence[float], triangles: Sequence[int],
          owner: Sequence[int], n: int) -> List[Box]:
    lo = [[float("inf")] * 3 for _ in range(n)]
    hi = [[float("-inf")] * 3 for _ in range(n)]
    for t in range(len(triangles) // 3):
        b = owner[t]
        for k in range(3):
            v = 3 * triangles[3 * t + k]
            for i in range(3):
                x = positions[v + i]
                if x < lo[b][i]:
                    lo[b][i] = x
                if x > hi[b][i]:
                    hi[b][i] = x
    return [(lo[b], hi[b]) for b in range(n)]


def within(a: Box, b: Box, slack: float = 0.5) -> bool:
    return all(a[0][i] >= b[0][i] - slack and a[1][i] <= b[1][i] + slack for i in range(3))


def crossings_above(p: Sequence[float], positions: Sequence[float],
                    triangles: Sequence[int], owner: Sequence[int], body: int) -> int:
    """How many of `body`'s triangles a ray from `p` straight up crosses."""
    px, py, pz = p[0] + _NUDGE[0], p[1] + _NUDGE[1], p[2]
    count = 0
    for t in range(len(triangles) // 3):
        if owner[t] != body:
            continue
        a, b, c = 3 * triangles[3 * t], 3 * triangles[3 * t + 1], 3 * triangles[3 * t + 2]
        ax, ay, bx, by, cx, cy = (positions[a], positions[a + 1], positions[b],
                                  positions[b + 1], positions[c], positions[c + 1])
        if (px < ax and px < bx and px < cx) or (px > ax and px > bx and px > cx):
            continue
        if (py < ay and py < by and py < cy) or (py > ay and py > by and py > cy):
            continue
        d = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy)
        if d == 0:
            continue
        u = ((by - cy) * (px - cx) + (cx - bx) * (py - cy)) / d
        v = ((cy - ay) * (px - cx) + (ax - cx) * (py - cy)) / d
        w = 1.0 - u - v
        if u < 0 or v < 0 or w < 0:
            continue
        z = u * positions[a + 2] + v * positions[b + 2] + w * positions[c + 2]
        if z > pz:
            count += 1
    return count


def inside_bodies(positions: Sequence[float], triangles: Sequence[int],
                  owner: Sequence[int], n: int) -> Dict[int, int]:
    """Each body inside another: its index -> the index of the smallest
    body it is inside."""
    bx = boxes(positions, triangles, owner, n)
    out: Dict[int, int] = {}
    for a in range(n):
        if bx[a][0][0] == float("inf"):
            continue
        middle = [0.5 * (bx[a][0][i] + bx[a][1][i]) for i in range(3)]
        size = [bx[a][1][i] - bx[a][0][i] for i in range(3)]
        hosts = []
        for b in range(n):
            if b == a or not within(bx[a], bx[b]):
                continue
            bsize = [bx[b][1][i] - bx[b][0][i] for i in range(3)]
            if all(size[i] >= bsize[i] for i in range(3)):
                continue  # the same box: neither is inside the other
            if crossings_above(middle, positions, triangles, owner, b) % 2 == 1:
                hosts.append((bsize[0] * bsize[1] * bsize[2], b))
        if hosts:
            out[a] = min(hosts)[1]
    return out
