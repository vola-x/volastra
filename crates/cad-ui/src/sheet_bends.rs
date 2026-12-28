//! Bend Data: every bend of each sheet body, what it comes
//! to in the flat and what says so; what the sheet's bends follow, and a rule of a bend's
//! own. State and commands, GPUI-free; the panel is `evaluate_panels::bends`.
//!
//! A bend's own rule rebuilds nothing, a cut placed in the flat apart, and the flat
//! follows. The sheet's rule is kept on its Base Flange. A table goes in whole, the
//! part's own copy (`sheet_tables`): what it came from changing later changes no part
//! unasked.

use crate::app_state::{AppState, KernelReply, OpenDocument, block, human_text};
use crate::busy::Task;
use crate::evaluate::{EvalPanel, EvalReply, read_value};
use crate::part_state::PartField;
use cad_core::ids::ObjectName;
use cad_core::sheet_metal::{BendLength, BendRule, BendTable};
use cad_core::units::{Quantity, Units};
use cad_protocol::methods::part::{BendInfo, SetBendParams, SetSheetRuleParams, SheetBends};
use cad_sketch::tools::FieldKind;
use cad_words::ui::sheet_bends as words;
use serde_json::Value;

/// A rule typed as one number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    K,
    Allowance,
    Deduction,
}

impl Typed {
    pub fn word(self) -> &'static str {
        match self {
            Typed::K => "k",
            Typed::Allowance => "allowance",
            Typed::Deduction => "deduction",
        }
    }

    fn of(word: &str) -> Option<Typed> {
        match word {
            "k" => Some(Typed::K),
            "allowance" => Some(Typed::Allowance),
            "deduction" => Some(Typed::Deduction),
            _ => None,
        }
    }

    /// What its figure measures: a K none, an allowance or deduction a
    /// length.
    pub fn quantity(self) -> Quantity {
        match self {
            Typed::K => Quantity::Number,
            _ => Quantity::Length,
        }
    }

    /// The unit its field reads in: a K's word, else the part's length.
    pub fn unit(self, units: Units) -> String {
        match self {
            Typed::K => "K".to_owned(),
            _ => units.suffix(Quantity::Length),
        }
    }

    /// Its figure as its field shows it, in the part's units.
    pub fn shown(self, v: f64, units: Units) -> cad_words::Shown {
        units.number(v, self.quantity())
    }

    fn field(self) -> FieldKind {
        match self {
            Typed::K => FieldKind::Factor,
            _ => FieldKind::Length,
        }
    }

    fn rule(self, value: f64) -> BendRule {
        match self {
            Typed::K => BendRule::K(value),
            Typed::Allowance => BendRule::Allowance(value),
            Typed::Deduction => BendRule::Deduction(value),
        }
    }

    /// Which it is, if `rule` is one.
    pub fn of_rule(rule: &BendRule) -> Option<Typed> {
        match rule {
            BendRule::K(_) => Some(Typed::K),
            BendRule::Allowance(_) => Some(Typed::Allowance),
            BendRule::Deduction(_) => Some(Typed::Deduction),
            _ => None,
        }
    }

    /// What a length comes to in these terms: what a field opens on.
    fn read(self, l: &BendLength) -> Option<f64> {
        match self {
            Typed::K => Some(l.k),
            Typed::Allowance => Some(l.allowance),
            Typed::Deduction => l.deduction,
        }
    }

    /// A rule's own number.
    pub fn value_of(rule: &BendRule) -> Option<f64> {
        match rule {
            BendRule::K(v) | BendRule::Allowance(v) | BendRule::Deduction(v) => Some(*v),
            _ => None,
        }
    }
}

/// A number with no unit (a K, a ratio) as the panel shows it: three
/// places at most, so a K of 0.325 is not 0.33 (`Units::number`, the one
/// way a value reads; a length goes through the part's units).
pub fn short(v: f64) -> cad_words::Shown {
    Units::MM.number(v, Quantity::Number)
}

