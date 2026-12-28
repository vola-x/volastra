//! What makes or changes a solid: each feature's faces open the feature itself,
//! and the faces it leaves alone open what made them.

use super::common::flows::*;
use super::common::*;
use super::table::{Part, Table};
use cad_protocol::sketch::Geometry;
use serde_json::{Value, json};

pub fn circle(x: f64, y: f64, r: f64) -> Geometry {
    Geometry::Circle {
        center: [x, y],
        radius: r,
    }
}

impl Part {
    pub fn sketch(&mut self, plane: &str, geometry: Vec<Geometry>) -> String {
        sketch_of(&mut self.e, self.doc, plane, geometry)
    }

    /// A sketch on a face of the part.
    pub fn sketch_on(&mut self, at: [f64; 3], geometry: Vec<Geometry>) -> String {
        let face = face_at(&self.e, self.doc, at);
        let made = self.call(
            "sketch.create",
            json!({"support": {"on": "face", "object": "Part", "element": face}}),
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

    pub fn extrude(&mut self, sketch: &str, distance: f64, options: Value) -> String {
        let mut o = json!({"end": "blind", "operation": "add"});
        for (k, v) in options.as_object().expect("options") {
            o[k] = v.clone();
        }
        let mut params = json!({"distance": distance});
        if o["result"] == "thin" {
            params["thickness"] = json!(2.0);
        }
        self.make(tool_call(
            "feature.extrude",
            json!({"profile": [{"object": sketch}]}),
            params,
            o,
        ))
    }

    /// A block from the origin: Boss-Extrude1 of Sketch1.
    pub fn block(&mut self, w: f64, d: f64, h: f64) -> String {
        let s = self.sketch("XY", rect(0.0, 0.0, w, d));
        self.extrude(&s, h, json!({"merge": false}))
    }

    /// A face of the part as a pick.
    pub fn face(&mut self, at: [f64; 3]) -> Value {
        json!({"object": "Part", "element": face_at(&self.e, self.doc, at)})
    }

    /// An edge of the part as a pick.
    pub fn edge(&mut self, at: [f64; 3]) -> Value {
        json!({"object": "Part", "element": edge_holding(&self.e, self.doc, at)})
    }
}

pub fn sketch(t: &mut Table) {
    let mut p = Part::new();
    p.sketch("XZ", rect(0.0, 0.0, 5.0, 5.0));
    t.all(&mut p, "a sketch alone", &[]);
    p.block(20.0, 10.0, 5.0);
    t.all(
        &mut p,
        "a sketch no feature uses, and one a block does",
        &["Boss-Extrude1 (Sketch2) × 6"],
    );
}

pub fn extrude(t: &mut Table) {
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    t.all(&mut p, "a whole sketch", &["Boss-Extrude1 (Sketch1) × 6"]);
    // a cut through it, its walls and floor its own
    let s = p.sketch_on([20.0, 10.0, 10.0], vec![circle(20.0, 10.0, 4.0)]);
    p.extrude(&s, -6.0, json!({"operation": "cut"}));
    t.all(
        &mut p,
        "a cut in it",
        &["Boss-Extrude1 (Sketch1) × 6", "Cut-Extrude1 (Sketch2) × 2"],
    );
    t.at(
        &mut p,
        "the cut's wall",
        [24.0, 10.0, 8.0],
        "Cut-Extrude1 (Sketch2)",
    );
    t.at(
        &mut p,
        "the cut's floor",
        [20.0, 10.0, 4.0],
        "Cut-Extrude1 (Sketch2)",
    );
    t.at(
        &mut p,
        "the face it is cut in",
        [2.0, 2.0, 10.0],
        "Boss-Extrude1 (Sketch1)",
    );

    // a region of a sketch: its start cap too
    let mut p = Part::new();
    let s = p.sketch("XY", {
        let mut g = rect(0.0, 0.0, 20.0, 20.0);
        g.extend(rect(5.0, 5.0, 10.0, 10.0));
        g
    });
    p.make(json!({"tool": "feature.extrude", "version": 2,
        "inputs": {"profile": [{"object": s, "element": "Region1", "inside": [10.0, 10.0]}]},
        "params": {"distance": 4.0}, "options": {"end": "blind", "operation": "add"}}));
    t.all(
        &mut p,
        "a region of a sketch",
        &["Boss-Extrude1 (Sketch1) × 6"],
    );
    t.at(
        &mut p,
        "its start cap",
        [10.0, 10.0, 0.0],
        "Boss-Extrude1 (Sketch1)",
    );

    // thin: a closed profile's band, and one line's
    let mut p = Part::new();
    let s = p.sketch("XY", rect(0.0, 0.0, 20.0, 20.0));
    p.extrude(&s, 6.0, json!({"result": "thin"}));
    t.all(
        &mut p,
        "thin, round a closed profile",
        &["Boss-Extrude1 (Sketch1) × 10"],
    );
    let mut p = Part::new();
    let s = p.sketch("XY", vec![line([0.0, 0.0], [20.0, 0.0])]);
    p.extrude(&s, 6.0, json!({"result": "thin"}));
    t.all(
        &mut p,
        "thin, along one line",
        &["Boss-Extrude1 (Sketch1) × 6"],
    );

    // drafted sides, and Direction 2
    let mut p = Part::new();
    let s = p.sketch("XY", rect(0.0, 0.0, 20.0, 20.0));
    p.make(tool_call(
        "feature.extrude",
        json!({"profile": [{"object": s}]}),
        json!({"distance": 8.0, "draft": 5.0, "second": 4.0}),
        json!({"end": "blind", "operation": "add", "draft": true, "second": true, "end2": "blind"}),
    ));
    t.all(
        &mut p,
        "with draft and Direction 2",
        &["Boss-Extrude1 (Sketch1) × 10"],
    );

    // from a flat face: no sketch of its own
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let top = p.face([20.0, 10.0, 10.0]);
    p.make(tool_call(
        "feature.extrude",
        json!({"profile": [top]}),
        json!({"distance": 5.0}),
        json!({"end": "blind", "operation": "add", "merge": false}),
    ));
    t.all(
        &mut p,
        "from a flat face, a body of its own",
        &["Boss-Extrude1 (Sketch1) × 6", "Boss-Extrude2 × 6"],
    );

    // ends that stop at something of another feature's
    let ended = |p: &mut Part, end: Value| {
        let s = p.sketch("XY", rect(5.0, 5.0, 10.0, 10.0));
        let c = tool_call(
            "feature.extrude",
            json!({"profile": [{"object": s}]}),
            json!({}),
            json!({"operation": "add", "merge": false}),
        );
        p.make(with_end(c, &end))
    };
    let high = |p: &mut Part| {
        let plane = p.make(json!({"tool": "feature.plane", "version": 1,
            "inputs": {"refs": [{"object": "XY_Plane"}]}, "params": {"offset": 20.0},
            "options": {"plane_method": "offset"}}));
        let made = p.call(
            "sketch.create",
            json!({"support": {"on": "face", "object": plane, "element": ""}}),
        );
        let s = made["sketch"].as_str().expect("a sketch").to_owned();
        let ops: Vec<Value> = rect(0.0, 0.0, 30.0, 30.0)
            .into_iter()
            .map(|g| json!({"op": "add_geometry", "geometry": g}))
            .collect();
        p.call(
            "sketch.apply",
            json!({"sketch": s, "name": "Draw", "ops": ops}),
        );
        p.extrude(&s, 5.0, json!({"merge": false}))
    };
    let two = &["Boss-Extrude1 (Sketch1) × 6", "Boss-Extrude2 (Sketch2) × 6"];
    let mut p = Part::new();
    high(&mut p);
    let under = p.face([2.0, 2.0, 20.0]);
    ended(&mut p, json!({"end": "up_to_surface", "face": under}));
    t.all(&mut p, "up to a surface", two);
    t.at(
        &mut p,
        "its end there",
        [10.0, 10.0, 20.0],
        "Boss-Extrude1 (Sketch1)",
    );
    let mut p = Part::new();
    high(&mut p);
    let under = p.face([2.0, 2.0, 20.0]);
    ended(
        &mut p,
        json!({"end": "offset_from_surface", "face": under, "offset": 3.0}),
    );
    t.all(&mut p, "offset from a surface", two);
    t.at(
        &mut p,
        "its end there",
        [10.0, 10.0, 17.0],
        "Boss-Extrude2 (Sketch2)",
    );
    let mut p = Part::new();
    let body = high(&mut p);
    ended(&mut p, json!({"end": "up_to_body", "body": body}));
    t.all(&mut p, "up to a body", two);
    let mut p = Part::new();
    high(&mut p);
    ended(&mut p, json!({"end": "up_to_next"}));
    t.all(&mut p, "up to next", two);

    // a surface
    let mut p = Part::new();
    let s = p.sketch("XY", rect(0.0, 0.0, 20.0, 20.0));
    p.extrude(&s, 6.0, json!({"result": "surface"}));
    t.all(&mut p, "a surface", &["Surface-Extrude1 (Sketch1) × 4"]);

    // one that joins its own faces to another's, flush
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let s = p.sketch("XY", rect(10.0, 5.0, 10.0, 10.0));
    p.extrude(&s, 25.0, json!({}));
    // its start lies on the block's underside: the two are one face, joined
    t.all(
        &mut p,
        "a boss merged into a block",
        &["Boss-Extrude1 (Sketch1) × 5", "Boss-Extrude2 (Sketch2) × 6"],
    );
    t.at(
        &mut p,
        "the underside, joined of both",
        [15.0, 10.0, 0.0],
        "Boss-Extrude2 (Sketch2)",
    );
}

pub fn revolve(t: &mut Table) {
    let turned = |p: &mut Part, options: Value, params: Value| {
        let s = p.sketch("XZ", rect(10.0, 0.0, 5.0, 8.0));
        p.make(tool_call(
            "feature.revolve",
            json!({"profile": [{"object": s}], "axis": [{"object": "Z_Axis"}]}),
            params,
            options,
        ))
    };
    let mut p = Part::new();
    turned(&mut p, json!({"operation": "add"}), json!({"angle": 360.0}));
    t.all(&mut p, "a whole turn", &["Revolve1 (Sketch1) × 4"]);
    let mut p = Part::new();
    turned(&mut p, json!({"operation": "add"}), json!({"angle": 90.0}));
    t.all(
        &mut p,
        "a quarter turn, its two ends",
        &["Revolve1 (Sketch1) × 6"],
    );
    let mut p = Part::new();
    turned(
        &mut p,
        json!({"operation": "add", "result": "thin"}),
        json!({"angle": 360.0, "thickness": 1.0}),
    );
    t.all(&mut p, "thin", &["Revolve1 (Sketch1) × 8"]);
    let mut p = Part::new();
    turned(
        &mut p,
        json!({"result": "surface"}),
        json!({"angle": 180.0}),
    );
    t.all(&mut p, "a surface", &["Surface-Revolve1 (Sketch1) × 4"]);

    // a region, about a line of another sketch
    let mut p = Part::new();
    let s = p.sketch("XZ", {
        let mut g = rect(10.0, 0.0, 10.0, 10.0);
        g.extend(rect(13.0, 3.0, 4.0, 4.0));
        g
    });
    let axis = p.sketch("YZ", vec![line([0.0, 0.0], [0.0, 10.0])]);
    p.make(tool_call(
        "feature.revolve",
        json!({"profile": [{"object": s, "element": "Region1", "inside": [15.0, 5.0]}],
               "axis": [{"object": axis, "element": "Geo0"}]}),
        json!({"angle": 90.0}),
        json!({"operation": "add"}),
    ));
    t.all(
        &mut p,
        "a region, about another sketch's line",
        &["Revolve1 (Sketch1, Sketch2) × 6"],
    );

    // a cut
    let mut p = Part::new();
    p.block(40.0, 40.0, 10.0);
    let s = p.sketch("XZ", rect(10.0, 4.0, 5.0, 10.0));
    p.make(tool_call(
        "feature.revolve",
        json!({"profile": [{"object": s}], "axis": [{"object": "Z_Axis"}]}),
        json!({"angle": 360.0}),
        json!({"operation": "cut"}),
    ));
    t.all(
        &mut p,
        "a cut",
        &["Boss-Extrude1 (Sketch1) × 7", "Cut-Revolve1 (Sketch2) × 3"],
    );
    t.at(
        &mut p,
        "the groove's floor",
        [8.0, 9.0, 4.0],
        "Cut-Revolve1 (Sketch2)",
    );
    t.at(
        &mut p,
        "the face it is cut in",
        [2.0, 2.0, 10.0],
        "Boss-Extrude1 (Sketch1)",
    );
}

pub fn hole(t: &mut Table) {
    let holed = |options: Value, end: Value| {
        let mut p = Part::new();
        p.block(60.0, 30.0, 12.0);
        let top = p.face([30.0, 15.0, 12.0]);
        let points = json!([[15.0, 15.0, 12.0], [45.0, 15.0, 12.0]]);
        p.make(hole_call(&top, &points, options, &end));
        p
    };
    let through = json!({"end": "through_all"});
    let mut p = holed(json!({"size": "M6"}), through.clone());
    t.all(
        &mut p,
        "two through a block",
        &["Boss-Extrude1 (Sketch1) × 6", "M6 Clearance Hole1 × 2"],
    );
    let mut p = holed(json!({"size": "M6"}), json!({"end": "blind", "depth": 6.0}));
    t.all(
        &mut p,
        "two blind",
        &["Boss-Extrude1 (Sketch1) × 6", "M6 Clearance Hole1 × 4"],
    );
    let mut p = holed(
        json!({"size": "M6", "hole": "counterbore"}),
        through.clone(),
    );
    t.all(
        &mut p,
        "two counterbored",
        &["Boss-Extrude1 (Sketch1) × 6", "M6 Counterbore1 × 6"],
    );
    let mut p = holed(
        json!({"size": "M6", "hole": "countersink"}),
        through.clone(),
    );
    t.all(
        &mut p,
        "two countersunk",
        &["Boss-Extrude1 (Sketch1) × 6", "M6 Countersink1 × 4"],
    );
    let mut p = holed(json!({"size": "M6", "hole": "tapped"}), through.clone());
    t.all(
        &mut p,
        "two tapped",
        &["Boss-Extrude1 (Sketch1) × 6", "M6x1.0 Tapped Hole1 × 2"],
    );

    // placed by a sketch's points
    let mut p = Part::new();
    p.block(60.0, 30.0, 12.0);
    let s = p.sketch_on(
        [30.0, 15.0, 12.0],
        vec![point(15.0, 15.0), point(45.0, 15.0)],
    );
    p.make(tool_call(
        "feature.hole",
        json!({"positions": [{"object": s}]}),
        json!({}),
        json!({"size": "M6", "end": "through_all"}),
    ));
    t.all(
        &mut p,
        "placed by a sketch's points",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "M6 Clearance Hole1 (Sketch2) × 2",
        ],
    );
}

fn rounded(p: &mut Part, at: [f64; 3], options: Value, params: Value) -> String {
    let edge = p.edge(at);
    p.make(tool_call(
        "feature.fillet",
        json!({"edges": [edge]}),
        params,
        options,
    ))
}

pub fn fillet(t: &mut Table) {
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    rounded(
        &mut p,
        [0.0, 0.0, 5.0],
        json!({"type": "fillet"}),
        json!({"radius": 3.0}),
    );
    t.all(
        &mut p,
        "one edge of a block",
        &["Boss-Extrude1 (Sketch1) × 6", "Fillet1 × 1"],
    );
    t.at(
        &mut p,
        "a face it trims",
        [20.0, 0.0, 5.0],
        "Boss-Extrude1 (Sketch1)",
    );
    // its corner where three meet
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let edges: Vec<Value> = [[20.0, 0.0, 10.0], [0.0, 10.0, 10.0], [0.0, 0.0, 5.0]]
        .into_iter()
        .map(|at| p.edge(at))
        .collect();
    p.make(tool_call(
        "feature.fillet",
        json!({"edges": edges}),
        json!({"radius": 3.0}),
        json!({"type": "fillet"}),
    ));
    t.all(
        &mut p,
        "three edges and their corner",
        &["Boss-Extrude1 (Sketch1) × 6", "Fillet1 × 4"],
    );
    // a round over a round
    rounded(
        &mut p,
        [20.0, 20.0, 10.0],
        json!({"type": "fillet"}),
        json!({"radius": 2.0}),
    );
    t.all(
        &mut p,
        "a second after it, meeting one of them",
        &["Boss-Extrude1 (Sketch1) × 6", "Fillet1 × 4", "Fillet2 × 3"],
    );
}

pub fn chamfer(t: &mut Table) {
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    rounded(
        &mut p,
        [0.0, 0.0, 5.0],
        json!({"type": "chamfer"}),
        json!({"size": 3.0}),
    );
    t.all(
        &mut p,
        "one edge of a block",
        &["Boss-Extrude1 (Sketch1) × 6", "Chamfer1 × 1"],
    );
    t.at(
        &mut p,
        "a face it trims",
        [20.0, 0.0, 5.0],
        "Boss-Extrude1 (Sketch1)",
    );
}

pub fn shell(t: &mut Table) {
    let shelled = |options: Value| {
        let mut p = Part::new();
        p.block(40.0, 20.0, 10.0);
        let top = p.face([20.0, 10.0, 10.0]);
        p.make(tool_call(
            "feature.shell",
            json!({"faces": [top]}),
            json!({"thickness": 2.0}),
            options,
        ));
        p
    };
    let mut p = shelled(json!({"walls": "inward"}));
    t.all(
        &mut p,
        "its top open, walls in",
        &["Boss-Extrude1 (Sketch1) × 5", "Shell1 × 6"],
    );
    t.at(
        &mut p,
        "an outer wall",
        [20.0, 0.0, 5.0],
        "Boss-Extrude1 (Sketch1)",
    );
    t.at(&mut p, "an inner wall", [20.0, 2.0, 5.0], "Shell1");
    t.at(&mut p, "the rim", [20.0, 1.0, 10.0], "Shell1");
    let mut p = shelled(json!({"walls": "outward"}));
    t.all(
        &mut p,
        "its top open, walls out",
        &["Boss-Extrude1 (Sketch1) × 5", "Shell1 × 6"],
    );
}

pub fn draft(t: &mut Table) {
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let (a, b) = (p.face([20.0, 0.0, 5.0]), p.face([0.0, 10.0, 5.0]));
    let neutral = p.face([20.0, 10.0, 0.0]);
    p.make(tool_call(
        "feature.draft",
        json!({"faces": [a, b], "neutral": [neutral]}),
        json!({"angle": 5.0}),
        json!({}),
    ));
    t.all(
        &mut p,
        "two sides of a block",
        &["Boss-Extrude1 (Sketch1) × 4", "Draft1 × 2"],
    );
}

pub fn scale(t: &mut Table) {
    for (what, uniform, params) in [
        ("uniform", true, json!({"factor": 2.0})),
        (
            "X, Y and Z apart",
            false,
            json!({"x": 1.0, "y": 2.0, "z": 3.0}),
        ),
    ] {
        let mut p = Part::new();
        p.block(40.0, 20.0, 10.0);
        p.make(tool_call(
            "feature.scale",
            json!({"bodies": [{"object": "Extrude"}]}),
            params,
            json!({"scale_about": "centroid", "uniform": uniform}),
        ));
        t.all(&mut p, what, &["Boss-Extrude1 (Sketch1) × 6"]);
    }
}

pub fn delete_body(t: &mut Table) {
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    let s = p.sketch("XY", rect(60.0, 0.0, 10.0, 10.0));
    let gone = p.extrude(&s, 5.0, json!({"merge": false}));
    p.make(tool_call(
        "feature.delete_body",
        json!({"bodies": [{"object": gone}]}),
        json!({}),
        json!({}),
    ));
    t.all(&mut p, "the other body", &["Boss-Extrude1 (Sketch1) × 6"]);
    t.all_of(
        &mut p,
        "DeleteBody",
        "removed",
        "the body it deletes, faint while it is edited",
        &["Boss-Extrude2 (Sketch2) × 6"],
    );
}

/// A STEP file of a block.
pub fn step_file(name: &str) -> std::path::PathBuf {
    let dir = scratch(name);
    let file = dir.join("Block.step");
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    p.call("part.export", json!({"path": file, "format": "step"}));
    file
}

impl Part {
    /// A block from a STEP file: Import1.
    pub fn imported(&mut self, name: &str) -> String {
        let file = step_file(name);
        self.make(tool_call(
            "feature.import",
            json!({}),
            json!({}),
            json!({"file": file}),
        ))
    }
}

pub fn import(t: &mut Table) {
    let mut p = Part::new();
    p.imported("opens-import");
    t.all(&mut p, "a STEP file's block", &["Import1 × 6"]);
    // the file read anew, and a cut made in it before and after
    let mut p = Part::new();
    let import = p.imported("opens-import-update");
    let s = p.sketch_on([1.0, 1.0, 10.0], vec![circle(20.0, 10.0, 4.0)]);
    p.extrude(&s, -6.0, json!({"operation": "cut"}));
    let cut = &["Cut-Extrude1 (Sketch1) × 2", "Import1 × 6"];
    t.all(&mut p, "a cut in it", cut);
    let mut got = p.call("feature.get", json!({"feature": import}));
    got["call"]["options"]["update_from_file"] = json!(true);
    p.call(
        "doc.transaction_begin",
        json!({"name": "Update Import1 from File"}),
    );
    p.call(
        "feature.update",
        json!({"feature": import, "call": got["call"]}),
    );
    p.call("doc.transaction_commit", json!({}));
    t.all(&mut p, "after Update from File", cut);
}

pub fn datum(t: &mut Table) {
    let mut p = Part::new();
    p.make(json!({"tool": "feature.plane", "version": 1,
        "inputs": {"refs": [{"object": "XY_Plane"}]}, "params": {"offset": 20.0},
        "options": {"plane_method": "offset"}}));
    t.all(&mut p, "a plane alone", &[]);
    p.block(40.0, 20.0, 10.0);
    t.all(
        &mut p,
        "a plane, and a block",
        &["Boss-Extrude1 (Sketch1) × 6"],
    );
}

pub fn base(t: &mut Table) {
    let mut p = Part::new();
    p.block(40.0, 20.0, 10.0);
    p.call("part.collapse", json!({}));
    t.all(&mut p, "a block made Freeform", &["Base × 6"]);
    // a copy of it: the Base has nothing to edit
    let body = bodies(&mut p.e, p.doc)[0].1.clone();
    p.linear("bodies", &[&body], "Y_Axis", 40.0, 2);
    t.all(&mut p, "and copied", &["Base × 6", "LPattern1 × 6"]);
}
