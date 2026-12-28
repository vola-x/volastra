//! Naming: generated parts built by a script of features, references taken to
//! their faces, edges and vertices, then sequences of edits; each reference
//! judged in every later state against where its element truly is, a point the
//! case's generator worked out from the model (`cases/naming.json`).

use crate::script::{Case, Locator, Scripted, locate};
use crate::{Baseline, cases};
use cad_features::{Bodies, Target};
use cad_model::ObjectId;
use cad_topo::{Reference, Verdict, resolve};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// What became of a reference in a state, judged against the truth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// On its element (one).
    Kept,
    /// Followed into exactly the pieces it was split into: on its own body
    /// where the split left two (a body is one solid, so
    /// the other half is another body, with a face of its own there).
    Followed,
    /// Its element is gone, and it says so.
    LostRight,
    /// Its element is there, and it is lost.
    LostWrong,
    /// It says it could be several, its element among them.
    Ambiguous,
    /// On one piece of a split element (a guess among the pieces).
    Piece,
    /// On another element, or on something where nothing should be: a
    /// silent re-point.
    RePointed,
    /// The part did not build in this state.
    Unbuilt,
}

impl Outcome {
    /// Kept rightly: on its element, or on all its pieces.
    pub fn right(self) -> bool {
        matches!(self, Outcome::Kept | Outcome::Followed | Outcome::LostRight)
    }

    /// Wrong without saying so.
    pub fn silent(self) -> bool {
        matches!(self, Outcome::RePointed | Outcome::Piece)
    }
}

/// Judges what a reference resolved to against where its element is.
pub fn judge(
    truth: &BTreeSet<(ObjectId, u32)>,
    resolved: &BTreeSet<(ObjectId, u32)>,
    ambiguous: bool,
) -> Outcome {
    if truth.is_empty() {
        return if resolved.is_empty() {
            Outcome::LostRight
        } else {
            Outcome::RePointed
        };
    }
    if resolved.is_empty() {
        return if ambiguous {
            Outcome::Ambiguous
        } else {
            Outcome::LostWrong
        };
    }
    let bodies: BTreeSet<ObjectId> = resolved.iter().map(|(b, _)| *b).collect();
    let there: BTreeSet<(ObjectId, u32)> =
        (truth.iter().filter(|(b, _)| bodies.contains(b)).copied()).collect();
    if *resolved == there {
        return if truth.len() == 1 {
            Outcome::Kept
        } else {
            Outcome::Followed
        };
    }
    if resolved.is_subset(truth) {
        return Outcome::Piece;
    }
    Outcome::RePointed
}

/// A reference a case holds: its body and reference.
pub struct Held {
    pub name: String,
    pub target: Target,
}

/// Where a held reference is on the bodies now: in its body, or, its body
/// merged into another, by its id wherever it went.
pub fn resolve_held(target: &Target, bodies: &Bodies) -> (Verdict, Option<ObjectId>) {
    if let Some(b) = bodies.get(target.body) {
        let v = resolve(&target.reference, &b.shape);
        if !matches!(v, Verdict::Lost) {
            return (v, Some(b.id));
        }
    }
    for b in bodies.iter() {
        if b.id == target.body {
            continue;
        }
        if let Some(i) = b.shape.index_of(target.reference.kind, target.reference.id) {
            return (Verdict::Kept(i), Some(b.id));
        }
    }
    (Verdict::Lost, None)
}

/// One reference's outcomes, state by state (state 0 is where it was
/// taken: none).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefRun {
    pub name: String,
    pub outcomes: Vec<Outcome>,
    #[serde(default)]
    pub verdicts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaseRun {
    pub name: String,
    /// Why the case could not run (a state that does not build, a
    /// reference whose locator finds no one element in state 0).
    #[serde(default)]
    pub error: Option<String>,
    pub refs: Vec<RefRun>,
}

