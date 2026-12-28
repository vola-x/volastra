//! Closed regions of a sketch, for picking which of them to extrude: the areas its curves divide the plane
//! into, as a user sees them. Curves are split wherever they meet, cross,
//! touch or run along each other, so a rectangle with squares drawn in its
//! corners is three regions, and two overlapping circles are three.
//!
//! Curves are traced as polylines, split at every meeting, joined where
//! closer than [`JOIN`], and the dangling parts (open chains, a line
//! poking out of a loop) dropped. Walking the rest with the face on the
//! left gives each region's outline anticlockwise; the outline of each
//! separate group of curves comes out clockwise and is a hole in the
//! region around it. Construction geometry and points are not profile.
//!
//! The engine finds the same regions again from a point inside each
//! (`Profile::Sketch::regions`), so nothing here has to match its naming.
//!
//! Each region also knows the curves its outline runs along, each with the
//! side it lies on ([`Bound`]), so a region a feature holds is found again
//! after its curves move, where the point it was picked by is no longer in
//! it (a hole moved further than its radius):
//! [`Regions::find_again`].

use crate::geometry::point_in_polygon;
use cad_protocol::sketch::{Geometry, GeometryItem, SketchState, SpaceShape};
use std::collections::{BTreeSet, HashMap};

/// A curve a region's outline runs along: the sketch geometry's id, and
/// whether the region lies on its left as the curve runs (inside a circle,
/// which runs anticlockwise; left of a line from its start to its end).
pub type Bound = (i32, bool);

pub type Point2 = [f64; 2];

/// Joints closer than this (mm) are one point.
const JOIN: f64 = 1e-5;
/// Segments per full turn when tracing arcs, circles and ellipses.
const TURN: f64 = 128.0;
/// Regions smaller than this (mm²) are slivers between nearly touching
/// curves, not something to pick.
const SLIVER: f64 = 1e-6;

/// One region: an outline and the holes in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    /// Anticlockwise, not closed: the last point joins the first.
    pub outline: Vec<Point2>,
    /// Clockwise, each the outline of a group of curves inside this one.
    pub holes: Vec<Vec<Point2>>,
    /// mm², the holes taken out.
    pub area: f64,
    /// The curves its outline runs along, each once, in order: what it is
    /// found again by once its curves move (`Regions::find_again`). Its
    /// holes are not in it, so a hole added or taken away keeps it.
    pub bounds: Vec<Bound>,
}

/// The regions of a sketch. They do not overlap: every point of the
/// plane is in at most one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Regions {
    pub regions: Vec<Region>,
    /// Its curves make closed loops apart from one another: none crosses,
    /// touches or runs along another and none is left open, so the sketch
    /// whole is one reading of them (a loop inside another a hole in it),
    /// which a feature takes with no regions picked.
    pub apart: bool,
    /// Those no view offers, a 3D sketch's ([`Regions::find_offered`]).
    shadows: BTreeSet<usize>,
}

/// Whether a 3D sketch's curve lies in the plane its regions are read on,
/// where z is 0. An arc's three points say its plane but for a half circle's.
fn on_the_plane(shape: &SpaceShape) -> bool {
    let near = |z: f64| z.abs() <= 1e-6;
    let upright = |n: &[f64; 3]| near(n[0]) && near(n[1]);
    shape.points().iter().all(|p| near(p[2]))
        && match shape {
            SpaceShape::Arc { normal, .. } | SpaceShape::WholeCircle { normal, .. } => {
                upright(normal)
            }
            SpaceShape::Face => false,
            _ => true,
        }
}

impl Regions {
    pub fn find(state: &SketchState) -> Regions {
        let polylines: Vec<(i32, Vec<Point2>)> = state
            .geometry
            .iter()
            // an absorbed round bounds nothing: the curves either side of it
            // meet
            .filter(|g| !g.construction && !g.geometry.is_dot())
            .map(|g| (g.id.0, trace(&g.geometry)))
            .filter(|(_, p)| p.len() >= 2)
            .collect();
        let graph = Arrangement::of(&polylines);
        Regions {
            regions: graph.regions(),
            apart: graph.apart,
            shadows: BTreeSet::new(),
        }
    }

    /// [`Self::find`], knowing which of them a view may offer to pick
    /// ([`Self::offers`]). Of a 3D sketch those alone that lie in the plane its
    /// regions are read on (the Top Plane): its other curves are read there as
    /// their shadow, and a region one of them bounds, cuts or makes a hole in is
    /// nowhere on screen. The rest stay, numbered as they were:
    /// what the engine finds at a point, which a feature saved may hold.
    pub fn find_offered(state: &SketchState) -> Regions {
        let Some(space) = state.space.as_deref() else {
            return Regions::find(state);
        };
        // as seen from above, whatever view `state` was last seen from
        let from_above = |only: &dyn Fn(&SpaceShape) -> bool| {
            Regions::find(&SketchState {
                geometry: state
                    .geometry
                    .iter()
                    .zip(&space.geometry)
                    .filter(|(_, shape)| only(shape))
                    .map(|(g, shape)| GeometryItem {
                        geometry: shape.top(),
                        ..g.clone()
                    })
                    .collect(),
                ..Default::default()
            })
        };
        let mut all = from_above(&|_| true);
        // the same region with the others' shadows gone
        let flat = from_above(&on_the_plane);
        let same = |i: usize| {
            flat.at(all.inside(i))
                .is_some_and(|j| (flat.area(j) - all.area(i)).abs() <= 1e-9 * all.area(i).max(1.0))
        };
        all.shadows = (0..all.len()).filter(|i| !same(*i)).collect();
        all
    }

