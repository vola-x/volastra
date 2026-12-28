//! The part, over the model: bodies are results, not
//! containers. Each solid feature's result holds the states of the bodies
//! it made or changed (`Body::changed_by` is the feature); the bodies at
//! any point of the timeline are those states folded along it, so a part's
//! bodies are independent branches of the dependency graph (a new-body
//! extrude depends on its sketch alone, a fillet on its body's state
//! before it) and rebuild apart, in parallel. A failed feature sets no
//! state: its body stays as it was before it (skipped, never stale).
//!
//! Which state each feature builds on follows from the timeline's order
//! ([`rechain`]): after an insert above others, a delete or a move, every
//! feature on a body builds on the state the body has just before it.

use crate::doc::Doc;
use cad_core::ids::ObjectName;
use cad_features::{Body, Built, Feature};
use cad_model::{Document, Model, ObjectId};
use cad_topo::Kind;
use std::collections::BTreeMap;

/// The part's bodies at one point of the timeline, in the order they were
/// first made, borrowed from the results.
#[derive(Clone, Debug, Default)]
pub struct PartBodies<'a>(pub Vec<&'a Body>);

impl<'a> PartBodies<'a> {
    pub fn iter(&self) -> impl Iterator<Item = &'a Body> + '_ {
        self.0.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, id: ObjectId) -> Option<&'a Body> {
        self.0.iter().copied().find(|b| b.id == id)
    }

    /// Which body element `index` of `kind` of all of them as one (a
    /// compound of them in order) is on, and its index on that body.
    pub fn locate(&self, kind: Kind, index: u32) -> Option<(&'a Body, u32)> {
        let mut at = index;
        for b in &self.0 {
            let n = b.shape.elements(kind).len() as u32;
            if at >= 1 && at <= n {
                return Some((b, at));
            }
            at = at.checked_sub(n)?;
        }
        None
    }

    /// Where element `index` of `kind` of `body` is among all of them.
    pub fn index_in_all(&self, body: ObjectId, kind: Kind, index: u32) -> Option<u32> {
        let mut before = 0;
        for b in &self.0 {
            if b.id == body {
                return Some(before + index);
            }
            before += b.shape.elements(kind).len() as u32;
        }
        None
    }
}

/// A body's lasting id as the protocol names it (`Body::id`): the name of
/// the feature that made it; a body a feature made beside its own (a
/// mirror's image apart, a pattern's or Move/Copy's copy) that feature's
/// name and its id's own part (`cad_features::made_body`).
pub fn body_id_name(doc: &Document<Feature>, id: ObjectId) -> ObjectName {
    let name = |i: ObjectId| doc.get(i).map_or_else(String::new, |o| o.name.clone());
    // a body the Base keeps: the name its row holds, as it was
    if let Some(r) = crate::base::row_of(doc, id) {
        return ObjectName(r.name.clone());
    }
    // a body an Import made: the name its table gives it, as the kernel
    // names an Import's body objects
    if id.0 & cad_features::MADE != 0 {
        let maker = cad_features::maker_of(id);
        if let Some(Feature::Import(x)) = doc.get(maker).map(|o| &o.data)
            && let Some(b) = x.body_of(maker, id)
            && !b.name.is_empty()
        {
            return ObjectName(b.name.clone());
        }
    }
    if id.0 & cad_features::MADE == 0 {
        return ObjectName(name(id));
    }
    // every body a pattern made, as one entry of a body box: the pattern's
    // name
    if let Some(pattern) = cad_features::made_by_of(id) {
        return ObjectName(name(pattern));
    }
    ObjectName(format!(
        "{}#{:08x}",
        name(cad_features::maker_of(id)),
        id.0 & 0xffff_ffff
    ))
}

/// A body's state as the protocol names it (`Body::name`): the feature
/// that last changed it; where that feature changed more of `all` than
/// this one (a mirror merged into two bodies, made two images), with the
/// body's id beside it, so each body's state has a name of its own.
pub fn body_name<'b>(
    doc: &Document<Feature>,
    all: impl IntoIterator<Item = &'b Body>,
    b: &Body,
) -> ObjectName {
    let shared = || {
        all.into_iter()
            .filter(|x| x.changed_by == b.changed_by)
            .take(2)
            .count()
            > 1
    };
    state_name(doc, b, shared)
}

