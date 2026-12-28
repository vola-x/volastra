//! Curves and surfaces as the app describes them: described back as they were
//! made, saved and read; the same through a periodic curve's seam.

use cad_baselines::geometry::Cases;
use cad_occt::geom::{Curve, GeomError, Surface};

fn near(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= tol * (1.0 + a[k].abs().max(b[k].abs())))
}

/// Saved in a file and read.
fn saved<T: serde::Serialize + serde::de::DeserializeOwned>(v: &T) -> T {
    serde_json::from_str(&serde_json::to_string(v).unwrap()).unwrap()
}

#[test]
fn a_curve_or_surface_made_again_from_its_description_is_the_same() {
    let cases: Cases = cad_baselines::cases("geometry");
    let mut refused = 0;
    for c in &cases.curves {
        let Ok(h) = c.curve.to_occt() else {
            refused += 1;
            continue;
        };
        let back = h.describe().unwrap();
        let again: Curve = saved(&back);
        assert_eq!(again, back, "{}", c.name);
        let h2 = again.to_occt().unwrap();
        for &t in &c.at {
            assert_eq!(
                h2.value(t).unwrap(),
                h.value(t).unwrap(),
                "{} at {t}",
                c.name
            );
        }
    }
    for c in &cases.surfaces {
        let Ok(h) = c.surface.to_occt() else {
            refused += 1;
            continue;
        };
        let back = h.describe().unwrap();
        assert_eq!(saved::<Surface>(&back), back, "{}", c.name);
    }
    let all = cases.curves.len() + cases.surfaces.len();
    assert!(all >= 70 && refused * 5 < all, "{refused} refused of {all}");
}

/// The hard one: a periodic rational cubic B-spline, uneven knots and
/// weights, evaluated across its seam and past both ends (periodic: the
/// same points a period on), its derivative continuous through the seam;
/// and a weight that is not above zero refused, naming the pole.
#[test]
fn a_periodic_rational_spline_closes_smoothly_and_a_bad_weight_is_refused() {
    let spline = Curve::BSpline {
        degree: 3,
        poles: vec![
            [0.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
            [4.0, 0.0, 1.0],
            [3.0, -2.0, 0.0],
            [1.0, -2.0, 0.5],
            [-1.0, -1.0, 0.0],
        ],
        weights: vec![1.0, 2.0, 1.0, 0.5, 1.5, 1.0],
        knots: vec![0.0, 0.1, 0.35, 0.5, 0.8, 0.9, 1.0],
        multiplicities: vec![1; 7],
        periodic: true,
    };
    let h = spline.to_occt().unwrap();
    let (first, last, closed, periodic) = h.range().unwrap();
    assert!(closed && periodic && first == 0.0 && last == 1.0);
    for t in [0.0, 0.05, 0.37, 0.99] {
        let a = h.value(t).unwrap();
        let b = h.value(t + 1.0).unwrap();
        assert!(near(a, b, 1e-12), "a period on: {a:?} {b:?}");
    }
    // the seam: the derivative from either side the same
    let (_, before) = h.d1(1.0 - 1e-9).unwrap();
    let (_, after) = h.d1(1e-9).unwrap();
    assert!(near(before, after, 1e-6), "{before:?} {after:?}");

    // a weight of -1 on pole 3: refused before OCCT sees it
    let mut bad = spline.clone();
    if let Curve::BSpline { weights, .. } = &mut bad {
        weights[2] = -1.0;
    }
    match bad.to_occt() {
        Err(GeomError::Invalid(why)) => {
            assert_eq!(
                why.english(),
                "the weight of control point 3 is -1, but it must be more than 0"
            )
        }
        other => panic!("{:?}", other.map(|_| ())),
    }
}