    /// Whether a view offers region `i` to pick ([`Self::find_offered`]).
    pub fn offers(&self, i: usize) -> bool {
        i < self.len() && !self.shadows.contains(&i)
    }

    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    pub fn len(&self) -> usize {
        self.regions.len()
    }

    /// The region under `p`.
    pub fn at(&self, p: Point2) -> Option<usize> {
        (0..self.regions.len())
            .filter(|&i| {
                let r = &self.regions[i];
                point_in_polygon(p, &r.outline) && !r.holes.iter().any(|h| point_in_polygon(p, h))
            })
            .min_by(|&a, &b| self.regions[a].area.total_cmp(&self.regions[b].area))
    }

    /// The text region `i` is a letter of, by its
    /// entity's id: the one whose own outlines hold a
    /// point inside it an odd number of times. So the hole in an O is no
    /// text's, nor is a plate drawn round the lettering, and a letter
    /// another curve crosses is the text's in each piece.
    pub fn text_of(&self, state: &SketchState, i: usize) -> Option<u32> {
        let p = self.inside(i);
        state
            .entities
            .iter()
            .filter(|e| matches!(e.source, cad_protocol::sketch::EntitySource::Text { .. }))
            .map(|e| e.id)
            .find(|n| odd_inside(&text_strokes(state, *n), p))
    }

    /// Every region that is a letter of text `n`, in order: what Extrude
    /// takes when one of them is clicked.
    pub fn of_text(&self, state: &SketchState, n: u32) -> Vec<usize> {
        let strokes = text_strokes(state, n);
        if strokes.is_empty() {
            return vec![];
        }
        (0..self.regions.len())
            .filter(|&i| odd_inside(&strokes, self.inside(i)))
            .collect()
    }

    /// Region `i`'s area, mm², its holes taken out.
    pub fn area(&self, i: usize) -> f64 {
        self.regions[i].area
    }

    /// The curves region `i`'s outline runs along ([`Region::bounds`]).
    pub fn bounds(&self, i: usize) -> &[Bound] {
        &self.regions[i].bounds
    }

    /// The region bounded by `bounds` (a region's [`Self::bounds`], perhaps
    /// of the sketch before its curves moved), `near` the point it was
    /// picked by: the region whose outline runs along the most of the same
    /// curves on the same sides, at least half of them counted with its
    /// own. Its curves come first and the point second, so a hole moved
    /// further than its radius is still that hole, and a point a pattern's
    /// pitch away, now in the next hole, does not take that one. Where the curves name no one region, the point
    /// decides, as it did before regions kept their curves, so this never
    /// loses a region the point alone finds: none matching half (its circle
    /// deleted and drawn again, a curve of a new tag), or two matching as
    /// well but not wholly (a region split in two by a line drawn across
    /// it). Two matching wholly (one curve round two regions on the same
    /// side, as a figure eight is): the one the point is in, else the
    /// nearest. With no bounds (a feature saved before regions kept them),
    /// the region the point is in.
    pub fn find_again(&self, bounds: &[Bound], near: Point2) -> Option<usize> {
        if bounds.is_empty() {
            return self.at(near);
        }
        let score = |i: usize| alike(bounds, &self.regions[i].bounds);
        let best = (0..self.len()).map(score).fold(0.0, f64::max);
        if best < 0.5 {
            return self.at(near);
        }
        let tied: Vec<usize> = (0..self.len())
            .filter(|&i| score(i) >= best - 1e-9)
            .collect();
        match tied.as_slice() {
            [one] => Some(*one),
            _ if best < 1.0 - 1e-9 => self.at(near),
            _ => {
                let held = self.at(near).filter(|i| tied.contains(i));
                held.or_else(|| {
                    tied.iter().copied().min_by(|&a, &b| {
                        dist(self.inside(a), near).total_cmp(&dist(self.inside(b), near))
                    })
                })
            }
        }
    }

    /// Where the region of `before` that `p` is in is now, in these regions
    /// (its curves moved, `find_again`).
    pub fn follow(&self, before: &Regions, p: Point2) -> Option<usize> {
        let was = before.at(p)?;
        self.find_again(before.bounds(was), p)
    }

    /// Holes in the picked regions that no picked region fills: a ring
    /// picked with the disc inside it has none.
    pub fn open_holes(&self, picked: &[usize]) -> usize {
        picked
            .iter()
            .flat_map(|&i| &self.regions[i].holes)
            .filter(|h| !picked.iter().any(|&j| point_in_polygon(self.inside(j), h)))
            .count()
    }

    /// Triangles covering region `i`, for drawing it filled.
    pub fn triangles(&self, i: usize) -> Vec<[Point2; 3]> {
        let mut out = Vec::new();
        for [a, b, c, d] in self.trapezoids(i) {
            out.push([a, b, c]);
            out.push([a, c, d]);
        }
        out
    }

