//! An algorithmic part's state as the app reads it: its
//! script, the arguments it declares, the values showing, and how its last
//! run went. The part itself is `DocumentState.part`, as any
//! part's: what the last run built, up to its failing line where it failed.
//!
//! **Arguments**: each declared with its kind (a length,
//! an angle, a number, a whole number, text, yes or no), its default and
//! what it takes (anything of its kind, a range, or a list). A value is
//! made regular before the script sees it ([`Declared::regular`]): a number
//! to a millionth, a whole number given as 20.0 taken as 20, so two sets
//! that are the same to the user build the same part and have the same
//! [`key`]. Two sets that come to one part number with different keys
//! clash ([`clash`]): an assembly's two uses and Imbrex refuse them.

use cad_words::Shown;
use cad_words::core::algo as words;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AlgoState {
    /// The script's text.
    pub script: String,
    /// The arguments it declares, in the order its last run declared them.
    #[serde(default)]
    pub declared: Vec<Declared>,
    /// The values showing, by name: those set (`algo.set_arguments`); any
    /// other is its default.
    #[serde(default)]
    pub values: BTreeMap<String, serde_json::Value>,
    /// How the last run went.
    #[serde(default)]
    pub run: Run,
    /// The part number of the part itself, whatever its arguments
    /// ([`Declaration::base_number`]): its item's in Imbrex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_number: Option<String>,
    /// The part's own description, as `base_number`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_description: Option<String>,
    /// What the part number and description come to for the values
    /// showing, and the set's key; none where the script gives none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The script's line that made each feature and sketch, by its object's
    /// name: a body's line is its maker's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub lines: BTreeMap<crate::ids::ObjectName, u32>,
    /// Built to Here: the line the part is built to while it is not built
    /// whole (0: before anything it makes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub here: Option<u32>,
}

/// What a script declares, read without building anything
/// (`algo.declared`): its arguments, and for one set of them its part
/// number, description and key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Declaration {
    pub declared: Vec<Declared>,
    /// The set: every argument's value, made regular, defaults filled in.
    pub values: BTreeMap<String, Value>,
    pub key: String,
    /// The part number of the part itself, which stands for every set of its
    /// arguments (`base_number`): the same for every set, and its item's in
    /// Imbrex. A script with no arguments makes one part, so its part number
    /// is this too. None: not given, which only Imbrex asks for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_number: Option<String>,
    /// The description of the part itself, typed in its script and the same
    /// for every set (`base_description`), its item's in Imbrex. With no
    /// arguments, its description. None: not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_description: Option<String>,
    /// This set's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Why the script is refused for this set before anything builds: no
    /// part number, one that does not tell every argument apart, or a base
    /// number or description that changes with one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<Refused>,
}

/// What a set of arguments came to, as what uses the part reads it with its
/// bodies (`part.result`, `algo.result`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SetBuilt {
    pub key: String,
    /// Its part's ([`Declaration::base_number`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The set, made regular, defaults filled in.
    pub values: BTreeMap<String, Value>,
    /// Read from this computer's cache: nothing built.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cached: bool,
    /// Read from what a release baked beside the script:
    /// the script not run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub baked: bool,
    /// How many of the part's objects were built for it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub built: usize,
    /// What the script declares: an assembly's use of it reads which of
    /// the values are not their defaults.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub declared: Vec<Declared>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Why a script is refused, and at which of its lines where one is to blame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Refused {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// In English: Ruby's own words are in it, and Imbrex's queue shows it
    /// (it is sent by id).
    pub message: String,
}

/// An argument the script declares.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Declared {
    pub name: String,
    /// What a person reads: the script's `label:`, else its name written
    /// out ("hole_depth" is "Hole depth").
    pub label: String,
    pub kind: ArgKind,
    /// Its value where none is set, made regular.
    pub default: Value,
    /// What it takes beyond its kind.
    #[serde(default)]
    pub limit: Limit,
    /// Its values are symbols in the script (`:fluted`), strings here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub symbol: bool,
}

