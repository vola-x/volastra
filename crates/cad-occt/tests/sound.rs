//! The check every boolean and slice is held to before it answers
//! (`cpp/sound.cpp`), on generated shapes.
//!
//! What it must refuse: a piece left open, a face turned inside out, a piece
//! or a thin slab of one lost, pieces that overlap. And what it must take
//! though it looks like that: solids sewn from faces a little apart, whose
//! tolerances close the gaps (a skin sewn from surfaces is one), sliced,
//! sliced thin and far from the origin; freeform cut by freeform; bodies that
//! only touch; cuts flush with a face. The first check judged closing and
//! volumes by integrating over the faces, each solid about its own middle,
//! to a part in a million, and refused every sewn solid here from 0.002 mm
//! gaps: it found a hole in every gap. Weighed about one point, a sewn box's
//! pieces make it up to rounding; a sewn freeform box's need each volume's
//! own doubt as well, what its faces leave open coming to thousands of mm3.

use cad_occt::geom::Surface;
use cad_occt::surfaces::{pieces_fault, slice};
use cad_occt::{
    Boolean, Cancel, Curve3, Shape, boolean, fills, make_faces, prism, sketch_wires, solids::moved,
};

fn line(a: [f64; 2], b: [f64; 2]) -> Curve3 {
    Curve3 {
        kind: 0,
        start: [a[0], a[1], 0.0],
        end: [b[0], b[1], 0.0],
        ..Default::default()
    }
}

/// A block `w` x `h` x `d` with its corner at the origin.
fn block(w: f64, h: f64, d: f64) -> Shape {
    let (wires, _) = sketch_wires(&[
        line([0.0, 0.0], [w, 0.0]),
        line([w, 0.0], [w, h]),
        line([w, h], [0.0, h]),
        line([0.0, h], [0.0, 0.0]),
    ])
    .unwrap();
    let faces = make_faces(&wires).unwrap();
    prism(&faces.shape, [0.0, 0.0, d], &Cancel::new())
        .unwrap()
        .shape
}

fn shifted(s: &Shape, by: [f64; 3]) -> Shape {
    moved(
        s,
        [
            1.0, 0.0, 0.0, by[0], 0.0, 1.0, 0.0, by[1], 0.0, 0.0, 1.0, by[2],
        ],
    )
    .unwrap()
}

fn volume(s: &Shape) -> f64 {
    s.weigh().unwrap().volume
}

/// A cube `l` on a side about the origin, sewn from six square faces each
/// `gap` short of its edges, the gaps closed by the sewing's tolerance: a
/// valid solid, as a skin sewn from surfaces is.
fn sewn_cube(l: f64, gap: f64) -> Shape {
    let h = l / 2.0;
    let faces: Vec<Shape> = [
        ([h, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([-h, 0.0, 0.0], [-1.0, 0.0, 0.0]),
        ([0.0, h, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, -h, 0.0], [0.0, -1.0, 0.0]),
        ([0.0, 0.0, h], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, -h], [0.0, 0.0, -1.0]),
    ]
    .into_iter()
    .map(|(o, n)| Shape::plane_face(o, n, h - gap).unwrap())
    .collect();
    let refs: Vec<&Shape> = faces.iter().collect();
    let shell = fills::sew(&refs, (4.0 * gap).max(1e-6), &Cancel::new())
        .unwrap()
        .shape;
    let solid = fills::closed_solids(&shell).unwrap().shape;
    assert_eq!(solid.solids(), 1, "gap {gap}: sewn into one solid");
    solid
}

/// A plane across everything here, through `at`, square to `normal`.
fn plane(at: [f64; 3], normal: [f64; 3]) -> Shape {
    Shape::plane_face(at, normal, 50_000.0).unwrap()
}

/// `base` sliced by `tool`: its pieces, each refused piece said.
fn sliced(base: &Shape, tool: &Shape) -> Vec<Shape> {
    let made = slice(base, &[tool], false, false, &Cancel::new()).unwrap_or_else(|e| panic!("{e}"));
    made.shape.children().unwrap()
}

/// `solid` as BRep text, with its shell's faces changed by `edit` (each a
/// face's "+N" or "-N" and its location): a broken solid, as OCCT can make
/// one, to hold the check to.
fn with_shell_edited(solid: &Shape, edit: impl Fn(&mut Vec<[String; 2]>)) -> Shape {
    let text = solid.to_brep_text().unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.trim() == "Sh")
        .expect("a shell");
    // a blank line and its flags, then its faces up to "*"
    let first = at
        + lines[at..]
            .iter()
            .position(|l| l.starts_with(['+', '-']))
            .expect("its faces");
    let mut last = first;
    let mut words: Vec<&str> = vec![];
    loop {
        words.extend(lines[last].split_whitespace());
        if lines[last].contains('*') {
            break;
        }
        last += 1;
    }
    let words: Vec<&str> = words.into_iter().filter(|w| *w != "*").collect();
    let mut faces: Vec<[String; 2]> = words
        .chunks(2)
        .map(|p| [p[0].to_string(), p[1].to_string()])
        .collect();
    edit(&mut faces);
    let mut out: Vec<String> = lines[..first].iter().map(|l| l.to_string()).collect();
    let listed: Vec<String> = faces.iter().map(|[f, l]| format!("{f} {l}")).collect();
    out.push(format!("{} *", listed.join(" ")));
    out.extend(lines[last + 1..].iter().map(|l| l.to_string()));
    Shape::from_brep_text(&(out.join("\n") + "\n")).unwrap()
}

