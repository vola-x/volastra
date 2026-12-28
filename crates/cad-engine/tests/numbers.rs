//! Every number of every tool follows a variable.
//!
//! A row here makes a real part and a tool's call on it. Each param of the
//! call is bound to a variable of its own as the feature is made, given back
//! by `feature.get`, changed through its variable, put back by Undo, renamed
//! with its variable, and followed still in a file saved and opened. The
//! rows together must hold every param of every contract, so a tool or a
//! param added with no row fails here, and one no variable can drive is
//! named with the reason in [`NOT_BOUND`].

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use cad_tools::{ParamKind, Tool};
use common::flows::*;
use common::*;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// The params no variable drives, each with why.
const NOT_BOUND: &[(&str, &str, &str)] = &[
    ("ref_image.new", "x1", IMAGE),
    ("ref_image.new", "y1", IMAGE),
    ("ref_image.new", "x2", IMAGE),
    ("ref_image.new", "y2", IMAGE),
    ("ref_image.new", "opacity", IMAGE),
    ("feature.loft", "start_tension", TENSION),
    ("feature.loft", "end_tension", TENSION),
    ("feature.boundary", "start_tension", TENSION),
    ("feature.boundary", "end_tension", TENSION),
    ("feature.velar", "start_tension", TENSION),
    ("feature.velar", "end_tension", TENSION),
    ("feature.bridge_curve", "start_tension", TENSION),
    ("feature.bridge_curve", "end_tension", TENSION),
];

const IMAGE: &str = "a reference image is a picture to draw over, kept by the app beside the \
                     part's looks: it makes no feature, and nothing is built from it";

const TENSION: &str = "a tension is dragged in the view, and follows no variable";

/// A part a row builds, and the tool's call on it.
struct Bench {
    e: Engine,
    doc: DocId,
}

impl Bench {
    fn new() -> Bench {
        let mut e = Engine::new(0);
        let doc = part(&mut e, "Part");
        Bench { e, doc }
    }

    fn sketch(&mut self, plane: &str, g: Vec<Geometry>) -> String {
        sketch_of(&mut self.e, self.doc, plane, g)
    }

    /// A sketch on a made plane.
    fn sketch_on(&mut self, plane: &Value, g: Vec<Geometry>) -> String {
        let support = json!({"on": "face", "object": plane["object"], "element": ""});
        let made = call(
            &mut self.e,
            "sketch.create",
            json!({"doc": self.doc, "support": support}),
        );
        let ops: Vec<Value> = g
            .into_iter()
            .map(|g| json!({"op": "add_geometry", "geometry": g}))
            .collect();
        call(
            &mut self.e,
            "sketch.apply",
            json!({"doc": self.doc, "sketch": made["sketch"], "name": "Draw", "ops": ops}),
        );
        made["sketch"].as_str().unwrap().to_owned()
    }

    fn make(&mut self, call: Value) -> String {
        create(&mut self.e, self.doc, call)
    }

    /// A block 40 by 30 by 20, its corner at the origin.
    fn block(&mut self) -> String {
        let s = self.sketch("XY", rect(0.0, 0.0, 40.0, 30.0));
        self.make(tool_call(
            "feature.extrude",
            json!({"profile": [{"object": s}]}),
            json!({"distance": 20.0}),
            json!({}),
        ))
    }

    fn body(&mut self) -> Value {
        json!({"object": bodies(&mut self.e, self.doc)[0].1})
    }

    fn face(&mut self, at: [f64; 3]) -> Value {
        json!({"object": "Part", "element": face_at(&self.e, self.doc, at)})
    }

    fn edge(&mut self, at: [f64; 3]) -> Value {
        json!({"object": "Part", "element": edge_holding(&self.e, self.doc, at)})
    }

    /// A plane `z` over the Top plane.
    fn plane(&mut self, z: f64) -> Value {
        let made = self.make(tool_call(
            "feature.plane",
            json!({"refs": [{"object": "XY_Plane"}]}),
            json!({"offset": z}),
            json!({"plane_method": "offset"}),
        ));
        json!({ "object": made })
    }

