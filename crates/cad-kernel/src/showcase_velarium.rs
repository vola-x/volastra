//! The Velarium showcase: one part of surface bodies in rows, each case built from
//! features as the app builds them (planes, sketches, a 3D sketch, walls
//! Surface-Extruded from them, a revolve or a solid to cut), then filled or joined
//! by a surface Velarium solves: Velar, Loft or Boundary. Opened by
//! `file.velarium_showcase`. The app's engine only: the mock kernel
//! builds no surfaces.
//!
//! Each case stands in a cell of its own, the rows running back along -Y, the
//! cases of a row along +X; its surface is named in the Outliner and its feature
//! in the tree, its walls `<name> walls`. Walls are matte grey, what Velarium made
//! red gloss, so Render tells them apart; Zebra shows how they meet. The sketches
//! are left free, not dimensioned, so a curve dragged shows its surface solved
//! again. A case that does not build is noted and the next built: the part opens
//! with every case Velarium can make, and the problem names those it could not.
//!
//! 1. Fills, a Velar inside one loop: a pillow on three walls, their corners
//!    rounded, through a point; a star's cushion, its points and the corners
//!    between them rounded; a tent held up by two points; a
//!    bubble in an ellipse met in curvature, blown to one side; a crater, a
//!    hexagon cut out of a dome and filled tangent through a point pushed in; a
//!    cube's corner cut off by an angled plane, its facet deleted and filled
//!    tangent to the three sides; a pringle in a 3D sketch's rim; a saddle in a
//!    skew quad pushed up through a point.
//! 2. Strips, a Velar join across two open chains: an arch over two walls;
//!    the arch held to two guides of different heights; held to one that leans;
//!    two waves of different lengths in curvature; a wing's leading edge, a
//!    tight round, faired to a rounder slot ahead of it in curvature; an S of two
//!    arcs bent opposite ways, its two ends' tensions apart; a cove twisting from
//!    a floor up into a slanting wall; a fan from a short wall to a long arc.
//! 3. Rings, a Velar join across two closed chains: a wing root's fairing; a
//!    duct from a rounded rectangle to a circle; a square to one turned 45°; an
//!    S-duct from an ellipse to a circle off to one side; two ellipses crossed;
//!    a star to a circle; a branch pipe, a hole cut in a pipe by a cylinder
//!    deleted after, joined tangent to a smaller pipe above; the duct held to a
//!    guide.
//! 4. Lofts, Velarium's: a bulb through a circle, a rounded square and a
//!    smaller circle; from one tube to another through a wavy section, tangent
//!    to both; a twisted vase through five turned squares; an elbow through two
//!    circles on planes at 30° and 60°, tangent to a pipe at each end; a star
//!    through a circle to the star turned; a shell through three open arcs; a
//!    horn through growing circles on planes turned further and further about
//!    one hinge, curling over.
//! 5. Boundaries, Velarium's: a bonnet, a network of three curves each way; a
//!    sphere's octant in three quarter circles; a wave sheet through four
//!    waves; a ridge between two walls through a wavy curve, tangent to both; a
//!    hyperbolic paraboloid in a 3D sketch's skew quad, two curves each way.
//! 6. Objects: a bottle, lofted to its neck, its base a Velar pushed up into a
//!    punt, the three knitted into one surface; a clam, a Velar over a 3D
//!    sketch's wavy rim and one under it, knitted into a solid.

use super::{Builder, Dress, Frame, ShowcaseError, Step, fail, text};
use crate::KernelClient;
use cad_brand::app;
use cad_core::document::{DocumentState, OriginPlane};
use cad_core::ids::{ElementName, ObjectName};
use cad_protocol::methods::{feature, sketch};
use cad_protocol::sketch::{Geometry, Point2, SketchOp, SpaceShape};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::showcase::Meets as C;

/// The document's label, and so its tab's.
pub const LABEL: &str = "Velarium Showcase";

/// How far apart the cases stand: along a row (X), and from one row to the
/// next (back along -Y).
const CELL: [f64; 2] = [210.0, 230.0];

/// A Velar's ends' tensions, each 1: a circular arc.
const ARCS: [f64; 2] = [1.0, 1.0];

/// What Velarium made, and what it was made against.
const MADE_LOOK: Dress = ("Aluminium", Some("Gloss Paint"));
const WALL_LOOK: Dress = ("Aluminium", Some("Matte Paint"));

/// Builds the showcase in a new document and returns its tree.
pub async fn build(k: &KernelClient) -> Result<DocumentState, ShowcaseError> {
    let hello = k.hello().await.map_err(|e| fail(None, "the start", e))?;
    if !hello
        .capabilities
        .iter()
        .any(|c| c == sketch::SPACE_CAPABILITY)
    {
        return Err(ShowcaseError {
            doc: None,
            step: "the start",
            message: concat!(
                "it needs ",
                app!(),
                "'s engine, whose 3D sketches it draws in"
            )
            .into(),
        });
    }
    let info = k
        .doc_new(LABEL, true)
        .await
        .map_err(|e| fail(None, "New Part", e))?;
    let doc = info.id;
    let mut b = Builder {
        k,
        doc,
        part: ObjectName::from(""),
        step: "New Part",
        all: true,
    };
    let made = Rows::new(&mut b).run().await;
    made.map_err(|message| ShowcaseError {
        doc: Some(doc),
        step: b.step,
        message,
    })?;
    k.doc_tree(doc)
        .await
        .map_err(|e| fail(Some(doc), "the tree", e))
}

type P = [f64; 3];

/// A curve as drawn, in the cell's coordinates (mm, the cell's origin at
/// 0, 0, 0), on whatever plane its sketch is on: put in the world by the cell
/// and into the sketch's coordinates by its plane.
#[derive(Clone, Debug)]
enum W {
    Line(P, P),
    /// Construction: a revolve's axis, a plane's hinge.
    Axis(P, P),
    /// From the first point through the second to the third.
    Arc(P, P, P),
    Circle(P, f64),
    /// Its centre, its major axis (a vector as long as the major radius),
    /// its minor radius.
    Ellipse(P, P, f64),
    /// A clamped cubic (or less, when fewer) on these control points.
    Spline(Vec<P>),
    Point(P),
}

impl W {
    fn moved(&self, by: P) -> W {
        let m = |p: &P| plus(*p, by);
        match self {
            W::Line(a, b) => W::Line(m(a), m(b)),
            W::Axis(a, b) => W::Axis(m(a), m(b)),
            W::Arc(a, b, c) => W::Arc(m(a), m(b), m(c)),
            W::Circle(c, r) => W::Circle(m(c), *r),
            W::Ellipse(c, major, minor) => W::Ellipse(m(c), *major, *minor),
            W::Spline(poles) => W::Spline(poles.iter().map(m).collect()),
            W::Point(p) => W::Point(m(p)),
        }
    }

    /// As the sketch on `frame` holds it.
    fn drawn(&self, frame: &Frame) -> SketchOp {
        let l = |p: &P| frame.local3(*p);
        let geometry = match self {
            W::Line(a, b) | W::Axis(a, b) => Geometry::Line {
                start: l(a),
                end: l(b),
            },
            W::Arc(a, m, b) => arc_through(l(a), l(m), l(b)),
            W::Circle(c, r) => Geometry::Circle {
                center: l(c),
                radius: *r,
            },
            W::Ellipse(c, major, minor) => {
                let (o, e) = (l(c), l(&plus(*c, *major)));
                Geometry::Ellipse {
                    center: o,
                    major_radius: length(*major),
                    minor_radius: *minor,
                    angle: (e[1] - o[1]).atan2(e[0] - o[0]),
                }
            }
            W::Spline(poles) => {
                let (knots, multiplicities, degree) = clamped(poles.len());
                Geometry::BSpline {
                    poles: poles.iter().map(l).collect(),
                    weights: vec![],
                    knots,
                    multiplicities,
                    degree,
                    periodic: false,
                }
            }
            W::Point(p) => Geometry::Point { at: l(p) },
        };
        SketchOp::AddGeometry {
            geometry,
            construction: matches!(self, W::Axis(..)),
        }
    }

    /// As a 3D sketch holds it: lines, splines and points.
    fn in_space(&self) -> SketchOp {
        let shape = match self {
            W::Line(a, b) => SpaceShape::Line { start: *a, end: *b },
            W::Spline(poles) => {
                let (knots, multiplicities, degree) = clamped(poles.len());
                SpaceShape::BSpline {
                    poles: poles.clone(),
                    weights: vec![],
                    knots,
                    multiplicities,
                    degree,
                }
            }
            W::Point(p) => SpaceShape::Point { at: *p },
            other => unreachable!("a 3D sketch here holds lines, splines and points: {other:?}"),
        };
        SketchOp::AddSpace {
            shape,
            construction: false,
        }
    }
}

/// The circle's arc from `a` through `m` to `b`, counter-clockwise as the
/// protocol has it, whichever way the three run.
fn arc_through(a: Point2, m: Point2, b: Point2) -> Geometry {
    let sq = |p: Point2| p[0] * p[0] + p[1] * p[1];
    let d = 2.0 * (a[0] * (m[1] - b[1]) + m[0] * (b[1] - a[1]) + b[0] * (a[1] - m[1]));
    let cx = (sq(a) * (m[1] - b[1]) + sq(m) * (b[1] - a[1]) + sq(b) * (a[1] - m[1])) / d;
    let cy = (sq(a) * (b[0] - m[0]) + sq(m) * (a[0] - b[0]) + sq(b) * (m[0] - a[0])) / d;
    let angle = |p: Point2| (p[1] - cy).atan2(p[0] - cx);
    let (ta, tm, tb) = (angle(a), angle(m), angle(b));
    let ccw = |from: f64, to: f64| (to - from).rem_euclid(TAU);
    let (start, end) = if ccw(ta, tm) < ccw(ta, tb) {
        (ta, tb)
    } else {
        (tb, ta)
    };
    Geometry::Arc {
        center: [cx, cy],
        radius: ((a[0] - cx).powi(2) + (a[1] - cy).powi(2)).sqrt(),
        start_angle: start,
        end_angle: start + ccw(start, end),
    }
}

/// A clamped B-spline's knots, multiplicities and degree on `n` poles,
/// evenly spaced.
fn clamped(n: usize) -> (Vec<f64>, Vec<u32>, u32) {
    let degree = (n - 1).min(3);
    let inner = n - degree - 1;
    let mut knots = vec![0.0];
    let mut mults = vec![degree as u32 + 1];
    for i in 0..inner {
        knots.push((i + 1) as f64 / (inner + 1) as f64);
        mults.push(1);
    }
    knots.push(1.0);
    mults.push(degree as u32 + 1);
    (knots, mults, degree as u32)
}

