//! Linear Pattern and Circular Pattern, as the app's kernel builds them
//! (`patterns.build_linear`, `patterns.build_circular`) from Part's
//! features: copies of what the pattern copies, each its source moved (a
//! `Part::Compound` placed by its `Placement`, its elements its source's),
//! the seed not among them.
//!
//! - Of features (extrudes, revolves, holes, Cuts, Combines, patterns of them): what each
//!   added or cut (its tool) copied, and the copies added to the body the
//!   features changed (`Part::MultiFuse` of the body and every copy) or cut
//!   from it (`Part::Cut` of the body by their compound: FreeCAD fuses the
//!   copies first, then cuts), refined. Features of one body that all add
//!   or all cut. A cut that left its body in pieces left a body each (a body
//!   is one solid): the copies are cut from every piece
//!   they take from, as from the one body FreeCAD kept them in.
//! - Of bodies: each copy a body of its own (new bodies),
//!   its id from its source and its place ([`made_body`]).
//!
//! A copy is named by its place in the pattern (its row and column, or its
//! step round the axis), never by its number among the copies made, so a
//! skipped instance or a count changed renames none of the others.

use crate::bodies::{
    Bodies, Body, CutBody, Loose, boolean_named, box_of, boxes_meet, kept_apart, made_body,
    naming_failure, occt_failure, refined,
};
use crate::mirror::{MirrorOf, Sources, adds};
use crate::resolve::{Axis, Cx, Pick, axis_of, bodies_each, direction_of, one, refusals};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Boolean, Cancel, Matrix, Shape, rotation_matrix, translation};
use cad_topo::{NamedShape, name};
use cad_words::features::pattern as words;
use serde::{Deserialize, Serialize};

/// What a pattern copies: as a mirror's ([`MirrorOf`]).
pub type PatternOf = MirrorOf;

/// The most instances a pattern makes: past it the pattern is refused
/// (a pattern of thousands of thousands would run the part out of memory
/// before it said anything).
pub const MOST: u64 = 10_000;

/// One direction of a linear pattern.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Direction {
    /// A straight edge or sketch line, an axis, a plane or a flat face (its
    /// normal): `resolve::direction_of`.
    pub direction: Pick,
    /// mm between instances.
    pub spacing: f64,
    /// Instances along it, the seed one of them.
    pub count: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reversed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinearPattern {
    /// The features whose bodies make the part at its place (a join).
    pub bases: Vec<ObjectId>,
    #[serde(flatten)]
    pub of: PatternOf,
    pub first: Direction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<Direction>,
    /// Instances left out, `[i, j]` by their place along each direction.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<[u32; 2]>,
    /// The bodies its copies may change, and no others (a feature
    /// scope): none, every body they meet, unless what they
    /// copy keeps to the bodies it changed (a Cut's, a Combine's, a feature
    /// limited itself). A pattern of bodies makes bodies of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<ObjectId>,
}