    /// A surface 20 by 10: a line along X swept along Y.
    fn strip(&mut self) -> String {
        let s = self.sketch("XZ", vec![line([0.0, 0.0], [20.0, 0.0])]);
        self.make(tool_call(
            "feature.extrude",
            json!({"profile": [{"object": s}]}),
            json!({"distance": 10.0}),
            json!({"result": "surface"}),
        ))
    }

    /// A plate 100 by 60 and 2 thick, and two flanges meeting at a corner.
    fn plate(&mut self, flanged: bool) {
        let s = self.sketch("XY", rect(0.0, 0.0, 100.0, 60.0));
        self.make(tool_call(
            "feature.base_flange",
            json!({"profile": [{"object": s}]}),
            json!({"sheet_thickness": 2.0, "radius": 3.0, "k": 0.4, "depth": 0.0}),
            json!({"sheet_side": "one"}),
        ));
        if flanged {
            let edges = [self.edge([50.0, 60.0, 2.0]), self.edge([100.0, 30.0, 2.0])];
            self.make(tool_call(
                "feature.edge_flange",
                json!({ "edges": edges }),
                json!({"length": 25.0, "angle": 90.0, "gap": 1.0}),
                json!({}),
            ));
        }
    }
}

type Row = (&'static str, fn(&mut Bench) -> Value);

/// Each tool's calls, enough of them to have every param it can.
const ROWS: &[Row] = &[
    ("extrude: from an offset, both ways, drafted", |b| {
        let s = b.sketch("XY", rect(0.0, 0.0, 40.0, 30.0));
        tool_call(
            "feature.extrude",
            json!({"profile": [{"object": s}]}),
            json!({"distance": 20.0, "start_offset": 5.0, "draft": 4.0, "second": 8.0, "draft2": 3.0}),
            json!({"start": "offset", "draft": true, "second": true, "end2": "blind", "draft2": true}),
        )
    }),
    ("extrude: short of two planes", |b| {
        let (up, down) = (b.plane(50.0), b.plane(-40.0));
        let s = b.sketch("XY", rect(0.0, 0.0, 40.0, 30.0));
        tool_call(
            "feature.extrude",
            json!({"profile": [{"object": s}], "end_face": [up], "end2_face": [down]}),
            json!({"offset": 6.0, "second_offset": 7.0}),
            json!({"end": "offset_from_surface", "second": true, "end2": "offset_from_surface"}),
        )
    }),
    ("extrude: thin, mid plane", |b| {
        let s = b.sketch("XY", rect(0.0, 0.0, 40.0, 30.0));
        tool_call(
            "feature.extrude",
            json!({"profile": [{"object": s}]}),
            json!({"distance": 20.0, "thickness": 2.0}),
            json!({"end": "mid_plane", "result": "thin"}),
        )
    }),
    ("revolve: both ways, thin", |b| {
        let s = b.sketch("XZ", rect(10.0, 0.0, 10.0, 20.0));
        tool_call(
            "feature.revolve",
            json!({"profile": [{"object": s}], "axis": [{"object": "Z_Axis"}]}),
            json!({"angle": 90.0, "second": 30.0, "thickness": 2.0}),
            json!({"end": "two_directions", "result": "thin"}),
        )
    }),
    ("sweep: thin", |b| {
        let s = b.sketch("XY", rect(-5.0, -5.0, 10.0, 10.0));
        let path = b.sketch("XZ", vec![line([0.0, 0.0], [0.0, 30.0])]);
        tool_call(
            "feature.sweep",
            json!({"profile": [{"object": s}], "path": [{"object": path}]}),
            json!({"thickness": 1.0}),
            json!({"result": "thin"}),
        )
    }),
    ("loft: thin", |b| {
        let first = b.sketch("XY", rect(-10.0, -10.0, 20.0, 20.0));
        let over = b.plane(30.0);
        let second = b.sketch_on(&over, rect(-6.0, -6.0, 12.0, 12.0));
        tool_call(
            "feature.loft",
            json!({"profiles": [{"object": first}, {"object": second}]}),
            json!({"thickness": 1.0}),
            json!({"result": "thin"}),
        )
    }),
    ("fillet", |b| {
        b.block();
        let edge = b.edge([0.0, 0.0, 10.0]);
        tool_call(
            "feature.fillet",
            json!({"edges": [edge]}),
            json!({"radius": 3.0}),
            json!({"type": "fillet"}),
        )
    }),
    ("chamfer: two distances", |b| {
        b.block();
        let edge = b.edge([0.0, 0.0, 10.0]);
        tool_call(
            "feature.fillet",
            json!({"edges": [edge]}),
            json!({"size": 3.0, "second": 4.0}),
            json!({"type": "chamfer", "chamfer_type": "two_distances"}),
        )
    }),
    ("chamfer: a distance and an angle", |b| {
        b.block();
        let edge = b.edge([0.0, 0.0, 10.0]);
        tool_call(
            "feature.fillet",
            json!({"edges": [edge]}),
            json!({"size": 3.0, "angle": 40.0}),
            json!({"type": "chamfer", "chamfer_type": "angle"}),
        )
    }),
    ("shell", |b| {
        b.block();
        let top = b.face([20.0, 15.0, 20.0]);
        tool_call(
            "feature.shell",
            json!({"faces": [top]}),
            json!({"thickness": 2.0}),
            json!({}),
        )
    }),
    ("draft", |b| {
        b.block();
        let side = b.face([0.0, 15.0, 10.0]);
        tool_call(
            "feature.draft",
            json!({"neutral": [{"object": "XY_Plane"}], "faces": [side]}),
            json!({"angle": 5.0}),
            json!({}),
        )
    }),
    ("hole", |b| {
        b.block();
        let top = b.face([20.0, 15.0, 20.0]);
        hole_call(
            &top,
            &json!([[20.0, 15.0, 20.0]]),
            json!({}),
            &json!({"end": "blind", "depth": 10.0}),
        )
    }),
    ("linear pattern: two ways", |b| {
        let block = b.block();
        tool_call(
            "feature.linear_pattern",
            json!({"features": [{"object": block}], "direction": [{"object": "X_Axis"}],
                   "direction2": [{"object": "Y_Axis"}]}),
            json!({"spacing": 60.0, "count": 2.0, "spacing2": 50.0, "count2": 2.0}),
            json!({"second": true}),
        )
    }),
    ("circular pattern", |b| {
        let block = b.block();
        tool_call(
            "feature.circular_pattern",
            json!({"features": [{"object": block}], "axis": [{"object": "Z_Axis"}]}),
            json!({"count": 3.0, "angle": 300.0}),
            json!({}),
        )
    }),
    ("move: by X, Y and Z, then turned", |b| {
        b.block();
        let body = b.body();
        tool_call(
            "feature.move_bodies",
            json!({"bodies": [body], "turn_axis": [{"object": "Z_Axis"}]}),
            json!({"dx": 5.0, "dy": 6.0, "dz": 7.0, "turn": 20.0}),
            json!({"how": "translate", "turn_after": true}),
        )
    }),
    ("move: copies along", |b| {
        b.block();
        let body = b.body();
        tool_call(
            "feature.move_bodies",
            json!({"bodies": [body], "along": [{"object": "X_Axis"}]}),
            json!({"distance": 60.0, "count": 2.0}),
            json!({"how": "along", "copy": true}),
        )
    }),
    ("move: turned about a line", |b| {
        b.block();
        let body = b.body();
        tool_call(
            "feature.move_bodies",
            json!({"bodies": [body]}),
            json!({"angle": 30.0, "from_x": 1.0, "from_y": 2.0, "from_z": 3.0,
                   "to_x": 4.0, "to_y": 5.0, "to_z": 16.0}),
            json!({"how": "rotate", "about": "line"}),
        )
    }),
    ("scale: one factor", |b| {
        b.block();
        let body = b.body();
        tool_call(
            "feature.scale",
            json!({"bodies": [body]}),
            json!({"factor": 2.0}),
            json!({"uniform": true}),
        )
    }),
    ("scale: X, Y and Z along a line", |b| {
        b.block();
        let body = b.body();
        tool_call(
            "feature.scale",
            json!({"bodies": [body]}),
            json!({"x": 2.0, "y": 1.5, "z": 1.2, "from_x": 1.0, "from_y": 2.0, "from_z": 3.0,
                   "to_x": 14.0, "to_y": 5.0, "to_z": 6.0}),
            json!({"uniform": false, "scale_about": "line"}),
        )
    }),
    ("plane: offset", |_| {
        tool_call(
            "feature.plane",
            json!({"refs": [{"object": "XY_Plane"}]}),
            json!({"offset": 20.0}),
            json!({"plane_method": "offset"}),
        )
    }),
    ("plane: at an angle", |_| {
        tool_call(
            "feature.plane",
            json!({"refs": [{"object": "XY_Plane"}, {"object": "X_Axis"}]}),
            json!({"angle": 30.0}),
            json!({"plane_method": "angle"}),
        )
    }),
    ("velar: relaxed", |b| {
        let s = b.sketch("XY", rect(0.0, 0.0, 20.0, 10.0));
        let guide = b.sketch("XZ", vec![line([5.0, 1.0], [15.0, 1.0])]);
        let edges: Vec<Value> = (0..4)
            .map(|n| json!({"object": s, "element": format!("Geo{n}")}))
            .collect();
        tool_call(
            "feature.velar",
            json!({"edges": edges, "guides": [{"object": guide, "element": "Geo0"}]}),
            json!({"relax_within": 0.5}),
            json!({"relax": true}),
        )
    }),
    ("thicken", |b| {
        let surface = b.strip();
        tool_call(
            "feature.thicken",
            json!({"bodies": [{"object": surface}]}),
            json!({"thickness": 2.0}),
            json!({"side": "side1", "thicken_op": "add"}),
        )
    }),
    ("offset surface", |b| {
        b.block();
        let top = b.face([20.0, 15.0, 20.0]);
        tool_call(
            "feature.offset_surface",
            json!({"faces": [top]}),
            json!({"distance": 5.0}),
            json!({}),
        )
    }),
    ("extend surface", |b| {
        b.strip();
        let edge = b.edge([20.0, -5.0, 0.0]);
        tool_call(
            "feature.extend_surface",
            json!({"edges": [edge]}),
            json!({"distance": 6.0}),
            json!({"extension": "linear"}),
        )
    }),
    ("base flange", |b| {
        let s = b.sketch(
            "XY",
            vec![
                line([0.0, 0.0], [60.0, 0.0]),
                line([60.0, 0.0], [60.0, 40.0]),
            ],
        );
        tool_call(
            "feature.base_flange",
            json!({"profile": [{"object": s}]}),
            json!({"sheet_thickness": 2.0, "radius": 3.0, "k": 0.4, "depth": 30.0}),
            json!({"sheet_side": "one"}),
        )
    }),
    ("edge flange", |b| {
        b.plate(false);
        let edge = b.edge([50.0, 60.0, 2.0]);
        tool_call(
            "feature.edge_flange",
            json!({"edges": [edge]}),
            json!({"length": 25.0, "angle": 80.0, "radius": 4.0, "start_offset": 10.0,
                   "end_offset": 12.0, "relief_width": 3.0, "relief_depth": 3.5, "gap": 1.0}),
            json!({"relief": "rectangular"}),
        )
    }),
    ("hem", |b| {
        b.plate(false);
        let edge = b.edge([50.0, 60.0, 2.0]);
        tool_call(
            "feature.hem",
            json!({"edges": [edge]}),
            json!({"length": 12.0, "hem_gap": 2.0, "hem_radius": 3.0, "hem_angle": 200.0,
                   "start_offset": 10.0, "end_offset": 12.0}),
            json!({"hem_kind": "teardrop"}),
        )
    }),
    ("break corner", |b| {
        b.plate(false);
        let corner = b.edge([100.0, 60.0, 1.0]);
        tool_call(
            "feature.break_corner",
            json!({"edges": [corner]}),
            json!({"size": 8.0}),
            json!({"corner_kind": "round"}),
        )
    }),
    ("corner relief", |b| {
        b.plate(true);
        let corner = b.edge([93.0, 53.0, 1.0]);
        tool_call(
            "feature.corner_relief",
            json!({"corners": [corner]}),
            json!({"relief_size": 4.0}),
            json!({"relief_shape": "circular"}),
        )
    }),
    ("bend notch", |b| {
        b.plate(true);
        let h = 5.0 * std::f64::consts::FRAC_1_SQRT_2;
        let bend = b.face([50.0, 55.0 + h, 5.0 - h]);
        tool_call(
            "feature.bend_notch",
            json!({"bends": [bend]}),
            json!({"notch_depth": 1.5}),
            json!({"notch_shape": "v"}),
        )
    }),
    ("sketched bend", |b| {
        b.plate(false);
        let s = b.sketch("XY", vec![line([-5.0, 30.0], [105.0, 30.0])]);
        tool_call(
            "feature.sketched_bend",
            json!({"profile": [{"object": s}]}),
            json!({"angle": 80.0, "radius": 4.0}),
            json!({}),
        )
    }),
    ("jog", |b| {
        b.plate(false);
        let s = b.sketch("XY", vec![line([-5.0, 30.0], [105.0, 30.0])]);
        tool_call(
            "feature.jog",
            json!({"profile": [{"object": s}]}),
            json!({"jog_offset": 14.0, "angle": 80.0, "radius": 4.0}),
            json!({}),
        )
    }),
    ("closed corner", |b| {
        b.plate(true);
        // the end of the wall on the right, the gap off the other
        let end = b.face([99.0, 58.0 - std::f64::consts::FRAC_1_SQRT_2, 15.0]);
        tool_call(
            "feature.closed_corner",
            json!({"faces": [end]}),
            json!({"gap": 0.5}),
            json!({"corner_meet": "overlap"}),
        )
    }),
];

/// Every contract with a param, the assembly's and the app's own among them.
fn contracts() -> Vec<&'static Tool> {
    cad_tools::ALL
        .iter()
        .chain(cad_tools::OWN_PANEL)
        .chain(&[
            &cad_tools::LINEAR_COMPONENT_PATTERN,
            &cad_tools::CIRCULAR_COMPONENT_PATTERN,
        ])
        .copied()
        .filter(|t| !t.params.is_empty())
        .collect()
}

