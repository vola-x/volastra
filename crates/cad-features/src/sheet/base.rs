//! Base Flange: what starts a sheet metal body. A closed
//! profile is a plate of the thickness. An open one is a section: both faces
//! of the sheet are worked out in the sketch's plane, each sharp corner a bend
//! at the inner radius and each arc a bend at its own, then swept by a depth.
//!
//! Sweeping the section whole, rather than fusing panels and bends, leaves each
//! bend a true cylinder with an exact edge at each tangent line and nothing for
//! a boolean's tolerance to move.

use super::{Sheet, SheetBend, cross};
use crate::bodies::{Bodies, Body, naming_failure, occt_failure};
use crate::extrude::Profile;
use crate::profile::{faces_of, inside_points};
use crate::sketch::Plane;
use cad_core::sheet_metal::{BendRule, BendShape};
use cad_model::{BuildError, ObjectId};
use cad_occt::geom::{Curve, Frame};
use cad_occt::{Cancel, Shape, prism, transform, translation};
use cad_topo::{NamedShape, name, name_sketch};
use cad_words::features::sheet_base as words;
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

/// Where the thickness goes from the sketch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetSide {
    /// A closed profile: along its normal. An open one: to the left going
    /// along its curves.
    #[default]
    One,
    /// The other way.
    Two,
    /// Half each way.
    Mid,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BaseFlange {
    pub profile: Profile,
    /// mm.
    pub thickness: f64,
    /// The inner radius of a sharp corner's bend, mm.
    pub radius: f64,
    pub rule: BendRule,
    #[serde(default)]
    pub side: SheetSide,
    /// An open profile's sweep, mm, signed along the sketch's normal.
    #[serde(default)]
    pub depth: f64,
    /// An open profile's sweep half each way.
    #[serde(default)]
    pub mid_depth: bool,
}

/// Turns smaller than this are straight on: a sketch's collinear lines, a
/// tangent line and arc. An angle's worth of a micrometre over a metre.
const STRAIGHT: f64 = 1e-6;
/// Shorter than this a straight between two bends is none: they meet.
const NO_LENGTH: f64 = 1e-6;

fn refuse(summary: impl Into<cad_words::Text>, message: impl Into<cad_words::Text>) -> BuildError {
    BuildError::new(summary, message)
}

/// A curve of the section, in the sketch's coordinates.
#[derive(Clone, Copy, Debug)]
pub(super) enum Cv {
    Line([f64; 2], [f64; 2]),
    Arc {
        c: [f64; 2],
        r: f64,
        /// The angle it starts at, and how far it turns: signed.
        a0: f64,
        sweep: f64,
    },
}

impl Cv {
    fn start_tangent(&self) -> [f64; 2] {
        match *self {
            Cv::Line(a, b) => unit2(sub2(b, a)),
            Cv::Arc { a0, sweep, .. } => {
                let s = sweep.signum();
                [-a0.sin() * s, a0.cos() * s]
            }
        }
    }

    fn end_tangent(&self) -> [f64; 2] {
        match *self {
            Cv::Line(a, b) => unit2(sub2(b, a)),
            Cv::Arc { a0, sweep, .. } => {
                let (e, s) = (a0 + sweep, sweep.signum());
                [-e.sin() * s, e.cos() * s]
            }
        }
    }
}

fn sub2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn unit2(a: [f64; 2]) -> [f64; 2] {
    let n = a[0].hypot(a[1]);
    [a[0] / n, a[1] / n]
}

fn left(d: [f64; 2]) -> [f64; 2] {
    [-d[1], d[0]]
}

fn along(p: [f64; 2], d: [f64; 2], s: f64) -> [f64; 2] {
    [p[0] + d[0] * s, p[1] + d[1] * s]
}

/// A plane's normal: its x by its y.
fn normal_of(plane: &Plane) -> [f64; 3] {
    cross(plane.x_axis, plane.y_axis)
}

