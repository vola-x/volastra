//! # cad-gcs
//!
//! The app's sketch solver, in the
//! shape of the mock kernel's first one, which it replaced there: a sketch in, its geometry solved and a report in
//! the protocol's words out. The Rust engine and the mock kernel both
//! solve with it. Its
//! equations are planegcs's (FreeCAD `planegcs/Constraints.cpp`,
//! `Geo.cpp`), ported; the solver around them is redesigned:
//!
//! - **parameters in an arena** (`geom`): every curve's parameters in one
//!   vector, an ellipse by its centre, a focus and its minor radius as
//!   planegcs has it, a B-spline's weights as `e^s` and its knots native;
//! - **rows with exact sparse gradients** (`eqs`): each equation written
//!   once over [`Num`], its gradient from [`Dual`] numbers over the few
//!   unknowns it reads;
//! - **union-find** for equalities and for the independent components a
//!   sketch falls into (`diagnose`, `solve`);
//! - **diagnosis per component** (`diagnose`): QR, dense when small and
//!   sparse (Givens) when large, rows in a fixed order of blame, relative
//!   tolerances; the rank, the freedom, dependent rows settled redundant
//!   or conflicting, the points and edges that can move;
//! - **minimum-norm steps** (`solve`): dog-leg with the right sign, Levenberg-Marquardt behind it; drags as
//!   prioritised least squares;
//! - **kept between edits** ([`Solver`]): a component whose rows and
//!   values have not changed keeps its diagnosis; a drag builds nothing;
//! - **relating** ([`relate_with`], `relate`): a relation the user adds
//!   between what they picked keeps the first pick put and turns or
//!   slides the rest, each curve's shape kept where it can, an end picked moving alone, its curve's other end
//!   put, where planegcs's least squares changes lengths;
//! - **a plain B-spline's weights held** (`build`): no freedoms unless it
//!   is rational or its control points hold them, where FreeCAD counts each.
//!
//! The solver speaks of curves and relations by their places in an
//! [`Input`], each carrying a key that names it across edits, so the sketch
//! model's stable ids come in as keys. [`solve`] and the `*_with` functions
//! read and write the protocol's [`SketchState`], whose ids are positions.
//!
//! ## Licence
//!
//! LGPL-2.1-or-later. Copyright (C) 2026 The Volastra authors.
//!
//! Parts are ported from FreeCAD (its `src/Mod/Sketcher/App/planegcs`) and changed since.
//! FreeCAD's code in them is copyright (c) 2011 Konstantinos Poulios, 2014 Victor Titov
//! (DeepSOIC).

mod absorb;
mod build;
mod collapse;
#[doc(hidden)]
pub mod corpus;
mod diagnose;
mod eqs;
pub mod feel;
mod geom;
mod linalg;
mod measure;
mod num;
mod relate;
mod session;
mod solve;
mod space;

pub use build::{CarriedIn, CurveIn, Input, Ref, RelationIn, Target};
pub use num::{Dual, Num};
pub use session::{Drag, Solution, Solver};
pub use space::{
    Faces, Near, NoFaces, comb_of, drag_space, measure as measure_space, point_now, relate_space,
    solve_space, sync_top,
};

use cad_protocol::sketch::{
    ConstraintId, EntitySource, GeoId, GeoRef, Geometry, PointPos, RefSlot, SketchState,
    SolveReport, SolveStatus,
};

/// The message a failed solve carries.
pub const FAILED: cad_words::Msg = cad_words::gcs::lib::THE_SOLVER_COULD_NOT_FIND_A;

/// The sentence a sketch with a malformed relation carries: which, and
/// what its kind relates (refused with a
/// sentence, never an error of the engine's own).
pub(crate) fn malformed_message(
    state: &SketchState,
    ids: &[ConstraintId],
) -> Option<cad_words::Text> {
    use cad_protocol::sketch::ConstraintKind as K;
    let id = *ids.first()?;
    let c = state.constraints.iter().find(|c| c.id == id)?;
    let kind = match c.kind {
        K::Coincident => "coincident",
        K::Horizontal => "horizontal",
        K::Vertical => "vertical",
        K::Parallel => "parallel",
        K::Perpendicular => "perpendicular",
        K::Tangent => "tangent",
        K::Collinear => "collinear",
        K::Concentric => "concentric",
        K::Curvature => "curvature",
        K::Flow => "flow",
        K::OnPlane => "on-plane",
        K::Equal => "equal",
        K::Midpoint => "midpoint",
        K::Symmetric => "symmetric",
        K::PointOnCurve => "point-on-curve",
        K::Fix => "fix",
        K::Pattern => "pattern",
        K::Offset => "offset",
        K::Distance => "distance",
        K::DistanceX => "distance-x",
        K::DistanceY => "distance-y",
        K::Radius => "radius",
        K::Diameter => "diameter",
        K::Angle => "angle",
        K::InternalAlignment | K::Other => "internal-alignment",
    };
    // the kind picks its whole clause in the catalogue (a sentence is never
    // built from pieces: another language orders them its own way)
    Some(cad_words::gcs::lib::relation_cannot_apply_to_what(
        id.0,
        kind,
        ids.len() - 1,
    ))
}

