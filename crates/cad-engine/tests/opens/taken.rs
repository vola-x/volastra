//! A Cut and a Combine copied: what each took away or
//! added, again at each place, and what those faces open.

use super::common::flows::*;
use super::common::*;
use super::copies::mid;
use super::makers::circle;
use super::table::{Part, Table};
use serde_json::{Value, json};

/// What makes a part ready to copy: the part with its feature made, the
/// feature, and how much one copy takes off it (or puts on, below nothing).
type Make = fn(&mut Part) -> String;

/// The three that copy: a part with a block 120 by 120 by 10 round the origin
/// and `make`'s feature, three of it along X (`along` apart), four round Z, and
/// mirrored.
struct Copied {
    what: &'static str,
    make: Make,
    /// Between the copies along X, mm.
    along: f64,
    /// What the faces open and what is left, mm³: along X, round Z, mirrored.
    linear: (&'static [&'static str], f64),
    circular: (&'static [&'static str], f64),
    mirror: (&'static [&'static str], f64),
}

impl Part {
    fn table_top(&mut self) {
        let s = self.sketch("XY", rect(-60.0, -60.0, 120.0, 120.0));
        self.extrude(&s, 10.0, json!({"merge": false}));
    }

    /// The volume of its solid bodies.
    fn solids(&mut self) -> f64 {
        let m = self.call("part.mass_properties", json!({}));
        m["bodies"]
            .as_array()
            .expect("bodies")
            .iter()
            .filter_map(|b| b["volume"].as_f64())
            .sum()
    }

