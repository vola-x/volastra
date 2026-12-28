//! Profiles in closed form: extrudes and revolves of some of a sketch's regions, of a
//! body's face (a mirror image's too), drafted extrudes,
//! ends offset from a flat, round, spherical or hollow face, mirrors, and
//! chamfers by a distance and an angle. Here the volumes are worked out by hand.

mod common;

use common::*;
use serde_json::{Value, json};
use std::f64::consts::PI;

/// The area two circles of radius r a distance d apart share.
fn lens(r: f64, d: f64) -> f64 {
    2.0 * r * r * (d / (2.0 * r)).acos() - d / 2.0 * (4.0 * r * r - d * d).sqrt()
}

/// The area of a circle's segment cut off by a chord h from the centre.
fn segment(r: f64, h: f64) -> f64 {
    r * r * (h / r).acos() - h * (r * r - h * h).sqrt()
}

/// Gauss-Legendre nodes and weights on [-1, 1] by Newton's iteration.
fn gauss(n: usize) -> Vec<(f64, f64)> {
    (0..n)
        .map(|i| {
            let mut x = (PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
            for _ in 0..100 {
                let (mut p0, mut p1) = (1.0, x);
                for k in 2..=n {
                    let kk = k as f64;
                    let p2 = ((2.0 * kk - 1.0) * x * p1 - (kk - 1.0) * p0) / kk;
                    p0 = p1;
                    p1 = p2;
                }
                let dp = n as f64 * (x * p1 - p0) / (x * x - 1.0);
                let dx = p1 / dp;
                x -= dx;
                if dx.abs() < 1e-15 {
                    break;
                }
            }
            let (mut p0, mut p1) = (1.0, x);
            for k in 2..=n {
                let kk = k as f64;
                let p2 = ((2.0 * kk - 1.0) * x * p1 - (kk - 1.0) * p0) / kk;
                p0 = p1;
                p1 = p2;
            }
            let dp = n as f64 * (x * p1 - p0) / (x * x - 1.0);
            (x, 2.0 / ((1.0 - x * x) * dp * dp))
        })
        .collect()
}

/// The integral of f over the square [a, b] x [a, b].
fn integrate2(a: f64, b: f64, f: impl Fn(f64, f64) -> f64) -> f64 {
    let g = gauss(24);
    let (h, m) = ((b - a) / 2.0, (b + a) / 2.0);
    let mut s = 0.0;
    for (x, wx) in &g {
        for (y, wy) in &g {
            s += wx * wy * f(m + h * x, m + h * y);
        }
    }
    s * h * h
}

fn circles3() -> Vec<Value> {
    vec![
        circle(1, [0.0, 0.0], 10.0),
        circle(2, [12.0, 0.0], 10.0),
        circle(3, [6.0, 10.0], 10.0),
    ]
}

const SPOTS: [(&str, [f64; 2]); 7] = [
    ("a", [-6.0, -2.0]),
    ("b", [18.0, -2.0]),
    ("c", [6.0, 18.0]),
    ("ab", [6.0, -6.0]),
    ("ac", [-1.0, 8.0]),
    ("bc", [13.0, 8.0]),
    ("abc", [6.0, 3.0]),
];

fn regions_of(picked: &[[f64; 2]], length: f64) -> Vec<Value> {
    vec![
        sketch("s1", circles3(), xy()),
        json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": length}, "regions": picked}),
    ]
}

/// The seven regions of three circles: extruded alone each has a volume, and
/// all seven together (which the engine joins into one solid) is their sum;
/// the lens of two is the lens formula; and what two circles share and a
/// third keeps back add up by inclusion and exclusion.
#[test]
fn the_regions_of_three_circles_add_up_to_what_all_of_them_make() {
    let mut sum = 0.0;
    for (name, p) in SPOTS {
        let b = built(regions_of(&[p], 5.0)).bodies();
        assert!(valid(&b), "{name}");
        sum += volume(&b);
    }
    let all: Vec<[f64; 2]> = SPOTS.iter().map(|(_, p)| *p).collect();
    let b = built(regions_of(&all, 5.0)).bodies();
    assert_eq!(solids(&b), 1, "regions that meet make one solid");
    assert!(valid(&b));
    assert_close("all seven", volume(&b), sum, 1e-9);
    // the lens of the first two circles with the third's part taken off: lens - (a, b, c all three)
    let ab = volume(&built(regions_of(&[SPOTS[3].1], 5.0)).bodies());
    let abc = volume(&built(regions_of(&[SPOTS[6].1], 5.0)).bodies());
    assert_close("a and b without c", ab + abc, 5.0 * lens(10.0, 12.0), 1e-6);
    // inclusion and exclusion over the three: the union is the three discs less the three lenses plus the middle
    let l = |d: f64| lens(10.0, d);
    let d_ac = 6f64.hypot(10.0);
    let union = 3.0 * PI * 100.0 - l(12.0) - l(d_ac) - l(d_ac) + abc / 5.0;
    assert_close("the union", volume(&b) / 5.0, union, 1e-6);
    // a region picked twice, and by two points of it, is one region; the order does not matter
    let once = volume(&built(regions_of(&[SPOTS[0].1, SPOTS[2].1], 5.0)).bodies());
    let twice = volume(
        &built(regions_of(
            &[SPOTS[2].1, SPOTS[0].1, [-6.5, -2.5], SPOTS[0].1],
            5.0,
        ))
        .bodies(),
    );
    assert_close("picked twice", once, twice, 1e-12);
}

/// Areas bounded by lines and arcs: the cap a chord cuts off a circle, what is
/// left of it, the half disc, the corner piece of three chords; the rings of
/// four nested squares; a circle tangent inside another; construction
/// geometry splits nothing and a point a thousandth in from a line is in.
#[test]
fn regions_bounded_by_lines_and_arcs_have_the_areas_geometry_gives() {
    let one = |curves: Vec<Value>, at: [f64; 2], length: f64| {
        let f = vec![
            sketch("s1", curves, xy()),
            json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": length}, "regions": [at]}),
        ];
        volume(&built(f).bodies())
    };
    let chord = vec![
        circle(1, [0.0, 0.0], 10.0),
        line(2, [-12.0, 6.0], [12.0, 6.0]),
    ];
    assert_close(
        "the cap",
        one(chord.clone(), [0.0, 8.0], 4.0),
        4.0 * segment(10.0, 6.0),
        1e-9,
    );
    assert_close(
        "the rest",
        one(chord, [0.0, 0.0], 4.0),
        4.0 * (PI * 100.0 - segment(10.0, 6.0)),
        1e-9,
    );
    let half = vec![
        json!({"tag": 1, "arc": [[0, 0], 10, 270, 450]}),
        line(2, [0.0, 10.0], [0.0, -10.0]),
    ];
    assert_close(
        "a half disc",
        one(half, [4.0, 0.0], 4.0),
        4.0 * PI * 50.0,
        1e-9,
    );
    // nested squares 40, 32, 24, 16 across: the rings and the heart
    let nest = [
        rect(1, 0.0, 0.0, 40.0, 40.0),
        rect(11, 4.0, 4.0, 32.0, 32.0),
        rect(21, 8.0, 8.0, 24.0, 24.0),
        rect(31, 12.0, 12.0, 16.0, 16.0),
    ]
    .concat();
    for (at, area) in [
        ([2.0, 2.0], 1600.0 - 1024.0),
        ([6.0, 6.0], 1024.0 - 576.0),
        ([10.0, 10.0], 576.0 - 256.0),
        ([20.0, 20.0], 256.0),
    ] {
        assert_close("a ring", one(nest.clone(), at, 3.0), 3.0 * area, 1e-9);
    }
    // a circle tangent inside another
    let inner = vec![circle(1, [0.0, 0.0], 10.0), circle(2, [5.0, 0.0], 5.0)];
    assert_close(
        "the disc",
        one(inner.clone(), [5.0, 0.0], 4.0),
        4.0 * PI * 25.0,
        1e-9,
    );
    assert_close(
        "the crescent",
        one(inner, [-5.0, 0.0], 4.0),
        4.0 * PI * 75.0,
        1e-9,
    );
    // construction geometry splits nothing; a point a thousandth in
    let diagonal = [
        rect(1, 0.0, 0.0, 20.0, 10.0),
        vec![json!({"tag": 9, "line": [[0, 0], [20, 10]], "construction": true})],
    ]
    .concat();
    assert_close("construction", one(diagonal, [15.0, 3.0], 4.0), 800.0, 1e-9);
    assert_close(
        "a thousandth in",
        one(rect(1, 0.0, 0.0, 20.0, 10.0), [0.001, 5.0], 4.0),
        800.0,
        1e-9,
    );
    // a point on no region is refused in a sentence
    let why = refused(vec![
        sketch("s1", rect(1, 0.0, 0.0, 20.0, 10.0), xy()),
        json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": 4}, "regions": [[50.0, 50.0]]}),
    ]);
    assert!(why.contains("no longer closed"), "{why}");
}

/// A region revolved: the lens of two circles 8 apart beside the axis turns
/// into a solid of volume 2 pi (its centre's distance) times its area; a crescent
/// likewise by its own centroid, which the sum of lens and both crescents gives
/// back as the two discs' turn.
#[test]
fn a_regions_turn_is_pappus_of_its_area_and_centroid() {
    let two = vec![circle(1, [20.0, 0.0], 6.0), circle(2, [28.0, 0.0], 6.0)];
    let turn = |at: [f64; 2], angle: f64| {
        let f = vec![
            sketch("s1", two.clone(), xy()),
            json!({"id": "r1", "type": "revolve", "profile": "s1", "regions": [at], "op": "add",
                   "axis": {"point": [0, 0, 0], "direction": [0, 1, 0]}, "angle": angle}),
        ];
        built(f).bodies()
    };
    // the lens is symmetric about x = 24
    let b = turn([24.0, 0.0], 360.0);
    assert!(valid(&b));
    assert_close(
        "the lens",
        volume(&b),
        2.0 * PI * 24.0 * lens(6.0, 8.0),
        1e-6,
    );
    let quarter = turn([24.0, 0.0], 90.0);
    assert_close("a quarter of it", volume(&quarter), 0.25 * volume(&b), 1e-9);
    // the two crescents and the lens turned are the two discs turned, less the lens counted twice
    let left = volume(&turn([16.0, 0.0], 360.0));
    let right = volume(&turn([32.0, 0.0], 360.0));
    let discs = 2.0 * PI * 20.0 * PI * 36.0 + 2.0 * PI * 28.0 * PI * 36.0;
    assert_close("the sum", left + right + 2.0 * volume(&b), discs, 1e-6);
}

fn block_and(extra: Vec<Value>) -> Vec<Value> {
    [block(20.0, 10.0, 5.0), extra].concat()
}

fn mirror_apart(plane_x: f64) -> Value {
    json!({"id": "m1", "type": "mirror", "plane": {"origin": [plane_x, 0, 0], "normal": [1, 0, 0]}, "merge": false})
}

/// A flat face of a body as the profile of an extrude: every side of a block
/// a prism of its area; and faces whose plane's frame is left-handed (a mirror image's faces, a
/// chamfer's, a revolved body's base): here the boss stands out on every one, the volume worked out.
#[test]
fn a_faces_boss_stands_out_of_it_even_on_a_plane_with_a_left_handed_frame() {
    let face = |at: [f64; 3], length: f64, op: &str| json!({"id": "e2", "type": "extrude", "face": at, "op": op, "end": {"blind": length}});
    // a plain block: top 20 x 10, front 20 x 5, left 10 x 5, bottom
    for (at, area, out) in [
        ([10.0, 5.0, 5.0], 200.0, [0.0, 0.0, 1.0]),
        ([10.0, 5.0, 0.0], 200.0, [0.0, 0.0, -1.0]),
        ([10.0, 0.0, 2.5], 100.0, [0.0, -1.0, 0.0]),
        ([10.0, 10.0, 2.5], 100.0, [0.0, 1.0, 0.0]),
        ([0.0, 5.0, 2.5], 50.0, [-1.0, 0.0, 0.0]),
        ([20.0, 5.0, 2.5], 50.0, [1.0, 0.0, 0.0]),
    ] {
        let b = built(block_and(vec![face(at, 3.0, "add")])).bodies();
        assert_close(&format!("{at:?}"), volume(&b), 1000.0 + 3.0 * area, 1e-9);
        let (lo, hi) = bounds(&b);
        let reach: f64 = (0..3)
            .map(|k| {
                if out[k] > 0.0 {
                    hi[k]
                } else if out[k] < 0.0 {
                    -lo[k]
                } else {
                    0.0
                }
            })
            .sum();
        let base: f64 = (0..3)
            .map(|k| {
                if out[k] > 0.0 {
                    [20.0, 10.0, 5.0][k]
                } else {
                    0.0
                }
            })
            .sum();
        assert_close(&format!("{at:?} reaches out"), reach, base + 3.0, 1e-9);
    }
    // a mirror image across x = -5: a block 20 x 10 x 5 at x -30..-10; its top, bottom, side and a cut
    let image = |extra: Value| built(block_and(vec![mirror_apart(-5.0), extra])).bodies();
    let b = image(face([-20.0, 5.0, 5.0], 3.0, "add"));
    assert_close("an image's top", volume(&b), 2000.0 + 600.0, 1e-9);
    assert_eq!(b.len(), 2, "the boss merged into the image");
    let b = image(face([-20.0, 5.0, 0.0], 3.0, "add"));
    assert_close("an image's bottom", volume(&b), 2000.0 + 600.0, 1e-9);
    let b = image(face([-30.0, 5.0, 2.5], 4.0, "add"));
    assert_close("an image's far side", volume(&b), 2000.0 + 4.0 * 50.0, 1e-9);
    let b = image(face([-20.0, 5.0, 5.0], -2.0, "cut"));
    assert_close("an image's top cut", volume(&b), 2000.0 - 400.0, 1e-9);
    let b = image(face([-20.0, 5.0, 5.0], 3.0, "new"));
    assert_eq!(b.len(), 3);
    assert_close("a body of its own", volume(&b), 2000.0 + 600.0, 1e-9);
    let (lo, hi) = bounds(&cad_features::Bodies(vec![b.0[2].clone()]));
    assert!(
        (lo[2] - 5.0).abs() < 1e-9 && (hi[2] - 8.0).abs() < 1e-9,
        "stands on the image's top: {lo:?} {hi:?}"
    );
    // a body mirrored about z = -2: its image below, its flat faces facing out of it now
    let below = built(block_and(vec![
        json!({"id": "m1", "type": "mirror", "plane": {"origin": [0, 0, -2], "normal": [0, 0, 1]}, "merge": false}),
        face([10.0, 5.0, -9.0], 3.0, "add"),
    ]))
    .bodies();
    assert_close("below", volume(&below), 2000.0 + 600.0, 1e-9);
    // about a slanted plane through (40, 0, 0): the image's top is the reflected top
    let slanted = built(block_and(vec![
        json!({"id": "m1", "type": "mirror", "plane": {"origin": [40, 0, 0], "normal": [1, 1, 0]}, "merge": false}),
        face([35.0, 30.0, 5.0], 3.0, "add"),
    ]))
    .bodies();
    assert_close("slanted", volume(&slanted), 2000.0 + 600.0, 1e-9);
    // a revolved body's base: a disc of radius 20, 3 more below it
    let shaft = vec![
        sketch(
            "s1",
            poly(
                1,
                &[
                    [0.0, 0.0],
                    [20.0, 0.0],
                    [20.0, 10.0],
                    [12.0, 10.0],
                    [12.0, 20.0],
                    [0.0, 20.0],
                ],
            ),
            xy(),
        ),
        json!({"id": "r1", "type": "revolve", "profile": "s1", "op": "add", "axis": {"point": [0, 0, 0], "direction": [0, 1, 0]}, "angle": 360}),
        face([10.0, 0.0, 0.0], 3.0, "add"),
    ];
    assert_close(
        "a base",
        volume(&built(shaft).bodies()),
        PI * (400.0 * 10.0 + 144.0 * 10.0) + 3.0 * PI * 400.0,
        1e-9,
    );
    // a chamfered top: four edges 1 chamfered, its front chamfer face a trapezoid 20 and 18 by sqrt 2
    let chamfered = vec![
        json!({"id": "c1", "type": "chamfer", "edges": [[10.0, 0.0, 5.0], [20.0, 5.0, 5.0], [10.0, 10.0, 5.0], [0.0, 5.0, 5.0]], "size": 1}),
        face([10.0, 0.5, 4.5], 3.0, "add"),
    ];
    let b = built(block_and(chamfered)).bodies();
    assert_close(
        "a chamfer's face",
        volume(&b),
        1000.0 - (60.0 - 34.0 + 8.0 / 3.0) + 3.0 * 19.0 * 2f64.sqrt(),
        1e-9,
    );
}

/// Part 2 of the drafted extrudes: a ruled loft through the profile and its
/// offset, so a section at height t is the profile offset by t tan a. For
/// similar sections (a square, a triangle, a pentagon, a circle) the volume
/// is the frustum's; a ring is its outer frustum less its inner one, whose hole
/// widens; an L is the integral of its offset area A - P d + 4 d^2.
#[test]
fn a_drafted_extrudes_volume_is_the_integral_of_its_offset_sections() {
    let frustum = |a0: f64, a1: f64, l: f64| l / 3.0 * (a0 + a1 + (a0 * a1).sqrt());
    for (angle, length) in [
        (0.1, 6.0),
        (1.0, 6.0),
        (15.0, 6.0),
        (30.0, 6.0),
        (44.0, 4.9),
        (44.99, 4.99),
    ] {
        let d = length * f64::to_radians(angle).tan();
        // a square 10 across, in
        let f = vec![
            sketch("s1", rect(1, 0.0, 0.0, 10.0, 10.0), xy()),
            json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": length}, "draft": {"angle": angle}}),
        ];
        let b = built(f).bodies();
        assert!(valid(&b), "{angle}");
        assert_close(
            &format!("square {angle}"),
            volume(&b),
            frustum(100.0, (10.0 - 2.0 * d).powi(2), length),
            1e-9,
        );
        // out
        let f = vec![
            sketch("s1", rect(1, 0.0, 0.0, 10.0, 10.0), xy()),
            json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": length}, "draft": {"angle": angle, "outward": true}}),
        ];
        assert_close(
            &format!("square out {angle}"),
            volume(&built(f).bodies()),
            frustum(100.0, (10.0 + 2.0 * d).powi(2), length),
            1e-9,
        );
        // a circle of radius 5
        let f = vec![
            sketch("s1", vec![circle(1, [0.0, 0.0], 5.0)], xy()),
            json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": length}, "draft": {"angle": angle}}),
        ];
        let r = 5.0 - d;
        if r > 0.0 {
            assert_close(
                &format!("circle {angle}"),
                volume(&built(f).bodies()),
                PI * length / 3.0 * (25.0 + 5.0 * r + r * r),
                1e-9,
            );
        }
    }
    // a regular polygon is similar to its offset: area scales by ((rho - d) / rho)^2
    for (name, n, circum) in [
        ("triangle", 3, 7.0f64),
        ("pentagon", 5, 10.0),
        ("hexagon", 6, 8.0),
    ] {
        let pts: Vec<[f64; 2]> = (0..n)
            .map(|k| {
                [
                    circum * (PI * (0.5 + 2.0 * f64::from(k) / f64::from(n))).cos(),
                    circum * (PI * (0.5 + 2.0 * f64::from(k) / f64::from(n))).sin(),
                ]
            })
            .collect();
        let area = 0.5 * f64::from(n) * circum * circum * (2.0 * PI / f64::from(n)).sin();
        let rho = circum * (PI / f64::from(n)).cos();
        let (angle, length) = (7.0, 3.0);
        let d = length * f64::to_radians(angle).tan();
        let f = vec![
            sketch("s1", poly(1, &pts), xy()),
            json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": length}, "draft": {"angle": angle}}),
        ];
        assert_close(
            name,
            volume(&built(f).bodies()),
            frustum(area, area * ((rho - d) / rho).powi(2), length),
            1e-9,
        );
    }
    // a ring 10 and 6 across the rim: in 8 degrees over 4: the outside shrinks, the hole widens
    let d = 4.0 * 8f64.to_radians().tan();
    let f = vec![
        sketch(
            "s1",
            vec![circle(1, [0.0, 0.0], 10.0), circle(2, [0.0, 0.0], 6.0)],
            xy(),
        ),
        json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": 4}, "draft": {"angle": 8}}),
    ];
    let cone = |r0: f64, r1: f64| PI * 4.0 / 3.0 * (r0 * r0 + r0 * r1 + r1 * r1);
    assert_close(
        "a ring",
        volume(&built(f).bodies()),
        cone(10.0, 10.0 - d) - cone(6.0, 6.0 + d),
        1e-9,
    );
    // an L: A = 20 x 20 less 14 x 14 = 204, P = 80, five convex corners and one reflex: A(d) = A - P d + 4 d^2
    let l = poly(
        1,
        &[
            [0.0, 0.0],
            [20.0, 0.0],
            [20.0, 6.0],
            [6.0, 6.0],
            [6.0, 20.0],
            [0.0, 20.0],
        ],
    );
    let area = 20.0 * 20.0 - 14.0 * 14.0;
    let perimeter = 80.0;
    for (angle, length, out) in [(15.0, 2.5, false), (10.0, 4.0, true)] {
        let k = f64::to_radians(angle).tan();
        let sign = if out { -1.0 } else { 1.0 };
        let section = |t: f64| {
            let d = sign * k * t;
            area - perimeter * d + 4.0 * d * d
        };
        // Simpson's rule is exact on a quadratic
        let want = length / 6.0 * (section(0.0) + 4.0 * section(length / 2.0) + section(length));
        let f = vec![
            sketch("s1", l.clone(), xy()),
            json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": length}, "draft": {"angle": angle, "outward": out}}),
        ];
        assert_close(
            &format!("an L {angle} out {out}"),
            volume(&built(f).bodies()),
            want,
            1e-9,
        );
    }
    // a mid-plane extrude drafted: two halves, each its own frustum from the middle out
    let f = vec![
        sketch("s1", rect(1, 0.0, 0.0, 10.0, 10.0), xy()),
        json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"mid": 8}, "draft": {"angle": 10}}),
    ];
    let d = 4.0 * 10f64.to_radians().tan();
    assert_close(
        "mid plane",
        volume(&built(f).bodies()),
        2.0 * frustum(100.0, (10.0 - 2.0 * d).powi(2), 4.0),
        1e-9,
    );
    // a hole that closes up, and a draft that closes the profile before the end, are refused in words
    let ring = vec![
        sketch(
            "s1",
            vec![circle(1, [0.0, 0.0], 10.0), circle(2, [0.0, 0.0], 6.0)],
            xy(),
        ),
        json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": 12}, "draft": {"angle": 30, "outward": true}}),
    ];
    assert!(refused(ring).contains("too steep for this profile"));
    let tip = vec![
        sketch("s1", rect(1, 0.0, 0.0, 10.0, 10.0), xy()),
        json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": 6}, "draft": {"angle": 45}}),
    ];
    assert!(refused(tip).contains("too steep for this profile"));
}

