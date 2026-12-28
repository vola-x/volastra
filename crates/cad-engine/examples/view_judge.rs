//! Which of several projections of one view of a part is right where they
//! differ, told without the hidden-line code.
//!
//! Each model edge drawn otherwise is walked in space. At each place of it in
//! the view, every part of the edge that lies there is found (a circle seen
//! edge-on doubles back: two parts, one line), and from each part rays go to
//! the viewer: nine, from three hairs in front of the edge, and from an eighth
//! of each to either side in the view. All nine stopped by a face: that part is
//! hidden. None stopped: it is seen. Else it is within a hair of an outline
//! and is not told. A drawing is wrong at a place where what it draws there,
//! so many lines seen and so many hidden, cannot be what the parts told make
//! it; where neither drawing is wrong, or a part not told could be either,
//! the length is counted apart, never as right.
//!
//! A line of a face's outline is of no edge of the model. Beside it, on the
//! side the face is, a ray runs through the face twice, close together, where
//! it turns away; the nearer of the two is where the outline is, and is seen or
//! hidden as an edge's point is, by every other face and by the face itself
//! further on. Looked for at three distances from the line, which must agree.
//!
//! The projections are `project_view`'s (`PROJECT_OUT`), the first held to
//! each of the others.
//!
//! `cargo run --release -p cad-engine --example view_judge -- part.vola front first.json other.json...`
//! `... -- part.vola front who "Edge12"` names the faces before an edge, and
//! `... -- part.vola front look x0,y0,x1,y1 900 out.pgm` (or `all`) shades what is seen.
//! `... -- part.vola front gaps first.json other.json` looks where a line the first
//! draws seen is not in the other, and neither is any other line: where the part, as
//! its mesh has it, ends between the line's two sides, or drops away behind, an
//! outline may pass and a line be missing. It points, `look` shows.
//! `... --example view_judge -- known` checks the judge itself on solids whose
//! lines are worked out by hand.
use cad_engine::Engine;
use cad_occt::{Cancel, Kind, Shape, solids};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::TAU;
use std::sync::Mutex;

type P2 = [f64; 2];
type P3 = [f64; 3];

/// How far in front of the edge the rays start (mm).
const HAIRS: [f64; 3] = [2e-3, 1e-2, 5e-2];
/// How much of that they start to its sides: less, or on a face that slants
/// away from the view they would start inside it.
const ASIDE: f64 = 0.125;
/// The stretches an edge is walked in.
const STRETCHES: usize = 1200;
/// How far a drawn line may be from the edge it draws, across it (mm): the
/// drawing's own lines are within a hundredth.
const ACROSS: f64 = 0.03;
/// How far past its end a line still counts as there (mm).
const PAST: f64 = 1e-4;

fn frame(view: &str) -> (P3, P3) {
    let (toward, right): (P3, P3) = match view {
        "top" => ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        "bottom" => ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
        "front" => ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]),
        "back" => ([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]),
        "right" => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        "left" => ([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        "iso" => ([1.0, -1.0, 1.0], [1.0, 1.0, 0.0]),
        other => panic!("no view {other}"),
    };
    (unit(toward), unit(right))
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: P3) -> P3 {
    let n = dot(a, a).sqrt();
    a.map(|c| c / n)
}

/// `a` and so much of `b`.
fn along(a: P3, b: P3, t: f64) -> P3 {
    std::array::from_fn(|i| a[i] + b[i] * t)
}

/// Which faces the ray through a place of the view comes near, from a mesh of
/// each, a twentieth of a millimetre off it at most: only those are then asked
/// exactly. A face that could not be meshed is always asked.
struct Near {
    lo: P2,
    cell: f64,
    across: usize,
    /// The triangles of each cell: the face, where it lies in the view, its
    /// nearest to the viewer and each corner's depth.
    cells: Vec<Vec<(u32, [P2; 3], f64, [f64; 3])>>,
    always: Vec<u32>,
}

/// How far from a face's mesh a ray may be and the face still be asked (mm).
const NEAR: f64 = 0.2;

impl Near {
    fn of(faces: &[(Shape, P3, P3)], toward: P3, right: P3, up: P3) -> Near {
        let made: Vec<Option<Vec<([P2; 3], [f64; 3])>>> = faces
            .par_iter()
            .map(|(face, _, _)| {
                let params = cad_occt::MeshParams::faces_only(0.05);
                let mesh = cad_occt::mesh_shape(face, &params, &Cancel::new()).ok()?;
                let m =
                    (0..=1).find_map(|p| mesh.merged(p).ok().filter(|m| !m.facets.is_empty()))?;
                let all = m.facets.iter().map(|f| {
                    let p = f.map(|i| m.points[i as usize]);
                    let deep = p.map(|p| dot(p, toward));
                    (p.map(|p| [dot(p, right), dot(p, up)]), deep)
                });
                Some(all.collect())
            })
            .collect();
        let points = made.iter().flatten().flatten().flat_map(|t| t.0);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in points {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k] - 1.0);
                hi[k] = hi[k].max(p[k] + 1.0);
            }
        }
        let across = 400;
        let cell = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / across as f64).max(1e-3);
        let mut out = Near {
            lo,
            cell,
            across,
            cells: vec![vec![]; across * across],
            always: vec![],
        };
        for (i, triangles) in made.into_iter().enumerate() {
            let Some(triangles) = triangles else {
                out.always.push(i as u32);
                continue;
            };
            for (t, deep) in triangles {
                let far = deep.into_iter().fold(f64::NEG_INFINITY, f64::max);
                let span = |k: usize| {
                    let a = t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min) - NEAR;
                    let b = t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) + NEAR;
                    let at = |c: f64| (((c - lo[k]) / cell).max(0.0) as usize).min(across - 1);
                    at(a)..=at(b)
                };
                for y in span(1) {
                    for x in span(0) {
                        out.cells[y * across + x].push((i as u32, t, far, deep));
                    }
                }
            }
        }
        out
    }

    /// How far toward the viewer the mesh is at `q`.
    fn depth(&self, q: P2) -> Option<f64> {
        let at =
            |k: usize| (((q[k] - self.lo[k]) / self.cell).max(0.0) as usize).min(self.across - 1);
        let here = &self.cells[at(1) * self.across + at(0)];
        let on = |(_, t, _, deep): &(u32, [P2; 3], f64, [f64; 3])| {
            let turn =
                |a: P2, b: P2, c: P2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            let all = turn(t[0], t[1], t[2]);
            let k = [
                turn(t[1], t[2], q),
                turn(t[2], t[0], q),
                turn(t[0], t[1], q),
            ];
            let k = k.map(|k| k / all);
            (all.abs() > 1e-12 && k.iter().all(|k| *k >= -1e-9))
                .then(|| (0..3).map(|i| k[i] * deep[i]).sum::<f64>())
        };
        here.iter().filter_map(on).max_by(f64::total_cmp)
    }

    /// The faces near the ray from depth `from` on, each once.
    fn faces(&self, q: P2, from: f64) -> Vec<u32> {
        let mut out = self.always.clone();
        let at = |k: usize| (q[k] - self.lo[k]) / self.cell;
        let (x, y) = (at(0), at(1));
        if x >= 0.0 && y >= 0.0 && (x as usize) < self.across && (y as usize) < self.across {
            for (face, t, far, _) in &self.cells[y as usize * self.across + x as usize] {
                if *far >= from - NEAR && !out.contains(face) && beside(q, t) {
                    out.push(*face);
                }
            }
        }
        out
    }
}