fn is_count(tool: &str, param: &str) -> bool {
    contracts()
        .iter()
        .find(|t| t.id == tool)
        .and_then(|t| t.params.iter().find(|p| p.id == param))
        .is_some_and(|p| p.kind == ParamKind::Count)
}

fn set_variable(e: &mut Engine, doc: DocId, name: &str, value: f64) -> Value {
    call(
        e,
        "variable.set",
        json!({"doc": doc, "name": name, "expression": value.to_string()}),
    )
}

fn got(e: &mut Engine, doc: DocId, f: &str) -> Value {
    call(e, "feature.get", json!({"doc": doc, "feature": f}))
}

fn same(a: &Value, b: f64) -> bool {
    a.as_f64().is_some_and(|a| (a - b).abs() < 1e-9)
}

/// A row, start to end; what it bound, or what went wrong.
fn follow(name: &str, row: fn(&mut Bench) -> Value) -> Result<(String, Vec<String>), String> {
    let mut b = Bench::new();
    let asked = row(&mut b);
    let tool = asked["tool"].as_str().expect("a tool").to_owned();
    let params: Map<String, Value> = asked["params"].as_object().expect("params").clone();
    let (doc, e) = (b.doc, &mut b.e);
    let variable = |p: &str| format!("v_{p}");
    let mut expressions = Map::new();
    for (p, v) in &params {
        set_variable(e, doc, &variable(p), v.as_f64().expect("a number"));
        expressions.insert(p.clone(), json!(format!("=v_{p}")));
    }
    let expressions = Value::Object(expressions);
    let made = e
        .handle(
            "feature.create",
            json!({"doc": doc, "call": asked, "expressions": expressions}),
        )
        .map_err(|why| format!("{name}: refused: {}", why.message))?
        .0;
    if made["recompute"]["ok"] != true {
        return Err(format!("{name}: {}", made["recompute"]["failures"]));
    }
    let f = made["feature"].as_str().expect("a feature").to_owned();
    let start = got(e, doc, &f);
    if start["expressions"] != expressions {
        return Err(format!(
            "{name}: bound {expressions}, given back {}",
            start["expressions"]
        ));
    }
    let mut wrong = vec![];
    for (p, was) in &params {
        let was = was.as_f64().expect("a number");
        if !same(&start["call"]["params"][p], was) {
            wrong.push(format!("{p} is {} not {was}", start["call"]["params"][p]));
        }
        let now = if is_count(&tool, p) {
            was + 1.0
        } else {
            was * 1.02
        };
        let t = set_variable(e, doc, &variable(p), now);
        let status = status_of(&t, &f);
        let after = got(e, doc, &f);
        for (q, v) in &params {
            let want = if q == p { now } else { v.as_f64().unwrap() };
            if !same(&after["call"]["params"][q], want) {
                wrong.push(format!(
                    "v_{p} at {now}: {q} is {} not {want} ({status})",
                    after["call"]["params"][q]
                ));
            }
        }
        call(e, "doc.undo", json!({"doc": doc}));
        if got(e, doc, &f)["call"] != start["call"] {
            wrong.push(format!("{p}: Undo did not put it back"));
        }
    }
    // a variable followed is not deleted, and renamed is renamed where it is
    // followed
    let first = params.keys().next().expect("a param").clone();
    if e.handle(
        "variable.delete",
        json!({"doc": doc, "names": [variable(&first)]}),
    )
    .is_ok()
    {
        wrong.push(format!("{first}: its variable was deleted under it"));
    }
    call(
        e,
        "variable.rename",
        json!({"doc": doc, "from": variable(&first), "to": "renamed"}),
    );
    if got(e, doc, &f)["expressions"][&first] != "=renamed" {
        wrong.push(format!("{first}: renamed, its expression is not"));
    }
    // saved and opened, it follows still
    let slug: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let (mut again, opened) = saved_and_opened(e, doc, &format!("numbers-{slug}"));
    if got(&mut again, opened, &f)["expressions"] != got(e, doc, &f)["expressions"] {
        wrong.push("opened, it is bound otherwise".into());
    }
    let was = params[&first].as_f64().unwrap();
    let now = if is_count(&tool, &first) {
        was + 1.0
    } else {
        was * 1.02
    };
    set_variable(&mut again, opened, "renamed", now);
    if !same(&got(&mut again, opened, &f)["call"]["params"][&first], now) {
        wrong.push(format!("{first}: opened, it does not follow"));
    }
    match wrong.is_empty() {
        true => Ok((tool, params.keys().cloned().collect())),
        false => Err(format!("{name}: {}", wrong.join("; "))),
    }
}