/// A B-spline face through `poles` (`nu` rows of `nv`), cubic both ways.
fn spline_face(poles: Vec<[f64; 3]>, nu: usize, nv: usize) -> Shape {
    let clamped = |n: usize| {
        let spans = n - 3;
        let knots: Vec<f64> = (0..=spans).map(|i| i as f64 / spans as f64).collect();
        let mut m = vec![1u32; spans + 1];
        m[0] = 4;
        m[spans] = 4;
        (knots, m)
    };
    let (u_knots, u_multiplicities) = clamped(nu);
    let (v_knots, v_multiplicities) = clamped(nv);
    Surface::BSpline {
        u_degree: 3,
        v_degree: 3,
        u_count: nu as u32,
        v_count: nv as u32,
        poles,
        weights: vec![],
        u_knots,
        v_knots,
        u_multiplicities,
        v_multiplicities,
        u_periodic: false,
        v_periodic: false,
    }
    .to_occt()
    .unwrap()
    .face([0.0, 1.0, 0.0, 1.0])
    .unwrap()
}

/// A box `l` on a side about the origin, sewn from six B-spline faces each
/// bulging out by `bulge` in its middle, their edges short of the box's by
/// `gap` give or take three fifths, a different way on each face: a skin sewn
/// from surfaces, valid, its tolerances closing gaps that wander.
fn sewn_freeform(l: f64, gap: f64, bulge: f64) -> Shape {
    let (h, n) = (l / 2.0, 9);
    let mut faces = vec![];
    let sides = [
        (0, 1.0),
        (0, -1.0),
        (1, 1.0),
        (1, -1.0),
        (2, 1.0),
        (2, -1.0),
    ];
    for (f, (axis, sign)) in sides.into_iter().enumerate() {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let short = |x: f64| gap * (1.0 + 0.6 * (7.0 * x + f as f64).sin());
        let mut poles = vec![];
        for i in 0..n {
            for j in 0..n {
                let (s, t) = (i as f64 / (n - 1) as f64, j as f64 / (n - 1) as f64);
                let (x, y) = (l * s - h, l * t - h);
                let mut p = [0.0; 3];
                p[a] = x - if i == 0 || i == n - 1 {
                    short(t) * x.signum()
                } else {
                    0.0
                };
                p[b] = y - if j == 0 || j == n - 1 {
                    short(s) * y.signum()
                } else {
                    0.0
                };
                let pi = std::f64::consts::PI;
                p[axis] = sign * (h + bulge * (pi * s).sin() * (pi * t).sin());
                poles.push(p);
            }
        }
        faces.push(spline_face(poles, n, n));
    }
    let refs: Vec<&Shape> = faces.iter().collect();
    let shell = fills::sew(&refs, 5.0 * gap, &Cancel::new()).unwrap().shape;
    let solid = fills::closed_solids(&shell).unwrap().shape;
    assert_eq!(solid.solids(), 1, "gap {gap}: sewn into one solid");
    solid
}

