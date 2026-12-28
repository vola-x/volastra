//! A solid's volume and mass worked out span by span (`cpp/props.cpp`): exact where OCCT's own integration, a fixed number of
//! points whatever a face's spans, is off on a freeform face.

use cad_occt::{Boolean, Cancel, Shape, boolean, solids::moved};

/// A sphere of radius 25 at the origin and a box: OCCT's own, as BRep.
const SPHERE_BY_A_BOX: &str = include_str!("fixtures/sphere-by-a-box.brep");

/// A cylinder and a loft between circles sunk into its side: the loft's side
/// a B-spline, as BRep.
const LOFT_IN_SIDE: &str = include_str!("fixtures/loft-in-side.brep");

fn parts(text: &str) -> Vec<Shape> {
    Shape::from_brep_text(text).unwrap().children().unwrap()
}

/// How much of a solid's area its faces leave open: next to none for one whole.
fn open(s: &Shape) -> f64 {
    let [open, area, _] = s.closure().unwrap();
    open / area
}

/// A sphere weighs as a sphere wherever it stands, far from the origin too.
#[test]
fn a_sphere_weighs_four_thirds_pi_r_cubed_wherever_it_stands() {
    let sphere = &parts(SPHERE_BY_A_BOX)[0];
    let want = 4.0 / 3.0 * std::f64::consts::PI * 25f64.powi(3);
    for at in [[0.0; 3], [12_000.0, -3_500.0, 800.0]] {
        let m = [
            1.0, 0.0, 0.0, at[0], 0.0, 1.0, 0.0, at[1], 0.0, 0.0, 1.0, at[2],
        ];
        let s = moved(sphere, m).unwrap();
        let w = s.weigh().unwrap();
        assert!(
            (w.volume - want).abs() < 1e-9 * want,
            "at {at:?}: {}",
            w.volume
        );
        assert!((s.volume().unwrap() - w.volume).abs() < 1e-9 * want);
        for k in 0..3 {
            assert!(
                (w.centre[k] - at[k]).abs() < 1e-6,
                "at {at:?}: {:?}",
                w.centre
            );
        }
        assert!(open(&s) < 1e-9, "at {at:?}: open {}", open(&s));
    }
}

/// A freeform solid and what a cut leaves of it make up the whole: what the cut
/// takes and what it leaves add to the solid, and each closes.
#[test]
fn what_a_cut_leaves_and_takes_of_a_freeform_solid_adds_up() {
    let p = parts(LOFT_IN_SIDE);
    let (cylinder, loft) = (&p[0], &p[1]);
    let left = boolean(Boolean::Cut, &[loft], &[cylinder], &Cancel::new())
        .unwrap()
        .shape;
    let taken = boolean(Boolean::Common, &[loft], &[cylinder], &Cancel::new())
        .unwrap()
        .shape;
    let whole = loft.volume().unwrap();
    let parts = left.volume().unwrap() + taken.volume().unwrap();
    assert!((parts - whole).abs() < 1e-7 * whole, "{parts} of {whole}");
    for s in [loft, &left, &taken] {
        assert!(open(s) < 1e-9, "open {}", open(s));
    }
}

/// A freeform solid and a piece of it: their skins lie on each other, and the
/// piece meets the rest of it along the edges it was cut at. OCCT walked such
/// faces for curves they do not cross in, on a hull without end. The piece taken from the whole leaves the rest, the
/// rest leaves the piece, and the two make the whole again; the same where the
/// piece's surfaces are copies, known for the whole's by where they are.
#[test]
fn a_piece_of_a_freeform_solid_taken_from_it_leaves_the_rest() {
    let p = parts(LOFT_IN_SIDE);
    let (cylinder, loft) = (&p[0], &p[1]);
    let of = |op, a: &Shape, b: &Shape| boolean(op, &[a], &[b], &Cancel::new()).unwrap().shape;
    let left = of(Boolean::Cut, loft, cylinder);
    let taken = of(Boolean::Common, loft, cylinder);
    let copied = |s: &Shape| Shape::from_brep_text(&s.to_brep_text().unwrap()).unwrap();
    let whole = loft.volume().unwrap();
    let (l, t) = (left.volume().unwrap(), taken.volume().unwrap());
    for (left, taken) in [(&left, &taken), (&copied(&left), &copied(&taken))] {
        for (made, want) in [
            (of(Boolean::Cut, loft, taken), l),
            (of(Boolean::Cut, loft, left), t),
            (of(Boolean::Common, loft, left), l),
            (of(Boolean::Fuse, left, taken), whole),
        ] {
            let v = made.volume().unwrap();
            assert!((v - want).abs() < 1e-7 * whole, "{v}, not {want}");
            assert!(open(&made) < 1e-9, "open {}", open(&made));
        }
    }
}

