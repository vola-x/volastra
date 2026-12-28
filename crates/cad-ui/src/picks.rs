//! What the view picks right now: the model takes everything; choosing
//! where a sketch goes takes planes and flat faces; a running tool takes
//! what it says it needs (a fillet, edges). Picking and hover follow the
//! one declaration (`OpenDocument::picks`), so no state needs a picking
//! path of its own. GPUI-free.
//!
//! `Picks` and its named sets live in `cad-tools`, where
//! every tool's contract names them; the view reads them from there. A
//! new set goes there, never written here or in a tool's module
//! (`scripts/check-tools.sh`). What an entry of a pick box is, is the
//! engine's verdict on it (`cad_tools::Verdict`):
//! used, refused, lost; the app says lost of what it holds that the part
//! before the feature no longer has (`lost`).

pub use cad_tools::Picks;

pub use cad_tools::Verdict;

/// Lost from the part before the feature (`FeatureTool::gone`, its word
/// "missing" or "deleted"): `Verdict::Lost` with the standard reason.
pub fn lost(word: &str) -> Verdict {
    let reason = match word {
        "deleted" => cad_tools::messages::DELETED,
        _ => cad_tools::messages::LOST,
    };
    Verdict::Lost {
        reason: reason.into(),
    }
}

/// Lost, with its own reason.
pub fn lost_because(why: impl Into<cad_words::Text>) -> Verdict {
    Verdict::Lost { reason: why.into() }
}

/// The word a lost entry's row says: "deleted" where a Delete Body took
/// it, else "missing" (the protocol's `LOST_DELETED`, `LOST_MISSING`).
pub fn lost_word(v: &Verdict) -> Option<&'static str> {
    use cad_words::ui::picks as words;
    match v {
        Verdict::Lost { reason } if reason.is(cad_tools::messages::DELETED) => {
            Some(words::DELETED.text())
        }
        Verdict::Lost { .. } | Verdict::Ambiguous { .. } => Some(words::MISSING.text()),
        _ => None,
    }
}

/// The first of `a` and `b` that is not used: `a` unless it is fine.
pub fn or(a: Verdict, b: Verdict) -> Verdict {
    if a.is_ok() { b } else { a }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lost_says_why_and_wins_over_ok() {
        let lost = lost("deleted");
        assert_eq!(lost_word(&lost), Some("deleted"));
        assert!(lost.says().is_some_and(|w| w.starts_with("Deleted")));
        assert_eq!(lost_word(&super::lost("missing")), Some("missing"));
        assert_eq!(or(Verdict::Ok, lost.clone()), lost);
        let refused = Verdict::Refused {
            reason: cad_words::Text::verbatim("does not fit"),
        };
        assert_eq!(or(refused.clone(), lost), refused);
        assert_eq!(lost_word(&Verdict::Ok), None);
    }
}
