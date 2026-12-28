//! Lofts, sweeps and surfaces: what makes a face opens itself with the sketches
//! it uses, and what only takes a surface further leaves the rest their makers'.

use super::common::flows::*;
use super::common::*;
use super::makers::circle;
use super::situations::each_object;
use super::table::{Part, Table};
use cad_protocol::sketch::Geometry;
use serde_json::{Value, json};

impl Part {
    /// A plane `z` above the Top Plane.
    pub fn plane(&mut self, z: f64) -> String {
        self.make(json!({"tool": "feature.plane", "version": 1,
            "inputs": {"refs": [{"object": "XY_Plane"}]}, "params": {"offset": z},
            "options": {"plane_method": "offset"}}))
    }

    /// A sketch on a made plane.
    pub fn sketch_at(&mut self, plane: &str, geometry: Vec<Geometry>) -> String {
        let made = self.call(
            "sketch.create",
            json!({"support": {"on": "face", "object": plane, "element": ""}}),
        );
        let sketch = made["sketch"].as_str().expect("a sketch").to_owned();
        let ops: Vec<Value> = geometry
            .into_iter()
            .map(|g| json!({"op": "add_geometry", "geometry": g}))
            .collect();
        self.call(
            "sketch.apply",
            json!({"sketch": sketch, "name": "Draw", "ops": ops}),
        );
        sketch
    }

    /// A flat surface `w` by `d` at the origin: Surface-Extrude1 of Sketch1.
    pub fn strip(&mut self, w: f64, d: f64) -> String {
        let s = self.sketch("XZ", vec![line([0.0, 0.0], [w, 0.0])]);
        self.extrude(&s, d, json!({"result": "surface"}))
    }

    fn loft(&mut self, sketches: &[&str], options: Value) -> String {
        self.make(tool_call(
            "feature.loft",
            json!({"profiles": wholes(sketches)}),
            json!({}),
            options,
        ))
    }
}

pub fn loft(t: &mut Table) {
    let two = |p: &mut Part| {
        let a = p.sketch("XY", rect(0.0, 0.0, 20.0, 20.0));
        let plane = p.plane(30.0);
        let b = p.sketch_at(&plane, rect(5.0, 5.0, 10.0, 10.0));
        (a, b)
    };
    let mut p = Part::new();
    let (a, b) = two(&mut p);
    p.loft(&[&a, &b], json!({"operation": "add"}));
    t.all(
        &mut p,
        "through two sketches, its caps too",
        &["Loft1 (Sketch1, Sketch2) × 6"],
    );
    let mut p = Part::new();
    let (a, b) = two(&mut p);
    p.loft(&[&a, &b], json!({"result": "surface"}));
    t.all(
        &mut p,
        "a surface",
        &["Surface-Loft1 (Sketch1, Sketch2) × 4"],
    );
    let mut p = Part::new();
    let (a, b) = two(&mut p);
    p.loft(&[&a, &b], json!({"operation": "add", "ruled": true}));
    t.all(&mut p, "ruled", &["Loft1 (Sketch1, Sketch2) × 6"]);

    let mut p = Part::new();
    let (a, b) = two(&mut p);
    p.make(tool_call(
        "feature.loft",
        json!({"profiles": wholes(&[&a, &b])}),
        json!({"thickness": 1.0}),
        json!({"operation": "add", "result": "thin"}),
    ));
    t.all(&mut p, "thin", &["Loft1 (Sketch1, Sketch2) × 10"]);

    // a guide of a third sketch
    let mut p = Part::new();
    let a = p.sketch("XY", rect(0.0, 0.0, 20.0, 20.0));
    let plane = p.plane(30.0);
    let b = p.sketch_at(&plane, rect(0.0, 0.0, 20.0, 20.0));
    let guide = p.sketch("XZ", vec![line([0.0, 0.0], [0.0, 30.0])]);
    p.make(tool_call(
        "feature.loft",
        json!({"profiles": wholes(&[&a, &b]), "guides": [{"object": guide}]}),
        json!({}),
        json!({"operation": "add"}),
    ));
    t.all(
        &mut p,
        "with a guide",
        &["Loft1 (Sketch1, Sketch2, Sketch3) × 6"],
    );

    // a cut
    let mut p = Part::new();
    p.block(40.0, 40.0, 10.0);
    let a = p.sketch("XY", rect(10.0, 10.0, 20.0, 20.0));
    let plane = p.plane(10.0);
    let b = p.sketch_at(&plane, rect(15.0, 15.0, 10.0, 10.0));
    p.loft(&[&a, &b], json!({"operation": "cut"}));
    t.all(
        &mut p,
        "a cut",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut-Loft1 (Sketch2, Sketch3) × 4",
        ],
    );

    // from a face of a body, a body of its own
    let mut p = Part::new();
    p.block(20.0, 20.0, 10.0);
    let top = p.face([10.0, 10.0, 10.0]);
    let plane = p.plane(30.0);
    let b = p.sketch_at(&plane, rect(5.0, 5.0, 10.0, 10.0));
    p.make(tool_call(
        "feature.loft",
        json!({"profiles": [top, {"object": b}]}),
        json!({}),
        json!({"operation": "add", "merge": false}),
    ));
    t.all(
        &mut p,
        "from a face, a body of its own",
        &["Boss-Extrude1 (Sketch1) × 6", "Loft1 (Sketch2) × 6"],
    );

    // across model edges: no sketch
    let mut p = Part::new();
    p.strip(20.0, 10.0);
    let s = p.sketch("XZ", vec![line([0.0, 20.0], [20.0, 20.0])]);
    p.extrude(&s, 10.0, json!({"result": "surface"}));
    let (a, b) = (p.edge([10.0, 0.0, 0.0]), p.edge([10.0, 0.0, 20.0]));
    p.make(tool_call(
        "feature.loft",
        json!({"profiles": [a, b]}),
        json!({}),
        json!({"result": "surface"}),
    ));
    t.all(
        &mut p,
        "a surface across two edges of the model",
        &[
            "Surface-Extrude1 (Sketch1) × 1",
            "Surface-Extrude2 (Sketch2) × 1",
            "Surface-Loft1 × 1",
        ],
    );
}

