//! Lofts and sweeps in the library, without the protocol: a stop in the middle of a long loft or sweep
//! answers at once and keeps nothing of it (OCCT 8.0.1's ThruSections and
//! MakePipeShell never ask their progress whether to stop: they run
//! apart), and what came before stays. So do an Offset Surface and a
//! Thicken of a lofted surface: OCCT's offset asks between
//! its phases but never while it trims each offset edge, so they run apart
//! too.

use cad_features::{
    Feature, Library, Loft, OffsetSurface, Operation, Pick, Plane, Profile, Sketch, Sweep, Target,
    Thicken, ThickenResult, ThickenSide,
};
use cad_model::{Model, ObjectId, Results, rebuild};
use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
use cad_topo::{Kind, Reference};
use std::time::{Duration, Instant};

fn plane_at(z: f64) -> Plane {
    Plane {
        origin: [0.0, 0.0, z],
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, 1.0, 0.0],
        normal: [0.0, 0.0, 1.0],
    }
}

/// A sketch of one closed polygon of `n` corners on `plane`, turned
/// `turn` radians, `r` from its middle to a corner.
fn polygon(plane: Plane, n: usize, r: f64, turn: f64) -> Sketch {
    let mut s = Sketch::new(plane, serde_json::json!({}));
    let at = |k: usize| {
        let a = turn + std::f64::consts::TAU * k as f64 / n as f64;
        [r * a.cos(), r * a.sin()]
    };
    for k in 0..n {
        let t = s.mint();
        s.tags.push(t);
        s.state.geometry.push(GeometryItem {
            id: GeoId(k as i32),
            geometry: Geometry::Line {
                start: at(k),
                end: at(k + 1),
            },
            construction: false,
        });
    }
    s
}

/// A loft through `count` polygons of many corners, each turned a little
/// more than the one below it: long enough to stop half way. A solid, or
/// a `surface` of a freeform face a corner.
fn long_loft(
    count: usize,
    corners: usize,
    surface: bool,
) -> (Model<Feature>, Vec<ObjectId>, ObjectId) {
    let mut m: Model<Feature> = Model::new();
    let mut sketches = vec![];
    for k in 0..count {
        let r = 10.0 + 3.0 * ((k as f64) * 0.7).sin();
        let s = polygon(plane_at(8.0 * k as f64), corners, r, 0.05 * k as f64);
        sketches.push(m.add(
            "Sketch",
            &format!("Sketch{}", k + 1),
            Feature::Sketch(s),
            Some(k),
        ));
    }
    let loft = m.add(
        "Loft",
        "Loft1",
        Feature::Loft(Loft {
            apart: vec![],
            only: vec![],
            profiles: sketches.iter().map(|s| Profile::Sketch(*s)).collect(),
            bases: vec![],
            operation: Operation::Add,
            surface,
            ruled: false,
            closed: false,
            thin: None,
            guides: vec![],
            guide_joins: vec![],
            merge: true,
            skin: None,
        }),
        Some(count),
    );
    m.set_tip(Some(loft));
    (m, sketches, loft)
}

/// How long `m` takes to build from nothing, and that it builds `last`.
fn whole(m: &Model<Feature>, last: ObjectId) -> Duration {
    let library = Library::default();
    let mut results = Results::default();
    let t0 = Instant::now();
    rebuild(&m.doc, &library, &mut results, &|| false);
    let took = t0.elapsed();
    assert!(
        results.ok(last).is_some(),
        "{:?}",
        results.get(last).map(|b| &b.result)
    );
    took
}

/// A stop a third of the way into `m`'s build answers at once, says it
/// was stopped, keeps nothing of `last`, and leaves `before` built.
fn stopped_at_once(m: &Model<Feature>, last: ObjectId, before: &[ObjectId], took: Duration) {
    let library = Library::default();
    let mut results = Results::default();
    // (as `whole` timed it: with what that build kept it would be done before
    // the stop came)
    cad_occt::surfaces::forget_kept();
    let stop = library.cancel.clone();
    let wait = took / 3;
    let stopper = std::thread::spawn(move || {
        std::thread::sleep(wait);
        stop.cancel();
        Instant::now()
    });
    let report = rebuild(&m.doc, &library, &mut results, &|| false);
    let returned = Instant::now();
    let cancelled_at = stopper.join().unwrap();
    assert!(report.cancelled, "{report:?}");
    let late = returned.saturating_duration_since(cancelled_at);
    // (Windows wakes a thread that waits on its clock's tick, every 15.6 ms)
    let at_once = Duration::from_millis(if cfg!(windows) { 32 } else { 15 });
    assert!(
        late < at_once,
        "answered {late:?} after the stop; the build alone takes {took:?}"
    );
    assert!(results.ok(last).is_none(), "nothing of it is kept");
    assert!(
        results
            .get(last)
            .unwrap()
            .result
            .as_ref()
            .unwrap_err()
            .cancelled,
        "it says it was stopped, not that it failed"
    );
    for b in before {
        assert!(results.ok(*b).is_some(), "what built before it stays");
    }
    // the abandoned work finishes in its own time; the test waits for it
    // before the process ends under it (on a busy machine, as long as a
    // whole build took again and more)
    assert!(
        cad_features::settle(took * 10 + Duration::from_secs(2)),
        "the abandoned work ends"
    );
}

