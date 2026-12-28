//! Edge Flange and where flanges meet at a corner.
//!
//! A flange is worked out in the panel's own frame, where everything about it is
//! a line or an arc: `v` along the edge, `x` out past it, `y` from the outer face
//! of the bend through the sheet and on the way the flange goes. The panel is cut
//! back to the line the bend starts on, a bend is swept (true cylinders, its
//! tangent lines exact) and a wall is laid in its own plane, each a prism.
//!
//! A wall's ends are square to the sheet: what a laser cuts, and what the flat
//! holds a body to. So walls meeting at a corner cannot both reach the outer
//! corner. Each stops short of the line where the two walls' inner faces meet,
//! half the gap back, which keeps them apart at any angle, and each bend stops
//! where the other's starts, so bends never overlap in the flat.
//!
//! Several edges in one feature go one at a time. A later flange at a corner
//! finds the earlier bend from the record and the faces, and trims it and its
//! wall, so one feature or two come to the same part.

use super::base::{Cv, closed_wire};
use super::unfold::bend_of;
use super::{Sheet, SheetBend, add, cross, dot, norm, scaled, sub, unit};
use crate::bodies::{Bodies, boolean_unchecked, naming_failure, occt_failure, refined};
use crate::resolve::{Cx, edges_of};
use crate::sketch::Plane;
use crate::target::{Target, refused};
use cad_core::sheet_metal::BendShape;
use cad_model::{BuildError, ObjectId};
use cad_occt::{Boolean, Cancel, Kind, prism};
use cad_topo::{IdHasher, NamedShape, name};
use cad_words::features::sheet_flange as words;
use serde::{Deserialize, Serialize};
use std::f64::consts::FRAC_PI_2;

/// Where the wall stands against the edge picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlangePosition {
    /// The outer sharp corner on the edge: at 90° the wall's outer face stays
    /// where the edge was, so the part keeps its size.
    #[default]
    MaterialInside,
    /// The inner sharp corner on the edge: at 90° the wall stands outside it.
    MaterialOutside,
    /// The bend starts at the edge, which stays where it was.
    BendOutside,
}

/// What a flange's length is measured from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlangeFrom {
    /// Where the outer faces would meet with no radius.
    #[default]
    OuterSharp,
    /// Where the inner faces would meet with no radius.
    InnerSharp,
    /// Where the bend ends: the straight of the wall alone.
    Tangent,
}

/// The shape of a relief where a bend ends inside a panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReliefKind {
    /// A slot past the bend's start line, square at its end.
    #[default]
    Rectangular,
    /// A slot past the bend's start line, round at its end.
    Obround,
    /// A slit to the bend's start line and no further.
    Tear,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeFlange {
    /// The feature that left its body as it is here.
    pub base: ObjectId,
    /// Straight outer edges of the sheet, on one body.
    pub edges: Vec<Target>,
    /// mm, from `from`.
    pub length: f64,
    /// Degrees from flat: a right angle is 90.
    pub angle: f64,
    #[serde(default)]
    pub from: FlangeFrom,
    #[serde(default)]
    pub position: FlangePosition,
    /// Towards the other side of the sheet. Unflipped it goes out of the face
    /// the edge was picked on.
    #[serde(default)]
    pub flip: bool,
    /// Its own inner radius, mm; none takes the sheet's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// How far in from the edge's lower end it starts, mm. Each edge's ends are
    /// told apart along its direction, not by how it was drawn.
    #[serde(default)]
    pub start_offset: f64,
    /// How far in from the edge's higher end it stops, mm.
    #[serde(default)]
    pub end_offset: f64,
    #[serde(default)]
    pub relief: ReliefKind,
    /// A relief's width, mm; none: the thickness (a tear's, a tenth of it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief_width: Option<f64>,
    /// How far a relief runs past the bend's start line, mm; none: the
    /// thickness. A corner's relief takes it on both its sides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief_depth: Option<f64>,
    /// Between two walls at a corner, mm.
    #[serde(default = "default_gap")]
    pub gap: f64,
}

fn default_gap() -> f64 {
    1.0
}

/// Smaller than anything a part means, larger than arithmetic's noise.
const TINY: f64 = 1e-7;
/// Parallel, or at right angles, to this: a hundredth of a micrometre over a mm.
const SQUARE: f64 = 1e-5;
/// A point lies on a face to this.
const ON: f64 = 1e-6;
/// What a flange may fuse away unnoticed, mm³: less than a part can mean.
const CLASH: f64 = 1e-3;
/// How far a cutter's end runs on past what it cuts, mm: not a number a part sees, only
/// so no two faces of a boolean lie on one another where they need not. Far under any gap
/// a shop can cut, and it has to be: these cutters run past their panel every way, so one
/// any longer reaches across a corner's gap and notches the next wall.
/// They are plain prisms, so this short does no harm; a Normal Cut's wrapped walls need
/// more room to pass cleanly through a bend's cylinders (its `clear`).
const PAST: f64 = 0.01;

fn refuse(summary: impl Into<cad_words::Text>, message: impl Into<cad_words::Text>) -> BuildError {
    BuildError::new(summary, message)
}

/// A flange's frame: `v` along its edge, `x` out past it, `y` the way it goes,
/// from the outer face of the bend at 0 to the inner at the thickness.
#[derive(Clone, Copy, Debug)]
struct Frame {
    o: [f64; 3],
    d: [f64; 3],
    w: [f64; 3],
    up: [f64; 3],
}

impl Frame {
    fn at(&self, v: f64, x: f64, y: f64) -> [f64; 3] {
        add(
            add(add(self.o, scaled(self.d, v)), scaled(self.w, x)),
            scaled(self.up, y),
        )
    }

    /// Where a point lies along the edge and out past it.
    fn read(&self, p: [f64; 3]) -> [f64; 2] {
        let q = sub(p, self.o);
        [dot(q, self.d), dot(q, self.w)]
    }

    fn v_of(&self, p: [f64; 3]) -> f64 {
        dot(sub(p, self.o), self.d)
    }
}

/// A bend and its wall in a frame.
#[derive(Clone, Copy, Debug)]
struct Fold {
    frame: Frame,
    /// Where the bend starts: at `x = -s`.
    s: f64,
    r: f64,
    t: f64,
    /// Radians.
    theta: f64,
    /// The wall's straight, mm.
    height: f64,
}

impl Fold {
    /// Up the wall, away from the bend.
    fn along(&self) -> [f64; 3] {
        add(
            scaled(self.frame.w, self.theta.cos()),
            scaled(self.frame.up, self.theta.sin()),
        )
    }

    /// Out of the wall's outer face.
    fn out(&self) -> [f64; 3] {
        add(
            scaled(self.frame.w, self.theta.sin()),
            scaled(self.frame.up, -self.theta.cos()),
        )
    }

