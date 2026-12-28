//! Delete Body and Move/Copy Bodies: every way
//! of moving, with every kind of pick (edges, faces, vertices, a sketch's
//! points and lines, a circle's centre), the amounts that are too small or no
//! number, how many copies are too many, and the sentences a delete gives.
//! The shapes they leave are built and measured in `cad-baselines`.

mod common;
use cad_features::resolve::point_of;
use cad_features::{
    Body, BodyMotion, Cx, DeleteBody, MOST, MoveBodies, Pick, Pivot, ScaleAbout, ScaleBodies,
    World as Axes, delete_body, made_body, motion, move_bodies, pivot_of, scale_bodies,
};
use cad_model::ObjectId;
use cad_occt::{Cancel, Kind, Matrix};
use common::*;

fn apply(m: &Matrix, p: [f64; 3]) -> [f64; 3] {
    let row = |r: usize| m[4 * r] * p[0] + m[4 * r + 1] * p[1] + m[4 * r + 2] * p[2] + m[4 * r + 3];
    [row(0), row(1), row(2)]
}

fn reaches(got: [f64; 3], want: [f64; 3]) -> bool {
    (0..3).all(|k| (got[k] - want[k]).abs() < 1e-9)
}

fn translate(by: [f64; 3]) -> BodyMotion {
    BodyMotion::Translate {
        by,
        axis: None,
        angle: 0.0,
        frame: None,
    }
}

/// A block with a hole axis, an edge of each direction, and a sketch of a
/// point, a circle and a line beside it.
fn setup() -> (cad_features::Bodies, World) {
    let post = boss(
        &block(20.0, 10.0, 5.0),
        3,
        at(5.0),
        vec![circle([10.0, 5.0], 2.0)],
        6.0,
    );
    let world = World::of(post.clone()).with_sketch(
        30,
        at(0.0),
        vec![
            (Geometry::Point { at: [7.0, 8.0] }, false),
            circle([30.0, 40.0], 2.0),
            line([1.0, 1.0], [4.0, 5.0]),
        ],
    );
    (post, world)
}

use cad_protocol::sketch::Geometry;

/// The step of a move by a vector, along a direction and point to point, with
/// every kind of pick for the direction and the points: each gives the
/// translation worked out, k times for the k-th copy.
#[test]
fn a_move_by_a_vector_along_a_direction_or_point_to_point_translates_by_the_pick() {
    let (post, world) = setup();
    let edge_x = Pick::element(target_at(&post, 2, Kind::Edge, [10.0, 0.0, 0.0]));
    let top = Pick::element(target_at(&post, 2, Kind::Face, [3.0, 3.0, 5.0]));
    let corner = Pick::element(target_at(&post, 2, Kind::Vertex, [20.0, 10.0, 5.0]));
    world.with(|cx| {
        let step = |m: BodyMotion, k: u32| {
            let f = motion(cx, &m, &[]).unwrap();
            apply(&f(k), [1.0, 2.0, 3.0])
        };
        assert!(reaches(
            step(translate([5.0, -3.0, 2.0]), 1),
            [6.0, -1.0, 5.0]
        ));
        assert!(
            reaches(step(translate([5.0, -3.0, 2.0]), 3), [16.0, -7.0, 9.0]),
            "the k-th copy moved k times"
        );
        // along an edge (the direction is a unit, its sign the edge's), a sketch line, an axis, a plane's normal
        let along = |p: Pick, distance: f64| BodyMotion::Along { along: p, distance };
        let d = step(along(edge_x.clone(), 7.0), 1);
        assert!(
            reaches(d, [8.0, 2.0, 3.0]) || reaches(d, [-6.0, 2.0, 3.0]),
            "seven along the edge, either way: {d:?}"
        );
        let d = step(
            along(
                Pick::Curve {
                    sketch: ObjectId(30),
                    tag: 3,
                },
                5.0,
            ),
            1,
        );
        assert!(
            reaches(d, [1.0 + 3.0, 2.0 + 4.0, 3.0]),
            "a line (3, 4): five along it is (3, 4): {d:?}"
        );
        let d = step(
            along(
                Pick::Axis {
                    point: [0.0; 3],
                    direction: [0.0, 0.0, -2.0],
                },
                4.0,
            ),
            2,
        );
        assert!(reaches(d, [1.0, 2.0, 3.0 - 8.0]));
        let d = step(along(top.clone(), 2.5), 1);
        assert!(
            reaches(d, [1.0, 2.0, 3.0 + 2.5]),
            "a flat face moves along its normal: {d:?}"
        );
        let d = step(
            along(
                Pick::Plane {
                    origin: [9.0, 9.0, 9.0],
                    normal: [0.0, 3.0, 0.0],
                },
                -1.0,
            ),
            1,
        );
        assert!(reaches(d, [1.0, 2.0 - 1.0, 3.0]));
        // point to point: a vertex to a sketch's point, a circle's centre to the origin, k times
        let ptp = |from: Pick, to: Pick| BodyMotion::PointToPoint { from, to };
        let d = step(
            ptp(
                corner.clone(),
                Pick::SketchPoint {
                    sketch: ObjectId(30),
                    tag: 1,
                    at: 0,
                },
            ),
            1,
        );
        assert!(
            reaches(
                d,
                [1.0 + (7.0 - 20.0), 2.0 + (8.0 - 10.0), 3.0 + (0.0 - 5.0)]
            ),
            "{d:?}"
        );
        let d = step(
            ptp(
                Pick::SketchPoint {
                    sketch: ObjectId(30),
                    tag: 2,
                    at: 2,
                },
                Pick::Point { at: [0.0; 3] },
            ),
            2,
        );
        assert!(
            reaches(d, [1.0 - 60.0, 2.0 - 80.0, 3.0]),
            "twice, from the circle's centre: {d:?}"
        );
        let d = step(
            ptp(
                Pick::SketchPoint {
                    sketch: ObjectId(30),
                    tag: 3,
                    at: 1,
                },
                Pick::SketchPoint {
                    sketch: ObjectId(30),
                    tag: 3,
                    at: 0,
                },
            ),
            1,
        );
        assert!(
            reaches(d, [1.0 - 3.0, 2.0 - 4.0, 3.0]),
            "a line's end to its start: {d:?}"
        );
    });
}