/// The sketch's open curves in order along the chain they make; `None` when
/// every curve closes on itself (a plate). Refuses what is neither.
fn chain(wires: &NamedShape, plane: &Plane) -> Result<Option<Vec<Cv>>, BuildError> {
    let t = &wires.topology;
    let edges: Vec<usize> = (0..t.edges.len())
        .filter(|&i| !t.edges[i].degenerated)
        .collect();
    let mut ends: std::collections::HashMap<u32, Vec<usize>> = Default::default();
    for &i in &edges {
        ends.entry(t.edges[i].first_vertex).or_default().push(i);
        ends.entry(t.edges[i].last_vertex).or_default().push(i);
    }
    let open: Vec<u32> = ends
        .iter()
        .filter(|(_, v)| v.len() == 1)
        .map(|(k, _)| *k)
        .collect();
    if ends.values().any(|v| v.len() > 2) {
        return Err(refuse(
            words::BRANCHED_PROFILE,
            words::ITS_PROFILE_BRANCHES_A_SHEETS_PROFILE,
        ));
    }
    if open.is_empty() {
        return Ok(None);
    }
    if open.len() != 2 {
        return Err(refuse(
            words::SEVERAL_PROFILES,
            words::ITS_SKETCH_HAS_SEVERAL_OPEN_CHAINS,
        ));
    }
    // from its lower vertex number, so a rebuild goes the same way round
    let mut at = *open.iter().min().expect("two ends");
    let mut used = vec![false; t.edges.len()];
    let mut out = vec![];
    while let Some(&i) = ends[&at].iter().find(|&&i| !used[i]) {
        used[i] = true;
        let e = &t.edges[i];
        let forward = e.first_vertex == at;
        at = if forward {
            e.last_vertex
        } else {
            e.first_vertex
        };
        let (start, end) = if forward {
            (e.start, e.end)
        } else {
            (e.end, e.start)
        };
        out.push(curve_in_sketch(
            e.curve, plane, start, end, e.middle, e.location, e.radius,
        )?);
    }
    if out.len() != edges.len() {
        return Err(refuse(
            words::SEVERAL_PROFILES,
            words::ITS_SKETCH_HAS_CURVES_APART_FROM,
        ));
    }
    Ok(Some(out))
}

fn curve_in_sketch(
    kind: u8,
    plane: &Plane,
    start: [f64; 3],
    end: [f64; 3],
    middle: [f64; 3],
    centre: [f64; 3],
    radius: f64,
) -> Result<Cv, BuildError> {
    let to2 = |p: [f64; 3]| {
        let d = super::sub(p, plane.origin);
        [super::dot(d, plane.x_axis), super::dot(d, plane.y_axis)]
    };
    match kind {
        0 => Ok(Cv::Line(to2(start), to2(end))),
        1 => {
            let c = to2(centre);
            let angle = |p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
            let a0 = angle(to2(start));
            let ccw = |a: f64| (a - a0).rem_euclid(TAU);
            let to_end = ccw(angle(to2(end)));
            let sweep = if ccw(angle(to2(middle))) < to_end {
                to_end
            } else {
                to_end - TAU
            };
            Ok(Cv::Arc {
                c,
                r: radius,
                a0,
                sweep,
            })
        }
        _ => Err(refuse(
            words::NOT_LINES_AND_ARCS,
            words::A_SHEETS_OPEN_PROFILE_TAKES_LINES,
        )),
    }
}

/// A bend of a section: its centre, inner radius and angle in degrees.
type BendArc = ([f64; 2], f64, f64);

/// One side's and the other's curves of a section, its bends, and a place on
/// its first straight.
struct Section {
    left: Vec<Cv>,
    right: Vec<Cv>,
    bends: Vec<(BendArc, u64)>,
    root: [f64; 2],
}

