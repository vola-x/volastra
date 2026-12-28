//! An edit builds what it changed and keeps the rest: two
//! blocks apart, both cut in two by a plane, and a pocket in the second. What
//! is kept is told by the shape itself, the very one it was; what the edit
//! leaves is held to building everything again.

mod common;

use cad_features::attach::{Method, PlaneMethod};
use cad_features::{
    Built, Cut, CutMode, Datum, DatumRef, End, Extrude, Feature, Library, Operation, Standard,
};
use cad_model::{Model, ObjectId, Results, rebuild};
use cad_topo::NamedShape;
use common::*;

struct Part {
    model: Model<Feature>,
    results: Results<Built>,
    first: ObjectId,
    second: ObjectId,
    plane: ObjectId,
    cut: ObjectId,
    pocket: ObjectId,
}

impl Part {
    fn new() -> Part {
        let mut model: Model<Feature> = Model::new();
        model.begin("Part").unwrap();
        let mut at = 0;
        let mut add = |model: &mut Model<Feature>, name: &str, f: Feature| {
            at += 1;
            model.add(name, &format!("{name}{at}"), f, Some(at - 1))
        };
        let block = |x: f64| Feature::Sketch(sketch_on(at_plane(0.0), rect(x, 0.0, 20.0, 20.0)));
        let s1 = add(&mut model, "Sketch", block(0.0));
        let first = add(
            &mut model,
            "Extrude",
            Feature::Extrude(Extrude::blind(s1, 10.0)),
        );
        let s2 = add(&mut model, "Sketch", block(100.0));
        let second = add(
            &mut model,
            "Extrude",
            Feature::Extrude(Extrude::blind(s2, 10.0)),
        );
        let plane = add(
            &mut model,
            "Plane",
            Feature::Datum(Datum {
                method: Method::Plane(PlaneMethod::Offset),
                refs: vec![DatumRef::Standard {
                    which: Standard::XyPlane,
                }],
                value: 5.0,
                fixed: None,
                axes: None,
            }),
        );
        let cut = add(
            &mut model,
            "Cut",
            Feature::Cut(Cut {
                bases: vec![first, second, plane],
                mode: CutMode::Standard,
                tool: Some(cad_features::Pick::Datum { datum: plane }),
                bodies: vec![first, second],
                delete: vec![],
                deleted: vec![],
                along: None,
            }),
        );
        // from the top face of the second block, 2 deep
        let s3 = add(
            &mut model,
            "Sketch",
            Feature::Sketch(sketch_on(at_plane(0.0), rect(105.0, 5.0, 5.0, 5.0))),
        );
        let pocket = add(
            &mut model,
            "Extrude",
            Feature::Extrude(Extrude {
                bases: vec![cut],
                operation: Operation::Cut,
                ..Extrude::blind(s3, 2.0)
            }),
        );
        model.set_tip(Some(pocket));
        model.commit().unwrap();
        let mut p = Part {
            model,
            results: Results::default(),
            first,
            second,
            plane,
            cut,
            pocket,
        };
        p.rebuild();
        p
    }

    fn rebuild(&mut self) {
        let library = Library::after(Default::default(), &self.results);
        let report = rebuild(&self.model.doc, &library, &mut self.results, &|| false);
        assert!(report.failed.is_empty(), "{report:?}");
    }

    fn edit(&mut self, id: ObjectId, change: impl FnOnce(&mut cad_model::Object<Feature>)) {
        self.model.begin("Edit").unwrap();
        self.model.set(id, change).unwrap();
        self.model.commit().unwrap();
        self.rebuild();
    }

    /// The bodies after `f`, by id: which shape each is.
    fn after(&self, f: ObjectId) -> Vec<(ObjectId, NamedShape)> {
        let built = self.results.ok(f).expect("built");
        let bodies = built.bodies().expect("bodies");
        bodies.iter().map(|b| (b.id, b.shape.clone())).collect()
    }

    /// The halves of the block `f` left by `after`: that one's body, and the
    /// one the Cut made of it.
    fn halves(&self, after: ObjectId, f: ObjectId) -> Vec<NamedShape> {
        let x = if f == self.first {
            0.0..50.0
        } else {
            50.0..200.0
        };
        self.after(after)
            .into_iter()
            .map(|(_, s)| s)
            .filter(|s| x.contains(&s.topology.vertices[0][0]))
            .collect()
    }

    /// What the edits left is what building all of it leaves.
    fn holds(&self) {
        let mut afresh = Results::default();
        rebuild(&self.model.doc, &Library::default(), &mut afresh, &|| false);
        for id in self.model.doc.order() {
            let (a, b) = (self.results.ok(*id), afresh.ok(*id));
            assert_eq!(a.is_some(), b.is_some(), "{id:?}");
            let (Some(a), Some(b)) = (a.and_then(|r| r.bodies()), b.and_then(|r| r.bodies()))
            else {
                continue;
            };
            assert_eq!(a.len(), b.len(), "{id:?}");
            for (a, b) in a.iter().zip(b.iter()) {
                assert_eq!((a.id, a.changed_by, a.from), (b.id, b.changed_by, b.from));
                assert_eq!(a.shape.faces, b.shape.faces);
                assert!(a.shape.shape.same_to_the_bit(&b.shape.shape), "{id:?}");
            }
        }
    }
}

