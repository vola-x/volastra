//! Shell on a faceted hull: flat-sectioned sides that meet
//! at a knuckle, sharp at the stern and faded to nothing at the stem, where
//! the two sides and the stem's two flat faces, stored freeform, meet at one
//! corner; and the knuckle runs out through a face opened, the walls leaning
//! there. OCCT's offset loses the line two faces meet along where their crease
//! fades, so its Shell was refused, or built walls that are not valid. And a
//! hull that keeps its keel, whose two bottom faces close to
//! a knife's edge at the forefoot, where it turns up into the stem: the walls'
//! insides meet along one line there, inside of the corner. And Stop, which
//! ends a Shell at once whatever OCCT is at. The hulls are
//! generated here.

mod common;
use cad_features::{Bodies, Body, Cx, Extrude, Operation, Plane, Shell, Target, settle, shell};
use cad_model::ObjectId;
use cad_occt::sweeps::{LoftOptions, loft};
use cad_occt::{Cancel, Kind, Shape, fills, solids};
use cad_topo::{NamedShape, Reference};
use common::*;
use std::time::{Duration, Instant};

/// A line of the hull, port side: a cubic Bezier's poles from the stern on.
type Line = [[f64; 3]; 4];

const CHINE: Line = [
    [0.0, 500.0, 0.0],
    [1400.0, 560.0, 0.0],
    [2800.0, 420.0, 0.0],
    [3700.0, 60.0, 0.0],
];
const KNUCKLE: Line = [
    [0.0, 640.0, 180.0],
    [1400.0, 720.0, 240.0],
    [2900.0, 560.0, 420.0],
    [3950.0, 120.0, 560.0],
];
// its last pole in line with the two under it, so the knuckle's crease has
// faded to nothing there
const SHEER: Line = [
    [0.0, 760.0, 700.0],
    [1400.0, 830.0, 720.0],
    [2900.0, 700.0, 780.0],
    [4075.0, 150.0, 840.0],
];

// the hull that keeps its keel: every line but the keel ends on the centreline,
// at the stem
const KEEL: Line = [
    [0.0, 0.0, 60.0],
    [1200.0, 0.0, 0.0],
    [2500.0, 0.0, -10.0],
    [3500.0, 0.0, 10.0],
];
const BILGE: Line = [
    [0.0, 500.0, 150.0],
    [1400.0, 560.0, 130.0],
    [2800.0, 380.0, 170.0],
    [3700.0, 0.0, 260.0],
];
const RUBBING: Line = [
    [0.0, 640.0, 330.0],
    [1400.0, 720.0, 360.0],
    [2900.0, 540.0, 420.0],
    [3650.0, 0.0, 480.0],
];
const RAIL: Line = [
    [0.0, 700.0, 700.0],
    [1400.0, 770.0, 720.0],
    [2900.0, 600.0, 760.0],
    [3600.0, 0.0, 800.0],
];

fn starboard<const N: usize>(line: [[f64; 3]; N]) -> [[f64; 3]; N] {
    line.map(|[x, y, z]| [x, -y, z])
}

/// From `p` on the port side to starboard, straight but for a ten-thousandth
/// of a millimetre: the stem's two faces are flat as faces solved for are, not
/// exactly, so they stay two and freeform.
fn across(p: [f64; 3]) -> [[f64; 3]; 3] {
    [p, [p[0] + 2e-4, 0.0, p[2]], [p[0], -p[1], p[2]]]
}

/// The flat-sectioned face between two lines.
fn between<const N: usize>(a: [[f64; 3]; N], b: [[f64; 3]; N]) -> Shape {
    let edge = |p: &[[f64; 3]; N]| fills::bezier_edge(p.as_flattened()).unwrap().shape;
    let ruled = LoftOptions {
        solid: false,
        ruled: true,
        ..LoftOptions::default()
    };
    loft(&[&edge(&a), &edge(&b)], &[], ruled, None, &Cancel::new())
        .unwrap()
        .shape
}

