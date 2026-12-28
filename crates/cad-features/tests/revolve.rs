//! Revolve: whole and partial turns, mid plane,
//! two directions, either way round, a profile that touches its axis or
//! crosses it, thin walls, cuts, every kind of axis; volumes by Pappus.

mod common;
use cad_features::{Cx, Operation, Pick, Revolve, RevolveEnd, Thin, ThinSide, revolve};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Kind};
use cad_protocol::sketch::Geometry;
use common::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const Y: Pick = Pick::Axis {
    point: [0.0; 3],
    direction: [0.0, 1.0, 0.0],
};

fn spin(end: RevolveEnd) -> Revolve {
    Revolve {
        apart: vec![],
        only: vec![],
        profile: ObjectId(1).into(),
        bases: vec![],
        axis: Y,
        operation: Operation::Add,
        end,
        thin: None,
        merge: true,
        surface: false,
    }
}

fn turn(r: &Revolve, before: &cad_features::Bodies, geos: Vec<Geo>) -> Result<Made, BuildError> {
    let s = sketch_on(XY, geos);
    let w = wires(1001, &s);
    revolve(3, r, &XY, &w, &Cx::of(before), &Cancel::new())
}

fn none() -> cad_features::Bodies {
    cad_features::Bodies::default()
}

fn sentence(r: Result<Made, BuildError>) -> String {
    match r {
        Err(e) => {
            assert!(e.message.english().len() > 8, "a sentence: {e:?}");
            e.message.english()
        }
        Ok((b, ..)) => panic!("built, {} bodies, volume {}", b.len(), volume(&b)),
    }
}

/// The engine allows a total of 360 degrees and 1e-6 over: that much over is
/// still a whole turn.
#[test]
fn a_whole_turn_and_a_hair_is_a_whole_turn() {
    for a in [360.0 + 1e-9, 360.0 + 1e-7, 360.0 + 1e-6] {
        let (b, ..) = turn(
            &spin(RevolveEnd::Blind { angle: a }),
            &none(),
            rect(10.0, 0.0, 4.0, 4.0),
        )
        .unwrap_or_else(|e| panic!("{a}: {}", e.message));
        assert!(
            close(volume(&b), 192.0 * TAU, 1e-6),
            "{a}: a sliver of {}",
            volume(&b)
        );
    }
}

#[test]
fn pappus_says_the_volume_of_every_turn_of_every_profile() {
    // the ring: a 4 x 4 square, its centre 12 from the axis
    let ring = rect(10.0, 0.0, 4.0, 4.0);
    let per_radian = 16.0 * 12.0;
    for angle in [360.0, 270.0, 180.0, 90.0, 30.0, 1.0, 0.01] {
        let (b, ..) = turn(&spin(RevolveEnd::Blind { angle }), &none(), ring.clone())
            .unwrap_or_else(|e| panic!("{angle}: {e:?}"));
        assert!(valid(&b), "{angle}");
        assert_unique(&b);
        assert!(
            close(volume(&b), per_radian * angle.to_radians(), 1e-9),
            "{angle}: {}",
            volume(&b)
        );
    }
    // a torus: 2 pi^2 R r^2
    let (b, ..) = turn(
        &spin(RevolveEnd::Blind { angle: 360.0 }),
        &none(),
        vec![circle([20.0, 0.0], 3.0)],
    )
    .unwrap();
    assert!(close(volume(&b), 2.0 * PI * PI * 20.0 * 9.0, 1e-9));
    // a cone: a triangle with a corner on the axis
    let (b, ..) = turn(
        &spin(RevolveEnd::Blind { angle: 360.0 }),
        &none(),
        polygon(&[[0.0, 0.0], [6.0, 0.0], [0.0, 9.0]]),
    )
    .unwrap();
    assert!(close(volume(&b), PI * 36.0 * 9.0 / 3.0, 1e-9));
    // a sphere: a semicircle on its diameter, which is the axis
    let semi = vec![
        arc([0.0, 0.0], 5.0, -FRAC_PI_2, FRAC_PI_2),
        line([0.0, 5.0], [0.0, -5.0]),
    ];
    let (b, ..) = turn(&spin(RevolveEnd::Blind { angle: 360.0 }), &none(), semi).unwrap();
    assert!(close(volume(&b), 4.0 / 3.0 * PI * 125.0, 1e-9));
    // a rectangle with a side on the axis: a cylinder, solid
    let (b, ..) = turn(
        &spin(RevolveEnd::Blind { angle: 360.0 }),
        &none(),
        rect(0.0, 0.0, 5.0, 8.0),
    )
    .unwrap();
    assert!(close(volume(&b), PI * 25.0 * 8.0, 1e-9));
    assert_eq!(b.0[0].shape.faces.len(), 3);
}

