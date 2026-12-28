//! A view's lines worked out from the part's mesh, in the app, at once. The engine's projection (`drawing.project`) removes
//! hidden lines on the exact shape and takes seconds a view on a big
//! part; this takes the mesh the part is shown with and gives lines a
//! view can show until the exact ones come (and the Model View tool's
//! tiles, which never need more).
//!
//! What it is not: exact. Curves are polylines at the mesh's tolerance,
//! name no model element (`source: None`, so nothing picks or dimensions
//! them) and are never exported. Hidden lines are found on a depth raster
//! `pixels` across, so a line within a pixel or so of what hides it may
//! show, and so may one less than about 0.1 mm under a face (the mesh is
//! within 0.05 mm of each surface: a rib's edge just under a wing's skin
//! cannot be told from one just through it). Edges between two faces of one smooth surface (a cylinder made
//! of two halves) come as tangent edges, which the exact projection
//! leaves out.
//!
//! - **Edges**: each model edge's polyline, split where it goes behind a
//!   face. The faces it bounds, found by a grid over the triangles at
//!   three points along it, say whether it is sharp or tangent (the
//!   faces' normals agree at all three); one face on both sides is a
//!   seam, not drawn.
//! - **Silhouettes**: where a curved face turns away from the viewer,
//!   along the triangles whose corner normals change sign toward the
//!   viewer, chained into lines.
//! - **Hidden**: a point on a line is hidden when every pixel round it
//!   holds something nearer, by more than a pixel's depth (or, for the
//!   faces it bounds, which meet it at an angle, by more than a few).

use crate::geom::P2;
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::methods::drawing::{Curve2, EdgeClass, ProjectResult, ProjectedCurve, ViewFrame};
use std::collections::HashMap;

/// Raster size, pixels along a view's longer side: a sheet view's lines
/// to a pixel at the size it is drawn, and a tile's.
pub const VIEW_PIXELS: u32 = 2048;
pub const TILE_PIXELS: u32 = 320;

/// Normals this close (degrees) meet smoothly: a tangent edge.
const SMOOTH_DEG: f32 = 3.0;

/// The mesh read once for any number of views: which face each triangle
/// is, and each edge's class and faces (none of which depends on where it
/// is seen from).
pub struct MeshModel<'a> {
    shape: &'a TessellatedShape,
    tris: Vec<[u32; 3]>,
    tri_face: Vec<u32>,
    /// Model edges to draw, seams left out.
    edges: Vec<Edge>,
}

struct Edge {
    points: std::ops::Range<usize>,
    class: EdgeClass,
    /// The faces it bounds (at most four), drawn over it at an angle.
    faces: Vec<u32>,
}

impl<'a> MeshModel<'a> {
    pub fn new(shape: &'a TessellatedShape) -> Self {
        let mut tris = Vec::with_capacity(shape.indices.len() / 3);
        let mut tri_face = Vec::with_capacity(shape.indices.len() / 3);
        let corners = shape.positions.len() as u32;
        for (f, face) in shape.result.faces.iter().enumerate() {
            let range = face.start as usize..(face.start + face.count) as usize;
            for t in shape.indices.get(range).unwrap_or(&[]).chunks_exact(3) {
                if t.iter().all(|&i| i < corners) {
                    tris.push([t[0], t[1], t[2]]);
                    tri_face.push(f as u32);
                }
            }
        }
        let mut model = Self {
            shape,
            tris,
            tri_face,
            edges: Vec::new(),
        };
        model.edges = model.classify_edges();
        model
    }

