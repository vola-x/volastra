//! Naming through real operations: a sketch's rectangles extruded and
//! filleted, then edited, with references taken and resolved. The hard
//! cases first: an edit that reorders OCCT's elements, a reference whose
//! id goes, twins, threads.

use cad_occt::{Cancel, Curve3, Kind, fillet, make_faces, prism, sketch_wires};
use cad_topo::{ElementId, NamedShape, Reference, Verdict, name, name_sketch, resolve};

const SKETCH: u64 = 1;
const EXTRUDE: u64 = 2;
const FILLET: u64 = 3;

/// A curve with its lasting tag, as a sketch keeps it.
#[derive(Clone)]
struct Tagged(u64, Curve3);

fn line(tag: u64, a: [f64; 2], b: [f64; 2]) -> Tagged {
    Tagged(
        tag,
        Curve3 {
            kind: 0,
            start: [a[0], a[1], 0.0],
            end: [b[0], b[1], 0.0],
            ..Default::default()
        },
    )
}

/// A rectangle's lines, tags `first..first + 4`, counter-clockwise.
fn rectangle(first: u64, at: [f64; 2], w: f64, h: f64) -> Vec<Tagged> {
    let [x, y] = at;
    vec![
        line(first, [x, y], [x + w, y]),
        line(first + 1, [x + w, y], [x + w, y + h]),
        line(first + 2, [x + w, y + h], [x, y + h]),
        line(first + 3, [x, y + h], [x, y]),
    ]
}

fn sketch(curves: &[Tagged]) -> NamedShape {
    let raw: Vec<Curve3> = curves.iter().map(|t| t.1.clone()).collect();
    let (wires, edge_curve) = sketch_wires(&raw).unwrap();
    let tags: Vec<u64> = edge_curve.iter().map(|c| curves[c.unwrap()].0).collect();
    name_sketch(SKETCH, wires, &tags).unwrap()
}

fn extrude(profile: &NamedShape, depth: f64) -> NamedShape {
    let faces = make_faces(&profile.shape).unwrap();
    let faces = name(EXTRUDE, "extrude.profile", &[profile], faces).unwrap();
    let solid = prism(&faces.shape, [0.0, 0.0, depth], &Cancel::new()).unwrap();
    name(EXTRUDE, "extrude.prism", &[&faces], solid).unwrap()
}

fn round(base: &NamedShape, edges: &[u32], r: f64) -> NamedShape {
    let radii = vec![r; edges.len()];
    let op = fillet(&base.shape, edges, &radii, &Cancel::new()).unwrap();
    name(FILLET, "fillet", &[base], op).unwrap()
}

/// The vertical edge at a corner (x, y), as an index of `s`.
fn vertical_at(s: &NamedShape, x: f64, y: f64) -> u32 {
    let hits: Vec<u32> = (1..=s.edges.len() as u32)
        .filter(|&i| {
            let e = &s.topology.edges[i as usize - 1];
            e.curve == 0
                && (e.start[0] - x).abs() < 1e-9
                && (e.start[1] - y).abs() < 1e-9
                && (e.end[0] - x).abs() < 1e-9
                && (e.end[1] - y).abs() < 1e-9
        })
        .collect();
    assert_eq!(hits.len(), 1, "one vertical edge at ({x}, {y})");
    hits[0]
}

fn unique(s: &NamedShape) {
    for kind in Kind::ALL {
        let mut ids: Vec<ElementId> = s.elements(kind).iter().map(|e| e.id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n, "{kind:?} ids are unique");
    }
}

#[test]
fn every_element_of_a_block_and_its_fillet_has_its_own_id() {
    let s = sketch(&rectangle(10, [0.0, 0.0], 20.0, 10.0));
    unique(&s);
    assert_eq!((s.edges.len(), s.vertices.len()), (4, 4));
    let b = extrude(&s, 5.0);
    unique(&b);
    assert_eq!((b.faces.len(), b.edges.len(), b.vertices.len()), (6, 12, 8));
    // the bottom keeps the sketch's ids: the same curves, where they were
    for e in s.edges.iter() {
        assert!(
            b.index_of(Kind::Edge, e.id).is_some(),
            "a sketch edge at the bottom"
        );
    }
    let f = round(&b, &[vertical_at(&b, 20.0, 0.0)], 2.0);
    unique(&f);
    assert_eq!(
        (f.faces.len(), f.edges.len(), f.vertices.len()),
        (7, 15, 10)
    );
    // faces the fillet only trimmed keep their ids; the round is the
    // fillet's own
    let made_by_fillet: Vec<_> = f.faces.iter().filter(|e| e.made_by == FILLET).collect();
    assert_eq!(made_by_fillet.len(), 1, "the round alone");
    for face in b.faces.iter() {
        assert!(f.index_of(Kind::Face, face.id).is_some(), "{face:?} kept");
    }
}

