//! The protocol's sketch ops ([`SketchOp`]) applied to a sketch's state, as
//! both of the app's own engines take them (the mock kernel's and the engine in
//! Rust), so the two cannot drift apart: ids are
//! list positions renumbered on delete, as FreeCAD's; deleting a curve
//! takes the relations on it and what the engine holds to it; Trim,
//! Split, Extend and Fillet leave the relations FreeCAD 26.3's leave
//! (kernel tests and `tests/sketch_tools.rs`): a trimmed end held on the
//! curve that cut it (coincident with its end when that is where it was
//! cut), relations on what went gone, a line's length going with the
//! length; a fillet's arc tangent end to end with both lines; a chamfer the
//! chord of that arc, which stays as construction, its ends coincident with
//! the lines'. A corner something holds is kept as a virtual sharp,
//! so a dimensioned shape keeps its size (`keep_sharp`), and
//! a fillet's radius is dimensioned. Moved here from the mock (`mock_edit.rs`, `mock.rs`).
//!
//! What changes the geometry list is told to a [`Journal`] (a curve
//! removed at a place, one added at the end, the list replaced), so an
//! engine keeping a lasting tag per curve keeps each where it belongs.
//! Ops that link the model and binding a dimension to the part's
//! variables are the engine's; [`Ctx`] says how each is taken.

use crate::SketchModel;
use crate::edit::{self, Corner, SplitPlan, TrimPlan};
use crate::geometry as g;
use cad_protocol::sketch::{
    BoxPlace, Constraint, ConstraintId, ConstraintKind, EntityPoint, EntitySource, GeoId, GeoRef,
    Geometry, GeometryItem, Point2, Point3, PointPos, RefSlot, SketchEntity, SketchOp, SketchState,
    Space, SpaceShape,
};
use cad_words::sketch::ops as words;
use std::collections::HashMap;

/// Why an op was not applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It cannot be applied to this sketch (no such curve, the wrong kind).
    Invalid(cad_words::Text),
    /// The engine does not do it.
    NotBuilt(cad_words::Text),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Invalid(s) | Refusal::NotBuilt(s) => write!(f, "{s}"),
        }
    }
}

fn invalid(s: impl Into<cad_words::Text>) -> Refusal {
    Refusal::Invalid(s.into())
}

/// A change to the geometry list, in the order it happens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The curve at this place went; those after it moved down one.
    Removed(usize),
    /// A curve was added at the end.
    Added,
    /// The list was replaced (a restore): each new curve's old place, if
    /// it is the curve that was there.
    Replaced(Vec<Option<usize>>),
}

/// Told of every change to the geometry list.
pub trait Journal {
    fn change(&mut self, c: Change);
}

/// A journal that keeps nothing.
pub struct NoJournal;

impl Journal for NoJournal {
    fn change(&mut self, _: Change) {}
}

/// Binds a dimension to an expression (`set_expression`), or unbinds it.
pub type Bind<'a> =
    &'a mut dyn FnMut(&mut SketchState, ConstraintId, Option<String>) -> Result<(), Refusal>;

/// How an engine takes what is its own.
pub struct Ctx<'a> {
    pub journal: &'a mut dyn Journal,
    /// `set_expression`: the engine binds the dimension (its variables).
    pub expression: Bind<'a>,

    /// Ops that link the model (`add_external`, `project`, `intersect`,
    /// `pierce`, `delete_external`, a restore with links): refused with
    /// this, the caller's to do where it can.
    pub links: Refusal,
    /// What the ops told: each relation the user added between what they
    /// picked (`add_constraint`'s `picked_first`), with the reference
    /// they picked first, by its id after the ops (the engines solve
    /// these as relating). A delete after the add keeps the
    /// ids in step; one of geometry, or a restore, forgets them.
    pub picked: Vec<(ConstraintId, RefSlot)>,
    /// A 3D sketch's: the plane the relations added next are read on
    /// (`SketchOp::OnPlane`), by its place in [`Space::planes`].
    pub plane: Option<usize>,
}

/// Whether an op links the model.
pub fn links_model(op: &SketchOp) -> bool {
    match op {
        SketchOp::AddExternal { .. }
        | SketchOp::Project { .. }
        | SketchOp::Intersect { .. }
        | SketchOp::Pierce { .. }
        | SketchOp::DeleteExternal { .. } => true,
        SketchOp::Restore { external, .. } => external.as_ref().is_some_and(|e| !e.is_empty()),
        _ => false,
    }
}

/// Whether a relation of this kind is read on a plane in a 3D sketch, where
/// there is one to read it on.
fn reads_a_plane(kind: ConstraintKind) -> bool {
    matches!(
        kind,
        ConstraintKind::Horizontal
            | ConstraintKind::Vertical
            | ConstraintKind::OnPlane
            | ConstraintKind::DistanceX
            | ConstraintKind::DistanceY
            | ConstraintKind::Distance
            | ConstraintKind::Angle
    )
}

/// Tells `journal` of a change to the geometry list, a 3D sketch's curves
/// ([`Space::geometry`]) kept in step with it. A curve an op made on its own
/// (a control point's handle, a leg of its polygon) goes where the points it
/// was made on are: at the height of whatever of the sketch is seen there.
fn note(state: &mut SketchState, journal: &mut dyn Journal, c: Change) {
    // each entity's geometry keeps its place as curves go and come, ids being places
    match &c {
        Change::Added => {}
        Change::Removed(i) => {
            let i = *i as i32;
            renumber_entities(state, |g| match g.0 {
                g if g == i => None,
                g if g > i => Some(GeoId(g - 1)),
                g => Some(GeoId(g)),
            });
        }
        Change::Replaced(kept) => {
            let mut now: HashMap<i32, i32> = HashMap::new();
            for (new, old) in kept.iter().enumerate() {
                if let Some(old) = old {
                    now.insert(*old as i32, new as i32);
                }
            }
            renumber_entities(state, |g| now.get(&g.0).map(|n| GeoId(*n)));
        }
    }
    if let Some(space) = state.space.as_deref_mut() {
        match &c {
            Change::Added => {
                if let Some(item) = state.geometry.last() {
                    let shape = shape_among(&item.geometry, space);
                    space.geometry.push(shape);
                }
            }
            Change::Removed(i) => {
                if *i < space.geometry.len() {
                    space.geometry.remove(*i);
                }
                // its join goes with it
                if *i < space.joined.len() {
                    space.joined.remove(*i);
                    tidy_joins(space);
                }
                // and the plane it was drawn on
                if *i < space.drawn.len() {
                    space.drawn.remove(*i);
                    tidy_drawn(space);
                }
            }
            Change::Replaced(kept) => {
                let old = std::mem::take(&mut space.geometry);
                space.geometry = kept
                    .iter()
                    .zip(&state.geometry)
                    .map(|(k, item)| match k.and_then(|k| old.get(k)) {
                        Some(shape) => shape.clone(),
                        None => shape_among(&item.geometry, &*space),
                    })
                    .collect();
                // each curve kept keeps its join, a new one none
                if !space.joined.is_empty() {
                    let old = std::mem::take(&mut space.joined);
                    space.joined = kept
                        .iter()
                        .map(|k| k.and_then(|k| old.get(k).copied()).unwrap_or(0))
                        .collect();
                    tidy_joins(space);
                }
                // each curve kept keeps the plane it was drawn on
                if !space.drawn.is_empty() {
                    let old = std::mem::take(&mut space.drawn);
                    space.drawn = kept
                        .iter()
                        .map(|k| k.and_then(|k| old.get(k).copied().flatten()))
                        .collect();
                    tidy_drawn(space);
                }
            }
        }
    }
    journal.change(c);
}

/// Each entity's geometry by `now`: a curve gone takes its
/// local curve with it, a box point gone is gone, and an entity whose base
/// point is gone is gone.
pub(crate) fn renumber_entities(state: &mut SketchState, now: impl Fn(GeoId) -> Option<GeoId>) {
    state.entities.retain_mut(|e| {
        let Some(base) = now(e.base) else {
            return false;
        };
        e.base = base;
        e.points = e
            .points
            .iter()
            .filter_map(|p| {
                now(p.geo).map(|geo| EntityPoint {
                    place: p.place,
                    geo,
                })
            })
            .collect();
        let (mut curves, mut local) = (vec![], vec![]);
        for (g, l) in e.curves.iter().zip(&e.local) {
            if let Some(g) = now(*g) {
                curves.push(g);
                local.push(l.clone());
            }
        }
        e.curves = curves;
        e.local = local;
        true
    });
    prune_templates(state);
}

/// The templates' copies no entity uses go.
pub(crate) fn prune_templates(state: &mut SketchState) {
    let used: std::collections::BTreeSet<String> = state
        .entities
        .iter()
        .filter_map(|e| match &e.source {
            EntitySource::Template { key, .. } => Some(key.clone()),
            EntitySource::Text { .. } => None,
        })
        .collect();
    state.templates.retain(|k, _| used.contains(k));
}

/// The entity `geo` is one of the curves or points of, by
/// its place in the list.
pub fn entity_of(state: &SketchState, geo: GeoId) -> Option<usize> {
    state.entities.iter().position(|e| e.owns(geo))
}

/// Why `geo` cannot be changed on its own: it is an entity's curve or box
/// point, which change only as a whole.
fn whole_only(state: &SketchState, geo: GeoId) -> Result<(), Refusal> {
    match entity_of(state, geo) {
        Some(i) => Err(invalid(words::name_changes_only_as_a_whole(
            state.entities[i].name(),
        ))),
        None => Ok(()),
    }
}

/// A curve or point added to the sketch, as `AddGeometry` adds one.
fn add_item(
    state: &mut SketchState,
    journal: &mut dyn Journal,
    new_geometry: &mut Vec<GeoId>,
    geometry: Geometry,
    construction: bool,
) -> GeoId {
    let id = GeoId(state.geometry.len() as i32);
    state.geometry.push(GeometryItem {
        id,
        geometry,
        construction,
    });
    note(state, journal, Change::Added);
    new_geometry.push(id);
    id
}

/// Curves and points deleted, the relations on them with them, as
/// `DeleteGeometry` deletes them (FreeCAD's delGeometry).
fn remove_items(state: &mut SketchState, journal: &mut dyn Journal, mut gone: Vec<GeoId>) {
    gone.sort_by(|a, b| b.cmp(a));
    gone.dedup();
    for geo in gone {
        if geo.0 < 0 || geo.0 as usize >= state.geometry.len() {
            continue;
        }
        state.geometry.remove(geo.0 as usize);
        note(state, journal, Change::Removed(geo.0 as usize));
        let refs = |c: &Constraint| [Some(c.first), c.second, c.third];
        state
            .constraints
            .retain(|c| !refs(c).iter().flatten().any(|r| r.geo == geo));
        let shift = |r: &mut GeoRef| {
            if r.geo.0 > geo.0 {
                r.geo.0 -= 1;
            }
        };
        for c in &mut state.constraints {
            shift(&mut c.first);
            c.second.as_mut().map(shift);
            c.third.as_mut().map(shift);
        }
    }
    renumber(state);
}

/// A curve's two ends, where it has them ([`Geometry::ends`]).
fn ends_of(g: &Geometry) -> Option<(Point2, Point2)> {
    g.ends()
}

/// Every curve and point a relation or dimension of the sketch names.
fn named(state: &SketchState) -> std::collections::HashSet<GeoId> {
    state
        .constraints
        .iter()
        .flat_map(|c| [Some(c.first), c.second, c.third])
        .flatten()
        .map(|r| r.geo)
        .collect()
}

/// The lost curves nothing names any more, taken out of
/// their entities, for the end of a batch to remove.
fn unnamed_lost(state: &mut SketchState) -> Vec<GeoId> {
    if state.entities.iter().all(|e| e.lost.is_empty()) {
        return vec![];
    }
    let named = named(state);
    let mut gone = vec![];
    for e in &mut state.entities {
        let first = e.curves.len().saturating_sub(e.lost.len());
        let before = gone.len();
        // they are the last of its curves, so the rest keep their places
        for k in (first..e.curves.len()).rev() {
            if !named.contains(&e.curves[k]) {
                gone.push(e.curves.remove(k));
                e.local.remove(k);
            }
        }
        if gone.len() > before {
            e.lost = (first as u32..e.curves.len() as u32).collect();
        }
    }
    gone
}

/// A template's points tidied: it has none of its own since its curves take
/// relations themselves, so those of a copy placed before
/// go, but one a relation of the sketch names while its curve is there.
fn tidy_points(state: &mut SketchState, journal: &mut dyn Journal, id: u32) {
    let Some(e) = state.entities.iter().find(|e| e.id == id) else {
        return;
    };
    if !matches!(e.source, EntitySource::Template { .. }) {
        return;
    }
    let named = named(state);
    let gone: Vec<GeoId> = e
        .points
        .iter()
        .filter(|p| {
            !named.contains(&p.geo)
                || matches!(p.place, BoxPlace::CurveEnd { curve, .. } if curve as usize >= e.local.len())
        })
        .map(|p| p.geo)
        .collect();
    if !gone.is_empty() {
        remove_items(state, journal, gone);
    }
}

