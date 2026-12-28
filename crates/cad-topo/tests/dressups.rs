//! Fillets and chamfers: the round or bevel of
//! an edge is named by the edge that made it, the faces beside it are the
//! same faces trimmed, and none of it depends on the radius, on the edges'
//! order or on what was inserted before the edge was picked.

mod common;
use cad_topo::{ElementId, Kind, NamedShape, Role, Verdict, resolve};
use common::*;

const W: f64 = 20.0;
const D: f64 = 10.0;
const H: f64 = 5.0;

fn sorted_ids(s: &NamedShape) -> Vec<(Kind, ElementId)> {
    let mut v = s.ids();
    v.sort();
    v
}

fn vertical(s: &NamedShape, x: f64, y: f64, h: f64) -> u32 {
    edge_between(s, [x, y, 0.0], [x, y, h])
}

#[test]
fn a_fillets_names_do_not_depend_on_its_radius() {
    let b = block(10, W, D, H);
    let e = vertical(&b, W, 0.0, H);
    let base = round(9, &b, &[e], 0.5);
    assert_unique(&base);
    for r in [0.25, 1.0, 2.0, 4.0, 4.99, 9.99] {
        let f = round(9, &b, &[e], r);
        assert_unique(&f);
        assert_eq!(sorted_ids(&f), sorted_ids(&base), "radius {r}");
        // every element the same one: the verdicts of the first on the
        // other, by id
        for (k, i, v) in verdicts(&base, &f) {
            assert!(matches!(v, Verdict::Kept(_)), "{k:?}{i} at r={r}: {v:?}");
        }
    }
}

#[test]
fn the_faces_beside_a_fillet_are_the_same_faces_trimmed_and_the_round_is_the_fillets() {
    let b = block(10, W, D, H);
    let e = vertical(&b, W, 0.0, H);
    let f = round(9, &b, &[e], 2.0);
    assert_unique(&f);
    // all six faces are still there, as themselves
    for face in 1..=b.faces.len() as u32 {
        let r = reference(&b, Kind::Face, face);
        assert_eq!(
            resolve(&r, &f),
            Verdict::Kept(
                f.index_of(Kind::Face, b.faces[face as usize - 1].id)
                    .unwrap()
            )
        );
    }
    // the filleted edge is gone, rightly, and its round has it as its source
    let gone = reference(&b, Kind::Edge, e);
    assert_eq!(resolve(&gone, &f), Verdict::Lost);
    let round_face = f
        .faces
        .iter()
        .position(|x| x.made_by == 9)
        .expect("the round") as u32
        + 1;
    let d = &f.derivation[&f.faces[round_face as usize - 1].id];
    assert_eq!(d.role, Role::Generated);
    assert_eq!(d.sources, vec![b.edges[e as usize - 1].id]);
    // the round's two tangent edges and its two end arcs are new, and
    // named by the round and the faces they meet, not by order
    let new_edges = f.edges.iter().filter(|x| x.made_by == 9).count();
    assert_eq!(new_edges, 4, "two tangent lines, two arcs");
}

#[test]
fn the_order_of_the_edges_picked_does_not_change_a_name() {
    let b = block(10, W, D, H);
    let corners = [
        vertical(&b, 0.0, 0.0, H),
        vertical(&b, W, 0.0, H),
        vertical(&b, W, D, H),
        vertical(&b, 0.0, D, H),
    ];
    let a = round(9, &b, &corners, 1.5);
    let mut rev = corners;
    rev.reverse();
    let z = round(9, &b, &rev, 1.5);
    assert_unique(&a);
    assert_eq!(sorted_ids(&a), sorted_ids(&z));
    let mut mixed = corners;
    mixed.swap(0, 2);
    let m = round(9, &b, &mixed, 1.5);
    assert_eq!(sorted_ids(&a), sorted_ids(&m));
}

/// Three edges meeting at a corner: a vertex blend, named once, and the
/// same through a radius edit.
#[test]
fn a_corner_of_three_filleted_edges_names_its_blend_and_keeps_it_through_a_radius_edit() {
    let b = block(10, W, D, H);
    let corner = [W, D, H];
    let edges = [
        edge_between(&b, corner, [0.0, D, H]),
        edge_between(&b, corner, [W, 0.0, H]),
        edge_between(&b, corner, [W, D, 0.0]),
    ];
    let a = round(9, &b, &edges, 1.0);
    let z = round(9, &b, &edges, 2.5);
    assert_unique(&a);
    assert_unique(&z);
    assert!(a.shape.is_valid().unwrap());
    assert_eq!(a.faces.len(), 6 + 3 + 1, "the three rounds and the blend");
    assert_eq!(sorted_ids(&a), sorted_ids(&z));
    for (k, i, v) in verdicts(&a, &z) {
        assert!(matches!(v, Verdict::Kept(_)), "{k:?}{i}: {v:?}");
    }
}