/// A case on the app's engine: built, its references taken in state 0,
/// each later state applied (reopened first where it says) and every
/// reference judged.
pub fn run_case(case: &Case) -> CaseRun {
    let mut run = CaseRun {
        name: case.name.clone(),
        error: None,
        refs: vec![],
    };
    let mut part = Scripted::new();
    let Some(first) = case.states.first() else {
        run.error = Some("no states".into());
        return run;
    };
    if let Err(e) = part.apply(&first.features) {
        run.error = Some(format!("state 0: {e}"));
        return run;
    }
    if let Some(f) = first
        .features
        .iter()
        .find_map(|f| part.failure(f.id()).map(|e| (f.id().to_owned(), e)))
    {
        run.error = Some(format!("state 0: {} did not build: {}", f.0, f.1));
        return run;
    }
    let bodies = part.bodies();
    let mut held = vec![];
    for r in &case.refs {
        let kind = r.kind();
        let Locator::One(p) = r.locator(0) else {
            run.error = Some(format!("{}: state 0 needs one point", r.name));
            return run;
        };
        let hits = locate(&bodies, kind, p);
        let [(body, i)] = hits[..] else {
            run.error = Some(format!(
                "{}: {} elements at {p:?} in state 0",
                r.name,
                hits.len()
            ));
            return run;
        };
        let b = bodies.get(body).expect("located on it");
        held.push(Held {
            name: r.name.clone(),
            target: Target {
                body,
                reference: Reference::to(&b.shape, kind, i).expect("an element"),
            },
        });
        run.refs.push(RefRun {
            name: r.name.clone(),
            outcomes: vec![Outcome::Kept],
            verdicts: vec!["taken".into()],
        });
    }
    for (k, state) in case.states.iter().enumerate().skip(1) {
        if state.reopen
            && let Err(e) = part.reopen()
        {
            run.error = Some(format!("state {k}: reopen: {e}"));
            return run;
        }
        let built = part
            .apply(&state.features)
            .map_err(|e| e.to_string())
            .and_then(
                |_| match state.features.iter().find_map(|f| part.failure(f.id())) {
                    Some(e) => Err(e),
                    None => Ok(()),
                },
            );
        let bodies = part.bodies();
        for (h, (r, rr)) in held
            .iter_mut()
            .zip(case.refs.iter().zip(run.refs.iter_mut()))
        {
            if built.is_err() {
                rr.outcomes.push(Outcome::Unbuilt);
                rr.verdicts.push(format!("{built:?}"));
                continue;
            }
            let truth: BTreeSet<(ObjectId, u32)> = r
                .locator(k)
                .points()
                .into_iter()
                .flat_map(|p| locate(&bodies, r.kind(), p))
                .collect();
            let (v, body) = resolve_held(&h.target, &bodies);
            let resolved: BTreeSet<(ObjectId, u32)> = match body {
                Some(b) => v.all().into_iter().map(|i| (b, i)).collect(),
                None => BTreeSet::new(),
            };
            let outcome = judge(&truth, &resolved, matches!(v, Verdict::Ambiguous(_)));
            rr.outcomes.push(outcome);
            rr.verdicts.push(v.word().to_owned());
            // a reference keeps its last geometry: where it resolved to one
            // element, it is that element as it is now. A piece it was
            // followed into is a derived element, not its identity: it keeps
            // its id (the whole comes back by it when the split goes) and
            // takes the piece's geometry.
            if let (Some(i), Some(b)) = (v.one(), body.and_then(|b| bodies.get(b)))
                && let Some(now) = Reference::to(&b.shape, h.target.reference.kind, i)
            {
                let reference = if matches!(v, Verdict::Followed(_)) {
                    Reference {
                        id: h.target.reference.id,
                        lineage: h.target.reference.lineage.clone(),
                        turn: h.target.reference.turn,
                        ..now
                    }
                } else {
                    now
                };
                h.target = Target {
                    body: b.id,
                    reference,
                };
            }
        }
    }
    run
}

/// What became of every reference of every case.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Naming {
    pub cases: Vec<CaseRun>,
}

impl Baseline for Naming {
    const NAME: &'static str = "naming";

    fn now() -> Naming {
        let cases: Vec<Case> = cases("naming");
        Naming {
            cases: cases.par_iter().map(run_case).collect(),
        }
    }
}

/// Every outcome counted, for a report.
pub fn tally(runs: &[CaseRun]) -> std::collections::BTreeMap<Outcome, usize> {
    let mut t = std::collections::BTreeMap::new();
    for r in runs {
        for rr in &r.refs {
            for o in rr.outcomes.iter().skip(1) {
                *t.entry(*o).or_default() += 1;
            }
        }
    }
    t
}
