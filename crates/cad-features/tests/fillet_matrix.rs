//! The fillet matrix: generated
//! parts, from one edge of a block to fillets where freeform surfaces meet, in
//! loops and round corners, on solids and on open sheets, each rounded at a
//! ladder of radii through the engine's own Fillet (`cad_features::fillet`,
//! as a rebuild calls it). Every part is built through the feature model
//! (sketches, extrudes, revolves, lofts, sweeps, knits, shells, earlier
//! fillets) and its edges are picked by where they are, never by OCCT's order.
//!
//! What each rung should do is said with it: `Yes`, it should be
//! rounded; `No`, the geometry forbids it (it must be refused); `Either`,
//! whatever it does is fair (a radius that makes a face vanish). A `guess` says
//! the expectation is ours, not known behaviour.
//!
//! OCCT's word that a result is valid is not taken for right (a fillet
//! that lost half a face passed its checker). A build is checked
//! apart: valid, as many solids (or shells) as before, the volume gone the way
//! the edges say (a convex edge loses material, a concave one gains it; exactly
//! where worked out by hand), nothing changed far from the edges it rounded and
//! nothing lost there (points sampled each way), the fillet's faces tangent
//! to the faces they meet, and no edge it was asked to round still sharp on the
//! result (`still_sharp`: a round left out is valid, tangent and local, and the
//! volume of a small one is within what is allowed). Across the radii of one
//! scenario the result is named alike wherever it has as many faces, edges and
//! vertices and came from the same builder: a radius changed in the app must
//! not rename what a later feature picked. A failure says where OCCT stopped
//! (`cad_occt::fillet_report`: a contour it could not walk and why, a corner
//! it could not close, putting the faces together, a result its checker
//! refuses). Each case also times the fillet and the meshing of the result as
//! the view meshes it (0.05 mm), the fillet's faces apart.
//!
//! Run it with `make fillet-matrix` (ignored in a plain `cargo test`): each case
//! runs in a process of its own with a timeout, since a fillet can hang or take
//! the process down; the whole goes to `target/fillet-matrix.md` and `.json`. It
//! is a ratchet: `fillet_matrix_baseline.json` beside this file holds what each
//! case did when last accepted, and the run fails on a case that did worse (a
//! pass that no longer passes or builds something else, a refusal that became a
//! crash, a `No` built). Cases that did better are listed;
//! `make fillet-matrix-accept` records them. Numbers here are generated, none
//! from any real part.

mod common;
use common::*;
#[path = "fillet_matrix/review.rs"]
mod review;

use cad_features::{
    Bodies, Body, Chamfer, Cx, End, Extrude, Feature, Fillet, Knit, Library, Loft, Operation, Pick,
    Plane, Profile, Revolve, RevolveEnd, Shell, Sweep, Target, fillet, mesh,
    mesh_shape_for_drawing,
};
use cad_model::{Model, ObjectId, Results, rebuild};
use cad_occt::{Cancel, EdgeInfo, Kind, Shape, fillet_report, spline_faces_with};
use cad_protocol::sketch::Geometry;
use cad_topo::{ElementId, NamedShape, Reference};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI, TAU};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The feature id the matrix's fillet builds as (an earlier fillet a part is
/// built with is [`EARLIER`]).
const FEATURE: u64 = 900;
const EARLIER: u64 = 800;
/// The view's deflection (`cad-engine`'s `DRAWN_DEFLECTION`).
const DEFLECTION: f64 = 0.05;

// ------------------------------------------------------------- the geometry

const X: [f64; 3] = [1.0, 0.0, 0.0];
const Y: [f64; 3] = [0.0, 1.0, 0.0];
const Z: [f64; 3] = [0.0, 0.0, 1.0];

fn plane(origin: [f64; 3], x: [f64; 3], y: [f64; 3]) -> Plane {
    Plane {
        origin,
        x_axis: x,
        y_axis: y,
        normal: cross(x, y),
    }
}

/// The XZ plane through `y`: sketch (u, v) is (u, y, v); its normal -Y.
fn xz(y: f64) -> Plane {
    plane([0.0, y, 0.0], X, Z)
}