    /// A feature made that does not build: what it says.
    fn refused(&mut self, call: Value) -> String {
        let r = self.call("feature.create", json!({"call": call}));
        assert_eq!(r["recompute"]["ok"], false, "it built");
        text_of(&r["recompute"]["failures"][0]["message"])
            .expect("a message")
            .to_owned()
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4 * b.abs().max(1.0)
}

fn run(t: &mut Table, rows: &[Copied]) {
    for r in rows {
        for (how, (want, left)) in [
            ("along X", r.linear),
            ("round Z", r.circular),
            ("mirrored", r.mirror),
        ] {
            let mut p = Part::new();
            p.table_top();
            let f = (r.make)(&mut p);
            match how {
                "along X" => p.linear("features", &[&f], "X_Axis", r.along, 3),
                "round Z" => p.circular("features", &[&f], "Z_Axis", 4),
                _ => p.mirror("features", &[&f], "YZ_Plane", true),
            };
            t.all(&mut p, &format!("{}, {how}", r.what), want);
            let v = p.solids();
            t.holds(
                &format!("{}, {how}: {v} left, not {left}", r.what),
                near(v, left),
            );
            // and as a file keeps it
            let (e, doc) = saved_and_opened(&mut p.e, p.doc, "opens-taken");
            let mut q = Part { e, doc };
            let built = q.e.docs[&q.doc].built_anew;
            t.all(
                &mut q,
                &format!("{}, {how}, saved and opened", r.what),
                want,
            );
            t.holds(
                "nothing was built again",
                q.e.docs[&q.doc].built_anew == built,
            );
        }
    }
}

/// A hole through it at (-40, -40) by `tool`, its inside deleted.
fn hole(p: &mut Part, tool: Value) -> String {
    p.cut_bodies(tool, &["Extrude"], json!([[-40.0, -40.0, 5.0]]))
}

fn by_a_sketch(p: &mut Part) -> String {
    let s = p.sketch("XY", vec![circle(-40.0, -40.0, 4.0)]);
    hole(p, json!({"object": s}))
}

fn by_a_curve(p: &mut Part) -> String {
    // a corner off it: a right angle 10 by 10
    let s = p.sketch(
        "XY",
        vec![
            line([-65.0, -45.0], [-45.0, -65.0]),
            line([70.0, 70.0], [80.0, 80.0]),
        ],
    );
    p.cut_bodies(
        json!({"object": s, "element": "Geo0"}),
        &["Extrude"],
        json!([[-58.0, -58.0, 5.0]]),
    )
}

fn by_a_plane(p: &mut Part) -> String {
    // a slab 20 thick off its +X side
    let plane = mid(p, 40.0);
    p.cut_bodies(
        json!({"object": plane}),
        &["Extrude"],
        json!([[50.0, 0.0, 5.0]]),
    )
}

fn by_a_surface(p: &mut Part) -> String {
    let s = p.sketch("XY", vec![circle(-40.0, -40.0, 4.0)]);
    let tube = p.extrude(&s, 30.0, json!({"result": "surface"}));
    hole(p, json!({"object": tube}))
}

fn by_a_solid(p: &mut Part) -> String {
    let b = p.apart(-45.0, -45.0, 10.0, 10.0, 30.0);
    hole(p, json!({"object": b}))
}

fn by_each_other(p: &mut Part) -> String {
    // the block and a post through it: what both have is deleted from each
    let b = p.apart(-45.0, -45.0, 10.0, 10.0, 30.0);
    p.make(tool_call(
        "feature.cut_bodies",
        json!({"bodies": objects(&["Extrude", b.as_str()]),
               "pieces": pieces(&json!([[-40.0, -40.0, 5.0]]))}),
        json!({}),
        json!({"mode": "mutual"}),
    ))
}

const WHOLE: f64 = 120.0 * 120.0 * 10.0;
const ROUND: f64 = std::f64::consts::PI * 16.0 * 10.0;

pub fn cut_copied(t: &mut Table) {
    run(
        t,
        &[
            Copied {
                what: "by a sketch",
                make: by_a_sketch,
                along: 30.0,
                linear: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Cut1 (Sketch2) × 1",
                        "LPattern1 › Cut1 (Sketch2) × 2",
                    ],
                    WHOLE - 3.0 * ROUND,
                ),
                circular: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "CirPattern1 › Cut1 (Sketch2) × 3",
                        "Cut1 (Sketch2) × 1",
                    ],
                    WHOLE - 4.0 * ROUND,
                ),
                mirror: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Cut1 (Sketch2) × 1",
                        "Mirror1 › Cut1 (Sketch2) × 1",
                    ],
                    WHOLE - 2.0 * ROUND,
                ),
            },
            Copied {
                what: "by one curve, a corner",
                make: by_a_curve,
                along: 30.0,
                linear: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 8",
                        "Cut1 (Sketch2) × 1",
                        "LPattern1 › Boss-Extrude1 (Sketch1) × 2",
                        "LPattern1 › Cut1 (Sketch2) × 2",
                    ],
                    WHOLE - 3.0 * 500.0,
                ),
                circular: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "CirPattern1 › Cut1 (Sketch2) × 3",
                        "Cut1 (Sketch2) × 1",
                    ],
                    WHOLE - 4.0 * 500.0,
                ),
                mirror: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Cut1 (Sketch2) × 1",
                        "Mirror1 › Cut1 (Sketch2) × 1",
                    ],
                    WHOLE - 2.0 * 500.0,
                ),
            },
            Copied {
                what: "by a plane, a slab",
                make: by_a_plane,
                along: -10.0,
                linear: (
                    &["Boss-Extrude1 (Sketch1) × 5", "LPattern1 › Cut1 × 1"],
                    WHOLE - 40.0 * 1200.0,
                ),
                circular: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 2",
                        "CirPattern1 › Cut1 × 3",
                        "Cut1 × 1",
                    ],
                    80.0 * 80.0 * 10.0,
                ),
                mirror: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 4",
                        "Cut1 × 1",
                        "Mirror1 › Cut1 × 1",
                    ],
                    80.0 * 120.0 * 10.0,
                ),
            },
            Copied {
                what: "by a surface",
                make: by_a_surface,
                along: 30.0,
                linear: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "LPattern1 › Surface-Extrude1 (Sketch2) × 2",
                        "Surface-Extrude1 (Sketch2) × 2",
                    ],
                    WHOLE - 3.0 * ROUND,
                ),
                circular: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "CirPattern1 › Surface-Extrude1 (Sketch2) × 3",
                        "Surface-Extrude1 (Sketch2) × 2",
                    ],
                    WHOLE - 4.0 * ROUND,
                ),
                mirror: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Mirror1 › Surface-Extrude1 (Sketch2) × 1",
                        "Surface-Extrude1 (Sketch2) × 2",
                    ],
                    WHOLE - 2.0 * ROUND,
                ),
            },
            Copied {
                what: "by a solid",
                make: by_a_solid,
                along: 30.0,
                linear: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Boss-Extrude2 (Sketch2) × 10",
                        "LPattern1 › Boss-Extrude2 (Sketch2) × 8",
                    ],
                    WHOLE + 3000.0 - 3.0 * 1000.0,
                ),
                circular: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Boss-Extrude2 (Sketch2) × 10",
                        "CirPattern1 › Boss-Extrude2 (Sketch2) × 12",
                    ],
                    WHOLE + 3000.0 - 4.0 * 1000.0,
                ),
                mirror: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Boss-Extrude2 (Sketch2) × 10",
                        "Mirror1 › Boss-Extrude2 (Sketch2) × 4",
                    ],
                    WHOLE + 3000.0 - 2.0 * 1000.0,
                ),
            },
            Copied {
                what: "by each other",
                make: by_each_other,
                along: 30.0,
                linear: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 8",
                        "Boss-Extrude2 (Sketch2) × 13",
                        "Cut1 × 1",
                        "LPattern1 › Boss-Extrude2 (Sketch2) × 8",
                    ],
                    WHOLE + 2000.0 - 2.0 * 1000.0,
                ),
                circular: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 8",
                        "Boss-Extrude2 (Sketch2) × 13",
                        "CirPattern1 › Boss-Extrude2 (Sketch2) × 12",
                        "Cut1 × 1",
                    ],
                    WHOLE + 2000.0 - 3.0 * 1000.0,
                ),
                mirror: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 8",
                        "Boss-Extrude2 (Sketch2) × 13",
                        "Cut1 × 1",
                        "Mirror1 › Boss-Extrude2 (Sketch2) × 4",
                    ],
                    WHOLE + 2000.0 - 1000.0,
                ),
            },
        ],
    );
    // two pieces side by side, deleted together
    let mut p = Part::new();
    p.table_top();
    let s = p.sketch(
        "XY",
        vec![
            circle(-40.0, -40.0, 4.0),
            line([-40.0, -44.0], [-40.0, -36.0]),
        ],
    );
    let f = p.cut_bodies(
        json!({"object": s}),
        &["Extrude"],
        json!([[-42.0, -40.0, 5.0], [-38.0, -40.0, 5.0]]),
    );
    p.linear("features", &[&f], "X_Axis", 30.0, 3);
    t.all(
        &mut p,
        "two pieces side by side deleted",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut1 (Sketch2) × 1",
            "LPattern1 › Cut1 (Sketch2) × 2",
        ],
    );
    let v = p.solids();
    t.holds(
        &format!("two pieces side by side: {v}"),
        near(v, WHOLE - 3.0 * ROUND),
    );
    // two bodies cut at once, and the pattern patterned
    let mut p = Part::new();
    p.table_top();
    let s = p.sketch_on([1.0, 1.0, 10.0], rect(-60.0, -60.0, 120.0, 120.0));
    let over = p.extrude(&s, 5.0, json!({"merge": false}));
    let s = p.sketch("XY", vec![circle(-40.0, -40.0, 4.0)]);
    let f = p.cut_bodies(
        json!({"object": s}),
        &["Extrude", &over],
        json!([[-40.0, -40.0, 5.0], [-40.0, -40.0, 12.0]]),
    );
    let row = p.linear("features", &[&f], "X_Axis", 30.0, 3);
    p.linear("features", &[&row], "Y_Axis", 30.0, 2);
    t.all(
        &mut p,
        "two bodies cut at once, the pattern of it patterned",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Boss-Extrude2 (Sketch2) × 6",
            "Cut1 (Sketch3) × 2",
            "LPattern1 › Cut1 (Sketch3) × 4",
            "LPattern2 › LPattern1 › Cut1 (Sketch3) × 4",
        ],
    );
    let v = p.solids();
    t.holds(
        &format!("two bodies cut at once: {v}"),
        near(v, 1.5 * (WHOLE - 5.0 * ROUND)),
    );
    // nothing deleted, and only a surface's piece deleted
    let copies = |f: &str| {
        [
            (
                "pattern",
                tool_call(
                    "feature.linear_pattern",
                    json!({"features": objects(&[f]), "direction": [{"object": "X_Axis"}]}),
                    json!({"spacing": 10.0, "count": 2}),
                    json!({"of": "features"}),
                ),
            ),
            (
                "pattern",
                tool_call(
                    "feature.circular_pattern",
                    json!({"features": objects(&[f]), "axis": [{"object": "Z_Axis"}]}),
                    json!({"count": 2, "angle": 360.0}),
                    json!({"of": "features", "equal": true}),
                ),
            ),
            (
                "mirror",
                tool_call(
                    "feature.mirror",
                    json!({"features": objects(&[f]), "plane": [{"object": "YZ_Plane"}]}),
                    json!({}),
                    json!({"of": "features", "merge": true}),
                ),
            ),
        ]
    };
    let mut p = Part::new();
    p.table_top();
    let s = p.sketch("XY", vec![circle(-40.0, -40.0, 4.0)]);
    let f = p.cut_bodies(json!({"object": s}), &["Extrude"], json!([]));
    for (to, call) in copies(&f) {
        let said = p.refused(call);
        let want = format!("Cut1 only splits the body. Delete a piece of it to {to} the cut.");
        t.holds(&format!("a Cut that deleted nothing: {said}"), said == want);
    }
    let mut p = Part::new();
    let s = p.sketch("XZ", vec![line([0.0, 0.0], [40.0, 0.0])]);
    let sheet = p.extrude(&s, 20.0, json!({"result": "surface"}));
    let plane = mid(&mut p, 20.0);
    let cut = p.make(tool_call(
        "feature.cut_bodies",
        json!({"tool": [{"object": plane}], "bodies": objects(&[sheet.as_str()]),
               "pieces": pieces(&json!([[30.0, -10.0, 0.0]]))}),
        json!({}),
        json!({"mode": "standard"}),
    ));
    for (to, call) in copies(&cut) {
        let said = p.refused(call);
        let want =
            format!("Cut1 only deletes surfaces. Delete a piece of a solid to {to} the cut.");
        t.holds(
            &format!("a Cut that deleted a surface: {said}"),
            said == want,
        );
    }
}

