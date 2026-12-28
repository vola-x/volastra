//! A sketch solved, and what is kept between solves: each component's
//! diagnosis, by what it was made from (its rows, its relations, its
//! parameters' values), so an edit diagnoses only the components it
//! changed; and the system last built, so a drag's steps build nothing.
//!
//! The order of a solve is FreeCAD's (`SketchObject::solve`): diagnose at
//! the geometry as it is, then solve unless something conflicts, the
//! sketch is over-constrained or a relation is malformed. Unlike FreeCAD's
//! (GCS.cpp 1934-1947), every component's outcome counts:
//! one that fails fails the solve, whichever comes after it; and a solve
//! that meets the relations only with a curve the sketch drew collapsed is
//! none: those relations conflict (`collapse`).

use crate::build::{self, Input, Ref, RelationIn, Role, System};
use crate::collapse;
use crate::diagnose::{self, Component, Diagnosis};
use crate::eqs::{self, Eq, NONE, Scalar};
use crate::geom::{Kind, Point};
use crate::linalg::SparseVec;
use crate::num::Slots;
use crate::solve::{self, MET, Outcome, Problem, Rest, Target};
use cad_protocol::sketch::{ConstraintKind, Geometry, PointPos, SolveStatus};
use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// A dependent row whose residual is under this once the rest is solved
/// is redundant (planegcs's `convergenceRedundant`, on its square).
pub(crate) const REDUNDANT: f64 = 1e-5;

/// What a solve gives, in the solver's terms: relations and curves by
/// their places in the [`Input`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solution {
    pub status: SolveStatus,
    pub dof: i32,
    pub conflicting: Vec<usize>,
    pub redundant: Vec<usize>,
    pub partially_redundant: Vec<usize>,
    pub malformed: Vec<usize>,
    /// Curves that can still move: `None` for its own parameters (an
    /// edge's), else the point.
    pub free: Vec<(usize, PointPos)>,
    /// Each curve's geometry now (an external as it was).
    pub geometry: Vec<Geometry>,
    /// Each of the input's scales now ([`Input::scales`]).
    pub scales: Vec<f64>,
    /// What each reference dimension measures now (relation, value).
    pub measured: Vec<(usize, f64)>,
}

/// A drag: the point `pos` of curve `curve` (or with `pos: none` the whole
/// curve, `to` its middle or centre) goes to `to`, and each of `along`
/// as far as it goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    pub curve: usize,
    pub pos: PointPos,
    pub to: [f64; 2],
    pub along: Vec<(usize, PointPos)>,
    /// What stays where it is while it moves (a free entity's base point
    /// while one of its box points is dragged).
    pub held: Vec<(usize, PointPos)>,
}

#[derive(Clone)]
struct Kept {
    shape: u64,
    sys: System,
    comps: Vec<Component>,
    /// The rows each component solves.
    rows: Vec<Vec<usize>>,
    /// Whether each component solved: one that did not stays put in a drag.
    solved: Vec<bool>,
    /// The last solve's verdict, which a drag keeps.
    verdict: Solution,
    /// The drag under way, if the last thing asked was a step of one.
    gesture: Option<Gesture>,
}

/// A drag from its first step to its last. What it leaves where it is stays
/// where it was as the drag began: read anew at each step, what had to give
/// way a little stayed given way, and a long drag wandered off with the rest
/// of the curve.
#[derive(Clone)]
struct Gesture {
    curve: usize,
    pos: PointPos,
    along: Vec<(usize, PointPos)>,
    /// The control points' handles it holds ([`poles_held`]), and what the
    /// drag itself names ([`Drag::held`]), and where.
    held: Vec<(usize, PointPos, [f64; 2])>,
    /// The radii of the sketch's rounds as it began, by their parameters.
    radii: Vec<(usize, f64)>,
    /// Every parameter as it began.
    began: Vec<f64>,
}

/// The least part of its size a drag leaves a circle's, an arc's or an
/// ellipse's radius: at none a round is a point, which no pointer pulls open
/// again (an arc between two lines, its centre dragged into the corner,
/// stayed there).
const LEAST_RADIUS: f64 = 0.01;

impl Gesture {
    fn is(&self, d: &Drag) -> bool {
        self.curve == d.curve && self.pos == d.pos && self.along == d.along
    }
}

/// Diagnoses by [`key`], which is a hash already.
type Cache = HashMap<u64, Arc<Diagnosis>, std::hash::BuildHasherDefault<Keyed>>;

/// A key as its own hash.
#[derive(Default)]
struct Keyed(u64);

impl Hasher for Keyed {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(*b);
        }
    }
    fn write_u64(&mut self, k: u64) {
        self.0 = k;
    }
}

/// The solver kept between edits.
#[derive(Clone, Default)]
pub struct Solver {
    /// Diagnoses by what they were made from.
    cache: Cache,
    kept: Option<Kept>,
    /// A sketch in space's drag under way (`space::drag_space`).
    pub(crate) in_space: Option<crate::space::Gesture>,
}

/// The functionals asked of a component: each curve's points (x and y)
/// and its own parameters, with what they report as.
fn functionals(sys: &System, comp: &Component) -> (Vec<SparseVec>, Vec<(usize, PointPos)>) {
    // each curve with its first unknown here and the one past its last (the
    // parameters are in order, a curve's together): a spline's own are gone
    // through here, not the whole curve for each component it is in
    let mut curves: Vec<(usize, usize, usize)> = vec![];
    for (k, &p) in comp.params.iter().enumerate() {
        match (sys.owner[p], curves.last_mut()) {
            (usize::MAX, _) => {}
            (c, Some(last)) if last.0 == c => last.2 = k + 1,
            (c, _) => curves.push((c, k, k + 1)),
        }
    }
    let mut unknown_of = crate::linalg::Places::new(sys.curves.values.len());
    for (k, &p) in comp.params.iter().enumerate() {
        unknown_of.put(p, k as u32);
    }
    // an entity's curves and points move as its base point and scale do, none
    // of their own parameters an unknown
    let known = |p: usize| unknown_of[p] != NONE;
    curves.extend(
        sys.follows
            .iter()
            .filter(|(_, (base, scale))| {
                known(*base) || known(*base + 1) || scale.is_some_and(known)
            })
            .map(|(c, _)| (*c, 0, 0)),
    );
    let mut slots = Slots::default();
    let mut out = vec![];
    let mut fs = vec![];
    let mut what = vec![];
    for (c, from, to) in curves {
        let curve = &sys.curves.curves[c];
        let at = curve.at;
        // its parameters that are its edge's: a round's but its centre, all a
        // spline's
        let edge = match &curve.kind {
            Kind::Point | Kind::Line => 0..0,
            Kind::Circle => 2..3,
            Kind::Arc | Kind::Ellipse => 2..5,
            Kind::EllipticalArc => 2..7,
            Kind::BSpline(_) => 0..curve.len,
        };
        for (k, &p) in comp.params.iter().enumerate().take(to).skip(from) {
            if p >= at && edge.contains(&(p - at)) {
                fs.push(vec![(k as u32, 1.0)]);
                what.push((c, PointPos::None));
            }
        }
        for e in edge.filter(|_| to == 0) {
            if sys.curves.carried(at + e).is_some() {
                let eq = Eq::Equal {
                    a: Scalar::Param(at + e),
                    b: Scalar::Fixed(0.0),
                    ratio: 1.0,
                };
                eqs::gradient(&eq, &sys.curves, &unknown_of, &mut slots, &mut out);
                fs.push(out.clone());
                what.push((c, PointPos::None));
            }
        }
        let points: Vec<(PointPos, Point)> = match &curve.kind {
            Kind::Point => vec![(PointPos::Start, Point::Params(at))],
            Kind::Line => vec![
                (PointPos::Start, Point::Params(at)),
                (PointPos::End, Point::Params(at + 2)),
            ],
            Kind::Circle | Kind::Ellipse => vec![(PointPos::Mid, Point::Params(at))],
            Kind::Arc => vec![
                (PointPos::Start, Point::ArcEnd(c, false)),
                (PointPos::End, Point::ArcEnd(c, true)),
                (PointPos::Mid, Point::Params(at)),
            ],
            Kind::EllipticalArc => vec![
                (PointPos::Start, Point::EllipseEnd(c, false)),
                (PointPos::End, Point::EllipseEnd(c, true)),
                (PointPos::Mid, Point::Params(at)),
            ],
            Kind::BSpline(s) => vec![
                (
                    PointPos::Start,
                    if s.clamped_start() {
                        Point::Params(at)
                    } else {
                        Point::SplineEnd(c, false)
                    },
                ),
                (
                    PointPos::End,
                    if s.clamped_end() {
                        Point::Params(at + 2 * (s.poles - 1))
                    } else {
                        Point::SplineEnd(c, true)
                    },
                ),
            ],
        };
        for (pos, p) in points {
            for axis in 0..2 {
                let eq = Eq::Equal {
                    a: Scalar::coord(p, axis),
                    b: Scalar::Fixed(0.0),
                    ratio: 1.0,
                };
                eqs::gradient(&eq, &sys.curves, &unknown_of, &mut slots, &mut out);
                fs.push(out.clone());
                what.push((c, pos));
            }
        }
    }
    (fs, what)
}

