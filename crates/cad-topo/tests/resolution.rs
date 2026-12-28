//! Resolution: what a reference finds in a later
//! result, and above all what it must not. A reference that ends up on the
//! wrong element is the worst failure naming has: every test here that
//! loses an element's id leaves another element near where it was, and
//! asks for Lost, Ambiguous or the right element, never the wrong one.

mod common;
use cad_topo::{
    Carrier, ElementId, Kind, NamedShape, Reference, Signature, Verdict, resolve, resolve_all,
};
use common::*;

fn diamond(first: u64, c: [f64; 2], h: f64) -> Vec<Tagged> {
    polygon(
        first,
        &[
            [c[0] + h, c[1]],
            [c[0], c[1] + h],
            [c[0] - h, c[1]],
            [c[0], c[1] - h],
        ],
    )
}

/// A 40 x 40 x 2 plate with up to two diamond bosses (3 high) that do not
/// touch each other: their tops lie in one plane and their boxes overlap
/// ([5, 15] x [5, 15] against [11, 21] x [10, 20]) while the bosses are
/// 2 mm apart.
fn plate_with(a: bool, b: bool) -> NamedShape {
    let mut s = block(10, 40.0, 40.0, 2.0);
    if a {
        let sk = sketch_as(20, &lifted(&diamond(100, [10.0, 10.0], 5.0), 2.0));
        s = fuse(22, &s, &extrude(21, &sk, 3.0));
    }
    if b {
        let sk = sketch_as(30, &lifted(&diamond(200, [16.0, 15.0], 5.0), 2.0));
        s = fuse(32, &s, &extrude(31, &sk, 3.0));
    }
    s
}

/// A face that is gone is `Found` on another face of the same plane whose
/// box merely overlaps the old one, and the reference moves silently.
/// Nothing lies where the boss' top was.
#[test]
fn a_gone_face_is_lost_not_found_on_a_coplanar_neighbour_whose_box_overlaps() {
    let before = plate_with(true, true);
    let after = plate_with(false, true);
    let a_top = face_at(&before, [10.0, 10.0, 5.0]);
    let r = reference(&before, Kind::Face, a_top);
    // the tops are two faces of one plane with overlapping boxes
    let b_top = face_at(&after, [16.0, 15.0, 5.0]);
    let rb = reference(&before, Kind::Face, face_at(&before, [16.0, 15.0, 5.0]));
    assert_eq!(resolve(&rb, &after), Verdict::Kept(b_top));
    assert_eq!(resolve(&r, &after), Verdict::Lost);
}

/// Every reference of the plate with both bosses, resolved on the plate
/// with one: no element is taken for two, and what is gone is Lost.
#[test]
fn references_to_gone_elements_never_pile_onto_a_survivor() {
    let before = plate_with(true, true);
    let after = plate_with(false, true);
    let refs = all_references(&before);
    let verdicts = resolve_all(&refs, &after);
    let mut taken: std::collections::BTreeMap<(Kind, u32), usize> = Default::default();
    for (r, v) in refs.iter().zip(&verdicts) {
        if let Verdict::Found(i) = v {
            *taken.entry((r.kind, *i)).or_default() += 1;
        }
    }
    // a Found means a reference whose id is gone and whose place holds
    // exactly that element: it never has company
    assert!(
        taken.values().all(|n| *n == 1),
        "two references found one element: {taken:?}"
    );
    // and A's top, side faces and edges are gone, not on B's
    for (r, v) in refs.iter().zip(&verdicts) {
        let near_a = r
            .signature
            .points
            .iter()
            .all(|p| dist(*p, [10.0, 10.0, p[2]]) < 5.0)
            && r.signature.points.iter().any(|p| p[2] > 2.5);
        if near_a && r.kind != Kind::Vertex {
            assert!(
                !matches!(v, Verdict::Found(_)),
                "{:?} of A's boss found: {v:?}",
                r.kind
            );
        }
    }
}