/// Both faces of a sheet along a chain of curves. `off_left` and `off_right`
/// are how far each face is from the sketch's curve, adding up to the
/// thickness.
fn section(
    feature: u64,
    curves: &[Cv],
    x: &BaseFlange,
    off_left: f64,
    off_right: f64,
) -> Result<Section, BuildError> {
    let t = x.thickness;
    // straight on past a collinear joint: lines made one
    let mut merged: Vec<Cv> = vec![];
    for c in curves {
        if let (Some(Cv::Line(a, b)), Cv::Line(p, q)) = (merged.last().copied(), *c) {
            let turn = turn_between(unit2(sub2(b, a)), unit2(sub2(q, p)));
            if turn.abs() < STRAIGHT {
                *merged.last_mut().expect("just read") = Cv::Line(a, q);
                continue;
            }
        }
        merged.push(*c);
    }

    // what each corner takes off the straights either side of it
    let n = merged.len();
    let mut trim_end = vec![0.0; n];
    let mut trim_start = vec![0.0; n];
    let mut corners = vec![];
    for i in 0..n.saturating_sub(1) {
        let (d1, d2) = (merged[i].end_tangent(), merged[i + 1].start_tangent());
        let turn = turn_between(d1, d2);
        if turn.abs() < STRAIGHT {
            continue;
        }
        if !matches!((merged[i], merged[i + 1]), (Cv::Line(..), Cv::Line(..))) {
            return Err(refuse(
                words::NOT_TANGENT,
                words::AN_ARC_IN_A_SHEETS_PROFILE,
            ));
        }
        if PI - turn.abs() < 1e-3 {
            return Err(refuse(
                words::TURNS_BACK,
                words::ITS_PROFILE_TURNS_BACK_ON_ITSELF,
            ));
        }
        // from the corner to the centre: on the inner side, the inner face's
        // offset and the radius away from each line
        let inner = if turn > 0.0 { off_left } else { off_right };
        let setback = (inner + x.radius) * (turn.abs() / 2.0).tan();
        trim_end[i] = setback;
        trim_start[i + 1] = setback;
        corners.push((i, turn, inner));
    }

    let mut out = Section {
        left: vec![],
        right: vec![],
        bends: vec![],
        root: [0.0, 0.0],
    };
    let mut root = None;
    let mut bend_at = 0u64;
    let mut number = || {
        bend_at += 1;
        cad_topo::IdHasher::new("sheet.bend")
            .number(feature)
            .number(bend_at)
            .finish()
            .0 as u64
    };

    for (i, c) in merged.iter().enumerate() {
        match *c {
            Cv::Line(a, b) => {
                let d = unit2(sub2(b, a));
                let length = (b[0] - a[0]).hypot(b[1] - a[1]) - trim_start[i] - trim_end[i];
                if length < -NO_LENGTH {
                    return Err(refuse(
                        words::TOO_SHORT,
                        words::A_STRAIGHT_IN_ITS_PROFILE_IS,
                    ));
                }
                let (from, to) = (along(a, d, trim_start[i]), along(b, d, -trim_end[i]));
                if length >= NO_LENGTH {
                    let l = left(d);
                    let lift = |p: [f64; 2], s: f64| along(p, l, s);
                    out.left
                        .push(Cv::Line(lift(from, off_left), lift(to, off_left)));
                    out.right
                        .push(Cv::Line(lift(from, -off_right), lift(to, -off_right)));
                    if root.is_none() {
                        let m = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
                        root = Some(lift(m, off_left));
                    }
                }
                // the corner after it
                if let Some(&(_, turn, inner)) = corners.iter().find(|c| c.0 == i) {
                    let s = turn.signum();
                    let towards = [left(d)[0] * s, left(d)[1] * s];
                    let c = along(to, towards, inner + x.radius);
                    // from the centre back to where it starts
                    let a0 = (-towards[1]).atan2(-towards[0]);
                    let (r_left, r_right) = if s > 0.0 {
                        (x.radius, x.radius + t)
                    } else {
                        (x.radius + t, x.radius)
                    };
                    out.left.push(Cv::Arc {
                        c,
                        r: r_left,
                        a0,
                        sweep: turn,
                    });
                    out.right.push(Cv::Arc {
                        c,
                        r: r_right,
                        a0,
                        sweep: turn,
                    });
                    out.bends
                        .push(((c, x.radius, turn.abs().to_degrees()), number()));
                }
            }
            Cv::Arc { c, r, a0, sweep } => {
                // an arc's centre on its inner side; the sketch's curve is
                // `off_left` from the left face and `off_right` from the right
                let (r_left, r_right) = if sweep > 0.0 {
                    (r - off_left, r + off_right)
                } else {
                    (r + off_left, r - off_right)
                };
                let inner = r_left.min(r_right);
                if inner <= NO_LENGTH {
                    return Err(refuse(words::TOO_TIGHT, words::AN_ARC_IN_ITS_PROFILE_IS));
                }
                out.left.push(Cv::Arc {
                    c,
                    r: r_left,
                    a0,
                    sweep,
                });
                out.right.push(Cv::Arc {
                    c,
                    r: r_right,
                    a0,
                    sweep,
                });
                out.bends
                    .push(((c, inner, sweep.abs().to_degrees()), number()));
            }
        }
    }
    let Some(root) = root else {
        return Err(refuse(words::NO_FLAT, words::ITS_PROFILE_HAS_NO_STRAIGHT_A));
    };
    out.root = root;
    Ok(out)
}

/// The turn from one direction to the next, signed: left is positive.
fn turn_between(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1])
}

