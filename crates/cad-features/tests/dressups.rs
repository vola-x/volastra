//! Fillet and Chamfer: radii and sizes up to
//! their limit and past it, variable radii, tangent chains, concave edges,
//! edges of a cylinder, edges on two bodies, edges an earlier edit lost or
//! split. Volumes by hand; every refusal says why and every pick is named.

mod common;
use cad_features::{Bodies, Chamfer, Cx, Fillet, Target, chamfer, fillet};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Kind};
use cad_topo::{ElementId, Verdict};
use common::*;
use std::f64::consts::{FRAC_PI_2, PI};

const W: f64 = 20.0;
const D: f64 = 10.0;
const H: f64 = 5.0;

fn plate() -> Bodies {
    block(W, D, H)
}

fn edge(b: &Bodies, p: [f64; 3]) -> Target {
    target_at(b, 2, Kind::Edge, p)
}

fn round(
    b: &Bodies,
    edges: Vec<Target>,
    radius: f64,
) -> Result<(Bodies, cad_features::Resolved), BuildError> {
    fillet(
        5,
        &Fillet {
            base: ObjectId(2),
            bases: vec![],
            edges,
            radius,
            radii: vec![],
        },
        &Cx::of(b),
        &Cancel::new(),
    )
}

fn bevel(
    b: &Bodies,
    edges: Vec<Target>,
    size: f64,
    second: Option<f64>,
    angle: bool,
) -> Result<(Bodies, cad_features::Resolved), BuildError> {
    chamfer(
        5,
        &Chamfer {
            base: ObjectId(2),
            bases: vec![],
            edges,
            size,
            second,
            angle,
        },
        &Cx::of(b),
        &Cancel::new(),
    )
}

fn why<T>(r: Result<T, BuildError>) -> BuildError {
    match r {
        Err(e) => {
            assert!(e.message.english().len() > 8, "a sentence: {e:?}");
            e
        }
        Ok(_) => panic!("built"),
    }
}

/// A vertical edge at a corner of the plate: rounded, it loses (r^2 - pi r^2 / 4) H.
#[test]
fn a_fillet_takes_what_geometry_says_up_to_the_limit_and_is_refused_past_it() {
    let p = plate();
    let e = edge(&p, [W, 0.0, H / 2.0]);
    for r in [0.001, 0.5, 2.0, 4.99, 9.0, 9.99] {
        let (b, v) = round(&p, vec![e.clone()], r).unwrap_or_else(|x| panic!("radius {r}: {x:?}"));
        assert!(valid(&b), "radius {r}");
        assert_unique(&b);
        assert_eq!(v.len(), 1);
        let removed = (r * r - PI * r * r / 4.0) * H;
        assert!(
            close(volume(&b), W * D * H - removed, 1e-9),
            "radius {r}: {}",
            volume(&b)
        );
    }
    // the faces beside the edge are 10 and 20 wide: past 10 it cannot be
    let e10 = why(round(&p, vec![e.clone()], 10.01));
    assert_eq!(e10.summary, "the radius does not fit");
    assert_eq!(e10.message, "The 10.01 mm radius does not fit its edge.");
    assert!(
        !e10.detail.is_empty(),
        "OCCT's own words are kept for the details"
    );
    for r in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            why(round(&p, vec![e.clone()], r)).message,
            "The fillet radius must be more than 0",
            "{r}"
        );
    }
    // all the edges of the plate at once, a radius a little under half the thinnest side
    let all: Vec<Target> = [
        [W / 2.0, 0.0, 0.0],
        [W / 2.0, D, 0.0],
        [W / 2.0, 0.0, H],
        [W / 2.0, D, H],
        [0.0, D / 2.0, 0.0],
        [W, D / 2.0, 0.0],
        [0.0, D / 2.0, H],
        [W, D / 2.0, H],
        [0.0, 0.0, H / 2.0],
        [W, 0.0, H / 2.0],
        [0.0, D, H / 2.0],
        [W, D, H / 2.0],
    ]
    .iter()
    .map(|p3| edge(&p, *p3))
    .collect();
    let (b, _) = round(&p, all.clone(), 1.0).unwrap();
    assert!(valid(&b));
    assert_eq!(
        b.0[0].shape.faces.len(),
        6 + 12 + 8,
        "six sides, twelve rounds, eight corners"
    );
    assert_unique(&b);
}