/// A quick 64-bit hash for the solver's own keys (a diagnosis's, a
/// sketch's shape): a multiply and a shift per word, SipHash's care for
/// hostile input not needed and its cost a tenth of a small sketch's
/// solve.
#[derive(Default)]
struct Quick(u64);

impl std::hash::Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut w = [0u8; 8];
            w[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(w));
        }
    }
    fn write_u64(&mut self, w: u64) {
        let h = (self.0 ^ w)
            .wrapping_add(0x9E37_79B9_7F4A_7C15)
            .wrapping_mul(0xBF58_476D_1CE4_E5B9);
        self.0 = h ^ (h >> 31);
    }
    fn write_usize(&mut self, w: usize) {
        self.write_u64(w as u64);
    }
    fn write_u32(&mut self, w: u32) {
        self.write_u64(u64::from(w));
    }
    fn write_u8(&mut self, w: u8) {
        self.write_u64(u64::from(w));
    }
    fn write_i32(&mut self, w: i32) {
        self.write_u64(w as u64);
    }
}

/// What a component's diagnosis reads besides its unknowns ([`still`]).
struct Still {
    /// Per curve, its values that nothing moves.
    curves: Vec<u64>,
    /// Per parameter of an entity's base point and scale, what they carry.
    carried: HashMap<usize, u64>,
}

/// Each curve's values that nothing moves (an external's, geometry a Fix
/// holds), hashed: what a row reads besides its component's unknowns, and
/// what the build decides from too. Once a solve: a projected spline's
/// Equal makes every control point a component of its own, and each hashing
/// both curves whole took the square of them. Of an entity's
/// curve, where it is from its base point, which does not move; and by that
/// point, what it carries, as what is asked of a component is asked of those
/// curves too.
fn still(sys: &System, input: &Input) -> Still {
    let curves: Vec<u64> = sys
        .curves
        .curves
        .iter()
        .map(|c| {
            let mut h = Quick::default();
            for p in (c.at..c.at + c.len).filter(|&p| sys.fixed[p]) {
                (p - c.at).hash(&mut h);
                match sys.curves.carried(p) {
                    Some(by) => (by.k.to_bits(), by.scale.is_some()).hash(&mut h),
                    None => sys.curves.values[p].to_bits().hash(&mut h),
                }
            }
            h.finish()
        })
        .collect();
    let mut carried: HashMap<usize, u64> = HashMap::new();
    for (&c, &(base, scale)) in &sys.follows {
        for p in [Some(base), Some(base + 1), scale].into_iter().flatten() {
            let so_far = carried.entry(p).or_default();
            let mut h = Quick(*so_far);
            input.curves[c].key.hash(&mut h);
            curves[c].hash(&mut h);
            *so_far = h.finish();
        }
    }
    Still { curves, carried }
}

/// What a component's diagnosis is made from: its rows' relations and
/// roles, its parameters' places and values, and those of what does not move
/// ([`still`]'s).
fn key(sys: &System, input: &Input, comp: &Component, still: &Still) -> u64 {
    let mut h = Quick::default();
    comp.params.len().hash(&mut h);
    for &p in &comp.params {
        let owner = sys.owner[p];
        if owner != usize::MAX {
            input.curves[owner].key.hash(&mut h);
            (p - sys.curves.curves[owner].at).hash(&mut h);
        } else {
            u64::MAX.hash(&mut h);
        }
        sys.curves.values[p].to_bits().hash(&mut h);
        still.carried.get(&p).hash(&mut h);
    }
    // a relation's rows follow one another: what it is is hashed once
    let mut last = usize::MAX;
    for &r in &comp.rows {
        let row = &sys.rows[r];
        (row.role as u8).hash(&mut h);
        std::mem::discriminant(&row.eq).hash(&mut h);
        if row.rel == last {
            continue;
        }
        last = row.rel;
        let rel = &input.relations[row.rel];
        rel.key.hash(&mut h);
        rel.kind.hash(&mut h);
        rel.driving.hash(&mut h);
        rel.value.map(f64::to_bits).hash(&mut h);
        for t in [Some(rel.first), rel.second, rel.third]
            .into_iter()
            .flatten()
        {
            match t.target {
                build::Target::Curve(c) => {
                    input.curves[c].key.hash(&mut h);
                    still.curves[c].hash(&mut h);
                }
                build::Target::Axis(v) => (u64::MAX - 1 - u64::from(v)).hash(&mut h),
                build::Target::Missing => (u64::MAX - 3).hash(&mut h),
            }
            t.pos.hash(&mut h);
        }
    }
    h.finish()
}

/// The shape of a sketch: what decides its system but its values.
fn shape(input: &Input) -> u64 {
    let mut h = Quick::default();
    for c in &input.curves {
        c.key.hash(&mut h);
        c.external.hash(&mut h);
        std::mem::discriminant(&c.geometry).hash(&mut h);
        if let Geometry::BSpline {
            poles,
            knots,
            multiplicities,
            degree,
            periodic,
            ..
        } = &c.geometry
        {
            poles.len().hash(&mut h);
            for k in knots {
                k.to_bits().hash(&mut h);
            }
            multiplicities.hash(&mut h);
            degree.hash(&mut h);
            periodic.hash(&mut h);
            // whether its weights are unknowns
            build::rational(&c.geometry).hash(&mut h);
        }
    }
    for r in &input.relations {
        r.key.hash(&mut h);
        r.kind.hash(&mut h);
        r.first.hash(&mut h);
        r.second.hash(&mut h);
        r.third.hash(&mut h);
        r.value.map(f64::to_bits).hash(&mut h);
        r.driving.hash(&mut h);
        r.active.hash(&mut h);
        r.absorbed.hash(&mut h);
    }
    input.scales.len().hash(&mut h);
    // where each part of an entity is from its base point is in its system
    for c in &input.carried {
        (c.curve, c.base, c.scale).hash(&mut h);
        for v in build::params_of(&c.at).into_iter().flat_map(|x| x.1) {
            v.to_bits().hash(&mut h);
        }
    }
    h.finish()
}

impl Solver {
    pub fn new() -> Solver {
        Solver::default()
    }

    /// Forgets the drag before: the next step begins one of its own. A step
    /// of the same point is else taken for the same drag's, held to where
    /// the sketch was as that one began.
    pub fn let_go(&mut self) {
        self.in_space = None;
        if let Some(kept) = &mut self.kept {
            kept.gesture = None;
        }
    }