/// The `k`th of a dozen planes across `sewn_freeform`'s box, each at its own
/// slant.
fn across(k: usize) -> Shape {
    let x = -480.0 + 80.0 * k as f64 + 40.37;
    let n = [1.0, 0.3 * (k as f64).sin(), 0.2 * (1.7 * k as f64).cos()];
    plane([x, 13.0, -7.0], n)
}

// ---- what it must refuse

/// A piece with one of its faces gone: its neighbours' edges are used once.
#[test]
fn a_piece_left_open_is_refused() {
    let cube = block(400.0, 300.0, 200.0);
    let p = sliced(&cube, &plane([150.0, 0.0, 0.0], [1.0, 0.0, 0.0]));
    assert_eq!(pieces_fault(&cube, &[&p[0], &p[1]]).unwrap(), None);
    let open = with_shell_edited(&p[0], |faces| {
        faces.remove(0);
    });
    assert_eq!(
        pieces_fault(&cube, &[&open, &p[1]]).unwrap().as_deref(),
        Some("a piece's faces do not close")
    );
}

/// A piece with one face turned the wrong way: every face is there, and its
/// edges are used the same way twice.
#[test]
fn a_piece_with_a_face_turned_inside_out_is_refused() {
    let cube = block(400.0, 300.0, 200.0);
    let p = sliced(&cube, &plane([150.0, 0.0, 0.0], [1.0, 0.0, 0.0]));
    let turned = with_shell_edited(&p[1], |faces| {
        let f = &mut faces[0][0];
        *f = match f.strip_prefix('+') {
            Some(n) => format!("-{n}"),
            None => format!("+{}", &f[1..]),
        };
    });
    assert_eq!(
        pieces_fault(&cube, &[&p[0], &turned]).unwrap().as_deref(),
        Some("a piece's faces do not close")
    );
}

/// Half a block gone, and a slab of a thousandth of it: each closes, and
/// what is left does not make up the block.
#[test]
fn a_piece_lost_is_refused_however_thin() {
    let cube = block(1000.0, 1000.0, 1000.0);
    for x in [500.0, 999.0] {
        let p = sliced(&cube, &plane([x, 0.0, 0.0], [1.0, 0.0, 0.0]));
        assert_eq!(p.len(), 2);
        assert_eq!(pieces_fault(&cube, &[&p[0], &p[1]]).unwrap(), None);
        for kept in [&p[0], &p[1]] {
            assert_eq!(
                pieces_fault(&cube, &[kept]).unwrap().as_deref(),
                Some("its pieces do not make it up"),
                "cut at {x}: one piece kept of two"
            );
        }
    }
}

/// A sewn solid's tolerances take nothing off what is lost: a slab of a
/// thousandth of it gone is refused as on a block.
#[test]
fn a_piece_lost_from_a_sewn_solid_is_refused() {
    let cube = sewn_cube(1000.0, 0.05);
    let p = sliced(&cube, &plane([499.0, 0.0, 0.0], [1.0, 0.0, 0.0]));
    assert_eq!(p.len(), 2);
    let big = if volume(&p[0]) > volume(&p[1]) {
        &p[0]
    } else {
        &p[1]
    };
    assert_eq!(
        pieces_fault(&cube, &[big]).unwrap().as_deref(),
        Some("its pieces do not make it up")
    );
}

/// A slab off a sewn freeform box, about a thirtieth of it, gone: what its
/// faces leave open takes nothing like that off what is lost.
#[test]
fn a_piece_lost_from_a_sewn_freeform_solid_is_refused() {
    let skin = sewn_freeform(1000.0, 0.01, 40.0);
    let p = sliced(&skin, &plane([-480.0, 0.0, 0.0], [1.0, 0.1, 0.0]));
    assert_eq!(p.len(), 2);
    let big = if volume(&p[0]) > volume(&p[1]) {
        &p[0]
    } else {
        &p[1]
    };
    assert_eq!(
        pieces_fault(&skin, &[big]).unwrap().as_deref(),
        Some("its pieces do not make it up")
    );
}

