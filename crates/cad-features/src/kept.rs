//! What a feature came to, kept where nothing it reads has changed.
//!
//! A feature is out of date when anything it links to was built again, and a
//! join links to the whole part before it: so an edit built every feature
//! after it again, though most of them read bodies the edit never reached and
//! came to what they were, body for body. Changing one dimension of the
//! boat's Interior built 93 features again, 87 of them for nothing.
//!
//! A build is a function of its feature's fields, of the sketches, planes and
//! curves it uses, and of the bodies it reads. Which bodies those can be is
//! known before it builds: one its fields name (every pick names the body it
//! is on, [`Target::body`], and is found on that body alone), and, for a
//! feature that adds to or cuts what it touches, one whose box meets its
//! tool's. Where each of those is the very shape it was, by address, the
//! feature comes to what it was: its own bodies are kept as they are, and
//! those it only passes on are taken as they are now.
//!
//! A feature that does something to each of several bodies, a Cut, a mirror of
//! bodies, an extrude or a pattern that cuts, is kept body by body ([`Again`],
//! [`slices`]): what it made of a body is of that body and its tool alone, so
//! an edit of one frame of a boat cuts that frame again and not the others.
//!
//! What was built again and came to the same is told by its bytes and given the
//! shapes it had ([`settled`]), so that the features after it see no change.
//!
//! What cannot be told so is built, a new kind of feature too until [`meets`]
//! says of it which bodies it reads. In doubt a body counts as read: a feature
//! built for nothing costs its time, one kept wrongly would be a wrong part.
//! The proof is `cad-engine`'s example `edit_costs`: the same edits with
//! results kept and with none kept (`afresh`) leave the same, line for line.

use crate::bodies::{
    Bodies, Body, CutBody, boxes_meet, grown_box, made_body, made_by_of, maker_of,
};
use crate::mirror::MirrorOf;
use crate::surfaceops::ThickenResult;
use crate::{Built, End, Feature, Operation};
use cad_model::{Data, Document, Inputs, Object, ObjectId, Was};
use cad_topo::NamedShape;
use std::collections::HashSet;
use std::sync::Arc;

/// Whether two bodies are one, as every feature after them reads them.
fn same_body(a: &Body, b: &Body) -> bool {
    a.id == b.id
        && a.changed_by == b.changed_by
        && a.from == b.from
        && a.shape.shares(&b.shape)
        && match (&a.sheet, &b.sheet) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
}

/// Whether two results are one, as a feature that uses them reads them: the
/// same by address, or a sketch's of the same wires by address, solved and
/// placed the same.
fn same_result(a: &Arc<Built>, b: &Arc<Built>) -> bool {
    if Arc::ptr_eq(a, b) {
        return true;
    }
    match (&**a, &**b) {
        (
            Built::Sketch {
                wires: Some(a),
                placed: x,
            },
            Built::Sketch {
                wires: Some(b),
                placed: y,
            },
        ) => a.shares(b) && x == y,
        _ => false,
    }
}

/// Whether what `id` gives is what it gave: the same result, of an object of
/// the same fields (a feature reads a sketch's own too: a construction line
/// it turns about is in none of the sketch's wires).
fn same_input(
    doc: &Document<Feature>,
    inputs: &Inputs<'_, Built>,
    was: &Was<'_, Feature, Built>,
    id: ObjectId,
) -> bool {
    let gives = match (inputs.of(id), was.inputs.of(id)) {
        (Some(a), Some(b)) => same_result(a, b),
        (None, None) => true,
        _ => false,
    };
    gives
        && inputs.suppressed(id) == was.inputs.suppressed(id)
        && inputs.failure(id).is_some() == was.inputs.failure(id).is_some()
        && same_fields(doc, was.doc, id)
}

fn same_fields(doc: &Document<Feature>, was: &Document<Feature>, id: ObjectId) -> bool {
    match (doc.get(id), was.get(id)) {
        (Some(a), Some(b)) => a.content_hash() == b.content_hash(),
        (None, None) => true,
        _ => false,
    }
}

