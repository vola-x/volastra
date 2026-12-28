//! What a pick means (`resolve`): each helper against every kind of pick
//! it reads, and a kind it does not, refused in words.

use cad_features::resolve::{
    Cutter, Cx, axis_of, bodies_of, cutter_of, direction_of, edges_of, path_of, plane_of, point_of,
    profile_of,
};
use cad_features::{Bodies, Extrude, Pick, Plane, Sketch, Target, extrude, sketch_wires};
use cad_model::ObjectId;
use cad_occt::Cancel;
use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
use cad_topo::{ElementId, Kind, NamedShape, Reference};

const XY: Plane = Plane {
    origin: [0.0; 3],
    x_axis: [1.0, 0.0, 0.0],
    y_axis: [0.0, 1.0, 0.0],
    normal: [0.0, 0.0, 1.0],
};

fn sketch(geos: Vec<(Geometry, bool)>) -> Sketch {
    let mut s = Sketch::new(XY, serde_json::json!({}));
    for (i, (g, construction)) in geos.into_iter().enumerate() {
        let t = s.mint();
        s.tags.push(t);
        s.state.geometry.push(GeometryItem {
            id: GeoId(i as i32),
            geometry: g,
            construction,
        });
    }
    s
}

fn line(a: [f64; 2], b: [f64; 2]) -> (Geometry, bool) {
    (Geometry::Line { start: a, end: b }, false)
}

/// A block 20 x 10 x 5 (body 2) and a cylinder of radius 3, 4 high, apart
/// (body 4); a sketch (object 1) of the block's rectangle, a construction
/// line and an arc.
struct Fixture {
    bodies: Bodies,
    sketch: Sketch,
    wires: NamedShape,
}

fn fixture() -> Fixture {
    let mut geos = vec![
        line([0.0, 0.0], [20.0, 0.0]),
        line([20.0, 0.0], [20.0, 10.0]),
        line([20.0, 10.0], [0.0, 10.0]),
        line([0.0, 10.0], [0.0, 0.0]),
    ];
    geos.push((
        Geometry::Line {
            start: [0.0, -5.0],
            end: [20.0, -5.0],
        },
        true,
    ));
    geos.push((
        Geometry::Arc {
            center: [40.0, 0.0],
            radius: 2.0,
            start_angle: 0.0,
            end_angle: 1.0,
        },
        false,
    ));
    let s = sketch(geos);
    // the block from the rectangle alone
    let block_sketch = sketch(vec![
        line([0.0, 0.0], [20.0, 0.0]),
        line([20.0, 0.0], [20.0, 10.0]),
        line([20.0, 10.0], [0.0, 10.0]),
        line([0.0, 10.0], [0.0, 0.0]),
    ]);
    let w = sketch_wires(1, &block_sketch).unwrap().unwrap();
    let c = Cancel::new();
    let empty = Bodies::default();
    let (b, _, _) = extrude(
        2,
        &Extrude::blind(ObjectId(1), 5.0),
        &XY,
        &w,
        &Cx::of(&empty),
        &c,
    )
    .unwrap();
    let circle = sketch(vec![(
        Geometry::Circle {
            center: [50.0, 0.0],
            radius: 3.0,
        },
        false,
    )]);
    let cw = sketch_wires(3, &circle).unwrap().unwrap();
    let (b, _, _) = extrude(
        4,
        &Extrude {
            merge: false,
            ..Extrude::blind(ObjectId(3), 4.0)
        },
        &XY,
        &cw,
        &Cx::of(&b),
        &c,
    )
    .unwrap();
    let wires = sketch_wires(1, &s).unwrap().unwrap();
    Fixture {
        bodies: b,
        sketch: s,
        wires,
    }
}

fn element(f: &Fixture, body: u64, kind: Kind, pred: impl Fn(&NamedShape, u32) -> bool) -> Pick {
    let b = f.bodies.get(ObjectId(body)).unwrap();
    let i = (1..=b.shape.elements(kind).len() as u32)
        .find(|&i| pred(&b.shape, i))
        .expect("the element");
    Pick::Element {
        target: Target {
            body: b.id,
            reference: Reference::to(&b.shape, kind, i).unwrap(),
        },
    }
}