/// A clamped spline's value at `t` (0 to 1) on control values `c`, its
/// knots as [`clamped`] lays them (de Boor's).
fn spline_value(c: &[f64], t: f64) -> f64 {
    let (knots, mults, p) = clamped(c.len());
    let p = p as usize;
    let u: Vec<f64> = knots
        .iter()
        .zip(&mults)
        .flat_map(|(k, m)| std::iter::repeat_n(*k, *m as usize))
        .collect();
    let n = c.len() - 1;
    let mut k = p;
    while k < n && u[k + 1] <= t {
        k += 1;
    }
    let mut d: Vec<f64> = (0..=p).map(|j| c[j + k - p]).collect();
    for r in 1..=p {
        for j in (r..=p).rev() {
            let i = j + k - p;
            let den = u[i + p - r + 1] - u[i];
            let a = if den == 0.0 { 0.0 } else { (t - u[i]) / den };
            d[j] = (1.0 - a) * d[j - 1] + a * d[j];
        }
    }
    d[p]
}

fn plus(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn minus(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scaled(a: P, s: f64) -> P {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: P) -> f64 {
    dot(a, a).sqrt()
}

/// Whether a point (in a cell's coordinates) is in the cell.
fn in_cell(p: &P) -> bool {
    p[0].abs() < CELL[0] / 2.0 && p[1].abs() < CELL[1] / 2.0
}

/// Close enough for points read from a tessellation (f32s, a part some
/// metres across).
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

fn deg(d: f64) -> f64 {
    d.to_radians()
}

// ------------------------------------------------------------ what is drawn

/// A closed polygon through `corners` at height `z`.
fn polygon(corners: &[[f64; 2]], z: f64) -> Vec<W> {
    (0..corners.len())
        .map(|i| {
            let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
            W::Line([a[0], a[1], z], [b[0], b[1], z])
        })
        .collect()
}

/// A closed polygon through `corners` at height `z`, each corner rounded
/// `r`: a fillet's arc where its sides meet, the sides tangent to it.
fn rounded_polygon(corners: &[[f64; 2]], r: f64, z: f64) -> Vec<W> {
    let n = corners.len();
    let unit = |a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy);
        [dx / l, dy / l]
    };
    // each corner's arc: where it leaves the side before, its middle, where
    // it meets the side after
    let arcs: Vec<[P; 3]> = (0..n)
        .map(|i| {
            let p = corners[i];
            let u = unit(p, corners[(i + n - 1) % n]);
            let w = unit(p, corners[(i + 1) % n]);
            let half = (u[0] * w[0] + u[1] * w[1]).clamp(-1.0, 1.0).acos() / 2.0;
            let (along, out) = (r / half.tan(), r / half.sin());
            let b = unit([0.0, 0.0], [u[0] + w[0], u[1] + w[1]]);
            let c = [p[0] + b[0] * out, p[1] + b[1] * out];
            [
                [p[0] + u[0] * along, p[1] + u[1] * along, z],
                [c[0] - b[0] * r, c[1] - b[1] * r, z],
                [p[0] + w[0] * along, p[1] + w[1] * along, z],
            ]
        })
        .collect();
    let mut out = vec![];
    for i in 0..n {
        let [a, m, b] = arcs[i];
        out.push(W::Arc(a, m, b));
        out.push(W::Line(b, arcs[(i + 1) % n][0]));
    }
    out
}

/// A star's corners: `n` points `outer` from its centre, `inner` between,
/// the first at `turn` degrees.
fn star(n: usize, outer: f64, inner: f64, turn: f64) -> Vec<[f64; 2]> {
    (0..2 * n)
        .map(|i| {
            let r = if i % 2 == 0 { outer } else { inner };
            let a = deg(turn) + PI * i as f64 / n as f64;
            [r * a.cos(), r * a.sin()]
        })
        .collect()
}

/// A rectangle `w` by `h` with corners rounded `r`, about `c`, turned `turn`
/// degrees, at height `z`: four lines and four arcs.
fn rounded(c: [f64; 2], w: f64, h: f64, r: f64, turn: f64, z: f64) -> Vec<W> {
    let (s, co) = deg(turn).sin_cos();
    let at = |x: f64, y: f64| [c[0] + x * co - y * s, c[1] + x * s + y * co, z];
    let (x, y) = (w / 2.0, h / 2.0);
    let corner = |cx: f64, cy: f64, from: f64| {
        let p = |a: f64| at(cx + r * a.cos(), cy + r * a.sin());
        W::Arc(p(from), p(from + PI / 4.0), p(from + FRAC_PI_2))
    };
    vec![
        W::Line(at(-x + r, -y), at(x - r, -y)),
        corner(x - r, -y + r, -FRAC_PI_2),
        W::Line(at(x, -y + r), at(x, y - r)),
        corner(x - r, y - r, 0.0),
        W::Line(at(x - r, y), at(-x + r, y)),
        corner(-x + r, y - r, FRAC_PI_2),
        W::Line(at(-x, y - r), at(-x, -y + r)),
        corner(-x + r, -y + r, PI),
    ]
}

fn circle(c: [f64; 2], r: f64, z: f64) -> W {
    W::Circle([c[0], c[1], z], r)
}

/// An ellipse, its major axis `a` turned `turn` degrees from X.
fn ellipse(c: [f64; 2], a: f64, b: f64, turn: f64, z: f64) -> W {
    let (s, co) = deg(turn).sin_cos();
    W::Ellipse([c[0], c[1], z], [a * co, a * s, 0.0], b)
}

/// An arc of a circle about `c` from angle `from` to `to` (degrees, either
/// way round) at height `z`.
fn arc(c: [f64; 2], r: f64, from: f64, to: f64, z: f64) -> W {
    let p = |a: f64| [c[0] + r * deg(a).cos(), c[1] + r * deg(a).sin(), z];
    W::Arc(p(from), p((from + to) / 2.0), p(to))
}

/// A closed curve `at(t)`, t from 0 to 2π, as a spline on `n` spans' worth
/// of control points on it, smooth where it closes: its first and last legs
/// along the curve's tangent there, a third of a span long as a uniform
/// B-spline's are.
fn closed_spline(n: usize, at: impl Fn(f64) -> P) -> W {
    let span = TAU / n as f64;
    let mut poles: Vec<P> = (0..=n).map(|i| at(span * i as f64)).collect();
    let tangent = scaled(minus(at(1e-4), at(-1e-4)), span / 3.0 / 2e-4);
    poles[1] = plus(poles[0], tangent);
    poles[n - 1] = minus(poles[0], tangent);
    W::Spline(poles)
}

fn spline(points: &[[f64; 2]], z: f64) -> W {
    W::Spline(points.iter().map(|p| [p[0], p[1], z]).collect())
}

/// An open U: two straight sides `half` from the X axis, from `back` to a
/// round front of radius `half` reaching `front`.
fn u_chain(front: f64, back: f64, half: f64, z: f64) -> Vec<W> {
    let c = front + half;
    vec![
        W::Line([back, half, z], [c, half, z]),
        arc([c, 0.0], half, 90.0, 270.0, z),
        W::Line([c, -half, z], [back, -half, z]),
    ]
}

/// A thin wing section: a round nose `le` of radius `r_le`, a round tail `te`
/// of radius `r_te`, straight sides tangent to both.
fn airfoil(le: [f64; 2], r_le: f64, te: [f64; 2], r_te: f64, z: f64) -> Vec<W> {
    let (dx, dy) = (te[0] - le[0], te[1] - le[1]);
    let base = dy.atan2(dx);
    let phi = ((r_le - r_te) / dx.hypot(dy)).acos();
    let on = |c: [f64; 2], r: f64, a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin(), z];
    let (top, bottom) = (base + phi, base - phi);
    let mid = |a: f64, b: f64| (a + b) / 2.0;
    vec![
        W::Line(on(te, r_te, top), on(le, r_le, top)),
        W::Arc(
            on(le, r_le, top),
            on(le, r_le, mid(top, bottom + TAU)),
            on(le, r_le, bottom + TAU),
        ),
        W::Line(on(le, r_le, bottom), on(te, r_te, bottom)),
        W::Arc(
            on(te, r_te, bottom),
            on(te, r_te, mid(bottom, top)),
            on(te, r_te, top),
        ),
    ]
}

// ------------------------------------------------------------- the builder

/// The showcase's builder: the cell it builds in, the bodies it knows and
/// what it names each body.
struct Rows<'b, 'a> {
    b: &'b mut Builder<'a>,
    at: P,
    known: Vec<ObjectName>,
    names: Vec<(ObjectName, String, Dress)>,
    /// The cases that did not build, each with why: the rest are built.
    failed: Vec<String>,
}

/// Builds a case in its cell; one that fails is noted and the next built,
/// so a part of many cases shows every one Velarium can make and says
/// which it cannot.
macro_rules! case {
    ($rows:ident, $row:expr, $column:expr, $build:expr) => {{
        $rows.cell($row, $column);
        if let Err(e) = $build.await {
            $rows.failed.push(format!("{}: {e}", $rows.b.step));
            $rows.known = $rows.b.body_ids().await?;
        }
    }};
}

impl<'b, 'a> Rows<'b, 'a> {
    fn new(b: &'b mut Builder<'a>) -> Self {
        Self {
            b,
            at: [0.0; 3],
            known: vec![],
            names: vec![],
            failed: vec![],
        }
    }