/// With the boss drawn again (new ids) beside one whose box overlaps, the
/// reference finds its own: the one that is where it was, the other far off.
#[test]
fn a_redrawn_face_is_found_among_coplanar_neighbours_by_where_it_was() {
    let before = plate_with(true, true);
    // the same plate, the first boss drawn again as another sketch
    let mut s = block(10, 40.0, 40.0, 2.0);
    let sk = sketch_as(50, &lifted(&diamond(500, [10.0, 10.0], 5.0), 2.0));
    s = fuse(52, &s, &extrude(51, &sk, 3.0));
    let sk = sketch_as(30, &lifted(&diamond(200, [16.0, 15.0], 5.0), 2.0));
    let after = fuse(32, &s, &extrude(31, &sk, 3.0));
    let r = reference(&before, Kind::Face, face_at(&before, [10.0, 10.0, 5.0]));
    assert!(after.index_of(Kind::Face, r.id).is_none(), "its id is gone");
    assert_eq!(
        resolve(&r, &after),
        Verdict::Found(face_at(&after, [10.0, 10.0, 5.0]))
    );
}

/// An element displaced by less than the tolerance is found; by more, lost.
/// Ids differ (two imports of different roots), so only geometry speaks.
#[test]
fn geometry_alone_finds_within_the_tolerance_and_not_beyond() {
    let b = block(10, 20.0, 10.0, 5.0);
    let was = NamedShape::roots(1, b.shape.clone()).unwrap();
    let diag = dist([0.0; 3], [20.0, 10.0, 5.0]);
    let tol = 1e-6 * diag;
    for (shift, found) in [
        (0.0, true),
        (0.3 * tol, true),
        (0.9 * tol, true),
        (3.0 * tol, false),
    ] {
        let moved = NamedShape::roots(
            2,
            cad_occt::transform(&b.shape, cad_occt::translation([0.0, 0.0, shift]), false)
                .unwrap()
                .shape,
        )
        .unwrap();
        // the top face: its plane moved by `shift` along its normal
        let top = face_at(&was, [5.0, 5.0, 5.0]);
        let r = reference(&was, Kind::Face, top);
        let v = resolve(&r, &moved);
        if found {
            assert!(
                matches!(v, Verdict::Found(i) if i == face_at(&moved, [5.0, 5.0, 5.0 + shift])),
                "moved {shift:e}: {v:?}"
            );
        } else {
            assert_eq!(v, Verdict::Lost, "moved {shift:e} (tolerance {tol:e})");
        }
    }
}

/// Two elements closer than the tolerance cannot be told apart by their
/// place: the reference says so.
#[test]
fn two_faces_within_the_tolerance_make_a_reference_ambiguous() {
    // two blocks apart, tops 1e-9 mm apart: the tolerance (1e-6 of the
    // box, at least 1e-6 mm) cannot tell their tops apart
    let a = block(10, 10.0, 10.0, 5.0);
    let mut c = rectangle(30, [0.0, 0.0], 10.0, 10.0);
    c = c.into_iter().collect();
    let b2 = extrude(41, &sketch_as(40, &c), 5.0 + 1e-9);
    let both = cad_occt::Shape::compound([&a.shape, &b2.shape]).unwrap();
    let whole = NamedShape::roots(3, both).unwrap();
    // a reference to the top of the first block, its id absent in `whole`
    // (a roots naming of another root): the two tops are both candidates
    let was = NamedShape::roots(9, a.shape.clone()).unwrap();
    let r = reference(&was, Kind::Face, face_at(&was, [5.0, 5.0, 5.0]));
    match resolve(&r, &whole) {
        Verdict::Ambiguous(v) => assert_eq!(v.len(), 2, "{v:?}"),
        other => panic!("{other:?}"),
    }
}