pub fn sweep(t: &mut Table) {
    let swept = |p: &mut Part, options: Value| {
        let s = p.sketch("XY", vec![circle(0.0, 0.0, 3.0)]);
        let path = p.sketch("XZ", vec![line([0.0, 0.0], [0.0, 30.0])]);
        p.make(tool_call(
            "feature.sweep",
            json!({"profile": [{"object": s}], "path": [{"object": path}]}),
            json!({}),
            options,
        ))
    };
    let mut p = Part::new();
    swept(&mut p, json!({"operation": "add"}));
    t.all(
        &mut p,
        "a profile along a path",
        &["Sweep1 (Sketch1, Sketch2) × 3"],
    );
    let mut p = Part::new();
    swept(&mut p, json!({"result": "surface"}));
    t.all(
        &mut p,
        "a surface",
        &["Surface-Sweep1 (Sketch1, Sketch2) × 1"],
    );
    let mut p = Part::new();
    p.block(40.0, 40.0, 10.0);
    let s = p.sketch("XY", vec![circle(20.0, 20.0, 3.0)]);
    let path = p.sketch("XZ", vec![line([20.0, 0.0], [20.0, 10.0])]);
    p.make(tool_call(
        "feature.sweep",
        json!({"profile": [{"object": s}], "path": [{"object": path}]}),
        json!({}),
        json!({"operation": "cut"}),
    ));
    t.all(
        &mut p,
        "a cut",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut-Sweep1 (Sketch2, Sketch3) × 1",
        ],
    );
    // along an edge of the model: the profile's sketch alone
    let mut p = Part::new();
    p.block(40.0, 40.0, 10.0);
    let s = p.sketch("XY", vec![circle(0.0, 0.0, 2.0)]);
    let edge = p.edge([0.0, 0.0, 5.0]);
    p.make(tool_call(
        "feature.sweep",
        json!({"profile": [{"object": s}], "path": [edge]}),
        json!({}),
        json!({"operation": "cut"}),
    ));
    t.all(
        &mut p,
        "a cut along an edge",
        &["Boss-Extrude1 (Sketch1) × 6", "Cut-Sweep1 (Sketch2) × 1"],
    );
}

/// A row of a Boundary's or Velar's: a whole edge or curve.
fn curve(sketch: &str, n: u32) -> Value {
    json!({"object": sketch, "element": format!("Geo{n}")})
}