/// A turn: about the part's own axis through a point (a vertex, a circle's
/// centre, the origin), about an axis picked (a straight edge, a sketch
/// line, a round face), the k-th copy turned k times; a point on the axis
/// stays, one off it goes round at its radius.
#[test]
fn a_turn_about_a_picked_axis_or_a_world_axis_through_a_point_is_a_rotation() {
    let (post, world) = setup();
    let vertical = Pick::element(target_at(&post, 2, Kind::Edge, [0.0, 0.0, 2.0]));
    let side = Pick::element(target_at(&post, 2, Kind::Face, [12.0, 5.0, 8.0]));
    world.with(|cx| {
        let turn = |axis: Option<Pick>,
                    about: Axes,
                    centre: Option<Pick>,
                    angle: f64,
                    k: u32,
                    p: [f64; 3]| {
            let f = motion(
                cx,
                &BodyMotion::Rotate {
                    axis,
                    about,
                    centre,
                    angle,
                    frame: None,
                    pivot: None,
                    line: None,
                },
                &[],
            )
            .unwrap();
            apply(&f(k), p)
        };
        // about Z through the origin: (10, 0, 1) a quarter turn is (0, 10, 1); twice, (-10, 0, 1)
        assert!(reaches(
            turn(None, Axes::Z, None, 90.0, 1, [10.0, 0.0, 1.0]),
            [0.0, 10.0, 1.0]
        ));
        assert!(reaches(
            turn(None, Axes::Z, None, 90.0, 2, [10.0, 0.0, 1.0]),
            [-10.0, 0.0, 1.0]
        ));
        assert!(reaches(
            turn(None, Axes::X, None, 90.0, 1, [1.0, 10.0, 0.0]),
            [1.0, 0.0, 10.0]
        ));
        assert!(reaches(
            turn(None, Axes::Y, None, 90.0, 1, [0.0, 1.0, 10.0]),
            [10.0, 1.0, 0.0]
        ));
        // through a circle's centre (30, 40): a point there stays, one 5 along x goes up y
        let at_circle = Some(Pick::SketchPoint {
            sketch: ObjectId(30),
            tag: 2,
            at: 2,
        });
        assert!(reaches(
            turn(None, Axes::Z, at_circle.clone(), 90.0, 1, [30.0, 40.0, 7.0]),
            [30.0, 40.0, 7.0]
        ));
        assert!(reaches(
            turn(None, Axes::Z, at_circle, 90.0, 1, [35.0, 40.0, 7.0]),
            [30.0, 45.0, 7.0]
        ));
        // a whole turn, and two, are the identity; minus a quarter is three
        for a in [360.0, 720.0, -360.0] {
            let p = turn(None, Axes::Z, None, a, 1, [3.0, 4.0, 5.0]);
            assert!(
                (0..3).all(|k| (p[k] - [3.0, 4.0, 5.0][k]).abs() < 1e-9),
                "{a}: {p:?}"
            );
        }
        assert!(reaches(
            turn(None, Axes::Z, None, -90.0, 1, [10.0, 0.0, 0.0]),
            turn(None, Axes::Z, None, 270.0, 1, [10.0, 0.0, 0.0])
        ));
        // about the vertical edge at the origin: the same as the Z axis
        assert!(reaches(
            turn(Some(vertical), Axes::X, None, 90.0, 1, [10.0, 0.0, 1.0]),
            [0.0, 10.0, 1.0]
        ));
        // about a sketch line (1, 1) to (4, 5) lying in the plane: its own points stay, in model coordinates
        let line_axis = Some(Pick::Curve {
            sketch: ObjectId(30),
            tag: 3,
        });
        assert!(reaches(
            turn(line_axis.clone(), Axes::Z, None, 77.0, 1, [4.0, 5.0, 0.0]),
            [4.0, 5.0, 0.0]
        ));
        assert!(reaches(
            turn(line_axis, Axes::Z, None, 77.0, 1, [1.0, 1.0, 0.0]),
            [1.0, 1.0, 0.0]
        ));
        // about a round face's axis (the post's side: x = 10, y = 5)
        let p = turn(Some(side), Axes::Z, None, 180.0, 1, [12.0, 5.0, 8.0]);
        assert!(reaches(p, [8.0, 5.0, 8.0]), "{p:?}");
        // a centre that is a point has no direction of its own: a vertex is a centre
        let corner = Pick::element(target_at(&post, 2, Kind::Vertex, [20.0, 10.0, 0.0]));
        assert!(reaches(
            turn(None, Axes::Z, Some(corner), 180.0, 1, [19.0, 10.0, 0.0]),
            [21.0, 10.0, 0.0]
        ));
        // a point is found from a vertex, a sketch point, a centre, a point
        assert_eq!(
            point_of(
                cx,
                &Pick::Point {
                    at: [1.0, 2.0, 3.0]
                }
            )
            .unwrap(),
            [1.0, 2.0, 3.0]
        );
    });
}

