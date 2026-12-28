//! What an id is made of: the feature, the
//! operation, the sources and order-free geometry, never OCCT's report
//! order, the order curves were drawn in, a thread, or a file's round trip.

mod common;
use cad_occt::Shape;
use cad_topo::{Element, ElementId, Kind, NamedShape, Verdict};
use common::*;
use rayon::prelude::*;

fn sorted_ids(s: &NamedShape) -> Vec<(Kind, ElementId)> {
    let mut v = s.ids();
    v.sort();
    v
}

/// An L-shaped plate with two holes, a fillet on its inner corner and a
/// chamfer on an outer edge: a part that touches every naming path.
fn part(order: usize) -> NamedShape {
    let mut outline = polygon(
        10,
        &[
            [0.0, 0.0],
            [40.0, 0.0],
            [40.0, 15.0],
            [15.0, 15.0],
            [15.0, 30.0],
            [0.0, 30.0],
        ],
    );
    let n = outline.len();
    outline.rotate_left(order % n);
    if order % 2 == 1 {
        outline.reverse();
    }
    let plate = extrude(2, &sketch(&outline), 6.0);
    let hole = |feature: u64, tag: u64, c: [f64; 2]| {
        extrude_by(
            feature,
            &sketch_as(feature - 1, &lifted(&[circle(tag, c, 2.5)], 7.0)),
            [0.0, 0.0, -8.0],
        )
    };
    let a = cut(30, &plate, &hole(31, 50, [30.0, 6.0]));
    let b = cut(32, &a, &hole(33, 60, [7.0, 22.0]));
    let corner = edge_between(&b, [15.0, 15.0, 0.0], [15.0, 15.0, 6.0]);
    let c = round(34, &b, &[corner], 3.0);
    let top = edge_between(&c, [0.0, 30.0, 6.0], [15.0, 30.0, 6.0]);
    bevel(35, &c, &[top], 1.0)
}

#[test]
fn ids_do_not_depend_on_the_order_or_the_direction_the_outline_was_listed_in() {
    let base = sorted_ids(&part(0));
    assert_unique(&part(0));
    for order in 1..8 {
        let s = part(order);
        assert_unique(&s);
        assert_eq!(sorted_ids(&s), base, "outline listed with turn {order}");
    }
}

#[test]
fn a_fuse_names_alike_whichever_body_comes_first() {
    let a = block(10, 10.0, 10.0, 5.0);
    let b = extrude(
        21,
        &sketch_as(20, &rectangle(30, [10.0, 2.0], 8.0, 6.0)),
        3.0,
    );
    let ab = fuse(22, &a, &b);
    let ba = fuse(22, &b, &a);
    assert_unique(&ab);
    assert_eq!(sorted_ids(&ab), sorted_ids(&ba));
    // a common as well
    let c = extrude(
        41,
        &sketch_as(40, &rectangle(50, [5.0, 0.0], 10.0, 10.0)),
        4.0,
    );
    assert_eq!(
        sorted_ids(&common(23, &a, &c)),
        sorted_ids(&common(23, &c, &a))
    );
}

#[test]
fn unrelated_parts_share_no_id_and_equal_parts_share_all() {
    let a = block(10, 20.0, 10.0, 5.0);
    let again = block(10, 20.0, 10.0, 5.0);
    assert_eq!(sorted_ids(&a), sorted_ids(&again));
    // another sketch with the same tags: other ids
    let other_sketch = extrude(
        EXTRUDE,
        &sketch_as(SKETCH + 1, &rectangle(10, [0.0, 0.0], 20.0, 10.0)),
        5.0,
    );
    // another feature for the prism
    let other_feature = extrude(
        EXTRUDE + 1,
        &sketch(&rectangle(10, [0.0, 0.0], 20.0, 10.0)),
        5.0,
    );
    for other in [&other_sketch, &other_feature] {
        let ids = a.ids();
        let theirs = other.ids();
        let shared: Vec<_> = ids.iter().filter(|x| theirs.contains(x)).collect();
        // the prism's own elements differ; a sketch's differ with the sketch
        assert!(
            shared.len() < ids.len(),
            "{} of {} shared",
            shared.len(),
            ids.len()
        );
    }
    let sk_ids: Vec<_> = a.ids();
    let sk2: Vec<_> = other_sketch.ids();
    assert!(
        sk_ids.iter().filter(|x| sk2.contains(x)).count() == 0,
        "another sketch shares no id of the part built on it"
    );
}

