//! Lofts, sweeps and surface extrudes and revolves through the protocol
//! as the app drives them:
//! a feature session made, updated at every step with its shapes asked
//! again after each (a preview's `tool`, `result`, a cut's `removed`: each
//! the build just made), kept or taken back; what the
//! tree lists (Loft, Cut-Sweep, Surface-Extrude, the sketches used up
//! under the feature, hidden); `feature.get`'s spec to edit it with, its
//! guides and path as the app lights them; undo, redo, a save and an
//! open; and what the engine cannot build refused in words.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::PI;

fn circle(x: f64, y: f64, r: f64) -> Geometry {
    Geometry::Circle {
        center: [x, y],
        radius: r,
    }
}

/// A plane `z` above the Top Plane.
fn plane_at(e: &mut Engine, doc: DocId, z: f64) -> String {
    let made = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "XY_Plane", "element": ""}]}, "params": {"offset": z}, "options": {"plane_method": "offset"}}}),
    );
    made["feature"].as_str().unwrap().to_owned()
}

/// A sketch on a made plane with `geometry` drawn in it.
fn sketch_on(e: &mut Engine, doc: DocId, plane: &str, geometry: Vec<Geometry>) -> String {
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": plane, "element": ""}}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let ops: Vec<Value> = geometry
        .into_iter()
        .map(|g| json!({"op": "add_geometry", "geometry": g}))
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Draw", "ops": ops}),
    );
    sketch
}

fn profile(sketch: &str) -> Value {
    json!({"from": "sketch", "sketch": sketch})
}

/// A loft's call through whole sketches, `extra` written as a loft's spec
/// had it (`ruled`, `closed`, `surface`, `operation`, `skin`, `guides`).
fn loft(profiles: &[&str], extra: Value) -> Value {
    let sections: Vec<Value> = profiles.iter().map(|s| profile(s)).collect();
    let mut v = json!({"tool": "feature.loft", "version": 1,
                       "inputs": {"profiles": section_picks(&json!(sections))},
                       "params": {}, "options": {}});
    for (k, x) in extra.as_object().unwrap() {
        match k.as_str() {
            "surface" if x == true => v["options"]["result"] = json!("surface"),
            "guides" => v["inputs"]["guides"] = x.clone(),
            "skin" => {
                for end in ["start_tension", "end_tension"] {
                    v["params"][end] = x[end].clone();
                }
            }
            _ => v["options"][k] = x.clone(),
        }
    }
    v
}

/// A row of the tree: (label, kind, children).
fn row(e: &mut Engine, doc: DocId, name: &str) -> (String, String, Vec<String>) {
    let t = tree(e, doc);
    let r = t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == name)
        .unwrap_or_else(|| panic!("no row {name}: {t}"))
        .clone();
    (
        r["label"].as_str().unwrap().to_owned(),
        r["kind"]["kind"].as_str().unwrap().to_owned(),
        r["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap().to_owned())
            .collect(),
    )
}

fn visible(e: &mut Engine, doc: DocId, name: &str) -> bool {
    tree(e, doc)["objects"][name]["visible"].as_bool().unwrap()
}

/// Two circles, r 10 on the Top Plane and r 6 30 above it: the loft's
/// preview follows every step (smooth, ruled, a surface), its tree row is
/// a Loft with both sketches under it, hidden, and its edit gives what it
/// was told.
#[test]
fn a_lofts_preview_follows_every_step_and_its_sketches_are_used_up() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Loft");
    let low = sketch_of(&mut e, doc, "XY", vec![circle(0.0, 0.0, 10.0)]);
    let p = plane_at(&mut e, doc, 30.0);
    let high = sketch_on(&mut e, doc, &p, vec![circle(0.0, 0.0, 6.0)]);
    begin(&mut e, doc, "Loft");
    let f = create(&mut e, doc, loft(&[&low, &high], json!({})));
    // a cone: pi h (R^2 + R r + r^2) / 3
    let cone = PI * 30.0 * (100.0 + 60.0 + 36.0) / 3.0;
    assert!(
        near(volume(&mut e, doc), cone, 1e-6),
        "{}",
        volume(&mut e, doc)
    );
    let tool = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(near(tool[1][2], 30.0, 1e-6) && near(tool[1][0], 10.0, 1e-3));
    for (spec, faces_now) in [
        (loft(&[&low, &high], json!({"ruled": true})), 3),
        (loft(&[&low, &high], json!({"surface": true})), 1),
        (loft(&[&low, &high], json!({})), 3),
    ] {
        let r = update(&mut e, doc, &f, spec);
        assert_eq!(r["recompute"]["ok"], true);
        assert_eq!(faces(&shape(&mut e, doc, &f, "tool")), faces_now, "{r}");
    }
    commit(&mut e, doc);
    let (label, kind, children) = row(&mut e, doc, &f);
    assert_eq!((label.as_str(), kind.as_str()), ("Loft1", "loft"));
    assert_eq!(children, vec![low.clone(), high.clone()]);
    assert!(!visible(&mut e, doc, &low) && !visible(&mut e, doc, &high));
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["tool"], "feature.loft");
    assert_eq!(got["call"]["options"]["operation"], "add");
    assert_eq!(
        got["call"]["inputs"]["profiles"][1]["object"],
        high.as_str()
    );
    // undone, nothing; done again, the cone
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(bodies(&mut e, doc).is_empty());
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(volume(&mut e, doc), cone, 1e-6));
    // saved and opened: the same loft
    let (mut again, opened) = saved_and_opened(&mut e, doc, "loft-cone");
    assert!(near(volume(&mut again, opened), cone, 1e-6));
}