    /// Solves `input` and reports it as solved: each component solved with
    /// its rows (less those a diagnosis already found dependent), then
    /// diagnosed where it came to rest, so the freedom, the redundancy and
    /// what can move are the solved sketch's. Only a component that will
    /// not solve is diagnosed where it was drawn, to say why (conflicting
    /// relations, a relation that cannot be met); it stays as drawn, with
    /// every component sharing a curve or a relation with it (`held_with`),
    /// and the others are solved (in FreeCAD, and here
    /// before, nothing moved). A diagnosis is kept by the values it was made at, so the
    /// next edit finds the solved sketch's ready.
    pub fn solve(&mut self, input: &Input) -> Solution {
        let mut sys = build::build(input);
        let (comps, reads) = diagnose::components(&sys);
        // rows that read nothing that moves: met or not, whatever is solved
        let constant: Vec<usize> = (0..sys.rows.len())
            .filter(|&r| reads[r].is_empty())
            .collect();
        let start = sys.curves.values.clone();
        let still = still(&sys, input);
        let mut keep = Cache::default();
        let n = comps.len();
        let asked: Vec<Vec<(usize, PointPos)>> =
            comps.iter().map(|c| functionals(&sys, c).1).collect();
        // what each component comes to: its diagnosis and whether that is
        // at its solution
        let mut found: Vec<Option<(Arc<Diagnosis>, bool)>> = vec![None; n];
        // a malformed relation adds no rows: the rest solves without it,
        // the status still naming it
        let mut stuck = false;
        let mut failed = false;
        let diagnose_here = |sys: &System, cache: &Cache, keep: &mut Cache, comp: &Component| {
            let k = key(sys, input, comp, &still);
            let d = match cache.get(&k).or_else(|| keep.get(&k)) {
                Some(d) => d.clone(),
                None if comp.rows.is_empty() => {
                    let (fs, _) = functionals(sys, comp);
                    Arc::new(Diagnosis {
                        unknowns: comp.params.len(),
                        rank: 0,
                        free: (0..comp.params.len()).collect(),
                        moves: fs.iter().map(|f| !f.is_empty()).collect(),
                        ..Default::default()
                    })
                }
                None => {
                    let (fs, _) = functionals(sys, comp);
                    Arc::new(diagnose::diagnose(sys, comp, &fs))
                }
            };
            keep.insert(k, d.clone());
            d
        };
        {
            for (i, comp) in comps.iter().enumerate() {
                // a diagnosis made here before says which rows to leave out
                let known = self.cache.get(&key(&sys, input, comp, &still)).cloned();
                let rows = match &known {
                    Some(d) => accepted(&sys, comp, d),
                    None => comp.rows.clone(),
                };
                let met = rows
                    .iter()
                    .all(|&r| eqs::value_of(&sys.rows[r].eq, &sys.curves).abs() <= MET);
                if met {
                    let d = diagnose_here(&sys, &self.cache, &mut keep, comp);
                    found[i] = Some((d, true));
                    continue;
                }
                let pb = Problem::new(&mut sys, &comp.params, &rows);
                if solve::solve(&mut sys, &pb) == Outcome::Solved
                    && meets(&sys, &rows)
                    && solve::bounded(&mut sys, &comp.params, &rows)
                {
                    let d = diagnose_here(&sys, &self.cache, &mut keep, comp);
                    found[i] = Some((d, true));
                    continue;
                }
                // it will not solve: why, where it was drawn
                for &p in &comp.params {
                    sys.curves.values[p] = start[p];
                }
                sys.curves.carry();
                let d = diagnose_here(&sys, &self.cache, &mut keep, comp);
                let dependent = !d.dependent.is_empty();
                // what a Fix holds that the other relations decide is let
                // go: they move it (FreeCAD's Block holds only the freedom
                // the rest leaves)
                let lets_go = d
                    .dropped
                    .iter()
                    .any(|&j| sys.rows[comp.rows[j]].role == Role::Hold);
                if known.is_none() && (dependent || lets_go) {
                    // without what depends on the rest, it may
                    let rows = accepted(&sys, comp, &d);
                    let pb = Problem::new(&mut sys, &comp.params, &rows);
                    let solved = solve::solve(&mut sys, &pb) == Outcome::Solved
                        && meets(&sys, &rows)
                        && solve::bounded(&mut sys, &comp.params, &rows);
                    let all_met = solved
                        && d.dependent.iter().all(|(j, _)| {
                            eqs::value_of(&sys.rows[comp.rows[*j]].eq, &sys.curves).abs()
                                < REDUNDANT
                        });
                    if all_met {
                        let d = diagnose_here(&sys, &self.cache, &mut keep, comp);
                        found[i] = Some((d, true));
                        continue;
                    }
                    for &p in &comp.params {
                        sys.curves.values[p] = start[p];
                    }
                    sys.curves.carry();
                }
                if dependent {
                    stuck = true;
                } else {
                    failed = true;
                }
                found[i] = Some((d, false));
            }
        }
        // a solve that meets the relations only with a curve the sketch
        // drew collapsed is none: the relations that collapse it conflict, named over every component the curve is in
        let mut collapses: Vec<Vec<usize>> = vec![];
        {
            let every: Vec<usize> = (0..start.len()).collect();
            let gone = collapse::collapsed(&sys, &every, &start);
            if !gone.is_empty() {
                let solved = sys.curves.values.clone();
                let (comp, touched) = touching(&sys, &comps, &gone);
                for &p in &comp.params {
                    sys.curves.values[p] = start[p];
                }
                sys.curves.carry();
                if collapse::kept(&mut sys, &comp, &gone, &solved) {
                    // solved keeping their sizes: diagnosed where they rest
                    for &i in &touched {
                        let d = diagnose_here(&sys, &self.cache, &mut keep, &comps[i]);
                        found[i] = Some((d, true));
                    }
                } else {
                    let group = collapse::blamed(&mut sys, &comp, &gone, &solved);
                    if group.is_empty() {
                        failed = true;
                    } else {
                        stuck = true;
                        collapses.push(group);
                    }
                    // what collapses stays as drawn, the rest as solved
                    for &p in &comp.params {
                        sys.curves.values[p] = start[p];
                    }
                    sys.curves.carry();
                    for &i in &touched {
                        let d = diagnose_here(&sys, &self.cache, &mut keep, &comps[i]);
                        found[i] = Some((d, false));
                    }
                }
            }
        }
        // a component stuck or failed stays as drawn (put back above), and
        // so does every one sharing a curve or a relation with it; the
        // others are solved: a relation that cannot hold freezes only what
        // it touches (FreeCAD, and this before, moved
        // nothing)
        let was: Vec<bool> = found
            .iter()
            .map(|f| f.as_ref().is_none_or(|(_, s)| *s))
            .collect();
        let held = held_with(&sys, &comps, &was);
        for (i, comp) in comps.iter().enumerate() {
            if was[i] && !held[i] {
                for &p in &comp.params {
                    sys.curves.values[p] = start[p];
                }
                sys.curves.carry();
                let d = diagnose_here(&sys, &self.cache, &mut keep, comp);
                found[i] = Some((d, false));
            }
        }
        let diagnoses: Vec<(Arc<Diagnosis>, bool)> =
            found.into_iter().map(|f| f.unwrap_or_default()).collect();
        let moved = diagnoses.iter().any(|(_, solved)| *solved);
        let solved: Vec<bool> = diagnoses.iter().map(|(_, s)| *s).collect();
        // a sketch's solves keep what this one made, and nothing older
        self.cache = keep;
        let (mut out, rows) = verdict(&sys, &comps, &diagnoses, &asked, &constant, &collapses);
        out.status = status(&out, failed && out.conflicting.is_empty() && out.dof >= 0);
        if stuck || failed || !sys.malformed.is_empty() {
            // what an unsolved sketch leaves free is not said (FreeCAD's
            // report is of its last solved sketch)
            out.free.clear();
        }
        report(input, &sys, moved, &mut out);
        self.kept = Some(Kept {
            shape: shape(input),
            sys,
            comps,
            rows,
            solved,
            verdict: Solution {
                geometry: vec![],
                measured: vec![],
                ..out.clone()
            },
            gesture: None,
        });
        out
    }

    /// Solves `input` after the user added relations between what they
    /// picked (`added`, their places in the input; `picks`, the references
    /// picked, the first first): relating first ([`crate::relate`]: what
    /// was picked first stays put, the rest turns or slides keeping its
    /// shape where it can, an end picked moving alone, and), then the
    /// solve that reports the sketch where relating left it. Where
    /// relating finds no way, or leaves a sketch that does not solve, the
    /// plain solve of `input`, as any edit.
    pub fn relate(&mut self, input: &Input, added: &[usize], picks: &[Ref]) -> Solution {
        let added: Vec<usize> = added
            .iter()
            .copied()
            .filter(|&i| input.relations.get(i).is_some_and(relating))
            .collect();
        if added.is_empty() {
            return self.solve(input);
        }
        let mut sys = build::build(input);
        let drawn = sys.curves.values.clone();
        if !crate::relate::relate(&mut sys, input, &added, picks) {
            return self.solve(input);
        }
        // relating never collapses a curve: where it would,
        // the plain solve says why
        let every: Vec<usize> = (0..drawn.len()).collect();
        if !collapse::collapsed(&sys, &every, &drawn).is_empty() {
            return self.solve(input);
        }
        let mut moved = input.clone();
        for (c, ci) in moved.curves.iter_mut().enumerate() {
            if !ci.external {
                ci.geometry = geometry_of(&sys, c, &ci.geometry, true);
            }
        }
        let out = self.solve(&moved);
        if matches!(
            out.status,
            SolveStatus::Ok | SolveStatus::Redundant | SolveStatus::PartiallyRedundant
        ) {
            out
        } else {
            self.solve(input)
        }
    }

