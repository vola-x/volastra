//! What a feature takes from the bodies before it, kept as references so an edit before
//! it finds them again by their ids, never by their numbers; and what each pick found
//! ([`Pick`]): its verdict and, where the feature cannot use it, why, said per pick
//! (what the engine's tool contracts answer).

use crate::bodies::{Bodies, Body, maker_of};
use cad_model::{BuildError, ObjectId};
use cad_topo::{Kind, Reference, Verdict, resolve, resolve_by_id};
use cad_words::features::target as words;
use serde::{Deserialize, Serialize};

/// An element of a body: the body (by the feature that made it) and a
/// reference to the element.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub body: ObjectId,
    pub reference: Reference,
}

/// An edge a fillet rounds.
pub type EdgeRef = Target;

/// What one pick of a feature found in the bodies before it.
#[derive(Clone, Debug, PartialEq)]
pub struct PickVerdict {
    /// The input it is ("edges", "end", "axis", "plane") and its place
    /// among that input's picks.
    pub role: &'static str,
    pub index: usize,
    pub verdict: Verdict,
    /// Why the feature cannot use it; none when it can.
    pub problem: Option<cad_words::Text>,
}

impl PickVerdict {
    pub fn ok(&self) -> bool {
        self.problem.is_none()
    }
}

/// The failure of a feature some of whose picks it cannot use: the first
/// one's reason, and every one's in the details (`role index: verdict:
/// reason`, a line each). None when every pick is usable.
pub fn refused(picks: &[PickVerdict]) -> Option<BuildError> {
    let bad: Vec<&PickVerdict> = picks.iter().filter(|p| !p.ok()).collect();
    let first = bad.first()?;
    let lines: Vec<String> = bad
        .iter()
        .map(|p| {
            format!(
                "{} {}: {}: {}",
                p.role,
                p.index + 1,
                p.verdict.word(),
                p.problem.as_ref().map(|t| t.english()).unwrap_or_default()
            )
        })
        .collect();
    Some(
        BuildError::new(
            words::MISSING_GEOMETRY,
            first.problem.clone().unwrap_or_default(),
        )
        .detail(lines.join("\n")),
    )
}

impl Target {
    /// The body it is on among `bodies`, and what it is there: its own body
    /// while that has it, else the one other body that has it by its id. A
    /// change before the feature can leave what it picked on another body of
    /// the part: a cut's pieces, a region that no longer touches what it was
    /// merged into. Lost where several have it, or where
    /// the other body only took a copy of it (a solid swept from a face starts
    /// with that very face).
    pub fn on<'a>(&self, bodies: &'a Bodies) -> (Option<&'a Body>, Verdict) {
        let own = bodies.get(self.body);
        let verdict = own.map_or(Verdict::Lost, |b| resolve(&self.reference, &b.shape));
        if !matches!(verdict, Verdict::Lost) {
            return (own, verdict);
        }
        let kind = self.reference.kind;
        let mut elsewhere = bodies.iter().filter(|b| b.id != self.body).filter_map(|b| {
            let v = resolve_by_id(&self.reference, &b.shape);
            let i = *v.all().first()?;
            let made_by = b.shape.element(kind, i)?.made_by;
            let kin = maker_of(b.id) == maker_of(self.body) || b.from == Some(self.body);
            // made on it after it was there, never brought into it as it began
            (kin || made_by > maker_of(b.id).0).then_some((b, v))
        });
        match (elsewhere.next(), elsewhere.next()) {
            (Some((b, v)), None) => (Some(b), v),
            _ => (own, verdict),
        }
    }

    /// What this pick finds on `bodies`: its pick (verdict, reason when
    /// unusable) and, when usable, its body and the elements it resolves to
    /// (one, or with `pieces` a split element's pieces). `what` names it in
    /// a reason ("The edge it rounds").
    pub fn pick<'a>(
        &self,
        bodies: &'a Bodies,
        role: &'static str,
        index: usize,
        what: impl Into<cad_words::Text>,
        pieces: bool,
    ) -> (PickVerdict, Option<(&'a Body, Vec<u32>)>) {
        let mut pick = PickVerdict {
            role,
            index,
            verdict: Verdict::Lost,
            problem: None,
        };
        let (body, verdict) = self.on(bodies);
        let Some(body) = body else {
            pick.problem = Some(words::THE_BODY_IT_WAS_ON_IS.into());
            return (pick, None);
        };
        pick.verdict = verdict;
        let found = pick.verdict.all();
        pick.problem = match &pick.verdict {
            Verdict::Lost => Some(words::what_is_not_on_the_body(what.into())),
            Verdict::Ambiguous(_) => Some(words::what_could_be_more_than_one(what.into())),
            Verdict::Followed(v) if v.len() > 1 && !pieces => {
                Some(words::what_was_split_by_an_edit(what.into()))
            }
            _ => None,
        };
        if pick.problem.is_some() {
            return (pick, None);
        }
        (pick, Some((body, found)))
    }

    /// Where it is on the bodies now, one element, or refused saying why.
    pub fn find_one<'a>(
        &self,
        bodies: &'a Bodies,
        what: impl Into<cad_words::Text>,
    ) -> Result<(&'a Body, u32, Verdict), BuildError> {
        let what: cad_words::Text = what.into();
        let (pick, found) = self.pick(bodies, "pick", 0, what.clone(), false);
        match found {
            Some((body, v)) if v.len() == 1 => Ok((body, v[0], pick.verdict)),
            _ => Err(refused(&[pick]).unwrap_or_else(|| {
                BuildError::new(
                    words::MISSING_GEOMETRY,
                    words::what_is_gone_pick_it_again(what),
                )
            })),
        }
    }

    pub fn kind(&self) -> Kind {
        self.reference.kind
    }
}