    /// Where the bend ends on its inner face, at `v` = 0.
    fn wall_origin(&self) -> [f64; 3] {
        self.frame.at(
            0.0,
            -self.s + self.r * self.theta.sin(),
            self.t + self.r - self.r * self.theta.cos(),
        )
    }

    /// The wall's inner face: `(v, h)` coordinates, `h` up the wall from the bend.
    fn wall_plane(&self) -> Plane {
        let (x_axis, y_axis) = (self.frame.d, self.along());
        Plane {
            origin: self.wall_origin(),
            x_axis,
            y_axis,
            normal: cross(x_axis, y_axis),
        }
    }

    /// The panel's plane at `y`: `(v, x)` coordinates.
    fn panel_plane(&self, y: f64) -> Plane {
        let (x_axis, y_axis) = (self.frame.d, self.frame.w);
        Plane {
            origin: self.frame.at(0.0, 0.0, y),
            x_axis,
            y_axis,
            normal: cross(x_axis, y_axis),
        }
    }

    /// A plane across the bend at `v`: `(x, y)` coordinates.
    fn section_plane(&self, v: f64) -> Plane {
        let (x_axis, y_axis) = (self.frame.w, self.frame.up);
        Plane {
            origin: self.frame.at(v, 0.0, 0.0),
            x_axis,
            y_axis,
            normal: cross(x_axis, y_axis),
        }
    }

    /// Its section between radii, the whole angle round.
    fn section(&self, inner: f64, outer: f64) -> Vec<Cv> {
        let c = [-self.s, self.t + self.r];
        let start = -FRAC_PI_2;
        let at = |r: f64, a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
        let end = start + self.theta;
        vec![
            Cv::Arc {
                c,
                r: outer,
                a0: start,
                sweep: self.theta,
            },
            Cv::Line(at(outer, end), at(inner, end)),
            Cv::Arc {
                c,
                r: inner,
                a0: end,
                sweep: -self.theta,
            },
            Cv::Line(at(inner, start), at(outer, start)),
        ]
    }
}

/// Where a wall ends, along the edge: `v = at + slope * h`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct EndLine {
    at: f64,
    slope: f64,
}

impl EndLine {
    fn square(at: f64) -> EndLine {
        EndLine { at, slope: 0.0 }
    }

    fn v(&self, h: f64) -> f64 {
        self.at + self.slope * h
    }
}

/// An edge of the sheet as a line, which outlasts its number.
#[derive(Clone, Copy, Debug)]
struct Line {
    /// Its lower end and how long it was when picked.
    low: [f64; 3],
    length: f64,
    d: [f64; 3],
    /// Out of the face it was picked on.
    normal: [f64; 3],
    /// Out of the wall beside it.
    wall: [f64; 3],
}

/// One way along a line, whichever way it was drawn: its first sizeable
/// component positive.
fn settled(d: [f64; 3]) -> [f64; 3] {
    for c in d {
        if c.abs() > SQUARE {
            return if c > 0.0 { d } else { scaled(d, -1.0) };
        }
    }
    d
}

fn is_plane(f: &cad_occt::FaceInfo) -> bool {
    f.surface == 0
}

fn is_cylinder(f: &cad_occt::FaceInfo) -> bool {
    f.surface == 1
}

fn face_shape(shape: &NamedShape, f: u32) -> Result<cad_occt::Shape, BuildError> {
    shape
        .shape
        .sub_shape(Kind::Face, f)
        .map_err(|e| occt_failure(e, words::DOES_NOT_BUILD, words::A_FACE_OF_THE_SHEET_COULD))
}