/// The protocol's id of curve `i` of an input made from `state`.
fn geo_id(state: &SketchState, i: usize) -> GeoId {
    let n = state.geometry.len();
    if i < n {
        GeoId(i as i32)
    } else {
        GeoId(-3 - (i - n) as i32)
    }
}

/// What a protocol reference names in an input made from `state`.
fn target(state: &SketchState, g: GeoId) -> Target {
    let n = state.geometry.len();
    match g.0 {
        -1 => Target::Axis(false),
        -2 => Target::Axis(true),
        g if g >= 0 && (g as usize) < n => Target::Curve(g as usize),
        g if g <= -3 && ((-3 - g) as usize) < state.external.len() => {
            Target::Curve(n + (-3 - g) as usize)
        }
        _ => Target::Missing,
    }
}

/// The solver's input from a protocol state: its geometry then its
/// externals; `keys` name the geometry across edits (lasting tags), else
/// their positions do.
pub fn input_of(state: &SketchState, keys: Option<&[u64]>) -> Input {
    let n = state.geometry.len();
    let mut curves = Vec::with_capacity(n + state.external.len());
    for (i, g) in state.geometry.iter().enumerate() {
        curves.push(CurveIn {
            key: keys.and_then(|k| k.get(i).copied()).unwrap_or(i as u64),
            geometry: g.geometry.clone(),
            external: false,
        });
    }
    for (k, g) in state.external.iter().enumerate() {
        curves.push(CurveIn {
            key: u64::MAX / 2 + k as u64,
            geometry: g.geometry.clone(),
            external: true,
        });
    }
    let r = |x: GeoRef| Ref {
        target: target(state, x.geo),
        pos: x.pos,
    };
    let relations = state
        .constraints
        .iter()
        .map(|c| {
            let first = r(c.first);
            let second = c.second.map(r);
            let third = c.third.map(r);
            // a relation is named by what it is and what it holds
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            c.kind.hash(&mut h);
            for t in [Some(first), second, third].into_iter().flatten() {
                match t.target {
                    Target::Curve(i) => curves[i].key.hash(&mut h),
                    other => other.hash(&mut h),
                }
                t.pos.hash(&mut h);
            }
            RelationIn {
                key: h.finish(),
                kind: c.kind,
                first,
                second,
                third,
                value: c.value,
                driving: c.driving,
                active: c.active,
                internal: false,
                absorbed: false,
            }
        })
        .collect();
    let mut input = Input {
        curves,
        relations,
        scales: vec![],
        carried: vec![],
    };
    entities_in(state, &mut input);
    input
}

/// A sketch's entities as the solver takes them: each
/// one's points, and a template's curves, move with its base point, each
/// where it is from it turned and scaled ([`CarriedIn`]), so a relation to
/// any of them moves the entity whole. A text's curves take no relations and
/// are only placed again after the solve ([`write`]).
fn entities_in(state: &SketchState, input: &mut Input) {
    let n = state.geometry.len();
    let index = |g: GeoId| usize::try_from(g.0).ok().filter(|i| *i < n);
    for e in &state.entities {
        for c in e.curves.iter().filter_map(|g| index(*g)) {
            input.curves[c].external = true;
        }
        let Some(base) = index(e.base) else {
            continue;
        };
        // its scale an unknown, which each reads
        let scale = e.free_scale.then(|| {
            input.scales.push(e.scale);
            input.scales.len() - 1
        });
        let size = if e.free_scale { 1.0 } else { e.scale };
        let (sin, cos) = e.rotation.to_radians().sin_cos();
        let from_base = |p: [f64; 2]| {
            let (x, y) = (p[0] * size, p[1] * size);
            [x * cos - y * sin, x * sin + y * cos]
        };
        let template = matches!(e.source, EntitySource::Template { .. });
        let curves = e
            .curves
            .iter()
            .zip(&e.local)
            .filter(|_| template)
            .map(|(g, l)| (*g, l.placed(from_base, e.rotation, size)));
        let points = e.points.iter().map(|p| {
            let at = from_base(e.at(p.place));
            (p.geo, Geometry::Point { at })
        });
        for (g, at) in curves.chain(points) {
            let Some(curve) = index(g).filter(|c| *c != base) else {
                continue;
            };
            input.curves[curve].external = true;
            input.carried.push(CarriedIn {
                curve,
                base,
                at,
                scale,
            });
        }
    }
}

