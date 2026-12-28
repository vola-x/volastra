//! Extrude: every end condition with a second
//! direction and thin walls, profiles of every shape, curved and slanted
//! faces to end on, lengths at the edge of nothing, coplanar and coincident
//! booleans. Volumes are worked out by hand; every refusal says why.

mod common;
use cad_features::{End, Extrude, Operation, Pick, Thin, ThinSide};
use cad_model::ObjectId;
use cad_occt::Kind;
use common::*;
use std::f64::consts::{FRAC_PI_2, PI};

fn x_blind(length: f64) -> Extrude {
    Extrude::blind(ObjectId(1), length)
}

fn x_with(end: End) -> Extrude {
    Extrude {
        end,
        ..x_blind(1.0)
    }
}

fn sentence(r: Result<Made, cad_model::BuildError>) -> String {
    match r {
        Err(e) => {
            assert!(!e.cancelled);
            assert!(e.message.english().len() > 8, "a sentence: {e:?}");
            e.message.english()
        }
        Ok((b, ..)) => panic!("built: {} bodies, volume {}", b.len(), volume(&b)),
    }
}

// ---- profiles

#[test]
fn a_blind_extrude_of_every_kind_of_profile_is_its_area_times_its_length() {
    let stadium = {
        let (r, l) = (3.0, 8.0);
        vec![
            line([0.0, -r], [l, -r]),
            arc([l, 0.0], r, -FRAC_PI_2, FRAC_PI_2),
            line([l, r], [0.0, r]),
            arc([0.0, 0.0], r, FRAC_PI_2, 3.0 * FRAC_PI_2),
        ]
    };
    let mut holed = rect(0.0, 0.0, 20.0, 10.0);
    holed.push(circle([10.0, 5.0], 3.0));
    let mut islands = rect(0.0, 0.0, 30.0, 30.0);
    islands.extend(rect(5.0, 5.0, 20.0, 20.0));
    islands.extend(rect(10.0, 10.0, 10.0, 10.0));
    let mut two_apart = rect(0.0, 0.0, 5.0, 5.0);
    two_apart.extend(rect(20.0, 0.0, 5.0, 5.0));
    let el = vec![(
        cad_protocol::sketch::Geometry::Ellipse {
            center: [0.0, 0.0],
            major_radius: 6.0,
            minor_radius: 2.0,
            angle: 0.3,
        },
        false,
    )];
    let cases: Vec<(&str, Vec<Geo>, f64, u32)> = vec![
        ("rectangle", rect(0.0, 0.0, 20.0, 10.0), 200.0, 1),
        (
            "an L",
            polygon(&[
                [0.0, 0.0],
                [20.0, 0.0],
                [20.0, 5.0],
                [10.0, 5.0],
                [10.0, 10.0],
                [0.0, 10.0],
            ]),
            150.0,
            1,
        ),
        ("a circle", vec![circle([2.0, 3.0], 3.0)], PI * 9.0, 1),
        (
            "a stadium of lines and arcs",
            stadium,
            2.0 * 3.0 * 8.0 + PI * 9.0,
            1,
        ),
        ("a rectangle with a hole", holed, 200.0 - PI * 9.0, 1),
        (
            "islands in holes in a plate",
            islands,
            900.0 - 400.0 + 100.0,
            2,
        ),
        ("Select two different places", two_apart, 50.0, 2),
        ("an ellipse", el, PI * 6.0 * 2.0, 1),
    ];
    for length in [5.0, -5.0, 1e-3, 1e4] {
        for (name, geos, area, n_solids) in &cases {
            let (b, tool, _) = extrude_on(&Bodies0::none(), 3, &x_blind(length), XY, geos.clone())
                .unwrap_or_else(|e| panic!("{name} by {length}: {e:?}"));
            assert!(valid(&b), "{name} by {length}");
            assert_unique(&b);
            assert_eq!(solids(&b), *n_solids, "{name}");
            assert!(
                close(volume(&b), area * length.abs(), 1e-9),
                "{name} by {length}: {} against {}",
                volume(&b),
                area * length.abs()
            );
            let (lo, hi) = bounds(&b);
            let (z0, z1) = if length > 0.0 {
                (0.0, length)
            } else {
                (length, 0.0)
            };
            assert!(
                close(lo[2], z0, 1e-9) && close(hi[2], z1, 1e-9),
                "{name} by {length}: z in [{}, {}]",
                lo[2],
                hi[2]
            );
            assert!(close(volume_of_shape(&tool), area * length.abs(), 1e-9));
        }
    }
}

/// Where a body is needed and none is: a stand-in for `Bodies::default()`.
struct Bodies0;
impl Bodies0 {
    fn none() -> cad_features::Bodies {
        cad_features::Bodies::default()
    }
}

fn volume_of_shape(s: &cad_topo::NamedShape) -> f64 {
    s.shape.mass_properties().unwrap().volume
}