    /// The centre of region `i`'s area.
    pub fn centre(&self, i: usize) -> Point2 {
        let (mut sum, mut cx, mut cy) = (0.0, 0.0, 0.0);
        for [a, b, c, d] in self.trapezoids(i) {
            for [p, q, r] in [[a, b, c], [a, c, d]] {
                let w =
                    (((q[0] - p[0]) * (r[1] - p[1])) - ((r[0] - p[0]) * (q[1] - p[1]))).abs() / 2.0;
                sum += w;
                cx += w * (p[0] + q[0] + r[0]) / 3.0;
                cy += w * (p[1] + q[1] + r[1]) / 3.0;
            }
        }
        if sum > 0.0 {
            [cx / sum, cy / sum]
        } else {
            self.regions[i]
                .outline
                .first()
                .copied()
                .unwrap_or([0.0, 0.0])
        }
    }

    /// A point inside region `i`, well clear of its edges where it can be:
    /// for a handle, a label, or to name the region to the engine. Its
    /// centre, or for a region whose centre is outside it (a frame, an L),
    /// the middle of its widest strip.
    pub fn inside(&self, i: usize) -> Point2 {
        let c = self.centre(i);
        if self.at(c) == Some(i) {
            return c;
        }
        let size =
            |t: &[Point2; 4]| ((t[1][0] - t[0][0]) + (t[2][0] - t[3][0])) * (t[3][1] - t[0][1]);
        self.trapezoids(i)
            .into_iter()
            .max_by(|a, b| size(a).total_cmp(&size(b)))
            .map(|[a, b, c, d]| {
                [
                    (a[0] + b[0] + c[0] + d[0]) / 4.0,
                    (a[1] + b[1] + c[1] + d[1]) / 4.0,
                ]
            })
            .unwrap_or(c)
    }

    /// Region `i` cut into horizontal trapezoids, even-odd between its
    /// outline and its holes: strips between successive corner heights, in
    /// which no edge starts or ends, so pairing crossings is exact.
    fn trapezoids(&self, i: usize) -> Vec<[Point2; 4]> {
        let r = &self.regions[i];
        let mut edges = Vec::new();
        for ring in std::iter::once(&r.outline).chain(&r.holes) {
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                if (a[1] - b[1]).abs() > 1e-12 {
                    edges.push(if a[1] < b[1] { (a, b) } else { (b, a) });
                }
            }
        }
        let mut ys: Vec<f64> = edges.iter().flat_map(|(a, b)| [a[1], b[1]]).collect();
        ys.sort_by(f64::total_cmp);
        ys.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
        let x_at =
            |(a, b): &(Point2, Point2), y: f64| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
        let mut out = Vec::new();
        for w in ys.windows(2) {
            let (y0, y1) = (w[0], w[1]);
            let mid = (y0 + y1) / 2.0;
            let mut across: Vec<_> = edges
                .iter()
                .filter(|(a, b)| a[1] <= y0 + 1e-12 && b[1] >= y1 - 1e-12)
                .map(|e| (x_at(e, mid), x_at(e, y0), x_at(e, y1)))
                .collect();
            across.sort_by(|p, q| p.0.total_cmp(&q.0));
            for pair in across.chunks_exact(2) {
                let (l, r) = (pair[0], pair[1]);
                out.push([[l.1, y0], [r.1, y0], [r.2, y1], [l.2, y1]]);
            }
        }
        out
    }
}

/// How alike two regions' bounds are: the curves (and sides) both have, of
/// all either has (each list in order, each curve once).
fn alike(a: &[Bound], b: &[Bound]) -> f64 {
    let both = a.iter().filter(|x| b.binary_search(x).is_ok()).count();
    let either = a.len() + b.len() - both;
    if either == 0 {
        0.0
    } else {
        both as f64 / either as f64
    }
}

/// The curves as a plane graph: every meeting a vertex, every piece
/// between meetings an edge, each once however many curves run along it.
struct Arrangement {
    points: Vec<Point2>,
    /// Each vertex's neighbours, anticlockwise by direction.
    around: Vec<Vec<usize>>,
    /// Which curves run along each edge, by the way it is walked: (u, v)
    /// gives each curve that runs from u to v with `true`, from v to u with
    /// `false` (a face walked with it on its left lies on that side of it).
    along: HashMap<(usize, usize), Vec<Bound>>,
    /// Every meeting joined two pieces, before the dangling ones were
    /// dropped: loops apart, nothing crossing, touching, shared or open.
    apart: bool,
}