#[test]
fn many_builds_on_many_threads_name_alike() {
    let want = sorted_ids(&part(0));
    for threads in [1, 2, 8] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let all: Vec<_> = pool.install(|| {
            (0..16usize)
                .into_par_iter()
                .map(|i| sorted_ids(&part(i % 4)))
                .collect()
        });
        for ids in all {
            assert_eq!(ids, want, "{threads} threads");
        }
    }
}

/// The same elements in the same order: counts, adjacency, and each
/// element's place within a billionth (derived floats differ in their last
/// digit after a round trip, an element's number never may).
fn same_elements(name: &str, a: &NamedShape, b: &NamedShape) {
    let (x, y) = (&*a.topology, &*b.topology);
    assert_eq!(
        (x.solids, x.shells, x.wires),
        (y.solids, y.shells, y.wires),
        "{name}"
    );
    assert_eq!(
        (x.faces.len(), x.edges.len(), x.vertices.len()),
        (y.faces.len(), y.edges.len(), y.vertices.len()),
        "{name}"
    );
    for i in 1..=x.faces.len() as u32 {
        assert_eq!(
            x.edges_of_face(i),
            y.edges_of_face(i),
            "{name}: edges of face {i}"
        );
        let (p, q) = (&x.faces[i as usize - 1], &y.faces[i as usize - 1]);
        assert_eq!(p.surface, q.surface, "{name}: face {i}");
        assert!(
            dist(p.centre, q.centre) < 1e-9
                && dist(p.low, q.low) < 1e-9
                && dist(p.high, q.high) < 1e-9,
            "{name}: face {i}"
        );
    }
    for i in 1..=x.edges.len() as u32 {
        assert_eq!(
            x.faces_of_edge(i),
            y.faces_of_edge(i),
            "{name}: faces of edge {i}"
        );
        let (p, q) = (&x.edges[i as usize - 1], &y.edges[i as usize - 1]);
        assert_eq!(
            (p.curve, p.first_vertex, p.last_vertex),
            (q.curve, q.first_vertex, q.last_vertex),
            "{name}: edge {i}"
        );
        assert!(
            dist(p.middle, q.middle) < 1e-9 && dist(p.start, q.start) < 1e-9,
            "{name}: edge {i}"
        );
    }
    for i in 1..=x.vertices.len() as u32 {
        assert_eq!(
            x.edges_of_vertex(i),
            y.edges_of_vertex(i),
            "{name}: edges of vertex {i}"
        );
        assert!(
            dist(x.vertices[i as usize - 1], y.vertices[i as usize - 1]) < 1e-9,
            "{name}: vertex {i}"
        );
    }
}

