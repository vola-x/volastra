//! The surface tools from curves (`cpp/fills.cpp`):
//! FreeCAD's Surface::Sections, Surface::GeomFillSurface, Surface::Filling
//! and Surface::Sewing, and the app's kernel's own features beside them
//! (a closed curve's halves, a knit's solid, the curve where two sketches
//! cross); and the FreeCAD side of Velar (`velarium.py`): the boundary
//! sampled for Velarium, and the face made on the surface it gives. Each
//! operation returns its history as an [`Operation`] for naming; its
//! inputs are the shapes it is given, in order (each picked edge one, so
//! each link says which).

use crate::fills_ffi::ffi as sys;
use crate::ops::{decode, stopped};
use crate::{Cancel, Operation, Result, Shape, failed};

/// How a patch of 2 to 4 curves fills (FreeCAD's GeomFillSurface's
/// FillType, GeomFill's styles).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillStyle {
    /// The flattest surface through the curves.
    Stretched,
    /// Coons: the curves blended linearly.
    Coons,
    /// The roundest surface through the curves.
    #[default]
    Curved,
}

/// A surface through `curves` one after another (FreeCAD's
/// Surface::Sections: GeomFill_NSections over each edge's curve trimmed to
/// it), a face of the whole surface. Inputs: `curves`, in order, each
/// shape's edges in its map order.
pub fn sections(curves: &[&Shape]) -> Result<Operation> {
    let c = Shape::compound(curves.iter().copied())?;
    sys::sections_made(c.raw()).map(decode).map_err(failed)
}

/// A patch of 2 to 4 curves round its edge (FreeCAD's
/// Surface::GeomFillSurface): the curves copied and healed into one wire,
/// filled as Bezier curves where every one is one, else as B-splines,
/// `reversed` turning each by its place in that wire. Inputs: `curves`.
pub fn geomfill(curves: &[&Shape], reversed: &[bool], style: FillStyle) -> Result<Operation> {
    let c = Shape::compound(curves.iter().copied())?;
    let r: Vec<u8> = reversed.iter().map(|b| u8::from(*b)).collect();
    let s = match style {
        FillStyle::Stretched => 0,
        FillStyle::Coons => 1,
        FillStyle::Curved => 2,
    };
    sys::geomfill_made(c.raw(), &r, s)
        .map(decode)
        .map_err(failed)
}

/// One edge of a fill: how it is met, and the face beside it (an index
/// into the fill's `faces`) where it is met in tangency or curvature.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Constraint {
    pub face: Option<u32>,
    /// 0 contact (C0), 1 tangent (G1), 2 curvature (G2).
    pub order: u8,
}

/// A fill (FreeCAD's Surface::Filling, its default settings): inside the
/// loop `boundary` makes (each shape's edges, in order, end to end), each
/// edge met as its constraint says; through the `unbound` edges and the
/// `points`. Refused where the boundary's edges do not follow one another,
/// or with one boundary edge alone (Filling builds only with more).
/// Inputs: `boundary`, then `unbound`. OCCT's filling never asks to stop:
/// the caller runs it apart.
pub fn filling(
    boundary: &[&Shape],
    boundary_constraints: &[Constraint],
    unbound: &[&Shape],
    unbound_constraints: &[Constraint],
    faces: &[&Shape],
    points: &[[f64; 3]],
) -> Result<Operation> {
    let b = Shape::compound(boundary.iter().copied())?;
    let u = Shape::compound(unbound.iter().copied())?;
    let f = Shape::compound(faces.iter().copied())?;
    let face = |c: &[Constraint]| -> Vec<i32> {
        c.iter().map(|x| x.face.map_or(-1, |i| i as i32)).collect()
    };
    let order = |c: &[Constraint]| -> Vec<u8> { c.iter().map(|x| x.order).collect() };
    let p: Vec<f64> = points.iter().flatten().copied().collect();
    sys::filling_made(
        b.raw(),
        f.raw(),
        &face(boundary_constraints),
        &order(boundary_constraints),
        u.raw(),
        &face(unbound_constraints),
        &order(unbound_constraints),
        &p,
    )
    .map(decode)
    .map_err(failed)
}

/// A closed curve (the first edge of `edge`) as two halves, joined into a
/// wire (the kernel's `features.Halves`): FreeCAD's Filling cannot fill
/// inside one closed edge. Input 0 is `edge`.
pub fn halves(edge: &Shape) -> Result<Operation> {
    sys::halves_made(edge.raw()).map(decode).map_err(failed)
}