/// Whether the sheet is its thickness below `p`, a point of face `a`.
fn thick_below(
    shape: &NamedShape,
    a: u32,
    p: [f64; 3],
    thickness: f64,
) -> Result<bool, BuildError> {
    let t = &shape.topology;
    let info = &t.faces[a as usize - 1];
    let n = info.direction;
    if face_shape(shape, a)?
        .distances_of(&[p])
        .ok()
        .and_then(|d| d.first().copied())
        .is_none_or(|d| d > ON)
    {
        return Ok(false);
    }
    let q = add(p, scaled(n, -thickness));
    for i in 1..=t.faces.len() as u32 {
        let f = &t.faces[i as usize - 1];
        if !is_plane(f) || dot(f.direction, n) > -1.0 + SQUARE {
            continue;
        }
        if dot(sub(q, f.location), f.direction).abs() > ON {
            continue;
        }
        if face_shape(shape, i)?
            .distances_of(&[q])
            .ok()
            .and_then(|d| d.first().copied())
            .is_some_and(|d| d <= ON)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The line of a picked edge, with which of its faces is the panel's.
fn line_of(shape: &NamedShape, sheet: &Sheet, edge: u32) -> Result<Line, BuildError> {
    let t = &shape.topology;
    let e = &t.edges[edge as usize - 1];
    let not_straight = || refuse(words::NOT_A_SHEET_EDGE, words::A_FLANGE_GOES_ON_A_STRAIGHT);
    if e.degenerated || e.curve != 0 {
        return Err(not_straight());
    }
    let faces = t.faces_of_edge(edge);
    let [f, g] = faces else {
        return Err(not_straight());
    };
    let (ff, fg) = (&t.faces[*f as usize - 1], &t.faces[*g as usize - 1]);
    if is_cylinder(ff) || is_cylinder(fg) {
        return Err(refuse(
            words::ALREADY_BENT,
            words::THAT_EDGE_IS_WHERE_A_BEND,
        ));
    }
    if !is_plane(ff) || !is_plane(fg) {
        return Err(not_straight());
    }
    if dot(ff.direction, fg.direction).abs() > SQUARE {
        return Err(refuse(words::NOT_SQUARE, words::THE_WALL_AT_THAT_EDGE_IS));
    }
    let probe = (sheet.thickness / 4.0).min(0.25);
    let mut panels = vec![];
    for (a, w) in [(*f, *g), (*g, *f)] {
        let (fa, fw) = (&t.faces[a as usize - 1], &t.faces[w as usize - 1]);
        let p = add(e.middle, scaled(fw.direction, -probe));
        if thick_below(shape, a, p, sheet.thickness)? {
            panels.push((a, fa.direction, fw.direction));
        }
    }
    let (normal, wall) = match panels.as_slice() {
        [] => {
            return Err(refuse(
                words::NOT_A_SHEET_EDGE,
                words::A_FLANGE_GOES_ALONG_THE_END,
            ));
        }
        [(_, n, w)] => (*n, *w),
        // a strip as narrow as it is thick: the larger face is the panel
        [(a, n, w), (b, m, x)] => {
            let area = |i: u32| shape.shape.face_props(i).map_or(0.0, |(a, _)| a);
            if area(*a) >= area(*b) {
                (*n, *w)
            } else {
                (*m, *x)
            }
        }
        _ => return Err(not_straight()),
    };
    let d = settled(e.direction);
    let d = unit(d).ok_or_else(not_straight)?;
    let low = if dot(sub(e.end, e.start), d) >= 0.0 {
        e.start
    } else {
        e.end
    };
    Ok(Line {
        low,
        length: e.length,
        d,
        normal,
        wall,
    })
}

/// The edge now on `line` where it was picked, else the longest there is on it,
/// and the face it is the panel's by. Corners only ever take its ends, so the
/// middle of what was picked stays on it; two flanges on one edge stay apart.
fn edge_on(shape: &NamedShape, line: &Line) -> Option<(u32, u32)> {
    let t = &shape.topology;
    let on_line = |p: [f64; 3]| {
        let q = sub(p, line.low);
        norm(sub(q, scaled(line.d, dot(q, line.d)))) < ON
    };
    let mut best: Option<(f64, u32, u32)> = None;
    for i in 1..=t.edges.len() as u32 {
        let e = &t.edges[i as usize - 1];
        if e.degenerated || e.curve != 0 || !on_line(e.start) || !on_line(e.end) {
            continue;
        }
        let panel = t.faces_of_edge(i).iter().copied().find(|f| {
            let info = &t.faces[*f as usize - 1];
            is_plane(info) && dot(info.direction, line.normal) > 1.0 - SQUARE
        });
        let Some(a) = panel else {
            continue;
        };
        let mid = line.length / 2.0;
        let (p, q) = (
            dot(sub(e.start, line.low), line.d),
            dot(sub(e.end, line.low), line.d),
        );
        if p.min(q) <= mid && p.max(q) >= mid {
            return Some((i, a));
        }
        if best.is_none_or(|b| e.length > b.0) {
            best = Some((e.length, i, a));
        }
    }
    best.map(|(_, e, a)| (e, a))
}

/// What is at one end of a flange.
#[derive(Clone, Debug)]
enum End {
    /// It stops inside the edge, or the panel carries on past the edge's end:
    /// a relief.
    Inside,
    /// A corner of the panel with nothing on it. `shrink`: how far in from the
    /// corner the bend's start line meets the panel's next edge, negative beyond
    /// it at an obtuse corner. `past`: how far beyond the corner the panel has
    /// material to cut.
    Plain { shrink: f64, past: f64 },
    /// Another bend starts along the panel's next edge.
    Next(Box<Neighbour>),
}

/// A bend already along the next edge of a panel, in a frame of its own: `v` = 0
/// at the corner's vertex, running towards the corner, `s` = 0.
#[derive(Clone, Debug)]
struct Neighbour {
    fold: Fold,
    bend: SheetBend,
    /// Its tangent line's end at the corner, in the panel.
    corner: [f64; 3],
    /// How far along `v` it runs, the bend and the wall.
    bend_end: f64,
    wall_end: f64,
}

/// What lies at `vertex` of the panel `a`, the end of `edge`. `toward` runs from
/// it along the edge.
#[allow(clippy::too_many_arguments)]
fn end_at(
    shape: &NamedShape,
    sheet: &Sheet,
    a: u32,
    edge: u32,
    vertex: u32,
    point: [f64; 3],
    toward: [f64; 3],
    w: [f64; 3],
    s: f64,
) -> Result<End, BuildError> {
    let t = &shape.topology;
    let of_panel = t.edges_of_face(a);
    let next = t
        .edges_of_vertex(vertex)
        .iter()
        .copied()
        .find(|e| *e != edge && of_panel.contains(e));
    let Some(next) = next else {
        return Ok(End::Plain {
            shrink: 0.0,
            past: 0.0,
        });
    };
    let n = &t.edges[next as usize - 1];
    let far = if norm(sub(n.start, point)) < norm(sub(n.end, point)) {
        n.end
    } else {
        n.start
    };
    if n.curve == 0 {
        let other = t.faces_of_edge(next).iter().copied().find(|f| *f != a);
        if let Some(c) = other
            && is_cylinder(&t.faces[c as usize - 1])
        {
            let Some(bend) = bend_of(sheet, &t.faces[c as usize - 1]) else {
                return Err(refuse(words::NOT_A_BEND, words::IT_MEETS_A_ROUND_AT_THAT));
            };
            return Ok(End::Next(Box::new(neighbour(
                shape, sheet, a, c, next, bend, point, far,
            )?)));
        }
        let Some(along) = unit(sub(far, point)) else {
            return Ok(End::Plain {
                shrink: 0.0,
                past: 0.0,
            });
        };
        // the panel goes on outward past the edge's end
        if dot(along, w) > SQUARE {
            return Ok(End::Inside);
        }
        // the bend runs along the whole of its start line on the panel: less
        // than the edge at an acute corner, more at an obtuse one, which leaves
        // no step for the next flange to find its way past
        let cos = dot(along, toward);
        let sin = norm(cross(along, toward));
        return Ok(End::Plain {
            shrink: if sin > SQUARE { s * cos / sin } else { 0.0 },
            past: dot(sub(far, point), scaled(toward, -1.0)).max(0.0),
        });
    }
    // a round corner: whatever of it lies in the way of the bend's start line
    Ok(End::Plain {
        shrink: 0.0,
        past: dot(sub(far, point), scaled(toward, -1.0)).max(0.0),
    })
}

/// The bend whose cylinder `c` meets panel `a` along `next`.
#[allow(clippy::too_many_arguments)]
fn neighbour(
    shape: &NamedShape,
    sheet: &Sheet,
    a: u32,
    c: u32,
    next: u32,
    bend: &SheetBend,
    corner: [f64; 3],
    far: [f64; 3],
) -> Result<Neighbour, BuildError> {
    let t = &shape.topology;
    let panel = &t.faces[a as usize - 1];
    let cyl = &t.faces[c as usize - 1];
    let lost = || refuse(words::NOT_A_BEND, words::THE_BEND_AT_THAT_CORNER_COULD);
    let d = unit(sub(corner, far)).ok_or_else(lost)?;
    let n = panel.direction;
    let mut w = unit(cross(n, d)).ok_or_else(lost)?;
    if dot(sub(cyl.centre, corner), w) < 0.0 {
        w = scaled(w, -1.0);
    }
    let on_inner = dot(sub(cyl.location, corner), n) > 0.0;
    let (up, y_panel) = if on_inner {
        (n, sheet.thickness)
    } else {
        (scaled(n, -1.0), 0.0)
    };
    let frame = Frame {
        o: add(corner, scaled(up, -y_panel)),
        d,
        w,
        up,
    };
    let theta = bend.angle.to_radians();
    let mut fold = Fold {
        frame,
        s: 0.0,
        r: bend.radius,
        t: sheet.thickness,
        theta,
        height: 0.0,
    };
    // the bend's far end, and the wall past it if it has one
    let mut bend_end = f64::NEG_INFINITY;
    for &e in t.edges_of_face(c) {
        let i = &t.edges[e as usize - 1];
        bend_end = bend_end.max(frame.v_of(i.start)).max(frame.v_of(i.end));
    }
    let mut wall_end = bend_end;
    let along = fold.along();
    let base = fold.wall_origin();
    for &e in t.edges_of_face(c) {
        if e == next {
            continue;
        }
        let i = &t.edges[e as usize - 1];
        if i.curve != 0 {
            continue;
        }
        for &g in t.faces_of_edge(e) {
            let f = &t.faces[g as usize - 1];
            if g == a || g == c || !is_plane(f) || dot(f.direction, fold.out()).abs() < 1.0 - SQUARE
            {
                continue;
            }
            for &k in t.edges_of_face(g) {
                let q = &t.edges[k as usize - 1];
                for p in [q.start, q.end] {
                    fold.height = fold.height.max(dot(sub(p, base), along));
                    wall_end = wall_end.max(frame.v_of(p));
                }
            }
        }
    }
    Ok(Neighbour {
        fold,
        bend: bend.clone(),
        corner,
        bend_end,
        wall_end,
    })
}

/// Where two walls end, along each: the line in each one's inner face parallel to
/// where those faces meet, back from it so the two are `gap` apart. `toward`
/// runs into each wall from the corner. None where the walls do not meet: their
/// faces parallel, or the line along an edge.
fn mitre(
    a: &Fold,
    toward_a: [f64; 3],
    b: &Fold,
    toward_b: [f64; 3],
    gap: f64,
) -> Option<(EndLine, EndLine)> {
    let inward = |f: &Fold| scaled(f.out(), -1.0);
    let (n1, n2) = (inward(a), inward(b));
    let (p1, p2) = (a.wall_origin(), b.wall_origin());
    let u = cross(n1, n2);
    let squared = dot(u, u);
    if squared < SQUARE * SQUARE {
        return None;
    }
    let (c1, c2) = (dot(n1, p1), dot(n2, p2));
    let meet = scaled(
        add(scaled(cross(n2, u), c1), scaled(cross(u, n1), c2)),
        1.0 / squared,
    );
    let dir = unit(u)?;
    let into = |n: [f64; 3], toward: [f64; 3]| {
        let r = unit(cross(dir, n))?;
        Some(if dot(r, toward) >= 0.0 {
            r
        } else {
            scaled(r, -1.0)
        })
    };
    let (r1, r2) = (into(n1, toward_a)?, into(n2, toward_b)?);
    let half = dot(r1, r2).clamp(-1.0, 1.0).acos() / 2.0;
    if half.sin() < SQUARE {
        return None;
    }
    let back = gap / (2.0 * half.sin());
    let line = |f: &Fold, r: [f64; 3]| {
        let q = add(meet, scaled(r, back));
        let (o, along, d) = (f.wall_origin(), f.along(), f.frame.d);
        let (dv, dh) = (dot(dir, d), dot(dir, along));
        if dh.abs() < SQUARE {
            return None;
        }
        let slope = dv / dh;
        let (v0, h0) = (dot(sub(q, o), d), dot(sub(q, o), along));
        Some(EndLine {
            at: v0 - h0 * slope,
            slope,
        })
    };
    Some((line(a, r1)?, line(b, r2)?))
}

/// A fold this far round goes back over its panel: a hem, which meets nothing at a
/// corner as a wall does. Radians, the 179° a flange stops at and a little.
const FOLDED_BACK: f64 = 179.5 * std::f64::consts::PI / 180.0;

/// The sizes everything in a flange comes from.
#[derive(Clone, Copy)]
struct Sizes {
    relief_width: f64,
    relief_depth: f64,
    corner: f64,
    gap: f64,
    hem: Option<HemFold>,
}

/// Builds tools under ids of their own: one feature's several flanges name the
/// same operations.
struct Tools<'a> {
    feature: u64,
    flange: usize,
    made: u64,
    cancel: &'a Cancel,
}

impl Tools<'_> {
    /// `curves` in `plane`, swept by `vector`.
    fn prism(
        &mut self,
        plane: &Plane,
        curves: &[Cv],
        vector: [f64; 3],
    ) -> Result<NamedShape, BuildError> {
        self.made += 1;
        let id = IdHasher::new("sheet.flange.tool")
            .number(self.feature)
            .number(self.flange as u64)
            .number(self.made)
            .finish()
            .0 as u64;
        let wire = closed_wire(id, curves, plane, [0.0; 3])?;
        let faces = crate::profile::faces_of(id, plane, &wire, self.cancel)?;
        let swept = prism(&faces.shape, vector, self.cancel).map_err(|e| {
            occt_failure(
                e,
                words::DOES_NOT_BUILD,
                words::THE_FLANGE_COULD_NOT_BE_BUILT,
            )
        })?;
        name(id, "sheet.tool", &[&faces], swept)
            .map(|tool| tool.owned_by(self.feature))
            .map_err(naming_failure)
    }
}

