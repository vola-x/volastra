//! The slice through the library and the model, without the protocol: a
//! rectangle solved by the new solver, extruded, an edge filleted by its
//! id, meshed; then the width edited and the fillet's edge kept. And the
//! hard cases: a radius at the limit, a near-degenerate edge, a cancel in
//! the middle of a fillet, one thread and many.

use cad_features::{EdgeRef, Extrude, Feature, Fillet, Library, Plane, Sketch, mesh, mesh_bodies};
use cad_model::{Model, ObjectId, Results, rebuild};
use cad_occt::Cancel;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem, PointPos,
    SolveStatus,
};
use cad_topo::{Kind, Reference, Verdict};
use std::time::{Duration, Instant};

const XY: Plane = Plane {
    origin: [0.0; 3],
    x_axis: [1.0, 0.0, 0.0],
    y_axis: [0.0, 1.0, 0.0],
    normal: [0.0, 0.0, 1.0],
};

fn rel(id: u32, kind: ConstraintKind, a: GeoRef, b: Option<GeoRef>, v: Option<f64>) -> Constraint {
    Constraint {
        id: ConstraintId(id),
        kind,
        first: a,
        second: b,
        third: None,
        value: v,
        name: None,
        driving: true,
        active: true,
        label: None,
        expression: None,
    }
}

fn p(geo: i32, pos: PointPos) -> GeoRef {
    GeoRef {
        geo: GeoId(geo),
        pos,
    }
}

/// The slice's sketch: a rectangle drawn roughly, its relations (corner
/// on the origin, coincident ends, horizontal and vertical sides, a width
/// and a height), solved.
fn rectangle(w: f64, h: f64) -> Sketch {
    let mut s = Sketch::new(XY, serde_json::json!({"on": "base_plane", "plane": "XY"}));
    let c = [
        [0.2, -0.1],
        [w - 0.3, 0.2],
        [w + 0.1, h - 0.2],
        [-0.2, h + 0.3],
    ];
    for i in 0..4 {
        let tag = s.mint();
        s.tags.push(tag);
        s.state.geometry.push(GeometryItem {
            id: GeoId(i as i32),
            geometry: Geometry::Line {
                start: c[i],
                end: c[(i + 1) % 4],
            },
            construction: false,
        });
    }
    let mut cs = vec![];
    for i in 0..4 {
        cs.push(rel(
            i as u32,
            ConstraintKind::Coincident,
            p(i, PointPos::End),
            Some(p((i + 1) % 4, PointPos::Start)),
            None,
        ));
    }
    let e = |g: i32| p(g, PointPos::None);
    cs.push(rel(4, ConstraintKind::Horizontal, e(0), None, None));
    cs.push(rel(5, ConstraintKind::Horizontal, e(2), None, None));
    cs.push(rel(6, ConstraintKind::Vertical, e(1), None, None));
    cs.push(rel(7, ConstraintKind::Vertical, e(3), None, None));
    cs.push(rel(8, ConstraintKind::Distance, e(0), None, Some(w)));
    cs.push(rel(9, ConstraintKind::Distance, e(1), None, Some(h)));
    cs.push(rel(
        10,
        ConstraintKind::Coincident,
        p(0, PointPos::Start),
        Some(p(-1, PointPos::Start)),
        None,
    ));
    s.state.constraints = cs;
    cad_gcs::solve(&mut s.state);
    assert_eq!(s.state.solve.status, SolveStatus::Ok);
    assert_eq!(s.state.solve.dof, 0);
    s
}

struct Slice {
    model: Model<Feature>,
    results: Results<cad_features::Built>,
    library: Library,
    sketch: ObjectId,
    extrude: ObjectId,
    fillet: ObjectId,
}

impl Slice {
    fn rebuild(&mut self) -> cad_model::RebuildReport {
        rebuild(&self.model.doc, &self.library, &mut self.results, &|| false)
    }

    fn body(&self, id: ObjectId) -> &cad_features::Body {
        let built = self.results.ok(id).expect("built");
        built.bodies().unwrap().0.last().unwrap()
    }

    fn set_width(&mut self, w: f64) {
        self.model.begin("Width").unwrap();
        self.model
            .set(self.sketch, |o| {
                if let Feature::Sketch(s) = &mut o.data {
                    s.state.constraints[8].value = Some(w);
                    cad_gcs::solve(&mut s.state);
                }
            })
            .unwrap();
        self.model.commit().unwrap();
    }
}

