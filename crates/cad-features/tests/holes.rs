//! Hole's pieces: where a sketch's holes go, the
//! frame a flat face gives the points clicked on it, the ISO threads by
//! name, and which way a drill goes into a body. The holes themselves are
//! built and measured in `cad-baselines` (`solids_hole.rs`).

mod common;
use cad_features::{
    body_of_places, body_under, drill_direction, flat_face_frame, hole_places, in_frame, on_frame,
    thread,
};
use cad_protocol::sketch::Geometry;
use common::*;
use std::f64::consts::PI;

fn point(x: f64, y: f64) -> Geo {
    (Geometry::Point { at: [x, y] }, false)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The places of a sketch are its points and its circles' centres, in the
/// order the geometry is, each with its curve's lasting tag; construction
/// geometry, lines, arcs and an ellipse's neighbours are not places. They are
/// in the model, on the sketch's plane.
#[test]
fn a_sketchs_holes_are_its_points_and_circles_in_order_with_their_tags() {
    let geos = vec![
        point(1.0, 2.0),
        line([0.0, 0.0], [5.0, 5.0]),
        circle([10.0, 3.0], 2.0),
        construction(point(7.0, 7.0)),
        arc([20.0, 0.0], 3.0, 0.0, PI),
        construction(circle([4.0, 4.0], 1.0)),
        point(-3.0, 8.0),
    ];
    let s = sketch_on(at(5.0), geos);
    let places = hole_places(&s);
    assert_eq!(
        places,
        vec![
            ([1.0, 2.0, 5.0], 1),
            ([10.0, 3.0, 5.0], 3),
            ([-3.0, 8.0, 5.0], 7)
        ]
    );
    // the same on a tilted plane: the model's places
    let plane = plane_through([10.0, 20.0, 30.0], [1.0, 1.0, 1.0]);
    let s = sketch_on(plane, vec![point(2.0, 3.0), circle([0.0, 0.0], 1.0)]);
    let places = hole_places(&s);
    assert_eq!(places.len(), 2);
    for (p, _) in &places {
        // on the plane
        assert!(
            dot([p[0] - 10.0, p[1] - 20.0, p[2] - 30.0], plane.normal).abs() < 1e-12,
            "{p:?}"
        );
    }
    assert_eq!(
        places[1].0,
        [10.0, 20.0, 30.0],
        "a circle's centre is the plane's origin here"
    );
    // nothing to place
    assert!(hole_places(&sketch_on(XY, vec![line([0.0, 0.0], [1.0, 0.0])])).is_empty());
    assert!(hole_places(&sketch_on(XY, vec![])).is_empty());
}

/// The frame FreeCAD's attacher gives a sketch on a flat face: its origin
/// the part's origin brought onto the plane, its x the support's axis the
/// normal is nearest, put square to the normal. For the six faces of a block:
/// +x faces take +Y, -x faces -Y, +y faces -X, -y faces +X, +z and -z faces +X.
#[test]
fn a_flat_faces_frame_is_the_attachers_for_the_six_directions() {
    let table: [([f64; 3], [f64; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        ([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
    ];
    for (n, x) in table {
        // the face is where the normal's component of the point is 7
        let on = [7.0 * n[0], 7.0 * n[1], 7.0 * n[2]];
        let [origin, fx, fy, fn_] = flat_face_frame(on, n).expect("a frame");
        assert!(
            near(origin, on, 1e-12),
            "{n:?}: the origin on the face: {origin:?}"
        );
        assert!(near(fx, x, 1e-12), "{n:?}: x {fx:?}");
        assert!(near(fn_, n, 1e-12));
        assert!(near(fy, cross(n, x), 1e-12), "{n:?}: y {fy:?}");
    }
}

/// Any normal, tilted every way: the frame is orthonormal and right-handed
/// (x cross y is the normal), its origin on the face's plane, and a point on
/// the plane goes into the frame and out again to itself; the points a
/// frame's (u, v) name are on the plane. A normal of nothing or no number
/// has no frame.
#[test]
fn a_flat_faces_frame_is_orthonormal_right_handed_and_on_the_plane_for_any_normal() {
    // a golden spiral of directions over the sphere
    for k in 0..400 {
        let t = (f64::from(k) + 0.5) / 400.0;
        let z = 1.0 - 2.0 * t;
        let phi = f64::from(k) * PI * (3.0 - 5f64.sqrt());
        let r = (1.0 - z * z).sqrt();
        let n = [r * phi.cos(), r * phi.sin(), z];
        let height = f64::from(k % 13) - 6.0;
        let on = [
            n[0] * height + 3.0 * (1.0 - n[0] * n[0]),
            n[1] * height,
            n[2] * height,
        ];
        let frame = flat_face_frame(on, n).unwrap_or_else(|| panic!("no frame for {n:?}"));
        let [o, x, y, nn] = frame;
        assert!(
            (dot(x, x) - 1.0).abs() < 1e-12 && (dot(y, y) - 1.0).abs() < 1e-12,
            "{n:?}"
        );
        assert!(
            dot(x, y).abs() < 1e-12 && dot(x, nn).abs() < 1e-12 && dot(y, nn).abs() < 1e-12,
            "{n:?}"
        );
        assert!(near(cross(x, y), nn, 1e-12), "right-handed for {n:?}");
        assert!(dot(o, n).abs() > -1.0, "finite");
        // the plane: the origin and the face's point are at one height over it
        assert!(
            (dot(o, nn) - dot(on, nn)).abs() < 1e-12,
            "{n:?}: the origin is on the face's plane"
        );
        for (u, v) in [(0.0, 0.0), (3.5, -2.0), (-10.0, 7.25)] {
            let p = on_frame(&frame, [u, v]);
            assert!(
                (dot(p, nn) - dot(on, nn)).abs() < 1e-12,
                "{n:?}: ({u}, {v}) is on the plane"
            );
            let [bu, bv] = in_frame(&frame, p);
            assert!(
                (bu - u).abs() < 1e-12 && (bv - v).abs() < 1e-12,
                "{n:?}: round trip"
            );
        }
    }
    for bad in [[0.0; 3], [f64::NAN, 0.0, 1.0], [0.0, f64::INFINITY, 0.0]] {
        assert!(flat_face_frame([0.0; 3], bad).is_none(), "{bad:?}");
    }
    assert!(flat_face_frame([f64::NAN, 0.0, 0.0], [0.0, 0.0, 1.0]).is_none());
}

/// A size is found by its whole name or its diameter part, and nothing else;
/// the table is in order, with a tap drill under its screw and a clearance
/// over it.
#[test]
fn a_thread_is_found_by_its_name_or_its_diameter_and_the_table_is_in_order() {
    for (size, name, d, pitch, drill) in [
        ("M6", "M6x1.0", 6.0, 1.0, 5.0),
        ("M6x1.0", "M6x1.0", 6.0, 1.0, 5.0),
        ("M1", "M1x0.25", 1.0, 0.25, 0.75),
        ("M2.5", "M2.5x0.45", 2.5, 0.45, 2.05),
        ("M10", "M10x1.5", 10.0, 1.5, 8.5),
        ("M68", "M68x6.0", 68.0, 6.0, 62.0),
    ] {
        let t = thread(size).unwrap_or_else(|| panic!("{size}"));
        assert_eq!(
            (t.name, t.diameter, t.pitch, t.tap_drill),
            (name, d, pitch, drill),
            "{size}"
        );
    }
    for bad in [
        "", "M", "m6", "M6x1.5", "M7.5", "M69", "6", "M6 ", "M0", "M-6",
    ] {
        assert!(thread(bad).is_none(), "{bad:?}");
    }
    // ISO 261's coarse series: every size by its pitch, the tap drill about the diameter less the pitch
    let series: [(&str, f64); 40] = [
        ("M1", 0.25),
        ("M1.1", 0.25),
        ("M1.2", 0.25),
        ("M1.4", 0.3),
        ("M1.6", 0.35),
        ("M1.8", 0.35),
        ("M2", 0.4),
        ("M2.2", 0.45),
        ("M2.5", 0.45),
        ("M3", 0.5),
        ("M3.5", 0.6),
        ("M4", 0.7),
        ("M4.5", 0.75),
        ("M5", 0.8),
        ("M6", 1.0),
        ("M7", 1.0),
        ("M8", 1.25),
        ("M9", 1.25),
        ("M10", 1.5),
        ("M11", 1.5),
        ("M12", 1.75),
        ("M14", 2.0),
        ("M16", 2.0),
        ("M18", 2.5),
        ("M20", 2.5),
        ("M22", 2.5),
        ("M24", 3.0),
        ("M27", 3.0),
        ("M30", 3.5),
        ("M33", 3.5),
        ("M36", 4.0),
        ("M39", 4.0),
        ("M42", 4.5),
        ("M45", 4.5),
        ("M48", 5.0),
        ("M52", 5.0),
        ("M56", 5.5),
        ("M60", 5.5),
        ("M64", 6.0),
        ("M68", 6.0),
    ];
    let mut last = 0.0;
    for (size, pitch) in series {
        let t = thread(size).unwrap_or_else(|| panic!("{size}"));
        let d: f64 = size[1..].parse().unwrap();
        assert_eq!(t.diameter, d, "{size}");
        assert_eq!(t.pitch, pitch, "{size}");
        assert!(d > last, "{size} is out of order");
        assert!(
            (t.tap_drill - (d - pitch)).abs() <= 0.1,
            "{size}: tap drill {} for {d} at {pitch}",
            t.tap_drill
        );
        assert!(t.name.starts_with(&format!("{size}x")), "{}", t.name);
        last = d;
    }
}

/// The body a hole's places go into is the one whose face its sketch is on,
/// where the line through its first place meets that body: of two bodies
/// stacked, the upper one, though the line meets the one made first too. Where the places are not over that body (the face's
/// body beside them, or gone), the first body the line meets, as before.
#[test]
fn a_holes_body_is_the_one_its_sketch_is_on_where_its_places_are_over_it() {
    let low = block(20.0, 10.0, 5.0);
    let with = |plane, corner: f64| {
        let mut b = low.clone();
        b.0.push(cad_features::Body {
            id: cad_model::ObjectId(9),
            changed_by: cad_model::ObjectId(9),
            from: None,
            shape: boss(&low, 9, plane, rect(corner, 0.0, 20.0, 10.0), 5.0).0[1]
                .shape
                .clone(),
            sheet: None,
        });
        b
    };
    let z = [0.0, 0.0, 1.0];
    let on = Some(cad_model::ObjectId(9));
    // stacked: the upper one, made second, where its face is the sketch's
    let high = with(at(30.0), 0.0);
    let found = body_of_places(high.iter(), on, [5.0, 5.0, 35.0], z).expect("a body");
    assert_eq!(found.id.0, 9);
    // the sketch on no face: the first the line meets, the lower one
    let found = body_of_places(high.iter(), None, [5.0, 5.0, 35.0], z).expect("a body");
    assert_eq!(found.id.0, 2);
    // the sketch's face's body beside the places: the one under them
    let beside = with(at(0.0), 40.0);
    let found = body_of_places(beside.iter(), on, [5.0, 5.0, 5.0], z).expect("a body");
    assert_eq!(found.id.0, 2);
    let found = body_of_places(beside.iter(), on, [45.0, 5.0, 5.0], z).expect("a body");
    assert_eq!(found.id.0, 9);
    // its face's body gone: the one under them
    let gone = Some(cad_model::ObjectId(42));
    let found = body_of_places(high.iter(), gone, [5.0, 5.0, 35.0], z).expect("a body");
    assert_eq!(found.id.0, 2);
    // over nothing: none
    assert!(body_of_places(high.iter(), on, [100.0, 5.0, 35.0], z).is_none());
}

/// The body under a place is the first of the bodies, in order, that the
/// line through it meets, whichever way along the line; a line that misses
/// every body finds none; and the drill goes into the material: against the
/// plane's normal where the body is behind it, along it where only that way
/// meets.
#[test]
fn the_body_under_a_place_is_the_first_the_line_meets_and_the_drill_goes_into_it() {
    let low = block(20.0, 10.0, 5.0);
    let high = {
        let mut b = low.clone();
        b.0.push(cad_features::Body {
            id: cad_model::ObjectId(9),
            changed_by: cad_model::ObjectId(9),
            from: None,
            shape: boss(&low, 9, at(30.0), rect(0.0, 0.0, 20.0, 10.0), 5.0).0[1]
                .shape
                .clone(),
            sheet: None,
        });
        b
    };
    // the line through (5, 5) along z meets both: the first listed
    let found = body_under(high.iter(), [5.0, 5.0, 40.0], [0.0, 0.0, 1.0]).expect("a body");
    assert_eq!(found.id.0, 2);
    // listed the other way round: the other
    let mut swapped: Vec<_> = high.iter().collect();
    swapped.reverse();
    let found =
        body_under(swapped.iter().copied(), [5.0, 5.0, 40.0], [0.0, 0.0, 1.0]).expect("a body");
    assert_eq!(found.id.0, 9);
    assert!(body_under(high.iter(), [50.0, 5.0, 3.0], [0.0, 0.0, 1.0]).is_none());
    assert!(body_under(high.iter(), [5.0, 50.0, 3.0], [0.0, 0.0, 1.0]).is_none());
    // a line along x through the block at mid height
    assert!(body_under(low.iter(), [-100.0, 5.0, 2.5], [1.0, 0.0, 0.0]).is_some());
    // the drill: from the top face (normal +z) it goes down; from the bottom plane or beneath the body it goes up
    let body = low.iter().next().unwrap();
    assert_eq!(
        drill_direction(Some(&body.shape), [10.0, 5.0, 5.0], [0.0, 0.0, 1.0]),
        [-0.0, -0.0, -1.0]
    );
    // a sketch on the bottom plane (normal +z) over a body above it: the drill goes up into it
    assert_eq!(
        drill_direction(Some(&body.shape), [10.0, 5.0, 0.0], [0.0, 0.0, 1.0]),
        [0.0, 0.0, 1.0]
    );
    assert_eq!(
        drill_direction(Some(&body.shape), [10.0, 5.0, -3.0], [0.0, 0.0, 1.0]),
        [0.0, 0.0, 1.0]
    );
    assert_eq!(
        drill_direction(None, [0.0; 3], [0.0, 0.0, 1.0]),
        [-0.0, -0.0, -1.0]
    );
}

// ---- the door: what a Hole refuses before OCCT is asked

mod door {
    use super::common::*;
    use cad_features::{Bodies, Cx, Hole, HoleAt, HoleEnd, HoleFit, HoleKind, Target, hole};
    use cad_model::{BuildError, ObjectId};
    use cad_occt::{Cancel, Kind};

    fn plate() -> Bodies {
        block(30.0, 20.0, 10.0)
    }

    fn drill(
        b: &Bodies,
        points: Vec<[f64; 2]>,
        size: &str,
        end: HoleEnd,
    ) -> Result<(), BuildError> {
        let face: Target = target_at(b, 2, Kind::Face, [15.0, 10.0, 10.0]);
        hole(
            5,
            &Hole {
                bases: vec![ObjectId(2)],
                at: HoleAt::Face { face, points },
                kind: HoleKind::Simple,
                size: size.to_owned(),
                fit: HoleFit::default(),
                end,
                only: vec![],
            },
            &Cx::of(b),
            &Cancel::new(),
        )
        .map(|_| ())
    }

    fn why(r: Result<(), BuildError>) -> BuildError {
        r.expect_err("it built, and was to be refused")
    }

    #[test]
    fn a_depth_that_is_not_a_number_or_is_nothing_is_refused_in_words() {
        let b = plate();
        for depth in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let e = why(drill(&b, vec![[0.0, 0.0]], "M6", HoleEnd::Blind { depth }));
            assert_eq!(e.summary, "no depth", "{depth}");
            assert!(e.message.contains("not a number"), "{depth}: {}", e.message);
        }
        for depth in [0.0, 1e-7, 9e-7, -1.0] {
            let e = why(drill(&b, vec![[0.0, 0.0]], "M6", HoleEnd::Blind { depth }));
            assert_eq!(e.summary, "no depth", "{depth}");
            assert_eq!(e.message, "A hole needs a depth", "{depth}");
        }
    }

    #[test]
    fn a_place_that_is_not_a_number_and_a_face_with_no_places_are_refused_in_words() {
        let b = plate();
        for bad in [
            [f64::NAN, 0.0],
            [0.0, f64::INFINITY],
            [f64::NEG_INFINITY, 1.0],
        ] {
            let e = why(drill(&b, vec![[1.0, 1.0], bad], "M6", HoleEnd::ThroughAll));
            assert_eq!(e.summary, "invalid position", "{bad:?}");
            assert!(
                e.message.contains("not a valid number"),
                "{bad:?}: {}",
                e.message
            );
        }
        let e = why(drill(&b, vec![], "M6", HoleEnd::ThroughAll));
        assert_eq!(e.summary, "no positions");
        assert_eq!(e.message, "Click a face to place each hole");
    }

    #[test]
    fn a_size_that_is_not_an_iso_metric_one_is_refused_naming_it() {
        let b = plate();
        for size in [
            "", "M", "m6", "M6x1.5", "M7.5", "M69", "6", "M0", "M-6", "NaN",
        ] {
            let e = why(drill(&b, vec![[0.0, 0.0]], size, HoleEnd::ThroughAll));
            assert_eq!(e.summary, "unknown size", "{size:?}");
            assert!(e.message.contains("ISO metric"), "{size:?}: {}", e.message);
        }
    }
}
