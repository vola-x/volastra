//! A sketch on a face is placed as FreeCAD's attacher places it (`FlatFace`, `Attacher.cpp` placementFactory's legacy
//! orientation), here by the rule itself, written out once in this file and
//! tried on faces generated in every orientation, size and distance from
//! the origin the engine can be asked about:
//!
//! - the normal out of the face;
//! - the origin the world's origin dropped on the face's plane;
//! - the x axis the one the legacy rule picks: for the world axis the
//!   normal is nearest (the first of equals), +Y or -Y for X, -X or +X for
//!   Y, +X for Z, then made square to the normal;
//! - the y axis the normal crossed with x (a right-handed frame).
//!
//! Prisms of random polygons (vertical faces at every angle), a chamfer
//! (a face tilted about two axes), a pocket's floor, a fillet's flat
//! neighbour, a face reversed, a mirrored body's, tiny and huge, near and
//! far; ties between axes; and the sketch's own coordinates mapped back to
//! the world by its placement.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_gcs::corpus::Rng;
use common::sketching::*;
use common::*;
use serde_json::{Value, json};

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

/// FreeCAD's legacy FlatFace frame of a plane through `p` with outward
/// normal `n`: (origin, x, y, normal), and the candidates for x where the
/// normal is a tie between two axes.
fn legacy(n: V3, p: V3) -> (V3, V3, V3, Vec<V3>) {
    let origin = scaled(n, dot(n, p));
    let c = [n[0].abs(), n[1].abs(), n[2].abs()];
    // std::max_element: the first of the largest
    let pos = if c[0] >= c[1] && c[0] >= c[2] {
        0
    } else if c[1] >= c[2] {
        1
    } else {
        2
    };
    let hint = |pos: usize| match pos {
        0 => scaled([0.0, 1.0, 0.0], n[0].signum()),
        1 => scaled([1.0, 0.0, 0.0], -n[1].signum()),
        _ => [1.0, 0.0, 0.0],
    };
    let square = |h: V3| unit(minus(h, scaled(n, dot(h, n))));
    let x = square(hint(pos));
    let ties: Vec<V3> = (0..3)
        .filter(|&k| (c[k] - c[pos]).abs() < 1e-12)
        .map(|k| square(hint(k)))
        .collect();
    (origin, x, cross(n, x), ties)
}

