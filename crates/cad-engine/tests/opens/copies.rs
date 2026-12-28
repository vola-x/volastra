//! What takes bodies apart, joins them or copies them: faces keep their
//! makers, a face joined of one feature's pieces opens that feature, and a copied
//! face opens what was copied, the feature that copied it one click away.

use super::common::flows::*;
use super::common::*;
use super::makers::circle;
use super::table::{Part, Table};
use serde_json::{Value, json};

impl Part {
    /// A block standing apart, a body of its own.
    pub fn apart(&mut self, x: f64, y: f64, w: f64, d: f64, h: f64) -> String {
        let s = self.sketch("XY", rect(x, y, w, d));
        self.extrude(&s, h, json!({"merge": false}))
    }

    pub fn cut_bodies(&mut self, tool: Value, bodies: &[&str], gone: Value) -> String {
        self.make(tool_call(
            "feature.cut_bodies",
            json!({"tool": [tool], "bodies": objects(&bodies), "pieces": pieces(&gone)}),
            json!({}),
            json!({"mode": "standard"}),
        ))
    }

    pub fn combined(&mut self, how: &str, main: &str, bodies: &[&str]) -> String {
        self.make(tool_call(
            "feature.combine",
            json!({"main": [{"object": main}], "bodies": objects(&bodies)}),
            json!({}),
            json!({"combine": how}),
        ))
    }

    pub fn linear(
        &mut self,
        of: &str,
        what: &[&str],
        axis: &str,
        spacing: f64,
        count: u32,
    ) -> String {
        self.make(tool_call(
            "feature.linear_pattern",
            json!({(of): objects(&what), "direction": [{"object": axis}]}),
            json!({"spacing": spacing, "count": count}),
            json!({"of": of}),
        ))
    }

    pub fn circular(&mut self, of: &str, what: &[&str], axis: &str, count: u32) -> String {
        self.make(tool_call(
            "feature.circular_pattern",
            json!({(of): objects(&what), "axis": [{"object": axis}]}),
            json!({"count": count, "angle": 360.0}),
            json!({"of": of, "equal": true}),
        ))
    }

    pub fn mirror(&mut self, of: &str, what: &[&str], plane: &str, merge: bool) -> String {
        self.make(tool_call(
            "feature.mirror",
            json!({(of): objects(&what), "plane": [{"object": plane}]}),
            json!({}),
            json!({"of": of, "merge": merge}),
        ))
    }

    /// A plate with a blind round hole: Boss-Extrude1, Cut-Extrude1.
    pub fn drilled(&mut self, w: f64, d: f64, at: [f64; 2]) -> String {
        self.block(w, d, 10.0);
        let s = self.sketch_on([1.0, 1.0, 10.0], vec![circle(at[0], at[1], 3.0)]);
        self.extrude(&s, -6.0, json!({"operation": "cut"}))
    }

    /// A plate with a round boss: Boss-Extrude1, Boss-Extrude2.
    pub fn bossed(&mut self, w: f64, d: f64, at: [f64; 2]) -> String {
        self.block(w, d, 10.0);
        let s = self.sketch_on([1.0, 1.0, 10.0], vec![circle(at[0], at[1], 3.0)]);
        self.extrude(&s, 5.0, json!({}))
    }
}

