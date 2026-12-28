//! Mirror: FreeCAD's `Part::Mirroring` (FeatureMirroring.cpp,
//! makeElementMirror: a transform that copies), as the app's kernel builds
//! one (`patterns.build_mirror`): bodies mirrored, each image merged into
//! its body where they touch (Merge solids, on by default), else a body of
//! its own; or features, what each added or cut mirrored and added to or
//! cut from the bodies. An image's elements are named as images of their
//! sources (cad-topo's role `Image`), apart from the originals.

use crate::bodies::{
    Bodies, Body, CutBody, Merge, TOUCH, add_tool, boolean_named, box_of, cut_parts, made_body,
    naming_failure, occt_failure,
};
use crate::resolve::{Cx, Pick, PlaneAt, bodies_each, one, plane_of, refusals};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Shape, State, mirror_matrix, transform};
use cad_topo::{NamedShape, name};
use cad_words::features::mirror as words;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "of", rename_all = "snake_case")]
pub enum MirrorOf {
    /// Bodies (`resolve::bodies_of`).
    Bodies { bodies: Vec<Pick> },
    /// Features that add or cut (extrudes, revolves): what they added or
    /// cut, mirrored.
    Features { features: Vec<ObjectId> },
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mirror {
    /// The features whose bodies make the part at its place (a join).
    pub bases: Vec<ObjectId>,
    #[serde(flatten)]
    pub of: MirrorOf,
    /// What it mirrors about (`resolve::plane_of`): a plane, a flat face.
    pub plane: Pick,
    #[serde(default = "yes")]
    pub merge: bool,
    /// The bodies its images of features may change, and no others
    /// (a feature scope, as a pattern's): none, every body they meet, unless what they copy
    /// keeps to the bodies it changed (a Cut's, a Combine's, a feature
    /// limited itself). A mirror of bodies makes bodies of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<ObjectId>,
}

impl Mirror {
    pub fn links(&self) -> Vec<ObjectId> {
        let mut v = self.bases.clone();
        if let Some(l) = self.plane.links() {
            v.push(l);
        }
        if let MirrorOf::Features { features } = &self.of {
            for f in features {
                if !v.contains(f) {
                    v.push(*f);
                }
            }
        }
        v
    }
}

/// Whether a shape touches its image about the plane, without measuring
/// the two against each other where it can be helped (the kernel's
/// `touches_mirror`): wholly on one side, never; one piece reaching the
/// plane touches it; several measured against their image.
fn touches_mirror(
    shape: &NamedShape,
    image: &NamedShape,
    origin: [f64; 3],
    normal: [f64; 3],
) -> bool {
    let (lo, hi) = box_of(shape);
    let n = {
        let l = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
        [normal[0] / l, normal[1] / l, normal[2] / l]
    };
    let mut sides = vec![];
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            for z in [lo[2], hi[2]] {
                sides
                    .push((x - origin[0]) * n[0] + (y - origin[1]) * n[1] + (z - origin[2]) * n[2]);
            }
        }
    }
    let min = sides.iter().copied().fold(f64::INFINITY, f64::min);
    let max = sides.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if min > 0.0 || max < 0.0 {
        return false;
    }
    if shape.topology.solids == 1 && shape.topology.shells == 1 {
        // one connected solid with vertices on both sides of the plane
        // crosses it: no distance to measure
        let side = |v: &[f64; 3]| {
            (v[0] - origin[0]) * n[0] + (v[1] - origin[1]) * n[1] + (v[2] - origin[2]) * n[2]
        };
        let (below, above) = shape
            .topology
            .vertices
            .iter()
            .map(side)
            .fold((false, false), |(b, a), x| {
                (b || x < -TOUCH, a || x > TOUCH)
            });
        if below && above {
            return true;
        }
        let d =
            ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt();
        let c = [
            0.5 * (lo[0] + hi[0]),
            0.5 * (lo[1] + hi[1]),
            0.5 * (lo[2] + hi[2]),
        ];
        let k = (c[0] - origin[0]) * n[0] + (c[1] - origin[1]) * n[1] + (c[2] - origin[2]) * n[2];
        let on = [c[0] - k * n[0], c[1] - k * n[1], c[2] - k * n[2]];
        return Shape::plane_face(on, n, d + 1.0)
            .and_then(|f| shape.shape.distance_to(&f))
            .is_ok_and(|d| d < TOUCH);
    }
    shape
        .shape
        .distance_to(&image.shape)
        .is_ok_and(|d| d < TOUCH)
}

