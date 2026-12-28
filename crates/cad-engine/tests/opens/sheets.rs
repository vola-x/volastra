//! Sheet metal: every feature's faces, its corners and tools too, folded and
//! laid flat.

use super::common::flows::*;
use super::table::{Part, Table};
use serde_json::{Value, json};

impl Part {
    /// A plate 100 by 60 and 2 thick: Base-Flange1 of Sketch1.
    fn plate(&mut self) -> String {
        let s = self.sketch("XY", rect(0.0, 0.0, 100.0, 60.0));
        self.make(json!({"tool": "feature.base_flange", "version": 1,
            "inputs": {"profile": [{"object": s}]},
            "params": {"sheet_thickness": 2.0, "radius": 3.0, "k": 0.4, "depth": 0.0},
            "options": {"sheet_side": "one"}}))
    }

    fn flanged(&mut self, edges: &[[f64; 3]]) -> String {
        let edges: Vec<Value> = edges.iter().map(|at| self.middle(*at)).collect();
        self.make(json!({"tool": "feature.edge_flange", "version": 1,
            "inputs": {"edges": edges}, "params": {"length": 25.0, "angle": 90.0, "gap": 1.0}}))
    }

    /// The edge with its middle at a point.
    fn middle(&mut self, at: [f64; 3]) -> Value {
        let bodies = self.e.docs[&self.doc].bodies_at_bar().expect("bodies");
        let mut n = 0u32;
        for b in bodies.iter() {
            for (i, edge) in b.shape.topology.edges.iter().enumerate() {
                if (0..3).all(|k| (edge.middle[k] - at[k]).abs() < 1e-6) {
                    return json!({"object": "Part", "element": format!("Edge{}", n + i as u32 + 1)});
                }
            }
            n += b.shape.topology.edges.len() as u32;
        }
        panic!("no edge with its middle at {at:?}")
    }
}

const FAR: [f64; 3] = [50.0, 60.0, 2.0];

pub fn base_flange(t: &mut Table) {
    let mut p = Part::new();
    p.plate();
    t.all(&mut p, "a plate", &["Base-Flange1 (Sketch1) × 6"]);
    t.all_of(
        &mut p,
        "Part",
        "flat",
        "laid flat",
        &["Base-Flange1 (Sketch1) × 6"],
    );
    // an open chain, bent
    let mut p = Part::new();
    let s = p.sketch(
        "XY",
        vec![
            line([0.0, 0.0], [60.0, 0.0]),
            line([60.0, 0.0], [60.0, 40.0]),
        ],
    );
    p.make(json!({"tool": "feature.base_flange", "version": 1,
        "inputs": {"profile": [{"object": s}]},
        "params": {"sheet_thickness": 2.0, "radius": 3.0, "k": 0.4, "depth": 30.0},
        "options": {"sheet_side": "one"}}));
    t.all(
        &mut p,
        "an open chain, bent",
        &["Base-Flange1 (Sketch1) × 10"],
    );
    t.all_of(
        &mut p,
        "Part",
        "flat",
        "laid flat, its bend apart",
        &["Base-Flange1 (Sketch1) × 14"],
    );
    // copied: what was copied, folded and flat
    let mut p = Part::new();
    p.plate();
    p.flanged(&[FAR]);
    p.linear("bodies", &["BaseFlange"], "X_Axis", 150.0, 2);
    t.all(
        &mut p,
        "a bent body copied",
        &[
            "Base-Flange1 (Sketch1) × 3",
            "Edge-Flange1 × 7",
            "LPattern1 › Base-Flange1 (Sketch1) × 3",
            "LPattern1 › Edge-Flange1 × 7",
        ],
    );
    t.all_of(
        &mut p,
        "Part",
        "flat",
        "both laid flat",
        &[
            "Base-Flange1 (Sketch1) × 3",
            "Edge-Flange1 × 11",
            "LPattern1 › Base-Flange1 (Sketch1) × 3",
            "LPattern1 › Edge-Flange1 × 11",
        ],
    );
}