/// An extrude ending Offset From Surface at a flat face: the profile's prism up
/// to the face moved, 24 x (15 -/+ d) for a 6 x 4 profile 15 below; a slanted
/// face: the prism up to the slanted plane moved square to itself; the sweep
/// is exact to a hair of the whole way, and the whole way is refused.
#[test]
fn an_end_offset_from_a_flat_face_is_the_face_moved_and_the_prism_cut_by_it() {
    let stacked = |end: Value, sk: Value| {
        let mut f = block_and(vec![
            sketch("s2", rect(20, 0.0, 0.0, 20.0, 10.0), at(20.0)),
            extrude_new("e2", "s2", 5.0),
        ]);
        f.push(sk);
        f.push(json!({"id": "e3", "type": "extrude", "profile": "s3", "op": "new", "end": end}));
        built(f).bodies()
    };
    let profile = || sketch("s3", rect(30, 5.0, 2.0, 6.0, 4.0), at(5.0));
    let boss = |b: &cad_features::Bodies| b.0[2].shape.shape.mass_properties().unwrap().volume;
    for d in [0.0, 0.001, 1.0, 7.5, 14.998] {
        let b = stacked(
            json!({"offset_from_face": [10.0, 5.0, 20.0], "offset": d}),
            profile(),
        );
        assert!(valid(&b));
        assert_close(&format!("short by {d}"), boss(&b), 24.0 * (15.0 - d), 1e-9);
    }
    for d in [0.001, 1.0, 5.0] {
        let b = stacked(
            json!({"offset_from_face": [10.0, 5.0, 20.0], "offset": d, "past": true}),
            profile(),
        );
        assert_close(&format!("past by {d}"), boss(&b), 24.0 * (15.0 + d), 1e-9);
    }
    // a slanted underside: z = 20 + 0.2 x, the profile 4 x 4 at x 2..6, y 2..6; short by d square to the slant
    let wedge = |end: Value| {
        let xz = json!({"origin": [0, 0, 0], "x": [1, 0, 0], "normal": [0, -1, 0]});
        let mut f = block_and(vec![
            sketch(
                "s2",
                poly(1, &[[0.0, 20.0], [20.0, 24.0], [20.0, 30.0], [0.0, 30.0]]),
                xz,
            ),
            json!({"id": "e2", "type": "extrude", "profile": "s2", "op": "new", "end": {"blind": -10}}),
            sketch("s3", rect(30, 2.0, 2.0, 4.0, 4.0), at(5.0)),
        ]);
        f.push(json!({"id": "e3", "type": "extrude", "profile": "s3", "op": "new", "end": end}));
        built(f).bodies()
    };
    for (d, past) in [
        (0.0, false),
        (1.0, false),
        (5.0, false),
        (1.0, true),
        (3.0, true),
    ] {
        let mut end = json!({"offset_from_face": [10.0, 5.0, 22.0], "offset": d});
        if past {
            end["past"] = json!(true);
        }
        let b = wedge(end);
        let s = (1.04f64).sqrt();
        let drop = if past { -d * s } else { d * s };
        assert_close(
            &format!("slanted {d} past {past}"),
            boss(&b),
            4.0 * (63.2 - 4.0 * drop),
            1e-9,
        );
    }
    // all the way and a thousandth short of it
    let why = refused({
        let mut f = block_and(vec![
            sketch("s2", rect(20, 0.0, 0.0, 20.0, 10.0), at(20.0)),
            extrude_new("e2", "s2", 5.0),
            profile(),
        ]);
        f.push(json!({"id": "e3", "type": "extrude", "profile": "s3", "op": "new", "end": {"offset_from_face": [10.0, 5.0, 20.0], "offset": 15.0}}));
        f
    });
    assert!(
        why.contains("is behind the profile") || why.contains("nothing would be left"),
        "{why}"
    );
}

