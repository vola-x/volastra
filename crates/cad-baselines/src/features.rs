//! Every feature: each case of `cases/features.json` and of
//! `cases/surfaceops.json` (Cut and the surface tools) built by the engine, and
//! what it made kept body by body: validity, counts, volume, area, centre,
//! inertia, the box, the kinds of surface, and points sampled on it, which must
//! still lie on it; or why it was refused.

use crate::script::{Case, Scripted};
use crate::{Baseline, Difference, ShapeRec, Time, cases, measures, timed};
use cad_features::Built;
use cad_model::{Builder, Inputs, ObjectId};
use cad_occt::Shape;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One body, or one curve no body holds, of a case.
#[derive(Clone, Serialize, Deserialize)]
pub struct BodyRec {
    /// The script's id of the feature that made it.
    pub body: String,
    #[serde(flatten)]
    pub measures: ShapeRec,
    /// Points of it, to a hundred-millionth.
    pub points: Vec<[f64; 3]>,
    /// The body itself, of a run.
    #[serde(skip)]
    pub shape: Option<Shape>,
}

/// How many points are kept of a body.
const POINTS: usize = 24;

impl BodyRec {
    fn of(name: String, shape: &Shape) -> BodyRec {
        let all = shape.sample(1, 4).unwrap_or_default();
        let every = all.len().div_ceil(POINTS).max(1);
        let round = |x: f64| (x * 1e8).round() / 1e8;
        BodyRec {
            body: name,
            measures: measures(shape),
            points: all.iter().step_by(every).map(|p| p.map(round)).collect(),
            shape: Some(shape.clone()),
        }
    }

    fn differences(&self, case: &str, now: &BodyRec) -> Vec<Difference> {
        let case = format!("{case}/{}", self.body);
        let mut out = self.measures.differences(&case, &now.measures, 1e-7);
        if let Some(shape) = &now.shape {
            let off = (shape
                .distances_of(&self.points)
                .unwrap_or_default()
                .into_iter())
            .fold(0.0, f64::max);
            if off > 1e-6 * self.measures.size() {
                out.push(Difference::new(
                    format!("{case}.points"),
                    "on it",
                    format!("{off:e} off it"),
                ));
            }
        }
        out
    }
}

/// What a case came to.
#[derive(Clone, Serialize, Deserialize)]
pub struct CaseRec {
    pub name: String,
    /// Why it was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<BodyRec>,
    /// The curves no body holds (Projected Curves).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curves: Vec<BodyRec>,
}

impl CaseRec {
    pub fn of(case: &Case) -> CaseRec {
        let recs = |v: Vec<(String, cad_topo::NamedShape)>| {
            (v.into_iter())
                .map(|(name, s)| BodyRec::of(name, &s.shape))
                .collect()
        };
        let mut out = CaseRec {
            name: case.name.clone(),
            error: None,
            bodies: vec![],
            curves: vec![],
        };
        match build_case(case) {
            Ok((part, bodies)) => {
                out.bodies = recs(bodies);
                out.curves = recs(named_curves(&part));
            }
            Err(e) => out.error = Some(e),
        }
        out
    }

    fn differences(&self, suite: &str, now: &CaseRec) -> Vec<Difference> {
        let case = format!("{suite}/{}", self.name);
        if self.error != now.error {
            let word = |e: &Option<String>| match e {
                Some(e) => format!("refused: {e}"),
                None => "built".to_owned(),
            };
            return vec![Difference::new(case, word(&self.error), word(&now.error))];
        }
        let mut out = vec![];
        for (what, a, b) in [
            ("bodies", &self.bodies, &now.bodies),
            ("curves", &self.curves, &now.curves),
        ] {
            let names = |v: &[BodyRec]| v.iter().map(|b| b.body.clone()).collect::<Vec<_>>();
            if names(a) != names(b) {
                out.push(Difference::new(
                    format!("{case}.{what}"),
                    format!("{:?}", names(a)),
                    format!("{:?}", names(b)),
                ));
                continue;
            }
            out.extend((a.iter().zip(b)).flat_map(|(x, y)| x.differences(&case, y)));
        }
        out
    }
}