    async fn run(mut self) -> Step<()> {
        let tree = self.b.k.doc_tree(self.b.doc).await.map_err(text)?;
        self.b.part = tree
            .part
            .as_ref()
            .map(|p| p.name.clone())
            .ok_or("the new document has no part")?;

        // 1. fills
        case!(self, 0, 0, self.pillow());
        case!(self, 0, 1, self.star_cushion());
        case!(self, 0, 2, self.tent());
        case!(self, 0, 3, self.bubble());
        case!(self, 0, 4, self.crater());
        case!(self, 0, 5, self.cube_corner());
        case!(self, 0, 6, self.pringle());
        case!(self, 0, 7, self.saddle());
        // 2. strips
        case!(self, 1, 0, self.arch());
        case!(self, 1, 1, self.two_guide_arch());
        case!(self, 1, 2, self.leaning_arch());
        case!(self, 1, 3, self.waves());
        case!(self, 1, 4, self.leading_edge());
        case!(self, 1, 5, self.s_bend());
        case!(self, 1, 6, self.cove());
        case!(self, 1, 7, self.fan());
        // 3. rings
        case!(self, 2, 0, self.wing_root());
        case!(self, 2, 1, self.duct(None));
        case!(self, 2, 2, self.twisted_square());
        case!(self, 2, 3, self.s_duct());
        case!(self, 2, 4, self.crossed_ellipses());
        case!(self, 2, 5, self.star_to_circle());
        case!(self, 2, 6, self.branch_pipe());
        case!(self, 2, 7, self.duct(Some("Guided Duct")));
        // 4. lofts
        case!(self, 3, 0, self.bulb());
        case!(self, 3, 1, self.wavy_section());
        case!(self, 3, 2, self.twisted_vase());
        case!(self, 3, 3, self.elbow());
        case!(self, 3, 4, self.star_twist());
        case!(self, 3, 5, self.shell());
        case!(self, 3, 6, self.horn());
        // 5. boundaries
        case!(self, 4, 0, self.bonnet());
        case!(self, 4, 1, self.octant());
        case!(self, 4, 2, self.wave_sheet());
        case!(self, 4, 3, self.ridge());
        case!(self, 4, 4, self.hypar());
        // 6. objects
        case!(self, 5, 0, self.bottle());
        case!(self, 5, 1, self.clam());
        // 7. holes in known surfaces, filled back as those surfaces
        case!(
            self,
            6,
            0,
            self.pipe_window(C::Tangent, "Pipe Window", false)
        );
        case!(
            self,
            6,
            1,
            self.pipe_window(C::Contact, "Pipe Window in Contact", false)
        );
        case!(
            self,
            6,
            2,
            self.pipe_window(C::Tangent, "Split Window", true)
        );
        case!(self, 6, 3, self.cone_window());
        case!(self, 6, 4, self.dome_window(false));
        case!(self, 6, 5, self.dome_window(true));

        self.b.step = "naming the bodies";
        let names: Vec<(ObjectName, &str, Dress)> = self
            .names
            .iter()
            .map(|(id, label, look)| (id.clone(), label.as_str(), *look))
            .collect();
        self.b.dress(&names).await?;
        match self.failed.is_empty() {
            true => Ok(()),
            false => {
                self.b.step = "some of its cases";
                Err(self.failed.join("; "))
            }
        }
    }

    fn cell(&mut self, row: usize, column: usize) {
        self.at = [column as f64 * CELL[0], -(row as f64) * CELL[1], 0.0];
    }

    /// The cell's point in the world.
    fn world(&self, p: P) -> P {
        plus(p, self.at)
    }

    /// A plane parallel to `to` through `at` along its normal's axis, in the
    /// cell's coordinates (x for the Right Plane, y for Front, z for Top).
    async fn plane(&mut self, to: OriginPlane, at: f64) -> Step<ObjectName> {
        let base = self.b.origin_plane(|o| o.plane(to).clone()).await?;
        let axis = match to {
            OriginPlane::Right => 0,
            OriginPlane::Front => 1,
            OriginPlane::Top => 2,
        };
        let normal = to.frame()[3];
        let made = self
            .b
            .offset_plane(&base, (at + self.at[axis]) / normal[axis])
            .await?;
        Ok(made)
    }

    /// A sketch of `curves` on a plane parallel to `to` through `at` (the
    /// Top Plane itself at 0), and its plane.
    async fn draw(
        &mut self,
        to: OriginPlane,
        at: f64,
        curves: &[W],
    ) -> Step<(ObjectName, Frame, ObjectName)> {
        let plane = if to == OriginPlane::Top && at == 0.0 {
            self.b.origin_plane(|o| o.xy_plane.clone()).await?
        } else {
            self.plane(to, at).await?
        };
        let (s, frame) = self.draw_on(&plane, curves).await?;
        Ok((s, frame, plane))
    }

    /// A sketch of `curves` on `plane`.
    async fn draw_on(&mut self, plane: &ObjectName, curves: &[W]) -> Step<(ObjectName, Frame)> {
        let (s, frame) = self.b.sketch_on_ref_plane(plane).await?;
        let ops = curves
            .iter()
            .map(|w| w.moved(self.at).drawn(&frame))
            .collect();
        self.b.apply(&s, "Draw", ops).await?;
        Ok((s, frame))
    }

    /// A 3D sketch of `curves`.
    async fn space(&mut self, curves: &[W]) -> Step<ObjectName> {
        let s = self
            .b
            .k
            .sketch_create(sketch::CreateParams {
                doc: self.b.doc,
                support: sketch::SketchSupport::Space,
                label: None,
            })
            .await
            .map_err(text)?
            .sketch;
        let ops = curves.iter().map(|w| w.moved(self.at).in_space()).collect();
        self.b.apply(&s, "Draw", ops).await?;
        Ok(s)
    }

    /// A sketch's curves Surface-Extruded `length` toward `toward`: walls, a
    /// body of their own; its id.
    async fn walls(
        &mut self,
        s: &ObjectName,
        frame: &Frame,
        toward: P,
        length: f64,
    ) -> Step<ObjectName> {
        self.b
            .call(
                crate::showcase::extrude_call(
                    s,
                    &[],
                    feature::Operation::Add,
                    crate::showcase::Ends::Blind(frame.toward(toward, length)),
                )
                .with_choice("result", "surface"),
            )
            .await?;
        self.made().await
    }

    /// Walls under (`length` negative) or over a sketch on a plane parallel
    /// to the Top Plane at `z`.
    async fn walls_at(&mut self, z: f64, curves: &[W], length: f64) -> Step<ObjectName> {
        let (s, frame, _) = self.draw(OriginPlane::Top, z, curves).await?;
        self.walls(&s, &frame, [0.0, 0.0, length.signum()], length.abs())
            .await
    }

    /// The body the last feature made.
    async fn made(&mut self) -> Step<ObjectName> {
        self.b.new_body(&mut self.known).await
    }

    /// The edges of `body` all of whose points (in the cell's coordinates)
    /// pass `keep`.
    async fn edges(
        &self,
        body: &ObjectName,
        keep: impl Fn(&[P]) -> bool,
    ) -> Step<Vec<feature::ElementRef>> {
        let object = self.b.body(body).await?;
        let at = self.at;
        // a body's object is the part as its feature leaves it, every case
        // before it with it: those in other cells are not looked at
        self.b
            .edges_in(&object, |points| {
                let local: Vec<P> = points.iter().map(|p| minus(*p, at)).collect();
                local.iter().all(in_cell) && keep(&local)
            })
            .await
    }

    /// The edges of `body` at height `z`.
    async fn rim(&self, body: &ObjectName, z: f64) -> Step<Vec<feature::ElementRef>> {
        self.edges(body, |p| p.iter().all(|q| close(q[2], z))).await
    }

    /// A Velar through `rows` (and `guides`), the body it made.
    async fn velar(
        &mut self,
        rows: Vec<(feature::ElementRef, C)>,
        guides: Vec<feature::ElementRef>,
        tensions: Option<[f64; 2]>,
    ) -> Step<(ObjectName, ObjectName)> {
        let made = self
            .b
            .call({
                let c = crate::showcase::velar_rows_call(&rows, &guides);
                match tensions {
                    Some([start, end]) => c
                        .with_param("start_tension", start)
                        .with_param("end_tension", end),
                    None => c,
                }
            })
            .await?;
        Ok((made.feature, self.made().await?))
    }

    /// A surface Loft through `profiles`, solved by Velarium.
    async fn loft(&mut self, profiles: Vec<feature::PickRef>) -> Step<(ObjectName, ObjectName)> {
        let made = self
            .b
            .call(crate::showcase::loft_call(&profiles).with_choice("result", "surface"))
            .await?;
        Ok((made.feature, self.made().await?))
    }

    /// A Boundary through `first` (and across them `second`), solved by
    /// Velarium.
    async fn boundary(
        &mut self,
        first: Vec<feature::PickRef>,
        second: Vec<feature::PickRef>,
    ) -> Step<(ObjectName, ObjectName)> {
        let made = self
            .b
            .call(crate::showcase::boundary_call(&first, &second))
            .await?;
        Ok((made.feature, self.made().await?))
    }

    /// Names a case: its feature in the tree, its surface and its walls in
    /// the Outliner.
    async fn name(
        &mut self,
        (feature, body): &(ObjectName, ObjectName),
        label: &str,
        walls: &[&ObjectName],
    ) -> Step<()> {
        self.b
            .k
            .object_set_label(self.b.doc, feature, label)
            .await
            .map_err(text)?;
        self.names.push((body.clone(), label.to_owned(), MADE_LOOK));
        for (i, w) in walls.iter().enumerate() {
            let label = match walls.len() {
                1 => format!("{label} walls"),
                _ => format!("{label} walls {}", i + 1),
            };
            self.names.push(((*w).clone(), label, WALL_LOOK));
        }
        Ok(())
    }

    /// A point to pass through, in a sketch on a plane parallel to the Top
    /// Plane at its height.
    async fn point_at(&mut self, p: P) -> Step<feature::ElementRef> {
        let (s, _, _) = self.draw(OriginPlane::Top, p[2], &[W::Point(p)]).await?;
        Ok(sketch_point(&s, 0))
    }

    // ------------------------------------------------------------ 1. fills

    /// Three walls, their corners rounded, filled tangent to them through a
    /// point above the middle.
    async fn pillow(&mut self) -> Step<()> {
        self.b.step = "the pillow";
        let corners: Vec<[f64; 2]> = (0..3)
            .map(|i| {
                let a = deg(90.0 + 120.0 * i as f64);
                [62.0 * a.cos(), 62.0 * a.sin()]
            })
            .collect();
        let walls = self
            .walls_at(0.0, &rounded_polygon(&corners, 12.0, 0.0), -25.0)
            .await?;
        let top = self.point_at([0.0, 0.0, 34.0]).await?;
        let rows = tangent(self.rim(&walls, 0.0).await?, C::Tangent);
        let made = self.velar(rows, vec![top], None).await?;
        self.name(&made, "Pillow", &[&walls]).await
    }

    /// A five-pointed star's walls, its points and the corners between them
    /// rounded, filled tangent through a point.
    async fn star_cushion(&mut self) -> Step<()> {
        self.b.step = "the star's cushion";
        let walls = self
            .walls_at(
                0.0,
                &rounded_polygon(&star(5, 66.0, 30.0, 90.0), 8.0, 0.0),
                -20.0,
            )
            .await?;
        let top = self.point_at([0.0, 0.0, 20.0]).await?;
        let rows = tangent(self.rim(&walls, 0.0).await?, C::Tangent);
        let made = self.velar(rows, vec![top], None).await?;
        self.name(&made, "Star Cushion", &[&walls]).await
    }