    /// A drag step: the system last built (if `input` has its shape) with
    /// `input`'s values, its verdict kept (FreeCAD's drag diagnoses
    /// nothing); the components the drag reaches solved with it. What
    /// did not solve stays put, the rest drags; a sketch
    /// none of which solved does not drag.
    pub fn drag(&mut self, input: &Input, drag: &Drag) -> Solution {
        // the sketch as last solved or dragged, and nothing else since: an
        // undo or a drag given up moves it back, and where each point is on
        // a spline is then to be found again
        if !matches!(&self.kept, Some(k) if k.shape == shape(input) && as_left(&k.sys, input)) {
            let _ = self.solve(input);
        }
        let Some(kept) = self.kept.as_mut() else {
            return Solution::default();
        };
        for (c, ci) in input.curves.iter().enumerate() {
            if let Some((_, v)) = build::params_of(&ci.geometry) {
                let at = kept.sys.curves.curves[c].at;
                kept.sys.curves.values[at..at + v.len()].copy_from_slice(&v);
            }
        }
        // a free entity's scale as the sketch has it now (typed, undone or
        // stopped at its least since the last solve), as its curves are
        for (&p, &v) in kept.sys.scales.iter().zip(&input.scales) {
            kept.sys.curves.values[p] = v;
        }
        kept.sys.curves.carry();
        let mut out = kept.verdict.clone();
        // what conflicts stays put; the rest drags
        let blocked = !kept.solved.iter().any(|s| *s);
        let sys = &mut kept.sys;
        let start = sys.curves.values.clone();
        let mut failed = false;
        if !blocked {
            let mut wanted: Vec<Target> = vec![];
            let mut pieces = vec![(drag.curve, drag.pos, drag.to)];
            // each by as far as the one held goes from where it was as the
            // drag began
            let began = match &kept.gesture {
                Some(g) if g.is(drag) => home(sys, &g.began),
                _ => {
                    kept.gesture = None;
                    start.clone()
                }
            };
            sys.curves.values.clone_from(&began);
            if !drag.along.is_empty()
                && let Some(from) = handle(sys, drag.curve, drag.pos)
            {
                let by = [drag.to[0] - from[0], drag.to[1] - from[1]];
                for &(c, pos) in &drag.along {
                    if let Some(h) = handle(sys, c, pos) {
                        pieces.push((c, pos, [h[0] + by[0], h[1] + by[1]]));
                    }
                }
            }
            sys.curves.values.clone_from(&start);
            // what the ends of the spline it moves lie on stays exactly where
            // it is, free again for the report below
            // (a part of an entity moves with it, none of it apart)
            let carried = sys.follows.contains_key(&drag.curve);
            let (still, about) = if carried {
                (vec![], None)
            } else {
                curves_held_on(input, sys, drag, &pieces)
            };
            // a tension dragged goes along the way its end leaves
            if let Some(l) = about
                && let (Some(e), Some(d), Some(o)) = (
                    handle(sys, l.end, PointPos::Mid),
                    handle(sys, drag.curve, PointPos::Mid),
                    handle(sys, l.other, PointPos::Mid),
                )
            {
                pieces[0].2 = l.along(e, d, o, drag.to);
            }
            if kept.gesture.is_none() {
                // a control point dragged moves alone, its curve's ends
                // fixed, as in space (`space::drag_space`);
                // not where what its ends lie on holds still, which says how
                // its other control points follow (`held_on`)
                let poles = if still.is_empty() && !carried {
                    poles_held(input, sys, drag, &pieces)
                } else {
                    vec![]
                };
                let held = poles
                    .into_iter()
                    .map(|c| (c, PointPos::Mid))
                    .chain(drag.held.iter().copied())
                    .filter_map(|(c, pos)| Some((c, pos, handle(sys, c, pos)?)))
                    .collect();
                kept.gesture = Some(Gesture {
                    curve: drag.curve,
                    pos: drag.pos,
                    along: drag.along.clone(),
                    held,
                    radii: radii(sys),
                    began: sys.curves.values.clone(),
                });
            }
            // where a point on a spline stops, and how small a round goes
            let mut bounds: Vec<solve::Bound> = solve::bounds(sys);
            for &(param, r) in kept.gesture.iter().flat_map(|g| &g.radii) {
                bounds.push(solve::Bound {
                    param,
                    least: (LEAST_RADIUS * r).min(sys.curves.values[param]),
                    most: f64::INFINITY,
                });
            }
            let frozen = Frozen::of(sys, &still);
            frozen.hold(sys, true);
            let mut rest = Rest::at(&began);
            sys.curves.values.clone_from(&began);
            for &(c, pos, to) in &pieces {
                targets(sys, c, pos, to, &mut wanted, &mut rest);
            }
            // a part of an entity: its base point and its scale say where the
            // rest of it goes
            if carried {
                rest = Rest::at(&began);
            }
            for &(c, pos, at) in kept.gesture.iter().flat_map(|g| &g.held) {
                let from = wanted.len();
                targets(sys, c, pos, at, &mut wanted, &mut Rest::at(&began));
                for t in &mut wanted[from..] {
                    t.weight = solve::HELD;
                }
            }
            sys.curves.values.clone_from(&start);
            let groups = reached(sys, &kept.comps, &kept.rows, &kept.solved, &frozen, &wanted);
            for (comp, rows, reached) in groups {
                let pb = Problem::new(sys, &comp.params, &rows);
                if solve::drag(sys, &pb, &reached, &bounds, &rest) != Outcome::Solved
                    || !solve::bounded(sys, &comp.params, &rows)
                {
                    failed = true;
                }
            }
            frozen.hold(sys, false);
        }
        if failed {
            out.status = SolveStatus::Failed;
        }
        let moved = !blocked && !failed;
        if !moved {
            sys.curves.values = start;
        }
        report(input, sys, moved, &mut out);
        out
    }
}

/// The radii that are unknowns: a circle's, an arc's, an ellipse's minor one.
fn radii(sys: &System) -> Vec<(usize, f64)> {
    sys.curves
        .curves
        .iter()
        .filter_map(|c| match c.kind {
            Kind::Circle | Kind::Arc => Some(c.at + 2),
            Kind::Ellipse | Kind::EllipticalArc => Some(c.at + 4),
            _ => None,
        })
        .filter(|&p| !sys.fixed[p] && sys.curves.values[p] > 0.0)
        .map(|p| (p, sys.curves.values[p]))
        .collect()
}

/// `began`, an arc's angles within half a turn of where they are.
fn home(sys: &System, began: &[f64]) -> Vec<f64> {
    let tau = std::f64::consts::TAU;
    let mut out = began.to_vec();
    for c in &sys.curves.curves {
        let angles = match c.kind {
            Kind::Arc => 3..5,
            Kind::EllipticalArc => 5..7,
            _ => continue,
        };
        for p in angles.map(|k| c.at + k) {
            let d = began[p] - sys.curves.values[p];
            out[p] -= (d / tau).round() * tau;
        }
    }
    out
}

/// Whether `input`'s curves are where `sys` has them: what was last solved or
/// dragged came back as it was given.
fn as_left(sys: &System, input: &Input) -> bool {
    let tau = std::f64::consts::TAU;
    input.curves.iter().enumerate().all(|(c, ci)| {
        let curve = &sys.curves.curves[c];
        if ci.external {
            return true;
        }
        let Some((_, v)) = build::params_of(&ci.geometry) else {
            return true;
        };
        // an arc's angles, which come back within a turn
        let angles = match curve.kind {
            Kind::Arc => 3..5,
            Kind::EllipticalArc => 5..7,
            _ => 0..0,
        };
        let had = &sys.curves.values[curve.at..curve.at + curve.len];
        v.iter().zip(had).enumerate().all(|(i, (a, b))| {
            let d = if angles.contains(&i) {
                (a - b + tau / 2.0).rem_euclid(tau) - tau / 2.0
            } else {
                a - b
            };
            d.abs() <= 1e-6 * (1.0 + b.abs())
        })
    })
}

/// What stays where it is while `drag` moves: where it moves a control point
/// of a curve, or a curve's end, the curve's other control points, but those
/// that move with it (`pieces`, the curve whole there holding nothing) and any
/// where the dragged one is (an end's pole, an end dragged). Without it the
/// rest moved as little as the relations let it, and a relation reading every
/// pole of the curve (a point on it) spread its correction to the curve's
/// ends. Which poles is [`held_poles`]'s, a sketch in space's too.
fn poles_held(
    input: &Input,
    sys: &System,
    drag: &Drag,
    pieces: &[(usize, PointPos, [f64; 2])],
) -> Vec<usize> {
    with_poles(input, sys, drag, pieces, |of| {
        held_poles(
            drag.curve,
            matches!(drag.pos, PointPos::Start | PointPos::End),
            of,
        )
    })
}

/// The curves `drag` leaves exactly where they are: those the ends of the
/// spline it moves are held on, but those it moves too ([`held_on`]'s, a
/// sketch in space's too); and where it drags the control point next to an
/// end held smooth there, the end's own control point ([`leaves_from`]).
fn curves_held_on(
    input: &Input,
    sys: &System,
    drag: &Drag,
    pieces: &[(usize, PointPos, [f64; 2])],
) -> (Vec<usize>, Option<Leaving<usize>>) {
    let curve_of = |r: &Ref| match r.target {
        build::Target::Curve(c) => Some(c),
        _ => None,
    };
    let holds: Vec<Hold<usize>> = input
        .relations
        .iter()
        .filter(|r| r.active)
        .filter_map(|r| {
            let first = (curve_of(&r.first)?, r.first.pos);
            let second = r.second.as_ref().and_then(|s| Some((curve_of(s)?, s.pos)));
            end_held_on(r.kind, first, second, r.third.is_some())
        })
        .collect();
    if holds.is_empty() {
        return (vec![], None);
    }
    with_poles(input, sys, drag, pieces, |of| {
        let still = held_on(drag.curve, &holds, of);
        let about = leaves_from(drag.curve, &holds, &still, of);
        (still, about)
    })
}

