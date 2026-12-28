//! The slice: a sketch drawn and dimensioned, extruded, filleted, saved, opened
//! and edited, through the protocol's requests. What every other suite needs to
//! work first.

use crate::{Baseline, Difference, Scratch, ShapeRec, Time, measures, timed};
use cad_core::ids::{DocId, ObjectName};
use cad_engine::Engine;
use cad_features::{Built, Feature};
use cad_occt::Cancel;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem, PointPos,
    SketchState,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// What is drawn, and the dimensions given to it.
pub struct Inputs {
    pub drawn: [[f64; 2]; 4],
    pub width: f64,
    pub height: f64,
    pub depth: f64,
    pub radius: f64,
    pub edited_width: f64,
    pub deflections: [f64; 3],
    pub timed_deflection: f64,
}

impl Default for Inputs {
    fn default() -> Inputs {
        Inputs {
            deflections: [0.05, 0.01, 0.002],
            depth: 5.0,
            drawn: [[0.4, -0.3], [19.5, 0.2], [20.3, 9.6], [-0.2, 10.4]],
            edited_width: 30.0,
            height: 10.0,
            radius: 2.0,
            timed_deflection: 0.01,
            width: 20.0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sketch {
    pub status: String,
    pub dof: i32,
    pub lines: Vec<[[f64; 2]; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MeshCount {
    pub deflection: f64,
    pub triangles: usize,
    pub per_face: Vec<usize>,
}

/// The width edited: whether the fillet kept its edge, and the shape.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    pub outcome: String,
    pub fillet: Option<ShapeRec>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slice {
    pub sketch: Sketch,
    pub extrude: ShapeRec,
    pub fillet: ShapeRec,
    pub mesh: Vec<MeshCount>,
    pub edit: Edit,
}

impl Baseline for Slice {
    const NAME: &'static str = "slice";

    fn now() -> Slice {
        run(Scratch::new("slice").path()).outcome
    }

    fn differences(&self, now: &Slice) -> Vec<Difference> {
        let mut out = vec![];
        let (a, b) = (&self.sketch, &now.sketch);
        let flat = |s: &Sketch| {
            s.lines
                .iter()
                .flatten()
                .flatten()
                .copied()
                .collect::<Vec<_>>()
        };
        let moved = flat(a)
            .iter()
            .zip(flat(b))
            .any(|(x, y)| (x - y).abs() > 1e-9);
        if (&a.status, a.dof, a.lines.len()) != (&b.status, b.dof, b.lines.len()) || moved {
            out.push(Difference::new(
                "slice/sketch",
                format!("{a:?}"),
                format!("{b:?}"),
            ));
        }
        out.extend(
            self.extrude
                .differences("slice/extrude", &now.extrude, 1e-9),
        );
        out.extend(self.fillet.differences("slice/fillet", &now.fillet, 1e-9));
        if self.mesh != now.mesh {
            out.push(Difference::new(
                "slice/mesh",
                format!("{:?}", self.mesh),
                format!("{:?}", now.mesh),
            ));
        }
        if self.edit.outcome != now.edit.outcome {
            out.push(Difference::new(
                "slice/edit",
                &self.edit.outcome,
                &now.edit.outcome,
            ));
        }
        if let (Some(a), Some(b)) = (&self.edit.fillet, &now.edit.fillet) {
            out.extend(a.differences("slice/edit.fillet", b, 1e-9));
        }
        out
    }
}

/// The slice's sketch as drawn: its lines where the user clicked and its
/// relations, unsolved (what both solvers start from).
pub fn drawn_sketch(inputs: &Inputs) -> SketchState {
    let c = &inputs.drawn;
    let geometry = (0..4)
        .map(|i| GeometryItem {
            id: GeoId(i as i32),
            geometry: Geometry::Line {
                start: c[i],
                end: c[(i + 1) % 4],
            },
            construction: false,
        })
        .collect();
    let rel = |id: u32, kind, first, second: Option<GeoRef>, value| Constraint {
        id: ConstraintId(id),
        kind,
        first,
        second,
        third: None,
        value,
        name: None,
        driving: true,
        active: true,
        label: None,
        expression: None,
    };
    let at = |geo: i32, pos| GeoRef {
        geo: GeoId(geo),
        pos,
    };
    let mut cs: Vec<Constraint> = (0..4)
        .map(|i| {
            rel(
                i as u32,
                ConstraintKind::Coincident,
                at(i, PointPos::End),
                Some(at((i + 1) % 4, PointPos::Start)),
                None,
            )
        })
        .collect();
    let e = |g| at(g, PointPos::None);
    cs.push(rel(4, ConstraintKind::Horizontal, e(0), None, None));
    cs.push(rel(5, ConstraintKind::Horizontal, e(2), None, None));
    cs.push(rel(6, ConstraintKind::Vertical, e(1), None, None));
    cs.push(rel(7, ConstraintKind::Vertical, e(3), None, None));
    cs.push(rel(
        8,
        ConstraintKind::Distance,
        e(0),
        None,
        Some(inputs.width),
    ));
    cs.push(rel(
        9,
        ConstraintKind::Distance,
        e(1),
        None,
        Some(inputs.height),
    ));
    cs.push(rel(
        10,
        ConstraintKind::Coincident,
        at(0, PointPos::Start),
        Some(at(-1, PointPos::Start)),
        None,
    ));
    SketchState {
        geometry,
        constraints: cs,
        ..Default::default()
    }
}

/// The slice made, and the engine it was made on ([`speeds`] goes on with it).
pub struct Run {
    pub outcome: Slice,
    pub engine: Engine,
    pub doc: DocId,
    pub file: PathBuf,
}

fn call(e: &mut Engine, method: &str, params: Value) -> Value {
    match e.handle(method, params.clone()) {
        Ok((v, _)) => v,
        Err(err) => panic!("{method} {params}: {err:?}"),
    }
}

/// The slice through the engine's own handlers: the protocol's requests,
/// in-process.
pub fn run(folder: &Path) -> Run {
    let inputs = &Inputs::default();
    let mut e = Engine::new(0);
    let info = call(&mut e, "doc.new", json!({"label": "Slice", "part": true}));
    let doc: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let made = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}, "label": "Sketch1"}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let drawn = drawn_sketch(inputs);
    let mut ops: Vec<Value> = drawn
        .geometry
        .iter()
        .map(|g| json!({"op": "add_geometry", "geometry": g.geometry, "construction": false}))
        .collect();
    for c in &drawn.constraints {
        // the batch's own geometry by its pending ids
        let fix = |r: GeoRef| {
            if r.geo.0 >= 0 {
                GeoRef {
                    geo: cad_protocol::sketch::pending_geo(r.geo.0 as usize),
                    ..r
                }
            } else {
                r
            }
        };
        ops.push(
            json!({"op": "add_constraint", "kind": c.kind, "first": fix(c.first),
                        "second": c.second.map(fix), "value": c.value, "driving": true}),
        );
    }
    let applied = call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Rectangle", "ops": ops}),
    );
    let state: SketchState = serde_json::from_value(applied["state"].clone()).unwrap();
    let sketch_rec = Sketch {
        status: serde_json::to_value(state.solve.status)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned(),
        dof: state.solve.dof,
        lines: state
            .geometry
            .iter()
            .map(|g| match g.geometry {
                Geometry::Line { start, end } => [start, end],
                _ => [[f64::NAN; 2]; 2],
            })
            .collect(),
    };
    call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": inputs.depth}, "options": {"end": "blind"}}}),
    );
    let bodies = |e: &Engine| {
        e.docs[&doc]
            .bodies_at_bar()
            .expect("a body")
            .0
            .last()
            .expect("a body")
            .clone()
    };
    let extrude = measures(&bodies(&e).shape.shape);
    // the vertical edge at (width, 0), by its number on the part
    let body = bodies(&e);
    let edge = (1..=body.shape.edges.len() as u32)
        .find(|&i| {
            let x = &body.shape.topology.edges[i as usize - 1];
            (x.start[0] - inputs.width).abs() < 1e-7
                && x.start[1].abs() < 1e-7
                && (x.end[0] - inputs.width).abs() < 1e-7
                && x.end[1].abs() < 1e-7
        })
        .expect("the corner's edge");
    call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": format!("Edge{edge}")}]}, "params": {"radius": inputs.radius}, "options": {"type": "fillet"}}}),
    );
    let fillet = measures(&bodies(&e).shape.shape);
    let shape = bodies(&e).shape;
    let counts = inputs
        .deflections
        .iter()
        .map(|&d| {
            let m = cad_features::mesh(&shape, d, &Cancel::new()).unwrap();
            let mut per_face: Vec<usize> = m.face_corners.iter().map(|&c| c as usize / 3).collect();
            per_face.sort();
            MeshCount {
                deflection: d,
                triangles: per_face.iter().sum(),
                per_face,
            }
        })
        .collect();
    let file = folder.join("Slice.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    call(&mut e, "doc.close", json!({"doc": doc}));
    let opened = call(&mut e, "doc.open", json!({"path": file}));
    let doc: DocId = serde_json::from_value(opened["id"].clone()).unwrap();

    // the edit: the width changed, the fillet looked at
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch1"}),
    );
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Width",
               "ops": [{"op": "set_datum", "constraint": 8, "value": inputs.edited_width}]}),
    );
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    let d = &e.docs[&doc];
    let fid = d
        .object_id(&ObjectName("Fillet".into()))
        .expect("the fillet");
    let (outcome, edited) = match d.results.ok(fid).map(|b| &**b) {
        Some(Built::Solid {
            bodies, verdicts, ..
        }) => {
            let shape = &bodies.0.last().unwrap().shape.shape;
            let m = measures(shape);
            let want = [inputs.edited_width - inputs.radius, inputs.radius];
            let kept = verdicts
                .iter()
                .all(|(_, v)| matches!(v, cad_topo::Verdict::Kept(_)));
            let there = m
                .round_at
                .is_some_and(|r| (r[0] - want[0]).abs() < 1e-6 && (r[1] - want[1]).abs() < 1e-6);
            let word = match (kept, there) {
                (true, true) => "kept",
                (_, false) => "re-pointed",
                (false, true) => "found",
            };
            (word.to_owned(), Some(m))
        }
        _ => ("lost".to_owned(), None),
    };
    let outcome = Slice {
        sketch: sketch_rec,
        extrude,
        fillet,
        mesh: counts,
        edit: Edit {
            outcome,
            fillet: edited,
        },
    };
    Run {
        outcome,
        engine: e,
        doc,
        file,
    }
}