impl Arrangement {
    fn of(polylines: &[(i32, Vec<Point2>)]) -> Arrangement {
        let segments: Vec<(i32, Point2, Point2)> = polylines
            .iter()
            .flat_map(|(id, p)| p.windows(2).map(move |w| (*id, w[0], w[1])))
            .filter(|(_, a, b)| dist(*a, *b) > JOIN)
            .collect();
        // Where along each segment something meets it, 0..1.
        let mut cuts: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; segments.len()];
        let boxes: Vec<[f64; 4]> = segments.iter().map(|(_, a, b)| bbox(*a, *b)).collect();
        // Swept left to right: only segments whose spans in x overlap.
        let mut order: Vec<usize> = (0..segments.len()).collect();
        order.sort_by(|&a, &b| boxes[a][0].total_cmp(&boxes[b][0]));
        for (k, &i) in order.iter().enumerate() {
            for &j in &order[k + 1..] {
                if boxes[j][0] > boxes[i][2] {
                    break;
                }
                if !overlap(&boxes[i], &boxes[j]) {
                    continue;
                }
                let (_, a0, a1) = segments[i];
                let (_, b0, b1) = segments[j];
                for (t, u) in meetings((a0, a1), (b0, b1)) {
                    cuts[i].push(t);
                    cuts[j].push(u);
                }
            }
        }
        let mut graph = Arrangement {
            points: Vec::new(),
            around: Vec::new(),
            along: HashMap::new(),
            apart: false,
        };
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        let mut edges: BTreeSet<(usize, usize)> = BTreeSet::new();
        for ((id, a, b), mut ts) in segments.into_iter().zip(cuts) {
            ts.sort_by(f64::total_cmp);
            let mut prev: Option<usize> = None;
            for t in ts {
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                let v = graph.vertex(p, &mut cells);
                if let Some(u) = prev
                    && u != v
                {
                    edges.insert((u.min(v), u.max(v)));
                    // the curve runs from u to v: a face walked that way
                    // has it on its left
                    graph.along.entry((u, v)).or_default().push((id, true));
                    graph.along.entry((v, u)).or_default().push((id, false));
                }
                prev = Some(v);
            }
        }
        graph.around = vec![Vec::new(); graph.points.len()];
        for (u, v) in edges {
            graph.around[u].push(v);
            graph.around[v].push(u);
        }
        graph.apart = graph.around.iter().all(|a| a.len() == 2);
        graph.prune();
        for v in 0..graph.points.len() {
            let o = graph.points[v];
            let points = &graph.points;
            graph.around[v].sort_by(|&p, &q| {
                let (a, b) = (points[p], points[q]);
                (a[1] - o[1])
                    .atan2(a[0] - o[0])
                    .total_cmp(&(b[1] - o[1]).atan2(b[0] - o[0]))
            });
        }
        graph
    }

    /// The vertex at `p`, made if no vertex is within [`JOIN`] of it.
    fn vertex(&mut self, p: Point2, cells: &mut HashMap<(i64, i64), Vec<usize>>) -> usize {
        let cell = |x: f64| (x / JOIN).floor() as i64;
        let (cx, cy) = (cell(p[0]), cell(p[1]));
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(found) = cells.get(&(cx + dx, cy + dy))
                    && let Some(&v) = found.iter().find(|&&v| dist(self.points[v], p) < JOIN)
                {
                    return v;
                }
            }
        }
        self.points.push(p);
        let v = self.points.len() - 1;
        cells.entry((cx, cy)).or_default().push(v);
        v
    }

    /// Drops dangling edges, end first, until every vertex left joins two
    /// or more: they bound nothing.
    fn prune(&mut self) {
        let mut ends: Vec<usize> = (0..self.points.len())
            .filter(|&v| self.around[v].len() == 1)
            .collect();
        while let Some(v) = ends.pop() {
            let Some(&u) = self.around[v].first() else {
                continue;
            };
            self.around[v].clear();
            self.around[u].retain(|&w| w != v);
            if self.around[u].len() == 1 {
                ends.push(u);
            }
        }
    }

    /// Every face's boundary walked with the face on the left, and the
    /// regions they make.
    fn regions(&self) -> Vec<Region> {
        let n = self.points.len();
        // Groups of joined curves: a hole is another group's outline.
        let mut group: Vec<usize> = (0..n).collect();
        fn root(g: &mut [usize], v: usize) -> usize {
            let mut r = v;
            while g[r] != r {
                r = g[r];
            }
            g[v] = r;
            r
        }
        for v in 0..n {
            for &w in &self.around[v] {
                let (a, b) = (root(&mut group, v), root(&mut group, w));
                group[a] = b;
            }
        }
        let mut walked: HashMap<(usize, usize), ()> = HashMap::new();
        let mut faces: Vec<(Vec<Point2>, f64, usize, Vec<Bound>)> = Vec::new();
        for start in 0..n {
            for &next in &self.around[start] {
                if walked.contains_key(&(start, next)) {
                    continue;
                }
                let (mut u, mut v) = (start, next);
                let mut ring = Vec::new();
                let mut bounds = Vec::new();
                while walked.insert((u, v), ()).is_none() {
                    ring.push(self.points[u]);
                    bounds.extend(self.along.get(&(u, v)).into_iter().flatten());
                    // At v, the next edge clockwise from the one back to u.
                    let at = &self.around[v];
                    let back = at.iter().position(|&w| w == u).unwrap_or(0);
                    let w = at[(back + at.len() - 1) % at.len()];
                    (u, v) = (v, w);
                }
                bounds.sort_unstable();
                bounds.dedup();
                let area = signed_area(&ring);
                faces.push((ring, area, root(&mut group, start), bounds));
            }
        }
        let mut regions: Vec<(Region, usize)> = faces
            .iter()
            .filter(|(_, area, _, _)| *area > SLIVER)
            .map(|(ring, area, g, bounds)| {
                (
                    Region {
                        outline: ring.clone(),
                        holes: Vec::new(),
                        area: *area,
                        bounds: bounds.clone(),
                    },
                    *g,
                )
            })
            .collect();
        // Each group's outline is a hole in the smallest region of another
        // group around it, smallest by its outline alone: by its area with
        // the holes found so far taken out, a ring round a ring took the
        // innermost hole too and came to nothing (three concentric circles
        // were two regions).
        let outlines: Vec<f64> = regions.iter().map(|(r, _)| r.area).collect();
        for (ring, area, g, _) in faces.iter().filter(|(_, area, _, _)| *area < 0.0) {
            let probe = ring[0];
            if let Some(k) = (0..regions.len())
                .filter(|&k| regions[k].1 != *g && point_in_polygon(probe, &regions[k].0.outline))
                .min_by(|&a, &b| outlines[a].total_cmp(&outlines[b]))
            {
                regions[k].0.holes.push(ring.clone());
                regions[k].0.area += area;
            }
        }
        regions
            .into_iter()
            .map(|(r, _)| r)
            .filter(|r| r.area > SLIVER)
            .collect()
    }
}