pub fn cut(t: &mut Table) {
    // by a sketch, nothing deleted: two bodies, the faces between them its own
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let s = p.sketch("XY", vec![line([20.0, -5.0], [20.0, 25.0])]);
    p.cut_bodies(json!({"object": s}), &["Extrude"], json!([]));
    t.all(
        &mut p,
        "by a sketch's line, nothing deleted",
        &["Boss-Extrude1 (Sketch1) × 10", "Cut1 (Sketch2) × 2"],
    );
    // by a closed outline, its inside deleted
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let s = p.sketch("XY", vec![circle(20.0, 10.0, 4.0)]);
    p.cut_bodies(
        json!({"object": s}),
        &["Extrude"],
        json!([[20.0, 10.0, 5.0]]),
    );
    t.all(
        &mut p,
        "by a sketch's circle, its inside deleted",
        &["Boss-Extrude1 (Sketch1) × 6", "Cut1 (Sketch2) × 1"],
    );
    t.at(&mut p, "its wall", [24.0, 10.0, 5.0], "Cut1 (Sketch2)");
    // by a sketch's curve, not the sketch
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let s = p.sketch(
        "XY",
        vec![
            line([20.0, -5.0], [20.0, 25.0]),
            line([60.0, 0.0], [70.0, 0.0]),
        ],
    );
    p.cut_bodies(
        json!({"object": s, "element": "Geo0"}),
        &["Extrude"],
        json!([[30.0, 10.0, 5.0]]),
    );
    t.all(
        &mut p,
        "by one curve of a sketch, a half deleted",
        &["Boss-Extrude1 (Sketch1) × 5", "Cut1 (Sketch2) × 1"],
    );
    // by a plane
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let plane = p.plane(6.0);
    p.cut_bodies(
        json!({"object": plane}),
        &["Extrude"],
        json!([[20.0, 10.0, 8.0]]),
    );
    t.all(
        &mut p,
        "by a plane, its top deleted",
        &["Boss-Extrude1 (Sketch1) × 5", "Cut1 × 1"],
    );
    // by a surface
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let s = p.sketch("XZ", vec![line([-5.0, 6.0], [45.0, 6.0])]);
    let surface = p.extrude(&s, -30.0, json!({"result": "surface"}));
    p.cut_bodies(
        json!({"object": surface}),
        &["Extrude"],
        json!([[20.0, 10.0, 8.0]]),
    );
    // the surface's own face, and the one it left on the block
    t.all(
        &mut p,
        "by a surface, its top deleted",
        &[
            "Boss-Extrude1 (Sketch1) × 5",
            "Surface-Extrude1 (Sketch2) × 2",
        ],
    );
    // by a solid body
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let b = p.apart(10.0, 5.0, 10.0, 10.0, 30.0);
    p.cut_bodies(
        json!({"object": b}),
        &["Extrude"],
        json!([[15.0, 10.0, 5.0]]),
    );
    // the solid's own six, and the four walls it left in the block
    t.all(
        &mut p,
        "by a solid, the inside deleted",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Boss-Extrude2 (Sketch2) × 10",
        ],
    );
    t.at(
        &mut p,
        "a wall it left",
        [10.0, 10.0, 5.0],
        "Boss-Extrude2 (Sketch2)",
    );
    // Mutual
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let b = p.apart(10.0, 5.0, 10.0, 10.0, 30.0);
    p.make(tool_call(
        "feature.cut_bodies",
        json!({"bodies": objects(&["Extrude", b.as_str()]), "pieces": []}),
        json!({}),
        json!({"mode": "mutual"}),
    ));
    // four pieces; the two that are in both have undersides joined of both
    t.all(
        &mut p,
        "two bodies by each other",
        &[
            "Boss-Extrude1 (Sketch1) × 9",
            "Boss-Extrude2 (Sketch2) × 17",
            "Cut1 × 2",
        ],
    );
}

pub fn combine(t: &mut Table) {
    let two = |p: &mut Part| {
        p.block(40.0, 20.0, 10.0);
        p.apart(10.0, 5.0, 10.0, 10.0, 30.0)
    };
    let mut p = Part::new();
    let b = two(&mut p);
    p.combined("add", "Extrude", &[&b]);
    t.all(
        &mut p,
        "Add: the two undersides one face, joined of both",
        &[
            "Boss-Extrude1 (Sketch1) × 5",
            "Boss-Extrude2 (Sketch2) × 5",
            "Combine1 × 1",
        ],
    );
    let mut p = Part::new();
    let b = two(&mut p);
    p.combined("subtract", "Extrude", &[&b]);
    t.all(
        &mut p,
        "Subtract: the walls are the body's it took away",
        &["Boss-Extrude1 (Sketch1) × 6", "Boss-Extrude2 (Sketch2) × 4"],
    );
    t.at(
        &mut p,
        "a wall",
        [10.0, 10.0, 5.0],
        "Boss-Extrude2 (Sketch2)",
    );
    let mut p = Part::new();
    let b = two(&mut p);
    p.combined("common", "Extrude", &[&b]);
    t.all(
        &mut p,
        "Common",
        &[
            "Boss-Extrude1 (Sketch1) × 1",
            "Boss-Extrude2 (Sketch2) × 4",
            "Combine1 × 1",
        ],
    );
    // two halves of one feature's making, joined again
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let s = p.sketch("XY", vec![line([20.0, -5.0], [20.0, 25.0])]);
    p.cut_bodies(json!({"object": s}), &["Extrude"], json!([]));
    let bodies: Vec<String> = bodies(&mut p.e, p.doc).into_iter().map(|b| b.1).collect();
    p.combined("add", &bodies[0], &[&bodies[1]]);
    t.all(
        &mut p,
        "a block cut in two and joined again",
        &["Boss-Extrude1 (Sketch1) × 6"],
    );
}