/// A surface loft is a surface body of its own: Surface-Loft, kind
/// surface, nothing merged.
#[test]
fn a_surface_loft_is_a_body_of_its_own() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Surface loft");
    boss(&mut e, doc, -20.0, -20.0, 40.0, 40.0, 10.0);
    let low = sketch_of(&mut e, doc, "XY", vec![circle(0.0, 0.0, 10.0)]);
    let p = plane_at(&mut e, doc, 30.0);
    let high = sketch_on(&mut e, doc, &p, vec![circle(0.0, 0.0, 6.0)]);
    let f = create(&mut e, doc, loft(&[&low, &high], json!({"surface": true})));
    let (label, kind, _) = row(&mut e, doc, &f);
    assert_eq!(
        (label.as_str(), kind.as_str()),
        ("Surface-Loft1", "surface_loft")
    );
    let t = tree(&mut e, doc);
    let kinds: Vec<&str> = t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, vec!["solid", "surface"]);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["options"]["result"], "surface");
    assert!(got["call"]["options"].get("operation").is_none(), "{got}");
}

/// A rectangle and a circle 40 above it: four straight curves against one
/// closed curve, so the circle starts at a corner's place, in the middle of its
/// own parameter ("Knots interval values too close").
#[test]
fn a_surface_loft_of_a_rectangle_and_a_circle_builds() {
    let line = |a: [f64; 2], b: [f64; 2]| Geometry::Line { start: a, end: b };
    let c = [[-15.0, -10.0], [15.0, -10.0], [15.0, 10.0], [-15.0, 10.0]];
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Surface loft of unlike sections");
    let low = sketch_of(
        &mut e,
        doc,
        "XY",
        (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect(),
    );
    let p = plane_at(&mut e, doc, 40.0);
    let high = sketch_on(&mut e, doc, &p, vec![circle(0.0, 0.0, 10.0)]);
    let f = create(
        &mut e,
        doc,
        loft(
            &[&low, &high],
            json!({"surface": true, "skin": {"start_tension": 1.0, "end_tension": 1.0}}),
        ),
    );
    assert_eq!(status_of(&tree(&mut e, doc), &f)["state"], "ok");
    let g = call(&mut e, "part.geometry", json!({"doc": doc}));
    let body = &g["bodies"][0];
    assert_eq!(body["solid"], false, "{g}");
    assert_eq!(body["valid"], true, "{g}");
    assert_eq!(
        body["faces"], 1,
        "corners only one section has split nothing: {g}"
    );
    // the rectangle's four, the circle's two either side of its seam, and the
    // patch's own seam
    assert_eq!(body["edges"], 7, "{g}");
    // the sides lean in by 15 at most over 40: more than a straight cylinder's
    // round the smaller section, less than a box's round the larger
    let area = body["area"].as_f64().unwrap();
    let (least, most) = (2.0 * PI * 10.0 * 40.0, 100.0 * (40.0f64.hypot(15.0)));
    assert!(area > least && area < most, "{least} < {area} < {most}");
}

/// A cut-loft from a block: Cut-Loft, its preview shows what it takes
/// away at every step.
#[test]
fn a_cut_lofts_preview_shows_what_it_takes_away() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Cut loft");
    boss(&mut e, doc, -20.0, -20.0, 40.0, 40.0, 20.0);
    let p1 = plane_at(&mut e, doc, 22.0);
    let top = sketch_on(&mut e, doc, &p1, vec![circle(0.0, 0.0, 8.0)]);
    let p2 = plane_at(&mut e, doc, 6.0);
    let low = sketch_on(&mut e, doc, &p2, vec![circle(0.0, 0.0, 3.0)]);
    begin(&mut e, doc, "Loft");
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": loft(&[&top, &low], json!({"operation": "cut"}))}),
    );
    assert_eq!(made["operation"], "cut", "{made}");
    let f = made["feature"].as_str().unwrap().to_owned();
    let removed = bounds(&shape(&mut e, doc, &f, "removed"));
    assert!(
        near(removed[1][2], 20.0, 1e-6) && near(removed[0][2], 6.0, 0.05),
        "{removed:?}"
    );
    commit(&mut e, doc);
    let (label, kind, _) = row(&mut e, doc, &f);
    assert_eq!((label.as_str(), kind.as_str()), ("Cut-Loft1", "cut_loft"));
}