#[test]
fn mid_plane_two_directions_and_either_way_round_make_the_same_ring_in_other_places() {
    let ring = rect(10.0, 0.0, 4.0, 4.0);
    let z = |end: RevolveEnd| {
        let (b, ..) = turn(&spin(end), &none(), ring.clone()).unwrap();
        let (lo, hi) = bounds(&b);
        (lo[2], hi[2], volume(&b))
    };
    // a quarter turn from the XY plane about +Y runs toward -Z
    let q = z(RevolveEnd::Blind { angle: 90.0 });
    assert!(close(q.0, -14.0, 1e-9) && close(q.1, 0.0, 1e-9), "{q:?}");
    let back = z(RevolveEnd::Blind { angle: -90.0 });
    assert!(
        close(back.0, 0.0, 1e-9) && close(back.1, 14.0, 1e-9),
        "the other way: {back:?}"
    );
    // mid plane: half each way, whatever the sign
    for angle in [90.0, -90.0] {
        let m = z(RevolveEnd::MidPlane { angle });
        assert!(
            close(m.0, -14.0 * 45f64.to_radians().sin(), 1e-9)
                && close(m.1, 14.0 * 45f64.to_radians().sin(), 1e-9),
            "{angle}: {m:?}"
        );
        assert!(close(m.2, 192.0 * FRAC_PI_2, 1e-9));
    }
    // two directions: 60 one way, 30 the other: 90 in all, from -30 to +60
    let two = z(RevolveEnd::TwoDirections {
        angle: 60.0,
        second: 30.0,
    });
    assert!(close(two.2, 192.0 * FRAC_PI_2, 1e-9));
    assert!(
        close(two.0, -14.0 * 60f64.to_radians().sin(), 1e-9)
            && close(two.1, 14.0 * 30f64.to_radians().sin(), 1e-9),
        "{two:?}"
    );
}

#[test]
fn a_turn_of_no_angle_or_too_far_or_not_a_number_is_refused_in_words() {
    let ring = rect(10.0, 0.0, 4.0, 4.0);
    for a in [0.0, 1e-7, -1e-7] {
        assert_eq!(
            sentence(turn(
                &spin(RevolveEnd::Blind { angle: a }),
                &none(),
                ring.clone()
            )),
            "A revolve needs an angle",
            "{a}"
        );
    }
    for a in [360.1, -361.0, 720.0, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            sentence(turn(
                &spin(RevolveEnd::Blind { angle: a }),
                &none(),
                ring.clone()
            )),
            "A revolve can turn at most 360°",
            "{a}"
        );
    }
    assert_eq!(
        sentence(turn(
            &spin(RevolveEnd::TwoDirections {
                angle: 200.0,
                second: 200.0
            }),
            &none(),
            ring.clone()
        )),
        "A revolve can turn at most 360°"
    );
    assert_eq!(
        sentence(turn(
            &spin(RevolveEnd::MidPlane { angle: 0.0 }),
            &none(),
            ring.clone()
        )),
        "A revolve needs an angle"
    );
    // 360 exactly and a rounding error over it are a whole turn
    for a in [360.0, 360.0 + 6e-14, 360.0 + 1e-12] {
        let (b, ..) = turn(&spin(RevolveEnd::Blind { angle: a }), &none(), ring.clone()).unwrap();
        assert!(close(volume(&b), 192.0 * TAU, 1e-9), "{a}: {}", volume(&b));
    }
    // NaN: not built from NaN
    let why = turn(&spin(RevolveEnd::Blind { angle: f64::NAN }), &none(), ring);
    assert!(why.is_err(), "NaN built a revolve");
}

