//! The one numeric field: what every
//! number typed in a part types into, a sketch's dimension in place, a
//! tool's value during a gesture, a feature's input in its panel. It takes
//! a value with units (`10mm`, `1/2in`, `30deg`), arithmetic (`=40/2`) or
//! an expression of the part's variables (`=width/2`), which binds the
//! field: it then follows the variable, shows the expression and what it
//! comes to, and keeps both through undo. Errors stay in place, with the
//! text, until fixed or dropped with Esc. The language is
//! `cad_core::expr`; the view is `controls::value_input`.
//! While a name is typed the part's variables it could be are listed under
//! the field (`variable_list`).
//!
//! A new numeric field holds a [`ValueField`] while typed in, feeds it
//! keys, and on Enter, Tab or a click away (`AppState::commit_typing`)
//! [`ValueField::read`]s it with the part's variables: a [`Typed::Value`]
//! sets the value (and unbinds), a [`Typed::Bound`] binds it.

use crate::text_field::{KeyMods, TextField};
use cad_core::document::Variable;
use cad_core::expr::{self, Kind};
use cad_core::units::{Scope, Units};
use cad_words::ui::value_field as words;

/// A numeric field being typed in: its text with a caret and a
/// selection, edited as every one-line field is (`TextField`: arrows,
/// Option for words, ⌘ for the ends, Shift to select, a click to place
/// the caret), its typing undone apart from the
/// document's.
#[derive(Clone, Debug, PartialEq)]
pub struct ValueField {
    /// The text, its caret and selection, and the typing's own undo
    /// (a run of typed characters is one step).
    pub edit: TextField,
    pub error: Option<cad_words::Text>,
    pub kind: Kind,
    /// The document's units: a bare number typed is in them, and the
    /// field opens on its value in them.
    pub units: Units,
    /// Opened on what it held (not started by a key, nor empty): left
    /// so ([`Self::untouched`]), Enter keeps the value as it was.
    opened: bool,
}

/// What a key did to the value typed in a session that has one field open
/// at a time beside its gizmo (the Mate tool's value, Move or Rotate
/// Component's, the Curves' Move, Rotate, Scale and Duplicate):
/// [`field_key`]'s answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyed {
    /// The field took it: typed, erased, or closed with Esc.
    Taken,
    /// Enter: what is typed is to be kept.
    Enter,
    /// Tab: kept, and on to the next value where the session has one.
    Tab,
    /// Not the field's.
    Not,
}

/// `key` while `entry` is typed in: Esc closes it, Backspace and Delete
/// erase in it (the field's, never the document's Delete),
/// a character is typed; Enter and Tab are the session's to keep the value
/// by. [`Keyed::Not`] with no field open. One for every such session: each
/// had these keys written out.
pub fn field_key(entry: &mut Option<ValueField>, key: &str, ch: Option<char>) -> Keyed {
    let Some(f) = entry.as_mut() else {
        return Keyed::Not;
    };
    match key {
        "enter" => Keyed::Enter,
        "tab" => Keyed::Tab,
        "escape" => {
            *entry = None;
            Keyed::Taken
        }
        "backspace" => {
            f.backspace();
            Keyed::Taken
        }
        "delete" => {
            f.delete_forward();
            Keyed::Taken
        }
        _ => match ch {
            Some(c) if !c.is_control() => {
                f.type_char(c);
                Keyed::Taken
            }
            _ => Keyed::Not,
        },
    }
}

/// Whether `c`, typed with no field open, starts such a session's value:
/// a digit, a point (a comma where the language writes one), a sign, or `=`
/// for an expression.
pub fn starts_value(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, '.' | '-' | '=') || (c == ',' && cad_words::decimal_comma())
}

/// The variable a bound field follows: the first its expression names.
pub fn follows(expression: &str) -> Option<String> {
    expr::parse(expression).ok()?.names().into_iter().next()
}