/// `pts` joined by straight lines and closed.
fn closed(pts: &[[f64; 2]]) -> Vec<Cv> {
    let mut out = vec![];
    for (i, p) in pts.iter().enumerate() {
        let q = pts[(i + 1) % pts.len()];
        if (p[0] - q[0]).hypot(p[1] - q[1]) > TINY {
            out.push(Cv::Line(*p, q));
        }
    }
    out
}

/// A cut that leaves what it does not reach alone, and says if it took nothing.
fn cut_by(
    feature: u64,
    label: &str,
    shape: &NamedShape,
    tool: &NamedShape,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    boolean_unchecked(
        feature,
        Boolean::Cut,
        label,
        words::FLANGE,
        &[shape],
        &[tool],
        cancel,
    )
}

/// A solid added, refused if it runs into what is there: a fuse would make that
/// quietly thicker than the sheet.
fn add_by(
    feature: u64,
    label: &str,
    shape: &NamedShape,
    tool: &NamedShape,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let was = shape.shape.volume().unwrap_or(0.0);
    let adds = tool.shape.volume().unwrap_or(0.0);
    let fused = boolean_unchecked(
        feature,
        Boolean::Fuse,
        label,
        words::FLANGE,
        &[shape],
        &[tool],
        cancel,
    )?;
    let now = fused.shape.volume().unwrap_or(0.0);
    if was + adds - now > CLASH {
        return Err(refuse(
            words::RUNS_INTO_THE_SHEET,
            words::IT_WOULD_RUN_INTO_THE_SHEET,
        ));
    }
    Ok(fused)
}