/// The kind of value an argument takes. No argument takes geometry, a file
/// or another document: a script is self-contained.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArgKind {
    /// Millimetres.
    Length,
    /// Degrees.
    Angle,
    Number,
    Whole,
    Text,
    YesNo,
}

impl ArgKind {
    /// The kind as a sentence says it.
    pub fn word(self) -> cad_words::Msg {
        match self {
            ArgKind::Length => words::A_LENGTH,
            ArgKind::Angle => words::AN_ANGLE,
            ArgKind::Number => words::A_NUMBER,
            ArgKind::Whole => words::A_WHOLE_NUMBER,
            ArgKind::Text => words::TEXT,
            ArgKind::YesNo => words::YES_OR_NO,
        }
    }

    /// A number of some kind: one that takes a range.
    pub fn numeric(self) -> bool {
        matches!(
            self,
            ArgKind::Length | ArgKind::Angle | ArgKind::Number | ArgKind::Whole
        )
    }
}

/// What an argument takes beyond its kind: anything (free), a range of
/// numbers, ends included (limited), or a list (specified).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "takes", rename_all = "snake_case")]
pub enum Limit {
    #[default]
    Free,
    Range {
        low: f64,
        high: f64,
    },
    OneOf {
        values: Vec<Value>,
    },
}

/// `x` to a millionth, -0 folded into 0.
fn millionth(x: f64) -> f64 {
    let r = (x * 1e6).round() / 1e6;
    if r == 0.0 { 0.0 } else { r }
}

/// A number as a person reads it: no trailing zeros, to a millionth.
fn number_text(x: f64) -> Shown {
    let s = format!("{:.6}", millionth(x));
    let s = s.trim_end_matches('0').trim_end_matches('.');
    Shown::new(if s == "-0" { "0" } else { s })
}

impl Declared {
    /// The label from a name: underscores as spaces, the first letter a
    /// capital.
    pub fn label_of(name: &str) -> String {
        let words = name.replace('_', " ");
        let mut c = words.trim().chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect())
            .unwrap_or_default()
    }

    /// `v`, a regular value of this argument, as a person reads it: 32 mm,
    /// 45°, fluted, yes.
    pub fn shown(&self, v: &Value) -> String {
        match (self.kind, v) {
            (_, Value::Number(n)) => self.number(n.as_f64().unwrap_or(0.0)).to_string(),
            (_, Value::Bool(true)) => "yes".into(),
            (_, Value::Bool(false)) => "no".into(),
            (_, Value::String(s)) => s.clone(),
            (_, v) => v.to_string(),
        }
    }

    /// A number of this argument, with its unit.
    fn number(&self, x: f64) -> Shown {
        let n = number_text(x);
        match self.kind {
            ArgKind::Length => Shown::new(format!("{} mm", n.kept())),
            ArgKind::Angle => Shown::new(format!("{}°", n.kept())),
            _ => n,
        }
    }

    /// What it takes, as a sentence says it: "a length from 20 mm to 60
    /// mm", "one of smooth, fluted, knurled".
    pub fn takes(&self) -> cad_words::Text {
        match &self.limit {
            Limit::Free => self.kind.word().into(),
            Limit::Range { low, high } => words::word_from_low_to_high(
                self.number(*high),
                self.number(*low),
                self.kind.word(),
            ),
            Limit::OneOf { values } => {
                let all: Vec<String> = values.iter().map(|v| self.shown(v)).collect();
                words::one_of_join(all.join(cad_words::app::LIST_SEPARATOR.text()))
            }
        }
    }

    /// What it takes, and that it was given something else.
    fn refused(&self, given: impl cad_words::IntoArg) -> cad_words::Text {
        words::label_takes_takes_not_given(given, &self.label, self.takes())
    }

    /// `v` made regular for this argument, or why it is refused: a sentence
    /// naming the argument and saying what it takes.
    pub fn regular(&self, v: &Value) -> Result<Value, cad_words::Text> {
        let refused = |given: String| self.refused(&given);
        let given = || match v {
            Value::String(s) => format!("\"{s}\""),
            v => v.to_string(),
        };
        let out = match self.kind {
            k if k.numeric() => {
                let Some(x) = v.as_f64().filter(|x| x.is_finite()) else {
                    return Err(refused(given()));
                };
                let x = millionth(x);
                if k == ArgKind::Whole {
                    if x.fract() != 0.0 || x.abs() > 1e15 {
                        return Err(self.refused(number_text(x)));
                    }
                    Value::from(x as i64)
                } else {
                    Value::from(x)
                }
            }
            ArgKind::Text => match v {
                Value::String(s) => Value::String(
                    s.strip_prefix(':')
                        .filter(|_| self.symbol)
                        .unwrap_or(s)
                        .to_owned(),
                ),
                _ => return Err(refused(given())),
            },
            _ => match v {
                Value::Bool(b) => Value::Bool(*b),
                _ => return Err(refused(given())),
            },
        };
        match &self.limit {
            Limit::Free => {}
            Limit::Range { low, high } => {
                let x = out.as_f64().unwrap_or(f64::NAN);
                if !(x >= millionth(*low) && x <= millionth(*high)) {
                    return Err(self.refused(self.number(x)));
                }
            }
            Limit::OneOf { values } => {
                if !values.iter().any(|w| same(w, &out)) {
                    return Err(refused(self.shown(&out)));
                }
            }
        }
        Ok(out)
    }
}

