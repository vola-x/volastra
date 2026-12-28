//! A profile of curves picked: Extrude, Revolve and Sweep take curves (the Curves' in Free
//! mode, any 3D sketch's, a sketch's, a Projected Curve's, model edges) as their profile,
//! read as chains exactly as a loft's sections are (`skinned::curves_of`: what was said of
//! two rows holds, nothing guessed at a fork), each chain one wire, its edges named after
//! the curves they are. Closed chains that lie in one plane make faces, one inside another
//! a hole, as a sketch's regions do; open chains, or ones in no one plane, are swept as a
//! surface. An extrude of curves in no plane, or of one straight line, has no normal to go
//! along: it goes square to the plane they were drawn on where that is known (`drawn_of`),
//! else the way `cad_core::frame::curves_lie` says, unless a direction is picked (refused,
//! it often could not build at all). Free mode has no sketches on planes, so this is how
//! these three tools work there; they work the same in Features mode, the feature keeping
//! its references to the curves and building again as they change.

use crate::bodies::naming_failure;
use crate::extrude::Extrude;
use crate::resolve::Cx;
use crate::revolve::Revolve;
use crate::sketch::Plane;
use crate::surface::{Meeting, failure, with_rims};
use crate::sweep::Sweep;
use cad_model::BuildError;
use cad_occt::{Cancel, Kind, Shape};
use cad_topo::NamedShape;
use cad_words::features::curves_profile as words;

/// Curves picked, read: their wires, and how they lie.
pub(crate) struct CurvesProfile {
    /// A wire per chain, in one compound, each edge named after the curve
    /// it is (the feature's, by the curve's own id), so what is built from
    /// it names its sides the same way every build.
    pub wires: NamedShape,
    /// Every chain closed.
    pub closed: bool,
    /// The one plane they all lie in, its normal one fixed way (its largest
    /// part positive); none where they lie in no one plane, or are one
    /// straight line.
    pub flat: Option<Plane>,
    /// The middle of their box.
    pub centre: [f64; 3],
    /// The way they run where they are one straight line (`straight_way`):
    /// a way along it sweeps nothing.
    pub line: Option<[f64; 3]>,
    /// The way an extrude of them goes unasked (`curves_lie_drawn`): the
    /// normal of their plane; else square to the plane they were drawn on;
    /// else of the plane their farthest points span, or, one straight line,
    /// the part's axis most square to it.
    pub way: [f64; 3],
}

impl CurvesProfile {
    /// Whether they make faces: closed, and in one plane.
    pub fn makes_faces(&self) -> bool {
        self.closed && self.flat.is_some()
    }
}

/// The curves `rows` as a profile of feature `feature`, read as a loft
/// reads its sections' curves; a row that is no curve refused as the
/// panel's `profile` box's.
pub(crate) fn read(
    feature: u64,
    cx: &Cx<'_>,
    rows: &[Meeting],
) -> Result<CurvesProfile, BuildError> {
    if rows.is_empty() {
        return Err(BuildError::new(
            words::NO_PROFILE,
            words::CLICK_THE_CURVES_TO_SWEEP_A,
        ));
    }
    let r = with_rims(cx, rows);
    let given = crate::skinned::read_rows(feature, "profile.curve", "profile", cx, &r)?;
    let facts = crate::skinned::facts_of(&given)?;
    let joined: Vec<Option<bool>> = r.rows.iter().map(|m| m.joined).collect();
    let chains = crate::skinned::curves_of(&facts, &joined, &[]);
    if chains.is_empty() {
        return Err(BuildError::new(
            words::NO_PROFILE,
            words::THESE_CURVES_HAVE_NO_LENGTH_TO,
        ));
    }
    // each chain joined into its wire, its edges tagged by the curve each is
    let mut shapes: Vec<Shape> = vec![];
    let mut tags: Vec<(u64, Option<&NamedShape>)> = vec![];
    for c in &chains {
        // each given as its edge (it comes in a compound of its own)
        let edges: Vec<Shape> = c
            .rows
            .iter()
            .map(|(i, _)| given[*i].edge.shape.sub_shape(Kind::Edge, 1))
            .collect::<Result<_, _>>()
            .map_err(|e| failure(e, words::THESE_CURVES_CANNOT_BE_READ))?;
        let joined = cad_occt::join_wires(&edges)
            .map_err(|e| failure(e, words::THESE_CURVES_DO_NOT_JOIN_INTO))?;
        let mut t = vec![(0u64, None); joined.shape.count(Kind::Edge) as usize];
        for l in &joined.links {
            let source = c.rows.get((l.from as usize).wrapping_sub(1));
            if let (Some(slot), Some((i, _))) = (t.get_mut((l.to as usize).wrapping_sub(1)), source)
            {
                // a 2D sketch's curve keeps its id, as in a whole sketch's
                // profile; an edge of a body or of a 3D
                // sketch's curve is the profile's own, as it always was
                let curve = matches!(r.rows[*i].curve, crate::Pick::Curve { .. });
                *slot = (tag_of(&given[*i].edge), curve.then_some(&given[*i].edge));
            }
        }
        shapes.push(joined.shape);
        tags.extend(t);
    }
    let compound = Shape::compound(shapes.iter())
        .map_err(|e| failure(e, words::THESE_CURVES_DO_NOT_MAKE_A))?;
    let wires = cad_topo::name_curves(feature, compound, &tags).map_err(naming_failure)?;
    let points = points_of(&facts);
    let lie = cad_core::frame::curves_lie_drawn(&points, drawn_of(cx, &r.rows));
    Ok(CurvesProfile {
        wires,
        closed: chains.iter().all(|c| c.closed),
        flat: lie.flat.map(|(o, n)| plane_at(o, n)),
        centre: lie.centre,
        line: cad_core::frame::straight_way(&points),
        way: lie.way,
    })
}