/// A far-off coincidence cannot make a find: the same plane and a box that
/// touches the old one only at a corner.
#[test]
fn a_gone_face_touching_a_coplanar_one_at_a_corner_is_lost() {
    // two plates side by side joined by nothing, sharing a corner point in
    // plan: one is gone in the second state
    let sq = |x: f64, y: f64| rectangle(60, [x, y], 10.0, 10.0);
    let one = extrude(61, &sketch_as(60, &sq(0.0, 0.0)), 3.0);
    let other = extrude(71, &sketch_as(70, &sq(10.0, 10.0)), 3.0);
    let both = cad_occt::Shape::compound([&one.shape, &other.shape]).unwrap();
    let before = NamedShape::roots(5, both).unwrap();
    let after = NamedShape::roots(6, other.shape.clone()).unwrap();
    let gone = face_at(&before, [5.0, 5.0, 3.0]);
    let r = reference(&before, Kind::Face, gone);
    assert_eq!(resolve(&r, &after), Verdict::Lost);
    // and its corner vertex, shared in space with the survivor's, is that
    // one: the same place is the same vertex (the plates are apart, so
    // `before` has two vertices there, one each: either is the corner)
    let corners = at(&before, Kind::Vertex, [10.0, 10.0, 3.0]);
    assert_eq!(corners.len(), 2, "a corner each");
    let corner = reference(&before, Kind::Vertex, corners[0]);
    assert!(
        matches!(resolve(&corner, &after), Verdict::Found(_)),
        "{:?}",
        resolve(&corner, &after)
    );
}

#[test]
fn an_empty_shape_loses_every_reference() {
    let b = block(10, 20.0, 10.0, 5.0);
    let none = NamedShape::roots(1, cad_occt::Shape::null()).unwrap();
    assert!(none.is_empty());
    for r in all_references(&b) {
        assert_eq!(resolve(&r, &none), Verdict::Lost);
    }
}

#[test]
fn references_outside_a_shape_are_none_not_a_panic() {
    let b = block(10, 20.0, 10.0, 5.0);
    for kind in Kind::ALL {
        let n = b.elements(kind).len() as u32;
        assert!(Reference::to(&b, kind, 0).is_none());
        assert!(Reference::to(&b, kind, n + 1).is_none());
        assert!(Reference::to(&b, kind, u32::MAX).is_none());
        assert!(cad_topo::signature(&b, kind, 0).is_none());
        assert!(b.element(kind, 0).is_none());
        assert!(b.element(kind, n + 1).is_none());
        assert!(Reference::to(&b, kind, n).is_some());
    }
}

/// Changed: the id is there and the thing is another kind of surface or
/// curve now: a plane that the reference remembers as each other kind of
/// surface, an edge as each other kind of curve.
#[test]
fn an_element_that_is_another_kind_of_thing_is_changed_never_kept() {
    let b = block(10, 20.0, 10.0, 5.0);
    let top = face_at(&b, [5.0, 5.0, 5.0]);
    let remembered = [
        Carrier::Cylinder {
            axis: [0.0, 0.0, 1.0],
            point: [0.0; 3],
            radius: 3.0,
        },
        Carrier::Cone {
            axis: [0.0, 0.0, 1.0],
            apex: [0.0; 3],
            radius: 3.0,
        },
        Carrier::Sphere {
            centre: [0.0; 3],
            radius: 3.0,
        },
        Carrier::Torus {
            axis: [0.0, 0.0, 1.0],
            centre: [0.0; 3],
            radius: 3.0,
        },
        Carrier::Other {
            kind: Kind::Face as u8,
            code: 6,
        },
    ];
    for was in remembered {
        let mut r = reference(&b, Kind::Face, top);
        r.signature.carrier = was.clone();
        assert_eq!(
            resolve(&r, &b),
            Verdict::Changed(top),
            "{was:?} against a plane"
        );
        assert!(!r.same_kind_of_geometry(&b, top));
    }
    // a plane that is a plane: kept, wherever its plane was
    let mut r = reference(&b, Kind::Face, top);
    r.signature.carrier = Carrier::Plane {
        normal: [1.0, 0.0, 0.0],
        offset: 99.0,
    };
    assert_eq!(resolve(&r, &b), Verdict::Kept(top));
    // edges: a line that is a circle now
    let e = edge_at(&b, [10.0, 0.0, 5.0]);
    let mut r = reference(&b, Kind::Edge, e);
    r.signature.carrier = Carrier::Circle {
        centre: [0.0; 3],
        axis: [0.0, 0.0, 1.0],
        radius: 2.0,
    };
    assert_eq!(resolve(&r, &b), Verdict::Changed(e));
    r.signature.carrier = Carrier::Other {
        kind: Kind::Edge as u8,
        code: 6,
    };
    assert_eq!(resolve(&r, &b), Verdict::Changed(e));
    // a vertex is a vertex
    let v = vertex_at(&b, [0.0, 0.0, 0.0]);
    let r = reference(&b, Kind::Vertex, v);
    assert_eq!(resolve(&r, &b), Verdict::Kept(v));
}