/// A pocket cut before the fillet's edge is picked changes nothing of the
/// fillet's names: the edge keeps its id through the cut, so its round is
/// the same face.
#[test]
fn a_feature_inserted_before_a_fillet_leaves_the_fillets_names_alone() {
    let b = block(10, W, D, H);
    let e = vertical(&b, W, 0.0, H);
    let direct = round(9, &b, &[e], 2.0);
    // a pocket in the top, away from the edge
    let tool = extrude_by(
        31,
        &sketch_as(30, &lifted(&rectangle(40, [4.0, 3.0], 6.0, 4.0), H)),
        [0.0, 0.0, -2.0],
    );
    let pocketed = cut(32, &b, &tool);
    assert_unique(&pocketed);
    let r = reference(&b, Kind::Edge, e);
    let Verdict::Kept(e2) = resolve(&r, &pocketed) else {
        panic!(
            "the edge is kept through the pocket: {:?}",
            resolve(&r, &pocketed)
        );
    };
    let after = round(9, &pocketed, &[e2], 2.0);
    assert_unique(&after);
    // the round of the one is the round of the other
    let round_of = |s: &NamedShape| {
        s.faces
            .iter()
            .find(|f| f.made_by == 9)
            .map(|f| f.id)
            .unwrap()
    };
    assert_eq!(round_of(&direct), round_of(&after));
    // and so is every element the pocket did not touch or make
    let kept: Vec<_> = direct
        .ids()
        .into_iter()
        .filter(|x| after.ids().contains(x))
        .collect();
    assert!(
        kept.len() >= direct.ids().len() - 4,
        "{} of {}",
        kept.len(),
        direct.ids().len()
    );
}

/// An edge a feature before the dress-up split in two: the reference is
/// followed into both pieces, and the fillet rounds both.
#[test]
fn an_edge_split_before_a_fillet_is_rounded_in_both_its_pieces() {
    let b = block(10, 30.0, D, H);
    let e = edge_between(&b, [0.0, 0.0, H], [30.0, 0.0, H]);
    let r = reference(&b, Kind::Edge, e);
    let tool = extrude_by(
        31,
        &sketch_as(30, &lifted(&rectangle(40, [13.0, -1.0], 4.0, 3.0), H + 1.0)),
        [0.0, 0.0, -2.0],
    );
    let notched = cut(32, &b, &tool);
    assert_unique(&notched);
    let v = resolve(&r, &notched);
    let Verdict::Followed(pieces) = v.clone() else {
        panic!("the edge was cut in two: {v:?}");
    };
    assert_eq!(pieces.len(), 2);
    for p in &pieces {
        let e = &notched.topology.edges[*p as usize - 1];
        assert_eq!(e.curve, 0);
        assert!(
            (e.start[1]).abs() < 1e-9 && (e.end[1]).abs() < 1e-9,
            "on the front"
        );
    }
    let rounded = round(9, &notched, &pieces, 0.5);
    assert_unique(&rounded);
    assert!(rounded.shape.is_valid().unwrap());
    assert!(volume(&rounded) < volume(&notched));
}

/// A tangent chain: one edge of a rounded rectangle's top rounds all eight
/// of its edges; the rounds are named by the eight edges, not by the one
/// picked, and a different pick of the chain names the same.
#[test]
fn a_tangent_chain_is_rounded_whole_and_named_alike_from_any_of_its_edges() {
    let r = 4.0;
    let (w, d) = (30.0, 20.0);
    let curves = vec![
        line(10, [r, 0.0], [w - r, 0.0]),
        arc(11, [w - r, r], r, -std::f64::consts::FRAC_PI_2, 0.0),
        line(12, [w, r], [w, d - r]),
        arc(13, [w - r, d - r], r, 0.0, std::f64::consts::FRAC_PI_2),
        line(14, [w - r, d], [r, d]),
        arc(
            15,
            [r, d - r],
            r,
            std::f64::consts::FRAC_PI_2,
            std::f64::consts::PI,
        ),
        line(16, [0.0, d - r], [0.0, r]),
        arc(
            17,
            [r, r],
            r,
            std::f64::consts::PI,
            1.5 * std::f64::consts::PI,
        ),
    ];
    let b = block_of(&curves, 6.0);
    let top_edges: Vec<u32> = (1..=b.edges.len() as u32)
        .filter(|&i| {
            let e = &b.topology.edges[i as usize - 1];
            (e.start[2] - 6.0).abs() < 1e-9 && (e.end[2] - 6.0).abs() < 1e-9
        })
        .collect();
    assert_eq!(top_edges.len(), 8);
    let by_one: Vec<NamedShape> = top_edges.iter().map(|&e| round(9, &b, &[e], 1.0)).collect();
    for f in &by_one {
        assert_unique(f);
        assert_eq!(f.faces.len(), b.faces.len() + 8, "the whole chain");
        assert_eq!(
            sorted_ids(f),
            sorted_ids(&by_one[0]),
            "whichever edge was picked"
        );
    }
    // and when the picks are all eight: the same again
    let all = round(9, &b, &top_edges, 1.0);
    assert_eq!(sorted_ids(&all), sorted_ids(&by_one[0]));
}