/// One neighbour made to meet the new flange: its bend stopped at `stop` and its
/// wall ended at `end`.
#[allow(clippy::too_many_arguments)]
fn trim_neighbour(
    feature: u64,
    k: usize,
    which: &str,
    n: &Neighbour,
    stop: f64,
    end: Option<EndLine>,
    shape: NamedShape,
    tools: &mut Tools<'_>,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let f = &n.fold;
    let mut out = shape;
    let margin = PAST;
    if n.bend_end > stop + TINY {
        // exactly the bend's angle round, a little beyond its faces: nothing of
        // the panel or wall it runs into
        let clear = (f.r / 2.0).min(f.t / 2.0);
        let curves = f.section(f.r - clear, f.r + f.t + clear);
        let reach = n.bend_end + margin - stop;
        let plane = f.section_plane(stop);
        let tool = tools.prism(&plane, &curves, scaled(f.frame.d, reach))?;
        out = cut_by(
            feature,
            &format!("flange.{k}.{which}.bend"),
            &out,
            &tool,
            cancel,
        )?;
    }
    let Some(end) = end else {
        return Ok(out);
    };
    if f.height <= TINY {
        return Ok(out);
    }
    let h = f.height;
    let wall = f.wall_plane();
    let top = h + margin;
    let far = n.wall_end.max(end.v(0.0)).max(end.v(top)) + margin;
    if end.v(0.0).min(end.v(h)) < n.wall_end - TINY {
        let curves = closed(&[[end.v(0.0), 0.0], [far, 0.0], [far, top], [end.v(top), top]]);
        let plane = Plane {
            origin: add(wall.origin, scaled(f.out(), -margin)),
            ..wall
        };
        let tool = tools.prism(&plane, &curves, scaled(f.out(), f.t + 2.0 * margin))?;
        out = cut_by(
            feature,
            &format!("flange.{k}.{which}.wall"),
            &out,
            &tool,
            cancel,
        )?;
    }
    // a wall leaning out is wider at its top than where it was built to
    let (at0, at1) = (end.v(0.0), end.v(h));
    if at0.max(at1) > n.wall_end + TINY {
        let old = n.wall_end;
        let pts: Vec<[f64; 2]> = if at0 > old + TINY && at1 > old + TINY {
            vec![[old, 0.0], [at0, 0.0], [at1, h], [old, h]]
        } else {
            let cross_h = (old - end.at) / end.slope;
            if at1 > old {
                vec![[old, cross_h], [at1, h], [old, h]]
            } else {
                vec![[old, 0.0], [at0, 0.0], [old, cross_h]]
            }
        };
        let tool = tools.prism(&wall, &closed(&pts), scaled(f.out(), f.t))?;
        out = add_by(
            feature,
            &format!("flange.{k}.{which}.grow"),
            &out,
            &tool,
            cancel,
        )?;
    }
    Ok(out)
}

/// What goes into the cut's outline at one end of a flange, from the panel's
/// edge inward to the bend's start line, in `(v, x)`. `sign` is -1 at the lower
/// end, +1 at the higher; `at` is where the bend ends.
#[allow(clippy::too_many_arguments)]
fn relief_outline(
    kind: ReliefKind,
    at: f64,
    sign: f64,
    s: f64,
    width: f64,
    depth: f64,
    top: f64,
) -> Vec<Cv> {
    let side = at + sign * width;
    let chord = |a: [f64; 2], b: [f64; 2]| Cv::Line(a, b);
    match kind {
        ReliefKind::Tear => vec![chord([side, top], [side, -s]), chord([side, -s], [at, -s])],
        ReliefKind::Rectangular => vec![
            chord([side, top], [side, -s - depth]),
            chord([side, -s - depth], [at, -s - depth]),
            chord([at, -s - depth], [at, -s]),
        ],
        ReliefKind::Obround => {
            // its round end the width across, its far point at the depth
            let radius = width / 2.0;
            let depth = depth.max(radius);
            let y = -s - depth + radius;
            let centre = [at + sign * radius, y];
            let (a0, sweep) = if sign < 0.0 {
                (std::f64::consts::PI, std::f64::consts::PI)
            } else {
                (0.0, -std::f64::consts::PI)
            };
            vec![
                chord([side, top], [side, y]),
                Cv::Arc {
                    c: centre,
                    r: radius,
                    a0,
                    sweep,
                },
                chord([at, y], [at, -s]),
            ]
        }
    }
}

/// What the cut's outline takes where two bends meet, from `a` on one bend's start
/// line to `b` on the other's. Square: in to `tip` and out again, so the panel loses
/// a square. Round: an arc round where the start lines cross, square to both, so
/// each bend's end runs straight on into it and the corner has nothing sharp to
/// tear from. The bends end at `a` and `b` either way; a tear makes them all one
/// point, and nothing is cut.
fn corner_outline(
    kind: ReliefKind,
    a: [f64; 2],
    tip: [f64; 2],
    b: [f64; 2],
    round_at: [f64; 2],
) -> Vec<Cv> {
    let r = (a[0] - round_at[0]).hypot(a[1] - round_at[1]);
    if kind != ReliefKind::Obround || r <= TINY {
        return vec![Cv::Line(a, tip), Cv::Line(tip, b)];
    }
    let a0 = (a[1] - round_at[1]).atan2(a[0] - round_at[0]);
    let a1 = (b[1] - round_at[1]).atan2(b[0] - round_at[0]);
    let mut sweep = (a1 - a0).rem_euclid(std::f64::consts::TAU);
    if sweep > std::f64::consts::PI {
        sweep -= std::f64::consts::TAU;
    }
    vec![Cv::Arc {
        c: round_at,
        r,
        a0,
        sweep,
    }]
}

/// `cvs` run the other way.
fn reversed(cvs: Vec<Cv>) -> Vec<Cv> {
    cvs.into_iter()
        .rev()
        .map(|c| match c {
            Cv::Line(a, b) => Cv::Line(b, a),
            Cv::Arc { c, r, a0, sweep } => Cv::Arc {
                c,
                r,
                a0: a0 + sweep,
                sweep: -sweep,
            },
        })
        .collect()
}