    /// A rounded rectangle's walls, filled tangent through two points of
    /// different heights: a tent on two poles.
    async fn tent(&mut self) -> Step<()> {
        self.b.step = "the tent";
        let walls = self
            .walls_at(
                0.0,
                &rounded([0.0, 0.0], 140.0, 76.0, 10.0, 0.0, 0.0),
                -20.0,
            )
            .await?;
        let (poles, _, _) = self
            .draw(
                OriginPlane::Front,
                0.0,
                &[W::Point([-38.0, 0.0, 38.0]), W::Point([36.0, 0.0, 22.0])],
            )
            .await?;
        let rows = tangent(self.rim(&walls, 0.0).await?, C::Tangent);
        let made = self
            .velar(
                rows,
                vec![sketch_point(&poles, 0), sketch_point(&poles, 1)],
                None,
            )
            .await?;
        self.name(&made, "Tent", &[&walls]).await
    }

    /// An ellipse's walls, filled in curvature through a point off to one
    /// side: a bubble blown sideways.
    async fn bubble(&mut self) -> Step<()> {
        self.b.step = "the bubble";
        let walls = self
            .walls_at(0.0, &[ellipse([0.0, 0.0], 70.0, 40.0, 0.0, 0.0)], -20.0)
            .await?;
        let top = self.point_at([26.0, 10.0, 30.0]).await?;
        let rows = tangent(self.rim(&walls, 0.0).await?, C::Curvature);
        let made = self.velar(rows, vec![top], None).await?;
        self.name(&made, "Bubble", &[&walls]).await
    }

    /// A dome (a Surface-Revolve of a quarter circle) with a hexagon cut out
    /// of its top, filled tangent to it through a point pushed in: a crater.
    async fn crater(&mut self) -> Step<()> {
        self.b.step = "the crater's dome";
        let r = 60.0;
        let (dome, front) = self.dome(r).await?;
        self.b.step = "the crater's hole";
        let hexagon: Vec<[f64; 2]> = (0..6)
            .map(|i| {
                let a = deg(60.0 * i as f64);
                [32.0 * a.cos(), 32.0 * a.sin()]
            })
            .collect();
        let (cutter, _, _) = self
            .draw(OriginPlane::Top, 0.0, &polygon(&hexagon, 0.0))
            .await?;
        let dome = self.cut(&dome, &cutter, &[[0.0, 0.0, r]]).await?;
        self.b.step = "the crater";
        let (inside, _) = self.draw_on(&front, &[W::Point([0.0, 0.0, 26.0])]).await?;
        let hole = self
            .edges(&dome, |p| {
                p.iter().all(|q| q[0].hypot(q[1]) < 32.5 && q[2] > r * 0.7)
            })
            .await?;
        let made = self
            .velar(
                tangent(hole, C::Tangent),
                vec![sketch_point(&inside, 0)],
                None,
            )
            .await?;
        self.name(&made, "Crater", &[&dome]).await
    }

    /// A dome of radius `r` about the Z axis, a Surface-Revolve of a quarter
    /// circle on the Front Plane: its body, and that plane.
    async fn dome(&mut self, r: f64) -> Step<(ObjectName, ObjectName)> {
        let (s, _, front) = self
            .draw(
                OriginPlane::Front,
                0.0,
                &[
                    W::Arc(
                        [r, 0.0, 0.0],
                        [r * deg(45.0).cos(), 0.0, r * deg(45.0).sin()],
                        [0.0, 0.0, r],
                    ),
                    W::Axis([0.0, 0.0, -5.0], [0.0, 0.0, r + 5.0]),
                ],
            )
            .await?;
        self.b
            .call(crate::showcase::revolve_call(s, "Geo1").with_choice("result", "surface"))
            .await?;
        Ok((self.made().await?, front))
    }

    /// Cut (Standard) of `body` by `tool` (an object: a sketch, a plane, a
    /// surface body), the pieces at `delete` (in the cell) deleted: the piece
    /// kept, by its id.
    async fn cut(
        &mut self,
        body: &ObjectName,
        tool: &ObjectName,
        delete: &[P],
    ) -> Step<ObjectName> {
        let name = self.b.body(body).await?;
        self.b
            .call(
                feature::ToolCall::of(&cad_tools::CUT)
                    .with_choice("mode", "standard")
                    .with_picks("tool", [feature::PickRef::whole(tool.clone())])
                    .with_picks("bodies", [feature::PickRef::whole(name)])
                    .with_picks(
                        "pieces",
                        delete.iter().map(|p| feature::PickRef {
                            at: Some(self.world(*p)),
                            ..feature::PickRef::of(ObjectName(String::new()), "Piece")
                        }),
                    ),
            )
            .await?;
        let now = self.b.body_ids().await?;
        let fresh: Vec<_> = now
            .iter()
            .filter(|b| !self.known.contains(b))
            .cloned()
            .collect();
        let kept = if now.contains(body) {
            body.clone()
        } else {
            match <[_; 1]>::try_from(fresh) {
                Ok([b]) => b,
                Err(other) => {
                    return Err(format!("expected one piece kept, found {}", other.len()));
                }
            }
        };
        self.known = now;
        Ok(kept)
    }

    /// A cube with its top corner cut off by a plane at the angle that makes
    /// the facet even, the facet deleted and filled tangent to the cube's
    /// three sides: a corner rounded as no fillet rounds it.
    async fn cube_corner(&mut self) -> Step<()> {
        self.b.step = "the cube";
        let h = 35.0;
        let (s, _, _) = self
            .draw(
                OriginPlane::Top,
                0.0,
                &polygon(&[[-h, -h], [h, -h], [h, h], [-h, h]], 0.0),
            )
            .await?;
        self.b
            .extrude_apart(&s, crate::showcase::Ends::Blind(2.0 * h))
            .await?;
        let cube = self.made().await?;
        self.b.step = "the cube's corner plane";
        // the corner the view starts looking at (+X, -Y), a third of the way
        // down each edge from it
        let (top, d) = (2.0 * h, 40.0);
        let (a, b, c) = ([h - d, -h, top], [h, -h + d, top], [h, -h, top - d]);
        let (hinge, _, roof) = self.draw(OriginPlane::Top, top, &[W::Axis(a, b)]).await?;
        let tilt = (1.0 / 3.0f64.sqrt()).acos().to_degrees();
        let spec = |value: f64| angle_plane(&roof, &hinge, value);
        let mut plane = self.b.call(spec(tilt)).await?.feature;
        // which way it turns about the hinge is the engine's: the facet's plane
        // is the one through the third corner
        let through = |frame: [[f64; 3]; 4], w: P| dot(minus(w, frame[0]), frame[3]).abs() < 1e-6;
        if !through(self.plane_frame(&plane).await?, self.world(c)) {
            plane = self.update(&plane, spec(-tilt)).await?;
            if !through(self.plane_frame(&plane).await?, self.world(c)) {
                return Err("the corner's plane does not pass through its third corner".into());
            }
        }
        self.b.step = "the cube's corner";
        let cube = self
            .cut(&cube, &plane, &[[h - 3.0, -h + 3.0, top - 3.0]])
            .await?;
        let object = self.b.body(&cube).await?;
        let n = 1.0 / 3.0f64.sqrt();
        let facet = self
            .b
            .face_in(&object, |centre, normal| {
                in_cell(&minus(centre, self.at))
                    && normal.iter().all(|k| (k.abs() - n).abs() < 1e-3)
            })
            .await?;
        self.b
            .call(
                feature::ToolCall::of(&cad_tools::DELETE_FACE)
                    .with_picks("faces", [feature::PickRef::from(&facet)])
                    .with_choice("delete_option", "delete"),
            )
            .await?;
        self.known = self.b.body_ids().await?;
        let on = a[0] - a[1] + a[2];
        let hole = self
            .edges(&cube, |p| p.iter().all(|q| close(q[0] - q[1] + q[2], on)))
            .await?;
        let made = self.velar(tangent(hole, C::Tangent), vec![], None).await?;
        self.name(&made, "Cube Corner", &[&cube]).await
    }

    /// A plane's frame (origin, X, Y, normal) as the tree has it.
    async fn plane_frame(&self, plane: &ObjectName) -> Step<[[f64; 3]; 4]> {
        let tree = self.b.k.doc_tree(self.b.doc).await.map_err(text)?;
        tree.part
            .and_then(|p| p.planes.into_iter().find(|q| &q.name == plane))
            .map(|q| q.frame)
            .ok_or_else(|| format!("no plane {plane}"))
    }

    /// `feature` built again to `spec`: the feature it is now (an update can
    /// replace it).
    async fn update(&self, feature: &ObjectName, call: feature::ToolCall) -> Step<ObjectName> {
        let again = self
            .b
            .k
            .feature_update(feature::UpdateParams {
                doc: self.b.doc,
                feature: feature.clone(),
                call,
                scope: feature::Scope::All,
                expressions: Default::default(),
                progress: None,
            })
            .await
            .map_err(text)?;
        match again.recompute.failures.first() {
            Some(f) => Err(f.message.english()),
            None => Ok(again.feature),
        }
    }

    /// A 3D sketch's closed spline round a circle, rising and falling twice
    /// (z = a sin 2θ), filled by contact alone: a pringle.
    async fn pringle(&mut self) -> Step<()> {
        self.b.step = "the pringle";
        let (r, a) = (58.0, 24.0);
        // turned so a low side faces the view the part opens in (from +X, -Y)
        let poles = closed_spline(16, |t| [r * t.cos(), r * t.sin(), a * (2.0 * t).sin()]);
        let rim = self.space(&[poles]).await?;
        let made = self
            .velar(vec![(sketch_curve(&rim, 0), C::Contact)], vec![], None)
            .await?;
        self.name(&made, "Pringle", &[]).await
    }

    /// A 3D sketch's skew quad, filled by contact through a point above its
    /// middle: a saddle pushed up.
    async fn saddle(&mut self) -> Step<()> {
        self.b.step = "the saddle";
        let (s, z) = (55.0, 20.0);
        let corners = [[-s, -s, -z], [s, -s, z], [s, s, -z], [-s, s, z]];
        let quad: Vec<W> = (0..4)
            .map(|i| W::Line(corners[i], corners[(i + 1) % 4]))
            .collect();
        let rim = self.space(&quad).await?;
        let top = self.point_at([0.0, 0.0, 22.0]).await?;
        let rows = (0..4)
            .map(|i| (sketch_curve(&rim, i), C::Contact))
            .collect();
        let made = self.velar(rows, vec![top], None).await?;
        self.name(&made, "Pushed Saddle", &[]).await
    }

    // ----------------------------------------------------------- 2. strips