/// A chamfer: the same independence from its size and its distances.
#[test]
fn a_chamfers_names_do_not_depend_on_its_size() {
    let b = block(10, W, D, H);
    let e = edge_between(&b, [0.0, 0.0, H], [W, 0.0, H]);
    let base = bevel(9, &b, &[e], 0.5);
    assert_unique(&base);
    for d in [0.1, 1.0, 2.0, 4.9] {
        let c = bevel(9, &b, &[e], d);
        assert_unique(&c);
        assert_eq!(sorted_ids(&c), sorted_ids(&base), "size {d}");
    }
    // three edges meeting at a corner: the corner face is named once
    let corner = [W, D, H];
    let three = [
        edge_between(&b, corner, [0.0, D, H]),
        edge_between(&b, corner, [W, 0.0, H]),
        edge_between(&b, corner, [W, D, 0.0]),
    ];
    let c1 = bevel(9, &b, &three, 1.0);
    let c2 = bevel(9, &b, &three, 2.0);
    assert_unique(&c1);
    assert_eq!(c1.faces.len(), 6 + 3 + 1);
    assert_eq!(sorted_ids(&c1), sorted_ids(&c2));
}

/// A chamfer after a fillet beside it: the fillet's faces keep their ids,
/// the chamfer names its own.
#[test]
fn a_chamfer_after_a_fillet_leaves_the_fillets_names_alone() {
    let b = block(10, W, D, H);
    let rounded = round(9, &b, &[vertical(&b, W, 0.0, H)], 2.0);
    let top_back = edge_between(&rounded, [0.0, D, H], [W, D, H]);
    let both = bevel(10, &rounded, &[top_back], 1.0);
    assert_unique(&both);
    for (k, i, v) in verdicts(&rounded, &both) {
        let r = reference(&rounded, k, i);
        if r.kind == Kind::Edge && i == top_back {
            assert_eq!(v, Verdict::Lost, "the chamfered edge is gone");
            continue;
        }
        assert!(
            matches!(v, Verdict::Kept(_) | Verdict::Followed(_) | Verdict::Lost),
            "{k:?}{i}: {v:?}"
        );
    }
    // the fillet's round is still the round
    let round_id = rounded.faces.iter().find(|f| f.made_by == 9).unwrap().id;
    assert!(both.index_of(Kind::Face, round_id).is_some());
}

/// A variable radius: the round runs from one radius to another; named
/// like a constant one on the same edge.
#[test]
fn a_variable_radius_names_its_round_like_a_constant_one() {
    let b = block(10, W, D, H);
    let e = vertical(&b, W, 0.0, H);
    let constant = round(9, &b, &[e], 1.0);
    let op =
        cad_occt::fillet_radii(&b.shape, &[e], &[0.5], &[2.5], &cad_occt::Cancel::new()).unwrap();
    let variable = cad_topo::name(9, "fillet", &[&b], op).unwrap();
    assert_unique(&variable);
    assert!(variable.shape.is_valid().unwrap());
    let ids = |s: &NamedShape| {
        let mut v: Vec<_> = s.faces.iter().map(|f| f.id).collect();
        v.sort();
        v
    };
    assert_eq!(ids(&constant), ids(&variable), "the faces: the same ids");
}

/// A radius too big for the faces beside the edge, past the limit: OCCT
/// refuses; and just below it, it builds and every element is unique.
#[test]
fn a_radius_just_below_the_limit_names_a_valid_shape_and_past_it_is_refused() {
    let b = block(10, W, D, H);
    let e = vertical(&b, W, 0.0, H);
    for r in [9.9, 9.99, 9.999] {
        let f = try_round(9, &b, &[e], r).unwrap_or_else(|| panic!("radius {r} builds"));
        assert_unique(&f);
        assert!(f.shape.is_valid().unwrap(), "{r}");
    }
    assert!(try_round(9, &b, &[e], 10.5).is_none());
    assert!(try_round(9, &b, &[e], 0.0).is_none());
    assert!(try_round(9, &b, &[e], -1.0).is_none());
}