/// An algorithmic part's set as a use of it has it:
/// what the script declares, the set's values, what they come to, and why
/// it failed where it did, the use then showing its last build.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SetUse {
    pub declared: Vec<Declared>,
    /// Every argument's value in the set, regular.
    pub values: BTreeMap<String, Value>,
    /// Its part's ([`Declaration::base_number`]): what an Add of an assembly
    /// adds the part with, its script not open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<Refused>,
}

/// What a use keeps of `values`: each argument declared, regular, those at
/// their default left out, so one set has one key; or the first refused.
pub fn use_values(
    declared: &[Declared],
    values: &BTreeMap<String, Value>,
) -> Result<BTreeMap<String, Value>, cad_words::Text> {
    let set = set_of(declared, values)?;
    Ok(declared
        .iter()
        .filter_map(|d| {
            let v = set.get(&d.name)?;
            let default = d.regular(&d.default).ok()?;
            (!same(v, &default)).then(|| (d.name.clone(), v.clone()))
        })
        .collect())
}

/// Two regular values alike: numbers by value, 20 as 20.0.
pub fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => millionth(x) == millionth(y),
        _ => a == b,
    }
}

/// The set `values` makes of `declared`: every argument's value made
/// regular, its default where none is given; or the first refused. Values
/// of no argument declared are left out.
pub fn set_of(
    declared: &[Declared],
    values: &BTreeMap<String, Value>,
) -> Result<BTreeMap<String, Value>, cad_words::Text> {
    declared
        .iter()
        .map(|d| {
            let v = values.get(&d.name).unwrap_or(&d.default);
            Ok((d.name.clone(), d.regular(v)?))
        })
        .collect()
}

/// A set's key: its regular values, by name in order, hashed. Two sets the
/// same to the user have the same key; a set is regular already
/// ([`set_of`]).
pub fn key(set: &BTreeMap<String, Value>) -> String {
    let mut text = String::new();
    for (name, v) in set {
        let v = match v.as_f64() {
            // a number by its millionths: 20 and 20.0 alike
            Some(x) if !v.is_boolean() => format!("{}", (millionth(x) * 1e6).round() as i64),
            _ => v.to_string(),
        };
        text.push_str(&format!("{name}\0{v}\0"));
    }
    format!("{:016x}", xxhash_rust::xxh3::xxh3_64(text.as_bytes()))
}