pub fn mirror(t: &mut Table) {
    // features
    let mut p = Part::new();
    let cut = p.drilled(40.0, 20.0, [10.0, 10.0]);
    let plane = mid(&mut p, 20.0);
    p.mirror("features", &[&cut], &plane, true);
    t.all(
        &mut p,
        "a cut",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut-Extrude1 (Sketch2) × 2",
            "Mirror1 › Cut-Extrude1 (Sketch2) × 2",
        ],
    );
    t.at(
        &mut p,
        "the copy's floor",
        [30.0, 10.0, 4.0],
        "Mirror1 › Cut-Extrude1 (Sketch2)",
    );
    let mut p = Part::new();
    let boss = p.bossed(40.0, 20.0, [10.0, 10.0]);
    let plane = mid(&mut p, 20.0);
    p.mirror("features", &[&boss], &plane, true);
    t.all(
        &mut p,
        "a boss",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Boss-Extrude2 (Sketch2) × 2",
            "Mirror1 › Boss-Extrude2 (Sketch2) × 2",
        ],
    );
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let top = p.face([1.0, 1.0, 10.0]);
    let hole = p.make(hole_call(
        &top,
        &json!([[10.0, 10.0, 10.0]]),
        json!({"size": "M6", "hole": "counterbore"}),
        &json!({"end": "through_all"}),
    ));
    let plane = mid(&mut p, 20.0);
    p.mirror("features", &[&hole], &plane, true);
    t.all(
        &mut p,
        "a counterbored hole",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "M6 Counterbore1 × 3",
            "Mirror1 › M6 Counterbore1 × 3",
        ],
    );
    // bodies
    let mut p = Part::new();
    p.apart(5.0, 0.0, 10.0, 10.0, 10.0);
    p.mirror("bodies", &["Extrude"], "YZ_Plane", true);
    t.all(
        &mut p,
        "a body, its image apart",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Mirror1 › Boss-Extrude1 (Sketch1) × 6",
        ],
    );
    let mut p = Part::new();
    p.block(20.0, 10.0, 10.0);
    p.mirror("bodies", &["Extrude"], "YZ_Plane", true);
    t.all(
        &mut p,
        "a half merged with its image",
        &[
            "Boss-Extrude1 (Sketch1) × 1",
            "Mirror1 › Boss-Extrude1 (Sketch1) × 5",
        ],
    );
    t.at(
        &mut p,
        "a side, joined of the half and its image",
        [0.0, 0.0, 5.0],
        "Mirror1 › Boss-Extrude1 (Sketch1)",
    );
    // a half of two features, some of their faces joined across
    let mut p = Part::new();
    p.block(20.0, 10.0, 10.0);
    let s = p.sketch("XY", rect(0.0, 10.0, 8.0, 5.0));
    p.extrude(&s, 10.0, json!({}));
    p.mirror("bodies", &["Extrude"], "YZ_Plane", true);
    // the top and the underside were joined of both blocks, so they are the
    // second's, and the image's too
    t.all(
        &mut p,
        "a half of two features, merged",
        &[
            "Boss-Extrude1 (Sketch1) × 2",
            "Boss-Extrude2 (Sketch2) × 1",
            "Mirror1 › Boss-Extrude1 (Sketch1) × 3",
            "Mirror1 › Boss-Extrude2 (Sketch2) × 4",
        ],
    );
    // of an Import: nothing to edit in what it copied
    let mut p = Part::new();
    p.imported("opens-mirror-import");
    let body = bodies(&mut p.e, p.doc)[0].1.clone();
    let plane = mid(&mut p, -5.0);
    p.mirror("bodies", &[&body], &plane, true);
    t.all(&mut p, "an imported body", &["Import1 × 6", "Mirror1 × 6"]);
}