/// An edge remembered as a circle that is a line now, its id kept: the
/// fillet goes on with it and says Changed of it, by its reference, which
/// the engine answers as that pick's verdict.
#[test]
fn an_edge_now_another_kind_of_curve_is_rounded_and_said_changed() {
    let p = plate();
    let mut e = edge(&p, [W, 0.0, H / 2.0]);
    e.reference.signature.carrier = cad_topo::Carrier::Circle {
        centre: [0.0; 3],
        axis: [0.0, 0.0, 1.0],
        radius: 2.0,
    };
    let (b, v) = round(&p, vec![e.clone()], 1.0).unwrap();
    assert!(valid(&b));
    assert!(
        matches!(&v[..], [(t, Verdict::Changed(_))] if *t == e),
        "{v:?}"
    );
    let removed = (1.0 - PI / 4.0) * H;
    assert!(close(volume(&b), W * D * H - removed, 1e-9));
}

/// A face picked rounds all its edges:
/// the plate's top as its four edges picked one by one, the same solid.
#[test]
fn a_face_rounds_all_its_edges_as_they_would_each() {
    let p = plate();
    let top = target_at(&p, 2, Kind::Face, [W / 2.0, D / 2.0, H]);
    let edges = vec![
        edge(&p, [W / 2.0, 0.0, H]),
        edge(&p, [W, D / 2.0, H]),
        edge(&p, [W / 2.0, D, H]),
        edge(&p, [0.0, D / 2.0, H]),
    ];
    let (by_face, v) = round(&p, vec![top.clone()], 1.0).unwrap();
    let (by_edges, _) = round(&p, edges, 1.0).unwrap();
    assert!(valid(&by_face));
    assert!(
        matches!(&v[..], [(t, Verdict::Kept(_))] if *t == top),
        "{v:?}"
    );
    assert!(close(volume(&by_face), volume(&by_edges), 1e-9));
    assert!(volume(&by_face) < W * D * H - 1e-6);
}

#[test]
fn a_radius_each_end_runs_from_one_to_the_other_and_a_list_that_does_not_fit_is_refused() {
    let p = plate();
    let e = edge(&p, [W, 0.0, H / 2.0]);
    let var = |r1: f64, r2: f64| {
        fillet(
            5,
            &Fillet {
                base: ObjectId(2),
                bases: vec![],
                edges: vec![e.clone()],
                radius: 1.0,
                radii: vec![[r1, r2]],
            },
            &Cx::of(&p),
            &Cancel::new(),
        )
    };
    // equal ends are the constant fillet; the volume is between the two ends'
    let (c, _) = var(1.5, 1.5).unwrap();
    let (k, _) = round(&p, vec![e.clone()], 1.5).unwrap();
    assert!(close(volume(&c), volume(&k), 1e-9));
    let (v, _) = var(0.5, 2.5).unwrap();
    assert!(valid(&v));
    let (lo, hi) = (
        volume(&round(&p, vec![e.clone()], 2.5).unwrap().0),
        volume(&round(&p, vec![e.clone()], 0.5).unwrap().0),
    );
    assert!(
        volume(&v) > lo && volume(&v) < hi,
        "{} not between {lo} and {hi}",
        volume(&v)
    );
    // the other way round: the same volume
    let (w, _) = var(2.5, 0.5).unwrap();
    assert!(
        close(volume(&w), volume(&v), 1e-6),
        "{} against {}",
        volume(&w),
        volume(&v)
    );
    // a list that does not match the edges
    let bad = fillet(
        5,
        &Fillet {
            base: ObjectId(2),
            bases: vec![],
            edges: vec![e.clone()],
            radius: 1.0,
            radii: vec![[1.0, 1.0], [2.0, 2.0]],
        },
        &Cx::of(&p),
        &Cancel::new(),
    );
    assert_eq!(why(bad).message, "Every edge needs a radius");
    let bad = fillet(
        5,
        &Fillet {
            base: ObjectId(2),
            bases: vec![],
            edges: vec![e.clone()],
            radius: 1.0,
            radii: vec![[1.0, f64::NAN]],
        },
        &Cx::of(&p),
        &Cancel::new(),
    );
    assert_eq!(why(bad).message, "The fillet radius must be more than 0");
    let none = fillet(
        5,
        &Fillet {
            base: ObjectId(2),
            bases: vec![],
            edges: vec![],
            radius: 1.0,
            radii: vec![],
        },
        &Cx::of(&p),
        &Cancel::new(),
    );
    assert!(why(none).message.contains("Select edges"));
}