/// The least part of its size a free entity's scale comes to in one solve: one of
/// its points dragged through the base point leaves it at the size it had
/// before it would turn inside out, not shrunk to a dot no one can grab
/// again.
const LEAST_SCALE: f64 = 0.05;

/// A solution written into the protocol state it was made from.
pub fn write(state: &mut SketchState, s: &Solution) {
    for (item, g) in state.geometry.iter_mut().zip(&s.geometry) {
        item.geometry = g.clone();
    }
    // the solver's own (`absorb`) are past the sketch's relations
    let ours = state.constraints.len();
    for &(ri, v) in s.measured.iter().filter(|(ri, _)| *ri < ours) {
        state.constraints[ri].value = Some(v);
    }
    let id = |ri: &usize| state.constraints[*ri].id;
    let ids = |v: &[usize]| {
        v.iter()
            .filter(|ri| **ri < ours)
            .map(id)
            .collect::<Vec<ConstraintId>>()
    };
    state.solve = SolveReport {
        status: s.status,
        dof: s.dof,
        conflicting: ids(&s.conflicting),
        redundant: ids(&s.redundant),
        partially_redundant: ids(&s.partially_redundant),
        malformed: ids(&s.malformed),
        free: s
            .free
            .iter()
            .filter(|(c, _)| *c < state.geometry.len())
            .map(|&(c, pos)| GeoRef {
                geo: geo_id(state, c),
                pos,
            })
            .collect(),
        message: None,
    };
    state.solve.message = match s.status {
        SolveStatus::Failed => Some(FAILED.into()),
        SolveStatus::Malformed => malformed_message(state, &state.solve.malformed),
        _ => None,
    };
    // each entity's curves where its base point now is, a
    // free one's at the scale it came to
    let mut entities = std::mem::take(&mut state.entities);
    let mut scales = s.scales.iter();
    let own = state.geometry.len();
    for e in &mut entities {
        // in `entities_in`'s order, which leaves out one without a base point
        if e.free_scale
            && usize::try_from(e.base.0).is_ok_and(|b| b < own)
            && let Some(&now) = scales.next()
            && now >= LEAST_SCALE * e.scale
        {
            e.scale = now;
        }
        e.place(&mut state.geometry);
    }
    state.entities = entities;
}

/// Solves `state` in place: its geometry moved to meet its relations (left
/// as it was when they conflict, are malformed or cannot be met), its
/// reference dimensions measured, and `state.solve` the report.
pub fn solve(state: &mut SketchState) {
    solve_with(&mut Solver::new(), state, None);
}

/// [`solve`] with a solver kept between edits.
///
/// An offset's round that its distance uses up is absorbed at the corner the
/// curves either side of it meet at, and comes back when it has a radius
/// again (`absorb`); so are [`relate_with`]'s and
/// [`drag_with`]'s.
pub fn solve_with(solver: &mut Solver, state: &mut SketchState, keys: Option<&[u64]>) {
    absorb::run(solver, state, keys, &absorb::How::Solve);
}

/// [`solve_with`] after the user added relations between what they picked
/// (`sketch.apply`'s `add_constraint` with `picked_first`): `added` names
/// each, with the reference picked first. That one stays put and the rest
/// turns or slides to meet the relations, keeping its shape where it can
/// ([`Solver::relate`]).
pub fn relate_with(
    solver: &mut Solver,
    state: &mut SketchState,
    keys: Option<&[u64]>,
    added: &[(ConstraintId, RefSlot)],
) {
    let mut relations = vec![];
    let mut picks: Vec<Ref> = vec![];
    for &(id, first) in added {
        let Some(i) = state.constraints.iter().position(|c| c.id == id) else {
            continue;
        };
        relations.push(i);
        let c = &state.constraints[i];
        let refs = [Some(c.first), c.second, c.third];
        let k = first.index();
        let in_order = std::iter::once(refs[k]).chain(
            refs.iter()
                .enumerate()
                .filter(|(j, _)| *j != k)
                .map(|(_, r)| *r),
        );
        for g in in_order.flatten() {
            let r = Ref {
                target: target(state, g.geo),
                pos: g.pos,
            };
            if !picks.contains(&r) {
                picks.push(r);
            }
        }
    }
    let how = absorb::How::Relate {
        added: relations,
        picks,
    };
    absorb::run(solver, state, keys, &how);
}