/// Each of the slice's operations timed alone.
pub fn speeds(run: &mut Run) -> Vec<(String, Time)> {
    let inputs = &Inputs::default();
    let mut out = vec![];
    // the sketch solved from as it was drawn
    let drawn = drawn_sketch(inputs);
    let state = std::cell::RefCell::new(drawn.clone());
    let solve = timed(
        || *state.borrow_mut() = drawn.clone(),
        || cad_gcs::solve(&mut state.borrow_mut()),
    );
    out.push(("slice/sketch solve".to_owned(), solve));

    let opened = run.doc;
    let d = &run.engine.docs[&opened];
    let id = |n: &str| d.object_id(&ObjectName(n.into())).expect(n);
    let (sketch, extrude, fillet) = (id("Sketch1"), id("Extrude"), id("Fillet"));
    // as built before the edit
    let mut s = match &d.model.doc.get(sketch).unwrap().data {
        Feature::Sketch(s) => s.clone(),
        _ => unreachable!(),
    };
    s.state.constraints[8].value = Some(inputs.width);
    cad_gcs::solve(&mut s.state);
    let wires = cad_features::sketch_wires(sketch.0, &s).unwrap().unwrap();
    let cancel = Cancel::new();
    let spec = cad_features::Extrude::blind(sketch, inputs.depth);
    let mut bodies = None;
    let ext = timed(
        || {},
        || {
            bodies = Some(
                cad_features::extrude(
                    extrude.0,
                    &spec,
                    &s.plane,
                    &wires,
                    &cad_features::Cx::of(&Default::default()),
                    &cancel,
                )
                .unwrap()
                .0,
            )
        },
    );
    out.push(("slice/extrude".to_owned(), ext));
    let bodies = bodies.unwrap();
    // the fillet's edge, taken on this extrude as the app takes it
    let body = &bodies.0[0];
    let edge = (1..=body.shape.edges.len() as u32)
        .find(|&i| {
            let x = &body.shape.topology.edges[i as usize - 1];
            (x.start[0] - inputs.width).abs() < 1e-7
                && x.start[1].abs() < 1e-7
                && (x.end[0] - inputs.width).abs() < 1e-7
        })
        .unwrap();
    let spec = cad_features::Fillet {
        base: extrude,
        bases: vec![],
        edges: vec![cad_features::EdgeRef {
            body: body.id,
            reference: cad_topo::Reference::to(&body.shape, cad_topo::Kind::Edge, edge).unwrap(),
        }],
        radius: inputs.radius,
        radii: vec![],
    };
    let mut rounded = None;
    let fil = timed(
        || {},
        || {
            rounded = Some(
                cad_features::fillet(
                    fillet.0,
                    &spec,
                    &cad_features::resolve::Cx::of(&bodies),
                    &cancel,
                )
                .unwrap()
                .0,
            )
        },
    );
    out.push(("slice/fillet".to_owned(), fil));
    let rounded = rounded.unwrap();
    let shape = &rounded.0[0].shape;
    let mesh = timed(
        || {},
        || {
            cad_features::mesh(shape, inputs.timed_deflection, &cancel).unwrap();
        },
    );
    out.push(("slice/mesh".to_owned(), mesh));

    // save and open the slice as built: the width edited back
    let doc = run.doc;
    let file = run.file.clone();
    let e = &mut run.engine;
    call(
        e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Back"}),
    );
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": "Sketch1", "name": "Width",
               "ops": [{"op": "set_datum", "constraint": 8, "value": inputs.width}]}),
    );
    call(e, "doc.transaction_commit", json!({"doc": doc}));
    let save = timed(
        || {},
        || {
            call(e, "doc.save", json!({"doc": doc, "path": file}));
        },
    );
    out.push(("slice/save".to_owned(), save));
    call(e, "doc.close", json!({"doc": doc}));
    let open_doc: std::cell::RefCell<Option<DocId>> = std::cell::RefCell::new(None);
    let e2 = std::cell::RefCell::new(&mut *e);
    let open = timed(
        || {
            if let Some(d) = open_doc.borrow_mut().take() {
                call(&mut e2.borrow_mut(), "doc.close", json!({"doc": d}));
            }
        },
        || {
            let info = call(&mut e2.borrow_mut(), "doc.open", json!({"path": file}));
            *open_doc.borrow_mut() = serde_json::from_value(info["id"].clone()).ok();
        },
    );
    out.push(("slice/open".to_owned(), open));
    out
}