/// Pivot and Orientation: a turn stands at
/// the middle of the bodies' exact box, and ΔX, ΔY, ΔZ and a scale's X, Y,
/// Z go along a plane's X, Y and normal.
#[test]
fn a_turn_stands_at_its_pivot_and_a_plane_says_which_way_x_y_and_z_go() {
    let (post, world) = setup();
    let id = post.0[0].id;
    world.with(|cx| {
        // the block 20 x 10 x 5 and its post 6 high at (10, 5): its box's
        // middle (10, 5, 5.5), one body its own median and active
        let p = pivot_of(cx, &[id], Pivot::Bbox).unwrap();
        assert!(reaches(p, [10.0, 5.0, 5.5]), "{p:?}");
        assert!(reaches(pivot_of(cx, &[id], Pivot::Median).unwrap(), p));
        assert!(reaches(pivot_of(cx, &[id], Pivot::Active).unwrap(), p));
        // a half turn about Z there: the corner at the origin goes to (20, 10)
        let half = BodyMotion::Rotate {
            axis: None,
            about: Axes::Z,
            centre: None,
            angle: 180.0,
            frame: None,
            pivot: Some(Pivot::Bbox),
            line: None,
        };
        let f = motion(cx, &half, &[id]).unwrap();
        assert!(reaches(apply(&f(1), [0.0; 3]), [20.0, 10.0, 0.0]));
        // along a plane facing -Y: its X the part's, its Y the part's Z
        let front = Pick::Plane {
            origin: [0.0; 3],
            normal: [0.0, -1.0, 0.0],
        };
        let by = BodyMotion::Translate {
            by: [1.0, 2.0, 3.0],
            axis: None,
            angle: 0.0,
            frame: Some(front),
        };
        let f = motion(cx, &by, &[]).unwrap();
        assert!(reaches(apply(&f(1), [0.0; 3]), [1.0, -3.0, 2.0]));
        // twice along X of a plane facing X, which is the part's Y, about
        // the box's middle: 0..10 in Y becomes -5..15, X and Z as they were
        let right = Pick::Plane {
            origin: [0.0; 3],
            normal: [1.0, 0.0, 0.0],
        };
        let s = ScaleBodies {
            bases: vec![],
            bodies: vec![Pick::Body { body: id }],
            faces: vec![],
            about: ScaleAbout::Bbox,
            uniform: false,
            factors: [2.0, 1.0, 1.0],
            frame: Some(right),
        };
        let (after, _) = scale_bodies(9, &s, cx, &Cancel::new()).unwrap();
        let (lo, hi) = cad_occt::fills::shape_box(&after.0[0].shape.shape, true)
            .unwrap()
            .unwrap();
        let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6);
        assert!(
            near(lo, [0.0, -5.0, 0.0]) && near(hi, [20.0, 15.0, 11.0]),
            "{lo:?} {hi:?}"
        );
    });
}