/// `f` given what [`held_poles`] and [`held_on`] ask of a sketch on a plane
/// as `drag` moves `pieces`.
fn with_poles<R>(
    input: &Input,
    sys: &System,
    drag: &Drag,
    pieces: &[(usize, PointPos, [f64; 2])],
    f: impl FnOnce(&Poles<'_, usize>) -> R,
) -> R {
    let kind = |c: usize| sys.curves.curves.get(c).map(|c| &c.kind);
    let curve_of = |r: &Ref| match r.target {
        build::Target::Curve(c) => Some(c),
        _ => None,
    };
    let aligned: Vec<(Option<usize>, Option<usize>)> = input
        .relations
        .iter()
        .filter(|r| r.kind == ConstraintKind::InternalAlignment && r.active)
        .map(|r| (curve_of(&r.first), r.second.as_ref().and_then(curve_of)))
        .collect();
    let at = handle(sys, drag.curve, drag.pos);
    let there = |at: [f64; 2], p: [f64; 2]| {
        (p[0] - at[0]).hypot(p[1] - at[1]) <= 1e-9 * (1.0 + at[0].hypot(at[1]))
    };
    f(&Poles {
        spline: &|c| matches!(kind(c), Some(Kind::BSpline(_))),
        circle: &|c| matches!(kind(c), Some(Kind::Circle)),
        aligned: &aligned,
        whole: &|c| {
            pieces
                .iter()
                .any(|&(p, pos, _)| p == c && pos == PointPos::None)
        },
        moves: &|c| pieces.iter().any(|&(p, _, _)| p == c),
        apart: &|c| {
            at.is_some_and(|at| handle(sys, c, PointPos::Mid).is_some_and(|p| !there(at, p)))
        },
    })
}

/// What [`held_poles`] asks of a sketch, on a plane or in space, its curves
/// named `C` there.
pub(crate) struct Poles<'a, C> {
    /// Whether a curve is a spline, and whether it is a circle (a control
    /// point's handle is one).
    pub spline: &'a dyn Fn(C) -> bool,
    pub circle: &'a dyn Fn(C) -> bool,
    /// Each control point's handle with the curve it is a control point of,
    /// as the sketch's internal alignments in force say them, in their order
    /// (either none where the relation names no curve).
    pub aligned: &'a [(Option<C>, Option<C>)],
    /// Whether the drag moves this curve whole.
    pub whole: &'a dyn Fn(C) -> bool,
    /// Whether the drag moves this handle.
    pub moves: &'a dyn Fn(C) -> bool,
    /// Whether this handle's point is apart from the dragged one (not
    /// where it is, both there to read).
    pub apart: &'a dyn Fn(C) -> bool,
}

/// The control points' handles a drag of `dragged` holds where they are: dragged a control point's handle, or a spline's end
/// (`end`), its curve's other handles, but none where the drag moves the
/// curve whole, those the drag moves, and any where the dragged point is.
/// One rule for a sketch on a plane ([`Solver::drag`]) and one in space
/// (`space::drag_space`).
pub(crate) fn held_poles<C: Copy + PartialEq>(dragged: C, end: bool, of: &Poles<'_, C>) -> Vec<C> {
    let curve = if (of.spline)(dragged) {
        end.then_some(dragged)
    } else if (of.circle)(dragged) {
        of.aligned
            .iter()
            .find(|(pole, _)| *pole == Some(dragged))
            .and_then(|(_, curve)| *curve)
            .filter(|c| (of.spline)(*c))
    } else {
        None
    };
    let Some(curve) = curve else {
        return vec![];
    };
    if (of.whole)(curve) {
        return vec![];
    }
    of.aligned
        .iter()
        .filter(|(_, c)| *c == Some(curve))
        .filter_map(|(pole, _)| *pole)
        .filter(|&c| c != dragged && (of.circle)(c))
        .filter(|&c| !(of.moves)(c))
        .filter(|&c| (of.apart)(c))
        .collect()
}

/// A curve's end held on another curve's edge ([`end_held_on`]).
#[derive(Clone, Copy)]
pub(crate) struct Hold<C> {
    /// The curve whose end it holds.
    pub end_of: C,
    /// Which end.
    pub pos: PointPos,
    /// The curve it holds it on.
    pub on: C,
    /// Held Tangent, Equal Curvature or Flow: the end's next control point is
    /// on the way it leaves.
    pub smooth: bool,
}

/// Relation `kind` between `first` and `second` as one holding a curve's end
/// on another curve's edge (Point on Curve, Tangent, Equal Curvature or Flow,
/// as a bridge's ends are held), in either order. `third`: it names a third
/// thing (a point it is tangent at), which no such hold does; a plane it is
/// read on in space is not one.
pub(crate) fn end_held_on<C: Copy + PartialEq>(
    kind: ConstraintKind,
    first: (C, PointPos),
    second: Option<(C, PointPos)>,
    third: bool,
) -> Option<Hold<C>> {
    use ConstraintKind as K;
    if !matches!(kind, K::PointOnCurve | K::Tangent | K::Curvature | K::Flow) || third {
        return None;
    }
    let second = second?;
    let end = |p: PointPos| matches!(p, PointPos::Start | PointPos::End);
    let ((end_of, pos), on) = match (first.1, second.1) {
        (a, PointPos::None) if end(a) => (first, second.0),
        (PointPos::None, b) if end(b) => (second, first.0),
        _ => return None,
    };
    (end_of != on).then_some(Hold {
        end_of,
        pos,
        on,
        smooth: kind != K::PointOnCurve,
    })
}

/// The curves a drag of `dragged` leaves exactly where they are (a bridge's
/// tension dragged bent the curves it joins): where it moves a spline, its
/// end or the whole of it, or the handle of one of its control points or
/// knots, the curves that spline's ends are held on (`holds`, each
/// [`end_held_on`] in force), but those the drag moves too, or a handle of. A
/// curve held so is edited alone: its end slides along what it lies on and
/// turns its way out there, and what it lies on never bends for it; dragging
/// what it lies on still brings it along. Where a control point of it is
/// dragged, its end control points stay exactly where they are too: a
/// bridge's tension arrow changes its tension along the way it leaves, its
/// end staying put, as the Bridge tool's own arrow does. One rule for a
/// sketch on a plane ([`Solver::drag`]) and one in space
/// (`space::drag_space`).
pub(crate) fn held_on<C: Copy + PartialEq>(
    dragged: C,
    holds: &[Hold<C>],
    of: &Poles<'_, C>,
) -> Vec<C> {
    let spline = if (of.spline)(dragged) {
        Some(dragged)
    } else {
        of.aligned
            .iter()
            .find(|(handle, _)| *handle == Some(dragged))
            .and_then(|(_, curve)| *curve)
            .filter(|c| (of.spline)(*c))
    };
    let Some(spline) = spline else {
        return vec![];
    };
    let moved = |c: C| {
        (of.moves)(c)
            || of
                .aligned
                .iter()
                .any(|(h, on)| *on == Some(c) && h.is_some_and(|h| (of.moves)(h)))
    };
    let mut out = vec![];
    for h in holds {
        if h.end_of == spline && h.on != spline && !moved(h.on) && !out.contains(&h.on) {
            out.push(h.on);
        }
    }
    if !out.is_empty() && dragged != spline {
        let poles = poles_of(spline, of);
        for &end in [poles.first(), poles.last()].into_iter().flatten() {
            if end != dragged && !(of.moves)(end) && !out.contains(&end) {
                out.push(end);
            }
        }
    }
    out
}

/// The control points of `spline`, in order.
fn poles_of<C: Copy + PartialEq>(spline: C, of: &Poles<'_, C>) -> Vec<C> {
    of.aligned
        .iter()
        .filter(|(_, c)| *c == Some(spline))
        .filter_map(|(pole, _)| *pole)
        .filter(|&c| (of.circle)(c))
        .collect()
}

/// Where `dragged` is the control point next to an end of its spline held
/// smooth on a curve that holds still (`still`, [`held_on`]'s), the end's own
/// control point, which holds too, and the other end's: the dragged one can
/// then go only along the line through the first two, the way the end
/// leaves, and its drag sets the end's tension, as the Bridge tool's arrow
/// does. A target off that line is one no step reaches, and
/// `solve::drag`'s step towards one came out at 1e5 and nothing moved; the
/// drag's target is put on the line ([`Leaving::along`]).
pub(crate) fn leaves_from<C: Copy + PartialEq>(
    dragged: C,
    holds: &[Hold<C>],
    still: &[C],
    of: &Poles<'_, C>,
) -> Option<Leaving<C>> {
    let spline = of
        .aligned
        .iter()
        .find(|(handle, _)| *handle == Some(dragged))
        .and_then(|(_, curve)| *curve)
        .filter(|c| (of.spline)(*c))?;
    let poles = poles_of(spline, of);
    let k = poles.iter().position(|&p| p == dragged)?;
    let n = poles.len();
    let smooth = |pos: PointPos| {
        holds
            .iter()
            .any(|h| h.end_of == spline && h.pos == pos && h.smooth && still.contains(&h.on))
    };
    [
        (1, 0, n.wrapping_sub(1), PointPos::Start),
        (n.wrapping_sub(2), n.wrapping_sub(1), 0, PointPos::End),
    ]
    .into_iter()
    .find(|&(next, _, _, pos)| k == next && n >= 3 && smooth(pos))
    .map(|(_, end, other, _)| Leaving {
        end: poles[end],
        other: poles[other],
        degree: n - 1,
    })
    .filter(|l| still.contains(&l.end))
}