/// Where a bend's figures come from, in a few words.
pub fn source_words(bend: &BendInfo, sheet: &SheetBends) -> String {
    match &bend.own {
        Some(rule) => words::words_for_this_bend(rule.words()).to_string(),
        None => words::follows_the_sheet_words(sheet.rule.words()).to_string(),
    }
}

/// The materials with a table, by name: what a sheet can take one from.
pub fn tabled_materials(d: &OpenDocument) -> Vec<(String, BendTable)> {
    d.library()
        .materials
        .iter()
        .filter_map(|m| Some((m.name.clone(), m.bends.clone()?)))
        .collect()
}

/// What opening Bend Data asks of the server: its list may have moved on since.
impl AppState {
    pub(crate) fn bend_data_opened(&mut self) {
        self.ask_bends();
        self.pdm_load_bend_tables();
    }
}

impl OpenDocument {
    pub(crate) fn sheet_named(&self, body: &ObjectName) -> Option<&SheetBends> {
        self.evaluate
            .bends
            .as_ref()?
            .bodies
            .iter()
            .find(|b| &b.body == body)
    }

    fn bend_by_id(&self, id: u64) -> Option<(&SheetBends, &BendInfo)> {
        self.evaluate
            .bends
            .as_ref()?
            .bodies
            .iter()
            .find_map(|s| Some((s, s.bends.iter().find(|b| b.id == id)?)))
    }

    /// The faces of the bend chosen in the panel, or of the check chosen in its panel, to
    /// light it.
    pub fn bend_chosen_faces(&self) -> Vec<cad_core::ids::ElementName> {
        if let Some(f) = self.check_chosen().filter(|_| self.feature_tool.is_none()) {
            return f.faces.clone();
        }
        let chosen = self.evaluate.bend_chosen.filter(|_| {
            self.evaluate.panel == Some(EvalPanel::Bends) && self.feature_tool.is_none()
        });
        chosen
            .and_then(|id| self.bend_by_id(id))
            .map(|(_, b)| b.faces.clone())
            .unwrap_or_default()
    }

    /// The bend chosen in the panel, or the one the check chosen is about, while its
    /// panel is open: its line lights in the flat.
    pub fn bend_chosen(&self) -> Option<u64> {
        if let Some(f) = self.check_chosen() {
            return f.bend;
        }
        self.evaluate
            .bend_chosen
            .filter(|_| self.evaluate.panel == Some(EvalPanel::Bends))
    }
}

pub(crate) fn u64_arg(args: &Value, key: &str) -> Result<u64, cad_words::Text> {
    args.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| words::which_key(&key))
}

pub(crate) fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, cad_words::Text> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| words::which_key(&key))
}

impl AppState {
    /// Asks what the bends are now: its panel says Reading… meanwhile.
    pub(crate) fn ask_bends(&mut self) {
        let Some(doc) = self.active().map(|d| d.id) else {
            return;
        };
        self.worker.submit_as(Task::Background, move |k| {
            let reply = match block(k.part_bends(doc)) {
                Ok(r) => EvalReply::Bends(r),
                Err(e) => EvalReply::BendsFailed(human_text(&e)),
            };
            KernelReply::Evaluate { doc, reply }
        });
    }