fn close3(a: V3, b: V3, tol: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

/// A sketch opened on `face` (aborted again): its placement.
fn frame_on(e: &mut Engine, doc: DocId, face: &str) -> (V3, V3, V3, V3) {
    let made = open_on_face(e, doc, face);
    abort(e, doc);
    let p = &made["placement"];
    (
        v3(&p["origin"]),
        v3(&p["x_axis"]),
        v3(&p["y_axis"]),
        v3(&p["normal"]),
    )
}

/// The placement is the legacy frame of the face, to `tol`.
fn check(frame: (V3, V3, V3, V3), n: V3, p: V3, tol: f64, tag: &str) {
    let (o, x, y, nn) = frame;
    let (eo, ex, ey, ties) = legacy(n, p);
    assert!(close3(nn, n, 1e-9), "{tag}: normal {nn:?} for {n:?}");
    assert!(close3(o, eo, tol), "{tag}: origin {o:?} for {eo:?}");
    // a frame: unit axes square to each other, right-handed
    assert!(
        (dot(x, x) - 1.0).abs() < 1e-9 && (dot(y, y) - 1.0).abs() < 1e-9,
        "{tag}"
    );
    assert!(dot(x, y).abs() < 1e-9 && dot(x, nn).abs() < 1e-9, "{tag}");
    assert!(close3(cross(x, y), nn, 1e-9), "{tag}: not right-handed");
    // the world's origin is the sketch's (0, 0)
    assert!(close3(o, scaled(nn, dot(nn, p)), tol), "{tag}");
    if ties.len() > 1 {
        assert!(
            ties.iter().any(|t| close3(x, *t, 1e-9)),
            "{tag}: x {x:?} not one of {ties:?}"
        );
    } else {
        assert!(close3(x, ex, 1e-9), "{tag}: x {x:?} for {ex:?}");
        assert!(close3(y, ey, 1e-9), "{tag}: y {y:?} for {ey:?}");
    }
}

/// A prism of a convex polygon (counter-clockwise) at a place, extruded:
/// the engine, the polygon's points, and the prism's height.
fn prism(e: &mut Engine, doc: DocId, pts: &[[f64; 2]], height: f64) -> String {
    let sketch = name_of(&open_on_plane(e, doc, "XY"));
    apply(e, doc, &sketch, "Outline", json!(outline(pts)));
    close(e, doc);
    extrude(e, doc, &sketch, height)
}

/// A random convex polygon of `k` corners about (cx, cy), radius `r`.
fn polygon(rng: &mut Rng, k: usize, cx: f64, cy: f64, r: f64) -> Vec<[f64; 2]> {
    let mut angles: Vec<f64> = (0..k)
        .map(|_| rng.range(0.0, std::f64::consts::TAU))
        .collect();
    angles.sort_by(f64::total_cmp);
    // no two corners nearly together: a polygon, not a sliver
    for i in 1..angles.len() {
        if angles[i] - angles[i - 1] < 0.35 {
            angles[i] = angles[i - 1] + 0.35;
        }
    }
    angles
        .into_iter()
        .map(|a| [cx + r * a.cos(), cy + r * a.sin()])
        .collect()
}

/// Every face of prisms of every shape, size and place: the top, the
/// bottom and each side.
#[test]
fn a_sketch_on_any_face_of_a_generated_prism_is_placed_by_the_legacy_rule() {
    let mut rng = Rng::new(2024);
    let mut faces = 0;
    for (case, (scale, far)) in [
        (1e-3, 0.0),
        (1.0, 0.0),
        (40.0, 0.0),
        (40.0, 1e3),
        (1e3, -5e3),
        (1e5, 0.0),
        (2.0, 1e5),
        (7.0, -1e4),
    ]
    .into_iter()
    .cycle()
    .take(24)
    .enumerate()
    {
        let mut e = Engine::new(0);
        let doc = part(&mut e, "Prisms");
        let k = 3 + rng.pick(7);
        let pts = polygon(&mut rng, k, far, -far * 0.6, scale);
        let height = scale * rng.range(0.3, 2.0);
        prism(&mut e, doc, &pts, height);
        let tol = 1e-9 * (1.0 + scale.max(far.abs()));
        // the top and the bottom
        let (cx, cy) = pts.iter().fold((0.0, 0.0), |a, p| {
            (a.0 + p[0] / k as f64, a.1 + p[1] / k as f64)
        });
        for (n, z) in [([0.0, 0.0, 1.0], height), ([0.0, 0.0, -1.0], 0.0)] {
            let p = [cx, cy, z];
            let face = face_at(&e, doc, p, n);
            check(
                frame_on(&mut e, doc, &face),
                n,
                p,
                tol,
                &format!("case {case} {n:?}"),
            );
            faces += 1;
        }
        // each side: the outward normal of the edge (counter-clockwise)
        for i in 0..k {
            let (a, b) = (pts[i], pts[(i + 1) % k]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let n = unit([d[1], -d[0], 0.0]);
            let p = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 0.5 * height];
            let face = face_at(&e, doc, p, n);
            check(
                frame_on(&mut e, doc, &face),
                n,
                p,
                tol,
                &format!("case {case} side {i}"),
            );
            faces += 1;
        }
    }
    assert!(faces > 150, "{faces}");
}

/// A face tilted about two axes: a chamfered corner edge of a box, at
/// several sizes; a sketch on it takes the legacy frame of its normal.
#[test]
fn a_chamfers_face_tilted_about_two_axes_is_placed_by_the_legacy_rule() {
    for (w, h, d, size) in [
        (30.0, 20.0, 10.0, 3.0),
        (1e-2, 1e-2, 1e-2, 1e-3),
        (4e3, 3e3, 2e3, 400.0),
    ] {
        let mut e = Engine::new(0);
        let doc = part(&mut e, "Chamfer");
        prism(&mut e, doc, &[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], d);
        // the edge along y at x = w, z = d: a face tilted about y
        let edge = edge_along(&e, doc, [w, 0.0, d], [w, h, d]);
        let r = call(
            &mut e,
            "feature.create",
            json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"size": size}, "options": {"type": "chamfer"}}}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{r}");
        // its face: normal (1, 0, 1)/sqrt 2, through (w - size/2, h/2, d - size/2)
        let n = unit([1.0, 0.0, 1.0]);
        let p = [w - size / 2.0, h / 2.0, d - size / 2.0];
        let face = face_by_place(&e, doc, p);
        let tol = 1e-9 * (1.0 + w);
        check(
            frame_on(&mut e, doc, &face),
            n,
            p,
            tol,
            &format!("chamfer {w}"),
        );
        // a vertical edge chamfered too: a face turned about z, the two
        // chamfers' faces both tilted
        let corner = edge_at(&e, doc, w, 0.0);
        let r = call(
            &mut e,
            "feature.create",
            json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": corner}]}, "params": {"size": size}, "options": {"type": "chamfer"}}}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{r}");
        let n = unit([1.0, -1.0, 0.0]);
        let p = [w - size / 2.0, size / 2.0, d / 2.0];
        let face = face_by_place(&e, doc, p);
        check(
            frame_on(&mut e, doc, &face),
            n,
            p,
            tol,
            &format!("vertical chamfer {w}"),
        );
        // a tie between X and Y: either of the two
        assert_eq!(legacy(n, p).3.len(), 2);
    }
}