/// A post through the block at (-40, -40), 10 by 10 and 30 tall.
fn post(p: &mut Part) -> String {
    p.apart(-45.0, -45.0, 10.0, 10.0, 30.0)
}

fn added(p: &mut Part) -> String {
    let b = post(p);
    p.combined("add", "Extrude", &[&b])
}

/// Body A cut out of body B.
fn subtracted(p: &mut Part) -> String {
    let b = post(p);
    p.combined("subtract", "Extrude", &[&b])
}

fn in_common(p: &mut Part) -> String {
    // all but a slab 30 thick off its +X side
    let b = p.apart(-60.0, -60.0, 90.0, 120.0, 10.0);
    p.combined("common", "Extrude", &[&b])
}

fn two_subtracted(p: &mut Part) -> String {
    let (a, b) = (post(p), p.apart(-35.0, -45.0, 5.0, 10.0, 30.0));
    p.combined("subtract", "Extrude", &[&a, &b])
}

pub fn combine_copied(t: &mut Table) {
    run(
        t,
        &[
            Copied {
                what: "Add",
                make: added,
                along: 30.0,
                linear: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 5",
                        "Boss-Extrude2 (Sketch2) × 5",
                        "LPattern1 × 1",
                        "LPattern1 › Boss-Extrude2 (Sketch2) × 10",
                    ],
                    WHOLE + 3.0 * 2000.0,
                ),
                circular: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 5",
                        "Boss-Extrude2 (Sketch2) × 5",
                        "CirPattern1 × 1",
                        "CirPattern1 › Boss-Extrude2 (Sketch2) × 15",
                    ],
                    WHOLE + 4.0 * 2000.0,
                ),
                mirror: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 5",
                        "Boss-Extrude2 (Sketch2) × 5",
                        "Mirror1 × 1",
                        "Mirror1 › Boss-Extrude2 (Sketch2) × 5",
                    ],
                    WHOLE + 2.0 * 2000.0,
                ),
            },
            Copied {
                what: "Subtract: body A cut out of body B",
                make: subtracted,
                along: 30.0,
                linear: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Boss-Extrude2 (Sketch2) × 4",
                        "LPattern1 › Boss-Extrude2 (Sketch2) × 8",
                    ],
                    WHOLE - 3.0 * 1000.0,
                ),
                circular: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Boss-Extrude2 (Sketch2) × 4",
                        "CirPattern1 › Boss-Extrude2 (Sketch2) × 12",
                    ],
                    WHOLE - 4.0 * 1000.0,
                ),
                mirror: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Boss-Extrude2 (Sketch2) × 4",
                        "Mirror1 › Boss-Extrude2 (Sketch2) × 4",
                    ],
                    WHOLE - 2.0 * 1000.0,
                ),
            },
            Copied {
                what: "Subtract of two side by side",
                make: two_subtracted,
                along: 30.0,
                linear: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Boss-Extrude2 (Sketch2) × 1",
                        "Boss-Extrude3 (Sketch3) × 1",
                        "Combine1 × 2",
                        "LPattern1 × 4",
                        "LPattern1 › Boss-Extrude2 (Sketch2) × 2",
                        "LPattern1 › Boss-Extrude3 (Sketch3) × 2",
                    ],
                    WHOLE - 3.0 * 1500.0,
                ),
                circular: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Boss-Extrude2 (Sketch2) × 1",
                        "Boss-Extrude3 (Sketch3) × 1",
                        "CirPattern1 × 6",
                        "CirPattern1 › Boss-Extrude2 (Sketch2) × 3",
                        "CirPattern1 › Boss-Extrude3 (Sketch3) × 3",
                        "Combine1 × 2",
                    ],
                    WHOLE - 4.0 * 1500.0,
                ),
                mirror: (
                    &[
                        "Boss-Extrude1 (Sketch1) × 6",
                        "Boss-Extrude2 (Sketch2) × 1",
                        "Boss-Extrude3 (Sketch3) × 1",
                        "Combine1 × 2",
                        "Mirror1 × 2",
                        "Mirror1 › Boss-Extrude2 (Sketch2) × 1",
                        "Mirror1 › Boss-Extrude3 (Sketch3) × 1",
                    ],
                    WHOLE - 2.0 * 1500.0,
                ),
            },
            Copied {
                what: "Common",
                make: in_common,
                along: -10.0,
                linear: (
                    &["Combine1 × 5", "LPattern1 › Boss-Extrude2 (Sketch2) × 1"],
                    WHOLE - 50.0 * 1200.0,
                ),
                circular: (
                    &[
                        "Boss-Extrude2 (Sketch2) × 1",
                        "CirPattern1 › Boss-Extrude2 (Sketch2) × 3",
                        "Combine1 × 2",
                    ],
                    60.0 * 60.0 * 10.0,
                ),
                mirror: (
                    &[
                        "Boss-Extrude2 (Sketch2) × 1",
                        "Combine1 × 4",
                        "Mirror1 › Boss-Extrude2 (Sketch2) × 1",
                    ],
                    60.0 * 120.0 * 10.0,
                ),
            },
        ],
    );
    // only the main body takes the copies: another body where one lands
    let mut p = Part::new();
    p.table_top();
    let f = subtracted(&mut p);
    p.apart(-15.0, -45.0, 10.0, 10.0, 30.0);
    p.linear("features", &[&f], "X_Axis", 30.0, 3);
    let v = p.solids();
    t.holds(
        &format!("another body where a copy lands: {v}"),
        near(v, WHOLE - 3000.0 + 3000.0),
    );
    let mut p = Part::new();
    p.table_top();
    let f = subtracted(&mut p);
    p.apart(35.0, -45.0, 10.0, 10.0, 30.0);
    p.mirror("features", &[&f], "YZ_Plane", true);
    let v = p.solids();
    t.holds(
        &format!("another body where the image lands: {v}"),
        near(v, WHOLE - 2000.0 + 3000.0),
    );
    // a Common that took nothing away
    let mut p = Part::new();
    p.table_top();
    let b = p.apart(-70.0, -70.0, 140.0, 140.0, 20.0);
    let f = p.combined("common", "Extrude", &[&b]);
    let said = p.refused(tool_call(
        "feature.linear_pattern",
        json!({"features": objects(&[f.as_str()]), "direction": [{"object": "X_Axis"}]}),
        json!({"spacing": 10.0, "count": 2}),
        json!({"of": "features"}),
    ));
    t.holds(
        &format!("a Common that took nothing: {said}"),
        said == "Combine1 does not remove anything from the main body, so there is nothing to pattern.",
    );
    // a pattern of a pattern of one, edited after
    let mut p = Part::new();
    p.table_top();
    let f = subtracted(&mut p);
    let row = p.linear("features", &[&f], "X_Axis", 30.0, 3);
    p.linear("features", &[&row], "Y_Axis", 30.0, 2);
    t.all(
        &mut p,
        "a pattern of the pattern of a Subtract",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Boss-Extrude2 (Sketch2) × 4",
            "LPattern1 › Boss-Extrude2 (Sketch2) × 8",
            "LPattern2 › LPattern1 › Boss-Extrude2 (Sketch2) × 8",
        ],
    );
}