/// Curve `c` as an edge in the plane of the section, `lift` from the sketch's.
pub(super) fn edge_of(c: &Cv, plane: &Plane, lift: [f64; 3]) -> Result<Option<Shape>, BuildError> {
    let bad = |e: String| {
        BuildError::new(words::DOES_NOT_BUILD, words::ITS_SECTION_COULD_NOT_BE_DRAWN).detail(e)
    };
    let at = |p: [f64; 2]| super::add(plane.place(p), lift);
    let (curve, range) = match *c {
        Cv::Line(a, b) => {
            let Some(curve) = Curve::segment(at(a), at(b)) else {
                return Ok(None);
            };
            (curve, None)
        }
        Cv::Arc { c, r, a0, sweep } => {
            let frame = Frame::new(at(c), normal_of(plane), plane.x_axis);
            let (lo, hi) = if sweep > 0.0 {
                (a0, a0 + sweep)
            } else {
                (a0 + sweep, a0)
            };
            (Curve::Circle { frame, radius: r }, Some((lo, hi)))
        }
    };
    let handle = curve.to_occt().map_err(|e| bad(e.to_string()))?;
    let (first, last) = match range {
        Some(r) => r,
        None => {
            let (f, l, _, _) = handle.range().map_err(|e| bad(e.to_string()))?;
            (f, l)
        }
    };
    handle
        .edge(first, last)
        .map(Some)
        .map_err(|e| bad(e.to_string()))
}

/// Its section as a named closed wire.
fn section_wire(
    feature: u64,
    s: &Section,
    plane: &Plane,
    lift: [f64; 3],
) -> Result<NamedShape, BuildError> {
    let ends_of = |c: &Cv| match *c {
        Cv::Line(a, b) => (a, b),
        Cv::Arc { c, r, a0, sweep } => {
            let at = |a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
            (at(a0), at(a0 + sweep))
        }
    };
    let (Some(lf), Some(ll), Some(rf), Some(rl)) = (
        s.left.first(),
        s.left.last(),
        s.right.first(),
        s.right.last(),
    ) else {
        return Err(refuse(
            words::EMPTY_PROFILE,
            words::ITS_PROFILE_HAS_NO_CURVES,
        ));
    };
    let mut curves: Vec<Cv> = s.left.clone();
    curves.push(Cv::Line(ends_of(ll).1, ends_of(rl).1));
    curves.extend(s.right.iter().rev().copied());
    curves.push(Cv::Line(ends_of(rf).0, ends_of(lf).0));
    closed_wire(feature, &curves, plane, lift)
}

/// Curves that close, as a named wire in `plane`, `lift` from it.
pub(super) fn closed_wire(
    feature: u64,
    curves: &[Cv],
    plane: &Plane,
    lift: [f64; 3],
) -> Result<NamedShape, BuildError> {
    let mut edges = vec![];
    let mut tags = vec![];
    for (i, c) in curves.iter().enumerate() {
        if let Some(e) = edge_of(c, plane, lift)? {
            edges.push(e);
            tags.push(i as u64 + 1);
        }
    }
    let joined = cad_occt::join_wires(&edges)
        .map_err(|e| occt_failure(e, words::DOES_NOT_BUILD, words::ITS_SECTION_DOES_NOT_CLOSE))?;
    let mut edge_tags = vec![0u64; joined.shape.count(cad_occt::Kind::Edge) as usize];
    for l in &joined.links {
        if let (Some(slot), Some(tag)) = (
            edge_tags.get_mut(l.to as usize - 1),
            tags.get(l.from as usize - 1),
        ) {
            *slot = *tag;
        }
    }
    name_sketch(feature, joined.shape, &edge_tags).map_err(naming_failure)
}

/// The sheet the feature's profile makes, a body under the feature's id.
pub fn base_flange(
    feature: u64,
    x: &BaseFlange,
    plane: &Plane,
    wires: &NamedShape,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    if !x.thickness.is_finite() || x.thickness <= 0.0 {
        return Err(refuse(
            words::NO_THICKNESS,
            words::THE_THICKNESS_MUST_BE_MORE_THAN,
        ));
    }
    if !x.radius.is_finite() || x.radius <= 0.0 {
        return Err(refuse(
            words::NO_RADIUS,
            words::THE_BEND_RADIUS_MUST_BE_MORE,
        ));
    }
    let normal = normal_of(plane);
    let t = x.thickness;
    let made = match chain(wires, plane)? {
        None => plate(feature, x, plane, wires, cancel)?,
        Some(curves) => bent(feature, x, plane, &curves, normal, cancel)?,
    };
    // every bend has to come to a length before it is worth building on: a
    // rule that cannot lay one out would only say so at the flat
    for b in &made.1.bends {
        BendShape::new(b.angle, b.radius, t)
            .and_then(|s| s.length(&x.rule))
            .map_err(|e| refuse(words::BEND_RULE, e.text()))?;
    }
    if made.0.shape.solids() != 1 {
        return Err(refuse(
            words::DOES_NOT_BUILD,
            words::ITS_PROFILE_DOES_NOT_MAKE_ONE,
        ));
    }
    Ok(Bodies(vec![Body {
        id: ObjectId(feature),
        changed_by: ObjectId(feature),
        from: None,
        shape: made.0,
        sheet: Some(std::sync::Arc::new(made.1)),
    }]))
}