/// The hull whole, less what is below, above and astern of three flat cuts:
/// the faces those leave are its only planes.
fn hull() -> Body {
    let mut faces = vec![];
    for (low, high) in [(CHINE, KNUCKLE), (KNUCKLE, SHEER)] {
        faces.push(between(low, high));
        faces.push(between(starboard(low), starboard(high)));
        // the stern and the stem between the two sides
        let up = [low[0], high[0]];
        faces.push(between(up, starboard(up)));
        faces.push(between(across(low[3]), across(high[3])));
    }
    for line in [CHINE, SHEER] {
        faces.push(between(line, starboard(line)));
    }
    // (x, z, width, height) boxes cut right across it
    let hull = cut_flat(
        &faces,
        &[
            [-500.0, -500.0, 5500.0, 800.0],
            [-500.0, 650.0, 5500.0, 800.0],
            [-500.0, -500.0, 700.0, 2000.0],
        ],
    );
    let flat = hull.shape.topology.faces.iter().filter(|f| f.surface == 0);
    assert_eq!((hull.shape.faces.len(), flat.count()), (9, 3));
    hull
}

/// The hull that keeps its keel, less what is above and astern of two flat
/// cuts: a bottom, a lower and an upper side each side, and those two planes.
fn keeled() -> Body {
    let mut faces = vec![between(RAIL, starboard(RAIL))];
    for (low, high) in [(KEEL, BILGE), (BILGE, RUBBING), (RUBBING, RAIL)] {
        faces.push(between(low, high));
        faces.push(between(starboard(low), starboard(high)));
        let up = [low[0], high[0]];
        faces.push(between(up, starboard(up)));
    }
    let hull = cut_flat(
        &faces,
        &[
            [-500.0, 650.0, 5500.0, 800.0],
            [-500.0, -500.0, 700.0, 2000.0],
        ],
    );
    let flat = hull.shape.topology.faces.iter().filter(|f| f.surface == 0);
    assert_eq!((hull.shape.faces.len(), flat.count()), (8, 2));
    hull
}

/// The solid `faces` close, less `boxes` (x, z, width, height) right across it.
fn cut_flat(faces: &[Shape], boxes: &[[f64; 4]]) -> Body {
    let sewn = fills::sew(&faces.iter().collect::<Vec<_>>(), 1e-3, &Cancel::new()).unwrap();
    let solid = fills::closed_solids(&sewn.shape).unwrap().shape;
    let body = Body {
        id: ObjectId(2),
        changed_by: ObjectId(2),
        shape: NamedShape::roots(2, solid).unwrap(),
        sheet: None,
        from: None,
    };
    let mut bodies = Bodies(vec![body]);
    for (k, [x, z, w, h]) in boxes.iter().copied().enumerate() {
        let upright = Plane {
            origin: [0.0, 2000.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 0.0, 1.0],
            normal: [0.0, -1.0, 0.0],
        };
        let id = 3 + k as u64;
        let cut = Extrude {
            operation: Operation::Cut,
            ..Extrude::blind(ObjectId(id), 4000.0)
        };
        bodies = extrude_on(&bodies, id, &cut, upright, rect(x, z, w, h))
            .unwrap()
            .0;
    }
    assert_eq!(solids(&bodies), 1);
    assert!(valid(&bodies));
    bodies.0.remove(0)
}

fn faces(s: &NamedShape, which: impl Fn(u32) -> bool) -> Shape {
    let faces: Vec<Shape> = (1..=s.faces.len() as u32)
        .filter(|f| which(*f))
        .map(|f| {
            solids::sub_shape_made(&s.shape, Kind::Face, f, false)
                .unwrap()
                .shape
        })
        .collect();
    Shape::compound(faces.iter()).unwrap()
}

/// Whether face `f` of `hull` is flat: one of its cuts.
fn flat(hull: &Body, f: u32) -> bool {
    hull.shape.topology.faces[f as usize - 1].surface == 0
}

/// Walls `t` thick inside `hull` with the faces `open` says opened.
fn walls(hull: &Body, t: f64, open: &dyn Fn(u32) -> bool) -> Shell {
    let faces: Vec<Target> = (1..=hull.shape.faces.len() as u32)
        .filter(|f| open(*f))
        .map(|f| Target {
            body: hull.id,
            reference: Reference::to(&hull.shape, Kind::Face, f).unwrap(),
        })
        .collect();
    Shell {
        base: hull.id,
        faces,
        thickness: t,
        outward: false,
        solid: vec![],
        follow: vec![],
    }
}