/// Whether feature `id`, which a pattern or a mirror copies, is to it what it
/// was: its fields, those of what it copies itself, what it added or cut, and
/// which bodies it changed.
fn same_source(
    doc: &Document<Feature>,
    inputs: &Inputs<'_, Built>,
    was: &Was<'_, Feature, Built>,
    id: ObjectId,
) -> bool {
    fn fields(doc: &Document<Feature>, was: &Document<Feature>, id: ObjectId, deep: usize) -> bool {
        deep < 64
            && same_fields(doc, was, id)
            && doc
                .get(id)
                .map_or(&[][..], |o| copies(&o.data))
                .iter()
                .all(|f| fields(doc, was, *f, deep + 1))
    }
    let (Some(a), Some(b)) = (inputs.built(id), was.inputs.built(id)) else {
        return false;
    };
    let (Some(ta), Some(tb)) = (crate::copied_of(a), crate::copied_of(b)) else {
        return false;
    };
    let changed = |x: &Built| -> Vec<ObjectId> {
        x.bodies()
            .into_iter()
            .flat_map(Bodies::iter)
            .filter(|b| b.changed_by == id)
            .map(|b| b.id)
            .collect()
    };
    ta.shares(tb) && changed(a) == changed(b) && fields(doc, was.doc, id, 0)
}

/// The features a pattern or a mirror copies.
fn copies(f: &Feature) -> &[ObjectId] {
    let of = match f {
        Feature::Mirror(m) => &m.of,
        Feature::LinearPattern(p) => &p.of,
        Feature::CircularPattern(p) => &p.of,
        _ => return &[],
    };
    match of {
        MirrorOf::Features { features } => features,
        MirrorOf::Bodies { .. } => &[],
    }
}

/// Whether a feature reads bodies its fields do not name: none where that
/// cannot be told before it builds, else whether it also reads those its tool
/// meets (what it adds merges into them, what it cuts is cut from them).
fn meets(f: &Feature) -> Option<bool> {
    // as far as the part goes: every body says how far that is
    let far = |e: &End| matches!(e, End::ThroughAll { .. } | End::UpToNext { .. });
    // `Auto` looks for material where it starts
    let joins = |operation: Operation, merge: bool, surface: bool| match operation {
        Operation::Auto => None,
        Operation::Cut => Some(true),
        _ => Some(merge && !surface),
    };
    match f {
        Feature::Extrude(x) => {
            if x.flip || far(&x.end) || x.second.as_ref().is_some_and(far) {
                return None;
            }
            joins(x.operation, x.merge, x.surface)
        }
        Feature::Revolve(r) => joins(r.operation, r.merge, r.surface),
        Feature::Loft(l) => joins(l.operation, l.merge, l.surface),
        Feature::Sweep(s) => joins(s.operation, s.merge, s.surface),
        Feature::Thicken(t) => Some(t.result != ThickenResult::NewBody),
        Feature::Mirror(_) | Feature::LinearPattern(_) | Feature::CircularPattern(_) => {
            Some(!copies(f).is_empty())
        }
        // of no bodies it takes every one its tool cuts in two
        Feature::Cut(c) => (!c.bodies.is_empty()).then_some(false),
        Feature::Fillet(_)
        | Feature::Chamfer(_)
        | Feature::Shell(_)
        | Feature::Draft(_)
        | Feature::DeleteFace(_)
        | Feature::ExtendSurface(_)
        | Feature::RepairSurface(_)
        | Feature::SplitSurface(_)
        | Feature::OffsetSurface(_)
        | Feature::Fill(_)
        | Feature::Boundary(_)
        | Feature::Combine(_)
        | Feature::Knit(_)
        | Feature::DeleteBody(_)
        | Feature::MoveBodies(_)
        | Feature::Scale(_)
        | Feature::BreakCorner(_)
        | Feature::CornerRelief(_)
        | Feature::BendNotch(_) => Some(false),
        _ => None,
    }
}

