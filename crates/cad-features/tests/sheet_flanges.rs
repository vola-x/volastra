//! Edge Flange and flanges meeting at corners, held to
//! closed forms worked by hand from the bend's formulas.
//! A plate lies on XY from z = 0 to its thickness;
//! its top face is z = t.

mod common;
use cad_core::sheet_metal::BendRule;
use cad_features::{
    BaseFlange, Bodies, Body, BreakCorner, CornerKind, CornerRelief, Cx, EdgeFlange, FlangeFrom,
    FlangePosition, Flat, Hem, HemKind, Profile, ReliefKind, ReliefShape, SheetSide, Target,
    base_flange, break_corner, corner_relief, edge_flange, hem, normal_cut, unfold,
};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Kind};
use common::*;
use std::f64::consts::{FRAC_PI_2, PI};

const EXACT: f64 = 1e-6;
const T: f64 = 2.0;
const R: f64 = 3.0;
const K: f64 = 0.4;
const W: f64 = 100.0;
const D: f64 = 60.0;

fn plate_of(geos: Vec<(cad_protocol::sketch::Geometry, bool)>) -> Bodies {
    let sk = sketch_on(XY, geos);
    let w = wires(1000, &sk);
    base_flange(
        1,
        &BaseFlange {
            profile: Profile::Sketch(ObjectId(1000)),
            thickness: T,
            radius: R,
            rule: BendRule::K(K),
            side: SheetSide::One,
            depth: 0.0,
            mid_depth: false,
        },
        &XY,
        &w,
        &Cancel::new(),
    )
    .expect("a plate")
}

fn plate() -> Bodies {
    plate_of(rect(0.0, 0.0, W, D))
}

fn spec(edges: Vec<Target>, length: f64) -> EdgeFlange {
    EdgeFlange {
        base: ObjectId(1),
        edges,
        length,
        angle: 90.0,
        from: FlangeFrom::OuterSharp,
        position: FlangePosition::MaterialInside,
        flip: false,
        radius: None,
        start_offset: 0.0,
        end_offset: 0.0,
        relief: ReliefKind::Rectangular,
        relief_width: None,
        relief_depth: None,
        gap: 1.0,
    }
}

fn edge(b: &Bodies, p: [f64; 3]) -> Target {
    target_at(b, 1, Kind::Edge, p)
}

/// The plate's top edges by the side they are on.
fn top_edges(b: &Bodies) -> [Target; 4] {
    [
        edge(b, [W / 2.0, D, T]),
        edge(b, [W, D / 2.0, T]),
        edge(b, [W / 2.0, 0.0, T]),
        edge(b, [0.0, D / 2.0, T]),
    ]
}

fn build(id: u64, b: &Bodies, x: &EdgeFlange) -> Result<Bodies, BuildError> {
    edge_flange(id, x, &Cx::of(b), &Cancel::new())
}

fn the(b: &Bodies) -> &Body {
    b.iter().next().expect("a body")
}

fn flat(b: &Bodies) -> Flat {
    match unfold(the(b), &|_| None, &Cancel::new()) {
        Ok(f) => f,
        Err(e) => panic!("it should lie flat: {e}"),
    }
}

fn close_to(what: &str, got: f64, want: f64, tol: f64) {
    assert!(
        (got - want).abs() <= tol,
        "{what}: got {got}, want {want} (off by {})",
        got - want
    );
}

fn ba(deg: f64) -> f64 {
    deg.to_radians() * (R + K * T)
}

fn sane(b: &Bodies) {
    assert_eq!(solids(b), 1, "one solid");
    assert!(valid(b), "valid");
    assert_unique(b);
    assert!(the(b).sheet.is_some(), "still a sheet");
}

fn flat_box(f: &Flat) -> ([f64; 3], [f64; 3]) {
    let m = f.shape.shape.mass_properties().expect("mass");
    (m.low, m.high)
}

fn flat_area(f: &Flat) -> f64 {
    f.shape.shape.volume().expect("volume") / T
}

// ---- one flange ----

#[test]
fn a_right_angle_flange_lands_where_each_position_says() {
    let b = plate();
    let top = top_edges(&b);
    for (position, y_max) in [
        (FlangePosition::MaterialInside, D),
        (FlangePosition::MaterialOutside, D + T),
        (FlangePosition::BendOutside, D + R + T),
    ] {
        let x = EdgeFlange {
            position,
            ..spec(vec![top[0].clone()], 25.0)
        };
        let after = build(2, &b, &x).expect("it builds");
        sane(&after);
        let (lo, hi) = bounds(&after);
        close_to("width", hi[0] - lo[0], W, EXACT);
        close_to("reach", hi[1], y_max, EXACT);
        close_to("height from the outer sharp", hi[2], 25.0, EXACT);
        assert_eq!(lo[2], 0.0);
    }
}

#[test]
fn its_length_is_read_from_where_it_says() {
    let b = plate();
    let top = top_edges(&b);
    for (from, top_z) in [
        (FlangeFrom::OuterSharp, 25.0),
        (FlangeFrom::InnerSharp, T + 25.0),
        (FlangeFrom::Tangent, T + R + 25.0),
    ] {
        let x = EdgeFlange {
            from,
            ..spec(vec![top[0].clone()], 25.0)
        };
        let after = build(2, &b, &x).expect("it builds");
        close_to("height", bounds(&after).1[2], top_z, EXACT);
    }
}