    /// Two straight walls 36 apart, joined tangent: an arch.
    async fn arch(&mut self) -> Step<()> {
        self.b.step = "the arch";
        let walls = self.parallel_walls(65.0, 18.0).await?;
        let rows = tangent(self.rims(&walls, 20.0).await?, C::Tangent);
        let made = self.velar(rows, vec![], Some(ARCS)).await?;
        self.name(&made, "Arch", &[&walls[0], &walls[1]]).await
    }

    /// Two walls along X, `half` from it either side, from -`long` to
    /// `long`, from z = 0 up 20: a body each, as surfaces apart are.
    async fn parallel_walls(&mut self, long: f64, half: f64) -> Step<[ObjectName; 2]> {
        self.walls_apart(
            0.0,
            [
                W::Line([-long, -half, 0.0], [long, -half, 0.0]),
                W::Line([-long, half, 0.0], [long, half, 0.0]),
            ],
            20.0,
        )
        .await
    }

    /// Two walls under or over curves on a plane parallel to the Top Plane
    /// at `z`, each Surface-Extruded alone: a body each.
    async fn walls_apart(&mut self, z: f64, curves: [W; 2], length: f64) -> Step<[ObjectName; 2]> {
        let [a, b] = curves;
        Ok([
            self.walls_at(z, &[a], length).await?,
            self.walls_at(z, &[b], length).await?,
        ])
    }

    /// The edges of `bodies`, made one after another, at height `z`: read on
    /// the last, whose object is the part as its feature left it, the
    /// others with it (each one's own would name the earlier ones' edges
    /// again).
    async fn rims(&self, bodies: &[ObjectName], z: f64) -> Step<Vec<feature::ElementRef>> {
        let last = bodies.last().ok_or("no walls")?;
        self.rim(last, z).await
    }

    /// A curve in a plane parallel to the Right Plane at `x`, from one
    /// wall's top (y = -`half`) to the other's, up through `rise`: a guide.
    async fn arch_guide(
        &mut self,
        x: f64,
        half: f64,
        rise: [f64; 2],
        lean: f64,
    ) -> Step<feature::ElementRef> {
        let (s, _, _) = self
            .draw(
                OriginPlane::Right,
                x,
                &[W::Spline(vec![
                    [x, -half, 20.0],
                    [x, -half, rise[0]],
                    [x, half + lean, rise[1]],
                    [x, half, 20.0],
                ])],
            )
            .await?;
        Ok(sketch_curve(&s, 0))
    }

    /// The arch held to two guides of different heights.
    async fn two_guide_arch(&mut self) -> Step<()> {
        self.b.step = "the arch on two guides";
        let walls = self.parallel_walls(60.0, 15.0).await?;
        let low = self.arch_guide(-24.0, 15.0, [36.0, 36.0], 0.0).await?;
        let high = self.arch_guide(26.0, 15.0, [48.0, 48.0], 0.0).await?;
        let rows = tangent(self.rims(&walls, 20.0).await?, C::Tangent);
        let made = self.velar(rows, vec![low, high], Some(ARCS)).await?;
        self.name(&made, "Two-Guide Arch", &[&walls[0], &walls[1]])
            .await
    }

    /// The arch held to a guide that leans over to one wall.
    async fn leaning_arch(&mut self) -> Step<()> {
        self.b.step = "the leaning arch";
        let walls = self.parallel_walls(60.0, 15.0).await?;
        let guide = self.arch_guide(0.0, 15.0, [42.0, 44.0], -6.0).await?;
        let rows = tangent(self.rims(&walls, 20.0).await?, C::Tangent);
        let made = self.velar(rows, vec![guide], Some(ARCS)).await?;
        self.name(&made, "Leaning Arch", &[&walls[0], &walls[1]])
            .await
    }

    /// Two wavy walls, waves of different lengths at different heights,
    /// joined in curvature.
    async fn waves(&mut self) -> Step<()> {
        self.b.step = "the waves";
        let low = self
            .walls_at(
                0.0,
                &[spline(
                    &[
                        [-60.0, -24.0],
                        [-36.0, -14.0],
                        [-12.0, -34.0],
                        [12.0, -14.0],
                        [36.0, -34.0],
                        [60.0, -24.0],
                    ],
                    0.0,
                )],
                -20.0,
            )
            .await?;
        let high = self
            .walls_at(
                34.0,
                &[spline(
                    &[
                        [-60.0, 24.0],
                        [-30.0, 32.0],
                        [0.0, 12.0],
                        [30.0, 32.0],
                        [60.0, 24.0],
                    ],
                    34.0,
                )],
                20.0,
            )
            .await?;
        let mut rows = tangent(self.rim(&low, 0.0).await?, C::Curvature);
        rows.extend(tangent(self.rim(&high, 34.0).await?, C::Curvature));
        let made = self.velar(rows, vec![], Some(ARCS)).await?;
        self.name(&made, "Waves", &[&low, &high]).await
    }

    /// A wing's leading edge, a round of 2.5 mm, and a slot ahead of it,
    /// rounder, joined in curvature.
    async fn leading_edge(&mut self) -> Step<()> {
        self.b.step = "the leading edge";
        let wing = self
            .walls_at(0.0, &u_chain(-70.0, 70.0, 2.5, 0.0), -40.0)
            .await?;
        let slot = self
            .walls_at(40.0, &u_chain(-105.0, 90.0, 12.0, 40.0), 40.0)
            .await?;
        let mut rows = tangent(self.rim(&wing, 0.0).await?, C::Curvature);
        rows.extend(tangent(self.rim(&slot, 40.0).await?, C::Curvature));
        let made = self.velar(rows, vec![], Some(ARCS)).await?;
        self.name(&made, "Leading Edge", &[&wing, &slot]).await
    }

    /// Two arcs bent opposite ways, at different heights, joined tangent,
    /// one end let run on further than the other.
    async fn s_bend(&mut self) -> Step<()> {
        self.b.step = "the S bend";
        let low = self
            .walls_at(0.0, &[arc([0.0, -125.0], 100.0, 55.0, 125.0, 0.0)], -20.0)
            .await?;
        let high = self
            .walls_at(42.0, &[arc([0.0, 125.0], 100.0, 235.0, 305.0, 42.0)], 20.0)
            .await?;
        let mut rows = tangent(self.rim(&low, 0.0).await?, C::Tangent);
        rows.extend(tangent(self.rim(&high, 42.0).await?, C::Tangent));
        let made = self.velar(rows, vec![], Some([0.5, 1.5])).await?;
        self.name(&made, "S Bend", &[&low, &high]).await
    }

    /// A floor and a wall above it that slants away across it, joined
    /// tangent to both: a cove that twists.
    async fn cove(&mut self) -> Step<()> {
        self.b.step = "the cove";
        let (s, frame, _) = self
            .draw(
                OriginPlane::Front,
                -60.0,
                &[W::Line([-60.0, -60.0, 0.0], [60.0, -60.0, 0.0])],
            )
            .await?;
        let floor = self.walls(&s, &frame, [0.0, 1.0, 0.0], 40.0).await?;
        let wall = self
            .walls_at(
                26.0,
                &[W::Line([-60.0, 40.0, 26.0], [60.0, 6.0, 26.0])],
                30.0,
            )
            .await?;
        let edge = self
            .edges(&floor, |p| p.iter().all(|q| close(q[1], -20.0)))
            .await?;
        let mut rows = tangent(edge, C::Tangent);
        rows.extend(tangent(self.rim(&wall, 26.0).await?, C::Tangent));
        let made = self.velar(rows, vec![], Some(ARCS)).await?;
        self.name(&made, "Cove", &[&floor, &wall]).await
    }

    /// A short straight wall and a half circle's above it, joined tangent: a
    /// fan.
    async fn fan(&mut self) -> Step<()> {
        self.b.step = "the fan";
        let short = self
            .walls_at(
                0.0,
                &[W::Line([-12.0, -40.0, 0.0], [12.0, -40.0, 0.0])],
                -20.0,
            )
            .await?;
        let long = self
            .walls_at(46.0, &[arc([0.0, -40.0], 62.0, 0.0, 180.0, 46.0)], 20.0)
            .await?;
        let mut rows = tangent(self.rim(&short, 0.0).await?, C::Tangent);
        rows.extend(tangent(self.rim(&long, 46.0).await?, C::Tangent));
        let made = self.velar(rows, vec![], Some(ARCS)).await?;
        self.name(&made, "Fan", &[&short, &long]).await
    }

    // ------------------------------------------------------------ 3. rings

    /// Walls under `low` (at z = 0) and over `high` (at `z`), and the rows
    /// of a ring between them, met as `contact`.
    async fn ring(
        &mut self,
        low: &[W],
        high: &[W],
        z: f64,
        contact: C,
    ) -> Step<(ObjectName, ObjectName, Vec<(feature::ElementRef, C)>)> {
        let under = self.walls_at(0.0, low, -20.0).await?;
        let over = self.walls_at(z, high, 20.0).await?;
        let mut rows = tangent(self.rim(&under, 0.0).await?, contact);
        rows.extend(tangent(self.rim(&over, z).await?, contact));
        Ok((under, over, rows))
    }

    /// A thin wing section's walls and an ellipse well outside it, joined in
    /// curvature: a fairing round a wing's root.
    async fn wing_root(&mut self) -> Step<()> {
        self.b.step = "the wing root";
        let wing = self
            .walls_at(
                0.0,
                &airfoil([-66.0, 0.0], 3.0, [72.0, 0.0], 1.0, 0.0),
                -40.0,
            )
            .await?;
        let rim = self
            .walls_at(40.0, &[ellipse([0.0, 0.0], 100.0, 20.0, 0.0, 40.0)], 40.0)
            .await?;
        let mut rows = tangent(self.rim(&wing, 0.0).await?, C::Curvature);
        rows.extend(tangent(self.rim(&rim, 40.0).await?, C::Curvature));
        let made = self.velar(rows, vec![], Some(ARCS)).await?;
        self.name(&made, "Wing Root", &[&wing, &rim]).await
    }

    /// A rounded rectangle's tube to a circle's above, tangent; `guided`, held
    /// to a guide down one long side.
    async fn duct(&mut self, guided: Option<&'static str>) -> Step<()> {
        self.b.step = if guided.is_some() {
            "the guided duct"
        } else {
            "the duct"
        };
        let (under, over, rows) = self
            .ring(
                &rounded([0.0, 0.0], 110.0, 44.0, 5.0, 0.0, 0.0),
                &[circle([0.0, 0.0], 18.0, 40.0)],
                40.0,
                C::Tangent,
            )
            .await?;
        let guides = match guided {
            Some(_) => {
                let (g, _, _) = self
                    .draw(
                        OriginPlane::Front,
                        0.0,
                        &[W::Spline(vec![
                            [18.0, 0.0, 40.0],
                            [18.0, 0.0, 26.0],
                            [55.0, 0.0, 16.0],
                            [55.0, 0.0, 0.0],
                        ])],
                    )
                    .await?;
                vec![sketch_curve(&g, 0)]
            }
            None => vec![],
        };
        let made = self.velar(rows, guides, Some(ARCS)).await?;
        self.name(&made, guided.unwrap_or("Duct"), &[&under, &over])
            .await
    }