fn whole_turn() -> f64 {
    360.0
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CircularPattern {
    pub bases: Vec<ObjectId>,
    #[serde(flatten)]
    pub of: PatternOf,
    /// What it turns about: `resolve::axis_of`.
    pub axis: Pick,
    /// Instances, the seed one of them.
    pub count: u32,
    /// Degrees: shared by them all (`equal`), else between neighbours.
    #[serde(default = "whole_turn")]
    pub angle: f64,
    #[serde(default = "yes")]
    pub equal: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reversed: bool,
    /// Instances left out by their place round the axis (0 the seed).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<u32>,
    /// The bodies its copies may change, and no others (a feature
    /// scope): none, every body they meet, unless what they
    /// copy keeps to the bodies it changed (a Cut's, a Combine's, a feature
    /// limited itself). A pattern of bodies makes bodies of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<ObjectId>,
}

fn of_links(of: &PatternOf, v: &mut Vec<ObjectId>) {
    if let MirrorOf::Features { features } = of {
        for f in features {
            if !v.contains(f) {
                v.push(*f);
            }
        }
    }
}

impl LinearPattern {
    pub fn links(&self) -> Vec<ObjectId> {
        let mut v = self.bases.clone();
        for d in std::iter::once(&self.first).chain(&self.second) {
            if let Some(l) = d.direction.links()
                && !v.contains(&l)
            {
                v.push(l);
            }
        }
        of_links(&self.of, &mut v);
        v
    }
}

impl CircularPattern {
    pub fn links(&self) -> Vec<ObjectId> {
        let mut v = self.bases.clone();
        if let Some(l) = self.axis.links()
            && !v.contains(&l)
        {
            v.push(l);
        }
        of_links(&self.of, &mut v);
        v
    }
}

/// A copy's place in its pattern: its column and row (`i + 65536 j`), or
/// its step round the axis.
type Key = u32;

fn not_a_number(what: &str) -> BuildError {
    BuildError::new(words::NOT_A_NUMBER, words::its_what_is_not_a_number(what))
}

/// A linear pattern's copies: each one's motion and place, in order (row
/// by row; the seed, (0, 0), and the skipped not among them).
pub fn linear_places(cx: &Cx<'_>, p: &LinearPattern) -> Result<Vec<(Matrix, Key)>, BuildError> {
    let way = |d: &Direction, input: &str| -> Result<[f64; 3], BuildError> {
        let v = one(input, direction_of(cx, &d.direction))?;
        if !d.spacing.is_finite() {
            return Err(not_a_number("spacing"));
        }
        Ok(if d.reversed { v.map(|x| -x) } else { v })
    };
    if p.first.count < 1 {
        return Err(BuildError::new(
            words::NO_COUNT,
            words::A_PATTERN_NEEDS_A_COUNT,
        ));
    }
    let d1 = way(&p.first, "first")?;
    let (n1, s1) = (p.first.count, p.first.spacing);
    let (n2, s2, d2) = match &p.second {
        Some(d) if d.count >= 1 => (d.count, d.spacing, Some(way(d, "second")?)),
        Some(_) => {
            return Err(BuildError::new(
                words::NO_COUNT,
                words::A_PATTERN_NEEDS_A_COUNT,
            ));
        }
        None => (1, 0.0, None),
    };
    if u64::from(n1) * u64::from(n2) > MOST || n1 > 65_535 || n2 > 65_535 {
        return Err(too_many());
    }
    let mut out = vec![];
    for j in 0..n2 {
        for i in 0..n1 {
            if (i, j) == (0, 0) || p.skip.contains(&[i, j]) {
                continue;
            }
            let mut v = d1.map(|x| x * f64::from(i) * s1);
            if let Some(d2) = d2 {
                for k in 0..3 {
                    v[k] += d2[k] * f64::from(j) * s2;
                }
            }
            out.push((translation(v), i + 65_536 * j));
        }
    }
    if out.is_empty() {
        return Err(BuildError::new(
            words::NOTHING_TO_COPY,
            words::NOTHING_TO_COPY_GIVE_IT_TWO,
        ));
    }
    Ok(out)
}

fn too_many() -> BuildError {
    BuildError::new(
        words::TOO_MANY,
        words::a_pattern_makes_most_instances_at(MOST),
    )
}

/// The angle between neighbouring instances of a circular pattern
/// (degrees): the whole angle shared out (a whole turn by the count, less
/// than one by the gaps between), or the angle itself (Equal spacing off).
pub fn circular_step(count: u32, angle: f64, equal: bool) -> f64 {
    let n = count.max(1) as f64;
    if !equal {
        return angle;
    }
    if (angle.abs() - 360.0).abs() < 1e-9 {
        angle / n
    } else {
        angle / (n - 1.0).max(1.0)
    }
}

/// A circular pattern's copies: each one's turn and step, in order.
pub fn circular_places(cx: &Cx<'_>, p: &CircularPattern) -> Result<Vec<(Matrix, Key)>, BuildError> {
    if p.count < 2 {
        return Err(BuildError::new(
            words::NO_COUNT,
            words::A_CIRCULAR_PATTERN_NEEDS_TWO_OR,
        ));
    }
    if u64::from(p.count) > MOST {
        return Err(too_many());
    }
    if !p.angle.is_finite() {
        return Err(not_a_number("angle"));
    }
    let Axis { point, direction } = one("axis", axis_of(cx, &p.axis))?;
    let direction = if p.reversed {
        direction.map(|x| -x)
    } else {
        direction
    };
    let step = circular_step(p.count, p.angle, p.equal);
    let mut out = vec![];
    for k in 1..p.count {
        if p.skip.contains(&k) {
            continue;
        }
        let m = rotation_matrix(point, direction, (f64::from(k) * step).to_radians())
            .ok_or_else(|| BuildError::new(words::NO_AXIS, words::THE_AXIS_HAS_NO_DIRECTION))?;
        out.push((m, k));
    }
    if out.is_empty() {
        return Err(BuildError::new(
            words::NOTHING_TO_COPY,
            words::NOTHING_TO_COPY_EVERY_INSTANCE_IS,
        ));
    }
    Ok(out)
}

/// `source` copied to each place, each named by its place (`what` tells
/// sources apart).
fn copies(
    feature: u64,
    source: &NamedShape,
    places: &[(Matrix, Key)],
    what: &str,
    cancel: &Cancel,
) -> Result<Vec<(NamedShape, Key)>, BuildError> {
    let mut out = Vec::with_capacity(places.len());
    for (m, key) in places {
        if cancel.is_cancelled() {
            return Err(BuildError::cancelled());
        }
        let named = cad_topo::moved(feature, &format!("pattern.{what}.{key}"), source, *m, true)
            .map_err(naming_failure)?;
        out.push((named, *key));
    }
    Ok(out)
}

/// The compound of `parts`, named as `feature`'s `op`.
pub(crate) fn compound(
    feature: u64,
    op: &str,
    parts: &[&NamedShape],
) -> Result<NamedShape, BuildError> {
    let shapes: Vec<&Shape> = parts.iter().map(|x| &x.shape).collect();
    let made = cad_occt::compound_of(&shapes, &[])
        .map_err(|e| occt_failure(e, words::DOES_NOT_BUILD, words::THE_COPIES_DO_NOT_BUILD))?;
    name(feature, op, parts, made).map_err(naming_failure)
}

/// What a pattern's copies of what adds make of the bodies before it: a copy touching another body merges into it, as the
/// feature it copies merges into what it touches, and the bodies one copy
/// touches become one (an Extrude's Merge result); a copy touching no other
/// body goes into the body the feature changed, as every copy did before, or
/// where the pattern may not change that body, is a body of its own. With
/// `others` off (what it copies keeps to the bodies it changed, or merges into
/// none), no other body is reached. The body the feature changed and the
/// copies alone are fused as they always were (`Part::MultiFuse`, refined), so
/// a pattern whose copies touch no other body builds as it did.
#[allow(clippy::too_many_arguments)]
fn merged(
    feature: u64,
    before: &Bodies,
    body: ObjectId,
    copies: &[&NamedShape],
    others: bool,
    reaches: &dyn Fn(ObjectId) -> bool,
    keeps: bool,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    let seed = before.get(body).expect("found by the caller");
    let seed_in = reaches(body);
    let near: Vec<&Body> = if others {
        before
            .solids()
            .filter(|b| b.id != body && reaches(b.id))
            .collect()
    } else {
        vec![]
    };
    // the bodies that become one, each by its place in `ids`, joined by the
    // copies that touch them (union-find)
    let mut ids: Vec<ObjectId> = vec![];
    let mut up: Vec<usize> = vec![];
    fn top(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let slot = |ids: &mut Vec<ObjectId>, up: &mut Vec<usize>, id: ObjectId| {
        ids.iter().position(|x| *x == id).unwrap_or_else(|| {
            ids.push(id);
            up.push(up.len());
            up.len() - 1
        })
    };
    if seed_in {
        slot(&mut ids, &mut up, body);
    }
    // each copy's body, by its slot; none, a body of its own. Each box is
    // worked out once: a body's walks all its faces, for every copy else
    let boxes: Vec<_> = near
        .iter()
        .map(|b| crate::bodies::grown_box(&b.shape))
        .collect();
    // the bodies each copy touches, the seed's first where it touches it
    // too, worked out side by side: each answer is that copy's and that
    // body's alone, and they are joined below in the copies' order, as when
    // asked one after another (asked one after another, a pattern of many
    // copies on a big body spent most of its build here on one core)
    let touching: Vec<Option<Vec<ObjectId>>> = {
        use rayon::prelude::*;
        copies
            .par_iter()
            .map(|c| {
                if cancel.is_cancelled() {
                    return None;
                }
                let cb = crate::bodies::grown_box(c);
                let mut touched: Vec<ObjectId> = near
                    .iter()
                    .zip(&boxes)
                    .filter(|(b, bb)| boxes_meet(cb, **bb) && crate::bodies::touches(c, &b.shape))
                    .map(|(b, _)| b.id)
                    .collect();
                if !touched.is_empty() && seed_in && crate::bodies::touches(c, &seed.shape) {
                    touched.insert(0, body);
                }
                Some(touched)
            })
            .collect()
    };
    let mut home: Vec<Option<usize>> = Vec::with_capacity(copies.len());
    for touched in touching {
        let Some(touched) = touched else {
            return Err(BuildError::cancelled());
        };
        if touched.is_empty() {
            home.push(seed_in.then_some(0));
            continue;
        }
        let first = slot(&mut ids, &mut up, touched[0]);
        for id in &touched[1..] {
            let i = slot(&mut ids, &mut up, *id);
            let (a, b) = (top(&mut up, first), top(&mut up, i));
            if a != b {
                up[b.max(a)] = a.min(b);
            }
        }
        home.push(Some(first));
    }
    let mut out = before.clone();
    // each set of bodies with its copies, the one the feature changed first
    let roots: Vec<usize> = {
        let mut r: Vec<usize> = (0..ids.len()).map(|i| top(&mut up, i)).collect();
        r.sort_unstable();
        r.dedup();
        r
    };
    for root in roots {
        let mut members: Vec<&Body> = before
            .iter()
            .filter(|b| {
                ids.iter()
                    .position(|x| *x == b.id)
                    .is_some_and(|i| top(&mut up, i) == root)
            })
            .collect();
        // the body the feature changed leads, else the first of them
        if let Some(k) = members.iter().position(|b| b.id == body) {
            let lead = members.remove(k);
            members.insert(0, lead);
        }
        let mine: Vec<&NamedShape> = copies
            .iter()
            .zip(&home)
            .filter(|(_, h)| h.is_some_and(|i| top(&mut up, i) == root))
            .map(|(c, _)| *c)
            .collect();
        // none of the copies here; with none at all (one instance), the body
        // fused with nothing as it was
        if mine.is_empty() && !copies.is_empty() {
            continue;
        }
        if members.iter().any(|b| b.id != body && b.sheet.is_some()) {
            return Err(BuildError::new(
                words::SHEET_METAL,
                words::A_COPY_WOULD_ADD_TO_A,
            ));
        }
        let head = members[0];
        let mut tools: Vec<&NamedShape> = members[1..].iter().map(|b| &b.shape).collect();
        tools.extend(mine);
        // Part::MultiFuse of the body and its copies, refined
        let fused = boolean_named(
            feature,
            Boolean::Fuse,
            words::PATTERN,
            &[&head.shape],
            &tools,
            cancel,
        )?;
        // each solid the body it holds: the first keeps its
        // id on the solid holding it, never on whichever OCCT lists first (a
        // copy touching nothing), the copies touching nothing stay its
        // pieces, and a body the copies only touch along an edge or at a point
        // stays that body
        if keeps && let Some(kept) = kept_apart(feature, &out, &members, &fused, Loose::Lead)? {
            out = kept;
            continue;
        }
        let consumed: Vec<ObjectId> = members[1..].iter().map(|b| b.id).collect();
        out = out.with(head.id, feature, fused);
        out.0.retain(|b| !consumed.contains(&b.id));
    }
    // the copies that touch nothing it may change: a body of its own, made
    // a body each after the build (`bodies::each_solid_a_body`)
    let apart: Vec<&NamedShape> = copies
        .iter()
        .zip(&home)
        .filter(|(_, h)| h.is_none())
        .map(|(c, _)| *c)
        .collect();
    if !apart.is_empty() {
        let shape = compound(feature, "pattern.apart", &apart)?;
        out.0.push(Body {
            id: ObjectId(feature),
            changed_by: ObjectId(feature),
            from: None,
            shape,
            sheet: None,
        });
    }
    Ok(out)
}

/// Builds a pattern placed by `places` on the bodies before it (`cx`'s):
/// the bodies after it, its copies as one shape (what it adds of its own,
/// as the kernel's lead, a `Part::Compound` of them: a pattern of
/// features' copies, what a pattern of it copies; a pattern of bodies'
/// copies, bodies of their own as a mirror's images apart, its preview's
/// over the part before it), what its references
/// found.
pub fn pattern(
    feature: u64,
    of: &PatternOf,
    only: &[ObjectId],
    places: &[(Matrix, Key)],
    cx: &Cx<'_>,
    sources: Sources<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, Option<NamedShape>, crate::Resolved), BuildError> {
    let before = cx.bodies;
    match of {
        MirrorOf::Bodies { bodies } => {
            if bodies.is_empty() {
                return Err(BuildError::new(
                    words::NOTHING_TO_COPY,
                    words::PICK_THE_BODIES_TO_COPY,
                ));
            }
            let mut refused = vec![];
            let mut ids: Vec<ObjectId> = vec![];
            for (k, p) in bodies.iter().enumerate() {
                match bodies_each(cx, p) {
                    // a body picked twice is copied once
                    Ok(each) => {
                        for id in each {
                            if !ids.contains(&id) {
                                ids.push(id);
                            }
                        }
                    }
                    Err(r) => refused.push(("bodies", k, r)),
                }
            }
            if !refused.is_empty() {
                return Err(refusals(&refused));
            }
            let mut out = before.clone();
            let first = out.0.len();
            for id in &ids {
                let b = before.get(*id).expect("found by bodies_of");
                for (copy, key) in copies(feature, &b.shape, places, "body", cancel)? {
                    let at = places.iter().find(|(_, k)| *k == key).map(|(m, _)| m);
                    out.0.push(Body {
                        id: made_body(feature, b.id, key),
                        changed_by: ObjectId(feature),
                        from: Some(b.id),
                        shape: copy,
                        sheet: b
                            .sheet
                            .as_ref()
                            .zip(at)
                            .map(|(s, m)| std::sync::Arc::new(s.copied(m, u64::from(key)))),
                    });
                }
            }
            let made: Vec<&NamedShape> = out.0[first..].iter().map(|b| &b.shape).collect();
            let tool = compound(feature, "pattern.copies", &made)?;
            Ok((out, Some(tool), cx.take_verdicts()))
        }
        MirrorOf::Features { features } => {
            if features.is_empty() {
                return Err(BuildError::new(
                    words::NOTHING_TO_COPY,
                    words::PICK_THE_FEATURES_TO_COPY,
                ));
            }
            // each feature's tool, the body it changed (as it is here) and
            // whether it added it
            let mut picked: Vec<(NamedShape, ObjectId, bool)> = vec![];
            // every other body the features changed, as they are here: the
            // pieces a cut left of its body
            let mut pieces: Vec<ObjectId> = vec![];
            // whether one of them keeps to the bodies it changed (a Cut's, a
            // Combine's, one limited to some bodies): its copies do too
            let mut scoped = false;
            // whether what they add merges into what it touches (none of them
            // made with Merge result off)
            let mut merges = true;
            for f in features {
                if f.0 == feature {
                    return Err(BuildError::new(
                        words::COPIES_ITSELF,
                        words::A_PATTERN_CANNOT_COPY_ITSELF,
                    ));
                }
                let Some(src) = sources(*f)? else {
                    return Err(BuildError::new(
                        words::SOMETHING_IT_USES_FAILED,
                        words::A_FEATURE_IT_COPIES_DID_NOT,
                    ));
                };
                let body = src
                    .after
                    .iter()
                    .find(|b| b.changed_by == *f)
                    .map(|b| b.id)
                    .filter(|id| before.get(*id).is_some())
                    .ok_or_else(|| {
                        BuildError::new(
                            words::MISSING_GEOMETRY,
                            words::THE_BODY_A_FEATURE_IT_COPIES,
                        )
                    })?;
                for b in src.after.iter().filter(|b| b.changed_by == *f) {
                    if b.id != body && before.get(b.id).is_some() && !pieces.contains(&b.id) {
                        pieces.push(b.id);
                    }
                }
                let add = adds(&src);
                scoped |= src.scoped;
                merges &= src.merges;
                picked.push((src.tool, body, add));
            }
            let (_, body, add) = picked[0];
            if picked.iter().any(|(_, b, a)| *b != body || *a != add) {
                return Err(BuildError::new(
                    words::MIXED,
                    words::PATTERN_FEATURES_OF_ONE_BODY_THAT,
                ));
            }
            let mut all = vec![];
            for (k, (tool, _, _)) in picked.iter().enumerate() {
                for (copy, _) in copies(feature, tool, places, &k.to_string(), cancel)? {
                    all.push(copy);
                }
            }
            let parts: Vec<&NamedShape> = all.iter().collect();
            let tool = cx.tool(compound(feature, "pattern.copies", &parts)?);
            let again = cx.again.filter(|a| a.is_by(&tool));
            // the bodies it is limited to, one gone passed over: refused where
            // all of them are
            if !only.is_empty() {
                before.reached(only)?;
            }
            let reaches = |id: ObjectId| only.is_empty() || only.contains(&id);
            let state = before.get(body).expect("checked above");
            // the body the features changed, but where it is not among those
            // the pattern is limited to
            let out = if add {
                // each copy merged into what it touches, as what it copies
                // merged where it was, but where that keeps to the bodies it
                // changed or makes a body of its own
                let others = merges && !(scoped && only.is_empty());
                merged(
                    feature, before, body, &parts, others, &reaches, cx.keeps, cancel,
                )?
            } else {
                // the body the features changed, but where it is not among
                // those the pattern is limited to: Part::Cut of it by the
                // copies' compound, refined
                let main = || -> Result<CutBody, BuildError> {
                    if !reaches(body) {
                        return Ok(CutBody::Untouched);
                    }
                    if let Some(cut) = again.and_then(|a| a.body(state)) {
                        return Ok(cut);
                    }
                    let made = cad_occt::solids::part_cut(&state.shape.shape, &tool.shape, cancel)
                        .map_err(|e| {
                            occt_failure(
                                e,
                                words::DOES_NOT_BUILD,
                                words::THE_COPIES_COULD_NOT_BE_CUT,
                            )
                        })?;
                    let cut = name(feature, "pattern.cut", &[&state.shape, &tool], made)
                        .map_err(naming_failure)?;
                    // the copies take the whole body: it goes
                    if crate::bodies::gone(&cut) {
                        return Ok(CutBody::Gone);
                    }
                    refined(feature, "pattern.refine", &cut, words::PATTERN).map(CutBody::Left)
                };
                // the copies cut from each other body they take from, as what
                // they copy would cut there: the pieces a
                // cut left of its body, and every other solid but where what
                // they copy keeps to the bodies it changed; one they miss
                // stays as it was. Each copy's box, not the pattern's, says
                // which may be met, so a pattern across a big part tries only
                // the bodies its copies are on.
                let boxes: Vec<_> = all.iter().map(box_of).collect();
                let others: Vec<ObjectId> = if scoped && only.is_empty() {
                    vec![]
                } else {
                    before
                        .solids()
                        .map(|b| b.id)
                        .filter(|id| !pieces.contains(id))
                        .collect()
                };
                let reached: Vec<ObjectId> = pieces
                    .iter()
                    .chain(&others)
                    .filter(|id| **id != body && reaches(**id))
                    .copied()
                    .collect();
                let other = |id: ObjectId| -> Result<CutBody, BuildError> {
                    let piece = before.get(id).expect("checked above");
                    let pb = box_of(&piece.shape);
                    if !boxes.iter().any(|b| boxes_meet(*b, pb)) {
                        return Ok(CutBody::Untouched);
                    }
                    if let Some(cut) = again.and_then(|a| a.body(piece)) {
                        return Ok(cut);
                    }
                    let made = cad_occt::solids::part_cut(&piece.shape.shape, &tool.shape, cancel)
                        .map_err(|e| {
                            occt_failure(
                                e,
                                words::DOES_NOT_BUILD,
                                words::THE_COPIES_COULD_NOT_BE_CUT,
                            )
                        })?;
                    let cut = name(feature, "pattern.cut", &[&piece.shape, &tool], made)
                        .map_err(naming_failure)?;
                    if !crate::bodies::took(&tool, &piece.shape, &cut, cancel) {
                        return Ok(CutBody::Untouched);
                    }
                    // the copies take the whole body: it goes
                    if crate::bodies::gone(&cut) {
                        return Ok(CutBody::Gone);
                    }
                    refined(feature, "pattern.refine", &cut, words::PATTERN).map(CutBody::Left)
                };
                // every body cut side by side (one after another, each cut's
                // stages that OCCT runs on one thread left most cores idle),
                // then taken in order: the body first, then the others, so
                // the bodies and the first failure are as one after another
                let (main, cuts) = rayon::join(main, || {
                    use rayon::prelude::*;
                    reached.par_iter().map(|id| other(*id)).collect::<Vec<_>>()
                });
                let mut out = match main? {
                    CutBody::Untouched => before.clone(),
                    CutBody::Gone => before.clone().without(&[body]),
                    CutBody::Left(done) => before.with(body, feature, done),
                };
                for (id, cut) in reached.iter().zip(cuts) {
                    match cut? {
                        CutBody::Untouched => {}
                        CutBody::Gone => out = out.without(&[*id]),
                        CutBody::Left(done) => out = out.with(*id, feature, done),
                    }
                }
                out
            };
            Ok((out, Some(tool), cx.take_verdicts()))
        }
    }
}
