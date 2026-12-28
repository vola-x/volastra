//! An algorithmic part's arguments: a row for each argument its script
//! declares, in their order, the part as the set showing makes it, and the
//! part number that set comes to. A change is what shows
//! (`algo.set_arguments`, a shown step, as Hide and Show are), never a
//! change to the part: the tab does not become unsaved, and a part
//! read-only here may still show another set. The rows are worked out here,
//! free of GPUI; `arguments_panel.rs` draws them.

use cad_words::ui::app_algo_args as words;
use std::collections::BTreeMap;

use cad_core::algo::{AlgoState, ArgKind, Declared, Limit, same};
use cad_core::ids::DocId;
use cad_core::units::{NoScope, Quantity, Units};
use cad_protocol::methods::algo as pa;
use serde_json::{Value, json};

use crate::app_script_run::Asked;
use crate::app_state::{AppState, block, human_text};
use crate::part_state::PartField;

/// A specified argument of more choices than this is a menu, not
/// segments.
pub const SEGMENTS_UP_TO: usize = 4;

/// What a run under way refuses a change with.
pub const BUSY: cad_words::Msg = words::THE_PART_IS_BUILDING_WAIT_FOR;

/// How an argument's row is changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// A value typed: a number with its unit, or text.
    Field,
    /// One of a few, side by side.
    Segments,
    /// One of many, from a menu.
    Menu,
    /// Yes or no.
    Switch,
}

/// One argument's row, as the panel draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct ArgRow {
    pub name: String,
    pub label: String,
    pub control: Control,
    /// The value showing, regular.
    pub value: Value,
    /// The value as the row shows it at rest: "32 mm", "Fluted", "VOL".
    pub shown: String,
    /// A limited argument's range, beside its field: "20 to 60 mm".
    pub range: Option<String>,
    /// A specified argument's choices: each value and how it reads.
    pub choices: Vec<(Value, String)>,
}

/// The quantity an argument's numbers are, for the part's units.
pub fn quantity(kind: ArgKind) -> Quantity {
    match kind {
        ArgKind::Length => Quantity::Length,
        ArgKind::Angle => Quantity::Angle,
        _ => Quantity::Number,
    }
}

/// `v`, a regular value of `d`, as a person reads it in the part's units: a
/// symbol written as a label ("Fluted"), a string as written.
pub fn shown(d: &Declared, v: &Value, units: Units) -> String {
    match (d.kind, v) {
        (ArgKind::Length | ArgKind::Angle, Value::Number(n)) => {
            let x = n.as_f64().unwrap_or(0.0);
            units.show(x, quantity(d.kind)).to_string()
        }
        (_, Value::String(s)) if d.symbol => Declared::label_of(s),
        _ => d.shown(v),
    }
}

/// A limited argument's range as its row says it: "20 to 60 mm", "1 to 8".
pub fn range_said(d: &Declared, units: Units) -> Option<String> {
    let Limit::Range { low, high } = d.limit else {
        return None;
    };
    let q = quantity(d.kind);
    let low = match d.kind {
        ArgKind::Length | ArgKind::Angle => units.number(low, q).to_string(),
        _ => d.shown(&Value::from(low)),
    };
    Some(words::low_to_units(&low, &(shown(d, &Value::from(high), units))).to_string())
}

/// The rows of `algo`'s arguments, in the order its script declares them,
/// each with the value showing.
pub fn rows(algo: &AlgoState, units: Units) -> Vec<ArgRow> {
    rows_of(&algo.declared, &algo.values, units)
}

/// The rows of what `declared` declares, each with its value in `values`
/// (its default where none): the tab's part's, or a component's set.
pub fn rows_of(
    declared: &[Declared],
    values: &BTreeMap<String, Value>,
    units: Units,
) -> Vec<ArgRow> {
    declared
        .iter()
        .map(|d| {
            let value = values
                .get(&d.name)
                .filter(|v| d.regular(v).is_ok())
                .cloned()
                .unwrap_or_else(|| d.default.clone());
            let choices: Vec<(Value, String)> = match &d.limit {
                Limit::OneOf { values } => values
                    .iter()
                    .map(|v| (v.clone(), shown(d, v, units)))
                    .collect(),
                _ => Vec::new(),
            };
            let control = match (d.kind, choices.len()) {
                (ArgKind::YesNo, _) => Control::Switch,
                (_, 0) => Control::Field,
                (_, n) if n <= SEGMENTS_UP_TO => Control::Segments,
                _ => Control::Menu,
            };
            ArgRow {
                name: d.name.clone(),
                label: d.label.clone(),
                control,
                shown: shown(d, &value, units),
                range: range_said(d, units),
                choices,
                value,
            }
        })
        .collect()
}