/// Every number in a feature's fields, but in the lists of what it builds on
/// and what it is limited to: whatever its fields name, a body, a sketch, a
/// plane, is among them. One that is something else, a count, only makes what
/// has its id count as read.
///
/// `but`: a field left out, whose bodies are told of one by one.
fn numbers(object: &Object<Feature>, but: Option<&str>) -> Option<HashSet<ObjectId>> {
    use serde_json::Value;
    fn walk(v: &Value, out: &mut HashSet<ObjectId>) {
        match v {
            Value::Number(n) => out.extend(n.as_u64().map(ObjectId)),
            Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
            Value::Object(o) => o.iter().for_each(|(_, v)| walk(v, out)),
            _ => {}
        }
    }
    let mut fields = serde_json::to_value(&object.data).ok()?;
    let fields = fields.as_object_mut()?;
    for not in ["bases", "only", "apart"].into_iter().chain(but) {
        fields.remove(not);
    }
    let mut out = HashSet::new();
    fields.values().for_each(|v| walk(v, &mut out));
    Some(out)
}

/// The bodies of `ids` that `numbers` name, each itself or as one of those a
/// pattern made.
fn named(numbers: &HashSet<ObjectId>, ids: &[ObjectId]) -> HashSet<ObjectId> {
    let makers: HashSet<ObjectId> = numbers.iter().filter_map(|n| made_by_of(*n)).collect();
    ids.iter()
        .copied()
        .filter(|id| numbers.contains(id) || makers.contains(&maker_of(*id)))
        .collect()
}

/// Whether an object leaves bodies for those after it to build on. One that
/// does not, a sketch, a plane, a curve, may be among what a feature builds on
/// all the same, to say where it stands in the timeline.
fn leaves_bodies(f: &Feature) -> bool {
    !matches!(
        f,
        Feature::Sketch(_) | Feature::Datum(_) | Feature::ProjectedCurve(_) | Feature::Bridge(_)
    )
}

/// The bodies before a feature, as they were when it was last built and as
/// they are.
struct Before {
    then: Bodies,
    now: Bodies,
    /// The bodies its fields name, and those its picks were last found on.
    read: HashSet<ObjectId>,
}

impl Before {
    /// Those that are not what they were.
    fn differ(&self) -> impl Iterator<Item = (&Body, &Body)> {
        self.then
            .iter()
            .zip(self.now.iter())
            .filter(|(a, b)| !same_body(a, b))
    }

    /// Whether every body it surely takes from, those it names and those it
    /// changed or took (`after`, the bodies it left), is what it was.
    fn takes_the_same(&self, object: &Object<Feature>, after: &Bodies) -> bool {
        self.differ().all(|(b, _)| {
            object.data.apart().contains(&b.id)
                || (!self.read.contains(&b.id)
                    && after.get(b.id).is_some_and(|a| a.changed_by != object.id))
        })
    }
}