/// One edge's flange, on the shape and record so far.
#[allow(clippy::too_many_arguments)]
fn one_flange(
    feature: u64,
    k: usize,
    x: &EdgeFlange,
    line: &Line,
    radius: f64,
    sizes: Sizes,
    shape: NamedShape,
    sheet: &mut Sheet,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let t_sheet = sheet.thickness;
    let gone = || refuse(words::EDGE_GONE, words::AN_EDGE_IT_WAS_GIVEN_IS);
    let (edge, panel) = edge_on(&shape, line).ok_or_else(gone)?;
    let t = &shape.topology;
    let e = &t.edges[edge as usize - 1];

    let up = if x.flip {
        scaled(line.normal, -1.0)
    } else {
        line.normal
    };
    let y_panel = if x.flip { 0.0 } else { t_sheet };
    let frame = Frame {
        o: add(line.low, scaled(up, -y_panel)),
        d: line.d,
        w: line.wall,
        up,
    };
    let theta = x.angle.to_radians();
    let half = (theta / 2.0).tan();
    let s = match (sizes.hem, x.position) {
        (Some(h), _) if h.outside => 0.0,
        (Some(_), _) => radius + t_sheet,
        (None, FlangePosition::MaterialInside) => (radius + t_sheet) * half,
        (None, FlangePosition::MaterialOutside) => radius * half,
        (None, FlangePosition::BendOutside) => 0.0,
    };
    let height = match sizes.hem {
        Some(h) => h.height,
        None => {
            x.length
                - match x.from {
                    FlangeFrom::OuterSharp => (radius + t_sheet) * half,
                    FlangeFrom::InnerSharp => radius * half,
                    FlangeFrom::Tangent => 0.0,
                }
        }
    };
    if sizes.hem.is_none() && height <= TINY {
        let least = x.length - height;
        return Err(refuse(
            words::TOO_SHORT,
            words::a_flange_this_length_is_all(super::trimmed(least)),
        ));
    }
    let fold = Fold {
        frame,
        s,
        r: radius,
        t: t_sheet,
        theta,
        height,
    };

    // how far the edge runs now, and each of its ends
    let (mut lo_vertex, mut hi_vertex) = (e.first_vertex, e.last_vertex);
    let (mut lo_point, mut hi_point) = (e.start, e.end);
    if frame.v_of(lo_point) > frame.v_of(hi_point) {
        std::mem::swap(&mut lo_vertex, &mut hi_vertex);
        std::mem::swap(&mut lo_point, &mut hi_point);
    }
    let (edge_lo, edge_hi) = (frame.v_of(lo_point), frame.v_of(hi_point));
    let inside_low = x.start_offset > TINY && x.start_offset > edge_lo;
    let inside_high = x.end_offset > TINY && line.length - x.end_offset < edge_hi;
    let end_low = if inside_low {
        End::Inside
    } else {
        end_at(
            &shape, sheet, panel, edge, lo_vertex, lo_point, line.d, line.wall, s,
        )?
    };
    let end_high = if inside_high {
        End::Inside
    } else {
        end_at(
            &shape,
            sheet,
            panel,
            edge,
            hi_vertex,
            hi_point,
            scaled(line.d, -1.0),
            line.wall,
            s,
        )?
    };

    // where the corners are, the bend's ends and the wall's
    let top = PAST;
    let c = sizes.corner;
    struct Met {
        n: Box<Neighbour>,
        stop_new: f64,
        stop_old: f64,
        t2: [f64; 2],
        tp: [f64; 2],
        t1: [f64; 2],
        /// Where the two bends' start lines cross: a round relief's centre.
        round_at: [f64; 2],
        q: [f64; 2],
        wall_new: EndLine,
        wall_old: Option<EndLine>,
    }
    let at_corner = |n: Box<Neighbour>, sign: f64| -> Result<Met, BuildError> {
        if sizes.hem.is_some() || n.fold.theta >= FOLDED_BACK {
            return Err(refuse(
                words::HEM_AT_A_CORNER,
                words::A_HEM_CANNOT_MEET_ANOTHER_FOLD,
            ));
        }
        let wn = n.fold.frame.w;
        let (wv, wx) = (dot(wn, line.d), dot(wn, line.wall));
        if wv * sign <= SQUARE {
            return Err(refuse(
                words::INSIDE_CORNER,
                words::FLANGES_MEETING_AT_AN_INSIDE_CORNER,
            ));
        }
        let p = frame.read(n.corner);
        let off = -s - c;
        let v = p[0] + (-c - (off - p[1]) * wx) / wv;
        let tp = [v, off];
        let t2 = [v, -s];
        let t1 = [tp[0] + wv * c, tp[1] + wx * c];
        let round_at = [t1[0] + (t1[1] + s) * wx / wv, -s];
        let t1_3 = frame.at(t1[0], t1[1], y_panel);
        let stop_old = n.fold.frame.v_of(t1_3);
        let (dv, dx) = (dot(n.fold.frame.d, line.d), dot(n.fold.frame.d, line.wall));
        let q = [p[0] + dv * top, p[1] + dx * top];
        let toward_new = scaled(line.d, -sign);
        let toward_old = scaled(n.fold.frame.d, -1.0);
        let same_way = dot(n.fold.frame.up, up) > 0.0;
        let lines = if same_way && n.fold.height > TINY {
            mitre(&fold, toward_new, &n.fold, toward_old, sizes.gap)
        } else {
            None
        };
        Ok(Met {
            stop_new: v,
            stop_old,
            t2,
            tp,
            t1,
            round_at,
            q,
            wall_new: lines.map_or(EndLine::square(v), |l| l.0),
            wall_old: lines.map(|l| l.1),
            n,
        })
    };
    let met_low = match end_low.clone() {
        End::Next(n) => Some(at_corner(n, -1.0)?),
        _ => None,
    };
    let met_high = match end_high.clone() {
        End::Next(n) => Some(at_corner(n, 1.0)?),
        _ => None,
    };

    let bend_low = match (&end_low, &met_low) {
        (_, Some(m)) => m.stop_new,
        (End::Inside, _) => x.start_offset.max(edge_lo),
        (End::Plain { shrink, .. }, _) => edge_lo + shrink,
        _ => edge_lo,
    };
    let bend_high = match (&end_high, &met_high) {
        (_, Some(m)) => m.stop_new,
        (End::Inside, _) => (line.length - x.end_offset).min(edge_hi),
        (End::Plain { shrink, .. }, _) => edge_hi - shrink,
        _ => edge_hi,
    };
    if bend_high - bend_low <= TINY {
        return Err(refuse(
            words::TOO_SHORT,
            words::NOTHING_IS_LEFT_OF_THAT_EDGE,
        ));
    }
    let wall_low = met_low
        .as_ref()
        .map_or(EndLine::square(bend_low), |m| m.wall_new);
    let wall_high = met_high
        .as_ref()
        .map_or(EndLine::square(bend_high), |m| m.wall_new);
    if wall_high.v(0.0) - wall_low.v(0.0) <= TINY
        || wall_high.v(height) - wall_low.v(height) <= TINY
    {
        return Err(refuse(
            words::TOO_SHORT,
            words::ITS_CORNERS_LEAVE_NOTHING_OF_THE,
        ));
    }

    // the bend's start line has to be on the panel, all along
    let face = face_shape(&shape, panel)?;
    let probes: Vec<[f64; 3]> = (0..7)
        .map(|i| {
            let f = (i as f64 + 0.5) / 7.0;
            frame.at(bend_low + (bend_high - bend_low) * f, -s, y_panel)
        })
        .collect();
    let on_panel = face
        .distances_of(&probes)
        .map_err(|e| occt_failure(e, words::DOES_NOT_BUILD, words::A_FACE_OF_THE_SHEET_COULD))?;
    if on_panel.iter().any(|d| *d > ON) {
        return Err(refuse(
            words::PANEL_TOO_NARROW,
            words::THE_PANEL_IS_TOO_NARROW_FOR,
        ));
    }

    let mut tools = Tools {
        feature,
        flange: k,
        made: 0,
        cancel,
    };
    let mut out = shape.clone();
    // what it meets first, so the cut of the panel leaves only what it should
    if let Some(m) = &met_low {
        out = trim_neighbour(
            feature, k, "low", &m.n, m.stop_old, m.wall_old, out, &mut tools, cancel,
        )?;
    }
    if let Some(m) = &met_high {
        out = trim_neighbour(
            feature, k, "high", &m.n, m.stop_old, m.wall_old, out, &mut tools, cancel,
        )?;
    }

    // the panel cut back to where the bend starts, and its reliefs
    let needs_relief = s > TINY;
    // the cutter stops just past the panel's edge: any further and it takes whatever lies
    // beyond a gap, the far side of a slot
    let far_top = |_: &End| top;
    let mut outline: Vec<Cv> = vec![];
    match (&end_low, &met_low) {
        (_, Some(m)) => {
            outline.push(Cv::Line(m.q, frame.read(m.n.corner)));
            outline.push(Cv::Line(frame.read(m.n.corner), m.t1));
            outline.extend(corner_outline(x.relief, m.t1, m.tp, m.t2, m.round_at));
        }
        (End::Inside, _) if needs_relief => {
            outline.extend(relief_outline(
                x.relief,
                bend_low,
                -1.0,
                s,
                sizes.relief_width,
                sizes.relief_depth,
                far_top(&end_low),
            ));
        }
        (End::Plain { past: over, .. }, _) => {
            let lo = edge_lo - over - top;
            outline.push(Cv::Line([lo, top], [lo, -s]));
            outline.push(Cv::Line([lo, -s], [bend_low, -s]));
        }
        _ => {}
    }
    outline.push(Cv::Line([bend_low, -s], [bend_high, -s]));
    match (&end_high, &met_high) {
        (_, Some(m)) => {
            outline.extend(corner_outline(x.relief, m.t2, m.tp, m.t1, m.round_at));
            outline.push(Cv::Line(m.t1, frame.read(m.n.corner)));
            outline.push(Cv::Line(frame.read(m.n.corner), m.q));
        }
        (End::Inside, _) if needs_relief => {
            outline.extend(reversed(relief_outline(
                x.relief,
                bend_high,
                1.0,
                s,
                sizes.relief_width,
                sizes.relief_depth,
                far_top(&end_high),
            )));
        }
        (End::Plain { past: over, .. }, _) => {
            let hi = edge_hi + over + top;
            outline.push(Cv::Line([bend_high, -s], [hi, -s]));
            outline.push(Cv::Line([hi, -s], [hi, top]));
        }
        _ => {}
    }
    let takes_panel = s > TINY || c > TINY;
    if takes_panel && (s > TINY || met_low.is_some() || met_high.is_some()) {
        // closed along the far side, out past the edge
        let (first, last) = (start_of(&outline), end_of(&outline));
        if let (Some(a), Some(b)) = (first, last) {
            outline.push(Cv::Line(b, a));
            let outline: Vec<Cv> = outline
                .into_iter()
                .filter(|c| !matches!(c, Cv::Line(a, b) if (a[0]-b[0]).hypot(a[1]-b[1]) < TINY))
                .collect();
            let plane = fold.panel_plane(-top);
            let tool = tools.prism(&plane, &outline, scaled(up, t_sheet + 2.0 * top))?;
            out = cut_by(feature, &format!("flange.{k}.panel"), &out, &tool, cancel)?;
        }
    }

    // the bend and its wall
    let bend = tools.prism(
        &fold.section_plane(bend_low),
        &fold.section(radius, radius + t_sheet),
        scaled(line.d, bend_high - bend_low),
    )?;
    out = add_by(feature, &format!("flange.{k}.bend"), &out, &bend, cancel)?;
    // (a rolled hem has none)
    if height > TINY {
        let wall = tools.prism(
            &fold.wall_plane(),
            &closed(&[
                [wall_low.v(0.0), 0.0],
                [wall_high.v(0.0), 0.0],
                [wall_high.v(height), height],
                [wall_low.v(height), height],
            ]),
            scaled(fold.out(), t_sheet),
        )?;
        out = add_by(feature, &format!("flange.{k}.wall"), &out, &wall, cancel)?;
    }
    let out = refined(feature, &format!("flange.{k}.refine"), &out, words::FLANGE)?;
    if out.shape.solids() != 1 {
        return Err(refuse(
            words::DOES_NOT_BUILD,
            words::THE_FLANGE_WOULD_LEAVE_THE_SHEET,
        ));
    }

    // the record: the bends it met now run less far, and it has its own
    for m in met_low.iter().chain(met_high.iter()) {
        if let Some(b) = sheet.bends.iter_mut().find(|b| b.id == m.n.bend.id)
            && let Some(axis) = unit(b.axis)
        {
            let stop = frame.at(m.t1[0], m.t1[1], y_panel);
            let at = dot(sub(stop, b.origin), axis);
            let towards_high = dot(m.n.fold.frame.d, axis) > 0.0;
            let [low, high] = b.span.unwrap_or([f64::NEG_INFINITY, f64::INFINITY]);
            b.span = Some(if towards_high {
                [low, at.min(high)]
            } else {
                [at.max(low), high]
            });
        }
    }
    let id = IdHasher::new("sheet.bend.flange")
        .number(feature)
        .number(k as u64)
        .finish()
        .0 as u64;
    // what the checks hold to their limits: the reliefs this bend's ends took
    let relief = super::BendRelief {
        width: sizes.relief_width,
        depth: sizes.relief_depth,
    };
    let reliefs = [
        (&end_low, met_low.is_some()),
        (&end_high, met_high.is_some()),
    ]
    .into_iter()
    .filter(|(end, met)| !*met && matches!(end, End::Inside) && needs_relief)
    .map(|_| relief)
    .collect();
    sheet.bends.push(SheetBend {
        id,
        origin: frame.at(0.0, -s, t_sheet + radius),
        axis: line.d,
        radius,
        angle: x.angle,
        span: Some([bend_low, bend_high]),
        made_by: feature,
        reliefs,
    });
    Ok(out)
}