/// The YZ plane through `x`: sketch (u, v) is (x, u, v); its normal +X.
fn yz(x: f64) -> Plane {
    plane([x, 0.0, 0.0], Y, Z)
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn times(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(a: [f64; 3]) -> f64 {
    dot3(a, a).sqrt()
}

/// How far `p` is from the line through `at` along `dir`.
fn off_axis(p: [f64; 3], at: [f64; 3], dir: [f64; 3]) -> f64 {
    let d = unit(dir);
    let v = sub(p, at);
    norm(sub(v, times(d, dot3(v, d))))
}

/// An arc through three points, `m` between `a` and `b`.
fn arc3(a: [f64; 2], m: [f64; 2], b: [f64; 2]) -> Geo {
    let (ax, ay, bx, by, cx, cy) = (a[0], a[1], m[0], m[1], b[0], b[1]);
    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    let s = |x: f64, y: f64| x * x + y * y;
    let ux = (s(ax, ay) * (by - cy) + s(bx, by) * (cy - ay) + s(cx, cy) * (ay - by)) / d;
    let uy = (s(ax, ay) * (cx - bx) + s(bx, by) * (ax - cx) + s(cx, cy) * (bx - ax)) / d;
    let r = (ax - ux).hypot(ay - uy);
    let angle = |p: [f64; 2]| (p[1] - uy).atan2(p[0] - ux);
    let ccw = |from: f64, to: f64| (to - from).rem_euclid(TAU);
    let (t0, tm, t1) = (angle(a), angle(m), angle(b));
    if ccw(t0, tm) < ccw(t0, t1) {
        arc([ux, uy], r, t0, t0 + ccw(t0, t1))
    } else {
        arc([ux, uy], r, t1, t1 + ccw(t1, t0))
    }
}

/// A clamped cubic B-spline through these control points.
fn spline(poles: Vec<[f64; 2]>) -> Geo {
    let n = poles.len();
    assert!(n >= 4, "a cubic needs four poles");
    let k = n - 2;
    let mut multiplicities = vec![1u32; k];
    multiplicities[0] = 4;
    multiplicities[k - 1] = 4;
    (
        Geometry::BSpline {
            poles,
            weights: vec![],
            knots: (0..k).map(|i| i as f64).collect(),
            multiplicities,
            degree: 3,
            periodic: false,
        },
        false,
    )
}

/// An open polyline.
fn polyline(pts: &[[f64; 2]]) -> Vec<Geo> {
    pts.windows(2).map(|w| line(w[0], w[1])).collect()
}

/// A slot: two half circles of radius `r` about `a` and `b` (on a line along
/// x), joined by straight sides.
fn stadium(a: [f64; 2], b: [f64; 2], r: f64) -> Vec<Geo> {
    vec![
        line([a[0], a[1] - r], [b[0], b[1] - r]),
        arc(b, r, -FRAC_PI_2, FRAC_PI_2),
        line([b[0], b[1] + r], [a[0], a[1] + r]),
        arc(a, r, FRAC_PI_2, 3.0 * FRAC_PI_2),
    ]
}

// ------------------------------------------------------- building a part

#[derive(Clone, Copy, PartialEq)]
enum Join {
    New,
    Add,
    Cut,
}

/// A part built as the app builds one: features in a timeline, rebuilt.
struct Part {
    m: Model<Feature>,
    at: usize,
    last: Option<ObjectId>,
}

impl Part {
    fn new() -> Part {
        Part {
            m: Model::new(),
            at: 0,
            last: None,
        }
    }

    fn put(&mut self, kind: &str, f: Feature) -> ObjectId {
        let id = self
            .m
            .add(kind, &format!("{kind}{}", self.at + 1), f, Some(self.at));
        self.at += 1;
        self.m.set_tip(Some(id));
        id
    }

    fn sketch(&mut self, plane: Plane, geos: Vec<Geo>) -> ObjectId {
        self.put("Sketch", Feature::Sketch(sketch_on(plane, geos)))
    }

    fn solid(&mut self, kind: &str, f: Feature) -> ObjectId {
        let id = self.put(kind, f);
        self.last = Some(id);
        id
    }

    /// What a join builds on: the whole part where it goes (the last join
    /// and every solid feature after it, `join_bases`).
    fn bases(&self, j: Join) -> Vec<ObjectId> {
        match j {
            Join::New => vec![],
            _ => cad_features::join_bases(&self.m.doc, self.m.doc.order(), self.at),
        }
    }

    /// `pick`'s edges of the part as it is rounded at `r`: a Fillet in the
    /// timeline, as the app adds one.
    fn round(&mut self, pick: &Sel, r: f64) -> Result<ObjectId, String> {
        let base = self.base()?;
        let body = base.bodies.get(base.body).expect("the body");
        let edges = targets(body, &pick(&body.shape)?)?;
        let f = Fillet {
            base: self.last.expect("built"),
            bases: vec![],
            edges,
            radius: r,
            radii: vec![],
        };
        Ok(self.solid("Fillet", Feature::Fillet(f)))
    }

    /// `pick`'s edges chamfered `size`: a Chamfer in the timeline.
    fn chamfer(&mut self, pick: &Sel, size: f64) -> Result<ObjectId, String> {
        let base = self.base()?;
        let body = base.bodies.get(base.body).expect("the body");
        let edges = targets(body, &pick(&body.shape)?)?;
        let c = Chamfer {
            base: self.last.expect("built"),
            bases: vec![],
            edges,
            size,
            second: None,
            angle: false,
        };
        Ok(self.solid("Chamfer", Feature::Chamfer(c)))
    }

    fn operation(j: Join) -> Operation {
        match j {
            Join::Cut => Operation::Cut,
            _ => Operation::Add,
        }
    }

    fn extrude_to(&mut self, plane: Plane, geos: Vec<Geo>, end: End, j: Join) -> ObjectId {
        let s = self.sketch(plane, geos);
        let mut x = Extrude::blind(s, 1.0);
        x.end = end;
        x.operation = Self::operation(j);
        x.bases = self.bases(j);
        self.solid("Extrude", Feature::Extrude(x))
    }

    fn extrude(&mut self, plane: Plane, geos: Vec<Geo>, length: f64, j: Join) -> ObjectId {
        self.extrude_to(plane, geos, End::Blind { length }, j)
    }

    /// A surface body of its own: the sketch's curves, open ones too, swept.
    fn surface_extrude(&mut self, plane: Plane, geos: Vec<Geo>, length: f64) -> ObjectId {
        let s = self.sketch(plane, geos);
        let mut x = Extrude::blind(s, length);
        x.surface = true;
        self.solid("Extrude", Feature::Extrude(x))
    }

    fn revolve(
        &mut self,
        plane: Plane,
        geos: Vec<Geo>,
        axis: ([f64; 3], [f64; 3]),
        degrees: f64,
        j: Join,
    ) -> ObjectId {
        let s = self.sketch(plane, geos);
        let r = Revolve {
            profile: Profile::Sketch(s),
            bases: self.bases(j),
            axis: Pick::Axis {
                point: axis.0,
                direction: axis.1,
            },
            operation: Self::operation(j),
            end: RevolveEnd::Blind { angle: degrees },
            thin: None,
            merge: true,
            surface: false,
            apart: vec![],
            only: vec![],
        };
        self.solid("Revolve", Feature::Revolve(r))
    }

    fn loft(&mut self, sections: Vec<(Plane, Vec<Geo>)>, j: Join) -> ObjectId {
        let profiles = sections
            .into_iter()
            .map(|(p, g)| Profile::Sketch(self.sketch(p, g)))
            .collect();
        let l = Loft {
            profiles,
            bases: self.bases(j),
            operation: Self::operation(j),
            surface: false,
            ruled: false,
            closed: false,
            thin: None,
            guides: vec![],
            guide_joins: vec![],
            merge: true,
            skin: None,
            apart: vec![],
            only: vec![],
        };
        self.solid("Loft", Feature::Loft(l))
    }

    fn sweep(&mut self, profile: (Plane, Vec<Geo>), path: (Plane, Vec<Geo>), j: Join) -> ObjectId {
        let p = self.sketch(profile.0, profile.1);
        let q = self.sketch(path.0, path.1);
        let s = Sweep {
            profile: Profile::Sketch(p),
            path: vec![Pick::Sketch { sketch: q }],
            bases: self.bases(j),
            frenet: false,
            operation: Self::operation(j),
            thin: None,
            surface: false,
            merge: true,
            apart: vec![],
            only: vec![],
        };
        self.solid("Sweep", Feature::Sweep(s))
    }

    /// The bodies after its last feature.
    fn bodies(&self) -> Result<Bodies, String> {
        let last = self.last.ok_or("nothing built")?;
        let library = Library::default();
        let mut results = Results::default();
        rebuild(&self.m.doc, &library, &mut results, &|| false);
        match results.get(last).map(|b| &b.result) {
            Some(Ok(b)) => b.bodies().cloned().ok_or_else(|| "no bodies".to_owned()),
            Some(Err(e)) => Err(format!("{}: {}", e.summary, e.message)),
            None => Err("it was not built".to_owned()),
        }
    }

    /// The part to round: its bodies and the one its last feature changed.
    fn base(&self) -> Result<Base, String> {
        let bodies = self.bodies()?;
        let last = self.last.expect("built");
        let body = bodies
            .iter()
            .find(|b| b.changed_by == last)
            .or_else(|| bodies.iter().last())
            .ok_or("no body")?
            .id;
        Ok(Base { bodies, body })
    }
}

/// What a scenario rounds: the part's bodies and the body.
struct Base {
    bodies: Bodies,
    body: ObjectId,
}

impl Base {
    fn shape(&self) -> &NamedShape {
        &self.bodies.get(self.body).expect("the body").shape
    }

    /// A base made of one shape no feature built (a fixture's).
    fn of_shape(shape: Shape) -> Result<Base, String> {
        let named = NamedShape::roots(2, shape).map_err(|e| format!("{e:?}"))?;
        Ok(Base {
            bodies: Bodies(vec![Body {
                id: ObjectId(2),
                changed_by: ObjectId(2),
                from: None,
                shape: named,
                sheet: None,
            }]),
            body: ObjectId(2),
        })
    }

    /// This base with `pick`'s edges rounded at `r` first (an earlier Fillet).
    fn rounded(self, pick: &Sel, r: f64) -> Result<Base, String> {
        let edges = pick(self.shape())?;
        let body = self.bodies.get(self.body).expect("the body");
        let f = Fillet {
            base: self.body,
            bases: vec![],
            edges: targets(body, &edges)?,
            radius: r,
            radii: vec![],
        };
        let (bodies, _) = fillet(EARLIER, &f, &Cx::of(&self.bodies), &Cancel::new())
            .map_err(|e| format!("the earlier fillet: {}", e.message))?;
        Ok(Base {
            bodies,
            body: self.body,
        })
    }
}

fn targets(body: &Body, edges: &[u32]) -> Result<Vec<Target>, String> {
    edges
        .iter()
        .map(|&i| {
            Reference::to(&body.shape, Kind::Edge, i)
                .map(|reference| Target {
                    body: body.id,
                    reference,
                })
                .ok_or_else(|| format!("no reference to edge {i}"))
        })
        .collect()
}

// --------------------------------------------------------- picking edges

/// Edges of a body picked by where they are (1-based indices).
type Sel = Box<dyn Fn(&NamedShape) -> Result<Vec<u32>, String>>;

fn seams(s: &NamedShape) -> BTreeSet<u32> {
    cad_occt::sketch::seam_edges(&s.shape)
        .unwrap_or_default()
        .into_iter()
        .collect()
}

fn edge_count(s: &NamedShape) -> u32 {
    s.topology.edges.len() as u32
}

/// The one edge through `p`.
fn edge_at(s: &NamedShape, p: [f64; 3]) -> Result<u32, String> {
    let hits: Vec<u32> = (1..=edge_count(s))
        .filter(|&i| {
            s.shape
                .sub_shape(Kind::Edge, i)
                .and_then(|e| e.distances_of(&[p]))
                .map(|d| d[0] < 1e-6)
                .unwrap_or(false)
        })
        .collect();
    match hits.as_slice() {
        [one] => Ok(*one),
        [] => Err(format!("no edge through {p:?}")),
        many => Err(format!("{} edges through {p:?}", many.len())),
    }
}

/// The edges through these points, one each, in this order.
fn through(points: Vec<[f64; 3]>) -> Sel {
    Box::new(move |s| points.iter().map(|&p| edge_at(s, p)).collect())
}

/// Every edge but the seams that `keep` keeps.
fn edges_where(keep: impl Fn(&EdgeInfo) -> bool + 'static) -> Sel {
    Box::new(move |s| {
        let seam = seams(s);
        Ok((1..=edge_count(s))
            .filter(|i| !seam.contains(i) && keep(&s.topology.edges[*i as usize - 1]))
            .collect())
    })
}

fn all_edges() -> Sel {
    edges_where(|_| true)
}

/// Every edge (but seams) of the faces `keep` keeps (1-based face, the shape).
fn face_edges(keep: impl Fn(&NamedShape, u32) -> bool + 'static) -> Sel {
    Box::new(move |s| {
        let seam = seams(s);
        let mut out = vec![];
        for f in 1..=s.topology.faces.len() as u32 {
            if keep(s, f) {
                for &e in s.topology.edges_of_face(f) {
                    if !seam.contains(&e) && !out.contains(&e) {
                        out.push(e);
                    }
                }
            }
        }
        Ok(out)
    })
}

/// Every edge either picks, in their order.
fn both(a: Sel, b: Sel) -> Sel {
    Box::new(move |s| {
        let mut out = a(s)?;
        for e in b(s)? {
            if !out.contains(&e) {
                out.push(e);
            }
        }
        Ok(out)
    })
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Each of the edge's start, middle and end passes `f`.
fn all_points(e: &EdgeInfo, f: impl Fn([f64; 3]) -> bool) -> bool {
    f(e.start) && f(e.middle) && f(e.end)
}

// ------------------------------------------------------------- scenarios

#[derive(Clone, Copy, PartialEq, Debug)]
enum Expect {
    Yes,
    No,
    Either,
}

impl Expect {
    fn word(self) -> &'static str {
        match self {
            Expect::Yes => "yes",
            Expect::No => "no",
            Expect::Either => "either",
        }
    }
}

#[derive(Clone)]
enum Radii {
    /// One radius on every edge.
    One(f64),
    /// Each edge picked its own, start and end, in pick order.
    Each(Vec<[f64; 2]>),
}

struct Rung {
    label: String,
    radii: Radii,
    expect: Expect,
    guess: bool,
}

fn rung(r: f64, expect: Expect) -> Rung {
    Rung {
        label: format!("r{r}"),
        radii: Radii::One(r),
        expect,
        guess: false,
    }
}

fn yes(r: f64) -> Rung {
    rung(r, Expect::Yes)
}

fn no(r: f64) -> Rung {
    rung(r, Expect::No)
}

fn either(r: f64) -> Rung {
    rung(r, Expect::Either)
}

/// Each edge its own radii.
fn each(label: &str, radii: Vec<[f64; 2]>, expect: Expect) -> Rung {
    Rung {
        label: label.to_owned(),
        radii: Radii::Each(radii),
        expect,
        guess: false,
    }
}

/// The expectation is ours, not known behaviour.
fn guessed(mut r: Rung) -> Rung {
    r.guess = true;
    r
}

struct Scenario {
    name: &'static str,
    group: &'static str,
    about: &'static str,
    build: Box<dyn Fn() -> Result<Base, String>>,
    pick: Sel,
    /// The result's volume for one radius all along, worked out by hand.
    exact: Option<Box<dyn Fn(f64) -> f64>>,
    rungs: Vec<Rung>,
}

fn scenario(
    name: &'static str,
    group: &'static str,
    about: &'static str,
    build: impl Fn() -> Result<Base, String> + 'static,
    pick: Sel,
    rungs: Vec<Rung>,
) -> Scenario {
    Scenario {
        name,
        group,
        about,
        build: Box::new(build),
        pick,
        exact: None,
        rungs,
    }
}

impl Scenario {
    fn exact(mut self, f: impl Fn(f64) -> f64 + 'static) -> Scenario {
        self.exact = Some(Box::new(f));
        self
    }
}

/// The area a round of radius `r` takes off a square corner's section, and how
/// far its centroid lies from each of the corner's sides.
fn corner_area(r: f64) -> f64 {
    r * r * (1.0 - PI / 4.0)
}

/// The same where the face on one side is only `w` wide and a face rises from
/// its far edge: past `w` the round runs into that face, which cuts it off,
/// carried on (the round keeps its surface). What it takes is the square
/// corner's round less the part of it past the rising face: the piece of the
/// corner between the arc and the far side, from `r - w` out.
fn overflow_area(r: f64, w: f64) -> f64 {
    if r <= w {
        return corner_area(r);
    }
    let e = r - w;
    corner_area(r) - (r * e - 0.5 * e * (r * r - e * e).sqrt() - 0.5 * r * r * (e / r).asin())
}

fn corner_centroid(r: f64) -> f64 {
    r * (10.0 - 3.0 * PI) / (12.0 - 3.0 * PI)
}

/// A box `a` x `b` x `c` with every edge rounded at `r`: corners spheres.
fn rounded_box(a: f64, b: f64, c: f64, r: f64) -> f64 {
    let (x, y, z) = (a - 2.0 * r, b - 2.0 * r, c - 2.0 * r);
    x * y * z
        + 2.0 * r * (x * y + x * z + y * z)
        + PI * r * r * (x + y + z)
        + 4.0 / 3.0 * PI * r * r * r
}

fn block_part(w: f64, d: f64, h: f64) -> Part {
    let mut p = Part::new();
    p.extrude(XY, rect(0.0, 0.0, w, d), h, Join::New);
    p
}

/// The plinth (tests/visual/free-fillet-plinth.json): four
/// lines 20 long centred 100 out on the diagonals, joined by concave arcs
/// through points 55 out on the axes.
fn plinth() -> Vec<Geo> {
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let diag = [[s, s], [-s, s], [-s, -s], [s, -s]];
    let ends: Vec<([f64; 2], [f64; 2])> = diag
        .iter()
        .map(|d| {
            let c = [100.0 * d[0], 100.0 * d[1]];
            let perp = [-d[1], d[0]];
            (
                [c[0] - 10.0 * perp[0], c[1] - 10.0 * perp[1]],
                [c[0] + 10.0 * perp[0], c[1] + 10.0 * perp[1]],
            )
        })
        .collect();
    let axes = [[0.0, 55.0], [-55.0, 0.0], [0.0, -55.0], [55.0, 0.0]];
    let mut g = vec![];
    for k in 0..4 {
        g.push(line(ends[k].0, ends[k].1));
        g.push(arc3(ends[k].1, axes[k], ends[(k + 1) % 4].0));
    }
    g
}

/// A plate of `n` by `n` holes.
fn holed_plate(n: usize) -> Vec<Geo> {
    let size = 10.0 * n as f64;
    let mut g = rect(0.0, 0.0, size, size);
    for i in 0..n {
        for j in 0..n {
            g.push(circle([5.0 + 10.0 * i as f64, 5.0 + 10.0 * j as f64], 2.0));
        }
    }
    g
}

/// A toothed outline: `teeth` trapezoidal teeth on a root circle.
fn toothed(teeth: usize, root: f64, tip: f64) -> Vec<Geo> {
    let mut pts = vec![];
    for k in 0..teeth {
        let a = TAU * k as f64 / teeth as f64;
        let step = TAU / teeth as f64;
        let at = |r: f64, t: f64| [r * t.cos(), r * t.sin()];
        pts.push(at(root, a));
        pts.push(at(tip, a + 0.2 * step));
        pts.push(at(tip, a + 0.45 * step));
        pts.push(at(root, a + 0.65 * step));
    }
    polygon(&pts)
}

/// The groove fixture (`cad-occt/tests/booleans.rs`): a
/// revolve of a shallow arc (0) or a cylinder (1), a capsule (2).
const GROOVE_ACROSS_SEAM: &str =
    include_str!("../../cad-occt/tests/fixtures/groove-across-seam.brep");

fn groove(solid: usize, degrees: f64) -> Result<Base, String> {
    use cad_occt::{Boolean, boolean, refine, rotation_matrix, solids::moved};
    let parts = Shape::from_brep_text(GROOVE_ACROSS_SEAM)
        .and_then(|s| s.children())
        .map_err(|e| e.to_string())?;
    let turn = rotation_matrix([0.0; 3], Z, degrees.to_radians()).ok_or("no turn")?;
    let tool = moved(&parts[2], turn).map_err(|e| e.to_string())?;
    let cut = boolean(Boolean::Cut, &[&parts[solid]], &[&tool], &Cancel::new())
        .and_then(|c| refine(&c.shape))
        .map_err(|e| e.to_string())?;
    Base::of_shape(cut.shape)
}

/// The groove's rim: the edges of the side (the biggest face) away from the
/// solid's ends.
fn groove_rim() -> Sel {
    Box::new(|s| {
        let t = &s.topology;
        let area = |f: u32| s.shape.face_props(f).map(|p| p.0).unwrap_or(0.0);
        let side = (1..=t.faces.len() as u32)
            .max_by(|a, b| area(*a).total_cmp(&area(*b)))
            .ok_or("no faces")?;
        let inside = |f: u32| {
            s.shape
                .face_props(f)
                .map(|p| (1.0..239.0).contains(&p.1[2]))
                .unwrap_or(false)
        };
        let mut rim: Vec<u32> = t
            .edges_of_face(side)
            .iter()
            .copied()
            .filter(|&e| {
                let beside = t.faces_of_edge(e);
                beside.len() == 2 && beside.iter().all(|&f| inside(f))
            })
            .collect();
        rim.sort_unstable();
        rim.dedup();
        Ok(rim)
    })
}

/// The first of a selection alone.
fn first_of(sel: Sel) -> Sel {
    Box::new(move |s| Ok(sel(s)?.into_iter().take(1).collect()))
}

fn scenarios() -> Vec<Scenario> {
    let mut v = vec![];

    // ------------------------------------------------------------ prismatic
    let (w, d, h) = (20.0, 10.0, 5.0);
    v.push(
        scenario(
            "block/one edge",
            "prismatic",
            "a block's vertical edge: the control",
            move || block_part(w, d, h).base(),
            through(vec![[w, 0.0, h / 2.0]]),
            vec![yes(0.01), yes(2.0), yes(4.99), yes(9.9), no(10.5)],
        )
        .exact(move |r| w * d * h - corner_area(r) * h),
    );
    v.push(
        scenario(
            "block/all twelve edges",
            "prismatic",
            "every edge of a block: eight corners where three rounds meet",
            move || block_part(w, d, h).base(),
            all_edges(),
            vec![yes(0.5), yes(1.5), yes(2.4), either(2.5), no(2.6)],
        )
        .exact(move |r| rounded_box(w, d, h, r)),
    );
    v.push(scenario(
        "block/corner of three radii",
        "prismatic",
        "the three edges at a corner, each its own radius",
        move || block_part(w, d, h).base(),
        through(vec![[w / 2.0, d, h], [w, d / 2.0, h], [w, d, h / 2.0]]),
        vec![
            each(
                "1, 2, 3",
                vec![[1.0, 1.0], [2.0, 2.0], [3.0, 3.0]],
                Expect::Yes,
            ),
            each(
                "3, 2, 1",
                vec![[3.0, 3.0], [2.0, 2.0], [1.0, 1.0]],
                Expect::Yes,
            ),
            guessed(each(
                "0.5, 1, 4",
                vec![[0.5, 0.5], [1.0, 1.0], [4.0, 4.0]],
                Expect::Yes,
            )),
            each(
                "2, 2, 2",
                vec![[2.0, 2.0], [2.0, 2.0], [2.0, 2.0]],
                Expect::Yes,
            ),
        ],
    ));
    v.push(scenario(
        "block/two of three at a corner",
        "prismatic",
        "a top edge and the vertical edge it meets; the third edge left sharp",
        move || block_part(w, d, h).base(),
        through(vec![[w / 2.0, d, h], [w, d, h / 2.0]]),
        vec![
            yes(2.0),
            each("1 then 3", vec![[1.0, 1.0], [3.0, 3.0]], Expect::Yes),
            each("3 then 1", vec![[3.0, 3.0], [1.0, 1.0]], Expect::Yes),
        ],
    ));
    let l_block = || {
        let mut p = Part::new();
        p.extrude(
            XY,
            polygon(&[
                [0.0, 0.0],
                [20.0, 0.0],
                [20.0, 8.0],
                [8.0, 8.0],
                [8.0, 20.0],
                [0.0, 20.0],
            ]),
            10.0,
            Join::New,
        );
        p.base()
    };
    v.push(scenario(
        "L block/mixed corner",
        "prismatic",
        "the inner corner: a concave vertical edge and the two convex top edges it meets",
        l_block,
        through(vec![[8.0, 8.0, 5.0], [14.0, 8.0, 10.0], [8.0, 14.0, 10.0]]),
        vec![yes(1.0), yes(2.0), yes(3.9)],
    ));
    v.push(scenario(
        "L block/every edge",
        "prismatic",
        "every edge of an L block: corners of two convex and one concave round",
        l_block,
        all_edges(),
        vec![yes(1.0), yes(2.5), yes(3.9)],
    ));
    // a corner of 30°, whose round touches its faces cot(15°), some 3.7 radii,
    // from the edge: past the three radii a fillet was allowed to reach, so
    // every radius was refused as changing the part far from it.
    // A triangle with two sides of 24 at the corner: its round takes the
    // section r²(cot 15° − 5π/12) and fits until its ball meets the third side
    let sharp = PI / 6.0;
    let acute = move || {
        [
            [0.0, 0.0],
            [24.0, 0.0],
            [24.0 * sharp.cos(), 24.0 * sharp.sin()],
        ]
    };
    let sliver = move |r: f64| 4.0 * r * r * (1.0 / (0.5 * sharp).tan() - 0.5 * (PI - sharp));
    v.push(
        scenario(
            "plate/acute corner of a cutout",
            "prismatic",
            "a triangular cutout's 30° corner through a plate: a concave edge whose round reaches past three radii",
            move || {
                let mut p = Part::new();
                let mut g = rect(0.0, 0.0, 40.0, 30.0);
                let hole: Vec<[f64; 2]> = acute().iter().map(|q| [q[0] + 8.0, q[1] + 6.0]).collect();
                g.extend(polygon(&hole));
                p.extrude(XY, g, 4.0, Join::New);
                p.base()
            },
            through(vec![[8.0, 6.0, 2.0]]),
            vec![yes(0.5), yes(2.0), yes(4.0), no(8.0)],
        )
        .exact(move |r| 4.0 * (40.0 * 30.0 - 144.0) + sliver(r)),
    );
    v.push(
        scenario(
            "wedge/acute edge",
            "prismatic",
            "a triangular prism's 30° edge: a convex edge whose round reaches past three radii",
            move || {
                let mut p = Part::new();
                p.extrude(XY, polygon(&acute()), 4.0, Join::New);
                p.base()
            },
            through(vec![[0.0, 0.0, 2.0]]),
            vec![yes(0.5), yes(2.0), yes(4.0), no(8.0)],
        )
        .exact(move |r| 4.0 * 144.0 - sliver(r)),
    );
    let pyramid = || {
        let mut p = block_part(20.0, 20.0, 10.0);
        let lo = [[-1.0, -1.0], [11.0, 11.0], [-1.0, 11.0]];
        let hi = [[21.0, -1.0], [9.0, 11.0], [21.0, 11.0]];
        for tri in [lo, hi] {
            p.extrude_to(
                yz(10.0),
                polygon(&tri),
                End::MidPlane { length: 60.0 },
                Join::Cut,
            );
            p.extrude_to(
                xz(10.0),
                polygon(&tri),
                End::MidPlane { length: 60.0 },
                Join::Cut,
            );
        }
        p.base()
    };
    v.push(scenario(
        "pyramid/four hips at the apex",
        "prismatic",
        "a square pyramid's four hip edges, meeting at one vertex",
        pyramid,
        through(vec![
            [5.0, 5.0, 5.0],
            [15.0, 5.0, 5.0],
            [15.0, 15.0, 5.0],
            [5.0, 15.0, 5.0],
        ]),
        vec![yes(0.5), yes(1.0), yes(2.0)],
    ));
    v.push(scenario(
        "pyramid/every edge",
        "prismatic",
        "every edge of a square pyramid: the apex of four, the base corners of three",
        pyramid,
        all_edges(),
        vec![yes(0.5), yes(1.0)],
    ));
    let rib = || {
        let mut p = block_part(40.0, 20.0, 4.0);
        p.extrude(at(4.0), rect(19.0, 0.0, 2.0, 20.0), 10.0, Join::Add);
        p.base()
    };
    v.push(scenario(
        "rib/top edges",
        "prismatic",
        "both top edges of a rib 2 thick: at 1 its top face vanishes (a full round)",
        rib,
        through(vec![[19.0, 10.0, 14.0], [21.0, 10.0, 14.0]]),
        vec![yes(0.5), yes(0.95), either(1.0), no(1.05)],
    ));
    v.push(scenario(
        "rib/foot and top",
        "prismatic",
        "a rib's two feet (concave) and its two top edges (convex), together; the top past 1 cannot be",
        rib,
        through(vec![
            [19.0, 10.0, 4.0],
            [21.0, 10.0, 4.0],
            [19.0, 10.0, 14.0],
            [21.0, 10.0, 14.0],
        ]),
        vec![
            yes(0.5),
            yes(0.9),
            each(
                "feet 3, top 0.9",
                vec![[3.0, 3.0], [3.0, 3.0], [0.9, 0.9], [0.9, 0.9]],
                Expect::Yes,
            ),
            no(3.0),
        ],
    ));
    let ledge = || {
        let mut p = Part::new();
        p.extrude(
            xz(0.0),
            polygon(&[
                [0.0, 0.0],
                [20.0, 0.0],
                [20.0, 6.0],
                [19.0, 6.0],
                [19.0, 10.0],
                [0.0, 10.0],
            ]),
            20.0,
            Join::New,
        );
        p.base()
    };
    v.push(scenario(
        "ledge/wider than the face beside it",
        "prismatic",
        "a ledge 1 wide: a round of its outer edge past 1 runs off the ledge (the edge is kept)",
        ledge,
        through(vec![[20.0, -10.0, 6.0]]),
        vec![
            yes(0.5),
            yes(0.99),
            guessed(yes(1.5)),
            guessed(either(3.0)),
        ],
    )
    // (the ledge's section is 196, 20 long; past 1 the step's wall cuts the round off)
    .exact(|r| 3920.0 - 20.0 * overflow_area(r, 1.0)));
    v.push(
        scenario(
            "ledge/4 wide under a wall 18 tall",
            "prismatic",
            "a ledge 4 wide whose wall is 18 tall: the wall is run on to cut the round off, by a face bounded inside the wall at 5 and at its foot at 6; both are to be named alike, or a fillet on the round's edge is lost when the radius is edited",
            || {
                let mut p = Part::new();
                p.extrude(
                    XY,
                    polygon(&[
                        [0.0, 0.0],
                        [40.0, 0.0],
                        [40.0, -12.0],
                        [36.0, -12.0],
                        [36.0, -30.0],
                        [0.0, -30.0],
                    ]),
                    20.0,
                    Join::New,
                );
                p.base()
            },
            through(vec![[40.0, -12.0, 10.0]]),
            vec![guessed(yes(5.0)), guessed(yes(6.0))],
        )
        // (its section is 40 by 30 less 4 by 18, 20 long)
        .exact(|r| 22560.0 - 20.0 * overflow_area(r, 4.0)),
    );
    v.push(
        scenario(
            "ledge/step's top past the step",
            "prismatic",
            "the step's top edge, its wall 4 tall: past 4 the round runs onto the ledge",
            ledge,
            through(vec![[19.0, -10.0, 10.0]]),
            vec![yes(1.0), yes(3.9), guessed(yes(4.5))],
        )
        // (past 4 the ledge cuts the round off)
        .exact(|r| 3920.0 - 20.0 * overflow_area(r, 4.0)),
    );
    v.push(scenario(
        "wedge/edge ending on a slanted face",
        "prismatic",
        "a top edge that ends where a face at 45° meets it",
        || {
            let mut p = Part::new();
            p.extrude(
                XY,
                polygon(&[[0.0, 0.0], [20.0, 0.0], [30.0, 10.0], [0.0, 10.0]]),
                5.0,
                Join::New,
            );
            p.base()
        },
        through(vec![[10.0, 0.0, 5.0]]),
        vec![yes(1.0), yes(2.0), yes(4.0)],
    ));
    let sliver = || {
        let mut p = Part::new();
        p.extrude(
            XY,
            polygon(&[[0.0, 0.0], [30.0, 0.0], [0.0, 10.0]]),
            5.0,
            Join::New,
        );
        p.base()
    };
    v.push(scenario(
        "wedge/acute corner",
        "prismatic",
        "a top edge running into a corner of 18°",
        sliver,
        through(vec![[15.0, 0.0, 5.0]]),
        vec![yes(0.5), yes(1.0), yes(2.0)],
    ));
    v.push(scenario(
        "wedge/both edges of an acute corner",
        "prismatic",
        "the two top edges that meet at a corner of 18°",
        sliver,
        through(vec![[15.0, 0.0, 5.0], [15.0, 5.0, 5.0]]),
        vec![yes(0.5), yes(1.0)],
    ));
    let corners_first = || {
        block_part(30.0, 20.0, 10.0).base()?.rounded(
            &through(vec![
                [0.0, 0.0, 5.0],
                [30.0, 0.0, 5.0],
                [30.0, 20.0, 5.0],
                [0.0, 20.0, 5.0],
            ]),
            3.0,
        )
    };
    v.push(scenario(
        "after corners/the top loop",
        "prismatic",
        "a block's vertical edges rounded at 3, then its top: a tangent loop of lines and arcs; past 3 the round would have to turn tighter than the corner it rolls round",
        corners_first,
        edges_where(|e| all_points(e, |p| near(p[2], 10.0))),
        vec![yes(1.0), yes(2.9), either(3.0), no(4.0), no(6.0)],
    ));
    v.push(scenario(
        "after corners/one edge of the top loop",
        "prismatic",
        "the same, one straight edge picked: the round goes all round the loop",
        corners_first,
        first_of(edges_where(|e| {
            e.curve == 0 && all_points(e, |p| near(p[2], 10.0))
        })),
        vec![yes(2.0)],
    ));
    let top_first = || {
        block_part(30.0, 20.0, 10.0).base()?.rounded(
            &through(vec![
                [15.0, 0.0, 10.0],
                [30.0, 10.0, 10.0],
                [15.0, 20.0, 10.0],
                [0.0, 10.0, 10.0],
            ]),
            2.0,
        )
    };
    v.push(scenario(
        "after the top/the vertical edges",
        "prismatic",
        "a block's top edges rounded at 2, then its vertical edges, which now end in the top's corners",
        top_first,
        through(vec![
            [0.0, 0.0, 5.0],
            [30.0, 0.0, 5.0],
            [30.0, 20.0, 5.0],
            [0.0, 20.0, 5.0],
        ]),
        vec![yes(1.0), yes(2.0), yes(3.0)],
    ));
    let pocket = || {
        let mut p = block_part(40.0, 30.0, 10.0);
        p.extrude(at(10.0), rect(10.0, 8.0, 20.0, 14.0), -5.0, Join::Cut);
        p.base()?.rounded(
            &through(vec![
                [10.0, 8.0, 7.5],
                [30.0, 8.0, 7.5],
                [30.0, 22.0, 7.5],
                [10.0, 22.0, 7.5],
            ]),
            3.0,
        )
    };
    v.push(scenario(
        "pocket/floor after its corners",
        "prismatic",
        "a pocket's corners rounded at 3, then its floor: a concave tangent loop; past 3 the round cannot fit the corner",
        pocket,
        edges_where(|e| all_points(e, |p| near(p[2], 5.0))),
        vec![yes(1.0), yes(2.0), yes(2.9), either(3.0), no(4.0)],
    ));
    v.push(scenario(
        "pocket/rim after its corners",
        "prismatic",
        "the same pocket's rim: a convex tangent loop",
        pocket,
        edges_where(|e| {
            all_points(e, |p| {
                near(p[2], 10.0) && (9.0..31.0).contains(&p[0]) && (7.0..23.0).contains(&p[1])
            })
        }),
        vec![yes(1.0), yes(2.0)],
    ));
    let slot = || {
        let mut p = Part::new();
        p.extrude(
            XY,
            stadium([10.0, 10.0], [30.0, 10.0], 5.0),
            10.0,
            Join::New,
        );
        p.base()
    };
    v.push(scenario(
        "stadium/top loop",
        "prismatic",
        "the top of a slot-shaped boss: a tangent loop of two lines and two half circles",
        slot,
        edges_where(|e| all_points(e, |p| near(p[2], 10.0))),
        vec![yes(1.0), yes(3.0), yes(4.9), either(5.0), no(5.5)],
    ));
    v.push(scenario(
        "stadium/one edge of its top",
        "prismatic",
        "the same, one half circle picked",
        slot,
        first_of(edges_where(|e| {
            e.curve == 1 && all_points(e, |p| near(p[2], 10.0))
        })),
        vec![yes(3.0)],
    ));
    v.push(scenario(
        "plinth/its top",
        "prismatic",
        "the plinth: concave arcs and short lines, convex where they meet",
        || {
            let mut p = Part::new();
            p.extrude(XY, plinth(), 15.0, Join::New);
            p.base()
        },
        edges_where(|e| all_points(e, |p| near(p[2], 15.0))),
        vec![yes(0.3), yes(1.5), yes(5.0)],
    ));
    v.push(scenario(
        "block/variable radius",
        "prismatic",
        "one edge from 1 to 3; then it and the vertical edge at one end, at 2",
        move || block_part(w, d, h).base(),
        through(vec![[w / 2.0, 0.0, h]]),
        vec![
            each("1 to 3", vec![[1.0, 3.0]], Expect::Yes),
            each("3 to 1", vec![[3.0, 1.0]], Expect::Yes),
            each("0.5 to 4", vec![[0.5, 4.0]], Expect::Yes),
        ],
    ));
    v.push(scenario(
        "block/variable meeting constant",
        "prismatic",
        "a top edge from 1 to 3 and a vertical edge at 2 that it meets",
        move || block_part(w, d, h).base(),
        through(vec![[w / 2.0, 0.0, h], [w, 0.0, h / 2.0]]),
        vec![
            each("1 to 3, 2", vec![[1.0, 3.0], [2.0, 2.0]], Expect::Yes),
            each("3 to 1, 2", vec![[3.0, 1.0], [2.0, 2.0]], Expect::Yes),
        ],
    ));

    // ----------------------------------------------------- analytic curved
    let boss = || {
        let mut p = Part::new();
        p.extrude(XY, rect(-20.0, -20.0, 40.0, 40.0), 5.0, Join::New);
        p.extrude(at(5.0), vec![circle([0.0, 0.0], 8.0)], 10.0, Join::Add);
        p.base()
    };
    let on_boss = |z: f64| {
        edges_where(move |e| {
            all_points(e, |p| near(p[2], z) && near(off_axis(p, [0.0; 3], Z), 8.0))
        })
    };
    v.push(
        scenario(
            "boss/foot",
            "analytic",
            "a cylinder boss's foot on a plate: a concave circle",
            boss,
            on_boss(5.0),
            vec![yes(1.0), yes(3.0), yes(6.0)],
        )
        .exact(|r| {
            40.0 * 40.0 * 5.0 + PI * 64.0 * 10.0 + TAU * (8.0 + corner_centroid(r)) * corner_area(r)
        }),
    );
    v.push(
        scenario(
            "boss/rim",
            "analytic",
            "a cylinder boss's top rim: a convex circle",
            boss,
            on_boss(15.0),
            vec![yes(1.0), yes(4.0), yes(7.9), no(8.1)],
        )
        .exact(|r| {
            40.0 * 40.0 * 5.0 + PI * 64.0 * 10.0 - TAU * (8.0 - corner_centroid(r)) * corner_area(r)
        }),
    );
    v.push(scenario(
        "boss/foot and rim",
        "analytic",
        "both at once",
        boss,
        both(on_boss(5.0), on_boss(15.0)),
        vec![yes(2.0), yes(4.0)],
    ));
    let tee = |branch: f64| {
        move || {
            let mut p = Part::new();
            p.extrude(XY, vec![circle([0.0, 0.0], 10.0)], 40.0, Join::New);
            p.extrude(yz(0.0), vec![circle([0.0, 20.0], branch)], 22.0, Join::Add);
            p.base()
        }
    };
    let saddle = |e: &EdgeInfo| {
        all_points(e, |p| near(off_axis(p, [0.0; 3], Z), 10.0) && p[0] > -1e-6)
            && (5.0..35.0).contains(&e.middle[2])
            && e.curve != 0
    };
    v.push(scenario(
        "tee/branch on a cylinder",
        "analytic",
        "a branch of radius 4 on a cylinder of 10: the saddle where they meet (concave)",
        tee(4.0),
        edges_where(saddle),
        vec![yes(0.5), yes(1.0), yes(2.0), yes(3.0)],
    ));
    v.push(scenario(
        "tee/branch almost as wide",
        "analytic",
        "a branch of radius 9.9 on a cylinder of 10: the saddle almost touches itself",
        tee(9.9),
        edges_where(saddle),
        vec![guessed(yes(0.5)), guessed(yes(1.0))],
    ));
    v.push(scenario(
        "tee/branch as wide",
        "analytic",
        "a branch as wide as the cylinder: the saddle has two points where the surfaces touch",
        tee(10.0),
        edges_where(saddle),
        vec![either(0.5), either(1.0)],
    ));
    let tube = || {
        let mut p = Part::new();
        p.extrude(XY, vec![circle([0.0, 0.0], 15.0)], 40.0, Join::New);
        p.extrude(at(-1.0), vec![circle([0.0, 0.0], 11.0)], 42.0, Join::Cut);
        p.extrude(yz(0.0), vec![circle([0.0, 20.0], 3.0)], 20.0, Join::Cut);
        p.base()
    };
    let on_tube = |radius: f64| {
        edges_where(move |e| {
            all_points(e, |p| near(off_axis(p, [0.0; 3], Z), radius) && p[0] > 0.0)
                && (15.0..25.0).contains(&e.middle[2])
                && e.curve != 0
        })
    };
    v.push(scenario(
        "tube/radial hole, outside",
        "analytic",
        "a radial hole through a tube's wall: its rim on the outside (convex saddle)",
        tube,
        on_tube(15.0),
        vec![yes(0.5), yes(1.0), yes(2.0)],
    ));
    v.push(scenario(
        "tube/radial hole, both rims",
        "analytic",
        "the same hole's rims outside and in the bore",
        tube,
        both(on_tube(15.0), on_tube(11.0)),
        vec![yes(0.5), yes(1.0)],
    ));
    v.push(scenario(
        "groove/across a revolve's seam",
        "analytic",
        "the groove cut across a revolve's seam: its rim",
        || groove(0, 0.0),
        groove_rim(),
        vec![yes(1.0), yes(3.0)],
    ));
    v.push(scenario(
        "groove/across a revolve's seam, one edge",
        "analytic",
        "the same, one edge of the rim picked",
        || groove(0, 0.0),
        first_of(groove_rim()),
        vec![yes(3.0)],
    ));
    v.push(scenario(
        "groove/round a cylinder, away from its seam",
        "analytic",
        "the groove cut into a cylinder 40° from its seam",
        || groove(1, 40.0),
        groove_rim(),
        vec![yes(1.0), yes(3.0)],
    ));
    let dome = || {
        let mut p = Part::new();
        p.revolve(
            xz(0.0),
            vec![
                line([0.0, 0.0], [15.0, 0.0]),
                line([15.0, 0.0], [15.0, 10.0]),
                line([15.0, 10.0], [10.0, 10.0]),
                arc([0.0, 10.0], 10.0, 0.0, FRAC_PI_2),
                line([0.0, 20.0], [0.0, 0.0]),
            ],
            ([0.0; 3], Z),
            360.0,
            Join::New,
        );
        p.base()
    };
    let ring = |radius: f64, z: f64| {
        edges_where(move |e| {
            e.curve == 1
                && all_points(e, |p| {
                    near(p[2], z) && near(off_axis(p, [0.0; 3], Z), radius)
                })
        })
    };
    v.push(scenario(
        "dome/ledge and rim",
        "analytic",
        "a dome on a drum: the drum's rim (convex) and where the dome meets the ledge (concave)",
        dome,
        both(ring(15.0, 10.0), ring(10.0, 10.0)),
        vec![yes(0.5), yes(1.5), yes(2.4)],
    ));
    v.push(scenario(
        "dome/where the sphere meets the ledge",
        "analytic",
        "the concave circle alone",
        dome,
        ring(10.0, 10.0),
        vec![yes(1.0), yes(3.0)],
    ));
    v.push(scenario(
        "cone/both rims",
        "analytic",
        "a frustum's base and top rims",
        || {
            let mut p = Part::new();
            p.revolve(
                xz(0.0),
                polygon(&[[0.0, 0.0], [12.0, 0.0], [7.0, 15.0], [0.0, 15.0]]),
                ([0.0; 3], Z),
                360.0,
                Join::New,
            );
            p.base()
        },
        both(ring(12.0, 0.0), ring(7.0, 15.0)),
        vec![yes(1.0), yes(3.0)],
    ));
    v.push(scenario(
        "torus/on a plate",
        "analytic",
        "a torus fused to a plate through its middle: two concave circles",
        || {
            let mut p = Part::new();
            p.revolve(
                xz(0.0),
                vec![circle([20.0, 0.0], 5.0)],
                ([0.0; 3], Z),
                360.0,
                Join::New,
            );
            p.extrude(at(-3.0), rect(-30.0, -30.0, 60.0, 60.0), 3.0, Join::Add);
            p.base()
        },
        both(ring(15.0, 0.0), ring(25.0, 0.0)),
        vec![yes(0.5), yes(2.0)],
    ));
    v.push(scenario(
        "torus/groove in a plate",
        "analytic",
        "a torus cut from a plate: the groove's two rims (convex)",
        || {
            let mut p = Part::new();
            p.extrude(at(-8.0), rect(-30.0, -30.0, 60.0, 60.0), 8.0, Join::New);
            p.revolve(
                xz(0.0),
                vec![circle([20.0, 0.0], 5.0)],
                ([0.0; 3], Z),
                360.0,
                Join::Cut,
            );
            p.base()
        },
        both(ring(15.0, 0.0), ring(25.0, 0.0)),
        vec![yes(0.5), yes(2.0)],
    ));
    v.push(scenario(
        "fading/a tilted cylinder on a plate",
        "analytic",
        "a cylinder lying on a plate, tilted so it leaves it: the junction fades to nothing where they touch",
        || {
            let mut p = block_part(40.0, 40.0, 5.0);
            let dir = unit([0.0, 1.0, 0.1]);
            p.extrude(
                plane_through([20.0, -5.0, 12.0], dir),
                vec![circle([0.0, 0.0], 10.0)],
                50.0,
                Join::Add,
            );
            p.base()
        },
        edges_where(|e| {
            all_points(e, |p| near(p[2], 5.0)) && e.middle[1] > 0.5 && e.middle[1] < 39.5
                && (e.middle[0] - 20.0).abs() > 0.01
        }),
        vec![either(0.5), either(1.0)],
    ));
    v.push(scenario(
        "fading/a loft from a square to a circle",
        "freeform",
        "the four edges down a loft's side, sharp at the square and gone at the circle",
        || {
            let mut p = Part::new();
            p.loft(
                vec![
                    (XY, rect(-10.0, -10.0, 20.0, 20.0)),
                    (at(20.0), vec![circle([0.0, 0.0], 10.0)]),
                ],
                Join::New,
            );
            p.base()
        },
        edges_where(|e| e.middle[2] > 1.0 && e.middle[2] < 19.0),
        vec![either(0.5), either(1.0)],
    ));
    v.push(scenario(
        "straddle/a boss on a block's edge",
        "analytic",
        "a cylinder boss standing over a block's top front edge: its junction loop runs over the top and down the front",
        || {
            let mut p = block_part(40.0, 20.0, 10.0);
            p.extrude(XY, vec![circle([20.0, 0.0], 6.0)], 15.0, Join::Add);
            p.base()
        },
        edges_where(|e| {
            all_points(e, |p| near(off_axis(p, [20.0, 0.0, 0.0], Z), 6.0))
                && e.middle[2] > 0.5
                && e.middle[2] < 14.5
        }),
        vec![yes(0.5), yes(1.0), yes(2.0)],
    ));
    v.push(scenario(
        "gusset/every edge",
        "prismatic",
        "a triangular rib 2 thick between a plate and a wall: every edge it made, concave feet and convex top",
        || {
            let mut p = block_part(40.0, 30.0, 4.0);
            p.extrude(at(4.0), rect(0.0, 26.0, 40.0, 4.0), 20.0, Join::Add);
            p.extrude(
                yz(19.0),
                polygon(&[[6.0, 4.0], [26.0, 4.0], [26.0, 20.0]]),
                2.0,
                Join::Add,
            );
            p.base()
        },
        edges_where(|e| {
            all_points(e, |p| (19.0 - 1e-6..=21.0 + 1e-6).contains(&p[0]))
                && !all_points(e, |p| near(p[1], 30.0) || near(p[2], 0.0))
        }),
        vec![yes(0.5), yes(0.8), either(1.0)],
    ));
    v.push(scenario(
        "shell/rim and inside",
        "prismatic",
        "a box shelled to 2, open at the top: the rim's inner and outer edges together",
        || {
            let mut p = block_part(30.0, 20.0, 15.0);
            let first = p.base()?;
            let face = target_at(&first.bodies, first.body.0, Kind::Face, [15.0, 10.0, 15.0]);
            p.solid(
                "Shell",
                Feature::Shell(Shell {
                    base: p.last.expect("the block"),
                    faces: vec![face],
                    thickness: 2.0,
                    outward: false,
                    solid: vec![],
                    follow: vec![],
                }),
            );
            p.base()
        },
        edges_where(|e| all_points(e, |p| near(p[2], 15.0))),
        vec![yes(0.5), yes(0.9), either(1.0)],
    ));

    // ----------------------------------------------------------- freeform
    let loft3 = || {
        let mut p = Part::new();
        p.loft(
            vec![
                (XY, vec![circle([0.0, 0.0], 10.0)]),
                (at(15.0), vec![circle([3.0, 0.0], 7.0)]),
                (at(30.0), vec![circle([0.0, 2.0], 9.0)]),
            ],
            Join::New,
        );
        p
    };
    v.push(scenario(
        "loft/its rims",
        "freeform",
        "a loft through three offset circles: its two rims, a B-spline side against planes",
        move || loft3().base(),
        edges_where(|e| all_points(e, |p| near(p[2], 0.0)) || all_points(e, |p| near(p[2], 30.0))),
        vec![yes(1.0), yes(3.0)],
    ));
    let loft_cut = move || {
        let mut p = loft3();
        p.extrude_to(
            xz(0.0),
            polygon(&[[-30.0, 11.0], [30.0, 29.0], [30.0, 40.0], [-30.0, 40.0]]),
            End::MidPlane { length: 60.0 },
            Join::Cut,
        );
        p.base()
    };
    v.push(scenario(
        "loft/cut by a slanted plane",
        "freeform",
        "the same loft cut by a slanted plane: the curve where the plane meets the B-spline side",
        loft_cut,
        edges_where(|e| e.middle[2] > 5.0 && e.curve != 1),
        vec![yes(0.5), yes(1.5), yes(3.0)],
    ));
    v.push(scenario(
        "loft/cut, and its foot",
        "freeform",
        "the cut's edge and the loft's bottom rim together",
        loft_cut,
        both(
            edges_where(|e| e.middle[2] > 5.0 && e.curve != 1),
            edges_where(|e| all_points(e, |p| near(p[2], 0.0))),
        ),
        vec![yes(1.0)],
    ));
    let bar = || {
        let mut p = Part::new();
        p.sweep(
            (yz(0.0), rect(-3.0, -2.0, 6.0, 4.0)),
            (
                XY,
                vec![
                    line([0.0, 0.0], [20.0, 0.0]),
                    arc([20.0, 10.0], 10.0, -FRAC_PI_2, 0.0),
                    line([30.0, 10.0], [30.0, 30.0]),
                ],
            ),
            Join::New,
        );
        p.base()
    };
    v.push(scenario(
        "sweep/one long edge round the bend",
        "freeform",
        "a bar 6 by 4 swept along a line, an arc and a line: one long edge, picked on its first straight",
        bar,
        through(vec![[10.0, -3.0, -2.0]]),
        vec![yes(0.5), yes(1.5), yes(1.95)],
    ));
    v.push(scenario(
        "sweep/all four long edges",
        "freeform",
        "the four long edges at once; at 2 the bar's 4 high faces vanish",
        bar,
        through(vec![
            [10.0, -3.0, -2.0],
            [10.0, 3.0, -2.0],
            [10.0, 3.0, 2.0],
            [10.0, -3.0, 2.0],
        ]),
        vec![yes(0.5), yes(1.0), yes(1.9), either(2.0)],
    ));
    v.push(scenario(
        "sweep/everything",
        "freeform",
        "every edge of the swept bar: its long edges and both ends' rectangles",
        bar,
        all_edges(),
        vec![yes(0.5), yes(1.0)],
    ));
    v.push(scenario(
        "sweep/a tube along a spline, its ends",
        "freeform",
        "a tube of radius 3 swept along a spline: its two end rims",
        || {
            let mut p = Part::new();
            let start = unit([15.0, 10.0, 0.0]);
            p.sweep(
                (
                    plane_through([0.0; 3], start),
                    vec![circle([0.0, 0.0], 3.0)],
                ),
                (
                    XY,
                    vec![spline(vec![
                        [0.0, 0.0],
                        [15.0, 10.0],
                        [30.0, -5.0],
                        [45.0, 5.0],
                    ])],
                ),
                Join::New,
            );
            p.base()
        },
        edges_where(|e| e.curve != 0 && norm(sub(e.start, e.end)) < 1e-6),
        vec![yes(0.5), yes(1.5)],
    ));
    v.push(scenario(
        "lofts/two fused",
        "freeform",
        "a horizontal loft through a vertical one: the two loops where B-spline meets B-spline",
        || {
            let mut p = Part::new();
            p.loft(
                vec![
                    (XY, vec![circle([0.0, 0.0], 8.0)]),
                    (at(20.0), vec![circle([0.0, 0.0], 6.0)]),
                    (at(40.0), vec![circle([0.0, 0.0], 8.0)]),
                ],
                Join::New,
            );
            p.loft(
                vec![
                    (yz(-25.0), vec![circle([0.0, 20.0], 5.0)]),
                    (yz(0.0), vec![circle([0.0, 22.0], 4.0)]),
                    (yz(25.0), vec![circle([0.0, 20.0], 5.0)]),
                ],
                Join::Add,
            );
            p.base()
        },
        edges_where(|e| {
            !all_points(e, |p| near(p[0].abs(), 25.0))
                && !all_points(e, |p| near(p[2], 0.0) || near(p[2], 40.0))
        }),
        vec![yes(0.5), yes(1.0), yes(2.0)],
    ));
    let wavy = || {
        let section = |x: f64, a: f64, b: f64| {
            (
                yz(x),
                vec![
                    line([-10.0, 0.0], [10.0, 0.0]),
                    line([10.0, 0.0], [10.0, 8.0]),
                    spline(vec![[10.0, 8.0], [5.0, a], [-5.0, b], [-10.0, 8.0]]),
                    line([-10.0, 8.0], [-10.0, 0.0]),
                ],
            )
        };
        let mut p = Part::new();
        p.loft(
            vec![
                section(0.0, 12.0, 6.0),
                section(20.0, 9.0, 12.0),
                section(40.0, 6.0, 13.0),
            ],
            Join::New,
        );
        p.base()
    };
    v.push(scenario(
        "freeform crease/top and sides",
        "freeform",
        "a loft whose top is a wavy B-spline: the two creases where it meets the sides",
        wavy,
        edges_where(|e| e.middle[2] > 5.0 && (e.end[0] - e.start[0]).abs() > 30.0),
        vec![yes(0.5), yes(1.5), yes(3.0)],
    ));
    v.push(scenario(
        "freeform crease/the top's whole rim",
        "freeform",
        "every edge of the wavy top: the creases and the top's ends on the end faces",
        wavy,
        face_edges(|s, f| {
            let info = &s.topology.faces[f as usize - 1];
            info.surface >= 5 && info.centre[2] > 7.0
        }),
        vec![yes(0.5), yes(1.5)],
    ));

    // --------------------------------------- harder: what fails in practice
    v.push(scenario(
        "hole near the edge/the edge beside it",
        "harder",
        "a plate's top front edge with a hole 1 from it: past 1 the round runs into the hole (trimmed there)",
        || {
            let mut p = block_part(40.0, 20.0, 10.0);
            p.extrude(at(-1.0), vec![circle([20.0, 4.0], 3.0)], 12.0, Join::Cut);
            p.base()
        },
        through(vec![[5.0, 0.0, 10.0]]),
        vec![yes(0.5), yes(0.9), guessed(yes(1.5)), guessed(yes(3.0))],
    ));
    v.push(scenario(
        "bosses close/their feet",
        "harder",
        "two cylinder bosses 2 apart: at 1 their feet's rounds meet between them",
        || {
            let mut p = block_part(50.0, 30.0, 4.0);
            p.extrude(
                at(4.0),
                vec![circle([19.0, 15.0], 5.0), circle([31.0, 15.0], 5.0)],
                8.0,
                Join::Add,
            );
            p.base()
        },
        edges_where(|e| {
            all_points(e, |p| {
                near(p[2], 4.0)
                    && (near(off_axis(p, [19.0, 15.0, 0.0], Z), 5.0)
                        || near(off_axis(p, [31.0, 15.0, 0.0], Z), 5.0))
            })
        }),
        vec![yes(0.5), yes(0.9), either(1.0), guessed(either(1.5))],
    ));
    let chamfered = || {
        let mut p = block_part(30.0, 20.0, 10.0);
        p.chamfer(&through(vec![[30.0, 0.0, 5.0]]), 0.5)?;
        p.base()
    };
    v.push(scenario(
        "small chamfer/the top round it",
        "harder",
        "a block's vertical edge chamfered 0.5, then its whole top: the chamfer's top edge is shorter than the radius",
        chamfered,
        edges_where(|e| all_points(e, |p| near(p[2], 10.0))),
        vec![yes(0.3), yes(1.0), yes(2.0)],
    ));
    let polygon_part = |n: usize| {
        move || {
            let pts: Vec<[f64; 2]> = (0..n)
                .map(|k| {
                    let a = TAU * k as f64 / n as f64;
                    [20.0 * a.cos(), 20.0 * a.sin()]
                })
                .collect();
            let mut p = Part::new();
            p.extrude(XY, polygon(&pts), 10.0, Join::New);
            p.base()
        }
    };
    v.push(scenario(
        "polygon/120 sides, its top",
        "harder",
        "the top of a 120-sided prism: corners of 3°, almost tangent, not quite",
        polygon_part(120),
        edges_where(|e| all_points(e, |p| near(p[2], 10.0))),
        vec![yes(1.0), yes(3.0)],
    ));
    v.push(scenario(
        "polygon/360 sides, its top",
        "harder",
        "the top of a 360-sided prism: corners of 1°",
        polygon_part(360),
        edges_where(|e| all_points(e, |p| near(p[2], 10.0))),
        vec![yes(1.0)],
    ));
    v.push(scenario(
        "polygon/720 sides, its top",
        "harder",
        "the top of a 720-sided prism: corners of 0.5°, under the angle OCCT takes faces for tangent at",
        polygon_part(720),
        edges_where(|e| all_points(e, |p| near(p[2], 10.0))),
        vec![yes(1.0)],
    ));
    // A block 100 long, 40 deep and 10 tall whose top folds by `degrees`
    // halfway along, flat to x = 50 and rising from there.
    let folded = |degrees: f64| {
        move || {
            let rise = 10.0 + 50.0 * degrees.to_radians().tan();
            let mut p = Part::new();
            p.extrude(
                xz(0.0),
                polygon(&[
                    [0.0, 0.0],
                    [100.0, 0.0],
                    [100.0, rise],
                    [50.0, 10.0],
                    [0.0, 10.0],
                ]),
                40.0,
                Join::New,
            );
            p.base()
        }
    };
    // the front's top edge on the flat half, up to the fold
    let up_to_the_fold = || {
        edges_where(|e| {
            all_points(e, |p| {
                near(p[1], 0.0) && near(p[2], 10.0) && p[0] < 50.0 + 1e-6
            })
        })
    };
    v.push(scenario(
        "folded top/1°, an edge up to the fold",
        "harder",
        "a block whose top folds by 1° halfway along, the front's top edge up to the fold: faces that \
         close to tangent are tangent at OCCT's own angle and not at the app's, where from 2 up the round \
         cannot end against the fold, a corner almost flat; at OCCT's own it runs on across the fold",
        folded(1.0),
        up_to_the_fold(),
        vec![yes(0.5), guessed(yes(2.0)), guessed(yes(5.0))],
    ));
    v.push(scenario(
        "folded top/2.5°, an edge up to the fold",
        "harder",
        "the same with a fold of 2.5°: at 2 the round ends against the fold at the app's angle; at 5 it \
         cannot, and runs on across the fold at OCCT's own",
        folded(2.5),
        up_to_the_fold(),
        vec![yes(2.0), guessed(yes(5.0))],
    ));
    v.push(scenario(
        "folded top/tangent at the front, an edge up to the fold",
        "harder",
        "a block lofted from a flat top at its front to a top folded by 2° at its back: the fold's two \
         faces are tangent where the front's top edge meets it and turn apart along it, as faces meant to \
         meet tangent do; at the app's angle the round cannot end against the fold, at OCCT's own it runs \
         on across it",
        || {
            let profile = |degrees: f64| {
                let rise = 10.0 + 50.0 * f64::to_radians(degrees).tan();
                polygon(&[[0.0, 0.0], [100.0, 0.0], [100.0, rise], [50.0, 10.0], [0.0, 10.0]])
            };
            let mut p = Part::new();
            p.loft(vec![(xz(0.0), profile(0.0)), (xz(-40.0), profile(2.0))], Join::New);
            p.base()
        },
        up_to_the_fold(),
        vec![yes(1.0), yes(2.0), guessed(yes(4.0))],
    ));
    v.push(scenario(
        "hole through a fillet/its rim",
        "harder",
        "a block's front top edge rounded at 4, a hole drilled down through the round: its rim crosses from the round onto the top; the hole is 1 from the front face, and past 0.5 no ball fits between them",
        || {
            let mut p = block_part(40.0, 20.0, 10.0);
            p.round(&through(vec![[20.0, 0.0, 10.0]]), 4.0)?;
            p.extrude(at(-1.0), vec![circle([20.0, 3.0], 2.0)], 12.0, Join::Cut);
            p.base()
        },
        edges_where(|e| {
            all_points(e, |p| near(off_axis(p, [20.0, 3.0, 0.0], Z), 2.0)) && e.middle[2] > 5.0
        }),
        // At the front of the hole a ball of radius r touching its wall has its
        // centre 1 - r from the front face, and to touch the round (radius 4
        // about y = 4, z = 6) from inside it must lie 4 - r from that axis:
        // (3 + r)^2 <= (4 - r)^2, so r <= 0.5. Past it the wall between the
        // hole and the face is too thin for a rolling ball all round the rim;
        // what is right there is not known, so either is fair
        // (ours: these were marked yes).
        vec![yes(0.3), guessed(either(0.6)), guessed(either(1.0))],
    ));
    let sphere_on = |centre: [f64; 3]| {
        move || {
            let mut p = block_part(30.0, 30.0, 20.0);
            p.revolve(
                xz(0.0),
                vec![
                    arc([centre[0], centre[2]], 10.0, -FRAC_PI_2, FRAC_PI_2),
                    line([centre[0], centre[2] + 10.0], [centre[0], centre[2] - 10.0]),
                ],
                (centre, Z),
                360.0,
                Join::Add,
            );
            p.base()
        }
    };
    let on_sphere = |centre: [f64; 3]| {
        edges_where(move |e| all_points(e, |p| (norm(sub(p, centre)) - 10.0).abs() < 1e-6))
    };
    v.push(scenario(
        "sphere/through a face",
        "harder",
        "a sphere half out of a block's face: the circle where they meet (concave)",
        sphere_on([15.0, 0.0, 10.0]),
        on_sphere([15.0, 0.0, 10.0]),
        vec![yes(1.0), yes(3.0)],
    ));
    v.push(scenario(
        "sphere/over an edge",
        "harder",
        "a sphere centred on a block's top front edge: where they meet runs over the edge",
        sphere_on([15.0, 0.0, 20.0]),
        on_sphere([15.0, 0.0, 20.0]),
        vec![yes(0.5), yes(1.0), yes(2.0)],
    ));
    // the same spheres turned so their poles lie away from where they meet
    // the block: the revolve's axis along (1, -1, 1), its profile in the plane
    // of that axis and (1, 1, 0)
    let sphere_turned = |centre: [f64; 3]| {
        move || {
            let k = 1.0 / 3f64.sqrt();
            let axis = [k, -k, k];
            let across = [FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0.0];
            let mut p = block_part(30.0, 30.0, 20.0);
            p.revolve(
                plane(centre, across, axis),
                vec![
                    arc([0.0, 0.0], 10.0, -FRAC_PI_2, FRAC_PI_2),
                    line([0.0, 10.0], [0.0, -10.0]),
                ],
                (centre, axis),
                360.0,
                Join::Add,
            );
            p.base()
        }
    };
    v.push(scenario(
        "sphere turned/through a face",
        "harder",
        "the sphere half out of a block's face, its poles away from the circle where they meet",
        sphere_turned([15.0, 0.0, 10.0]),
        on_sphere([15.0, 0.0, 10.0]),
        vec![yes(1.0), yes(3.0)],
    ));
    v.push(scenario(
        "sphere turned/over an edge",
        "harder",
        "the sphere on a block's top front edge, its poles away from where they meet",
        sphere_turned([15.0, 0.0, 20.0]),
        on_sphere([15.0, 0.0, 20.0]),
        vec![yes(0.5), yes(1.0), yes(2.0)],
    ));
    v.push(scenario(
        "oblique branch/its saddle",
        "harder",
        "a branch of radius 5 at 45° out of a cylinder of 10",
        || {
            let mut p = Part::new();
            p.extrude(XY, vec![circle([0.0, 0.0], 10.0)], 40.0, Join::New);
            p.extrude(
                plane_through([0.0, 0.0, 15.0], unit([1.0, 0.0, 1.0])),
                vec![circle([0.0, 0.0], 5.0)],
                22.0,
                Join::Add,
            );
            p.base()
        },
        edges_where(|e| {
            all_points(e, |p| near(off_axis(p, [0.0; 3], Z), 10.0))
                && e.middle[2] > 1.0
                && e.middle[2] < 39.0
                && e.curve != 1
        }),
        vec![yes(1.0), yes(2.0), yes(3.0)],
    ));
    let twisted = || {
        let mut p = Part::new();
        let r = 10.0 * std::f64::consts::SQRT_2;
        p.loft(
            vec![
                (XY, rect(-10.0, -10.0, 20.0, 20.0)),
                (
                    at(30.0),
                    polygon(&[[r, 0.0], [0.0, r], [-r, 0.0], [0.0, -r]]),
                ),
            ],
            Join::New,
        );
        p.base()
    };
    v.push(scenario(
        "twisted loft/its side edges",
        "harder",
        "a loft from a square to the square turned 45°: four edges winding up its side",
        twisted,
        edges_where(|e| e.middle[2] > 1.0 && e.middle[2] < 29.0),
        vec![yes(1.0), yes(2.0)],
    ));
    v.push(scenario(
        "twisted loft/every edge",
        "harder",
        "every edge of it",
        twisted,
        all_edges(),
        vec![yes(1.0)],
    ));
    v.push(scenario(
        "C boss/its foot",
        "harder",
        "a C-shaped boss whose gap is 1 wide: past 0.5 the foot's rounds meet across the gap",
        || {
            let (ro, ri, gap) = (10.0, 6.0, 1.0);
            let half: f64 = gap / 2.0;
            let (to, ti) = ((half / ro).asin(), (half / ri).asin());
            let pt = |r: f64, t: f64| [20.0 + r * t.cos(), 20.0 + r * t.sin()];
            let mut p = block_part(40.0, 40.0, 4.0);
            p.extrude(
                at(4.0),
                vec![
                    arc([20.0, 20.0], ro, to, TAU - to),
                    line(pt(ro, TAU - to), pt(ri, TAU - ti)),
                    arc([20.0, 20.0], ri, ti, TAU - ti),
                    line(pt(ri, ti), pt(ro, to)),
                ],
                8.0,
                Join::Add,
            );
            p.base()
        },
        edges_where(|e| {
            all_points(e, |p| {
                near(p[2], 4.0) && (4.0..=11.0).contains(&off_axis(p, [20.0, 20.0, 0.0], Z))
            })
        }),
        vec![yes(0.3), yes(0.45), guessed(either(0.6))],
    ));
    v.push(scenario(
        "L boss/every edge",
        "harder",
        "an L-shaped boss on a plate, every edge of it: its foot, its corners and its top, convex and concave meeting",
        || {
            let mut p = block_part(40.0, 40.0, 4.0);
            p.extrude(
                at(4.0),
                polygon(&[
                    [10.0, 10.0],
                    [30.0, 10.0],
                    [30.0, 16.0],
                    [16.0, 16.0],
                    [16.0, 30.0],
                    [10.0, 30.0],
                ]),
                8.0,
                Join::Add,
            );
            p.base()
        },
        edges_where(|e| {
            all_points(e, |p| p[2] > 4.0 - 1e-6 && (10.0 - 1e-6..=30.0 + 1e-6).contains(&p[0]) && (10.0 - 1e-6..=30.0 + 1e-6).contains(&p[1]))
        }),
        vec![yes(1.0), yes(2.0), yes(2.9), either(3.0)],
    ));
    v.push(scenario(
        "ledge/both its edges",
        "harder",
        "the ledge 1 wide rounded on both its edges, convex and concave: at 0.5 they meet in its middle",
        ledge,
        through(vec![[20.0, -10.0, 6.0], [19.0, -10.0, 6.0]]),
        vec![yes(0.3), yes(0.45), either(0.5)],
    ));
    let d_shaft = || {
        let mut p = Part::new();
        p.extrude(XY, vec![circle([0.0, 0.0], 10.0)], 30.0, Join::New);
        p.extrude(at(-1.0), rect(8.0, -15.0, 10.0, 30.0), 32.0, Join::Cut);
        p.base()
    };
    v.push(scenario(
        "D shaft/its flat's edges",
        "harder",
        "a shaft with a flat: the two long edges where the flat meets the round",
        d_shaft,
        edges_where(|e| {
            e.curve == 0
                && all_points(e, |p| near(p[0], 8.0))
                && (e.end[2] - e.start[2]).abs() > 20.0
        }),
        vec![yes(1.0), yes(3.0)],
    ));
    v.push(scenario(
        "D shaft/every edge",
        "harder",
        "every edge of it: the ends' rims meet the flat's at corners",
        d_shaft,
        all_edges(),
        vec![yes(0.5), yes(1.5)],
    ));

    // ------------------------------------------------------------- sheets
    v.push(scenario(
        "sheet/L crease",
        "sheet",
        "an open L-shaped sheet: its crease, ending at the sheet's open edges",
        || {
            let mut p = Part::new();
            p.surface_extrude(XY, polyline(&[[0.0, 0.0], [20.0, 0.0], [20.0, 15.0]]), 10.0);
            p.base()
        },
        through(vec![[20.0, 0.0, 5.0]]),
        vec![
            yes(1.0),
            yes(3.0),
            yes(9.9),
            each("0.5 to 2", vec![[0.5, 2.0]], Expect::Yes),
        ],
    ));
    v.push(scenario(
        "sheet/plane into B-spline",
        "sheet",
        "a sheet of a line and a spline meeting at an angle: the crease between a plane and a B-spline",
        || {
            let mut p = Part::new();
            p.surface_extrude(
                XY,
                vec![
                    line([0.0, 0.0], [20.0, 0.0]),
                    spline(vec![[20.0, 0.0], [28.0, 4.0], [30.0, 15.0], [40.0, 20.0]]),
                ],
                10.0,
            );
            p.base()
        },
        through(vec![[20.0, 0.0, 5.0]]),
        vec![yes(1.0), yes(3.0)],
    ));
    v.push(scenario(
        "sheet/two knitted",
        "sheet",
        "a flat sheet and a curved one, made apart and knitted: the crease between them",
        || {
            let mut p = Part::new();
            let a = p.surface_extrude(XY, vec![line([0.0, 0.0], [20.0, 0.0])], 10.0);
            let b = p.surface_extrude(XY, vec![arc([30.0, 0.0], 10.0, FRAC_PI_2, PI)], 10.0);
            let bases = p.bases(Join::Add);
            p.solid(
                "Knit",
                Feature::Knit(Knit {
                    bodies: vec![a, b],
                    solid: false,
                    bases,
                }),
            );
            p.base()
        },
        through(vec![[20.0, 0.0, 5.0]]),
        vec![yes(1.0), yes(4.0)],
    ));

    // -------------------------------------------- many at once (speed)
    v.push(scenario(
        "many/a hundred hole rims",
        "many",
        "a plate with ten by ten holes: every hole's top rim",
        || {
            let mut p = Part::new();
            p.extrude(XY, holed_plate(10), 5.0, Join::New);
            p.base()
        },
        edges_where(|e| e.curve == 1 && all_points(e, |p| near(p[2], 5.0))),
        vec![yes(0.5)],
    ));
    v.push(scenario(
        "many/one rim of a hundred",
        "many",
        "the same plate, one hole's top rim: what one round costs on a body of many faces, and what a refusal costs (at 5.5 the round is taller than the plate is thick)",
        || {
            let mut p = Part::new();
            p.extrude(XY, holed_plate(10), 5.0, Join::New);
            p.base()
        },
        edges_where(|e| {
            e.curve == 1
                && all_points(e, |p| {
                    near(p[2], 5.0) && near(off_axis(p, [45.0, 45.0, 0.0], Z), 2.0)
                })
        }),
        vec![yes(0.5), guessed(either(5.5))],
    ));
    let gear = || {
        let mut p = Part::new();
        p.extrude(XY, toothed(40, 40.0, 45.0), 8.0, Join::New);
        p.base()
    };
    v.push(scenario(
        "many/a toothed outline's top",
        "many",
        "a forty-tooth outline extruded: every edge of its top, 160 corners of two",
        gear,
        edges_where(|e| all_points(e, |p| near(p[2], 8.0))),
        vec![yes(0.3)],
    ));
    v.push(scenario(
        "many/a toothed outline's top and sides",
        "many",
        "the same, its vertical edges too: 160 corners of three",
        gear,
        edges_where(|e| !all_points(e, |p| near(p[2], 0.0))),
        vec![yes(0.3)],
    ));
    v
}

fn case_name(s: &Scenario, r: &Rung) -> String {
    format!("{}/{}", s.name, r.label)
}

// ------------------------------------------------------------- checks

fn distinct(v: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = vec![];
    for &x in v {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

/// Edge `e`'s two faces at its middle: each one's normal there and the way it
/// goes from the edge, square to it. None where the edge has not two faces or
/// they cannot be read.
fn sides(s: &NamedShape, e: u32) -> Option<([[f64; 3]; 2], [[f64; 3]; 2])> {
    let faces = distinct(s.topology.faces_of_edge(e));
    if faces.len() != 2 {
        return None;
    }
    let pts = s.shape.edge_points(e, 41).ok()?;
    if pts.len() != 41 {
        return None;
    }
    let m = pts[20];
    let along = sub(pts[21], pts[19]);
    if norm(along) < 1e-12 {
        return None;
    }
    let t = unit(along);
    let step = (norm(sub(pts[40], pts[0])) * 0.01).clamp(1e-4, 0.05);
    let mut n = [[0.0; 3]; 2];
    let mut into = [[0.0; 3]; 2];
    for (k, &f) in faces.iter().enumerate() {
        let face = s.shape.sub_shape(Kind::Face, f).ok()?;
        let (_, nk) = cad_occt::solids::face_near(&face, m).ok()?;
        let c = unit(cross(nk, t));
        let off = |p: [f64; 3]| face.distances_of(&[p]).map(|d| d[0]).unwrap_or(f64::MAX);
        into[k] = if off(add(m, times(c, step))) < off(add(m, times(c, -step))) {
            c
        } else {
            times(c, -1.0)
        };
        n[k] = nk;
    }
    Some((n, into))
}

/// +1 a convex edge (rounding takes material off), -1 a concave one, 0
/// smooth or not known: read from its faces' normals at its middle and the
/// way each face goes from it.
fn convexity(s: &NamedShape, e: u32) -> i32 {
    let Some((n, into)) = sides(s, e) else {
        return 0;
    };
    let (a, b) = (dot3(into[0], n[1]), dot3(into[1], n[0]));
    if a < -1e-3 && b < -1e-3 {
        1
    } else if a > 1e-3 && b > 1e-3 {
        -1
    } else {
        0
    }
}

/// How far a round on edge `e` reaches along its faces, in radii, at its
/// middle (cad-occt's `reachAlong`): faces meeting at an
/// angle α, the one between the ways they go from the edge (the solid's at a
/// convex edge, the gap's at a concave one), are touched by the ball
/// cot(α/2) radii from the edge, past three under some 37°.
fn setback(s: &NamedShape, e: u32) -> f64 {
    let Some((_, into)) = sides(s, e) else {
        return 1.0;
    };
    let alpha = dot3(into[0], into[1]).clamp(-1.0, 1.0).acos();
    (1.0 / (0.5 * alpha).tan()).min(100.0)
}

/// Whether edge `e` of `base` is still sharp somewhere on `skin` (the result's
/// faces): a place along it, off its ends, where the base's two faces turn by
/// more than 5 degrees and which the result's faces still pass through (to a
/// millionth). Rounded at `r`, such a place lies r (1 / cos(turn / 2) - 1) off
/// its round, taken away with a convex edge and buried under a concave one;
/// nearer another round's face where rounds crowd a corner, but on none. The
/// turn is taken as the lesser of the angle between the two normals and its
/// supplement, so a sheet's faces need not agree which way is out.
fn still_sharp(base: &NamedShape, e: u32, skin: &Shape, r: f64) -> bool {
    let faces = distinct(base.topology.faces_of_edge(e));
    if faces.len() != 2 {
        return false;
    }
    let Ok(pts) = base.shape.edge_points(e, 9) else {
        return false;
    };
    if pts.len() != 9 {
        return false;
    }
    let inner = &pts[1..8];
    let mut normals: Vec<Vec<[f64; 3]>> = vec![];
    for &f in &faces {
        let Ok(face) = base.shape.sub_shape(Kind::Face, f) else {
            return false;
        };
        let mut at: Vec<[f64; 3]> = vec![];
        for p in inner {
            match cad_occt::solids::face_near(&face, *p) {
                Ok((_, n)) if norm(n) > 1e-9 => at.push(times(n, 1.0 / norm(n))),
                _ => return false,
            }
        }
        normals.push(at);
    }
    let Ok(off) = skin.distances_of(inner) else {
        return false;
    };
    let turn = |i: usize| {
        let between = dot3(normals[0][i], normals[1][i]).clamp(-1.0, 1.0).acos();
        between.min(std::f64::consts::PI - between)
    };
    if std::env::var("FILLET_SHARP").is_ok() {
        for i in 0..inner.len() {
            eprintln!(
                "edge {e} at {:?}: turn {:.2} deg, {:.3e} off the result, {:.3e} off a round",
                inner[i],
                turn(i).to_degrees(),
                off[i],
                r * (1.0 / (0.5 * turn(i)).cos() - 1.0)
            );
        }
    }
    (0..inner.len()).any(|i| turn(i) > 5.0_f64.to_radians() && off[i] < 1e-6)
}

/// The faces of `s`, as one shape (a distance to it is a distance to its
/// boundary, never 0 inside a solid).
fn faces_of(s: &Shape) -> Option<Shape> {
    let n = s.count(Kind::Face);
    let faces: Vec<Shape> = (1..=n)
        .filter_map(|f| s.sub_shape(Kind::Face, f).ok())
        .collect();
    Shape::compound(faces.iter()).ok()
}

/// The farthest a point of `from` lies from `onto`, of those farther than
/// `reach` from `rounded`, and how many there were.
fn stray(from: &Shape, onto: &Shape, rounded: &Shape, reach: f64, per_face: u32) -> (f64, usize) {
    let Ok(pts) = from.sample(4, per_face) else {
        return (f64::NAN, 0);
    };
    let Ok(d) = rounded.distances_of(&pts) else {
        return (f64::NAN, 0);
    };
    let far: Vec<[f64; 3]> = pts
        .iter()
        .zip(&d)
        .filter(|(_, d)| **d > reach)
        .map(|(p, _)| *p)
        .collect();
    if far.is_empty() {
        return (0.0, 0);
    }
    let Some(onto) = faces_of(onto) else {
        return (f64::NAN, far.len());
    };
    match onto.distances_of(&far) {
        Ok(d) => (d.iter().copied().fold(0.0, f64::max), far.len()),
        Err(_) => (f64::NAN, far.len()),
    }
}

/// The base's faces beside the edges fillet face `f` came from: the faces it
/// rolls on, which it must meet tangentially (an end it runs into need not).
fn supports_of(after: &NamedShape, base: &NamedShape, f: u32) -> BTreeSet<ElementId> {
    let mut out = BTreeSet::new();
    if let Some(d) = after.derivation.get(&after.faces[f as usize - 1].id) {
        for src in &d.sources {
            if let Some(e) = base.index_of(Kind::Edge, *src) {
                for &bf in base.topology.faces_of_edge(e) {
                    out.insert(base.faces[bf as usize - 1].id);
                }
            }
        }
    }
    out
}

/// Whether result face `g` is one of `supports`, or a piece of one.
fn is_support(after: &NamedShape, g: u32, supports: &BTreeSet<ElementId>) -> bool {
    let id = after.faces[g as usize - 1].id;
    supports.contains(&id)
        || after
            .derivation
            .get(&id)
            .is_some_and(|d| d.sources.iter().any(|s| supports.contains(s)))
}

/// The largest angle (degrees) between a face the fillet made and a face it
/// meets, sampled along their edges: against the faces it rolls on (its
/// supports), and between two of its own (corners, joins). Where it runs into
/// a face at its end is not looked at.
fn tangency(s: &NamedShape, base: &NamedShape, made: &BTreeSet<u32>) -> (f64, f64) {
    let t = &s.topology;
    let mut supports: f64 = 0.0;
    let mut own: f64 = 0.0;
    for &f in made {
        let Ok(face) = s.shape.sub_shape(Kind::Face, f) else {
            continue;
        };
        let rolls_on = supports_of(s, base, f);
        for &e in t.edges_of_face(f) {
            let others: Vec<u32> = distinct(t.faces_of_edge(e))
                .into_iter()
                .filter(|&g| g != f && (made.contains(&g) || is_support(s, g, &rolls_on)))
                .collect();
            if others.is_empty() {
                continue;
            }
            let Ok(pts) = s.shape.edge_points(e, 7) else {
                continue;
            };
            if pts.len() < 3
                || norm(sub(pts[0], pts[pts.len() - 1])) + norm(sub(pts[0], pts[1])) < 1e-9
            {
                continue;
            }
            for g in others {
                let Ok(other) = s.shape.sub_shape(Kind::Face, g) else {
                    continue;
                };
                for p in &pts[1..pts.len() - 1] {
                    let (Ok((_, a)), Ok((_, b))) = (
                        cad_occt::solids::face_near(&face, *p),
                        cad_occt::solids::face_near(&other, *p),
                    ) else {
                        continue;
                    };
                    let angle = dot3(a, b).clamp(-1.0, 1.0).acos().to_degrees();
                    if made.contains(&g) {
                        own = own.max(angle);
                    } else {
                        supports = supports.max(angle);
                    }
                }
            }
        }
    }
    (supports, own)
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// The least of `n` timings of `f`, and its last answer.
fn timed<T>(n: usize, mut f: impl FnMut() -> T) -> (T, f64) {
    let mut best = f64::INFINITY;
    let mut out = None;
    for _ in 0..n.max(1) {
        let t = Instant::now();
        let r = f();
        best = best.min(ms(t));
        out = Some(r);
        if best > 1500.0 {
            break;
        }
    }
    (out.expect("once"), best)
}

/// A mesh's measures: its triangles' area, the volume they close, the
/// edges not met once each way by another triangle (welded by place, as
/// STL is), and the triangles with two corners on one place as drawn (as
/// `cad-baselines` has it: a sliver a float32 step wide has an area, if next
/// to none, and closes as any other).
struct MeshMeasures {
    area: f64,
    volume: f64,
    open: usize,
    flat: usize,
}

fn mesh_measures(t: &cad_occt::Tessellation) -> MeshMeasures {
    let p = |i: usize| {
        [
            t.positions[3 * i] as f64,
            t.positions[3 * i + 1] as f64,
            t.positions[3 * i + 2] as f64,
        ]
    };
    let key = |i: usize| {
        [
            t.positions[3 * i].to_bits(),
            t.positions[3 * i + 1].to_bits(),
            t.positions[3 * i + 2].to_bits(),
        ]
    };
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let (mut area, mut volume, mut flat) = (0.0, 0.0, 0);
    let mut edges: std::collections::HashMap<([u32; 3], [u32; 3]), (u32, i32)> =
        std::collections::HashMap::new();
    for k in 0..t.positions.len() / 9 {
        let (a, b, c) = (p(3 * k), p(3 * k + 1), p(3 * k + 2));
        let n = cross(sub(b, a), sub(c, a));
        let twice = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        area += 0.5 * twice;
        let (ka, kb, kc) = (key(3 * k), key(3 * k + 1), key(3 * k + 2));
        if ka == kb || kb == kc || kc == ka {
            flat += 1;
        }
        let bc = cross(b, c);
        volume += (a[0] * bc[0] + a[1] * bc[1] + a[2] * bc[2]) / 6.0;
        for (x, y) in [
            (3 * k, 3 * k + 1),
            (3 * k + 1, 3 * k + 2),
            (3 * k + 2, 3 * k),
        ] {
            let (kx, ky) = (key(x), key(y));
            if kx == ky {
                continue;
            }
            let e = if kx < ky {
                edges.entry((kx, ky)).or_default()
            } else {
                edges.entry((ky, kx)).or_default()
            };
            e.0 += 1;
            e.1 += if kx < ky { 1 } else { -1 };
        }
    }
    let open = edges
        .values()
        .filter(|(n, way)| *n != 2 || *way != 0)
        .count();
    MeshMeasures {
        area,
        volume,
        open,
        flat,
    }
}

fn surface_word(code: u8) -> &'static str {
    match code {
        0 => "plane",
        1 => "cylinder",
        2 => "cone",
        3 => "sphere",
        4 => "torus",
        5 => "bezier",
        6 => "bspline",
        7 => "revolution",
        8 => "extrusion",
        9 => "offset",
        _ => "other",
    }
}

fn setup(why: String) -> Value {
    json!({"status": "setup", "why": [why]})
}

/// One case, run here: built, picked, rounded, checked and timed.
fn run_case(s: &Scenario, rung: &Rung) -> Value {
    let (base, t_build) = timed(1, || (s.build)());
    let base = match base {
        Ok(b) => b,
        Err(e) => return setup(format!("the part: {e}")),
    };
    let body = base.bodies.get(base.body).expect("the body").clone();
    let picked = match (s.pick)(&body.shape) {
        Ok(p) if !p.is_empty() => p,
        Ok(_) => return setup("nothing picked".into()),
        Err(e) => return setup(format!("the pick: {e}")),
    };
    let radii: Vec<[f64; 2]> = match &rung.radii {
        Radii::One(r) => vec![[*r, *r]; picked.len()],
        Radii::Each(v) if v.len() == picked.len() => v.clone(),
        Radii::Each(v) => {
            return setup(format!("{} radii for {} edges", v.len(), picked.len()));
        }
    };
    let rmax = radii.iter().flatten().copied().fold(0.0, f64::max);
    let rmin = radii
        .iter()
        .flatten()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let edges = match targets(&body, &picked) {
        Ok(t) => t,
        Err(e) => return setup(e),
    };
    let def = Fillet {
        base: base.body,
        bases: vec![],
        edges,
        radius: radii[0][0],
        radii: match &rung.radii {
            Radii::One(_) => vec![],
            Radii::Each(v) => v.clone(),
        },
    };
    let cx = Cx::of(&base.bodies);
    let (made, t_fillet) = timed(2, || fillet(FEATURE, &def, &cx, &Cancel::new()));
    if std::env::var("FILLET_TIME").is_ok() {
        // (said at once: the checks after it can take far longer than the fillet)
        eprintln!("fillet: {t_fillet:.1} ms");
    }
    let cancel = Cancel::new();
    let (_, t_base_mesh) = timed(3, || mesh(&body.shape, DEFLECTION, &cancel));
    let base_solids = body.shape.shape.solids();
    let base_mass = body.shape.shape.mass_properties().ok();
    let mut out = json!({
        "picked": picked.len(),
        "t_build_ms": t_build,
        "t_fillet_ms": t_fillet,
        "t_base_mesh_ms": t_base_mesh,
        "base_faces": body.shape.topology.faces.len(),
    });
    let start: Vec<f64> = radii.iter().map(|r| r[0]).collect();
    let end: Vec<f64> = radii.iter().map(|r| r[1]).collect();
    let (bodies, _) = match made {
        Ok(m) => m,
        Err(e) => {
            out["status"] = json!("fail");
            out["error"] = json!({"summary": e.summary, "message": e.message, "detail": e.detail});
            match fillet_report(&body.shape.shape, &picked, &start, &end) {
                Ok(r) => {
                    out["cause"] = json!({
                        "stage": r.stage_word(),
                        "message": r.message,
                        "contours": r.contour_edges().len(),
                        "faults": r.faults().iter().map(|(c, w)| json!([c, w])).collect::<Vec<_>>(),
                        "corners": r.corners(),
                        "partial": r.partial,
                    });
                }
                Err(e) => {
                    out["cause"] = json!({"stage": "report failed", "message": e.to_string()})
                }
            }
            return out;
        }
    };
    let after = bodies.get(base.body).expect("the body").clone();
    let a = &after.shape;
    if std::env::var("FILLET_IDS").is_ok() {
        // every face and edge of the result by its id and how it came to be:
        // to see whether two radii of one case name the same things alike
        let how = |id: &ElementId| {
            a.derivation.get(id).map_or_else(
                || "kept".to_string(),
                |d| format!("{:?} of {:?}", d.role, d.sources),
            )
        };
        // (by place: told from a twin's only by where it lies, which moves
        // with the geometry, so a radius can rename it)
        let by_place = |ambiguous: bool| if ambiguous { " by place" } else { "" };
        for (i, f) in a.faces.iter().enumerate() {
            let c = a.topology.faces[i].centre;
            eprintln!(
                "id face {}: {:?} made by {} {} about ({:.2}, {:.2}, {:.2}) {}{}",
                i + 1,
                f.id,
                f.made_by,
                surface_word(a.topology.faces[i].surface),
                c[0],
                c[1],
                c[2],
                how(&f.id),
                by_place(f.ambiguous)
            );
        }
        for (i, e) in a.edges.iter().enumerate() {
            eprintln!(
                "id edge {}: {:?} made by {} between faces {:?} {}{}",
                i + 1,
                e.id,
                e.made_by,
                a.topology.faces_of_edge(i as u32 + 1),
                how(&e.id),
                by_place(e.ambiguous)
            );
            if e.ambiguous {
                // (where it lies, to see what its twin is to it)
                let m = a.topology.edges[i].middle;
                eprintln!("   its middle at ({:.4}, {:.4}, {:.4})", m[0], m[1], m[2]);
            }
        }
    }
    let mut why: Vec<String> = vec![];
    // where it is built, but only near: the engine's fillet takes a result no
    // way builds sound whose faces part by up to a tenth of the smallest
    // radius
    let mut approx: Vec<String> = vec![];
    // valid, and as many solids or shells
    let valid = a.shape.is_valid().unwrap_or(false);
    if !valid {
        why.push("not valid".into());
    }
    let solids = a.shape.solids();
    if solids != base_solids {
        why.push(format!("{solids} solids where there were {base_solids}"));
    }
    if base_solids == 0 && a.topology.shells != body.shape.topology.shells {
        why.push(format!(
            "{} shells where there were {}",
            a.topology.shells, body.shape.topology.shells
        ));
    }
    // the faces it made, and the edges it rounded (picked, and those it went on along)
    let made: BTreeSet<u32> = (1..=a.faces.len() as u32)
        .filter(|&f| a.faces[f as usize - 1].made_by == FEATURE)
        .collect();
    if made.is_empty() {
        why.push("no faces of its own".into());
    }
    let mut rounded: BTreeSet<u32> = picked.iter().copied().collect();
    // what OCCT alone made of it (its own settings, nothing mended): which
    // successes stand on the engine's repairs, and the contours it rounded
    if let Ok(r) = fillet_report(&body.shape.shape, &picked, &start, &end) {
        out["occt"] = json!(r.stage_word());
        for c in r.contour_edges() {
            rounded.extend(c.into_iter().filter(|&e| e > 0));
        }
    }
    for &f in &made {
        if let Some(from) = a.derivation.get(&a.faces[f as usize - 1].id) {
            for src in &from.sources {
                if let Some(i) = body.shape.index_of(Kind::Edge, *src) {
                    rounded.insert(i);
                }
            }
        }
    }
    // every edge picked is gone: one still sharp somewhere is a round left
    // out, in a result that is valid, tangent where it is rounded and
    // unchanged elsewhere, and so passed every other check here (the app's
    // own blend, tried before OCCT's, on a freeform top's rim: its sheets
    // closed off a sliver at two corners and not the rounds)
    if let Some(skin) = faces_of(&a.shape) {
        let left: Vec<u32> = picked
            .iter()
            .copied()
            .filter(|&e| still_sharp(&body.shape, e, &skin, rmin))
            .collect();
        out["left_sharp"] = json!(left.len());
        if !left.is_empty() {
            why.push(format!(
                "{} of the {} edges picked are still sharp (edge {})",
                left.len(),
                picked.len(),
                left[0]
            ));
        }
    }
    // the volume (a sheet's area) gone the way its edges say
    let mass = a.shape.mass_properties().ok();
    let convex: Vec<i32> = rounded.iter().map(|&e| convexity(&body.shape, e)).collect();
    let sign = if convex.iter().all(|&c| c == 1) {
        1
    } else if convex.iter().all(|&c| c == -1) {
        -1
    } else {
        0
    };
    if let (Some(m), Some(b)) = (&mass, &base_mass) {
        out["volume"] = json!(m.volume);
        out["area"] = json!(m.area);
        out["base_volume"] = json!(b.volume);
        if base_solids > 0 {
            let dv = m.volume - b.volume;
            if (sign == 1 && dv >= 0.0) || (sign == -1 && dv <= 0.0) {
                why.push(format!(
                    "volume {} by {dv:.6} where its edges are {}",
                    if dv >= 0.0 { "grew" } else { "shrank" },
                    if sign == 1 { "convex" } else { "concave" }
                ));
            }
            if let (Some(f), Radii::One(r)) = (&s.exact, &rung.radii) {
                let want = f(*r);
                let off = (m.volume - want).abs() / want.abs().max(1e-9);
                out["exact_off"] = json!(off);
                if off > 1e-7 {
                    why.push(format!("volume {:.6} where it is {want:.6}", m.volume));
                }
            }
        } else if m.area >= b.area {
            why.push(format!("the sheet's area grew by {:.6}", m.area - b.area));
        }
    }
    out["convexity"] = json!(match sign {
        1 => "convex",
        -1 => "concave",
        _ => "mixed",
    });
    // nothing changed far from the rounded edges, nothing lost there
    let near_edges: Vec<Shape> = rounded
        .iter()
        .filter_map(|&e| body.shape.shape.sub_shape(Kind::Edge, e).ok())
        .collect();
    let faces_n = a.topology.faces.len().max(body.shape.topology.faces.len());
    let per_face = if faces_n > 200 {
        3
    } else if faces_n > 50 {
        5
    } else {
        8
    };
    if let Ok(rounded_shape) = Shape::compound(near_edges.iter()) {
        // three radii, or half again the farthest a round reaches along its
        // faces where they meet at a sharp angle (the engine's `localTo`)
        let most = rounded
            .iter()
            .map(|&e| setback(&body.shape, e))
            .fold(0.0, f64::max);
        let reach = 3.0_f64.max(1.5 * most) * rmax + 0.1;
        let tol = 1e-4
            + cad_occt::solids::max_tolerance(&body.shape.shape)
                .max(cad_occt::solids::max_tolerance(&a.shape));
        let (off_base, n1) = stray(&a.shape, &body.shape.shape, &rounded_shape, reach, per_face);
        let (lost, n2) = stray(&body.shape.shape, &a.shape, &rounded_shape, reach, per_face);
        out["stray"] = json!(off_base);
        out["lost"] = json!(lost);
        out["far_points"] = json!(n1 + n2);
        if off_base.is_nan() || off_base > tol {
            why.push(format!(
                "far from its edges the result left the part by {off_base:.2e}"
            ));
        }
        if lost.is_nan() || lost > tol {
            why.push(format!(
                "far from its edges the part lost a point by {lost:.2e}"
            ));
        }
    }
    // no face of its own running further round its surface than it goes
    let wrapped: Vec<u32> = cad_occt::wrapped_faces(&a.shape)
        .unwrap_or_default()
        .into_iter()
        .filter(|f| made.contains(f))
        .collect();
    if !wrapped.is_empty() {
        why.push(format!(
            "{} of its faces run further round their surfaces than they go",
            wrapped.len()
        ));
    }
    // tangent to what it meets
    let (supports, own) = tangency(a, &body.shape, &made);
    out["g1_supports_deg"] = json!(supports);
    out["g1_own_deg"] = json!(own);
    if supports > 1.0 {
        why.push(format!("meets its faces at {supports:.2}°, not tangent"));
    }
    // what it made, and how fast it meshes
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for &f in &made {
        *kinds
            .entry(surface_word(a.topology.faces[f as usize - 1].surface))
            .or_default() += 1;
    }
    // the faces the view's mesh gives Velarium (`drawing_params`: offsets
    // and tori too)
    let velarium = spline_faces_with(&a.shape, DEFLECTION, true, true)
        .iter()
        .filter(|sf| made.contains(&(sf.face + 1)))
        .count();
    let (whole, t_mesh) = timed(3, || mesh(a, DEFLECTION, &cancel));
    let own_faces: Vec<Shape> = made
        .iter()
        .filter_map(|&f| a.shape.sub_shape(Kind::Face, f).ok())
        .collect();
    // how loose its own geometry is: OCCT can pass an edge it could not make
    // by giving it a tolerance as big as the part
    if let Ok(c) = Shape::compound(own_faces.iter()) {
        // the loosest of its own edges and vertices, and how far its new
        // edges' curves truly stray (an approximate result's edges are
        // stamped with that, its corners with what the edges meeting there
        // need, which can be more)
        let loose = cad_occt::solids::max_tolerance(&c);
        let fine = (0.01 * rmin).max(1e-3);
        let edges = cad_occt::loose_edges(&body.shape.shape, &a.shape, fine)
            .unwrap_or_default()
            .iter()
            .map(|e| e.2)
            .fold(0.0, f64::max);
        out["fillet_tolerance"] = json!(loose);
        out["edge_stray"] = json!(edges);
        if edges > (0.1 * rmin).max(1e-3) {
            why.push(format!("an edge of its own strays {edges:.3e} mm"));
        } else if loose > fine {
            approx.push(format!(
                "its faces part by up to {edges:.3} mm ({:.1}% of the radius), its corners by up to {loose:.3} mm ({:.0}%)",
                100.0 * edges / rmin,
                100.0 * loose / rmin
            ));
        }
    }
    let (own_mesh, t_own_mesh) = match Shape::compound(own_faces.iter()) {
        Ok(c) => timed(3, || mesh_shape_for_drawing(&c, DEFLECTION, &cancel)),
        Err(e) => (Err(e), f64::NAN),
    };
    // the view's mesh against the shape: closed where
    // OCCT's was, its area and volume, no triangle without area; Velarium's
    // tori and spheres against OCCT meshing every face
    if let Some(m) = &mass {
        let mut measured: Vec<MeshMeasures> = Vec::new();
        for (word, tori) in [("occt", false), ("ours", true)] {
            let params = cad_occt::MeshParams {
                tori,
                ..cad_features::drawing_params(DEFLECTION)
            };
            if let Some(Ok(t)) = cad_occt::tessellate_bodies(&[&a.shape], &params, &cancel).pop() {
                let c = mesh_measures(&t);
                out[format!("mesh_{word}")] = json!({
                    "area_off": (c.area - m.area) / m.area.abs().max(1e-9),
                    "volume_off": if base_solids > 0 { (c.volume - m.volume) / m.volume.abs().max(1e-9) } else { 0.0 },
                    "open": c.open,
                    "flat": c.flat,
                    "splined": t.splined.len(),
                });
                measured.push(c);
            }
        }
        // the view's mesh no worse than OCCT's of every face: closed where
        // it closed, no triangle without area, as near the shape
        if let [occt, ours] = &measured[..] {
            if ours.open > occt.open {
                why.push(format!(
                    "the view's mesh is open at {} edges where OCCT's is at {}",
                    ours.open, occt.open
                ));
            }
            if ours.flat > occt.flat {
                why.push(format!(
                    "the view's mesh has {} triangles with two corners on one place",
                    ours.flat
                ));
            }
            let (measure, want, o, u) = if base_solids > 0 {
                ("volume", m.volume, occt.volume, ours.volume)
            } else {
                ("area", m.area, occt.area, ours.area)
            };
            let off = |x: f64| (x - want).abs() / want.abs().max(1e-9);
            if off(u) > off(o) + 1e-3 {
                why.push(format!(
                    "the view's mesh's {measure} is {:.3}% off where OCCT's is {:.3}%",
                    100.0 * off(u),
                    100.0 * off(o)
                ));
            }
        }
    }
    out["t_mesh_ms"] = json!(t_mesh);
    out["t_fillet_faces_mesh_ms"] = json!(t_own_mesh);
    out["triangles"] = json!(whole.map(|m| m.triangles()).unwrap_or(0));
    out["fillet_triangles"] = json!(own_mesh.map(|m| m.triangles()).unwrap_or(0));
    out["fillet_faces"] = json!(made.len());
    out["fillet_kinds"] = json!(kinds);
    out["velarium_faces"] = json!(velarium);
    out["rounded"] = json!(rounded.len());
    out["faces"] = json!(a.topology.faces.len());
    // how many faces, edges and vertices, and their names as one word: two
    // radii of one scenario that come to the same counts are held to the same
    // names (`fillet_matrix`), since what a later feature holds of the result
    // is found again by them when the radius is edited
    out["elements"] = json!([
        a.topology.faces.len(),
        a.topology.edges.len(),
        a.topology.vertices.len()
    ]);
    let mut names: Vec<String> = a
        .faces
        .iter()
        .chain(a.edges.iter())
        .chain(a.vertices.iter())
        .map(|e| format!("{:?}", e.id))
        .collect();
    names.sort();
    out["names"] = json!(names.join(""));
    // how many of the fillet's own faces and edges are told from a twin's only
    // by where they lie (`cad_topo`'s last resort, marked ambiguous): a
    // name that moves with the geometry, so with the radius
    let by_place = |of: &[cad_topo::Element]| {
        of.iter()
            .filter(|e| e.made_by == FEATURE && e.ambiguous)
            .count()
    };
    out["by_place"] = json!([by_place(&a.faces), by_place(&a.edges)]);
    out["status"] = json!(if !why.is_empty() {
        "wrong"
    } else if !approx.is_empty() {
        "approx"
    } else {
        "pass"
    });
    if !approx.is_empty() {
        out["approx"] = json!(approx);
    }
    out["why"] = json!(why);
    out
}

// ------------------------------------------------------------- the run

/// How a case did, from the best to the worst way to fail.
fn rank(status: &str) -> u8 {
    match status {
        "pass" => 0,
        "approx" => 1,
        "fail" => 2,
        "timeout" => 3,
        "crash" => 4,
        "wrong" => 5,
        _ => 6,
    }
}

/// Whether what it did is what was expected: ok, todo (a gap), wrong.
fn grade(expect: Expect, status: &str) -> &'static str {
    match (expect, status) {
        (_, "wrong") => "wrong",
        (_, "setup") | (_, "harness") => "harness",
        (Expect::Yes, "pass") => "ok",
        (Expect::Yes, "approx") => "approx",
        (Expect::Yes, _) => "todo",
        (Expect::No, "pass") | (Expect::No, "approx") => "wrong",
        (Expect::No, "fail") => "ok",
        (Expect::No, _) => "todo",
        (Expect::Either, "pass") | (Expect::Either, "fail") => "ok",
        (Expect::Either, "approx") => "approx",
        (Expect::Either, _) => "todo",
    }
}

/// One case run in a process of its own (`one_fillet_case`), within
/// `timeout`.
fn run_apart(name: &str, timeout: Duration) -> Value {
    let exe = std::env::current_exe().expect("the test binary");
    let mut child = match Command::new(exe)
        .args([
            "one_fillet_case",
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("FILLET_CASE", name)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return json!({"status": "harness", "why": [e.to_string()]}),
    };
    let mut so = child.stdout.take().expect("piped");
    let mut se = child.stderr.take().expect("piped");
    let out = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = so.read_to_string(&mut s);
        s
    });
    let err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = se.read_to_string(&mut s);
        s
    });
    let t = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if t.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => break None,
        }
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    const MARK: &str = "FILLET-RESULT ";
    if let Some(line) = stdout
        .lines()
        .find_map(|l| l.find(MARK).map(|i| &l[i + MARK.len()..]))
    {
        return serde_json::from_str(line)
            .unwrap_or_else(|e| json!({"status": "harness", "why": [e.to_string()]}));
    }
    let tail: String = stderr
        .lines()
        .filter(|l| !l.trim().is_empty())
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join(" / ");
    match status {
        None => json!({"status": "timeout", "why": [format!("over {} s", timeout.as_secs())]}),
        Some(s) if s.code() == Some(101) => json!({"status": "harness", "why": [tail]}),
        Some(s) => json!({"status": "crash", "why": [format!("{s}: {tail}")]}),
    }
}