/// The plane the curves `rows` were drawn on, by its normal:
/// a 3D sketch's curve's as it kept it (`Space::drawn`; Collapse gives a
/// sketch's curves their plane's); a model's edge and a Projected Curve's say
/// nothing, and so does a curve made before it was kept, so what a feature
/// saved before builds is as it was. None where two say different planes, or
/// none says one (`cad_core::frame::drawn_together`).
pub(crate) fn drawn_of(cx: &Cx<'_>, rows: &[Meeting]) -> Option<[f64; 3]> {
    let of = |p: &crate::Pick| -> Option<[f64; 3]> {
        let crate::Pick::Curve { sketch, tag } = p else {
            return None;
        };
        let s = (cx.sketch)(*sketch)?;
        let space = s.state.space.as_deref()?;
        let i = s.tags.iter().position(|t| t == tag)?;
        space.drawn_on(cad_protocol::sketch::GeoId(i as i32))
    };
    cad_core::frame::drawn_together(rows.iter().map(|m| of(&m.curve)))
}

/// The points how curves lie is read from: each one's ends and the points
/// along it, in the order they were given, the build and its arrow alike.
fn points_of(facts: &[cad_occt::fills::EdgeFacts]) -> Vec<[f64; 3]> {
    facts
        .iter()
        .flat_map(|f| std::iter::once(f.start).chain(f.along).chain([f.end]))
        .collect()
}

/// Where an extrude of the curves `rows` has its arrow, and the way it
/// goes: the middle of their box, along `along` where a
/// direction was picked, else as they lie (`curves_lie`), read from the
/// same points as the build reads, so the arrow the app draws is the way
/// it builds. None where they cannot be read.
pub fn extrude_frame(
    feature: u64,
    cx: &Cx<'_>,
    rows: &[Meeting],
    along: Option<&crate::Pick>,
) -> Option<([f64; 3], [f64; 3])> {
    if rows.is_empty() {
        return None;
    }
    let r = with_rims(cx, rows);
    let given = crate::skinned::read_rows(feature, "profile.curve", "profile", cx, &r).ok()?;
    let facts = crate::skinned::facts_of(&given).ok()?;
    let lie = cad_core::frame::curves_lie_drawn(&points_of(&facts), drawn_of(cx, &r.rows));
    let way = match along {
        Some(p) => {
            let d = crate::resolve::direction_of(cx, p).ok()?;
            scaled(d, 1.0 / len(d).max(1e-300))
        }
        None => lie.way,
    };
    Some((lie.centre, way))
}