/// Moves that move nothing, or by no number, and picks that are no direction
/// or point, are refused in a sentence (the app's rule: FreeCAD would
/// build a body where it was).
#[test]
fn a_move_of_nothing_or_by_a_number_that_is_none_says_so() {
    let (_, world) = setup();
    world.with(|cx| {
        let why = |m: BodyMotion| {
            motion(cx, &m, &[])
                .err()
                .expect("refused")
                .message
                .english()
        };
        assert!(why(translate([0.0; 3])).contains("how far"));
        assert!(why(translate([1e-13, 0.0, -1e-13])).contains("how far"));
        assert!(why(translate([f64::NAN, 0.0, 0.0])).contains("not a number"));
        assert!(
            why(BodyMotion::Along {
                along: Pick::Axis {
                    point: [0.0; 3],
                    direction: [1.0, 0.0, 0.0]
                },
                distance: 0.0
            })
            .contains("distance")
        );
        assert!(
            why(BodyMotion::Along {
                along: Pick::Axis {
                    point: [0.0; 3],
                    direction: [1.0, 0.0, 0.0]
                },
                distance: f64::INFINITY
            })
            .contains("not a number")
        );
        assert!(
            why(BodyMotion::Along {
                along: Pick::Point { at: [0.0; 3] },
                distance: 3.0
            })
            .len()
                > 8,
            "a point is no direction"
        );
        assert!(
            why(BodyMotion::PointToPoint {
                from: Pick::Point {
                    at: [1.0, 1.0, 1.0]
                },
                to: Pick::Point {
                    at: [1.0, 1.0, 1.0]
                }
            })
            .contains("two points are in the same place")
        );
        assert!(
            why(BodyMotion::PointToPoint {
                from: Pick::Point {
                    at: [1.0, 1.0, 1.0]
                },
                to: Pick::Point {
                    at: [1.0, 1.0, 1.0 + 1e-10]
                }
            })
            .contains("two points are in the same place")
        );
        assert!(
            why(BodyMotion::Rotate {
                axis: None,
                about: Axes::Z,
                centre: None,
                angle: 0.0,
                frame: None,
                pivot: None,
                line: None,
            })
            .contains("angle")
        );
        assert!(
            why(BodyMotion::Rotate {
                axis: None,
                about: Axes::Z,
                centre: None,
                angle: f64::NAN,
                frame: None,
                pivot: None,
                line: None,
            })
            .contains("not a number")
        );
        // a sketch's point is no axis; a circle is, its own (the kernel's
        // axes.line_of)
        let about = |tag: u64| BodyMotion::Rotate {
            axis: Some(Pick::Curve {
                sketch: ObjectId(30),
                tag,
            }),
            about: Axes::Z,
            centre: None,
            angle: 10.0,
            frame: None,
            pivot: None,
            line: None,
        };
        assert!(why(about(1)).contains("not straight or round"));
        assert!(motion(cx, &about(2), &[]).is_ok());
    });
}