pub fn boundary(t: &mut Table) {
    let two = |p: &mut Part| {
        let a = p.sketch("XZ", vec![line([0.0, 0.0], [20.0, 0.0])]);
        let plane = p.plane(15.0);
        let b = p.sketch_at(&plane, vec![line([0.0, 10.0], [20.0, 10.0])]);
        (a, b)
    };
    let mut p = Part::new();
    let (a, b) = two(&mut p);
    p.make(tool_call(
        "feature.boundary",
        json!({"first": [curve(&a, 0), curve(&b, 0)]}),
        json!({}),
        json!({}),
    ));
    t.all(
        &mut p,
        "one direction, two sketches' curves",
        &["Boundary-Surface1 (Sketch1, Sketch2) × 1"],
    );
    // two directions, all of one sketch
    let mut p = Part::new();
    let s = p.sketch("XY", rect(0.0, 0.0, 20.0, 10.0));
    p.make(tool_call(
        "feature.boundary",
        json!({"first": [curve(&s, 0), curve(&s, 2)], "second": [curve(&s, 1), curve(&s, 3)]}),
        json!({}),
        json!({}),
    ));
    t.all(
        &mut p,
        "two directions",
        &["Boundary-Surface1 (Sketch1) × 1"],
    );
    // model edges: no sketch
    let mut p = Part::new();
    p.strip(20.0, 10.0);
    let s = p.sketch("XZ", vec![line([0.0, 20.0], [20.0, 20.0])]);
    p.extrude(&s, 10.0, json!({"result": "surface"}));
    let (a, b) = (p.edge([10.0, 0.0, 0.0]), p.edge([10.0, 0.0, 20.0]));
    p.make(tool_call(
        "feature.boundary",
        json!({"first": [a, b]}),
        json!({}),
        json!({}),
    ));
    t.all(
        &mut p,
        "between two edges of the model",
        &[
            "Boundary-Surface1 × 1",
            "Surface-Extrude1 (Sketch1) × 1",
            "Surface-Extrude2 (Sketch2) × 1",
        ],
    );
}

pub fn fill(t: &mut Table) {
    let mut p = Part::new();
    let s = p.sketch("XY", rect(0.0, 0.0, 20.0, 10.0));
    p.make(tool_call(
        "feature.velar",
        json!({"edges": (0..4).map(|n| curve(&s, n)).collect::<Vec<_>>()}),
        json!({}),
        json!({}),
    ));
    t.all(
        &mut p,
        "Velar round a sketch's curves",
        &["Velar1 (Sketch1) × 1"],
    );
    // the fill before Velar, in files from before it
    let mut old = p.reopened_with("opens-fill", "document.json", &mut |v| {
        each_object(v, &mut |m| {
            if m.get("kind") == Some(&json!("fill")) {
                m.remove("velar");
            }
        });
    });
    t.all(
        &mut old,
        "the Fill before Velar, from an older file",
        &["Velar1 (Sketch1) × 1"],
    );
    // an open box's top filled: model edges
    let mut p = Part::new();
    let s = p.sketch("XY", rect(0.0, 0.0, 20.0, 10.0));
    p.extrude(&s, 8.0, json!({"result": "surface"}));
    let edges: Vec<Value> = [
        [10.0, 0.0, 8.0],
        [20.0, 5.0, 8.0],
        [10.0, 10.0, 8.0],
        [0.0, 5.0, 8.0],
    ]
    .into_iter()
    .map(|at| p.edge(at))
    .collect();
    p.make(tool_call(
        "feature.velar",
        json!({"edges": edges}),
        json!({}),
        json!({}),
    ));
    t.all(
        &mut p,
        "Velar round edges of the model",
        &["Surface-Extrude1 (Sketch1) × 4", "Velar1 × 1"],
    );
}

pub fn thicken(t: &mut Table) {
    for (what, options, want) in [
        (
            "a surface made a solid",
            json!({"side": "side1", "thicken_op": "add"}),
            &["Thicken1 × 6"][..],
        ),
        (
            "both sides",
            json!({"side": "both", "thicken_op": "add"}),
            &["Thicken1 × 6"][..],
        ),
    ] {
        let mut p = Part::new();
        let surface = p.strip(20.0, 10.0);
        p.make(tool_call(
            "feature.thicken",
            json!({"bodies": [{"object": surface}]}),
            json!({"thickness": 2.0}),
            options,
        ));
        t.all(&mut p, what, want);
    }
    // added to and cut from a block
    for (what, op, want) in [
        (
            "added to a block",
            "add",
            &["Boss-Extrude1 (Sketch1) × 5", "Thicken1 × 5"][..],
        ),
        (
            "cut from a block",
            "cut",
            &["Boss-Extrude1 (Sketch1) × 6", "Cut-Thicken1 × 4"][..],
        ),
    ] {
        let mut p = Part::new();
        p.block(40.0, 20.0, 10.0);
        let s = p.sketch("XZ", vec![line([5.0, 12.0], [30.0, 5.0])]);
        let surface = p.extrude(&s, -15.0, json!({"result": "surface"}));
        p.make(tool_call(
            "feature.thicken",
            json!({"bodies": [{"object": surface}]}),
            json!({"thickness": 2.0}),
            json!({"side": "both", "thicken_op": op, "thicken_merge": true}),
        ));
        t.all(&mut p, what, want);
    }
}