/// A shape saved as OCCT's binary and read again is the same shape element
/// by element, so ids written beside it still sit on the elements they
/// named: for every kind of body the engine builds.
#[test]
fn a_shape_written_and_read_again_has_every_id_on_its_element() {
    let ring = revolved(
        6,
        &sketch_as(5, &rectangle(10, [10.0, 0.0], 5.0, 8.0)),
        [0.0; 3],
        [0.0, 1.0, 0.0],
        std::f64::consts::TAU,
    );
    let arc_part = revolved(
        6,
        &sketch_as(5, &rectangle(10, [10.0, 0.0], 5.0, 8.0)),
        [0.0; 3],
        [0.0, 1.0, 0.0],
        2.0,
    );
    let mirrored_part = mirrored(7, &part(0), [-5.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let moved_part = moved(8, &part(0), [100.0, -40.0, 7.5]);
    let tilted = turned(9, &part(0), [3.0, 4.0, 5.0], [1.0, 2.0, 3.0], 0.7);
    let cylinder = extrude(2, &sketch(&[circle(9, [0.0, 0.0], 5.0)]), 10.0);
    let two_bodies = fuse(
        11,
        &block(10, 10.0, 10.0, 5.0),
        &extrude(
            21,
            &sketch_as(20, &rectangle(30, [40.0, 0.0], 10.0, 10.0)),
            5.0,
        ),
    );
    for (name, s) in [
        ("part", part(0)),
        ("ring", ring),
        ("partial ring", arc_part),
        ("mirrored", mirrored_part),
        ("moved", moved_part),
        ("tilted", tilted),
        ("cylinder", cylinder),
        ("two bodies", two_bodies),
    ] {
        let bytes = s.shape.to_binary().unwrap();
        let back = Shape::from_binary(&bytes).unwrap();
        let reopened = NamedShape::from_parts(
            back,
            s.faces.clone(),
            s.edges.clone(),
            s.vertices.clone(),
            (*s.derivation).clone(),
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        same_elements(name, &reopened, &s);
        assert_eq!(reopened.ids(), s.ids(), "{name}");
        for (k, i, v) in verdicts(&s, &reopened) {
            assert_eq!(v, Verdict::Kept(i), "{name}: {k:?}{i}");
        }
        assert_unique(&reopened);
    }
}

/// Ids written to a file and read back are the ids: through JSON text.
#[test]
fn elements_written_to_json_come_back_exact() {
    let s = part(0);
    for list in [&s.faces, &s.edges, &s.vertices] {
        let text = serde_json::to_string(&**list).unwrap();
        let back: Vec<Element> = serde_json::from_str(&text).unwrap();
        assert_eq!(&back, &**list);
    }
    let text = serde_json::to_string(&*s.derivation).unwrap();
    let back: std::collections::BTreeMap<ElementId, cad_topo::Derivation> =
        serde_json::from_str(&text).unwrap();
    assert_eq!(back, *s.derivation);
    // an ambiguous flag is written only where it is set
    let cube = NamedShape::roots(3, block(10, 10.0, 10.0, 10.0).shape.clone()).unwrap();
    let text = serde_json::to_string(&*cube.faces).unwrap();
    assert!(text.contains("\"ambiguous\":true"));
    let plain = serde_json::to_string(&*s.faces).unwrap();
    assert!(!plain.contains("ambiguous"));
}

#[test]
fn ids_that_do_not_fit_a_shape_are_refused_in_words_never_attached() {
    let s = block(10, 20.0, 10.0, 5.0);
    let r = NamedShape::from_parts(
        s.shape.clone(),
        s.faces[1..].to_vec(),
        s.edges.clone(),
        s.vertices.clone(),
        (*s.derivation).clone(),
    );
    let e = r.unwrap_err().to_string();
    assert!(e.contains("5 faces") && e.contains("6, 12, 8"), "{e}");
    let r = NamedShape::from_parts(
        s.shape.clone(),
        s.faces.clone(),
        s.edges.clone(),
        vec![],
        Default::default(),
    );
    assert!(r.is_err());
    // the wrong sketch tags
    let w = cad_occt::sketch_wires(&[
        line(1, [0.0, 0.0], [1.0, 0.0]).1,
        line(2, [1.0, 0.0], [1.0, 1.0]).1,
    ])
    .unwrap()
    .0;
    assert!(cad_topo::name_sketch(1, w, &[1]).is_err());
}

/// An import read again from its bytes is named as the first read.
#[test]
fn an_import_read_again_from_its_bytes_is_named_alike() {
    for s in [
        part(0),
        revolved(
            6,
            &sketch_as(5, &rectangle(10, [10.0, 0.0], 5.0, 8.0)),
            [0.0; 3],
            [0.0, 1.0, 0.0],
            2.0,
        ),
    ] {
        let first = NamedShape::roots(77, s.shape.clone()).unwrap();
        let bytes = s.shape.to_binary().unwrap();
        let second = NamedShape::roots(77, Shape::from_binary(&bytes).unwrap()).unwrap();
        assert_eq!(first.ids(), second.ids());
        assert_unique(&second);
    }
}