/// What `object` was built on, where all but the bodies is as it was: its
/// sketches, its planes, its curves, what it copies. None where something of
/// those has changed, or the bodies are not the same ones in the same order
/// (where a body stands goes by it), or this cannot be told.
fn before(
    doc: &Document<Feature>,
    object: &Object<Feature>,
    inputs: &Inputs<'_, Built>,
    was: &Was<'_, Feature, Built>,
) -> Option<Before> {
    let Built::Solid { refs, .. } = &**was.result else {
        return None;
    };
    // an Import reads its file, the Base its table
    if matches!(object.data, Feature::Import(_) | Feature::Base(_)) {
        return None;
    }
    let bases = object.data.bases();
    let sources = copies(&object.data);
    let links = object.data.links();
    let numbers = numbers(object, None)?;
    // what it builds on for its bodies is told of body by body, below; and
    // what is there only for its place in the timeline it does not read
    let whole = |l: &ObjectId| {
        !sources.contains(l)
            && (!bases.contains(l)
                || (numbers.contains(l) && doc.get(*l).is_none_or(|o| !leaves_bodies(&o.data))))
    };
    if !links
        .iter()
        .filter(|l| whole(l))
        .all(|l| same_input(doc, inputs, was, *l))
        || !sources.iter().all(|f| same_source(doc, inputs, was, *f))
    {
        return None;
    }
    let bodies = |doc: &Document<Feature>, inputs: &Inputs<'_, Built>| -> Option<Bodies> {
        match object.data.is_join() {
            true => crate::joined_bodies(doc, &bases, inputs).ok(),
            false => crate::base_bodies(bases.last().copied(), inputs).ok(),
        }
    };
    let (then, now) = (bodies(was.doc, &was.inputs)?, bodies(doc, inputs)?);
    if then.len() != now.len() || then.iter().zip(now.iter()).any(|(a, b)| a.id != b.id) {
        return None;
    }
    let ids: Vec<ObjectId> = now.iter().map(|b| b.id).collect();
    // where its last build found each pick, which this one reads it as
    let found = refs
        .iter()
        .flat_map(|(made, found)| [made.body, found.body]);
    let mut read = named(&numbers, &ids);
    read.extend(found);
    Some(Before { then, now, read })
}

/// What a feature that does something to each of several bodies made of each
/// when it was last built, where all else it reads is what it was: its fields,
/// its sketches, its planes, what it copies. What it made of a body then is
/// what it makes of it now where the body is the very shape it was, whatever
/// the others are.
#[derive(Debug)]
pub struct Again {
    feature: ObjectId,
    then: Bodies,
    after: Bodies,
    tool: Option<NamedShape>,
}

impl Again {
    /// The field of the bodies `f` does something to each on its own, where
    /// it names them (`Some("")`: it does to those its tool meets); none where
    /// it is not such a feature, or something else of the bodies is in what it
    /// does to one.
    fn each(f: &Feature) -> Option<&'static str> {
        // its tool is trimmed by the bodies in its way: it is of them too
        let next = |e: &End| matches!(e, End::UpToNext { .. });
        let cuts = match f {
            Feature::Extrude(x) => {
                x.operation == Operation::Cut
                    && !next(&x.end)
                    && !x.second.as_ref().is_some_and(next)
            }
            Feature::Revolve(r) => r.operation == Operation::Cut,
            Feature::Loft(l) => l.operation == Operation::Cut,
            Feature::Sweep(s) => s.operation == Operation::Cut,
            Feature::LinearPattern(_) | Feature::CircularPattern(_) => !copies(f).is_empty(),
            Feature::Mirror(m) => {
                return matches!(m.of, MirrorOf::Bodies { .. }).then_some("of");
            }
            _ => false,
        };
        cuts.then_some("")
    }

    fn of(
        object: &Object<Feature>,
        was: &Was<'_, Feature, Built>,
        before: &Before,
    ) -> Option<Again> {
        let each = Again::each(&object.data)?;
        let Built::Solid {
            bodies, tool, refs, ..
        } = &**was.result
        else {
            return None;
        };
        // what it reads whole is to be what it was
        let ids: Vec<ObjectId> = before.now.iter().map(|b| b.id).collect();
        let mut read = named(&numbers(object, Some(each))?, &ids);
        read.extend(
            refs.iter()
                .flat_map(|(made, found)| [made.body, found.body]),
        );
        if before.differ().any(|(b, _)| read.contains(&b.id)) {
            return None;
        }
        Some(Again {
            feature: object.id,
            then: before.then.clone(),
            after: bodies.clone(),
            tool: tool.clone(),
        })
    }

    /// `tool`, just made, or the one it was where the two are the same to the
    /// bit: what it cut then shares faces with that one.
    pub(crate) fn tool(&self, tool: NamedShape) -> NamedShape {
        match &self.tool {
            Some(was) if same_shape(was, &tool) => was.clone(),
            _ => tool,
        }
    }

    /// Whether `tool` is the very one it was.
    pub(crate) fn is_by(&self, tool: &NamedShape) -> bool {
        self.tool.as_ref().is_some_and(|was| was.shares(tool))
    }

    /// What it did to `now`, where that is the body it was; none where it is
    /// another, or came out of it in several.
    pub(crate) fn body(&self, now: &Body) -> Option<CutBody> {
        let then = self.then.get(now.id)?;
        if !same_body(then, now) {
            return None;
        }
        // a piece's id is of what it was made from, so it is asked whose piece
        // each is; a Mirror's image is of its body too, and no piece of it
        let image = made_body(self.feature.0, now.id, 0);
        let piece = |b: &Body| {
            b.changed_by == self.feature
                && b.from == Some(now.id)
                && b.id != now.id
                && b.id != image
        };
        if self.after.iter().any(piece) {
            return None;
        }
        Some(match self.after.get(now.id) {
            None => CutBody::Gone,
            Some(b) if b.changed_by == self.feature => CutBody::Left(b.shape.clone()),
            Some(_) => CutBody::Untouched,
        })
    }

    /// The body `id` it made.
    pub(crate) fn made(&self, id: ObjectId) -> Option<&NamedShape> {
        self.after
            .get(id)
            .filter(|b| b.changed_by == self.feature)
            .map(|b| &b.shape)
    }
}