/// `hull` shelled `t` inward with the faces `open` says opened, its walls
/// measured: just as thick as asked where no other face of the hull is within
/// `away` times that (1.5 clears walls that meet at a corner; it takes 2 where
/// two faces stand back to back).
fn holds(hull: &Body, t: f64, away: f64, open: &dyn Fn(u32) -> bool) {
    let count = hull.shape.faces.len() as u32;
    let feature = walls(hull, t, open);
    let before = Bodies(vec![hull.clone()]);
    let (after, _) = shell(9, &feature, &Cx::of(&before), &Cancel::new())
        .unwrap_or_else(|e| panic!("walls {t} thick: {e:?}"));
    assert_eq!(solids(&after), 1, "walls {t} thick");
    assert!(valid(&after), "walls {t} thick");
    assert_unique(&after);
    let made = &after.0[0].shape;

    // the outside is as it was: each side and stem face whole, and the walls'
    // inside every face that lies neither on it nor on a face opened
    let whole = faces(&hull.shape, |_| true);
    let skin = faces(&hull.shape, |f| !open(f));
    let on = |f: u32, s: &Shape| {
        // (its edges too: a thin wall's rim has none of the grid's points)
        let p = faces(made, |g| g == f).sample(6, 6).unwrap();
        s.distances_of(&p).unwrap().iter().all(|d| *d < 1e-3)
    };
    let area = |s: &NamedShape, which: &dyn Fn(u32) -> bool| -> f64 {
        (1..=s.faces.len() as u32)
            .filter(|f| which(*f))
            .map(|f| s.shape.face_props(f).unwrap().0)
            .sum()
    };
    let (was, is) = (
        area(&hull.shape, &|f| !open(f)),
        area(made, &|f| on(f, &skin)),
    );
    assert!((was - is).abs() < 1e-6 * was, "outside {was}, now {is}");

    // no nearer the outside than they are thick, anywhere, and just as thick
    // wherever no other face of the hull is near
    let inside = faces(made, |f| !on(f, &whole));
    let near = |p: &[[f64; 3]], s: &Shape| s.distances_of(p).unwrap();
    for d in near(&inside.sample(5, 5).unwrap(), &skin) {
        assert!(d > t - 0.01, "an inside {d} from the outside, for {t}");
    }
    for f in (1..=count).filter(|f| !open(*f)) {
        let points = faces(&hull.shape, |g| g == f).sample(0, 12).unwrap();
        let clear = near(&points, &faces(&hull.shape, |g| g != f));
        let thick: Vec<f64> = near(&points, &inside)
            .into_iter()
            .zip(clear)
            .filter(|(_, clear)| *clear > away * t)
            .map(|(d, _)| d)
            .collect();
        assert!(thick.len() >= 3, "face {f}: {} places", thick.len());
        for d in thick {
            assert!((d - t).abs() < 0.01, "face {f}: a wall {d} thick, for {t}");
        }
    }
}

#[test]
fn a_hull_whose_knuckle_fades_at_its_stem_shells() {
    let hull = hull();
    for t in [2.0, 12.0, 30.0] {
        holds(&hull, t, 1.5, &|f| flat(&hull, f));
    }
}

/// The walls' insides meet along one line past the forefoot's knife's edge, at
/// any thickness: with the stern opened and the deck, and with the deck alone,
/// the stern's flat wall then met by the keel's line.
#[test]
fn a_hull_whose_keel_closes_to_a_knifes_edge_shells() {
    let hull = keeled();
    let deck = |f: u32| hull.shape.topology.faces[f as usize - 1].low[2] > 649.0;
    for t in [2.0, 12.0, 30.0] {
        holds(&hull, t, 2.0, &|f| flat(&hull, f));
        holds(&hull, t, 2.0, &deck);
    }
}

/// A stop is answered at once wherever in the Shell it comes.
#[test]
fn a_stop_ends_a_shell_at_once() {
    let hull = keeled();
    let feature = walls(&hull, 12.0, &|f| flat(&hull, f));
    let before = Bodies(vec![hull.clone()]);
    let mut stopped = 0;
    for after in [10, 100, 300, 600, 1000] {
        let cancel = Cancel::new();
        let stopper = {
            let cancel = cancel.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(after));
                let at = Instant::now();
                cancel.cancel();
                at
            })
        };
        let answer = shell(9, &feature, &Cx::of(&before), &cancel);
        let answered = Instant::now();
        let late = answered.saturating_duration_since(stopper.join().unwrap());
        assert!(late < Duration::from_secs(1), "answered {late:?} after");
        // (it may be done before the last of them)
        stopped += u32::from(answer.is_err_and(|e| e.cancelled));
    }
    assert!(stopped > 0, "each was done before its stop");
    assert!(settle(Duration::from_secs(60)), "OCCT runs on");
}