/// A closed profile: a plate.
fn plate(
    feature: u64,
    x: &BaseFlange,
    plane: &Plane,
    wires: &NamedShape,
    cancel: &Cancel,
) -> Result<(NamedShape, Sheet), BuildError> {
    // a rule alone is checked once a bend exists: a plate has none yet, and
    // a K that lays nothing out is still wrong now
    BendShape::new(90.0, x.radius, x.thickness)
        .and_then(|s| s.length(&x.rule))
        .map_err(|e| refuse(words::BEND_RULE, e.text()))?;
    let n = normal_of(plane);
    let t = x.thickness;
    let faces = faces_of(feature, plane, wires, cancel)?;
    let (start, sweep) = match x.side {
        SheetSide::One => (0.0, t),
        SheetSide::Two => (0.0, -t),
        SheetSide::Mid => (-t / 2.0, t),
    };
    let from = if start == 0.0 {
        faces.clone()
    } else {
        let moved =
            transform(&faces.shape, translation(super::scaled(n, start)), false).map_err(|e| {
                occt_failure(
                    e,
                    words::DOES_NOT_BUILD,
                    words::THE_SHEET_COULD_NOT_BE_BUILT,
                )
            })?;
        name(feature, "sheet.mid", &[&faces], moved).map_err(naming_failure)?
    };
    let root = inside_points(&from)
        .first()
        .copied()
        .ok_or_else(|| refuse(words::DOES_NOT_BUILD, words::ITS_PROFILE_HAS_NO_AREA))?;
    let swept = prism(&from.shape, super::scaled(n, sweep), cancel).map_err(|e| {
        occt_failure(
            e,
            words::DOES_NOT_BUILD,
            words::THE_SHEET_COULD_NOT_BE_BUILT,
        )
    })?;
    let shape = name(feature, "sheet.prism", &[&from], swept).map_err(naming_failure)?;
    Ok((
        shape,
        Sheet {
            thickness: t,
            rule: x.rule.clone(),
            radius: x.radius,
            bends: vec![],
            root,
        },
    ))
}

/// An open profile: its section swept by its depth.
fn bent(
    feature: u64,
    x: &BaseFlange,
    plane: &Plane,
    curves: &[Cv],
    n: [f64; 3],
    cancel: &Cancel,
) -> Result<(NamedShape, Sheet), BuildError> {
    if !x.depth.is_finite() || x.depth.abs() < NO_LENGTH {
        return Err(refuse(
            words::NO_DEPTH,
            words::AN_OPEN_PROFILE_NEEDS_A_DEPTH,
        ));
    }
    let t = x.thickness;
    let (off_left, off_right) = match x.side {
        SheetSide::One => (t, 0.0),
        SheetSide::Two => (0.0, t),
        SheetSide::Mid => (t / 2.0, t / 2.0),
    };
    let s = section(feature, curves, x, off_left, off_right)?;
    let lift = if x.mid_depth {
        super::scaled(n, -x.depth / 2.0)
    } else {
        [0.0; 3]
    };
    let wire = section_wire(feature, &s, plane, lift)?;
    let faces = faces_of(feature, plane, &wire, cancel)?;
    let swept = prism(&faces.shape, super::scaled(n, x.depth), cancel).map_err(|e| {
        occt_failure(
            e,
            words::DOES_NOT_BUILD,
            words::THE_SHEET_COULD_NOT_BE_BUILT,
        )
    })?;
    let shape = name(feature, "sheet.prism", &[&faces], swept).map_err(naming_failure)?;
    let bends = s
        .bends
        .iter()
        .map(|&((c, radius, angle), id)| SheetBend {
            id,
            origin: super::add(plane.place(c), lift),
            axis: n,
            radius,
            angle,
            span: Some([x.depth.min(0.0), x.depth.max(0.0)]),
            made_by: feature,
            reliefs: vec![],
        })
        .collect();
    let root = super::add(
        super::add(plane.place(s.root), lift),
        super::scaled(n, x.depth / 2.0),
    );
    Ok((
        shape,
        Sheet {
            thickness: t,
            rule: x.rule.clone(),
            radius: x.radius,
            bends,
            root,
        },
    ))
}