/// The same JSON, every number within a part in 10^12 (serde_json reads
/// a float a unit off in its last place unless its `float_roundtrip`
/// feature is on, which cad-files turns on and its own tests hold to
/// the bit; a tolerance of 1e-6 of the size makes a unit in the last place
/// nothing).
fn same_json(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value::*;
    match (a, b) {
        (Number(x), Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            (x - y).abs() <= 1e-12 * (1.0 + x.abs().max(y.abs()))
        }
        (Array(x), Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_json(p, q)),
        (Object(x), Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| same_json(v, w)))
        }
        _ => a == b,
    }
}

/// A reference is data: written and read back it is the same and resolves
/// alike.
#[test]
fn a_reference_survives_json() {
    let b = block(10, 20.5, 10.25, 5.125);
    let filleted = round(
        9,
        &b,
        &[edge_between(&b, [20.5, 0.0, 0.0], [20.5, 0.0, 5.125])],
        1.3,
    );
    for r in all_references(&filleted) {
        let text = serde_json::to_string(&r).unwrap();
        let back: Reference = serde_json::from_str(&text).unwrap();
        assert!(
            same_json(
                &serde_json::to_value(&back).unwrap(),
                &serde_json::to_value(&r).unwrap()
            ),
            "{text}"
        );
        assert_eq!(back.id, r.id);
        assert_eq!(resolve(&back, &filleted), resolve(&r, &filleted));
    }
    // an id is its 32 hex digits, nothing shorter
    let id = ElementId(1);
    assert_eq!(id.hex(), format!("{:032x}", 1));
    assert_eq!(ElementId::from_hex(&id.hex()), Some(id));
    assert_eq!(ElementId::from_hex("1"), None);
    assert_eq!(ElementId::from_hex(&format!("{}g", "0".repeat(31))), None);
    assert!(serde_json::from_str::<ElementId>("\"abc\"").is_err());
    let s = Signature {
        carrier: Carrier::Other { kind: 2, code: 6 },
        low: [0.0; 3],
        high: [1.0; 3],
        points: vec![],
        size: 0.0,
    };
    let text = serde_json::to_string(&s).unwrap();
    assert_eq!(serde_json::from_str::<Signature>(&text).unwrap(), s);
    // the carrier says which it is, by name
    let c = serde_json::to_value(Carrier::Plane {
        normal: [0.0, 0.0, 1.0],
        offset: 2.0,
    })
    .unwrap();
    assert_eq!(c["type"], "plane");
}