pub fn offset_surface(t: &mut Table) {
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let top = p.face([20.0, 10.0, 10.0]);
    p.make(tool_call(
        "feature.offset_surface",
        json!({"faces": [top]}),
        json!({"distance": 5.0}),
        json!({}),
    ));
    t.all(
        &mut p,
        "a face of a block, 5 out",
        &["Boss-Extrude1 (Sketch1) × 6", "Surface-Offset1 × 1"],
    );
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let top = p.face([20.0, 10.0, 10.0]);
    p.make(tool_call(
        "feature.offset_surface",
        json!({"faces": [top]}),
        json!({"distance": 0.0}),
        json!({}),
    ));
    t.all(
        &mut p,
        "at 0, a copy",
        &["Boss-Extrude1 (Sketch1) × 6", "Surface-Offset1 × 1"],
    );
}

pub fn extend_surface(t: &mut Table) {
    for (what, how) in [("the same surface", "same_surface"), ("linear", "linear")] {
        let mut p = Part::new();
        p.strip(20.0, 10.0);
        let edge = p.edge([20.0, -5.0, 0.0]);
        p.make(tool_call(
            "feature.extend_surface",
            json!({"edges": [edge]}),
            json!({"distance": 6.0}),
            json!({"extension": how}),
        ));
        // the one face, grown: its maker's still
        t.all(&mut p, what, &["Surface-Extrude1 (Sketch1) × 1"]);
    }
}

pub fn delete_face(t: &mut Table) {
    let deleted = |option: &str| {
        let mut p = Part::new();
        p.block(40.0, 20.0, 10.0);
        let s = p.sketch_on([20.0, 10.0, 10.0], vec![circle(20.0, 10.0, 4.0)]);
        p.extrude(&s, -6.0, json!({"operation": "cut"}));
        let faces = if option == "delete" {
            vec![p.face([2.0, 2.0, 10.0])]
        } else {
            vec![p.face([24.0, 10.0, 7.0]), p.face([20.0, 10.0, 4.0])]
        };
        p.make(tool_call(
            "feature.delete_face",
            json!({"faces": faces}),
            json!({}),
            json!({"delete_option": option}),
        ));
        p
    };
    let mut p = deleted("delete");
    t.all(
        &mut p,
        "Delete",
        &["Boss-Extrude1 (Sketch1) × 5", "Cut-Extrude1 (Sketch2) × 2"],
    );
    let mut p = deleted("patch");
    t.all(
        &mut p,
        "Patch: a blind hole's two faces",
        &["Boss-Extrude1 (Sketch1) × 6"],
    );
    let mut p = deleted("fill");
    t.all(
        &mut p,
        "Fill: the same",
        &["Boss-Extrude1 (Sketch1) × 6", "Delete Face1 × 1"],
    );
}

pub fn repair_surface(t: &mut Table) {
    // a flat surface with a hole cut in it, filled back
    let mut p = Part::new();
    p.strip(40.0, 20.0);
    let s = p.sketch("XY", vec![circle(20.0, -10.0, 4.0)]);
    p.make(tool_call(
        "feature.cut_bodies",
        json!({"tool": [{"object": s}], "bodies": objects(&["Extrude"]),
               "pieces": pieces(&json!([[20.0, -10.0, 0.0]]))}),
        json!({}),
        json!({"mode": "standard"}),
    ));
    let rim = p.edge([24.0, -10.0, 0.0]);
    p.make(json!({"tool": "feature.repair_surface", "version": 1, "inputs": {"edges": [rim]}}));
    // the one face again, whole: its maker's still
    t.all(
        &mut p,
        "a hole in a surface filled back",
        &["Surface-Extrude1 (Sketch1) × 1"],
    );
}

pub fn split_surface(t: &mut Table) {
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let s = p.sketch("XY", vec![line([20.0, -5.0], [20.0, 25.0])]);
    let top = p.face([20.0, 10.0, 10.0]);
    p.make(tool_call(
        "feature.split_surface",
        json!({"sketch": [{"object": s}], "faces": [top]}),
        json!({}),
        json!({}),
    ));
    t.all(
        &mut p,
        "a block's top split by a line",
        &["Boss-Extrude1 (Sketch1) × 7"],
    );
}