/// Every body's [`body_name`] at once, in order: what a request naming
/// bodies looks them up by. Each feature's bodies counted once, so a part
/// of hundreds of bodies is named in one pass, not one pass a body.
pub fn body_names(doc: &Document<Feature>, all: &PartBodies<'_>) -> Vec<ObjectName> {
    let mut changed: std::collections::HashMap<ObjectId, usize> = Default::default();
    for b in all.iter() {
        *changed.entry(b.changed_by).or_default() += 1;
    }
    all.iter()
        .map(|b| state_name(doc, b, || changed[&b.changed_by] > 1))
        .collect()
}

fn state_name(doc: &Document<Feature>, b: &Body, shared: impl FnOnce() -> bool) -> ObjectName {
    // a body as the Base keeps it: its own name, as an Import's body's
    // (its id and its state one)
    if crate::base::kept_row(doc, b).is_some() {
        return body_id_name(doc, b.id);
    }
    // a body an Import made, as it made it: its own name, as the kernel
    // names a body object of an Import (its id and its name one)
    if b.id.0 & cad_features::MADE != 0
        && cad_features::maker_of(b.id) == b.changed_by
        && matches!(
            doc.get(b.changed_by).map(|o| &o.data),
            Some(Feature::Import(_))
        )
    {
        return body_id_name(doc, b.id);
    }
    let state = doc
        .get(b.changed_by)
        .map_or_else(String::new, |o| o.name.clone());
    if shared() {
        ObjectName(format!("{state}:{}", body_id_name(doc, b.id).as_str()))
    } else {
        ObjectName(state)
    }
}

/// Where along the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Upto {
    /// At the rollback bar.
    Bar,
    /// Just before this object.
    Before(ObjectId),
    /// Through this object.
    Through(ObjectId),
}

/// The bodies at `upto`, folded along the built timeline.
pub fn bodies(d: &Doc, upto: Upto) -> PartBodies<'_> {
    fold(&d.model.doc, &d.results.built, upto)
}

/// The same of any state of a document and its results (a save's
/// snapshot on another thread): the feature library's fold, a join's
/// result the whole part after it (`cad_features::fold`).
pub fn fold<'a>(
    doc: &Document<Feature>,
    built: &'a BTreeMap<ObjectId, cad_model::Built<Built>>,
    upto: Upto,
) -> PartBodies<'a> {
    let line = doc.built();
    let end = match upto {
        Upto::Bar => line.len(),
        Upto::Before(id) => line.iter().position(|&o| o == id).unwrap_or(line.len()),
        Upto::Through(id) => line
            .iter()
            .position(|&o| o == id)
            .map_or(line.len(), |i| i + 1),
    };
    let result = |f: ObjectId| {
        built
            .get(&f)
            .and_then(|b| b.result.as_ref().ok())
            .map(|b| &**b)
    };
    PartBodies(cad_features::fold(doc, &line[..end], &result))
}

/// The body a feature changes or makes, by its data alone: an extrude
/// makes its own (its id), a fillet changes the one its edges are on; a
/// join reads them all (none).
pub fn body_of(id: ObjectId, f: &Feature) -> Option<ObjectId> {
    f.body_of(id)
}