/// What a feature comes to, as far as its last build says.
pub(crate) enum Kept {
    /// What it was.
    Whole(Arc<Built>),
    /// It builds, and may take what it made of some of its bodies.
    Parts(Box<Again>),
    /// It builds.
    None,
}

/// What `object` comes to where nothing it reads has changed since `was`; where
/// something has, or that cannot be told, it builds.
pub(crate) fn kept(
    doc: &Document<Feature>,
    object: &Object<Feature>,
    inputs: &Inputs<'_, Built>,
    was: &Was<'_, Feature, Built>,
) -> Kept {
    let Some(before) = before(doc, object, inputs, was) else {
        return Kept::None;
    };
    if let Some(whole) = whole(object, was, &before) {
        return Kept::Whole(whole);
    }
    match Again::of(object, was, &before) {
        Some(again) => Kept::Parts(Box::new(again)),
        None => Kept::None,
    }
}

fn whole(
    object: &Object<Feature>,
    was: &Was<'_, Feature, Built>,
    before: &Before,
) -> Option<Arc<Built>> {
    let Built::Solid {
        bodies: after,
        tool,
        ..
    } = &**was.result
    else {
        return None;
    };
    if before.differ().next().is_none() {
        return Some(was.result.clone());
    }
    let meets = meets(&object.data)?;
    if !before.takes_the_same(object, after) {
        return None;
    }
    if meets {
        let reach = grown_box(tool.as_ref()?);
        let (only, apart) = (object.data.only(), object.data.apart());
        let met = |b: &Body| boxes_meet(reach, grown_box(&b.shape));
        if before.differ().any(|(a, b)| {
            !apart.contains(&a.id)
                && (only.is_empty() || only.contains(&a.id))
                && (met(a) || met(b))
        }) {
            return None;
        }
        // whether there is any solid at all is asked first
        if before.then.solids().next().is_none() || before.now.solids().next().is_none() {
            return None;
        }
    }
    let mut result = (**was.result).clone();
    if let Built::Solid { bodies, .. } = &mut result {
        for b in &mut bodies.0 {
            if b.changed_by != object.id
                && let Some(now) = before.now.get(b.id)
            {
                *b = now.clone();
            }
        }
    }
    Some(Arc::new(result))
}