/// The variable that varies by configuration a bound field follows, if any: its value in each
/// configuration is set in the Configuration table alone, so the field does not open to be typed
/// in. A field that follows only variables the same in every configuration opens on its expression,
/// to edit it (refusing every one, a sketch's dimension at `=(a/2)-4` could not be changed, nor any
/// other following a variable). A stray key or a drag still never unlinks one.
pub fn varying(expression: &str, vars: &[Variable]) -> Option<String> {
    expr::parse(expression)
        .ok()?
        .names()
        .into_iter()
        .find(|n| vars.iter().any(|v| &v.name == n && v.varies))
}

/// Whether a field bound to `expression` refuses to open (`varying`).
pub fn locked(expression: &str, vars: &[Variable]) -> bool {
    varying(expression, vars).is_some()
}

/// Why typing over a bound field is refused:
/// a field that follows a variable never changes it, and is never
/// unlinked by a stray key. One following a variable that varies is
/// changed in the Configuration table, which Show Variable opens; any
/// other opens on its expression with a click.
pub fn refused_note(expression: &str, vars: &[Variable]) -> cad_words::Text {
    if let Some(name) = varying(expression, vars) {
        return words::name_varies_by_configuration_change_it(&name);
    }
    match follows(expression) {
        Some(name) => words::it_follows_name_click_it_to(&name),
        None => words::IT_FOLLOWS_A_VARIABLE_CLICK_IT.into(),
    }
}

/// What a field's text comes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    /// A value: the field holds it and follows nothing.
    Value(f64),
    /// An expression naming variables: the field follows them.
    Bound { expression: String, value: f64 },
}

impl Typed {
    pub fn value(&self) -> f64 {
        match self {
            Typed::Value(v) | Typed::Bound { value: v, .. } => *v,
        }
    }

    pub fn expression(&self) -> Option<&str> {
        match self {
            Typed::Value(_) => None,
            Typed::Bound { expression, .. } => Some(expression),
        }
    }
}

impl ValueField {
    /// Opened on what it holds: the expression it is bound to as typed
    /// in the document's `units`, else the value in them, selected.
    pub fn open(
        value: f64,
        expression: Option<&str>,
        kind: Kind,
        units: Units,
        scope: &dyn Scope,
    ) -> Self {
        let text = match expression {
            Some(e) => units.typed(e, kind, scope),
            None => units.field(value, kind.into()),
        };
        Self {
            edit: TextField::number(text, true),
            error: None,
            kind,
            units,
            opened: true,
        }
    }

    /// Started by a key (`c` the first character typed): ⌘Z takes it
    /// back to an empty field.
    pub fn starting(c: char, kind: Kind, units: Units) -> Self {
        let mut edit = TextField::number(String::new(), false);
        edit.type_char(c);
        Self {
            edit,
            error: None,
            kind,
            units,
            opened: false,
        }
    }

    /// Empty, waiting for the first key (Tab to a tool's next field).
    pub fn empty(kind: Kind, units: Units) -> Self {
        Self {
            edit: TextField::number(String::new(), false),
            error: None,
            kind,
            units,
            opened: false,
        }
    }

    /// What is typed.
    pub fn text(&self) -> &str {
        &self.edit.text
    }

    /// The whole text is selected (the field was opened on its value, or
    /// ⌘A): the next key types over all of it.
    pub fn all_selected(&self) -> bool {
        !self.edit.text.is_empty() && self.edit.selected() == Some(0..self.edit.text.len())
    }

    /// A typed character: over the selected text, else at the caret.
    pub fn type_char(&mut self, c: char) {
        self.edit.type_char(c);
        self.error = None;
    }

    /// Backspace: the selected text, else the character before the caret.
    pub fn backspace(&mut self) {
        self.edit.erase(false, KeyMods::default());
        self.error = None;
    }