    /// A rounded square to a smaller one turned 45° above it, tangent.
    async fn twisted_square(&mut self) -> Step<()> {
        self.b.step = "the twisted square";
        let (under, over, rows) = self
            .ring(
                &rounded([0.0, 0.0], 76.0, 76.0, 6.0, 0.0, 0.0),
                &rounded([0.0, 0.0], 52.0, 52.0, 5.0, 45.0, 56.0),
                56.0,
                C::Tangent,
            )
            .await?;
        let made = self.velar(rows, vec![], Some(ARCS)).await?;
        self.name(&made, "Twisted Square", &[&under, &over]).await
    }

    /// An ellipse to a circle above and off to one side, tangent: an S-duct.
    async fn s_duct(&mut self) -> Step<()> {
        self.b.step = "the S-duct";
        let (under, over, rows) = self
            .ring(
                &[ellipse([-28.0, 0.0], 48.0, 24.0, 0.0, 0.0)],
                &[circle([34.0, 0.0], 16.0, 62.0)],
                62.0,
                C::Tangent,
            )
            .await?;
        let made = self.velar(rows, vec![], Some(ARCS)).await?;
        self.name(&made, "S-Duct", &[&under, &over]).await
    }

    /// An ellipse along X to one along Y above it, tangent.
    async fn crossed_ellipses(&mut self) -> Step<()> {
        self.b.step = "the crossed ellipses";
        let (under, over, rows) = self
            .ring(
                &[ellipse([0.0, 0.0], 62.0, 20.0, 0.0, 0.0)],
                &[ellipse([0.0, 0.0], 62.0, 20.0, 90.0, 52.0)],
                52.0,
                C::Tangent,
            )
            .await?;
        let made = self.velar(rows, vec![], Some(ARCS)).await?;
        self.name(&made, "Crossed Ellipses", &[&under, &over]).await
    }

    /// A six-pointed star to a circle above it, tangent.
    async fn star_to_circle(&mut self) -> Step<()> {
        self.b.step = "the star to a circle";
        let (under, over, rows) = self
            .ring(
                &polygon(&star(6, 54.0, 32.0, 90.0), 0.0),
                &[circle([0.0, 0.0], 20.0, 52.0)],
                52.0,
                C::Tangent,
            )
            .await?;
        let made = self.velar(rows, vec![], Some(ARCS)).await?;
        self.name(&made, "Star to Circle", &[&under, &over]).await
    }

    /// A pipe along X with a hole in its top, cut by a cylinder (a surface,
    /// deleted after), and a smaller pipe standing above it, joined tangent
    /// to both: a branch faired in.
    async fn branch_pipe(&mut self) -> Step<()> {
        self.b.step = "the branch pipe's main";
        let r = 24.0;
        let (s, frame, _) = self
            .draw(
                OriginPlane::Right,
                -80.0,
                &[W::Circle([-80.0, 0.0, 0.0], r)],
            )
            .await?;
        let main = self.walls(&s, &frame, [1.0, 0.0, 0.0], 160.0).await?;
        self.b.step = "the branch pipe's hole";
        let cylinder = self
            .walls_at(4.0, &[circle([0.0, 0.0], 15.0, 4.0)], 40.0)
            .await?;
        let tool = self.b.body(&cylinder).await?;
        let main = self.cut(&main, &tool, &[[0.0, 0.0, r]]).await?;
        self.b
            .call(
                feature::ToolCall::of(&cad_tools::DELETE_BODY)
                    .with_picks("bodies", [feature::PickRef::whole(tool)]),
            )
            .await?;
        self.known = self.b.body_ids().await?;
        self.b.step = "the branch pipe";
        let branch = self
            .walls_at(48.0, &[circle([0.0, 0.0], 10.0, 48.0)], 24.0)
            .await?;
        let hole = self
            .edges(&main, |p| {
                p.iter()
                    .all(|q| q[0].hypot(q[1]) < 15.5 && q[2] > 10.0 && q[2] < r + 1.0)
            })
            .await?;
        let mut rows = tangent(hole, C::Tangent);
        rows.extend(tangent(self.rim(&branch, 48.0).await?, C::Tangent));
        let made = self.velar(rows, vec![], Some(ARCS)).await?;
        self.name(&made, "Branch Pipe", &[&main, &branch]).await
    }

    // ------------------------------------------------------------ 4. lofts

    fn whole(s: &ObjectName) -> feature::PickRef {
        feature::PickRef::whole(s.clone())
    }

    /// A sketch of `curves` on a plane parallel to the Top Plane at `z`, as a
    /// loft's section.
    async fn section(&mut self, z: f64, curves: &[W]) -> Step<feature::PickRef> {
        let (s, _, _) = self.draw(OriginPlane::Top, z, curves).await?;
        Ok(Self::whole(&s))
    }

    /// Through a circle, a rounded square wider than both ends and a smaller
    /// circle.
    async fn bulb(&mut self) -> Step<()> {
        self.b.step = "the bulb";
        let profiles = vec![
            self.section(0.0, &[circle([0.0, 0.0], 22.0, 0.0)]).await?,
            self.section(45.0, &rounded([0.0, 0.0], 64.0, 64.0, 9.0, 0.0, 45.0))
                .await?,
            self.section(90.0, &[circle([0.0, 0.0], 12.0, 90.0)])
                .await?,
        ];
        let made = self.loft(profiles).await?;
        self.name(&made, "Bulb", &[]).await
    }

    /// From one tube's rim through a wavy closed section to a narrower
    /// tube's, tangent to both.
    async fn wavy_section(&mut self) -> Step<()> {
        self.b.step = "the wavy section";
        let low = self
            .walls_at(0.0, &[circle([0.0, 0.0], 22.0, 0.0)], -20.0)
            .await?;
        let middle = self
            .section(
                45.0,
                &[spline(
                    &[
                        [34.0, 0.0],
                        [34.0, 28.0],
                        [-6.0, 38.0],
                        [-34.0, 22.0],
                        [-30.0, -9.0],
                        [-11.0, -34.0],
                        [22.0, -32.0],
                        [34.0, 0.0],
                    ],
                    45.0,
                )],
            )
            .await?;
        let high = self
            .walls_at(90.0, &[circle([0.0, 0.0], 15.0, 90.0)], 20.0)
            .await?;
        let profiles = [
            on_curve(self.rim(&low, 0.0).await?, C::Tangent),
            vec![middle],
            on_curve(self.rim(&high, 90.0).await?, C::Tangent),
        ]
        .concat();
        let made = self.loft(profiles).await?;
        self.name(&made, "Wavy Section", &[&low, &high]).await
    }

    /// Through five rounded squares of different sizes, each turned 18° on
    /// from the one under it.
    async fn twisted_vase(&mut self) -> Step<()> {
        self.b.step = "the twisted vase";
        let mut profiles = vec![];
        for (i, size) in [62.0, 82.0, 54.0, 70.0, 42.0].into_iter().enumerate() {
            let z = 30.0 * i as f64;
            profiles.push(
                self.section(z, &rounded([0.0, 0.0], size, size, 7.0, 18.0 * i as f64, z))
                    .await?,
            );
        }
        let made = self.loft(profiles).await?;
        self.name(&made, "Twisted Vase", &[]).await
    }

    /// A pipe standing up and one lying along -X above it, lofted from one's
    /// rim to the other's through circles on planes at 30° and 60° to the Top
    /// Plane, tangent to both: an elbow.
    async fn elbow(&mut self) -> Step<()> {
        self.b.step = "the elbow's pipes";
        let (bend, r) = (44.0, 16.0);
        let up = self
            .walls_at(0.0, &[circle([bend, 0.0], r, 0.0)], -30.0)
            .await?;
        let (s, frame, _) = self
            .draw(OriginPlane::Right, 0.0, &[W::Circle([0.0, 0.0, bend], r)])
            .await?;
        let along = self.walls(&s, &frame, [-1.0, 0.0, 0.0], 30.0).await?;
        self.b.step = "the elbow's planes";
        let top = self.b.origin_plane(|o| o.xy_plane.clone()).await?;
        let (hinge, _) = self
            .draw_on(&top, &[W::Axis([0.0, -30.0, 0.0], [0.0, 30.0, 0.0])])
            .await?;
        let mut sections = vec![];
        for angle in [30.0, 60.0] {
            let plane = self.turned_plane(&top, &hinge, angle).await?;
            // the circle's centre, the bend's radius out from the hinge in the
            // plane
            let out = [deg(angle).cos(), 0.0, deg(angle).sin()];
            let (s, _) = self
                .draw_on(&plane, &[W::Circle(scaled(out, bend), r)])
                .await?;
            sections.push(Self::whole(&s));
        }
        self.b.step = "the elbow";
        let start = on_curve(self.rim(&up, 0.0).await?, C::Tangent);
        let end = on_curve(
            self.edges(&along, |p| p.iter().all(|q| close(q[0], 0.0)))
                .await?,
            C::Tangent,
        );
        let made = self.loft([start, sections, end].concat()).await?;
        self.name(&made, "Elbow", &[&up, &along]).await
    }

    /// Circles growing as they go, on planes turned 0° to 160° about a
    /// hinge on the Top Plane, each further out from it: a horn that curls.
    async fn horn(&mut self) -> Step<()> {
        self.b.step = "the horn";
        let top = self.b.origin_plane(|o| o.xy_plane.clone()).await?;
        let (hinge, _) = self
            .draw_on(&top, &[W::Axis([-30.0, -30.0, 0.0], [-30.0, 30.0, 0.0])])
            .await?;
        let mut profiles = vec![];
        for k in 0..5 {
            let (angle, out, r) = (40.0 * k as f64, 26.0 + 9.0 * k as f64, 5.0 + 5.0 * k as f64);
            let ring = |centre: P| [W::Circle(centre, r)];
            let at = |a: f64| {
                plus(
                    [-30.0, 0.0, 0.0],
                    scaled([deg(a).cos(), 0.0, deg(a).sin()], out),
                )
            };
            let s = if k == 0 {
                self.draw_on(&top, &ring(at(0.0))).await?.0
            } else {
                let plane = self.turned_plane(&top, &hinge, angle).await?;
                self.draw_on(&plane, &ring(at(angle))).await?.0
            };
            profiles.push(Self::whole(&s));
        }
        let made = self.loft(profiles).await?;
        self.name(&made, "Horn", &[]).await
    }