/// Where two segments meet, as fractions along each: a crossing, an end
/// touching the other, or the ends of a stretch where they run together.
fn meetings((a0, a1): (Point2, Point2), (b0, b1): (Point2, Point2)) -> Vec<(f64, f64)> {
    let d1 = [a1[0] - a0[0], a1[1] - a0[1]];
    let d2 = [b1[0] - b0[0], b1[1] - b0[1]];
    let (l1, l2) = (d1[0].hypot(d1[1]), d2[0].hypot(d2[1]));
    let e = [b0[0] - a0[0], b0[1] - a0[1]];
    let denom = cross(d1, d2);
    let (tol1, tol2) = (JOIN / l1, JOIN / l2);
    let within = |t: f64, tol: f64| (-tol..=1.0 + tol).contains(&t);
    if denom.abs() > 1e-12 * l1 * l2 {
        let t = cross(e, d2) / denom;
        let u = cross(e, d1) / denom;
        return if within(t, tol1) && within(u, tol2) {
            vec![(t.clamp(0.0, 1.0), u.clamp(0.0, 1.0))]
        } else {
            vec![]
        };
    }
    // Parallel: only a stretch along the same line meets.
    if cross(e, d1).abs() / l1 > JOIN {
        return vec![];
    }
    let on_a = |p: Point2| ((p[0] - a0[0]) * d1[0] + (p[1] - a0[1]) * d1[1]) / (l1 * l1);
    let on_b = |p: Point2| ((p[0] - b0[0]) * d2[0] + (p[1] - b0[1]) * d2[1]) / (l2 * l2);
    let mut out = Vec::new();
    for (t, u) in [(on_a(b0), 0.0), (on_a(b1), 1.0)] {
        if within(t, tol1) {
            out.push((t.clamp(0.0, 1.0), u));
        }
    }
    for (t, u) in [(0.0, on_b(a0)), (1.0, on_b(a1))] {
        if within(u, tol2) {
            out.push((t, u.clamp(0.0, 1.0)));
        }
    }
    out
}