/// An end whose tension is dragged ([`leaves_from`]).
pub(crate) struct Leaving<C> {
    /// The end's control point.
    pub end: C,
    /// The other end's.
    pub other: C,
    /// The spline's degree: a Bézier curve's control points less one.
    pub degree: usize,
}

impl<C> Leaving<C> {
    /// `to` put on the way the end at `end` leaves towards its next control
    /// point at `next`: the nearest point of the ray from `end` through
    /// `next`, never nearer the end than the Bridge tool's least G1 tension
    /// (0.05, `bridge::TENSION_G1`) puts it on a bridge as long as from `end`
    /// to `other`. A floor of a share of the next control point's own
    /// distance shrank with every step of a drag held behind the end, to
    /// nothing, and the solve failed there.
    pub(crate) fn along<const N: usize>(
        &self,
        end: [f64; N],
        next: [f64; N],
        other: [f64; N],
        to: [f64; N],
    ) -> [f64; N] {
        let dist =
            |a: [f64; N], b: [f64; N]| (0..N).map(|i| (b[i] - a[i]).powi(2)).sum::<f64>().sqrt();
        let len = dist(end, next);
        if len <= 1e-12 {
            return next;
        }
        let least = 0.05 * dist(end, other) / self.degree.max(1) as f64;
        let reach = (0..N)
            .map(|i| (to[i] - end[i]) * (next[i] - end[i]))
            .sum::<f64>()
            / len;
        let reach = reach.max(least.min(len));
        std::array::from_fn(|i| end[i] + reach * (next[i] - end[i]) / len)
    }
}

/// The parameters of curves a drag leaves where they are ([`held_on`]),
/// taken as constants while a component solves: fixed in the system and out
/// of its unknowns, then free again, so what the sketch reports (its
/// freedoms, its verdict) is as if they had not been.
pub(crate) struct Frozen(Vec<usize>);

impl Frozen {
    /// Those of `curves`, by each parameter's owner, but those fixed already
    /// (the model's).
    pub(crate) fn of(sys: &System, curves: &[usize]) -> Frozen {
        if curves.is_empty() {
            return Frozen(vec![]);
        }
        // an entity's curve is held by its base point and its scale
        let held: Vec<usize> = curves
            .iter()
            .filter_map(|c| sys.follows.get(c))
            .flat_map(|(base, scale)| [Some(*base), Some(*base + 1), *scale])
            .flatten()
            .collect();
        Frozen(
            (0..sys.owner.len())
                .filter(|&p| !sys.fixed[p] && (curves.contains(&sys.owner[p]) || held.contains(&p)))
                .collect(),
        )
    }

    /// `params` (in order) with these left out.
    pub(crate) fn unknowns(&self, params: &[usize]) -> Vec<usize> {
        params
            .iter()
            .copied()
            .filter(|p| self.0.binary_search(p).is_err())
            .collect()
    }

    /// `comp` with these left out of its unknowns.
    pub(crate) fn component<'a>(&self, comp: &'a Component) -> std::borrow::Cow<'a, Component> {
        if !comp.params.iter().any(|p| self.0.binary_search(p).is_ok()) {
            return std::borrow::Cow::Borrowed(comp);
        }
        std::borrow::Cow::Owned(Component {
            params: self.unknowns(&comp.params),
            rows: comp.rows.clone(),
        })
    }

    /// Fixed in `sys` (`true`), or free again.
    pub(crate) fn hold(&self, sys: &mut System, held: bool) {
        for &p in &self.0 {
            sys.fixed[p] = held;
        }
    }
}

/// Which components solve, given which did (`solved`): one that did not
/// holds every one sharing a curve or a relation with it, until none more
/// is reached, so all a relation that cannot hold touches stays as drawn
/// (a point's X and Y can be components apart, a relation's rows too).
pub(crate) fn held_with(sys: &System, comps: &[Component], solved: &[bool]) -> Vec<bool> {
    let mut ok = solved.to_vec();
    loop {
        let mut curves = std::collections::HashSet::new();
        let mut relations = std::collections::HashSet::new();
        for (c, _) in comps.iter().zip(&ok).filter(|(_, ok)| !**ok) {
            curves.extend(
                c.params
                    .iter()
                    .map(|&p| sys.owner.get(p).copied().unwrap_or(usize::MAX))
                    .filter(|&o| o != usize::MAX),
            );
            relations.extend(c.rows.iter().map(|&r| sys.rows[r].rel));
        }
        let mut more = false;
        for (i, c) in comps.iter().enumerate() {
            if !ok[i] {
                continue;
            }
            let touches = c
                .params
                .iter()
                .any(|&p| sys.owner.get(p).is_some_and(|o| curves.contains(o)))
                || c.rows.iter().any(|&r| relations.contains(&sys.rows[r].rel));
            if touches {
                ok[i] = false;
                more = true;
            }
        }
        if !more {
            return ok;
        }
    }
}

/// Whether relating takes a relation added: a geometric relation that
/// moves something (not a dimension, a weight, a Fix, the engine's own or
/// a pattern's tie, whose copy is made where it holds).
fn relating(r: &RelationIn) -> bool {
    r.active
        && r.driving
        && !r.kind.is_dimensional()
        && !matches!(
            r.kind,
            ConstraintKind::Fix
                | ConstraintKind::InternalAlignment
                | ConstraintKind::Pattern
                | ConstraintKind::Other
        )
}

/// What a drag solves together, with the rows left of its relations and the
/// targets it reaches: a component, or several that one target reads (a line
/// nothing holds is one a coordinate, its middle both ends').
fn reached(
    sys: &System,
    comps: &[Component],
    rows: &[Vec<usize>],
    solved: &[bool],
    frozen: &Frozen,
    wanted: &[Target],
) -> Vec<(Component, Vec<usize>, Vec<Target>)> {
    let mut comp_of: HashMap<usize, usize> = HashMap::new();
    for (k, comp) in comps.iter().enumerate().filter(|(k, _)| solved[*k]) {
        for p in &comp.params {
            comp_of.insert(*p, k);
        }
    }
    let mut root: Vec<usize> = (0..comps.len()).collect();
    fn find(root: &[usize], mut k: usize) -> usize {
        while root[k] != k {
            k = root[k];
        }
        k
    }
    let mut first = Vec::with_capacity(wanted.len());
    for t in wanted {
        let mut at = None;
        for k in row_params_of(sys, &t.eq)
            .iter()
            .filter_map(|p| comp_of.get(p))
        {
            let k = find(&root, *k);
            match at {
                None => at = Some(k),
                Some(a) if a != k => root[k] = a,
                Some(_) => {}
            }
        }
        first.push(at);
    }
    let mut out: std::collections::BTreeMap<usize, (Component, Vec<usize>, Vec<Target>)> =
        std::collections::BTreeMap::new();
    for (t, k) in wanted.iter().zip(first) {
        if let Some(k) = k {
            let group = out.entry(find(&root, k)).or_default();
            group.2.push(t.clone());
        }
    }
    for k in (0..comps.len()).filter(|k| solved[*k]) {
        if let Some(group) = out.get_mut(&find(&root, k)) {
            group.0.params.extend(&frozen.component(&comps[k]).params);
            group.0.rows.extend(&comps[k].rows);
            group.1.extend(&rows[k]);
        }
    }
    let mut out: Vec<_> = out.into_values().collect();
    for (comp, rows, _) in &mut out {
        comp.params.sort_unstable();
        rows.sort_unstable();
    }
    out
}