pub fn knit(t: &mut Table) {
    // two flat surfaces meeting at an edge, made one sheet
    let mut p = Part::new();
    let a = p.sketch("XZ", vec![line([0.0, 0.0], [20.0, 0.0])]);
    let a = p.extrude(&a, 10.0, json!({"result": "surface"}));
    let b = p.sketch("XZ", vec![line([20.0, 0.0], [20.0, 15.0])]);
    let b = p.extrude(&b, 10.0, json!({"result": "surface"}));
    p.make(tool_call(
        "feature.knit",
        json!({"surfaces": wholes(&[a, b])}),
        json!({}),
        json!({"knit_result": "surface"}),
    ));
    t.all(
        &mut p,
        "two surfaces at an edge",
        &[
            "Surface-Extrude1 (Sketch1) × 1",
            "Surface-Extrude2 (Sketch2) × 1",
        ],
    );
    // side by side in one plane, and a box closed into a solid
    let mut p = Part::new();
    let a = p.sketch("XZ", vec![line([0.0, 0.0], [20.0, 0.0])]);
    let a = p.extrude(&a, 10.0, json!({"result": "surface"}));
    let b = p.sketch("XZ", vec![line([20.0, 0.0], [40.0, 0.0])]);
    let b = p.extrude(&b, 10.0, json!({"result": "surface"}));
    p.make(tool_call(
        "feature.knit",
        json!({"surfaces": wholes(&[a, b])}),
        json!({}),
        json!({"knit_result": "surface"}),
    ));
    t.all(
        &mut p,
        "two surfaces flush, still two faces",
        &[
            "Surface-Extrude1 (Sketch1) × 1",
            "Surface-Extrude2 (Sketch2) × 1",
        ],
    );
    let mut p = Part::new();
    let s = p.sketch("XY", rect(0.0, 0.0, 20.0, 10.0));
    let walls = p.extrude(&s, 8.0, json!({"result": "surface"}));
    let caps: Vec<String> = [0.0, 8.0]
        .into_iter()
        .map(|z| {
            let edges: Vec<Value> = [
                [10.0, 0.0, z],
                [20.0, 5.0, z],
                [10.0, 10.0, z],
                [0.0, 5.0, z],
            ]
            .into_iter()
            .map(|at| p.edge(at))
            .collect();
            p.make(tool_call(
                "feature.velar",
                json!({"edges": edges}),
                json!({}),
                json!({}),
            ))
        })
        .collect();
    p.make(tool_call(
        "feature.knit",
        json!({"surfaces": wholes(&[&walls, &caps[0], &caps[1]])}),
        json!({}),
        json!({"knit_result": "solid"}),
    ));
    // a solid closed from surfaces is the Knit's, as before ("just show the
    // knit/feature that merged them")
    t.all(&mut p, "a box closed into a solid", &["Surface-Knit1 × 6"]);
}

pub fn projected_curve(t: &mut Table) {
    let mut p = Part::new();
    p.block(5.0, 5.0, 5.0);
    let a = p.sketch("XY", vec![line([0.0, 30.0], [20.0, 40.0])]);
    let b = p.sketch("XZ", vec![line([0.0, 30.0], [20.0, 35.0])]);
    p.make(tool_call(
        "feature.projected_curve",
        json!({"sketches": wholes(&[a, b])}),
        json!({}),
        json!({}),
    ));
    t.all(
        &mut p,
        "a curve, and a block",
        &["Boss-Extrude1 (Sketch1) × 6"],
    );
}

pub fn bridge(t: &mut Table) {
    let mut p = Part::new();
    for y in [0.0, 30.0] {
        let s = p.sketch("XY", vec![line([0.0, y], [40.0, y])]);
        p.extrude(&s, 20.0, json!({"result": "surface"}));
    }
    let end = |p: &mut Part, y: f64| {
        let mut e = p.edge([0.0, y, 10.0]);
        e["choice"] = json!("tangent");
        e
    };
    let (a, b) = (end(&mut p, 0.0), end(&mut p, 30.0));
    p.make(tool_call(
        "feature.bridge_curve",
        json!({"start": [a], "end": [b]}),
        json!({"start_tension": 1.0, "end_tension": 1.0}),
        json!({}),
    ));
    t.all(
        &mut p,
        "a curve between two surfaces",
        &[
            "Surface-Extrude1 (Sketch1) × 1",
            "Surface-Extrude2 (Sketch2) × 1",
        ],
    );
}