/// A guide that crosses neither profile is refused in the kernel's words,
/// and a loft of one profile says it needs two.
#[test]
fn what_cannot_loft_is_refused_in_words() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Refused");
    let low = sketch_of(&mut e, doc, "XY", vec![circle(0.0, 0.0, 10.0)]);
    let p = plane_at(&mut e, doc, 30.0);
    let high = sketch_on(&mut e, doc, &p, vec![circle(0.0, 0.0, 6.0)]);
    let guide = sketch_of(&mut e, doc, "XZ", vec![line([12.0, 0.0], [9.0, 30.0])]);
    let f = create(&mut e, doc, loft(&[&low, &high], json!({})));
    let why = failure(
        &mut e,
        doc,
        &f,
        loft(
            &[&low, &high],
            json!({"guides": [{"object": guide, "element": ""}]}),
        ),
    );
    assert!(
        why.contains("does not touch profile 1"),
        "a guide that misses: {why}"
    );
    let why = failure(&mut e, doc, &f, loft(&[&low], json!({})));
    assert!(why.contains("two or more profiles"), "{why}");
}

/// A loft along a guide from the first circle's seam vertex to the
/// second's: it bulges out along the guide, its guide lit as the app
/// shows it.
#[test]
fn a_loft_follows_its_guide() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Guided");
    let low = sketch_of(&mut e, doc, "XY", vec![circle(0.0, 0.0, 10.0)]);
    let p = plane_at(&mut e, doc, 30.0);
    let high = sketch_on(&mut e, doc, &p, vec![circle(0.0, 0.0, 6.0)]);
    // an arc from (10, 0) to (6, 30) on the Front Plane, bulging out to
    // x = 14 at z = 15
    let (a, b, m) = ([10.0f64, 0.0f64], [6.0f64, 30.0f64], [14.0f64, 15.0f64]);
    let (cx, cy, r_guide) = {
        // the circle through three points
        let d = 2.0 * (a[0] * (b[1] - m[1]) + b[0] * (m[1] - a[1]) + m[0] * (a[1] - b[1]));
        let sq = |p: [f64; 2]| p[0] * p[0] + p[1] * p[1];
        let ux = (sq(a) * (b[1] - m[1]) + sq(b) * (m[1] - a[1]) + sq(m) * (a[1] - b[1])) / d;
        let uy = (sq(a) * (m[0] - b[0]) + sq(b) * (a[0] - m[0]) + sq(m) * (b[0] - a[0])) / d;
        (ux, uy, ((a[0] - ux).powi(2) + (a[1] - uy).powi(2)).sqrt())
    };
    let angle = |p: [f64; 2]| (p[1] - cy).atan2(p[0] - cx);
    let guide = sketch_of(
        &mut e,
        doc,
        "XZ",
        vec![Geometry::Arc {
            center: [cx, cy],
            radius: r_guide,
            start_angle: angle(a),
            end_angle: angle(b),
        }],
    );
    let plain = create(&mut e, doc, loft(&[&low, &high], json!({})));
    let reach = |e: &mut Engine| bounds(&shape(e, doc, &plain, "tool"))[1][0];
    assert!(reach(&mut e) < 10.0 + 1e-3);
    let r = update(
        &mut e,
        doc,
        &plain,
        loft(
            &[&low, &high],
            json!({"guides": [{"object": guide, "element": ""}]}),
        ),
    );
    assert!(
        reach(&mut e) > 13.9,
        "it bulges out along the guide: {}",
        reach(&mut e)
    );
    assert_eq!(r["refs"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["refs"][0]["element"]["object"], guide.as_str());
    // lit as the view draws it: points on the arc, close
    // enough that no chord leaves it by more than a mesh's line does, its
    // ends first and last
    let points: Vec<[f64; 3]> = r["refs"][0]["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            [
                p[0].as_f64().unwrap(),
                p[1].as_f64().unwrap(),
                p[2].as_f64().unwrap(),
            ]
        })
        .collect();
    let ends = [points[0], points[points.len() - 1]];
    assert!(
        ends.iter()
            .any(|p| near(p[0], 10.0, 1e-9) && near(p[2], 0.0, 1e-9))
            && ends
                .iter()
                .any(|p| near(p[0], 6.0, 1e-9) && near(p[2], 30.0, 1e-9)),
        "{ends:?}"
    );
    let from_centre = |p: [f64; 2]| ((p[0] - cx).powi(2) + (p[1] - cy).powi(2)).sqrt();
    for p in &points {
        assert!(
            near(from_centre([p[0], p[2]]), r_guide, 1e-6),
            "{p:?} is on the arc"
        );
    }
    for w in points.windows(2) {
        let middle = [0.5 * (w[0][0] + w[1][0]), 0.5 * (w[0][2] + w[1][2])];
        assert!(
            r_guide - from_centre(middle) < 0.05,
            "a chord by {middle:?}"
        );
    }
    let (_, _, children) = row(&mut e, doc, &plain);
    assert!(
        children.contains(&guide),
        "the guide's sketch under it: {children:?}"
    );
    // picked while the loft is edited, the guide's sketch is used up as
    // its profiles were (the kernel's `show_unused_sketches`); taken off
    // again, it shows
    assert!(!visible(&mut e, doc, &guide), "used up");
    update(&mut e, doc, &plain, loft(&[&low, &high], json!({})));
    assert!(visible(&mut e, doc, &guide), "free again");
    assert!(!visible(&mut e, doc, &low) && !visible(&mut e, doc, &high));
}