/// Every feature builds on what is there just before it in the timeline:
/// a dress-up's `base` the last feature before it that made or changed its
/// body (a join changes every body), a join's `bases` the last join before
/// it and every solid feature since (`cad_features::join_bases`). None
/// there for a dress-up: left, and it fails on its own. Recorded in the
/// open step; what changed, by id.
pub fn rechain(m: &mut Model<Feature>) -> Vec<ObjectId> {
    let order: Vec<ObjectId> = m.doc.order().to_vec();
    let mut last: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    let mut last_join: Option<ObjectId> = None;
    let mut moves: Vec<(ObjectId, Vec<ObjectId>)> = vec![];
    // a draft about a face of another body: what left that body there
    let mut neutrals: Vec<(ObjectId, Option<ObjectId>)> = vec![];
    for (at, &id) in order.iter().enumerate() {
        let Some(o) = m.doc.get(id) else {
            continue;
        };
        if o.data.is_join() {
            let want = cad_features::join_bases(&m.doc, &order, at);
            // a part saved while planes and the like were among them keeps
            // them until something else moves: taken out, all of it would
            // be built again for the same bodies
            let had: Vec<ObjectId> = o
                .data
                .bases()
                .into_iter()
                .filter(|b| {
                    let datum = m.doc.get(*b).is_some_and(|o| o.data.is_datum());
                    !(datum && order[..at].contains(b))
                })
                .collect();
            if had != want && !want.is_empty() {
                moves.push((id, want));
            }
            // a join changes (or may change) every body there
            for v in last.values_mut() {
                *v = id;
            }
            last.insert(id, id);
            last_join = Some(id);
            continue;
        }
        // an Import makes many bodies: each is its own after it
        if let Feature::Import(x) = &o.data {
            for b in &x.bodies {
                last.insert(cad_features::import_body(id.0, b.serial), id);
            }
            continue;
        }
        // the Base keeps many: each is its own after it
        if let Feature::Base(x) = &o.data {
            for r in &x.rows {
                last.insert(r.body, id);
            }
            continue;
        }
        if let Feature::Draft(x) = &o.data {
            let want = x
                .neutral_body()
                .and_then(|b| last.get(&b).copied().or(last_join));
            if want != x.neutral_base {
                neutrals.push((id, want));
            }
        }
        let Some(body) = body_of(id, &o.data) else {
            continue;
        };
        // a body a feature made beside its own (a piece of one it took
        // apart; a copy) is its maker's until a dress-up
        // changes it
        let made = || last.get(&cad_features::maker_of(body));
        if o.data.is_dressup()
            && let Some(&want) = last.get(&body).or_else(made)
            && o.data.bases() != vec![want]
        {
            moves.push((id, vec![want]));
        }
        last.insert(body, id);
    }
    let sketches = crate::sketch_model::rebase(m);
    let datums = crate::refgeom::rebase(m);
    for (id, want) in &neutrals {
        let _ = m.set(*id, |o| {
            if let Feature::Draft(x) = &mut o.data {
                x.neutral_base = *want;
            }
        });
    }
    for (id, bases) in &moves {
        let _ = m.set(*id, |o| match &mut o.data {
            // a join of several bodies' edges
            Feature::Fillet(x) if !x.bases.is_empty() => {
                x.bases = bases.clone();
                x.base = bases[bases.len() - 1];
            }
            Feature::Chamfer(x) if !x.bases.is_empty() => {
                x.bases = bases.clone();
                x.base = bases[bases.len() - 1];
            }
            f @ (Feature::Fillet(_)
            | Feature::Chamfer(_)
            | Feature::Shell(_)
            | Feature::Draft(_)
            | Feature::EdgeFlange(_)
            | Feature::Hem(_)
            | Feature::BreakCorner(_)
            | Feature::CornerRelief(_)
            | Feature::BendNotch(_)
            | Feature::ClosedCorner(_)) => f.set_base(bases[0]),
            Feature::Extrude(e) => e.bases = bases.clone(),
            Feature::Revolve(r) => r.bases = bases.clone(),
            Feature::Combine(c) => c.bases = bases.clone(),
            Feature::Mirror(x) => x.bases = bases.clone(),
            Feature::Hole(h) => h.bases = bases.clone(),
            Feature::LinearPattern(p) => p.bases = bases.clone(),
            Feature::CircularPattern(p) => p.bases = bases.clone(),
            Feature::DeleteBody(x) => x.bases = bases.clone(),
            Feature::MoveBodies(x) => x.bases = bases.clone(),
            Feature::Scale(x) => x.bases = bases.clone(),
            Feature::Loft(x) => x.bases = bases.clone(),
            Feature::Sweep(x) => x.bases = bases.clone(),
            Feature::Boundary(x) => x.bases = bases.clone(),
            Feature::Fill(x) => x.bases = bases.clone(),
            Feature::Knit(x) => x.bases = bases.clone(),
            f @ (Feature::Cut(_)
            | Feature::Thicken(_)
            | Feature::OffsetSurface(_)
            | Feature::DeleteFace(_)
            | Feature::ExtendSurface(_)
            | Feature::RepairSurface(_)
            | Feature::SplitSurface(_)) => {
                crate::surfaceops::set_bases(f, bases);
            }
            Feature::Bridge(b) => b.bases = bases.clone(),
            Feature::NormalCut(x) => x.bases = bases.clone(),
            Feature::SketchedBend(x) => x.bases = bases.clone(),
            Feature::Jog(x) => x.bases = bases.clone(),
            Feature::Tab(x) => x.bases = bases.clone(),
            // a body of its own, on nothing but its sketch
            Feature::BaseFlange(_) => {}
            Feature::Sketch(_)
            | Feature::Datum(_)
            | Feature::Import(_)
            | Feature::Base(_)
            | Feature::ProjectedCurve(_)
            | Feature::Component(_)
            | Feature::Mate(_)
            | Feature::ComponentPattern(_) => {}
        });
    }
    moves
        .into_iter()
        .map(|(id, _)| id)
        .chain(neutrals.into_iter().map(|(id, _)| id))
        .chain(sketches)
        .chain(datums)
        .collect()
}

