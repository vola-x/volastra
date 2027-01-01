//! What a double-click on a face opens: the feature that made it, or, for a
//! face a pattern, a mirror or Move/Copy copied, the feature that was copied,
//! with the features that copied it.
//!
//! 1. a copied face opens the feature that was copied, the copying feature one
//!    click away; a copy of something with nothing to edit (an Import, what
//!    Freeform keeps) opens the feature that copied it;
//! 2. a face joined from pieces of several features opens the feature that
//!    joined them; from pieces of one feature, that feature;
//! 3. every other face opens the feature that made it.
//!
//! Read from the names alone ([`cad_topo::Origins`]): what each feature
//! copied is found in the results kept of the features before it, so it is the
//! same saved and opened again, rolled back, or built afresh. It is worked out
//! with a mesh's faces and goes with them, so a click asks nothing.

use crate::configurations::BuiltAs;
use crate::doc::Doc;
use crate::part::Upto;
use cad_features::{Feature, copied_of};
use cad_model::{Document, ObjectId};
use cad_protocol::methods::shape as psh;
use cad_topo::{Element, ElementId, Kind, NamedShape, Origin, Origins};
use std::collections::HashMap;

/// Whether there is anything to edit in a feature: not in what keeps bodies
/// with no history, nor in an assembly's own objects.
fn has_something_to_edit(f: &Feature) -> bool {
    !matches!(
        f,
        Feature::Import(_) | Feature::Base(_) | Feature::Component(_) | Feature::Mate(_)
    )
}

/// What each feature asked of so far read of the model.
#[derive(Default)]
struct Read<'a> {
    shapes: HashMap<u64, Vec<&'a NamedShape>>,
    /// Where each feature's last element was found: its neighbours are there.
    last: HashMap<u64, usize>,
}

impl<'a> Read<'a> {
    fn find(
        &mut self,
        doc: &'a Document<Feature>,
        built: &'a BuiltAs,
        f: u64,
        id: ElementId,
    ) -> Option<(&'a NamedShape, Element)> {
        let shapes = self
            .shapes
            .entry(f)
            .or_insert_with(|| read_by(doc, built, ObjectId(f)));
        let face = |s: &'a NamedShape| {
            let n = s.index_of(Kind::Face, id)?;
            Some((s, *s.element(Kind::Face, n)?))
        };
        let last = self.last.entry(f).or_default();
        if let Some(found) = shapes.get(*last).and_then(|s| face(s)) {
            return Some(found);
        }
        let (at, found) = shapes
            .iter()
            .enumerate()
            .find_map(|(i, s)| Some((i, face(s)?)))?;
        *last = at;
        Some(found)
    }
}

/// What feature `f` read of the model, as it was before it: what the features
/// it copies added or cut, then the bodies it worked on.
fn read_by<'a>(doc: &'a Document<Feature>, built: &'a BuiltAs, f: ObjectId) -> Vec<&'a NamedShape> {
    let Some(o) = doc.get(f) else {
        return vec![];
    };
    let copied = o
        .data
        .copies_features()
        .iter()
        .filter_map(|c| copied_of(built.get(c)?.result.as_ref().ok()?));
    copied
        .chain(
            crate::part::fold(doc, built, Upto::Before(f))
                .iter()
                .map(|b| &b.shape),
        )
        .collect()
}

/// `o` as the protocol says it: none where there is nothing to edit in what
/// was copied, and the face opens what made it.
fn said(d: &Doc, o: &Origin) -> Option<psh::Opens> {
    let made = d.model.doc.get(ObjectId(o.feature))?;
    if !has_something_to_edit(&made.data) {
        return None;
    }
    // the newest first, however the pieces of a joined face came
    let order = d.model.doc.order();
    let mut by: Vec<(usize, ObjectId)> = o
        .copied_by
        .iter()
        .filter_map(|c| {
            let id = ObjectId(*c);
            Some((order.iter().position(|x| *x == id)?, id))
        })
        .collect();
    by.sort_unstable_by_key(|(at, _)| std::cmp::Reverse(*at));
    Some(psh::Opens {
        feature: d.name_of(made.id),
        copied_by: by.into_iter().map(|(_, c)| d.name_of(c)).collect(),
    })
}

/// Finds an element as a feature read it ([`Read::find`]).
pub(crate) type Find<'a> = Box<dyn FnMut(u64, ElementId) -> Option<(&'a NamedShape, Element)> + 'a>;

