//! Combine: Combine on the multi-body part, as the app's kernel builds it
//! (`bodyops.build_combine`) over FreeCAD's `Part::MultiFuse` (Add),
//! `Part::Cut` of the main body by the others, fused first when there are
//! several (Subtract, as FreeCAD's RecursiveCutFusedTools), and
//! `Part::MultiCommon` (Common), each refined and checked. The main body
//! takes the result; the others are consumed.
//!
//! Picked copies of a pattern follow its count: where it makes fewer than
//! were picked, and every one it still makes is combined, the rest are left
//! out. They keep their ids, so a count raised again brings them back.
//!
//! What a pattern or a mirror of one copies is kept with its result: what Add added and Subtract took away, the bodies as
//! they were; what Common took off the main body.
//!
//! Not carried: FreeCAD's MultiCommon begins with the main body's common
//! with itself (FeaturePartCommon.cpp:162, `for tool in shapes`, the first
//! shape included), an operation that changes nothing and costs a boolean.

use crate::bodies::{
    Bodies, boolean_named, boolean_unchecked, fuse_named, made_by_of, maker_of, refined,
};
use crate::resolve::{Cx, Pick, Refusal, bodies_of, one, refusals};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Boolean, Cancel};
use cad_topo::NamedShape;
use cad_words::features::combine as words;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombineOp {
    #[default]
    Add,
    Subtract,
    Common,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Combine {
    /// The features whose bodies make the part at its place (a join).
    pub bases: Vec<ObjectId>,
    pub operation: CombineOp,
    /// The body that takes the result (`resolve::bodies_of`).
    pub main: Pick,
    /// The bodies combined with it (added, subtracted, kept in common).
    pub bodies: Vec<Pick>,
}

/// Builds a Combine on the bodies before it: the part after it, and what it
/// added or took away (none where a Common took nothing). `is_pattern` says
/// which features are patterns.
pub fn combine(
    feature: u64,
    c: &Combine,
    cx: &Cx<'_>,
    is_pattern: &dyn Fn(ObjectId) -> bool,
    cancel: &Cancel,
) -> Result<(Bodies, Option<NamedShape>), BuildError> {
    let before = cx.bodies;
    let main_id = one("main", bodies_of(cx, &c.main))?;
    let main = before.get(main_id).expect("found by bodies_of");
    crate::bodies::not_on_sheet(main, words::COMBINE)?;
    let mut refused = vec![];
    let mut ids = vec![];
    // copies picked that are no longer there, and the pattern of each
    let mut gone = vec![];
    for (k, p) in c.bodies.iter().enumerate() {
        // a pattern stands for every body it made
        match crate::resolve::bodies_each(cx, p) {
            Ok(each) => ids.extend(each.into_iter().filter(|id| *id != main_id)),
            Err(r) => match p {
                Pick::Body { body }
                    if made_by_of(*body).is_none()
                        && maker_of(*body) != *body
                        && is_pattern(maker_of(*body)) =>
                {
                    gone.push((k, maker_of(*body), r));
                }
                _ => refused.push(("bodies", k, r)),
            },
        }
    }
    // every copy the pattern still makes is combined: the count went down
    let follows = |pattern: ObjectId| {
        let mut copies = before
            .iter()
            .filter(|b| maker_of(b.id) == pattern)
            .peekable();
        copies.peek().is_some() && copies.all(|b| b.id == main_id || ids.contains(&b.id))
    };
    gone.retain(|(_, pattern, _)| !follows(*pattern));
    let missing = gone.len();
    refused.extend(gone.into_iter().map(|(k, _, r)| {
        let reason = words::copies_no_longer_exist(missing);
        ("bodies", k, Refusal { reason, ..r })
    }));
    if !refused.is_empty() {
        return Err(refusals(&refused));
    }
    for id in &ids {
        crate::bodies::not_on_sheet(before.get(*id).expect("found by bodies_of"), words::COMBINE)?;
    }
    let others: Vec<&NamedShape> = ids
        .iter()
        .map(|id| &before.get(*id).expect("found by bodies_of").shape)
        .collect();
    if others.is_empty() {
        return Err(BuildError::new(
            words::NOTHING_TO_COMBINE,
            if c.operation == CombineOp::Subtract {
                words::PICK_THE_BODIES_TO_SUBTRACT
            } else {
                words::PICK_THE_BODIES_TO_COMBINE_WITH
            },
        ));
    }
    let result = match c.operation {
        CombineOp::Add => {
            match fuse_named(feature, words::COMBINATION, &[&main.shape], &others, cancel) {
                Ok(fused) => fused,
                // all at once refused: in steps, as by hand
                Err(e) if others.len() > 1 && !cancel.is_cancelled() => {
                    fuse_in_steps(feature, &main.shape, &others, cancel).map_err(|_| e)?
                }
                Err(e) => return Err(e),
            }
        }
        CombineOp::Subtract => {
            let tool = if others.len() > 1 {
                boolean_named(
                    feature,
                    Boolean::Fuse,
                    words::COMBINATION,
                    &others[..1],
                    &others[1..],
                    cancel,
                )?
            } else {
                others[0].clone()
            };
            let named = boolean_unchecked(
                feature,
                Boolean::Cut,
                "cut",
                words::COMBINATION,
                &[&main.shape],
                &[&tool],
                cancel,
            )?;
            refined(feature, "cut.refine", &named, words::COMBINATION)?
        }
        CombineOp::Common => {
            let mut res = main.shape.clone();
            for (k, t) in others.iter().enumerate() {
                let step = boolean_unchecked(
                    feature,
                    Boolean::Common,
                    &format!("common.{k}"),
                    words::COMBINATION,
                    &[&res],
                    &[t],
                    cancel,
                )?;
                res = step;
            }
            refined(feature, "common.refine", &res, words::COMBINATION)?
        }
    };
    // an add keeps its main body whole: only a subtract or a common can
    // leave nothing (its volume alone, not the mass properties: a third of
    // a millisecond on two blocks; and that only where what
    // its faces were found to weigh leaves a doubt: a quarter of a second of a
    // boat's deck)
    let nothing = result.shape.solids() == 0
        || (c.operation != CombineOp::Add
            && !result.shape.surely_something()
            && result.shape.volume().unwrap_or(0.0) < 1e-9);
    if nothing {
        return Err(BuildError::new(
            words::NOTHING_LEFT,
            if c.operation == CombineOp::Common {
                words::NOTHING_IS_LEFT_THE_BODIES_HAVE
            } else {
                words::NOTHING_IS_LEFT_OF_THE_MAIN
            },
        ));
    }
    let copied = match (c.operation, others.as_slice()) {
        (CombineOp::Common, _) => taken_by_common(feature, &main.shape, &result, cancel)?,
        (_, [one]) => Some((*one).clone()),
        (_, several) => Some(crate::pattern::compound(
            feature,
            "combine.copied",
            several,
        )?),
    };
    let consumed: Vec<ObjectId> = ids;
    let mut out = before.with(main_id, feature, result);
    out.0.retain(|b| !consumed.contains(&b.id));
    Ok((out, copied))
}

/// What a Common took off its main body: the body less what is left of it;
/// none where that is nothing. One that will not be worked out leaves the
/// Common as it is, and only a copy of it is refused.
fn taken_by_common(
    feature: u64,
    main: &NamedShape,
    left: &NamedShape,
    cancel: &Cancel,
) -> Result<Option<NamedShape>, BuildError> {
    let made = boolean_unchecked(
        feature,
        Boolean::Cut,
        "common.taken",
        words::COMBINATION,
        &[main],
        &[left],
        cancel,
    );
    if cancel.is_cancelled() {
        return Err(BuildError::cancelled());
    }
    Ok(made
        .ok()
        .filter(|s| s.shape.solids() > 0 && s.shape.volume().unwrap_or(0.0) > 1e-9))
}

/// How many bodies one step of [`fuse_in_steps`] fuses.
const STEP: usize = 6;

/// The main body fused with the others a few at a time, each step refined
/// and checked: OCCT's one fuse of many overlapping bodies can come out
/// broken where the same bodies in groups do not (thirteen petals refused
/// together, taken as seven and six). Tried only once
/// the fuse of them all is refused; refused itself where a step is.
fn fuse_in_steps(
    feature: u64,
    main: &NamedShape,
    others: &[&NamedShape],
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let mut fused = main.clone();
    for group in others.chunks(STEP) {
        if cancel.is_cancelled() {
            return Err(BuildError::cancelled());
        }
        fused = fuse_named(feature, words::COMBINATION, &[&fused], group, cancel)?;
    }
    Ok(fused)
}