/// `shapes` sewn into one (FreeCAD's Surface::Sewing, its default
/// settings, at `tolerance`). Inputs: `shapes`.
pub fn sew(shapes: &[&Shape], tolerance: f64, cancel: &Cancel) -> Result<Operation> {
    let c = Shape::compound(shapes.iter().copied())?;
    sys::sewing_made(c.raw(), tolerance, cancel.raw())
        .map(decode)
        .map_err(stopped(cancel))
}

/// A solid of each closed shell of `shape` (the kernel's `features.Solid`:
/// `Part.Solid` of the shell, turned round where its volume came out below
/// nothing), each made forward, refused in the kernel's words where no
/// shell closes; refine the shell before it ([`knit_refine`]). Input 0 is
/// `shape`.
pub fn closed_solids(shape: &Shape) -> Result<Operation> {
    sys::closed_solids_made(shape.raw())
        .map(decode)
        .map_err(failed)
}

/// A knit's refine, as the kernel's `removeSplitter` refines its solid
/// (FreeCAD's FaceUniter): faces on one surface merged, and only then
/// edges on one curve fused, never a conic edge or a seam; where no faces
/// merge, `shape` itself. Input 0 is `shape`.
pub fn knit_refine(shape: &Shape) -> Result<Operation> {
    sys::knit_refine_made(shape.raw())
        .map(decode)
        .map_err(failed)
}

/// Where the curves of two sketches cross, each swept square to its plane
/// (`a` with normal `na`, `b` with `nb`): the kernel's
/// `features.projected`, wires in a compound. Inputs: 0 `a`, 1 `b`; each
/// edge generated by the curve of each it lies over.
pub fn projected(
    a: &Shape,
    na: [f64; 3],
    b: &Shape,
    nb: [f64; 3],
    cancel: &Cancel,
) -> Result<Operation> {
    sys::projected_made(a.raw(), na, b.raw(), nb, cancel.raw())
        .map(decode)
        .map_err(stopped(cancel))
}

/// An edge's facts for Velarium's round (`velarium.round_of`): its start
/// and end (its parameter's), its length, and nine points along it at its
/// parameter's eighths, start to end.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeFacts {
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub length: f64,
    pub along: [[f64; 3]; 9],
}

/// [`EdgeFacts`] of the first edge of each of `edges`.
pub fn edge_facts(edges: &[&Shape]) -> Result<Vec<EdgeFacts>> {
    let c = Shape::compound(edges.iter().copied())?;
    let v = sys::edge_facts(c.raw()).map_err(failed)?;
    let p = |s: &[f64], k: usize| [s[3 * k], s[3 * k + 1], s[3 * k + 2]];
    Ok(v.as_slice()
        .chunks_exact(34)
        .map(|s| {
            let mut along = [[0.0; 3]; 9];
            for (k, a) in along.iter_mut().enumerate() {
                *a = [s[7 + 3 * k], s[8 + 3 * k], s[9 + 3 * k]];
            }
            EdgeFacts {
                start: p(s, 0),
                end: p(s, 1),
                length: s[6],
                along,
            }
        })
        .collect())
}

/// One side of a Velar's boundary as the kernel samples it
/// (`velarium.sides_of`): the edge's points at even lengths and their
/// parameters, its B-spline's inner knots and degree, and the face beside
/// it at each point (its normal, the way into it) and its second
/// fundamental form where it is met in curvature.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sampled {
    pub points: Vec<[f64; 3]>,
    pub params: Vec<f64>,
    pub knots: Vec<f64>,
    /// 0: not a B-spline.
    pub degree: u32,
    pub normals: Vec<[f64; 3]>,
    pub beside: Vec<[f64; 3]>,
    pub forms: Vec<[f64; 6]>,
}

/// What [`velar_sides`] samples of one edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SideAsk {
    /// The face beside it, an index into the faces given.
    pub face: Option<u32>,
    /// 0 contact, 1 tangent, 2 curvature (its form sampled too).
    pub order: u8,
    /// Its points from its end back to its start.
    pub against: bool,
    pub count: u32,
}