#[test]
fn an_edge_of_a_tangent_chain_rounds_the_whole_chain() {
    let (w, d, r) = (30.0, 20.0, 4.0);
    let geos = vec![
        line([r, 0.0], [w - r, 0.0]),
        arc([w - r, r], r, -FRAC_PI_2, 0.0),
        line([w, r], [w, d - r]),
        arc([w - r, d - r], r, 0.0, FRAC_PI_2),
        line([w - r, d], [r, d]),
        arc([r, d - r], r, FRAC_PI_2, PI),
        line([0.0, d - r], [0.0, r]),
        arc([r, r], r, PI, 1.5 * PI),
    ];
    let (rounded, ..) = extrude_on(
        &Bodies::default(),
        2,
        &cad_features::Extrude::blind(ObjectId(1), 6.0),
        XY,
        geos,
    )
    .unwrap();
    let area = w * d - (4.0 - PI) * r * r;
    assert!(close(volume(&rounded), area * 6.0, 1e-9));
    let one = target_at(&rounded, 2, Kind::Edge, [15.0, 0.0, 6.0]);
    let (b, v) = round(&rounded, vec![one], 1.0).unwrap();
    assert!(valid(&b));
    assert_eq!(
        b.0[0].shape.faces.len(),
        rounded.0[0].shape.faces.len() + 8,
        "all eight edges of the chain"
    );
    assert!(matches!(v[..], [(_, Verdict::Kept(_))]));
    // the same with every edge of the chain picked: no more and no less
    let chain: Vec<Target> = [
        [15.0, 0.0, 6.0],
        [30.0, 10.0, 6.0],
        [15.0, 20.0, 6.0],
        [0.0, 10.0, 6.0],
    ]
    .iter()
    .map(|p| target_at(&rounded, 2, Kind::Edge, *p))
    .collect();
    let (c, _) = round(&rounded, chain, 1.0).unwrap();
    assert!(close(volume(&c), volume(&b), 1e-9));
    // up to the arcs' own radius (4) it rounds; past it the torus turns
    // inside out, what OCCT builds wrong, refused as a broken solid; past the plate's 6 it does not fit at all
    let (big, _) = round(
        &rounded,
        vec![target_at(&rounded, 2, Kind::Edge, [15.0, 0.0, 6.0])],
        3.9,
    )
    .unwrap();
    assert!(valid(&big));
    let broken = why(round(
        &rounded,
        vec![target_at(&rounded, 2, Kind::Edge, [15.0, 0.0, 6.0])],
        5.0,
    ));
    assert!(
        broken.message.contains("fillet does not work here"),
        "{broken:?}"
    );
    assert!(
        round(
            &rounded,
            vec![target_at(&rounded, 2, Kind::Edge, [15.0, 0.0, 6.0])],
            6.1
        )
        .is_err()
    );
}