/// The case's meshes for the review page (`review`): the part before and the
/// edges picked, and what the fillet built, or where it refused, what OCCT
/// built alone and what the fillet's checks measure on it. Built again after
/// the case is measured, so its times are not touched.
fn review_case(s: &Scenario, rung: &Rung, v: &Value, dir: &std::path::Path) {
    let name = case_name(s, rung);
    let mut data = json!({"name": name});
    let Ok(base) = (s.build)() else {
        return review::write_case(dir, &name, &data);
    };
    let body = base.bodies.get(base.body).expect("the body").clone();
    let cancel = Cancel::new();
    let params = cad_features::drawing_params(DEFLECTION);
    let drawn = |shape: &Shape| {
        cad_occt::tessellate_bodies(&[shape], &params, &cancel)
            .pop()
            .and_then(Result::ok)
    };
    let picked = (s.pick)(&body.shape).unwrap_or_default();
    if let Some(t) = drawn(&body.shape.shape) {
        data["base"] = review::mesh(&t, &BTreeSet::new());
        data["picked"] = review::lines(&t, Some(&picked));
        data["box"] = json!(t.bbox);
    }
    let radii: Vec<[f64; 2]> = match &rung.radii {
        Radii::One(r) => vec![[*r, *r]; picked.len()],
        Radii::Each(r) => r.clone(),
    };
    if picked.is_empty() || radii.len() != picked.len() {
        return review::write_case(dir, &name, &data);
    }
    let start: Vec<f64> = radii.iter().map(|r| r[0]).collect();
    let end: Vec<f64> = radii.iter().map(|r| r[1]).collect();
    let status = v.get("status").and_then(Value::as_str).unwrap_or("");
    if matches!(status, "pass" | "approx" | "wrong") {
        let Ok(edges) = targets(&body, &picked) else {
            return review::write_case(dir, &name, &data);
        };
        let def = Fillet {
            base: base.body,
            bases: vec![],
            edges,
            radius: radii[0][0],
            radii: match &rung.radii {
                Radii::One(_) => vec![],
                Radii::Each(r) => r.clone(),
            },
        };
        if let Ok((bodies, _)) = fillet(FEATURE, &def, &Cx::of(&base.bodies), &Cancel::new()) {
            let after = &bodies.get(base.body).expect("the body").shape;
            let own: BTreeSet<u32> = (1..=after.faces.len() as u32)
                .filter(|&f| after.faces[f as usize - 1].made_by == FEATURE)
                .collect();
            if let Some(t) = drawn(&after.shape) {
                data["after"] = review::mesh(&t, &own);
                data["open"] = review::open_edges(&t);
            }
        }
    } else if let Ok(raw) = cad_occt::fillet_occt(&body.shape.shape, &picked, &start, &end) {
        // what OCCT built and the fillet refused, its own faces as OCCT says
        let own: BTreeSet<u32> =
            cad_occt::fillet_occt_made(&body.shape.shape, &picked, &start, &end)
                .unwrap_or_default()
                .into_iter()
                .collect();
        if let Some(t) = drawn(&raw) {
            data["occt"] = review::mesh(&t, &own);
            data["occt_open"] = review::open_edges(&t);
        }
        let m = cad_occt::fillet_try(&body.shape.shape, &picked, &start, &end, &[], 0)
            .unwrap_or_default();
        let at = |i: usize| m.get(i).copied().unwrap_or(f64::NAN);
        data["occt_checks"] = json!({
            "valid": at(0) == 0.0,
            "mended": at(8) == 0.0,
            "loosest": at(1),
            "stray": at(2),
            "gap": at(7),
            "wrapped": at(3),
            "angle_deg": at(5),
            "local": at(6) == 1.0,
            "rmin": radii.iter().flatten().copied().fold(f64::INFINITY, f64::min),
        });
    }
    review::write_case(dir, &name, &data);
}