/// The sketches a feature absorbed (shown under its row): an extrude's
/// profile, a hole's sketch of its places, a loft's profiles and guides, a
/// sweep's profile and path (the kernel's `tree._sketches_of`: every
/// sketch it is made of, not one it only takes a place or a line from);
/// the first feature in the timeline that uses it.
pub fn absorbed(d: &Doc) -> BTreeMap<ObjectId, ObjectId> {
    absorbed_in(&d.model.doc)
}

/// [`absorbed`] of a document as it is in an open step.
pub fn absorbed_in(doc: &Document<Feature>) -> BTreeMap<ObjectId, ObjectId> {
    // a profile deleted from under its feature is no child of it: the feature fails, saying so; nor are Free
    // mode's Curves, a row of their own whatever takes them, a feature
    // Edit put back too
    let curves = crate::free::curves_of(doc).filter(|_| crate::free::is_free(doc));
    // nor is a sketch used from another part, which stays with the
    // part's other imports whatever takes it
    let there = |p: ObjectId| {
        doc.get(p).is_some_and(|o| !crate::interface::is_copy(o)) && Some(p) != curves
    };
    let mut out = BTreeMap::new();
    for id in doc.order() {
        let sketches: Vec<ObjectId> = match doc.get(*id).map(|o| &o.data) {
            Some(Feature::Extrude(e)) => e.profile.sketches(),
            Some(Feature::Revolve(r)) => r.profile.sketches(),
            Some(Feature::Hole(cad_features::Hole { at, .. })) => at.sketch().into_iter().collect(),
            Some(Feature::Loft(l)) => l.sketches(),
            Some(Feature::Sweep(s)) => s.sketches(),
            Some(f) => crate::surfaces::sketches(f)
                .unwrap_or_else(|| crate::surfaceops::absorbs(f).into_iter().collect()),
            None => vec![],
        };
        for s in sketches.into_iter().filter(|s| there(*s)) {
            out.entry(s).or_insert(*id);
        }
    }
    out
}

/// Each sketch an edit started or stopped using since `before` (an
/// [`absorbed_in`] taken before it) hidden or shown: hidden once a feature
/// uses it, shown when none does. A loft's guide picked while it is edited
/// is used up as its profiles were when it was made; a profile changed for
/// another frees the old one.
pub fn show_unused(
    m: &mut Model<Feature>,
    before: &BTreeMap<ObjectId, ObjectId>,
) -> Result<(), cad_protocol::RpcError> {
    let after = absorbed_in(&m.doc);
    let freed = before.keys().filter(|s| !after.contains_key(s));
    let taken = after.keys().filter(|s| !before.contains_key(s));
    let changed: Vec<(ObjectId, bool)> = freed
        .map(|s| (*s, true))
        .chain(taken.map(|s| (*s, false)))
        .collect();
    for (sketch, show) in changed {
        if m.doc.get(sketch).is_some_and(|o| o.visible != show) {
            m.set(sketch, |o| o.visible = show)
                .map_err(|e| crate::refuse(e.text()))?;
        }
    }
    Ok(())
}