/// The same piece twice: more than the whole.
#[test]
fn pieces_that_overlap_are_refused() {
    let cube = block(400.0, 300.0, 200.0);
    let p = sliced(&cube, &plane([150.0, 0.0, 0.0], [1.0, 0.0, 0.0]));
    assert_eq!(
        pieces_fault(&cube, &[&p[0], &p[1], &p[1]])
            .unwrap()
            .as_deref(),
        Some("its pieces do not make it up")
    );
}

// ---- what it must take

/// A solid sewn from faces up to 0.05 mm apart, sliced across at a slant:
/// every piece closes and they make it up, though integrating over the
/// pieces' faces finds them open and off the whole by up to a few parts in
/// ten thousand, each about its own middle. The first check refused this
/// from 0.002 mm.
#[test]
fn a_solid_sewn_with_gaps_slices_into_pieces_that_hold() {
    for gap in [0.0, 0.0005, 0.002, 0.01, 0.05] {
        let cube = sewn_cube(1000.0, gap);
        let p = sliced(&cube, &plane([123.0, 0.0, 0.0], [1.0, 0.2, 0.1]));
        assert_eq!(p.len(), 2, "gap {gap}");
        let refs: Vec<&Shape> = p.iter().collect();
        assert_eq!(pieces_fault(&cube, &refs).unwrap(), None, "gap {gap}");
        let sum: f64 = p.iter().map(volume).sum();
        assert!(
            (sum - volume(&cube)).abs() < 1e-3 * volume(&cube),
            "gap {gap}: {sum} of {}",
            volume(&cube)
        );
    }
}

/// A box sewn from freeform faces with wandering gaps, sliced across at a
/// dozen places and slants: its pieces' faces leave thousands of mm3 open
/// between them, though the box closes, and one slice's pieces come to
/// 0.0007 % less than the box weighed about its middle. Refused before each
/// volume's doubt was held against it.
#[test]
fn a_freeform_solid_sewn_with_gaps_slices_anywhere() {
    for gap in [0.002, 0.01] {
        let skin = sewn_freeform(1000.0, gap, 40.0);
        for k in 0..12 {
            let p = sliced(&skin, &across(k));
            assert_eq!(p.len(), 2, "gap {gap}, slice {k}");
            let refs: Vec<&Shape> = p.iter().collect();
            assert_eq!(
                pieces_fault(&skin, &refs).unwrap(),
                None,
                "gap {gap}, slice {k}"
            );
        }
        let corner = shifted(&block(300.0, 300.0, 300.0), [350.0, 350.0, 350.0]);
        for op in [Boolean::Cut, Boolean::Fuse, Boolean::Common] {
            boolean(op, &[&skin], &[&corner], &Cancel::new())
                .unwrap_or_else(|e| panic!("gap {gap}, {op:?}: {e}"));
        }
    }
}

/// A slab 1 mm thick off a sewn solid's side: a sliver against the whole,
/// all of its edges by the sewn ones.
#[test]
fn a_sliver_of_a_sewn_solid_holds() {
    for gap in [0.002, 0.05] {
        let cube = sewn_cube(1000.0, gap);
        let p = sliced(&cube, &plane([499.0, 0.0, 0.0], [1.0, 0.0, 0.0]));
        assert_eq!(p.len(), 2, "gap {gap}");
        let thin = p.iter().map(volume).fold(f64::MAX, f64::min);
        assert!((thin - 1e6).abs() < 1e4, "gap {gap}: the sliver {thin}");
    }
}

/// The same far from the origin, where a strip between two faces a
/// tolerance apart weighs the most about a far point.
#[test]
fn a_sewn_solid_far_from_the_origin_slices() {
    let cube = shifted(&sewn_cube(1000.0, 0.01), [25_000.0, 17_000.0, -9_000.0]);
    let p = sliced(
        &cube,
        &plane([25_100.0, 17_000.0, -9_000.0], [1.0, -0.3, 0.2]),
    );
    assert_eq!(p.len(), 2);
}