/// Whether `q` is in the triangle or within `NEAR` of it.
fn beside(q: P2, t: &[P2; 3]) -> bool {
    let turn = |a: P2, b: P2| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
    let s = [turn(t[0], t[1]), turn(t[1], t[2]), turn(t[2], t[0])];
    if s.iter().all(|c| *c >= 0.0) || s.iter().all(|c| *c <= 0.0) {
        return true;
    }
    (0..3).any(|i| {
        let (a, b) = (t[i], t[(i + 1) % 3]);
        let (d, e) = ([b[0] - a[0], b[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
        let l = d[0] * d[0] + d[1] * d[1];
        let k = if l > 0.0 {
            ((e[0] * d[0] + e[1] * d[1]) / l).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (e[0] - d[0] * k).hypot(e[1] - d[1] * k) <= NEAR
    })
}

/// What stops a ray: every face of the bodies, with its box.
struct Faces {
    near: Near,
    all: Vec<(Shape, P3, P3)>,
    toward: P3,
    right: P3,
    up: P3,
}

impl Faces {
    fn of(bodies: &[Shape], view: &str) -> Faces {
        let (toward, right) = frame(view);
        let mut all = vec![];
        for b in bodies {
            let n = b.count(Kind::Face);
            for i in 1..=n {
                let f = b.sub_shape(Kind::Face, i).expect("a face");
                let (lo, hi) = f.bound_box().expect("its box");
                all.push((f, lo.map(|c| c - 1e-3), hi.map(|c| c + 1e-3)));
            }
        }
        let up = cross(toward, right);
        Faces {
            near: Near::of(&all, toward, right, up),
            all,
            toward,
            right,
            up,
        }
    }

    fn flat(&self, p: P3) -> P2 {
        [dot(p, self.right), dot(p, self.up)]
    }

    /// Whether a face stops the ray from `from` to the viewer.
    fn stops(&self, from: P3) -> bool {
        let asked = self.near.faces(self.flat(from), dot(from, self.toward));
        asked.into_iter().any(|i| {
            let (face, lo, hi) = &self.all[i as usize];
            let (mut near, mut far) = (0.0f64, 1e6f64);
            for i in 0..3 {
                if self.toward[i].abs() < 1e-12 {
                    if from[i] < lo[i] || from[i] > hi[i] {
                        return false;
                    }
                    continue;
                }
                let a = (lo[i] - from[i]) / self.toward[i];
                let b = (hi[i] - from[i]) / self.toward[i];
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
            near <= far && solids::line_hits(face, from, along(from, self.toward, far + 1.0))
        })
    }

    /// The depths at which the ray through `q` runs through face `i`, near
    /// first to far, to a ten-thousandth of a millimetre.
    fn through(&self, i: usize, q: P2) -> Vec<f64> {
        let (face, lo, hi) = &self.all[i];
        let at = |depth: f64| -> P3 {
            std::array::from_fn(|k| {
                q[0] * self.right[k] + q[1] * self.up[k] + depth * self.toward[k]
            })
        };
        let corner = |k: usize| -> P3 {
            std::array::from_fn(|i| if k >> i & 1 == 0 { lo[i] } else { hi[i] })
        };
        let depths: Vec<f64> = (0..8).map(|k| dot(corner(k), self.toward)).collect();
        let near = depths.iter().copied().fold(f64::INFINITY, f64::min) - 0.1;
        let far = depths.iter().copied().fold(f64::NEG_INFINITY, f64::max) + 0.1;
        let mut found = vec![];
        let mut open = vec![(near, far)];
        while let Some((a, b)) = open.pop() {
            if !solids::line_hits(face, at(a), at(b)) {
                continue;
            }
            if b - a < 1e-4 {
                found.push(0.5 * (a + b));
                continue;
            }
            let half = 0.5 * (a + b);
            open.push((a, half));
            open.push((half, b));
        }
        found.sort_by(f64::total_cmp);
        found.dedup_by(|a, b| *a - *b < 3e-4);
        found
    }

    /// Whether face `i`'s outline is seen at `q`, where it runs along `d`;
    /// none where that cannot be told.
    fn outline_seen(&self, i: usize, q: P2, d: P2) -> Option<bool> {
        let long = d[0].hypot(d[1]);
        let mut answer = None;
        for aside in [5e-3, 1e-2, 2e-2] {
            // the face is on one side of its outline
            let twice: Vec<Vec<f64>> = [aside, -aside]
                .iter()
                .map(|s| {
                    let q = [q[0] - d[1] / long * s, q[1] + d[0] / long * s];
                    self.through(i, q)
                })
                .collect();
            let turn = |t: &[f64]| -> Option<f64> {
                t.windows(2)
                    .map(|w| (w[1] - w[0], w[1]))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|t| t.1)
            };
            let (side, depth) = match (twice[0].len(), twice[1].len()) {
                (a, b) if a >= b + 2 => (aside, turn(&twice[0])?),
                (a, b) if b >= a + 2 => (-aside, turn(&twice[1])?),
                _ => return None,
            };
            let p: P3 = std::array::from_fn(|k| {
                (q[0] - d[1] / long * side) * self.right[k]
                    + (q[1] + d[0] / long * side) * self.up[k]
                    + (depth + 2e-3) * self.toward[k]
            });
            let stopped = self.stops(p);
            if *answer.get_or_insert(stopped) != stopped {
                return None;
            }
        }
        answer.map(|stopped| !stopped)
    }

    /// Whether the edge is seen at `p`, where it runs along `d` in the view;
    /// none within a hair of an outline.
    fn seen(&self, p: P3, d: P2) -> Option<bool> {
        let long = d[0].hypot(d[1]);
        let side: P3 = std::array::from_fn(|i| (-d[1] * self.right[i] + d[0] * self.up[i]) / long);
        let mut answer = None;
        for hair in HAIRS {
            for s in [0.0, hair * ASIDE, -hair * ASIDE] {
                let stopped = self.stops(along(along(p, side, s), self.toward, hair));
                if *answer.get_or_insert(stopped) != stopped {
                    return None;
                }
            }
        }
        answer.map(|stopped| !stopped)
    }
}

/// Beside a line, how far from it its two sides are looked at (mm).
const BESIDE: f64 = 0.2;
/// How much deeper one side is than the other where an outline passes, and
/// within how far of it a line is then to be drawn (mm). A rounding falls away
/// as steeply beside its own outline as a small step does: by less than the
/// first, so there a line further off counts.
const PASSES: [(f64, f64); 2] = [(5.0, 0.3), (1.0, 2.0)];

impl Faces {
    /// How much deeper the part is on one side of `q` than on the other,
    /// across `d`, as its mesh has it, which is within a twentieth of a
    /// millimetre of its faces: without end where it ends there.
    fn drop(&self, q: P2, d: P2) -> f64 {
        let long = d[0].hypot(d[1]);
        let aside = |s: f64| [q[0] - d[1] / long * s, q[1] + d[0] / long * s];
        match [BESIDE, -BESIDE].map(|s| self.near.depth(aside(s))) {
            [None, None] => 0.0,
            [Some(a), Some(b)] => (a - b).abs(),
            _ => f64::INFINITY,
        }
    }
}

/// The seen lines, by where they are.
struct Laid(HashMap<(i64, i64), Vec<[P2; 2]>>);

impl Laid {
    const CELL: f64 = 5.0;

    fn of(d: &Drawing) -> Laid {
        let mut out: HashMap<(i64, i64), Vec<[P2; 2]>> = HashMap::new();
        let at = |c: f64| (c / Laid::CELL).floor() as i64;
        for w in d
            .lines
            .values()
            .flat_map(|l| &l.0[0])
            .flat_map(|b| b.windows(2))
        {
            let span = |k: usize| {
                let (a, b) = (w[0][k].min(w[1][k]), w[0][k].max(w[1][k]));
                at(a - PASSES[1].1)..=at(b + PASSES[1].1)
            };
            for x in span(0) {
                for y in span(1) {
                    out.entry((x, y)).or_default().push([w[0], w[1]]);
                }
            }
        }
        Laid(out)
    }

    /// Whether a line is within `within` of `q`.
    fn has(&self, q: P2, within: f64) -> bool {
        let at = |c: f64| (c / Laid::CELL).floor() as i64;
        let near = self.0.get(&(at(q[0]), at(q[1])));
        near.into_iter().flatten().any(|[a, b]| {
            let (d, e) = ([b[0] - a[0], b[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
            let l = (d[0] * d[0] + d[1] * d[1]).max(1e-18);
            let k = ((e[0] * d[0] + e[1] * d[1]) / l).clamp(0.0, 1.0);
            (e[0] - d[0] * k).hypot(e[1] - d[1] * k) <= within
        })
    }
}

/// Where a line of `first` is missing from `other`: an outline passes and
/// nothing is drawn.
fn gaps(path: &str, view: &str, first: &str, other: &str) {
    let faces = Faces::of(&part(path).shapes, view);
    let (first, other) = (Drawing::read(first), Laid::of(&Drawing::read(other)));
    let (mut lost, mut missing) = (0.0, 0.0);
    for (source, lines) in &first.lines {
        let mut places = vec![];
        for w in lines.0[0].iter().flat_map(|b| b.windows(2)) {
            let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
            let long = d[0].hypot(d[1]);
            let n = (long / 0.25).ceil().clamp(1.0, 4000.0);
            for k in 0..n as usize {
                let t = (k as f64 + 0.5) / n;
                let q = [w[0][0] + d[0] * t, w[0][1] + d[1] * t];
                if !other.has(q, PASSES[0].1) {
                    places.push((q, d, long / n));
                }
            }
        }
        let ends: Vec<(P2, f64)> = places
            .par_iter()
            .filter(|(q, d, _)| {
                let drop = faces.drop(*q, *d);
                PASSES
                    .iter()
                    .any(|(least, within)| drop > *least && !other.has(*q, *within))
            })
            .map(|(q, _, l)| (*q, *l))
            .collect();
        lost += places.iter().map(|p| p.2).sum::<f64>();
        let long: f64 = ends.iter().map(|e| e.1).sum();
        missing += long;
        if long > 0.02 {
            let at = ends[ends.len() / 2].0;
            println!(
                "LOOK {source}: {long:.3} mm, about ({:.2}, {:.2})",
                at[0], at[1]
            );
        }
    }
    let near = PASSES[0].1;
    println!("gone, no line within {near} mm: {lost:.3} mm; to be looked at: {missing:.3} mm");
}

/// A line in the view, cut where it turns back on itself.
fn branches(line: &[P2]) -> Vec<Vec<P2>> {
    let mut out: Vec<Vec<P2>> = vec![];
    let mut last: Option<P2> = None;
    for w in line.windows(2) {
        let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        if d[0].hypot(d[1]) < 1e-9 {
            continue;
        }
        let back = last.is_some_and(|l| l[0] * d[0] + l[1] * d[1] < 0.0);
        if last.is_none() || back {
            out.push(vec![w[0]]);
        }
        out.last_mut().expect("begun").push(w[1]);
        last = Some(d);
    }
    out
}

/// Whether the branch runs through `q`, and where: the stretch and how far
/// along it.
fn runs_through(q: P2, branch: &[P2]) -> Option<(usize, f64)> {
    let n = branch.len() - 1;
    let mut best: Option<(f64, usize, f64)> = None;
    for (i, w) in branch.windows(2).enumerate() {
        let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let e = [q[0] - w[0][0], q[1] - w[0][1]];
        let l = d[0].hypot(d[1]);
        let t = (e[0] * d[0] + e[1] * d[1]) / l;
        // past an end of the branch it is not there; past an end of a
        // stretch the next one is
        if (i == 0 && t < -PAST) || (i == n - 1 && t > l + PAST) {
            continue;
        }
        let t = t.clamp(0.0, l);
        let off = (e[0] - d[0] * t / l).hypot(e[1] - d[1] * t / l);
        if off <= ACROSS && best.is_none_or(|b| off < b.0) {
            best = Some((off, i, t / l));
        }
    }
    best.map(|(_, i, t)| (i, t))
}

fn number(v: &Value, k: &str) -> f64 {
    v[k].as_f64().expect("a number")
}

fn point(v: &Value) -> P2 {
    [v[0].as_f64().expect("x"), v[1].as_f64().expect("y")]
}

/// The drawn curve as points.
fn drawn(c: &Value) -> Vec<P2> {
    let round = |major: f64, minor: f64, turn: f64, from: f64, to: f64| {
        let o = point(&c["center"]);
        let sweep = match (to - from).rem_euclid(TAU) {
            s if s < 1e-12 => TAU,
            s => s,
        };
        (0..=1440)
            .map(|i| {
                let a = from + sweep * f64::from(i) / 1440.0;
                let (x, y) = (major * a.cos(), minor * a.sin());
                [
                    o[0] + x * turn.cos() - y * turn.sin(),
                    o[1] + x * turn.sin() + y * turn.cos(),
                ]
            })
            .collect::<Vec<_>>()
    };
    let n = |k| number(c, k);
    match c["kind"].as_str().expect("a kind") {
        "line" => vec![point(&c["start"]), point(&c["end"])],
        "polyline" => c["points"]
            .as_array()
            .expect("points")
            .iter()
            .map(point)
            .collect(),
        "circle" => round(n("radius"), n("radius"), 0.0, 0.0, 0.0),
        "arc" => round(n("radius"), n("radius"), 0.0, n("start"), n("end")),
        "ellipse" => round(n("major"), n("minor"), n("rotation"), 0.0, 0.0),
        "elliptic_arc" => round(n("major"), n("minor"), n("rotation"), n("start"), n("end")),
        other => panic!("no curve {other}"),
    }
}

/// An edge's lines in one drawing: seen, and hidden, each cut where it turns
/// back.
#[derive(Default)]
struct Lines([Vec<Vec<P2>>; 2]);

impl Lines {
    /// How many run through `q`: seen, hidden.
    fn at(&self, q: P2) -> [usize; 2] {
        [0, 1].map(|k| {
            self.0[k]
                .iter()
                .filter(|b| runs_through(q, b).is_some())
                .count()
        })
    }
}

/// One projection: each source's curves as they are written, and its lines.
#[derive(Default)]
struct Drawing {
    whole: BTreeMap<String, Vec<String>>,
    lines: BTreeMap<String, Lines>,
}

impl Drawing {
    fn of(v: &Value) -> Drawing {
        let mut d = Drawing::default();
        for c in v["curves"].as_array().expect("curves") {
            let source = c["source"].as_str().unwrap_or("none");
            let source = match c["component"].as_str() {
                Some(component) => format!("{component} {source}"),
                None => source.to_string(),
            };
            d.whole
                .entry(source.clone())
                .or_default()
                .push(c.to_string());
            d.lines.entry(source).or_default().0[usize::from(c["visible"] != true)]
                .extend(branches(&drawn(&c["curve"])));
        }
        d.whole.values_mut().for_each(|w| w.sort());
        d
    }

    fn read(path: &str) -> Drawing {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        Drawing::of(&serde_json::from_slice(&bytes).expect("JSON"))
    }

    fn long(&self, source: &str) -> f64 {
        let sum = |b: &Vec<P2>| -> f64 {
            b.windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum()
        };
        self.lines
            .get(source)
            .map_or(0.0, |l| l.0.iter().flatten().map(sum).sum())
    }
}

/// Lengths in the view where two drawings differ (mm).
#[derive(Clone, Copy, Default)]
struct Told {
    first: f64,
    other: f64,
    neither: f64,
    not_told: f64,
    /// Of `first` and `other`, what looks the same on paper: both draw a seen
    /// line there, and differ in what lies under it.
    under_first: f64,
    under_other: f64,
}

impl Told {
    fn add(&mut self, o: Told) {
        self.first += o.first;
        self.other += o.other;
        self.neither += o.neither;
        self.not_told += o.not_told;
        self.under_first += o.under_first;
        self.under_other += o.under_other;
    }

    fn all(&self) -> f64 {
        self.first + self.other + self.neither + self.not_told
    }
}

/// An edge walked: `at[2 k]` to `at[2 k + 2]` is a stretch, `at[2 k + 1]` its
/// middle; what is known of each middle (seen, hidden, not told), kept.
struct Walk {
    at: Vec<P3>,
    flat: Vec<P2>,
    /// The stretches of each branch in the view, first to last.
    branch: Vec<(usize, usize)>,
    known: Mutex<HashMap<usize, Option<bool>>>,
}

impl Walk {
    fn of(at: Vec<P3>, faces: &Faces) -> Walk {
        let flat: Vec<P2> = at.iter().map(|p| faces.flat(*p)).collect();
        let step = |k: usize| {
            let (a, b) = (flat[2 * k], flat[2 * k + 2]);
            [b[0] - a[0], b[1] - a[1]]
        };
        let mut branch: Vec<(usize, usize)> = vec![];
        let mut last: Option<P2> = None;
        for k in 0..(at.len() - 1) / 2 {
            let d = step(k);
            if d[0].hypot(d[1]) < 1e-9 {
                continue;
            }
            if last.is_some_and(|l| l[0] * d[0] + l[1] * d[1] >= 0.0) {
                branch.last_mut().expect("begun").1 = k;
            } else {
                branch.push((k, k));
            }
            last = Some(d);
        }
        Walk {
            at,
            flat,
            branch,
            known: Mutex::default(),
        }
    }

    /// The stretches of the edge that lie at `q`.
    fn there(&self, q: P2) -> Vec<usize> {
        self.branch
            .iter()
            .filter_map(|&(from, to)| {
                let line: Vec<P2> = (from..=to + 1).map(|k| self.flat[2 * k]).collect();
                runs_through(q, &line).map(|(i, _)| from + i)
            })
            .collect()
    }

    fn seen(&self, k: usize, faces: &Faces) -> Option<bool> {
        if let Some(known) = self.known.lock().expect("no panic").get(&k) {
            return *known;
        }
        let (a, b) = (self.flat[2 * k], self.flat[2 * k + 2]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let seen = match d[0].hypot(d[1]) > 1e-9 {
            true => faces.seen(self.at[2 * k + 1], d),
            false => None,
        };
        self.known.lock().expect("no panic").insert(k, seen);
        seen
    }

    fn judge(&self, first: &Lines, other: &Lines, faces: &Faces) -> Told {
        let stretches: Vec<usize> = self.branch.iter().flat_map(|&(a, b)| a..=b).collect();
        stretches
            .par_iter()
            .map(|&k| {
                let q = self.flat[2 * k + 1];
                let (a, b) = (first.at(q), other.at(q));
                let mut told = Told::default();
                if a == b {
                    return told;
                }
                let there = self.there(q);
                let (x, y) = (self.flat[2 * k], self.flat[2 * k + 2]);
                // each place is come to once for each part of the edge there
                let long = (y[0] - x[0]).hypot(y[1] - x[1]) / there.len().max(1) as f64;
                let known: Vec<Option<bool>> = there.iter().map(|&j| self.seen(j, faces)).collect();
                let n = |what| known.iter().filter(|k| **k == what).count();
                let (seen, untold) = (n(Some(true)), n(None));
                // as many lines as the edge has parts there, and as many of
                // them seen as can be
                let can_be = |d: [usize; 2]| {
                    d[0] + d[1] == there.len() && d[0] >= seen && d[0] <= seen + untold
                };
                *match (can_be(a), can_be(b)) {
                    (true, false) => &mut told.first,
                    (false, true) => &mut told.other,
                    (false, false) => &mut told.neither,
                    (true, true) => &mut told.not_told,
                } = long;
                if a[0] > 0 && b[0] > 0 {
                    told.under_first = told.first;
                    told.under_other = told.other;
                }
                told
            })
            .reduce(Told::default, |mut a, b| {
                a.add(b);
                a
            })
    }
}

/// A face's outlines, drawn otherwise by two drawings: walked as they are
/// drawn, each of the first's lines and then what the other alone has.
fn judge_outline(face: usize, first: &Lines, other: &Lines, faces: &Faces) -> Told {
    let both = first.0.iter().flatten().map(|l| (l, false));
    let both: Vec<_> = both
        .chain(other.0.iter().flatten().map(|l| (l, true)))
        .collect();
    let mut places: Vec<(P2, P2, bool)> = vec![];
    for (line, of_other) in both {
        for w in line.windows(2) {
            let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
            let n = (d[0].hypot(d[1]) / 0.25).ceil().max(1.0);
            for k in 0..n as usize {
                let t = (k as f64 + 0.5) / n;
                let q = [w[0][0] + d[0] * t, w[0][1] + d[1] * t];
                places.push((q, d.map(|c| c / n), of_other));
            }
        }
    }
    // a long outline at so many places, each for the length round it
    let every = places.len().div_ceil(600).max(1);
    let places: Vec<_> = places
        .into_iter()
        .skip(every / 2)
        .step_by(every)
        .map(|(q, d, o)| (q, d.map(|c| c * every as f64), o))
        .collect();
    places
        .par_iter()
        .map(|&(q, d, of_other)| {
            let (a, b) = (first.at(q), other.at(q));
            let mut told = Told::default();
            // the other's, where the first has a line too, was come to
            if a == b || (of_other && a[0] + a[1] > 0) {
                return told;
            }
            let long = d[0].hypot(d[1]) / if of_other { 1 } else { a[0] + a[1] } as f64;
            let right = |x: [usize; 2], seen: bool| x == if seen { [1, 0] } else { [0, 1] };
            *match faces.outline_seen(face, q, d) {
                None => &mut told.not_told,
                Some(seen) => match (right(a, seen), right(b, seen)) {
                    (true, false) => &mut told.first,
                    (false, true) => &mut told.other,
                    _ => &mut told.neither,
                },
            } = long;
            told
        })
        .reduce(Told::default, |mut a, b| {
            a.add(b);
            a
        })
}

fn walk(shape: &Shape, edge: u32, faces: &Faces) -> Walk {
    let n = 2 * STRETCHES as u32 + 1;
    Walk::of(
        shape.edge_points(edge, n).expect("the edge's points"),
        faces,
    )
}

fn say(name: &str, t: Told) {
    println!(
        "{name}: {:.3} mm drawn otherwise: the first right on {:.3}, this one on {:.3}, neither on {:.3}, not told {:.3} (under a seen line: {:.3}, {:.3})",
        t.all(),
        t.first,
        t.other,
        t.neither,
        t.not_told,
        t.under_first,
        t.under_other
    );
}

/// The model from the eye between two corners of the view, shaded from a mesh of
/// it, as a picture (PGM) `wide` points across: to lay beside the lines, never to
/// judge by. All of the view where the corners are none.
fn look(path: &str, view: &str, corners: Option<[f64; 4]>, wide: usize, to: &str) {
    let Model { shapes, .. } = part(path);
    let (toward, right) = frame(view);
    let up = cross(toward, right);
    let light = unit(along(along(toward, up, 0.5), right, -0.35));
    // each triangle in the view, with its depths and how light it is
    let triangles: Vec<([P3; 3], f64)> = shapes
        .par_iter()
        .flat_map_iter(|shape| {
            let params = cad_occt::MeshParams::faces_only(0.05);
            let mesh = cad_occt::mesh_shape(shape, &params, &Cancel::new()).expect("a mesh");
            let mut out = vec![];
            for part in 0.. {
                let Ok(m) = mesh.merged(part) else { break };
                for f in &m.facets {
                    let p = f.map(|i| m.points[i as usize]);
                    let a: P3 = std::array::from_fn(|k| p[1][k] - p[0][k]);
                    let b: P3 = std::array::from_fn(|k| p[2][k] - p[0][k]);
                    let n = cross(a, b);
                    let long = dot(n, n).sqrt();
                    if long > 0.0 {
                        let seen = p.map(|p| [dot(p, right), dot(p, up), dot(p, toward)]);
                        out.push((seen, (dot(n, light) / long).abs()));
                    }
                }
                if part > 0 {
                    break;
                }
            }
            out
        })
        .collect();
    let [x0, y0, x1, y1] = corners.unwrap_or_else(|| {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in triangles.iter().flat_map(|t| t.0) {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let edge = 0.02 * (hi[0] - lo[0]).max(hi[1] - lo[1]);
        [lo[0] - edge, lo[1] - edge, hi[0] + edge, hi[1] + edge]
    });
    let step = (x1 - x0) / wide as f64;
    let high = ((y1 - y0) / step).ceil() as usize;
    let mut depth = vec![f64::NEG_INFINITY; wide * high];
    let mut grey = vec![255u8; wide * high];
    for (t, bright) in &triangles {
        let q = t.map(|p| [(p[0] - x0) / step, (y1 - p[1]) / step]);
        let span = |k: usize, most: usize| {
            let a = q.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
            let b = q.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max);
            (a.floor().max(0.0) as usize)..(b.ceil().clamp(0.0, most as f64) as usize)
        };
        let turn =
            |a: P2, b: P2, c: P2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        let whole = turn(q[0], q[1], q[2]);
        if whole == 0.0 {
            continue;
        }
        for y in span(1, high) {
            for x in span(0, wide) {
                let c = [x as f64 + 0.5, y as f64 + 0.5];
                let w = [
                    turn(q[1], q[2], c) / whole,
                    turn(q[2], q[0], c) / whole,
                    turn(q[0], q[1], c) / whole,
                ];
                let d = w[0] * t[0][2] + w[1] * t[1][2] + w[2] * t[2][2];
                let at = y * wide + x;
                if w.iter().all(|w| *w >= 0.0) && d > depth[at] {
                    depth[at] = d;
                    grey[at] = (70.0 + 165.0 * bright) as u8;
                }
            }
        }
    }
    let mut out = format!("P5\n# {x0} {y0} {x1} {y1}\n{wide} {high}\n255\n").into_bytes();
    out.extend(grey);
    std::fs::write(to, out).expect("the picture written");
    println!("{x0} {y0} {x1} {y1}");
}

/// The faces before an edge of a part, at places along it: how far in front of
/// it each is, nearest first.
fn who(path: &str, view: &str, edge: &str) {
    let Model { shapes, edges, .. } = part(path);
    let faces = Faces::of(&shapes, view);
    let (body, index) = edges[edge];
    let w = walk(&shapes[body], index, &faces);
    for k in 1..20 {
        let k = STRETCHES * k / 20;
        let (p, q) = (w.at[2 * k + 1], w.flat[2 * k + 1]);
        let depth = dot(p, faces.toward);
        let mut before: Vec<(f64, usize)> = (0..faces.all.len())
            .into_par_iter()
            .filter(|&i| faces.near.faces(q, depth - 1.0).contains(&(i as u32)))
            .flat_map_iter(|i| {
                let there = faces.through(i, q);
                there.into_iter().map(move |d| (d - depth, i + 1))
            })
            .filter(|(d, _)| *d > -0.5)
            .collect();
        before.sort_by(|a, b| a.0.total_cmp(&b.0));
        let said: Vec<String> = before
            .iter()
            .take(9)
            .map(|(d, i)| format!("Face{i} {d:+.4}"))
            .collect();
        println!(
            "({:.3}, {:.3}) {:?}: {}",
            q[0],
            q[1],
            w.seen(k, &faces),
            said.join(", ")
        );
    }
}

/// What a view is of: its bodies placed, and its edges and faces as a view
/// names them (`Edge3`, or `Bracket Edge3` of an assembly's component), each
/// edge by its body and its number there, each face by its place among all.
struct Model {
    shapes: Vec<Shape>,
    edges: HashMap<String, (usize, u32)>,
    faces: HashMap<String, usize>,
}

/// The part, or the assembly with nothing in it hidden.
fn part(path: &str) -> Model {
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    e.handle("doc.open", json!({ "path": path }))
        .unwrap_or_else(|err| panic!("{}", err.message));
    let doc = e.docs.values().next().expect("a document");
    // what comes before each name, and its bodies
    let placed: Vec<(String, Vec<Shape>)> = match doc.bodies_at_bar() {
        Some(b) if !b.0.is_empty() => {
            let bodies = b.0.iter().map(|b| b.shape.shape.clone());
            vec![(String::new(), bodies.collect())]
        }
        _ => {
            let (parts, missing) = cad_engine::assembly::placed_parts(doc);
            if !missing.is_empty() {
                // a view leaves them out as well
                println!("not in it, their files missing: {missing:?}");
            }
            let moved = |p: &cad_engine::assembly::PlacedPart| {
                let bodies = p.part.bodies.iter();
                bodies
                    .map(|b| solids::moved(&b.shape.shape, p.at).expect("a body moved"))
                    .collect()
            };
            parts
                .iter()
                .map(|p| (format!("{} ", p.name.as_str()), moved(p)))
                .collect()
        }
    };
    let mut m = Model {
        shapes: vec![],
        edges: HashMap::new(),
        faces: HashMap::new(),
    };
    for (name, bodies) in placed {
        let (mut edges, mut faces) = (0, 0);
        for b in bodies {
            for i in 1..=b.count(Kind::Edge) {
                edges += 1;
                m.edges
                    .insert(format!("{name}Edge{edges}"), (m.shapes.len(), i));
            }
            for _ in 0..b.count(Kind::Face) {
                faces += 1;
                m.faces.insert(format!("{name}Face{faces}"), m.faces.len());
            }
            m.shapes.push(b);
        }
    }
    m
}

fn judge(path: &str, view: &str, files: &[String]) {
    let Model {
        shapes,
        edges,
        faces: numbers,
    } = part(path);
    let faces = Faces::of(&shapes, view);
    let first = Drawing::read(&files[0]);
    let mut walks: BTreeMap<String, Walk> = BTreeMap::new();
    for file in &files[1..] {
        println!("== {} held to {}", file, files[0]);
        let other = Drawing::read(file);
        let sources: BTreeSet<&String> = first.whole.keys().chain(other.whole.keys()).collect();
        let (mut total, mut outlines, none) = (Told::default(), Told::default(), Lines::default());
        for source in sources {
            if first.whole.get(source) == other.whole.get(source) {
                continue;
            }
            let Some(&(body, index)) = edges.get(source) else {
                let told = match numbers.get(source) {
                    Some(&f) => judge_outline(
                        f,
                        first.lines.get(source).unwrap_or(&none),
                        other.lines.get(source).unwrap_or(&none),
                        &faces,
                    ),
                    None => Told {
                        not_told: first.long(source).max(other.long(source)),
                        ..Told::default()
                    },
                };
                say(&format!("{source} (outline)"), told);
                outlines.add(told);
                continue;
            };
            let w = walks
                .entry(source.clone())
                .or_insert_with(|| walk(&shapes[body], index, &faces));
            let told = w.judge(
                first.lines.get(source).unwrap_or(&none),
                other.lines.get(source).unwrap_or(&none),
                &faces,
            );
            say(source, told);
            total.add(told);
        }
        say("in all", total);
        say("outlines in all", outlines);
    }
}

/// `value` within `within` of `wanted`, said either way.
fn check(ok: &mut bool, what: &str, value: f64, wanted: f64, within: f64) {
    let right = (value - wanted).abs() <= within;
    *ok &= right;
    println!(
        "{} {what}: {value:.4}, by hand {wanted:.4}",
        if right { "right" } else { "WRONG" }
    );
}

/// The length of the view the edges with `want` cover, by what is told.
fn lengths(shape: &Shape, faces: &Faces, want: impl Fn(P3) -> bool) -> [f64; 3] {
    let mut out = [0.0; 3];
    for edge in 1..=shape.count(Kind::Edge) {
        let w = walk(shape, edge, faces);
        for k in 0..STRETCHES {
            let (a, b) = (w.flat[2 * k], w.flat[2 * k + 2]);
            let long = (b[0] - a[0]).hypot(b[1] - a[1]);
            if long > 1e-9 && want(w.at[2 * k + 1]) {
                out[match w.seen(k, faces) {
                    Some(true) => 0,
                    Some(false) => 1,
                    None => 2,
                }] += long;
            }
        }
    }
    out
}

/// The judge held to solids whose lines are worked out by hand.
fn known() -> bool {
    let mut ok = true;
    let go = Cancel::new();
    let solid =
        |profile: &[P2], x: P3| solids::hole_proto(profile, [0.0, 0.0, 1.0], x).expect("a solid");
    println!("-- a box behind a cylinder, from the front");
    // the box |x|, |z| <= 15, 15 <= y <= 25; the cylinder's radius 10, |z| <= 30
    let front = Shape::plane_face([0.0, 15.0, 0.0], [0.0, -1.0, 0.0], 15.0).expect("a square");
    let block = cad_occt::prism(&front, [0.0, 10.0, 0.0], &go)
        .expect("a box")
        .shape;
    let post = solid(
        &[[0.0, -30.0], [10.0, -30.0], [10.0, 30.0], [0.0, 30.0]],
        [1.0, 0.0, 0.0],
    );
    let faces = Faces::of(&[block.clone(), post.clone()], "front");
    let near = |p: P3| (p[1] - 15.0).abs() < 1e-6;
    let l = lengths(&block, &faces, |p| {
        near(p) && p[2].abs() > 14.999 && p[0].abs() < 14.99
    });
    check(
        &mut ok,
        "the near level edges, seen where |x| > 10",
        l[0],
        2.0 * 2.0 * 4.99,
        0.1,
    );
    check(&mut ok, "and hidden where |x| < 10", l[1], 40.0, 0.1);
    let l = lengths(&block, &faces, |p| {
        near(p) && p[0].abs() > 14.999 && p[2].abs() < 14.99
    });
    check(
        &mut ok,
        "the near upright edges, all seen",
        l[0],
        4.0 * 14.99,
        0.1,
    );
    check(&mut ok, "none of them hidden", l[1], 0.0, 0.0);
    let l = lengths(&block, &faces, |p| p[1] > 24.999 && p[2].abs() > 14.999);
    check(
        &mut ok,
        "the far level edges, hidden where |x| < 10",
        l[1],
        40.0,
        0.1,
    );
    check(
        &mut ok,
        "elsewhere right behind the near ones: not told",
        l[2],
        20.0,
        0.1,
    );
    let l = lengths(&post, &faces, |p| p[2].abs() > 29.999 && p[1] < -0.5);
    check(
        &mut ok,
        "the near halves of the cylinder's ends, seen edge-on, none hidden",
        l[1],
        0.0,
        0.0,
    );
    check(&mut ok, "seen", l[0], 4.0 * (100.0f64 - 0.25).sqrt(), 0.1);
    let l = lengths(&post, &faces, |p| p[2].abs() > 29.999 && p[1] > 0.5);
    check(
        &mut ok,
        "their far halves are never told seen",
        l[0],
        0.0,
        0.0,
    );

    println!("-- drawings of the same, one right and one wrong");
    let line = |x0: f64, x1: f64, z: f64, seen: bool| {
        json!({"class": "sharp", "source": "Edge1", "visible": seen,
               "curve": {"kind": "line", "start": [x0, z], "end": [x1, z]}})
    };
    let edge = |s: &Shape, faces: &Faces, is: &dyn Fn(&[P3]) -> bool| -> Walk {
        let n = s.count(Kind::Edge);
        let e = (1..=n)
            .find(|&e| is(&s.edge_points(e, 5).expect("points")))
            .expect("the edge");
        walk(s, e, faces)
    };
    let held = |w: &Walk, a: Vec<Value>, b: Vec<Value>| {
        let (a, b) = (json!({"curves": a}), json!({"curves": b}));
        let (a, b) = (Drawing::of(&a), Drawing::of(&b));
        w.judge(&a.lines["Edge1"], &b.lines["Edge1"], &faces)
    };
    let w = edge(&block, &faces, &|p| {
        p.iter().all(|p| near(*p) && p[2] > 14.999)
    });
    let right = vec![
        line(-15.0, -10.0, 15.0, true),
        line(-10.0, 10.0, 15.0, false),
        line(10.0, 15.0, 15.0, true),
    ];
    let long = vec![
        line(-15.0, -10.0, 15.0, true),
        line(-10.0, 12.0, 15.0, false),
        line(12.0, 15.0, 15.0, true),
    ];
    let gap = vec![
        line(-15.0, -10.0, 15.0, true),
        line(-10.0, 10.0, 15.0, false),
        line(11.0, 15.0, 15.0, true),
    ];
    let t = held(&w, right.clone(), long.clone());
    check(
        &mut ok,
        "2 mm too much hidden: the first right",
        t.first,
        2.0,
        0.05,
    );
    check(&mut ok, "and the other nowhere", t.other, 0.0, 0.0);
    let t = held(&w, gap, right);
    check(
        &mut ok,
        "1 mm not drawn at all: the other right",
        t.other,
        1.0,
        0.05,
    );
    let w = edge(&post, &faces, &|p| p.iter().all(|p| p[2] > 29.999));
    let both = vec![
        line(-10.0, 10.0, 30.0, true),
        line(10.0, -10.0, 30.0, false),
    ];
    let none = vec![
        line(-10.0, 10.0, 30.0, false),
        line(10.0, -10.0, 30.0, false),
    ];
    let twice = vec![line(-10.0, 10.0, 30.0, true), line(10.0, -10.0, 30.0, true)];
    let t = held(&w, none, both.clone());
    check(
        &mut ok,
        "an end seen edge-on, both halves hidden: the other right",
        t.other,
        20.0,
        0.1,
    );
    let t = held(&w, twice, both);
    check(
        &mut ok,
        "both halves seen: the far one is not told",
        t.not_told,
        20.0,
        0.1,
    );

    println!("-- a tube, seen end on");
    let tube = solid(
        &[[12.0, 0.0], [20.0, 0.0], [20.0, 50.0], [12.0, 50.0]],
        [1.0, 0.0, 0.0],
    );
    let faces = Faces::of(std::slice::from_ref(&tube), "top");
    let l = lengths(&tube, &faces, |p| p[2] > 49.999);
    check(
        &mut ok,
        "the near circles, all seen",
        l[0],
        TAU * 32.0,
        0.01,
    );
    let l = lengths(&tube, &faces, |p| p[2] < 0.001);
    check(
        &mut ok,
        "the far ones right behind them, not told",
        l[2],
        TAU * 32.0,
        0.01,
    );

    println!("-- outlines: a cylinder behind a box, from the front");
    // the cylinder's radius 10, |z| <= 30, its middle 40 behind; the box |x|, |z| <= 15 before it
    let far = solids::moved(&post, cad_occt::translation([0.0, 40.0, 0.0])).expect("moved");
    let faces = Faces::of(&[far.clone(), block.clone()], "front");
    let side = (1..=far.count(Kind::Face) as usize)
        .find(|&i| {
            let (lo, hi) = far
                .sub_shape(Kind::Face, i as u32)
                .and_then(|f| f.bound_box())
                .expect("its box");
            hi[2] - lo[2] > 50.0
        })
        .expect("its side");
    let up = |z0: f64, z1: f64, seen: bool| {
        json!({"class": "silhouette", "source": "Edge1", "visible": seen,
               "curve": {"kind": "line", "start": [-10.0, z0], "end": [-10.0, z1]}})
    };
    let drawn = |a: Vec<Value>| Drawing::of(&json!({"curves": a}));
    let right = drawn(vec![
        up(-30.0, -15.0, true),
        up(-15.0, 15.0, false),
        up(15.0, 30.0, true),
    ]);
    let bare = drawn(vec![up(-30.0, 30.0, true)]);
    let short = drawn(vec![
        up(-30.0, -15.0, true),
        up(-15.0, 15.0, false),
        up(17.0, 30.0, true),
    ]);
    let t = judge_outline(
        side - 1,
        &right.lines["Edge1"],
        &bare.lines["Edge1"],
        &faces,
    );
    check(
        &mut ok,
        "its outline drawn seen behind the box: the first right",
        t.first,
        30.0,
        0.3,
    );
    check(&mut ok, "and not told", t.not_told, 0.0, 0.3);
    let t = judge_outline(
        side - 1,
        &short.lines["Edge1"],
        &right.lines["Edge1"],
        &faces,
    );
    check(
        &mut ok,
        "2 mm of it not drawn: the other right",
        t.other,
        2.0,
        0.3,
    );

    println!("-- a torus, at an angle");
    // the disc of radius 8 at x = 30, turned about z
    let disc = hole_disc();
    let ring = cad_occt::revolve(&disc, [0.0; 3], [0.0, 0.0, 1.0], TAU, &go)
        .expect("a torus")
        .shape;
    let faces = Faces::of(std::slice::from_ref(&ring), "iso");
    let mut n = [0usize; 4];
    for i in 0..60 {
        for j in 0..60 {
            let (u, v) = (
                TAU * (f64::from(i) + 0.31) / 60.0,
                TAU * (f64::from(j) + 0.17) / 60.0,
            );
            let r = 30.0 + 8.0 * v.cos();
            let p = [r * u.cos(), r * u.sin(), 8.0 * v.sin()];
            // inside the torus: nearer than 8 to its middle circle
            let depth = |p: P3| 8.0 - (p[0].hypot(p[1]) - 30.0).hypot(p[2]);
            // by hand: whether the line to the viewer comes inside it, and
            // how deep, from two hundredths of a millimetre on
            let deepest = (2..=12_000)
                .map(|k| depth(along(p, faces.toward, 0.01 * f64::from(k))))
                .fold(f64::NEG_INFINITY, f64::max);
            // within a hair of the outline by hand too
            let by_hand = match deepest {
                d if d > 0.05 => Some(false),
                d if d < -0.0005 => Some(true),
                _ => None,
            };
            n[match (faces.seen(p, [1.0, 0.0]), by_hand) {
                (Some(a), Some(b)) if a == b => 0,
                (Some(_), Some(_)) => 1,
                (None, Some(_)) => 2,
                (_, None) => 3,
            }] += 1;
        }
    }
    println!(
        "3600 points of it: {} as by hand, {} otherwise, {} not told that are told by hand, {} near the outline by hand",
        n[0], n[1], n[2], n[3]
    );
    ok && n[1] == 0 && n[0] > 3000
}

/// A disc of radius 8 round x = 30 in the plane y = 0: a cylinder's end.
fn hole_disc() -> Shape {
    let pin = solids::hole_proto(
        &[[0.0, 0.0], [8.0, 0.0], [8.0, 5.0], [0.0, 5.0]],
        [0.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
    )
    .expect("a cylinder");
    let n = pin.count(Kind::Face);
    let end = (1..=n)
        .map(|i| pin.sub_shape(Kind::Face, i).expect("a face"))
        .find(|f| f.bound_box().is_ok_and(|(_, hi)| hi[1] < 1e-3))
        .expect("its end");
    solids::moved(&end, cad_occt::translation([30.0, 0.0, 0.0])).expect("moved")
}

fn main() {
    // a ray lays the face out as triangles before it meets it: once a face
    let _kept = cad_occt::surfaces::keep_polyhedra();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["known"] {
        let ok = known();
        println!(
            "{}",
            if ok {
                "the judge is right on all of it"
            } else {
                "THE JUDGE IS WRONG"
            }
        );
        std::process::exit(i32::from(!ok));
    }
    let [path, view, files @ ..] = &args[..] else {
        panic!("a part, a view and its projections");
    };
    if let [w, edge] = files
        && w == "who"
    {
        return who(path, view, edge);
    }
    if let [w, corners, wide, to] = files
        && w == "look"
    {
        let at: Vec<f64> = corners.split(',').filter_map(|n| n.parse().ok()).collect();
        let corners = <[f64; 4]>::try_from(at).ok();
        return look(path, view, corners, wide.parse().expect("a number"), to);
    }
    if let [w, first, other] = files
        && w == "gaps"
    {
        return gaps(path, view, first, other);
    }
    judge(path, view, files);
}