/// The text a field opens on: a number in the part's unit, no unit (a bare
/// number is the part's); text as it is.
pub fn field_text(d: &Declared, v: &Value, units: Units) -> String {
    match v {
        Value::Number(n) if d.kind.numeric() => {
            units.field(n.as_f64().unwrap_or(0.0), quantity(d.kind))
        }
        Value::String(s) => s.clone(),
        v => d.shown(v),
    }
}

/// What `text`, typed into `d`'s field, is; or the sentence refusing it,
/// as the field says it ("Must be 60 mm or less.").
pub fn read(d: &Declared, text: &str, units: Units) -> Result<Value, cad_words::Text> {
    let v = if d.kind.numeric() {
        let q = quantity(d.kind);
        let x = units
            .read(text, q, &NoScope)
            .map_err(|_| words::must_be_word(d.kind.word()))?;
        if d.kind == ArgKind::Whole && (x - x.round()).abs() > 1e-9 {
            return Err(words::MUST_BE_A_WHOLE_NUMBER.into());
        }
        if let Limit::Range { low, high } = d.limit {
            if x < low - 1e-9 {
                return Err(words::must_be_units_or_more(
                    &(shown(d, &Value::from(low), units)),
                ));
            }
            if x > high + 1e-9 {
                return Err(words::must_be_units_or_less(
                    &(shown(d, &Value::from(high), units)),
                ));
            }
        }
        if d.kind == ArgKind::Whole {
            Value::from(x.round() as i64)
        } else {
            Value::from(x)
        }
    } else {
        Value::String(text.to_owned())
    };
    d.regular(&v)
}

/// The values to send with `name` showing `v`: the engine takes the whole
/// set and refuses it all for one value its argument no longer takes, so
/// only declared names, only values each still takes, and no default.
pub fn values_with(
    algo: &AlgoState,
    name: Option<&str>,
    v: Option<&Value>,
) -> BTreeMap<String, Value> {
    values_of(&algo.declared, &algo.values, name, v)
}

/// [`values_with`] of what `declared` declares, the values now `values`.
pub fn values_of(
    declared: &[Declared],
    values: &BTreeMap<String, Value>,
    name: Option<&str>,
    v: Option<&Value>,
) -> BTreeMap<String, Value> {
    declared
        .iter()
        .filter_map(|d| {
            let value = match (name, v) {
                (Some(n), Some(v)) if n == d.name => v,
                _ => values.get(&d.name)?,
            };
            let value = d.regular(value).ok()?;
            (!same(&value, &d.default)).then(|| (d.name.clone(), value))
        })
        .collect()
}

/// Whether any argument shows other than its default: Reset to Defaults
/// does something.
pub fn off_default(algo: &AlgoState) -> bool {
    !values_with(algo, None, None).is_empty()
}

impl AppState {
    /// The algorithmic part showing, its id and state, or why an argument
    /// command cannot run: none showing, or a run under way.
    fn argued(&self) -> Result<(DocId, &AlgoState), cad_words::Text> {
        if self
            .active()
            .is_some_and(|d| d.state.algo.is_some() && d.script.running.is_some())
        {
            return Err(BUSY.into());
        }
        self.arguments_showing()
    }