#[test]
fn a_concave_edge_gains_material_and_a_circles_rim_is_rounded_to_a_torus() {
    // an L: the inner corner at (10, 5) gains what the outer would lose
    let l = extrude_on(
        &Bodies::default(),
        2,
        &cad_features::Extrude::blind(ObjectId(1), H),
        XY,
        polygon(&[
            [0.0, 0.0],
            [20.0, 0.0],
            [20.0, 5.0],
            [10.0, 5.0],
            [10.0, 10.0],
            [0.0, 10.0],
        ]),
    )
    .unwrap()
    .0;
    let inner = target_at(&l, 2, Kind::Edge, [10.0, 5.0, H / 2.0]);
    let (b, _) = round(&l, vec![inner], 2.0).unwrap();
    assert!(
        close(volume(&b), 150.0 * H + (4.0 - PI) * H, 1e-9),
        "{}",
        volume(&b)
    );
    // the rim of a cylinder: the corner ring becomes a quarter torus
    let cyl = extrude_on(
        &Bodies::default(),
        2,
        &cad_features::Extrude::blind(ObjectId(1), 10.0),
        XY,
        vec![circle([0.0, 0.0], 5.0)],
    )
    .unwrap()
    .0;
    let rim = target_at(&cyl, 2, Kind::Edge, [0.0, 5.0, 10.0]);
    let r = 1.0;
    let (b, _) = round(&cyl, vec![rim.clone()], r).unwrap();
    assert!(valid(&b));
    // Pappus on the removed piece: its area r^2 (1 - pi/4), its centroid
    // (the corner's) at R - r (3 - pi... ): checked against the exact solid by volume
    let removed = PI * 25.0 * 10.0 - volume(&b);
    let cx = 5.0 - r * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI));
    let pappus = 2.0 * PI * cx * (r * r * (1.0 - PI / 4.0));
    assert!(close(removed, pappus, 1e-6), "{removed} against {pappus}");
    // nearly the radius itself
    assert!(round(&cyl, vec![rim.clone()], 4.999).is_ok_and(|(b, _)| valid(&b)));
    assert!(round(&cyl, vec![rim], 5.5).is_err());
}

#[test]
fn a_chamfer_takes_what_geometry_says_with_one_size_two_or_a_size_and_an_angle() {
    let p = plate();
    let e = edge(&p, [W / 2.0, 0.0, H]);
    // equal distances: a triangle of d x d
    let (b, _) = bevel(&p, vec![e.clone()], 1.5, None, false).unwrap();
    assert!(close(volume(&b), W * D * H - 1.5 * 1.5 / 2.0 * W, 1e-9));
    // two distances: d1 x d2 / 2 (whichever face the first is on)
    let (b, _) = bevel(&p, vec![e.clone()], 1.0, Some(2.5), false).unwrap();
    assert!(close(volume(&b), W * D * H - 1.0 * 2.5 / 2.0 * W, 1e-9));
    // a distance and an angle of 30 degrees: d2 = d1 tan 30
    let (b, _) = bevel(&p, vec![e.clone()], 2.0, Some(30.0), true).unwrap();
    let d2 = 2.0 * 30f64.to_radians().tan();
    assert!(
        close(volume(&b), W * D * H - 2.0 * d2 / 2.0 * W, 1e-9),
        "{} against {}",
        volume(&b),
        W * D * H - d2 * W
    );
    // sizes that are nothing, angles that are not
    for s in [0.0, -1.0, f64::NAN] {
        assert_eq!(
            why(bevel(&p, vec![e.clone()], s, None, false)).message,
            "The chamfer size must be more than 0",
            "{s}"
        );
    }
    assert_eq!(
        why(bevel(&p, vec![e.clone()], 1.0, Some(0.0), false)).message,
        "The chamfer size must be more than 0"
    );
    for a in [90.0, 120.0] {
        assert_eq!(
            why(bevel(&p, vec![e.clone()], 1.0, Some(a), true)).message,
            "The chamfer angle must be less than 90°",
            "{a}"
        );
    }
    // up to the thinnest face, and past it
    assert!(bevel(&p, vec![e.clone()], 4.99, None, false).is_ok_and(|(b, _)| valid(&b)));
    let big = why(bevel(&p, vec![e.clone()], 5.5, None, false));
    assert_eq!(big.summary, "the size does not fit");
    assert_eq!(big.message, "The 5.5 mm chamfer does not fit its edge.");
    // three edges at a corner: the corner is cut as well
    let corner = [W, D, H];
    let three: Vec<Target> = [[W / 2.0, D, H], [W, D / 2.0, H], [W, D, H / 2.0]]
        .iter()
        .map(|p3| edge(&p, *p3))
        .collect();
    let _ = corner;
    let (b, _) = bevel(&p, three, 1.0, None, false).unwrap();
    assert!(valid(&b));
    assert_eq!(b.0[0].shape.faces.len(), 6 + 3 + 1);
}