pub fn edge_flange(t: &mut Table) {
    let mut p = Part::new();
    p.plate();
    p.flanged(&[FAR]);
    // its ends are one face with the plate's sides, joined of both
    t.all(
        &mut p,
        "one edge",
        &["Base-Flange1 (Sketch1) × 3", "Edge-Flange1 × 7"],
    );
    t.all_of(
        &mut p,
        "Part",
        "flat",
        "laid flat",
        &["Base-Flange1 (Sketch1) × 3", "Edge-Flange1 × 11"],
    );
    let mut p = Part::new();
    p.plate();
    p.flanged(&[FAR, [100.0, 30.0, 2.0]]);
    t.all(
        &mut p,
        "two edges and the corner between",
        &["Base-Flange1 (Sketch1) × 2", "Edge-Flange1 × 18"],
    );
}

pub fn hem(t: &mut Table) {
    // a rolled hem has no flat leg
    for (kind, length, n) in [
        ("open", 15.0, 7),
        ("closed", 15.0, 7),
        ("teardrop", 12.0, 7),
        ("rolled", 15.0, 5),
    ] {
        let mut p = Part::new();
        p.plate();
        let edge = p.middle(FAR);
        p.make(
            json!({"tool": "feature.hem", "version": 1, "inputs": {"edges": [edge]},
            "params": {"length": length, "hem_gap": 2.0, "hem_radius": 3.0},
            "options": {"hem_kind": kind}}),
        );
        let mine = format!("Hem1 × {n}");
        t.all(&mut p, kind, &["Base-Flange1 (Sketch1) × 3", mine.as_str()]);
    }
}

pub fn normal_cut(t: &mut Table) {
    let mut p = Part::new();
    p.plate();
    p.flanged(&[FAR]);
    let s = p.sketch("XY", rect(40.0, 45.0, 10.0, 20.0));
    p.make(
        json!({"tool": "feature.normal_cut", "version": 1, "inputs": {"profile": [{"object": s}]}}),
    );
    t.all(
        &mut p,
        "across a bend",
        &[
            "Base-Flange1 (Sketch1) × 3",
            "Edge-Flange1 × 9",
            "Normal-Cut1 (Sketch2) × 4",
        ],
    );
    t.all_of(
        &mut p,
        "Part",
        "flat",
        "laid flat",
        &[
            "Base-Flange1 (Sketch1) × 3",
            "Edge-Flange1 × 13",
            "Normal-Cut1 (Sketch2) × 8",
        ],
    );
    let mut p = Part::new();
    p.plate();
    let s = p.sketch("XY", rect(40.0, 20.0, 10.0, 20.0));
    p.make(
        json!({"tool": "feature.normal_cut", "version": 1, "inputs": {"profile": [{"object": s}]}}),
    );
    t.all(
        &mut p,
        "in a plate",
        &["Base-Flange1 (Sketch1) × 6", "Normal-Cut1 (Sketch2) × 4"],
    );
}

pub fn break_corner(t: &mut Table) {
    for (kind, n) in [("round", 1), ("chamfer", 1), ("notch", 2)] {
        let mut p = Part::new();
        p.plate();
        let corner = p.middle([100.0, 60.0, 1.0]);
        p.make(
            json!({"tool": "feature.break_corner", "version": 1, "inputs": {"edges": [corner]},
            "params": {"size": 8.0}, "options": {"corner_kind": kind}}),
        );
        let mine = format!("Break-Corner1 × {n}");
        t.all(&mut p, kind, &["Base-Flange1 (Sketch1) × 6", mine.as_str()]);
    }
}

pub fn corner_relief(t: &mut Table) {
    for (kind, n) in [("circular", 6), ("square", 4), ("obround", 9)] {
        let mut p = Part::new();
        p.plate();
        p.flanged(&[FAR, [100.0, 30.0, 2.0]]);
        let corner = p.middle([93.0, 53.0, 1.0]);
        p.make(
            json!({"tool": "feature.corner_relief", "version": 1, "inputs": {"corners": [corner]},
            "options": {"relief_shape": kind}}),
        );
        let mine = format!("Corner-Relief1 × {n}");
        t.all(
            &mut p,
            kind,
            &[
                "Base-Flange1 (Sketch1) × 2",
                "Edge-Flange1 × 14",
                mine.as_str(),
            ],
        );
    }
}