/// Ends offset from a round face: a cylinder above a profile below it, a
/// sphere above, short and past it. The end is the face moved square to
/// itself, so the cylinder's radius 10 + d and the sphere's: the volume is
/// the integral over the profile of the height up to it.
#[test]
fn an_end_offset_from_a_cylinder_or_a_sphere_is_the_face_offset_and_integrated() {
    let cyl = || {
        vec![
            sketch(
                "s0",
                vec![circle(1, [0.0, 0.0], 10.0)],
                json!({"origin": [0, -10, 0], "x": [1, 0, 0], "normal": [0, 1, 0]}),
            ),
            json!({"id": "e1", "type": "extrude", "profile": "s0", "op": "add", "end": {"blind": 20}}),
            sketch("s3", rect(30, -2.0, -2.0, 4.0, 4.0), at(-30.0)),
        ]
    };
    let boss = |f: Vec<Value>| volume(&cad_features::Bodies(vec![built(f).bodies().0[1].clone()]));
    // up to x = +-2 under a cylinder of radius R about the y axis at z = 0: the height is 30 - sqrt(R^2 - x^2)
    let under_cylinder =
        |r: f64| 4.0 * (120.0 - (2.0 * (r * r - 4.0).sqrt() + r * r * (2.0 / r).asin()));
    for (d, past) in [
        (0.001, false),
        (5.0, false),
        (19.99, false),
        (0.001, true),
        (5.0, true),
    ] {
        let mut f = cyl();
        let mut end = json!({"offset_from_face": [0.0, 0.0, -10.0], "offset": d});
        if past {
            end["past"] = json!(true);
        }
        f.push(json!({"id": "e3", "type": "extrude", "profile": "s3", "op": "new", "end": end}));
        let r = if past { 10.0 - d } else { 10.0 + d };
        assert_close(
            &format!("cylinder {d} past {past}"),
            boss(f),
            under_cylinder(r),
            1e-6,
        );
    }
    // a sphere of radius 10 about the origin: the height is 30 - sqrt(R^2 - x^2 - y^2)
    let sphere = vec![
        sketch(
            "s1",
            vec![
                json!({"tag": 1, "arc": [[0, 0], 10, 270, 450]}),
                line(2, [0.0, 10.0], [0.0, -10.0]),
            ],
            xy(),
        ),
        json!({"id": "r1", "type": "revolve", "profile": "s1", "op": "add", "axis": {"point": [0, 0, 0], "direction": [0, 1, 0]}, "angle": 360}),
        sketch("s3", rect(30, -2.0, -2.0, 4.0, 4.0), at(-30.0)),
    ];
    for (d, past) in [
        (1.0, false),
        (5.0, false),
        (19.99, false),
        (1.0, true),
        (5.0, true),
    ] {
        let mut f = sphere.clone();
        let mut end = json!({"offset_from_face": [0.0, 0.0, -10.0], "offset": d});
        if past {
            end["past"] = json!(true);
        }
        f.push(json!({"id": "e3", "type": "extrude", "profile": "s3", "op": "new", "end": end}));
        let r: f64 = if past { 10.0 - d } else { 10.0 + d };
        let want = integrate2(-2.0, 2.0, |x, y| 30.0 - (r * r - x * x - y * y).sqrt());
        assert_close(&format!("sphere {d} past {past}"), boss(f), want, 1e-9);
    }
}