/// What a feature added or cut, and the bodies after it, for a mirror or a
/// pattern of features; and whether it added it, when its kind says (a
/// hole cuts; an extrude told to add adds).
pub struct Source {
    pub tool: NamedShape,
    pub after: Bodies,
    pub adds: Option<bool>,
    /// Only the bodies it changed take a copy, wherever the copy lands (a
    /// Cut's, a Combine's main body).
    pub scoped: bool,
    /// Whether what it adds merges into the bodies it touches: off, a body of
    /// its own (Merge result off, a surface), and so are a pattern's copies
    /// and a mirror's images, but where they touch that body.
    pub merges: bool,
}

/// What finds what a feature added or cut ([`Source`]): none where it did not
/// build or has nothing to copy, or why it cannot be copied.
pub type Sources<'a> = &'a dyn Fn(ObjectId) -> Result<Option<Source>, BuildError>;

/// The bodies feature `f` changed that `bodies` still has.
fn changed_by(f: ObjectId, src: &Source, bodies: &Bodies) -> Bodies {
    Bodies(
        bodies
            .iter()
            .filter(|b| src.after.iter().any(|a| a.id == b.id && a.changed_by == f))
            .cloned()
            .collect(),
    )
}

/// Whether a feature added its tool: as its kind says, or, where it
/// decided (an extrude's Auto), whether a point just inside the tool is
/// inside the bodies after it.
pub(crate) fn adds(src: &Source) -> bool {
    if let Some(a) = src.adds {
        return a;
    }
    src.tool
        .shape
        .sample(0, 3)
        .ok()
        .and_then(|pts| {
            let p = pts.into_iter().next()?;
            // a point just inside the tool, off its face
            let c = src.tool.shape.mass_properties().ok()?.centre;
            let q = [
                p[0] + 1e-3 * (c[0] - p[0]),
                p[1] + 1e-3 * (c[1] - p[1]),
                p[2] + 1e-3 * (c[2] - p[2]),
            ];
            Some(
                src.after
                    .solids()
                    .any(|b| b.shape.shape.classify(q, 1e-7) == Ok(State::In)),
            )
        })
        .unwrap_or(true)
}