/// Each of `edges` (the first edge of each, in the round's order) sampled
/// as `asks` say (`velarium.sides_of` after its round).
pub fn velar_sides(edges: &[&Shape], faces: &[&Shape], asks: &[SideAsk]) -> Result<Vec<Sampled>> {
    let e = Shape::compound(edges.iter().copied())?;
    let f = Shape::compound(faces.iter().copied())?;
    let face_of: Vec<i32> = asks
        .iter()
        .map(|a| a.face.map_or(-1, |i| i as i32))
        .collect();
    let orders: Vec<u8> = asks.iter().map(|a| a.order).collect();
    let against: Vec<u8> = asks.iter().map(|a| u8::from(a.against)).collect();
    let counts: Vec<u32> = asks.iter().map(|a| a.count).collect();
    let s =
        sys::velar_sides(e.raw(), f.raw(), &face_of, &orders, &against, &counts).map_err(failed)?;
    let slice = |v: &cxx::UniquePtr<cxx::CxxVector<f64>>| -> Vec<f64> {
        v.as_ref().map_or_else(Vec::new, |v| v.as_slice().to_vec())
    };
    let ints = |v: &cxx::UniquePtr<cxx::CxxVector<u32>>| -> Vec<u32> {
        v.as_ref().map_or_else(Vec::new, |v| v.as_slice().to_vec())
    };
    let counts = ints(&s.counts);
    let points = slice(&s.points);
    let params = slice(&s.params);
    let knot_counts = ints(&s.knot_counts);
    let knots = slice(&s.knots);
    let degrees = ints(&s.degrees);
    let normals = slice(&s.normals);
    let beside = slice(&s.beside);
    let forms = slice(&s.forms);
    let (mut at, mut kat, mut fat, mut wat) = (0usize, 0usize, 0usize, 0usize);
    let mut out = vec![];
    for (k, &n) in counts.iter().enumerate() {
        let n = n as usize;
        let mut side = Sampled {
            points: (at..at + n)
                .map(|i| [points[3 * i], points[3 * i + 1], points[3 * i + 2]])
                .collect(),
            params: params[at..at + n].to_vec(),
            knots: knots[kat..kat + knot_counts[k] as usize].to_vec(),
            degree: degrees[k],
            ..Sampled::default()
        };
        kat += knot_counts[k] as usize;
        at += n;
        let ask = asks.get(k).copied().unwrap_or_default();
        if ask.face.is_some() {
            side.normals = (fat..fat + n)
                .map(|i| [normals[3 * i], normals[3 * i + 1], normals[3 * i + 2]])
                .collect();
            side.beside = (fat..fat + n)
                .map(|i| [beside[3 * i], beside[3 * i + 1], beside[3 * i + 2]])
                .collect();
            fat += n;
            if ask.order >= 2 {
                side.forms = (wat..wat + n)
                    .map(|i| {
                        let w = &forms[6 * i..6 * i + 6];
                        [w[0], w[1], w[2], w[3], w[4], w[5]]
                    })
                    .collect();
                wat += n;
            }
        }
        out.push(side);
    }
    Ok(out)
}

/// `count` points along the first edge of `edge` at even lengths, its ends
/// included (`velarium._samples`, a guide curve's).
pub fn edge_samples(edge: &Shape, count: u32) -> Result<Vec<[f64; 3]>> {
    sys::edge_samples(edge.raw(), count)
        .map(|v| {
            v.as_slice()
                .chunks_exact(3)
                .map(|p| [p[0], p[1], p[2]])
                .collect()
        })
        .map_err(failed)
}

/// Velarium's surface: `degree` both ways, `nu` by `nv` poles row by row
/// (x, y, z each), its knots in full.
#[derive(Clone, Debug, PartialEq)]
pub struct Net<'a> {
    pub degree: u32,
    pub nu: u32,
    pub nv: u32,
    pub poles: &'a [f64],
    pub knots_u: &'a [f64],
    pub knots_v: &'a [f64],
}

/// Where a Velar runs free between two of its edges: after side `after`,
/// straight across the surface's parameters from `from` to `to`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Free {
    pub after: usize,
    pub from: [f64; 2],
    pub to: [f64; 2],
}

