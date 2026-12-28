//! Where a 3D printed body has no plastic: what its walls, its
//! solid top and bottom layers and its infill leave empty, as a volume, a
//! centre and an inertia, so a print weighs what comes off the printer and
//! balances where it does.
//!
//! The body is cut into its layers as a slicer cuts it, and each layer into
//! lines across it. On a line, the inside is the stretches between the
//! outline's crossings; the walls are what is within their thickness of the
//! outline, worked out along the line to the last digit (a side of the outline
//! thickened is a stadium, which a line cuts in one stretch); and a point is
//! in a solid top or bottom layer where one of the layers that many above or
//! below it does not have it. What is left is the infill's. No outline is
//! offset or joined, so nothing here can fail on an awkward one: a rib thinner
//! than its two walls has no infill, as printed.
//!
//! Three things more a slicer does, each found by slicing the same shapes with
//! one in common use and reading what each kind of line used:
//! - solid layers reach a little further in than the surface above or below
//!   them ([`REACH`]);
//! - the first solid layer over infill is a bridge, laid thicker than a layer
//!   ([`BRIDGE`]);
//! - infill's lines join up along the walls, plastic past the share typed
//!   ([`JOINED`]).
//!
//! The lines run at an odd angle to the part's axes. Along a wall they would
//! count it whole or not at all by where they happened to fall; across it, the
//! ends even out.

use cad_core::mass::{Empty, Printed};
use rayon::prelude::*;

/// Layers cut at most; a taller body is cut into thicker ones, its top and
/// bottom as thick as they were.
const LAYERS: usize = 1500;
/// Lines across a layer at most.
const LINES: usize = 700;
/// The lines' angle to the part's axes, radians: no wall runs so by design.
const ANGLE: f64 = 0.4323;
/// How thick a bridge over infill is, in line widths: a round strand of the
/// nozzle's width, side by side with the next.
const BRIDGE: f64 = 0.62;
/// How much of the length of the innermost wall infill's lines run along.
const JOINED: f64 = 0.24;
/// How much further in a solid layer reaches than the surface it is under or
/// over, in the distance between lines.
const REACH: f64 = 0.9;

type V3 = [f64; 3];

/// A layer's lines as stretches of x, `ends[j]` where line j's stop.
#[derive(Default)]
struct Lines {
    ends: Vec<u32>,
    spans: Vec<(f32, f32)>,
    /// How long a wall each stretch's two ends stand for, in the distance
    /// between lines: none where no wall ends it.
    walls: Vec<(f32, f32)>,
}

impl Lines {
    fn range(&self, j: usize) -> std::ops::Range<usize> {
        let from = if j == 0 { 0 } else { self.ends[j - 1] as usize };
        from..self.ends[j] as usize
    }

    fn at(&self, j: usize) -> &[(f32, f32)] {
        &self.spans[self.range(j)]
    }
}

/// Sums over a region: its volume, first and second moments about the cut's
/// own origin.
#[derive(Clone, Copy, Default)]
struct Moments {
    v: f64,
    first: V3,
    /// xx, yy, zz, xy, xz, yz.
    second: [f64; 6],
}

impl Moments {
    fn add(mut self, o: Moments) -> Moments {
        self.v += o.v;
        for i in 0..3 {
            self.first[i] += o.first[i];
        }
        for i in 0..6 {
            self.second[i] += o.second[i];
        }
        self
    }

    /// A stretch of a line at (y, z) that stands for a bar `dy` by `dz`.
    fn bar(&mut self, (a, b): (f64, f64), y: f64, z: f64, dy: f64, dz: f64) {
        let s = dy * dz;
        let (x0, x1, x2) = (
            (b - a) * s,
            (b * b - a * a) / 2.0 * s,
            (b * b * b - a * a * a) / 3.0 * s,
        );
        self.v += x0;
        self.first[0] += x1;
        self.first[1] += y * x0;
        self.first[2] += z * x0;
        self.second[0] += x2;
        self.second[1] += (y * y + dy * dy / 12.0) * x0;
        self.second[2] += (z * z + dz * dz / 12.0) * x0;
        self.second[3] += y * x1;
        self.second[4] += z * x1;
        self.second[5] += y * z * x0;
    }
}