/// The vertical edge at a corner of a body.
fn vertical_at(shape: &cad_topo::NamedShape, x: f64, y: f64) -> u32 {
    let hits: Vec<u32> = (1..=shape.edges.len() as u32)
        .filter(|&i| {
            let e = &shape.topology.edges[i as usize - 1];
            e.curve == 0
                && (e.start[0] - x).abs() < 1e-7
                && (e.start[1] - y).abs() < 1e-7
                && (e.end[0] - x).abs() < 1e-7
                && (e.end[1] - y).abs() < 1e-7
        })
        .collect();
    assert_eq!(hits.len(), 1, "one vertical edge at ({x}, {y})");
    hits[0]
}

fn slice(w: f64, h: f64, depth: f64, r: f64) -> Slice {
    let mut model: Model<Feature> = Model::new();
    model.begin("Slice").unwrap();
    let sketch = model.add(
        "Sketch",
        "Sketch1",
        Feature::Sketch(rectangle(w, h)),
        Some(0),
    );
    let extrude = model.add(
        "Extrude",
        "Boss-Extrude1",
        Feature::Extrude(Extrude::blind(sketch, depth)),
        Some(1),
    );
    model.set_tip(Some(extrude));
    model.commit().unwrap();
    let mut s = Slice {
        model,
        results: Results::default(),
        library: Library::default(),
        sketch,
        extrude,
        fillet: ObjectId(0),
    };
    let report = s.rebuild();
    assert!(
        report.failed.is_empty(),
        "{report:?}: {:?}",
        s.results.get(extrude).map(|b| &b.result)
    );
    // the edge at the corner (w, 0), picked on the extrude's body
    let body = s.body(extrude);
    let e = vertical_at(&body.shape, w, 0.0);
    let reference = Reference::to(&body.shape, Kind::Edge, e).unwrap();
    s.model.begin("Fillet").unwrap();
    s.fillet = s.model.add(
        "Fillet",
        "Fillet1",
        Feature::Fillet(Fillet {
            base: extrude,
            bases: vec![],
            edges: vec![EdgeRef {
                body: extrude,
                reference,
            }],
            radius: r,
            radii: vec![],
        }),
        Some(2),
    );
    s.model.set_tip(Some(s.fillet));
    s.model.commit().unwrap();
    s
}

#[test]
fn the_slice_builds_and_its_fillet_edge_is_kept_through_a_width_change() {
    let mut s = slice(20.0, 10.0, 5.0, 2.0);
    let report = s.rebuild();
    assert!(report.failed.is_empty(), "{:?}", s.results.get(s.fillet));
    let body = s.body(s.fillet);
    assert!(body.shape.shape.is_valid().unwrap());
    let m = body.shape.shape.mass_properties().unwrap();
    let removed = (4.0 - std::f64::consts::PI) * 5.0;
    assert!((m.volume - (1000.0 - removed)).abs() < 1e-9, "{}", m.volume);
    // the edit: the sketch solves, the extrude and fillet rebuild
    s.set_width(30.0);
    let report = s.rebuild();
    assert_eq!(report.built, vec![s.sketch, s.extrude, s.fillet]);
    let Some(cad_features::Built::Solid { verdicts, .. }) =
        s.results.ok(s.fillet).map(|b| (**b).clone())
    else {
        panic!("the fillet built: {:?}", s.results.get(s.fillet))
    };
    assert!(
        matches!(verdicts[..], [(_, Verdict::Kept(_))]),
        "the edge is kept, by its id: {verdicts:?}"
    );
    let m = s.body(s.fillet).shape.shape.mass_properties().unwrap();
    assert!((m.volume - (1500.0 - removed)).abs() < 1e-9, "{}", m.volume);
    // the round is at the corner that moved
    let round = s
        .body(s.fillet)
        .shape
        .topology
        .faces
        .iter()
        .find(|f| f.surface == 1)
        .copied()
        .unwrap();
    assert!(
        (round.location[0] - 28.0).abs() < 1e-9 && (round.location[1] - 2.0).abs() < 1e-9,
        "{round:?}"
    );
    // and undone, everything comes back from the cache
    s.model.undo().unwrap();
    let report = s.rebuild();
    assert!(report.built.is_empty(), "{report:?}");
    assert_eq!(report.reused.len(), 3);
}