// ---- the picks

#[test]
fn edges_on_two_bodies_round_each_and_a_lost_or_gone_edge_is_refused_by_name() {
    let one = plate();
    let two = {
        let add = cad_features::Extrude {
            merge: false,
            operation: cad_features::Operation::Add,
            ..cad_features::Extrude::blind(ObjectId(3), 5.0)
        };
        extrude_on(&one, 3, &add, XY, rect(50.0, 0.0, 10.0, 10.0))
            .unwrap()
            .0
    };
    let a = edge(&two, [W, 0.0, H / 2.0]);
    let b = target_at(&two, 3, Kind::Edge, [60.0, 0.0, H / 2.0]);
    // edges on two bodies: each body rounded in turn, one feature
    // (dressup.rs)
    let (both, _) = round(&two, vec![a.clone(), b], 1.0).unwrap();
    assert!(valid(&both));
    assert_eq!(both.len(), 2);
    for (was, now) in two.0.iter().zip(&both.0) {
        assert_eq!(now.shape.faces.len(), was.shape.faces.len() + 1, "rounded");
    }
    // an edge the part no longer has: its id gone and nothing where it was
    let mut lost = a.clone();
    lost.reference.id = ElementId(7);
    lost.reference.signature.low = [500.0; 3];
    lost.reference.signature.high = [501.0; 3];
    lost.reference.signature.points = vec![[500.5; 3]; 3];
    let e = why(round(&two, vec![lost.clone()], 1.0));
    assert_eq!(
        e.message,
        "A selected edge no longer exists on the body. Select it again."
    );
    assert!(e.detail.contains("edges 1: lost: "), "{}", e.detail);
    // the same for a chamfer, in a chamfer's words
    let e = why(bevel(&two, vec![lost], 1.0, None, false));
    assert_eq!(
        e.message,
        "A selected edge no longer exists on the body. Select it again."
    );
    // a body that is gone
    let mut away = a.clone();
    away.body = ObjectId(99);
    let e = why(round(&two, vec![away], 1.0));
    assert_eq!(
        e.message,
        "The body it was on no longer exists. Select it again."
    );
    // edges from nowhere
    assert!(
        why(bevel(&two, vec![], 1.0, None, false))
            .message
            .contains("Select edges")
    );
}

#[test]
fn an_edge_an_earlier_cut_split_is_rounded_in_both_its_pieces_and_says_followed() {
    let p = plate();
    let top_front = edge(&p, [W / 2.0, 0.0, H]);
    // a notch cut through the top front edge splits it
    let notched = extrude_on(
        &p,
        4,
        &cad_features::Extrude {
            operation: cad_features::Operation::Cut,
            ..cad_features::Extrude::blind(ObjectId(4), -2.0)
        },
        at(H),
        rect(8.0, -1.0, 4.0, 3.0),
    )
    .unwrap()
    .0;
    let mut t = top_front.clone();
    t.body = ObjectId(2);
    let (b, v) = round(&notched, vec![t], 0.5).unwrap();
    assert!(valid(&b));
    assert_unique(&b);
    assert!(
        matches!(&v[..], [(_, Verdict::Followed(pieces))] if pieces.len() == 2),
        "{v:?}"
    );
    assert!(volume(&b) < volume(&notched));
}