/// Where the elements of a part came from, as `built` has it.
pub(crate) fn origins_as<'a>(
    doc: &'a Document<Feature>,
    built: &'a BuiltAs,
) -> Origins<'a, Find<'a>> {
    let mut read = Read::default();
    Origins::new(Box::new(move |f, id| read.find(doc, built, f, id)))
}

/// What a double-click opens on faces of the part, worked out together: what a
/// feature copied is looked up once, however many bodies its copies are.
pub(crate) struct Opening<'a> {
    doc: &'a Doc,
    origins: Origins<'a, Find<'a>>,
    /// A part's faces come from few places: each said once.
    known: HashMap<Origin, Option<psh::Opens>>,
}

impl<'a> Opening<'a> {
    pub(crate) fn new(doc: &'a Doc) -> Opening<'a> {
        Opening {
            doc,
            origins: origins_as(&doc.model.doc, &doc.results.built),
            known: HashMap::new(),
        }
    }

    /// What a double-click opens on each face of `shape`, in its order, where
    /// that is not the feature that made it; none for the rest.
    pub(crate) fn of(&mut self, shape: &'a NamedShape) -> Vec<Option<psh::Opens>> {
        let Opening {
            doc,
            origins,
            known,
        } = self;
        shape
            .faces
            .iter()
            .map(|face| {
                let o = origins.of(shape, face);
                if o.feature == face.made_by && o.copied_by.is_empty() {
                    return None;
                }
                known.entry(o).or_insert_with_key(|o| said(doc, o)).clone()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};

    fn call(e: &mut Engine, method: &str, params: Value) -> Value {
        e.handle(method, params)
            .unwrap_or_else(|err| panic!("{method}: {err:?}"))
            .0
    }

    /// It goes with every mesh sent, a drag's previews too: a part of
    /// thousands of copied bodies takes a fraction of what a click may take
    /// (the app's `perf::BUDGET`, a tenth of a second).
    #[test]
    fn a_big_parts_faces_are_answered_inside_the_budget() {
        let mut e = Engine::new(0);
        let doc = call(&mut e, "doc.new", json!({"label": "Big", "part": true}))["id"].clone();
        let sketch = call(
            &mut e,
            "sketch.create",
            json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
        )["sketch"]
            .clone();
        let c = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        let ops: Vec<Value> = (0..4)
            .map(|i| {
                json!({"op": "add_geometry",
                       "geometry": {"type": "line", "start": c[i], "end": c[(i + 1) % 4]}})
            })
            .collect();
        call(
            &mut e,
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": "Draw", "ops": ops}),
        );
        call(
            &mut e,
            "feature.create",
            json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1,
                "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 3.0},
                "options": {"end": "blind", "operation": "add"}}}),
        );
        let pattern = |of: Value, axis: &str, count: u32| {
            json!({"doc": doc, "call": {"tool": "feature.linear_pattern", "version": 1,
                "inputs": {"bodies": of, "direction": [{"object": axis}]},
                "params": {"spacing": 5.0, "count": count}, "options": {"of": "bodies"}}})
        };
        call(
            &mut e,
            "feature.create",
            pattern(json!([{"object": "Extrude"}]), "X_Axis", 50),
        );
        let bodies: Vec<Value> = call(&mut e, "doc.tree", json!({"doc": doc}))["part"]["bodies"]
            .as_array()
            .expect("bodies")
            .iter()
            .map(|b| json!({"object": b["id"]}))
            .collect();
        assert_eq!(bodies.len(), 50);
        let made = call(
            &mut e,
            "feature.create",
            pattern(Value::Array(bodies), "Y_Axis", 60),
        );
        assert_eq!(made["recompute"]["ok"], true, "{made}");
        let id = serde_json::from_value(doc).expect("an id");
        let d = &e.docs[&id];
        let all = d.bodies(Upto::Bar);
        assert_eq!(all.len(), 3000);
        let began = Instant::now();
        let mut opening = Opening::new(d);
        let faces: Vec<Option<psh::Opens>> =
            all.iter().flat_map(|b| opening.of(&b.shape)).collect();
        let took = began.elapsed();
        assert_eq!(faces.len(), 18_000);
        // all but the first body's, each of the extrude, a copy or a copy's copy
        let opened: Vec<&psh::Opens> = faces.iter().flatten().collect();
        assert_eq!(opened.len(), 17_994);
        assert!(opened.iter().all(|o| o.feature.as_str() == "Extrude"));
        assert_eq!(
            opened.iter().filter(|o| o.copied_by.len() == 2).count(),
            49 * 59 * 6
        );
        eprintln!("18000 faces: {took:?}");
        assert!(took < Duration::from_millis(100), "{took:?}");
    }
}