#[test]
fn a_width_change_keeps_the_filleted_edge() {
    let before = extrude(&sketch(&rectangle(10, [0.0, 0.0], 20.0, 10.0)), 5.0);
    let edge = vertical_at(&before, 20.0, 0.0);
    let reference = Reference::to(&before, Kind::Edge, edge).unwrap();
    let after = extrude(&sketch(&rectangle(10, [0.0, 0.0], 30.0, 10.0)), 5.0);
    let verdict = resolve(&reference, &after);
    assert_eq!(verdict, Verdict::Kept(vertical_at(&after, 30.0, 0.0)));
    // and the fillet on it builds where the corner went
    let f = round(&after, &[verdict.one().unwrap()], 2.0);
    assert!(f.shape.is_valid().unwrap());
    assert!(reference.same_kind_of_geometry(&after, verdict.one().unwrap()));
}

/// Two rectangles in one sketch, one made the smaller: their faces stay in the
/// order they were drawn in, where FreeCAD's face maker takes the bigger first. Drawn the other way about, every edge's number is
/// another. Ids go by what made the edge, not by number.
#[test]
fn a_change_that_reorders_occts_edges_keeps_every_reference() {
    let a = |w: f64, swapped: bool| {
        let mut both = [
            rectangle(10, [0.0, 0.0], w, 10.0),
            rectangle(20, [40.0, 0.0], 15.0, 10.0),
        ];
        if swapped {
            both.reverse();
        }
        extrude(&sketch(&both.concat()), 5.0)
    };
    let corner = |s: &NamedShape| vertical_at(s, 40.0 + 15.0, 0.0);
    let before = a(20.0, false);
    let old = corner(&before);
    assert_eq!(old, corner(&a(10.0, false)), "a size reorders nothing");
    let after = a(10.0, true);
    let new = corner(&after);
    assert_ne!(
        old, new,
        "the edit reorders OCCT's edges (else this test tests nothing)"
    );
    for kind in Kind::ALL {
        for i in 1..=before.elements(kind).len() as u32 {
            let r = Reference::to(&before, kind, i).unwrap();
            match resolve(&r, &after) {
                Verdict::Kept(_) => {}
                other => panic!("{kind:?}{i}: {other:?}"),
            }
        }
    }
    let r = Reference::to(&before, Kind::Edge, old).unwrap();
    assert_eq!(resolve(&r, &after), Verdict::Kept(new));
}

#[test]
fn a_reference_whose_id_went_is_found_by_geometry_or_lost_never_guessed() {
    let before = extrude(&sketch(&rectangle(10, [0.0, 0.0], 20.0, 10.0)), 5.0);
    let edge = vertical_at(&before, 20.0, 0.0);
    let r = Reference::to(&before, Kind::Edge, edge).unwrap();
    // the same rectangle drawn again (new curves, new tags), in place:
    // the id is gone, the geometry is where it was
    let redrawn = extrude(&sketch(&rectangle(50, [0.0, 0.0], 20.0, 10.0)), 5.0);
    assert!(redrawn.index_of(Kind::Edge, r.id).is_none());
    assert_eq!(
        resolve(&r, &redrawn),
        Verdict::Found(vertical_at(&redrawn, 20.0, 0.0))
    );
    // drawn again elsewhere: nothing is where it was
    let moved = extrude(&sketch(&rectangle(50, [100.0, 0.0], 20.0, 10.0)), 5.0);
    assert_eq!(resolve(&r, &moved), Verdict::Lost);
    // two faces on its plane, each covering part of where it was (a
    // reference whose box spans two blocks' tops): neither lies where it
    // was, so it is lost, never taken for the first (two that both lie where it was are ambiguous: resolution.rs)
    let mut two = rectangle(70, [0.0, 0.0], 20.0, 10.0);
    two.extend(rectangle(80, [40.0, 0.0], 20.0, 10.0));
    let blocks = extrude(&sketch(&two), 5.0);
    let top = Reference {
        kind: Kind::Face,
        id: ElementId(1),
        signature: cad_topo::Signature {
            carrier: cad_topo::Carrier::Plane {
                normal: [0.0, 0.0, 1.0],
                offset: 5.0,
            },
            low: [0.0, 0.0, 5.0],
            high: [60.0, 10.0, 5.0],
            points: vec![],
            size: 0.0,
        },
        lineage: vec![],
        turn: None,
        beside: None,
    };
    assert_eq!(resolve(&top, &blocks), Verdict::Lost);
}

/// The fillet's own elements are named by what made them and what they
/// touch, so the same fillet on the edited block names them the same.
#[test]
fn a_fillets_new_elements_keep_their_ids_through_an_edit() {
    let make = |w: f64| {
        let b = extrude(&sketch(&rectangle(10, [0.0, 0.0], w, 10.0)), 5.0);
        let e = vertical_at(&b, w, 0.0);
        round(&b, &[e], 2.0)
    };
    let (a, z) = (make(20.0), make(35.0));
    for kind in Kind::ALL {
        let mut x: Vec<ElementId> = a.elements(kind).iter().map(|e| e.id).collect();
        let mut y: Vec<ElementId> = z.elements(kind).iter().map(|e| e.id).collect();
        x.sort();
        y.sort();
        assert_eq!(x, y, "{kind:?}: the same ids, whatever the width");
    }
}