#[test]
fn a_slanted_sketch_plane_extrudes_along_its_own_normal() {
    for (origin, normal) in [
        ([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
        ([5.0, -3.0, 2.0], [0.0, 3.0, 1.0]),
        ([0.0; 3], [-1.0, 0.2, 0.0]),
    ] {
        let plane = plane_through(origin, normal);
        let (b, ..) = extrude_on(
            &Bodies0::none(),
            3,
            &x_blind(4.0),
            plane,
            rect(0.0, 0.0, 10.0, 5.0),
        )
        .unwrap();
        assert!(valid(&b));
        assert!(close(volume(&b), 200.0, 1e-9));
        // the far face is 4 along the normal
        let n = plane.normal;
        let c = b.0[0].shape.shape.mass_properties().unwrap().centre;
        let along =
            (c[0] - origin[0]) * n[0] + (c[1] - origin[1]) * n[1] + (c[2] - origin[2]) * n[2];
        assert!(
            close(along, 2.0, 1e-9),
            "{normal:?}: the centre is half way: {along}"
        );
    }
}

// ---- ends

#[test]
fn mid_plane_two_directions_and_both_signs_reach_where_they_say() {
    let z = |x: Extrude| {
        let (b, ..) = extrude_on(&Bodies0::none(), 3, &x, XY, rect(0.0, 0.0, 10.0, 10.0)).unwrap();
        let (lo, hi) = bounds(&b);
        (lo[2], hi[2], volume(&b))
    };
    let mid = z(x_with(End::MidPlane { length: 6.0 }));
    assert!(close(mid.0, -3.0, 1e-9) && close(mid.1, 3.0, 1e-9) && close(mid.2, 600.0, 1e-9));
    let mid_neg = z(x_with(End::MidPlane { length: -6.0 }));
    assert!(
        close(mid_neg.0, -3.0, 1e-9) && close(mid_neg.1, 3.0, 1e-9),
        "mid plane is symmetric whichever the sign"
    );
    let two = z(Extrude {
        second: Some(End::Blind { length: 7.0 }),
        ..x_with(End::Blind { length: 4.0 })
    });
    assert!(close(two.0, -7.0, 1e-9) && close(two.1, 4.0, 1e-9) && close(two.2, 1100.0, 1e-9));
    let two_rev = z(Extrude {
        second: Some(End::Blind { length: 7.0 }),
        ..x_with(End::Blind { length: -4.0 })
    });
    assert!(
        close(two_rev.0, -4.0, 1e-9) && close(two_rev.1, 7.0, 1e-9),
        "reversed: Direction 2 goes the other way too: ({}, {})",
        two_rev.0,
        two_rev.1
    );
    // the same part with the lengths the other way round
    let swapped = z(Extrude {
        second: Some(End::Blind { length: 4.0 }),
        ..x_with(End::Blind { length: 7.0 })
    });
    assert!(close(swapped.0, -4.0, 1e-9) && close(swapped.1, 7.0, 1e-9));
}

#[test]
fn a_second_direction_that_cannot_be_is_refused_saying_so() {
    let r = |x: Extrude| {
        sentence(extrude_on(
            &Bodies0::none(),
            3,
            &x,
            XY,
            rect(0.0, 0.0, 10.0, 10.0),
        ))
    };
    assert_eq!(
        r(Extrude {
            second: Some(End::Blind { length: 2.0 }),
            ..x_with(End::MidPlane { length: 4.0 })
        }),
        "Mid Plane already extrudes both ways"
    );
    assert_eq!(
        r(Extrude {
            second: Some(End::MidPlane { length: 2.0 }),
            ..x_with(End::Blind { length: 4.0 })
        }),
        "Direction 2 cannot use Mid Plane"
    );
    assert!(
        r(Extrude {
            second: Some(End::Blind { length: 0.0 }),
            ..x_with(End::Blind { length: 4.0 })
        })
        .contains("Direction 2")
    );
}

#[test]
fn lengths_that_are_nothing_or_not_numbers_are_refused_and_the_least_that_is_something_builds() {
    for l in [
        0.0,
        -0.0,
        1e-7,
        -1e-7,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let why = sentence(extrude_on(
            &Bodies0::none(),
            3,
            &x_blind(l),
            XY,
            rect(0.0, 0.0, 10.0, 10.0),
        ));
        assert!(why.contains("the extrude distance"), "{l}: {why}");
    }
    for l in [1e-6, 2e-6, -1e-6] {
        let (b, ..) = extrude_on(
            &Bodies0::none(),
            3,
            &x_blind(l),
            XY,
            rect(0.0, 0.0, 10.0, 10.0),
        )
        .unwrap_or_else(|e| panic!("{l}: {e:?}"));
        assert!(close(volume(&b), 100.0 * l.abs(), 1e-6), "{l}");
    }
    // a profile as small as that
    let (b, ..) = extrude_on(
        &Bodies0::none(),
        3,
        &x_blind(1e-3),
        XY,
        rect(0.0, 0.0, 1e-3, 1e-3),
    )
    .unwrap();
    assert!(valid(&b) && close(volume(&b), 1e-9, 1e-6));
    // a profile a kilometre wide
    let (b, ..) = extrude_on(
        &Bodies0::none(),
        3,
        &x_blind(1.0),
        XY,
        rect(0.0, 0.0, 1e6, 1e6),
    )
    .unwrap();
    assert!(close(volume(&b), 1e12, 1e-9));
}

#[test]
fn through_all_goes_as_far_as_the_part_does_and_a_cut_goes_through_whatever_is_there() {
    // a plate 40 x 30 x 5 and a tall block apart from it
    let plate = block(40.0, 30.0, 5.0);
    let tall = boss(&plate, 7, XY, rect(60.0, 0.0, 10.0, 10.0), 20.0);
    assert_eq!(tall.len(), 2);
    // added from below, through all: to the top of the tallest
    let (b, tool, _) = extrude_on(
        &tall,
        8,
        &Extrude {
            merge: false,
            operation: Operation::Add,
            ..x_with(End::ThroughAll { reversed: false })
        },
        at(-10.0),
        rect(80.0, 0.0, 5.0, 5.0),
    )
    .unwrap();
    let (lo, hi) = bounds(&b);
    assert!(close(lo[2], -10.0, 1e-9));
    let m = tool.shape.mass_properties().unwrap();
    assert!(
        close(m.high[2] - m.low[2], 10.0 + 20.0 + 1.0 - 1.0, 1e-9) || m.high[2] >= 20.0,
        "tool z from {} to {}",
        m.low[2],
        m.high[2]
    );
    assert!(hi[2] >= 20.0);
    // cut through all from the top of the plate, down: a hole all the way
    let (cut, ..) = extrude_on(
        &plate,
        8,
        &Extrude {
            operation: Operation::Cut,
            ..x_with(End::ThroughAll { reversed: true })
        },
        at(5.0),
        vec![circle([20.0, 15.0], 4.0)],
    )
    .unwrap();
    assert!(valid(&cut));
    assert!(close(
        volume(&cut),
        40.0 * 30.0 * 5.0 - PI * 16.0 * 5.0,
        1e-9
    ));
    let g = &cut.0[0];
    assert_eq!(
        g.shape.faces.len(),
        7,
        "a wall, and the plate's six with a hole in two of them"
    );
    // the cut's two ends are the plate's faces: through, not into a pocket
    assert_eq!(
        g.shape.faces.iter().filter(|f| f.made_by == 8).count(),
        1,
        "one new face: the wall"
    );
}

#[test]
fn up_to_next_stops_at_the_next_face_whether_it_adds_or_cuts() {
    // a plate overhead, 10 above the ground
    let ground = block(30.0, 30.0, 2.0);
    let roof = boss(&ground, 5, at(12.0), rect(0.0, 0.0, 30.0, 30.0), 3.0);
    assert_eq!(roof.len(), 2, "the roof floats");
    // a post from the ground up to the roof's underside
    let (b, ..) = extrude_on(
        &roof,
        6,
        &x_with(End::UpToNext { reversed: false }),
        at(2.0),
        rect(10.0, 10.0, 4.0, 4.0),
    )
    .unwrap();
    assert!(valid(&b));
    assert_eq!(b.len(), 1, "post, ground and roof are one body");
    assert!(
        close(
            volume(&b),
            30.0 * 30.0 * 2.0 + 30.0 * 30.0 * 3.0 + 16.0 * 10.0,
            1e-9
        ),
        "{}",
        volume(&b)
    );
    // and with nothing above it, there is no next
    let why = sentence(extrude_on(
        &ground,
        6,
        &x_with(End::UpToNext { reversed: false }),
        at(2.0),
        rect(10.0, 10.0, 4.0, 4.0),
    ));
    assert!(why.contains("found no face past the profile"), "{why}");
}

#[test]
fn up_to_a_vertex_ends_on_the_plane_through_it_and_refuses_what_is_behind_or_level() {
    let ground = block(30.0, 30.0, 2.0);
    let tip = ObjectId(9);
    let _ = tip;
    let to = |z: f64| {
        extrude_on(
            &ground,
            6,
            &x_with(End::UpToVertex {
                vertex: Pick::Point { at: [3.0, 3.0, z] },
                reversed: false,
            }),
            at(2.0),
            rect(10.0, 10.0, 4.0, 4.0),
        )
    };
    let (b, ..) = to(9.5).unwrap();
    assert!(close(volume(&b), 30.0 * 30.0 * 2.0 + 16.0 * 7.5, 1e-9));
    assert!(sentence(to(2.0)).contains("level with the profile"));
    assert!(sentence(to(2.0 + 1e-7)).contains("level with the profile"));
    assert!(sentence(to(0.5)).contains("is behind the profile"));
}

/// A point that is not a number is not a point: refused, not built from NaN
/// and waited for.
#[test]
fn a_point_that_is_not_a_number_is_refused_not_waited_for() {
    for z in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let r = within(10, move || {
            let ground = block(30.0, 30.0, 2.0);
            extrude_on(
                &ground,
                6,
                &x_with(End::UpToVertex {
                    vertex: Pick::Point { at: [3.0, 3.0, z] },
                    reversed: false,
                }),
                at(2.0),
                rect(10.0, 10.0, 4.0, 4.0),
            )
            .map(|m| m.0.len())
            .map_err(|e| e.message)
        })
        .unwrap_or_else(|| panic!("z = {z}: no answer in ten seconds"));
        assert!(r.is_err(), "z = {z}: built: {r:?}");
    }
}

#[test]
fn up_to_a_surface_ends_on_a_flat_face_a_slanted_one_and_a_curved_one() {
    // a wedge: 20 wide, its top rising from 4 at x=0 to 10 at x=20 (z = 4 + 0.3 x), 10 deep
    let wedge = {
        let plane = plane_through([0.0; 3], [0.0, -1.0, 0.0]);
        extrude_on(
            &Bodies0::none(),
            2,
            &Extrude::blind(ObjectId(1), -10.0),
            plane,
            polygon(&[[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 4.0]]),
        )
        .unwrap()
        .0
    };
    assert!(close(
        volume(&wedge),
        0.5 * (4.0 + 10.0) * 20.0 * 10.0,
        1e-9
    ));
    let top = pick_at(&wedge, 2, Kind::Face, [10.0, 5.0, 7.0]);
    // a post from below up to the slope
    let (b, tool, verdicts) = extrude_on(
        &wedge,
        6,
        &Extrude {
            merge: false,
            ..x_with(End::UpToSurface {
                face: top,
                reversed: false,
            })
        },
        at(-10.0),
        rect(2.0, 2.0, 4.0, 4.0),
    )
    .unwrap();
    assert_eq!(b.len(), 2);
    assert!(matches!(verdicts[..], [(_, cad_topo::Verdict::Kept(_))]));
    // under the square x 2..6: the slope z = 4 + 0.3 x, its mean 4 + 0.3 x 4
    assert!(
        close(
            volume_of_shape(&tool),
            16.0 * (10.0 + 4.0 + 0.3 * 4.0),
            1e-9
        ),
        "{}",
        volume_of_shape(&tool)
    );
    // a face that runs along the extrude never ends
    let side = pick_at(&wedge, 2, Kind::Face, [0.0, 5.0, 2.0]);
    let why = sentence(extrude_on(
        &wedge,
        6,
        &x_with(End::UpToSurface {
            face: side,
            reversed: false,
        }),
        at(-10.0),
        rect(2.0, 2.0, 4.0, 4.0),
    ));
    assert!(
        why.contains("never reaches it")
            || why.contains("does not cover the whole profile")
            || why.contains("behind"),
        "{why}"
    );
    // a face behind the profile
    let floor = pick_at(&wedge, 2, Kind::Face, [10.0, 5.0, 0.0]);
    let why = sentence(extrude_on(
        &wedge,
        6,
        &x_with(End::UpToSurface {
            face: floor,
            reversed: false,
        }),
        at(5.0),
        rect(2.0, 2.0, 4.0, 4.0),
    ));
    assert!(why.contains("is behind the profile"), "{why}");
}

#[test]
fn up_to_a_cylinder_follows_it() {
    // a cylinder lying along y, radius 10, its axis at z = 0: x^2 + z^2 <= 100
    let plane = plane_through([0.0, -10.0, 0.0], [0.0, 1.0, 0.0]);
    let cyl = extrude_on(
        &Bodies0::none(),
        2,
        &Extrude::blind(ObjectId(1), 20.0),
        plane,
        vec![circle([0.0, 0.0], 10.0)],
    )
    .unwrap()
    .0;
    assert!(close(volume(&cyl), PI * 100.0 * 20.0, 1e-9));
    let face = pick_at(&cyl, 2, Kind::Face, [0.0, 0.0, -10.0]);
    // a post 4 x 4 from z = -30 up to the cylinder's underside
    let (b, tool, _) = extrude_on(
        &cyl,
        6,
        &Extrude {
            merge: false,
            ..x_with(End::UpToSurface {
                face,
                reversed: false,
            })
        },
        at(-30.0),
        rect(-2.0, -2.0, 4.0, 4.0),
    )
    .unwrap();
    assert!(valid(&b));
    // the integral over x in [-2, 2] of (30 - sqrt(100 - x^2)), times the depth 4
    let i: f64 = {
        // Simpson over 2000 panels
        let f = |x: f64| 30.0 - (100.0 - x * x).sqrt();
        let n = 2000;
        let h = 4.0 / n as f64;
        (0..n)
            .map(|k| {
                let a = -2.0 + k as f64 * h;
                h / 6.0 * (f(a) + 4.0 * f(a + h / 2.0) + f(a + h))
            })
            .sum()
    };
    assert!(
        close(volume_of_shape(&tool), 4.0 * i, 1e-7),
        "{} against {}",
        volume_of_shape(&tool),
        4.0 * i
    );
}

// ---- thin walls

#[test]
fn thin_walls_are_the_band_the_profile_makes_inside_outside_or_both_ways() {
    let t = 1.0;
    let run = |geos: Vec<Geo>, side: ThinSide, t: f64| {
        extrude_on(
            &Bodies0::none(),
            3,
            &Extrude {
                thin: Some(Thin { thickness: t, side }),
                ..x_blind(5.0)
            },
            XY,
            geos,
        )
    };
    let (w, d) = (20.0, 10.0);
    let r = rect(0.0, 0.0, w, d);
    let out = run(r.clone(), ThinSide::Outside, t).unwrap().0;
    assert!(
        close(
            volume(&out),
            ((w + 2.0 * t) * (d + 2.0 * t) - w * d) * 5.0,
            1e-9
        ),
        "outside, mitred corners"
    );
    let inn = run(r.clone(), ThinSide::Inside, t).unwrap().0;
    assert!(close(
        volume(&inn),
        (w * d - (w - 2.0 * t) * (d - 2.0 * t)) * 5.0,
        1e-9
    ));
    let mid = run(r.clone(), ThinSide::MidPlane, t).unwrap().0;
    assert!(close(
        volume(&mid),
        ((w + t) * (d + t) - (w - t) * (d - t)) * 5.0,
        1e-9
    ));
    assert!(valid(&out) && valid(&inn) && valid(&mid));
    // a circle: a ring
    let ring = run(vec![circle([0.0, 0.0], 5.0)], ThinSide::MidPlane, 0.5)
        .unwrap()
        .0;
    assert!(close(
        volume(&ring),
        PI * (5.25f64.powi(2) - 4.75f64.powi(2)) * 5.0,
        1e-9
    ));
    // an open line widened to one side and the other
    let strip = |side| {
        run(vec![line([0.0, 0.0], [20.0, 0.0])], side, 2.0)
            .unwrap()
            .0
    };
    for side in [ThinSide::Outside, ThinSide::Inside, ThinSide::MidPlane] {
        let b = strip(side);
        assert!(close(volume(&b), 20.0 * 2.0 * 5.0, 1e-9), "{side:?}");
    }
    let (o, i) = (
        bounds(&strip(ThinSide::Outside)),
        bounds(&strip(ThinSide::Inside)),
    );
    assert!(
        close(o.0[1], 0.0, 1e-9) && close(o.1[1], 2.0, 1e-9)
            || close(o.0[1], -2.0, 1e-9) && close(o.1[1], 0.0, 1e-9)
    );
    assert!((o.0[1] - i.0[1]).abs() > 1.9, "opposite sides");
}

/// A ring's wall was nothing on a plane facing back along an axis, OCCT's
/// offset of a lone circle going by its plane's way.
#[test]
fn a_ring_is_the_same_whichever_way_its_plane_faces() {
    let (r, t) = (170.0f64, 6.0f64);
    for normal in [
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [-0.995, 0.0, -0.0995],
    ] {
        for (side, inner, outer) in [
            (ThinSide::Inside, r - t, r),
            (ThinSide::Outside, r, r + t),
            (ThinSide::MidPlane, r - t / 2.0, r + t / 2.0),
        ] {
            let x = Extrude {
                thin: Some(Thin { thickness: t, side }),
                ..x_blind(5.0)
            };
            let plane = plane_through([0.0; 3], normal);
            let ring = extrude_on(&Bodies0::none(), 3, &x, plane, vec![circle([0.0, 0.0], r)])
                .unwrap()
                .0;
            let want = PI * (outer * outer - inner * inner) * 5.0;
            assert!(close(volume(&ring), want, 1e-6), "{normal:?} {side:?}");
        }
    }
}

#[test]
fn a_thin_wall_that_is_nothing_or_too_thick_is_refused_in_words() {
    let thin = |geos: Vec<Geo>, side: ThinSide, t: f64| {
        extrude_on(
            &Bodies0::none(),
            3,
            &Extrude {
                thin: Some(Thin { thickness: t, side }),
                ..x_blind(5.0)
            },
            XY,
            geos,
        )
    };
    for t in [0.0, 1e-7, f64::NAN] {
        assert!(
            sentence(thin(rect(0.0, 0.0, 20.0, 10.0), ThinSide::Outside, t)).contains("thick"),
            "{t}"
        );
    }
    // a wall inward thicker than half the width has nothing left to be
    let why = sentence(thin(rect(0.0, 0.0, 20.0, 10.0), ThinSide::Inside, 5.5));
    assert!(why.contains("too thick"), "{why}");
    // just under half the width: the whole inside is wall
    let (b, ..) = thin(rect(0.0, 0.0, 20.0, 10.0), ThinSide::Inside, 4.99).unwrap();
    assert!(valid(&b));
}

// ---- merging, cutting, and the operation

#[test]
fn an_added_extrude_merges_into_the_body_it_touches_and_stands_apart_when_asked_or_when_apart() {
    let plate = block(30.0, 30.0, 5.0);
    let on = |merge: bool, geos: Vec<Geo>, z: f64| {
        extrude_on(
            &plate,
            6,
            &Extrude {
                merge,
                ..x_blind(4.0)
            },
            at(z),
            geos,
        )
        .unwrap()
        .0
    };
    let merged = on(true, rect(5.0, 5.0, 5.0, 5.0), 5.0);
    assert_eq!(merged.len(), 1);
    assert!(close(volume(&merged), 30.0 * 30.0 * 5.0 + 25.0 * 4.0, 1e-9));
    let apart = on(false, rect(5.0, 5.0, 5.0, 5.0), 5.0);
    assert_eq!(apart.len(), 2, "merge off: a body of its own");
    let away = on(true, rect(5.0, 5.0, 5.0, 5.0), 20.0);
    assert_eq!(away.len(), 2, "apart: nothing to merge into");
    // flush with a side: the sides are one face
    let flush = on(true, rect(20.0, 5.0, 10.0, 5.0), 5.0);
    let right = flush.0[0].shape.faces.len();
    assert_eq!(
        right,
        6 + 4,
        "the boss' four sides over the block's six; its flush side joins the block's"
    );
    assert_eq!(flush.0[0].shape.shape.solids(), 1);
    // touching along an edge only: still one body, as the kernel's MultiFuse makes it
    let corner = on(true, rect(30.0, 30.0, 5.0, 5.0), 5.0);
    assert!(valid(&corner));
}

#[test]
fn the_operation_is_decided_by_where_the_profile_starts_unless_it_is_said() {
    let plate = block(30.0, 30.0, 5.0);
    // from the top going down: into material, it cuts; going up, it adds
    let down = extrude_on(
        &plate,
        6,
        &x_blind(-2.0),
        at(5.0),
        rect(10.0, 10.0, 5.0, 5.0),
    )
    .unwrap()
    .0;
    assert!(
        close(volume(&down), 4500.0 - 25.0 * 2.0, 1e-9),
        "went into the material: a pocket"
    );
    let up = extrude_on(
        &plate,
        6,
        &x_blind(2.0),
        at(5.0),
        rect(10.0, 10.0, 5.0, 5.0),
    )
    .unwrap()
    .0;
    assert!(close(volume(&up), 4500.0 + 25.0 * 2.0, 1e-9));
    // said: a cut that is not in the material is no cut
    let why = sentence(extrude_on(
        &plate,
        6,
        &Extrude {
            operation: Operation::Cut,
            ..x_blind(2.0)
        },
        at(5.0),
        rect(10.0, 10.0, 5.0, 5.0),
    ));
    assert!(why.contains("does not touch the model"), "{why}");
    let why = sentence(extrude_on(
        &Bodies0::none(),
        6,
        &Extrude {
            operation: Operation::Cut,
            ..x_blind(2.0)
        },
        at(5.0),
        rect(10.0, 10.0, 5.0, 5.0),
    ));
    assert_eq!(why, "There is no solid to cut");
    // Add into material is a union that adds nothing
    let inside = extrude_on(
        &plate,
        6,
        &Extrude {
            operation: Operation::Add,
            ..x_blind(-2.0)
        },
        at(5.0),
        rect(10.0, 10.0, 5.0, 5.0),
    )
    .unwrap()
    .0;
    assert!(close(volume(&inside), 4500.0, 1e-9));
    // a cut that takes the whole of two bodies cuts each its own
    let two = boss(&plate, 7, at(20.0), rect(0.0, 0.0, 30.0, 30.0), 5.0);
    assert_eq!(two.len(), 2);
    let cut = extrude_on(
        &two,
        8,
        &Extrude {
            operation: Operation::Cut,
            ..x_with(End::ThroughAll { reversed: true })
        },
        at(30.0),
        vec![circle([15.0, 15.0], 3.0)],
    )
    .unwrap()
    .0;
    assert_eq!(cut.len(), 2);
    for b in cut.iter() {
        assert!(
            close(volume_of(b), 4500.0 - PI * 9.0 * 5.0, 1e-9),
            "each cut through its own thickness"
        );
    }
}

/// A cut that takes the whole of one body takes that body away and cuts the
/// others it reaches; the bodies, cut side by side, come out as one cut after another would leave them.
#[test]
fn a_cut_that_takes_the_whole_of_a_body_takes_it_away_and_cuts_the_rest() {
    // a block, and a small block above it, a body of its own
    let lower = block(10.0, 10.0, 10.0);
    let both = boss(&lower, 3, at(20.0), rect(3.0, 3.0, 4.0, 4.0), 5.0);
    assert_eq!(both.len(), 2);
    // down from z = 30 to z = 8: the whole of the small block, and a pocket
    // 2 deep in the block
    let cut = extrude_on(
        &both,
        4,
        &Extrude {
            operation: Operation::Cut,
            ..x_blind(-22.0)
        },
        at(30.0),
        rect(2.0, 2.0, 6.0, 6.0),
    )
    .unwrap()
    .0;
    let ids: Vec<_> = cut.iter().map(|b| b.id).collect();
    assert_eq!(ids, vec![lower.0[0].id], "the small block taken away");
    assert!(
        close(volume(&cut), 1000.0 - 36.0 * 2.0, 1e-9),
        "{}",
        volume(&cut)
    );
}

// ---- profiles that are not profiles

#[test]
fn a_profile_that_is_not_a_closed_shape_is_refused_saying_what_is_wrong_with_it() {
    let open = sentence(extrude_on(
        &Bodies0::none(),
        3,
        &x_blind(5.0),
        XY,
        vec![
            line([0.0, 0.0], [10.0, 0.0]),
            line([10.0, 0.0], [10.0, 10.0]),
        ],
    ));
    assert!(open.contains("not closed"), "{open}");
    // construction geometry is no profile: nothing to sweep
    let s = sketch_on(
        XY,
        rect(0.0, 0.0, 10.0, 10.0)
            .into_iter()
            .map(construction)
            .collect(),
    );
    assert!(cad_features::sketch_wires(1, &s).unwrap().is_none());
}

/// Two squares side by side, their curves meeting three at a point where
/// the line between them ends: closed, so not said to be open, but which
/// of them to take is the user's, so they are to be picked.
#[test]
fn regions_side_by_side_are_refused_as_such_not_as_open() {
    let side_by_side = vec![
        line([0.0, 0.0], [10.0, 0.0]),
        line([10.0, 0.0], [20.0, 0.0]),
        line([20.0, 0.0], [20.0, 10.0]),
        line([20.0, 10.0], [10.0, 10.0]),
        line([10.0, 10.0], [0.0, 10.0]),
        line([0.0, 10.0], [0.0, 0.0]),
        line([10.0, 0.0], [10.0, 10.0]),
    ];
    let said = sentence(extrude_on(
        &Bodies0::none(),
        3,
        &x_blind(5.0),
        XY,
        side_by_side,
    ));
    assert!(said.contains("contains several regions"), "{said}");
    assert!(!said.contains("not closed"), "{said}");
    // a square with a stray line off a corner is open, not regions
    let mut stray = rect(0.0, 0.0, 10.0, 10.0);
    stray.push(line([10.0, 10.0], [15.0, 15.0]));
    let said = sentence(extrude_on(&Bodies0::none(), 3, &x_blind(5.0), XY, stray));
    assert!(!said.contains("contains several regions"), "{said}");
}

#[test]
fn a_bowtie_a_gap_and_a_lone_point_are_refused_or_built_valid_never_a_broken_solid() {
    let bowtie = polygon(&[[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]]);
    match extrude_on(&Bodies0::none(), 3, &x_blind(5.0), XY, bowtie) {
        Err(e) => assert!(e.message.english().len() > 8, "{e:?}"),
        Ok((b, ..)) => assert!(valid(&b), "a bowtie built and not valid"),
    }
    // a gap too small to see: the ends do not meet
    let gap = vec![
        line([0.0, 0.0], [10.0, 0.0]),
        line([10.0, 0.0], [10.0, 10.0]),
        line([10.0, 10.0], [0.0, 10.0]),
        line([0.0, 10.0], [0.0, 1e-3]),
    ];
    match extrude_on(&Bodies0::none(), 3, &x_blind(5.0), XY, gap) {
        Err(e) => assert!(
            e.message.contains("not closed") || e.message.english().len() > 8,
            "{e:?}"
        ),
        Ok((b, ..)) => assert!(valid(&b)),
    }
    // a lone point and construction lines only: nothing to sweep, said so
    let point = vec![(
        cad_protocol::sketch::Geometry::Point { at: [1.0, 1.0] },
        false,
    )];
    let s = sketch_on(XY, point);
    assert!(
        cad_features::sketch_wires(1, &s).unwrap().is_none(),
        "a point has no wires"
    );
}

/// Two profiles overlapping: not nested, not apart. The face maker makes a
/// face of each outer wire; the prism of two overlapping faces must come
/// back valid or refused.
#[test]
fn overlapping_closed_loops_are_refused_or_built_valid() {
    let mut geos = rect(0.0, 0.0, 10.0, 10.0);
    geos.extend(rect(5.0, 5.0, 10.0, 10.0));
    match extrude_on(&Bodies0::none(), 3, &x_blind(5.0), XY, geos) {
        Err(e) => assert!(e.message.english().len() > 8, "{e:?}"),
        Ok((b, ..)) => assert!(valid(&b), "built, and invalid: {} bodies", b.len()),
    }
}

/// A cut that takes everything deletes the body, never fails.
#[test]
fn a_cut_that_takes_the_whole_body_deletes_it() {
    let plate = block(20.0, 10.0, 5.0);
    let r = extrude_on(
        &plate,
        6,
        &Extrude {
            operation: Operation::Cut,
            ..x_blind(-10.0)
        },
        at(10.0),
        rect(-5.0, -5.0, 40.0, 30.0),
    );
    let (b, ..) = r.expect("it builds");
    assert_eq!(b.len(), 0, "the body is gone");
}

/// A profile too thin to have a face: said so, not built with the wrong
/// volume or called open.
#[test]
fn a_profile_thinner_than_the_tolerance_is_refused_for_what_it_is() {
    for w in [1e-7, 1e-8] {
        match extrude_on(
            &Bodies0::none(),
            6,
            &x_blind(5.0),
            XY,
            rect(0.0, 0.0, 20.0, w),
        ) {
            Err(e) => assert!(
                !e.message.contains("not closed"),
                "{w}: it is closed: {}",
                e.message
            ),
            Ok((b, ..)) => assert!(
                close(volume(&b), 20.0 * w * 5.0, 1e-3),
                "{w}: built, volume {}",
                volume(&b)
            ),
        }
    }
    // the least that works
    for w in [1e-5, 1e-6] {
        let (b, ..) = extrude_on(
            &Bodies0::none(),
            6,
            &x_blind(5.0),
            XY,
            rect(0.0, 0.0, 20.0, w),
        )
        .unwrap();
        assert!(close(volume(&b), 20.0 * w * 5.0, 1e-6), "{w}");
    }
}

/// A plate of n x n holes is one profile of n^2 + 1 loops. Four times the
/// holes should cost well under sixteen times the time (the face maker
/// pairs loops, and should not do it all against all): 65 loops, then 401,
/// the best of three each. Measured today the cost of 6 times the loops is
/// over 20 times, and it grows as their square. The plate is bounded: 401
/// loops, a block 84 mm across, built three times (about a second).
#[test]
fn a_profile_of_many_holes_costs_less_than_its_loops_squared() {
    let plate = |n: usize| {
        let pitch = 4.0;
        let side = pitch * (n as f64 + 1.0);
        let mut geos = rect(0.0, 0.0, side, side);
        for i in 0..n {
            for j in 0..n {
                geos.push(circle(
                    [pitch * (i as f64 + 1.0), pitch * (j as f64 + 1.0)],
                    1.0,
                ));
            }
        }
        geos
    };
    let best = |n: usize| {
        (0..3)
            .map(|_| {
                let geos = plate(n);
                let t = std::time::Instant::now();
                let (b, ..) =
                    extrude_on(&Bodies0::none(), 6, &x_blind(3.0), XY, geos).expect("a plate");
                let took = t.elapsed().as_secs_f64();
                assert_eq!(solids(&b), 1);
                took
            })
            .fold(f64::MAX, f64::min)
    };
    let (small, large) = (best(8), best(20));
    // 401 loops against 65: 6.2 times the loops. Linear is 6, n log n
    // about 8, all against all 38
    assert!(
        large < 15.0 * small,
        "{:.1} ms for 65 loops, {:.1} ms for 401: {:.0} times",
        small * 1e3,
        large * 1e3,
        large / small
    );
}

/// What feature `feature` made of the sketch `s` (its id `sketch`), a body a
/// solid, as a rebuild takes it apart.
fn apart(
    feature: u64,
    sketch: u64,
    s: &cad_features::Sketch,
    (bodies, tool): (cad_features::Bodies, &cad_topo::NamedShape),
) -> cad_features::Bodies {
    let curves = s
        .tags
        .iter()
        .map(|t| cad_features::curve_edge_id(sketch, *t));
    let sources = cad_features::PieceSources::new(curves, &[], Some(tool));
    cad_features::each_solid_a_body(feature, bodies, &sources).unwrap()
}

/// The regions of one sketch extruded apart are each told by
/// the curve they were drawn from. Whichever is the larger, and wherever each
/// is, a region is the body it was; one drawn first is the feature's own.
#[test]
fn regions_apart_keep_their_bodies_whatever_their_sizes() {
    use cad_features::Bodies;
    // (centre along X, radius) of three circles, in the order drawn
    let bodies = |of: [(f64, f64); 3]| {
        let geos: Vec<_> = of.iter().map(|(x, r)| circle([*x, 0.0], *r)).collect();
        let s = sketch_on(XY, geos.clone());
        let x = Extrude::blind(ObjectId(1), 10.0);
        let (b, tool, _) = extrude_on(&Bodies::default(), 2, &x, XY, geos).unwrap();
        let b = apart(2, 1002, &s, (b, &tool));
        of.map(|(x, _)| {
            b.iter()
                .find(|b| {
                    let m = b.shape.shape.mass_properties().unwrap();
                    close(m.centre[0], x, 1e-6)
                })
                .unwrap()
                .id
        })
    };
    let first = bodies([(0.0, 5.0), (40.0, 8.0), (80.0, 11.0)]);
    assert_eq!(first[0], ObjectId(2));
    assert!(first[1] != first[2] && !first[1..].contains(&first[0]));
    // sizes the other way round, all alike, and their places changed over
    assert_eq!(bodies([(0.0, 11.0), (40.0, 8.0), (80.0, 5.0)]), first);
    assert_eq!(bodies([(0.0, 8.0), (40.0, 8.0), (80.0, 8.0)]), first);
    assert_eq!(bodies([(80.0, 5.0), (0.0, 8.0), (40.0, 11.0)]), first);
}

/// A cap on each of two skirts, one extrude adding to both,
/// leaves each skirt its id with its cap on it (each solid of the merge the
/// body it holds), and the cap touching nothing a body the extrude made, the
/// one it is where all three are apart;
/// one saved before (no `keeps_bodies`) builds as it was saved, the second
/// skirt gone into a piece of the first, so its file keeps every id.
#[test]
fn an_extrude_adding_to_bodies_apart_keeps_each_of_them() {
    use cad_features::{Bodies, Cx, curve_edge_id, extrude, piece_body};
    use cad_occt::Cancel;
    let two = |r: f64| vec![circle([0.0, 0.0], r), circle([40.0, 0.0], r)];
    // two skirts from one extrude, Merge result off: a body each
    let (skirts, tool, _) = extrude_on(
        &Bodies::default(),
        2,
        &Extrude {
            merge: false,
            ..Extrude::blind(ObjectId(1), 2.5)
        },
        XY,
        two(11.0),
    )
    .unwrap();
    let drawn = sketch_on(XY, two(11.0));
    let skirts = apart(2, 1002, &drawn, (skirts, &tool));
    let ids: Vec<ObjectId> = skirts.iter().map(|b| b.id).collect();
    let second = curve_edge_id(1002, drawn.tags[1]);
    assert_eq!(ids, [ObjectId(2), piece_body(2, ObjectId(2), second)]);
    // the caps on them, and one more apart touching nothing
    let mut geos = two(8.5);
    geos.push(circle([100.0, 0.0], 5.0));
    let s = sketch_on(at(2.5), geos);
    let w = wires(1004, &s);
    let caps = |keeps: bool| {
        let cx = Cx::of(&skirts).keeping(keeps);
        let x = Extrude::blind(ObjectId(3), 13.0);
        let (b, tool, _) = extrude(4, &x, &at(2.5), &w, &cx, &Cancel::new()).unwrap();
        apart(4, 1004, &s, (b, &tool))
    };
    let kept = caps(true);
    let now: Vec<ObjectId> = kept.iter().map(|b| b.id).collect();
    let third = piece_body(4, ObjectId(4), curve_edge_id(1004, s.tags[2]));
    assert_eq!(now, [ids[0], ids[1], third]);
    let one = PI * 11.0 * 11.0 * 2.5 + PI * 8.5 * 8.5 * 13.0;
    for (k, x) in [0.0, 40.0].into_iter().enumerate() {
        let b = &kept.0[k];
        assert_eq!(b.shape.shape.solids(), 1);
        assert!(close(volume_of(b), one, 1e-6), "{}", volume_of(b));
        let m = b.shape.shape.mass_properties().unwrap();
        assert!(close(m.centre[0], x, 1e-6), "skirt {k} at {:?}", m.centre);
    }
    assert!(close(volume_of(&kept.0[2]), PI * 25.0 * 13.0, 1e-6));
    // saved before: as it was, the second skirt's id gone
    let saved = caps(false);
    let then: Vec<ObjectId> = saved.iter().map(|b| b.id).collect();
    assert_eq!(saved.len(), 3);
    assert_eq!(then[0], ids[0]);
    assert!(!then.contains(&ids[1]), "{then:?}");
}