/// The edge of the part between two points, by its number.
fn edge_along(e: &Engine, doc: DocId, a: V3, b: V3) -> String {
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut n = 0;
    for body in bodies.iter() {
        for (k, info) in body.shape.topology.edges.iter().enumerate() {
            let (s, t) = (info.start, info.end);
            let same = |p: V3, q: V3| close3(p, q, 1e-7);
            if (same(s, a) && same(t, b)) || (same(s, b) && same(t, a)) {
                return format!("Edge{}", n + k + 1);
            }
        }
        n += body.shape.edges.len();
    }
    panic!("no edge from {a:?} to {b:?}")
}

/// A pocket's floor (a cut), a face reversed (the bottom), a fillet's flat
/// neighbour: each placed by the rule, and the sketch's (0, 0) the world's
/// origin dropped on the face.
#[test]
fn a_cuts_floor_a_reversed_face_and_a_fillets_neighbour_are_placed_by_the_legacy_rule() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Floors");
    let base = rectangle(&mut e, doc, 5.0, 5.0, 40.0, 30.0);
    let pad = extrude(&mut e, doc, &base, 12.0);
    // a pocket 4 deep from the top
    let top = face_at(&e, doc, [25.0, 20.0, 12.0], [0.0, 0.0, 1.0]);
    let pocket = name_of(&open_on_face(&mut e, doc, &top));
    apply(
        &mut e,
        doc,
        &pocket,
        "Outline",
        json!(outline(&[
            [10.0, 10.0],
            [20.0, 10.0],
            [20.0, 18.0],
            [10.0, 18.0]
        ])),
    );
    close(&mut e, doc);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": pocket}]}, "params": {"distance": -4.0}, "options": {"end": "blind", "operation": "cut"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    // the pocket's floor: z = 8, normal up (out of the material); its walls
    // face into the pocket
    let face = face_at(&e, doc, [15.0, 14.0, 8.0], [0.0, 0.0, 1.0]);
    check(
        frame_on(&mut e, doc, &face),
        [0.0, 0.0, 1.0],
        [15.0, 14.0, 8.0],
        1e-9,
        "the pocket's floor",
    );
    let wall = face_at(&e, doc, [20.0, 14.0, 10.0], [-1.0, 0.0, 0.0]);
    check(
        frame_on(&mut e, doc, &wall),
        [-1.0, 0.0, 0.0],
        [20.0, 14.0, 10.0],
        1e-9,
        "the pocket's wall",
    );
    // the bottom: reversed
    let bottom = face_at(&e, doc, [25.0, 20.0, 0.0], [0.0, 0.0, -1.0]);
    let f = frame_on(&mut e, doc, &bottom);
    check(f, [0.0, 0.0, -1.0], [25.0, 20.0, 0.0], 1e-9, "the bottom");
    assert!(close3(f.1, [1.0, 0.0, 0.0], 1e-9) && close3(f.2, [0.0, -1.0, 0.0], 1e-9));
    // a fillet on a vertical edge: the flat neighbours are placed as before
    let r = fillet(&mut e, doc, 5.0, 5.0, 4.0);
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let side = face_at(&e, doc, [25.0, 5.0, 6.0], [0.0, -1.0, 0.0]);
    check(
        frame_on(&mut e, doc, &side),
        [0.0, -1.0, 0.0],
        [25.0, 5.0, 6.0],
        1e-9,
        "the fillet's neighbour",
    );
    let _ = pad;
}

