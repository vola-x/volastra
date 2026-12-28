//! The Flat Pattern view: folded or
//! flat is how the part is looked at, like Edges or Render. Nothing here
//! changes the part, its history or whether it needs saving. GPUI-free.
//!
//! A running tool or an open sketch picks on the folded model, whose element
//! numbers the flat does not share, so either folds the view back for as long
//! as it lasts, and what the view shows follows on the next tick. The flat
//! picks too, its faces and edges naming their features;
//! what starts a tool drops a flat pick first (`AppState::execute_inner`).

use crate::app_state::{AppState, OpenDocument};
use cad_core::ids::DocId;
use cad_protocol::methods::part::{FlatBody, FlatResult};
use cad_words::ui::sheet_view as words;

impl OpenDocument {
    /// Whether it should show flat now.
    pub fn wants_flat(&self) -> bool {
        self.flat && self.feature_tool.is_none() && self.session().is_none()
    }

    /// Why a sheet stands folded while the flat is asked for, for as long as it does.
    pub fn flat_refused(&self) -> Option<cad_words::Text> {
        if !self.flat_shown {
            return None;
        }
        let flat = self.flat_info.as_ref()?;
        flat.bodies.iter().find_map(|b| b.refused.clone())
    }

    /// Whether the flat asked for is what shows, every sheet of it: what lights is lit
    /// where it lies flat, else on the folded part.
    pub fn lies_flat(&self) -> bool {
        self.flat_shown && self.flat_refused().is_none()
    }

    /// Whether any body at the bar is a sheet.
    pub fn has_sheet(&self) -> bool {
        self.bodies().iter().any(|b| b.sheet.is_some())
    }
}

/// What a flat body comes to, in a sentence: its two long sides, and its bends.
pub fn size_words(b: &FlatBody, units: cad_core::units::Units) -> String {
    let mut sides = [
        b.high[0] - b.low[0],
        b.high[1] - b.low[1],
        b.high[2] - b.low[2],
    ];
    sides.sort_by(f64::total_cmp);
    let length = cad_core::units::Quantity::Length;
    // a cut across a bend leaves it several lines, and it is still one bend
    let distinct: std::collections::HashSet<u64> = b.bends.iter().map(|l| l.bend).collect();
    let bends = match distinct.len() {
        0 => words::NO_BENDS.text().to_owned(),
        n => words::n_bends(&n).to_string(),
    };
    format!(
        "{} \u{d7} {}, {bends}",
        units.number(sides[2], length),
        units.show(sides[1], length)
    )
}

/// What the status bar says of what came back flat: why one will not lie flat,
/// else the size of what did. A refusal is worth stopping for; a size is not.
pub fn said(flat: &FlatResult, units: cad_core::units::Units) -> Option<(cad_words::Text, bool)> {
    if let Some(no) = flat.bodies.iter().find(|b| b.refused.is_some()) {
        let why = no.refused.clone().unwrap_or_default();
        return Some((words::that_sheet_stays_folded_why(why), true));
    }
    match flat.bodies.as_slice() {
        [] => None,
        [one] => Some((words::flat_pattern_units(&size_words(one, units)), false)),
        many => Some((words::count_sheets_flat(&many.len()), false)),
    }
}

impl AppState {
    /// `view.toggle_flat_pattern`.
    pub(crate) fn toggle_flat(&mut self) -> Result<(), cad_words::Text> {
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if !d.flat && !d.has_sheet() {
            return Err(words::IT_HAS_NO_SHEET_METAL_BODY.into());
        }
        d.flat = !d.flat;
        let doc = d.id;
        if !d.flat {
            d.flat_info = None;
        }
        self.refresh_model(doc);
        Ok(())
    }

    /// What the view shows follows what it should: a tool started or finished,
    /// a sketch opened or closed.
    pub(crate) fn follow_flat(&mut self) -> bool {
        let Some(d) = self.active() else { return false };
        let wanted = d.wants_flat();
        if d.flat_shown == wanted || d.flat_asked == Some(wanted) {
            return false;
        }
        let doc = d.id;
        self.refresh_model(doc);
        true
    }

    /// The shapes came: what they are, and what to say of them.
    pub(crate) fn flat_came(&mut self, doc: DocId, flat: Option<FlatResult>) {
        let Some(d) = self.doc_mut(doc) else { return };
        let was = d.flat_shown;
        d.flat_shown = flat.is_some();
        d.flat_asked = None;
        // its elements are numbered apart: what was picked or known of the one
        // says nothing of the other
        if was != d.flat_shown {
            d.element_info.clear();
            d.evaluate.distance = None;
            if d.evaluate.panel == Some(crate::evaluate::EvalPanel::Measure) {
                d.selection.clear();
            } else {
                // a face or edge picked on the one is another's on the other; a whole
                // feature or body selected is the same in both
                d.selection.items.retain(|i| i.element.is_none());
            }
        }
        let units = d.units;
        let words = flat.as_ref().filter(|_| !was).and_then(|f| said(f, units));
        d.flat_info = flat;
        if let Some((words, trouble)) = words {
            self.say(words, trouble);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(low: [f64; 3], high: [f64; 3], bends: usize) -> FlatBody {
        FlatBody {
            body: "Body".into(),
            low,
            high,
            thickness: 2.0,
            bends: vec![Default::default(); bends],
            ..Default::default()
        }
    }

    #[test]
    fn its_size_is_its_two_long_sides() {
        let b = body([0.0, 0.0, 0.0], [95.97, 2.0, 30.0], 1);
        assert_eq!(
            size_words(&b, cad_core::units::Units::MM),
            "95.97 \u{d7} 30 mm, 1 bend"
        );
    }

    #[test]
    fn a_refusal_is_said_first_and_as_trouble() {
        let mut no = body([0.0; 3], [1.0; 3], 0);
        no.refused = Some(cad_words::Text::verbatim("A wall is not at right angles"));
        let flat = FlatResult {
            bodies: vec![body([0.0; 3], [9.0, 1.0, 9.0], 2), no],
        };
        let (words, trouble) = said(&flat, cad_core::units::Units::MM).unwrap();
        assert!(trouble);
        assert!(words.contains("not at right angles"), "{words}");
    }

    #[test]
    fn nothing_flat_says_nothing() {
        assert_eq!(
            said(&FlatResult::default(), cad_core::units::Units::MM),
            None
        );
    }
}