/// A face on Velarium's surface `net` bounded by copies of `edges` (the
/// first edge of each, in the round's order) and its own curves where it
/// runs `free` (`velarium.surface_of`, `face_on`): fixed, refused where
/// that leaves no face on the surface within its edges, turned to face the
/// way the first face beside it does (`face_of`: an index into `faces`,
/// per edge); `settled`, the first it does not stand square to, for rounding
/// picks the way of one it does. Inputs: `edges`; each face
/// edge from the edge it lies along.
#[allow(clippy::too_many_arguments)]
pub fn velar_face(
    net: &Net<'_>,
    edges: &[&Shape],
    free: &[Free],
    faces: &[&Shape],
    face_of: &[Option<u32>],
    settled: bool,
) -> Result<Operation> {
    let e = Shape::compound(edges.iter().copied())?;
    let f = Shape::compound(faces.iter().copied())?;
    let gaps: Vec<f64> = free
        .iter()
        .flat_map(|g| [g.after as f64, g.from[0], g.from[1], g.to[0], g.to[1]])
        .collect();
    let of: Vec<i32> = face_of.iter().map(|x| x.map_or(-1, |i| i as i32)).collect();
    sys::velar_face_made(
        net.poles,
        net.nu,
        net.nv,
        net.knots_u,
        net.knots_v,
        net.degree,
        e.raw(),
        &gaps,
        f.raw(),
        &of,
        settled,
    )
    .map(decode)
    .map_err(failed)
}

/// The start (or end, `last`) of the first edge of `edge`: where it is, its
/// unit tangent the way its parameter runs, its curvature vector.
pub fn edge_tip(edge: &Shape, last: bool) -> Result<([f64; 3], [f64; 3], [f64; 3])> {
    let v = sys::edge_tip(edge.raw(), last).map_err(failed)?;
    let v = v.as_slice();
    Ok(([v[0], v[1], v[2]], [v[3], v[4], v[5]], [v[6], v[7], v[8]]))
}

/// A face at the point of it nearest `p`: its normal and its second
/// fundamental form (`xx, xy, xz, yy, yz, zz`).
pub fn face_frame(face: &Shape, p: [f64; 3]) -> Result<([f64; 3], [f64; 6])> {
    let v = sys::face_frame(face.raw(), p[0], p[1], p[2]).map_err(failed)?;
    let v = v.as_slice();
    Ok(([v[0], v[1], v[2]], [v[3], v[4], v[5], v[6], v[7], v[8]]))
}

/// A face at the point of it nearest `p`: that point, its normal and its second
/// fundamental form (`xx, xy, xz, yy, yz, zz`).
pub fn face_near(face: &Shape, p: [f64; 3]) -> Result<([f64; 3], [f64; 3], [f64; 6])> {
    let v = sys::face_nearest_frame(face.raw(), p[0], p[1], p[2]).map_err(failed)?;
    let v = v.as_slice();
    Ok((
        [v[0], v[1], v[2]],
        [v[3], v[4], v[5]],
        [v[6], v[7], v[8], v[9], v[10], v[11]],
    ))
}

/// An edge's curve as a B-spline.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeNurbs {
    pub degree: u32,
    pub poles: Vec<[f64; 3]>,
    pub weights: Vec<f64>,
    pub knots: Vec<f64>,
    pub multiplicities: Vec<u32>,
}

/// Edge `edge` of `shape` as a B-spline over the edge's own range, exact and not
/// periodic (a circle a rational curve, a line of degree 1).
pub fn edge_nurbs(shape: &Shape, edge: u32) -> Result<EdgeNurbs> {
    let v = sys::edge_nurbs(shape.raw(), edge).map_err(failed)?;
    let v = v.as_slice();
    let (degree, poles, knots) = (v[0] as u32, v[1] as usize, v[2] as usize);
    let mut at = 3;
    let mut take = |n: usize| {
        let out = &v[at..at + n];
        at += n;
        out
    };
    Ok(EdgeNurbs {
        degree,
        poles: take(3 * poles)
            .chunks_exact(3)
            .map(|p| [p[0], p[1], p[2]])
            .collect(),
        weights: take(poles).to_vec(),
        knots: take(knots).to_vec(),
        multiplicities: take(knots).iter().map(|m| *m as u32).collect(),
    })
}

/// An edge on the Bezier curve of `poles` (x, y, z each), a line of two. No
/// inputs.
pub fn bezier_edge(poles: &[f64]) -> Result<Operation> {
    sys::bezier_edge_made(poles).map(decode).map_err(failed)
}

/// Where the first edges of `a` and `b` come nearest: the parameter on each,
/// and how far apart they are there.
pub fn edges_nearest(a: &Shape, b: &Shape) -> Result<(f64, f64, f64)> {
    let v = sys::edges_nearest(a.raw(), b.raw()).map_err(failed)?;
    let v = v.as_slice();
    Ok((v[0], v[1], v[2]))
}

/// The first edge of `edge` between two of its parameters (`from` below `to`):
/// a new edge on its curve, what a curve crossing past where it is needed is
/// cut back to. Input 0 is `edge`.
pub fn edge_part(edge: &Shape, from: f64, to: f64) -> Result<Operation> {
    sys::edge_part_made(edge.raw(), from, to)
        .map(decode)
        .map_err(failed)
}