/// The handle a drag holds a curve by, and the targets that move it to
/// `to`: a point to `to`, or every point of the curve by as much as its
/// handle moves. `rest`: where what moves with it goes too, where its
/// relations let it: an ellipse's focus by as much as its centre, so an
/// ellipse (or an elliptical arc) dragged by its centre moves whole, as a
/// circle does and FreeCAD's moves one; its centre
/// alone would leave its focus where it was, turning it and changing its
/// radii.
fn targets(
    sys: &System,
    curve: usize,
    pos: PointPos,
    to: [f64; 2],
    out: &mut Vec<Target>,
    rest: &mut Rest,
) {
    let Some(c) = sys.curves.curves.get(curve) else {
        return;
    };
    let at = c.at;
    let place = |p: Point| eqs::place(&sys.curves, p);
    if matches!(c.kind, Kind::Ellipse)
        || (matches!(c.kind, Kind::EllipticalArc)
            && !matches!(pos, PointPos::Start | PointPos::End))
    {
        let from = place(Point::Params(at));
        for axis in 0..2 {
            let (centre, focus) = (at + axis, at + 2 + axis);
            rest.with(focus, to[axis] - from[axis]);
            out.push(Target {
                eq: Eq::Difference {
                    a: Scalar::Param(centre),
                    b: Scalar::Param(focus),
                    d: sys.curves.values[focus] - sys.curves.values[centre],
                },
                weight: solve::HELD,
            });
        }
    }
    let mut put = |p: Point, goal: [f64; 2], weight: f64| {
        for (axis, g) in goal.iter().enumerate() {
            out.push(Target {
                eq: Eq::Equal {
                    a: Scalar::coord(p, axis),
                    b: Scalar::Fixed(*g),
                    ratio: 1.0,
                },
                weight,
            });
        }
    };
    match (&c.kind, pos) {
        (Kind::Point, _) => put(Point::Params(at), to, 1.0),
        (Kind::Line, PointPos::Start) => put(Point::Params(at), to, 1.0),
        (Kind::Line, PointPos::End) => put(Point::Params(at + 2), to, 1.0),
        (Kind::Line, _) => {
            let (a, b) = (place(Point::Params(at)), place(Point::Params(at + 2)));
            let d = [to[0] - (a[0] + b[0]) / 2.0, to[1] - (a[1] + b[1]) / 2.0];
            // its middle where the pointer has it, as it lies if it can be
            put(Point::LineMid(curve), to, 1.0);
            for (k, by) in [d[0], d[1], d[0], d[1]].into_iter().enumerate() {
                rest.with(at + k, by);
            }
            put(Point::Params(at), [a[0] + d[0], a[1] + d[1]], solve::HELD);
            put(
                Point::Params(at + 2),
                [b[0] + d[0], b[1] + d[1]],
                solve::HELD,
            );
        }
        // its rim to the pointer, its centre where it was if it can be
        (Kind::Circle, PointPos::Start) => {
            let centre = place(Point::Params(at));
            put(Point::Params(at), centre, solve::HELD);
            out.push(Target {
                eq: Eq::P2PDistance {
                    p1: Point::Params(at),
                    p2: Point::Fixed(to),
                    d: Scalar::Param(at + 2),
                },
                weight: 1.0,
            });
        }
        (Kind::Circle | Kind::Ellipse, _) => put(Point::Params(at), to, 1.0),
        (Kind::Arc, PointPos::Start | PointPos::End) => {
            put(Point::ArcEnd(curve, pos == PointPos::End), to, 1.0);
            // the centre held, weakly (planegcs's 0.01)
            let centre = place(Point::Params(at));
            put(Point::Params(at), centre, solve::HELD);
        }
        (Kind::EllipticalArc, PointPos::Start | PointPos::End) => {
            put(Point::EllipseEnd(curve, pos == PointPos::End), to, 1.0);
            let centre = place(Point::Params(at));
            put(Point::Params(at), centre, solve::HELD);
        }
        (Kind::Arc | Kind::EllipticalArc, _) => put(Point::Params(at), to, 1.0),
        (Kind::BSpline(s), PointPos::Start | PointPos::End) => {
            let p = if pos == PointPos::Start {
                if s.clamped_start() {
                    Point::Params(at)
                } else {
                    Point::SplineEnd(curve, false)
                }
            } else if s.clamped_end() {
                Point::Params(at + 2 * (s.poles - 1))
            } else {
                Point::SplineEnd(curve, true)
            };
            put(p, to, 1.0);
        }
        (Kind::BSpline(s), _) => {
            // its poles' middle to `to`, all of them as far
            let poles: Vec<[f64; 2]> = (0..s.poles)
                .map(|i| place(Point::Params(at + 2 * i)))
                .collect();
            let n = poles.len() as f64;
            let mid = [
                poles.iter().map(|p| p[0]).sum::<f64>() / n,
                poles.iter().map(|p| p[1]).sum::<f64>() / n,
            ];
            for (i, p) in poles.iter().enumerate() {
                put(
                    Point::Params(at + 2 * i),
                    [p[0] + to[0] - mid[0], p[1] + to[1] - mid[1]],
                    1.0,
                );
            }
        }
    }
}

/// Where a drag holds a curve: the point at `pos`, or for the whole
/// curve a line's middle, a centre, a B-spline's poles' middle.
fn handle(sys: &System, curve: usize, pos: PointPos) -> Option<[f64; 2]> {
    let c = sys.curves.curves.get(curve)?;
    let at = c.at;
    let place = |p: Point| eqs::place(&sys.curves, p);
    Some(match (&c.kind, pos) {
        (Kind::Point, _) => place(Point::Params(at)),
        (Kind::Line, PointPos::Start) => place(Point::Params(at)),
        (Kind::Line, PointPos::End) => place(Point::Params(at + 2)),
        (Kind::Line, _) => place(Point::LineMid(curve)),
        (Kind::Arc, PointPos::Start | PointPos::End) => {
            place(Point::ArcEnd(curve, pos == PointPos::End))
        }
        (Kind::EllipticalArc, PointPos::Start | PointPos::End) => {
            place(Point::EllipseEnd(curve, pos == PointPos::End))
        }
        (Kind::BSpline(s), PointPos::Start) => place(if s.clamped_start() {
            Point::Params(at)
        } else {
            Point::SplineEnd(curve, false)
        }),
        (Kind::BSpline(s), PointPos::End) => place(if s.clamped_end() {
            Point::Params(at + 2 * (s.poles - 1))
        } else {
            Point::SplineEnd(curve, true)
        }),
        (Kind::BSpline(s), _) => {
            let n = s.poles as f64;
            let (mut x, mut y) = (0.0, 0.0);
            for i in 0..s.poles {
                let p = place(Point::Params(at + 2 * i));
                x += p[0];
                y += p[1];
            }
            [x / n, y / n]
        }
        _ => place(Point::Params(at)),
    })
}

/// The components that hold any of `curves`' parameters, as one (their
/// parameters, and their rows in the order of blame), and which they are.
fn touching(sys: &System, comps: &[Component], curves: &[usize]) -> (Component, Vec<usize>) {
    let mut held = vec![false; sys.curves.values.len()];
    for &c in curves {
        let curve = &sys.curves.curves[c];
        held[curve.at..curve.at + curve.len].fill(true);
        if let Some(&(base, scale)) = sys.follows.get(&c) {
            held[base..base + 2].fill(true);
            scale.inspect(|s| held[*s] = true);
        }
    }
    let mut params = vec![];
    let mut row = vec![false; sys.rows.len()];
    let mut which = vec![];
    for (i, comp) in comps.iter().enumerate() {
        if !comp.params.iter().any(|&p| held[p]) {
            continue;
        }
        which.push(i);
        params.extend(&comp.params);
        for &r in &comp.rows {
            row[r] = true;
        }
    }
    params.sort_unstable();
    let rows = diagnose::blame_order(sys)
        .into_iter()
        .filter(|&r| row[r])
        .collect();
    (Component { params, rows }, which)
}

/// Whether every one of `rows` is met (those the reduction took as merges
/// and pins too).
pub(crate) fn meets(sys: &System, rows: &[usize]) -> bool {
    rows.iter()
        .all(|&r| eqs::value_of(&sys.rows[r].eq, &sys.curves).abs() <= 10.0 * MET)
}

/// The rows a diagnosis leaves a component to solve: all but its
/// dependent and dropped ones.
pub(crate) fn accepted(sys: &System, comp: &Component, d: &Diagnosis) -> Vec<usize> {
    let _ = sys;
    let mut skip = vec![false; comp.rows.len()];
    for &(j, _) in &d.dependent {
        skip[j] = true;
    }
    for &j in &d.dropped {
        skip[j] = true;
    }
    comp.rows
        .iter()
        .enumerate()
        .filter(|(j, _)| !skip[*j])
        .map(|(_, &r)| r)
        .collect()
}