/// Parts at a kilometre and at a thousandth of a millimetre: the same
/// verdicts, the tolerance scaling with the size, the ids with neither.
#[test]
fn naming_and_resolution_hold_at_any_scale() {
    for scale in [1e-3, 1.0, 1e3] {
        let b = |w: f64| {
            let c = rectangle(10, [0.0, 0.0], w * scale, 10.0 * scale);
            let s = extrude(2, &sketch(&c), 5.0 * scale);
            let e = edge_between(&s, [w * scale, 0.0, 0.0], [w * scale, 0.0, 5.0 * scale]);
            round(3, &s, &[e], 1.0 * scale)
        };
        let (a, z) = (b(20.0), b(30.0));
        assert_unique(&a);
        let mut x = a.ids();
        let mut y = z.ids();
        x.sort();
        y.sort();
        assert_eq!(x, y, "scale {scale}: the ids do not depend on the size");
        for (k, i, v) in verdicts(&a, &z) {
            assert_eq!(v, Verdict::Kept(i), "scale {scale}: {k:?}{i}");
        }
    }
}

/// A round head with a slot across it, `off` beside its middle, turned by
/// `turn` about its own axis, `at` its foot.
fn slotted_head(at: [f64; 3], off: f64, turn: f64) -> NamedShape {
    let put = |p: [f64; 2]| {
        let (s, c) = turn.sin_cos();
        [at[0] + p[0] * c - p[1] * s, at[1] + p[0] * s + p[1] * c]
    };
    let head = extrude(
        11,
        &sketch_as(10, &lifted(&[circle(100, put([0.0; 2]), 2.0)], at[2])),
        1.0,
    );
    let wall = |x: f64, y: f64| put([x, off + y]);
    let slot = polygon(
        200,
        &[
            wall(-3.0, -0.25),
            wall(3.0, -0.25),
            wall(3.0, 0.25),
            wall(-3.0, 0.25),
        ],
    );
    let tool = extrude(21, &sketch_as(20, &lifted(&slot, at[2] + 0.6)), 1.0);
    cut(22, &head, &tool)
}

/// What a slot left of a round head's rim is found again wherever the head
/// moves, the two pieces its seam splits told apart by place alone among them; and no reference, of any kind, is put on another element.
#[test]
fn a_slotted_rims_pieces_are_kept_where_the_head_only_moved() {
    for (off, turn) in [(0.6, 0.0), (-0.7, 0.0), (0.0, 0.4), (0.3, 1.1), (0.0, 1.5)] {
        let before = slotted_head([3.0, 4.0, 10.0], off, turn);
        assert!(before.edges.iter().any(|e| e.ambiguous), "{off} {turn}");
        for by in [
            [0.0, 0.0, 2.0],
            [0.0, 0.0, 0.1],
            [-40.0, 7.5, 3.0],
            [0.5, 0.0, 0.0],
        ] {
            let after = slotted_head([3.0 + by[0], 4.0 + by[1], 10.0 + by[2]], off, turn);
            let mut rim = 0;
            for r in all_references(&before) {
                let v = resolve(&r, &after);
                let was = r.signature.points[0];
                let moved = [was[0] + by[0], was[1] + by[1], was[2] + by[2]];
                if let Some(i) = v.one() {
                    let here = one(&after, r.kind, moved);
                    assert_eq!(i, here, "{off} {turn} {by:?} {:?}: {v:?}", r.kind);
                }
                if r.kind == Kind::Edge
                    && matches!(r.signature.carrier, Carrier::Circle { .. })
                    && near(
                        [0.0, 0.0, r.signature.low[2]],
                        [0.0, 0.0, r.signature.high[2]],
                    )
                    && (r.signature.low[2] - 11.0).abs() < 1e-6
                {
                    rim += 1;
                    assert!(matches!(v, Verdict::Kept(_)), "{off} {turn} {by:?}: {v:?}");
                }
            }
            assert_eq!(rim, 3, "the rim is three pieces: {off} {turn}");
        }
    }
}