/// A plane square to X at `x`.
pub fn mid(p: &mut Part, x: f64) -> String {
    p.make(json!({"tool": "feature.plane", "version": 1,
        "inputs": {"refs": [{"object": "YZ_Plane"}]}, "params": {"offset": x},
        "options": {"plane_method": "offset"}}))
}

pub fn linear_pattern(t: &mut Table) {
    let mut p = Part::new();
    let cut = p.drilled(60.0, 30.0, [8.0, 8.0]);
    p.linear("features", &[&cut], "X_Axis", 12.0, 4);
    t.all(
        &mut p,
        "a cut, four of it",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut-Extrude1 (Sketch2) × 2",
            "LPattern1 › Cut-Extrude1 (Sketch2) × 6",
        ],
    );
    t.at(
        &mut p,
        "the third one's wall",
        [35.0, 8.0, 7.0],
        "LPattern1 › Cut-Extrude1 (Sketch2)",
    );
    let mut p = Part::new();
    let boss = p.bossed(60.0, 30.0, [8.0, 8.0]);
    p.linear("features", &[&boss], "X_Axis", 12.0, 4);
    t.all(
        &mut p,
        "a boss, four of it",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Boss-Extrude2 (Sketch2) × 2",
            "LPattern1 › Boss-Extrude2 (Sketch2) × 6",
        ],
    );
    // two directions, a copy left out
    let mut p = Part::new();
    let cut = p.drilled(60.0, 30.0, [8.0, 8.0]);
    let mut c = tool_call(
        "feature.linear_pattern",
        json!({"features": objects(&[&cut]), "skip": skips(&json!([[1, 1]]), false)}),
        json!({}),
        json!({"of": "features", "second": true}),
    );
    pattern_way(
        &mut c,
        &json!({"direction": {"object": "X_Axis"}, "spacing": 12.0, "count": 3}),
        ["direction", "spacing", "count"],
    );
    pattern_way(
        &mut c,
        &json!({"direction": {"object": "Y_Axis"}, "spacing": 12.0, "count": 2}),
        ["direction2", "spacing2", "count2"],
    );
    p.make(c);
    t.all(
        &mut p,
        "two directions, one copy left out",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut-Extrude1 (Sketch2) × 2",
            "LPattern1 › Cut-Extrude1 (Sketch2) × 8",
        ],
    );
    // a cut and its round, copied together with what made the plate
    let mut p = Part::new();
    p.drilled(60.0, 30.0, [8.0, 8.0]);
    let rim = p.edge([11.0, 8.0, 10.0]);
    p.make(tool_call(
        "feature.fillet",
        json!({"edges": [rim]}),
        json!({"radius": 1.0}),
        json!({"type": "fillet"}),
    ));
    p.linear("bodies", &["Extrude"], "Y_Axis", 40.0, 2);
    t.all(
        &mut p,
        "a body of three features",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut-Extrude1 (Sketch2) × 2",
            "Fillet1 × 1",
            "LPattern1 › Boss-Extrude1 (Sketch1) × 6",
            "LPattern1 › Cut-Extrude1 (Sketch2) × 2",
            "LPattern1 › Fillet1 × 1",
        ],
    );
    // along a sketch's line: the pattern's own sketch is not the cut's
    let mut p = Part::new();
    let cut = p.drilled(60.0, 30.0, [8.0, 8.0]);
    let along = p.sketch("XY", vec![line([0.0, -5.0], [10.0, -5.0])]);
    p.make(tool_call(
        "feature.linear_pattern",
        json!({"features": objects(&[&cut]), "direction": [{"object": along, "element": "Geo0"}]}),
        json!({"spacing": 12.0, "count": 2}),
        json!({"of": "features"}),
    ));
    t.all(
        &mut p,
        "along a sketch's line",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut-Extrude1 (Sketch2) × 2",
            "LPattern1 › Cut-Extrude1 (Sketch2) × 2",
        ],
    );
    // copies that run into each other: one slot, joined of copies of one cut
    let mut p = Part::new();
    p.block(60.0, 30.0, 10.0);
    let s = p.sketch_on([1.0, 1.0, 10.0], rect(5.0, 5.0, 10.0, 10.0));
    let cut = p.extrude(&s, -6.0, json!({"operation": "cut"}));
    p.linear("features", &[&cut], "X_Axis", 8.0, 4);
    // one slot: its floor and long walls joined of the pocket and its copies
    t.all(
        &mut p,
        "pockets run together",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut-Extrude1 (Sketch2) × 1",
            "LPattern1 › Cut-Extrude1 (Sketch2) × 4",
        ],
    );
    // of an Import
    let mut p = Part::new();
    p.imported("opens-pattern-import");
    let body = bodies(&mut p.e, p.doc)[0].1.clone();
    p.linear("bodies", &[&body], "Y_Axis", 40.0, 3);
    t.all(
        &mut p,
        "an imported body",
        &["Import1 × 6", "LPattern1 × 12"],
    );
}