/// The guide two lofts are made each side of: an arc on the Front Plane from
/// the origin to 30 above it, 4 out half way up, as one curve or as several
/// that meet end to end.
fn bowed_guide(pieces: usize) -> Vec<Geometry> {
    let (cx, cz) = (-26.125f64, 15.0f64);
    let r = (cx * cx + cz * cz).sqrt();
    let half = cz.atan2(-cx);
    (0..pieces)
        .map(|k| Geometry::Arc {
            center: [cx, cz],
            radius: r,
            start_angle: -half + 2.0 * half * k as f64 / pieces as f64,
            end_angle: -half + 2.0 * half * (k + 1) as f64 / pieces as f64,
        })
        .collect()
}

/// Two surface lofts made each side of one guide knit into one body: each is bounded along the guide by the guide's own
/// curve, its curves joined into one where it is several, so the two have
/// one edge there whatever their own rows do. With a section half way up the
/// first, its rows are other curves than the second's; bounded each by its
/// own curve along the guide, the two lay further apart there than a Knit
/// sews, and it left two bodies. The guide is one curve or two, followed
/// from its start or from its end, and along each loft's first side or its
/// last.
#[test]
fn two_lofts_each_side_of_a_guide_knit() {
    let surface_loft = |sections: &[String], guide: &str| {
        let sections: Vec<&str> = sections.iter().map(String::as_str).collect();
        loft(
            &sections,
            json!({"surface": true, "guides": [{"object": guide, "element": ""}]}),
        )
    };
    for pieces in [1, 2] {
        for (middle, back, toward) in [
            (false, false, false),
            (true, false, false),
            (true, true, false),
            (true, false, true),
            (true, true, true),
        ] {
            let mut e = Engine::new(0);
            let doc = part(&mut e, "Each side of a guide");
            let top = plane_at(&mut e, doc, 30.0);
            let half = plane_at(&mut e, doc, 15.0);
            // a section: a line square to the guide's plane from where the
            // guide crosses its height, drawn away from the guide or to it
            let across = |x: f64, to: f64| {
                if toward {
                    line([x, to], [x, 0.0])
                } else {
                    line([x, 0.0], [x, to])
                }
            };
            let mut lofts = vec![];
            for (to, middle) in [(20.0, middle), (-20.0, false)] {
                let mut sections = vec![sketch_of(&mut e, doc, "XY", vec![across(0.0, to)])];
                if middle {
                    sections.push(sketch_on(&mut e, doc, &half, vec![across(4.0, to)]));
                }
                sections.push(sketch_on(&mut e, doc, &top, vec![across(0.0, to)]));
                if back {
                    sections.reverse();
                }
                let guide = sketch_of(&mut e, doc, "XZ", bowed_guide(pieces));
                lofts.push(create(&mut e, doc, surface_loft(&sections, &guide)));
            }
            let case = format!(
                "a guide of {pieces}, a section half way {middle}, from the top {back}, towards the guide {toward}"
            );
            assert_eq!(bodies(&mut e, doc).len(), 2, "{case}");
            let r = call(
                &mut e,
                "feature.create",
                json!({"doc": doc, "call": tool_call("feature.knit", json!({"surfaces": wholes(&lofts)}), json!({}), json!({"knit_result": "surface"}))}),
            );
            assert_eq!(r["recompute"]["ok"], true, "{case}: {r}");
            assert_eq!(bodies(&mut e, doc).len(), 1, "{case}");
            // the six edges round the two are open; the one they share is not
            assert_eq!(r["refs"].as_array().unwrap().len(), 6, "{case}: {r}");
        }
    }
}