/// A curve's tag in the wires: its first edge's lasting id, folded to 62
/// bits (`name_curves` numbers a curve's two ends from its tag, as a
/// sketch's small tags are).
fn tag_of(edge: &NamedShape) -> u64 {
    edge.element(Kind::Edge, 1).map_or(0, |e| {
        ((e.id.0 as u64) ^ ((e.id.0 >> 64) as u64)) & ((1 << 62) - 1)
    })
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn len(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn scaled(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// The plane through `points`, when they all lie in one (to a millionth of
/// their size) and are not on one line, its normal's largest part positive,
/// its origin their middle's foot on it; and the middle of their box
/// (`cad_core::frame::curves_lie`, which the app's arrow reads too).
pub fn plane_through(points: &[[f64; 3]]) -> (Option<Plane>, [f64; 3]) {
    let lie = cad_core::frame::curves_lie(points);
    (lie.flat.map(|(o, n)| plane_at(o, n)), lie.centre)
}

/// A plane through `origin` square to `normal` (a unit), any two axes in it.
pub(crate) fn plane_at(origin: [f64; 3], normal: [f64; 3]) -> Plane {
    let seed = if normal[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let x = cross(normal, cross(seed, normal));
    let x = scaled(x, 1.0 / len(x).max(1e-300));
    Plane {
        origin,
        x_axis: x,
        y_axis: cross(normal, x),
        normal,
    }
}

/// Why a thin wall cannot go round these curves: they lie in no one plane.
fn not_flat_for_thin() -> BuildError {
    BuildError::new(words::NOT_FLAT, words::A_THIN_WALL_GOES_ROUND_CURVES)
}

/// An extrude of curves: the extrude as it builds (a surface where they make
/// no faces and it is not thin), the plane it goes along the normal of (its
/// direction's where it has one, else the curves' plane), and what it
/// sweeps (their faces, or their wires).
pub(crate) fn for_extrude(
    feature: u64,
    x: &Extrude,
    rows: &[Meeting],
    along: Option<&crate::Pick>,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Extrude, Plane, NamedShape), BuildError> {
    let c = read(feature, cx, rows)?;
    if x.thin.is_some() && c.flat.is_none() {
        return Err(not_flat_for_thin());
    }
    let surface = x.surface || (x.thin.is_none() && !c.makes_faces());
    let direction = along
        .map(|p| crate::resolve::one("direction", crate::resolve::direction_of(cx, p)))
        .transpose()?
        .map(|d| scaled(d, 1.0 / len(d).max(1e-300)));
    // a way that sweeps them into nothing: along the line, or in their plane
    // (Freeform's X, Y and Z)
    if let Some(d) = direction {
        if c.line.is_some_and(|l| dot(l, d).abs() > 1.0 - 1e-6) {
            return Err(BuildError::new(
                words::NO_WAY,
                words::THAT_WAY_RUNS_ALONG_THE_LINE,
            ));
        }
        if c.flat.is_some_and(|f| dot(f.normal, d).abs() < 1e-6) {
            return Err(BuildError::new(
                words::NO_WAY,
                words::THAT_WAY_LIES_IN_THE_CURVES,
            ));
        }
    }
    // curves in no one plane, or one straight line, go their way unasked
    // (refused, Extrude often could not build at all); a direction picked
    // turns them
    let plane = match (direction, c.flat) {
        (Some(d), Some(f)) => plane_at(f.origin, d),
        (Some(d), None) => plane_at(c.centre, d),
        (None, Some(f)) => f,
        (None, None) => plane_at(c.centre, c.way),
    };
    // faces made in their own plane, swept along another way
    let shape = match (surface, direction.is_some(), c.flat) {
        (false, true, Some(f)) if x.thin.is_none() => {
            crate::profile::faces_of(feature, &f, &c.wires, cancel)?
        }
        _ => c.wires,
    };
    Ok((
        Extrude {
            surface,
            ..x.clone()
        },
        plane,
        shape,
    ))
}

/// A revolve of curves: the revolve as it builds (a surface where they make
/// no faces and it is not thin), their plane (any through their middle where
/// they lie in none), and their wires.
pub(crate) fn for_revolve(
    feature: u64,
    r: &Revolve,
    rows: &[Meeting],
    cx: &Cx<'_>,
) -> Result<(Revolve, Plane, NamedShape), BuildError> {
    let c = read(feature, cx, rows)?;
    if r.thin.is_some() && c.flat.is_none() {
        return Err(not_flat_for_thin());
    }
    let surface = r.surface || (r.thin.is_none() && !c.makes_faces());
    let plane = c
        .flat
        .unwrap_or_else(|| plane_at(c.centre, [0.0, 0.0, 1.0]));
    Ok((
        Revolve {
            surface,
            ..r.clone()
        },
        plane,
        c.wires,
    ))
}

/// A sweep of curves, as [`for_revolve`].
pub(crate) fn for_sweep(
    feature: u64,
    x: &Sweep,
    rows: &[Meeting],
    cx: &Cx<'_>,
) -> Result<(Sweep, Plane, NamedShape), BuildError> {
    let c = read(feature, cx, rows)?;
    if x.thin.is_some() && c.flat.is_none() {
        return Err(not_flat_for_thin());
    }
    let surface = x.surface || (x.thin.is_none() && !c.makes_faces());
    let plane = c
        .flat
        .unwrap_or_else(|| plane_at(c.centre, [0.0, 0.0, 1.0]));
    Ok((
        Sweep {
            surface,
            ..x.clone()
        },
        plane,
        c.wires,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sketch's curve picked alone, or two end to end, keeps the sketch's own lasting ids in the
    /// profile, its edges and their ends: a 3D sketch's link to a Surface Extrude's edge could not
    /// follow it once the extrude took the curve alone, its edge renamed as the extrude's own.
    #[test]
    fn a_curve_picked_alone_keeps_the_sketch_id() {
        use crate::{Bodies, Sketch, sketch_wires};
        use cad_model::ObjectId;
        use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
        const SKETCH: u64 = 3;
        let xy = Plane {
            origin: [0.0; 3],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let mut s = Sketch::new(xy, serde_json::json!({}));
        let lines = [([0.0, 0.0], [20.0, 0.0]), ([20.0, 0.0], [20.0, 10.0])];
        for (i, (start, end)) in lines.into_iter().enumerate() {
            let t = s.mint();
            s.tags.push(t);
            s.state.geometry.push(GeometryItem {
                id: GeoId(i as i32),
                geometry: Geometry::Line { start, end },
                construction: false,
            });
        }
        let wires = sketch_wires(SKETCH, &s).unwrap().unwrap();
        let sketches = |id: ObjectId| (id.0 == SKETCH).then(|| s.clone());
        let wires_of = |id: ObjectId| (id.0 == SKETCH).then(|| wires.clone());
        let bodies = Bodies::default();
        let cx = Cx::new(&bodies, &sketches, &wires_of);
        let row = |k: usize| {
            Meeting::new(
                crate::Pick::Curve {
                    sketch: ObjectId(SKETCH),
                    tag: s.tags[k],
                },
                crate::surface::Contact::Contact,
            )
        };
        for rows in [vec![row(1)], vec![row(0), row(1)]] {
            let profile = read(99, &cx, &rows).expect("the curves read").wires;
            assert_eq!(profile.edges.len(), rows.len());
            for e in profile.edges.iter() {
                assert!(
                    wires
                        .edges
                        .iter()
                        .any(|w| w.id == e.id && w.made_by == SKETCH),
                    "edge {:?} is none of the sketch's curves",
                    e.id
                );
            }
            // its ends too: an extrude's sides take their ids from them
            for v in profile.vertices.iter() {
                assert!(
                    wires.vertices.iter().any(|w| w.id == v.id),
                    "vertex {:?} is none of the sketch's",
                    v.id
                );
            }
        }
    }

    /// Points of a square on a tilted plane lie in it, its normal the fixed
    /// way; on one line, or off the plane, they lie in none.
    #[test]
    fn the_plane_points_lie_in() {
        let square = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 10.0],
            [10.0, 10.0, 10.0],
            [0.0, 10.0, 0.0],
        ];
        let (flat, centre) = plane_through(&square);
        let p = flat.expect("in one plane");
        let s = std::f64::consts::FRAC_1_SQRT_2;
        for (a, b) in p.normal.iter().zip([-s, 0.0, s]) {
            assert!((a - b).abs() < 1e-12, "{:?}", p.normal);
        }
        assert_eq!(centre, [5.0, 5.0, 5.0]);
        let line = [[0.0, 0.0, 0.0], [5.0, 5.0, 5.0], [10.0, 10.0, 10.0]];
        assert!(plane_through(&line).0.is_none());
        let mut bent = square.to_vec();
        bent.push([5.0, 5.0, 9.0]);
        assert!(plane_through(&bent).0.is_none());
        // on the top plane: up
        let top = [[0.0, 0.0, 3.0], [4.0, 0.0, 3.0], [0.0, 4.0, 3.0]];
        let p = plane_through(&top).0.unwrap();
        assert_eq!(p.normal, [0.0, 0.0, 1.0]);
        assert!((p.origin[2] - 3.0).abs() < 1e-12);
    }
}
