//! The app's own sentences for picking: the
//! qualifiers' refusals, what a count or a rule says when an input's
//! picks fall short, the verdicts' standard reasons and the box's
//! standard sentences. A tool's prompts are in its contract. Every one is
//! held to the app's voice (`voice::check`) by the conformance suite,
//! and the engine's reasons pass the same check.
//!
//! The app still has its own copies of a few (`PickState::lost`'s,
//! `command_bar::NOT_BUILT`, the boxes' "None yet") until the tool panel
//! reads these (step 3).

use crate::contract::Rule;
use crate::verdict::InputVerdict;
use cad_words::tools::messages as words;

/// A curved face where flat ones are taken.
pub const NOT_FLAT: cad_words::Msg = words::THAT_FACE_IS_NOT_FLAT;
/// A face with no axis where round ones are taken.
pub const NOT_ROUND: cad_words::Msg = words::THAT_FACE_IS_NOT_ROUND;
pub const NOT_FLAT_OR_ROUND: cad_words::Msg = words::THAT_FACE_IS_NEITHER_FLAT_NOR;
pub const EDGE_NOT_STRAIGHT: cad_words::Msg = words::THAT_EDGE_IS_NOT_STRAIGHT;
pub const CURVE_NOT_STRAIGHT: cad_words::Msg = words::THAT_CURVE_IS_NOT_STRAIGHT;
pub const EDGE_NOT_ROUND: cad_words::Msg = words::THAT_EDGE_IS_NOT_A_CIRCLE;
pub const CURVE_NOT_ROUND: cad_words::Msg = words::THAT_CURVE_IS_NOT_A_CIRCLE;
pub const EDGE_NOT_STRAIGHT_OR_ROUND: cad_words::Msg = words::THAT_EDGE_IS_NOT_STRAIGHT_A;
pub const CURVE_NOT_STRAIGHT_OR_ROUND: cad_words::Msg = words::THAT_CURVE_IS_NOT_A_LINE;
/// Inside a sketch, the model's or another sketch's selected for a tool
/// that copies or changes the sketch's own (a sketch pattern's entities).
pub const NOT_OWN: cad_words::Msg = words::THAT_IS_THE_MODELS_OR_ANOTHER;
/// A construction curve selected for a tool making geometry of it
/// (`app_state::REFERENCE_ONLY`'s words).
pub const CONSTRUCTION_CURVE: cad_words::Msg = words::A_CONSTRUCTION_CURVE_IS_FOR_REFERENCE;
pub const CONSTRUCTION_POINT: cad_words::Msg = words::A_CONSTRUCTION_POINT_IS_FOR_REFERENCE;

/// `Rule::SameBody` broken.
pub const SAME_BODY: cad_words::Msg = words::PICK_THEM_ALL_ON_ONE_BODY;
/// `Rule::SameSketch` broken.
pub const SAME_SKETCH: cad_words::Msg = words::PICK_THEM_ALL_FROM_ONE_SKETCH;
/// `Rule::Distinct` broken.
pub const DISTINCT: cad_words::Msg = words::ONE_OF_THEM_IS_PICKED_TWICE;
/// `Rule::EndToEnd` with a gap.
pub const GAP: cad_words::Msg = words::THEY_DO_NOT_RUN_END_TO;
/// `Rule::Closed` not closed.
pub const NOT_CLOSED: cad_words::Msg = words::THEY_DO_NOT_CLOSE_PICK_THE;
/// `Rule::EndToEnd` or `Rule::Closed` with a branch, or a loop beside
/// other pieces.
pub const BRANCH: cad_words::Msg = words::THEY_DO_NOT_RUN_AS_ONE;
/// `Rule::Coplanar` broken.
pub const NOT_COPLANAR: cad_words::Msg = words::THEY_ARE_NOT_IN_ONE_PLANE;

/// `Verdict::Lost`'s reason when an earlier feature changed
/// (`PickState::lost`'s words).
pub const LOST: cad_words::Msg = words::LOST_AN_EARLIER_FEATURE_CHANGED_AND;
/// `Verdict::Lost`'s reason when a Delete Body took it.
pub const DELETED: cad_words::Msg = words::DELETED_A_DELETE_BODY_BEFORE_THIS;
/// What an ambiguous entry says: a click offers the candidates.
pub const AMBIGUOUS: cad_words::Msg = words::IT_COULD_BE_ONE_OF_SEVERAL;
/// What a changed entry's note says.
pub const CHANGED: cad_words::Msg = words::FOUND_BUT_ITS_SHAPE_CHANGED_CHECK;