/// A square swept up 20 and round a quarter turn of radius 10, its path a
/// sketch on the Front Plane: a Sweep of 100 (20 + 5 pi), both sketches
/// under it; made a cut of a block, its preview shows what it takes away;
/// made a surface, a surface body.
#[test]
fn a_sweep_along_a_bend_its_cut_and_its_surface() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Sweep");
    let square = sketch_of(&mut e, doc, "XY", rect(-5.0, -5.0, 10.0, 10.0));
    let path = sketch_of(
        &mut e,
        doc,
        "XZ",
        vec![
            line([0.0, 0.0], [0.0, 20.0]),
            Geometry::Arc {
                center: [10.0, 20.0],
                radius: 10.0,
                start_angle: PI / 2.0,
                end_angle: PI,
            },
        ],
    );
    let spec = |options: Value, params: Value| {
        json!({"tool": "feature.sweep", "version": 1,
               "inputs": {"profile": profile_picks(&profile(&square)),
                          "path": [{"object": path, "element": ""}]},
               "params": params, "options": options})
    };
    begin(&mut e, doc, "Sweep");
    let f = create(&mut e, doc, spec(json!({}), json!({})));
    let want = 100.0 * (20.0 + 5.0 * PI);
    assert!(
        near(volume(&mut e, doc), want, 1e-6),
        "{}",
        volume(&mut e, doc)
    );
    // a thin wall inside it: (100 - 64) along the path
    update(
        &mut e,
        doc,
        &f,
        spec(
            json!({"result": "thin", "thin_side": "inside"}),
            json!({"thickness": 1.0}),
        ),
    );
    assert!(near(volume(&mut e, doc), 36.0 * (20.0 + 5.0 * PI), 1e-6));
    update(&mut e, doc, &f, spec(json!({}), json!({})));
    commit(&mut e, doc);
    let (label, kind, children) = row(&mut e, doc, &f);
    assert_eq!((label.as_str(), kind.as_str()), ("Sweep1", "sweep"));
    assert_eq!(children, vec![square.clone(), path.clone()]);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["inputs"]["path"][0]["object"], path.as_str());
    assert_eq!(got["call"]["options"]["twist"], "none");
    // a surface of the square's curves: four faces, a body of its own
    let s = update(
        &mut e,
        doc,
        &f,
        spec(json!({"result": "surface"}), json!({})),
    );
    assert_eq!(s["recompute"]["ok"], true);
    let t = tree(&mut e, doc);
    assert_eq!(t["part"]["bodies"][0]["kind"], "surface");
    assert_eq!(row(&mut e, doc, &f).1, "surface_sweep");
}

