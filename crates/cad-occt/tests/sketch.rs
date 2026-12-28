//! The bridge's sketch half against OCCT itself (`cpp/sketch.cpp`): FreeCAD's
//! FlatFace attachment on faces of every
//! orientation and of a reference placed any way, refusing what is not
//! flat; what the Sketcher brings into a sketch (an element projected, a
//! face crossing the plane) on solids of revolution, with the numbers
//! worked out here (an ellipse's axes, a section's radius); a curve seen
//! from a frame; the seams of closed faces.

use cad_occt::sketch::{
    ATTACH_PRECISION, SketchFrame, WORLD, curve_seen, external_geometry, flat_face_frame,
    seam_edges, vertex,
};
use cad_occt::{Cancel, Curve3, Kind, Shape, make_faces, prism, revolve, sketch_wires};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}
fn scaled(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn minus(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn near3(a: V3, b: V3, tol: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}
fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn line(a: V3, b: V3) -> Curve3 {
    Curve3 {
        kind: 0,
        start: a,
        end: b,
        ..Default::default()
    }
}

/// A solid made of a prism of a polygon in the XY plane.
fn prism_of(points: &[[f64; 2]], height: f64) -> Shape {
    let n = points.len();
    let curves: Vec<Curve3> = (0..n)
        .map(|i| {
            line(
                [points[i][0], points[i][1], 0.0],
                [points[(i + 1) % n][0], points[(i + 1) % n][1], 0.0],
            )
        })
        .collect();
    let (wires, _) = sketch_wires(&curves).unwrap();
    let faces = make_faces(&wires).unwrap();
    prism(&faces.shape, [0.0, 0.0, height], &Cancel::new())
        .unwrap()
        .shape
}

fn block(w: f64, h: f64, d: f64) -> Shape {
    prism_of(&[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], d)
}

fn cylinder(r: f64, height: f64) -> Shape {
    let circle = Curve3 {
        kind: 1,
        centre: [0.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        x_axis: [1.0, 0.0, 0.0],
        radius: r,
        ..Default::default()
    };
    let (wires, _) = sketch_wires(&[circle]).unwrap();
    let faces = make_faces(&wires).unwrap();
    prism(&faces.shape, [0.0, 0.0, height], &Cancel::new())
        .unwrap()
        .shape
}

/// A profile in the XZ plane (x, z) revolved a turn about the Z axis.
fn turned(curves: Vec<Curve3>) -> Shape {
    let (wires, _) = sketch_wires(&curves).unwrap();
    let faces = make_faces(&wires).unwrap();
    revolve(&faces.shape, [0.0; 3], [0.0, 0.0, 1.0], TAU, &Cancel::new())
        .unwrap()
        .shape
}

fn xz(x: f64, z: f64) -> V3 {
    [x, 0.0, z]
}

fn cone(r: f64, h: f64) -> Shape {
    turned(vec![
        line(xz(0.0, 0.0), xz(r, 0.0)),
        line(xz(r, 0.0), xz(0.0, h)),
        line(xz(0.0, h), xz(0.0, 0.0)),
    ])
}

/// An arc in the XZ plane about (cx, 0, cz): counter-clockwise (seen from
/// -y) from angle `a0` to `a1`.
fn arc(cx: f64, cz: f64, r: f64, a0: f64, a1: f64) -> Curve3 {
    Curve3 {
        kind: 2,
        centre: xz(cx, cz),
        normal: [0.0, -1.0, 0.0],
        x_axis: [1.0, 0.0, 0.0],
        radius: r,
        first: a0,
        last: a1,
        ..Default::default()
    }
}

fn ball(r: f64) -> Shape {
    turned(vec![
        arc(0.0, 0.0, r, -FRAC_PI_2, FRAC_PI_2),
        line(xz(0.0, r), xz(0.0, -r)),
    ])
}

fn torus(big: f64, small: f64) -> Shape {
    turned(vec![Curve3 {
        kind: 1,
        centre: xz(big, 0.0),
        normal: [0.0, -1.0, 0.0],
        x_axis: [1.0, 0.0, 0.0],
        radius: small,
        ..Default::default()
    }])
}

/// The index (1-based) of the first face whose surface type is `surface`
/// (OCCT's GeomAbs_SurfaceType: 0 plane, 1 cylinder, 2 cone, 3 sphere, 4
/// torus).
fn face_of(shape: &Shape, surface: u8) -> u32 {
    let t = shape.describe().unwrap();
    t.faces
        .iter()
        .position(|f| f.surface == surface)
        .unwrap_or_else(|| panic!("no face of surface {surface}")) as u32
        + 1
}

fn frame(origin: V3, x: V3, y: V3) -> SketchFrame {
    SketchFrame {
        origin,
        x,
        y,
        normal: cross(x, y),
    }
}

/// A frame whose plane is `z = z0`, or tilted about X by `tilt`.
fn tilted(origin: V3, tilt: f64) -> SketchFrame {
    frame(origin, [1.0, 0.0, 0.0], [0.0, tilt.cos(), tilt.sin()])
}

// ---------------------------------------------------------- FlatFace

/// FreeCAD's legacy FlatFace frame of a plane with outward normal `n`
/// through `p`, for a reference placed as `axes` (its x, y, z) at
/// `origin`: the origin the reference's origin dropped on the plane; x the
/// reference's axis (Y for X, -X for Y, X for Z) that the normal is
/// nearest, signed, made square to the normal.
fn legacy(n: V3, p: V3, origin: V3, axes: [V3; 3]) -> (V3, V3, V3) {
    let o = minus(origin, scaled(n, dot(n, minus(origin, p))));
    let c = [dot(n, axes[0]), dot(n, axes[1]), dot(n, axes[2])];
    let a = [c[0].abs(), c[1].abs(), c[2].abs()];
    let pos = if a[0] >= a[1] && a[0] >= a[2] {
        0
    } else if a[1] >= a[2] {
        1
    } else {
        2
    };
    let hint = match pos {
        0 => scaled(axes[1], c[0].signum()),
        1 => scaled(axes[0], -c[1].signum()),
        _ => axes[0],
    };
    let x = unit(minus(hint, scaled(n, dot(hint, n))));
    (o, x, cross(n, x))
}

#[test]
fn the_flat_face_frame_follows_the_legacy_rule_for_every_face_of_boxes_in_any_reference() {
    // references: the world, turned a quarter about z, turned 30 degrees
    // about x then 20 about y, moved
    let rot = |axis: V3, a: f64, v: V3| -> V3 {
        // Rodrigues
        let k = unit(axis);
        let (c, s) = (a.cos(), a.sin());
        let kv = cross(k, v);
        let kd = dot(k, v);
        [
            v[0] * c + kv[0] * s + k[0] * kd * (1.0 - c),
            v[1] * c + kv[1] * s + k[1] * kd * (1.0 - c),
            v[2] * c + kv[2] * s + k[2] * kd * (1.0 - c),
        ]
    };
    let turned_axes =
        |f: &dyn Fn(V3) -> V3| [f([1.0, 0.0, 0.0]), f([0.0, 1.0, 0.0]), f([0.0, 0.0, 1.0])];
    let references: Vec<(V3, [V3; 3])> = vec![
        ([0.0; 3], turned_axes(&|v| v)),
        (
            [0.0; 3],
            turned_axes(&|v| rot([0.0, 0.0, 1.0], FRAC_PI_2, v)),
        ),
        (
            [3.0, -2.0, 7.0],
            turned_axes(&|v| rot([0.0, 1.0, 0.0], 0.35, rot([1.0, 0.0, 0.0], 0.52, v))),
        ),
        (
            [-40.0, 25.0, 6.0],
            turned_axes(&|v| rot([1.0, 1.0, 1.0], 2.1, v)),
        ),
    ];
    let shape = block(30.0, 20.0, 10.0);
    let faces = [
        ([0.0, 0.0, 1.0], [15.0, 10.0, 10.0]),
        ([0.0, 0.0, -1.0], [15.0, 10.0, 0.0]),
        ([0.0, -1.0, 0.0], [15.0, 0.0, 5.0]),
        ([0.0, 1.0, 0.0], [15.0, 20.0, 5.0]),
        ([1.0, 0.0, 0.0], [30.0, 10.0, 5.0]),
        ([-1.0, 0.0, 0.0], [0.0, 10.0, 5.0]),
    ];
    let t = shape.describe().unwrap();
    for (origin, axes) in references {
        let mut reference = [0.0; 12];
        reference[..3].copy_from_slice(&origin);
        reference[3..6].copy_from_slice(&axes[0]);
        reference[6..9].copy_from_slice(&axes[1]);
        reference[9..].copy_from_slice(&axes[2]);
        for (n, p) in faces {
            let index = t
                .faces
                .iter()
                .position(|f| f.surface == 0 && near3(f.centre, p, 1e-9))
                .unwrap() as u32
                + 1;
            let got = flat_face_frame(&shape, index, reference).unwrap();
            let (o, x, y) = legacy(n, p, origin, axes);
            let tag = format!("normal {n:?} reference at {origin:?}");
            assert!(near3(got.normal, n, 1e-9), "{tag}: normal {:?}", got.normal);
            assert!(
                near3(got.origin, o, 1e-9),
                "{tag}: origin {:?} for {o:?}",
                got.origin
            );
            assert!(near3(got.x, x, 1e-9), "{tag}: x {:?} for {x:?}", got.x);
            assert!(near3(got.y, y, 1e-9), "{tag}: y {:?} for {y:?}", got.y);
        }
    }
}

#[test]
fn a_face_that_is_not_flat_is_refused_and_a_flat_end_of_a_round_body_is_taken() {
    let c = cylinder(5.0, 12.0);
    for (name, shape, surface) in [
        ("cylinder", cylinder(5.0, 12.0), 1),
        ("cone", cone(8.0, 10.0), 2),
        ("sphere", ball(6.0), 3),
        ("torus", torus(20.0, 4.0), 4),
    ] {
        let i = face_of(&shape, surface);
        assert!(
            flat_face_frame(&shape, i, WORLD).is_err(),
            "{name}'s curved face is not flat"
        );
    }
    // the cylinder's ends are
    let t = c.describe().unwrap();
    for (k, f) in t.faces.iter().enumerate().filter(|(_, f)| f.surface == 0) {
        let got = flat_face_frame(&c, k as u32 + 1, WORLD).unwrap();
        assert!(near3(got.normal, f.direction, 1e-9));
        assert!(near(got.origin[2], f.location[2], 1e-9));
    }
    // a face that does not exist
    assert!(flat_face_frame(&c, 99, WORLD).is_err());
    assert!(flat_face_frame(&c, 0, WORLD).is_err());
    let _ = ATTACH_PRECISION;
}

// ---------------------------------------------------- projection into a sketch

/// Edge `index` of the first edge of `shape` whose type is a circle of
/// radius `r` near height `z`.
fn circle_edge_at(shape: &Shape, z: f64) -> u32 {
    let t = shape.describe().unwrap();
    t.edges
        .iter()
        .position(|e| e.curve == 1 && near(e.start[2], z, 1e-9) && near(e.end[2], z, 1e-9))
        .expect("a circle edge") as u32
        + 1
}

#[test]
fn a_circle_is_projected_as_a_circle_parallel_an_ellipse_aslant_and_a_line_edge_on() {
    let c = cylinder(4.0, 10.0);
    let edge = circle_edge_at(&c, 0.0);
    // parallel: a circle, in the sketch's coordinates
    let g = external_geometry(&c, Kind::Edge, edge, &tilted([2.0, 1.0, 0.0], 0.0), false).unwrap();
    assert_eq!(g.len(), 1);
    assert!(matches!(g[0].kind, 2 | 3), "a circle: {}", g[0].kind);
    assert!(near(g[0].r1, 4.0, 1e-9));
    assert!(
        near3(g[0].centre, [-2.0, -1.0, 0.0], 1e-9),
        "{:?}",
        g[0].centre
    );
    // tilted: an ellipse of semi-axes r and r cos(tilt)
    for tilt in [0.2f64, 0.7, 1.2, 1.5] {
        let g = external_geometry(&c, Kind::Edge, edge, &tilted([0.0; 3], tilt), false).unwrap();
        assert_eq!(g.len(), 1, "tilt {tilt}");
        assert!(
            matches!(g[0].kind, 4 | 5),
            "an ellipse at {tilt}: {}",
            g[0].kind
        );
        assert!(near(g[0].r1, 4.0, 1e-8), "major {} at {tilt}", g[0].r1);
        assert!(
            near(g[0].r2, 4.0 * tilt.cos(), 1e-8),
            "minor {} at {tilt}",
            g[0].r2
        );
    }
    // edge on (the sketch's plane holds the cylinder's axis): the circle's
    // extent as a line, 2r long
    let side = frame([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let g = external_geometry(&c, Kind::Edge, edge, &side, false).unwrap();
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].kind, 1, "a line");
    let len =
        ((g[0].end[0] - g[0].start[0]).powi(2) + (g[0].end[1] - g[0].start[1]).powi(2)).sqrt();
    assert!(near(len, 8.0, 1e-8), "{len}");
}

#[test]
fn an_edge_of_a_box_is_projected_to_a_line_of_its_cosine_or_a_point() {
    let b = block(30.0, 20.0, 10.0);
    let t = b.describe().unwrap();
    // the edge along z at the origin
    let along_z = t
        .edges
        .iter()
        .position(|e| near3(e.start, [0.0; 3], 1e-9) && near3(e.end, [0.0, 0.0, 10.0], 1e-9))
        .unwrap() as u32
        + 1;
    // onto Top: a point; onto Front: a line 10 long
    let top = external_geometry(&b, Kind::Edge, along_z, &tilted([0.0; 3], 0.0), false).unwrap();
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].kind, 0, "a point");
    let front = external_geometry(
        &b,
        Kind::Edge,
        along_z,
        &frame([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        false,
    )
    .unwrap();
    assert_eq!(front[0].kind, 1);
    let l = ((front[0].end[0] - front[0].start[0]).powi(2)
        + (front[0].end[1] - front[0].start[1]).powi(2))
    .sqrt();
    assert!(near(l, 10.0, 1e-9));
    // tilted 30 degrees about x: 10 cos 30 long in y
    let tilt = external_geometry(
        &b,
        Kind::Edge,
        along_z,
        &tilted([0.0; 3], 30f64.to_radians()),
        false,
    )
    .unwrap();
    let l = ((tilt[0].end[0] - tilt[0].start[0]).powi(2)
        + (tilt[0].end[1] - tilt[0].start[1]).powi(2))
    .sqrt();
    assert!(near(l, 10.0 * 30f64.to_radians().sin(), 1e-9), "{l}");
    // a vertex: a point, in the sketch's coordinates
    let v = external_geometry(&b, Kind::Vertex, 1, &tilted([1.0, 2.0, 0.0], 0.0), false).unwrap();
    assert_eq!(v[0].kind, 0);
    assert!(v.len() == 1);
}

/// A freeform edge seen edge on comes in as long as it is seen, with the sketch
/// turned a hair off its plane too, and a straight one seen end-on as a point.
/// OCCT's own projection gives nothing for some of these, or stops with an
/// error, and one such edge refused the whole of its face.
#[test]
fn a_freeform_edge_comes_in_seen_edge_on_and_end_on() {
    let spline = |poles: Vec<V3>| {
        let c = cad_occt::geom::Curve::BSpline {
            degree: 3,
            poles,
            weights: vec![],
            knots: vec![0.0, 1.0],
            multiplicities: vec![4, 4],
            periodic: false,
        };
        c.to_occt().unwrap().edge(0.0, 1.0).unwrap()
    };
    // in the plane y = 0, seen from above: a line, or OCCT's own flat spline
    let wave = spline(vec![
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 9.0],
        [20.0, 0.0, -9.0],
        [30.0, 0.0, 4.0],
    ]);
    for off in [0.0, 1e-12, 1e-10, 1e-9, 1e-8, 1e-7] {
        let g = external_geometry(&wave, Kind::Edge, 1, &tilted([0.0; 3], off), false)
            .unwrap_or_else(|e| panic!("off by {off}: {e}"));
        assert_eq!(g.len(), 1, "off by {off}");
        let at: Vec<f64> = match g[0].kind {
            1 => vec![
                g[0].start[0],
                g[0].start[1],
                0.0,
                g[0].end[0],
                g[0].end[1],
                0.0,
            ],
            6 => g[0].poles.clone(),
            k => panic!("kind {k}, off by {off}"),
        };
        let along = |k: usize| at.iter().skip(k).step_by(3).copied();
        let (low, high) = (
            along(0).fold(f64::MAX, f64::min),
            along(0).fold(f64::MIN, f64::max),
        );
        assert!(
            near(low, 0.0, 1e-4) && near(high, 30.0, 1e-4),
            "{at:?}, off by {off}"
        );
        assert!(along(1).all(|y| y.abs() < 1e-4), "{at:?}, off by {off}");
    }
    // straight up, its control points a hair off one another
    for off in [0.0, 1e-9, 1e-7, 1e-6] {
        let post = spline(vec![
            [5.0, 6.0, 0.0],
            [5.0 + off, 6.0, 3.0],
            [5.0, 6.0 - off, 6.0],
            [5.0, 6.0, 9.0],
        ]);
        let g = external_geometry(&post, Kind::Edge, 1, &tilted([0.0; 3], 0.0), false)
            .unwrap_or_else(|e| panic!("off by {off}: {e}"));
        assert_eq!(g.len(), 1, "off by {off}");
        // a point, or the line of nothing OCCT makes of it
        assert!(g[0].kind < 2, "kind {}, off by {off}", g[0].kind);
        if g[0].kind == 1 {
            assert!(near3(g[0].start, g[0].end, 1e-6), "off by {off}");
        }
        assert!(near3(g[0].start, [5.0, 6.0, 0.0], 1e-4), "{:?}", g[0].start);
    }
}

// ------------------------------------------------------ crossing the plane

#[test]
fn a_cylinder_crossing_a_plane_is_a_circle_square_to_its_axis_an_ellipse_aslant_and_lines_along_it()
{
    let c = cylinder(4.0, 12.0);
    let side = face_of(&c, 1);
    let at = |origin: V3, x: V3, y: V3| {
        external_geometry(&c, Kind::Face, side, &frame(origin, x, y), true).unwrap()
    };
    // square to the axis at z = 5: a circle of radius 4 about the axis
    let g = at([0.0, 0.0, 5.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    assert_eq!(g.len(), 1, "{g:?}");
    assert!(matches!(g[0].kind, 2 | 3));
    assert!(near(g[0].r1, 4.0, 1e-9));
    assert!(near3(g[0].centre, [0.0; 3], 1e-9));
    // aslant by theta about x: an ellipse r/cos theta and r
    for tilt in [0.3f64, 0.7, 0.9] {
        let g = at(
            [0.0, 0.0, 6.0],
            [1.0, 0.0, 0.0],
            [0.0, tilt.cos(), tilt.sin()],
        );
        assert_eq!(g.len(), 1, "tilt {tilt}: {g:?}");
        assert!(matches!(g[0].kind, 4 | 5), "tilt {tilt}: {}", g[0].kind);
        assert!(
            near(g[0].r2, 4.0, 1e-8) && near(g[0].r1, 4.0 / tilt.cos(), 1e-7),
            "tilt {tilt}: {} {}",
            g[0].r1,
            g[0].r2
        );
    }
    // along the axis through it: two lines, 12 long, 8 apart
    let g = at([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    assert_eq!(g.len(), 2, "{g:?}");
    assert!(g.iter().all(|e| e.kind == 1));
    for e in &g {
        let l = ((e.end[0] - e.start[0]).powi(2) + (e.end[1] - e.start[1]).powi(2)).sqrt();
        assert!(near(l, 12.0, 1e-9));
    }
    let gap = (g[0].start[0] - g[1].start[0]).abs();
    assert!(near(gap, 8.0, 1e-8), "{gap}");
    // beside it: nothing crosses
    let none = external_geometry(
        &c,
        Kind::Face,
        side,
        &frame([0.0, 0.0, 20.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        true,
    );
    assert!(none.map_or(true, |g| g.is_empty()), "no crossing above it");
}

#[test]
fn a_cone_a_sphere_and_a_torus_cross_a_plane_in_the_circles_and_lines_their_geometry_says() {
    // the cone: radius 10 at the base, 15 tall: radius 10 (1 - z/15)
    let cn = cone(10.0, 15.0);
    let side = face_of(&cn, 2);
    for z in [3.0, 7.5, 12.0] {
        let g = external_geometry(
            &cn,
            Kind::Face,
            side,
            &frame([0.0, 0.0, z], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            true,
        )
        .unwrap();
        assert_eq!(g.len(), 1, "z {z}: {g:?}");
        assert!(
            near(g[0].r1, 10.0 * (1.0 - z / 15.0), 1e-8),
            "z {z}: {}",
            g[0].r1
        );
    }
    // through the axis: two lines from the base to the apex
    let g = external_geometry(
        &cn,
        Kind::Face,
        side,
        &frame([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        true,
    )
    .unwrap();
    assert_eq!(g.len(), 2, "{g:?}");
    assert!(g.iter().all(|e| e.kind == 1));
    // the sphere: radius 10, a plane 6 above its centre: radius 8
    let sp = ball(10.0);
    let face = face_of(&sp, 3);
    for (z, want) in [
        (0.0, 10.0),
        (6.0, 8.0),
        (-8.0, 6.0),
        (9.0, (19.0f64).sqrt()),
    ] {
        let g = external_geometry(
            &sp,
            Kind::Face,
            face,
            &frame([0.0, 0.0, z], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            true,
        )
        .unwrap();
        assert_eq!(g.len(), 1, "z {z}: {g:?}");
        assert!(matches!(g[0].kind, 2 | 3), "z {z}");
        assert!(near(g[0].r1, want, 1e-8), "z {z}: {} for {want}", g[0].r1);
    }
    // the torus (20, 4): the plane z = 0 gives circles of 24 and 16; the
    // plane y = 0 two circles of 4 about (+-20, 0)
    let tr = torus(20.0, 4.0);
    let face = face_of(&tr, 4);
    let g = external_geometry(
        &tr,
        Kind::Face,
        face,
        &frame([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        true,
    )
    .unwrap();
    let mut radii: Vec<f64> = g.iter().map(|e| e.r1).collect();
    radii.sort_by(f64::total_cmp);
    assert_eq!(radii.len(), 2, "{g:?}");
    assert!(
        near(radii[0], 16.0, 1e-8) && near(radii[1], 24.0, 1e-8),
        "{radii:?}"
    );
    let g = external_geometry(
        &tr,
        Kind::Face,
        face,
        &frame([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        true,
    )
    .unwrap();
    assert_eq!(g.len(), 2, "{g:?}");
    for e in &g {
        assert!(near(e.r1, 4.0, 1e-8), "{}", e.r1);
        assert!(
            near(e.centre[0].abs(), 20.0, 1e-8) && near(e.centre[1], 0.0, 1e-8),
            "{:?}",
            e.centre
        );
    }
}

#[test]
fn a_flat_face_crosses_a_plane_in_a_line_and_not_at_all_when_parallel_or_apart() {
    let b = block(30.0, 20.0, 10.0);
    let t = b.describe().unwrap();
    let top = t
        .faces
        .iter()
        .position(|f| f.surface == 0 && near3(f.centre, [15.0, 10.0, 10.0], 1e-9))
        .unwrap() as u32
        + 1;
    // a vertical plane x = 12: a line along y, 20 long
    let g = external_geometry(
        &b,
        Kind::Face,
        top,
        &frame([12.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        true,
    )
    .unwrap();
    assert_eq!(g.len(), 1, "{g:?}");
    assert_eq!(g[0].kind, 1);
    let l = ((g[0].end[0] - g[0].start[0]).powi(2) + (g[0].end[1] - g[0].start[1]).powi(2)).sqrt();
    assert!(near(l, 20.0, 1e-9), "{l}");
    // a plane past the face's end: nothing
    let none = external_geometry(
        &b,
        Kind::Face,
        top,
        &frame([45.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        true,
    );
    assert!(none.map_or(true, |g| g.is_empty()));
    // a plane parallel to it, above: nothing
    let none = external_geometry(
        &b,
        Kind::Face,
        top,
        &frame([0.0, 0.0, 14.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        true,
    );
    assert!(none.map_or(true, |g| g.is_empty()));
}

// ------------------------------------------------------------ seen from a frame

#[test]
fn a_circle_seen_from_a_frame_is_its_rational_spline_projected_exactly() {
    let c = cylinder(4.0, 10.0);
    let edge = circle_edge_at(&c, 10.0);
    let on_curve = |g: &cad_occt::sketch::Geom2| -> Vec<[f64; 2]> {
        // a quadratic rational B-spline of three arcs: it passes through
        // every second pole
        (0..g.poles.len() / 3)
            .step_by(2)
            .map(|k| [g.poles[3 * k], g.poles[3 * k + 1]])
            .collect()
    };
    // seen from Top: the circle's seven poles, its points on the circle
    // about the circle's centre in the sketch's coordinates, the others on
    // the circle twice as far (r / cos 60 degrees: the weight is 1/2)
    let g = curve_seen(&c, edge, &tilted([1.0, 1.0, 0.0], 0.0)).unwrap();
    assert_eq!(g.kind, 6, "a B-spline");
    let n = g.poles.len() / 3;
    assert_eq!((n, g.weights.len()), (7, 7));
    let centre = [-1.0, -1.0];
    for p in on_curve(&g) {
        let d = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt();
        assert!(near(d, 4.0, 1e-9), "{p:?} is {d} from the centre");
    }
    for k in (1..n).step_by(2) {
        let p = [g.poles[3 * k], g.poles[3 * k + 1]];
        let d = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt();
        assert!(
            near(d, 8.0, 1e-9) && near(g.weights[k], 0.5, 1e-12),
            "pole {k}: {d}, weight {}",
            g.weights[k]
        );
    }
    // the sketch is 10 below the circle: the poles say so
    assert!(near(g.poles[2], 10.0, 1e-9));
    // seen aslant: the projected points are on the ellipse of axes r and
    // r cos(tilt), about the projected centre; the curve is closed and its
    // weights positive
    for tilt in [0.3f64, 0.8, 1.3] {
        let g = curve_seen(&c, edge, &tilted([0.0; 3], tilt)).unwrap();
        assert_eq!(g.kind, 6, "tilt {tilt}");
        let n = g.poles.len() / 3;
        assert_eq!(g.weights.len(), n);
        assert!(g.weights.iter().all(|w| *w > 0.0));
        // the circle's centre is (0, 0, 10): projected, it is the origin of
        // the plane's x and the height times sin of the tilt along y
        let cy = 10.0 * tilt.sin();
        for p in on_curve(&g) {
            let (u, v) = (p[0], (p[1] - cy) / tilt.cos());
            assert!(
                near(u * u + v * v, 16.0, 1e-8),
                "tilt {tilt}: {p:?} off the ellipse"
            );
        }
        let first = [g.poles[0], g.poles[1]];
        let last = [g.poles[3 * (n - 1)], g.poles[3 * (n - 1) + 1]];
        assert!(
            near(first[0], last[0], 1e-9) && near(first[1], last[1], 1e-9),
            "closed"
        );
    }
}

// ------------------------------------------------------------------- seams

#[test]
fn the_seams_of_closed_faces_are_found_and_a_box_has_none() {
    assert!(seam_edges(&block(10.0, 10.0, 10.0)).unwrap().is_empty());
    for (name, shape, seams) in [
        ("cylinder", cylinder(4.0, 10.0), 1usize),
        ("cone", cone(8.0, 10.0), 1),
        ("torus", torus(20.0, 4.0), 2),
    ] {
        let got = seam_edges(&shape).unwrap();
        assert_eq!(got.len(), seams, "{name}: {got:?}");
        // each is a real edge of the shape
        let n = shape.describe().unwrap().edges.len() as u32;
        assert!(got.iter().all(|e| *e >= 1 && *e <= n), "{name}");
    }
    // the sphere's seam is its meridian
    let sp = ball(6.0);
    assert!(!seam_edges(&sp).unwrap().is_empty());
    // not a full turn: no seam
    let half = {
        let (wires, _) = sketch_wires(&[
            line(xz(0.0, 0.0), xz(5.0, 0.0)),
            line(xz(5.0, 0.0), xz(5.0, 4.0)),
            line(xz(5.0, 4.0), xz(0.0, 0.0)),
        ])
        .unwrap();
        let faces = make_faces(&wires).unwrap();
        revolve(&faces.shape, [0.0; 3], [0.0, 0.0, 1.0], PI, &Cancel::new())
            .unwrap()
            .shape
    };
    assert!(
        seam_edges(&half).unwrap().is_empty(),
        "{:?}",
        seam_edges(&half)
    );
}

#[test]
fn a_vertex_is_a_shape_at_its_point() {
    let v = vertex([3.0, -4.0, 5.5]).unwrap();
    assert_eq!(v.count(Kind::Vertex), 1);
    let t = v.describe().unwrap();
    assert!(near3(t.vertices[0], [3.0, -4.0, 5.5], 1e-12));
}

/// A free-form face: a bicubic Bezier patch over 30 x 30, its middle
/// raised to 12.
fn patch() -> Shape {
    use cad_occt::geom::Surface;
    let mut poles = vec![];
    for i in 0..4 {
        for j in 0..4 {
            let z = if (1..=2).contains(&i) && (1..=2).contains(&j) {
                12.0
            } else {
                0.0
            };
            poles.push([10.0 * i as f64, 10.0 * j as f64, z]);
        }
    }
    let s = Surface::Bezier {
        u_count: 4,
        v_count: 4,
        poles,
        weights: vec![],
    };
    s.to_occt().unwrap().face([0.0, 1.0, 0.0, 1.0]).unwrap()
}

/// A free-form face crosses the sketch's plane as one smooth curve of a
/// few control points, not a polyline of hundreds of segments
/// (FreeCAD's section is never approximated and the
/// port copies it).
#[test]
fn a_free_form_faces_crossing_is_one_smooth_curve_of_a_few_poles() {
    let face = patch();
    let g = external_geometry(
        &face,
        Kind::Face,
        1,
        &frame([0.0, 0.0, 6.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        true,
    )
    .unwrap();
    // the plane z = 6 cuts the raised middle in one closed loop
    assert_eq!(g.len(), 1, "{} pieces", g.len());
    assert_eq!(g[0].kind, 6, "a B-spline");
    assert!(g[0].degree >= 2, "degree {}", g[0].degree);
    assert!(g[0].poles.len() / 3 <= 60, "{} poles", g[0].poles.len() / 3);
    // and it is the loop: closed, within the patch
    let n = g[0].poles.len() / 3;
    let first = [g[0].poles[0], g[0].poles[1]];
    let last = [g[0].poles[3 * (n - 1)], g[0].poles[3 * (n - 1) + 1]];
    assert!(
        near(first[0], last[0], 1e-6) && near(first[1], last[1], 1e-6),
        "closed"
    );
}
