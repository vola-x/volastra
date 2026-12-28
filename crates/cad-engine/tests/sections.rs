//! A part's bodies cut across a span (`part.sections`):
//! generated boxes, whose outlines, kinks and stations are known by hand.
//! The surface showcase's wing, against the planform it is built on and
//! FreeCAD's recorded answer, is `cad-kernel`'s
//! `the_surface_showcase_builds`.

mod common;

use cad_engine::Engine;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::evaluate::{MAX_STATIONS, SectionsResult};
use common::*;
use serde_json::json;

fn sections(e: &mut Engine, params: serde_json::Value) -> SectionsResult {
    serde_json::from_value(call(e, "part.sections", params)).unwrap()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Two boxes side by side as two bodies: 10 × 10 × 10 from the origin, and
/// 20 × 10 × 5 under it to x = 20.
fn two_boxes() -> (Engine, cad_core::ids::DocId) {
    let mut e = Engine::default();
    let doc = part(&mut e, "Boxes");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 10.0);
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    (e, doc)
}

#[test]
fn the_default_spacing_cuts_either_side_of_a_kink() {
    let (mut e, doc) = two_boxes();
    let r = sections(&mut e, json!({"doc": doc}));
    assert_eq!(r.span, [1.0, 0.0, 0.0], "along X, the longest side");
    assert!(
        near(r.extent[0], 0.0) && near(r.extent[1], 20.0),
        "{:?}",
        r.extent
    );
    // the tall box's end is a corner of the outline across the span
    assert_eq!(r.kinks.len(), 1, "{:?}", r.kinks);
    assert!(near(r.kinks[0], 10.0), "{:?}", r.kinks);
    assert!(!r.simplified);
    let gap = 20.0 * 0.0005;
    let ats: Vec<f64> = r.stations.iter().map(|s| s.at).collect();
    for want in [gap, 10.0 - gap, 10.0, 10.0 + gap, 20.0 - gap] {
        assert!(ats.iter().any(|a| near(*a, want)), "{want}: {ats:?}");
    }
    assert!(ats.windows(2).all(|w| w[0] < w[1]), "{ats:?}");
    for s in &r.stations {
        // both boxes before the kink, the long one after
        let want = if s.at < 10.0 - gap / 2.0 { 2 } else { 1 };
        if near(s.at, 10.0) {
            continue;
        }
        assert_eq!(s.outlines.len(), want, "at {}", s.at);
        for o in &s.outlines {
            assert!(o.closed, "a solid's cut closes");
            assert!(o.points.len() >= 4, "{:?}", o.points);
            assert!(o.points.iter().all(|p| near(p[0], s.at)), "{:?}", o.points);
            assert_ne!(o.points.first(), o.points.last(), "the first not repeated");
        }
    }
}

#[test]
fn stations_asked_for_are_cut_and_a_miss_has_nothing() {
    let (mut e, doc) = two_boxes();
    let r = sections(
        &mut e,
        json!({"doc": doc, "span": [2.0, 0.0, 0.0], "stations": [15.0, 5.0, 25.0]}),
    );
    assert_eq!(r.span, [1.0, 0.0, 0.0], "a unit vector");
    let ats: Vec<f64> = r.stations.iter().map(|s| s.at).collect();
    assert_eq!(ats, vec![5.0, 15.0, 25.0], "in order along the span");
    // at 5 the tall box's square and the low one's oblong
    let heights: Vec<f64> = r.stations[0]
        .outlines
        .iter()
        .map(|o| o.points.iter().map(|p| p[2]).fold(f64::MIN, f64::max))
        .collect();
    assert_eq!(heights.len(), 2, "{heights:?}");
    assert!(heights.iter().any(|h| near(*h, 10.0)) && heights.iter().any(|h| near(*h, 5.0)));
    assert_eq!(r.stations[1].outlines.len(), 1);
    let o = &r.stations[1].outlines[0];
    let ys = o.points.iter().map(|p| p[1]);
    let (lo, hi) = ys.fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
    assert!(near(lo, 0.0) && near(hi, 10.0), "{lo} {hi}");
    assert!(r.stations[2].outlines.is_empty(), "past the bodies");
    assert!(!r.simplified, "never for stations asked for");
}

#[test]
fn bodies_name_what_is_cut() {
    let (mut e, doc) = two_boxes();
    let all = sections(&mut e, json!({"doc": doc, "stations": [5.0]}));
    let first = all.stations[0].outlines[0].body.clone();
    let one = sections(
        &mut e,
        json!({"doc": doc, "bodies": [first.clone()], "stations": [5.0]}),
    );
    assert_eq!(one.stations[0].outlines.len(), 1);
    assert_eq!(one.stations[0].outlines[0].body, first);
}

#[test]
fn what_cannot_be_cut_is_refused_in_words() {
    let (mut e, doc) = two_boxes();
    let many: Vec<f64> = (0..=MAX_STATIONS).map(|i| i as f64 * 0.1).collect();
    for (params, says) in [
        (
            json!({"doc": doc, "stations": many}),
            "at most 200 stations can be asked for at once",
        ),
        (
            json!({"doc": doc, "span": [0.0, 0.0, 0.0]}),
            "the direction to section along does not have a length",
        ),
        (
            json!({"doc": doc, "bodies": ["Nothing"]}),
            "none of those bodies is in the part",
        ),
    ] {
        let err = e.handle("part.sections", params.clone()).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidParams, "{params}");
        assert_eq!(err.message, says, "{params}");
    }
}