/// Gives `ahead` what Cut `id` made of each body it cut: an edit mostly changes
/// one or two of the bodies a Cut takes, and the slices of the others are what
/// they were. The Cut itself may have changed (a piece deleted or brought
/// back, a body added): a slice is of its body, its tool and the Cut's id
/// alone.
pub(crate) fn slices(id: ObjectId, was: &Was<'_, Feature, Built>, ahead: &crate::ahead::Ahead) {
    let Some(Feature::Cut(c)) = was.doc.get(id).map(|o| &o.data) else {
        return;
    };
    let Built::Solid {
        pieces: Some(made), ..
    } = &**was.result
    else {
        return;
    };
    if c.mode != crate::cut::CutMode::Standard {
        return;
    }
    let Ok(before) = crate::joined_bodies(was.doc, &c.bases, &was.inputs) else {
        return;
    };
    let tool = match (&made.by, &c.tool) {
        (Some(by), _) => {
            ahead.had_tool(id.0, by);
            by
        }
        // one of no bodies slices them another way (`cut_after`, its `reach`)
        (None, Some(crate::Pick::Body { body })) if !c.bodies.is_empty() => {
            match before.get(*body) {
                Some(b) => &b.shape,
                None => return,
            }
        }
        _ => return,
    };
    for source in &made.sources {
        let Some(base) = before.get(*source) else {
            continue;
        };
        let pieces = made.list.iter().filter(|p| p.source == *source);
        let pieces = pieces.map(|p| p.shape.clone()).collect();
        ahead.had(id.0, *source, &base.shape, tool, pieces);
    }
}

/// Whether two shapes are the same to the bit, their names and all.
pub(crate) fn same_shape(a: &NamedShape, b: &NamedShape) -> bool {
    if a.shares(b) {
        return true;
    }
    a.faces == b.faces
        && a.edges == b.edges
        && a.vertices == b.vertices
        && a.derivation == b.derivation
        && a.shape.same_to_the_bit(&b.shape)
}

/// `new`, just built, or what `object` was where the two are the same to the
/// bit ([`cad_model::Builder::settled`]).
///
/// A feature's bodies and its tool share faces with each other and with the
/// bodies it was built on, and a boolean of two shapes that share a face goes
/// another way than one of two that only have an equal one. So what it was is
/// taken whole or not at all, and only where every body it could share with is
/// the very one it was.
pub(crate) fn settled(
    doc: &Document<Feature>,
    object: &Object<Feature>,
    inputs: &Inputs<'_, Built>,
    was: &Was<'_, Feature, Built>,
    mut new: Built,
) -> Arc<Built> {
    match (&**was.result, &mut new) {
        // its wires alone: what it read the model on is this build's
        (Built::Sketch { wires: Some(a), .. }, Built::Sketch { wires: Some(b), .. }) => {
            if same_shape(a, b) {
                *b = a.clone();
            }
        }
        (Built::Datum(a), Built::Datum(b)) if a == b => return was.result.clone(),
        (
            Built::Solid { bodies, tool, .. },
            Built::Solid {
                bodies: bodies_now,
                tool: tool_now,
                ..
            },
        ) => {
            let own = |b: &&Body| b.changed_by == object.id;
            let same = || {
                bodies.len() == bodies_now.len()
                    && bodies
                        .iter()
                        .zip(bodies_now.iter())
                        .all(|(a, b)| a.id == b.id && own(&a) == own(&b))
                    && before(doc, object, inputs, was)
                        .is_some_and(|x| x.takes_the_same(object, bodies))
                    && match (tool, &*tool_now) {
                        (Some(a), Some(b)) => same_shape(a, b),
                        (None, None) => true,
                        _ => false,
                    }
                    && bodies.iter().filter(own).all(|a| {
                        bodies_now.get(a.id).is_some_and(|b| {
                            a.from == b.from && a.sheet == b.sheet && same_shape(&a.shape, &b.shape)
                        })
                    })
            };
            if same() {
                *tool_now = tool.clone();
                for b in &mut bodies_now.0 {
                    if b.changed_by == object.id
                        && let Some(a) = bodies.get(b.id)
                    {
                        *b = a.clone();
                    }
                }
            }
        }
        _ => {}
    }
    Arc::new(new)
}