    /// The algorithmic part showing, its id and state, a run under way or
    /// not: enough to open a field, which changes nothing.
    fn arguments_showing(&self) -> Result<(DocId, &AlgoState), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        let algo = d
            .state
            .algo
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        Ok((d.id, algo))
    }

    /// `algo.edit_argument` `{name}`: its field opened to type in.
    pub(crate) fn edit_argument(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .ok_or(cad_words::Text::from(
                words::ALGO_EDIT_ARGUMENT_NEEDS_A_NAME,
            ))?
            .to_owned();
        // while the part builds too: Tab keeps one argument, which builds
        // the part, and goes on to the next
        let (_, algo) = self.arguments_showing()?;
        let units = self.active().map(|d| d.units).unwrap_or_default();
        let row = rows(algo, units)
            .into_iter()
            .find(|r| r.name == name)
            .ok_or_else(|| words::this_part_has_no_argument_name(&name))?;
        if row.control != Control::Field {
            return Err(words::label_is_picked_not_typed(&row.label));
        }
        let d = algo.declared.iter().find(|d| d.name == name);
        let text = d
            .map(|d| field_text(d, &row.value, units))
            .unwrap_or_default();
        let number = d.is_some_and(|d| d.kind.numeric());
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        d.pane.argument_error = None;
        d.begin_typing_as(PartField::Argument(name), text, number);
        Ok(())
    }

    /// What was typed into argument `name`'s field: refused, the field
    /// stays open saying why, the part as it was; the value it shows, sent
    /// nothing; else the part as the set makes it.
    pub(crate) fn commit_argument(
        &mut self,
        name: String,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let (doc, algo) = match self.argued() {
            Ok(x) => x,
            // typed before the last one's build is done: it stays in its
            // field, to be kept once it is
            Err(why) => {
                let number = self.arguments_showing().is_ok_and(|(_, a)| {
                    (a.declared.iter()).any(|d| d.name == name && d.kind.numeric())
                });
                if let Some(d) = self.active_mut().filter(|d| d.script.running.is_some()) {
                    d.begin_typing_as(PartField::Argument(name), text, number);
                    if let Some(t) = d.pane.typing.as_mut() {
                        t.buf.click(t.buf.text.len(), 1, false);
                    }
                }
                return Err(why);
            }
        };
        let units = self.active().map(|d| d.units).unwrap_or_default();
        let Some(decl) = algo.declared.iter().find(|d| d.name == name).cloned() else {
            return Ok(());
        };
        let showing = rows(algo, units)
            .into_iter()
            .find(|r| r.name == name)
            .map(|r| r.value);
        match read(&decl, &text, units) {
            Err(why) => {
                let d = self
                    .active_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
                d.begin_typing_as(PartField::Argument(name), text, decl.kind.numeric());
                if let Some(t) = d.pane.typing.as_mut() {
                    t.buf.click(t.buf.text.len(), 1, false);
                }
                d.pane.argument_error = Some(why.clone().into());
                Err(why.into())
            }
            Ok(v) if showing.as_ref().is_some_and(|s| same(s, &v)) => Ok(()),
            Ok(v) => {
                let values = values_with(algo, Some(&name), Some(&v));
                self.send_arguments(doc, values);
                Ok(())
            }
        }
    }

    /// `algo.set_argument` `{name, value}`: a switch flipped, a segment or a
    /// menu's choice picked.
    pub(crate) fn set_argument(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let name = args
            .get("name")
            .and_then(Value::as_str)
            .ok_or(cad_words::Text::from(words::ALGO_SET_ARGUMENT_NEEDS_A_NAME))?;
        let value = args.get("value").ok_or(cad_words::Text::from(
            words::ALGO_SET_ARGUMENT_NEEDS_A_VALUE,
        ))?;
        let (doc, algo) = self.argued()?;
        let decl = algo
            .declared
            .iter()
            .find(|d| d.name == name)
            .ok_or_else(|| words::this_part_has_no_argument_name(&name))?;
        let v = decl.regular(value)?;
        let values = values_with(algo, Some(name), Some(&v));
        if values == values_with(algo, None, None) {
            return Ok(());
        }
        self.send_arguments(doc, values);
        Ok(())
    }

    /// `algo.reset_arguments`: Reset Arguments to Defaults, every argument
    /// its script's default.
    pub(crate) fn reset_arguments(&mut self) -> Result<(), cad_words::Text> {
        self.commit_part_typing();
        let (doc, algo) = self.argued()?;
        if !off_default(algo) {
            return Ok(());
        }
        self.send_arguments(doc, BTreeMap::new());
        Ok(())
    }

    /// The part `doc` as `values` make it, built off the UI thread as Run
    /// Script builds it, the Arguments panel's header saying so.
    pub(crate) fn send_arguments(&mut self, doc: DocId, values: BTreeMap<String, Value>) {
        if let Some(d) = self.doc_mut(doc) {
            d.pane.argument_error = None;
        }
        self.start_run(doc, Asked::Arguments, move |k| {
            block(k.call_typed(pa::SET_ARGUMENTS, pa::SetArgumentsParams { doc, values }))
                .map_err(|e| human_text(&e))
        });
    }

    /// A specified argument of many choices clicked: its menu under the
    /// pointer, the one showing ticked.
    pub fn open_argument_choices(&mut self, name: &str, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let Some(algo) = &d.state.algo else { return };
        let Some(row) = rows(algo, d.units).into_iter().find(|r| r.name == name) else {
            return;
        };
        let entries: Vec<crate::menus::MenuEntry> = row
            .choices
            .iter()
            .map(|(v, label)| {
                crate::menus::MenuItem::new(
                    label,
                    "circle",
                    "algo.set_argument",
                    json!({ "name": name, "value": v }),
                )
                .no_keys()
                .checked(same(v, &row.value))
                .into()
            })
            .collect();
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::units::LengthUnit;

    fn arg(name: &str, kind: ArgKind, default: Value, limit: Limit) -> Declared {
        Declared {
            name: name.into(),
            label: Declared::label_of(name),
            kind,
            default,
            limit,
            symbol: false,
        }
    }

    /// A knob's arguments: a length limited, a whole number limited, a
    /// style of three, a finish of six, and yes or no.
    fn knob() -> AlgoState {
        let mut style = arg(
            "style",
            ArgKind::Text,
            json!("fluted"),
            Limit::OneOf {
                values: vec![json!("plain"), json!("fluted"), json!("knurled")],
            },
        );
        style.symbol = true;
        let finishes = ["a", "b", "c", "d", "e", "f"].map(|f| json!(f)).to_vec();
        AlgoState {
            declared: vec![
                arg(
                    "diameter",
                    ArgKind::Length,
                    json!(32.0),
                    Limit::Range {
                        low: 20.0,
                        high: 60.0,
                    },
                ),
                arg(
                    "grips",
                    ArgKind::Whole,
                    json!(6),
                    Limit::Range {
                        low: 3.0,
                        high: 12.0,
                    },
                ),
                style,
                arg(
                    "finish",
                    ArgKind::Text,
                    json!("a"),
                    Limit::OneOf { values: finishes },
                ),
                arg("hollow", ArgKind::YesNo, json!(false), Limit::Free),
            ],
            ..AlgoState::default()
        }
    }

    /// Each row has its control, its value as it reads at rest and its
    /// range; a value its argument no longer takes shows the default.
    #[test]
    fn each_argument_is_a_row_with_its_control() {
        let mut k = knob();
        k.values.insert("diameter".into(), json!(45.0));
        // no longer in the list: the default shows
        k.values.insert("style".into(), json!("spiral"));
        let rows = rows(&k, Units::MM);
        let controls: Vec<Control> = rows.iter().map(|r| r.control).collect();
        assert_eq!(
            controls,
            [
                Control::Field,
                Control::Field,
                Control::Segments,
                Control::Menu,
                Control::Switch
            ]
        );
        assert_eq!(rows[0].label, "Diameter");
        assert_eq!(rows[0].value, json!(45.0));
        assert_eq!(rows[0].shown, "45 mm");
        assert_eq!(rows[0].range.as_deref(), Some("20 to 60 mm"));
        assert_eq!(rows[1].range.as_deref(), Some("3 to 12"));
        assert_eq!(rows[2].value, json!("fluted"), "the default");
        assert_eq!(rows[2].shown, "Fluted", "a symbol as a label");
        let choices: Vec<&str> = rows[2].choices.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(choices, ["Plain", "Fluted", "Knurled"]);
    }

    /// A length reads and shows in the part's units, the app's own inside.
    #[test]
    fn a_length_is_in_the_parts_units() {
        let k = knob();
        let d = &k.declared[0];
        let inch = Units::of(LengthUnit::In);
        let v = read(d, "1.5", inch).expect("1.5 in");
        assert!((v.as_f64().unwrap() - 38.1).abs() < 1e-9, "{v}");
        assert_eq!(field_text(d, &json!(38.1), inch), "1.5");
        assert_eq!(read(d, "40", Units::MM), Ok(json!(40.0)));
    }

    /// What a field refuses, as it says it.
    #[test]
    fn a_field_refuses_with_a_sentence() {
        let k = knob();
        let (diameter, grips) = (&k.declared[0], &k.declared[1]);
        assert_eq!(
            read(diameter, "70", Units::MM),
            Err(cad_words::Text::verbatim("Must be 60 mm or less."))
        );
        assert_eq!(
            read(diameter, "10", Units::MM),
            Err(cad_words::Text::verbatim("Must be 20 mm or more."))
        );
        assert_eq!(
            read(grips, "4.5", Units::MM),
            Err(cad_words::Text::verbatim("Must be a whole number."))
        );
        assert_eq!(read(grips, "5", Units::MM), Ok(json!(5)));
        assert!(read(diameter, "wide", Units::MM).is_err());
    }

    /// What is sent leaves out a default and a value its argument no longer
    /// takes, so the engine never refuses the whole set for one.
    #[test]
    fn what_is_sent_leaves_out_defaults_and_what_is_not_taken() {
        let mut k = knob();
        k.values.insert("diameter".into(), json!(32.0));
        k.values.insert("grips".into(), json!(40));
        k.values.insert("gone".into(), json!(1));
        assert!(values_with(&k, None, None).is_empty());
        assert!(!off_default(&k));
        let sent = values_with(&k, Some("style"), Some(&json!("plain")));
        assert_eq!(sent, BTreeMap::from([("style".to_owned(), json!("plain"))]));
        k.values.insert("hollow".into(), json!(true));
        assert!(off_default(&k));
    }
}