/// Builds a mirror as feature `feature` on the bodies `before`: the bodies
/// after it, its images as one shape (what it adds of its own, as the
/// kernel's lead, a `Part::Compound` of its `Part::Mirroring`s: its
/// preview's over the part before it, and what a pattern or a mirror of
/// it copies), what its references found. `sources`
/// gives each mirrored feature's tool and bodies after it.
pub fn mirror(
    feature: u64,
    m: &Mirror,
    cx: &Cx<'_>,
    sources: Sources<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, NamedShape, crate::Resolved), BuildError> {
    let before = cx.bodies;
    let PlaneAt { origin, normal } = one("plane", plane_of(cx, &m.plane))?;
    let matrix = mirror_matrix(origin, normal)
        .ok_or_else(|| BuildError::new(words::NOT_FLAT, words::MIRROR_ABOUT_A_PLANE_OR_A))?;
    let image_of = |s: &NamedShape, op: &str| -> Result<NamedShape, BuildError> {
        let made = transform(&s.shape, matrix, true)
            .map_err(|e| occt_failure(e, words::DOES_NOT_BUILD, words::THE_COPIES_DO_NOT_BUILD))?;
        name(feature, op, &[s], made).map_err(naming_failure)
    };
    let mut out = before.clone();
    let mut images: Vec<NamedShape> = vec![];
    match &m.of {
        MirrorOf::Bodies { bodies } => {
            if bodies.is_empty() {
                return Err(BuildError::new(
                    words::NOTHING_TO_MIRROR,
                    words::PICK_WHAT_IT_MIRRORS,
                ));
            }
            let mut refused = vec![];
            let mut ids = vec![];
            for (k, p) in bodies.iter().enumerate() {
                // a pattern stands for every body it made
                match bodies_each(cx, p) {
                    Ok(each) => ids.extend(each),
                    Err(r) => refused.push(("bodies", k, r)),
                }
            }
            if !refused.is_empty() {
                return Err(refusals(&refused));
            }
            let mut each: Vec<&Body> = vec![];
            for id in &ids {
                // a body picked twice is mirrored once
                if each.iter().all(|b| b.id != *id) {
                    each.push(before.get(*id).expect("found by bodies_of"));
                }
            }
            // each body with its image side by side, then taken in order, so
            // the bodies and the first failure are as one after another:
            // no two are one body, and each join kept a few cores busy
            let made: Vec<Result<(NamedShape, Option<NamedShape>), BuildError>> = {
                use rayon::prelude::*;
                let again = cx.again;
                each.par_iter()
                    .map(|b| {
                        // the last build's, where the body is what it was
                        match again.and_then(|a| Some((a, a.body(b)?))) {
                            Some((_, CutBody::Left(fused))) => {
                                return Ok((image_of(&b.shape, "mirror.image")?, Some(fused)));
                            }
                            Some((a, CutBody::Untouched)) => {
                                if let Some(image) = a.made(made_body(feature, b.id, 0)) {
                                    return Ok((image.clone(), None));
                                }
                            }
                            _ => {}
                        }
                        let image = image_of(&b.shape, "mirror.image")?;
                        // a sheet's image stays apart: fused, it would not be
                        // one sheet
                        if !m.merge
                            || b.sheet.is_some()
                            || !touches_mirror(&b.shape, &image, origin, normal)
                        {
                            return Ok((image, None));
                        }
                        let fused = boolean_named(
                            feature,
                            cad_occt::Boolean::Fuse,
                            words::MIRROR,
                            &[&b.shape],
                            &[&image],
                            cancel,
                        )?;
                        Ok((image, Some(fused)))
                    })
                    .collect()
            };
            for (b, made) in each.into_iter().zip(made) {
                let (image, fused) = made?;
                images.push(image.clone());
                if let Some(fused) = fused {
                    out = out.with(b.id, feature, fused);
                } else {
                    // an image apart is a body of its own, its id from the
                    // body it mirrors (one per body)
                    out.0.push(Body {
                        id: made_body(feature, b.id, 0),
                        changed_by: ObjectId(feature),
                        from: Some(b.id),
                        shape: image,
                        sheet: b
                            .sheet
                            .as_ref()
                            .map(|s| std::sync::Arc::new(s.copied(&matrix, 0))),
                    });
                }
            }
        }
        MirrorOf::Features { features } => {
            if features.is_empty() {
                return Err(BuildError::new(
                    words::NOTHING_TO_MIRROR,
                    words::PICK_WHAT_IT_MIRRORS,
                ));
            }
            for (k, f) in features.iter().enumerate() {
                let Some(src) = sources(*f)? else {
                    return Err(BuildError::new(
                        words::MISSING_GEOMETRY,
                        words::A_FEATURE_IT_MIRRORS_DID_NOT,
                    ));
                };
                // did the feature add its tool or cut it?
                let inside = adds(&src);
                let image = image_of(&src.tool, &format!("mirror.image{k}"))?;
                // its own box first, then what the feature kept to: an image
                // of what was added with Merge result off (a body of its own, a
                // surface) merges into none of the other bodies, as a pattern's
                // copies of it do not; it
                // goes into the body the feature made where it touches it, else
                // is a body of its own
                let limited = !m.only.is_empty();
                let alone = inside && !src.merges;
                let kept = src.scoped || alone;
                let takes = if limited {
                    out.reached(&m.only)?
                } else if kept {
                    changed_by(*f, &src, &out)
                } else {
                    out.clone()
                };
                if takes.0.is_empty() && !alone {
                    return Err(BuildError::new(
                        words::MISSING_GEOMETRY,
                        words::THE_BODY_A_FEATURE_IT_MIRRORS,
                    ));
                }
                let done = if inside {
                    let merge = cx.merge(true);
                    let mut done = add_tool(feature, &image, &takes, merge, cancel)?;
                    // an image touching nothing is a body under the feature's
                    // id: a second one takes its own, from what it mirrors,
                    // or two bodies had one id and one name;
                    // so is what of an image touches nothing where the rest of
                    // it merged, added last
                    // each by which image it is, not by which of them came out
                    // apart: an image that grew to touch the body gave its id
                    // to the next
                    let own = ObjectId(feature);
                    let apart = done.0.last().is_some_and(|b| b.id == own)
                        && (done.0.len() == takes.0.len() + 1
                            || (merge == Merge::On && takes.get(own).is_none()));
                    if apart
                        && k > 0
                        && let Some(b) = done.0.last_mut()
                    {
                        b.id = made_body(feature, *f, 0);
                    }
                    done
                } else {
                    // a hole's bores mirrored may overlap one another and
                    // the bores already cut: cut as Part::Cut cuts by a
                    // compound, its solids fused first
                    cut_parts(feature, &image, &takes, cancel)?
                };
                out = if kept || limited {
                    let mut all = out.clone();
                    for b in &mut all.0 {
                        if let Some(now) = done.get(b.id) {
                            *b = now.clone();
                        }
                    }
                    all.0
                        .extend(done.iter().filter(|b| out.get(b.id).is_none()).cloned());
                    all
                } else {
                    done
                };
                images.push(image);
            }
        }
    }
    // one image is the tool itself; several, a compound of them
    let tool = if images.len() == 1 {
        images.pop().expect("one image")
    } else {
        let parts: Vec<&NamedShape> = images.iter().collect();
        crate::pattern::compound(feature, "mirror.copies", &parts)?
    };
    Ok((out, tool, cx.take_verdicts()))
}