pub fn circular_pattern(t: &mut Table) {
    let mut p = Part::new();
    let disc = p.sketch("XY", vec![circle(0.0, 0.0, 30.0)]);
    p.extrude(&disc, 8.0, json!({"merge": false}));
    let s = p.sketch_on([1.0, 1.0, 8.0], vec![circle(20.0, 0.0, 3.0)]);
    let cut = p.extrude(&s, -5.0, json!({"operation": "cut"}));
    p.circular("features", &[&cut], "Z_Axis", 6);
    t.all(
        &mut p,
        "a cut, six of it",
        &[
            "Boss-Extrude1 (Sketch1) × 3",
            "CirPattern1 › Cut-Extrude1 (Sketch2) × 10",
            "Cut-Extrude1 (Sketch2) × 2",
        ],
    );
    let mut p = Part::new();
    p.apart(10.0, 0.0, 10.0, 5.0, 5.0);
    p.circular("bodies", &["Extrude"], "Z_Axis", 4);
    t.all(
        &mut p,
        "a body, four of it",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "CirPattern1 › Boss-Extrude1 (Sketch1) × 18",
        ],
    );
    // copies left out
    let mut p = Part::new();
    p.apart(10.0, 0.0, 10.0, 5.0, 5.0);
    p.make(tool_call(
        "feature.circular_pattern",
        json!({"bodies": objects(&["Extrude"]), "axis": [{"object": "Z_Axis"}],
               "skip": skips(&json!([2]), true)}),
        json!({"count": 4, "angle": 360.0}),
        json!({"of": "bodies", "equal": true}),
    ));
    t.all(
        &mut p,
        "one copy left out",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "CirPattern1 › Boss-Extrude1 (Sketch1) × 12",
        ],
    );
}

pub fn move_bodies(t: &mut Table) {
    let moved = |way: Value| {
        let mut p = Part::new();
        p.apart(10.0, 0.0, 10.0, 5.0, 5.0);
        p.make(move_call(json!([{"object": "Extrude"}]), &way));
        p
    };
    let mut p = moved(json!({"how": "translate", "translate": [30.0, 0.0, 0.0]}));
    t.all(&mut p, "moved", &["Boss-Extrude1 (Sketch1) × 6"]);
    let mut p =
        moved(json!({"how": "translate", "translate": [30.0, 0.0, 0.0], "copy": true, "count": 2}));
    t.all(
        &mut p,
        "copied twice",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Body-Move/Copy1 › Boss-Extrude1 (Sketch1) × 12",
        ],
    );
    let mut p = moved(
        json!({"how": "rotate", "axis": {"object": "Z_Axis"}, "angle": 90.0, "copy": true, "count": 1}),
    );
    t.all(
        &mut p,
        "turned, a copy",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Body-Move/Copy1 › Boss-Extrude1 (Sketch1) × 6",
        ],
    );
}