    /// The box round the mesh's points, model mm.
    fn bbox(&self) -> ([f32; 3], [f32; 3]) {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in self
            .shape
            .positions
            .iter()
            .chain(&self.shape.edge_positions)
        {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }

    /// Each edge's faces, by a grid over the triangles: those within the
    /// mesh's tolerance of the middle of its polyline.
    fn classify_edges(&self) -> Vec<Edge> {
        let s = self.shape;
        if s.result.edges.is_empty() {
            return Vec::new();
        }
        let (lo, hi) = self.bbox();
        let diag = dist(lo, hi);
        // the mesh is within 0.05 mm of the shape (TESSELLATION_MM), its
        // edges' polylines too
        let tol = 0.15 + 1e-5 * diag;
        let grid = Grid::new(self, lo, hi);
        let mut out = Vec::with_capacity(s.result.edges.len());
        // what one point of an edge says: its faces, and whether they
        // meet smoothly there, or it is a seam (one face on both sides)
        enum Says {
            Seam,
            Smooth,
            Sharp,
        }
        for e in &s.result.edges {
            let range = e.start as usize..(e.start + e.count) as usize;
            let Some(points) = s.edge_positions.get(range.clone()) else {
                continue;
            };
            let mut faces: Vec<u32> = Vec::new();
            let mut said = Vec::with_capacity(3);
            // a quarter, half and three quarters along: a crease can
            // fade to nothing at points (a mitred sweep's corner)
            for f in [0.25, 0.5, 0.75] {
                let Some((at, along)) = along_line(points, f) else {
                    continue;
                };
                let near = grid.faces_near(self, at, tol);
                for (g, _) in &near {
                    if !faces.contains(g) {
                        faces.push(*g);
                    }
                }
                said.push(match near.as_slice() {
                    [] => Says::Sharp,
                    [(f, n)] => {
                        let side = normalize(cross(*n, along));
                        let probe = 4.0 * tol;
                        let on = |p: [f32; 3]| {
                            grid.faces_near(self, p, 0.5 * probe)
                                .iter()
                                .any(|(g, _)| g == f)
                        };
                        if on(add(at, scale(side, probe))) && on(add(at, scale(side, -probe))) {
                            Says::Seam
                        } else {
                            Says::Sharp
                        }
                    }
                    // normals point out of the solid: a knife edge's are
                    // opposite, not alike
                    [(_, a), (_, b), ..] if dot(*a, *b) >= SMOOTH_DEG.to_radians().cos() => {
                        Says::Smooth
                    }
                    _ => Says::Sharp,
                });
            }
            if said.is_empty() {
                continue;
            }
            let class = if said.iter().all(|x| matches!(x, Says::Seam)) {
                continue;
            } else if said.iter().all(|x| matches!(x, Says::Smooth)) {
                EdgeClass::Tangent
            } else {
                EdgeClass::Sharp
            };
            faces.truncate(6);
            out.push(Edge {
                points: range,
                class,
                faces,
            });
        }
        out
    }

    /// The view's lines: every edge and silhouette, split into visible and
    /// hidden, on a raster `pixels` along the view's longer side.
    pub fn project(&self, frame: &ViewFrame, pixels: u32) -> ProjectResult {
        let s = self.shape;
        let view = View::new(frame);
        let corners: Vec<[f32; 3]> = s.positions.iter().map(|p| view.map(*p)).collect();
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        for p in corners
            .iter()
            .copied()
            .chain(s.edge_positions.iter().map(|p| view.map(*p)))
        {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if lo[0] > hi[0] {
            return ProjectResult {
                revision: "mesh".into(),
                ..Default::default()
            };
        }
        let raster = Raster::draw(self, &corners, lo, hi, pixels.clamp(16, 4096));
        let mut curves = Vec::new();
        for e in &self.edges {
            let line: Vec<[f32; 3]> = s.edge_positions[e.points.clone()]
                .iter()
                .map(|p| view.map(*p))
                .collect();
            raster.split(&line, &e.faces, e.class, &mut curves);
        }
        for (face, line) in self.silhouettes(&corners, frame) {
            raster.split(&line, &[face], EdgeClass::Silhouette, &mut curves);
        }
        let mut b = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
        for c in &curves {
            let points = match &c.curve {
                Curve2::Line { start, end } => vec![*start, *end],
                Curve2::Polyline { points } => points.clone(),
                _ => Vec::new(),
            };
            for p in points {
                for k in 0..2 {
                    b[0][k] = b[0][k].min(p[k]);
                    b[1][k] = b[1][k].max(p[k]);
                }
            }
        }
        if b[0][0] > b[1][0] {
            b = [[lo[0] as f64, lo[1] as f64], [hi[0] as f64, hi[1] as f64]];
        }
        ProjectResult {
            hidden_left_out: false,
            revision: "mesh".into(),
            curves,
            points: Vec::new(),
            regions: Vec::new(),
            bends: Vec::new(),
            bounds: b,
        }
    }

    /// Where curved faces turn away from the viewer, as lines in the view
    /// (x, y, toward the viewer), each with its face: the zero of the
    /// normals' component toward the viewer, across each triangle where
    /// its corners' change sign, chained.
    fn silhouettes(&self, corners: &[[f32; 3]], frame: &ViewFrame) -> Vec<(u32, Vec<[f32; 3]>)> {
        let s = self.shape;
        let toward = frame.toward_viewer.map(|v| v as f32);
        let mut pieces: Vec<(u32, [f32; 3], [f32; 3])> = Vec::new();
        for (t, face) in self.tris.iter().zip(&self.tri_face) {
            let d = t.map(|i| {
                dot(
                    s.normals.get(i as usize).copied().unwrap_or_default(),
                    toward,
                )
            });
            if d.iter().all(|v| v.abs() < 1e-3)
                || d.iter().all(|v| *v > 0.0)
                || d.iter().all(|v| *v <= 0.0)
            {
                continue;
            }
            let mut ends = Vec::with_capacity(2);
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                if (d[a] > 0.0) == (d[b] > 0.0) {
                    continue;
                }
                // the same point from either triangle sharing the side
                // (each has its own copy of the corners), worked out from
                // the same end
                let bits = |i: usize| corners[t[i] as usize].map(f32::to_bits);
                let (a, b) = if bits(a) < bits(b) { (a, b) } else { (b, a) };
                let k = d[a] / (d[a] - d[b]);
                let (pa, pb) = (corners[t[a] as usize], corners[t[b] as usize]);
                ends.push(lerp(pa, pb, k));
            }
            if let [a, b] = ends[..] {
                pieces.push((*face, a, b));
            }
        }
        chain(pieces)
    }
}

/// The point a fraction `f` along a polyline, and the direction there.
fn along_line(points: &[[f32; 3]], f: f32) -> Option<([f32; 3], [f32; 3])> {
    let lengths: Vec<f32> = points.windows(2).map(|w| dist(w[0], w[1])).collect();
    let total: f32 = lengths.iter().sum();
    if total < 1e-9 {
        return None;
    }
    let mut left = total * f;
    for (w, l) in points.windows(2).zip(&lengths) {
        if left <= *l && *l > 0.0 {
            return Some((lerp(w[0], w[1], left / l), normalize(sub(w[1], w[0]))));
        }
        left -= l;
    }
    None
}

/// Pieces of silhouette, each a face's, joined end to end where they
/// meet (the same point, worked out the same way from each triangle).
fn chain(pieces: Vec<(u32, [f32; 3], [f32; 3])>) -> Vec<(u32, Vec<[f32; 3]>)> {
    let key = |f: u32, p: [f32; 3]| (f, p.map(f32::to_bits));
    let mut at: HashMap<(u32, [u32; 3]), Vec<usize>> = HashMap::new();
    for (i, (f, a, b)) in pieces.iter().enumerate() {
        at.entry(key(*f, *a)).or_default().push(i);
        at.entry(key(*f, *b)).or_default().push(i);
    }
    let mut used = vec![false; pieces.len()];
    let mut out = Vec::new();
    let next = |p: [f32; 3], f: u32, used: &[bool]| {
        at.get(&key(f, p))
            .and_then(|v| v.iter().copied().find(|&j| !used[j]))
    };
    for i in 0..pieces.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let (f, a, b) = pieces[i];
        let mut line = std::collections::VecDeque::from([a, b]);
        // forward from b, then back from a
        for forward in [true, false] {
            loop {
                // `line` starts with two points and only grows
                let end = if forward {
                    *line.back().expect("a line has its ends")
                } else {
                    *line.front().expect("a line has its ends")
                };
                let Some(j) = next(end, f, &used) else { break };
                used[j] = true;
                let (_, c, d) = pieces[j];
                let other = if c.map(f32::to_bits) == end.map(f32::to_bits) {
                    d
                } else {
                    c
                };
                if forward {
                    line.push_back(other);
                } else {
                    line.push_front(other);
                }
            }
        }
        out.push((f, line.into_iter().collect()));
    }
    out
}