fn straight_edge(f: &Fixture) -> Pick {
    // the block's vertical edge at (20, 0)
    element(f, 2, Kind::Edge, |s, i| {
        let e = s.topology.edges[i as usize - 1];
        e.curve == 0
            && (e.start[0] - 20.0).abs() < 1e-9
            && e.start[1].abs() < 1e-9
            && (e.end[2] - e.start[2]).abs() > 1.0
    })
}

fn round_edge(f: &Fixture) -> Pick {
    element(f, 4, Kind::Edge, |s, i| {
        s.topology.edges[i as usize - 1].curve == 1
    })
}

fn flat_face(f: &Fixture) -> Pick {
    // the block's top
    element(f, 2, Kind::Face, |s, i| {
        let x = s.topology.faces[i as usize - 1];
        x.surface == 0 && x.direction[2] > 0.5
    })
}

fn round_face(f: &Fixture) -> Pick {
    element(f, 4, Kind::Face, |s, i| {
        s.topology.faces[i as usize - 1].surface == 1
    })
}

fn vertex(f: &Fixture) -> Pick {
    element(f, 2, Kind::Vertex, |s, i| {
        let p = s.topology.vertices[i as usize - 1];
        (p[0] - 20.0).abs() < 1e-9 && (p[1] - 10.0).abs() < 1e-9 && (p[2] - 5.0).abs() < 1e-9
    })
}