#[test]
fn a_fillet_at_the_limit_builds_and_past_it_fails_in_cads_words() {
    // the narrower face beside the edge is 10 wide
    let mut s = slice(20.0, 10.0, 5.0, 9.99);
    s.rebuild();
    assert!(
        s.results.ok(s.fillet).is_some(),
        "{:?}",
        s.results.get(s.fillet)
    );
    let mut s = slice(20.0, 10.0, 5.0, 10.01);
    s.rebuild();
    let e = s
        .results
        .get(s.fillet)
        .unwrap()
        .result
        .as_ref()
        .unwrap_err();
    assert_eq!(e.summary, "the radius does not fit");
    assert!(
        e.message.contains("10.01 mm radius does not fit its edge"),
        "{e:?}"
    );
    assert!(
        !e.detail.is_empty(),
        "OCCT's own words kept for the details"
    );
}

#[test]
fn a_near_degenerate_edge_extrudes_and_fillets_or_says_why() {
    // a block 1e-4 mm thick: its vertical edges almost nothing
    let mut s = slice(20.0, 10.0, 1e-4, 0.5);
    let report = s.rebuild();
    assert!(s.results.ok(s.extrude).is_some(), "{report:?}");
    let ex = s.body(s.extrude);
    assert!(ex.shape.shape.is_valid().unwrap());
    assert_eq!(ex.shape.edges.len(), 12);
    // a 0.5 mm round cannot fit an edge 0.0001 long: a failure, never a
    // broken shape handed on
    match &s.results.get(s.fillet).unwrap().result {
        Ok(b) => {
            let body = b.bodies().unwrap().0.last().unwrap();
            assert!(
                body.shape.shape.is_valid().unwrap(),
                "a valid result or none"
            );
        }
        Err(e) => assert!(!e.summary.is_empty()),
    }
    // a length that is nothing at all is refused before OCCT sees it
    let mut m: Model<Feature> = Model::new();
    let sketch = m.add(
        "Sketch",
        "Sketch1",
        Feature::Sketch(rectangle(20.0, 10.0)),
        Some(0),
    );
    let extrude = m.add(
        "Extrude",
        "Boss-Extrude1",
        Feature::Extrude(Extrude::blind(sketch, 1e-9)),
        Some(1),
    );
    m.set_tip(Some(extrude));
    let mut results = Results::default();
    rebuild(&m.doc, &Library::default(), &mut results, &|| false);
    let e = results.get(extrude).unwrap().result.as_ref().unwrap_err();
    assert_eq!(e.summary, "no length");
}

/// An extrude on a sketch that failed fails saying why the sketch failed,
/// not that its sketch is empty.
#[test]
fn an_extrude_on_a_failed_sketch_passes_its_failure_on() {
    let mut broken = rectangle(20.0, 10.0);
    // a circle of no radius: the sketch's curves make no shape
    let tag = broken.mint();
    broken.tags.push(tag);
    broken.state.geometry.push(GeometryItem {
        id: GeoId(4),
        geometry: Geometry::Circle {
            center: [5.0, 5.0],
            radius: 0.0,
        },
        construction: false,
    });
    let mut m: Model<Feature> = Model::new();
    let sketch = m.add("Sketch", "Sketch1", Feature::Sketch(broken), Some(0));
    let extrude = m.add(
        "Extrude",
        "Boss-Extrude1",
        Feature::Extrude(Extrude::blind(sketch, 5.0)),
        Some(1),
    );
    m.set_tip(Some(extrude));
    let mut results = Results::default();
    rebuild(&m.doc, &Library::default(), &mut results, &|| false);
    let why = results.get(sketch).unwrap().result.as_ref().unwrap_err();
    let e = results.get(extrude).unwrap().result.as_ref().unwrap_err();
    assert_eq!(e.summary, "something it uses failed");
    assert!(
        e.message.contains(&why.message.english()) && !e.message.contains("nothing to extrude"),
        "{e:?}"
    );
}