    /// Forward delete (⌦): the selected text, else the character after
    /// the caret.
    pub fn delete_forward(&mut self) {
        self.edit.erase(true, KeyMods::default());
        self.error = None;
    }

    /// The caret's keys: ← → with Option for words and
    /// ⌘ for the ends, Home and End, Shift selecting; and Backspace and
    /// Delete with Option or ⌘. `false` for any other key.
    pub fn caret_key(&mut self, key: &str, m: KeyMods) -> bool {
        match key {
            "left" | "right" | "home" | "end" => self.edit.key(key, None, m),
            "backspace" | "delete" => {
                self.edit.erase(key == "delete", m);
                self.error = None;
                true
            }
            _ => false,
        }
    }

    /// ⌘V: `s` typed in over the selected text, on one line.
    pub fn paste(&mut self, s: &str) {
        let s: String = s
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let s = s.trim();
        if s.is_empty() {
            return;
        }
        self.edit.type_str(s);
        self.error = None;
    }

    /// A variable picked from the list under the field (`variable_list`):
    /// its name in place of what was typed of it (`word`, bytes), one step
    /// of ⌘Z, the caret after it.
    pub fn complete(&mut self, word: std::ops::Range<usize>, name: &str) {
        let t = &self.edit.text;
        if word.end > t.len() || !t.is_char_boundary(word.start) || !t.is_char_boundary(word.end) {
            return;
        }
        self.edit.move_to(word.start, false);
        self.edit.move_to(word.end, true);
        self.edit.insert(name);
        self.error = None;
    }

    /// The selected text, if any, as the clipboard takes it.
    pub fn copied(&self) -> Option<String> {
        self.edit.copied()
    }

    /// ⌘X: the selected text, gone from the field.
    pub fn cut(&mut self) -> Option<String> {
        let s = self.edit.cut()?;
        self.error = None;
        Some(s)
    }

    /// ⌘A: all of the text selected.
    pub fn select_all(&mut self) {
        self.edit.select_all();
    }

    /// ⌘Z: the field as it was before the last step; `false` with
    /// nothing typed to take back.
    pub fn undo(&mut self) -> bool {
        let done = self.edit.undo();
        if done {
            self.error = None;
        }
        done
    }

    /// ⌘⇧Z: the step ⌘Z took back, again.
    pub fn redo(&mut self) -> bool {
        let done = self.edit.redo();
        if done {
            self.error = None;
        }
        done
    }

    /// The ⌘ keys a field takes from the document while it is typed in,
    /// as `TextField` does: ⌘A selects its text, ⌘Z
    /// undoes typing (nothing left to undo, nothing happens: never the
    /// document's step), ⌘⇧Z redoes it, ⌘← and ⌘→ go to its ends (⌘⇧
    /// selecting to them). `key` is the key without its modifiers;
    /// `false` for the ⌘ keys it leaves to the keymap.
    pub fn cmd_key(&mut self, key: &str, shift: bool) -> bool {
        match key {
            "a" => self.select_all(),
            "z" if shift => {
                self.redo();
            }
            "z" => {
                self.undo();
            }
            "left" | "right" => {
                let m = KeyMods {
                    cmd: true,
                    shift,
                    alt: false,
                };
                self.edit.key(key, None, m);
            }
            _ => return false,
        }
        true
    }

    /// Opened on its value and nothing typed since (or every step taken
    /// back): Enter or a click away keeps the value as it was. Moving the
    /// caret types nothing.
    pub fn untouched(&self) -> bool {
        self.opened && !self.edit.can_undo()
    }

    /// Nothing worth reading yet (empty, a lone `-` or `=`).
    pub fn is_blank(&self) -> bool {
        matches!(self.edit.text.trim(), "" | "-" | "=" | "(")
    }

    /// What the text comes to with the part's variables (`scope`), or
    /// why it does not (also kept in `error`).
    pub fn read(&mut self, scope: &dyn Scope) -> Result<Typed, cad_words::Text> {
        let r = read(&self.edit.text, self.kind, self.units, scope);
        self.error = r.as_ref().err().cloned();
        r
    }
}