/// A view's axes: right, up and toward the viewer.
struct View {
    axes: [[f32; 3]; 3],
}

impl View {
    fn new(frame: &ViewFrame) -> Self {
        let f = |v: [f64; 3]| v.map(|x| x as f32);
        Self {
            axes: [f(frame.right), f(frame.up()), f(frame.toward_viewer)],
        }
    }

    /// A model point as (x, y, how far toward the viewer).
    fn map(&self, p: [f32; 3]) -> [f32; 3] {
        self.axes.map(|a| dot(a, p))
    }
}

/// The nearest depth and face at each pixel of a view, and how the
/// depth runs there (per pixel, x and y), to carry it to a point off
/// the pixel's centre.
struct Raster {
    w: usize,
    h: usize,
    lo: [f32; 2],
    /// Pixels per mm.
    scale: f32,
    depth: Vec<f32>,
    slope: Vec<[f32; 2]>,
    face: Vec<u32>,
    /// What nearer than a point hides it, mm: the mesh's tolerance twice
    /// over (a skin over a rib hides it however small the view), and for
    /// a face the line bounds, half a pixel's run more (its plane carried
    /// to the point).
    eps: f32,
    eps_own: f32,
}

impl Raster {
    fn draw(
        model: &MeshModel,
        corners: &[[f32; 3]],
        lo: [f32; 2],
        hi: [f32; 2],
        pixels: u32,
    ) -> Self {
        let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-6);
        let scale = pixels as f32 / span;
        // a pixel's margin round it
        let lo = [lo[0] - 2.0 / scale, lo[1] - 2.0 / scale];
        let w = ((hi[0] - lo[0]) * scale).ceil() as usize + 3;
        let h = ((hi[1] - lo[1]) * scale).ceil() as usize + 3;
        let mut r = Self {
            w,
            h,
            lo,
            scale,
            depth: vec![f32::NEG_INFINITY; w * h],
            slope: vec![[0.0; 2]; w * h],
            face: vec![u32::MAX; w * h],
            eps: 0.1,
            eps_own: 0.1 + 0.5 / scale,
        };
        for (t, &face) in model.tris.iter().zip(&model.tri_face) {
            let [a, b, c] = t.map(|i| corners[i as usize]);
            r.triangle(r.px(a), r.px(b), r.px(c), face);
        }
        r
    }

    /// A view point in pixels (x, y) and its depth.
    fn px(&self, p: [f32; 3]) -> [f32; 3] {
        [
            (p[0] - self.lo[0]) * self.scale,
            (p[1] - self.lo[1]) * self.scale,
            p[2],
        ]
    }

    /// A triangle (pixels, depth) into the raster, line by line across
    /// its shorter way (a sliver down a cylinder's side is a column or
    /// two, not a hundred rows), each line over the span its three sides
    /// leave, its depth a plane.
    fn triangle(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3], face: u32) {
        let width = a[0].max(b[0]).max(c[0]) - a[0].min(b[0]).min(c[0]);
        let height = a[1].max(b[1]).max(c[1]) - a[1].min(b[1]).min(c[1]);
        if width < height {
            let t = |p: [f32; 3]| [p[1], p[0], p[2]];
            self.scan(t(a), t(b), t(c), face, true);
        } else {
            self.scan(a, b, c, face, false);
        }
    }

    /// `triangle` along rows of the first coordinate's lines (columns of
    /// the raster when `columns`, the coordinates swapped).
    fn scan(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3], face: u32, columns: bool) {
        let (e1, e2) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
        let det = e1[0] * e2[1] - e1[1] * e2[0];
        if det.abs() < 1e-12 {
            return;
        }
        let (dz1, dz2) = (b[2] - a[2], c[2] - a[2]);
        let gx = (dz1 * e2[1] - dz2 * e1[1]) / det;
        let gy = (dz2 * e1[0] - dz1 * e2[0]) / det;
        let (along, lines) = if columns {
            (self.h, self.w)
        } else {
            (self.w, self.h)
        };
        // sides taken counter-clockwise: inside is left of each
        let sides = if det > 0.0 {
            [(a, b), (b, c), (c, a)]
        } else {
            [(a, c), (c, b), (b, a)]
        };
        let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize;
        let y1 = (a[1].max(b[1]).max(c[1]).ceil() as usize).min(lines - 1);
        let xlo = a[0].min(b[0]).min(c[0]).floor().max(0.0);
        let xhi = a[0].max(b[0]).max(c[0]).ceil().min((along - 1) as f32);
        for y in y0..=y1 {
            let py = y as f32 + 0.5;
            let (mut lo, mut hi) = (xlo, xhi + 1.0);
            for (p, q) in sides {
                // left of p→q: (q - p) × (x - p) >= 0, linear in x
                let k = -(q[1] - p[1]);
                let m = (q[0] - p[0]) * (py - p[1]) - k * p[0];
                let eps = 1e-4 * (k.abs() + (q[0] - p[0]).abs());
                if k > 0.0 {
                    lo = lo.max((-m - eps) / k);
                } else if k < 0.0 {
                    hi = hi.min((-m - eps) / k);
                } else if m < -eps {
                    lo = hi + 1.0;
                }
            }
            let x0 = (lo - 0.5).ceil().max(0.0);
            let x1 = (hi - 0.5).floor().min((along - 1) as f32);
            if x1 < x0 {
                continue;
            }
            let z_line = a[2] + gy * (py - a[1]) - gx * a[0];
            for x in x0 as usize..=x1 as usize {
                let z = z_line + gx * (x as f32 + 0.5);
                let i = if columns {
                    x * self.w + y
                } else {
                    y * self.w + x
                };
                if z > self.depth[i] {
                    self.depth[i] = z;
                    self.slope[i] = if columns { [gy, gx] } else { [gx, gy] };
                    self.face[i] = face;
                }
            }
        }
    }

    /// Whether a view point shows: the face over its pixel, carried to
    /// it, is not nearer (by the margins), or some pixel round it holds
    /// nothing nearer (a line on an outline, or past what hides it).
    fn shows(&self, p: [f32; 3], own: &[u32]) -> bool {
        let q = self.px(p);
        let (x, y) = (q[0].floor() as isize, q[1].floor() as isize);
        let at = |x: isize, y: isize| {
            (x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h)
                .then(|| y as usize * self.w + x as usize)
        };
        let Some(i) = at(x, y) else {
            return true;
        };
        if self.depth[i] == f32::NEG_INFINITY {
            return true;
        }
        let [gx, gy] = self.slope[i];
        let z = self.depth[i] + gx * (q[0] - x as f32 - 0.5) + gy * (q[1] - y as f32 - 0.5);
        let eps = if own.contains(&self.face[i]) {
            self.eps_own
        } else {
            self.eps
        };
        if z <= p[2] + eps {
            return true;
        }
        (-1..=1).any(|dy| {
            (-1..=1).any(|dx| match at(x + dx, y + dy) {
                Some(i) => self.depth[i] <= p[2] + self.eps,
                None => true,
            })
        })
    }

    /// A line in the view as curves, visible and hidden, tested about
    /// every pixel along it, each test taken as most round it say (specks
    /// of the one in the other are not drawn).
    fn split(
        &self,
        line: &[[f32; 3]],
        own: &[u32],
        class: EdgeClass,
        out: &mut Vec<ProjectedCurve>,
    ) {
        // the line's points (no test) and its tests between them, in order
        let mut points: Vec<([f32; 3], Option<bool>)> = Vec::new();
        for w in line.windows(2) {
            let (a, b) = (w[0], w[1]);
            let px = ((b[0] - a[0]).hypot(b[1] - a[1]) * self.scale)
                .ceil()
                .max(1.0) as usize;
            points.push((a, None));
            for k in 0..px {
                let at = lerp(a, b, (k as f32 + 0.5) / px as f32);
                points.push((at, Some(self.shows(at, own))));
            }
        }
        if let Some(last) = line.last() {
            points.push((*last, None));
        }
        let tests: Vec<usize> = (0..points.len())
            .filter(|i| points[*i].1.is_some())
            .collect();
        if tests.is_empty() {
            return;
        }
        // each test as most of the five round it say: a line along a
        // face it lies on (a rib's edge under a skin) flickers from pixel
        // to pixel, and drew as dots
        let said: Vec<bool> = tests.iter().map(|i| points[*i].1 == Some(true)).collect();
        for (k, i) in tests.iter().enumerate() {
            let near = &said[k.saturating_sub(2)..(k + 3).min(said.len())];
            let shown = near.iter().filter(|v| **v).count();
            points[*i].1 = Some(2 * shown > near.len() || (2 * shown == near.len() && said[k]));
        }
        // a point between tests goes with the test before it (the first,
        // with the first test)
        let own_point: Vec<bool> = points.iter().map(|p| p.1.is_none()).collect();
        let mut was = points[tests[0]].1;
        for p in &mut points {
            match p.1 {
                Some(v) => was = Some(v),
                None => p.1 = was,
            }
        }
        let flat = |p: [f32; 3]| [p[0] as f64, p[1] as f64];
        let mut run: Vec<P2> = vec![flat(points[0].0)];
        let mut shown = points[0].1.unwrap_or(true);
        let within = 0.3 / self.scale as f64;
        let mut close = |run: &mut Vec<P2>, visible: bool| {
            run.dedup();
            simplify(run, within);
            if run.len() >= 2 {
                let curve = match run.as_slice() {
                    [a, b] => Curve2::Line { start: *a, end: *b },
                    _ => Curve2::Polyline {
                        points: std::mem::take(run),
                    },
                };
                out.push(ProjectedCurve {
                    curve,
                    visible,
                    class,
                    source: None,
                    component: None,
                    edge_on: false,
                });
            }
            run.clear();
        };
        for (k, w) in points.windows(2).enumerate() {
            let ((a, _), (b, now)) = (w[0], w[1]);
            let now = now.unwrap_or(shown);
            if now != shown {
                let mid = flat(lerp(a, b, 0.5));
                run.push(mid);
                close(&mut run, shown);
                run.push(mid);
                shown = now;
            }
            // only the line's own points are kept, and where it turns
            if own_point[k + 1] {
                run.push(flat(b));
            }
        }
        close(&mut run, shown);
    }
}