#[test]
fn naming_is_the_same_on_one_thread_and_many() {
    let build = || {
        let mut c = rectangle(10, [0.0, 0.0], 20.0, 10.0);
        c.extend(rectangle(20, [40.0, 0.0], 15.0, 10.0));
        let b = extrude(&sketch(&c), 5.0);
        let edges = [vertical_at(&b, 20.0, 0.0), vertical_at(&b, 55.0, 10.0)];
        round(&b, &edges, 1.5).ids()
    };
    let one = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap();
    let many = rayon::ThreadPoolBuilder::new()
        .num_threads(8)
        .build()
        .unwrap();
    let alone = one.install(build);
    let together: Vec<_> = many.install(|| {
        use rayon::prelude::*;
        (0..16).into_par_iter().map(|_| build()).collect()
    });
    for ids in together {
        assert_eq!(ids, alone);
    }
}

/// A full circle's edge starts and ends at one vertex (its seam): the
/// vertex is named by both ends of the one curve, and a cylinder's two
/// caps and its seam come out apart.
#[test]
fn a_circle_extruded_names_its_seam_and_caps_apart() {
    let circle = Tagged(
        7,
        Curve3 {
            kind: 1,
            centre: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            x_axis: [1.0, 0.0, 0.0],
            radius: 5.0,
            ..Default::default()
        },
    );
    let s = sketch(&[circle]);
    assert_eq!((s.edges.len(), s.vertices.len()), (1, 1));
    let c = extrude(&s, 10.0);
    unique(&c);
    assert_eq!((c.faces.len(), c.edges.len(), c.vertices.len()), (3, 3, 2));
}

/// A sketch's curves picked one by one keep their own ids in the profile
/// they make: the same edges and vertices a whole sketch's profile names,
/// so a link to the surface made of a curve (its edge, or a side the
/// extrude took from a vertex) holds however the curve was picked. A
/// curve picked comes as a piece of its sketch's wires, as `given_edge`
/// takes it. An edge given by its tag alone (a body's, a 3D sketch's
/// curve) is the profile's own, as `name_sketch` names it, and so are its
/// ends.
#[test]
fn curves_picked_one_by_one_keep_their_ids() {
    const PROFILE: u64 = 9;
    let curves = [
        line(7, [0.0, 0.0], [20.0, 0.0]),
        line(8, [20.0, 0.0], [20.0, 10.0]),
    ];
    let whole = sketch(&curves);
    let pieces: Vec<NamedShape> = (1..=whole.edges.len() as u32)
        .map(|i| {
            let made = cad_occt::sweeps::sub_shapes(&whole.shape, Kind::Edge, &[i]).unwrap();
            name(PROFILE, "profile.curve", &[&whole], made).unwrap()
        })
        .collect();
    for (piece, w) in pieces.iter().zip(whole.edges.iter()) {
        assert_eq!(piece.edges[0].id, w.id, "a piece keeps its sketch's id");
    }
    let raw: Vec<Curve3> = curves.iter().map(|t| t.1.clone()).collect();
    let (wires, edge_curve) = sketch_wires(&raw).unwrap();
    let at: Vec<usize> = edge_curve.iter().map(|c| c.unwrap()).collect();
    let fold = |s: &NamedShape| {
        let id = s.edges[0].id.0;
        ((id as u64) ^ ((id >> 64) as u64)) & ((1 << 62) - 1)
    };
    let kept: Vec<(u64, Option<&NamedShape>)> = at
        .iter()
        .map(|&i| (fold(&pieces[i]), Some(&pieces[i])))
        .collect();
    let named = cad_topo::name_curves(PROFILE, wires.clone(), &kept).unwrap();
    let ids = |s: &NamedShape, kind: Kind| -> std::collections::BTreeSet<ElementId> {
        s.elements(kind).iter().map(|e| e.id).collect()
    };
    assert_eq!(ids(&named, Kind::Edge), ids(&whole, Kind::Edge));
    assert_eq!(ids(&named, Kind::Vertex), ids(&whole, Kind::Vertex));
    assert!(named.edges.iter().all(|e| e.made_by == SKETCH));
    // the second curve alone: its edge and both its ends the sketch's, the
    // corner it shares with the first too
    let (alone, _) = sketch_wires(&raw[1..]).unwrap();
    let one = [(fold(&pieces[at[1]]), Some(&pieces[at[1]]))];
    let named = cad_topo::name_curves(PROFILE, alone, &one).unwrap();
    assert!(ids(&named, Kind::Edge).is_subset(&ids(&whole, Kind::Edge)));
    assert!(ids(&named, Kind::Vertex).is_subset(&ids(&whole, Kind::Vertex)));
    // by their tags alone: exactly as `name_sketch` names them as `PROFILE`
    let tags: Vec<u64> = at.iter().map(|&i| curves[i].0).collect();
    let as_sketch = name_sketch(PROFILE, wires.clone(), &tags).unwrap();
    let bare: Vec<(u64, Option<&NamedShape>)> = tags.iter().map(|&t| (t, None)).collect();
    let named = cad_topo::name_curves(PROFILE, wires, &bare).unwrap();
    assert_eq!(*named.edges, *as_sketch.edges);
    assert_eq!(*named.vertices, *as_sketch.vertices);
}