/// A mirrored body is a left-handed shape: its faces are placed as a
/// right-handed body's are, the normal out of the material.
#[test]
fn a_mirrored_bodys_faces_are_placed_with_their_normals_out_of_the_material() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Mirror");
    let base = rectangle(&mut e, doc, 5.0, 3.0, 10.0, 6.0);
    let pad = extrude(&mut e, doc, &base, 4.0);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": pad}], "plane": [{"object": "YZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    // the image: x from -15 to -5. Its faces are found by place, any way
    // their normal reads, and the sketch's frame must still be the legacy
    // frame of the outward normal
    for (p, n) in [
        ([-10.0, 6.0, 4.0], [0.0, 0.0, 1.0]),
        ([-10.0, 6.0, 0.0], [0.0, 0.0, -1.0]),
        ([-5.0, 6.0, 2.0], [1.0, 0.0, 0.0]),
        ([-15.0, 6.0, 2.0], [-1.0, 0.0, 0.0]),
        ([-10.0, 3.0, 2.0], [0.0, -1.0, 0.0]),
        ([-10.0, 9.0, 2.0], [0.0, 1.0, 0.0]),
    ] {
        let face = face_by_place(&e, doc, p);
        check(
            frame_on(&mut e, doc, &face),
            n,
            p,
            1e-9,
            &format!("mirrored {n:?}"),
        );
    }
}

/// The part's flat face through `p`, found by place alone.
fn face_by_place(e: &Engine, doc: DocId, p: V3) -> String {
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut n = 0;
    for body in bodies.iter() {
        for (k, f) in body.shape.topology.faces.iter().enumerate() {
            if f.surface != 0 {
                continue;
            }
            let on = dot(minus(p, f.location), f.direction).abs() < 1e-6;
            let inside = (0..3).all(|i| p[i] >= f.low[i] - 1e-6 && p[i] <= f.high[i] + 1e-6);
            if on && inside {
                return format!("Face{}", n + k + 1);
            }
        }
        n += body.shape.faces.len();
    }
    panic!("no face through {p:?}")
}