/// Cut, add and common of a sewn solid and a block across its corner, so
/// what they make runs by the sewn edges: each answers, the right volume.
#[test]
fn booleans_across_a_sewn_solids_corner_hold() {
    let cube = sewn_cube(1000.0, 0.01);
    let corner = shifted(&block(300.0, 300.0, 300.0), [350.0, 350.0, 350.0]);
    let (c, b) = (volume(&cube), 2.7e7);
    let shared = 1.5e2f64.powi(3);
    for (op, want) in [
        (Boolean::Cut, c - shared),
        (Boolean::Fuse, c + b - shared),
        (Boolean::Common, shared),
    ] {
        let made = boolean(op, &[&cube], &[&corner], &Cancel::new())
            .unwrap_or_else(|e| panic!("{op:?}: {e}"));
        let v = volume(&made.shape);
        assert!((v - want).abs() < 1e-4 * want, "{op:?}: {v}, not {want}");
    }
}

/// A thickened wavy sheet cut across by a wavy wall: both surfaces
/// B-splines, the edges where they meet worked out by OCCT.
#[test]
fn a_freeform_skin_cut_by_a_freeform_wall_holds() {
    let (long, wide) = (5_000.0, 3_000.0);
    let (nu, nv) = (12, 8);
    let mut poles = vec![];
    for i in 0..nu {
        let x = long * i as f64 / (nu - 1) as f64;
        for j in 0..nv {
            let y = wide * j as f64 / (nv - 1) as f64;
            let z = 300.0 * (x / 800.0).sin() * (y / 600.0).cos() + 2e-5 * x * y;
            poles.push([x, y, z]);
        }
    }
    let skin = cad_occt::surfaces::offset(&spline_face(poles, nu, nv), 30.0, true, &Cancel::new())
        .unwrap()
        .shape;
    assert_eq!(skin.solids(), 1);
    let (wu, wv) = (9, 7);
    let mut poles = vec![];
    for i in 0..wu {
        let y = -200.0 + (wide + 400.0) * i as f64 / (wu - 1) as f64;
        for j in 0..wv {
            let z = -1_500.0 + 3_000.0 * j as f64 / (wv - 1) as f64;
            let x = 2_400.0 + 200.0 * (y / 500.0).sin() + 150.0 * (z / 700.0).cos() + 0.1 * z;
            poles.push([x, y, z]);
        }
    }
    let p = sliced(&skin, &spline_face(poles, wu, wv));
    assert_eq!(p.len(), 2);
}

/// Two blocks that share a face: where booleans go wrong most, but their add
/// is one block of both.
#[test]
fn blocks_that_share_a_face_add_into_one() {
    let a = block(300.0, 200.0, 100.0);
    let b = shifted(&block(300.0, 200.0, 100.0), [300.0, 0.0, 0.0]);
    let made = boolean(Boolean::Fuse, &[&a], &[&b], &Cancel::new()).unwrap();
    assert_eq!(made.shape.solids(), 1);
    assert!((volume(&made.shape) - 1.2e7).abs() < 1.0);
}

/// A tool that only touches a block's face cuts nothing off it; one flush
/// with its top takes a notch of its own size.
#[test]
fn a_cut_by_a_tool_flush_with_a_face_takes_what_it_should() {
    let a = block(300.0, 200.0, 100.0);
    let touching = shifted(&block(100.0, 100.0, 100.0), [300.0, 50.0, 0.0]);
    let made = boolean(Boolean::Cut, &[&a], &[&touching], &Cancel::new()).unwrap();
    assert!((volume(&made.shape) - 6e6).abs() < 1.0);
    let notch = shifted(&block(100.0, 100.0, 40.0), [100.0, 50.0, 60.0]);
    let made = boolean(Boolean::Cut, &[&a], &[&notch], &Cancel::new()).unwrap();
    assert!((volume(&made.shape) - (6e6 - 4e5)).abs() < 1.0);
}