#[test]
fn a_profile_on_its_axis_or_across_it_is_refused_saying_which() {
    // across: x from -2 to 2 about the y axis
    let why = sentence(turn(
        &spin(RevolveEnd::Blind { angle: 360.0 }),
        &none(),
        rect(-2.0, 0.0, 4.0, 4.0),
    ));
    assert!(
        why.contains("crosses the axis") || why.contains("lies on the axis"),
        "{why}"
    );
    // a thin line along the axis: nothing off it
    let why = sentence(turn(
        &spin(RevolveEnd::Blind { angle: 360.0 }),
        &none(),
        vec![circle([0.0, 0.0], 3.0)],
    ));
    assert!(
        why.contains("lies on the axis") || why.contains("crosses"),
        "{why}"
    );
    // an axis through the middle of the profile at an angle
    let tilted = Revolve {
        axis: Pick::Axis {
            point: [12.0, 2.0, 0.0],
            direction: [1.0, 1.0, 0.0],
        },
        ..spin(RevolveEnd::Blind { angle: 360.0 })
    };
    let why = sentence(turn(&tilted, &none(), rect(10.0, 0.0, 4.0, 4.0)));
    assert!(why.contains("axis"), "{why}");
    // an axis of no direction
    let none_dir = Revolve {
        axis: Pick::Axis {
            point: [0.0; 3],
            direction: [0.0; 3],
        },
        ..spin(RevolveEnd::Blind { angle: 360.0 })
    };
    assert!(sentence(turn(&none_dir, &none(), rect(10.0, 0.0, 4.0, 4.0))).contains("no length"));
    // an open profile
    let why = sentence(turn(
        &spin(RevolveEnd::Blind { angle: 360.0 }),
        &none(),
        vec![
            line([10.0, 0.0], [10.0, 4.0]),
            line([10.0, 4.0], [14.0, 4.0]),
        ],
    ));
    assert!(why.contains("not closed"), "{why}");
}