/// What the app wants, a hair of a measure: the same
/// from inside a tube. The wall of a bore of radius 10, a 4 x 4 profile in
/// it sweeping toward it: short by d the end is the cylinder of radius 10 - d,
/// past it 10 + d; the volume is 4 times the integral of the distance to it.
#[test]
fn an_end_offset_from_a_bores_wall_is_the_wall_moved_and_integrated() {
    let tube = vec![
        sketch(
            "s0",
            vec![circle(1, [0.0, 0.0], 20.0), circle(2, [0.0, 0.0], 10.0)],
            xy(),
        ),
        extrude("e1", "s0", 30.0),
        sketch(
            "s3",
            rect(30, -2.0, 13.0, 4.0, 4.0),
            json!({"origin": [0, 0, 0], "x": [0, 1, 0], "normal": [1, 0, 0]}),
        ),
    ];
    for (d, past) in [(1.0, false), (5.0, false), (1.0, true), (5.0, true)] {
        let mut f = tube.clone();
        let mut end = json!({"offset_from_face": [10.0, 0.0, 15.0], "offset": d});
        if past {
            end["past"] = json!(true);
        }
        f.push(json!({"id": "e3", "type": "extrude", "profile": "s3", "op": "new", "end": end}));
        let r: f64 = if past { 10.0 + d } else { 10.0 - d };
        let want = 4.0 * (2.0 * (r * r - 4.0).sqrt() + r * r * (2.0 / r).asin());
        let b = built(f).bodies();
        assert_close(
            &format!("bore {d} past {past}"),
            b.0[1].shape.shape.mass_properties().unwrap().volume,
            want,
            1e-6,
        );
    }
}