/// How many copies: the limit is the copies times the bodies; one past it is
/// refused before a body is copied, and a count of nothing is one.
#[test]
fn how_many_copies_is_limited_by_copies_times_bodies() {
    let (post, _) = setup();
    let cx = Cx::of(&post);
    let id = post.0[0].id;
    let make = |count: u32, bodies: usize| MoveBodies {
        bases: vec![],
        bodies: vec![Pick::Body { body: id }; bodies],
        faces: vec![],
        motion: translate([30.0, 0.0, 0.0]),
        copy: true,
        count,
    };
    let why = move_bodies(9, &make(MOST as u32 + 1, 1), &cx, &Cancel::new())
        .unwrap_err()
        .message;
    assert!(why.contains("most copies allowed is 10000"), "{why}");
    // a body picked three times is copied once: five copies of it, not fifteen
    let (out, _) = move_bodies(9, &make(5, 3), &cx, &Cancel::new()).unwrap();
    assert_eq!(out.len(), 6, "the body and five copies");
    // a count of nothing is a single copy
    let (out, _) = move_bodies(9, &make(0, 1), &cx, &Cancel::new()).unwrap();
    assert_eq!(out.len(), 2, "the body and one copy");
    // not a copy: moved in place, one body, its id the same
    let mut moved = make(5, 1);
    moved.copy = false;
    let (out, _) = move_bodies(9, &moved, &cx, &Cancel::new()).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out.0[0].id, id);
    assert_eq!(out.0[0].changed_by, ObjectId(9));
    // copies' ids come from the feature, the body and the step
    let (out, _) = move_bodies(9, &make(3, 1), &cx, &Cancel::new()).unwrap();
    let ids: Vec<_> = out.iter().map(|b| b.id).collect();
    assert_eq!(
        ids,
        [
            id,
            made_body(9, id, 1),
            made_body(9, id, 2),
            made_body(9, id, 3)
        ]
    );
    // nothing picked, a body that is not there
    let none = MoveBodies {
        bodies: vec![],
        ..make(2, 1)
    };
    assert!(
        move_bodies(9, &none, &cx, &Cancel::new())
            .unwrap_err()
            .message
            .contains("Select the bodies")
    );
    let gone = MoveBodies {
        bodies: vec![Pick::Body {
            body: ObjectId(404),
        }],
        ..make(2, 1)
    };
    assert!(move_bodies(9, &gone, &cx, &Cancel::new()).is_err());
}

fn bodies_named(ids: &[u64]) -> Vec<Body> {
    ids.iter()
        .map(|&i| {
            let mut b = block(4.0, 4.0, 2.0).0.remove(0);
            b.id = ObjectId(i);
            b
        })
        .collect()
}

/// Delete Body: the bodies named leave, the others stay in their order as
/// they were (not rebuilt), and a body that is not there fails it saying how
/// many.
#[test]
fn a_delete_keeps_the_others_in_order_and_counts_what_is_gone() {
    let have = bodies_named(&[3, 5, 8, 13]);
    let refs: Vec<&Body> = have.iter().collect();
    let d = |ids: &[u64]| DeleteBody {
        bases: vec![],
        bodies: ids.iter().map(|&i| ObjectId(i)).collect(),
        labels: vec![],
    };
    let kept = |ids: &[u64]| {
        delete_body(&d(ids), &refs).map(|b| b.iter().map(|x| x.id.0).collect::<Vec<_>>())
    };
    assert_eq!(kept(&[5]).unwrap(), [3, 8, 13]);
    assert_eq!(kept(&[13, 3]).unwrap(), [5, 8]);
    assert_eq!(
        kept(&[8, 8, 8]).unwrap(),
        [3, 5, 13],
        "a body named three times leaves once"
    );
    assert_eq!(
        kept(&[3, 5, 8, 13]).unwrap(),
        Vec::<u64>::new(),
        "all of them"
    );
    assert_eq!(
        kept(&[]).unwrap_err().message,
        "Select the bodies to delete"
    );
    let one = kept(&[99]).unwrap_err();
    assert_eq!(one.summary, "a body it deletes no longer exists");
    assert!(
        one.message
            .starts_with("A body it deletes no longer exists"),
        "{}",
        one.message
    );
    let two = kept(&[99, 100, 5]).unwrap_err();
    assert!(
        two.message
            .starts_with("2 of the bodies to delete no longer exist"),
        "{}",
        two.message
    );
    // what stays is the very same state: the ids and the changing feature as they were
    let out = delete_body(&d(&[8]), &refs).unwrap();
    for (a, b) in out.iter().zip(have.iter().filter(|b| b.id.0 != 8)) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.changed_by, b.changed_by);
    }
}