/// The rows a feature is built from or placed on (`Feature::uses`), as
/// rows (a sketch it absorbed is part of its own row): a sketch it shares
/// with another, and the feature that made the body it changes, never the
/// one that changed it last (moved past it, it builds where it lands).
pub fn uses(d: &Doc, id: ObjectId, under: &BTreeMap<ObjectId, ObjectId>) -> Vec<ObjectId> {
    // a body a feature made beside its own (an Import's, a copy) is its
    // maker's row
    let row = |x: ObjectId| {
        // a body the Base keeps is the Base's row
        if let Some((base, b)) = crate::base::base_of(&d.model.doc)
            && b.row_of(x).is_some()
        {
            return base;
        }
        let x = cad_features::maker_of(x);
        under.get(&x).copied().unwrap_or(x)
    };
    let Some(o) = d.model.doc.get(id) else {
        return vec![];
    };
    let mut out = vec![];
    match &o.data {
        Feature::Extrude(cad_features::Extrude { profile, .. })
        | Feature::Revolve(cad_features::Revolve { profile, .. }) => match profile {
            cad_features::Profile::Face {
                face: cad_features::Pick::Element { target },
            } => out.push(row(target.body)),
            p => {
                // a sketch's, or every sketch's and body's its curves are of
                let bodies = match p {
                    cad_features::Profile::Curves { rows, .. } => rows
                        .iter()
                        .filter_map(|m| match &m.curve {
                            cad_features::Pick::Element { target } => Some(target.body),
                            _ => None,
                        })
                        .collect(),
                    _ => vec![],
                };
                for r in p.sketches().into_iter().chain(bodies).map(row) {
                    if r != id && !out.contains(&r) {
                        out.push(r);
                    }
                }
            }
        },
        // each body its edges are on
        Feature::Fillet(cad_features::Fillet { edges, .. })
        | Feature::Chamfer(cad_features::Chamfer { edges, .. }) => {
            for r in edges.iter().map(|e| row(e.body)) {
                if !out.contains(&r) {
                    out.push(r);
                }
            }
        }
        Feature::Shell(x) => {
            if let Some(b) = x.faces.first() {
                out.push(row(b.body));
            }
        }
        Feature::Draft(x) => {
            if let Some(b) = x.faces.first() {
                out.push(row(b.body));
            }
            if let Some(s) = x.neutral.links() {
                out.push(row(s));
            }
        }
        Feature::Combine(c) => {
            for b in std::iter::once(&c.main).chain(&c.bodies) {
                if let cad_features::Pick::Body { body } = b {
                    out.push(row(*body));
                }
            }
        }
        Feature::Hole(h) => match &h.at {
            cad_features::HoleAt::Sketch { sketch } => {
                if row(*sketch) != id {
                    out.push(row(*sketch));
                }
            }
            // its own sketch is its row's: the face that sketch is on
            cad_features::HoleAt::Positions { sketch } => {
                if let Some(Feature::Sketch(s)) = d.model.doc.get(*sketch).map(|o| &o.data)
                    && let Some(on) = &s.on
                {
                    out.push(row(on.face.body));
                }
            }
            cad_features::HoleAt::Face { face, .. } => out.push(row(face.body)),
        },
        Feature::LinearPattern(cad_features::LinearPattern { of, .. })
        | Feature::CircularPattern(cad_features::CircularPattern { of, .. }) => {
            let picks: Vec<&cad_features::Pick> = match &o.data {
                Feature::LinearPattern(p) => std::iter::once(&p.first.direction)
                    .chain(p.second.as_ref().map(|x| &x.direction))
                    .collect(),
                Feature::CircularPattern(p) => vec![&p.axis],
                _ => vec![],
            };
            for p in picks {
                if let Some(s) = p.links() {
                    out.push(row(s));
                }
            }
            match of {
                cad_features::MirrorOf::Bodies { bodies } => {
                    for b in bodies {
                        if let cad_features::Pick::Body { body } = b {
                            out.push(row(*body));
                        }
                    }
                }
                cad_features::MirrorOf::Features { features } => {
                    out.extend(features.iter().map(|f| row(*f)));
                }
            }
        }
        Feature::DeleteBody(x) => out.extend(x.bodies.iter().map(|b| row(*b))),
        Feature::Scale(x) => {
            for b in &x.bodies {
                if let cad_features::Pick::Body { body } = b {
                    out.push(row(*body));
                }
            }
            if let cad_features::ScaleAbout::Point { point } = &x.about
                && let Some(s) = point.links()
            {
                out.push(row(s));
            }
        }
        Feature::MoveBodies(x) => {
            for b in &x.bodies {
                if let cad_features::Pick::Body { body } = b {
                    out.push(row(*body));
                }
            }
            for p in x.motion.picks() {
                if let Some(s) = p.links() {
                    out.push(row(s));
                }
            }
        }
        Feature::Mirror(m) => {
            if let cad_features::MirrorOf::Bodies { bodies } = &m.of {
                for b in bodies {
                    if let cad_features::Pick::Body { body } = b {
                        out.push(row(*body));
                    }
                }
            }
        }
        Feature::Datum(x) => out.extend(crate::refgeom::uses(x).into_iter().map(row)),
        // its profiles' sketches and faces' bodies, its guides' or path's
        // sketches and edges' bodies
        Feature::Loft(_) | Feature::Sweep(_) => {
            let (profiles, picks): (Vec<&cad_features::Profile>, &[cad_features::Pick]) =
                match &o.data {
                    Feature::Loft(l) => (l.profiles.iter().collect(), &l.guides),
                    Feature::Sweep(s) => (vec![&s.profile], &s.path),
                    _ => (vec![], &[]),
                };
            for p in profiles {
                match p {
                    cad_features::Profile::Face {
                        face: cad_features::Pick::Element { target },
                    } => out.push(row(target.body)),
                    p => {
                        if let Some(s) = p.sketch()
                            && row(s) != id
                        {
                            out.push(row(s));
                        }
                    }
                }
            }
            for p in picks {
                match p {
                    cad_features::Pick::Element { target } => out.push(row(target.body)),
                    p => {
                        if let Some(s) = p.links()
                            && row(s) != id
                        {
                            out.push(row(s));
                        }
                    }
                }
            }
        }
        f @ (Feature::Cut(_)
        | Feature::Thicken(_)
        | Feature::OffsetSurface(_)
        | Feature::DeleteFace(_)
        | Feature::ExtendSurface(_)
        | Feature::RepairSurface(_)
        | Feature::SplitSurface(_)) => out.extend(crate::surfaceops::uses(f, &row)),
        Feature::BaseFlange(x) => out.extend(x.profile.sketch().map(row)),
        Feature::EdgeFlange(x) => out.extend(x.edges.first().map(|t| row(t.body))),
        Feature::Hem(x) => out.extend(x.edges.first().map(|t| row(t.body))),
        Feature::NormalCut(x) => out.extend(x.profile.sketch().map(row)),
        Feature::BreakCorner(x) => out.extend(x.edges.first().map(|t| row(t.body))),
        Feature::CornerRelief(x) => out.extend(x.corners.first().map(|t| row(t.body))),
        Feature::BendNotch(x) => out.extend(x.bends.first().map(|t| row(t.body))),
        Feature::SketchedBend(x) => out.extend(x.profile.sketch().map(row)),
        Feature::Jog(x) => out.extend(x.profile.sketch().map(row)),
        Feature::Tab(x) => out.extend(x.profile.sketch().map(row)),
        Feature::ClosedCorner(x) => out.extend(x.faces.first().map(|t| row(t.body))),
        Feature::Sketch(_)
        | Feature::Import(_)
        | Feature::Base(_)
        | Feature::Component(_)
        | Feature::Mate(_)
        | Feature::ComponentPattern(_) => {}
        // its picks' bodies and sketches, the bodies it knits
        f @ (Feature::Boundary(_)
        | Feature::Fill(_)
        | Feature::Knit(_)
        | Feature::Bridge(_)
        | Feature::ProjectedCurve(_)) => {
            if let Some((bodies, others)) = crate::surfaces::uses(f) {
                out.extend(bodies.into_iter().map(row));
                out.extend(others.into_iter().map(row).filter(|r| *r != id));
            }
        }
    }
    out.retain(|x| *x != id && d.model.doc.get(*x).is_some());
    out.dedup();
    out
}