pub fn bend_notch(t: &mut Table) {
    for (kind, n) in [("v", 4), ("square", 6), ("round", 2)] {
        let mut p = Part::new();
        p.plate();
        p.flanged(&[FAR]);
        let h = 5.0 * std::f64::consts::FRAC_1_SQRT_2;
        let bend = p.face([50.0, 55.0 + h, 5.0 - h]);
        p.make(
            json!({"tool": "feature.bend_notch", "version": 1, "inputs": {"bends": [bend]},
            "params": {"notch_depth": 1.5}, "options": {"notch_shape": kind}}),
        );
        let mine = format!("Bend-Notch1 × {n}");
        t.all(
            &mut p,
            kind,
            &[
                "Base-Flange1 (Sketch1) × 3",
                "Edge-Flange1 × 9",
                mine.as_str(),
            ],
        );
    }
}

/// A plate's faces once `tool` is made of a sketch on it, folded and flat.
fn of_a_sketch(
    t: &mut Table,
    tool: &str,
    geometry: Vec<cad_protocol::sketch::Geometry>,
    params: Value,
    folded: [&str; 2],
    flat: [&str; 2],
) {
    let mut p = Part::new();
    p.plate();
    let s = p.sketch("XY", geometry);
    p.make(json!({"tool": tool, "version": 1,
        "inputs": {"profile": [{"object": s}]}, "params": params}));
    t.all(&mut p, "on a plate", &folded);
    t.all_of(&mut p, "Part", "flat", "laid flat", &flat);
}

pub fn sketched_bend(t: &mut Table) {
    of_a_sketch(
        t,
        "feature.sketched_bend",
        vec![line([-5.0, 30.0], [105.0, 30.0])],
        json!({"angle": 90.0, "radius": 0.0}),
        ["Base-Flange1 (Sketch1) × 6", "Sketched-Bend1 (Sketch2) × 4"],
        ["Base-Flange1 (Sketch1) × 6", "Sketched-Bend1 (Sketch2) × 8"],
    );
}

pub fn jog(t: &mut Table) {
    of_a_sketch(
        t,
        "feature.jog",
        vec![line([-5.0, 30.0], [105.0, 30.0])],
        json!({"jog_offset": 12.0, "angle": 90.0, "radius": 0.0}),
        ["Base-Flange1 (Sketch1) × 8", "Jog1 (Sketch2) × 6"],
        ["Base-Flange1 (Sketch1) × 8", "Jog1 (Sketch2) × 14"],
    );
}

pub fn tab(t: &mut Table) {
    let faces = ["Base-Flange1 (Sketch1) × 5", "Tab1 (Sketch2) × 5"];
    let outline = rect(30.0, 60.0, 20.0, 15.0);
    of_a_sketch(t, "feature.tab", outline, json!({}), faces, faces);
}

pub fn closed_corner(t: &mut Table) {
    let mut p = Part::new();
    p.plate();
    p.flanged(&[FAR, [100.0, 30.0, 2.0]]);
    let end = face_at(
        &p.e,
        p.doc,
        [99.0, 60.0 - 2.0 - std::f64::consts::FRAC_1_SQRT_2, 15.0],
    );
    p.make(json!({"tool": "feature.closed_corner", "version": 1,
            "inputs": {"faces": [{"object": "Part", "element": end}]},
            "params": {"gap": 1.0}, "options": {"corner_meet": "overlap"}}));
    t.all(
        &mut p,
        "one flange over the other",
        &[
            "Base-Flange1 (Sketch1) × 2",
            "Edge-Flange1 × 12",
            "Closed-Corner1 × 6",
        ],
    );
}
