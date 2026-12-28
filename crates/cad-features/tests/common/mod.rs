//! Builders the feature tests share: a sketch of lines, circles and arcs on
//! a plane, its wires, a body to build on, and a reader of what a feature
//! made (volume, area, box, counts). Not a test file itself.

#![allow(dead_code)]

use cad_features::{Bodies, Body, Cx, Extrude, Pick, Plane, Sketch, extrude, sketch_wires};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Kind};
use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
use cad_topo::NamedShape;

pub const XY: Plane = Plane {
    origin: [0.0; 3],
    x_axis: [1.0, 0.0, 0.0],
    y_axis: [0.0, 1.0, 0.0],
    normal: [0.0, 0.0, 1.0],
};

/// The XY plane lifted to height `z`.
pub fn at(z: f64) -> Plane {
    Plane {
        origin: [0.0, 0.0, z],
        ..XY
    }
}

/// A plane through `origin` square to `normal`, its x axis made from it.
pub fn plane_through(origin: [f64; 3], normal: [f64; 3]) -> Plane {
    let n = unit(normal);
    let helper = if n[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let x = unit(cross(helper, n));
    let y = cross(n, x);
    Plane {
        origin,
        x_axis: x,
        y_axis: y,
        normal: n,
    }
}

pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn unit(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / n, v[1] / n, v[2] / n]
}

pub type Geo = (Geometry, bool);

pub fn line(a: [f64; 2], b: [f64; 2]) -> Geo {
    (Geometry::Line { start: a, end: b }, false)
}

pub fn construction(g: Geo) -> Geo {
    (g.0, true)
}

pub fn circle(c: [f64; 2], r: f64) -> Geo {
    (
        Geometry::Circle {
            center: c,
            radius: r,
        },
        false,
    )
}

/// An arc about `c`, counter-clockwise from `a0` to `a1` radians.
pub fn arc(c: [f64; 2], r: f64, a0: f64, a1: f64) -> Geo {
    (
        Geometry::Arc {
            center: c,
            radius: r,
            start_angle: a0,
            end_angle: a1,
        },
        false,
    )
}

pub fn polygon(pts: &[[f64; 2]]) -> Vec<Geo> {
    (0..pts.len())
        .map(|i| line(pts[i], pts[(i + 1) % pts.len()]))
        .collect()
}

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<Geo> {
    polygon(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]])
}

pub fn sketch_on(plane: Plane, geos: Vec<Geo>) -> Sketch {
    let mut s = Sketch::new(plane, serde_json::json!({}));
    for (i, (g, c)) in geos.into_iter().enumerate() {
        let t = s.mint();
        s.tags.push(t);
        s.state.geometry.push(GeometryItem {
            id: GeoId(i as i32),
            geometry: g,
            construction: c,
        });
    }
    s
}

/// Its wires, named as sketch `id`'s.
pub fn wires(id: u64, s: &Sketch) -> NamedShape {
    sketch_wires(id, s)
        .expect("the sketch's wires")
        .expect("a sketch with curves")
}

/// What a feature makes: the bodies after it, its tool, what its picks found.
pub type Made = (Bodies, NamedShape, cad_features::Resolved);

/// An extrude as feature `feature`, of a sketch on `plane` (sketch id 1000
/// + `feature`), on the bodies `before`.
pub fn extrude_on(
    before: &Bodies,
    feature: u64,
    x: &Extrude,
    plane: Plane,
    geos: Vec<Geo>,
) -> Result<Made, BuildError> {
    let s = sketch_on(plane, geos);
    let w = wires(1000 + feature, &s);
    extrude(feature, x, &plane, &w, &Cx::of(before), &Cancel::new())
}

/// A block `w` x `d` x `h` at the origin, body 2 (its sketch 1, object 1).
pub fn block(w: f64, d: f64, h: f64) -> Bodies {
    let (b, _, _) = extrude_on(
        &Bodies::default(),
        2,
        &Extrude::blind(ObjectId(1), h),
        XY,
        rect(0.0, 0.0, w, d),
    )
    .expect("a block");
    b
}

/// A body added by a blind extrude of `geos` on `plane`.
pub fn boss(before: &Bodies, feature: u64, plane: Plane, geos: Vec<Geo>, length: f64) -> Bodies {
    extrude_on(
        before,
        feature,
        &Extrude::blind(ObjectId(feature), length),
        plane,
        geos,
    )
    .expect("a boss")
    .0
}

