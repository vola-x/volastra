//! The sketch solver: every case of its corpus ([`cad_gcs::corpus`]) solved,
//! and kept: the status, the freedom left and what it is of, the relations
//! blamed, and where everything came to.

use crate::{Baseline, Difference, Time, timed};
use cad_gcs::corpus::{self, Case};
use cad_protocol::sketch::{GeoId, Geometry, GeometryItem, PointPos, SketchState};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Instant;

/// What a solve came to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SketchRec {
    pub name: String,
    pub status: String,
    pub dof: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub malformed: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicting: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redundant: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partially_redundant: Vec<u32>,
    /// The points and curves left free.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub free: Vec<(i32, PointPos)>,
    /// Where it was solved, the geometry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub geometry: Vec<GeometryItem>,
}

/// Whether a solve left every relation it could met.
pub fn solved(status: &str) -> bool {
    matches!(status, "ok" | "redundant" | "partially_redundant")
}

impl SketchRec {
    pub fn of(case: &Case, state: &SketchState) -> SketchRec {
        let r = &state.solve;
        let ids = |v: &[cad_protocol::sketch::ConstraintId]| {
            let mut v: Vec<u32> = v.iter().map(|c| c.0).collect();
            v.sort_unstable();
            v
        };
        let status = (serde_json::to_value(r.status).ok())
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let mut free: Vec<(i32, PointPos)> = r.free.iter().map(|g| (g.geo.0, g.pos)).collect();
        free.sort_by_key(|(g, p)| (*g, format!("{p:?}")));
        SketchRec {
            name: case.name.clone(),
            geometry: match solved(&status) {
                true => state.geometry.clone(),
                false => vec![],
            },
            status,
            dof: r.dof,
            malformed: ids(&r.malformed),
            conflicting: ids(&r.conflicting),
            redundant: ids(&r.redundant),
            partially_redundant: ids(&r.partially_redundant),
            free,
        }
    }

    /// What it says, its geometry left out.
    fn report(&self) -> String {
        let r = SketchRec {
            name: String::new(),
            geometry: vec![],
            ..self.clone()
        };
        format!("{r:?}")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sketches {
    pub cases: Vec<SketchRec>,
}

/// The corpus, the big sketches that are only timed left out.
pub fn cases() -> Vec<Case> {
    let mut all = corpus::cases();
    all.retain(|c| !c.timed);
    all
}

impl Baseline for Sketches {
    const NAME: &'static str = "sketches";

    fn now() -> Sketches {
        let rec = |c: &Case| SketchRec::of(c, &corpus::solve(c));
        Sketches {
            cases: cases().par_iter().map(rec).collect(),
        }
    }

    /// The reports as they are; the geometry curve by curve, to a millionth of
    /// the sketch's size.
    fn differences(&self, now: &Sketches) -> Vec<Difference> {
        let by = |s: &Sketches| -> BTreeMap<String, SketchRec> {
            (s.cases.iter())
                .map(|c| (c.name.clone(), c.clone()))
                .collect()
        };
        let (a, mut b) = (by(self), by(now));
        let mut out = vec![];
        for (name, was) in &a {
            let at = format!("sketches/{name}");
            let Some(now) = b.remove(name) else {
                out.push(Difference::new(at, "a case", "no such case"));
                continue;
            };
            if was.report() != now.report() {
                out.push(Difference::new(at, was.report(), now.report()));
                continue;
            }
            let size = corpus::extent(&SketchState {
                geometry: was.geometry.clone(),
                ..Default::default()
            });
            let apart = |(x, y): (&GeometryItem, &GeometryItem)| {
                corpus::curve_distance(&x.geometry, &y.geometry).unwrap_or(f64::INFINITY)
            };
            let off = (was.geometry.iter().zip(&now.geometry))
                .map(apart)
                .fold(0.0, f64::max);
            if was.geometry.len() != now.geometry.len() || off > 1e-6 * size {
                out.push(Difference::new(
                    format!("{at}.geometry"),
                    "where it was",
                    format!("{off:e} off"),
                ));
            }
        }
        out.extend(
            (b.keys())
                .map(|n| Difference::new(format!("sketches/{n}"), "nothing kept", "a new case")),
        );
        out
    }
}

/// A drag's step on the first line's end, one of a drag under way.
fn drag_step(drawn: &SketchState) -> Option<Time> {
    let mut state = drawn.clone();
    let mut solver = cad_gcs::Solver::new();
    cad_gcs::solve_with(&mut solver, &mut state, None);
    let (geo, end) = (state.geometry.iter().enumerate()).find_map(|(i, g)| match g.geometry {
        Geometry::Line { end, .. } => Some((i, end)),
        _ => None,
    })?;
    let mut step = |k: usize| {
        let to = [end[0] + 0.05 * k as f64, end[1] + 0.03 * k as f64];
        let t0 = Instant::now();
        let geo = GeoId(geo as i32);
        cad_gcs::drag_with(&mut solver, &mut state, geo, PointPos::End, to, &[], None);
        t0.elapsed().as_nanos() as u64
    };
    step(0);
    Some(Time::of((1..21).map(step).collect()))
}

/// Sketches of 10 to 5,000 curves solved from as they are drawn, and dragged.
pub fn speeds() -> Vec<(String, Time)> {
    let mut out = vec![];
    for case in corpus::speed_cases(&[10, 100, 1000, 5000]) {
        let state = RefCell::new(case.state.clone());
        let solve = timed(
            || *state.borrow_mut() = case.state.clone(),
            || cad_gcs::solve(&mut state.borrow_mut()),
        );
        out.push((format!("sketches/{} solve", case.name), solve));
        out.extend(
            drag_step(&case.state).map(|t| (format!("sketches/{} drag step", case.name), t)),
        );
    }
    out
}