fn reflect(c: [f64; 3], origin: [f64; 3], normal: [f64; 3]) -> [f64; 3] {
    let n2 = normal.iter().map(|x| x * x).sum::<f64>();
    let d: f64 = (0..3).map(|k| (c[k] - origin[k]) * normal[k]).sum::<f64>() / n2;
    [
        c[0] - 2.0 * d * normal[0],
        c[1] - 2.0 * d * normal[1],
        c[2] - 2.0 * d * normal[2],
    ]
}

/// A mirror's image lands at the reflection of the body about the plane, however
/// the plane is tilted and whatever its normal's length, with the same
/// volume; the faces of the image face out of it; an
/// image that touches its body merges into it (and not otherwise).
#[test]
fn a_mirrors_image_is_the_reflection_with_faces_that_face_out() {
    for (origin, normal) in [
        ([-5.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([0.0, 0.0, -3.0], [0.0, 0.0, 1.0]),
        ([40.0, 0.0, 0.0], [1.0, 1.0, 0.0]),
        ([-5.0, -5.0, -5.0], [1.0, 2.0, 3.0]),
        ([30.0, 0.0, 0.0], [3.0, 0.0, 0.0]),
        ([30.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
        ([1000.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
    ] {
        let f = block_and(vec![
            json!({"id": "m1", "type": "mirror", "plane": {"origin": origin, "normal": normal}, "merge": false}),
        ]);
        let b = built(f).bodies();
        assert_eq!(b.len(), 2, "{origin:?} {normal:?}");
        assert!(valid(&b));
        assert_close(
            "volume",
            volume(&cad_features::Bodies(vec![b.0[1].clone()])),
            1000.0,
            1e-9,
        );
        let want = reflect(centre(&b, 0), origin, normal);
        let got = centre(&b, 1);
        assert!(
            (0..3).all(|k| (got[k] - want[k]).abs() < 1e-8 * (1.0 + want[k].abs())),
            "{origin:?} {normal:?}: {got:?} for {want:?}"
        );
        // every flat face of the image faces out of it
        let image = &b.0[1].shape;
        for f in &image.topology.faces {
            if f.surface != 0 {
                continue;
            }
            let out: f64 = (0..3)
                .map(|k| f.direction[k] * (f.centre[k] - got[k]))
                .sum();
            assert!(
                out > 1.0,
                "{origin:?} {normal:?}: a face reads {:?} at {:?}",
                f.direction,
                f.centre
            );
        }
    }
    // touching along a whole face: merged, twice the volume; apart: not
    let merged = built(block_and(vec![
        json!({"id": "m1", "type": "mirror", "plane": {"origin": [0, 0, 0], "normal": [1, 0, 0]}}),
    ]))
    .bodies();
    assert_eq!(merged.len(), 1);
    assert_close("merged", volume(&merged), 2000.0, 1e-9);
    assert_eq!(merged.0[0].shape.faces.len(), 6, "a block 40 long");
    let apart = built(block_and(vec![
        json!({"id": "m1", "type": "mirror", "plane": {"origin": [-5, 0, 0], "normal": [1, 0, 0]}}),
    ]))
    .bodies();
    assert_eq!(apart.len(), 2);
}

/// A chamfer by a distance and an angle takes the prism of a right triangle
/// whose legs are the distance along the edge's first face and that times the
/// angle's tangent along the other: half the product times the edge. From a
/// hundredth of a degree to 89.9, and the 20 long top edge of a block.
#[test]
fn a_chamfer_by_a_distance_and_an_angle_takes_half_the_legs_times_the_edge() {
    for (size, angle) in [
        (4.0, 0.01),
        (4.0, 0.1),
        (4.0, 1.0),
        (4.0, 5.0),
        (4.0, 15.0),
        (3.0, 30.0),
        (2.0, 45.0),
        (1.0, 60.0),
        (0.5, 75.0),
        (0.2, 85.0),
        (0.05, 89.0),
        (0.005, 89.9),
    ] {
        let f = block_and(vec![
            json!({"id": "c1", "type": "chamfer", "edges": [[10.0, 0.0, 5.0]], "size": size, "angle": angle}),
        ]);
        let b = built(f).bodies();
        assert!(valid(&b), "{size} at {angle}");
        let k = f64::to_radians(angle).tan();
        // the first face is the top or the front: the legs are (size, size k) either way round
        assert_close(
            &format!("{size} at {angle}"),
            volume(&b),
            1000.0 - 0.5 * size * size * k * 20.0,
            1e-9,
        );
    }
    // an inner corner's edge and a vertical one
    let ell = vec![
        sketch(
            "s1",
            poly(
                1,
                &[
                    [0.0, 0.0],
                    [20.0, 0.0],
                    [20.0, 5.0],
                    [10.0, 5.0],
                    [10.0, 10.0],
                    [0.0, 10.0],
                ],
            ),
            xy(),
        ),
        extrude("e1", "s1", 6.0),
    ];
    let area = 20.0 * 5.0 + 10.0 * 5.0;
    let mut f = ell.clone();
    f.push(json!({"id": "c1", "type": "chamfer", "edges": [[10.0, 5.0, 3.0]], "size": 1.5, "angle": 30}));
    let k = 30f64.to_radians().tan();
    assert_close(
        "an inner corner adds the prism",
        volume(&built(f).bodies()),
        area * 6.0 + 0.5 * 1.5 * 1.5 * k * 6.0,
        1e-9,
    );
    let mut f = block(20.0, 10.0, 5.0);
    f.push(
        json!({"id": "c1", "type": "chamfer", "edges": [[20.0, 0.0, 2.5]], "size": 2, "angle": 30}),
    );
    let k = 30f64.to_radians().tan();
    assert_close(
        "a vertical edge",
        volume(&built(f).bodies()),
        1000.0 - 0.5 * 4.0 * k * 5.0,
        1e-9,
    );
    // the rim of a boss, a circular edge square to a wall: Pappus on the triangle, either leg on the top
    let boss = vec![
        sketch("s1", vec![circle(1, [0.0, 0.0], 5.0)], xy()),
        extrude("e1", "s1", 10.0),
    ];
    for (size, angle) in [(1.0, 20.0), (1.0, 70.0), (0.5, 45.0)] {
        let mut f = boss.clone();
        f.push(json!({"id": "c1", "type": "chamfer", "edges": [[0.0, 5.0, 10.0]], "size": size, "angle": angle}));
        let v = volume(&built(f).bodies());
        let k = f64::to_radians(angle).tan();
        // the triangle: legs a (radial, on the top) and b (down the wall); it removes 2 pi (R - a/3) a b / 2
        let removed = |a: f64, b: f64| 2.0 * PI * (5.0 - a / 3.0) * 0.5 * a * b;
        let (top_first, wall_first) = (removed(size, size * k), removed(size * k, size));
        let got = PI * 25.0 * 10.0 - v;
        assert!(
            (got - top_first).abs() < 1e-9 * 800.0 || (got - wall_first).abs() < 1e-9 * 800.0,
            "{size} at {angle}: removed {got}, either {top_first} or {wall_first}"
        );
    }
    // a bevel past the other face, or an angle that is none, is refused in a sentence
    let mut f = block(20.0, 10.0, 5.0);
    f.push(json!({"id": "c1", "type": "chamfer", "edges": [[10.0, 0.0, 5.0]], "size": 4.0, "angle": 80}));
    assert!(refused(f).contains("does not fit"));
    for angle in [90.0, 95.0, 0.0, -10.0] {
        let mut f = block(20.0, 10.0, 5.0);
        f.push(json!({"id": "c1", "type": "chamfer", "edges": [[10.0, 0.0, 5.0]], "size": 1.0, "angle": angle}));
        let why = refused(f);
        assert!(why.len() > 12, "{angle}: {why}");
    }
}

/// What the plate (20 x 10 x 5) is left with when `curves` are cut from it by
/// a blind extrude from the sketch at height `z`, `length` along the normal
/// (down is negative), or why it did not build.
fn plate_cut(curves: &[Value], z: f64, end: Value, reversed: bool) -> Result<f64, String> {
    use cad_baselines::script::Scripted;
    let mut features = block(20.0, 10.0, 5.0);
    features.push(sketch("s2", curves.to_vec(), at(z)));
    let mut cut = json!({"id": "e2", "type": "extrude", "profile": "s2", "op": "cut", "end": end});
    if reversed {
        cut["reversed"] = json!(true);
    }
    features.push(cut);
    let list = specs(features);
    let mut part = Scripted::new();
    part.apply(&list)?;
    if let Some(why) = list.iter().find_map(|f| part.failure(f.id())) {
        return Err(why);
    }
    Ok(volume(&part.bodies()))
}

/// Where curves cross, the sketch's regions are split and a cut by all of
/// them takes the union of what the curves enclose, whatever the cut's ends:
/// flush with both faces of the plate, flush at one and past the other, past
/// both, through all. Two circles (r 3, 4 apart) and two squares (6 x 6, the
/// second 4 across and 1 up) are cut, and the plate is left with its volume
/// less the depth times the union's area (the engine
/// refuses some of these as invalid or as not touching the model and builds
/// the rest taking one curve's worth).
#[test]
fn a_cut_by_curves_that_cross_takes_their_union_whatever_its_ends() {
    let circles = vec![circle(1, [7.0, 5.0], 3.0), circle(2, [11.0, 5.0], 3.0)];
    let mut squares = rect(1, 3.0, 2.0, 6.0, 6.0);
    squares.extend(rect(11, 7.0, 3.0, 6.0, 6.0));
    let shapes = [
        ("two circles", circles, 2.0 * PI * 9.0 - lens(3.0, 4.0)),
        // 36 + 36 less the 2 x 5 they share
        ("two squares", squares, 62.0),
    ];
    let mut wrong = vec![];
    for (name, curves, area) in &shapes {
        let ends = [
            ("flush with both faces", 5.0, json!({"blind": -5.0}), false),
            (
                "flush at the bottom, past the top",
                7.0,
                json!({"blind": -7.0}),
                false,
            ),
            ("past both faces", 7.0, json!({"blind": -9.0}), false),
            ("past the bottom", 5.0, json!({"blind": -6.0}), false),
            ("through all", 5.0, json!({"through": true}), true),
        ];
        for (how, z, end, reversed) in ends {
            let want = 1000.0 - 5.0 * area;
            match plate_cut(curves, z, end, reversed) {
                Ok(v) if close(v, want, 1e-6) => {}
                Ok(v) => wrong.push(format!(
                    "{name} {how}: left {v}, the union's cut leaves {want}"
                )),
                Err(why) => wrong.push(format!("{name} {how}: refused, {why}")),
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// An extrude of a sketch whose curves cross, no region picked, is the union
/// of what they enclose, one solid, or is refused saying the profile crosses
/// itself; two circles (r 5, 6 apart) give a union of 2 x 25 pi less their
/// lens, and the squares' (6 x 6, crossing) 62 (the
/// circles come out as two overlapping discs, the lens counted twice, and the
/// squares as a shell of no volume that says it is valid).
#[test]
fn an_extrude_of_curves_that_cross_is_their_union() {
    use cad_baselines::script::Scripted;
    let mut squares = rect(1, 3.0, 2.0, 6.0, 6.0);
    squares.extend(rect(11, 7.0, 3.0, 6.0, 6.0));
    let shapes = [
        (
            "two circles",
            vec![circle(1, [0.0, 0.0], 5.0), circle(2, [6.0, 0.0], 5.0)],
            2.0 * PI * 25.0 - lens(5.0, 6.0),
        ),
        ("two squares", squares, 62.0),
    ];
    let mut wrong = vec![];
    for (name, curves, area) in shapes {
        let list = specs(vec![sketch("s1", curves, xy()), extrude("e1", "s1", 4.0)]);
        let mut part = Scripted::new();
        part.apply(&list).expect("the script applies");
        match list.iter().find_map(|f| part.failure(f.id())) {
            // a refusal that says why is the other right answer
            Some(why) if why.len() > 12 => {}
            Some(why) => wrong.push(format!("{name}: refused without a sentence: {why}")),
            None => {
                let b = part.bodies();
                let (v, n) = (volume(&b), solids(&b));
                if !close(v, 4.0 * area, 1e-6) || n != 1 {
                    wrong.push(format!(
                        "{name}: {n} solids of volume {v}, the union's is {}",
                        4.0 * area
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A profile 4 wide and 12 long, a disc of r 10 and 2 thick above it: the
/// sweep from z = -30 ends on the disc's cylinder carried on along its axis
/// (the face's surface taken whole), so what is built is the
/// prism cut by a cylinder of radius r: `12 (120 - integral of sqrt(r^2 -
/// x^2) over -2..2)` with r = 10 at the face, 13 for an end 3 short of it and
/// 7 for one 3 past (the widths from 12 up to 600 alike).
#[test]
fn an_end_on_a_cylinder_narrower_than_the_profile_carries_the_cylinder_on() {
    let across = |r: f64| 2.0 * (r * r - 4.0).sqrt() + r * r * (2.0 / r).asin();
    let prism = |r: f64, width: f64| width * (120.0 - across(r));
    let disc = |features: &mut Vec<Value>, half: f64| {
        features.push(sketch(
            "s0",
            vec![circle(1, [0.0, 0.0], 10.0)],
            json!({"origin": [0.0, -1.0, 0.0], "x": [1.0, 0.0, 0.0], "normal": [0.0, 1.0, 0.0]}),
        ));
        features.push(extrude("e1", "s0", 2.0));
        features.push(sketch(
            "s3",
            rect(30, -2.0, -half, 4.0, 2.0 * half),
            at(-30.0),
        ));
    };
    for half in [6.0, 20.0, 300.0] {
        for (how, end, r) in [
            (
                "up to the face",
                json!({"up_to_face": [0.0, 0.0, -10.0]}),
                10.0,
            ),
            (
                "3 short of it",
                json!({"offset_from_face": [0.0, 0.0, -10.0], "offset": 3.0}),
                13.0,
            ),
            (
                "3 past it",
                json!({"offset_from_face": [0.0, 0.0, -10.0], "offset": 3.0, "past": true}),
                7.0,
            ),
        ] {
            let mut features = vec![];
            disc(&mut features, half);
            features.push(
                json!({"id": "e3", "type": "extrude", "profile": "s3", "op": "new", "end": end}),
            );
            let part = built(features);
            let bodies = part.bodies();
            let made = bodies.iter().last().expect("the new body");
            let v = made.shape.shape.mass_properties().unwrap().volume;
            assert_close(
                &format!("{how}, {} across", 2.0 * half),
                v,
                prism(r, 2.0 * half),
                1e-6,
            );
        }
    }
}