/// A drag step on `state` (`sketch.move_point`): the point `pos` of `geo`
/// to `to` (with `pos: none` the whole curve, `to` its middle or centre),
/// `along` moving as far; the relations kept, the rest moved as little as
/// it can. The verdict is the last solve's (a drag changes no relation).
pub fn drag_with(
    solver: &mut Solver,
    state: &mut SketchState,
    geo: GeoId,
    pos: PointPos,
    to: [f64; 2],
    along: &[GeoRef],
    keys: Option<&[u64]>,
) {
    let curve = |g: GeoId| match target(state, g) {
        Target::Curve(c) if c < state.geometry.len() => Some(c),
        _ => None,
    };
    let Some(c) = curve(geo) else {
        solve_with(solver, state, keys);
        return;
    };
    // a point of an entity whose scale is free resizes it about its base
    // point, which stays where it is
    let held = state
        .entities
        .iter()
        .filter(|e| e.free_scale && e.base != geo && pos != PointPos::None && e.owns(geo))
        .filter_map(|e| curve(e.base).map(|b| (b, PointPos::Start)))
        .collect();
    let drag = Drag {
        curve: c,
        pos,
        to,
        along: along
            .iter()
            .filter_map(|r| curve(r.geo).map(|c| (c, r.pos)))
            .collect(),
        held,
    };
    absorb::run(solver, state, keys, &absorb::How::Drag(drag));
}

/// What tests outside the crate check the solver's insides with.
#[doc(hidden)]
pub mod testing {
    use super::*;
    use crate::eqs::NONE;
    use crate::num::Slots;

    /// The largest difference between relation `constraint`'s rows' exact
    /// gradients and central differences at the state's geometry,
    /// relative.
    pub fn gradient_error(state: &SketchState, constraint: usize) -> f64 {
        let input = input_of(state, None);
        let sys = build::build(&input);
        let n = sys.curves.values.len();
        let unknown_of: Vec<u32> = (0..n)
            .map(|p| if sys.fixed[p] { NONE } else { p as u32 })
            .collect();
        let mut slots = Slots::default();
        let mut out = vec![];
        let mut worst = 0.0f64;
        for row in sys.rows.iter().filter(|r| r.rel == constraint) {
            let mut c = sys.curves.clone();
            eqs::gradient(&row.eq, &c, &unknown_of, &mut slots, &mut out);
            let exact = out.clone();
            for p in 0..n {
                if sys.fixed[p] {
                    continue;
                }
                let x = c.values[p];
                let h = 1e-6 * (1.0 + x.abs());
                c.values[p] = x + h;
                let fp = eqs::value_of(&row.eq, &c);
                c.values[p] = x - h;
                let fm = eqs::value_of(&row.eq, &c);
                c.values[p] = x;
                let fd = (fp - fm) / (2.0 * h);
                let g = exact
                    .iter()
                    .find(|(u, _)| *u as usize == p)
                    .map_or(0.0, |x| x.1);
                worst = worst.max((fd - g).abs() / (1.0 + g.abs()));
            }
        }
        worst
    }

    /// The Jacobian of `state`'s rows at its geometry, dense, over its
    /// unknowns (every parameter an external or a Fix alone does not hold),
    /// its exact gradients: for checking the diagnosis by another way.
    pub fn jacobian(state: &SketchState) -> Vec<Vec<f64>> {
        let input = input_of(state, None);
        let sys = build::build(&input);
        let mut column = vec![NONE; sys.curves.values.len()];
        let mut unknowns = 0u32;
        for (c, fixed) in column.iter_mut().zip(&sys.fixed) {
            if !fixed {
                *c = unknowns;
                unknowns += 1;
            }
        }
        let mut slots = Slots::default();
        let mut out = vec![];
        sys.rows
            .iter()
            .map(|row| {
                eqs::gradient(&row.eq, &sys.curves, &column, &mut slots, &mut out);
                let mut r = vec![0.0; unknowns as usize];
                for &(u, g) in &out {
                    r[u as usize] += g;
                }
                r
            })
            .collect()
    }

    /// How many rows each relation of `state` makes (a malformed one, or
    /// a reference dimension, none).
    pub fn rows(state: &SketchState) -> Vec<usize> {
        let input = input_of(state, None);
        let sys = build::build(&input);
        (0..state.constraints.len())
            .map(|i| sys.rows.iter().filter(|r| r.rel == i).count())
            .collect()
    }
}