fn cross(a: Point2, b: Point2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dist(a: Point2, b: Point2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn bbox(a: Point2, b: Point2) -> [f64; 4] {
    [
        a[0].min(b[0]) - JOIN,
        a[1].min(b[1]) - JOIN,
        a[0].max(b[0]) + JOIN,
        a[1].max(b[1]) + JOIN,
    ]
}

fn overlap(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

/// Positive anticlockwise.
fn signed_area(o: &[Point2]) -> f64 {
    let mut s = 0.0;
    for k in 0..o.len() {
        let (a, b) = (o[k], o[(k + 1) % o.len()]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    s / 2.0
}

/// A curve traced from its start to its end; a closed one ends where it
/// starts.
/// Text `n`'s curves that are profile, traced as regions are.
fn text_strokes(state: &SketchState, n: u32) -> Vec<Vec<Point2>> {
    let Some(e) = state.entities.iter().find(|e| e.id == n) else {
        return vec![];
    };
    e.curves
        .iter()
        .filter_map(|g| state.geometry.get(usize::try_from(g.0).ok()?))
        .filter(|g| !g.construction)
        .map(|g| trace(&g.geometry))
        .collect()
}

/// Whether a ray from `p` along +x crosses `strokes` an odd number of times:
/// inside an odd number of the closed outlines they make, whatever order
/// their pieces come in.
fn odd_inside(strokes: &[Vec<Point2>], p: Point2) -> bool {
    let mut odd = false;
    for w in strokes.iter().flat_map(|s| s.windows(2)) {
        let (a, b) = (w[0], w[1]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if x > p[0] {
                odd = !odd;
            }
        }
    }
    odd
}

fn trace(g: &Geometry) -> Vec<Point2> {
    let arc = |c: Point2, r: f64, a0: f64, sweep: f64| {
        let n = ((sweep.abs() / std::f64::consts::TAU) * TURN)
            .ceil()
            .max(4.0) as usize;
        (0..=n)
            .map(|k| {
                let a = a0 + sweep * k as f64 / n as f64;
                [c[0] + r * a.cos(), c[1] + r * a.sin()]
            })
            .collect()
    };
    match g {
        Geometry::Line { start, end } => vec![*start, *end],
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let mut sweep = end_angle - start_angle;
            if sweep <= 0.0 {
                sweep += std::f64::consts::TAU;
            }
            arc(*center, *radius, *start_angle, sweep)
        }
        Geometry::Circle { center, radius } => arc(*center, *radius, 0.0, std::f64::consts::TAU),
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            crate::ellipse::points(g, std::f64::consts::TAU / TURN)
        }
        Geometry::BSpline { .. } => crate::spline::points(g),
        Geometry::Point { .. } => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{GeoId, Space};
    use std::f64::consts::PI;

    fn item(id: i32, geometry: Geometry) -> GeometryItem {
        GeometryItem {
            id: GeoId(id),
            geometry,
            construction: false,
        }
    }

    fn line(a: Point2, b: Point2) -> Geometry {
        Geometry::Line { start: a, end: b }
    }

    fn circle(center: Point2, radius: f64) -> Geometry {
        Geometry::Circle { center, radius }
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Geometry> {
        // Drawn the way a user might: the last side backwards.
        vec![
            line([x0, y0], [x1, y0]),
            line([x1, y0], [x1, y1]),
            line([x1, y1], [x0, y1]),
            line([x0, y0], [x0, y1]),
        ]
    }

    fn find(geometry: Vec<Geometry>) -> Regions {
        Regions::find(&SketchState {
            geometry: geometry
                .into_iter()
                .enumerate()
                .map(|(i, g)| item(i as i32, g))
                .collect(),
            ..Default::default()
        })
    }

    /// A text's letters are the regions inside its own outlines an odd
    /// number of times: an O's ring, and both pieces of
    /// it where a line crosses it, but not its hole, nor the plate drawn
    /// round it.
    #[test]
    fn a_texts_letters_are_its_ink_not_its_holes_nor_a_plate_round_it() {
        // a plate, then an O of two squares, its outlines text 1, then a
        // second letter, a bar, text 1 too
        let mut geometry = rect(0.0, 0.0, 100.0, 50.0);
        geometry.extend(rect(10.0, 10.0, 40.0, 40.0));
        geometry.extend(rect(20.0, 20.0, 30.0, 30.0));
        geometry.extend(rect(50.0, 10.0, 60.0, 40.0));
        let mut state = SketchState {
            geometry: geometry
                .into_iter()
                .enumerate()
                .map(|(i, g)| item(i as i32, g))
                .collect(),
            ..Default::default()
        };
        // its letters' curves text 1's
        state.entities = vec![cad_protocol::sketch::SketchEntity {
            id: 1,
            source: cad_protocol::sketch::EntitySource::Text {
                words: "OI".into(),
                font: String::new(),
                style: String::new(),
                height: 30.0,
            },
            rotation: 0.0,
            scale: 1.0,
            free_scale: false,
            local: vec![],
            bounds: [[0.0, 0.0], [50.0, 30.0]],
            base: GeoId(99),
            points: vec![],
            curves: (4..16).map(GeoId).collect(),
            lost: vec![],
        }];
        let r = Regions::find(&state);
        let ring = r.at([15.0, 25.0]).unwrap();
        let hole = r.at([25.0, 25.0]).unwrap();
        let bar = r.at([55.0, 25.0]).unwrap();
        let plate = r.at([80.0, 25.0]).unwrap();
        assert_eq!(r.text_of(&state, ring), Some(1));
        assert_eq!(r.text_of(&state, bar), Some(1));
        assert_eq!(r.text_of(&state, hole), None, "the O's hole");
        assert_eq!(r.text_of(&state, plate), None, "the plate round it");
        let mut letters = vec![ring, bar];
        letters.sort();
        assert_eq!(r.of_text(&state, 1), letters);
        assert!(r.of_text(&state, 2).is_empty());
        // a line across the O, no text's: its ring in two pieces, both the
        // text's
        state
            .geometry
            .push(item(16, line([12.0, 0.0], [12.0, 50.0])));
        let r = Regions::find(&state);
        let pieces = [r.at([11.0, 25.0]).unwrap(), r.at([15.0, 25.0]).unwrap()];
        assert_ne!(pieces[0], pieces[1]);
        for i in pieces {
            assert_eq!(r.text_of(&state, i), Some(1));
        }
        assert_eq!(r.text_of(&state, r.at([25.0, 25.0]).unwrap()), None);
    }

    fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() < tol
    }

    fn fill_area(r: &Regions, i: usize) -> f64 {
        r.triangles(i)
            .iter()
            .map(|[p, q, s]| {
                ((q[0] - p[0]) * (s[1] - p[1]) - (s[0] - p[0]) * (q[1] - p[1])).abs() / 2.0
            })
            .sum()
    }

    #[test]
    fn a_rectangle_with_a_hole_is_a_ring_and_a_disc() {
        let mut g = rect(0.0, 0.0, 10.0, 5.0);
        g.push(circle([5.0, 2.5], 1.0));
        let r = find(g);
        assert_eq!(r.len(), 2);
        let ring = r.at([1.0, 1.0]).unwrap();
        let disc = r.at([5.0, 2.5]).unwrap();
        assert_ne!(ring, disc);
        assert_eq!(r.at([20.0, 1.0]), None);
        assert!(near(r.area(ring), 50.0 - PI, 0.01), "{}", r.area(ring));
        assert!(near(r.area(disc), PI, 0.01));
        assert_eq!(r.regions[ring].holes.len(), 1);
        // The fill covers the ring's area, the hole left out.
        assert!(near(fill_area(&r, ring), r.area(ring), 0.01));
        let c = r.centre(disc);
        assert!(near(c[0], 5.0, 1e-6) && near(c[1], 2.5, 1e-6));
        assert_eq!(r.inside(disc), c);
        // The ring's centre is in its hole; a handle goes on the material.
        assert_eq!(r.at(r.inside(ring)), Some(ring));
        assert_eq!(r.open_holes(&[ring]), 1);
        assert_eq!(r.open_holes(&[ring, disc]), 0, "the disc fills it");
    }

    /// Circles round one centre are a disc and a ring between each two,
    /// drawn outside in or inside out, however many (three
    /// drawn outside in were two regions, the outer ring missing).
    #[test]
    fn concentric_circles_are_a_disc_and_rings() {
        let radii = [24.0, 22.0, 20.0, 18.0];
        for count in [3, 4] {
            for outside_in in [true, false] {
                let mut rs: Vec<f64> = radii[..count].to_vec();
                if !outside_in {
                    rs.reverse();
                }
                let r = find(rs.iter().map(|&x| circle([0.0, 30.0], x)).collect());
                assert_eq!(r.len(), count, "{count} circles, outside in: {outside_in}");
                let mut sorted = radii[..count].to_vec();
                sorted.sort_by(f64::total_cmp);
                for (k, &outer) in sorted.iter().enumerate() {
                    let inner = if k == 0 { 0.0 } else { sorted[k - 1] };
                    let i = r
                        .at([0.0, 30.0 + (inner + outer) / 2.0])
                        .expect("a point between two circles is in a region");
                    let area = PI * (outer * outer - inner * inner);
                    assert!(
                        near(r.area(i), area, 0.01 * area),
                        "{} for {area}",
                        r.area(i)
                    );
                }
            }
        }
    }

    #[test]
    fn open_chains_dangling_lines_and_construction_bound_nothing() {
        let mut g = rect(0.0, 0.0, 10.0, 10.0);
        g.extend(rect(20.0, 0.0, 30.0, 10.0));
        g.push(line([40.0, 0.0], [50.0, 0.0]));
        g.push(line([50.0, 0.0], [50.0, 10.0]));
        // A line from inside the first square out past it.
        g.push(line([5.0, 5.0], [15.0, 5.0]));
        g.push(Geometry::Point { at: [25.0, 5.0] });
        let mut items: Vec<GeometryItem> = g
            .into_iter()
            .enumerate()
            .map(|(i, g)| item(i as i32, g))
            .collect();
        for (k, g) in rect(60.0, 0.0, 70.0, 10.0).into_iter().enumerate() {
            let mut it = item(100 + k as i32, g);
            it.construction = true;
            items.push(it);
        }
        let r = Regions::find(&SketchState {
            geometry: items,
            ..Default::default()
        });
        assert_eq!(r.len(), 2);
        let first = r.at([2.0, 2.0]).unwrap();
        assert!(near(r.area(first), 100.0, 1e-9), "the line splits nothing");
        assert!(r.at([65.0, 5.0]).is_none());
    }

    #[test]
    fn squares_in_a_rectangles_corners_are_three_regions() {
        // The squares' sides run along the rectangle's, one shares
        // its corner.
        let mut g = rect(0.0, 0.0, 100.0, 140.0);
        g.extend(rect(0.0, 110.0, 20.0, 140.0));
        g.extend(rect(75.0, 0.0, 100.0, 30.0));
        let r = find(g);
        assert_eq!(r.len(), 3);
        let l = r.at([50.0, 70.0]).unwrap();
        let top = r.at([10.0, 125.0]).unwrap();
        let bottom = r.at([90.0, 15.0]).unwrap();
        assert!(near(r.area(l), 14000.0 - 600.0 - 750.0, 1e-6));
        assert!(near(r.area(top), 600.0, 1e-6));
        assert!(near(r.area(bottom), 750.0, 1e-6));
        assert!(r.regions[l].holes.is_empty(), "the squares are on its edge");
        assert!(near(fill_area(&r, l), r.area(l), 1e-6));
        assert_eq!(r.at(r.inside(l)), Some(l));
    }

    #[test]
    fn crossing_curves_split_each_other() {
        // Two overlapping rectangles: each alone, and both.
        let mut g = rect(0.0, 0.0, 60.0, 40.0);
        g.extend(rect(30.0, 20.0, 90.0, 60.0));
        let r = find(g);
        let mut areas: Vec<f64> = r.regions.iter().map(|x| x.area).collect();
        areas.sort_by(f64::total_cmp);
        assert_eq!(areas, vec![600.0, 1800.0, 1800.0]);
        // Two circles overlapping: a lens and two crescents.
        let r = find(vec![circle([0.0, 0.0], 10.0), circle([10.0, 0.0], 10.0)]);
        assert_eq!(r.len(), 3);
        let lens = r.at([5.0, 0.0]).unwrap();
        let exact = 2.0 * 100.0 * (1.0f64 / 2.0).acos() - 5.0 * (300.0f64).sqrt();
        assert!(
            near(r.area(lens), exact, 0.5),
            "{} vs {exact}",
            r.area(lens)
        );
        // A line across a circle halves it.
        let r = find(vec![
            circle([0.0, 0.0], 10.0),
            line([-20.0, 0.0], [20.0, 0.0]),
        ]);
        assert_eq!(r.len(), 2);
        assert!(near(r.area(0), r.area(1), 1e-6));
    }

    #[test]
    fn regions_share_sides_and_joints() {
        // Two squares sharing a side, and a third on one corner only.
        let mut g = rect(0.0, 0.0, 10.0, 10.0);
        g.push(line([10.0, 0.0], [20.0, 0.0]));
        g.push(line([20.0, 0.0], [20.0, 10.0]));
        g.push(line([20.0, 10.0], [10.0, 10.0]));
        g.extend(rect(20.0, 10.0, 30.0, 20.0));
        let r = find(g);
        assert_eq!(r.len(), 3);
        for p in [[5.0, 5.0], [15.0, 5.0], [25.0, 15.0]] {
            assert!(near(r.area(r.at(p).unwrap()), 100.0, 1e-9));
        }
        // Drawn twice over, a square is still one region.
        let mut g = rect(0.0, 0.0, 10.0, 10.0);
        g.extend(rect(0.0, 0.0, 10.0, 10.0));
        assert_eq!(find(g).len(), 1);
    }

    #[test]
    fn a_hole_inside_a_split_region_belongs_to_its_part() {
        // A rectangle halved by a line, a circle in the right half.
        let mut g = rect(0.0, 0.0, 20.0, 10.0);
        g.push(line([10.0, 0.0], [10.0, 10.0]));
        g.push(circle([15.0, 5.0], 2.0));
        let r = find(g);
        assert_eq!(r.len(), 3);
        let left = r.at([5.0, 5.0]).unwrap();
        let right = r.at([18.0, 9.0]).unwrap();
        assert!(r.regions[left].holes.is_empty());
        assert_eq!(r.regions[right].holes.len(), 1);
        assert!(near(r.area(right), 100.0 - 4.0 * PI, 0.05));
        assert_eq!(r.at([15.0, 5.0]).map(|d| r.area(d) < 13.0), Some(true));
    }

    /// A 3D sketch's regions are offered where its curves lie on the Top Plane,
    /// and not where only their shadow does.
    #[test]
    fn a_3d_sketch_offers_the_regions_that_are_where_they_look() {
        let sketch = |curves: Vec<SpaceShape>, turned: bool| SketchState {
            geometry: curves
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    // as a view from the front has it, or as the engine sends it
                    let geometry = match turned {
                        true => c.seen(|p| [p[0], p[2]]),
                        false => c.seen(|p| [p[0], p[1]]),
                    };
                    item(i as i32, geometry)
                })
                .collect(),
            space: Some(Box::new(Space {
                geometry: curves,
                ..Default::default()
            })),
            ..Default::default()
        };
        let square = |z: f64| -> Vec<SpaceShape> {
            let c = [
                [0.0, 0.0, z],
                [20.0, 0.0, z],
                [20.0, 20.0, z],
                [0.0, 20.0, z],
            ];
            (0..4)
                .map(|i| SpaceShape::Line {
                    start: c[i],
                    end: c[(i + 1) % 4],
                })
                .collect()
        };
        let circle = |z: f64| SpaceShape::WholeCircle {
            start: [13.0, 10.0, z],
            center: [10.0, 10.0, z],
            normal: [0.0, 0.0, 1.0],
        };
        let offered = |r: &Regions| (0..r.len()).filter(|i| r.offers(*i)).count();
        for turned in [false, true] {
            let r = Regions::find_offered(&sketch(square(0.0), turned));
            assert_eq!((r.len(), offered(&r)), (1, 1));
            assert_eq!(r.at([10.0, 10.0]), Some(0));
            // above the plane: the engine reads it, the view offers none
            let r = Regions::find_offered(&sketch(square(8.0), turned));
            assert_eq!((r.len(), offered(&r)), (1, 0));
            // a hole of the plate on the plane is a hole in it
            let mut both = square(0.0);
            both.push(circle(0.0));
            let r = Regions::find_offered(&sketch(both, turned));
            assert_eq!((r.len(), offered(&r)), (2, 2));
            // one above it would be cut out of the plate, though it is not there
            let mut both = square(0.0);
            both.push(circle(8.0));
            let r = Regions::find_offered(&sketch(both, turned));
            assert_eq!((r.len(), offered(&r)), (2, 0));
        }
        // a sketch on a plane offers all it has
        let r = find(rect(0.0, 0.0, 10.0, 10.0));
        assert!(r.offers(0) && !r.offers(1));
    }
}