/// Why two sets of one script cannot both be used: they come to one part
/// number but are not the same set. None where they may: their part
/// numbers differ, or they are the same set. However the script works the
/// part number out (a hash of its arguments too), a clash is refused, never
/// numbered apart by the engine.
pub fn clash(declared: &[Declared], a: &Declaration, b: &Declaration) -> Option<cad_words::Text> {
    clash_as(declared, a, b, None)
}

/// [`clash`], said of the sets in `configuration` where there is one.
pub fn clash_as(
    declared: &[Declared],
    a: &Declaration,
    b: &Declaration,
    configuration: Option<&str>,
) -> Option<cad_words::Text> {
    let number = a.part_number.as_ref()?;
    if b.part_number.as_ref() != Some(number) || a.key == b.key {
        return None;
    }
    let apart: Vec<cad_words::Text> = declared
        .iter()
        .filter_map(|d| {
            let (x, y) = (a.values.get(&d.name)?, b.values.get(&d.name)?);
            (!same(x, y)).then(|| words::label_shown_and_y(&d.label, d.shown(x), d.shown(y)))
        })
        .collect();
    let apart = cad_words::listed_of(&apart);
    Some(match configuration {
        Some(c) => words::in_configuration_two_sets_of_arguments(c, apart, number),
        None => words::two_sets_of_arguments_come_to(apart, number),
    })
}

/// How a run went.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Run {
    /// It built: the part is what it made.
    #[default]
    Built,
    /// It failed. The part is what the calls before the failing one
    /// built, up to `built_to`, the line of the last call that built
    /// (none where nothing did); the part as the last run that built left
    /// it where the head failed, before anything built. `line` is the
    /// script's line, where one is known.
    Failed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
        /// Sent by id, so the app shows it in its language.
        #[serde(with = "cad_words::wire")]
        message: cad_words::Text,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        built_to: Option<u32>,
    },
    /// It was stopped (`kernel.stop`) at `line`: the part is what it built
    /// up to `built_to`, as for a failure.
    Stopped {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        built_to: Option<u32>,
    },
}