/// A mate's distance, angle and limits and a component pattern's values, bound by
/// the assembly's own requests: (contract, param) of each that followed.
fn assembly() -> Vec<(String, String)> {
    let dir = scratch("numbers-assembly");
    let mut p = Engine::new(0);
    let doc = part(&mut p, "Block");
    boss(&mut p, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let file = dir.join("block.vola");
    call(&mut p, "doc.save", json!({"doc": doc, "path": file}));
    let mut out = vec![];
    let datum = |c: &str, d: &str| json!({"component": c, "element": "", "datum": d});
    // a new assembly of two of it: itself, its components
    let two = |e: &mut Engine| -> (DocId, String, [String; 2]) {
        let v = call(e, "doc.new", json!({"label": "Two", "assembly": true}));
        let doc: DocId = serde_json::from_value(v["id"].clone()).unwrap();
        let [a, b] = [0, 1].map(|_| {
            let r = call(
                e,
                "assembly.insert",
                json!({"doc": doc, "source": {"path": file}}),
            );
            r["made"].as_str().unwrap().to_owned()
        });
        let own = tree(e, doc)["assembly"]["name"]
            .as_str()
            .unwrap()
            .to_owned();
        (doc, own, [a, b])
    };
    let mut e = Engine::new(1);
    for (kind, was, now) in [("distance", 40.0, 55.0), ("angle", 30.0, 50.0)] {
        let (doc, _, [a, b]) = two(&mut e);
        set_variable(&mut e, doc, "v", was);
        let made = call(
            &mut e,
            "assembly.mate_create",
            mate_params(json!({"doc": doc, "spec": {
                "kind": kind, "value": was, "expression": "=v",
                "first": datum(&a, "top_plane"), "second": datum(&b, "top_plane")}})),
        );
        let made = made["made"].as_str().unwrap().to_owned();
        let t = set_variable(&mut e, doc, "v", now);
        let mate = t["assembly"]["mates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == made.as_str())
            .unwrap();
        if same(&mate["value"], now) && mate["expression"] == "=v" {
            out.push((cad_tools::MATE.id.to_owned(), kind.to_owned()));
        }
    }
    for kind in ["distance", "angle"] {
        let (doc, _, [a, b]) = two(&mut e);
        set_variable(&mut e, doc, "lo", 10.0);
        set_variable(&mut e, doc, "hi", 80.0);
        let made = call(
            &mut e,
            "assembly.mate_create",
            mate_params(json!({"doc": doc, "spec": {
                "kind": kind, "value": 40.0,
                "limits": {"least": [10.0, "=lo"], "most": [80.0, "=hi"]},
                "first": datum(&a, "top_plane"), "second": datum(&b, "top_plane")}})),
        );
        let made = made["made"].as_str().unwrap().to_owned();
        set_variable(&mut e, doc, "lo", 12.0);
        let t = set_variable(&mut e, doc, "hi", 85.0);
        let mates = t["assembly"]["mates"].as_array().unwrap();
        let mate = mates.iter().find(|m| m["name"] == made.as_str()).unwrap();
        for (end, now) in [("least", 12.0), ("most", 85.0)] {
            if same(&mate["limits"][end], now) {
                out.push((cad_tools::MATE.id.to_owned(), format!("{kind}_{end}")));
            }
        }
    }
    for (tool, kind, size, axis) in [
        (
            &cad_tools::LINEAR_COMPONENT_PATTERN,
            "linear",
            "spacing",
            "x_axis",
        ),
        (
            &cad_tools::CIRCULAR_COMPONENT_PATTERN,
            "circular",
            "angle",
            "z_axis",
        ),
    ] {
        let (doc, own, [a, _]) = two(&mut e);
        set_variable(&mut e, doc, "v", 40.0);
        set_variable(&mut e, doc, "n", 3.0);
        let linear = kind == "linear";
        let mut p = json!({"doc": doc, "seeds": [a], "how": {"kind": kind, size: 40.0, "count": 3},
                   "along": datum(&own, axis), "expressions": {"count": "=n", size: "=v"}});
        if linear {
            // and across it
            p["how"]["rows"] = json!({"spacing": 40.0, "count": 3});
            p["across"] = datum(&own, "y_axis");
            p["expressions"]["count2"] = json!("=n");
            p["expressions"]["spacing2"] = json!("=v");
        }
        call(&mut e, "assembly.pattern", p);
        set_variable(&mut e, doc, "v", 50.0);
        let t = set_variable(&mut e, doc, "n", 5.0);
        let how = &t["assembly"]["patterns"][0]["how"];
        for (param, now) in [(size, 50.0), ("count", 5.0)] {
            if same(&how[param], now) {
                out.push((tool.id.to_owned(), param.to_owned()));
            }
            if linear && same(&how["rows"][param], now) {
                out.push((tool.id.to_owned(), format!("{param}2")));
            }
        }
    }
    out
}

#[test]
fn every_number_of_every_tool_follows_a_variable() {
    let done: Vec<Result<(String, Vec<String>), String>> = std::thread::scope(|s| {
        ROWS.iter()
            .map(|(name, row)| s.spawn(move || follow(name, *row)))
            .collect::<Vec<_>>()
            .into_iter()
            .zip(ROWS)
            .map(|(t, (name, _))| {
                t.join()
                    .unwrap_or_else(|_| Err(format!("{name}: panicked, as said above")))
            })
            .collect()
    });
    let mut held: BTreeSet<(String, String)> = NOT_BOUND
        .iter()
        .map(|(t, p, _)| ((*t).to_owned(), (*p).to_owned()))
        .collect();
    held.extend(assembly());
    let mut wrong: Vec<String> = vec![];
    for d in done {
        match d {
            Ok((tool, params)) => held.extend(params.into_iter().map(|p| (tool.clone(), p))),
            Err(why) => wrong.push(why),
        }
    }
    for t in contracts() {
        for p in t.params {
            if !held.contains(&(t.id.to_owned(), p.id.to_owned())) {
                wrong.push(format!(
                    "{}'s {} is not bound here: list it in `Feature::numbers` and give it a row, \
                     or name it in NOT_BOUND with why",
                    t.id, p.id
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// A distance bound, then an end that is no distance: the expression has
/// nothing to drive and is left out, never the feature refused.
#[test]
fn a_bound_distance_is_left_out_under_an_end_that_is_none() {
    let mut b = Bench::new();
    let s = b.sketch("XY", rect(0.0, 0.0, 40.0, 30.0));
    let up = b.plane(50.0);
    let (doc, e) = (b.doc, &mut b.e);
    set_variable(e, doc, "d", 12.0);
    let made = call(
        e,
        "feature.create",
        json!({"doc": doc, "expressions": {"distance": "=d"},
               "call": tool_call("feature.extrude", json!({"profile": [{"object": s}]}),
                                 json!({"distance": 12.0}), json!({}))}),
    );
    let f = made["feature"].as_str().unwrap().to_owned();
    let r = call(
        e,
        "feature.update",
        json!({"doc": doc, "feature": f, "expressions": {"distance": "=d"},
               "call": tool_call("feature.extrude",
                                 json!({"profile": [{"object": s}], "end_face": [up]}),
                                 json!({"distance": 12.0}), json!({"end": "up_to_surface"}))}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert!((volume(e, doc) - 40.0 * 30.0 * 50.0).abs() < 1e-3);
    assert!(
        got(e, doc, &f)
            .get("expressions")
            .is_none_or(|x| x == &json!({}))
    );
}

/// An extrude's start offset in two configurations, each with its own value
/// of the variable it follows: what `Vary by Configuration` makes.
#[test]
fn a_start_offset_varies_by_configuration() {
    let mut b = Bench::new();
    let s = b.sketch("XY", rect(0.0, 0.0, 40.0, 30.0));
    let (doc, e) = (b.doc, &mut b.e);
    set_variable(e, doc, "stretch", 5.0);
    call(
        e,
        "feature.create",
        json!({"doc": doc, "expressions": {"start_offset": "=100 + stretch"},
               "call": tool_call("feature.extrude", json!({"profile": [{"object": s}]}),
                                 json!({"distance": 20.0, "start_offset": 105.0}),
                                 json!({"start": "offset"}))}),
    );
    let foot = |e: &mut Engine| bounds(&shape(e, doc, "Part", "result"))[0][2];
    assert!((foot(e) - 105.0).abs() < 1e-6);
    let t = call(e, "configuration.add", json!({"doc": doc, "name": "Long"}));
    let ids: Vec<u64> = t["part"]["configurations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_u64().unwrap())
        .collect();
    call(
        e,
        "configuration.set_value",
        json!({"doc": doc, "id": ids[1], "variable": "stretch", "expression": "40"}),
    );
    assert!((foot(e) - 140.0).abs() < 1e-6, "Long is showing");
    call(e, "configuration.show", json!({"doc": doc, "id": ids[0]}));
    assert!((foot(e) - 105.0).abs() < 1e-6, "the default again");
}