/// A polyline with only the points it needs to stay within `tol` of
/// itself (Ramer–Douglas–Peucker): a silhouette has a point a triangle.
fn simplify(points: &mut Vec<P2>, tol: f64) {
    if points.len() < 3 {
        return;
    }
    let mut keep = vec![false; points.len()];
    let (first, last) = (0, points.len() - 1);
    keep[first] = true;
    keep[last] = true;
    let mut stack = vec![(first, last)];
    while let Some((a, b)) = stack.pop() {
        let (pa, pb) = (points[a], points[b]);
        let d = [pb[0] - pa[0], pb[1] - pa[1]];
        let len = d[0].hypot(d[1]);
        let off = |p: P2| {
            let v = [p[0] - pa[0], p[1] - pa[1]];
            if len < 1e-12 {
                v[0].hypot(v[1])
            } else {
                (v[0] * d[1] - v[1] * d[0]).abs() / len
            }
        };
        let far = (a + 1..b)
            .map(|i| (i, off(points[i])))
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, dist)) = far
            && dist > tol
        {
            keep[i] = true;
            stack.push((a, i));
            stack.push((i, b));
        }
    }
    let mut k = 0;
    points.retain(|_| {
        k += 1;
        keep[k - 1]
    });
}

/// The triangles by where they are, to find those near a point.
struct Grid {
    lo: [f32; 3],
    /// Cells per mm.
    inv: f32,
    dims: [usize; 3],
    /// Each cell's triangles: `items[start[c]..start[c + 1]]`.
    start: Vec<u32>,
    items: Vec<u32>,
}