/// Runs the case `FILLET_CASE` names and prints its outcome.
#[test]
#[ignore = "run by fillet_matrix, a case at a time"]
fn one_fillet_case() {
    let Ok(name) = std::env::var("FILLET_CASE") else {
        return;
    };
    // FILLET_AT=<radius>: the scenario the case is of at any radius, to look
    // at what happens between its rungs (either outcome is taken)
    if let Ok(at) = std::env::var("FILLET_AT") {
        let radius: f64 = at.parse().expect("FILLET_AT: a radius");
        for s in scenarios() {
            if name == s.name || name.starts_with(&format!("{}/", s.name)) {
                let rung = either(radius);
                let v = run_case(&s, &rung);
                println!("FILLET-RESULT {v}");
                if let Some(dir) = review::dir(&target_dir()) {
                    review_case(&s, &rung, &v, &dir);
                }
                std::process::exit(0);
            }
        }
        panic!("no scenario {name}");
    }
    for s in scenarios() {
        for r in &s.rungs {
            if case_name(&s, r) == name {
                let v = run_case(&s, r);
                println!("FILLET-RESULT {v}");
                if let Some(dir) = review::dir(&target_dir()) {
                    review_case(&s, r, &v, &dir);
                }
                // what OCCT left running apart is not waited for
                std::process::exit(0);
            }
        }
    }
    panic!("no case {name}");
}