/// Entity `id`'s curves made `local`, each in the place of the one `was`
/// names, without it of the one at its own place where that is its kind: that
/// one's geometry changes and its relations stay. The rest are new, and those
/// whose place nothing takes go, but one a relation names: that one stays as it
/// was, lost ([`SketchEntity::lost`]).
fn set_local(
    state: &mut SketchState,
    journal: &mut dyn Journal,
    new_geometry: &mut Vec<GeoId>,
    id: u32,
    local: Vec<Geometry>,
    construction: &[u32],
    was: Option<Vec<Option<u32>>>,
) {
    let find = |state: &SketchState| state.entities.iter().position(|e| e.id == id);
    let Some(i) = find(state) else { return };
    let e = &state.entities[i];
    // an older copy has none of its template's construction: its
    // curves are the rest, in their order
    let drawn: Vec<usize> = (0..local.len())
        .filter(|k| !construction.contains(&(*k as u32)))
        .collect();
    let old_copy = was.is_none()
        && !construction.is_empty()
        && drawn.len() == e.curves.len()
        && e.curves.iter().all(|g| {
            state
                .geometry
                .get(g.0 as usize)
                .is_some_and(|g| !g.construction)
        });
    let was = if old_copy {
        let mut to = vec![None; local.len()];
        for (old, k) in drawn.into_iter().enumerate() {
            to[k] = Some(old as u32);
        }
        Some(to)
    } else {
        was
    };
    // one lost already takes no new curve's place
    let mut free: Vec<bool> = (0..e.curves.len() as u32)
        .map(|k| !e.lost.contains(&k))
        .collect();
    let took: Vec<Option<usize>> = local
        .iter()
        .enumerate()
        .map(|(k, l)| {
            let old = match &was {
                Some(was) => was.get(k).copied().flatten().map(|o| o as usize),
                None => Some(k).filter(|k| {
                    e.local
                        .get(*k)
                        .is_some_and(|o| std::mem::discriminant(o) == std::mem::discriminant(l))
                }),
            }?;
            let is_free = free.get_mut(old)?;
            std::mem::take(is_free).then_some(old)
        })
        .collect();
    let named = named(state);
    let mut gone = vec![];
    let mut lost = vec![];
    let takes: Vec<usize> = took.iter().copied().flatten().collect();
    for (k, g) in e.curves.iter().enumerate() {
        free[k] = !takes.contains(&k);
        if free[k] {
            match (named.contains(g), e.local.get(k)) {
                (true, Some(l)) => {
                    free[k] = false;
                    lost.push((k, l.clone()));
                }
                _ => gone.push(*g),
            }
        }
    }
    // where each kept is among those kept: `renumber` leaves them in order
    let mut place = vec![0; free.len()];
    let mut n = 0;
    for (p, free) in place.iter_mut().zip(&free) {
        *p = n;
        n += usize::from(!free);
    }
    if !gone.is_empty() {
        remove_items(state, journal, gone);
    }
    let Some(i) = find(state) else { return };
    let kept = std::mem::take(&mut state.entities[i].curves);
    let mut curves = Vec::with_capacity(local.len());
    for (k, (l, took)) in local.iter().zip(took).enumerate() {
        let construction = construction.contains(&(k as u32));
        let own = took.and_then(|o| kept.get(place[o])).copied();
        match own.and_then(|g| Some((g, state.geometry.get_mut(g.0 as usize)?))) {
            Some((g, item)) => {
                item.geometry = l.clone();
                item.construction = construction;
                curves.push(g);
            }
            None => curves.push(add_item(
                state,
                journal,
                new_geometry,
                l.clone(),
                construction,
            )),
        }
    }
    let mut local = local;
    let mut marks = vec![];
    for (old, l) in lost {
        let Some(g) = kept.get(place[old]).copied() else {
            continue;
        };
        if let Some(item) = state.geometry.get_mut(g.0 as usize) {
            item.construction = true;
        }
        marks.push(local.len() as u32);
        curves.push(g);
        local.push(l);
    }
    let e = &mut state.entities[i];
    e.curves = curves;
    e.local = local;
    e.lost = marks;
}

/// A 3D sketch's drawn planes tidied: none past the last curve known, the
/// list empty where none is.
fn tidy_drawn(space: &mut Space) {
    while space.drawn.last().is_some_and(Option::is_none) {
        space.drawn.pop();
    }
}

/// A 3D sketch's joins tidied: each a run end to end, one curve, so curves of
/// a join that no longer meet (a trim through it, a curve between them
/// deleted) part into the runs they make; a join left with one curve is
/// none, and the list empty where no curve is joined.
/// Run where the curves are deleted, replaced or joined, never as one is
/// dragged.
fn tidy_joins(space: &mut Space) {
    part_runs(space);
    let joined = space.joined.clone();
    for n in space.joined.iter_mut() {
        if *n != 0 && joined.iter().filter(|m| **m == *n).count() < 2 {
            *n = 0;
        }
    }
    if space.joined.iter().all(|n| *n == 0) {
        space.joined.clear();
    }
}

/// Each join's curves parted into the runs their ends make, each run a join
/// of its own, the first keeping its number.
fn part_runs(space: &mut Space) {
    let ends = |i: usize| space.geometry.get(i).and_then(crate::fit::ends);
    let near = |a: Point3, b: Point3| {
        let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= crate::fit::JOINED
    };
    let touch = |a: usize, b: usize| match (ends(a), ends(b)) {
        (Some((s, e)), Some((t, f))) => near(s, t) || near(s, f) || near(e, t) || near(e, f),
        _ => false,
    };
    let mut numbers: Vec<u32> = space.joined.iter().copied().filter(|n| *n != 0).collect();
    numbers.sort_unstable();
    numbers.dedup();
    let mut next = numbers.last().copied().unwrap_or(0) + 1;
    let mut joined = space.joined.clone();
    for n in numbers {
        let members: Vec<usize> = (0..joined.len()).filter(|i| joined[*i] == n).collect();
        // the run of each, grown from the first not yet in one
        let mut run: Vec<Option<usize>> = vec![None; members.len()];
        let mut runs = 0;
        for start in 0..members.len() {
            if run[start].is_some() {
                continue;
            }
            run[start] = Some(runs);
            let mut grow = vec![start];
            while let Some(a) = grow.pop() {
                for b in 0..members.len() {
                    if run[b].is_none() && touch(members[a], members[b]) {
                        run[b] = Some(runs);
                        grow.push(b);
                    }
                }
            }
            runs += 1;
        }
        let mut renumbered: Vec<u32> = vec![n];
        for _ in 1..runs {
            renumbered.push(next);
            next += 1;
        }
        for (k, i) in members.iter().enumerate() {
            joined[*i] = renumbered[run[k].unwrap_or(0)];
        }
    }
    space.joined = joined;
}

/// A curve seen straight down, put in space: each of its points at the height
/// of the sketch's point seen at the same place, else at 0.
fn shape_among(g: &Geometry, space: &Space) -> SpaceShape {
    const SAME: f64 = 1e-7;
    let known: Vec<Point3> = space
        .geometry
        .iter()
        .chain(&space.external)
        .flat_map(SpaceShape::points)
        .collect();
    let Some(flat) = SpaceShape::of_top(g, 0.0) else {
        return SpaceShape::Point { at: [0.0; 3] };
    };
    let points: Vec<Point3> = flat
        .points()
        .iter()
        .map(|p| {
            let z = known
                .iter()
                .find(|q| (q[0] - p[0]).abs() < SAME && (q[1] - p[1]).abs() < SAME)
                .map_or(0.0, |q| q[2]);
            [p[0], p[1], z]
        })
        .collect();
    flat.with_points(&points)
}

/// An arc or a circle, of the sketch or external.
fn is_round(state: &SketchState, geo: GeoId) -> bool {
    let item = if geo.0 >= 0 {
        state.geometry.get(geo.0 as usize)
    } else if geo.is_external() {
        state.external.get((-3 - geo.0) as usize)
    } else {
        None
    };
    matches!(
        item.map(|g| &g.geometry),
        Some(Geometry::Circle { .. } | Geometry::Arc { .. })
    )
}

/// Ids are list positions, as in FreeCAD.
pub fn renumber(state: &mut SketchState) {
    for (i, g) in state.geometry.iter_mut().enumerate() {
        g.id = GeoId(i as i32);
    }
    for (i, c) in state.constraints.iter_mut().enumerate() {
        c.id = ConstraintId(i as u32);
    }
}

fn geo_ref(geo: GeoId) -> GeoRef {
    GeoRef {
        geo,
        pos: Default::default(),
    }
}

/// Applies `ops` in order to `state`, all or nothing: the ids of the
/// geometry and the relations they added.
pub fn apply(
    state: &mut SketchState,
    ops: Vec<SketchOp>,
    ctx: &mut Ctx<'_>,
) -> Result<(Vec<GeoId>, Vec<ConstraintId>), Refusal> {
    let mut work = state.clone();
    let mut new_geometry = vec![];
    let mut new_constraints = vec![];
    for op in ops {
        apply_one(&mut work, op, &mut new_geometry, &mut new_constraints, ctx)?;
    }
    if drop_unheld(
        &mut work,
        ctx.journal,
        &mut new_geometry,
        &mut new_constraints,
    ) {
        ctx.picked.clear();
    }
    *state = work;
    Ok((new_geometry, new_constraints))
}

/// The end of a batch: a round absorbed into a corner (`Geometry::is_dot`) whose offset the batch deleted goes with it, having no
/// distance left to come back by. What was attached to its ends or its centre
/// goes on to the end of a curve that meets there; what held its edge goes.
/// `new_geometry` and `new_constraints`, what the batch added, keep naming it.
/// So does a curve its template no longer has once nothing names it
/// ([`SketchEntity::lost`]). Whether any went.
pub fn drop_unheld(
    state: &mut SketchState,
    journal: &mut dyn Journal,
    new_geometry: &mut [GeoId],
    new_constraints: &mut Vec<ConstraintId>,
) -> bool {
    let mut gone = unnamed_lost(state);
    gone.extend(
        state
            .geometry
            .iter()
            .filter(|g| g.geometry.is_dot() && !crate::model::absorbed(state, g))
            .map(|g| g.id),
    );
    if gone.is_empty() {
        return false;
    }
    let end_at = |p: Point2| {
        state
            .geometry
            .iter()
            .filter(|g| !g.geometry.is_dot())
            .find_map(|g| {
                [PointPos::Start, PointPos::End]
                    .into_iter()
                    .find(|&pos| {
                        crate::edit::has_ends(&g.geometry)
                            && g::point_of(&g.geometry, pos)
                                .is_some_and(|q| g::distance(p, q) < 1e-6)
                    })
                    .map(|pos| GeoRef { geo: g.id, pos })
            })
    };
    let to: Vec<Option<GeoRef>> = gone
        .iter()
        .map(|g| {
            let dot = &state.geometry[g.0 as usize].geometry;
            g::point_of(dot, PointPos::Mid).and_then(end_at)
        })
        .collect();
    for c in &mut state.constraints {
        for r in [Some(&mut c.first), c.second.as_mut(), c.third.as_mut()]
            .into_iter()
            .flatten()
        {
            if r.pos != PointPos::None
                && let Some(to) = gone.iter().position(|g| *g == r.geo).and_then(|k| to[k])
            {
                *r = to;
            }
        }
    }
    let keeps = |c: &Constraint| {
        Some(c.first) != c.second && !refs(c).iter().flatten().any(|r| gone.contains(&r.geo))
    };
    let mut kept = 0;
    let now: Vec<Option<u32>> = state
        .constraints
        .iter()
        .map(|c| {
            keeps(c).then(|| {
                kept += 1;
                kept - 1
            })
        })
        .collect();
    new_constraints.retain_mut(|c| match now.get(c.0 as usize).copied().flatten() {
        Some(k) => {
            c.0 = k;
            true
        }
        None => false,
    });
    state.constraints.retain(keeps);
    for g in new_geometry {
        g.0 -= gone.iter().filter(|x| **x < *g).count() as i32;
    }
    remove_items(state, journal, gone);
    true
}