/// From the diagnoses: the verdict (dependent rows settled redundant or
/// conflicting by solving the rest, the freedom, what can move), and the
/// rows each component solves.
pub(crate) fn verdict(
    sys: &System,
    comps: &[Component],
    diagnoses: &[(impl Borrow<Diagnosis>, bool)],
    asked: &[Vec<(usize, PointPos)>],
    constant: &[usize],
    collapses: &[Vec<usize>],
) -> (Solution, Vec<Vec<usize>>) {
    let mut out = Solution {
        malformed: sys.malformed.clone(),
        ..Default::default()
    };
    let mut redundant_rows: Vec<usize> = vec![];
    let mut conflicting_rels: Vec<usize> = vec![];
    let mut conflicting_groups = 0usize;
    // the relations that collapse a curve the sketch drew: a conflict of
    // their own
    for group in collapses.iter().filter(|g| !g.is_empty()) {
        conflicting_groups += 1;
        conflicting_rels.extend(group);
    }
    // a row of fixed geometry alone depends on nothing and spans nothing:
    // redundant where it holds, a conflict of its own where not (planegcs
    // finds it a zero column of its Jacobian)
    for &r in constant {
        let row = &sys.rows[r];
        if row.role != Role::User {
            continue;
        }
        if eqs::value_of(&row.eq, &sys.curves).abs() < REDUNDANT {
            redundant_rows.push(r);
        } else {
            conflicting_groups += 1;
            conflicting_rels.push(row.rel);
        }
    }
    let mut unknowns = 0usize;
    let mut rank = 0usize;
    let mut solve_rows: Vec<Vec<usize>> = Vec::with_capacity(comps.len());
    for (comp, (d, at_solution)) in comps.iter().zip(diagnoses) {
        let d: &Diagnosis = d.borrow();
        // what a Fix holds is no freedom, as planegcs fixes those
        // parameters rather than adding rows
        let holds = comp
            .rows
            .iter()
            .filter(|&&r| sys.rows[r].role == Role::Hold)
            .count();
        let dropped_holds = d
            .dropped
            .iter()
            .filter(|&&j| sys.rows[comp.rows[j]].role == Role::Hold)
            .count();
        let held = holds - dropped_holds;
        unknowns += d.unknowns - held;
        rank += d.rank - held;
        let rows = accepted(sys, comp, d);
        if !d.dependent.is_empty() {
            // the rest solved (at its solution: as it is), the dependent
            // rows it meets are redundant, the others conflict with what
            // they depend on
            let mut trial;
            let (solved, curves) = if *at_solution {
                (true, &sys.curves)
            } else {
                trial = sys.clone();
                let pb = Problem::new(&mut trial, &comp.params, &rows);
                let solved = solve::solve(&mut trial, &pb) == Outcome::Solved;
                (solved, &trial.curves)
            };
            for (j, group) in &d.dependent {
                let row = comp.rows[*j];
                let r = eqs::value_of(&sys.rows[row].eq, curves);
                if solved && r.abs() < REDUNDANT {
                    redundant_rows.push(row);
                } else {
                    conflicting_groups += 1;
                    for &g in group {
                        let gr = &sys.rows[comp.rows[g]];
                        if gr.role == Role::User {
                            conflicting_rels.push(gr.rel);
                        }
                    }
                }
            }
        }
        solve_rows.push(rows);
    }
    // relations by their rows: redundant when all are, partly when some
    let mut rows_of: HashMap<usize, usize> = HashMap::new();
    for r in sys.rows.iter().filter(|r| r.role == Role::User) {
        *rows_of.entry(r.rel).or_default() += 1;
    }
    let mut red_of: HashMap<usize, usize> = HashMap::new();
    for &r in &redundant_rows {
        *red_of.entry(sys.rows[r].rel).or_default() += 1;
    }
    for (&rel, &k) in &red_of {
        if k == rows_of[&rel] {
            out.redundant.push(rel);
        } else {
            out.partially_redundant.push(rel);
        }
    }
    out.redundant.sort_unstable();
    out.partially_redundant.sort_unstable();
    conflicting_rels.sort_unstable();
    conflicting_rels.dedup();
    out.conflicting = conflicting_rels;
    // freedom: unknowns less the rank; over-constrained, the conflicting
    // rows past the rank (planegcs's `dofs = paramsNum - nonredundant`)
    out.dof = if unknowns == rank && conflicting_groups > 0 {
        -(conflicting_groups as i32)
    } else {
        (unknowns - rank) as i32
    };
    let mut free: Vec<(usize, PointPos)> = vec![];
    for ((d, _), what) in diagnoses.iter().zip(asked) {
        for (m, w) in d.borrow().moves.iter().zip(what) {
            if *m {
                free.push(*w);
            }
        }
    }
    free.sort_by_key(|&(c, pos)| {
        (
            c,
            match pos {
                PointPos::None => 0,
                PointPos::Start => 1,
                PointPos::End => 2,
                PointPos::Mid => 3,
            },
        )
    });
    free.dedup();
    out.free = free;
    (out, solve_rows)
}

/// The verdict's status, in FreeCAD's order: over-constrained or
/// conflicting, malformed, failed, redundant, partly redundant.
pub(crate) fn status(out: &Solution, failed: bool) -> SolveStatus {
    if out.dof < 0 || !out.conflicting.is_empty() {
        SolveStatus::Conflicting
    } else if !out.malformed.is_empty() {
        SolveStatus::Malformed
    } else if failed {
        SolveStatus::Failed
    } else if !out.redundant.is_empty() {
        SolveStatus::Redundant
    } else if !out.partially_redundant.is_empty() {
        SolveStatus::PartiallyRedundant
    } else {
        SolveStatus::Ok
    }
}

/// The geometry and the reference dimensions, into `out`.
fn report(input: &Input, sys: &System, moved: bool, out: &mut Solution) {
    out.geometry = input
        .curves
        .iter()
        .enumerate()
        .map(|(c, ci)| geometry_of(sys, c, &ci.geometry, moved))
        .collect();
    out.scales = sys.scales.iter().map(|&p| sys.curves.values[p]).collect();
    out.measured.clear();
    for (ri, rel) in input.relations.iter().enumerate() {
        if rel.active
            && !rel.driving
            && rel.kind.is_dimensional()
            && let Some(v) =
                crate::measure::measure(&sys.curves, &build::normal_form(&sys.curves, rel))
        {
            out.measured.push((ri, v));
        }
    }
}

/// The parameters an equation reads (a target's).
fn row_params_of(sys: &System, eq: &Eq) -> Vec<usize> {
    struct Probe<'a> {
        values: &'a [f64],
        read: Vec<usize>,
    }
    impl crate::geom::Read<f64> for Probe<'_> {
        fn get(&mut self, p: usize) -> f64 {
            self.read.push(p);
            self.values[p]
        }
    }
    let mut probe = Probe {
        values: &sys.curves.values,
        read: vec![],
    };
    let _ = eq.residual(&sys.curves, &mut probe);
    sys.curves.followed(&mut probe.read);
    probe.read
}

/// A curve's geometry from its parameters; the input's own where nothing
/// of it moved (so a solve that moves nothing changes nothing, to the bit).
fn geometry_of(sys: &System, c: usize, input: &Geometry, moved: bool) -> Geometry {
    let curve = &sys.curves.curves[c];
    let v = &sys.curves.values[curve.at..curve.at + curve.len];
    let Some((_, before)) = build::params_of(input) else {
        return input.clone();
    };
    if !moved
        || before.len() != v.len()
        || before
            .iter()
            .zip(v)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    {
        return input.clone();
    }
    let tau = std::f64::consts::TAU;
    match input {
        Geometry::Point { .. } => Geometry::Point { at: [v[0], v[1]] },
        Geometry::Line { .. } => Geometry::Line {
            start: [v[0], v[1]],
            end: [v[2], v[3]],
        },
        Geometry::Circle { .. } => Geometry::Circle {
            center: [v[0], v[1]],
            radius: v[2],
        },
        Geometry::Arc { .. } => {
            // as the kernel reads FreeCAD's: the start in (-π, π], the end
            // after it by the arc's span
            let a0 = v[3].sin().atan2(v[3].cos());
            let mut span = (v[4] - v[3]).rem_euclid(tau);
            if span < 1e-12 && (v[4] - v[3]).abs() > 1.0 {
                span = tau;
            }
            Geometry::Arc {
                center: [v[0], v[1]],
                radius: v[2],
                start_angle: a0,
                end_angle: a0 + span,
            }
        }
        Geometry::Ellipse { angle, .. } | Geometry::EllipticalArc { angle, .. } => {
            let (dx, dy) = (v[2] - v[0], v[3] - v[1]);
            let cf = dx.hypot(dy);
            let major = (v[4] * v[4] + cf * cf).sqrt();
            let turn = if cf > 0.0 { dy.atan2(dx) } else { *angle };
            if let Geometry::EllipticalArc { .. } = input {
                let t0 = v[5].rem_euclid(tau);
                let mut span = (v[6] - v[5]).rem_euclid(tau);
                if span < 1e-12 && (v[6] - v[5]).abs() > 1.0 {
                    span = tau;
                }
                Geometry::EllipticalArc {
                    center: [v[0], v[1]],
                    major_radius: major,
                    minor_radius: v[4],
                    angle: turn,
                    start_angle: t0,
                    end_angle: t0 + span,
                }
            } else {
                Geometry::Ellipse {
                    center: [v[0], v[1]],
                    major_radius: major,
                    minor_radius: v[4],
                    angle: turn,
                }
            }
        }
        Geometry::BSpline {
            weights,
            knots,
            multiplicities,
            degree,
            periodic,
            poles,
        } => {
            let n = poles.len();
            let new_poles = (0..n).map(|i| [v[2 * i], v[2 * i + 1]]).collect();
            let new_weights = if weights.is_empty()
                && (0..n).all(|i| v[2 * n + i].to_bits() == before[2 * n + i].to_bits())
            {
                vec![]
            } else {
                (0..n)
                    .map(|i| {
                        if v[2 * n + i].to_bits() == before[2 * n + i].to_bits() {
                            weights.get(i).copied().unwrap_or(1.0)
                        } else {
                            v[2 * n + i].exp()
                        }
                    })
                    .collect()
            };
            Geometry::BSpline {
                poles: new_poles,
                weights: new_weights,
                knots: knots.clone(),
                multiplicities: multiplicities.clone(),
                degree: *degree,
                periodic: *periodic,
            }
        }
    }
}