/// What `text` comes to as a field of `kind` typed in the document's
/// `units`, with the part's variables: through `Units::keep`, so a bound
/// expression is kept in millimetres.
pub fn read(
    text: &str,
    kind: Kind,
    units: Units,
    scope: &dyn Scope,
) -> Result<Typed, cad_words::Text> {
    let kept = units.keep(text, kind, scope);
    let e = expr::parse(&kept).map_err(|e| e.text())?;
    e.check_units(kind).map_err(|e| e.text())?;
    let value = e.eval(&|n| scope.value(n)).map_err(|e| e.text())?;
    Ok(if e.is_bound() {
        Typed::Bound {
            expression: normalise(&kept),
            value,
        }
    } else {
        Typed::Value(value)
    })
}

/// A bound expression as kept: trimmed, with its `=`.
pub fn normalise(text: &str) -> String {
    let t = text.trim();
    if t.starts_with('=') {
        t.to_owned()
    } else {
        format!("={t}")
    }
}

/// How a bound field reads when not typed in: the expression as typed in
/// the document's `units`, then what it comes to, `shown` as the field
/// shows its value (`=width/2 · 20 mm`).
pub fn bound_label(
    expression: &str,
    shown: impl cad_words::IntoArg,
    kind: Kind,
    units: Units,
    scope: &dyn Scope,
) -> String {
    let typed = cad_words::Shown::new(units.typed(expression, kind, scope));
    cad_words::app::clauses(typed, shown).to_string()
}

/// What `text` typed in a field whose values are in `unit` (an
/// extension's, `NumberControl::unit`: "m", "mm", "°", "g", "m/s", "")
/// comes to in that unit (every field read as a plain
/// number, units as millimetres, so "632 mm" in a field in metres was
/// 632 m). A bare number is in the field's unit; a length or an angle typed
/// with its unit is converted into a field of that kind; a mass in g, kg, lb
/// or oz into a field in g or kg; a unit of another kind, or any unit in a
/// field with none the app knows (m/s, N, s), is refused saying so.
pub fn read_in_unit(text: &str, unit: &str) -> Result<f64, cad_words::Text> {
    let unit = unit.trim();
    if matches!(unit, "g" | "kg") {
        // a bare number in the field's own mass unit: the unit system
        // whose mass it is (`LengthUnit::mass`: metres weigh in kg)
        let units = Units::of(if unit == "kg" {
            cad_core::units::LengthUnit::M
        } else {
            cad_core::units::LengthUnit::Mm
        });
        let kg = crate::evaluate::parse_mass(text, units)?;
        return Ok(if unit == "kg" { kg } else { kg * 1000.0 });
    }
    let e = expr::parse(text).map_err(|e| e.text())?;
    let value = match expr::Unit::parse(unit) {
        Some(to) => {
            e.check_units(to.kind()).map_err(|e| e.text())?;
            in_unit(&e, to)
        }
        None => {
            if let Some(u) = first_unit(&e) {
                return Err(if unit.is_empty() {
                    words::word_is_a_unit_this_is(&u.word())
                } else {
                    words::word_is_not_a_unit_of(&unit, &u.word())
                });
            }
            e
        }
    };
    value.eval(&|_| None).map_err(|e| e.text())
}

/// `e` with each unit scaled into `to`, so bare numbers stay in `to`.
fn in_unit(e: &expr::Expr, to: expr::Unit) -> expr::Expr {
    use expr::Expr as E;
    let b = |x: &E| Box::new(in_unit(x, to));
    match e {
        E::Unit(a, u) => E::Bin(
            expr::Op::Mul,
            b(a),
            Box::new(E::Num(u.factor() / to.factor())),
        ),
        E::Neg(a) => E::Neg(b(a)),
        E::Bin(op, x, y) => E::Bin(*op, b(x), b(y)),
        E::Call(n, args) => E::Call(n.clone(), args.iter().map(|a| in_unit(a, to)).collect()),
        other => other.clone(),
    }
}