/// Turned as well as moved, or the slot moved over, its pieces are of other
/// lengths and places: one told by place alone is found only as the one that
/// sits the way round it did, never put on another.
#[test]
fn a_piece_told_by_place_is_itself_or_lost_where_the_head_turned_or_changed() {
    let (off, at) = (0.6, [3.0, 4.0, 10.0]);
    let before = slotted_head(at, off, 0.0);
    let told: Vec<Reference> = all_references(&before)
        .into_iter()
        .filter(|r| {
            let i = before.index_of(r.kind, r.id).unwrap();
            before.element(r.kind, i).unwrap().ambiguous
        })
        .collect();
    assert!(!told.is_empty());
    for (off_now, turn) in [(0.6, std::f64::consts::PI), (0.9, 0.0), (0.6, 0.15)] {
        let there = [at[0], at[1], at[2] + 2.0];
        let after = slotted_head(there, off_now, turn);
        for r in &told {
            let Some(i) = resolve(r, &after).one() else {
                continue;
            };
            let now = Reference::to(&after, r.kind, i).unwrap();
            assert_eq!(
                seat(r, at, 0.0, off),
                seat(&now, there, turn, off_now),
                "{:?} {off_now} {turn}",
                r.kind
            );
        }
    }
}

/// Where an element of a slotted head sits on it, the head's own way round:
/// towards which end of the slot, on which side of it, how high.
fn seat(r: &Reference, at: [f64; 3], turn: f64, off: f64) -> (i8, i8, i64) {
    let p = r.signature.points[0];
    let d = [p[0] - at[0], p[1] - at[1]];
    let (s, c) = turn.sin_cos();
    let side = |v: f64| if v.abs() < 1e-6 { 0 } else { v.signum() as i8 };
    (
        side(d[0] * c + d[1] * s),
        side(d[1] * c - d[0] * s - off),
        ((p[2] - at[2]) * 1e4).round() as i64,
    )
}

/// A round head with a slot across it, `r` its radius, `half` half the slot's
/// width.
fn slotted_head_of(at: [f64; 3], off: f64, turn: f64, r: f64, half: f64) -> NamedShape {
    let put = |p: [f64; 2]| {
        let (s, c) = turn.sin_cos();
        [at[0] + p[0] * c - p[1] * s, at[1] + p[0] * s + p[1] * c]
    };
    let head = extrude(
        11,
        &sketch_as(10, &lifted(&[circle(100, put([0.0; 2]), r)], at[2])),
        1.0,
    );
    let wall = |x: f64, y: f64| put([x * r, off + y]);
    let slot = polygon(
        200,
        &[
            wall(-1.5, -half),
            wall(1.5, -half),
            wall(1.5, half),
            wall(-1.5, half),
        ],
    );
    let tool = extrude(21, &sketch_as(20, &lifted(&slot, at[2] + 0.6)), 1.0);
    cut(22, &head, &tool)
}

/// The slot's four upright edges, where its walls meet the head's side: the
/// ones alike in history, length and neighbours.
fn uprights(s: &NamedShape) -> Vec<Reference> {
    all_references(s)
        .into_iter()
        .filter(|r| {
            r.kind == Kind::Edge
                && matches!(r.signature.carrier, Carrier::Line { direction, .. }
                    if direction[2] > 0.999)
                && (r.signature.size - 0.4).abs() < 1e-6
        })
        .collect()
}