/// The cut's axes in the part's: z along `up`, x and y at [`ANGLE`].
fn frame(up: V3) -> [V3; 3] {
    let len = up.iter().map(|v| v * v).sum::<f64>().sqrt();
    let z = if len > 0.0 {
        up.map(|v| v / len)
    } else {
        [0.0, 0.0, 1.0]
    };
    let cross = |a: V3, b: V3| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let off = if z[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let y = cross(z, off);
    let l = y.iter().map(|v| v * v).sum::<f64>().sqrt();
    let y = y.map(|v| v / l);
    let x = cross(y, z);
    let (s, c) = ANGLE.sin_cos();
    [
        [0, 1, 2].map(|i| c * x[i] + s * y[i]),
        [0, 1, 2].map(|i| c * y[i] - s * x[i]),
        z,
    ]
}

/// Where the line at `y` cuts the side from `p` to `q` thickened by `r` all
/// round.
fn stadium(p: [f64; 2], q: [f64; 2], r: f64, y: f64) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut met = |x: f64| {
        lo = lo.min(x);
        hi = hi.max(x);
    };
    for c in [p, q] {
        let d = y - c[1];
        if d.abs() <= r {
            let h = (r * r - d * d).sqrt();
            met(c[0] - h);
            met(c[0] + h);
        }
    }
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let len = dx.hypot(dy);
    if len > 0.0 && dy != 0.0 {
        for side in [r / len, -r / len] {
            let (ox, oy) = (p[0] - dy * side, p[1] + dx * side);
            let t = (y - oy) / dy;
            if (0.0..=1.0).contains(&t) {
                met(ox + t * dx);
            }
        }
    }
    (lo <= hi).then_some((lo, hi))
}

/// The stretches in both `a` and `b`, each in order and apart.
fn both(a: &[(f32, f32)], b: &[(f32, f32)], out: &mut Vec<(f32, f32)>) {
    out.clear();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (lo, hi) = (a[i].0.max(b[j].0), a[i].1.min(b[j].1));
        if lo < hi {
            out.push((lo, hi));
        }
        if a[i].1 < b[j].1 {
            i += 1;
        } else {
            j += 1;
        }
    }
}

/// A layer cut along every line: its inside, that less what is within `reach`
/// of its outline, and that less its walls.
struct Layer {
    inside: Lines,
    reached: Lines,
    left: Lines,
}

fn cut_layer(
    sides: &[[f64; 4]],
    (wall, reach): (f64, f64),
    y0: f64,
    dy: f64,
    lines: usize,
) -> Layer {
    // the first line at or past y
    let from = |y: f64| ((y - y0) / dy - 0.5).ceil().max(0.0) as usize;
    let line = |j: usize| y0 + (j as f64 + 0.5) * dy;
    let mut crossings: Vec<(u32, f32)> = vec![];
    for s in sides {
        let (lo, hi) = (s[1].min(s[3]), s[1].max(s[3]));
        for j in from(lo)..lines {
            let y = line(j);
            // the upper end is the next side's, so a corner counts once
            if y >= hi {
                break;
            }
            let x = s[0] + (s[2] - s[0]) * (y - s[1]) / (s[3] - s[1]);
            crossings.push((j as u32, x as f32));
        }
    }
    crossings.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut inside = Lines::default();
    let mut c = 0;
    for j in 0..lines as u32 {
        let first = c;
        while c < crossings.len() && crossings[c].0 == j {
            c += 1;
        }
        for pair in crossings[first..c].chunks_exact(2) {
            if pair[0].1 < pair[1].1 {
                inside.spans.push((pair[0].1, pair[1].1));
            }
        }
        inside.ends.push(inside.spans.len() as u32);
    }
    // the inside less what is within `r` of the outline
    let less = |r: f64| {
        // each side thickened, by its line, and the wall a line there stands for
        let mut near: Vec<(u32, f32, f32, f32)> = vec![];
        if r > 0.0 {
            for s in sides {
                let (p, q) = ([s[0], s[1]], [s[2], s[3]]);
                let along = (q[0] - p[0]).hypot(q[1] - p[1]) / (q[1] - p[1]).abs();
                let along = if along.is_finite() {
                    along.min(20.0)
                } else {
                    1.0
                };
                for j in from(p[1].min(q[1]) - r)..lines {
                    let y = line(j);
                    if y > p[1].max(q[1]) + r {
                        break;
                    }
                    if let Some((a, b)) = stadium(p, q, r, y) {
                        near.push((j as u32, a as f32, b as f32, along as f32));
                    }
                }
            }
            near.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        }
        let mut out = Lines::default();
        let mut w = 0;
        for j in 0..lines {
            let first = w;
            while w < near.len() && near[w].0 == j as u32 {
                w += 1;
            }
            let near = &near[first..w];
            let mut at = 0;
            for &(mut a, b) in inside.at(j) {
                // the wall that ends where the stretch now starts
                let mut before = 0.0;
                while let Some(&(_, lo, hi, along)) = near.get(at) {
                    if lo >= b {
                        break;
                    }
                    if lo > a {
                        out.spans.push((a, lo));
                        out.walls.push((before, along));
                    }
                    if hi > a {
                        a = hi;
                        before = along;
                    }
                    if a >= b {
                        // it may reach into the next stretch too
                        break;
                    }
                    at += 1;
                }
                if a < b {
                    out.spans.push((a, b));
                    out.walls.push((before, 0.0));
                }
            }
            out.ends.push(out.spans.len() as u32);
        }
        out
    };
    Layer {
        reached: less(reach),
        left: less(wall),
        inside,
    }
}