/// One op. Ids follow FreeCAD: list order, renumbered on delete; deleting
/// geometry deletes the constraints on it.
pub fn apply_one(
    state: &mut SketchState,
    op: SketchOp,
    new_geometry: &mut Vec<GeoId>,
    new_constraints: &mut Vec<ConstraintId>,
    ctx: &mut Ctx<'_>,
) -> Result<(), Refusal> {
    let geo_count = state.geometry.len() as i32;
    let external_count = state.external.len() as i32;
    let check = |r: GeoRef| -> Result<GeoRef, Refusal> {
        let ok = r.geo.as_plane().is_some()
            || r.geo.is_axis()
            || (r.geo.0 >= 0 && r.geo.0 < geo_count)
            || (r.geo.0 <= -3 && -3 - r.geo.0 < external_count);
        ok.then_some(r)
            .ok_or_else(|| invalid(words::geometry_geo_does_not_exist(r.geo.0)))
    };
    let resolve = |r: GeoRef| -> Result<GeoRef, Refusal> {
        if r.geo.as_plane().is_some() {
            return Ok(r);
        }
        if r.geo.as_pending_external().is_some() {
            return Err(ctx_links());
        }
        if let Some(index) = r.geo.as_pending_geo() {
            let geo = *new_geometry
                .get(index)
                .ok_or_else(|| invalid(words::pending_geometry_index_does_not_exist(index)))?;
            Ok(GeoRef { geo, pos: r.pos })
        } else {
            check(r)
        }
    };
    let constraint_index = |state: &SketchState, id: ConstraintId| {
        let i = id.0 as usize;
        (i < state.constraints.len())
            .then_some(i)
            .ok_or_else(|| invalid(words::constraint_id_does_not_exist(id.0)))
    };
    if links_model(&op) {
        return Err(ctx.links.clone());
    }
    // an entity's curves and box points change only as a whole, and a text's
    // curves take no relations
    let named: Vec<GeoId> = match &op {
        SketchOp::Join { geos } | SketchOp::Unjoin { geos } => geos.clone(),
        SketchOp::SetConstruction { geo, .. }
        | SketchOp::Trim { geo, .. }
        | SketchOp::Split { geo, .. }
        | SketchOp::Extend { geo, .. }
        | SketchOp::ShowControlPoints { geo } => vec![*geo],
        SketchOp::Fillet { first, second, .. } => vec![first.geo, second.geo],
        SketchOp::HoldMirror {
            original,
            copy,
            axis,
        } => vec![*original, *copy, *axis],
        SketchOp::SetGeometry { geo, .. } if !state.entities.iter().any(|e| e.base == *geo) => {
            vec![*geo]
        }
        SketchOp::AddConstraint {
            first,
            second,
            third,
            ..
        } => [Some(*first), *second, *third]
            .into_iter()
            .flatten()
            .map(|r| r.geo)
            .filter(|g| {
                state
                    .entities
                    .iter()
                    .any(|e| matches!(e.source, EntitySource::Text { .. }) && e.curves.contains(g))
            })
            .collect(),
        _ => vec![],
    };
    for geo in named {
        whole_only(state, geo)?;
    }
    let base_moved = match &op {
        SketchOp::SetGeometry { geo, .. } => state.entities.iter().position(|e| e.base == *geo),
        _ => None,
    };
    match op {
        SketchOp::SetExpression {
            constraint,
            expression,
        } => (ctx.expression)(state, constraint, expression)?,
        SketchOp::AddGeometry {
            geometry,
            construction,
        } => {
            let id = GeoId(state.geometry.len() as i32);
            state.geometry.push(GeometryItem {
                id,
                geometry,
                construction,
            });
            note(state, ctx.journal, Change::Added);
            new_geometry.push(id);
        }
        SketchOp::AddSpace {
            shape,
            construction,
        } => {
            let Some(space) = state.space.as_deref_mut() else {
                return Err(invalid(words::THAT_SKETCH_IS_ON_A_PLANE));
            };
            let id = GeoId(state.geometry.len() as i32);
            state.geometry.push(GeometryItem {
                id,
                geometry: shape.top(),
                construction,
            });
            space.geometry.push(shape);
            ctx.journal.change(Change::Added);
            new_geometry.push(id);
        }
        SketchOp::SetSpace { geo, shape } => {
            check(geo_ref(geo))?;
            let Some(space) = state.space.as_deref_mut() else {
                return Err(invalid(words::THAT_SKETCH_IS_ON_A_PLANE));
            };
            if geo.0 < 0 {
                return Err(invalid(words::ONLY_THE_SKETCHS_GEOMETRY_CAN_BE));
            }
            state.geometry[geo.0 as usize].geometry = shape.top();
            space.geometry[geo.0 as usize] = shape;
        }
        SketchOp::OnPlane { plane } => {
            let Some(space) = state.space.as_deref_mut() else {
                return Err(invalid(words::THAT_SKETCH_IS_ON_A_PLANE));
            };
            ctx.plane = plane.map(|p| match space.planes.iter().position(|q| q.same(&p)) {
                Some(k) => k,
                None => {
                    space.planes.push(p);
                    space.planes.len() - 1
                }
            });
        }
        SketchOp::DeleteGeometry { geo } => {
            check(geo_ref(geo))?;
            if geo.0 < 0 {
                return Err(invalid(words::THE_AXES_AND_EXTERNALS_CANNOT_BE));
            }
            // the relations renumber past following: solved as any edit
            ctx.picked.clear();
            // any of an entity's curves or points deletes it all
            if let Some(i) = entity_of(state, geo) {
                let e = state.entities.remove(i);
                let mut gone: Vec<GeoId> = e.points.iter().map(|p| p.geo).collect();
                gone.push(e.base);
                gone.extend(&e.curves);
                remove_items(state, ctx.journal, gone);
                return Ok(());
            }
            // what the engine holds to a curve (a spline's control points
            // and knots, an ellipse's axes and foci) goes with it, as
            // FreeCAD's delGeometry takes it
            let mut gone: Vec<GeoId> = state
                .constraints
                .iter()
                .filter(|c| {
                    c.kind == ConstraintKind::InternalAlignment
                        && c.second.map(|r| r.geo) == Some(geo)
                })
                .map(|c| c.first.geo)
                .chain([geo])
                .collect();
            gone.sort_by(|a, b| b.cmp(a));
            gone.dedup();
            for geo in gone {
                state.geometry.remove(geo.0 as usize);
                note(state, ctx.journal, Change::Removed(geo.0 as usize));
                let refs = |c: &Constraint| [Some(c.first), c.second, c.third];
                state
                    .constraints
                    .retain(|c| !refs(c).iter().flatten().any(|r| r.geo == geo));
                let shift = |r: &mut GeoRef| {
                    if r.geo.0 > geo.0 {
                        r.geo.0 -= 1;
                    }
                };
                for c in &mut state.constraints {
                    shift(&mut c.first);
                    c.second.as_mut().map(shift);
                    c.third.as_mut().map(shift);
                }
            }
            renumber(state);
        }
        // Freeform's Join and Unjoin: curves that select
        // as one, nothing solved
        SketchOp::Join { geos } => {
            let Some(space) = state.space.as_deref_mut() else {
                return Err(invalid(words::ONLY_A_3D_SKETCHS_CURVES_JOIN));
            };
            // a copy made in the batch (Duplicate's) by its pending id
            let geos: Vec<GeoId> = geos
                .into_iter()
                .map(|geo| {
                    geo.as_pending_geo()
                        .and_then(|i| new_geometry.get(i).copied())
                        .unwrap_or(geo)
                })
                .collect();
            let count = space.geometry.len();
            if geos.iter().any(|g| g.0 < 0 || g.0 as usize >= count) {
                return Err(invalid(words::ONLY_THE_SKETCHS_CURVES_JOIN));
            }
            space.joined.resize(count, 0);
            // with what any of them is joined to already: one join
            let touched: Vec<u32> = geos
                .iter()
                .map(|g| space.joined[g.0 as usize])
                .filter(|n| *n != 0)
                .collect();
            let n = space.joined.iter().copied().max().unwrap_or(0) + 1;
            for m in space.joined.iter_mut() {
                if touched.contains(m) {
                    *m = n;
                }
            }
            for g in &geos {
                space.joined[g.0 as usize] = n;
            }
            tidy_joins(space);
        }
        SketchOp::Unjoin { geos } => {
            let Some(space) = state.space.as_deref_mut() else {
                return Err(invalid(words::ONLY_A_3D_SKETCHS_CURVES_JOIN));
            };
            let parted: Vec<u32> = geos
                .iter()
                .filter_map(|g| usize::try_from(g.0).ok())
                .filter_map(|i| space.joined.get(i).copied())
                .filter(|n| *n != 0)
                .collect();
            for m in space.joined.iter_mut() {
                if parted.contains(m) {
                    *m = 0;
                }
            }
            tidy_joins(space);
        }
        // a text or a template put down: its base point,
        // its box points, its curves, placed; solved as any edit
        SketchOp::AddEntity {
            source,
            local,
            bounds,
            at,
            rotation,
            scale,
            free_scale,
            copy,
            construction,
        } => {
            if state.space.is_some() {
                return Err(invalid(words::A_3D_SKETCH_HAS_NO_ENTITIES));
            }
            // a template's copy, kept once by the sketch
            if let EntitySource::Template { key, name, .. } = &source {
                match copy {
                    Some(c) => {
                        state.templates.entry(key.clone()).or_insert(*c);
                    }
                    None if !state.templates.contains_key(key) => {
                        return Err(invalid(words::name_came_with_no_copy_of(name)));
                    }
                    None => {}
                }
            }
            if !(scale.is_finite() && scale > 0.0) {
                return Err(invalid(words::AN_ENTITYS_SCALE_IS_MORE_THAN));
            }
            let id = state.entities.iter().map(|e| e.id).max().unwrap_or(0) + 1;
            let base = add_item(
                state,
                ctx.journal,
                new_geometry,
                Geometry::Point { at },
                true,
            );
            let mut e = SketchEntity {
                id,
                source,
                rotation,
                scale,
                free_scale,
                local,
                bounds,
                base,
                points: vec![],
                curves: vec![],
                lost: vec![],
            };
            let boxed = matches!(e.source, EntitySource::Text { .. });
            for place in BoxPlace::ALL.into_iter().filter(|_| boxed) {
                let p = e.at(place);
                if p[0].hypot(p[1]) < 1e-9 {
                    continue;
                }
                let geo = add_item(
                    state,
                    ctx.journal,
                    new_geometry,
                    Geometry::Point {
                        at: e.to_sketch(at, p),
                    },
                    true,
                );
                e.points.push(EntityPoint { place, geo });
            }
            for (k, l) in e.local.iter().enumerate() {
                let curve = l.placed(|p| e.to_sketch(at, p), e.rotation, e.scale);
                let construction = construction.contains(&(k as u32));
                let geo = add_item(state, ctx.journal, new_geometry, curve, construction);
                e.curves.push(geo);
            }
            state.entities.push(e);
        }
        // a text's words or font, its rotation, a template's values: the curves replaced where they are new, all
        // placed again from the base point
        SketchOp::SetEntity {
            id,
            source,
            local,
            bounds,
            rotation,
            scale,
            free_scale,
            copy,
            construction,
            was,
        } => {
            let i = state
                .entities
                .iter()
                .position(|e| e.id == id)
                .ok_or_else(|| invalid(words::entity_id_does_not_exist(id)))?;
            if scale.is_some_and(|s| !(s.is_finite() && s > 0.0)) {
                return Err(invalid(words::AN_ENTITYS_SCALE_IS_MORE_THAN));
            }
            // another template's copy, or another version's
            if let Some(EntitySource::Template { key, name, .. }) = &source {
                match copy {
                    Some(c) => {
                        state.templates.entry(key.clone()).or_insert(*c);
                    }
                    None if !state.templates.contains_key(key) => {
                        return Err(invalid(words::name_came_with_no_copy_of(name)));
                    }
                    None => {}
                }
            }
            {
                let e = &mut state.entities[i];
                if let Some(source) = source {
                    e.source = source;
                }
                if let Some(bounds) = bounds {
                    e.bounds = bounds;
                }
                if let Some(rotation) = rotation {
                    e.rotation = rotation;
                }
                if let Some(scale) = scale {
                    e.scale = scale;
                }
                if let Some(free) = free_scale {
                    e.free_scale = free;
                }
            }
            if let Some(local) = local {
                ctx.picked.clear();
                set_local(
                    state,
                    ctx.journal,
                    new_geometry,
                    id,
                    local,
                    &construction,
                    was,
                );
            }
            tidy_points(state, ctx.journal, id);
            let e = state.entities.iter().find(|e| e.id == id).cloned();
            if let Some(e) = e {
                e.place(&mut state.geometry);
            }
            // the version it had goes once nothing uses it
            prune_templates(state);
        }
        // Explode Entities: its curves the sketch's own,
        // joined where they meet; its points gone
        SketchOp::ExplodeEntity { id } => {
            let i = state
                .entities
                .iter()
                .position(|e| e.id == id)
                .ok_or_else(|| invalid(words::entity_id_does_not_exist(id)))?;
            ctx.picked.clear();
            let e = state.entities.remove(i);
            // a template's whole sketch, taken before its copy goes with the
            // entity, and where it is placed
            let made = match &e.source {
                EntitySource::Template { key, values, .. } => state
                    .templates
                    .get(key)
                    .and_then(|copy| crate::template::solved(copy, values).ok()),
                EntitySource::Text { .. } => None,
            };
            let base = match state.geometry.get(e.base.0.max(0) as usize) {
                Some(GeometryItem {
                    geometry: Geometry::Point { at },
                    ..
                }) if e.base.0 >= 0 => Some(*at),
                _ => None,
            };
            // what is held to its curves' ends is held to those ends now
            for p in &e.points {
                let BoxPlace::CurveEnd { curve, pos } = p.place else {
                    continue;
                };
                let Some(&geo) = e.curves.get(curve as usize) else {
                    continue;
                };
                let moved = |r: &mut GeoRef| {
                    if r.geo == p.geo {
                        *r = GeoRef { geo, pos };
                    }
                };
                for c in &mut state.constraints {
                    moved(&mut c.first);
                    c.second.as_mut().map(moved);
                    c.third.as_mut().map(moved);
                }
            }
            let mut points: Vec<GeoId> = e.points.iter().map(|p| p.geo).collect();
            points.push(e.base);
            let curves: Vec<GeoId> = e
                .curves
                .iter()
                .map(|c| GeoId(c.0 - points.iter().filter(|p| p.0 < c.0).count() as i32))
                .collect();
            remove_items(state, ctx.journal, points);
            // each end held to the first other end it meets
            const MEET: f64 = 1e-6;
            let ends: Vec<(GeoId, PointPos, Point2)> = curves
                .iter()
                .filter_map(|c| {
                    let (a, b) = ends_of(&state.geometry.get(c.0 as usize)?.geometry)?;
                    Some([(*c, PointPos::Start, a), (*c, PointPos::End, b)])
                })
                .flatten()
                .collect();
            let mut used = vec![false; ends.len()];
            for a in 0..ends.len() {
                if used[a] {
                    continue;
                }
                let found = (a + 1..ends.len()).find(|&b| {
                    !used[b]
                        && ends[b].0 != ends[a].0
                        && (ends[a].2[0] - ends[b].2[0]).hypot(ends[a].2[1] - ends[b].2[1]) < MEET
                });
                if let Some(b) = found {
                    used[a] = true;
                    used[b] = true;
                    let id = ConstraintId(state.constraints.len() as u32);
                    state.constraints.push(Constraint {
                        id,
                        kind: ConstraintKind::Coincident,
                        first: GeoRef {
                            geo: ends[a].0,
                            pos: ends[a].1,
                        },
                        second: Some(GeoRef {
                            geo: ends[b].0,
                            pos: ends[b].1,
                        }),
                        third: None,
                        value: None,
                        name: None,
                        driving: true,
                        active: true,
                        label: None,
                        expression: None,
                    });
                    new_constraints.push(id);
                }
            }
            // a template's copy comes back as it was made: each CV curve with its control points, shown as
            // the sketcher shows any spline's (made afresh, not copied: a
            // control point's circle is as big as its weight, which the
            // copy's scale would change), and the template's construction
            // curves placed as its curves were; none of its relations or
            // dimensions. A text's letters stay bare curves.
            if let Some(made) = made {
                for &c in &curves {
                    if matches!(
                        state.geometry.get(c.0 as usize).map(|g| &g.geometry),
                        Some(Geometry::BSpline { .. })
                    ) {
                        show_control_points(state, c, ctx.journal)?;
                    }
                }
                // (an older copy has none of its own)
                let has = curves.iter().any(|c| {
                    state
                        .geometry
                        .get(c.0 as usize)
                        .is_some_and(|g| g.construction)
                });
                if let Some(base) = base.filter(|_| !has) {
                    let model = SketchModel::new(made);
                    for g in model
                        .state
                        .geometry
                        .iter()
                        .filter(|g| g.construction && !model.is_internal(g.id))
                    {
                        let placed =
                            g.geometry
                                .placed(|p| e.to_sketch(base, p), e.rotation, e.scale);
                        add_item(state, ctx.journal, new_geometry, placed, true);
                    }
                }
            }
        }
        // the plane curves were drawn on, nothing solved
        SketchOp::Drawn { geos, normal } => {
            let Some(space) = state.space.as_deref_mut() else {
                return Err(invalid(words::ONLY_A_3D_SKETCHS_CURVES_ARE));
            };
            let count = space.geometry.len();
            // a curve made in the batch by its pending id; one that is not the
            // sketch's own is passed over, never failing what it came with
            // (the curve a tool drew)
            for geo in geos {
                let geo = geo
                    .as_pending_geo()
                    .and_then(|i| new_geometry.get(i).copied())
                    .unwrap_or(geo);
                let Some(i) = usize::try_from(geo.0).ok().filter(|i| *i < count) else {
                    continue;
                };
                if space.drawn.len() <= i {
                    space.drawn.resize(i + 1, None);
                }
                space.drawn[i] = normal;
            }
            tidy_drawn(space);
        }
        SketchOp::SetConstruction { geo, construction } => {
            check(geo_ref(geo))?;
            if geo.0 < 0 {
                return Err(invalid(words::ONLY_THE_SKETCHS_GEOMETRY_CAN_CHANGE));
            }
            state.geometry[geo.0 as usize].construction = construction;
        }
        SketchOp::AddConstraint {
            kind,
            first,
            second,
            third,
            value,
            driving,
            picked_first,
        } => {
            let id = ConstraintId(state.constraints.len() as u32);
            let (mut kind, mut first, mut second) =
                (kind, resolve(first)?, second.map(resolve).transpose()?);
            // read on the plane the view is normal to, in a 3D sketch
            let on_axis = first.geo.is_axis() || second.is_some_and(|s| s.geo.is_axis());
            let third = match third {
                None if state.space.is_some() && (reads_a_plane(kind) || on_axis) => {
                    ctx.plane.map(|k| GeoRef {
                        geo: GeoId::plane(k),
                        pos: PointPos::None,
                    })
                }
                third => third,
            };
            // two round curves' centres together are concentric, as the
            // FreeCAD adapter reads them back
            if let Some(s) = second
                && kind == ConstraintKind::Coincident
                && first.pos == PointPos::Mid
                && s.pos == PointPos::Mid
                && is_round(state, first.geo)
                && is_round(state, s.geo)
            {
                kind = ConstraintKind::Concentric;
                first.pos = PointPos::None;
                second = Some(GeoRef {
                    geo: s.geo,
                    pos: PointPos::None,
                });
            }
            state.constraints.push(Constraint {
                id,
                kind,
                first,
                second,
                third: third.map(resolve).transpose()?,
                value,
                name: None,
                driving,
                active: true,
                label: None,
                expression: None,
            });
            new_constraints.push(id);
            if let Some(slot) = picked_first {
                ctx.picked.push((id, slot));
            }
        }
        SketchOp::DeleteConstraint { constraint } => {
            let i = constraint_index(state, constraint)?;
            state.constraints.remove(i);
            renumber(state);
            // what came after it moved down one
            ctx.picked.retain(|(c, _)| c.0 as usize != i);
            for (c, _) in &mut ctx.picked {
                if c.0 as usize > i {
                    c.0 -= 1;
                }
            }
        }
        SketchOp::SetDatum { constraint, value } => {
            let i = constraint_index(state, constraint)?;
            if !state.constraints[i].kind.is_dimensional() {
                return Err(invalid(words::constraint_constraint_is_not_a_dimension(
                    constraint.0,
                )));
            }
            state.constraints[i].value = Some(value);
            place_rounds(state, i);
        }
        SketchOp::SetDriving {
            constraint,
            driving,
        } => {
            let i = constraint_index(state, constraint)?;
            state.constraints[i].driving = driving;
        }
        SketchOp::SetLabel { constraint, label } => {
            let i = constraint_index(state, constraint)?;
            state.constraints[i].label = Some(label);
        }
        SketchOp::Restore {
            geometry,
            constraints,
            external: _,
            space,
            entities,
            templates,
        } => {
            ctx.picked.clear();
            // a 3D sketch's curves come with it, each by its place
            if let Some(space) = space {
                let wanted = space.geometry.clone();
                state.space = Some(space);
                let kept = (0..geometry.len())
                    .map(|k| (k < state.geometry.len()).then_some(k))
                    .collect::<Vec<_>>();
                state.geometry = geometry;
                state.constraints = constraints;
                ctx.journal.change(Change::Replaced(kept));
                if let Some(s) = state.space.as_deref_mut() {
                    s.geometry = wanted;
                }
                if let Some(entities) = entities {
                    state.entities = entities;
                }
                if let Some(t) = templates {
                    state.templates = t;
                }
                renumber(state);
                return Ok(());
            }
            // each curve that stays where it was, the same kind of curve,
            // is the one that was there (in-sketch undo keeps a curve's
            // id)
            let kept = geometry
                .iter()
                .enumerate()
                .map(|(k, item)| {
                    state.geometry.get(k).and_then(|old| {
                        (std::mem::discriminant(&old.geometry)
                            == std::mem::discriminant(&item.geometry))
                        .then_some(k)
                    })
                })
                .collect();
            state.geometry = geometry;
            state.constraints = constraints;
            note(state, ctx.journal, Change::Replaced(kept));
            // the entities the lists had (in-sketch undo and redo), then their templates' copies: set before,
            // the curves put back would drop them as no entity's yet
            if let Some(entities) = entities {
                state.entities = entities;
            }
            if let Some(t) = templates {
                state.templates = t;
            }
            renumber(state);
        }
        SketchOp::Placeholder => {}
        // As FreeCAD 26.3's internal geometry: a construction circle on
        // each control point, the first's radius the weight and the others
        // equal to it, and a point on each knot, all aligned to the curve.
        SketchOp::ShowControlPoints { geo } => {
            let r = resolve(GeoRef {
                geo,
                pos: PointPos::None,
            })?;
            show_control_points(state, r.geo, ctx.journal)?;
        }
        // Mirror's copy of a B-spline held to it: both
        // show their control points, the copy's each symmetric to the
        // original's about the line, as the kernel holds them
        SketchOp::HoldMirror {
            original,
            copy,
            axis,
        } => {
            let edge = |geo| GeoRef {
                geo,
                pos: PointPos::None,
            };
            let original = resolve(edge(original))?.geo;
            let copy = resolve(edge(copy))?.geo;
            let axis = resolve(edge(axis))?.geo;
            for g in [original, copy] {
                if crate::control_points::handles(state, g).0.is_empty() {
                    apply_one(
                        state,
                        SketchOp::ShowControlPoints { geo: g },
                        new_geometry,
                        new_constraints,
                        ctx,
                    )?;
                }
            }
            let (a, _) = crate::control_points::handles(state, original);
            let (b, _) = crate::control_points::handles(state, copy);
            if a.len() != b.len() || a.is_empty() {
                return Err(invalid(words::THE_COPY_IS_NO_MIRROR_OF));
            }
            for (p, q) in a.into_iter().zip(b) {
                let mid = |geo| GeoRef {
                    geo,
                    pos: PointPos::Mid,
                };
                apply_one(
                    state,
                    SketchOp::AddConstraint {
                        kind: ConstraintKind::Symmetric,
                        first: mid(p),
                        second: Some(mid(q)),
                        third: Some(edge(axis)),
                        value: None,
                        driving: true,
                        picked_first: None,
                    },
                    new_geometry,
                    new_constraints,
                    ctx,
                )?;
            }
        }
        SketchOp::AddExternal { .. }
        | SketchOp::Project { .. }
        | SketchOp::Intersect { .. }
        | SketchOp::Pierce { .. }
        | SketchOp::DeleteExternal { .. } => return Err(ctx.links.clone()),
        SketchOp::Trim { geo, at } => trim(state, geo, at, ctx.journal)?,
        SketchOp::Split { geo, at } => split(state, geo, at, ctx.journal)?,
        SketchOp::Extend { geo, to, pos } => extend(state, geo, to, pos, ctx.journal)?,
        SketchOp::Fillet {
            first,
            second,
            radius,
            chamfer,
        } => fillet(state, first, second, radius, chamfer, ctx.journal)?,
        SketchOp::SetGeometry { geo, geometry } => set_geometry(state, geo, geometry)?,
    }
    // a base point moved takes its entity with it
    if let Some(i) = base_moved
        && let Some(e) = state.entities.get(i).cloned()
    {
        e.place(&mut state.geometry);
    }
    Ok(())
}