fn start_of(cvs: &[Cv]) -> Option<[f64; 2]> {
    match cvs.first()? {
        Cv::Line(a, _) => Some(*a),
        Cv::Arc { c, r, a0, .. } => Some([c[0] + r * a0.cos(), c[1] + r * a0.sin()]),
    }
}

fn end_of(cvs: &[Cv]) -> Option<[f64; 2]> {
    match cvs.last()? {
        Cv::Line(_, b) => Some(*b),
        Cv::Arc { c, r, a0, sweep } => {
            Some([c[0] + r * (a0 + sweep).cos(), c[1] + r * (a0 + sweep).sin()])
        }
    }
}

/// Flanges on a sheet's edges, and what they add of their own: what a tool shows
/// see-through over the part as it was, whose edges stay there to click.
pub fn edge_flange(
    feature: u64,
    x: &EdgeFlange,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    if !x.length.is_finite() || x.length <= 0.0 {
        return Err(refuse(words::NO_LENGTH, words::TYPE_HOW_LONG_THE_FLANGE_IS));
    }
    if !x.angle.is_finite() || x.angle <= 0.0 || x.angle > 179.0 {
        return Err(refuse(words::NO_ANGLE, words::A_FLANGES_ANGLE_IS_MORE_THAN));
    }
    build_flanges(feature, x, None, cx, cancel)
}