/// The sketch's coordinates map to the world by its placement: a point
/// drawn at (u, v) is at origin + u x + v y, on the face's plane, and a
/// profile drawn there extrudes into a solid whose base is on the face.
#[test]
fn a_profile_drawn_on_a_tilted_face_stands_on_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Stand");
    let tri = rectangle(&mut e, doc, 0.0, 0.0, 1.0, 1.0);
    let _ = tri;
    // an octagon: faces at 45 degrees, ties between X and Y
    let oct = [
        [30.0, -6.0],
        [34.0, -10.0],
        [40.0, -10.0],
        [44.0, -6.0],
        [44.0, 0.0],
        [40.0, 4.0],
        [34.0, 4.0],
        [30.0, 0.0],
    ];
    prism(&mut e, doc, &oct, 4.0);
    let n = unit([1.0, 1.0, 0.0]);
    let p = [42.0, 2.0, 2.0];
    let face = face_at(&e, doc, p, n);
    let sketch = name_of(&open_on_face(&mut e, doc, &face));
    apply(
        &mut e,
        doc,
        &sketch,
        "Square",
        json!(outline(&[
            [-1.0, -1.0],
            [1.0, -1.0],
            [1.0, 1.0],
            [-1.0, 1.0]
        ])),
    );
    let pl = placement(&mut e, doc, &sketch);
    close(&mut e, doc);
    let (o, x, y) = (v3(&pl["origin"]), v3(&pl["x_axis"]), v3(&pl["y_axis"]));
    let at_uv = |u: f64, v: f64| {
        [
            o[0] + u * x[0] + v * y[0],
            o[1] + u * x[1] + v * y[1],
            o[2] + u * x[2] + v * y[2],
        ]
    };
    // every corner is on the face's plane
    for (u, v) in [(-1.0, -1.0), (1.0, 1.0)] {
        let w = at_uv(u, v);
        assert!(dot(minus(w, p), n).abs() < 1e-9, "{w:?} off the plane");
    }
    // extruded out of the face: the solid stands outside the octagon
    let boss = extrude(&mut e, doc, &sketch, 3.0);
    let b = bounds(&mut e, doc, &boss, "result");
    let far = at_uv(0.0, 0.0);
    let top = [
        far[0] + 3.0 * n[0],
        far[1] + 3.0 * n[1],
        far[2] + 3.0 * n[2],
    ];
    for i in 0..3 {
        assert!(
            b[0][i] <= top[i].min(far[i]) + 1.0 + 1e-6
                && b[1][i] >= top[i].max(far[i]) - 1.0 - 1e-6,
            "axis {i}: {b:?} for {far:?} {top:?}"
        );
    }
    let _: Option<Value> = None;
}

/// Every flat face of a solid reads outward, whatever made it: a point a
/// hair out along its normal is outside the solid and a hair in is inside.
/// (What reads `FaceInfo.direction` as "out of the material" is the
/// naming's signature of a plane, a face picked as a plane, a direction,
/// an end; a sketch's own frame is placed from the face, not from it.)
#[test]
fn every_flat_face_of_a_solid_reads_outward_whatever_made_it() {
    use cad_occt::State;
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Outward");
    let base = rectangle(&mut e, doc, 5.0, 3.0, 10.0, 6.0);
    let pad = extrude(&mut e, doc, &base, 4.0);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": pad}], "plane": [{"object": "YZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let edge = edge_along(&e, doc, [5.0, 3.0, 4.0], [15.0, 3.0, 4.0]);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"size": 1.0}, "options": {"type": "chamfer"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let bodies = e.docs[&doc].bodies_at_bar().expect("bodies");
    let mut wrong = vec![];
    for b in bodies.iter() {
        for (k, f) in b.shape.topology.faces.iter().enumerate() {
            if f.surface != 0 {
                continue;
            }
            let hair = 1e-3;
            let at = |sign: f64| {
                [
                    f.centre[0] + sign * hair * f.direction[0],
                    f.centre[1] + sign * hair * f.direction[1],
                    f.centre[2] + sign * hair * f.direction[2],
                ]
            };
            let out = b.shape.shape.classify(at(1.0), 1e-7).unwrap();
            let inside = b.shape.shape.classify(at(-1.0), 1e-7).unwrap();
            if out != State::Out || inside != State::In {
                wrong.push(format!(
                    "face {} of body {}: {:?} {:?}",
                    k + 1,
                    b.id.0,
                    out,
                    inside
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