/// A curve's control points shown as geometry the engine keeps
/// ([`SketchOp::ShowControlPoints`]).
fn show_control_points(
    state: &mut SketchState,
    geo: GeoId,
    journal: &mut dyn Journal,
) -> Result<(), Refusal> {
    let Some(nurbs) = state
        .geometry
        .get(geo.0 as usize)
        .and_then(|g| crate::spline::Nurbs::of(&g.geometry))
    else {
        return Err(invalid(words::NOT_A_B_SPLINE));
    };
    let push = |state: &mut SketchState,
                kind: ConstraintKind,
                first: GeoRef,
                second: Option<GeoRef>,
                value: Option<f64>| {
        let id = ConstraintId(state.constraints.len() as u32);
        state.constraints.push(Constraint {
            id,
            kind,
            first,
            second,
            third: None,
            value,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
    };
    let add =
        |state: &mut SketchState, journal: &mut dyn Journal, geometry: Geometry, pos: PointPos| {
            let id = GeoId(state.geometry.len() as i32);
            state.geometry.push(GeometryItem {
                id,
                geometry,
                construction: true,
            });
            note(state, journal, Change::Added);
            push(
                state,
                ConstraintKind::InternalAlignment,
                GeoRef { geo: id, pos },
                Some(GeoRef {
                    geo,
                    pos: PointPos::None,
                }),
                None,
            );
            id
        };
    // In a 3D sketch each handle goes exactly where the curve's own pole
    // or knot is: `note` puts a curve it did not make at the height of the
    // first point seen at the same place from straight above, which is
    // another pole wherever poles stand one over another (a bridge between
    // upright edges), and the alignment then pulls the
    // curve to a compromise.
    let in_space: Option<(Vec<Point3>, Option<crate::spline::Nurbs3>)> = state
        .space
        .as_deref()
        .and_then(|sp| sp.geometry.get(geo.0 as usize))
        .and_then(|shape| match shape {
            SpaceShape::BSpline {
                poles,
                weights,
                knots,
                multiplicities,
                degree,
            } => Some((
                poles.clone(),
                crate::spline::Nurbs3::new(poles, weights, knots, multiplicities, *degree),
            )),
            _ => None,
        });
    let place = |state: &mut SketchState, id: GeoId, shape: SpaceShape| {
        if let Some(s) = state
            .space
            .as_deref_mut()
            .and_then(|sp| sp.geometry.get_mut(id.0 as usize))
        {
            *s = shape;
        }
    };
    let centre_of = |state: &SketchState, circle: GeoId| -> Option<Point3> {
        state
            .space
            .as_deref()?
            .geometry
            .get(circle.0 as usize)?
            .points()
            .first()
            .copied()
    };
    // shown already (before it had legs): only the legs it lacks,
    // as FreeCAD exposes nothing twice
    let (shown, _) = crate::control_points::handles(state, geo);
    let mut first = None;
    let mut circles = shown.clone();
    for (k, p) in nurbs.poles.iter().enumerate().filter(|_| shown.is_empty()) {
        // the circle's radius is its control point's weight
        let w = nurbs.weights.get(k).copied().unwrap_or(1.0);
        let circle = add(
            state,
            journal,
            Geometry::Circle {
                center: *p,
                radius: w,
            },
            PointPos::Mid,
        );
        if let Some(pole) = in_space.as_ref().and_then(|(poles, _)| poles.get(k)) {
            place(
                state,
                circle,
                SpaceShape::Circle {
                    center: *pole,
                    radius: w,
                },
            );
        }
        circles.push(circle);
        let edge = |geo| GeoRef {
            geo,
            pos: PointPos::None,
        };
        // FreeCAD's exposeInternalGeometry (26.3): a first weight
        // of 1 (a plain curve) is held, and each circle of the
        // same weight equal to the first; a rational curve's
        // weights are left free, else it flattens
        match first {
            None => {
                if w == 1.0 {
                    push(state, ConstraintKind::Other, edge(circle), None, Some(w));
                }
                first = Some((circle, w));
            }
            Some((f, w0)) if w0 == 1.0 && w == w0 => push(
                state,
                ConstraintKind::Equal,
                edge(circle),
                Some(edge(f)),
                None,
            ),
            Some(_) => {}
        }
    }
    for k in nurbs.knots().into_iter().filter(|_| shown.is_empty()) {
        let knot = add(
            state,
            journal,
            Geometry::Point { at: nurbs.point(k) },
            PointPos::Start,
        );
        if let Some(curve) = in_space.as_ref().and_then(|(_, c)| c.as_ref()) {
            place(state, knot, SpaceShape::Point { at: curve.at(k) });
        }
    }
    // the control polygon as lines, as the kernel draws it: a construction line along each leg, its
    // ends on the control points' centres
    let have: Vec<usize> = crate::control_points::legs(state)
        .into_values()
        .filter(|(c, _)| *c == geo)
        .map(|(_, k)| k)
        .collect();
    for (k, w) in circles.windows(2).enumerate() {
        if have.contains(&k) {
            continue;
        }
        let id = GeoId(state.geometry.len() as i32);
        state.geometry.push(GeometryItem {
            id,
            geometry: Geometry::Line {
                start: nurbs.poles[k],
                end: nurbs.poles[k + 1],
            },
            construction: true,
        });
        note(state, journal, Change::Added);
        if let (Some(start), Some(end)) = (centre_of(state, w[0]), centre_of(state, w[1])) {
            place(state, id, SpaceShape::Line { start, end });
        }
        for (pos, circle) in [(PointPos::Start, w[0]), (PointPos::End, w[1])] {
            push(
                state,
                ConstraintKind::Coincident,
                GeoRef { geo: id, pos },
                Some(GeoRef {
                    geo: circle,
                    pos: PointPos::Mid,
                }),
                None,
            );
        }
    }
    Ok(())
}

fn ctx_links() -> Refusal {
    Refusal::NotBuilt(words::A_PENDING_EXTERNAL_NEEDS_THE_MODEL.into())
}

fn add_constraint(state: &mut SketchState, kind: ConstraintKind, first: GeoRef, second: GeoRef) {
    state.constraints.push(Constraint {
        id: ConstraintId(state.constraints.len() as u32),
        kind,
        first,
        second: Some(second),
        third: None,
        value: None,
        name: None,
        driving: true,
        active: true,
        label: None,
        expression: None,
    });
}

fn refs(c: &Constraint) -> [Option<GeoRef>; 3] {
    [Some(c.first), c.second, c.third]
}

/// Removes geometry `geo`, its relations, and renumbers what follows.
fn delete(state: &mut SketchState, geo: GeoId, journal: &mut dyn Journal) {
    state.geometry.remove(geo.0 as usize);
    note(state, journal, Change::Removed(geo.0 as usize));
    state
        .constraints
        .retain(|c| !refs(c).iter().flatten().any(|r| r.geo == geo));
    for c in &mut state.constraints {
        for r in [Some(&mut c.first), c.second.as_mut(), c.third.as_mut()]
            .into_iter()
            .flatten()
        {
            if r.geo.0 > geo.0 {
                r.geo.0 -= 1;
            }
        }
    }
    renumber(state);
}

/// Holds `me` where `by` cut it: coincident with an end of `by` that is
/// there, else on `by`.
fn hold(state: &mut SketchState, me: GeoRef, by: GeoId, at: [f64; 2]) {
    let model = SketchModel::new(state.clone());
    for pos in [PointPos::Start, PointPos::End] {
        if model
            .point(by, pos)
            .is_some_and(|p| g::distance(p, at) < 1e-6)
        {
            add_constraint(
                state,
                ConstraintKind::Coincident,
                me,
                GeoRef { geo: by, pos },
            );
            return;
        }
    }
    add_constraint(
        state,
        ConstraintKind::PointOnCurve,
        me,
        GeoRef {
            geo: by,
            pos: PointPos::None,
        },
    );
}

/// Where each curve of a sketch went by a change that renumbers it (a
/// curve's control points rebuilt): by its old place, its new id.
struct Moved(Vec<Option<GeoId>>);

impl Moved {
    fn of(&self, geo: GeoId) -> GeoId {
        if geo.0 < 0 {
            return geo;
        }
        self.0.get(geo.0 as usize).copied().flatten().unwrap_or(geo)
    }

    fn at(&self, r: GeoRef) -> GeoRef {
        GeoRef {
            geo: self.of(r.geo),
            pos: r.pos,
        }
    }
}

/// Curve `geo` given a new shape of its kind: a spline that shows its control
/// points has them rebuilt to match (`control_points::reshape`), what stayed
/// keeping what is on it. Where the curves went.
fn set_curve(
    state: &mut SketchState,
    geo: GeoId,
    geometry: Geometry,
    journal: &mut dyn Journal,
) -> Result<Moved, Refusal> {
    let shown = !crate::control_points::handles(state, geo).0.is_empty();
    if shown && let Some(new) = crate::spline::Nurbs::of(&geometry) {
        let (after, map) = crate::control_points::reshape_mapped(state, geo, &new)
            .ok_or_else(|| invalid(words::NOT_A_B_SPLINE))?;
        let mut kept: Vec<Option<usize>> = vec![None; after.geometry.len()];
        for (old, to) in map.iter().enumerate() {
            if let Some(to) = to {
                kept[to.0 as usize] = Some(old);
            }
        }
        *state = after;
        note(state, journal, Change::Replaced(kept));
        return Ok(Moved(map));
    }
    state.geometry[geo.0 as usize].geometry = geometry;
    Ok(Moved(
        (0..state.geometry.len())
            .map(|i| Some(GeoId(i as i32)))
            .collect(),
    ))
}

/// Curve `geo`'s end `pos` moved to `to`, which lies on it or on its way on.
fn set_end(
    state: &mut SketchState,
    geo: GeoId,
    pos: PointPos,
    to: [f64; 2],
    journal: &mut dyn Journal,
) -> Result<Moved, Refusal> {
    let made = edit::with_end_at(&state.geometry[geo.0 as usize].geometry, pos, to)
        .ok_or_else(|| invalid(words::THAT_CURVE_HAS_NO_END_TO))?;
    set_curve(state, geo, made, journal)
}

/// Relations that die with an end: those on that end, and a line's own
/// length.
fn drop_end(state: &mut SketchState, geo: GeoId, pos: PointPos) {
    let line = matches!(
        state.geometry.get(geo.0 as usize).map(|i| &i.geometry),
        Some(Geometry::Line { .. })
    );
    state.constraints.retain(|c| {
        let at_end = refs(c)
            .iter()
            .flatten()
            .any(|r| r.geo == geo && r.pos == pos);
        let length =
            line && c.kind == ConstraintKind::Distance && c.second.is_none() && c.first.geo == geo;
        !at_end && !length
    });
    renumber(state);
}

pub fn trim(
    state: &mut SketchState,
    geo: GeoId,
    at: [f64; 2],
    journal: &mut dyn Journal,
) -> Result<(), Refusal> {
    let model = SketchModel::new(state.clone());
    let t =
        edit::trim_at(&model, geo, at).ok_or_else(|| invalid(words::THAT_CURVE_DOES_NOT_TRIM))?;
    match t.plan {
        TrimPlan::Delete => {
            // what the engine holds to it goes with it
            let parts = crate::control_points::family(state, geo);
            let mut gone: Vec<GeoId> = parts.into_iter().chain([geo]).collect();
            gone.sort_by(|a, b| b.cmp(a));
            gone.dedup();
            for g in gone {
                delete(state, g, journal);
            }
        }
        TrimPlan::Shorten { end, to, by } => {
            drop_end(state, geo, end);
            let moved = set_end(state, geo, end, to, journal)?;
            hold(
                state,
                GeoRef {
                    geo: moved.of(geo),
                    pos: end,
                },
                moved.of(by),
                to,
            );
        }
        TrimPlan::Split {
            first,
            first_by,
            second,
            second_by,
        } => {
            let shown = !crate::control_points::handles(state, geo).0.is_empty();
            let old = state.geometry[geo.0 as usize].clone();
            let new = GeoId(state.geometry.len() as i32);
            let piece = edit::with_end_at(&old.geometry, PointPos::Start, second)
                .ok_or_else(|| invalid(words::THAT_CURVE_DOES_NOT_TRIM))?;
            state.geometry.push(GeometryItem {
                id: new,
                geometry: piece,
                construction: old.construction,
            });
            note(state, journal, Change::Added);
            // what held the old end holds the new piece's end
            for c in &mut state.constraints {
                for r in [Some(&mut c.first), c.second.as_mut(), c.third.as_mut()]
                    .into_iter()
                    .flatten()
                {
                    if r.geo == geo && r.pos == PointPos::End {
                        r.geo = new;
                    }
                }
            }
            drop_end(state, geo, PointPos::End);
            let moved = set_end(state, geo, PointPos::End, first, journal)?;
            let (geo, new) = (moved.of(geo), moved.of(new));
            hold(
                state,
                GeoRef {
                    geo,
                    pos: PointPos::End,
                },
                moved.of(first_by),
                first,
            );
            hold(
                state,
                GeoRef {
                    geo: new,
                    pos: PointPos::Start,
                },
                moved.of(second_by),
                second,
            );
            if shown {
                show_control_points(state, new, journal)?;
            }
        }
        TrimPlan::Open { from, to, by } => {
            let item = &mut state.geometry[geo.0 as usize];
            let (center, open) = match item.geometry {
                Geometry::Circle { center, radius } => (
                    center,
                    Geometry::Arc {
                        center,
                        radius,
                        start_angle: from,
                        end_angle: to,
                    },
                ),
                Geometry::Ellipse {
                    center,
                    major_radius,
                    minor_radius,
                    angle,
                } => (
                    center,
                    Geometry::EllipticalArc {
                        center,
                        major_radius,
                        minor_radius,
                        angle,
                        start_angle: from,
                        end_angle: to,
                    },
                ),
                _ => return Err(invalid(words::ONLY_A_CIRCLE_OR_AN_ELLIPSE)),
            };
            item.geometry = open;
            let model = SketchModel::new(state.clone());
            let (s, e) = (
                model.point(geo, PointPos::Start).unwrap_or(center),
                model.point(geo, PointPos::End).unwrap_or(center),
            );
            hold(
                state,
                GeoRef {
                    geo,
                    pos: PointPos::Start,
                },
                by.0,
                s,
            );
            hold(
                state,
                GeoRef {
                    geo,
                    pos: PointPos::End,
                },
                by.1,
                e,
            );
        }
        TrimPlan::Seam {
            start,
            start_by,
            end,
            end_by,
        } => {
            // no longer closed: what closed it goes with the ends
            drop_end(state, geo, PointPos::Start);
            drop_end(state, geo, PointPos::End);
            let moved = set_end(state, geo, PointPos::Start, start, journal)?;
            let geo = moved.of(geo);
            let (start_by, end_by) = (moved.of(start_by), moved.of(end_by));
            hold(
                state,
                GeoRef {
                    geo,
                    pos: PointPos::Start,
                },
                start_by,
                start,
            );
            let moved = set_end(state, geo, PointPos::End, end, journal)?;
            hold(
                state,
                GeoRef {
                    geo: moved.of(geo),
                    pos: PointPos::End,
                },
                moved.of(end_by),
                end,
            );
        }
    }
    Ok(())
}

/// Split Entities as FreeCAD 26.3's split leaves it:
/// the piece up to the point in place, the piece from it new and last,
/// joined end to end (lines and splines tangent, arcs and elliptical arcs
/// about one centre too), what held the old end holding the new piece's
/// end, a line's length dimension measuring both together; a circle or an
/// ellipse opened into an arc in place.
pub fn split(
    state: &mut SketchState,
    geo: GeoId,
    at: [f64; 2],
    journal: &mut dyn Journal,
) -> Result<(), Refusal> {
    let model = SketchModel::new(state.clone());
    let plan = edit::split_at(&model, geo, at)
        .ok_or_else(|| invalid(words::SPLIT_ENTITIES_TAKES_A_CURVE_AWAY))?;
    match plan {
        SplitPlan::Open { arc, .. } => {
            state.geometry[geo.0 as usize].geometry = arc;
        }
        SplitPlan::Two { first, second, .. } => {
            let shown = !crate::control_points::handles(state, geo).0.is_empty();
            let old = state.geometry[geo.0 as usize].clone();
            let new = GeoId(state.geometry.len() as i32);
            state.geometry.push(GeometryItem {
                id: new,
                geometry: second,
                construction: old.construction,
            });
            note(state, journal, Change::Added);
            let line = matches!(old.geometry, Geometry::Line { .. });
            for c in &mut state.constraints {
                // a line's length: now from its start to the new piece's end
                if line
                    && c.kind == ConstraintKind::Distance
                    && c.first
                        == (GeoRef {
                            geo,
                            pos: PointPos::None,
                        })
                    && c.second.is_none()
                {
                    c.first.pos = PointPos::Start;
                    c.second = Some(GeoRef {
                        geo: new,
                        pos: PointPos::End,
                    });
                    continue;
                }
                for r in [Some(&mut c.first), c.second.as_mut(), c.third.as_mut()]
                    .into_iter()
                    .flatten()
                {
                    if r.geo == geo && r.pos == PointPos::End {
                        r.geo = new;
                    }
                }
            }
            let end = GeoRef {
                geo,
                pos: PointPos::End,
            };
            let start = GeoRef {
                geo: new,
                pos: PointPos::Start,
            };
            match old.geometry {
                Geometry::Line { .. } | Geometry::BSpline { .. } => {
                    add_constraint(state, ConstraintKind::Tangent, end, start)
                }
                Geometry::Arc { .. } => {
                    add_constraint(state, ConstraintKind::Coincident, end, start);
                    add_constraint(
                        state,
                        ConstraintKind::Concentric,
                        GeoRef {
                            geo,
                            pos: PointPos::None,
                        },
                        GeoRef {
                            geo: new,
                            pos: PointPos::None,
                        },
                    );
                }
                _ => {
                    add_constraint(state, ConstraintKind::Coincident, end, start);
                    add_constraint(
                        state,
                        ConstraintKind::Coincident,
                        GeoRef {
                            geo,
                            pos: PointPos::Mid,
                        },
                        GeoRef {
                            geo: new,
                            pos: PointPos::Mid,
                        },
                    );
                }
            }
            // the first piece's shape last: a spline's control points
            // rebuilt renumber what follows them, and each piece shows its own
            let moved = set_curve(state, geo, first, journal)?;
            if shown {
                show_control_points(state, moved.of(new), journal)?;
            }
        }
    }
    renumber(state);
    Ok(())
}

pub fn extend(
    state: &mut SketchState,
    geo: GeoId,
    to: [f64; 2],
    pos: PointPos,
    journal: &mut dyn Journal,
) -> Result<(), Refusal> {
    let item = state
        .geometry
        .get(geo.0.max(0) as usize)
        .filter(|_| geo.0 >= 0)
        .ok_or_else(|| invalid(words::NO_SUCH_CURVE))?;
    if !edit::has_ends(&item.geometry) {
        return Err(invalid(words::THAT_CURVE_HAS_NO_END_TO_2));
    }
    set_end(state, geo, pos, to, journal)?;
    Ok(())
}

pub fn fillet(
    state: &mut SketchState,
    first: GeoRef,
    second: GeoRef,
    radius: f64,
    chamfer: bool,
    journal: &mut dyn Journal,
) -> Result<(), Refusal> {
    let model = SketchModel::new(state.clone());
    let at = model
        .point(first.geo, first.pos)
        .ok_or_else(|| invalid(words::A_FILLET_TAKES_THE_CORNER_WHERE))?;
    let corner = Corner {
        a: first,
        b: second,
        at,
    };
    let line = |g: GeoId| {
        matches!(
            model.geometry(g).map(|i| &i.geometry),
            Some(Geometry::Line { .. })
        )
    };
    let lines = line(first.geo) && line(second.geo);
    // a chamfer of two lines is the chord of the fillet that starts `radius`
    // back (and keeps that arc, as construction, as FreeCAD does); of curves,
    // the line across between the places `radius` from the corner
    let chord = chamfer && !lines;
    let size = if chamfer && lines {
        chamfer_radius(&model, &corner, radius)
    } else {
        Some(radius)
    };
    let made = if chord {
        edit::chamfer(&model, &corner, radius)
    } else {
        size.and_then(|r| edit::fillet(&model, &corner, r))
    };
    let (arc, ta, tb) = made.ok_or_else(|| invalid(words::THAT_CORNER_DOES_NOT_TAKE_IT))?;
    // a corner of construction lines is filleted in construction, as the
    // kernel makes it
    let reference = [first.geo, second.geo]
        .iter()
        .all(|g| model.geometry(*g).is_some_and(|i| i.construction));
    // a dimensioned corner kept as a virtual sharp, before its curves are cut back
    keep_sharp(state, first, second, at, journal);
    // what joined them at the corner goes; they end where the round starts
    state.constraints.retain(|c| {
        !(matches!(
            c.kind,
            ConstraintKind::Coincident
                | ConstraintKind::Tangent
                | ConstraintKind::Curvature
                | ConstraintKind::Flow
        ) && ((c.first == first && c.second == Some(second))
            || (c.first == second && c.second == Some(first))))
    });
    renumber(state);
    let moved = set_end(state, first.geo, first.pos, ta, journal)?;
    let (first, second) = (moved.at(first), moved.at(second));
    let moved = set_end(state, second.geo, second.pos, tb, journal)?;
    let (first, second) = (moved.at(first), moved.at(second));
    let new = GeoId(state.geometry.len() as i32);
    if chord {
        state.geometry.push(GeometryItem {
            id: new,
            geometry: arc,
            construction: reference,
        });
        note(state, journal, Change::Added);
        let at = |pos| GeoRef { geo: new, pos };
        add_constraint(
            state,
            ConstraintKind::Coincident,
            at(PointPos::Start),
            first,
        );
        add_constraint(state, ConstraintKind::Coincident, at(PointPos::End), second);
        return Ok(());
    }
    let starts_at_a =
        crate::geometry::point_of(&arc, PointPos::Start).is_some_and(|p| g::distance(p, ta) < 1e-6);
    state.geometry.push(GeometryItem {
        id: new,
        geometry: arc,
        construction: chamfer || reference,
    });
    note(state, journal, Change::Added);
    let (pa, pb) = if starts_at_a {
        (PointPos::Start, PointPos::End)
    } else {
        (PointPos::End, PointPos::Start)
    };
    add_constraint(
        state,
        ConstraintKind::Tangent,
        first,
        GeoRef { geo: new, pos: pa },
    );
    add_constraint(
        state,
        ConstraintKind::Tangent,
        second,
        GeoRef { geo: new, pos: pb },
    );
    // its radius dimensioned, as Sketch Fillet dimensions it: a shape fully defined before stays so; a chamfer's arc is construction
    // and its size the chamfer's own
    if !chamfer {
        let r = match &state.geometry[new.0 as usize].geometry {
            Geometry::Arc { radius, .. } => *radius,
            _ => radius,
        };
        state.constraints.push(Constraint {
            id: ConstraintId(state.constraints.len() as u32),
            kind: ConstraintKind::Radius,
            first: GeoRef {
                geo: new,
                pos: PointPos::None,
            },
            second: None,
            third: None,
            value: Some(r),
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
    }
    if chamfer {
        let line = GeoId(state.geometry.len() as i32);
        state.geometry.push(GeometryItem {
            id: line,
            geometry: Geometry::Line { start: ta, end: tb },
            construction: reference,
        });
        note(state, journal, Change::Added);
        let at = |pos| GeoRef { geo: line, pos };
        add_constraint(
            state,
            ConstraintKind::Coincident,
            at(PointPos::Start),
            first,
        );
        add_constraint(state, ConstraintKind::Coincident, at(PointPos::End), second);
    }
    Ok(())
}

/// Arc `arc` and every arc an Equal joins to it, through others too.
fn equal_arcs(state: &SketchState, arc: GeoId) -> Vec<GeoId> {
    let mut found = vec![arc];
    let mut i = 0;
    while let Some(&a) = found.get(i) {
        i += 1;
        for c in &state.constraints {
            if c.kind != ConstraintKind::Equal || c.first.pos != PointPos::None {
                continue;
            }
            let Some(second) = c.second.filter(|s| s.pos == PointPos::None) else {
                continue;
            };
            let other = if c.first.geo == a {
                second.geo
            } else if second.geo == a {
                c.first.geo
            } else {
                continue;
            };
            let arc_too = usize::try_from(other.0)
                .ok()
                .and_then(|k| state.geometry.get(k))
                .is_some_and(|g| matches!(g.geometry, Geometry::Arc { .. }));
            if arc_too && !found.contains(&other) {
                found.push(other);
            }
        }
    }
    found
}

/// A fillet's round: an arc tangent at each end to the end
/// of a line or an arc; the two ends, and where the two carried on meet,
/// each kept on its far side: the corner the round cuts.
struct Round {
    a: GeoRef,
    b: GeoRef,
    plan: edit::CornerPlan,
}

fn round_of(state: &SketchState, arc: GeoId) -> Option<Round> {
    let item = |g: GeoId| {
        usize::try_from(g.0)
            .ok()
            .and_then(|i| state.geometry.get(i))
            .map(|i| i.geometry.clone())
    };
    if state.space.is_some() || !matches!(item(arc), Some(Geometry::Arc { .. })) {
        return None;
    }
    // the one curve's end tangent to the arc's end `pos`
    let neighbour = |pos: PointPos| -> Option<GeoRef> {
        let end = GeoRef { geo: arc, pos };
        let mut found = state
            .constraints
            .iter()
            .filter(|c| c.kind == ConstraintKind::Tangent)
            .filter_map(|c| {
                if c.first == end {
                    c.second
                } else if c.second == Some(end) {
                    Some(c.first)
                } else {
                    None
                }
            })
            .filter(|n| n.geo != arc && matches!(n.pos, PointPos::Start | PointPos::End));
        let n = found.next()?;
        found.next().is_none().then_some(n)
    };
    let (a, b) = (neighbour(PointPos::Start)?, neighbour(PointPos::End)?);
    let (ga, gb) = (item(a.geo)?, item(b.geo)?);
    let runs_on = |g: &Geometry| matches!(g, Geometry::Line { .. } | Geometry::Arc { .. });
    if a.geo == b.geo || !runs_on(&ga) || !runs_on(&gb) {
        return None;
    }
    // where the two carried on meet, nearest each one's middle, each kept
    // on its far side
    let model = SketchModel::new(state.clone());
    let plan = edit::corner(&model, a.geo, middle_of(&ga)?, b.geo, middle_of(&gb)?)?;
    // the ends that move to the corner are those the round joins
    (plan.a == a && plan.b == b).then_some(Round { a, b, plan })
}

/// A line's or an arc's middle.
fn middle_of(g: &Geometry) -> Option<Point2> {
    Some(match g {
        Geometry::Line { start, end } => g::midpoint(*start, *end),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let t = 0.5 * (start_angle + end_angle);
            [center[0] + radius * t.cos(), center[1] + radius * t.sin()]
        }
        _ => return None,
    })
}

/// Dimension `i` just given its value: when it is a fillet's radius, its
/// round and every round Equal to it (one run of Sketch Fillet) placed for
/// it before the solve, so the curves they join stay where
/// they are. A typed value, the radius handle and a variable's value alike.
pub fn place_rounds(state: &mut SketchState, i: usize) {
    let Some(c) = state.constraints.get(i) else {
        return;
    };
    let r = match (c.kind, c.value) {
        (ConstraintKind::Radius, Some(v)) => v,
        (ConstraintKind::Diameter, Some(v)) => v / 2.0,
        _ => return,
    };
    if !c.driving || c.second.is_some() {
        return;
    }
    for arc in equal_arcs(state, c.first.geo) {
        refillet(state, arc, r);
    }
}

/// Where the corner a fillet's round `arc` cuts is: what its handle is
/// dragged toward and away from. None for an arc that is
/// no such round.
pub fn round_corner(state: &SketchState, arc: GeoId) -> Option<Point2> {
    round_of(state, arc).map(|r| r.plan.at)
}

/// The dimension that sets round `arc`'s radius: its own, or that of a
/// round an Equal joins it to (one run of Sketch Fillet), driving and
/// following no variable; with whether it is a diameter.
pub fn round_radius(state: &SketchState, arc: GeoId) -> Option<(ConstraintId, bool)> {
    let arcs = equal_arcs(state, arc);
    state.constraints.iter().find_map(|c| {
        let diameter = match c.kind {
            ConstraintKind::Radius => false,
            ConstraintKind::Diameter => true,
            _ => return None,
        };
        (arcs.contains(&c.first.geo) && c.second.is_none() && c.driving && c.expression.is_none())
            .then_some((c.id, diameter))
    })
}

/// Round `arc` and every round Equal to it given radius `r`, as a new value
/// of its dimension gives it ([`SketchOp::SetDatum`]): what a handle drag
/// shows before it is sent. Whether `arc` itself took it.
pub fn set_round(state: &mut SketchState, arc: GeoId, r: f64) -> bool {
    let arcs = equal_arcs(state, arc);
    if !refillet(state, arc, r) {
        return false;
    }
    for other in arcs.into_iter().filter(|a| *a != arc) {
        refillet(state, other, r);
    }
    if let Some((id, diameter)) = round_radius(state, arc)
        && let Some(c) = state.constraints.iter_mut().find(|c| c.id == id)
    {
        c.value = Some(if diameter { 2.0 * r } else { r });
    }
    true
}

/// A fillet's round given radius `r`: the arc
/// and the ends of the two curves it joins placed where a fillet of `r` at
/// their corner puts them, each end sliding along its own line or circle,
/// so the solve after finds every relation met and moves nothing else; the
/// curves it joins no longer jump about as the radius changes. Only an arc
/// tangent at each end to the end of a line or an arc; anything else, or a
/// round too big for the corner, is left to the solve, as before: false.
fn refillet(state: &mut SketchState, arc: GeoId, r: f64) -> bool {
    let Some(Round { a, b, plan }) = round_of(state, arc) else {
        return false;
    };
    let mut sharp = state.clone();
    sharp.geometry[a.geo.0 as usize].geometry = plan.a_new.clone();
    sharp.geometry[b.geo.0 as usize].geometry = plan.b_new.clone();
    let corner = Corner { a, b, at: plan.at };
    let Some((round, ta, tb)) = edit::fillet(&SketchModel::new(sharp), &corner, r) else {
        return false;
    };
    // the round still runs from `a`'s end to `b`'s, as its tangents have it
    let starts_at_a = crate::geometry::point_of(&round, PointPos::Start)
        .is_some_and(|p| g::distance(p, ta) < 1e-6);
    if !starts_at_a {
        return false;
    }
    let (Some(na), Some(nb)) = (
        edit::with_end_at(&plan.a_new, a.pos, ta),
        edit::with_end_at(&plan.b_new, b.pos, tb),
    ) else {
        return false;
    };
    state.geometry[a.geo.0 as usize].geometry = na;
    state.geometry[b.geo.0 as usize].geometry = nb;
    state.geometry[arc.0 as usize].geometry = round;
    true
}

/// A corner something holds kept as a virtual sharp: a construction point
/// where the two curves would meet, on both, taking every relation and dimension on the
/// corner, and a cut-back line's length becoming the distance from its far end to the
/// point. So a dimensioned shape keeps its size when its corners are rounded: a line's
/// length held on the shorter line once grew the shape by the round. A corner nothing holds gets none; nor one of a curve
/// that does not run on past its end as itself (a spline, an ellipse's piece).
fn keep_sharp(
    state: &mut SketchState,
    first: GeoRef,
    second: GeoRef,
    at: [f64; 2],
    journal: &mut dyn Journal,
) {
    let kind = |g: GeoId| state.geometry.get(g.0 as usize).map(|i| i.geometry.clone());
    let (a, b) = (kind(first.geo), kind(second.geo));
    let runs_on =
        |g: &Option<Geometry>| matches!(g, Some(Geometry::Line { .. } | Geometry::Arc { .. }));
    if !runs_on(&a) || !runs_on(&b) || first.geo == second.geo {
        return;
    }
    let lines: Vec<GeoId> = [(first.geo, &a), (second.geo, &b)]
        .into_iter()
        .filter(|(_, g)| matches!(g, Some(Geometry::Line { .. })))
        .map(|(id, _)| id)
        .collect();
    let joins = |c: &Constraint| {
        matches!(
            c.kind,
            ConstraintKind::Coincident
                | ConstraintKind::Tangent
                | ConstraintKind::Curvature
                | ConstraintKind::Flow
        ) && ((c.first == first && c.second == Some(second))
            || (c.first == second && c.second == Some(first)))
    };
    let on_corner = |r: &GeoRef| *r == first || *r == second;
    let length_of = |c: &Constraint| -> Option<GeoRef> {
        let lengths = matches!(
            c.kind,
            ConstraintKind::Distance | ConstraintKind::DistanceX | ConstraintKind::DistanceY
        );
        (lengths && c.second.is_none() && c.first.pos == PointPos::None)
            .then_some(c.first)
            .filter(|r| lines.contains(&r.geo))
    };
    let held = state
        .constraints
        .iter()
        .any(|c| !joins(c) && (refs(c).iter().flatten().any(on_corner) || length_of(c).is_some()));
    if !held {
        return;
    }
    let point = GeoId(state.geometry.len() as i32);
    state.geometry.push(GeometryItem {
        id: point,
        geometry: Geometry::Point { at },
        construction: true,
    });
    note(state, journal, Change::Added);
    let sharp = GeoRef {
        geo: point,
        pos: PointPos::Start,
    };
    for c in &mut state.constraints {
        if joins(c) {
            continue;
        }
        if let Some(line) = length_of(c) {
            // its far end to the sharp, the way round the line ran
            let corner = if line.geo == first.geo { first } else { second };
            let far = GeoRef {
                geo: line.geo,
                pos: if corner.pos == PointPos::End {
                    PointPos::Start
                } else {
                    PointPos::End
                },
            };
            (c.first, c.second) = if corner.pos == PointPos::End {
                (far, Some(sharp))
            } else {
                (sharp, Some(far))
            };
            continue;
        }
        for r in [Some(&mut c.first), c.second.as_mut(), c.third.as_mut()]
            .into_iter()
            .flatten()
        {
            if on_corner(r) {
                *r = sharp;
            }
        }
    }
    for curve in [first.geo, second.geo] {
        add_constraint(
            state,
            ConstraintKind::PointOnCurve,
            sharp,
            GeoRef {
                geo: curve,
                pos: PointPos::None,
            },
        );
    }
}

/// The batch that makes corner `c` of two curves picked, and then its round
/// or cut (`then`: its size and whether a chamfer): the usual ops; where a
/// curve shows its control points, which are rebuilt and renumber what comes
/// after them, the sketch as they leave it, one Restore.
pub fn corner_batch(
    model: &SketchModel,
    c: &edit::CornerPlan,
    then: Option<(f64, bool)>,
) -> Vec<SketchOp> {
    let plain = edit::corner_ops(model, c);
    let shown = |g: GeoId| !crate::control_points::handles(&model.state, g).0.is_empty();
    if !shown(c.a.geo) && !shown(c.b.geo) {
        let mut ops = plain;
        if let Some((radius, chamfer)) = then {
            ops.push(SketchOp::Fillet {
                first: c.a,
                second: c.b,
                radius,
                chamfer,
            });
        }
        return ops;
    }
    let mut work = model.state.clone();
    let mut journal = NoJournal;
    for op in &plain {
        if let SketchOp::DeleteConstraint { constraint } = op {
            work.constraints.remove(constraint.0 as usize);
            renumber(&mut work);
        }
    }
    let Ok(moved) = set_curve(&mut work, c.a.geo, c.a_new.clone(), &mut journal) else {
        return plain;
    };
    let (a, b) = (moved.at(c.a), moved.at(c.b));
    let Ok(moved) = set_curve(&mut work, b.geo, c.b_new.clone(), &mut journal) else {
        return plain;
    };
    let (a, b) = (moved.at(a), moved.at(b));
    add_constraint(&mut work, ConstraintKind::Coincident, a, b);
    if let Some((radius, chamfer)) = then
        && fillet(&mut work, a, b, radius, chamfer, &mut NoJournal).is_err()
    {
        return plain;
    }
    vec![crate::control_points::restore(work)]
}

/// The radius of the fillet whose chord is a chamfer `setback` back along
/// each line: `setback * tan(angle / 2)`.
fn chamfer_radius(model: &SketchModel, corner: &Corner, setback: f64) -> Option<f64> {
    let (_, ta, tb) = edit::chamfer(model, corner, setback)?;
    let ua = g::normalize(g::sub(ta, corner.at))?;
    let ub = g::normalize(g::sub(tb, corner.at))?;
    let angle = g::dot(ua, ub).clamp(-1.0, 1.0).acos();
    Some(setback * (angle / 2.0).tan())
}

pub fn set_geometry(
    state: &mut SketchState,
    geo: GeoId,
    geometry: Geometry,
) -> Result<(), Refusal> {
    let item = state
        .geometry
        .get_mut(geo.0.max(0) as usize)
        .filter(|_| geo.0 >= 0)
        .ok_or_else(|| invalid(words::NO_SUCH_CURVE))?;
    if std::mem::discriminant(&item.geometry) != std::mem::discriminant(&geometry) {
        return Err(invalid(words::A_CURVE_KEEPS_ITS_KIND));
    }
    item.geometry = geometry;
    Ok(())
}

/// Lasting tags kept by place through a journal's changes: a curve's tag
/// stays with it, a new curve gets a fresh one.
pub struct Tags<'a> {
    pub tags: &'a mut Vec<u64>,
    pub mint: &'a mut dyn FnMut() -> u64,
}

impl Journal for Tags<'_> {
    fn change(&mut self, c: Change) {
        match c {
            Change::Removed(i) => {
                if i < self.tags.len() {
                    self.tags.remove(i);
                }
            }
            Change::Added => self.tags.push((self.mint)()),
            Change::Replaced(kept) => {
                let old = std::mem::take(self.tags);
                *self.tags = kept
                    .into_iter()
                    .map(|k| match k.and_then(|k| old.get(k)) {
                        Some(t) => *t,
                        None => (self.mint)(),
                    })
                    .collect();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: i32, a: [f64; 2], b: [f64; 2]) -> GeometryItem {
        GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start: a, end: b },
            construction: false,
        }
    }

    #[test]
    fn a_3d_curves_control_points_go_where_its_poles_are_one_over_another() {
        // a bridge between two upright edges: its poles two by two, one over
        // the other, seen at the same place from straight above
        let poles = vec![
            [40.0, 0.0, 10.0],
            [40.0, 0.0, 25.0],
            [40.0, 30.0, 40.0],
            [40.0, 30.0, 25.0],
            [40.0, 30.0, 10.0],
        ];
        let curve = SpaceShape::BSpline {
            poles: poles.clone(),
            weights: vec![],
            knots: vec![0.0, 1.0],
            multiplicities: vec![5, 5],
            degree: 4,
        };
        let mut s = SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: curve.top(),
                construction: false,
            }],
            space: Some(Box::new(Space {
                geometry: vec![curve],
                ..Default::default()
            })),
            ..Default::default()
        };
        show_control_points(&mut s, GeoId(0), &mut NoJournal).unwrap();
        let space = s.space.as_deref().unwrap();
        let centres: Vec<Point3> = space
            .geometry
            .iter()
            .filter_map(|g| match g {
                SpaceShape::Circle { center, .. } => Some(*center),
                _ => None,
            })
            .collect();
        assert_eq!(centres, poles);
        // the knots at its ends, the legs between the poles
        let points: Vec<Point3> = space
            .geometry
            .iter()
            .filter_map(|g| match g {
                SpaceShape::Point { at } => Some(*at),
                _ => None,
            })
            .collect();
        assert_eq!(points, [poles[0], poles[4]]);
        let legs: Vec<(Point3, Point3)> = space
            .geometry
            .iter()
            .filter_map(|g| match g {
                SpaceShape::Line { start, end } => Some((*start, *end)),
                _ => None,
            })
            .collect();
        assert_eq!(legs[1], (poles[1], poles[2]));
    }

    #[test]
    fn a_middle_piece_trims_into_two() {
        let mut s = SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [30.0, 0.0]),
                line(1, [10.0, -5.0], [10.0, 5.0]),
                line(2, [20.0, -5.0], [20.0, 5.0]),
            ],
            ..Default::default()
        };
        trim(&mut s, GeoId(0), [15.0, 0.0], &mut NoJournal).unwrap();
        assert_eq!(s.geometry.len(), 4);
        assert_eq!(
            s.geometry[0].geometry,
            Geometry::Line {
                start: [0.0, 0.0],
                end: [10.0, 0.0]
            }
        );
        assert_eq!(
            s.geometry[3].geometry,
            Geometry::Line {
                start: [20.0, 0.0],
                end: [30.0, 0.0]
            }
        );
        let kinds: Vec<ConstraintKind> = s.constraints.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            [ConstraintKind::PointOnCurve, ConstraintKind::PointOnCurve]
        );
    }

    #[test]
    fn a_spline_splits_into_two_joined_tangent() {
        // as FreeCAD's split does: the shape kept, the pieces end to end
        let curve =
            crate::spline::by_poles(&[[0.0, 0.0], [10.0, 20.0], [30.0, -10.0], [40.0, 5.0]])
                .unwrap();
        let mut s = SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: curve.clone(),
                construction: false,
            }],
            ..Default::default()
        };
        split(&mut s, GeoId(0), [20.0, 4.0], &mut NoJournal).unwrap();
        assert_eq!(s.geometry.len(), 2);
        let end = crate::geometry::point_of(&s.geometry[0].geometry, PointPos::End);
        let start = crate::geometry::point_of(&s.geometry[1].geometry, PointPos::Start);
        assert!(crate::geometry::distance(end.unwrap(), start.unwrap()) < 1e-9);
        let whole = crate::spline::Nurbs::of(&curve).unwrap();
        for piece in &s.geometry {
            for p in crate::spline::points(&piece.geometry) {
                assert!(whole.closest(p).1 < 1e-6, "{p:?} off the curve");
            }
        }
        let kinds: Vec<ConstraintKind> = s.constraints.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, [ConstraintKind::Tangent]);
    }

    #[test]
    fn a_corner_of_construction_lines_fillets_and_chamfers_in_construction() {
        // Reference lines make no profile, their fillet and chamfer
        // neither
        let mut s = SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [20.0, 0.0]),
                line(1, [20.0, 0.0], [20.0, 15.0]),
            ],
            ..Default::default()
        };
        for g in &mut s.geometry {
            g.construction = true;
        }
        let (a, b) = (
            GeoRef {
                geo: GeoId(0),
                pos: PointPos::End,
            },
            GeoRef {
                geo: GeoId(1),
                pos: PointPos::Start,
            },
        );
        add_constraint(&mut s, ConstraintKind::Coincident, a, b);
        let mut c = s.clone();
        fillet(&mut s, a, b, 4.0, false, &mut NoJournal).unwrap();
        assert!(s.geometry[2].construction, "the arc");
        fillet(&mut c, a, b, 3.0, true, &mut NoJournal).unwrap();
        assert!(
            c.geometry[2].construction && c.geometry[3].construction,
            "the arc and the chord"
        );
    }

    #[test]
    fn a_corner_fillets_and_chamfers() {
        let mut s = SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [20.0, 0.0]),
                line(1, [20.0, 0.0], [20.0, 15.0]),
            ],
            ..Default::default()
        };
        let (a, b) = (
            GeoRef {
                geo: GeoId(0),
                pos: PointPos::End,
            },
            GeoRef {
                geo: GeoId(1),
                pos: PointPos::Start,
            },
        );
        add_constraint(&mut s, ConstraintKind::Coincident, a, b);
        let mut c = s.clone();
        fillet(&mut s, a, b, 4.0, false, &mut NoJournal).unwrap();
        assert!(matches!(s.geometry[2].geometry, Geometry::Arc { radius, .. } if radius == 4.0));
        let kinds: Vec<ConstraintKind> = s.constraints.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            [
                ConstraintKind::Tangent,
                ConstraintKind::Tangent,
                ConstraintKind::Radius
            ]
        );
        assert_eq!(s.constraints[2].value, Some(4.0), "its radius, dimensioned");
        fillet(&mut c, a, b, 3.0, true, &mut NoJournal).unwrap();
        // FreeCAD's way: the fillet's arc kept as construction, the
        // chamfer its chord
        assert!(c.geometry[2].construction);
        assert_eq!(
            c.geometry[3].geometry,
            Geometry::Line {
                start: [17.0, 0.0],
                end: [20.0, 3.0]
            }
        );
        let kinds: Vec<ConstraintKind> = c.constraints.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            [
                ConstraintKind::Tangent,
                ConstraintKind::Tangent,
                ConstraintKind::Coincident,
                ConstraintKind::Coincident
            ]
        );
    }

    /// Tags follow their curves through a delete, a trim's new piece and
    /// a restore.
    #[test]
    fn tags_follow_their_curves() {
        let mut s = SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [30.0, 0.0]),
                line(1, [10.0, -5.0], [10.0, 5.0]),
                line(2, [20.0, -5.0], [20.0, 5.0]),
            ],
            ..Default::default()
        };
        let mut tags = vec![100, 101, 102];
        let mut next = 200;
        let mut mint = || {
            next += 1;
            next
        };
        let mut journal = Tags {
            tags: &mut tags,
            mint: &mut mint,
        };
        let mut expression =
            |_: &mut SketchState, _, _| Err(Refusal::NotBuilt(cad_words::Text::verbatim("no")));
        let mut ctx = Ctx {
            journal: &mut journal,
            expression: &mut expression,
            links: Refusal::NotBuilt(cad_words::Text::verbatim("no")),
            picked: vec![],
            plane: None,
        };
        apply(
            &mut s,
            vec![
                SketchOp::DeleteGeometry { geo: GeoId(1) },
                SketchOp::AddGeometry {
                    geometry: Geometry::Point { at: [1.0, 1.0] },
                    construction: false,
                },
            ],
            &mut ctx,
        )
        .unwrap();
        assert_eq!(tags, vec![100, 102, 201]);
    }

    /// A sketch entity's geometry stays its own as curves go and come
    /// (replacing .41's texts): put down as one, its base
    /// point and box points construction points, a curve deleted before it
    /// taking nothing of its with it, in-sketch undo putting it back, its
    /// curves refused alone, Explode Entities joining them where they meet,
    /// and any of its geometry deleting it all.
    #[test]
    fn a_sketch_entitys_geometry_stays_its_own_as_curves_go_and_come() {
        let mut s = SketchState {
            geometry: vec![line(0, [0.0, 0.0], [30.0, 0.0])],
            ..Default::default()
        };
        let mut expression =
            |_: &mut SketchState, _, _| Err(Refusal::NotBuilt(cad_words::Text::verbatim("no")));
        let mut ctx = Ctx {
            journal: &mut NoJournal,
            expression: &mut expression,
            links: Refusal::NotBuilt(cad_words::Text::verbatim("no")),
            picked: vec![],
            plane: None,
        };
        let triangle = SketchOp::AddEntity {
            source: cad_protocol::sketch::EntitySource::Text {
                words: "A".into(),
                font: "IBM Plex Sans".into(),
                style: String::new(),
                height: 5.0,
            },
            local: vec![
                Geometry::Line {
                    start: [0.0, 0.0],
                    end: [5.0, 0.0],
                },
                Geometry::Line {
                    start: [5.0, 0.0],
                    end: [0.0, 5.0],
                },
                Geometry::Line {
                    start: [0.0, 5.0],
                    end: [0.0, 0.0],
                },
            ],
            bounds: [[0.0, 0.0], [5.0, 5.0]],
            at: [10.0, 10.0],
            rotation: 0.0,
            scale: 1.0,
            free_scale: false,
            copy: None,
            construction: vec![],
        };
        apply(&mut s, vec![triangle], &mut ctx).unwrap();
        let before = s.clone();
        let e = &s.entities[0];
        // the base point, the eight box points not at it, the three curves
        assert_eq!(
            (e.id, e.base, e.points.len(), e.curves.len()),
            (1, GeoId(1), 8, 3)
        );
        assert_eq!(s.geometry.len(), 13);
        assert!(s.geometry[1].construction && !s.geometry[10].construction);
        assert_eq!(
            s.geometry[e.curves[1].0 as usize].geometry,
            Geometry::Line {
                start: [15.0, 10.0],
                end: [10.0, 15.0]
            }
        );
        // the line before it deleted: everything of its moves down one
        apply(
            &mut s,
            vec![SketchOp::DeleteGeometry { geo: GeoId(0) }],
            &mut ctx,
        )
        .unwrap();
        let e = &s.entities[0];
        assert_eq!((e.base, e.curves[0]), (GeoId(0), GeoId(9)));
        // a letter alone cannot be trimmed, nor take a relation
        let refused = apply(
            &mut s,
            vec![SketchOp::Trim {
                geo: GeoId(9),
                at: [12.0, 10.0],
            }],
            &mut ctx,
        );
        assert!(
            matches!(&refused, Err(Refusal::Invalid(m)) if m.starts_with("Text1 can only be changed as a whole")),
            "{refused:?}"
        );
        // undone in the sketch: back to before
        let restore = SketchOp::Restore {
            geometry: before.geometry.clone(),
            constraints: before.constraints.clone(),
            external: None,
            space: None,
            entities: Some(before.entities.clone()),
            templates: None,
        };
        apply(&mut s, vec![restore], &mut ctx).unwrap();
        assert_eq!(s.entities, before.entities);
        // exploded: its three curves the sketch's own, joined at the corners
        let mut exploded = s.clone();
        apply(
            &mut exploded,
            vec![SketchOp::ExplodeEntity { id: 1 }],
            &mut ctx,
        )
        .unwrap();
        assert!(exploded.entities.is_empty());
        assert_eq!(exploded.geometry.len(), 4);
        assert_eq!(
            exploded
                .constraints
                .iter()
                .filter(|c| c.kind == ConstraintKind::Coincident)
                .count(),
            3
        );
        // a box point deleted deletes it all
        apply(
            &mut s,
            vec![SketchOp::DeleteGeometry { geo: GeoId(5) }],
            &mut ctx,
        )
        .unwrap();
        assert!(s.entities.is_empty());
        assert_eq!(s.geometry.len(), 1);
    }
}