impl Grid {
    fn new(model: &MeshModel, lo: [f32; 3], hi: [f32; 3]) -> Self {
        let n = model.tris.len().max(1);
        let ext = [0, 1, 2].map(|k| (hi[k] - lo[k]).max(1e-3 * dist(lo, hi)).max(1e-6));
        let volume: f32 = ext.iter().product();
        let inv = ((n as f32 / 2.0) / volume).cbrt();
        let dims = ext.map(|e| ((e * inv).ceil() as usize).clamp(1, 512));
        let mut grid = Self {
            lo,
            inv,
            dims,
            start: vec![0; dims[0] * dims[1] * dims[2] + 1],
            items: Vec::new(),
        };
        let p = &model.shape.positions;
        let boxes: Vec<([usize; 3], [usize; 3])> = model
            .tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| p[i as usize]);
                let lo = [0, 1, 2].map(|k| a[k].min(b[k]).min(c[k]));
                let hi = [0, 1, 2].map(|k| a[k].max(b[k]).max(c[k]));
                (grid.cell(lo), grid.cell(hi))
            })
            .collect();
        for (lo, hi) in &boxes {
            for c in Grid::cells(grid.dims, *lo, *hi) {
                grid.start[c + 1] += 1;
            }
        }
        for i in 1..grid.start.len() {
            grid.start[i] += grid.start[i - 1];
        }
        let mut fill = grid.start.clone();
        grid.items = vec![0; *grid.start.last().unwrap_or(&0) as usize];
        for (t, (lo, hi)) in boxes.iter().enumerate() {
            for c in Grid::cells(grid.dims, *lo, *hi) {
                grid.items[fill[c] as usize] = t as u32;
                fill[c] += 1;
            }
        }
        grid
    }

    fn cell(&self, p: [f32; 3]) -> [usize; 3] {
        [0, 1, 2].map(|k| {
            (((p[k] - self.lo[k]) * self.inv).floor().max(0.0) as usize).min(self.dims[k] - 1)
        })
    }

    /// The cells from `lo` to `hi` of a grid `d` cells across.
    fn cells(d: [usize; 3], lo: [usize; 3], hi: [usize; 3]) -> impl Iterator<Item = usize> {
        (lo[2]..=hi[2]).flat_map(move |z| {
            (lo[1]..=hi[1])
                .flat_map(move |y| (lo[0]..=hi[0]).map(move |x| (z * d[1] + y) * d[0] + x))
        })
    }

    /// The faces within `tol` of `p`, nearest first, each with its normal
    /// there (its corners' normals, interpolated).
    fn faces_near(&self, model: &MeshModel, p: [f32; 3], tol: f32) -> Vec<(u32, [f32; 3])> {
        let s = model.shape;
        let lo = self.cell(sub(p, [tol; 3]));
        let hi = self.cell(add(p, [tol; 3]));
        let mut best: Vec<(u32, f32, [f32; 3])> = Vec::new();
        for c in Grid::cells(self.dims, lo, hi) {
            for &t in &self.items[self.start[c] as usize..self.start[c + 1] as usize] {
                let tri = model.tris[t as usize];
                let [a, b, c] = tri.map(|i| s.positions[i as usize]);
                let (q, w) = closest_on_triangle(p, a, b, c);
                let d = dist(p, q);
                if d > tol {
                    continue;
                }
                let face = model.tri_face[t as usize];
                let normal = || {
                    let [na, nb, nc] =
                        tri.map(|i| s.normals.get(i as usize).copied().unwrap_or_default());
                    normalize(add(add(scale(na, w[0]), scale(nb, w[1])), scale(nc, w[2])))
                };
                match best.iter_mut().find(|b| b.0 == face) {
                    Some(b) if d < b.1 => *b = (face, d, normal()),
                    Some(_) => {}
                    None => best.push((face, d, normal())),
                }
            }
        }
        best.sort_by(|a, b| a.1.total_cmp(&b.1));
        best.into_iter().map(|(f, _, n)| (f, n)).collect()
    }
}

