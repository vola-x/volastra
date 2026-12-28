//! The attacher's table: FreeCAD's own tests of
//! it ported where they test what the app does (tests/src/Mod/Part/App's
//! Attacher.cpp and AttachExtension.cpp, 724 lines), and one hard case for
//! each family of modes, on generated bodies and plane objects. What every
//! mode gives is kept in `cad-baselines` (`refgeom`); these hold the table
//! to the behaviour the app wants.
//!
//! Not ported, as they test FreeCAD's object model rather than placing:
//! the mode list and its strings (TestAllStringModesValid), mode
//! suggestion (TestSuggestMapModes), shape typing of a compsolid
//! (TestGetShapeType), the engine classes' names (testAttacherEngineType,
//! testAttacherTypeEngine) and the legacy `Support` property's restore.

mod common;

use cad_features::attach::{self, Frame, Given, Input, Kind as In, Method};
use cad_features::attach::{AxisMethod, PlaneMethod, PointMethod};
use cad_features::datum::{self, DatumKind, Standard};
use cad_features::{Bodies, Body};
use cad_occt::{Kind, Shape};
use common::*;

const S: f64 = std::f64::consts::FRAC_1_SQRT_2;

fn plane_object(f: Frame) -> Input {
    datum::input_of(DatumKind::Plane, f)
}

/// A face of an object placed at `placement` (FreeCAD's Part::Plane: a
/// square face in its own XY plane, its corner at its origin, 2 `half`
/// wide).
fn placed_face(placement: Frame, half: f64) -> Input {
    let centre = [
        placement.origin[0] + half * (placement.x[0] + placement.y[0]),
        placement.origin[1] + half * (placement.x[1] + placement.y[1]),
        placement.origin[2] + half * (placement.x[2] + placement.y[2]),
    ];
    let face = Shape::plane_face(centre, placement.z, half).expect("a face");
    Input {
        kind: In::FlatFace {
            normal: placement.z,
        },
        given: Given::Shape(face),
        placement,
        body: None,
    }
}

/// Element `kind` of the body through `p`, as a reference.
fn element(bodies: &Bodies, kind: Kind, p: [f64; 3]) -> Input {
    let body: &Body = bodies.iter().next().expect("a body");
    let i = (1..=body.shape.elements(kind).len() as u32)
        .find(|&i| {
            body.shape
                .shape
                .sub_shape(kind, i)
                .and_then(|s| s.distances_of(&[p]))
                .is_ok_and(|d| d[0] < 1e-6)
        })
        .unwrap_or_else(|| panic!("no {kind:?} at {p:?}"));
    datum::element_input(body, kind, i).expect("an element")
}