#[test]
fn a_thin_revolve_is_a_shell_and_a_revolve_that_cuts_is_a_groove() {
    // a line 8 long, 10 from the axis, 1 thick about the middle: a tube
    let tube = Revolve {
        thin: Some(Thin {
            thickness: 1.0,
            side: ThinSide::MidPlane,
        }),
        ..spin(RevolveEnd::Blind { angle: 360.0 })
    };
    let (b, ..) = turn(&tube, &none(), vec![line([10.0, 0.0], [10.0, 8.0])]).unwrap();
    assert!(valid(&b));
    assert!(close(
        volume(&b),
        PI * (10.5f64.powi(2) - 9.5f64.powi(2)) * 8.0,
        1e-9
    ));
    // a groove cut round a cylinder
    let cyl = turn(
        &spin(RevolveEnd::Blind { angle: 360.0 }),
        &none(),
        rect(0.0, 0.0, 10.0, 20.0),
    )
    .unwrap()
    .0;
    let groove = Revolve {
        operation: Operation::Cut,
        ..spin(RevolveEnd::Blind { angle: 360.0 })
    };
    let (b, ..) = turn(&groove, &cyl, rect(8.0, 5.0, 4.0, 3.0)).unwrap();
    assert!(valid(&b));
    assert!(
        close(
            volume(&b),
            PI * 100.0 * 20.0 - PI * (100.0 - 64.0) * 3.0,
            1e-9
        ),
        "{}",
        volume(&b)
    );
    // a quarter groove only
    let (b, ..) = turn(
        &Revolve {
            operation: Operation::Cut,
            ..spin(RevolveEnd::Blind { angle: 90.0 })
        },
        &cyl,
        rect(8.0, 5.0, 4.0, 3.0),
    )
    .unwrap();
    assert!(close(
        volume(&b),
        PI * 100.0 * 20.0 - 0.25 * PI * (100.0 - 64.0) * 3.0,
        1e-9
    ));
    // auto: from the profile into material it cuts
    let (b, ..) = turn(
        &Revolve {
            operation: Operation::Auto,
            ..spin(RevolveEnd::Blind { angle: 360.0 })
        },
        &cyl,
        rect(8.0, 5.0, 2.0, 3.0),
    )
    .unwrap();
    assert!(
        close(
            volume(&b),
            PI * 100.0 * 20.0 - PI * (100.0 - 64.0) * 3.0,
            1e-9
        ),
        "decided to cut"
    );
    // a cut with nothing to cut
    assert_eq!(
        sentence(turn(&groove, &none(), rect(8.0, 5.0, 4.0, 3.0))),
        "There is no solid to cut"
    );
    // a cut that misses
    let why = sentence(turn(&groove, &cyl, rect(30.0, 5.0, 4.0, 3.0)));
    assert!(why.contains("does not touch the model"), "{why}");
}

#[test]
fn a_revolve_that_adds_merges_into_what_it_touches() {
    // a pin of 4 radius turned beside a base turned on the same axis
    let base = turn(
        &spin(RevolveEnd::Blind { angle: 360.0 }),
        &none(),
        rect(0.0, 0.0, 10.0, 5.0),
    )
    .unwrap()
    .0;
    let (b, ..) = turn(
        &spin(RevolveEnd::Blind { angle: 360.0 }),
        &base,
        rect(0.0, 5.0, 4.0, 10.0),
    )
    .unwrap();
    assert_eq!(b.len(), 1, "one body");
    assert!(close(volume(&b), PI * 100.0 * 5.0 + PI * 16.0 * 10.0, 1e-9));
    // away from it: a body of its own
    let (b, ..) = turn(
        &spin(RevolveEnd::Blind { angle: 360.0 }),
        &base,
        rect(0.0, 30.0, 4.0, 10.0),
    )
    .unwrap();
    assert_eq!(b.len(), 2);
}