/// The point of triangle abc nearest p, and its weights on a, b, c
/// (Ericson, Real-Time Collision Detection, 5.1.5).
fn closest_on_triangle(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (add(a, scale(ab, v)), [1.0 - v, v, 0.0]);
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (add(a, scale(ac, w)), [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(b, scale(sub(c, b), w)), [0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    (add(add(a, scale(ab, v)), scale(ac, w)), [1.0 - v - w, v, w])
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    dot(sub(a, b), sub(a, b)).sqrt()
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    if l > 1e-12 { scale(a, 1.0 / l) } else { a }
}

fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    add(a, scale(sub(b, a), t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::ids::ElementName;
    use cad_protocol::methods::shape::{EdgeRange, FaceRange};

    /// A mesh as the engine sends one: every corner its own point.
    #[derive(Default)]
    struct Mesh(TessellatedShape);

    type Corner = ([f32; 3], [f32; 3]);

    impl Mesh {
        fn face(&mut self, tris: &[[Corner; 3]]) {
            let s = &mut self.0;
            let start = s.indices.len() as u32;
            for t in tris {
                for (p, n) in t {
                    s.indices.push(s.positions.len() as u32);
                    s.positions.push(*p);
                    s.normals.push(*n);
                }
            }
            let n = s.result.faces.len() + 1;
            s.result.faces.push(FaceRange {
                element: ElementName(format!("Face{n}")),
                start,
                count: 3 * tris.len() as u32,
                made_by: None,
                opens: None,
                body: None,
                kind: None,
            });
        }

        /// A flat quad a, b, c, d (counter-clockwise seen from `n`).
        fn quad(&mut self, [a, b, c, d]: [[f32; 3]; 4], n: [f32; 3]) {
            self.face(&[[(a, n), (b, n), (c, n)], [(a, n), (c, n), (d, n)]]);
        }

        fn edge(&mut self, points: &[[f32; 3]]) {
            let s = &mut self.0;
            let n = s.result.edges.len() + 1;
            s.result.edges.push(EdgeRange {
                element: ElementName(format!("Edge{n}")),
                start: s.edge_positions.len() as u32,
                count: points.len() as u32,
                made_by: None,
                kind: None,
            });
            s.edge_positions.extend_from_slice(points);
        }
    }

    /// A box from the origin to `[x, y, z]`: six faces, twelve edges.
    fn cuboid(hi: [f32; 3]) -> TessellatedShape {
        let mut m = Mesh::default();
        cuboid_into(&mut m, [0.0; 3], hi);
        m.0
    }

    fn cuboid_into(m: &mut Mesh, lo: [f32; 3], hi: [f32; 3]) {
        let p = |i: u8| {
            [
                if i & 1 != 0 { hi[0] } else { lo[0] },
                if i & 2 != 0 { hi[1] } else { lo[1] },
                if i & 4 != 0 { hi[2] } else { lo[2] },
            ]
        };
        m.quad([p(0), p(2), p(3), p(1)], [0.0, 0.0, -1.0]);
        m.quad([p(4), p(5), p(7), p(6)], [0.0, 0.0, 1.0]);
        m.quad([p(0), p(1), p(5), p(4)], [0.0, -1.0, 0.0]);
        m.quad([p(2), p(6), p(7), p(3)], [0.0, 1.0, 0.0]);
        m.quad([p(0), p(4), p(6), p(2)], [-1.0, 0.0, 0.0]);
        m.quad([p(1), p(3), p(7), p(5)], [1.0, 0.0, 0.0]);
        for (a, b) in [
            (0, 1),
            (2, 3),
            (4, 5),
            (6, 7),
            (0, 2),
            (1, 3),
            (4, 6),
            (5, 7),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ] {
            m.edge(&[p(a), p(b)]);
        }
    }

    /// A cylinder round z, radius `r`, height `h`: its side one face with
    /// a seam at +x, its ends two faces, `n` segments round.
    fn cylinder(r: f32, h: f32, n: usize) -> TessellatedShape {
        let mut m = Mesh::default();
        let at = |i: usize| {
            let a = std::f32::consts::TAU * i as f32 / n as f32;
            (a.cos(), a.sin())
        };
        let mut side = Vec::new();
        for i in 0..n {
            let ((c0, s0), (c1, s1)) = (at(i), at(i + 1));
            let (n0, n1) = ([c0, s0, 0.0], [c1, s1, 0.0]);
            let (a, b) = ([r * c0, r * s0, 0.0], [r * c1, r * s1, 0.0]);
            let (c, d) = ([r * c1, r * s1, h], [r * c0, r * s0, h]);
            side.push([(a, n0), (b, n1), (c, n1)]);
            side.push([(a, n0), (c, n1), (d, n0)]);
        }
        m.face(&side);
        for (z, nz) in [(0.0, -1.0), (h, 1.0)] {
            let fan: Vec<[Corner; 3]> = (0..n)
                .map(|i| {
                    let ((c0, s0), (c1, s1)) = (at(i), at(i + 1));
                    let nn = [0.0, 0.0, nz];
                    [
                        ([0.0, 0.0, z], nn),
                        ([r * c0, r * s0, z], nn),
                        ([r * c1, r * s1, z], nn),
                    ]
                })
                .collect();
            m.face(&fan);
        }
        for z in [0.0, h] {
            let ring: Vec<[f32; 3]> = (0..=n).map(|i| [r * at(i).0, r * at(i).1, z]).collect();
            m.edge(&ring);
        }
        m.edge(&[[r, 0.0, 0.0], [r, 0.0, h]]);
        m.0
    }

    fn front() -> ViewFrame {
        ViewFrame {
            toward_viewer: [0.0, -1.0, 0.0],
            right: [1.0, 0.0, 0.0],
        }
    }

    fn length(c: &ProjectedCurve) -> f64 {
        let pts = match &c.curve {
            Curve2::Line { start, end } => vec![*start, *end],
            Curve2::Polyline { points } => points.clone(),
            _ => unreachable!("lines and polylines only"),
        };
        pts.windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum()
    }

    fn total(r: &ProjectResult, visible: bool, class: EdgeClass) -> f64 {
        r.curves
            .iter()
            .filter(|c| c.visible == visible && c.class == class)
            .map(length)
            .sum()
    }

    /// An edge whose faces meet smoothly at its middle only (a mitred
    /// sweep's corner, creased everywhere else): sharp, not tangent.
    #[test]
    fn an_edge_smooth_at_one_point_is_sharp() {
        let mut m = Mesh::default();
        let up = [0.0, 0.0, 1.0];
        m.quad(
            [
                [-10.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                [0.0, 10.0, 0.0],
                [-10.0, 10.0, 0.0],
            ],
            up,
        );
        // its neighbour's normals lean over at the ends, upright at y = 5
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let lean = [s, 0.0, s];
        let strip = |y0: f32, n0: [f32; 3], y1: f32, n1: [f32; 3]| {
            let (a, b) = ([0.0, y0, 0.0], [0.0, y1, 0.0]);
            let (c, d) = ([10.0, y1, -10.0], [10.0, y0, -10.0]);
            [[(a, n0), (d, n0), (c, n1)], [(a, n0), (c, n1), (b, n1)]]
        };
        let [t0, t1] = strip(0.0, lean, 5.0, up);
        let [t2, t3] = strip(5.0, up, 10.0, lean);
        m.face(&[t0, t1, t2, t3]);
        m.edge(&[[0.0, 0.0, 0.0], [0.0, 5.0, 0.0], [0.0, 10.0, 0.0]]);
        let model = MeshModel::new(&m.0);
        assert_eq!(model.edges[0].class, EdgeClass::Sharp);
    }

    /// A rib under a skin a millimetre thick, on a part three metres
    /// across (a pixel there is deeper than the skin): hidden.
    #[test]
    fn a_rib_under_a_thin_skin_is_hidden() {
        let mut m = Mesh::default();
        cuboid_into(&mut m, [0.0, 0.0, 10.0], [3000.0, 3000.0, 11.0]);
        cuboid_into(&mut m, [100.0, 100.0, 0.0], [2900.0, 110.0, 10.0]);
        let top = ViewFrame {
            toward_viewer: [0.0, 0.0, 1.0],
            right: [1.0, 0.0, 0.0],
        };
        let r = MeshModel::new(&m.0).project(&top, VIEW_PIXELS);
        let inside =
            |p: &[f64; 2]| (50.0..2950.0).contains(&p[0]) && (50.0..2950.0).contains(&p[1]);
        for c in r.curves.iter().filter(|c| c.visible) {
            let Curve2::Line { start, end } = &c.curve else {
                panic!("{c:?}");
            };
            assert!(!inside(start) && !inside(end), "the rib shows: {c:?}");
        }
        assert!(
            total(&r, false, EdgeClass::Sharp) > 2.0 * 2800.0,
            "its long sides, hidden"
        );
    }

    /// Seen from the front, a box is its front face's outline: every line
    /// on it and none named (nothing picks a quick view).
    #[test]
    fn a_box_from_the_front_is_its_outline() {
        let shape = cuboid([10.0, 20.0, 30.0]);
        let r = MeshModel::new(&shape).project(&front(), 1024);
        let on_outline = |p: [f64; 2]| {
            let near = |a: f64, b: f64| (a - b).abs() < 0.05;
            (near(p[0], 0.0) || near(p[0], 10.0) || near(p[1], 0.0) || near(p[1], 30.0))
                && (-0.05..=10.05).contains(&p[0])
                && (-0.05..=30.05).contains(&p[1])
        };
        for c in &r.curves {
            let Curve2::Line { start, end } = c.curve else {
                panic!("straight edges come as lines: {c:?}");
            };
            assert!(on_outline(start) && on_outline(end), "{c:?}");
            assert_eq!(c.source, None);
        }
        // the front face's four edges, and the back's under them
        let shown = total(&r, true, EdgeClass::Sharp);
        assert!(shown >= 80.0 - 0.1, "{shown}");
        assert!((r.bounds[1][0] - 10.0).abs() < 1e-3 && (r.bounds[1][1] - 30.0).abs() < 1e-3);
    }

    /// From an isometric corner, the three edges at the far corner are
    /// hidden and the nine others show.
    #[test]
    fn a_box_from_a_corner_hides_three_edges() {
        let shape = cuboid([10.0, 20.0, 30.0]);
        let s = 1.0 / 3f64.sqrt();
        let t = 1.0 / 2f64.sqrt();
        let frame = ViewFrame {
            toward_viewer: [s, -s, s],
            right: [t, t, 0.0],
        };
        let r = MeshModel::new(&shape).project(&frame, 2048);
        // each edge's length in the view
        let seen = |a: [f64; 3], b: [f64; 3]| {
            let (p, q) = (frame.map(a), frame.map(b));
            (q[0] - p[0]).hypot(q[1] - p[1])
        };
        let far = [0.0, 20.0, 0.0];
        let hidden: f64 = [[10.0, 20.0, 0.0], [0.0, 0.0, 0.0], [0.0, 20.0, 30.0]]
            .into_iter()
            .map(|b| seen(far, b))
            .sum();
        let all: f64 = shape
            .result
            .edges
            .iter()
            .map(|e| {
                let p = &shape.edge_positions[e.start as usize..(e.start + e.count) as usize];
                seen(p[0].map(f64::from), p[1].map(f64::from))
            })
            .sum();
        let (shown, behind) = (
            total(&r, true, EdgeClass::Sharp),
            total(&r, false, EdgeClass::Sharp),
        );
        assert!(
            (behind - hidden).abs() < 0.02 * hidden,
            "hidden {behind}, expected {hidden}"
        );
        assert!(
            (shown - (all - hidden)).abs() < 0.02 * all,
            "shown {shown} of {all}"
        );
    }

    /// A cylinder's seam is no line, its ends are its circles' edges, and
    /// from the side its outline is two silhouettes.
    #[test]
    fn a_cylinder_has_silhouettes_and_no_seam() {
        let shape = cylinder(5.0, 20.0, 48);
        let model = MeshModel::new(&shape);
        assert_eq!(
            model.edges.len(),
            2,
            "the two circles; the seam is left out"
        );
        assert!(model.edges.iter().all(|e| e.class == EdgeClass::Sharp));
        let r = model.project(&front(), 1024);
        let sides = total(&r, true, EdgeClass::Silhouette);
        assert!(
            (sides - 40.0).abs() < 1.0,
            "two silhouettes 20 long, {sides}"
        );
        for c in r.curves.iter().filter(|c| c.class == EdgeClass::Silhouette) {
            if let Curve2::Polyline { points } = &c.curve {
                for p in points {
                    assert!((p[0].abs() - 5.0).abs() < 0.05, "on the outline: {p:?}");
                }
            }
        }
        // from the top: the circles, no silhouettes (the side is edge-on)
        let top = ViewFrame {
            toward_viewer: [0.0, 0.0, 1.0],
            right: [1.0, 0.0, 0.0],
        };
        let r = model.project(&top, 1024);
        assert_eq!(total(&r, true, EdgeClass::Silhouette), 0.0);
        let circle = total(&r, true, EdgeClass::Sharp);
        assert!(circle > std::f64::consts::TAU * 5.0 * 0.99, "{circle}");
    }

    /// A flat plate running smoothly into a curved face: the edge between
    /// them is tangent; the plate's free edge, sharp.
    #[test]
    fn an_edge_between_faces_that_meet_smoothly_is_tangent() {
        let mut m = Mesh::default();
        let up = [0.0, 0.0, 1.0];
        m.quad(
            [
                [-10.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                [0.0, 10.0, 0.0],
                [-10.0, 10.0, 0.0],
            ],
            up,
        );
        // a quarter round of radius 5 going down from x = 0
        let n = 12;
        let at = |i: usize| {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / n as f32;
            (
                [5.0 * a.sin(), 5.0 * a.cos() - 5.0],
                [a.sin(), 0.0, a.cos()],
            )
        };
        let mut round = Vec::new();
        for i in 0..n {
            let ((p0, n0), (p1, n1)) = (at(i), at(i + 1));
            let a = [p0[0], 0.0, p0[1]];
            let b = [p1[0], 0.0, p1[1]];
            let c = [p1[0], 10.0, p1[1]];
            let d = [p0[0], 10.0, p0[1]];
            round.push([(a, n0), (b, n1), (c, n1)]);
            round.push([(a, n0), (c, n1), (d, n0)]);
        }
        m.face(&round);
        m.edge(&[[0.0, 0.0, 0.0], [0.0, 10.0, 0.0]]);
        m.edge(&[[-10.0, 0.0, 0.0], [-10.0, 10.0, 0.0]]);
        let shape = m.0;
        let model = MeshModel::new(&shape);
        let classes: Vec<EdgeClass> = model.edges.iter().map(|e| e.class).collect();
        assert_eq!(classes, [EdgeClass::Tangent, EdgeClass::Sharp]);
    }

    /// A view's box holds its straight lines and its curves alike (it
    /// once held the curves only; Standard 3 View lays views out by it).
    #[test]
    fn a_views_box_holds_lines_and_curves() {
        // a cylinder lying along y, its circles facing the front, and a
        // box beside it
        let along_y = cylinder(5.0, 20.0, 48);
        let mut m = Mesh::default();
        let turn = |p: [f32; 3]| [p[0], p[2], p[1]];
        for f in &along_y.result.faces {
            let tris: Vec<[Corner; 3]> = along_y.indices
                [f.start as usize..(f.start + f.count) as usize]
                .chunks_exact(3)
                .map(|t| {
                    [t[0], t[1], t[2]].map(|i| {
                        let i = i as usize;
                        (turn(along_y.positions[i]), turn(along_y.normals[i]))
                    })
                })
                .collect();
            m.face(&tris);
        }
        for e in &along_y.result.edges {
            let pts: Vec<[f32; 3]> = along_y.edge_positions
                [e.start as usize..(e.start + e.count) as usize]
                .iter()
                .map(|p| turn(*p))
                .collect();
            m.edge(&pts);
        }
        cuboid_into(&mut m, [20.0, 0.0, 0.0], [30.0, 10.0, 8.0]);
        let r = MeshModel::new(&m.0).project(&front(), 1024);
        assert!(
            r.curves
                .iter()
                .any(|c| matches!(c.curve, Curve2::Line { .. }))
        );
        assert!(
            r.curves
                .iter()
                .any(|c| matches!(c.curve, Curve2::Polyline { .. }))
        );
        let near = |a: f64, b: f64| (a - b).abs() < 0.05;
        let [lo, hi] = r.bounds;
        assert!(
            near(lo[0], -5.0) && near(hi[0], 30.0) && near(lo[1], -5.0) && near(hi[1], 8.0),
            "{:?}",
            r.bounds
        );
    }

    /// How long a part of 600 cylinders (about 600k triangles) takes:
    /// `cargo test --release -p cad-drawing quick_timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn quick_timing() {
        let one = cylinder(5.0, 20.0, 256);
        let mut part = Mesh::default();
        for k in 0..600 {
            let (dx, dy) = ((k % 30) as f32 * 12.0, (k / 30) as f32 * 12.0);
            let s = &one;
            let shift = |p: [f32; 3]| [p[0] + dx, p[1] + dy, p[2] + (k % 7) as f32];
            for f in &s.result.faces {
                let tris: Vec<[Corner; 3]> = s.indices
                    [f.start as usize..(f.start + f.count) as usize]
                    .chunks_exact(3)
                    .map(|t| {
                        [t[0], t[1], t[2]]
                            .map(|i| (shift(s.positions[i as usize]), s.normals[i as usize]))
                    })
                    .collect();
                part.face(&tris);
            }
            for e in &s.result.edges {
                let pts: Vec<[f32; 3]> = s.edge_positions
                    [e.start as usize..(e.start + e.count) as usize]
                    .iter()
                    .map(|p| shift(*p))
                    .collect();
                part.edge(&pts);
            }
        }
        let shape = part.0;
        let t = std::time::Instant::now();
        let model = MeshModel::new(&shape);
        let made = t.elapsed();
        let s = 1.0 / 3f64.sqrt();
        let t2 = 1.0 / 2f64.sqrt();
        let iso = ViewFrame {
            toward_viewer: [s, -s, s],
            right: [t2, t2, 0.0],
        };
        for (name, frame, px) in [
            ("front", front(), VIEW_PIXELS),
            ("iso", iso, VIEW_PIXELS),
            ("iso tile", iso, TILE_PIXELS),
        ] {
            let t = std::time::Instant::now();
            let r = model.project(&frame, px);
            eprintln!("{name}: {:?}, {} curves", t.elapsed(), r.curves.len());
        }
        eprintln!(
            "{} triangles, {} edges: model {made:?}",
            shape.indices.len() / 3,
            shape.result.edges.len()
        );
    }
}
