//! Verdicts: what the engine says of each pick after every preview or
//! build ([`Verdict`]), and what an input says of its picks as a whole
//! ([`InputVerdict`], with why: [`Status`]). The naming verdicts (`Lost`,
//! `Ambiguous`, `Changed`) are cad-topo's: the engine's references and the
//! app's boxes speak the same words. The app's `PickState` (Ok, Error,
//! Lost) grows into these with the tool panel (step 3).

use crate::contract::Rule;
use crate::messages;
use cad_core::ids::ElementRef;
use serde::{Deserialize, Serialize};

/// What the engine says of one pick.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict {
    /// Used.
    Ok,
    /// The engine could not use it ("This edge is too short for a 5 mm
    /// radius"); the reason in the app's voice.
    Refused {
        #[serde(with = "cad_words::wire")]
        reason: cad_words::Text,
    },
    /// An earlier change took it away (`messages::LOST`, `DELETED`).
    Lost {
        #[serde(with = "cad_words::wire")]
        reason: cad_words::Text,
    },
    /// After an edit it could be one of these: a click on it offers them.
    Ambiguous { candidates: Vec<ElementRef> },
    /// Found, but its geometry changed a lot.
    Changed,
}

/// How a box lights an entry, by its verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    /// As it is.
    Plain,
    /// The warning colour, the reason under the box and in its tooltip.
    Refused,
    /// The lost style, the reason in its tooltip.
    Lost,
    /// As it is, with a note.
    Note,
}

impl Verdict {
    pub fn is_ok(&self) -> bool {
        matches!(self, Verdict::Ok)
    }

    pub fn look(&self) -> Look {
        match self {
            Verdict::Ok => Look::Plain,
            Verdict::Refused { .. } => Look::Refused,
            Verdict::Lost { .. } | Verdict::Ambiguous { .. } => Look::Lost,
            Verdict::Changed => Look::Note,
        }
    }

    /// What the box says of it: the engine's reason, or the standard
    /// sentence; nothing while it is fine.
    pub fn says(&self) -> Option<cad_words::Text> {
        match self {
            Verdict::Ok => None,
            Verdict::Refused { reason } | Verdict::Lost { reason } => Some(reason.clone()),
            Verdict::Ambiguous { .. } => Some(messages::AMBIGUOUS.into()),
            Verdict::Changed => Some(messages::CHANGED.into()),
        }
    }
}

/// What an input says of its picks as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputVerdict {
    /// Enough, and they fit together.
    Ok,
    /// At least this many more: the input still wants picks (its prompt
    /// shows) and the tool waits.
    NeedsMore(u32),
    /// Some must go before it builds.
    TooMany,
}

/// An input's verdict with why: its count, or the rule its picks break,
/// and the sentence (`Input::status`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub verdict: InputVerdict,
    /// The rule broken; `None` for the count.
    pub rule: Option<Rule>,
    /// Why, under the box; none while Ok.
    pub message: Option<cad_words::Text>,
}

impl Status {
    pub const OK: Status = Status {
        verdict: InputVerdict::Ok,
        rule: None,
        message: None,
    };

    /// `n` short of its count.
    pub(crate) fn short(n: u32) -> Self {
        Self {
            verdict: InputVerdict::NeedsMore(n),
            rule: None,
            message: Some(messages::needs_more(n)),
        }
    }

    /// `have` where `most` go.
    pub(crate) fn over(most: u32, have: u32) -> Self {
        Self {
            verdict: InputVerdict::TooMany,
            rule: None,
            message: Some(messages::too_many(most, have)),
        }
    }

    /// `rule` broken, as `verdict`.
    pub(crate) fn rule(rule: Rule, verdict: InputVerdict) -> Self {
        Self {
            verdict,
            rule: Some(rule),
            message: Some(messages::rule(rule, verdict).into()),
        }
    }

    /// Whether the input still wants picks: its prompt shows.
    pub fn wants_more(&self) -> bool {
        matches!(self.verdict, InputVerdict::NeedsMore(_))
    }

    pub fn is_ok(&self) -> bool {
        self.verdict == InputVerdict::Ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_verdict_has_its_look_and_words() {
        let refused = Verdict::Refused {
            reason: cad_words::Text::verbatim("This edge is too short for a 5 mm radius"),
        };
        assert_eq!(refused.look(), Look::Refused);
        assert_eq!(
            refused.says().unwrap(),
            "This edge is too short for a 5 mm radius"
        );
        let lost = Verdict::Lost {
            reason: messages::LOST.into(),
        };
        assert_eq!(
            (lost.look(), lost.says()),
            (Look::Lost, Some(messages::LOST.into()))
        );
        let ambiguous = Verdict::Ambiguous { candidates: vec![] };
        assert_eq!(ambiguous.look(), Look::Lost);
        assert_eq!(ambiguous.says(), Some(messages::AMBIGUOUS.into()));
        assert_eq!(Verdict::Changed.look(), Look::Note);
        assert!(Verdict::Ok.is_ok() && Verdict::Ok.says().is_none());
    }
}