    /// A panel's command; none if it is no command of this panel's.
    pub(crate) fn bends_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        Some(match id {
            "evaluate.bend_select" => self.choose_bend(args),
            "evaluate.bend_rule" => self.bend_rule(args),
            "evaluate.bend_value" => self.bend_value(args),
            "evaluate.sheet_rule" => self.sheet_rule(args),
            "evaluate.sheet_value" => self.sheet_value(args),
            "evaluate.sheet_table" => self.sheet_table(args),
            "evaluate.table_cell" => self.table_cell(args),
            "evaluate.table_add_row" => self.table_add_row(args),
            "evaluate.table_remove_row" => self.table_remove_row(args),
            "evaluate.table_name" => self.table_name(args),
            "evaluate.table_source" => self.table_source(args),
            "evaluate.table_keep" => self.table_keep(args),
            "evaluate.table_share" => self.table_share(args),
            "evaluate.table_forget" => self.table_forget(args),
            _ => return None,
        })
    }

    fn choose_bend(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let bend = u64_arg(args, "bend")?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        d.evaluate.bend_chosen = (d.evaluate.bend_chosen != Some(bend)).then_some(bend);
        Ok(())
    }

    /// What a bend follows: its sheet at once, a number once it is typed, the field
    /// opening on what the bend comes to now.
    fn bend_rule(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let bend = u64_arg(args, "bend")?;
        let word = str_arg(args, "rule")?;
        if word == "sheet" {
            self.send_bend(bend, None);
            return Ok(());
        }
        let kind = Typed::of(word).ok_or(cad_words::Text::from(words::WHICH_RULE))?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let (_, b) = d
            .bend_by_id(bend)
            .ok_or(cad_words::Text::from(words::THAT_BEND_IS_GONE))?;
        let text = b
            .length
            .as_ref()
            .and_then(|l| kind.read(l))
            .map_or_else(String::new, |v| short(v).kept().to_owned());
        d.begin_typing(PartField::BendValue { bend, kind }, text);
        Ok(())
    }

    /// A click on a bend's own value.
    fn bend_value(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let bend = u64_arg(args, "bend")?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let (_, b) = d
            .bend_by_id(bend)
            .ok_or(cad_words::Text::from(words::THAT_BEND_IS_GONE))?;
        let own = b
            .own
            .as_ref()
            .ok_or(cad_words::Text::from(words::IT_FOLLOWS_ITS_SHEET))?;
        let kind = Typed::of_rule(own).ok_or(cad_words::Text::from(words::IT_FOLLOWS_A_TABLE))?;
        let text = Typed::value_of(own).map_or_else(String::new, |v| short(v).kept().to_owned());
        d.begin_typing(PartField::BendValue { bend, kind }, text);
        Ok(())
    }

    fn sheet_rule(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let body = ObjectName::from(str_arg(args, "body")?);
        let word = str_arg(args, "rule")?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let sheet = d
            .sheet_named(&body)
            .ok_or(cad_words::Text::from(words::THAT_BODY_IS_GONE))?;
        if word == "table" {
            // again: the list closes, whatever it follows staying as it is
            let open = d.evaluate.table_asked.as_ref() == Some(&body);
            d.evaluate.table_asked = (!open).then_some(body);
            return Ok(());
        }
        let kind = Typed::of(word).ok_or(cad_words::Text::from(words::WHICH_RULE))?;
        let own = (Typed::of_rule(&sheet.rule) == Some(kind))
            .then(|| Typed::value_of(&sheet.rule))
            .flatten();
        // what the first bend comes to, where it is another kind of rule
        let now = own.or_else(|| {
            sheet
                .bends
                .iter()
                .find_map(|b| kind.read(b.length.as_ref()?))
        });
        let text = now.map_or_else(String::new, |v| short(v).kept().to_owned());
        d.evaluate.table_asked = None;
        d.begin_typing(PartField::SheetValue { body, kind }, text);
        Ok(())
    }

    fn sheet_value(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let body = ObjectName::from(str_arg(args, "body")?);
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let sheet = d
            .sheet_named(&body)
            .ok_or(cad_words::Text::from(words::THAT_BODY_IS_GONE))?;
        let kind =
            Typed::of_rule(&sheet.rule).ok_or(cad_words::Text::from(words::IT_FOLLOWS_A_TABLE))?;
        let text =
            Typed::value_of(&sheet.rule).map_or_else(String::new, |v| short(v).kept().to_owned());
        d.begin_typing(PartField::SheetValue { body, kind }, text);
        Ok(())
    }

    /// A typed value of this panel's kept: what `commit_part_typing` calls.
    pub(crate) fn type_bend_field(
        &mut self,
        target: PartField,
        text: &str,
    ) -> Result<(), cad_words::Text> {
        if text.is_empty() {
            return Ok(());
        }
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        match target {
            PartField::BendValue { bend, kind } => {
                // left as it opened on a rule of its own: a click in and out must not
                // round a figure down to what its field shows
                let own = d.bend_by_id(bend).and_then(|(_, b)| b.own.as_ref());
                if own.is_some_and(|r| {
                    Typed::of_rule(r) == Some(kind)
                        && Typed::value_of(r)
                            .is_some_and(|v| kind.shown(v, d.units) == *text.trim())
                }) {
                    return Ok(());
                }
                let value = read_value(d, text, kind.field())?;
                self.send_bend(bend, Some(kind.rule(value)));
            }
            PartField::SheetValue { body, kind } => {
                let rule = d.sheet_named(&body).map(|s| &s.rule);
                if rule.is_some_and(|r| {
                    Typed::of_rule(r) == Some(kind)
                        && Typed::value_of(r)
                            .is_some_and(|v| kind.shown(v, d.units) == *text.trim())
                }) {
                    return Ok(());
                }
                let value = read_value(d, text, kind.field())?;
                self.send_sheet_rule(body, kind.rule(value));
            }
            target => self.type_table_field(target, text)?,
        }
        Ok(())
    }

    fn send_bend(&mut self, bend: u64, rule: Option<BendRule>) {
        let Some(doc) = self.active().map(|d| d.id) else {
            return;
        };
        self.worker.submit(move |k| {
            let params = SetBendParams { doc, bend, rule };
            match block(k.part_set_bend(params)) {
                Ok(tree) => KernelReply::PartChanged { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::SET_THE_BENDS_RULE.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        // the flat and the list follow
        self.refresh_tree(doc, words::SET_THE_BENDS_RULE, None);
    }

    pub(crate) fn send_sheet_rule(&mut self, body: ObjectName, rule: BendRule) {
        let Some(doc) = self.active().map(|d| d.id) else {
            return;
        };
        self.worker.submit(move |k| {
            let params = SetSheetRuleParams { doc, body, rule };
            match block(k.part_set_sheet_rule(params)) {
                Ok(tree) => KernelReply::PartChanged { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::SET_THE_SHEETS_RULE.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        self.refresh_tree(doc, words::SET_THE_SHEETS_RULE, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_shows_three_places_at_most() {
        assert_eq!(short(0.325), "0.325");
        assert_eq!(short(0.4), "0.4");
        assert_eq!(short(90.0), "90");
        assert_eq!(short(4.16239), "4.162");
        assert_eq!(short(-0.0001), "0");
    }

    #[test]
    fn a_typed_rule_reads_back_as_itself() {
        for (kind, word) in [
            (Typed::K, "k"),
            (Typed::Allowance, "allowance"),
            (Typed::Deduction, "deduction"),
        ] {
            assert_eq!(Typed::of(word), Some(kind));
            assert_eq!(kind.word(), word);
            let rule = kind.rule(0.3);
            assert_eq!(Typed::of_rule(&rule), Some(kind));
            assert_eq!(Typed::value_of(&rule), Some(0.3));
        }
        let table = BendRule::Table(
            cad_core::sheet_metal::KTable::new(vec![cad_core::sheet_metal::KRow {
                r_over_t: 1.0,
                k: 0.3,
            }])
            .unwrap(),
        );
        assert_eq!(Typed::of_rule(&table), None);
    }

    #[test]
    fn a_field_opens_on_what_the_bend_comes_to() {
        let l = BendLength {
            allowance: 4.2,
            deduction: None,
            k: 0.4,
        };
        assert_eq!(Typed::K.read(&l), Some(0.4));
        assert_eq!(Typed::Allowance.read(&l), Some(4.2));
        assert_eq!(Typed::Deduction.read(&l), None, "none near 180");
    }
}
