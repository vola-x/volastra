//! Sheet Checks: what would come back wrong from the shop,
//! said where it is, and the limits it is held to. State and commands, GPUI-free; the panel
//! is `evaluate_panels::sheet_checks`. Warnings only: nothing here stops a build.
//!
//! Every limit shows, as its rule's words and what they come to here, or as typed: none
//! is assumed silently, and a shop's own tools come first.

use crate::app_state::{AppState, KernelReply, OpenDocument, block, human_text};
use crate::busy::Task;
use crate::evaluate::{EvalPanel, EvalReply, read_value};
use crate::part_state::PartField;
use crate::sheet_bends::{str_arg, u64_arg};
use cad_core::sheet_metal::SheetLimits;
use cad_core::units::{Quantity, Units};
use cad_protocol::methods::part::{SetSheetLimitsParams, SheetCheckBody, SheetFinding};
use cad_sketch::tools::FieldKind;
use cad_words::Shown;
use cad_words::ui::sheet_checks as words;
use serde_json::Value;

/// One limit the checks hold the part to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    HoleToBend,
    Flange,
    ReliefWidth,
    ReliefDepth,
}

impl Limit {
    pub const ALL: [Limit; 4] = [
        Limit::HoleToBend,
        Limit::Flange,
        Limit::ReliefWidth,
        Limit::ReliefDepth,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Limit::HoleToBend => "hole_to_bend",
            Limit::Flange => "flange",
            Limit::ReliefWidth => "relief_width",
            Limit::ReliefDepth => "relief_depth",
        }
    }

    fn of(word: &str) -> Option<Limit> {
        Limit::ALL.into_iter().find(|l| l.word() == word)
    }

    pub fn label(self) -> &'static str {
        match self {
            Limit::HoleToBend => words::HOLE_TO_BEND.text(),
            Limit::Flange => words::SHORTEST_LEG.text(),
            Limit::ReliefWidth => words::RELIEF_WIDTH.text(),
            Limit::ReliefDepth => words::RELIEF_DEPTH.text(),
        }
    }

    pub fn typed(self, limits: &SheetLimits) -> Option<f64> {
        match self {
            Limit::HoleToBend => limits.hole_to_bend,
            Limit::Flange => limits.flange,
            Limit::ReliefWidth => limits.relief_width,
            Limit::ReliefDepth => limits.relief_depth,
        }
    }

    fn with(self, limits: SheetLimits, value: Option<f64>) -> SheetLimits {
        let mut out = limits;
        match self {
            Limit::HoleToBend => out.hole_to_bend = value,
            Limit::Flange => out.flange = value,
            Limit::ReliefWidth => out.relief_width = value,
            Limit::ReliefDepth => out.relief_depth = value,
        }
        out
    }

    /// What it comes to on this sheet: a range where it goes by a bend's radius.
    pub fn shown(self, sheet: &SheetCheckBody, units: Units) -> Shown {
        let short = |v: f64| units.number(v, Quantity::Length);
        let range = |[low, high]: [f64; 2]| {
            if (high - low).abs() < 1e-9 {
                short(low)
            } else {
                let (low, high) = (short(low), short(high));
                Shown::new(format!("{}\u{2013}{}", low.kept(), high.kept()))
            }
        };
        match self {
            Limit::HoleToBend => short(sheet.used.hole_to_bend),
            Limit::Flange => range(sheet.used.flange),
            Limit::ReliefWidth => short(sheet.used.relief_width),
            Limit::ReliefDepth => range(sheet.used.relief_depth),
        }
    }
}

/// Where a limit comes from, in the panel's words.
pub fn limit_words(which: Limit, typed: Option<f64>, _sheet: &SheetCheckBody) -> &'static str {
    if typed.is_some() {
        return words::TYPED_FOR_THIS_PART.text();
    }
    match which {
        Limit::HoleToBend => words::_2_5_THICKNESS_TO_WHERE_IT.text(),
        Limit::Flange => words::_4_THE_LARGER_OF_R_AND.text(),
        Limit::ReliefWidth => words::THE_THICKNESS.text(),
        Limit::ReliefDepth => words::THE_BEND_RADIUS_PAST_ITS_START.text(),
    }
}

/// What was looked at, so a clean sheet is seen to have been.
pub fn looked_at(bends: u32, holes: u32) -> String {
    words::checked_bends_and_holes(
        &words::n_bends(&bends).to_string(),
        &words::n_holes(&holes).to_string(),
    )
    .to_string()
}

impl OpenDocument {
    /// The check chosen in its panel, while it is open.
    pub fn check_chosen(&self) -> Option<&SheetFinding> {
        if self.evaluate.panel != Some(EvalPanel::SheetChecks) {
            return None;
        }
        let (body, finding) = self.evaluate.check_chosen?;
        self.evaluate
            .checks
            .as_ref()?
            .bodies
            .get(body)?
            .findings
            .get(finding)
    }
}

impl AppState {
    /// Asks what the checks find now: its panel says Reading… meanwhile.
    pub(crate) fn ask_sheet_checks(&mut self) {
        let Some(doc) = self.active().map(|d| d.id) else {
            return;
        };
        self.worker.submit_as(Task::Background, move |k| {
            let reply = match block(k.part_sheet_checks(doc)) {
                Ok(r) => EvalReply::SheetChecks(r),
                Err(e) => EvalReply::SheetChecksFailed(human_text(&e)),
            };
            KernelReply::Evaluate { doc, reply }
        });
    }