fn with<R>(f: &Fixture, run: impl FnOnce(&Cx<'_>) -> R) -> R {
    let s = f.sketch.clone();
    let w = f.wires.clone();
    let sk = move |id: ObjectId| (id == ObjectId(1)).then(|| s.clone());
    let wi = move |id: ObjectId| (id == ObjectId(1)).then(|| w.clone());
    let cx = Cx::new(&f.bodies, &sk, &wi);
    run(&cx)
}

fn tag(f: &Fixture, geo: usize) -> u64 {
    f.sketch.tags[geo]
}

fn close(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
}

fn signless(v: [f64; 3]) -> [f64; 3] {
    if v.iter().find(|x| x.abs() > 1e-12).copied().unwrap_or(0.0) < 0.0 {
        [-v[0], -v[1], -v[2]]
    } else {
        v
    }
}

#[test]
fn axis_of_reads_lines_circles_round_and_flat_faces_planes_and_axes() {
    let f = fixture();
    with(&f, |cx| {
        let a = axis_of(
            cx,
            &Pick::Axis {
                point: [1.0, 2.0, 3.0],
                direction: [0.0, 0.0, 2.0],
            },
        )
        .unwrap();
        assert!(close(a.direction, [0.0, 0.0, 1.0]) && close(a.point, [1.0, 2.0, 3.0]));
        // a straight sketch curve, construction too
        let a = axis_of(
            cx,
            &Pick::Curve {
                sketch: ObjectId(1),
                tag: tag(&f, 4),
            },
        )
        .unwrap();
        assert!(close(signless(a.direction), [1.0, 0.0, 0.0]) && (a.point[1] + 5.0).abs() < 1e-9);
        let a = axis_of(cx, &straight_edge(&f)).unwrap();
        assert!(close(signless(a.direction), [0.0, 0.0, 1.0]) && (a.point[0] - 20.0).abs() < 1e-9);
        // a round face: the cylinder's axis
        let a = axis_of(cx, &round_face(&f)).unwrap();
        assert!(close(signless(a.direction), [0.0, 0.0, 1.0]) && (a.point[0] - 50.0).abs() < 1e-9);
        // what it turns about besides: a flat face's normal out of the material through its centre
        // of area
        let a = axis_of(cx, &flat_face(&f)).unwrap();
        assert!(close(a.direction, [0.0, 0.0, 1.0]) && close(a.point, [10.0, 5.0, 5.0]));
        // a circular edge's axis through its centre
        let a = axis_of(cx, &round_edge(&f)).unwrap();
        assert!(close(signless(a.direction), [0.0, 0.0, 1.0]));
        assert!(
            close([a.point[0], a.point[1], 0.0], [50.0, 0.0, 0.0]),
            "{a:?}"
        );
        // a sketch's arc: its axis, the sketch's normal through its centre
        let a = axis_of(
            cx,
            &Pick::Curve {
                sketch: ObjectId(1),
                tag: tag(&f, 5),
            },
        )
        .unwrap();
        assert!(close(a.direction, [0.0, 0.0, 1.0]) && close(a.point, [40.0, 0.0, 0.0]));
        // a plane's normal
        let a = axis_of(
            cx,
            &Pick::Plane {
                origin: [1.0, 2.0, 3.0],
                normal: [0.0, 2.0, 0.0],
            },
        )
        .unwrap();
        assert!(close(a.direction, [0.0, 1.0, 0.0]) && close(a.point, [1.0, 2.0, 3.0]));
        // a point is no line, in the kernel's words
        let r = axis_of(cx, &vertex(&f)).unwrap_err();
        assert_eq!(
            r.reason,
            "That is a point. Select a straight edge, a cylinder or a plane."
        );
        let r = axis_of(cx, &Pick::Point { at: [0.0; 3] }).unwrap_err();
        assert!(r.reason.starts_with("That is a point"), "{r:?}");
    });
}

#[test]
fn direction_of_reads_lines_edges_axes_planes_and_faces() {
    let f = fixture();
    with(&f, |cx| {
        assert!(close(
            direction_of(
                cx,
                &Pick::Plane {
                    origin: [0.0; 3],
                    normal: [0.0, 3.0, 0.0]
                }
            )
            .unwrap(),
            [0.0, 1.0, 0.0]
        ));
        assert!(close(
            direction_of(cx, &flat_face(&f)).unwrap(),
            [0.0, 0.0, 1.0]
        ));
        assert!(close(
            signless(direction_of(cx, &straight_edge(&f)).unwrap()),
            [0.0, 0.0, 1.0]
        ));
        assert!(close(
            signless(
                direction_of(
                    cx,
                    &Pick::Curve {
                        sketch: ObjectId(1),
                        tag: tag(&f, 0)
                    }
                )
                .unwrap()
            ),
            [1.0, 0.0, 0.0]
        ));
        assert!(close(
            direction_of(
                cx,
                &Pick::Axis {
                    point: [0.0; 3],
                    direction: [1.0, 0.0, 0.0]
                }
            )
            .unwrap(),
            [1.0, 0.0, 0.0]
        ));
        // a round face goes along its axis, as the kernel's line_of has it
        assert!(close(
            signless(direction_of(cx, &round_face(&f)).unwrap()),
            [0.0, 0.0, 1.0]
        ));
    });
}

#[test]
fn plane_of_reads_planes_and_flat_faces() {
    let f = fixture();
    with(&f, |cx| {
        let p = plane_of(
            cx,
            &Pick::Plane {
                origin: [0.0, 0.0, 7.0],
                normal: [0.0, 0.0, 2.0],
            },
        )
        .unwrap();
        assert!(close(p.normal, [0.0, 0.0, 1.0]) && (p.origin[2] - 7.0).abs() < 1e-12);
        let p = plane_of(cx, &flat_face(&f)).unwrap();
        assert!(close(p.normal, [0.0, 0.0, 1.0]) && (p.origin[2] - 5.0).abs() < 1e-9);
        assert_eq!(
            plane_of(cx, &round_face(&f)).unwrap_err().reason,
            "That face is not flat. Select a plane or a flat face."
        );
        assert!(plane_of(cx, &straight_edge(&f)).is_err());
    });
}

#[test]
fn point_of_reads_vertices_sketch_points_and_points() {
    let f = fixture();
    with(&f, |cx| {
        assert!(close(point_of(cx, &vertex(&f)).unwrap(), [20.0, 10.0, 5.0]));
        assert!(close(
            point_of(
                cx,
                &Pick::Point {
                    at: [1.0, 2.0, 3.0]
                }
            )
            .unwrap(),
            [1.0, 2.0, 3.0]
        ));
        let start = Pick::SketchPoint {
            sketch: ObjectId(1),
            tag: tag(&f, 1),
            at: 0,
        };
        assert!(close(point_of(cx, &start).unwrap(), [20.0, 0.0, 0.0]));
        let end = Pick::SketchPoint {
            sketch: ObjectId(1),
            tag: tag(&f, 1),
            at: 1,
        };
        assert!(close(point_of(cx, &end).unwrap(), [20.0, 10.0, 0.0]));
        // an arc's centre, and its end (a construction line's start too)
        let centre = Pick::SketchPoint {
            sketch: ObjectId(1),
            tag: tag(&f, 5),
            at: 2,
        };
        assert!(close(point_of(cx, &centre).unwrap(), [40.0, 0.0, 0.0]));
        let arc_end = point_of(
            cx,
            &Pick::SketchPoint {
                sketch: ObjectId(1),
                tag: tag(&f, 5),
                at: 1,
            },
        )
        .unwrap();
        assert!(close(
            arc_end,
            [40.0 + 2.0 * 1f64.cos(), 2.0 * 1f64.sin(), 0.0]
        ));
        assert!(close(
            point_of(
                cx,
                &Pick::SketchPoint {
                    sketch: ObjectId(1),
                    tag: tag(&f, 4),
                    at: 0
                }
            )
            .unwrap(),
            [0.0, -5.0, 0.0]
        ));
        assert!(point_of(cx, &flat_face(&f)).is_err());
        let gone = point_of(
            cx,
            &Pick::SketchPoint {
                sketch: ObjectId(1),
                tag: 999,
                at: 0,
            },
        )
        .unwrap_err();
        assert!(gone.reason.contains("Select it again"), "{gone:?}");
    });
}

#[test]
fn profile_of_reads_a_sketch_and_refuses_the_rest_in_words() {
    let f = fixture();
    with(&f, |cx| {
        let (plane, wires) = profile_of(
            cx,
            &Pick::Sketch {
                sketch: ObjectId(1),
            },
        )
        .unwrap();
        assert_eq!(plane, XY);
        assert_eq!(wires.edges.len(), f.wires.edges.len());
        // a flat face is a profile whole, its ids kept,
        // its plane the face's, its normal out of the material
        let face = flat_face(&f);
        let (fplane, made, _) = cad_features::resolve::profile_shape(
            cx,
            &cad_features::Profile::Face { face: face.clone() },
            7,
            None,
            &Cancel::new(),
        )
        .unwrap();
        assert_eq!(made.faces.len(), 1);
        let Pick::Element { target } = &face else {
            panic!("a face")
        };
        assert_eq!(made.faces[0].id, target.reference.id, "the face's own id");
        let b = f.bodies.get(target.body).unwrap();
        let i = b.shape.index_of(Kind::Face, target.reference.id).unwrap();
        let info = b.shape.topology.faces[i as usize - 1];
        assert_eq!(fplane.normal, info.direction);
        // a face picked is a profile only through `profile_shape`
        assert!(
            profile_of(cx, &face)
                .unwrap_err()
                .reason
                .contains("cannot be a profile")
        );
        assert!(
            profile_of(
                cx,
                &Pick::Curve {
                    sketch: ObjectId(1),
                    tag: tag(&f, 0)
                }
            )
            .is_err()
        );
        assert!(
            profile_of(
                cx,
                &Pick::Sketch {
                    sketch: ObjectId(9)
                }
            )
            .unwrap_err()
            .reason
            .contains("no longer exists")
        );
    });
}

#[test]
fn path_of_reads_edges_and_curves_never_construction() {
    let f = fixture();
    with(&f, |cx| {
        let e = path_of(cx, &straight_edge(&f)).unwrap();
        assert_eq!(e.count(Kind::Edge), 1);
        let c = path_of(
            cx,
            &Pick::Curve {
                sketch: ObjectId(1),
                tag: tag(&f, 5),
            },
        )
        .unwrap();
        assert_eq!(c.count(Kind::Edge), 1);
        let r = path_of(
            cx,
            &Pick::Curve {
                sketch: ObjectId(1),
                tag: tag(&f, 4),
            },
        )
        .unwrap_err();
        assert!(
            r.reason.starts_with("That is a construction curve"),
            "{r:?}"
        );
        assert!(path_of(cx, &flat_face(&f)).is_err());
    });
}

#[test]
fn bodies_of_reads_bodies_and_faces_of_them() {
    let f = fixture();
    with(&f, |cx| {
        assert_eq!(
            bodies_of(cx, &Pick::Body { body: ObjectId(4) }).unwrap(),
            ObjectId(4)
        );
        assert_eq!(bodies_of(cx, &flat_face(&f)).unwrap(), ObjectId(2));
        assert!(
            bodies_of(cx, &Pick::Body { body: ObjectId(7) })
                .unwrap_err()
                .reason
                .contains("does not exist before")
        );
        assert!(
            bodies_of(
                cx,
                &Pick::Plane {
                    origin: [0.0; 3],
                    normal: [0.0, 0.0, 1.0]
                }
            )
            .is_err()
        );
    });
}

#[test]
fn cutter_of_reads_planes_faces_bodies_and_sketches() {
    let f = fixture();
    with(&f, |cx| {
        assert!(matches!(
            cutter_of(
                cx,
                &Pick::Plane {
                    origin: [0.0; 3],
                    normal: [0.0, 0.0, 1.0]
                }
            )
            .unwrap(),
            Cutter::Plane(_)
        ));
        // a flat face cuts as its whole plane, a round one as it is
        assert!(
            matches!(cutter_of(cx, &flat_face(&f)).unwrap(), Cutter::Plane(p) if (p.origin[2] - 5.0).abs() < 1e-9)
        );
        assert!(matches!(
            cutter_of(cx, &round_face(&f)).unwrap(),
            Cutter::Face(..)
        ));
        assert!(matches!(
            cutter_of(cx, &Pick::Body { body: ObjectId(4) }).unwrap(),
            Cutter::Body(_)
        ));
        assert!(matches!(
            cutter_of(
                cx,
                &Pick::Sketch {
                    sketch: ObjectId(1)
                }
            )
            .unwrap(),
            Cutter::Sketch(..)
        ));
        assert!(cutter_of(cx, &Pick::Point { at: [0.0; 3] }).is_err());
    });
}

#[test]
fn edges_of_takes_edges_on_one_body_and_says_why_per_pick() {
    let f = fixture();
    with(&f, |cx| {
        let Pick::Element { target: a } = straight_edge(&f) else {
            unreachable!()
        };
        let Pick::Element { target: other } = round_edge(&f) else {
            unreachable!()
        };
        // one lost: its id gone and nothing where it was
        let mut lost = a.clone();
        lost.reference.id = ElementId(7);
        lost.reference.signature.low = [500.0; 3];
        lost.reference.signature.high = [501.0; 3];
        let (picks, body, found) = edges_of(
            cx,
            &[a.clone(), other, lost],
            cad_words::features::dressup::THE_EDGE_IT_ROUNDS,
        );
        assert_eq!(body.map(|b| b.id), Some(ObjectId(2)));
        assert_eq!(found.len(), 1);
        assert!(picks[0].ok());
        assert_eq!(
            picks[1].problem.as_ref().map(|t| t.english()).as_deref(),
            Some("Select edges on one body only")
        );
        assert_eq!(
            picks[2].problem.as_ref().map(|t| t.english()).as_deref(),
            Some("A selected edge no longer exists on the body. Select it again.")
        );
        assert_eq!(cx.take_verdicts().len(), 3, "a verdict a pick");
    });
}