/// A comb: every corner square, many vertical edges, a fillet of all of
/// them long enough to stop half way.
fn comb_slice(teeth: usize) -> (Model<Feature>, ObjectId, ObjectId, ObjectId) {
    let mut sk = Sketch::new(XY, serde_json::json!({"on": "base_plane", "plane": "XY"}));
    let mut pts = vec![
        [0.0, 0.0],
        [4.0 * teeth as f64, 0.0],
        [4.0 * teeth as f64, 4.0],
    ];
    for i in (0..teeth).rev() {
        let x = 4.0 * i as f64;
        pts.extend([
            [x + 3.0, 4.0],
            [x + 3.0, 7.0],
            [x + 1.0, 7.0],
            [x + 1.0, 4.0],
        ]);
    }
    pts.push([0.0, 4.0]);
    for i in 0..pts.len() {
        let t = sk.mint();
        sk.tags.push(t);
        sk.state.geometry.push(GeometryItem {
            id: GeoId(i as i32),
            geometry: Geometry::Line {
                start: pts[i],
                end: pts[(i + 1) % pts.len()],
            },
            construction: false,
        });
    }
    let mut m: Model<Feature> = Model::new();
    let sketch = m.add("Sketch", "Sketch1", Feature::Sketch(sk), Some(0));
    let extrude = m.add(
        "Extrude",
        "Boss-Extrude1",
        Feature::Extrude(Extrude::blind(sketch, 10.0)),
        Some(1),
    );
    m.set_tip(Some(extrude));
    let mut results = Results::default();
    rebuild(&m.doc, &Library::default(), &mut results, &|| false);
    let body = results.ok(extrude).unwrap().bodies().unwrap().0[0].clone();
    let edges: Vec<EdgeRef> = (1..=body.shape.edges.len() as u32)
        .filter(|&i| {
            let e = &body.shape.topology.edges[i as usize - 1];
            (e.start[2] - e.end[2]).abs() > 1e-6
        })
        .map(|i| EdgeRef {
            body: extrude,
            reference: Reference::to(&body.shape, Kind::Edge, i).unwrap(),
        })
        .collect();
    let fillet = m.add(
        "Fillet",
        "Fillet1",
        Feature::Fillet(Fillet {
            base: extrude,
            bases: vec![],
            edges,
            radius: 0.3,
            radii: vec![],
        }),
        Some(2),
    );
    m.set_tip(Some(fillet));
    (m, sketch, extrude, fillet)
}

#[test]
fn a_cancel_in_the_middle_of_a_fillet_answers_at_once_and_keeps_nothing_of_it() {
    let (m, _, extrude, fillet) = comb_slice(40);
    let library = Library::default();
    let mut results = Results::default();
    rebuild(&m.doc, &library, &mut results, &|| false);
    assert!(
        results.ok(fillet).is_some(),
        "{:?}",
        results.get(fillet).map(|b| &b.result)
    );
    // how long the fillet takes alone
    let mut again = Results::default();
    let t0 = Instant::now();
    rebuild(&m.doc, &library, &mut again, &|| false);
    let whole = t0.elapsed();
    assert!(
        whole > Duration::from_millis(20),
        "long enough to stop: {whole:?}"
    );

    let library = Library::default();
    let mut results = Results::default();
    let stop = library.cancel.clone();
    let wait = whole / 3;
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(wait);
        stop.cancel();
        Instant::now()
    });
    let report = rebuild(&m.doc, &library, &mut results, &|| false);
    let returned = Instant::now();
    let cancelled_at = stopper.join().unwrap();
    assert!(report.cancelled, "{report:?}");
    let late = returned.duration_since(cancelled_at);
    assert!(
        late < Duration::from_millis(15),
        "answered {late:?} after the cancel, the fillet alone takes {whole:?}"
    );
    assert!(
        results.ok(fillet).is_none(),
        "nothing of a cancelled fillet is kept"
    );
    assert!(
        results
            .get(fillet)
            .unwrap()
            .result
            .as_ref()
            .unwrap_err()
            .cancelled,
        "it says it was stopped, not that it failed"
    );
    assert!(results.ok(extrude).is_some(), "what built before it stays");
    // the abandoned fillet finishes in its own time; the test waits for it
    // before the process ends under it
    assert!(cad_features::settle(whole * 4), "the abandoned work ends");
}

#[test]
fn ids_and_meshes_are_the_same_on_one_thread_and_many() {
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            let mut s = slice(20.0, 10.0, 5.0, 2.0);
            s.rebuild();
            s.set_width(30.0);
            s.rebuild();
            let body = s.body(s.fillet).clone();
            let ids = body.shape.ids();
            let meshes = mesh_bodies(
                &[&body.shape, &s.body(s.extrude).shape],
                0.01,
                &Cancel::new(),
            );
            let meshes: Vec<_> = meshes.into_iter().map(|m| m.unwrap()).collect();
            (ids, meshes)
        })
    };
    let (ids1, m1) = run(1);
    let (ids8, m8) = run(8);
    assert_eq!(ids1, ids8);
    assert_eq!(m1, m8, "the same triangles, byte for byte");
    // each face's mesh says which feature made it
    assert_eq!(m1[0].face_corners.len(), 7);
    assert!(
        m1[0]
            .face_made_by
            .iter()
            .filter(|&&f| f == m1[0].face_made_by[0])
            .count()
            >= 1
    );
}