/// What makes a flange a hem (`hem.rs`): where its fold starts and how much straight it
/// has are its own, past the angle the flange's formulas hold to.
#[derive(Clone, Copy, Debug)]
pub(super) struct HemFold {
    pub outside: bool,
    pub height: f64,
}

/// Builds each edge's fold, a hem's or a flange's.
pub(super) fn build_flanges(
    feature: u64,
    x: &EdgeFlange,
    hem: Option<HemFold>,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    if x.radius.is_some_and(|r| !r.is_finite() || r <= 0.0) {
        return Err(refuse(words::NO_RADIUS, words::A_BEND_RADIUS_MUST_BE_MORE));
    }
    if !x.start_offset.is_finite()
        || !x.end_offset.is_finite()
        || x.start_offset < 0.0
        || x.end_offset < 0.0
    {
        return Err(refuse(
            words::BAD_OFFSET,
            words::AN_EDGES_OFFSET_CANNOT_BE_NEGATIVE,
        ));
    }
    if !x.gap.is_finite() || x.gap <= 0.0 {
        return Err(refuse(words::NO_GAP, words::WALLS_AT_A_CORNER_NEED_A));
    }
    if x.edges.is_empty() {
        return Err(refuse(words::NO_EDGES, words::PICK_THE_EDGES_TO_FLANGE));
    }
    let (picks, body, found) = edges_of(cx, &x.edges, words::THE_EDGE_IT_FLANGES);
    if let Some(e) = refused(&picks) {
        return Err(e);
    }
    let body = body.ok_or_else(|| {
        refuse(
            words::MISSING_GEOMETRY,
            words::SOMETHING_IT_WAS_GIVEN_IS_GONE,
        )
    })?;
    let Some(sheet) = body.sheet.as_deref() else {
        return Err(refuse(
            words::NOT_SHEET_METAL,
            words::EDGE_FLANGE_WORKS_ON_A_SHEET,
        ));
    };
    let mut sheet = sheet.clone();
    let radius = x.radius.unwrap_or(sheet.radius);
    if radius <= 0.0 {
        return Err(refuse(
            words::NO_RADIUS,
            words::TYPE_THE_FLANGES_BEND_RADIUS,
        ));
    }
    BendShape::new(x.angle, radius, sheet.thickness)
        .and_then(|s| s.length(&sheet.rule))
        .map_err(|e| refuse(words::BEND_RULE, e.text()))?;
    let t = sheet.thickness;
    let positive = |v: Option<f64>, why: cad_words::Msg| match v {
        Some(v) if !v.is_finite() || v <= 0.0 => Err(refuse(words::BAD_RELIEF, why)),
        _ => Ok(()),
    };
    positive(x.relief_width, words::A_RELIEFS_WIDTH_MUST_BE_MORE)?;
    positive(x.relief_depth, words::A_RELIEFS_DEPTH_MUST_BE_MORE)?;
    let width = x.relief_width.unwrap_or(match x.relief {
        ReliefKind::Tear => t / 10.0,
        _ => t,
    });
    let depth = x.relief_depth.unwrap_or(t);
    let sizes = Sizes {
        relief_width: width,
        relief_depth: depth,
        corner: match x.relief {
            ReliefKind::Tear => 0.0,
            _ => depth,
        },
        gap: x.gap,
        hem,
    };
    let lines: Vec<Line> = found
        .iter()
        .map(|(_, i)| line_of(&body.shape, &sheet, *i))
        .collect::<Result<_, _>>()?;
    let mut shape = body.shape.clone();
    for (k, line) in lines.iter().enumerate() {
        shape = one_flange(
            feature, k, x, line, radius, sizes, shape, &mut sheet, cancel,
        )?;
    }
    let mut out = cx.bodies.with(body.id, feature, shape);
    for b in &mut out.0 {
        if b.id == body.id {
            b.sheet = Some(std::sync::Arc::new(sheet.clone()));
        }
    }
    Ok(out)
}

/// Where a flange's length is read from on `edge` of the body before it, and the
/// way it runs: what its arrow is drawn from, so a drag and the number agree.
pub fn flange_handle(
    body: &crate::bodies::Body,
    edge: u32,
    x: &EdgeFlange,
) -> Option<([f64; 3], [f64; 3])> {
    let sheet = body.sheet.as_deref()?;
    let line = line_of(&body.shape, sheet, edge).ok()?;
    let r = x.radius.unwrap_or(sheet.radius);
    let t = sheet.thickness;
    let theta = x.angle.to_radians();
    let half = (theta / 2.0).tan();
    let up = if x.flip {
        scaled(line.normal, -1.0)
    } else {
        line.normal
    };
    let y_panel = if x.flip { 0.0 } else { t };
    let frame = Frame {
        o: add(line.low, scaled(up, -y_panel)),
        d: line.d,
        w: line.wall,
        up,
    };
    let s = match x.position {
        FlangePosition::MaterialInside => (r + t) * half,
        FlangePosition::MaterialOutside => r * half,
        FlangePosition::BendOutside => 0.0,
    };
    let fold = Fold {
        frame,
        s,
        r,
        t,
        theta,
        height: 0.0,
    };
    let v = (x.start_offset + line.length - x.end_offset) / 2.0;
    let at = match x.from {
        FlangeFrom::OuterSharp => frame.at(v, -s + (r + t) * half, 0.0),
        FlangeFrom::InnerSharp => frame.at(v, -s + r * half, t),
        FlangeFrom::Tangent => add(fold.wall_origin(), scaled(line.d, v)),
    };
    Some((at, fold.along()))
}