/// Where the body `corners` bound (three a triangle, closed), whose exact
/// volume is `volume`, has no plastic, printed as `print` says with `up`
/// upwards.
pub(crate) fn empty(corners: &[f32], volume: f64, print: &Printed, up: V3) -> Empty {
    let axes = frame(up);
    let points: Vec<V3> = corners
        .chunks_exact(3)
        .map(|p| axes.map(|a| (0..3).map(|i| a[i] * f64::from(p[i])).sum()))
        .collect();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &points {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let size = [0, 1, 2].map(|i| hi[i] - lo[i]);
    let some = |v: f64| v > 0.0;
    if points.is_empty() || !size.iter().all(|s| some(*s)) || !some(print.layer) {
        return Empty::default();
    }
    // thicker layers in a tall body, as many as make up its top and bottom
    let thicker = (size[2] / print.layer / LAYERS as f64).ceil().max(1.0);
    let dz = print.layer * thicker;
    let of = |n: u32| match n {
        0 => 0,
        n => (f64::from(n) / thicker).round().max(1.0) as usize,
    };
    let (top, bottom) = (of(print.top), of(print.bottom));
    let layers = (size[2] / dz).round().max(1.0) as usize;
    let (wall, reach) = (print.wall(), REACH * print.spacing());
    let fine = if wall > 0.0 { wall / 2.0 } else { print.layer };
    let lines = ((size[1] / fine).ceil() as usize).clamp(16, LINES);
    let dy = size[1] / lines as f64;
    let height = |k: usize| lo[2] + (k as f64 + 0.5) * dz;

    // the triangles each layer cuts
    let mut cut_by: Vec<Vec<u32>> = vec![vec![]; layers];
    for (t, c) in points.chunks_exact(3).enumerate() {
        let (a, b) = (
            c[0][2].min(c[1][2]).min(c[2][2]),
            c[0][2].max(c[1][2]).max(c[2][2]),
        );
        let first = ((a - lo[2]) / dz - 0.5).ceil().max(0.0) as usize;
        for (k, by) in cut_by.iter_mut().enumerate().skip(first) {
            if height(k) >= b {
                break;
            }
            by.push(t as u32);
        }
    }
    let cut: Vec<Layer> = cut_by
        .par_iter()
        .enumerate()
        .map(|(k, triangles)| {
            let z = height(k);
            let mut sides = Vec::with_capacity(triangles.len());
            for t in triangles {
                let c = &points[3 * *t as usize..][..3];
                // a corner on the plane is above it, for every triangle alike
                let mut ends = [[0.0; 2]; 2];
                let mut n = 0;
                for (p, q) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
                    if (p[2] <= z) != (q[2] <= z) && n < 2 {
                        // from the lower end, so both triangles of an edge
                        // come to the same point to the last bit
                        let (p, q) = if p[2] <= q[2] { (p, q) } else { (q, p) };
                        let t = (z - p[2]) / (q[2] - p[2]);
                        ends[n] = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
                        n += 1;
                    }
                }
                if n == 2 {
                    sides.push([ends[0][0], ends[0][1], ends[1][0], ends[1][1]]);
                }
            }
            cut_layer(&sides, (wall, reach), lo[1], dy, lines)
        })
        .collect();

    // each layer's infill: what its walls leave, less the solid layers
    let infill: Vec<Lines> = (0..layers)
        .into_par_iter()
        .map(|k| {
            let mut out = Lines::default();
            let capped = k < bottom || k + top >= layers;
            let left = &cut[k].left;
            let (mut now, mut next) = (vec![], vec![]);
            for j in 0..lines {
                now.clear();
                if !capped {
                    now.extend_from_slice(left.at(j));
                }
                for beside in (k.saturating_sub(bottom)..k).chain(k + 1..=k + top) {
                    if now.is_empty() {
                        break;
                    }
                    both(&now, cut[beside].reached.at(j), &mut next);
                    std::mem::swap(&mut now, &mut next);
                }
                // the ends that are still a wall's: each is within one of the
                // stretches the walls left, in the same order
                let mut i = left.range(j).start;
                for &(a, b) in &now {
                    while left.spans[i].1 <= a {
                        i += 1;
                    }
                    let ((from, to), (at_a, at_b)) = (left.spans[i], left.walls[i]);
                    out.spans.push((a, b));
                    out.walls.push((
                        if a == from { at_a } else { 0.0 },
                        if b == to { at_b } else { 0.0 },
                    ));
                }
                out.ends.push(out.spans.len() as u32);
            }
            out
        })
        .collect();

    // the infill's share is there, and what bridges it and joins it
    let share = print.infill.clamp(0.0, 1.0);
    let real = print.layer;
    let bridge = if share > 0.0 {
        (BRIDGE * print.line - real).max(0.0)
    } else {
        0.0
    };
    // the denser the infill, the less of it is left to join up
    let joined = if share > 0.0 {
        JOINED * (1.0 - share) * print.spacing()
    } else {
        0.0
    };
    let (solid, core) = (0..layers)
        .into_par_iter()
        .map(|k| {
            let z = height(k);
            let (mut solid, mut core) = (Moments::default(), Moments::default());
            let mut covered = vec![];
            for j in 0..lines {
                let y = lo[1] + (j as f64 + 0.5) * dy;
                let bar = |m: &mut Moments, spans: &[(f32, f32)], dz: f64| {
                    for &(a, b) in spans {
                        m.bar((f64::from(a), f64::from(b)), y, z, dy, dz);
                    }
                };
                bar(&mut solid, cut[k].inside.at(j), dz);
                let now = infill[k].at(j);
                if now.is_empty() {
                    continue;
                }
                bar(&mut core, now, dz * (1.0 - share));
                let walls = &infill[k].walls[infill[k].range(j)];
                for (&(a, b), &(at_a, at_b)) in now.iter().zip(walls) {
                    for (x, long) in [(a, at_a), (b, at_b)] {
                        // a sliver of plastic at the wall: less air
                        let (x, half) = (f64::from(x), joined * f64::from(long) / 2.0);
                        core.bar((x - half, x + half), y, z, dy, -dz);
                    }
                }
                if bridge > 0.0 && k + 1 < layers {
                    // solid above it: less air by what the bridge is thicker
                    bar(&mut core, now, -bridge);
                    both(now, infill[k + 1].at(j), &mut covered);
                    bar(&mut core, &covered, bridge);
                }
            }
            (solid, core)
        })
        .reduce(Default::default, |a, b| (a.0.add(b.0), a.1.add(b.1)));
    if !(core.v > 0.0 && solid.v > 0.0) {
        return Empty::default();
    }
    // the triangles and the lines miss a little of the body, and as much of
    // what is empty
    let k = volume / solid.v;
    let c = core.first.map(|m| m / core.v);
    let [xx, yy, zz, xy, xz, yz] = core.second;
    let about = [
        [
            yy + zz - core.v * (c[1] * c[1] + c[2] * c[2]),
            -(xy - core.v * c[0] * c[1]),
            -(xz - core.v * c[0] * c[2]),
        ],
        [
            -(xy - core.v * c[0] * c[1]),
            xx + zz - core.v * (c[0] * c[0] + c[2] * c[2]),
            -(yz - core.v * c[1] * c[2]),
        ],
        [
            -(xz - core.v * c[0] * c[2]),
            -(yz - core.v * c[1] * c[2]),
            xx + yy - core.v * (c[0] * c[0] + c[1] * c[1]),
        ],
    ];
    // back along the part's axes
    let mut inertia = [[0.0; 3]; 3];
    for (r, row) in inertia.iter_mut().enumerate() {
        for (s, v) in row.iter_mut().enumerate() {
            for i in 0..3 {
                for j in 0..3 {
                    *v += axes[i][r] * about[i][j] * axes[j][s] * k;
                }
            }
        }
    }
    Empty {
        volume: core.v * k,
        centre: [0, 1, 2].map(|i| (0..3).map(|a| axes[a][i] * c[a]).sum()),
        inertia,
    }
}