#[test]
fn an_axis_is_a_line_an_edge_a_circle_a_face_a_plane_or_a_sketch_line_and_nothing_else() {
    // a ring 2 x 2 whose middle is 3 from the axis: 2 pi x 3 x 4
    let ring_volume = 24.0 * PI;
    let cyl = turn(
        &spin(RevolveEnd::Blind { angle: 360.0 }),
        &none(),
        rect(0.0, 0.0, 10.0, 20.0),
    )
    .unwrap()
    .0;
    let about = |world: &World, axis: Pick, ring: Vec<Geo>| {
        let r = Revolve {
            axis,
            ..spin(RevolveEnd::Blind { angle: 360.0 })
        };
        let wi = wires(1001, &sketch_on(XY, ring));
        world.with(|cx| revolve(3, &r, &XY, &wi, cx, &Cancel::new()))
    };
    let volume_of_tool = |m: Made| m.1.shape.mass_properties().unwrap().volume;
    // a sketch line, and a construction one
    let w = World::of(none()).with_sketch(
        40,
        XY,
        vec![
            line([30.0, -5.0], [30.0, 5.0]),
            construction(line([40.0, -5.0], [40.0, 5.0])),
        ],
    );
    for (tag, x) in [(1u64, 30.0), (2, 40.0)] {
        let m = about(
            &w,
            Pick::Curve {
                sketch: ObjectId(40),
                tag,
            },
            rect(x + 2.0, 0.0, 2.0, 2.0),
        )
        .unwrap_or_else(|e| panic!("axis at x={x}: {e:?}"));
        assert!(
            close(volume_of_tool(m), ring_volume, 1e-9),
            "axis at x = {x}"
        );
    }
    // a straight edge of a body: the seam of the cylinder, the line x = 10
    let world = World::of(cyl.clone());
    let seam = pick_at(&cyl, 3, Kind::Edge, [10.0, 10.0, 0.0]);
    let m = about(&world, seam, rect(12.0, 0.0, 2.0, 2.0)).unwrap();
    assert!(close(volume_of_tool(m), ring_volume, 1e-9), "about an edge");
    // a round face: its axis
    let wall = pick_at(&cyl, 3, Kind::Face, [-10.0, 10.0, 0.0]);
    let m = about(&world, wall, rect(10.0, 0.0, 4.0, 4.0)).unwrap();
    assert!(
        close(volume_of_tool(m), 192.0 * TAU, 1e-9),
        "about a round face"
    );
    // what it turns about besides: the cylinder's top, a flat face, by its normal through its
    // centre; its rim, a circle, by its axis; a plane by its normal; each the cylinder's axis, the
    // ring the same
    let top = pick_at(&cyl, 3, Kind::Face, [5.0, 20.0, 0.0]);
    let rim = pick_at(&cyl, 3, Kind::Edge, [0.0, 20.0, 10.0]);
    let xz = Pick::Plane {
        origin: [0.0; 3],
        normal: [0.0, 1.0, 0.0],
    };
    for (what, pick) in [("a flat face", top), ("a circle", rim), ("a plane", xz)] {
        let m = about(&world, pick, rect(10.0, 0.0, 4.0, 4.0))
            .unwrap_or_else(|e| panic!("about {what}: {e:?}"));
        assert!(close(volume_of_tool(m), 192.0 * TAU, 1e-9), "about {what}");
    }
    // wrong kinds say so in the kernel's words, with the pick named in the
    // details
    let corner = pick_at(&cyl, 3, Kind::Vertex, [10.0, 0.0, 0.0]);
    assert_eq!(
        about(&world, corner, rect(10.0, 0.0, 4.0, 4.0))
            .unwrap_err()
            .message,
        "That is a point. Select a straight edge, a cylinder or a plane."
    );
    let e = about(
        &world,
        Pick::Point { at: [0.0; 3] },
        rect(10.0, 0.0, 4.0, 4.0),
    )
    .unwrap_err();
    assert_eq!(
        e.message,
        "That is a point. Select a straight edge, an axis or a plane."
    );
    assert!(e.detail.contains("axis 1: That is a point"), "{}", e.detail);
    let e = about(
        &world,
        Pick::Curve {
            sketch: ObjectId(99),
            tag: 1,
        },
        rect(10.0, 0.0, 4.0, 4.0),
    )
    .unwrap_err();
    assert_eq!(e.message, "That sketch no longer exists. Select another.");
    let e = about(
        &w,
        Pick::Curve {
            sketch: ObjectId(40),
            tag: 77,
        },
        rect(10.0, 0.0, 4.0, 4.0),
    )
    .unwrap_err();
    assert_eq!(
        e.message,
        "That curve is no longer in its sketch. Select it again."
    );
    let rounded =
        World::of(none()).with_sketch(41, XY, vec![(Geometry::Point { at: [30.0, 0.0] }, false)]);
    let e = about(
        &rounded,
        Pick::Curve {
            sketch: ObjectId(41),
            tag: 1,
        },
        rect(10.0, 0.0, 4.0, 4.0),
    )
    .unwrap_err();
    assert_eq!(
        e.message,
        "That curve is not straight or round. Select a line or a circle."
    );
}