fn at_plane(z: f64) -> cad_features::Plane {
    at(z)
}

fn height(h: f64) -> impl FnOnce(&mut cad_model::Object<Feature>) {
    move |o| {
        let Feature::Extrude(x) = &mut o.data else {
            panic!("an extrude")
        };
        x.end = End::Blind { length: h };
    }
}

fn all_the_same(a: &[NamedShape], b: &[NamedShape]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.shares(b))
}

fn none_the_same(a: &[NamedShape], b: &[NamedShape]) -> bool {
    a.iter().all(|a| b.iter().all(|b| !a.shares(b)))
}

#[test]
fn an_edit_of_one_block_leaves_the_other_as_it_was() {
    let mut p = Part::new();
    let (first, second, cut, pocket) = (p.first, p.second, p.cut, p.pocket);
    let (one, two) = (p.halves(cut, first), p.halves(cut, second));
    let pocketed = p.halves(pocket, second);
    assert_eq!((one.len(), two.len(), pocketed.len()), (2, 2, 2));
    // (lower, not taller: the plane's face is made to cross the box round every
    // body, so one that grows it is another tool, and both blocks are cut anew)
    p.edit(first, height(8.0));
    assert!(none_the_same(&p.halves(cut, first), &one));
    assert!(all_the_same(&p.halves(cut, second), &two));
    assert!(all_the_same(&p.halves(pocket, second), &pocketed));
    // what the pocket passes on is the first block as it is now
    assert!(all_the_same(
        &p.halves(pocket, first),
        &p.halves(cut, first)
    ));
    p.holds();
    // and back
    p.model.undo().unwrap();
    p.rebuild();
    assert!(all_the_same(&p.halves(cut, first), &one));
    p.holds();
}

/// A body cut apart keeps every piece of it: its pieces are
/// told by what they were made from, not numbered, so whether it came apart is
/// asked of the pieces, and the one that kept its id is not taken for all of it.
#[test]
fn a_block_cut_apart_keeps_its_pieces_as_the_other_is_edited() {
    let mut p = Part::new();
    let (first, second, pocket) = (p.first, p.second, p.pocket);
    // a groove across both blocks, right through
    p.model.begin("Groove").unwrap();
    let across = sketch_on(at_plane(0.0), rect(-10.0, 9.0, 160.0, 2.0));
    let order = p.model.doc.order().len();
    let sketch = p
        .model
        .add("Sketch", "Across", Feature::Sketch(across), Some(order));
    let groove = p.model.add(
        "Extrude",
        "Groove",
        Feature::Extrude(Extrude {
            bases: vec![pocket],
            operation: Operation::Cut,
            ..Extrude::blind(sketch, 20.0)
        }),
        Some(order + 1),
    );
    p.model.set_tip(Some(groove));
    p.model.commit().unwrap();
    p.rebuild();
    let (one, two) = (p.halves(groove, first), p.halves(groove, second));
    assert_eq!((one.len(), two.len()), (4, 4));
    p.edit(first, height(8.0));
    assert_eq!(p.halves(groove, first).len(), 4);
    assert_eq!(p.halves(groove, second).len(), 4);
    p.holds();
}

#[test]
fn a_cut_by_a_plane_goes_with_the_plane() {
    let mut p = Part::new();
    let (second, plane, cut) = (p.second, p.plane, p.cut);
    let two = p.halves(cut, second);
    p.edit(plane, |o| {
        let Feature::Datum(d) = &mut o.data else {
            panic!("a plane")
        };
        d.value = 6.0;
    });
    let now = p.halves(cut, second);
    assert!(none_the_same(&now, &two));
    let mut volumes: Vec<f64> = now.iter().map(|s| s.shape.volume().unwrap()).collect();
    volumes.sort_by(f64::total_cmp);
    assert!(close(volumes[0], 1600.0, 1e-6) && close(volumes[1], 2400.0, 1e-6));
    p.holds();
}

#[test]
fn a_cut_goes_with_its_plane_suppressed() {
    let mut p = Part::new();
    let (plane, cut) = (p.plane, p.cut);
    p.edit(plane, |o| o.suppressed = true);
    assert!(p.results.ok(cut).is_none());
    p.holds();
    p.edit(plane, |o| o.suppressed = false);
    assert!(p.results.ok(cut).is_some());
    p.holds();
}

#[test]
fn a_rebuild_keeps_nothing() {
    let mut p = Part::new();
    let (second, cut) = (p.second, p.cut);
    let two = p.halves(cut, second);
    let library = Library::after(Default::default(), &p.results);
    let run = cad_model::Run {
        force: true,
        ..Default::default()
    };
    cad_model::run(&p.model.doc, &library, &mut p.results, &run);
    let now = p.halves(cut, second);
    assert!(none_the_same(&now, &two));
    assert!(
        now.iter()
            .zip(&two)
            .all(|(a, b)| a.shape.same_to_the_bit(&b.shape))
    );
}