    /// A plane at `angle` degrees to `base` about `hinge` (a sketch's first
    /// curve, a line along Y), turned up from +X: which way the engine turns
    /// it is its own, so the plane is turned the other way where it went
    /// down.
    async fn turned_plane(
        &mut self,
        base: &ObjectName,
        hinge: &ObjectName,
        angle: f64,
    ) -> Step<ObjectName> {
        let spec = |value: f64| angle_plane(base, hinge, value);
        let mut plane = self.b.call(spec(angle)).await?.feature;
        let out = [deg(angle).cos(), 0.0, deg(angle).sin()];
        if dot(self.plane_frame(&plane).await?[3], out).abs() > 1e-6 {
            plane = self.update(&plane, spec(-angle)).await?;
            if dot(self.plane_frame(&plane).await?[3], out).abs() > 1e-6 {
                return Err(format!("the plane at {angle}° does not turn up from +X"));
            }
        }
        Ok(plane)
    }

    /// A five-pointed star through a circle to the star turned 36°.
    async fn star_twist(&mut self) -> Step<()> {
        self.b.step = "the star's twist";
        let profiles = vec![
            self.section(0.0, &polygon(&star(5, 44.0, 20.0, 90.0), 0.0))
                .await?,
            self.section(45.0, &[circle([0.0, 0.0], 30.0, 45.0)])
                .await?,
            self.section(90.0, &polygon(&star(5, 44.0, 20.0, 126.0), 90.0))
                .await?,
        ];
        let made = self.loft(profiles).await?;
        self.name(&made, "Star Twist", &[]).await
    }

    /// Through three open arcs of different bends, one above the other: a
    /// shell.
    async fn shell(&mut self) -> Step<()> {
        self.b.step = "the shell";
        let mut profiles = vec![];
        for (z, c, r, from, to) in [
            (0.0, [0.0, -40.0], 70.0, 30.0, 150.0),
            (45.0, [10.0, -10.0], 45.0, 15.0, 165.0),
            (90.0, [-5.0, -70.0], 95.0, 55.0, 125.0),
        ] {
            let (s, _, _) = self
                .draw(OriginPlane::Top, z, &[arc(c, r, from, to, z)])
                .await?;
            profiles.push(curve_row(sketch_curve(&s, 0), C::Contact));
        }
        let made = self.loft(profiles).await?;
        self.name(&made, "Shell", &[]).await
    }

    // ------------------------------------------------------- 5. boundaries

    /// A spline on `points`, on a plane parallel to `to` through `at`: a
    /// boundary's curve, met as `contact`.
    async fn curve_on(
        &mut self,
        to: OriginPlane,
        at: f64,
        points: Vec<P>,
        contact: C,
    ) -> Step<feature::PickRef> {
        let (s, _, _) = self.draw(to, at, &[W::Spline(points)]).await?;
        Ok(boundary_curve(sketch_curve(&s, 0), contact))
    }

    /// A network of three curves each way: a bonnet. Its height is a bump
    /// along X times a bump along Y, tilted along X, each bump a spline on
    /// seven control values, so each curve is one too (its control points the
    /// bump's scaled) and where two cross they meet exactly.
    async fn bonnet(&mut self) -> Step<()> {
        self.b.step = "the bonnet";
        let (lx, ly) = (60.0, 48.0);
        let along = [0.0, 0.5, 0.9, 1.0, 0.8, 0.45, 0.0];
        let across = [0.15, 0.6, 0.95, 1.0, 0.95, 0.6, 0.15];
        let (base, rise, tilt) = (8.0, 26.0, 0.1);
        let at = |t: f64| -1.0 + 2.0 * t;
        let (x_of, y_of) = (
            |i: usize| lx * at(i as f64 / 6.0),
            |j: usize| ly * at(j as f64 / 6.0),
        );
        // the curves lie where the bumps' parameters are 0, a half and 1, so at
        // the edges and through the middle
        let mut first = vec![];
        for t in [0.0, 0.5, 1.0] {
            let (y, h) = (ly * at(t), spline_value(&across, t));
            let points = (0..7)
                .map(|i| [x_of(i), y, base + rise * along[i] * h + tilt * x_of(i)])
                .collect();
            first.push(
                self.curve_on(OriginPlane::Front, y, points, C::Contact)
                    .await?,
            );
        }
        let mut second = vec![];
        for t in [0.0, 0.5, 1.0] {
            let (x, g) = (lx * at(t), spline_value(&along, t));
            let points = (0..7)
                .map(|j| [x, y_of(j), base + rise * g * across[j] + tilt * x])
                .collect();
            second.push(
                self.curve_on(OriginPlane::Right, x, points, C::Contact)
                    .await?,
            );
        }
        let made = self.boundary(first, second).await?;
        self.name(&made, "Bonnet", &[]).await
    }

    /// Three quarter circles on three planes square to each other, meeting
    /// end to end: a sphere's octant through the one loop they make.
    async fn octant(&mut self) -> Step<()> {
        self.b.step = "the octant";
        let (o, r) = ([-25.0, -25.0, 0.0], 70.0);
        let q = r * deg(45.0).cos();
        let p = |d: P| plus(o, d);
        let (x, y, z) = (p([r, 0.0, 0.0]), p([0.0, r, 0.0]), p([0.0, 0.0, r]));
        let (flat, _, _) = self
            .draw(OriginPlane::Top, 0.0, &[W::Arc(x, p([q, q, 0.0]), y)])
            .await?;
        let (front, _, _) = self
            .draw(OriginPlane::Front, o[1], &[W::Arc(x, p([q, 0.0, q]), z)])
            .await?;
        let (side, _, _) = self
            .draw(OriginPlane::Right, o[0], &[W::Arc(y, p([0.0, q, q]), z)])
            .await?;
        let first = [flat, front, side]
            .iter()
            .map(|s| boundary_curve(sketch_curve(s, 0), C::Contact))
            .collect();
        let made = self.boundary(first, vec![]).await?;
        self.name(&made, "Octant", &[]).await
    }

    /// Through four waves one behind the other, each of its own length and
    /// height: a wave sheet.
    async fn wave_sheet(&mut self) -> Step<()> {
        self.b.step = "the wave sheet";
        let mut first = vec![];
        for (k, y) in [-66.0, -22.0, 22.0, 66.0].into_iter().enumerate() {
            let (amp, len, phase) = [
                (6.0, 40.0, 0.0),
                (14.0, 55.0, 1.0),
                (4.0, 28.0, 2.0),
                (10.0, 70.0, 0.5),
            ][k];
            let points = (0..=12)
                .map(|i| {
                    let x = -66.0 + 11.0 * i as f64;
                    [x, y, 18.0 + amp * (TAU * x / len + phase).sin()]
                })
                .collect();
            first.push(
                self.curve_on(OriginPlane::Front, y, points, C::Contact)
                    .await?,
            );
        }
        let made = self.boundary(first, vec![]).await?;
        self.name(&made, "Wave Sheet", &[]).await
    }

    /// Two walls, and a wavy curve high between them: a boundary through
    /// all three, tangent to the walls.
    async fn ridge(&mut self) -> Step<()> {
        self.b.step = "the ridge";
        let walls = self
            .walls_apart(
                0.0,
                [
                    W::Line([-60.0, -42.0, 0.0], [60.0, -42.0, 0.0]),
                    W::Line([-60.0, 42.0, 0.0], [60.0, 42.0, 0.0]),
                ],
                -20.0,
            )
            .await?;
        let ridge_points = (0..=8)
            .map(|i| {
                let x = -60.0 + 15.0 * i as f64;
                [
                    x,
                    6.0 * (PI * x / 60.0).sin(),
                    34.0 + 9.0 * (PI * x / 40.0).cos(),
                ]
            })
            .collect();
        let top = self.space(&[W::Spline(ridge_points)]).await?;
        let mut sides = self.rims(&walls, 0.0).await?;
        sides.sort_by_key(|e| e.element.0.clone());
        let [near, far] = <[_; 2]>::try_from(sides)
            .map_err(|e| format!("expected two wall tops, found {}", e.len()))?;
        let made = self
            .boundary(
                vec![
                    boundary_curve(near, C::Tangent),
                    boundary_curve(sketch_curve(&top, 0), C::Contact),
                    boundary_curve(far, C::Tangent),
                ],
                vec![],
            )
            .await?;
        self.name(&made, "Ridge", &[&walls[0], &walls[1]]).await
    }

    /// A 3D sketch's skew quad, two opposite sides one way and two the
    /// other: a hyperbolic paraboloid.
    async fn hypar(&mut self) -> Step<()> {
        self.b.step = "the hypar";
        let (s, z) = (55.0, 36.0);
        let corners = [[-s, -s, 0.0], [s, -s, z], [s, s, 0.0], [-s, s, z]];
        let quad: Vec<W> = (0..4)
            .map(|i| W::Line(corners[i], corners[(i + 1) % 4]))
            .collect();
        let rim = self.space(&quad).await?;
        let side = |i| boundary_curve(sketch_curve(&rim, i), C::Contact);
        let made = self
            .boundary(vec![side(0), side(2)], vec![side(1), side(3)])
            .await?;
        self.name(&made, "Hypar", &[]).await
    }

    // ---------------------------------------------------------- 6. objects

    /// A bottle: lofted through three circles to a neck's tube, tangent to
    /// it; its base a Velar tangent to the loft through a point pushed up (a
    /// punt); the three knitted into one surface.
    async fn bottle(&mut self) -> Step<()> {
        self.b.step = "the bottle's neck";
        let neck = self
            .walls_at(126.0, &[circle([0.0, 0.0], 11.0, 126.0)], 22.0)
            .await?;
        self.b.step = "the bottle's body";
        let mut profiles = vec![];
        for (z, r) in [(0.0, 31.0), (48.0, 35.0), (92.0, 27.0)] {
            profiles.push(self.section(z, &[circle([0.0, 0.0], r, z)]).await?);
        }
        profiles.extend(on_curve(self.rim(&neck, 126.0).await?, C::Tangent));
        let body = self.loft(profiles).await?;
        self.b
            .k
            .object_set_label(self.b.doc, &body.0, "Bottle Body")
            .await
            .map_err(text)?;
        self.b.step = "the bottle's punt";
        let punt = self.point_at([0.0, 0.0, 12.0]).await?;
        let base = self
            .velar(
                tangent(self.rim(&body.1, 0.0).await?, C::Tangent),
                vec![punt],
                None,
            )
            .await?;
        self.b
            .k
            .object_set_label(self.b.doc, &base.0, "Bottle Punt")
            .await
            .map_err(text)?;
        self.b.step = "the bottle";
        let mut bodies = vec![];
        for id in [&body.1, &base.1, &neck] {
            bodies.push(self.b.body(id).await?);
        }
        let knit = self
            .b
            .call(
                feature::ToolCall::of(&cad_tools::KNIT)
                    .with_picks("surfaces", bodies.into_iter().map(feature::PickRef::whole))
                    .with_choice("knit_result", "surface"),
            )
            .await?;
        // one surface: a knit of a loft and a tangent cap does not thicken
        // yet
        let bottle = self.knitted(&[&body.1, &base.1, &neck]).await?;
        self.name(&(knit.feature, bottle), "Bottle", &[]).await
    }