/// What each check measures on what OCCT built, for the cases the baseline
/// grades todo (or those `FILLET_FILTER` names, `|` apart): which of the
/// fillet's refusals stopped it and by how much, each against the smallest
/// radius, for both of the fillet's ways.
#[test]
#[ignore = "FILLET_WHY=1 to measure the refusals"]
fn why_refused() {
    if std::env::var("FILLET_WHY").is_err() {
        return;
    }
    let baseline: Value = std::fs::read_to_string(baseline_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let filter = std::env::var("FILLET_FILTER").unwrap_or_default();
    let wanted = |name: &str| {
        if filter.is_empty() {
            baseline["cases"][name]["grade"] == "todo"
        } else {
            filter.split('|').any(|f| name.contains(f))
        }
    };
    println!(
        "{:58} {:5} {:7} {:7} {:>8} {:>8} {:>8} {:>3} {:>7} {:>5}",
        "case", "way", "built", "mended", "loose/r", "stray/r", "gap/r", "wr", "angle°", "local"
    );
    for s in scenarios() {
        for r in &s.rungs {
            let name = case_name(&s, r);
            if !wanted(&name) {
                continue;
            }
            let Ok(base) = (s.build)() else { continue };
            let body = base.bodies.get(base.body).expect("the body").clone();
            let Ok(picked) = (s.pick)(&body.shape) else {
                continue;
            };
            let radii: Vec<[f64; 2]> = match &r.radii {
                Radii::One(x) => vec![[*x, *x]; picked.len()],
                Radii::Each(v) => v.clone(),
            };
            let start: Vec<f64> = radii.iter().map(|x| x[0]).collect();
            let end: Vec<f64> = radii.iter().map(|x| x[1]).collect();
            let rmin = radii
                .iter()
                .flatten()
                .copied()
                .fold(f64::INFINITY, f64::min);
            for (way, params) in [
                ("own", vec![]),
                ("tight", vec![1e-2, 1e-5, 1e-6, 1e-5, 1e-6, 1e-4]),
            ] {
                let t = cad_occt::fillet_try(&body.shape.shape, &picked, &start, &end, &params, 0)
                    .unwrap_or_default();
                let at = |i: usize| t.get(i).copied().unwrap_or(f64::NAN);
                let word = |x: f64| match x as u8 {
                    0 => "valid",
                    1 => "invalid",
                    _ => "failed",
                };
                println!(
                    "{:58} {:5} {:7} {:7} {:8.4} {:8.4} {:8.4} {:3} {:7.3} {:>5}",
                    name,
                    way,
                    word(at(0)),
                    word(at(8)),
                    at(1) / rmin,
                    at(2) / rmin,
                    at(7) / rmin,
                    at(3),
                    at(5),
                    if at(6) == 1.0 { "yes" } else { "no" }
                );
            }
        }
    }
}

/// Takes the case `FILLET_PROBE` names apart: each face the fillet made, its
/// surface, area and centre, against the part's (a wrong result's anatomy).
#[test]
#[ignore = "FILLET_PROBE=<case> to look inside one case"]
fn probe_fillet_case() {
    let Ok(name) = std::env::var("FILLET_PROBE") else {
        return;
    };
    for s in scenarios() {
        for r in &s.rungs {
            if case_name(&s, r) != name {
                continue;
            }
            let base = (s.build)().expect("the part");
            let body = base.bodies.get(base.body).expect("the body").clone();
            let picked = (s.pick)(&body.shape).expect("the pick");
            let radii: Vec<[f64; 2]> = match &r.radii {
                Radii::One(x) => vec![[*x, *x]; picked.len()],
                Radii::Each(v) => v.clone(),
            };
            let start: Vec<f64> = radii.iter().map(|x| x[0]).collect();
            let end: Vec<f64> = radii.iter().map(|x| x[1]).collect();
            let report = fillet_report(&body.shape.shape, &picked, &start, &end).expect("a report");
            println!(
                "OCCT alone: {} {:?} contours {:?}",
                report.stage_word(),
                report.message,
                report.contour_edges()
            );
            let m = body.shape.shape.mass_properties().expect("mass");
            println!("part: volume {:.4} area {:.4}", m.volume, m.area);
            if std::env::var("FILLET_SWEEP").is_ok() {
                let sets: [(&str, Vec<f64>); 6] = [
                    ("OCCT's own", vec![]),
                    ("1e-5 (way 2)", vec![1e-2, 1e-5, 1e-6, 1e-5, 1e-6, 1e-4]),
                    ("1e-6", vec![1e-2, 1e-6, 1e-7, 1e-6, 1e-7, 1e-5]),
                    ("1e-7", vec![1e-2, 1e-7, 1e-8, 1e-7, 1e-8, 1e-6]),
                    ("looser 1e-3", vec![1e-2, 1e-3, 1e-4, 1e-3, 1e-4, 1e-2]),
                    ("angle 1e-3", vec![1e-3, 1e-4, 1e-5, 1e-4, 1e-5, 1e-3]),
                ];
                for (word, params) in &sets {
                    for (shape, sw) in [(0u8, "rational"), (1, "quasi-angular"), (2, "polynomial")]
                    {
                        let t = cad_occt::fillet_try(
                            &body.shape.shape,
                            &picked,
                            &start,
                            &end,
                            params,
                            shape,
                        )
                        .unwrap_or_default();
                        println!(
                            "try {word:14} {sw:13}: {} loosest {:.2e} strays {:.2e} wrapped {} in {:.0} ms",
                            match t.first().copied().unwrap_or(2.0) as u8 {
                                0 => "valid  ",
                                1 => "invalid",
                                _ => "failed ",
                            },
                            t.get(1).copied().unwrap_or(0.0),
                            t.get(2).copied().unwrap_or(0.0),
                            t.get(3).copied().unwrap_or(0.0),
                            1000.0 * t.get(4).copied().unwrap_or(0.0)
                        );
                    }
                }
                return;
            }
            let raw = match cad_occt::fillet_occt(&body.shape.shape, &picked, &start, &end) {
                Ok(s) => s,
                Err(e) => {
                    println!("OCCT refused: {e}");
                    return;
                }
            };
            let look = |what: &str, shape: &Shape| {
                let m = shape.mass_properties().expect("mass");
                let wrapped = cad_occt::wrapped_faces(shape).unwrap_or_default();
                println!(
                    "{what}: volume {:.4} area {:.4} valid {:?} wrapped {wrapped:?} loosest {:.3e}",
                    m.volume,
                    m.area,
                    shape.is_valid(),
                    cad_occt::solids::max_tolerance(shape)
                );
                wrapped
            };
            if std::env::var("FILLET_MESHES").is_ok() {
                // each face kind's triangles in the view's mesh, the base's
                // and the result's, and the time, tori to Velarium or not
                let made = cad_occt::fillet_radii(
                    &body.shape.shape,
                    &picked,
                    &start,
                    &end,
                    &Cancel::new(),
                )
                .expect("the engine's fillet");
                for (what, shape) in [("base", &body.shape.shape), ("result", &made.shape)] {
                    let t = shape.describe().expect("topology");
                    let all = spline_faces_with(shape, DEFLECTION, true, true);
                    let candidates = all.len();
                    for sf in &all {
                        if sf.elementary.is_some()
                            && cad_features::velarium_face(sf, DEFLECTION).is_none()
                        {
                            println!(
                                "  {what}: Velarium refuses face {} ({:?})",
                                sf.face + 1,
                                sf.elementary.map(|e| (e.kind, e.r1, e.r2))
                            );
                            for (i, l) in sf.loops.iter().enumerate() {
                                let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
                                for p in l {
                                    for a in 0..2 {
                                        lo[a] = lo[a].min(p[a]);
                                        hi[a] = hi[a].max(p[a]);
                                    }
                                }
                                println!(
                                    "    loop {i}: {} points, u {:.5}..{:.5} v {:.5}..{:.5}",
                                    l.len(),
                                    lo[0],
                                    hi[0],
                                    lo[1],
                                    hi[1]
                                );
                            }
                            print!(
                                "{}",
                                cad_occt::face_uv_dump(shape, sf.face + 1).unwrap_or_default()
                            );
                        }
                    }
                    println!("  {what}: {candidates} faces handed to Velarium");
                    if let Ok(f) = std::env::var("FILLET_FACE") {
                        let f: u32 = f.parse().expect("a face");
                        print!("{}", cad_occt::face_uv_dump(shape, f).unwrap_or_default());
                    }
                    let d = cad_features::drawing_params(DEFLECTION);
                    let variants = [
                        ("drawing", cad_occt::MeshParams { tori: false, ..d }),
                        ("tori", d),
                        ("no repair", cad_occt::MeshParams { repair: false, ..d }),
                        (
                            "faces only",
                            cad_occt::MeshParams {
                                drawing: false,
                                ..d
                            },
                        ),
                        (
                            "serial",
                            cad_occt::MeshParams {
                                parallel: false,
                                ..d
                            },
                        ),
                        ("as FreeCAD", cad_occt::MeshParams::as_freecad(DEFLECTION)),
                    ];
                    for (tori, params) in variants {
                        let mut best = f64::INFINITY;
                        let mut got = None;
                        for _ in 0..3 {
                            let at = Instant::now();
                            let m = cad_occt::tessellate_bodies(&[shape], &params, &Cancel::new())
                                .pop()
                                .expect("one")
                                .expect("meshed");
                            best = best.min(at.elapsed().as_secs_f64() * 1e3);
                            got = Some(m);
                        }
                        let m = got.expect("meshed");
                        let mut by: BTreeMap<&str, (usize, u32)> = BTreeMap::new();
                        for (i, &c) in m.face_corners.iter().enumerate() {
                            let e = by.entry(surface_word(t.faces[i].surface)).or_default();
                            e.0 += 1;
                            e.1 += c / 3;
                        }
                        if tori == "drawing" {
                            // the slowest faces alone
                            let mut slow: Vec<(f64, u32, &str, u32)> = Vec::new();
                            for f in 1..=t.faces.len() as u32 {
                                let face = shape.sub_shape(Kind::Face, f).expect("a face");
                                let at = Instant::now();
                                let m =
                                    cad_occt::tessellate_bodies(&[&face], &params, &Cancel::new())
                                        .pop()
                                        .expect("one")
                                        .expect("meshed");
                                slow.push((
                                    at.elapsed().as_secs_f64() * 1e3,
                                    f,
                                    surface_word(t.faces[f as usize - 1].surface),
                                    m.face_corners.iter().sum::<u32>() / 3,
                                ));
                            }
                            slow.sort_by(|a, b| b.0.total_cmp(&a.0));
                            let all: f64 = slow.iter().map(|s| s.0).sum();
                            println!(
                                "{what}: faces alone {all:.1} ms; slowest {:?}",
                                &slow[..slow.len().min(5)]
                            );
                        }
                        if tori == "tori" || tori == "drawing" || tori == "as FreeCAD" {
                            // the open edges: the faces on their side, by kind
                            let key = |i: usize| {
                                [
                                    m.positions[3 * i].to_bits(),
                                    m.positions[3 * i + 1].to_bits(),
                                    m.positions[3 * i + 2].to_bits(),
                                ]
                            };
                            let mut face_of = Vec::new();
                            for (f, &c) in m.face_corners.iter().enumerate() {
                                for _ in 0..c / 3 {
                                    face_of.push(f);
                                }
                            }
                            let mut edges: BTreeMap<([u32; 3], [u32; 3]), Vec<(usize, i32)>> =
                                BTreeMap::new();
                            for (k, &face) in face_of.iter().enumerate() {
                                for (x, y) in [
                                    (3 * k, 3 * k + 1),
                                    (3 * k + 1, 3 * k + 2),
                                    (3 * k + 2, 3 * k),
                                ] {
                                    let (kx, ky) = (key(x), key(y));
                                    if kx == ky {
                                        continue;
                                    }
                                    let (e, w) = if kx < ky {
                                        ((kx, ky), 1)
                                    } else {
                                        ((ky, kx), -1)
                                    };
                                    edges.entry(e).or_default().push((face, w));
                                }
                            }
                            let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
                            let mut shown = 0;
                            for ((a, b), uses) in &edges {
                                let way: i32 = uses.iter().map(|u| u.1).sum();
                                if uses.len() == 2 && way == 0 {
                                    continue;
                                }
                                let f = uses[0].0;
                                let kinds: Vec<&str> = uses
                                    .iter()
                                    .map(|u| surface_word(t.faces[u.0].surface))
                                    .collect();
                                *by_kind.entry(format!("{kinds:?}")).or_default() += 1;
                                if shown < 1 && std::env::var("FILLET_TRIS").is_ok() {
                                    // every triangle of that face with a corner at either end
                                    let mut at = 0usize;
                                    for (g, &c) in m.face_corners.iter().enumerate() {
                                        if g == f {
                                            for k in 0..(c as usize / 3) {
                                                let i = at / 3 + k;
                                                let ks =
                                                    [key(3 * i), key(3 * i + 1), key(3 * i + 2)];
                                                if ks.contains(a) || ks.contains(b) {
                                                    let q = |j: usize| {
                                                        [
                                                            m.positions[3 * j],
                                                            m.positions[3 * j + 1],
                                                            m.positions[3 * j + 2],
                                                        ]
                                                    };
                                                    println!(
                                                        "      tri {k}: {:?} {:?} {:?}",
                                                        q(3 * i),
                                                        q(3 * i + 1),
                                                        q(3 * i + 2)
                                                    );
                                                }
                                            }
                                        }
                                        at += c as usize;
                                    }
                                }
                                if shown < 4 {
                                    shown += 1;
                                    let p = |k: [u32; 3]| {
                                        [
                                            f32::from_bits(k[0]),
                                            f32::from_bits(k[1]),
                                            f32::from_bits(k[2]),
                                        ]
                                    };
                                    println!(
                                        "    open {:?}-{:?} face {} uses {:?}",
                                        p(*a),
                                        p(*b),
                                        f + 1,
                                        uses
                                    );
                                }
                            }
                            println!(
                                "  {what} {tori}: open edges by the faces beside {by_kind:?}; splined {:?} stitched {}",
                                &m.splined[..m.splined.len().min(12)],
                                m.stitched.len()
                            );
                            // the triangles with no area, and their face
                            let mut at = 0usize;
                            for (g, &c) in m.face_corners.iter().enumerate() {
                                for k in 0..(c as usize / 3) {
                                    let i = at / 3 + k;
                                    let q = |j: usize| {
                                        [
                                            m.positions[3 * j] as f64,
                                            m.positions[3 * j + 1] as f64,
                                            m.positions[3 * j + 2] as f64,
                                        ]
                                    };
                                    let (a, b, cc) = (q(3 * i), q(3 * i + 1), q(3 * i + 2));
                                    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                                    let v = [cc[0] - a[0], cc[1] - a[1], cc[2] - a[2]];
                                    let n = [
                                        u[1] * v[2] - u[2] * v[1],
                                        u[2] * v[0] - u[0] * v[2],
                                        u[0] * v[1] - u[1] * v[0],
                                    ];
                                    if (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() <= 1e-12 {
                                        println!(
                                            "    flat in face {} ({}) stitched {}: {:?} {:?} {:?}",
                                            g + 1,
                                            surface_word(t.faces[g].surface),
                                            m.stitched.contains(&(g as u32)),
                                            a,
                                            b,
                                            cc
                                        );
                                    }
                                }
                                at += c as usize;
                            }
                        }
                        println!(
                            "{what} tori {tori}: {best:.1} ms, {} triangles, {} faces Velarium's; {by:?}",
                            m.face_corners.iter().sum::<u32>() / 3,
                            m.splined.len()
                        );
                    }
                }
                return;
            }
            match cad_occt::fillet_radii(&body.shape.shape, &picked, &start, &end, &Cancel::new()) {
                Ok(m) => {
                    look("the engine's fillet", &m.shape);
                    // the points far from the rounded edges that moved
                    let rmax = radii.iter().flatten().copied().fold(0.0, f64::max);
                    let edges: Vec<Shape> = picked
                        .iter()
                        .filter_map(|&e| body.shape.shape.sub_shape(Kind::Edge, e).ok())
                        .collect();
                    let near = Shape::compound(edges.iter()).expect("edges");
                    let pts = m.shape.sample(4, 8).unwrap_or_default();
                    let d = near.distances_of(&pts).unwrap_or_default();
                    let onto = faces_of(&body.shape.shape).expect("faces");
                    let far: Vec<[f64; 3]> = pts
                        .iter()
                        .zip(&d)
                        .filter(|(_, d)| **d > 3.0 * rmax + 0.1)
                        .map(|(p, _)| *p)
                        .collect();
                    let off = onto.distances_of(&far).unwrap_or_default();
                    let mut bad: Vec<(f64, [f64; 3])> = off
                        .iter()
                        .zip(&far)
                        .filter(|(o, _)| **o > 1e-3)
                        .map(|(o, p)| (*o, *p))
                        .collect();
                    bad.sort_by(|a, b| b.0.total_cmp(&a.0));
                    for (o, p) in bad.iter().take(6) {
                        println!("moved {o:.3} at [{:.2}, {:.2}, {:.2}]", p[0], p[1], p[2]);
                    }
                    println!("{} far points moved of {}", bad.len(), far.len());
                }
                Err(e) => println!("the engine's fillet refused: {e}"),
            }
            look("OCCT's", &raw);
            for (e, tol, stray) in
                cad_occt::loose_edges(&body.shape.shape, &raw, 1e-3).unwrap_or_default()
            {
                println!("loose edge {e}: tolerance {tol:.3e}, strays {stray:.3e}");
            }
            println!(
                "turned (2b10): {:?}",
                cad_occt::fillet_mend(&body.shape.shape, &raw, 1)
            );
            look("then", &raw);
            println!(
                "wrapped mended: {:?}",
                cad_occt::fillet_mend(&body.shape.shape, &raw, 2)
            );
            let wrapped = look("then", &raw);
            let shape = raw;
            let t = shape.describe().expect("topology");
            let base_faces: Vec<Shape> = (1..=body.shape.topology.faces.len() as u32)
                .filter_map(|f| body.shape.shape.sub_shape(Kind::Face, f).ok())
                .collect();
            for f in 1..=t.faces.len() as u32 {
                let face = shape.sub_shape(Kind::Face, f).expect("a face");
                let kept = base_faces.iter().any(|b| b.is_same(&face));
                if kept {
                    continue;
                }
                let (area, centre) = shape.face_props(f).expect("props");
                println!(
                    "face {f:2} {:10} area {area:10.4} centre [{:.2}, {:.2}, {:.2}] edges {}",
                    surface_word(t.faces[f as usize - 1].surface),
                    centre[0],
                    centre[1],
                    centre[2],
                    t.edges_of_face(f).len()
                );
                if wrapped.contains(&f) || std::env::var("FILLET_UV").is_ok() {
                    print!("{}", cad_occt::face_uv_dump(&shape, f).unwrap_or_default());
                }
            }
            return;
        }
    }
    panic!("no case {name}");
}

/// A case's drawing as the baseline keeps it: the view's mesh's open edges
/// and triangles with two corners on one place (`mesh_ours`).
fn drawing_of(v: &Value) -> Value {
    let ours = v.get("mesh_ours");
    let at = |k: &str| ours.and_then(|o| o.get(k)).cloned();
    let mut out = json!({});
    if let Some(x) = at("open") {
        out["mesh_open"] = x;
    }
    if let Some(x) = at("flat") {
        out["mesh_flat"] = x;
    }
    out
}

fn baseline_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fillet_matrix_baseline.json")
}

fn target_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target")
}