pub fn volume_of(b: &Body) -> f64 {
    b.shape.shape.mass_properties().expect("mass").volume
}

pub fn volume(b: &Bodies) -> f64 {
    b.iter().map(volume_of).sum()
}

pub fn area_of(b: &Body) -> f64 {
    b.shape.shape.mass_properties().expect("mass").area
}

/// The box of all of them.
pub fn bounds(b: &Bodies) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for body in b.iter() {
        let m = body.shape.shape.mass_properties().expect("mass");
        for k in 0..3 {
            lo[k] = lo[k].min(m.low[k]);
            hi[k] = hi[k].max(m.high[k]);
        }
    }
    (lo, hi)
}

pub fn counts(b: &Body) -> (usize, usize, usize) {
    (
        b.shape.faces.len(),
        b.shape.edges.len(),
        b.shape.vertices.len(),
    )
}

pub fn valid(b: &Bodies) -> bool {
    b.iter().all(|x| x.shape.shape.is_valid().unwrap_or(false))
}

pub fn solids(b: &Bodies) -> u32 {
    b.iter().map(|x| x.shape.shape.solids()).sum()
}

pub fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * (1.0 + a.abs().max(b.abs()))
}

pub fn near(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|k| close(a[k], b[k], tol))
}

/// Every id unique, per kind, in every body.
pub fn assert_unique(b: &Bodies) {
    for body in b.iter() {
        for kind in Kind::ALL {
            let mut ids: Vec<_> = body.shape.elements(kind).iter().map(|e| e.id).collect();
            let n = ids.len();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), n, "{kind:?} ids are unique");
        }
    }
}

/// A pick of an element of a body, found by a point on it.
pub fn pick_at(bodies: &Bodies, body: u64, kind: Kind, p: [f64; 3]) -> Pick {
    let b = bodies.get(ObjectId(body)).expect("the body");
    let hits: Vec<u32> = (1..=b.shape.elements(kind).len() as u32)
        .filter(|&i| {
            b.shape
                .shape
                .sub_shape(kind, i)
                .and_then(|s| s.distances_of(&[p]))
                .map(|d| d[0] < 1e-6)
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "one {kind:?} at {p:?} of body {body}: {hits:?}"
    );
    Pick::Element {
        target: cad_features::Target {
            body: b.id,
            reference: cad_topo::Reference::to(&b.shape, kind, hits[0]).expect("a reference"),
        },
    }
}

/// The element of `kind` of `body` at `p` as a `Target`.
pub fn target_at(bodies: &Bodies, body: u64, kind: Kind, p: [f64; 3]) -> cad_features::Target {
    match pick_at(bodies, body, kind, p) {
        Pick::Element { target } => target,
        _ => unreachable!(),
    }
}

/// Runs `f` on a thread and waits `secs` for its answer: none if it does not
/// come (the thread is left to its fate).
pub fn within<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(std::time::Duration::from_secs(secs)).ok()
}

/// A world for picks that read sketches: the bodies, and sketches by object
/// id with their wires as built.
pub struct World {
    pub bodies: Bodies,
    pub sketches: Vec<(ObjectId, Sketch, Option<NamedShape>)>,
}

impl World {
    pub fn of(bodies: Bodies) -> World {
        World {
            bodies,
            sketches: vec![],
        }
    }

    /// With a sketch (object `id`) of `geos` on `plane`; its tags are
    /// 1, 2, ... in the order of the geometry.
    pub fn with_sketch(mut self, id: u64, plane: Plane, geos: Vec<Geo>) -> World {
        let s = sketch_on(plane, geos);
        let w = sketch_wires(id, &s).expect("the sketch's wires");
        self.sketches.push((ObjectId(id), s, w));
        self
    }

    /// Runs `f` with the picks' context.
    pub fn with<R>(&self, f: impl FnOnce(&Cx<'_>) -> R) -> R {
        let sketches = self.sketches.clone();
        let wires = self.sketches.clone();
        let sk = move |id: ObjectId| {
            sketches
                .iter()
                .find(|(o, ..)| *o == id)
                .map(|(_, s, _)| s.clone())
        };
        let wi = move |id: ObjectId| {
            wires
                .iter()
                .find(|(o, ..)| *o == id)
                .and_then(|(.., w)| w.clone())
        };
        let cx = Cx::new(&self.bodies, &sk, &wi);
        f(&cx)
    }
}