    /// A panel's command; none if it is no command of this panel's.
    pub(crate) fn sheet_checks_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        Some(match id {
            "evaluate.check_select" => self.choose_check(args),
            "evaluate.sheet_limit" => self.sheet_limit(args),
            "evaluate.sheet_limit_clear" => self.sheet_limit_clear(args),
            _ => return None,
        })
    }

    fn choose_check(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let body = u64_arg(args, "body")? as usize;
        let finding = u64_arg(args, "finding")? as usize;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let chosen = (body, finding);
        d.evaluate.check_chosen = (d.evaluate.check_chosen != Some(chosen)).then_some(chosen);
        Ok(())
    }

    /// A click on a limit: its field opens on it as typed, or on what its rule comes to
    /// where that is one number.
    fn sheet_limit(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let which =
            Limit::of(str_arg(args, "which")?).ok_or(cad_words::Text::from(words::WHICH_LIMIT))?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let r = d
            .evaluate
            .checks
            .as_ref()
            .ok_or(cad_words::Text::from(words::IT_IS_STILL_READING))?;
        let text = match which.typed(&r.limits) {
            Some(v) => d.units.number(v, Quantity::Length),
            None => r
                .bodies
                .first()
                .map_or_else(Shown::default, |b| which.shown(b, d.units)),
        };
        d.begin_typing(PartField::SheetLimit(which), text.kept().to_owned());
        Ok(())
    }

    /// A limit typed. Left as it opened, or a range or nothing left in it, nothing changes:
    /// a click in and out must not make a rule into a number.
    pub(crate) fn type_sheet_limit(
        &mut self,
        which: Limit,
        text: &str,
    ) -> Result<(), cad_words::Text> {
        let text = text.trim();
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let r = d
            .evaluate
            .checks
            .as_ref()
            .ok_or(cad_words::Text::from(words::IT_IS_STILL_READING))?;
        let limits = r.limits;
        let opened_on = match which.typed(&limits) {
            Some(v) => d.units.number(v, Quantity::Length),
            None => r
                .bodies
                .first()
                .map_or_else(Shown::default, |b| which.shown(b, d.units)),
        };
        if text.is_empty() || opened_on == text {
            return Ok(());
        }
        let value = read_value(d, text, FieldKind::Length)?;
        if value < 0.0 {
            return Err(cad_words::Text::from(words::A_LIMIT_MUST_BE_ZERO_OR));
        }
        self.send_limits(which.with(limits, Some(value)));
        Ok(())
    }

    fn sheet_limit_clear(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let which =
            Limit::of(str_arg(args, "which")?).ok_or(cad_words::Text::from(words::WHICH_LIMIT))?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let limits = d
            .evaluate
            .checks
            .as_ref()
            .ok_or(cad_words::Text::from(words::IT_IS_STILL_READING))?
            .limits;
        self.send_limits(which.with(limits, None));
        Ok(())
    }

    fn send_limits(&mut self, limits: SheetLimits) {
        let Some(doc) = self.active().map(|d| d.id) else {
            return;
        };
        self.worker.submit(move |k| {
            let params = SetSheetLimitsParams { doc, limits };
            match block(k.part_set_sheet_limits(params)) {
                Ok(tree) => KernelReply::PartChanged { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::SET_THE_SHEETS_LIMITS.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        // the checks follow
        self.refresh_tree(doc, words::SET_THE_SHEETS_LIMITS, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::methods::part::LimitsUsed;

    fn sheet() -> SheetCheckBody {
        SheetCheckBody {
            thickness: 2.0,
            used: LimitsUsed {
                hole_to_bend: 5.0,
                flange: [8.0, 12.0],
                relief_width: 2.0,
                relief_depth: [3.0, 3.0],
            },
            ..Default::default()
        }
    }

    #[test]
    fn a_limit_shows_what_it_comes_to_here() {
        let s = sheet();
        assert_eq!(Limit::HoleToBend.shown(&s, cad_core::units::Units::MM), "5");
        assert_eq!(
            Limit::Flange.shown(&s, cad_core::units::Units::MM),
            "8\u{2013}12",
            "by each bend's radius"
        );
        assert_eq!(
            Limit::ReliefDepth.shown(&s, cad_core::units::Units::MM),
            "3",
            "one number where it is one"
        );
    }

    #[test]
    fn a_limit_says_where_it_comes_from() {
        let s = sheet();
        assert!(limit_words(Limit::HoleToBend, None, &s).starts_with("2.5"));
        assert_eq!(
            limit_words(Limit::HoleToBend, Some(4.0), &s),
            "Typed for this part"
        );
    }

    #[test]
    fn each_limit_changes_itself_alone() {
        for which in Limit::ALL {
            assert_eq!(Limit::of(which.word()), Some(which));
            let set = which.with(SheetLimits::default(), Some(7.0));
            assert_eq!(which.typed(&set), Some(7.0));
            for other in Limit::ALL.into_iter().filter(|o| *o != which) {
                assert_eq!(other.typed(&set), None);
            }
            assert_eq!(which.with(set, None), SheetLimits::default());
        }
    }

    #[test]
    fn a_clean_sheet_says_what_was_looked_at() {
        assert_eq!(looked_at(2, 1), "Checked 2 bends and 1 hole");
        assert_eq!(looked_at(1, 0), "Checked 1 bend and 0 holes");
    }
}