/// One smooth patch of a skin (Velarium's `skin`): its net,
/// row by row, as a [`Net`]'s, and whether it closes round u on one seam.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinPatch {
    pub nu: u32,
    pub nv: u32,
    pub poles: Vec<f64>,
    pub knots_u: Vec<f64>,
    pub knots_v: Vec<f64>,
    pub closed: bool,
}

/// A stretch of a patch's edge along one of the curves given: which patch,
/// its v = 0 edge or its v = 1, which curve, and where the curve's parameters
/// `t` fall along the patch's `u`, in the order of u.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinRun {
    pub patch: u32,
    pub last: bool,
    pub edge: u32,
    pub t: Vec<f64>,
    pub u: Vec<f64>,
}

/// A curve of a guide that runs along a side of an open skin: its u = 0 side
/// or its u = 1 (`last`), and which of the edges given the curve is. A guide
/// of several curves is one of these for each, joined into one curve for
/// the side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinSide {
    pub last: bool,
    pub edge: u32,
}

/// Faces on a skin's patches, `degree` both ways, bounded by copies of `edges`
/// (the first edge of each) and by its own iso curves between patches, shared;
/// a shell where there are more than one, joined back round where `ring`. A
/// side of an open skin that runs along a guide (`sides`) is the guide's own
/// curve, so what is made the other side of the guide has the same edge; the skin's own curve where it does not run along it. Turned
/// to face the way the first face beside does (`face_of`: an index into `faces`,
/// per edge). Inputs: `edges` but the guides; each face edge from the edge it
/// lies along.
#[allow(clippy::too_many_arguments)]
pub fn skin_faces(
    degree: u32,
    ring: bool,
    patches: &[SkinPatch],
    runs: &[SkinRun],
    sides: &[SkinSide],
    edges: &[&Shape],
    faces: &[&Shape],
    face_of: &[Option<u32>],
) -> Result<Operation> {
    let e = Shape::compound(edges.iter().copied())?;
    let f = Shape::compound(faces.iter().copied())?;
    let mut sizes = vec![];
    let mut poles = vec![];
    let mut knots = vec![];
    for p in patches {
        sizes.extend([
            p.nu,
            p.nv,
            p.knots_u.len() as u32,
            p.knots_v.len() as u32,
            u32::from(p.closed),
        ]);
        poles.extend_from_slice(&p.poles);
        knots.extend_from_slice(&p.knots_u);
        knots.extend_from_slice(&p.knots_v);
    }
    let mut flat = vec![];
    for r in runs {
        flat.extend([
            f64::from(r.patch),
            f64::from(u8::from(r.last)),
            f64::from(r.edge),
            r.t.len() as f64,
        ]);
        flat.extend_from_slice(&r.t);
        flat.extend_from_slice(&r.u);
    }
    // a side is a run with no points: 2 the u = 0 side, 3 the u = 1 side
    for s in sides {
        flat.extend([0.0, if s.last { 3.0 } else { 2.0 }, f64::from(s.edge), 0.0]);
    }
    let of: Vec<i32> = face_of.iter().map(|x| x.map_or(-1, |i| i as i32)).collect();
    sys::skin_faces_made(
        &sizes,
        &poles,
        &knots,
        degree,
        ring,
        e.raw(),
        &flat,
        f.raw(),
        &of,
    )
    .map(decode)
    .map_err(failed)
}

/// A knit's open edges (`builders.knit_open_edges`): each edge of `shape`
/// with one face beside it that is not that face's seam, 1-based.
pub fn knit_open_edges(shape: &Shape) -> Result<Vec<u32>> {
    sys::knit_open_edges(shape.raw())
        .map(|v| v.as_slice().to_vec())
        .map_err(failed)
}

/// A shape's box, low and high corners: FreeCAD's `BoundBox`, or with
/// `optimal` its `optimalBoundingBox` (the tight one: a trimmed B-spline
/// face's `BoundBox` holds its whole control net); none where it is empty.
pub fn shape_box(shape: &Shape, optimal: bool) -> Result<Option<([f64; 3], [f64; 3])>> {
    let v = sys::shape_box(shape.raw(), optimal).map_err(failed)?;
    let v = v.as_slice();
    Ok((v.len() == 6).then(|| ([v[0], v[1], v[2]], [v[3], v[4], v[5]])))
}