/// A flat B-spline face over the rectangle `a` by `b` from the origin, of
/// `spans` spans each way: its edges run along the rectangle's, and inside
/// it its parameters are pulled about within the plane, so what is
/// integrated over its parameters varies span to span while the face is
/// the rectangle, its area `a * b` and its centre of area the rectangle's.
fn pulled_rectangle(a: f64, b: f64, spans: usize) -> Shape {
    use cad_occt::geom::Surface;
    let n = spans + 3;
    let (dx, dy) = (a / (n - 1) as f64, b / (n - 1) as f64);
    let mut poles = Vec::with_capacity(n * n);
    for i in 0..n {
        for j in 0..n {
            // pulled along an edge where on one, and both ways inside
            let along = |k: usize, m: usize| match k {
                0 => 0.0,
                k if k == n - 1 => 0.0,
                k => 0.3 * ((k * 7 + m * 3) as f64).sin(),
            };
            let x = i as f64 * dx
                + if i == 0 || i == n - 1 {
                    0.0
                } else {
                    along(i, j) * dx
                };
            let y = j as f64 * dy
                + if j == 0 || j == n - 1 {
                    0.0
                } else {
                    along(j, i + 1) * dy
                };
            poles.push([x, y, 0.0]);
        }
    }
    let knots: Vec<f64> = (0..=spans).map(|k| k as f64 / spans as f64).collect();
    let mut mults = vec![1; spans + 1];
    mults[0] = 4;
    mults[spans] = 4;
    Surface::BSpline {
        u_degree: 3,
        v_degree: 3,
        u_count: n as u32,
        v_count: n as u32,
        poles,
        weights: vec![],
        u_knots: knots.clone(),
        v_knots: knots,
        u_multiplicities: mults.clone(),
        v_multiplicities: mults,
        u_periodic: false,
        v_periodic: false,
    }
    .to_occt()
    .unwrap()
    .face([0.0, 1.0, 0.0, 1.0])
    .unwrap()
}

/// A face's area and centre of area as a measure shows them, and a surface's
/// weight, integrated span by span: exact on a freeform
/// face of many spans, where OCCT's own, a fixed number of points across the
/// face, was some thousandths off.
#[test]
fn a_freeform_faces_area_is_its_own_span_by_span() {
    let (a, b) = (300.0, 120.0);
    let face = pulled_rectangle(a, b, 30);
    let (area, centre) = face.face_measure(1).unwrap();
    let (occt, _) = face.face_props(1).unwrap();
    eprintln!("span by span {area}, OCCT's {occt}, true {}", a * b);
    assert!((area - a * b).abs() < 1e-7 * a * b, "{area} for {}", a * b);
    for (k, want) in [a / 2.0, b / 2.0, 0.0].into_iter().enumerate() {
        assert!((centre[k] - want).abs() < 1e-6, "{centre:?}");
    }
    let w = face.weigh_measured().unwrap();
    assert!((w.area - a * b).abs() < 1e-7 * a * b, "{}", w.area);
    assert_eq!(w.volume, 0.0);
    // a flat rectangle's inertia by area about its centre
    let want = [a * b * b * b / 12.0, a * a * a * b / 12.0];
    assert!(
        (w.inertia[0] - want[0]).abs() < 1e-6 * want[0],
        "{:?}",
        w.inertia
    );
    assert!(
        (w.inertia[4] - want[1]).abs() < 1e-6 * want[1],
        "{:?}",
        w.inertia
    );
    assert!((w.inertia[8] - want[0] - want[1]).abs() < 1e-6 * want[1]);
    // what a build reads stays OCCT's
    assert_eq!(face.weigh().unwrap().area, occt);
}
