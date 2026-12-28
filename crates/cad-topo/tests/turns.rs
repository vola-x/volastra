//! Twins told by which way round they sit (`turns`): on shapes
//! of the kinds that make twins, every reference to one is put on its own
//! element or on none, the body moved, changed in size or both, and those that
//! can be told are found.

mod common;
use cad_occt::Curve3;
use cad_topo::{Kind, NamedShape, Reference, resolve};
use common::*;

const X: [f64; 3] = [1.0, 0.0, 0.0];
const Y: [f64; 3] = [0.0, 1.0, 0.0];
const Z: [f64; 3] = [0.0, 0.0, 1.0];
const UP: [f64; 3] = [0.0, 0.0, 9.0];
const ACROSS: [f64; 3] = [0.0, 10.0, 0.0];

/// Where a shape is built: everything in it scaled, then shifted.
struct At {
    scale: f64,
    shift: [f64; 3],
}

impl At {
    fn point(&self, p: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|k| p[k] * self.scale + self.shift[k])
    }

    fn prism(&self, feature: u64, curves: &[Tagged], v: [f64; 3]) -> NamedShape {
        let placed: Vec<Tagged> = curves
            .iter()
            .map(|Tagged(tag, c)| {
                let mut c = c.clone();
                c.start = self.point(c.start);
                c.end = self.point(c.end);
                c.centre = self.point(c.centre);
                c.radius *= self.scale;
                Tagged(*tag, c)
            })
            .collect();
        let sketch = sketch_as(feature + 1, &placed);
        extrude_by(feature, &sketch, v.map(|x| x * self.scale))
    }
}

fn ring(tag: u64, centre: [f64; 3], normal: [f64; 3], radius: f64) -> Tagged {
    Tagged(
        tag,
        Curve3 {
            kind: 1,
            centre,
            normal,
            x_axis: X,
            radius,
            ..Default::default()
        },
    )
}

fn loop_of(first: u64, pts: &[[f64; 3]]) -> Vec<Tagged> {
    (0..pts.len())
        .map(|i| {
            let mut t = line(first + i as u64, [0.0; 2], [1.0; 2]);
            t.1.start = pts[i];
            t.1.end = pts[(i + 1) % pts.len()];
            t
        })
        .collect()
}

fn rect(first: u64, x: [f64; 2], y: [f64; 2], z: f64) -> Vec<Tagged> {
    loop_of(
        first,
        &[
            [x[0], y[0], z],
            [x[1], y[0], z],
            [x[1], y[1], z],
            [x[0], y[1], z],
        ],
    )
}

fn bar(a: &At, length: f64) -> NamedShape {
    a.prism(10, &[ring(100, [0.0; 3], Z, 2.0)], [0.0, 0.0, length])
}

fn tube(a: &At) -> NamedShape {
    let bore = a.prism(20, &[ring(110, [0.0, 0.0, -1.0], Z, 1.0)], UP);
    cut(13, &bar(a, 4.0), &bore)
}

fn slotted(a: &At) -> NamedShape {
    let slot = a.prism(30, &rect(200, [-3.0, 3.0], [0.35, 0.85], 0.6), UP);
    cut(23, &bar(a, 1.0), &slot)
}

type Make = fn(&At) -> NamedShape;

/// Each shape, and whether every edge of its twins is told when its size
/// changes, not only where it moves.
const SHAPES: [(&str, Make, bool); 7] = [
    ("a slotted head", slotted, true),
    (
        "two slots across a head",
        |a| {
            let other = a.prism(40, &rect(300, [-0.2, 0.3], [-3.0, 3.0], 0.6), UP);
            cut(33, &slotted(a), &other)
        },
        true,
    ),
    (
        "a bar with a flat",
        |a| {
            let flat = a.prism(30, &rect(200, [-4.0, -1.5], [-4.0, 4.0], 6.0), UP);
            cut(23, &bar(a, 10.0), &flat)
        },
        true,
    ),
    (
        "a bar with two flats",
        |a| {
            let mut flats = rect(200, [1.5, 4.0], [-4.0, 4.0], 6.0);
            flats.extend(rect(210, [-4.0, -1.5], [-4.0, 4.0], 6.0));
            cut(23, &bar(a, 10.0), &a.prism(30, &flats, UP))
        },
        true,
    ),
    (
        "a window through a tube",
        |a| {
            let window = loop_of(
                200,
                &[
                    [-0.3, -5.0, 1.0],
                    [0.4, -5.0, 1.0],
                    [0.4, -5.0, 2.0],
                    [-0.3, -5.0, 2.0],
                ],
            );
            cut(23, &tube(a), &a.prism(30, &window, ACROSS))
        },
        true,
    ),
    (
        "a slot across a rounded head",
        |a| {
            let head = bar(a, 1.0);
            let rim = edge_at(&head, a.point([-2.0, 0.0, 1.0]));
            let head = round(16, &head, &[rim], 0.4 * a.scale);
            let slot = a.prism(30, &rect(200, [-3.0, 3.0], [0.35, 0.85], 0.4), UP);
            cut(23, &head, &slot)
        },
        true,
    ),
    // its rims are loops on one round face, with no way along them to tell
    (
        "a hole across a bar",
        |a| {
            let hole = a.prism(30, &[ring(200, [0.3, -5.0, 5.0], Y, 0.5)], ACROSS);
            cut(23, &bar(a, 10.0), &hole)
        },
        false,
    ),
];

#[test]
fn a_twin_is_found_as_itself_or_not_at_all() {
    for (name, make, sized) in SHAPES {
        let before = make(&At {
            scale: 1.0,
            shift: [0.0; 3],
        });
        for (scale, shift) in [
            (1.0, [5.0, -3.0, 2.0]),
            (1.3, [0.0; 3]),
            (0.7, [1.0, 2.0, 3.0]),
        ] {
            let at = At { scale, shift };
            let after = make(&at);
            let mut edges = 0;
            for kind in Kind::ALL {
                for i in 1..=before.elements(kind).len() as u32 {
                    if !before.element(kind, i).unwrap().ambiguous {
                        continue;
                    }
                    edges += (kind == Kind::Edge) as u32;
                    let r = Reference::to(&before, kind, i).unwrap();
                    let v = resolve(&r, &after);
                    let Some(j) = v.one() else {
                        let told = kind == Kind::Edge && (sized || scale == 1.0);
                        assert!(!told, "{name}, {scale} {shift:?}: {kind:?}{i} {v:?}");
                        continue;
                    };
                    let now = Reference::to(&after, kind, j).unwrap();
                    let want = at.point(r.signature.points[0]);
                    // a curve OCCT approximates has its middle near enough
                    let off = (0..3)
                        .map(|k| (now.signature.points[0][k] - want[k]).abs())
                        .fold(0.0, f64::max);
                    assert!(
                        off < 0.01,
                        "{name}, {scale} {shift:?}: {kind:?}{i} at {kind:?}{j}, {off} off"
                    );
                }
            }
            assert!(edges > 0, "{name} has no twins");
        }
    }
}