fn f(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

fn num(x: Option<f64>, digits: usize) -> String {
    x.map(|x| format!("{x:.digits$}")).unwrap_or_default()
}

/// Where OCCT stopped, in words for a refusal: OCCT's own stage, or, where OCCT
/// built something the engine then refused, why.
fn stage_said(stage: &str) -> &str {
    match stage {
        "built" => "OCCT built it wrong (refused: loose, wrapped or not tangent)",
        "broken" => "OCCT's result fails its checker",
        "contour" => "a contour could not be walked",
        "corner" => "a corner could not be closed",
        "assembly" => "the faces could not be put together",
        other => other,
    }
}

/// What a row says of why: the checks a build failed, or where OCCT stopped.
fn said(v: &Value) -> String {
    let mut parts: Vec<String> = vec![];
    if let Some(w) = v.get("why").and_then(Value::as_array) {
        parts.extend(w.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    if let Some(w) = v.get("approx").and_then(Value::as_array) {
        parts.extend(w.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    if let Some(c) = v.get("cause") {
        let stage = c.get("stage").and_then(Value::as_str).unwrap_or("?");
        let mut s = stage_said(stage).to_owned();
        if let Some(faults) = c.get("faults").and_then(Value::as_array)
            && !faults.is_empty()
        {
            let words: Vec<String> = faults
                .iter()
                .filter_map(|p| p.get(1).and_then(Value::as_str).map(str::to_owned))
                .collect();
            s += &format!(" ({})", words.join(", "));
        }
        if let Some(corners) = c.get("corners").and_then(Value::as_array)
            && !corners.is_empty()
        {
            s += &format!(", {} corner(s)", corners.len());
        }
        if let Some(m) = c.get("message").and_then(Value::as_str)
            && !m.is_empty()
        {
            s += &format!(": {m}");
        }
        parts.push(s);
    }
    parts.join("; ").replace('|', "/")
}

fn kinds_said(v: &Value) -> String {
    v.get("fillet_kinds")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, n)| format!("{n} {k}"))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

/// The whole matrix: each case apart, the report written, held to the baseline.
#[test]
#[ignore = "make fillet-matrix: release, a process per case"]
fn fillet_matrix() {
    let filter: Vec<String> = std::env::var("FILLET_FILTER")
        .map(|f| f.split(',').map(|s| s.trim().to_owned()).collect())
        .unwrap_or_default();
    let jobs: usize = std::env::var("FILLET_JOBS")
        .ok()
        .and_then(|j| j.parse().ok())
        .unwrap_or(1)
        .max(1);
    let timeout = Duration::from_secs(
        std::env::var("FILLET_TIMEOUT")
            .ok()
            .and_then(|t| t.parse().ok())
            .unwrap_or(60),
    );
    let all = scenarios();
    // (name, scenario index, rung index)
    let cases: Vec<(String, usize, usize)> = all
        .iter()
        .enumerate()
        .flat_map(|(i, s)| {
            s.rungs
                .iter()
                .enumerate()
                .map(move |(k, r)| (case_name(s, r), i, k))
        })
        .filter(|(n, ..)| filter.is_empty() || filter.iter().any(|f| n.contains(f.as_str())))
        .collect();
    let names: Vec<String> = cases.iter().map(|c| c.0.clone()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(BTreeMap::<String, Value>::new());
    let t0 = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(name) = names.get(i) else {
                        break;
                    };
                    let v = run_apart(name, timeout);
                    eprintln!(
                        "[{}/{}] {name}: {}",
                        i + 1,
                        names.len(),
                        v.get("status").and_then(Value::as_str).unwrap_or("?")
                    );
                    results.lock().unwrap().insert(name.clone(), v);
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    let elapsed = t0.elapsed().as_secs_f64();

    // two radii of one scenario that the same way builds into as many faces,
    // edges and vertices are named alike: what a later feature holds of the
    // result is found again by name when the radius is edited. (A face the
    // blend's history said twice was named as a piece of itself at one radius
    // and whole at the next, and the fillet on an edge of it was lost on the
    // edit. Radii that differ from edge to edge, and a
    // radius where the other builder takes over, may truly build another
    // topology with the same counts, and are not held to this.)
    for (i, s) in all.iter().enumerate() {
        let mut first: BTreeMap<String, (String, String)> = BTreeMap::new();
        for (name, si, k) in &cases {
            if *si != i || !matches!(s.rungs[*k].radii, Radii::One(_)) {
                continue;
            }
            let Some(v) = results.get(name) else {
                continue;
            };
            let built = matches!(
                v.get("status").and_then(Value::as_str),
                Some("pass" | "approx")
            );
            let (Some(names), true) = (v.get("names").and_then(Value::as_str), built) else {
                continue;
            };
            let key = format!("{:?} {:?}", v.get("elements"), v.get("occt"));
            match first.get(&key) {
                None => {
                    first.insert(key, (s.rungs[*k].label.clone(), names.to_owned()));
                }
                Some((label, as_first)) if as_first != names => {
                    let said = format!(
                        "named otherwise than at {label}, with as many faces, edges and vertices"
                    );
                    let v = results.get_mut(name).expect("seen above");
                    v["status"] = json!("wrong");
                    match v.get_mut("why").and_then(Value::as_array_mut) {
                        Some(why) => why.push(json!(said)),
                        None => v["why"] = json!([said]),
                    }
                }
                Some(_) => {}
            }
        }
    }

    // graded, in the scenarios' order
    let mut rows: Vec<(String, &Scenario, &Rung, Value, &'static str)> = vec![];
    for (name, i, k) in &cases {
        let s = &all[*i];
        let r = &s.rungs[*k];
        let v = results
            .get(name)
            .cloned()
            .unwrap_or(json!({"status": "harness"}));
        let status = v
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("harness")
            .to_owned();
        rows.push((name.clone(), s, r, v, grade(r.expect, &status)));
    }
    let count = |g: &str| rows.iter().filter(|r| r.4 == g).count();
    let status_of = |v: &Value| {
        v.get("status")
            .and_then(Value::as_str)
            .unwrap_or("harness")
            .to_owned()
    };

    // the baseline: what each case did when last accepted
    let baseline: BTreeMap<String, Value> = std::fs::read_to_string(baseline_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("cases").cloned())
        .and_then(|c| serde_json::from_value(c).ok())
        .unwrap_or_default();
    let mut worse: Vec<String> = vec![];
    let mut better: Vec<String> = vec![];
    let mut new: Vec<String> = vec![];
    for (name, _, r, v, g) in &rows {
        let now = status_of(v);
        let Some(was) = baseline.get(name) else {
            new.push(format!("{name}: {now}"));
            continue;
        };
        let was_status = was
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("harness");
        let was_grade = was.get("grade").and_then(Value::as_str).unwrap_or("todo");
        if *g == "harness" {
            worse.push(format!("{name}: the harness failed: {}", said(v)));
        } else if *g == "wrong" && was_grade != "wrong" {
            worse.push(format!(
                "{name}: {now} where it was {was_status}: {}",
                said(v)
            ));
        } else if was_status == "pass" && now != "pass" {
            worse.push(format!("{name}: {now} where it passed: {}", said(v)));
        } else if was_status == "pass" && now == "pass" {
            let (a, b) = (f(v, "volume"), f(was, "volume"));
            let faces = (v.get("faces"), was.get("faces"));
            let off = match (a, b) {
                (Some(a), Some(b)) => (a - b).abs() / b.abs().max(1e-9),
                _ => 0.0,
            };
            if off > 1e-6 || faces.0 != faces.1 {
                worse.push(format!(
                    "{name}: passes, but builds something else (volume off by {off:.2e}, faces {:?} where {:?})",
                    faces.0, faces.1
                ));
            }
        } else if rank(&now) > rank(was_status) && *g != "ok" {
            worse.push(format!(
                "{name}: {now} where it was {was_status}: {}",
                said(v)
            ));
        } else if (*g == "ok" && was_grade != "ok")
            || (rank(&now) < rank(was_status) && *g != "wrong")
        {
            better.push(format!("{name}: {now} where it was {was_status}"));
        }
        // the drawing as accepted: OCCT's of every face goes through the
        // same stitcher for its B-splines, so a fault there moves both and
        // only this sees it
        for (key, word) in [
            ("mesh_open", "open edges"),
            ("mesh_flat", "triangles with two corners on one place"),
        ] {
            let at = |x: &Value| x.get(key).and_then(Value::as_u64);
            if let (Some(n), Some(w)) = (at(&drawing_of(v)), at(was))
                && n > w
            {
                worse.push(format!(
                    "{name}: its drawing has {n} {word} where it had {w}"
                ));
            }
        }
        let _ = r;
    }

    // the report
    let mut md = String::new();
    md += "# Fillet matrix\n\n";
    md += "Generated parts rounded by the app's engine's Fillet, each checked apart from \
           OCCT's word (`crates/cad-features/tests/fillet_matrix.rs`, `make fillet-matrix`). \
           Expect: **yes** it should be rounded, **no** the geometry \
           forbids it, **either** both are fair; *(guess)* where the expectation is ours. Grade: \
           **ok** as expected, **approx** built where it should be but only near (its faces \
           part by up to a tenth of the radius, where no way builds it exactly), **todo** a gap, \
           **wrong** a result that fails a check or a refusal that should not build. Times in ms on one machine (fillet: its build, the least of two; \
           mesh: the view's at 0.05 mm, the whole body and the fillet's faces alone).\n\n";
    md += &format!(
        "{} cases in {:.0} s: **{} ok**, **{} approx**, **{} todo**, **{} wrong**, {} harness.\n\n",
        rows.len(),
        elapsed,
        count("ok"),
        count("approx"),
        count("todo"),
        count("wrong"),
        count("harness")
    );
    // failures by where OCCT stopped
    let mut causes: BTreeMap<String, usize> = BTreeMap::new();
    for (_, _, _, v, g) in &rows {
        if *g == "todo" || *g == "wrong" {
            let key = match v.get("cause") {
                Some(c) => {
                    let stage = stage_said(c.get("stage").and_then(Value::as_str).unwrap_or("?"))
                        .to_owned();
                    let faults: Vec<String> = c
                        .get("faults")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(|p| p.get(1).and_then(Value::as_str).map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    if faults.is_empty() {
                        stage
                    } else {
                        format!("{stage} ({})", distinct_words(&faults).join(", "))
                    }
                }
                None => status_of(v),
            };
            *causes.entry(key).or_default() += 1;
        }
    }
    if !causes.is_empty() {
        md += "Where the gaps stop:\n\n| where | cases |\n|---|--:|\n";
        for (k, n) in &causes {
            md += &format!("| {k} | {n} |\n");
        }
        md += "\n";
    }
    let mut group = "";
    let mut scenario_name = "";
    for (name, s, r, v, g) in &rows {
        if s.group != group {
            group = s.group;
            md += &format!("## {group}\n\n");
            md += "| case | expect | grade | result | why | fillet | mesh | fillet faces' mesh | triangles | fillet faces |\n";
            md += "|---|---|---|---|---|--:|--:|--:|--:|---|\n";
        }
        let label = if s.name != scenario_name {
            scenario_name = s.name;
            format!("**{}** — {}<br>{}", s.name, s.about, r.label)
        } else {
            r.label.clone()
        };
        let _ = name;
        md += &format!(
            "| {} | {}{} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            label,
            r.expect.word(),
            if r.guess { " (guess)" } else { "" },
            g,
            status_of(v),
            said(v),
            num(f(v, "t_fillet_ms"), 1),
            num(f(v, "t_mesh_ms"), 1),
            num(f(v, "t_fillet_faces_mesh_ms"), 1),
            v.get("triangles")
                .and_then(Value::as_u64)
                .map(|t| t.to_string())
                .unwrap_or_default(),
            kinds_said(v),
        );
    }
    let dir = target_dir();
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("fillet-matrix.md"), &md).expect("the report");
    if let Some(at) = review::dir(&dir) {
        let list: Vec<Value> = rows
            .iter()
            .map(|(n, s, r, v, g)| {
                json!({
                    "name": n,
                    "slug": review::slug(n),
                    "group": s.group,
                    "scenario": s.name,
                    "about": s.about,
                    "label": r.label,
                    "expect": r.expect.word(),
                    "guess": r.guess,
                    "grade": g,
                    "status": status_of(v),
                    "said": said(v),
                    "fillet_ms": f(v, "t_fillet_ms"),
                    "mesh_ms": f(v, "t_mesh_ms"),
                    "triangles": v.get("triangles"),
                    "kinds": kinds_said(v),
                    "why": v.get("why"),
                    "approx": v.get("approx"),
                })
            })
            .collect();
        review::write_index(
            &at,
            &json!({"cases": list, "elapsed_s": elapsed, "deflection": DEFLECTION}),
        );
        eprintln!("fillet review: {}", at.join("index.html").display());
    }
    let cases_json: BTreeMap<String, Value> = rows
        .iter()
        .map(|(n, _, r, v, g)| {
            let mut v = v.clone();
            v["grade"] = json!(g);
            v["expect"] = json!(r.expect.word());
            (n.clone(), v)
        })
        .collect();
    std::fs::write(
        dir.join("fillet-matrix.json"),
        serde_json::to_string_pretty(&json!({"cases": cases_json})).expect("json"),
    )
    .expect("the json");
    eprintln!(
        "fillet matrix: {} ok, {} approx, {} todo, {} wrong, {} harness; target/fillet-matrix.md",
        count("ok"),
        count("approx"),
        count("todo"),
        count("wrong"),
        count("harness")
    );
    for b in &better {
        eprintln!("better: {b}");
    }
    for n in &new {
        eprintln!("new: {n}");
    }
    if std::env::var("FILLET_ACCEPT").is_ok() {
        // only what a run held: a filtered run keeps the rest as accepted
        let mut keep = baseline.clone();
        for (n, v) in &cases_json {
            let mut short = json!({
                "status": v.get("status"),
                "grade": v.get("grade"),
            });
            for k in ["volume", "area", "faces"] {
                if let Some(x) = v.get(k) {
                    short[k] = x.clone();
                }
            }
            let drawn = drawing_of(v);
            for k in ["mesh_open", "mesh_flat"] {
                if let Some(x) = drawn.get(k) {
                    short[k] = x.clone();
                }
            }
            keep.insert(n.clone(), short);
        }
        std::fs::write(
            baseline_path(),
            serde_json::to_string_pretty(&json!({"cases": keep})).expect("json") + "\n",
        )
        .expect("the baseline");
        eprintln!("accepted: {} cases", cases_json.len());
        return;
    }
    assert!(
        worse.is_empty(),
        "{} case(s) did worse than the baseline:\n{}",
        worse.len(),
        worse.join("\n")
    );
}

fn distinct_words(v: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for w in v {
        if !out.contains(w) {
            out.push(w.clone());
        }
    }
    out
}