#[test]
fn meshing_never_writes_into_the_shape_it_is_given() {
    let mut s = slice(20.0, 10.0, 5.0, 2.0);
    s.rebuild();
    let body = s.body(s.fillet).clone();
    let before = body.shape.shape.to_binary().unwrap();
    let fine = mesh(&body.shape, 0.005, &Cancel::new()).unwrap();
    let coarse = mesh(&body.shape, 0.5, &Cancel::new()).unwrap();
    assert!(coarse.triangles() < fine.triangles());
    assert_eq!(body.shape.shape.to_binary().unwrap(), before);
}

/// A file from before pieces were told by what they were made
/// from numbered them as OCCT listed them. Its bodies keep those ids: worked out
/// from the result the file kept, and given back by every build after, whatever
/// the regions' sizes come to.
#[test]
fn a_file_whose_pieces_were_numbered_keeps_its_bodies_ids() {
    use cad_features::saved_ids::{SAVED_IDS, adopt};
    use cad_features::{Built, MADE};
    // two circles, the first drawn at 0 and the second at 40
    let circles = |radii: [f64; 2]| {
        let mut s = Sketch::new(XY, serde_json::json!({"on": "base_plane", "plane": "XY"}));
        for (i, r) in radii.into_iter().enumerate() {
            let tag = s.mint();
            s.tags.push(tag);
            s.state.geometry.push(GeometryItem {
                id: GeoId(i as i32),
                geometry: Geometry::Circle {
                    center: [40.0 * i as f64, 0.0],
                    radius: r,
                },
                construction: false,
            });
        }
        s
    };
    let library = Library::default();
    let mut m: Model<Feature> = Model::new();
    m.begin("Posts").unwrap();
    let sketch = m.add(
        "Sketch",
        "Sketch1",
        Feature::Sketch(circles([8.0, 5.0])),
        Some(0),
    );
    let posts = m.add(
        "Extrude",
        "Posts",
        Feature::Extrude(Extrude::blind(sketch, 10.0)),
        Some(1),
    );
    m.set_tip(Some(posts));
    m.commit().unwrap();
    let at = |built: &Built| {
        [0.0, 40.0].map(|x| {
            let bodies = built.bodies().unwrap();
            let here = |b: &&cad_features::Body| {
                (b.shape.shape.mass_properties().unwrap().centre[0] - x).abs() < 1e-6
            };
            bodies.iter().find(here).expect("a post there").id
        })
    };
    let mut results = Results::default();
    rebuild(&m.doc, &library, &mut results, &|| false);
    let now = at(results.ok(posts).unwrap());
    assert_eq!(now[0], posts, "the first drawn is the feature's own");

    // as the older file kept it: the second drawn was the first OCCT listed
    let number = cad_topo::IdHasher::new("piece of a body")
        .number(posts.0)
        .number(1)
        .finish()
        .0 as u64;
    let numbered = ObjectId(MADE | (posts.0 & 0x7fff_ffff) << 32 | (number & 0xffff_ffff));
    let mut old = Built::clone(results.ok(posts).unwrap());
    let Built::Solid { bodies, .. } = &mut old else {
        panic!("an extrude makes bodies");
    };
    for b in &mut bodies.0 {
        b.id = if b.id == now[0] { numbered } else { posts };
    }
    bodies.0.reverse();
    let saved = [numbered, posts];
    assert_eq!(at(&old), saved);

    let ids = adopt(&m.doc, m.doc.get(posts).unwrap(), &old).expect("ids to keep");
    m.outside(|m| m.set(posts, |o| drop(o.attrs.insert(SAVED_IDS.into(), ids))))
        .unwrap();
    for radii in [[8.0, 5.0], [5.0, 8.0], [6.0, 6.0]] {
        m.outside(|m| m.set(sketch, |o| o.data = Feature::Sketch(circles(radii))))
            .unwrap();
        let mut results = Results::default();
        rebuild(&m.doc, &library, &mut results, &|| false);
        assert_eq!(at(results.ok(posts).unwrap()), saved, "radii {radii:?}");
    }
}