/// One stop test at a time: `settle` waits for every call run apart in
/// the process, the other test's abandoned work among them, and a build
/// timed while the other runs is timed on a busier machine.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn a_stop_in_the_middle_of_a_long_loft_answers_at_once() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (m, sketches, loft) = long_loft(14, 48, false);
    let took = whole(&m, loft);
    assert!(
        took > Duration::from_millis(20),
        "long enough to stop: {took:?}"
    );
    stopped_at_once(&m, loft, &sketches, took);
}

#[test]
fn a_stop_in_the_middle_of_a_long_sweep_answers_at_once() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut m: Model<Feature> = Model::new();
    // a polygon of many corners swept along a zigzag of many sharp corners
    let profile = m.add(
        "Sketch",
        "Sketch1",
        Feature::Sketch(polygon(plane_at(0.0), 64, 2.0, 0.0)),
        Some(0),
    );
    let mut path = Sketch::new(
        Plane {
            origin: [0.0; 3],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 0.0, 1.0],
            normal: [0.0, -1.0, 0.0],
        },
        serde_json::json!({}),
    );
    let mut at = [0.0f64, 0.0];
    for k in 0..24 {
        let next = [at[0] + if k % 2 == 0 { 0.0 } else { 6.0 }, at[1] + 10.0];
        let t = path.mint();
        path.tags.push(t);
        path.state.geometry.push(GeometryItem {
            id: GeoId(k),
            geometry: Geometry::Line {
                start: at,
                end: next,
            },
            construction: false,
        });
        at = next;
    }
    let path = m.add("Sketch", "Sketch2", Feature::Sketch(path), Some(1));
    let sweep = m.add(
        "Sweep",
        "Sweep1",
        Feature::Sweep(Sweep {
            apart: vec![],
            only: vec![],
            profile: Profile::Sketch(profile),
            path: vec![Pick::Sketch { sketch: path }],
            bases: vec![],
            frenet: false,
            operation: Operation::Add,
            thin: None,
            surface: true,
            merge: true,
        }),
        Some(2),
    );
    m.set_tip(Some(sweep));
    let took = whole(&m, sweep);
    assert!(
        took > Duration::from_millis(20),
        "long enough to stop: {took:?}"
    );
    stopped_at_once(&m, sweep, &[profile, path], took);
}

/// A lofted surface of 16 freeform faces, and `make` of it after it: the
/// model, the loft, and the feature made.
fn after_a_surface(
    make: impl FnOnce(ObjectId, &cad_features::Body) -> Feature,
) -> (Model<Feature>, ObjectId, ObjectId) {
    let (mut m, _, loft) = long_loft(6, 16, true);
    let mut results = Results::default();
    rebuild(&m.doc, &Library::default(), &mut results, &|| false);
    let body = results.ok(loft).unwrap().bodies().unwrap().0[0].clone();
    let feature = m.add("Feature", "Feature1", make(loft, &body), Some(7));
    m.set_tip(Some(feature));
    (m, loft, feature)
}

#[test]
fn a_stop_in_the_middle_of_a_long_offset_surface_answers_at_once() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (m, loft, offset) = after_a_surface(|loft, body| {
        Feature::OffsetSurface(OffsetSurface {
            bases: vec![loft],
            faces: (1..=body.shape.faces.len() as u32)
                .map(|i| Target {
                    body: body.id,
                    reference: Reference::to(&body.shape, Kind::Face, i).unwrap(),
                })
                .collect(),
            distance: 1.5,
        })
    });
    let took = whole(&m, offset);
    assert!(
        took > Duration::from_millis(20),
        "long enough to stop: {took:?}"
    );
    stopped_at_once(&m, offset, &[loft], took);
}

#[test]
fn a_stop_in_the_middle_of_a_long_thicken_answers_at_once() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (m, loft, thicken) = after_a_surface(|loft, body| {
        Feature::Thicken(Thicken {
            bases: vec![loft],
            bodies: vec![body.id],
            thickness: 1.5,
            side: ThickenSide::Side1,
            result: ThickenResult::default(),
            only: vec![],
        })
    });
    let took = whole(&m, thicken);
    assert!(
        took > Duration::from_millis(20),
        "long enough to stop: {took:?}"
    );
    stopped_at_once(&m, thicken, &[loft], took);
}