/// The first unit written in `e`.
fn first_unit(e: &expr::Expr) -> Option<expr::Unit> {
    use expr::Expr as E;
    match e {
        E::Unit(_, u) => Some(*u),
        E::Neg(a) => first_unit(a),
        E::Bin(_, x, y) => first_unit(x).or_else(|| first_unit(y)),
        E::Call(_, args) => args.iter().find_map(first_unit),
        _ => None,
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn an_extension_field_reads_typed_units_into_its_own() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        // a bare number is in the field's unit
        assert!(near(read_in_unit("0.632", "m").unwrap(), 0.632));
        // a length with its unit, converted: not 632 m
        assert!(near(read_in_unit("632 mm", "m").unwrap(), 0.632));
        assert!(near(read_in_unit("1 + 20cm", "m").unwrap(), 1.2));
        assert!(near(read_in_unit("2in", "mm").unwrap(), 50.8));
        // an angle into degrees
        assert!(near(
            read_in_unit("0.5rad", "°").unwrap(),
            0.5 * 180.0 / std::f64::consts::PI
        ));
        assert!(read_in_unit("3 mm", "°").is_err());
        // a mass into grams, as Mass Properties reads it
        assert!(near(read_in_unit("1.2 kg", "g").unwrap(), 1200.0));
        assert!(near(read_in_unit("450", "g").unwrap(), 450.0));
        assert!(read_in_unit("20 cm", "g").is_err());
        // a field the app has no units for: plain numbers only
        assert!(near(read_in_unit("12/4", "m/s").unwrap(), 3.0));
        let why = read_in_unit("12 mm", "m/s").unwrap_err();
        assert!(why.contains("Use m/s"), "{why}");
        assert!(read_in_unit("3 mm", "").is_err());
    }
    use super::*;

    fn vars() -> Vec<Variable> {
        vec![Variable {
            name: "width".into(),
            expression: "40".into(),
            value: 40.0,
            ..Default::default()
        }]
    }

    #[test]
    fn values_and_bound_expressions() {
        let v = vars();
        let l = cad_core::units::Vars(&v);
        assert_eq!(
            read("10mm", Kind::Length, cad_core::units::Units::MM, &l),
            Ok(Typed::Value(10.0))
        );
        assert_eq!(
            read("=40/2", Kind::Length, cad_core::units::Units::MM, &l),
            Ok(Typed::Value(20.0))
        );
        assert_eq!(
            read("width/2", Kind::Length, cad_core::units::Units::MM, &l),
            Ok(Typed::Bound {
                expression: "=width/2".into(),
                value: 20.0
            })
        );
        assert!(read("30deg", Kind::Length, cad_core::units::Units::MM, &l).is_err());
        assert!(read("=nope", Kind::Length, cad_core::units::Units::MM, &l).is_err());
    }

    #[test]
    fn typing_replaces_what_it_opened_with_and_keeps_errors_in_place() {
        let v = vars();
        let l = cad_core::units::Vars(&v);
        let mut f = ValueField::open(
            20.0,
            Some("=width/2"),
            Kind::Length,
            cad_core::units::Units::MM,
            &l,
        );
        assert_eq!(f.text(), "=width/2");
        f.type_char('=');
        f.type_char('x');
        assert_eq!(f.text(), "=x");
        assert!(f.read(&l).is_err());
        assert!(f.error.is_some(), "the error stays with the text");
        f.backspace();
        f.type_char('w');
        f.type_char('i');
        assert!(f.read(&l).is_err());
        assert_eq!(
            ValueField::open(
                12.5,
                None,
                Kind::Length,
                cad_core::units::Units::MM,
                &cad_core::units::NoScope
            )
            .text(),
            "12.5"
        );
        assert!(ValueField::starting('-', Kind::Length, cad_core::units::Units::MM).is_blank());
    }

    /// ⌘Z while typing undoes the typing (a run of
    /// characters at once), ⌘⇧Z redoes it, ⌘A selects the text, as a
    /// Mac field does; the value opened and left as it was is untouched.
    #[test]
    fn cmd_z_undoes_typing_and_cmd_a_selects_it() {
        let mut f = ValueField::open(
            12.5,
            None,
            Kind::Length,
            cad_core::units::Units::MM,
            &cad_core::units::NoScope,
        );
        assert!(f.untouched());
        for c in "25".chars() {
            f.type_char(c);
        }
        f.backspace();
        f.type_char('0');
        assert_eq!(f.text(), "20");
        assert!(f.cmd_key("z", false));
        assert_eq!(f.text(), "2");
        assert!(f.cmd_key("z", false));
        assert_eq!(f.text(), "25");
        assert!(f.cmd_key("z", false));
        assert_eq!((f.text(), f.all_selected()), ("12.5", true));
        assert!(f.untouched(), "every step taken back");
        // nothing more to undo: the field keeps the key all the same
        assert!(f.cmd_key("z", false));
        assert!(f.cmd_key("z", true));
        assert_eq!(f.text(), "25");
        // ⌘A over typed text: selected, and typed over at once
        f.cmd_key("a", false);
        assert!(f.all_selected() && !f.untouched());
        assert_eq!(f.copied().as_deref(), Some("25"));
        f.type_char('7');
        assert_eq!(f.text(), "7");
        assert!(!f.cmd_key("s", false), "⌘S is the document's");
        // started by a key, ⌘Z empties it
        let mut f = ValueField::starting('4', Kind::Length, cad_core::units::Units::MM);
        f.type_char('2');
        f.undo();
        assert_eq!(f.text(), "");
        // cut, paste and forward delete
        let mut f = ValueField::open(
            3.0,
            None,
            Kind::Length,
            cad_core::units::Units::MM,
            &cad_core::units::NoScope,
        );
        assert_eq!(f.cut().as_deref(), Some("3"));
        f.paste("1/2in\n");
        assert_eq!(f.text(), "1/2in");
        f.delete_forward();
        assert_eq!(f.text(), "1/2in", "nothing after the caret");
        f.select_all();
        f.delete_forward();
        assert_eq!(f.text(), "");
    }

    /// What a value typed in German comes to, and what is kept of it, is what
    /// English has.
    #[test]
    fn a_value_typed_with_a_comma_is_kept_as_in_english() {
        use cad_core::units::Vars;
        use cad_words::{Language, in_language};
        let vars = [Variable {
            name: "width".into(),
            expression: "20.5".into(),
            value: 20.5,
            ..Variable::default()
        }];
        let kept = |l, typed: &str| {
            in_language(l, || {
                let mut f = ValueField::empty(Kind::Length, Units::MM);
                typed.chars().for_each(|c| f.type_char(c));
                f.read(&Vars(&vars)).expect("a value")
            })
        };
        for (german, english) in [
            ("1,5", "1.5"),
            ("=width/2 + 0,25", "=width/2 + 0.25"),
            ("=max(width; 2,5)", "=max(width, 2.5)"),
            (",5in", ".5in"),
        ] {
            assert_eq!(kept(Language::De, german), kept(Language::EnGb, english));
        }
        in_language(Language::De, || {
            assert!(starts_value(','));
            assert_eq!(
                ValueField::starting(',', Kind::Length, Units::MM).text(),
                "."
            );
            let said = bound_label(
                "=width/2.5",
                Units::MM.show(8.2, Kind::Length.into()),
                Kind::Length,
                Units::MM,
                &Vars(&vars),
            );
            assert_eq!(said, "=width/2,5 · 8,2 mm");
        });
        assert!(!starts_value(','));
    }
}