impl Run {
    /// The line it failed or stopped at.
    pub fn line(&self) -> Option<u32> {
        match self {
            Run::Built => None,
            Run::Failed { line, .. } | Run::Stopped { line, .. } => *line,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

    fn knob() -> Vec<Declared> {
        vec![
            arg(
                "diameter",
                ArgKind::Length,
                json!(32.0),
                Limit::Range {
                    low: 20.0,
                    high: 60.0,
                },
            ),
            arg("turn", ArgKind::Angle, json!(45.0), Limit::Free),
            arg(
                "grips",
                ArgKind::Whole,
                json!(6),
                Limit::Range {
                    low: 3.0,
                    high: 12.0,
                },
            ),
            Declared {
                symbol: true,
                ..arg(
                    "finish",
                    ArgKind::Text,
                    json!("smooth"),
                    Limit::OneOf {
                        values: vec![json!("smooth"), json!("fluted"), json!("knurled")],
                    },
                )
            },
            arg("insert", ArgKind::YesNo, json!(true), Limit::Free),
        ]
    }

    fn values(v: Value) -> BTreeMap<String, Value> {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn a_label_is_its_name_written_out() {
        assert_eq!(Declared::label_of("hole_depth"), "Hole depth");
        assert_eq!(Declared::label_of("d"), "D");
    }

    /// Each kind made regular, or refused naming the argument and what it
    /// takes, as a person reads it.
    #[test]
    fn a_value_is_made_regular_or_refused_with_a_sentence() {
        let [diameter, turn, grips, finish, insert] = <[Declared; 5]>::try_from(knob()).unwrap();
        assert_eq!(diameter.regular(&json!(40)), Ok(json!(40.0)));
        assert_eq!(diameter.regular(&json!(20.0000004)), Ok(json!(20.0)));
        assert_eq!(
            diameter.regular(&json!(61)).map_err(|e| e.english()),
            Err("Diameter must be a length from 20 mm to 60 mm, not 61 mm.".into())
        );
        assert_eq!(
            diameter.regular(&json!("big")).map_err(|e| e.english()),
            Err("Diameter must be a length from 20 mm to 60 mm, not \"big\".".into())
        );
        assert_eq!(turn.regular(&json!(-720.5)), Ok(json!(-720.5)));
        assert_eq!(turn.takes().english(), "an angle");
        assert_eq!(grips.regular(&json!(8.0)), Ok(json!(8)));
        assert_eq!(
            grips.regular(&json!(7.5)).map_err(|e| e.english()),
            Err("Grips must be a whole number from 3 to 12, not 7.5.".into())
        );
        assert_eq!(finish.regular(&json!(":fluted")), Ok(json!("fluted")));
        assert_eq!(
            finish.regular(&json!("ribbed")).map_err(|e| e.english()),
            Err("Finish must be one of smooth, fluted, knurled, not ribbed.".into())
        );
        assert_eq!(insert.regular(&json!(false)), Ok(json!(false)));
        assert_eq!(
            insert.regular(&json!(1)).map_err(|e| e.english()),
            Err("Insert must be yes or no, not 1.".into())
        );
        assert_eq!(diameter.shown(&json!(32.5)), "32.5 mm");
        assert_eq!(turn.shown(&json!(45.0)), "45°");
        assert_eq!(insert.shown(&json!(true)), "yes");
    }

    /// A set has one key however its values are written: in any order,
    /// 20 as 20.0, a default given or left out. Another value, another key.
    #[test]
    fn one_set_has_one_key() {
        let d = knob();
        let key_of = |v: Value| key(&set_of(&d, &values(v)).unwrap());
        let defaults = key_of(json!({}));
        assert_eq!(
            defaults,
            key_of(json!({"diameter": 32, "grips": 6.0, "finish": ":smooth"}))
        );
        assert_eq!(
            defaults,
            key_of(json!({"insert": true, "turn": 45.0000001}))
        );
        assert_ne!(defaults, key_of(json!({"diameter": 33})));
        assert_ne!(defaults, key_of(json!({"insert": false})));
        // a value of no argument is left out
        assert_eq!(defaults, key_of(json!({"colour": "red"})));
        // the first refused stops it
        assert_eq!(
            set_of(&d, &values(json!({"grips": 2}))),
            Err(cad_words::Text::verbatim(
                "Grips must be a whole number from 3 to 12, not 2."
            ))
        );
        // a use keeps only what is not the default
        let kept = use_values(&d, &values(json!({"diameter": 32, "grips": 8}))).unwrap();
        assert_eq!(kept, values(json!({"grips": 8})));
    }

    /// Two sets that come to one part number cannot both be used; the same
    /// set twice, or two numbers apart, can.
    #[test]
    fn two_sets_of_one_part_number_clash() {
        let d = knob();
        let at = |v: Value, number: &str| {
            let set = set_of(&d, &values(v)).unwrap();
            Declaration {
                declared: d.clone(),
                key: key(&set),
                values: set,
                base_number: None,
                base_description: None,
                part_number: Some(number.into()),
                description: None,
                refused: None,
            }
        };
        let a = at(json!({"diameter": 30}), "KN-30");
        let b = at(json!({"diameter": 30, "insert": false}), "KN-30");
        assert_eq!(
            clash(&d, &a, &b).map(|t| t.english()).as_deref(),
            Some(
                "Two sets of arguments give the same part number, KN-30: Insert yes and no. Change the script so that each gets its own."
            )
        );
        assert_eq!(clash(&d, &a, &a), None);
        assert_eq!(clash(&d, &a, &at(json!({"diameter": 31}), "KN-31")), None);
    }
}