/// Every position, reference and angle: the flat's length is the panel to where
/// the bend starts, the bend's allowance, and the wall's straight.
#[test]
fn every_position_reference_and_angle_lies_flat_at_its_closed_form() {
    let b = plate();
    let top = top_edges(&b);
    let mut checked = 0;
    for position in [
        FlangePosition::MaterialInside,
        FlangePosition::MaterialOutside,
        FlangePosition::BendOutside,
    ] {
        for from in [
            FlangeFrom::OuterSharp,
            FlangeFrom::InnerSharp,
            FlangeFrom::Tangent,
        ] {
            for deg in [15.0, 30.0, 45.0, 60.0, 90.0, 120.0, 135.0, 150.0] {
                let half = (f64::to_radians(deg) / 2.0).tan();
                let s = match position {
                    FlangePosition::MaterialInside => (R + T) * half,
                    FlangePosition::MaterialOutside => R * half,
                    FlangePosition::BendOutside => 0.0,
                };
                let length = 40.0;
                let h = length
                    - match from {
                        FlangeFrom::OuterSharp => (R + T) * half,
                        FlangeFrom::InnerSharp => R * half,
                        FlangeFrom::Tangent => 0.0,
                    };
                let x = EdgeFlange {
                    position,
                    from,
                    angle: deg,
                    ..spec(vec![top[0].clone()], length)
                };
                let after =
                    build(2, &b, &x).unwrap_or_else(|e| panic!("{position:?} {from:?} {deg}: {e}"));
                sane(&after);
                let f = flat(&after);
                let (lo, hi) = flat_box(&f);
                let want = D - s + ba(deg) + h;
                close_to(
                    &format!("{position:?} {from:?} {deg}: flat length"),
                    hi[1] - lo[1],
                    want,
                    EXACT,
                );
                close_to("width", hi[0] - lo[0], W, EXACT);
                close_to("thick", hi[2] - lo[2], T, EXACT);
                close_to("the root stays", lo[1], 0.0, EXACT);
                close_to("area", flat_area(&f), W * want, 1e-5 * W * want);
                assert_eq!(f.bends.len(), 1);
                close_to("allowance", f.bends[0].allowance, ba(deg), EXACT);
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 72);
}

#[test]
fn flip_turns_it_the_other_way_with_the_picked_face_outside() {
    let b = plate();
    let top = top_edges(&b);
    let x = EdgeFlange {
        flip: true,
        ..spec(vec![top[0].clone()], 25.0)
    };
    let after = build(2, &b, &x).expect("it builds");
    sane(&after);
    let (lo, hi) = bounds(&after);
    close_to("the wall hangs from the top face", lo[2], T - 25.0, EXACT);
    close_to("nothing above it", hi[2], T, EXACT);
    close_to("the size kept", hi[1], D, EXACT);
    let f = flat(&after);
    let (l, h) = flat_box(&f);
    close_to(
        "flat",
        h[1] - l[1],
        D - (R + T) + ba(90.0) + (25.0 - (R + T)),
        EXACT,
    );
    // a plate lies flat from the face its sketch is on, z = 0: this one bends
    // towards that side, the unflipped one away from it
    assert!(f.bends[0].up, "towards the face it lies flat from");
    let plain = build(2, &b, &spec(vec![top[0].clone()], 25.0)).unwrap();
    assert!(
        !flat(&plain).bends[0].up,
        "away from the face it lies flat from"
    );
}

#[test]
fn an_edge_of_the_underside_goes_down_out_of_its_own_face() {
    let b = plate();
    let bottom = edge(&b, [W / 2.0, D, 0.0]);
    let after = build(2, &b, &spec(vec![bottom], 25.0)).expect("it builds");
    sane(&after);
    let (lo, hi) = bounds(&after);
    close_to("down", lo[2], T - 25.0, EXACT);
    close_to("top", hi[2], T, EXACT);
}

#[test]
fn a_flange_on_a_flange_lies_flat_as_one_length() {
    let b = plate();
    let top = top_edges(&b);
    let once = build(2, &b, &spec(vec![top[0].clone()], 25.0)).unwrap();
    // its wall's top edge, on its inner face: returns back over the panel
    let inner = target_at(&once, 1, Kind::Edge, [W / 2.0, D - T, 25.0]);
    let twice = build(
        3,
        &once,
        &EdgeFlange {
            base: ObjectId(2),
            ..spec(vec![inner], 15.0)
        },
    )
    .expect("it builds");
    sane(&twice);
    let f = flat(&twice);
    let (l, h) = flat_box(&f);
    let s = R + T;
    let want = D - s + ba(90.0) + (25.0 - s - s) + ba(90.0) + (15.0 - s);
    close_to("flat", h[1] - l[1], want, EXACT);
    assert_eq!(f.bends.len(), 2);
}

#[test]
fn its_own_radius_stands_in_for_the_sheets() {
    let b = plate();
    let top = top_edges(&b);
    let after = build(
        2,
        &b,
        &EdgeFlange {
            radius: Some(1.0),
            ..spec(vec![top[0].clone()], 25.0)
        },
    )
    .unwrap();
    let mut rounds: Vec<f64> = the(&after)
        .shape
        .topology
        .faces
        .iter()
        .filter(|f| f.surface == 1)
        .map(|f| f.radius)
        .collect();
    rounds.sort_by(f64::total_cmp);
    assert_eq!(rounds.len(), 2);
    close_to("inner", rounds[0], 1.0, EXACT);
    close_to("outer", rounds[1], 1.0 + T, EXACT);
    let f = flat(&after);
    let (l, h) = flat_box(&f);
    let want = D - (1.0 + T) + FRAC_PI_2 * (1.0 + K * T) + (25.0 - (1.0 + T));
    close_to("flat", h[1] - l[1], want, EXACT);
}

// ---- part of an edge, and reliefs ----

/// Offsets from each end leave a flange of what remains, a relief beside it each
/// end; the flat's area is the plate less what was cut plus what was added.
#[test]
fn a_partial_flange_leaves_each_relief_at_its_closed_form() {
    let b = plate();
    let top = top_edges(&b);
    let (a0, a1) = (20.0, 30.0);
    let f_width = W - a0 - a1;
    let s = R + T;
    let h = 25.0 - s;
    for (relief, width, depth, relief_area) in [
        (ReliefKind::Rectangular, T, T, T * (s + T)),
        (ReliefKind::Rectangular, 1.5, 4.0, 1.5 * (s + 4.0)),
        (
            ReliefKind::Obround,
            T,
            T,
            T * (s + T - T / 2.0) + PI * (T / 2.0) * (T / 2.0) / 2.0,
        ),
        (ReliefKind::Tear, T / 10.0, 0.0, T / 10.0 * s),
    ] {
        let x = EdgeFlange {
            start_offset: a0,
            end_offset: a1,
            relief,
            relief_width: Some(width),
            relief_depth: if relief == ReliefKind::Tear {
                None
            } else {
                Some(depth)
            },
            ..spec(vec![top[0].clone()], 25.0)
        };
        let after = build(2, &b, &x).unwrap_or_else(|e| panic!("{relief:?}: {e}"));
        sane(&after);
        let (lo, hi) = bounds(&after);
        close_to("the panel keeps its width", hi[0] - lo[0], W, EXACT);
        let f = flat(&after);
        let want = W * D - f_width * s - 2.0 * relief_area + f_width * (ba(90.0) + h);
        close_to(
            &format!("{relief:?} area"),
            flat_area(&f),
            want,
            1e-5 * want,
        );
        let (l, h2) = flat_box(&f);
        close_to("flat reach", h2[1] - l[1], D - s + ba(90.0) + h, EXACT);
    }
}

#[test]
fn two_flanges_on_one_edge_at_different_angles_keep_their_own_lengths() {
    let b = plate();
    let top = top_edges(&b);
    let one = build(
        2,
        &b,
        &EdgeFlange {
            start_offset: 0.0,
            end_offset: 60.0,
            ..spec(vec![top[0].clone()], 25.0)
        },
    )
    .expect("the first");
    // the same edge's other end, what is left of it
    let rest = target_at(&one, 1, Kind::Edge, [80.0, D, T]);
    let two = build(
        3,
        &one,
        &EdgeFlange {
            base: ObjectId(2),
            angle: 45.0,
            position: FlangePosition::BendOutside,
            start_offset: 0.0,
            end_offset: 0.0,
            ..spec(vec![rest], 25.0)
        },
    )
    .expect("the second");
    sane(&two);
    let f = flat(&two);
    assert_eq!(f.bends.len(), 2);
    let mut lengths: Vec<f64> = f.bends.iter().map(|b| b.allowance).collect();
    lengths.sort_by(f64::total_cmp);
    close_to("45", lengths[0], ba(45.0), EXACT);
    close_to("90", lengths[1], ba(90.0), EXACT);
}

// ---- corners ----

/// Hand-worked area of a rectangle with flanges on `n` sides in a row, at 90°,
/// material inside: each wall stops `t + gap / √2` short of a corner with a wall
/// on it, each bend `s + c` short of it.
fn corner_area(sides: &[(f64, usize)], l: f64, gap: f64, c: f64) -> f64 {
    let s = R + T;
    let h = l - s;
    let back = T + gap / std::f64::consts::SQRT_2;
    let mut area = 0.0;
    for (run, corners) in sides {
        let corners = *corners as f64;
        area += (run - corners * (s + c)) * ba(90.0);
        area += (run - corners * back) * h;
    }
    area
}

#[test]
fn two_flanges_at_a_square_corner_never_touch_and_lie_flat_by_hand() {
    let b = plate();
    let top = top_edges(&b);
    let x = spec(vec![top[0].clone(), top[1].clone()], 25.0);
    let after = build(2, &b, &x).expect("it builds");
    sane(&after);
    let f = flat(&after);
    let s = R + T;
    let panel = (W - s) * (D - s) - T * T;
    let want = panel + corner_area(&[(W, 1), (D, 1)], 25.0, 1.0, T);
    close_to("area", flat_area(&f), want, 1e-5 * want);
    assert_eq!(f.bends.len(), 2);
}

/// The two walls' inner faces come no nearer than the gap.
#[test]
fn the_gap_between_two_walls_is_the_one_asked_for() {
    for gap in [0.25, 1.0, 3.0] {
        let b = plate();
        let top = top_edges(&b);
        let x = EdgeFlange {
            gap,
            ..spec(vec![top[0].clone(), top[1].clone()], 25.0)
        };
        let after = build(2, &b, &x).expect("it builds");
        let measured = walls_apart(the(&after), [0.0, -1.0, 0.0], [-1.0, 0.0, 0.0]);
        close_to("gap", measured, gap, EXACT);
    }
}

/// How far apart the two flat faces with these outward normals are that lie
/// furthest out each way: the walls' inner faces.
fn walls_apart(b: &Body, n1: [f64; 3], n2: [f64; 3]) -> f64 {
    let t = &b.shape.topology;
    let find = |n: [f64; 3]| {
        (1..=t.faces.len() as u32)
            .filter(|i| {
                let f = &t.faces[*i as usize - 1];
                f.surface == 0
                    && f.direction[0] * n[0] + f.direction[1] * n[1] + f.direction[2] * n[2]
                        > 0.999_999
            })
            .max_by(|a, c| {
                let (fa, fc) = (&t.faces[*a as usize - 1], &t.faces[*c as usize - 1]);
                let along = |f: &cad_occt::FaceInfo| {
                    -(f.location[0] * n[0] + f.location[1] * n[1] + f.location[2] * n[2])
                };
                along(fa).total_cmp(&along(fc))
            })
            .expect("a face that way")
    };
    let (a, c) = (find(n1), find(n2));
    let fa = b.shape.shape.sub_shape(Kind::Face, a).unwrap();
    let fc = b.shape.shape.sub_shape(Kind::Face, c).unwrap();
    fa.distance_to(&fc).unwrap()
}

#[test]
fn in_one_feature_or_two_and_either_order_it_comes_to_the_same_part() {
    let b = plate();
    let top = top_edges(&b);
    let together = build(2, &b, &spec(vec![top[0].clone(), top[1].clone()], 25.0)).unwrap();
    let swapped = build(2, &b, &spec(vec![top[1].clone(), top[0].clone()], 25.0)).unwrap();

    let first = build(2, &b, &spec(vec![top[0].clone()], 25.0)).unwrap();
    let e = target_at(&first, 1, Kind::Edge, [W, D / 2.0, T]);
    let second = build(
        3,
        &first,
        &EdgeFlange {
            base: ObjectId(2),
            ..spec(vec![e], 25.0)
        },
    )
    .expect("a later flange finds the earlier one");
    sane(&second);

    let v = volume(&together);
    close_to("swapped", volume(&swapped), v, 1e-6 * v);
    close_to("one after the other", volume(&second), v, 1e-6 * v);
    for (x, y) in [(&together, &swapped), (&together, &second)] {
        let (a, c) = (bounds(x), bounds(y));
        assert!(near(a.0, c.0, EXACT) && near(a.1, c.1, EXACT));
        close_to("flat", flat_area(&flat(x)), flat_area(&flat(y)), 1e-5);
    }
}

#[test]
fn four_flanges_make_a_tray_that_still_lies_flat() {
    let b = plate();
    let x = spec(top_edges(&b).to_vec(), 25.0);
    let after = build(2, &b, &x).expect("it builds");
    sane(&after);
    let f = flat(&after);
    assert_eq!(f.bends.len(), 4);
    let s = R + T;
    let panel = (W - 2.0 * s) * (D - 2.0 * s) - 4.0 * T * T;
    let want = panel + corner_area(&[(W, 2), (D, 2), (W, 2), (D, 2)], 25.0, 1.0, T);
    close_to("area", flat_area(&f), want, 1e-5 * want);
    let (lo, hi) = flat_box(&f);
    let across = W - 2.0 * s + 2.0 * (ba(90.0) + 25.0 - s);
    close_to("flat across", hi[0] - lo[0], across, EXACT);
    let (l, h) = bounds(&after);
    close_to("tray keeps its size", h[0] - l[0], W, EXACT);
    close_to("tray keeps its size", h[1] - l[1], D, EXACT);
}

#[test]
fn unequal_flanges_at_a_corner_keep_the_gap() {
    let b = plate();
    let top = top_edges(&b);
    let first = build(2, &b, &spec(vec![top[0].clone()], 40.0)).unwrap();
    let e = target_at(&first, 1, Kind::Edge, [W, D / 2.0, T]);
    let second = build(
        3,
        &first,
        &EdgeFlange {
            base: ObjectId(2),
            radius: Some(1.5),
            ..spec(vec![e], 18.0)
        },
    )
    .expect("it builds");
    sane(&second);
    flat(&second);
    close_to(
        "gap",
        walls_apart(the(&second), [0.0, -1.0, 0.0], [-1.0, 0.0, 0.0]),
        1.0,
        EXACT,
    );
}

/// Corners that are not square: a wall's end still square to the sheet, its line
/// where the inner faces meet, and the gap between them still the one asked for.
#[test]
fn acute_and_obtuse_corners_keep_the_gap_and_lie_flat() {
    for (name, pts) in [
        (
            "obtuse",
            vec![[0.0, 0.0], [100.0, 0.0], [130.0, 60.0], [0.0, 60.0]],
        ),
        (
            "acute",
            vec![[0.0, 0.0], [130.0, 0.0], [100.0, 60.0], [0.0, 60.0]],
        ),
    ] {
        let b = plate_of(polygon(&pts));
        let [_, p1, p2, _] = [pts[0], pts[1], pts[2], pts[3]];
        let mid = |a: [f64; 2], c: [f64; 2]| [(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0, T];
        let e1 = edge(&b, mid(pts[0], p1));
        let e2 = edge(&b, mid(p1, p2));
        let after =
            build(2, &b, &spec(vec![e1, e2], 25.0)).unwrap_or_else(|e| panic!("{name}: {e}"));
        sane(&after);
        let f = flat(&after);
        assert_eq!(f.bends.len(), 2, "{name}");
        // the first wall's inner face looks along +y, the second's back across
        // its edge
        let d = [p2[0] - p1[0], p2[1] - p1[1]];
        let n = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let gap = walls_apart(the(&after), [0.0, 1.0, 0.0], [-d[1] / n, d[0] / n, 0.0]);
        close_to(&format!("{name} gap"), gap, 1.0, 1e-5);
    }
}

/// By hand for an obtuse corner: the plate has a right angle at the far end, and
/// the corner flanged turns through 90° + `a` where tan a = 30 / 60. A bend runs
/// the whole of its start line and stops where the other's would start; the
/// walls end along the line where their inner faces meet.
#[test]
fn an_obtuse_corner_lies_flat_as_worked_by_hand() {
    let pts = [[0.0, 0.0], [100.0, 0.0], [130.0, 60.0], [0.0, 60.0]];
    let b = plate_of(polygon(&pts));
    let mid = |a: [f64; 2], c: [f64; 2]| [(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0, T];
    let e1 = edge(&b, mid(pts[0], pts[1]));
    let after = build(2, &b, &spec(vec![e1], 25.0)).expect("one flange");
    sane(&after);
    let f = flat(&after);
    let s = R + T;
    let h = 25.0 - s;
    // the slanted side at the start line is `s` / tan(60 + …) further on: x at
    // y = s along the side from (100, 0) towards (130, 60)
    let run = 100.0 + s * 30.0 / 60.0;
    let (lo, hi) = flat_box(&f);
    close_to("flat across", hi[1] - lo[1], 60.0 + ba(90.0) + h - s, EXACT);
    // the bend and wall take the whole of the start line, past the old edge
    let trapezium = (run + 130.0) / 2.0 * (60.0 - s);
    let want = trapezium + run * (ba(90.0) + h);
    close_to("area", flat_area(&f), want, 1e-5 * want);
    close_to(
        "the wall runs on past the edge",
        bounds(&after).1[0],
        130.0,
        EXACT,
    );
}

/// A boolean's tolerance is the accuracy of everything after it: a tray's edges
/// and vertices stay within a tenth of a micrometre of where they are said to be.
#[test]
fn a_tray_keeps_its_tolerances_tight() {
    let b = plate();
    let after = build(2, &b, &spec(top_edges(&b).to_vec(), 25.0)).unwrap();
    let tol = cad_occt::solids::max_tolerance(&the(&after).shape.shape);
    assert!(tol <= 1e-4, "its largest tolerance is {tol} mm");
    let laid = flat(&after);
    let tol = cad_occt::solids::max_tolerance(&laid.shape.shape);
    assert!(tol <= 1e-4, "its flat's largest tolerance is {tol} mm");
}

#[test]
fn flared_and_leaning_walls_meet_the_same_way() {
    for deg in [60.0, 120.0] {
        let b = plate();
        let top = top_edges(&b);
        let x = EdgeFlange {
            angle: deg,
            ..spec(vec![top[0].clone(), top[1].clone()], 20.0)
        };
        let after = build(2, &b, &x).unwrap_or_else(|e| panic!("{deg}: {e}"));
        sane(&after);
        let f = flat(&after);
        assert_eq!(f.bends.len(), 2, "{deg}");

        let swapped = build(
            2,
            &b,
            &EdgeFlange {
                angle: deg,
                ..spec(vec![top[1].clone(), top[0].clone()], 20.0)
            },
        )
        .expect("the other way round");
        let v = volume(&after);
        close_to("either order", volume(&swapped), v, 1e-6 * v);
    }
}

#[test]
fn a_flange_up_and_a_flange_down_at_a_corner_only_stop_their_bends() {
    let b = plate();
    let top = top_edges(&b);
    let first = build(2, &b, &spec(vec![top[0].clone()], 25.0)).unwrap();
    let e = target_at(&first, 1, Kind::Edge, [W, D / 2.0, T]);
    let second = build(
        3,
        &first,
        &EdgeFlange {
            base: ObjectId(2),
            flip: true,
            ..spec(vec![e], 25.0)
        },
    )
    .expect("it builds");
    sane(&second);
    flat(&second);
}

/// A base flange's own bend at the corner: side flanges on an L make a tray end.
#[test]
fn side_flanges_on_a_bent_base_meet_its_bend() {
    let sk = sketch_on(
        XY,
        vec![
            line([0.0, 0.0], [60.0, 0.0]),
            line([60.0, 0.0], [60.0, 40.0]),
        ],
    );
    let w = wires(1000, &sk);
    let b = base_flange(
        1,
        &BaseFlange {
            profile: Profile::Sketch(ObjectId(1000)),
            thickness: T,
            radius: R,
            rule: BendRule::K(K),
            side: SheetSide::One,
            depth: 50.0,
            mid_depth: false,
        },
        &XY,
        &w,
        &Cancel::new(),
    )
    .unwrap();
    // the first panel's end at z = 50, on its inner face (y = t)
    let e = target_at(&b, 1, Kind::Edge, [20.0, T, 50.0]);
    let after = build(2, &b, &spec(vec![e], 20.0)).expect("it builds");
    sane(&after);
    let f = flat(&after);
    assert_eq!(f.bends.len(), 2);
}

// ---- refusals ----

fn says(r: Result<Bodies, BuildError>, words: &str) {
    match r {
        Ok(_) => panic!("it should refuse: {words}"),
        Err(e) => assert!(
            e.message.contains(words),
            "{:?} does not say {words:?}",
            e.message
        ),
    }
}

#[test]
fn what_it_cannot_build_it_says() {
    let b = plate();
    let top = top_edges(&b);
    let one = || vec![top[0].clone()];

    // across the thickness
    let upright = edge(&b, [W, D, T / 2.0]);
    says(
        build(2, &b, &spec(vec![upright], 25.0)),
        "across the sheet's thickness",
    );
    // too short for its bend
    says(build(2, &b, &spec(one(), R + T)), "too short for its bend");
    // bad values
    says(build(2, &b, &spec(one(), 0.0)), "the flange length");
    says(
        build(
            2,
            &b,
            &EdgeFlange {
                angle: 180.0,
                ..spec(one(), 25.0)
            },
        ),
        "at most 179",
    );
    says(
        build(
            2,
            &b,
            &EdgeFlange {
                gap: 0.0,
                ..spec(one(), 25.0)
            },
        ),
        "gap",
    );
    // offsets that leave nothing
    says(
        build(
            2,
            &b,
            &EdgeFlange {
                start_offset: 60.0,
                end_offset: 50.0,
                ..spec(one(), 25.0)
            },
        ),
        "use up the whole edge",
    );
    // a panel narrower than the bend starts in
    let narrow = plate_of(rect(0.0, 0.0, W, 3.0));
    let e = edge(&narrow, [W / 2.0, 3.0, T]);
    says(build(2, &narrow, &spec(vec![e], 25.0)), "too narrow");
    // a body that is no sheet
    let solid = block(W, D, T);
    let id = the(&solid).id.0;
    let e = target_at(&solid, id, Kind::Edge, [W / 2.0, D, T]);
    says(build(2, &solid, &spec(vec![e], 25.0)), "sheet metal");
}

#[test]
fn a_flange_cannot_go_on_a_bends_own_edge() {
    let b = plate();
    let top = top_edges(&b);
    let once = build(2, &b, &spec(vec![top[0].clone()], 25.0)).unwrap();
    // where the panel meets the bend, on the inner face
    let s = R + T;
    let tangent = target_at(&once, 1, Kind::Edge, [W / 2.0, D - s, T]);
    says(
        build(
            3,
            &once,
            &EdgeFlange {
                base: ObjectId(2),
                ..spec(vec![tangent], 25.0)
            },
        ),
        "A bend starts at that edge",
    );
}

#[test]
fn a_flange_folded_into_the_sheet_is_refused() {
    let b = plate();
    let top = top_edges(&b);
    // turned back over from the top of a wall, long enough to come down
    // through its own panel
    let once = build(2, &b, &spec(vec![top[0].clone()], 25.0)).unwrap();
    let inner = target_at(&once, 1, Kind::Edge, [W / 2.0, D - T, 25.0]);
    says(
        build(
            3,
            &once,
            &EdgeFlange {
                base: ObjectId(2),
                angle: 135.0,
                ..spec(vec![inner], 60.0)
            },
        ),
        "run into the sheet",
    );
}

// ---- Normal Cut ----

/// The plate with a flange on its far edge, an L whose panel lies at z = t going
/// to y = D - s, then round the bend and up.
fn an_l() -> Bodies {
    let b = plate();
    let top = top_edges(&b);
    build(2, &b, &spec(vec![top[0].clone()], 40.0)).expect("a flange")
}

/// Cuts an outline drawn on the plane of the plate's top face.
fn cut_on_top(
    b: &Bodies,
    geos: Vec<(cad_protocol::sketch::Geometry, bool)>,
) -> Result<Bodies, BuildError> {
    let plane = at(T);
    let sk = sketch_on(plane, geos);
    let w = wires(2000, &sk);
    normal_cut(9, &plane, &w, b, &Default::default(), &Cancel::new()).map(|(bodies, _)| bodies)
}

/// How much area of the flat an outline takes when it all lies on the flat.
fn taken(before: &Bodies, after: &Bodies) -> f64 {
    flat_area(&flat(before)) - flat_area(&flat(after))
}

#[test]
fn a_normal_cut_in_a_panel_is_a_plain_hole_where_it_was_drawn() {
    let b = an_l();
    let after = cut_on_top(&b, rect(20.0, 10.0, 30.0, 15.0)).expect("it cuts");
    sane(&after);
    close_to("area", taken(&b, &after), 30.0 * 15.0, 1e-6);
}

/// A slot across the bend, its sides square to the bend line: in the flat it is the
/// rectangle drawn, and folded its sides are true planes and arcs.
#[test]
fn a_slot_across_a_bend_lies_flat_as_it_was_drawn() {
    let b = an_l();
    let s = R + T;
    // from 10 before the bend starts to 8 past where it ends, in the flat
    let y0 = D - s - 10.0;
    let run = 10.0 + ba(90.0) + 8.0;
    let after = cut_on_top(&b, rect(30.0, y0, 12.0, run)).expect("it cuts");
    sane(&after);
    close_to("area", taken(&b, &after), 12.0 * run, 1e-5);
    // every face it leaves is a plane or a cylinder
    assert!(
        the(&after)
            .shape
            .topology
            .faces
            .iter()
            .all(|f| f.surface == 0 || f.surface == 1),
        "true planes and cylinders"
    );
    // its top end is square, 8 up the wall from where the wall starts
    let (lo, hi) = flat_box(&flat(&after));
    close_to(
        "the flat's length is untouched",
        hi[1] - lo[1],
        D - s + ba(90.0) + 40.0 - s,
        EXACT,
    );
    let probe = the(&after)
        .shape
        .shape
        .classify([36.0, D - T / 2.0, T + R + 7.0], 1e-6)
        .unwrap();
    assert_ne!(probe, cad_occt::State::In, "cut through the wall");
    let probe = the(&after)
        .shape
        .shape
        .classify([36.0, D - T / 2.0, T + R + 9.0], 1e-6)
        .unwrap();
    assert_eq!(probe, cad_occt::State::In, "wall left past its end");
}

/// A circle across the bend: what lies flat is the circle, within the 0.01 mm the
/// flat is held to.
#[test]
fn a_circle_across_a_bend_lies_flat_as_a_circle() {
    let b = an_l();
    let s = R + T;
    let radius = 9.0;
    let centre = [50.0, D - s + ba(90.0) / 2.0];
    let after = cut_on_top(&b, vec![circle(centre, radius)]).expect("it cuts");
    assert_eq!(solids(&after), 1);
    assert!(valid(&after), "valid");
    close_to("area", taken(&b, &after), PI * radius * radius, 0.05);
    // its edge in the flat is round: every point of its outline the radius from
    // the centre
    let f = flat(&after);
    let t = &f.shape.topology;
    let mut seen = 0;
    for (i, e) in t.edges.iter().enumerate() {
        let near_hole = |p: [f64; 3]| {
            let d = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt();
            (d - radius).abs() < 0.5
        };
        if !near_hole(e.middle) {
            continue;
        }
        for p in f.shape.shape.edge_points(i as u32 + 1, 9).unwrap() {
            let d = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt();
            assert!(
                (d - radius).abs() < 0.01,
                "off the circle by {}",
                d - radius
            );
            seen += 1;
        }
    }
    assert!(seen > 0, "its edges were found");
    // the bend's line stops at the hole: nothing of it lies inside the circle
    let lines: Vec<_> = f.bends.iter().filter(|b| b.from[0] != b.to[0]).collect();
    assert_eq!(lines.len(), 2, "one each side of the hole");
    for b in lines {
        for p in [b.from, b.to] {
            let d = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt();
            assert!(d >= radius - 0.01, "a bend line inside the hole, at {d}");
        }
    }
}

/// A slot at a slant across the bend, its sides helices folded: straight lines flat.
#[test]
fn a_slanted_slot_across_a_bend_lies_flat_straight() {
    let b = an_l();
    let s = R + T;
    let y0 = D - s - 6.0;
    let y1 = D - s + ba(90.0) + 6.0;
    let geos = polygon(&[[40.0, y0], [50.0, y0], [60.0, y1], [50.0, y1]]);
    let after = cut_on_top(&b, geos).expect("it cuts");
    assert_eq!(solids(&after), 1);
    assert!(valid(&after), "valid");
    close_to("area", taken(&b, &after), 10.0 * (y1 - y0), 0.02);
}

/// Across two bends: down one wall and up the other, at the bends' lengths.
#[test]
fn a_slot_across_two_bends_lies_flat_as_it_was_drawn() {
    let b = plate();
    let top = top_edges(&b);
    let two = build(2, &b, &spec(vec![top[0].clone(), top[2].clone()], 30.0)).unwrap();
    let s = R + T;
    let span = D - 2.0 * s;
    let over = ba(90.0) + 5.0;
    let after = cut_on_top(&two, rect(40.0, s - over, 10.0, span + 2.0 * over)).expect("it cuts");
    assert_eq!(solids(&after), 1);
    close_to(
        "area",
        taken(&two, &after),
        10.0 * (span + 2.0 * over),
        1e-5,
    );
}

#[test]
fn a_cut_that_is_on_no_panel_or_cuts_it_in_two_says_so() {
    let b = an_l();
    says(
        cut_on_top(&b, rect(500.0, 500.0, 5.0, 5.0)),
        "does not touch the sheet",
    );
    says(
        cut_on_top(&b, rect(-5.0, 20.0, W + 10.0, 5.0)),
        "cut the sheet in two",
    );
}

// ---- Break Corner and Corner Relief ----

/// The plate's short edge across the sheet at (x, y).
fn corner_at(b: &Bodies, x: f64, y: f64) -> Target {
    edge(b, [x, y, T / 2.0])
}

fn broken(
    b: &Bodies,
    targets: Vec<Target>,
    kind: CornerKind,
    size: f64,
) -> Result<Bodies, BuildError> {
    let x = BreakCorner {
        base: ObjectId(1),
        edges: targets,
        corner: kind,
        size,
    };
    break_corner(2, &x, &Cx::of(b), &Cancel::new())
}

#[test]
fn each_way_of_breaking_a_corner_takes_what_it_says() {
    let b = plate();
    let was = flat_area(&flat(&b));
    let size = 6.0;
    for (kind, took) in [
        (CornerKind::Chamfer, size * size / 2.0),
        (CornerKind::Notch, size * size),
        (CornerKind::Round, size * size * (1.0 - PI / 4.0)),
    ] {
        let after = broken(&b, vec![corner_at(&b, W, D)], kind, size).expect("it breaks");
        sane(&after);
        close_to(
            &format!("{kind:?}"),
            was - flat_area(&flat(&after)),
            took,
            1e-5,
        );
    }
}

/// At a corner that is not square: tan(a) = 60 / 30 at the obtuse corner of a
/// trapezium, its round tangent to both sides, as far along each as the formula.
#[test]
fn a_corner_that_is_not_square_breaks_by_its_own_angle() {
    let pts = [[0.0, 0.0], [100.0, 0.0], [130.0, 60.0], [0.0, 60.0]];
    let b = plate_of(polygon(&pts));
    let was = flat_area(&flat(&b));
    let size = 5.0;
    let d1 = [-1.0f64, 0.0f64];
    let n = (30.0f64 * 30.0 + 60.0 * 60.0).sqrt();
    let d2 = [30.0 / n, 60.0 / n];
    let angle = (d1[0] * d2[0] + d1[1] * d2[1]).acos();
    let after = broken(
        &b,
        vec![corner_at(&b, 100.0, 0.0)],
        CornerKind::Chamfer,
        size,
    )
    .expect("a chamfer");
    sane(&after);
    close_to(
        "chamfer",
        was - flat_area(&flat(&after)),
        size * size * angle.sin() / 2.0,
        1e-5,
    );
    let round =
        broken(&b, vec![corner_at(&b, 100.0, 0.0)], CornerKind::Round, size).expect("a round");
    sane(&round);
    let along = size / (angle / 2.0).tan();
    let kite = along * size;
    let sector = size * size * (PI - angle) / 2.0;
    close_to("round", was - flat_area(&flat(&round)), kite - sector, 1e-5);
}

#[test]
fn a_flanges_top_corner_breaks_and_still_lies_flat() {
    let b = plate();
    let top = top_edges(&b);
    let once = build(2, &b, &spec(vec![top[0].clone()], 25.0)).unwrap();
    let was = flat_area(&flat(&once));
    // the wall's top corner at x = W, through the wall's thickness
    let e = target_at(&once, 1, Kind::Edge, [W, D - T / 2.0, 25.0]);
    let x = BreakCorner {
        base: ObjectId(2),
        edges: vec![e],
        corner: CornerKind::Round,
        size: 5.0,
    };
    let after = break_corner(3, &x, &Cx::of(&once), &Cancel::new()).expect("it breaks");
    sane(&after);
    close_to(
        "area",
        was - flat_area(&flat(&after)),
        25.0 * (1.0 - PI / 4.0),
        1e-5,
    );
}

/// A face stands for every free corner of its own: a plate's four.
#[test]
fn a_face_breaks_all_its_corners() {
    let b = plate();
    let was = flat_area(&flat(&b));
    let face = target_at(&b, 1, Kind::Face, [W / 2.0, D / 2.0, T]);
    let after = broken(&b, vec![face], CornerKind::Chamfer, 6.0).expect("it breaks");
    sane(&after);
    close_to("area", was - flat_area(&flat(&after)), 4.0 * 18.0, 1e-5);
}

/// Picked both ways, a corner is still taken once.
#[test]
fn a_face_and_a_corner_of_it_break_it_once() {
    let b = plate();
    let was = flat_area(&flat(&b));
    let top = target_at(&b, 1, Kind::Face, [W / 2.0, D / 2.0, T]);
    let bottom = target_at(&b, 1, Kind::Face, [W / 2.0, D / 2.0, 0.0]);
    let picks = vec![top, bottom, corner_at(&b, W, D)];
    let after = broken(&b, picks, CornerKind::Notch, 6.0).expect("it breaks");
    sane(&after);
    close_to("area", was - flat_area(&flat(&after)), 4.0 * 36.0, 1e-5);
}

/// A thin side of the panel stands for the corners at its two ends.
#[test]
fn a_side_of_the_sheet_breaks_its_two_ends() {
    let b = plate();
    let was = flat_area(&flat(&b));
    let side = target_at(&b, 1, Kind::Face, [W / 2.0, D, T / 2.0]);
    let after = broken(&b, vec![side], CornerKind::Chamfer, 6.0).expect("it breaks");
    sane(&after);
    close_to("area", was - flat_area(&flat(&after)), 2.0 * 18.0, 1e-5);
}

/// A wall's face: its two corners at the top, never the two a bend starts at.
#[test]
fn a_walls_face_breaks_only_its_free_corners() {
    let b = plate();
    let top = top_edges(&b);
    let once = build(2, &b, &spec(vec![top[0].clone()], 25.0)).unwrap();
    let was = flat_area(&flat(&once));
    let wall = target_at(&once, 1, Kind::Face, [W / 2.0, D, 15.0]);
    let x = BreakCorner {
        base: ObjectId(2),
        edges: vec![wall],
        corner: CornerKind::Chamfer,
        size: 4.0,
    };
    let after = break_corner(3, &x, &Cx::of(&once), &Cancel::new()).expect("it breaks");
    sane(&after);
    close_to("area", was - flat_area(&flat(&after)), 2.0 * 8.0, 1e-5);
}

/// A tray's wall: the ears beside its mitres have corners too. Bigger than an ear's
/// short side, those are left and the top two still break; small, all four do.
#[test]
fn a_face_leaves_the_corners_too_small_for_the_size() {
    let b = plate();
    let tray = build(2, &b, &spec(top_edges(&b).to_vec(), 25.0)).unwrap();
    let was = flat_area(&flat(&tray));
    let wall = target_at(&tray, 1, Kind::Face, [W / 2.0, D, 15.0]);
    let broken_by = |size: f64| {
        let x = BreakCorner {
            base: ObjectId(2),
            edges: vec![wall.clone()],
            corner: CornerKind::Chamfer,
            size,
        };
        let after = break_corner(3, &x, &Cx::of(&tray), &Cancel::new()).expect("it breaks");
        sane(&after);
        (was - flat_area(&flat(&after))) / (size * size / 2.0)
    };
    close_to("two corners at 6", broken_by(6.0), 2.0, 1e-5);
    close_to("four corners at 1", broken_by(1.0), 4.0, 1e-5);
}

/// What a sheet tool cuts or adds says the feature made it: what a running tool
/// tints, and what a click on a face names.
#[test]
fn what_the_tools_leave_is_the_features_own() {
    let b = plate();
    let tray = build(2, &b, &spec(top_edges(&b).to_vec(), 25.0)).unwrap();
    let t = &tray.0[0].shape;
    assert!(t.faces.iter().any(|f| f.made_by == 2), "its walls");
    assert!(
        t.faces.iter().any(|f| f.made_by == 1),
        "the sheet it started from"
    );
    assert!(
        t.faces.iter().all(|f| f.made_by == 1 || f.made_by == 2),
        "no face is a tool's"
    );
    let face = target_at(&b, 1, Kind::Face, [W / 2.0, D / 2.0, T]);
    let cut = broken(&b, vec![face], CornerKind::Chamfer, 6.0).unwrap();
    let t = &cut.0[0].shape;
    assert!(t.faces.iter().any(|f| f.made_by == 2), "its chamfers");
    assert!(t.faces.iter().all(|f| f.made_by == 1 || f.made_by == 2));
}

/// The floor of a tray: every corner of it is where two bends meet.
#[test]
fn a_face_with_no_free_corner_says_so() {
    let b = plate();
    let tray = build(2, &b, &spec(top_edges(&b).to_vec(), 25.0)).unwrap();
    let floor = target_at(&tray, 1, Kind::Face, [W / 2.0, D / 2.0, 0.0]);
    let x = BreakCorner {
        base: ObjectId(2),
        edges: vec![floor],
        corner: CornerKind::Chamfer,
        size: 1.0,
    };
    says(
        break_corner(3, &x, &Cx::of(&tray), &Cancel::new()),
        "does not have a corner",
    );
}

/// Picked on its own, the edge where a bend starts is refused for the same reason: a
/// cut there leaves a step in the bend. At a square corner the bend's end and the
/// panel's side are one face and there is no such edge; at an obtuse one the bend
/// runs on past the panel's side, and there is.
#[test]
fn a_corner_where_a_bend_starts_says_so() {
    let pts = [[0.0, 0.0], [100.0, 0.0], [130.0, 60.0], [0.0, 60.0]];
    let b = plate_of(polygon(&pts));
    let once = build(2, &b, &spec(vec![edge(&b, [50.0, 0.0, T])], 25.0)).expect("a flange");
    // its start line 5 in from y = 0, where the side leaning out has come 2.5 along
    let e = target_at(&once, 1, Kind::Edge, [102.5, 5.0, T / 2.0]);
    let x = BreakCorner {
        base: ObjectId(2),
        edges: vec![e],
        corner: CornerKind::Chamfer,
        size: 1.0,
    };
    says(
        break_corner(3, &x, &Cx::of(&once), &Cancel::new()),
        "bend starts",
    );
}

/// Two corners share a side: more than it has is refused, and all of it is a full
/// round, as a tab's end.
#[test]
fn corners_share_the_side_between_them() {
    let b = plate();
    let was = flat_area(&flat(&b));
    let face = target_at(&b, 1, Kind::Face, [W / 2.0, D / 2.0, T]);
    says(
        broken(&b, vec![face.clone()], CornerKind::Chamfer, D / 2.0 + 1.0),
        "too big",
    );
    let r = D / 2.0;
    let after = broken(&b, vec![face], CornerKind::Round, r).expect("a full round");
    sane(&after);
    close_to(
        "area",
        was - flat_area(&flat(&after)),
        4.0 * r * r * (1.0 - PI / 4.0),
        1e-4,
    );
}

/// Round at a meeting corner (the switch changed nothing there): a quarter circle
/// round where the bends' start lines cross, a square's area less its round, at all
/// four corners, one feature or two alike.
#[test]
fn a_round_relief_rounds_a_corner_where_two_bends_meet() {
    let b = plate();
    let edges = top_edges(&b).to_vec();
    let c = T;
    let mut square = spec(edges.clone(), 25.0);
    square.relief = ReliefKind::Rectangular;
    let mut round = spec(edges.clone(), 25.0);
    round.relief = ReliefKind::Obround;
    let (a, b2) = (
        build(2, &b, &square).expect("square"),
        build(2, &b, &round).expect("round"),
    );
    sane(&b2);
    let (fa, fb) = (flat(&a), flat(&b2));
    close_to(
        "what it leaves in the flat",
        flat_area(&fb) - flat_area(&fa),
        4.0 * c * c * (1.0 - PI / 4.0),
        1e-4,
    );
    // true arcs in the flat, of the corner's size
    let t = &fb.shape.topology;
    let arcs = t
        .edges
        .iter()
        .filter(|e| e.curve == 1 && (e.radius - c).abs() < 1e-6)
        .count();
    assert!(arcs >= 4, "a round at each corner, found {arcs}");
}

#[test]
fn what_a_corner_cannot_take_it_says() {
    let b = plate();
    says(
        broken(&b, vec![corner_at(&b, W, D)], CornerKind::Chamfer, 0.0),
        "how much",
    );
    says(
        broken(&b, vec![corner_at(&b, W, D)], CornerKind::Round, 70.0),
        "too big",
    );
    // each fits alone and the two on one side do not, on either face of the sheet
    let strip = plate_of(rect(0.0, 0.0, 7.0, 40.0));
    for face in [T, 0.0] {
        let whole = target_at(&strip, 1, Kind::Face, [3.5, 20.0, face]);
        says(
            broken(&strip, vec![whole], CornerKind::Round, 5.0),
            "a side that is 7 mm long",
        );
    }
    let ends = vec![corner_at(&strip, 0.0, 40.0), corner_at(&strip, 7.0, 40.0)];
    says(broken(&strip, ends, CornerKind::Round, 5.0), "too big");
    // along a side rather than across the sheet
    says(
        broken(
            &b,
            vec![edge(&b, [W / 2.0, D, T])],
            CornerKind::Chamfer,
            5.0,
        ),
        "short edge",
    );
    let solid = block(W, D, T);
    let id = the(&solid).id.0;
    let e = target_at(&solid, id, Kind::Edge, [W, D, T / 2.0]);
    let x = BreakCorner {
        base: ObjectId(1),
        edges: vec![e],
        corner: CornerKind::Chamfer,
        size: 5.0,
    };
    let r = break_corner(3, &x, &Cx::of(&solid), &Cancel::new());
    says(r, "Fillet or Chamfer");
}

fn two_flanged() -> Bodies {
    let b = plate();
    let top = top_edges(&b);
    build(2, &b, &spec(vec![top[0].clone(), top[1].clone()], 25.0)).unwrap()
}

/// The notch's own corner, where the flat's square relief has its inner corner.
fn relief_corner(b: &Bodies) -> Target {
    let s = R + T;
    edge(b, [W - s - T, D - s - T, T / 2.0])
}

/// A circle centred where the bends' lines cross, wrapped: in the flat, the hole's
/// edge is that circle wherever it reaches past what the corner took already.
#[test]
fn a_circular_relief_is_centred_where_the_bend_lines_cross() {
    let b = two_flanged();
    let was = flat(&b);
    let s = R + T;
    let centre = [W - s + ba(90.0) / 2.0, D - s + ba(90.0) / 2.0];
    let radius = 10.0;
    let x = CornerRelief {
        base: ObjectId(2),
        corners: vec![relief_corner(&b)],
        shape: ReliefShape::Circular,
        size: Some(radius),
        own: Default::default(),
    };
    let after = corner_relief(3, &x, &Cx::of(&b), &Cancel::new()).expect("it cuts");
    sane(&after);
    let f = flat(&after);
    assert!(flat_area(&f) < flat_area(&was), "it took some");
    // the points of the flat's new arcs lie on that circle
    let t = &f.shape.topology;
    let mut seen = 0;
    for (i, e) in t.edges.iter().enumerate() {
        let off = ((e.middle[0] - centre[0]).powi(2) + (e.middle[1] - centre[1]).powi(2)).sqrt();
        if (off - radius).abs() > 0.05 {
            continue;
        }
        for p in f.shape.shape.edge_points(i as u32 + 1, 9).unwrap() {
            let d = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt();
            assert!(
                (d - radius).abs() < 0.01,
                "off the circle by {}",
                d - radius
            );
            seen += 1;
        }
    }
    assert!(seen > 0, "its arcs were found");
}

#[test]
fn each_relief_shape_and_the_size_it_takes_by_itself_build() {
    let b = two_flanged();
    let was = flat_area(&flat(&b));
    for shape in [
        ReliefShape::Circular,
        ReliefShape::Square,
        ReliefShape::Obround,
    ] {
        let x = CornerRelief {
            base: ObjectId(2),
            corners: vec![relief_corner(&b)],
            shape,
            size: None,
            own: Default::default(),
        };
        let after = corner_relief(3, &x, &Cx::of(&b), &Cancel::new())
            .unwrap_or_else(|e| panic!("{shape:?}: {e}"));
        sane(&after);
        assert!(flat_area(&flat(&after)) < was, "{shape:?} takes some");
    }
}

/// Any short edge at that corner will do: from above, the notch's edges along the
/// panel lie on the same spot as the one across it.
#[test]
fn a_relief_takes_any_short_edge_at_its_corner() {
    let b = two_flanged();
    let s = R + T;
    let across = relief_corner(&b);
    let along = edge(&b, [W - s - T / 2.0, D - s - T, T]);
    let make = |t: Target| {
        let x = CornerRelief {
            base: ObjectId(2),
            corners: vec![t],
            shape: ReliefShape::Circular,
            size: Some(10.0),
            own: Default::default(),
        };
        corner_relief(3, &x, &Cx::of(&b), &Cancel::new()).expect("it cuts")
    };
    let (one, two) = (make(across), make(along));
    let v = volume(&one);
    close_to("the same relief", volume(&two), v, 1e-6 * v);
}

/// A panel stands for each of its corners where two bends meet: a tray's four in one
/// pick, as each picked by its own edge; one with no two bends meeting is refused.
#[test]
fn a_panel_picked_relieves_its_every_corner() {
    let b = plate();
    let tray = build(2, &b, &spec(top_edges(&b).to_vec(), 25.0)).unwrap();
    let make = |corners: Vec<Target>| {
        let x = CornerRelief {
            base: ObjectId(2),
            corners,
            shape: ReliefShape::Circular,
            size: Some(8.0),
            own: Default::default(),
        };
        corner_relief(3, &x, &Cx::of(&tray), &Cancel::new())
    };
    let s = R + T;
    let (x0, x1, y0, y1) = (s + T, W - s - T, s + T, D - s - T);
    let edges = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
        .map(|[x, y]| edge(&tray, [x, y, T / 2.0]))
        .to_vec();
    let panel = target_at(&tray, 1, Kind::Face, [W / 2.0, D / 2.0, T]);
    let whole = make(vec![panel.clone()]).expect("the panel's corners");
    sane(&whole);
    let v = volume(&make(edges.clone()).expect("each corner by its edge"));
    close_to("the same four reliefs", volume(&whole), v, 1e-6 * v);
    // an edge of a corner the panel stands for too adds nothing
    let both = make(vec![panel, edges[0].clone()]).expect("both");
    close_to("once each", volume(&both), v, 1e-6 * v);
    // a panel no two bends meet at
    let x = CornerRelief {
        base: ObjectId(1),
        corners: vec![target_at(&b, 1, Kind::Face, [W / 2.0, D / 2.0, T])],
        shape: ReliefShape::Circular,
        size: None,
        own: Default::default(),
    };
    says(
        corner_relief(3, &x, &Cx::of(&b), &Cancel::new()),
        "two bends",
    );
}

#[test]
fn a_relief_needs_two_bends_and_room_for_itself() {
    let b = two_flanged();
    let x = CornerRelief {
        base: ObjectId(2),
        corners: vec![relief_corner(&b)],
        shape: ReliefShape::Circular,
        size: Some(100.0),
        own: Default::default(),
    };
    says(corner_relief(3, &x, &Cx::of(&b), &Cancel::new()), "too big");
    // a corner of the plate with no bends at it
    let plain = plate();
    let x = CornerRelief {
        base: ObjectId(1),
        corners: vec![corner_at(&plain, W, D)],
        shape: ReliefShape::Circular,
        size: None,
        own: Default::default(),
    };
    says(
        corner_relief(3, &x, &Cx::of(&plain), &Cancel::new()),
        "two bends",
    );
}

// ---- Hem ----

fn a_hem(edges: Vec<Target>, kind: HemKind, length: f64) -> Hem {
    Hem {
        base: ObjectId(1),
        edges,
        hem: kind,
        length,
        gap: None,
        radius: None,
        angle: None,
        outside: false,
        flip: false,
        start_offset: 0.0,
        end_offset: 0.0,
        relief: ReliefKind::Rectangular,
    }
}

fn hemmed(b: &Bodies, x: &Hem) -> Result<Bodies, BuildError> {
    hem(2, x, &Cx::of(b), &Cancel::new())
}

/// The run across the flat in `y`, with the far edge hemmed: the panel to where the bend
/// starts, the bend's allowance and the straight.
fn flat_run(after: &Bodies) -> f64 {
    let f = flat(after);
    let (lo, hi) = cad_features::box_of_shape(&f.shape);
    hi[1] - lo[1]
}

/// Each kind's flat against its closed form, with its bend past or at 180° in the
/// record, and its fold where the formula says.
#[test]
fn each_hem_lies_flat_at_its_closed_form() {
    let b = plate();
    let edge = || vec![top_edges(&b)[0].clone()];
    let at = |r: f64, degrees: f64| degrees.to_radians() * (r + K * T);
    let cases: Vec<(&str, Hem, f64, f64, f64)> = vec![
        {
            let r = T / 20.0;
            (
                "closed",
                a_hem(edge(), HemKind::Closed, 15.0),
                r,
                180.0,
                15.0 - (r + T),
            )
        },
        {
            let mut x = a_hem(edge(), HemKind::Open, 15.0);
            x.gap = Some(3.0);
            ("open", x, 1.5, 180.0, 15.0 - (1.5 + T))
        },
        {
            let mut x = a_hem(edge(), HemKind::Teardrop, 12.0);
            x.radius = Some(4.0);
            x.angle = Some(200.0);
            ("teardrop", x, 4.0, 200.0, 12.0)
        },
        {
            let mut x = a_hem(edge(), HemKind::Rolled, 0.0);
            x.radius = Some(5.0);
            x.angle = Some(270.0);
            ("rolled", x, 5.0, 270.0, 0.0)
        },
    ];
    for (name, x, r, degrees, straight) in cases {
        let after = hemmed(&b, &x).unwrap_or_else(|e| panic!("{name}: {}", e.message));
        sane(&after);
        let want = D - (r + T) + at(r, degrees) + straight;
        close_to(name, flat_run(&after), want, 1e-5);
        let sheet = the(&after).sheet.clone().expect("still a sheet");
        assert_eq!(sheet.bends.len(), 1, "{name}");
        close_to(name, sheet.bends[0].angle, degrees, 1e-9);
        // the fold's outer face where the edge was, nothing further out
        close_to(name, bounds(&after).1[1], D, 1e-5);
    }
}

/// Outside, the bend starts at the edge and the panel keeps all its length.
#[test]
fn a_hem_outside_starts_at_the_edge() {
    let b = plate();
    let mut x = a_hem(vec![top_edges(&b)[0].clone()], HemKind::Open, 15.0);
    x.gap = Some(2.0);
    x.outside = true;
    let after = hemmed(&b, &x).expect("it builds");
    sane(&after);
    let (r, straight) = (1.0, 15.0 - (1.0 + T));
    let want = D + PI * (r + K * T) + straight;
    close_to("run", flat_run(&after), want, 1e-5);
    close_to("reach", bounds(&after).1[1], D + r + T, 1e-5);
}

/// Up by default, and down when flipped: the fold goes back over the panel on that side.
#[test]
fn a_hem_folds_towards_the_side_it_is_told() {
    let b = plate();
    let mut x = a_hem(vec![top_edges(&b)[0].clone()], HemKind::Open, 15.0);
    x.gap = Some(2.0);
    let up = hemmed(&b, &x).expect("up");
    close_to("above", bounds(&up).1[2], T + 2.0 + T, 1e-5);
    close_to("flat below", bounds(&up).0[2], 0.0, 1e-5);
    x.flip = true;
    let down = hemmed(&b, &x).expect("down");
    close_to("below", bounds(&down).0[2], -(2.0 + T), 1e-5);
    close_to("flat above", bounds(&down).1[2], T, 1e-5);
    close_to("the same flat", flat_run(&down), flat_run(&up), 1e-5);
}

/// Stopped short with offsets, it gets reliefs as a flange does and still lies flat.
#[test]
fn a_hem_on_part_of_an_edge_gets_reliefs() {
    let b = plate();
    let mut x = a_hem(vec![top_edges(&b)[0].clone()], HemKind::Closed, 12.0);
    x.start_offset = 20.0;
    x.end_offset = 20.0;
    let after = hemmed(&b, &x).expect("it builds");
    sane(&after);
    flat(&after);
}

fn base_with_rule(rule: BendRule) -> Bodies {
    let sk = sketch_on(XY, rect(0.0, 0.0, W, D));
    let w = wires(1000, &sk);
    base_flange(
        1,
        &BaseFlange {
            profile: Profile::Sketch(ObjectId(1000)),
            thickness: T,
            radius: R,
            rule,
            side: SheetSide::One,
            depth: 0.0,
            mid_depth: false,
        },
        &XY,
        &w,
        &Cancel::new(),
    )
    .expect("a plate")
}

/// What cannot be built says why.
#[test]
fn what_a_hem_cannot_be_it_says() {
    let b = plate();
    let edge = || vec![top_edges(&b)[0].clone()];
    says(hemmed(&b, &a_hem(vec![], HemKind::Closed, 10.0)), "edges");
    says(hemmed(&b, &a_hem(edge(), HemKind::Closed, 1.0)), "short");
    let mut x = a_hem(edge(), HemKind::Teardrop, 10.0);
    x.angle = Some(120.0);
    says(hemmed(&b, &x), "more than 180");
    let mut x = a_hem(edge(), HemKind::Rolled, 0.0);
    x.angle = Some(359.0);
    says(hemmed(&b, &x), "at most 350");
    // a teardrop so long it would reach through the sheet
    let mut x = a_hem(edge(), HemKind::Teardrop, 45.0);
    x.angle = Some(260.0);
    says(hemmed(&b, &x), "into the sheet");
    // a hem's deduction means nothing
    let plain = base_with_rule(BendRule::Deduction(3.0));
    says(
        hemmed(
            &plain,
            &a_hem(vec![top_edges(&plain)[0].clone()], HemKind::Closed, 10.0),
        ),
        "deduction",
    );
}

/// A hem beside a flange at a corner is refused, either way round, and says what to do.
#[test]
fn a_hem_at_a_corner_with_a_flange_says_so() {
    let b = plate();
    let top = top_edges(&b);
    let once = build(2, &b, &spec(vec![top[0].clone()], 25.0)).unwrap();
    let mut x = a_hem(vec![edge(&once, [W, D / 2.0, T])], HemKind::Closed, 10.0);
    x.base = ObjectId(2);
    says(hem(3, &x, &Cx::of(&once), &Cancel::new()), "offset");
    let hemmed_first =
        hemmed(&b, &a_hem(vec![top[0].clone()], HemKind::Closed, 10.0)).expect("a hem");
    let mut f = spec(vec![edge(&hemmed_first, [W, D / 2.0, T])], 25.0);
    f.base = ObjectId(2);
    says(build(3, &hemmed_first, &f), "offset");
}

/// What a fold on a wall's top adds, each kept apart: the ring, its straight, less the
/// wall it takes back.
fn fold_on_a_wall(r: f64, turn: f64, straight: f64, run: f64) -> f64 {
    let s = if turn > PI / 2.0 {
        r + T
    } else {
        (r + T) * (turn / 2.0).tan()
    };
    (turn / 2.0 * ((r + T) * (r + T) - r * r) + straight * T - s * T) * run
}

/// A hem along a wall's top, the next wall a corner's gap away. Its cut of the wall's top
/// stops at that wall's edge: it once ran on across the gap and notched the next wall, a
/// third of a cubic millimetre that only showed as the flat refusing to lie flat.
#[test]
fn a_hem_on_a_wall_leaves_the_wall_beside_it_whole() {
    let b = plate();
    let top = top_edges(&b);
    for gap in [1.0, 0.2] {
        let two = build(
            2,
            &b,
            &EdgeFlange {
                gap,
                ..spec(vec![top[0].clone(), top[1].clone()], 25.0)
            },
        )
        .unwrap();
        let inner = target_at(&two, 1, Kind::Edge, [W / 2.0, D - T, 25.0]);
        let mut x = a_hem(vec![inner], HemKind::Open, 12.0);
        x.base = ObjectId(2);
        x.gap = Some(4.0);
        let after = hem(3, &x, &Cx::of(&two), &Cancel::new()).expect("it builds");
        sane(&after);
        let wall = W - T - gap / std::f64::consts::SQRT_2;
        let by_hand = fold_on_a_wall(2.0, PI, 12.0 - (2.0 + T), wall);
        close_to("what it adds", volume(&after) - volume(&two), by_hand, 1e-6);
        flat(&after);
    }
}

/// The same for a return flange, in a whole tray: its wall has a corner each end.
#[test]
fn a_flange_on_a_trays_wall_leaves_the_walls_beside_it_whole() {
    let b = plate();
    let tray = build(2, &b, &spec(top_edges(&b).to_vec(), 25.0)).unwrap();
    let inner = target_at(&tray, 1, Kind::Edge, [W / 2.0, D - T, 25.0]);
    let after = build(
        3,
        &tray,
        &EdgeFlange {
            base: ObjectId(2),
            ..spec(vec![inner], 12.0)
        },
    )
    .expect("it builds");
    sane(&after);
    let wall = W - 2.0 * (T + 1.0 / std::f64::consts::SQRT_2);
    let by_hand = fold_on_a_wall(R, PI / 2.0, 12.0 - (R + T), wall);
    close_to(
        "what it adds",
        volume(&after) - volume(&tray),
        by_hand,
        1e-6,
    );
    flat(&after);
}

/// A relief's circle is centred on its bends' lines, so a vertex of it lies just where a
/// bend's line is read, and which side of it rounding falls depends on where the part sits.
/// With one at each end, the bend once lost its line: the DXF went out with no mark for
/// that fold. Every size and place here, every bend keeps its line, between the reliefs.
#[test]
fn a_bend_with_a_relief_at_each_end_keeps_its_line() {
    let mut lost = vec![];
    // the places first seen to lose it, and the showcase's size where it sits
    for (t, r, w, d, l, x0, y0) in [
        (2.0, 2.0, 200.0, 120.0, 40.0, 250.0, 300.0),
        (1.5, 2.0, 137.0, 83.0, 31.0, 250.0, 300.0),
        (1.0, 1.0, 100.0, 60.0, 20.0, -50.0, 55.0),
    ] {
        {
            let sk = sketch_on(XY, rect(x0, y0, w, d));
            let wire = wires(1000, &sk);
            let b = base_flange(
                1,
                &BaseFlange {
                    profile: Profile::Sketch(ObjectId(1000)),
                    thickness: t,
                    radius: r,
                    rule: BendRule::K(K),
                    side: SheetSide::One,
                    depth: 0.0,
                    mid_depth: false,
                },
                &XY,
                &wire,
                &Cancel::new(),
            )
            .expect("a plate");
            let tops = [
                edge(&b, [x0 + w / 2.0, y0 + d, t]),
                edge(&b, [x0 + w, y0 + d / 2.0, t]),
                edge(&b, [x0 + w / 2.0, y0, t]),
                edge(&b, [x0, y0 + d / 2.0, t]),
            ];
            let tray = build(2, &b, &spec(tops.to_vec(), l)).expect("a tray");
            // both of the far bend's corners
            let inset = r + t + t;
            let x = CornerRelief {
                own: Default::default(),
                base: ObjectId(2),
                corners: vec![
                    edge(&tray, [x0 + w - inset, y0 + d - inset, t / 2.0]),
                    edge(&tray, [x0 + inset, y0 + d - inset, t / 2.0]),
                ],
                shape: ReliefShape::Circular,
                size: None,
            };
            let after = corner_relief(3, &x, &Cx::of(&tray), &Cancel::new()).expect("it cuts");
            let f = flat(&after);
            if f.bends.len() != 4 {
                lost.push((t, r, x0, y0, f.bends.len()));
            }
        }
    }
    assert!(lost.is_empty(), "lines lost at {lost:?}");
}

/// Laid flat, each face and edge says the feature that made what it was folded: a pick on the flat lights in the tree what a pick on the folded
/// part does. Its sides are split along the bend's lines, so the panel, the bend and the
/// wall are faces of their own.
#[test]
fn laid_flat_each_face_says_the_feature_that_made_it() {
    let b = an_l();
    let cut = cut_on_top(&b, rect(20.0, 10.0, 30.0, 15.0)).expect("it cuts");
    let f = flat(&cut);
    let (lo, hi) = flat_box(&f);
    let s = R + T;
    let maker_at = |p: [f64; 3]| -> Vec<u64> {
        let t = &f.shape.topology;
        (1..=t.faces.len() as u32)
            .filter(|i| {
                f.shape
                    .shape
                    .sub_shape(Kind::Face, *i)
                    .and_then(|face| face.distances_of(&[p]))
                    .is_ok_and(|d| d[0] < 1e-6)
            })
            .map(|i| f.shape.faces[i as usize - 1].made_by)
            .collect()
    };
    for z in [lo[2], hi[2]] {
        assert_eq!(
            maker_at([70.0, 30.0, z]),
            [1],
            "the panel, by the Base Flange"
        );
        assert_eq!(
            maker_at([70.0, D - s + ba(90.0) / 2.0, z]),
            [2],
            "the bend, by the Edge Flange"
        );
        assert_eq!(
            maker_at([70.0, D - s + ba(90.0) + 10.0, z]),
            [2],
            "the wall, by the Edge Flange"
        );
    }
    let mid = (lo[2] + hi[2]) / 2.0;
    assert_eq!(
        maker_at([35.0, 10.0, mid]),
        [9],
        "the hole's wall, by the Normal Cut"
    );
    // the front side is the Base Flange's; the side at x = W is one face with the wall's in
    // the folded part (the flange's), and so it is laid flat
    assert_eq!(maker_at([50.0, 0.0, mid]), [1], "the panel's front side");
    assert_eq!(
        maker_at([W, 30.0, mid]),
        [2],
        "the side the flange's wall shares"
    );
    // the hole's edges too, and the seams between the faces split along the bend
    let t = &f.shape.topology;
    let edge_maker = |p: [f64; 3]| -> Vec<u64> {
        (1..=t.edges.len() as u32)
            .filter(|i| {
                f.shape
                    .shape
                    .sub_shape(Kind::Edge, *i)
                    .and_then(|e| e.distances_of(&[p]))
                    .is_ok_and(|d| d[0] < 1e-6)
            })
            .map(|i| f.shape.edges[i as usize - 1].made_by)
            .collect()
    };
    assert_eq!(edge_maker([35.0, 10.0, hi[2]]), [9], "a hole's edge");
    assert_eq!(
        edge_maker([70.0, D - s, hi[2]]),
        [2],
        "past the start of the bend"
    );
}

// ---- Bend Notch ----

fn notched(
    b: &Bodies,
    base: u64,
    bends: Vec<Target>,
    all: bool,
    depth: f64,
) -> Result<Bodies, BuildError> {
    notched_as(b, base, bends, all, cad_features::NotchShape::V, depth)
}

fn notched_as(
    b: &Bodies,
    base: u64,
    bends: Vec<Target>,
    all: bool,
    shape: cad_features::NotchShape,
    depth: f64,
) -> Result<Bodies, BuildError> {
    cad_features::bend_notch(
        11,
        &cad_features::BendNotch {
            base: ObjectId(base),
            bends,
            all,
            shape,
            depth,
            own: Default::default(),
        },
        &Cx::of(b),
        &Cancel::new(),
    )
}

/// A V square at its point, `d` in from the edge and `2d` across there, at each end of
/// the bend's line: `d²` each off the flat, centred on the line.
#[test]
fn a_bend_is_notched_at_both_ends_of_its_line() {
    let b = an_l();
    let was = flat_area(&flat(&b));
    let s = R + T;
    // the bend's outer round face, half way round
    let h = (R + T) * std::f64::consts::FRAC_1_SQRT_2;
    let bend = target_at(&b, 1, Kind::Face, [W / 2.0, D - s + h, R + T - h]);
    let after = notched(&b, 2, vec![bend], false, 1.0).expect("it notches");
    sane(&after);
    let f = flat(&after);
    close_to("two notches", was - flat_area(&f), 2.0 * 1.0, 1e-5);
    // at x = 0 and x = W, centred on the bend's line in the flat
    let line = &f.bends[0];
    let mid_y = line.from[1];
    let (lo, hi) = flat_box(&f);
    let on = |p: [f64; 3]| {
        f.shape
            .shape
            .distances_of(&[p])
            .map(|d| d[0])
            .unwrap_or(f64::MAX)
    };
    for x in [0.0, W] {
        let inward = if x == 0.0 { 1.0 } else { -1.0 };
        // the V's point, a millimetre in on the line, is on the outline
        assert!(
            on([x + inward * 1.0, mid_y, lo[2]]) < 1e-6,
            "its point at x = {x}"
        );
        // and where it meets the edge, a millimetre either side of the line
        for side in [-1.0, 1.0] {
            assert!(on([x, mid_y + side, hi[2]]) < 1e-6, "its mouth at x = {x}");
        }
        // half way in, its middle is cut away
        assert!(
            on([x + inward * 0.5, mid_y, (lo[2] + hi[2]) / 2.0]) > 0.1,
            "cut at x = {x}"
        );
    }
}

/// All Bends notches every bend of the body picked; a size of nothing is refused.
#[test]
fn all_bends_notches_every_bend_and_a_depth_of_nothing_is_refused() {
    let b = plate();
    let tray = build(2, &b, &spec(top_edges(&b).to_vec(), 25.0)).unwrap();
    let was = flat_area(&flat(&tray));
    let any = target_at(&tray, 1, Kind::Face, [W / 2.0, D / 2.0, T]);
    let after = notched(&tray, 2, vec![any.clone()], true, 0.8).expect("it notches");
    sane(&after);
    // four bends, each line ending at the corners' reliefs on the flat's edge both ends
    close_to(
        "eight notches",
        was - flat_area(&flat(&after)),
        8.0 * 0.64,
        1e-5,
    );
    let e = notched(&tray, 2, vec![any], true, 0.0).expect_err("refused");
    assert!(e.message.contains("more than zero"), "{}", e.message);
}

/// Each shape takes what it says off the flat at each end of the line: a V `s²`, a square
/// `s²`, a round half a circle of radius `s`.
#[test]
fn each_notch_shape_takes_its_own_area() {
    use cad_features::NotchShape;
    let b = an_l();
    let was = flat_area(&flat(&b));
    let s = R + T;
    let h = (R + T) * std::f64::consts::FRAC_1_SQRT_2;
    let bend = target_at(&b, 1, Kind::Face, [W / 2.0, D - s + h, R + T - h]);
    // a round on a bend is laid flat by its points, within the 0.01 mm a flat is held to:
    // its area to a few thousandths of a square millimetre
    for (shape, size, each, within) in [
        (NotchShape::V, 1.5, 1.5 * 1.5, 1e-5),
        (NotchShape::Square, 1.5, 1.5 * 1.5, 1e-5),
        (NotchShape::Round, 1.2, PI * 1.2 * 1.2 / 2.0, 0.005),
    ] {
        let after = notched_as(&b, 2, vec![bend.clone()], false, shape, size)
            .unwrap_or_else(|e| panic!("{shape:?}: {}", e.message));
        sane(&after);
        close_to(
            &format!("{shape:?}"),
            was - flat_area(&flat(&after)),
            2.0 * each,
            within,
        );
    }
}

/// A partial flange's line ends in its reliefs' slots: the flat's outside edge, so notched.
#[test]
fn a_line_ending_in_a_reliefs_slot_is_notched() {
    let b = plate();
    let x = EdgeFlange {
        start_offset: 20.0,
        end_offset: 20.0,
        ..spec(vec![top_edges(&b)[0].clone()], 25.0)
    };
    let part = build(2, &b, &x).expect("a partial flange");
    let was = flat_area(&flat(&part));
    let s = R + T;
    let h = (R + T) * std::f64::consts::FRAC_1_SQRT_2;
    let bend = target_at(&part, 1, Kind::Face, [W / 2.0, D - s + h, R + T - h]);
    let after = notched(&part, 2, vec![bend], false, 0.8).expect("it notches");
    close_to(
        "both ends, in the slots",
        was - flat_area(&flat(&after)),
        2.0 * 0.64,
        1e-5,
    );
}