/// A groove swept along a block's top: Cut-Sweep, what it takes away
/// shown.
#[test]
fn a_cut_sweep_takes_a_groove_out_of_a_block() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Cut sweep");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 10.0);
    let groove = sketch_of(&mut e, doc, "YZ", vec![circle(10.0, 10.0, 2.0)]);
    let p = plane_at(&mut e, doc, 10.0);
    let along = sketch_on(&mut e, doc, &p, vec![line([0.0, 10.0], [40.0, 10.0])]);
    let before = volume(&mut e, doc);
    begin(&mut e, doc, "Sweep");
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.sweep", "version": 1, "inputs": {"profile": profile_picks(&profile(&groove)), "path": [{"object": along, "element": "Geo0"}]}, "options": {"operation": "cut"}}}),
    );
    assert_eq!(made["operation"], "cut", "{made}");
    let f = made["feature"].as_str().unwrap().to_owned();
    // its mesh's bounds: within the mesh's deflection of the groove's
    let removed = bounds(&shape(&mut e, doc, &f, "removed"));
    assert!(
        near(removed[0][2], 8.0, 0.05) && near(removed[1][2], 10.0, 1e-6),
        "{removed:?}"
    );
    commit(&mut e, doc);
    // half a cylinder r 2, 40 long
    assert!(near(
        before - volume(&mut e, doc),
        0.5 * PI * 4.0 * 40.0,
        1e-6
    ));
    assert_eq!(row(&mut e, doc, &f).1, "cut_sweep");
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["inputs"]["path"][0]["element"], "Geo0");
    assert_eq!(
        got["refs"].as_array().unwrap().len(),
        1,
        "the path's curve lit"
    );
}

/// A surface extrude of an open line and a surface revolve of an arc:
/// Surface-Extrude and Surface-Revolve, surface bodies, their previews
/// following a drag.
#[test]
fn a_surface_extrude_and_revolve_are_surface_bodies() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Surfaces");
    let open = sketch_of(&mut e, doc, "XY", vec![line([0.0, 0.0], [20.0, 10.0])]);
    begin(&mut e, doc, "Extrude");
    let spec = |l: f64| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": profile_picks(&profile(&open))}, "params": {"distance": l}, "options": {"end": "blind", "result": "surface", "operation": "add"}});
    let x = create(&mut e, doc, spec(5.0));
    for l in [8.0, 12.5, 3.0] {
        update(&mut e, doc, &x, spec(l));
        assert!(near(bounds(&shape(&mut e, doc, &x, "tool"))[1][2], l, 1e-6));
    }
    // drafted, an open curve has no offset to lean to: no surface, the
    // kernel's card (FreeCAD: the tapered end is empty)
    let mut drafted = spec(3.0);
    drafted["options"]["draft"] = json!(true);
    drafted["params"]["draft"] = json!(5.0);
    let why = failure(&mut e, doc, &x, drafted);
    assert!(why.contains("The profile does not make a surface"), "{why}");
    update(&mut e, doc, &x, spec(3.0));
    commit(&mut e, doc);
    // a circle's surface drafted 10 degrees in over 6: a cone's side, its
    // top 6 tan 10 narrower
    let round = sketch_of(&mut e, doc, "XY", vec![circle(60.0, 0.0, 5.0)]);
    let cone = create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": profile_picks(&profile(&round))}, "params": {"distance": 6.0, "draft": 10.0}, "options": {"end": "blind", "draft": true, "draft_outward": false, "result": "surface", "operation": "add"}}),
    );
    let b = bounds(&shape(&mut e, doc, &cone, "tool"));
    assert!(
        near(b[1][2], 6.0, 1e-6) && near(b[1][0], 65.0, 1e-6),
        "{b:?}"
    );
    assert_eq!(row(&mut e, doc, &cone).0, "Surface-Extrude2");
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": cone}));
    assert_eq!(got["call"]["params"]["draft"], 10.0, "{got}");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(row(&mut e, doc, &x).0, "Surface-Extrude1");
    assert_eq!(row(&mut e, doc, &x).1, "surface_extrude");
    let quarter = sketch_of(
        &mut e,
        doc,
        "XZ",
        vec![Geometry::Arc {
            center: [40.0, 0.0],
            radius: 10.0,
            start_angle: 0.0,
            end_angle: PI / 2.0,
        }],
    );
    let r = create(
        &mut e,
        doc,
        json!({"tool": "feature.revolve", "version": 1, "inputs": {"profile": profile_picks(&profile(&quarter)), "axis": [{"object": "Z_Axis", "element": ""}]}, "params": {"angle": 90.0}, "options": {"result": "surface", "operation": "add"}}),
    );
    assert_eq!(row(&mut e, doc, &r).0, "Surface-Revolve1");
    let t = tree(&mut e, doc);
    let kinds: Vec<&str> = t["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, vec!["surface", "surface"]);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": r}));
    assert_eq!(got["call"]["options"]["result"], "surface");
}