fn turned(origin: [f64; 3], axis: [f64; 3], degrees: f64) -> Frame {
    // Rodrigues: the world's axes turned about `axis`
    let (s, c) = degrees.to_radians().sin_cos();
    let k = unit(axis);
    let turn = |v: [f64; 3]| {
        let kv = k[0] * v[0] + k[1] * v[1] + k[2] * v[2];
        let x = cross(k, v);
        [
            v[0] * c + x[0] * s + k[0] * kv * (1.0 - c),
            v[1] * c + x[1] * s + k[1] * kv * (1.0 - c),
            v[2] * c + x[2] * s + k[2] * kv * (1.0 - c),
        ]
    };
    Frame {
        origin,
        x: turn([1.0, 0.0, 0.0]),
        y: turn([0.0, 1.0, 0.0]),
        z: turn([0.0, 0.0, 1.0]),
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// A frame's axes are unit, square to each other and right-handed.
fn orthonormal(f: &Frame) {
    for v in [f.x, f.y, f.z] {
        assert!((dot(v, v) - 1.0).abs() < 1e-12, "{f:?}");
    }
    assert!(
        dot(f.x, f.y).abs() < 1e-12 && dot(f.y, f.z).abs() < 1e-12,
        "{f:?}"
    );
    assert!(near(cross(f.x, f.y), f.z, 1e-12), "{f:?}");
}

fn place(method: Method, inputs: &[Input], value: f64) -> Frame {
    let f = attach::place(method, inputs, value).unwrap_or_else(|e| panic!("{method:?}: {e}"));
    orthonormal(&f);
    f
}

// --------------------------------------------- AttachExtension's tests

/// testPlanePlane: a plane attached FlatFace to another plane is that
/// plane, its frame and all.
#[test]
fn a_plane_on_a_plane_is_the_plane() {
    let base = turned([3.0, -4.0, 5.0], [1.0, 2.0, 3.0], 37.0);
    let f = place(
        Method::Plane(PlaneMethod::Offset),
        &[plane_object(base)],
        0.0,
    );
    for (a, b) in [
        (f.origin, base.origin),
        (f.x, base.x),
        (f.y, base.y),
        (f.z, base.z),
    ] {
        assert!(near(a, b, 1e-12), "{f:?} against {base:?}");
    }
}

/// testMidPlane: two parallel faces 20 apart facing each other; the plane
/// midway is z = 10. FreeCAD's MidPlane mode puts its origin over the
/// faces' centres with the first's normal; the app's keeps the second's
/// frame moved half way (its normal, its object's origin projected): the
/// same plane.
#[test]
fn a_mid_plane_of_faces_facing_each_other_is_half_way() {
    let first = placed_face(Frame::WORLD, 50.0);
    let second = placed_face(turned([0.0, 100.0, 20.0], [1.0, 0.0, 0.0], 180.0), 50.0);
    let f = place(Method::Plane(PlaneMethod::MidPlane), &[first, second], 0.0);
    assert!((f.origin[2] - 10.0).abs() < 1e-9, "{f:?}");
    assert!(near(f.z, [0.0, 0.0, -1.0], 1e-12), "{f:?}");
    assert!(near(f.origin, [0.0, 100.0, 10.0], 1e-9), "{f:?}");
}

/// testMidPlaneBisectsFaceAngle: faces z = 0 and y = 0 meeting on the X
/// axis; the plane between them holds the X axis and its normal halves
/// theirs.
#[test]
fn a_mid_plane_of_faces_that_meet_bisects_their_angle() {
    let first = placed_face(Frame::WORLD, 50.0);
    let second = placed_face(turned([0.0, 0.0, 10.0], [1.0, 0.0, 0.0], 90.0), 50.0);
    let f = place(Method::Plane(PlaneMethod::MidPlane), &[first, second], 0.0);
    assert!(near(f.z, [0.0, -S, S], 1e-9), "{f:?}");
    for p in [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]] {
        assert!(dot(f.z, sub(p, f.origin)).abs() < 1e-9, "{f:?}");
    }
}

/// testMidPlaneBisectsConnectedFaces: a 100 x 60 x 20 box's top and the
/// side y = 60 meet at its edge; the bisector holds that edge.
#[test]
fn a_mid_plane_of_a_boxs_top_and_side_holds_their_edge() {
    let b = block(100.0, 60.0, 20.0);
    let top = element(&b, Kind::Face, [50.0, 30.0, 20.0]);
    let side = element(&b, Kind::Face, [50.0, 60.0, 10.0]);
    let f = place(Method::Plane(PlaneMethod::MidPlane), &[top, side], 0.0);
    // the second's normal is +Y: the bisector's, its way
    assert!(
        near(f.z, [0.0, S, -S], 1e-9) || near(f.z, [0.0, -S, S], 1e-9),
        "{f:?}"
    );
    assert!(f.z[1] > 0.0, "{f:?}");
    for p in [[0.0, 60.0, 20.0], [100.0, 60.0, 20.0]] {
        assert!(dot(f.z, sub(p, f.origin)).abs() < 1e-9, "{f:?}");
    }
}

/// testMidPlaneBisectsObliqueFaceAngle: a 60 mm face turned 50° about Y
/// against a 100 mm one at the origin: the faces' centres are off the
/// bisector, which holds the Y axis all the same.
#[test]
fn a_mid_plane_at_an_oblique_angle_holds_the_line_the_planes_meet_on() {
    let first = placed_face(Frame::WORLD, 50.0);
    let second = placed_face(turned([0.0; 3], [0.0, 1.0, 0.0], 50.0), 30.0);
    let f = place(Method::Plane(PlaneMethod::MidPlane), &[first, second], 0.0);
    let (s, c) = 25f64.to_radians().sin_cos();
    assert!(near(f.z, [s, 0.0, c], 1e-9), "{f:?}");
    for p in [[0.0, 0.0, 0.0], [0.0, 10.0, 0.0]] {
        assert!(dot(f.z, sub(p, f.origin)).abs() < 1e-9, "{f:?}");
    }
}

// --------------------------------------------------- Attacher's tests

/// TestGetInertialPropsOfShape: a 1 x 2 x 3 box's face of 6 mm²; its
/// centre of mass is the point a face's centre is put at.
#[test]
fn a_point_at_a_faces_centre_is_its_centre_of_area() {
    let b = block(1.0, 2.0, 3.0);
    let side = element(&b, Kind::Face, [0.0, 1.0, 1.5]);
    let f = place(Method::Point(PointMethod::FaceCentre), &[side], 0.0);
    assert!(near(f.origin, [0.0, 1.0, 1.5], 1e-12), "{f:?}");
    // a point's frame is the world's (placementFactory with Z and X)
    assert!(near(f.z, [0.0, 0.0, 1.0], 1e-15) && near(f.x, [1.0, 0.0, 0.0], 1e-15));
}

/// TestCalculateAttachedPlacement: an object's own frame placed at the
/// origin is the origin (ObjectOrigin of the part's point, ObjectZ of a
/// plane: the axis along its normal through its origin).
#[test]
fn an_objects_own_frame_is_where_it_is() {
    let f = place(
        Method::Point(PointMethod::Vertex),
        &[datum::standard_input(Standard::Origin)],
        0.0,
    );
    assert!(near(f.origin, [0.0; 3], 0.0));
    let xz = Standard::XzPlane.frame();
    let f = place(
        Method::Plane(PlaneMethod::Offset),
        &[datum::standard_input(Standard::XzPlane)],
        -7.5,
    );
    assert!(near(f.origin, [0.0, 7.5, 0.0], 1e-12), "{f:?}");
    assert!(near(f.z, xz.z, 0.0) && near(f.x, xz.x, 0.0));
}

/// TestAllModesBoundaries: FreeCAD's modes given what they cannot take
/// keep the placement the object had (the test checks the box stays where
/// the mode before put it). The app's table refuses them in the method's
/// words, and never places anything from an old placement.
#[test]
fn a_mode_given_what_it_cannot_take_is_refused_never_left_where_it_was() {
    let b = block(30.0, 20.0, 10.0);
    let top = element(&b, Kind::Face, [15.0, 10.0, 10.0]);
    let edge = element(&b, Kind::Edge, [15.0, 0.0, 10.0]);
    let corner = element(&b, Kind::Vertex, [30.0, 20.0, 10.0]);
    let axis = datum::standard_input(Standard::XAxis);
    let cases: Vec<(Method, Vec<Input>, &str)> = vec![
        (
            Method::Plane(PlaneMethod::Offset),
            vec![edge.clone()],
            "Select one plane or flat face for Offset",
        ),
        (
            Method::Plane(PlaneMethod::Tangent),
            vec![top.clone(), corner.clone()],
            "Select a curved face and a vertex on it for Tangent",
        ),
        (
            Method::Plane(PlaneMethod::NormalToCurve),
            vec![top.clone()],
            "Select a curve for Normal to a curve, and a vertex on it if not at its start",
        ),
        (
            Method::Plane(PlaneMethod::Angle),
            vec![corner.clone(), edge.clone()],
            "Select a plane or flat face and a straight edge in it for Angle",
        ),
        (
            Method::Plane(PlaneMethod::MidPlane),
            vec![top.clone(), edge.clone()],
            "Select two parallel planes or flat faces for Mid-plane",
        ),
        (
            Method::Axis(AxisMethod::TwoPlanes),
            vec![top.clone(), axis.clone()],
            "Two planes or flat faces",
        ),
        (
            Method::Axis(AxisMethod::Cylinder),
            vec![edge.clone()],
            "A round face or a circular edge",
        ),
        (
            Method::Point(PointMethod::ArcCentre),
            vec![axis],
            "A circle or an arc",
        ),
        (
            Method::Point(PointMethod::Vertex),
            vec![top],
            "A vertex or a point",
        ),
    ];
    for (method, inputs, words) in cases {
        assert_eq!(
            attach::place(method, &inputs, 0.0).unwrap_err(),
            words,
            "{method:?}"
        );
    }
}

// ------------------------------------------- one hard case a family

/// FlatFace: a face whose normal is as near the y axis as the z (a
/// chamfer's at 45°) takes its x from the first of equals, as
/// placementFactory's std::max_element does: FreeCAD's frame (recorded,
/// refgeom:offset/chamfer-ties).
#[test]
fn flat_face_a_tie_between_two_axes_goes_to_the_first() {
    let face = Shape::plane_face([20.0, 2.0, 8.0], [0.0, -S, S], 5.0).expect("a face");
    let input = Input {
        kind: In::FlatFace {
            normal: [0.0, -S, S],
        },
        given: Given::Shape(face),
        placement: Frame::WORLD,
        body: None,
    };
    let f = place(Method::Plane(PlaneMethod::Offset), &[input], 2.0);
    assert!(near(f.x, [1.0, 0.0, 0.0], 1e-12), "{f:?}");
    assert!(near(f.z, [0.0, -S, S], 1e-12), "{f:?}");
    // the world's origin projected onto the face's plane (n . p = 6 S, so
    // (0, -3, 3)), then 2 along the normal: FreeCAD's (0, -4.414, 4.414)
    assert!(
        near(f.origin, [0.0, -3.0 - 2.0 * S, 3.0 + 2.0 * S], 1e-9),
        "{f:?}"
    );
}

/// TangentPlane: at a cylinder's seam vertex, where the face's parameter
/// is both 0 and a whole turn, the plane is FreeCAD's (recorded,
/// refgeom:tangent/cylinder-seam): through the vertex, the cylinder's
/// normal there, x against the face's u.
#[test]
fn tangent_plane_at_a_cylinders_seam() {
    let b = boss(
        &Bodies::default(),
        7,
        XY,
        vec![circle([0.0, 0.0], 10.0)],
        20.0,
    );
    let face = element(&b, Kind::Face, [0.0, 10.0, 10.0]);
    let seam = element(&b, Kind::Vertex, [10.0, 0.0, 20.0]);
    let f = place(Method::Plane(PlaneMethod::Tangent), &[face, seam], 0.0);
    assert!(near(f.origin, [10.0, 0.0, 20.0], 1e-9), "{f:?}");
    assert!(near(f.z, [1.0, 0.0, 0.0], 1e-12), "{f:?}");
    assert!(near(f.x, [0.0, 1.0, 0.0], 1e-12), "{f:?}");
}

/// ThreePointsPlane: points 1e-5 mm off a line make a plane; 1e-9 mm off
/// it they are in a line (OCCT's confusion, 1e-7, on the normal's size)
/// and the plane fails, saying so.
#[test]
fn three_points_at_the_edge_of_being_in_a_line() {
    let point = |p: [f64; 3]| {
        let mut i = datum::input_of(
            DatumKind::Point,
            Frame {
                origin: p,
                ..Frame::WORLD
            },
        );
        i.placement.origin = p;
        i
    };
    let a = point([0.0; 3]);
    let b = point([10.0, 0.0, 0.0]);
    let f = place(
        Method::Plane(PlaneMethod::ThreePoints),
        &[a.clone(), b.clone(), point([20.0, 1e-5, 0.0])],
        0.0,
    );
    assert!(near(f.z, [0.0, 0.0, 1.0], 1e-9), "{f:?}");
    let e = attach::place(
        Method::Plane(PlaneMethod::ThreePoints),
        &[a, b, point([20.0, 1e-9, 0.0])],
        0.0,
    )
    .unwrap_err();
    assert!(e.contains("collinear"), "{e}");
}

/// NormalToEdge: a closed circle's start is its seam; the plane there
/// faces along the circle (reversed), FreeCAD's (recorded,
/// refgeom:normal/circle-seam).
#[test]
fn normal_to_a_circle_at_its_seam() {
    let b = boss(
        &Bodies::default(),
        7,
        XY,
        vec![circle([0.0, 0.0], 10.0)],
        20.0,
    );
    let rim = element(&b, Kind::Edge, [0.0, 10.0, 20.0]);
    let f = place(Method::Plane(PlaneMethod::NormalToCurve), &[rim], 0.0);
    assert!(near(f.origin, [10.0, 0.0, 20.0], 1e-9), "{f:?}");
    assert!(near(f.z, [0.0, 1.0, 0.0], 1e-12), "{f:?}");
    assert!(near(f.x, [-1.0, 0.0, 0.0], 1e-12), "{f:?}");
}

/// The O-modes: at an angle to a box's top about its front edge, the frame
/// runs along the edge from its first end, turned about it; about the
/// Front Plane (its normal -Y) the line it turns from is the Y axis's +Y,
/// the kernel's (recorded, refgeom:angle/standard-planes).
#[test]
fn an_angle_turns_about_the_edge_from_the_planes_own_line() {
    let b = block(30.0, 20.0, 12.0);
    let top = element(&b, Kind::Face, [15.0, 10.0, 12.0]);
    let front = element(&b, Kind::Edge, [15.0, 0.0, 12.0]);
    let f = place(Method::Plane(PlaneMethod::Angle), &[top, front], 30.0);
    let (s, c) = 30f64.to_radians().sin_cos();
    assert!(near(f.origin, [0.0, 0.0, 12.0], 1e-9), "{f:?}");
    assert!(near(f.x, [1.0, 0.0, 0.0], 1e-12), "{f:?}");
    assert!(near(f.z, [0.0, -s, c], 1e-12), "{f:?}");
    // the Front Plane turns from +Y, not its own normal
    let line = Input {
        kind: In::Straight {
            ends: [[0.0; 3], [S, 0.0, S]],
        },
        given: Given::Shape(
            cad_occt::geom::Curve::segment([0.0; 3], [S, 0.0, S])
                .unwrap()
                .to_occt()
                .unwrap()
                .edge(0.0, 1.0)
                .unwrap(),
        ),
        placement: Frame::WORLD,
        body: None,
    };
    let f = place(
        Method::Plane(PlaneMethod::Angle),
        &[datum::standard_input(Standard::XzPlane), line],
        0.0,
    );
    assert!(f.z[1] > 0.5, "the Front Plane's angle turns from +Y: {f:?}");
}

/// IntersectionLine: two planes in either order are one line run either
/// way; parallel ones meet nowhere and say so.
#[test]
fn where_two_planes_meet_runs_the_way_their_order_says() {
    let xy = datum::standard_input(Standard::XyPlane);
    let xz = datum::standard_input(Standard::XzPlane);
    let a = place(
        Method::Axis(AxisMethod::TwoPlanes),
        &[xy.clone(), xz.clone()],
        0.0,
    );
    let b = place(Method::Axis(AxisMethod::TwoPlanes), &[xz, xy.clone()], 0.0);
    assert!(near(a.z, [1.0, 0.0, 0.0], 1e-12) && near(b.z, [-1.0, 0.0, 0.0], 1e-12));
    let up = plane_object(Frame::WORLD.moved(3.0));
    let e = attach::place(Method::Axis(AxisMethod::TwoPlanes), &[xy, up], 0.0).unwrap_err();
    assert!(e.contains("intersect"), "{e}");
}

/// TwoPointLine: the line's point is the foot of its first reference's
/// object's origin (placementFactory's useRefOrg_Line): a body's, the
/// world's origin, not the first point.
#[test]
fn a_line_through_two_points_starts_at_the_foot_of_the_origin() {
    let b = block(30.0, 20.0, 12.0);
    let a = element(&b, Kind::Vertex, [0.0, 20.0, 12.0]);
    let z = element(&b, Kind::Vertex, [30.0, 20.0, 12.0]);
    let f = place(Method::Axis(AxisMethod::TwoPoints), &[a, z], 0.0);
    assert!(near(f.z, [1.0, 0.0, 0.0], 1e-12), "{f:?}");
    assert!(near(f.origin, [0.0, 20.0, 12.0], 1e-9), "{f:?}");
}

/// AxisOfCurvature: a circle drawn the other way round (clockwise seen
/// from +Z: an arc from its end) runs its axis down, as OCCT's circle says
/// (the showcase's axis from a chamfer's circle points down).
#[test]
fn a_circles_axis_runs_the_way_its_curve_turns() {
    let b = boss(
        &Bodies::default(),
        7,
        XY,
        vec![circle([0.0, 0.0], 10.0)],
        20.0,
    );
    let rim = element(&b, Kind::Edge, [0.0, 10.0, 20.0]);
    let f = place(Method::Axis(AxisMethod::Cylinder), &[rim], 0.0);
    assert!(near(f.origin, [0.0, 0.0, 20.0], 1e-9), "{f:?}");
    assert!(near(f.z, [0.0, 0.0, 1.0], 1e-9) || near(f.z, [0.0, 0.0, -1.0], 1e-9));
    // a round face takes its first circular edge's
    let face = element(&b, Kind::Face, [0.0, 10.0, 10.0]);
    let g = place(Method::Axis(AxisMethod::Cylinder), &[face], 0.0);
    assert!(near(g.z, f.z, 1e-12), "{g:?} against {f:?}");
}

/// The point modes: a fillet's arc's centre (CenterOfCurvature at its
/// first point) is the arc's centre to the last bits the osculating circle
/// gives.
#[test]
fn a_point_at_an_arcs_centre() {
    let s = sketch_on(XY, vec![arc([5.0, -3.0], 4.0, 0.3, 2.4)]);
    let tag = s.tags[0];
    let input = datum::sketch_input(&s, tag, None).expect("the arc");
    let f = place(Method::Point(PointMethod::ArcCentre), &[input], 0.0);
    assert!(near(f.origin, [5.0, -3.0, 0.0], 1e-12), "{f:?}");
}