/// A slot's upright edges are found again wherever the head goes: moved,
/// turned about its axis, of another radius, its slot of another width or
/// moved over, each as the one it was. No reference of any
/// kind is put on another element.
#[test]
fn a_slots_upright_edges_are_kept_as_the_head_changes() {
    for (off, turn) in [(0.6, 0.0), (-0.7, 0.0), (0.0, 0.4), (0.3, 1.1), (0.0, 1.5)] {
        let before = slotted_head_of([3.0, 4.0, 10.0], off, turn, 2.0, 0.25);
        let told = uprights(&before);
        assert_eq!(told.len(), 4, "{off} {turn}");
        // (moved by, turned by, slot moved over by, radius, half the slot)
        for (by, more, over, r, half) in [
            ([0.0, 0.0, 2.0], 0.0, 0.0, 2.0, 0.25),
            ([-40.0, 7.5, 3.0], 0.0, 0.0, 2.0, 0.25),
            ([0.5, 0.0, 0.0], 0.0, 0.0, 2.0, 0.25),
            ([0.0, 0.0, 0.0], 0.0, 0.0, 2.4, 0.25),
            ([1.0, 2.0, 3.0], 0.0, 0.0, 2.4, 0.3),
            ([0.0, 0.0, 0.0], 0.0, 0.05, 2.0, 0.25),
            ([0.0, 0.0, 0.0], 0.2, 0.0, 2.0, 0.25),
            ([5.0, 0.0, 0.0], -0.3, 0.0, 2.0, 0.25),
        ] {
            let at = [3.0 + by[0], 4.0 + by[1], 10.0 + by[2]];
            let after = slotted_head_of(at, off + over, turn + more, r, half);
            // a head turned under its slot brings its seam across it: another
            // head, where one is found again only if it can be told
            let alike = seam_at(off, turn, 2.0, 0.25) == seam_at(off + over, turn + more, r, half);
            for u in &told {
                let v = resolve(u, &after);
                let Some(i) = v.one() else {
                    assert!(!alike, "{off} {turn} {by:?} {more} {over} {r}: {v:?}");
                    continue;
                };
                let now = Reference::to(&after, Kind::Edge, i).unwrap();
                assert_eq!(
                    seat(u, [3.0, 4.0, 10.0], turn, off),
                    seat(&now, at, turn + more, off + over),
                    "{off} {turn} {by:?} {more} {over} {r} {half}: {v:?}"
                );
            }
        }
    }
}

/// Where a head's seam is of its slot, the slot's own way round: towards which
/// end, and on which side of it or in it. (A circle's seam is towards +X.)
fn seam_at(off: f64, turn: f64, r: f64, half: f64) -> (bool, i8) {
    let (x, y) = (r * turn.cos(), -r * turn.sin() - off);
    (x > 0.0, (y > half) as i8 - (y < -half) as i8)
}

/// A bar 20 long whose top is at `h`, its front edges in two at `split`.
fn bar_in_two(split: Option<f64>, h: f64) -> NamedShape {
    let mut p = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
    if let Some(x) = split {
        p.insert(1, [x, 0.0]);
    }
    let bar = extrude(11, &sketch_as(10, &polygon(1, &p)), h);
    NamedShape::roots(if split.is_some() { 2 } else { 1 }, bar.shape).unwrap()
}

/// An edge whose id is gone and that nothing derives from is followed into
/// the edges end to end where it ran, moved a little, and from then on by
/// their ids wherever they go; moved further it is lost, and so is an edge
/// only part of which is there.
#[test]
fn an_edge_made_again_in_two_is_followed_end_to_end() {
    let was = bar_in_two(None, 5.0);
    let r = reference(&was, Kind::Edge, edge_at(&was, [10.0, 0.0, 5.0]));
    let now = bar_in_two(Some(12.0), 5.03);
    let pieces = |s: &NamedShape, h: f64| {
        let mut v = vec![edge_at(s, [6.0, 0.0, h]), edge_at(s, [16.0, 0.0, h])];
        v.sort_unstable();
        Verdict::Followed(v)
    };
    assert_eq!(resolve(&r, &now), pieces(&now, 5.03));
    let told = r.told_its_pieces(&now).expect("found where it ran");
    let later = bar_in_two(Some(12.0), 9.0);
    assert_eq!(resolve(&told, &later), pieces(&later, 9.0));
    assert!(told.told_its_pieces(&later).is_none(), "known by id now");
    assert_eq!(resolve(&r, &later), Verdict::Lost, "4 mm off");
    // the top edge at the back is one edge still, and past the tolerance
    let back = reference(&was, Kind::Edge, edge_at(&was, [10.0, 10.0, 5.0]));
    assert_eq!(
        resolve(&back, &now),
        Verdict::Lost,
        "one edge is not a chain"
    );
}