/// A click into a box of as many as it takes, none of them it.
pub const FULL: cad_words::Msg = words::THAT_BOX_IS_FULL_TAKE_ONE;
/// An empty box's second line.
pub const NONE_YET: cad_words::Msg = words::NONE_YET;
/// A choice or a switch not built yet, in its tooltip.
pub const NOT_BUILT: cad_words::Msg = words::NOT_BUILT_YET;

/// Every sentence written here, for the voice check.
pub const ALL: &[cad_words::Msg] = &[
    NOT_FLAT,
    NOT_ROUND,
    NOT_FLAT_OR_ROUND,
    EDGE_NOT_STRAIGHT,
    CURVE_NOT_STRAIGHT,
    EDGE_NOT_ROUND,
    CURVE_NOT_ROUND,
    EDGE_NOT_STRAIGHT_OR_ROUND,
    CURVE_NOT_STRAIGHT_OR_ROUND,
    NOT_OWN,
    CONSTRUCTION_CURVE,
    CONSTRUCTION_POINT,
    SAME_BODY,
    SAME_SKETCH,
    DISTINCT,
    GAP,
    NOT_CLOSED,
    BRANCH,
    NOT_COPLANAR,
    LOST,
    DELETED,
    AMBIGUOUS,
    CHANGED,
    FULL,
    NONE_YET,
    NOT_BUILT,
];

/// `n` short of an input's count.
pub fn needs_more(n: u32) -> cad_words::Text {
    words::pick_n_more(words(n))
}

/// `have` picked where `most` go.
pub fn too_many(most: u32, have: u32) -> cad_words::Text {
    words::only_most_go_here_take_most2(most, words(most), words(have.saturating_sub(most)))
}

/// What `rule` says, broken as `verdict`.
pub fn rule(rule: Rule, verdict: InputVerdict) -> cad_words::Msg {
    match (rule, verdict) {
        (Rule::SameBody, _) => SAME_BODY,
        (Rule::SameSketch, _) => SAME_SKETCH,
        (Rule::Distinct, _) => DISTINCT,
        (Rule::Coplanar, _) => NOT_COPLANAR,
        (Rule::EndToEnd | Rule::Closed, InputVerdict::TooMany) => BRANCH,
        (Rule::Closed, _) => NOT_CLOSED,
        (Rule::EndToEnd, _) => GAP,
    }
}

/// A count as a word up to twelve (the way the app writes "three
/// references at most"), in figures past it.
pub fn words(n: u32) -> cad_words::Text {
    const WORDS: [cad_words::Msg; 13] = [
        words::COUNT_NONE,
        words::COUNT_ONE,
        words::COUNT_TWO,
        words::COUNT_THREE,
        words::COUNT_FOUR,
        words::COUNT_FIVE,
        words::COUNT_SIX,
        words::COUNT_SEVEN,
        words::COUNT_EIGHT,
        words::COUNT_NINE,
        words::COUNT_TEN,
        words::COUNT_ELEVEN,
        words::COUNT_TWELVE,
    ];
    WORDS
        .get(n as usize)
        .map_or_else(|| cad_words::Text::verbatim(n.to_string()), |w| (*w).into())
}

/// Every sentence made here, with counts it says differently (one, a
/// word, a figure), for the voice check beside [`ALL`].
pub fn made() -> Vec<String> {
    let mut out = vec![];
    for n in [1, 2, 12, 13, 250] {
        out.push(needs_more(n).english());
        out.push(too_many(n, n + 1).english());
        out.push(too_many(n, n + 20).english());
    }
    for rule in [
        Rule::SameBody,
        Rule::SameSketch,
        Rule::Distinct,
        Rule::EndToEnd,
        Rule::Closed,
        Rule::Coplanar,
    ] {
        for verdict in [InputVerdict::NeedsMore(1), InputVerdict::TooMany] {
            out.push(self::rule(rule, verdict).english().to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_say_how_many_in_words() {
        assert_eq!(needs_more(1), "Select one more");
        assert_eq!(needs_more(13), "Select 13 more");
        assert_eq!(too_many(1, 2), "Only one item fits here. Remove one.");
        assert_eq!(too_many(3, 5), "Only three items fit here. Remove two.");
        assert_eq!(rule(Rule::Closed, InputVerdict::NeedsMore(1)), NOT_CLOSED);
        assert_eq!(rule(Rule::Closed, InputVerdict::TooMany), BRANCH);
        assert_eq!(rule(Rule::EndToEnd, InputVerdict::NeedsMore(1)), GAP);
    }
}