fn differences(suite: &str, was: &[CaseRec], now: &[CaseRec]) -> Vec<Difference> {
    let by = |v: &[CaseRec]| -> BTreeMap<String, CaseRec> {
        v.iter().map(|c| (c.name.clone(), c.clone())).collect()
    };
    let (a, b) = (by(was), by(now));
    let gone = (a.keys())
        .filter(|n| !b.contains_key(*n))
        .map(|n| Difference::new(format!("{suite}/{n}"), "a case", "no such case"));
    let new = (b.keys())
        .filter(|n| !a.contains_key(*n))
        .map(|n| Difference::new(format!("{suite}/{n}"), "nothing kept", "a new case"));
    let both = (a.iter())
        .filter_map(|(n, x)| Some(x.differences(suite, b.get(n)?)))
        .flatten();
    both.chain(gone).chain(new).collect()
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Features {
    pub cases: Vec<CaseRec>,
}

impl Baseline for Features {
    const NAME: &'static str = "features";

    fn now() -> Features {
        let cases: Vec<Case> = cases(Self::NAME);
        Features {
            cases: cases.par_iter().map(CaseRec::of).collect(),
        }
    }

    fn differences(&self, now: &Features) -> Vec<Difference> {
        differences(Self::NAME, &self.cases, &now.cases)
    }
}

/// Cut and the surface tools on bodies.
#[derive(Clone, Serialize, Deserialize)]
pub struct SurfaceOps {
    pub cases: Vec<CaseRec>,
}

impl Baseline for SurfaceOps {
    const NAME: &'static str = "surfaceops";

    fn now() -> SurfaceOps {
        let cases: Vec<Case> = cases(Self::NAME);
        SurfaceOps {
            cases: cases.par_iter().map(CaseRec::of).collect(),
        }
    }

    fn differences(&self, now: &SurfaceOps) -> Vec<Difference> {
        differences(Self::NAME, &self.cases, &now.cases)
    }
}

/// A case built on the engine: the part, and each body by the script's id
/// of the feature that made it.
pub fn build_case(case: &Case) -> Result<(Scripted, Vec<(String, cad_topo::NamedShape)>), String> {
    let mut part = Scripted::new();
    for (k, state) in case.states.iter().enumerate() {
        if state.reopen {
            part.reopen()?;
        }
        part.apply(&state.features)
            .map_err(|e| format!("state {k}: {e}"))?;
        if let Some(e) = state.features.iter().find_map(|f| part.failure(f.id())) {
            return Err(format!("state {k}: {e}"));
        }
    }
    let bodies = named_bodies(&part, &part.bodies());
    Ok((part, bodies))
}

/// Bodies by the script's names: the id of the feature that made each; a
/// feature's second and later new bodies (made bodies: a mirror's images
/// apart, copies) its id and their place among the bodies there are,
/// `m1.2`.
pub fn named_bodies(
    part: &Scripted,
    bodies: &cad_features::Bodies,
) -> Vec<(String, cad_topo::NamedShape)> {
    named_ids(part, bodies)
        .into_iter()
        .zip(bodies.iter())
        .map(|((name, _), b)| (name, b.shape.clone()))
        .collect()
}

/// Each body's script name and id, in order (see [`named_bodies`]).
pub fn named_ids(part: &Scripted, bodies: &cad_features::Bodies) -> Vec<(String, ObjectId)> {
    let names: std::collections::BTreeMap<ObjectId, String> =
        part.ids.iter().map(|(k, v)| (*v, k.clone())).collect();
    let mut out: Vec<(String, ObjectId)> = vec![];
    for b in bodies.iter() {
        let maker = cad_features::maker_of(b.id);
        let base = names.get(&maker).cloned().unwrap_or_default();
        let taken = out
            .iter()
            .filter(|(n, _)| *n == base || n.starts_with(&format!("{base}.")))
            .count();
        let name = if taken == 0 {
            base
        } else {
            format!("{base}.{}", taken + 1)
        };
        out.push((name, b.id));
    }
    out
}

/// The part's Projected Curves after its last state, each by the script's
/// id of its feature: its own shape.
pub fn named_curves(part: &Scripted) -> Vec<(String, cad_topo::NamedShape)> {
    let mut out = vec![];
    for (name, id) in &part.ids {
        if !matches!(
            part.model.doc.get(*id).map(|o| &o.data),
            Some(cad_features::Feature::ProjectedCurve(_))
        ) {
            continue;
        }
        if let Some(Built::Solid { tool: Some(t), .. }) = part.results.ok(*id).map(|b| &**b) {
            out.push((name.clone(), t.clone()));
        }
    }
    out
}

/// The body `bodies` have under the script's `name`.
pub fn body_named(part: &Scripted, bodies: &cad_features::Bodies, name: &str) -> Option<ObjectId> {
    named_ids(part, bodies)
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, id)| id)
}

/// The case's last feature built again alone, on its inputs as built,
/// timed.
pub fn time_last(case: &Case, part: &Scripted) -> Option<Time> {
    let last = case.states.last()?.features.last()?;
    let id = *part.ids.get(last.id())?;
    let doc = &part.model.doc;
    let object = doc.get(id)?;
    use cad_model::Data;
    let links: Vec<(ObjectId, Option<&cad_model::Built<Built>>)> = object
        .data
        .links()
        .into_iter()
        .map(|l| (l, part.results.get(l)))
        .collect();
    let inputs = Inputs {
        links,
        others: vec![],
        last: part.results.last_good(id),
    };
    let library = cad_features::Library::default();
    Some(timed(
        || {},
        || {
            let _ = library.build(doc, object, &inputs);
        },
    ))
}

/// The last feature of the first case of each family, and of each case that
/// says so, timed.
pub fn speeds() -> Vec<(String, Time)> {
    let cases: Vec<Case> = cases("features");
    let mut seen = std::collections::BTreeSet::new();
    (cases.iter())
        .filter(|c| !c.refused && (seen.insert(c.family.clone()) || c.timed))
        .filter_map(|c| {
            let (part, _) = build_case(c).ok()?;
            Some((format!("features/{}", c.name), time_last(c, &part)?))
        })
        .collect()
}