    /// A clam: a 3D sketch's rim waving round an ellipse, a Velar over it
    /// through a point above and one under it through a point below, each by
    /// contact alone, knitted into a solid.
    async fn clam(&mut self) -> Step<()> {
        self.b.step = "the clam's rim";
        let rim = self
            .space(&[closed_spline(24, |t| {
                [62.0 * t.cos(), 42.0 * t.sin(), 6.0 * (3.0 * t).sin()]
            })])
            .await?;
        let mut shells = vec![];
        for (through, label) in [
            ([6.0, 4.0, 24.0], "Clam Top"),
            ([-4.0, -2.0, -16.0], "Clam Bottom"),
        ] {
            self.b.step = "the clam's shells";
            let through = self.point_at(through).await?;
            let shell = self
                .velar(
                    vec![(sketch_curve(&rim, 0), C::Contact)],
                    vec![through],
                    None,
                )
                .await?;
            self.b
                .k
                .object_set_label(self.b.doc, &shell.0, label)
                .await
                .map_err(text)?;
            shells.push(shell.1);
        }
        self.b.step = "the clam";
        let bodies = vec![
            self.b.body(&shells[0]).await?,
            self.b.body(&shells[1]).await?,
        ];
        let knit = self
            .b
            .call(
                feature::ToolCall::of(&cad_tools::KNIT)
                    .with_picks("surfaces", bodies.into_iter().map(feature::PickRef::whole))
                    .with_choice("knit_result", "solid"),
            )
            .await?;
        let solid = self.knitted(&[&shells[0], &shells[1]]).await?;
        self.name(&(knit.feature, solid), "Clam", &[]).await
    }

    // ------------------------------------------------------- 7. known shapes

    /// A half pipe of radius `r` about the Y axis, an arc Surface-Extruded
    /// from y = -`len`/2 to `len`/2.
    async fn half_pipe(&mut self, r: f64, len: f64) -> Step<ObjectName> {
        let y = -len / 2.0;
        let (s, frame, _) = self
            .draw(
                OriginPlane::Front,
                y,
                &[W::Arc([-r, y, 0.0], [0.0, y, r], [r, y, 0.0])],
            )
            .await?;
        self.walls(&s, &frame, [0.0, 1.0, 0.0], len).await
    }

    /// The edges of `body` round a window `w` across and `l` along Y on top
    /// of a surface of radius at least `r` there.
    async fn window_edges(
        &self,
        body: &ObjectName,
        w: f64,
        l: f64,
        r: f64,
    ) -> Step<Vec<feature::ElementRef>> {
        let (x, y) = (w / 2.0, l / 2.0);
        let low = (r * r - x * x).sqrt() - 0.01;
        self.edges(body, |p| {
            p.iter()
                .all(|q| q[0].abs() < x + 0.01 && q[1].abs() < y + 0.01 && q[2] > low)
        })
        .await
    }

    /// A half pipe with a window cut out of its top by a rectangle on the
    /// Top Plane, filled back meeting it as `how` says: Tangent or Contact,
    /// the cylinder again exactly. `split` cuts
    /// the window's near side in two, a loop of five edges turning at four
    /// corners, filled as the four-sided loop it is.
    async fn pipe_window(&mut self, how: C, label: &'static str, split: bool) -> Step<()> {
        self.b.step = "a pipe";
        let r = 30.0;
        let pipe = self.half_pipe(r, 140.0).await?;
        self.b.step = "a pipe's window";
        let (x, y) = (18.0, 30.0);
        let mut corners = vec![[-x, -y]];
        if split {
            corners.push([0.0, -y]);
        }
        corners.extend([[x, -y], [x, y], [-x, y]]);
        let (cutter, _, _) = self
            .draw(OriginPlane::Top, 0.0, &polygon(&corners, 0.0))
            .await?;
        let pipe = self.cut(&pipe, &cutter, &[[0.0, 0.0, r]]).await?;
        self.b.step = label;
        let hole = self.window_edges(&pipe, 2.0 * x, 2.0 * y, r).await?;
        let made = self.velar(tangent(hole, how), vec![], None).await?;
        self.name(&made, label, &[&pipe]).await
    }

    /// A cone about the Y axis (a Surface-Revolve of a slanted line) with
    /// windows cut through its top and bottom, the top one filled back
    /// tangent: the cone, as the first solve has it, until fairing moves it.
    async fn cone_window(&mut self) -> Step<()> {
        self.b.step = "the cone";
        let (r0, r1, half) = (24.0, 40.0, 70.0);
        let (s, _, _) = self
            .draw(
                OriginPlane::Top,
                0.0,
                &[
                    W::Line([r0, -half, 0.0], [r1, half, 0.0]),
                    W::Axis([0.0, -half - 5.0, 0.0], [0.0, half + 5.0, 0.0]),
                ],
            )
            .await?;
        self.b
            .call(crate::showcase::revolve_call(s, "Geo1").with_choice("result", "surface"))
            .await?;
        let cone = self.made().await?;
        self.b.step = "the cone's windows";
        let (x, y) = (16.0, 30.0);
        let (cutter, _, _) = self
            .draw(
                OriginPlane::Top,
                0.0,
                &polygon(&[[-x, -y], [x, -y], [x, y], [-x, y]], 0.0),
            )
            .await?;
        let middle = (r0 + r1) / 2.0;
        let cone = self
            .cut(&cone, &cutter, &[[0.0, 0.0, middle], [0.0, 0.0, -middle]])
            .await?;
        self.b.step = "the cone window";
        let hole = self.window_edges(&cone, 2.0 * x, 2.0 * y, r0).await?;
        let made = self.velar(tangent(hole, C::Tangent), vec![], None).await?;
        self.name(&made, "Cone Window", &[&cone]).await
    }

    /// A dome with a hole cut out of its top, filled back in curvature: the
    /// ball again. A rectangle's hole is four-sided, a rounded one's turns at
    /// no corner and is filled trimmed, on the ball it lies on.
    async fn dome_window(&mut self, rounded_hole: bool) -> Step<()> {
        self.b.step = "a dome";
        let r = 70.0;
        let (dome, _) = self.dome(r).await?;
        self.b.step = "a dome's hole";
        let (w, l) = (56.0, 44.0);
        let hole = match rounded_hole {
            true => rounded([0.0, 0.0], w, l, 10.0, 0.0, 0.0),
            false => polygon(
                &[
                    [-w / 2.0, -l / 2.0],
                    [w / 2.0, -l / 2.0],
                    [w / 2.0, l / 2.0],
                    [-w / 2.0, l / 2.0],
                ],
                0.0,
            ),
        };
        let (cutter, _, _) = self.draw(OriginPlane::Top, 0.0, &hole).await?;
        let dome = self.cut(&dome, &cutter, &[[0.0, 0.0, r]]).await?;
        let label = match rounded_hole {
            true => "Dome Patch",
            false => "Dome Window",
        };
        self.b.step = label;
        let reach = w.hypot(l) / 2.0;
        let edges = self.window_edges(&dome, w, l, reach).await?;
        let made = self
            .velar(tangent(edges, C::Curvature), vec![], None)
            .await?;
        self.name(&made, label, &[&dome]).await
    }

    /// The body a Knit of `bodies` made: a new one, else the one of them it
    /// kept.
    async fn knitted(&mut self, bodies: &[&ObjectName]) -> Step<ObjectName> {
        let now = self.b.body_ids().await?;
        let fresh: Vec<_> = now
            .iter()
            .filter(|b| !self.known.contains(b))
            .cloned()
            .collect();
        let kept: Vec<_> = bodies.iter().filter(|b| now.contains(b)).collect();
        let made = match (<[_; 1]>::try_from(fresh), kept.as_slice()) {
            (Ok([b]), _) => b,
            (Err(f), [b]) if f.is_empty() => (**b).clone(),
            _ => return Err("the knit made no one body".into()),
        };
        self.known = now;
        Ok(made)
    }
}

/// Each of `edges`, met as `contact`.
fn tangent(edges: Vec<feature::ElementRef>, contact: C) -> Vec<(feature::ElementRef, C)> {
    edges.into_iter().map(|e| (e, contact)).collect()
}

/// A boundary's or a loft's curve row, met as `contact`.
fn boundary_curve(curve: feature::ElementRef, contact: C) -> feature::PickRef {
    crate::showcase::row(&curve, contact)
}

fn curve_row(curve: feature::ElementRef, contact: C) -> feature::PickRef {
    boundary_curve(curve, contact)
}

/// A loft's section of `edges`, met as `contact`.
fn on_curve(edges: Vec<feature::ElementRef>, contact: C) -> Vec<feature::PickRef> {
    edges.into_iter().map(|e| curve_row(e, contact)).collect()
}

/// A sketch's `i`th curve.
fn sketch_curve(s: &ObjectName, i: usize) -> feature::ElementRef {
    feature::ElementRef {
        object: s.clone(),
        element: ElementName(format!("Geo{i}")),
    }
}

/// A sketch's `i`th geometry, a point.
fn sketch_point(s: &ObjectName, i: usize) -> feature::ElementRef {
    feature::ElementRef {
        object: s.clone(),
        element: ElementName(format!("Start{i}")),
    }
}

/// A reference plane through `hinge` (a sketch's first line) at `angle` to
/// `base`, as its call says it.
fn angle_plane(base: &ObjectName, hinge: &ObjectName, angle: f64) -> feature::ToolCall {
    feature::ToolCall::of(&cad_tools::REF_PLANE)
        .with_choice("plane_method", "angle")
        .with_picks(
            "refs",
            [
                feature::PickRef::whole(base.clone()),
                feature::PickRef::of(hinge.clone(), "Geo0"),
            ],
        )
        .with_param("angle", angle)
}
