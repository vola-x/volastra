//! The variables' list under a field that takes them (the drawing's `{{`
//! list's look and keys): typing a name into any field that reads an
//! expression (a tool's value, a sketch's dimension, a mate's, a variable's
//! own value, a cell of the Configuration table) lists the part's variables
//! it could be, each with what it comes to, to read or to pick.
//!
//! - Nothing is lit until ↓: Enter and Tab stay the field's own, so a name
//!   typed whole and Enter is as before. ↓ and ↑ move, Enter or Tab puts
//!   the lit one in and the field stays open, Esc drops the list (the
//!   field's own Esc with nothing lit), a click picks.
//! - Names are written as they are, no mark before them: a name can never
//!   be a unit or a function (`expr::name_problem`), so the language needs
//!   none. `=` alone, which already says an expression follows, lists them
//!   all.
//! - A name in the field is in the list's colour once it is a variable's,
//!   and the error's where there is no such variable (`names`; drawn by
//!   `expression_view`, the one way every such field shows its text).
//!
//! No GPUI here: the view is `variable_list_view`, drawn once by the
//! window under the field's box, which each field's view records
//! (`variable_list_view::probe`).

use crate::app_state::AppState;
use crate::part_state::PartField;
use crate::text_field::KeyMods;
use cad_core::document::Variable;
use cad_core::expr;

/// One row of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    /// What it comes to with its unit (`40 mm`), `—` with none.
    pub value: String,
    /// Its comment, else that it varies by configuration.
    pub note: String,
}

/// What of the list is the user's doing, for the text it was done at:
/// another text starts over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VariableList {
    on: Option<usize>,
    closed: bool,
    text: String,
}

/// The field being typed in, as the list reads it.
#[derive(Clone, Debug, PartialEq)]
struct Typing {
    text: String,
    /// Byte offset of the caret.
    caret: usize,
    /// The variable the field is the value of: never listed for itself.
    own: Option<String>,
    /// A text whose names go in braces (a model's text property): the name being typed is the one after `{{`.
    braces: bool,
}

/// The variable a pane's field is the value of, when it is one that takes
/// variables: a variable's value, or its cell of the Configuration table.
pub fn own(target: &PartField) -> Option<&str> {
    match target {
        PartField::VariableValue(name) | PartField::NewVariable(Some(name)) => Some(name),
        PartField::ConfigurationValue { variable, .. } => Some(variable),
        _ => None,
    }
}

/// The name being typed at the caret: the bytes of `text` a picked name
/// takes the place of. None where no name can be (after a number, which
/// is a unit's place: `10m`), or with nothing typed of one; `=` alone is
/// an empty name, which every variable matches.
pub fn word(text: &str, caret: usize) -> Option<std::ops::Range<usize>> {
    let before = text.get(..caret)?;
    let name_char = |c: char| c.is_alphanumeric() || c == '_';
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| name_char(*c))
        .last()
        .map_or(caret, |(i, _)| i);
    // the rest of a name the caret is inside goes with it
    let end = caret
        + text[caret..]
            .char_indices()
            .find(|(_, c)| !name_char(*c))
            .map_or(text.len() - caret, |(i, _)| i);
    if start == caret {
        return (before.trim() == "=" && end == caret).then_some(caret..caret);
    }
    let first = before[start..].chars().next()?;
    // digits first: a number, and letters after one are its unit
    if !(first.is_alphabetic() || first == '_') {
        return None;
    }
    Some(start..end)
}

/// The name being typed after a `{{` before the caret, in a text whose
/// names go in braces: the bytes a picked name takes the place of (the
/// rest of a name the caret is inside with it). `{{` alone is an empty
/// name, which every variable matches.
pub fn brace_word(text: &str, caret: usize) -> Option<std::ops::Range<usize>> {
    let before = text.get(..caret)?;
    let prefix = cad_core::text_vars::variable_prefix(before)?;
    let end = caret
        + text[caret..]
            .char_indices()
            .find(|(_, c)| !(c.is_alphanumeric() || *c == '_'))
            .map_or(text.len() - caret, |(i, _)| i);
    Some(caret - prefix.len()..end)
}

/// The names inside the braces of `text` and what each is, as [`names`]
/// says them of an expression: what is quoted is text, a name after a
/// digit a unit's place.
pub fn brace_names(
    text: &str,
    caret: Option<usize>,
    vars: &[Variable],
) -> Vec<(std::ops::Range<usize>, Named)> {
    let name_char = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = text[from..].find("{{") {
        let open = from + i + 2;
        let close = text[open..].find("}}").map_or(text.len(), |j| open + j);
        let mut chars = text[open..close].char_indices().peekable();
        let (mut quoted, mut prev) = (false, None::<char>);
        while let Some((i, c)) = chars.next() {
            if c == '"' {
                quoted = !quoted;
            }
            // a name starts with a letter, never straight after a digit
            let starts = !quoted
                && (c.is_alphabetic() || c == '_')
                && !prev.is_some_and(|p| name_char(p) || p == '.');
            prev = Some(c);
            if !starts {
                continue;
            }
            let mut end = i + c.len_utf8();
            while let Some(&(j, d)) = chars.peek().filter(|(_, d)| name_char(*d)) {
                end = j + d.len_utf8();
                prev = Some(d);
                chars.next();
            }
            let span = open + i..open + end;
            if vars.iter().any(|v| v.name == text[span.clone()]) {
                out.push((span, Named::Variable));
            } else if !caret.is_some_and(|c| c > span.start && c <= span.end) {
                out.push((span, Named::Unknown));
            }
        }
        if close >= text.len() {
            break;
        }
        from = close + 2;
    }
    out
}

/// The variables `typed` could be, as rows: those starting with it first,
/// then those having it anywhere, case aside, each in the part's order.
/// `own` is left out, and so is a list of the one name already typed whole.
pub fn rows(
    vars: &[Variable],
    typed: &str,
    own: Option<&str>,
    units: cad_core::units::Units,
) -> Vec<Row> {
    let typed_lower = typed.to_lowercase();
    let typed_lower = typed_lower.as_str();
    let source = |n: &str| {
        vars.iter()
            .find(|v| v.name == n)
            .map(|v| v.expression.clone())
    };
    let listed = |starts: bool| {
        vars.iter().filter(move |v| {
            let name = v.name.to_lowercase();
            Some(v.name.as_str()) != own
                && name.contains(typed_lower)
                && name.starts_with(typed_lower) == starts
        })
    };
    let rows: Vec<Row> = listed(true)
        .chain(listed(false))
        .map(|v| Row {
            name: v.name.clone(),
            value: match &v.error {
                Some(_) => "—".into(),
                None => units
                    .show(v.value, expr::kind_of_variable(&v.name, &source).into())
                    .to_string(),
            },
            note: if !v.comment.is_empty() {
                v.comment.clone()
            } else if v.varies {
                "varies".into()
            } else {
                String::new()
            },
        })
        .collect();
    match rows.as_slice() {
        [only] if only.name == typed => Vec::new(),
        _ => rows,
    }
}

/// How a name in an expression reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    /// One of the part's variables.
    Variable,
    /// No variable of that name: the value will not read.
    Unknown,
}

/// The names in `text` and what each is, for a field to colour them
/// (`expression_view`). `caret`: where one is still being typed, which is
/// no unknown name yet and is left as the rest of the text.
pub fn names(
    text: &str,
    caret: Option<usize>,
    vars: &[Variable],
) -> Vec<(std::ops::Range<usize>, Named)> {
    expr::name_spans(text)
        .into_iter()
        .filter_map(|span| {
            if vars.iter().any(|v| v.name == text[span.clone()]) {
                return Some((span, Named::Variable));
            }
            let typing = caret.is_some_and(|c| c > span.start && c <= span.end);
            (!typing).then_some((span, Named::Unknown))
        })
        .collect()
}

/// Where the field typed in and the list were drawn last, a window's
/// each (window pixels: x, y, w, h). The views write them as they are
/// laid out and the window reads them a frame later, so they are kept
/// here, on the UI's thread, where every field's view reaches them
/// without the state in hand.
#[derive(Default)]
struct Drawn {
    /// How many frames the window has drawn.
    frame: u64,
    /// The field's box and the frame it was drawn in.
    field: Option<([f32; 4], u64)>,
}

thread_local! {
    static DRAWN: std::cell::RefCell<std::collections::HashMap<u64, Drawn>> = Default::default();
    static LIST: std::cell::Cell<Option<[f32; 4]>> = const { std::cell::Cell::new(None) };
}

/// A window draws a frame: the box of the field typed in, if the frame
/// before drew one. A box from longer ago is another field's, long shut.
pub fn frame(window: u64) -> Option<[f32; 4]> {
    DRAWN.with_borrow_mut(|d| {
        let d = d.entry(window).or_default();
        d.frame += 1;
        d.field
            .filter(|(_, at)| at + 1 == d.frame)
            .map(|(at, _)| at)
    })
}

/// A field being typed in was laid out at `at`. `true` when the window
/// has not seen it there yet: it draws again, the list under it.
pub fn field_drawn(window: u64, at: [f32; 4]) -> bool {
    DRAWN.with_borrow_mut(|d| {
        let d = d.entry(window).or_default();
        // a value shown twice while typed (in the view and in its panel):
        // the first drawn is the one
        if d.field.is_some_and(|(_, frame)| frame == d.frame) {
            return false;
        }
        let seen = d
            .field
            .is_some_and(|(was, frame)| was == at && frame + 1 == d.frame);
        d.field = Some((at, d.frame));
        !seen
    })
}

/// The list was laid out at `at`.
pub fn list_drawn(at: [f32; 4]) {
    LIST.set(Some(at));
}

/// A press at window pixel (x, y) is on the list as last drawn.
fn on_list(x: f32, y: f32) -> bool {
    LIST.get()
        .is_some_and(|b| x >= b[0] && y >= b[1] && x <= b[0] + b[2] && y <= b[1] + b[3])
}

impl AppState {
    /// The variables of the document showing, which a field typed in it
    /// may name.
    pub fn variables(&self) -> &[Variable] {
        self.active().map_or(&[][..], |d| d.state.variables())
    }

    /// The field being typed in, when it is one that takes variables.
    fn variable_typing(&self) -> Option<Typing> {
        let d = self.active()?;
        // a variable's value, or a cell of the Configuration table
        if let Some(edit) = &d.pane.typing {
            // a text property's: its names go in braces
            if crate::app_state::model_properties::braced(d) {
                return edit.buf.selected().is_none().then(|| Typing {
                    text: edit.buf.text.clone(),
                    caret: edit.buf.caret,
                    own: None,
                    braces: true,
                });
            }
            // a component's argument names any variable
            let own = match &edit.target {
                PartField::ComponentArgument(..) => None,
                target => Some(own(target)?.to_owned()),
            };
            return edit.buf.selected().is_none().then(|| Typing {
                text: edit.buf.text.clone(),
                caret: edit.buf.caret,
                own,
                braces: false,
            });
        }
        // a value: a tool's, a mate's or a component's move, a sketch's,
        // the name at its caret
        let field = d
            .feature_tool
            .as_ref()
            .and_then(|t| t.entry.as_ref())
            .or_else(|| self.assembly_entry())
            .or_else(|| self.typing_editor().and_then(|e| e.typed_value()))?;
        field.edit.selected().is_none().then(|| Typing {
            text: field.text().to_owned(),
            caret: field.edit.caret,
            own: None,
            braces: false,
        })
    }

    /// The list as it shows now: its rows and the one lit; no rows, no
    /// list.
    pub fn variable_list(&self) -> (Vec<Row>, Option<usize>) {
        let Some(t) = self.variable_typing() else {
            return Default::default();
        };
        let mine = self.variable_list.text == t.text;
        if mine && self.variable_list.closed {
            return Default::default();
        }
        let word = if t.braces {
            brace_word(&t.text, t.caret)
        } else {
            word(&t.text, t.caret)
        };
        let Some(word) = word else {
            return Default::default();
        };
        // a body's rule reads the body's and configuration's names too
        let body_names = self
            .active()
            .filter(|d| crate::app_state::body_numbers::typing_body(d))
            .map(|_| crate::app_state::body_numbers::rule_names(self.variables()));
        let vars = body_names.as_deref().unwrap_or(self.variables());
        let rows = rows(vars, &t.text[word], t.own.as_deref(), self.units());
        let on = self
            .variable_list
            .on
            .filter(|_| mine)
            .map(|i| i.min(rows.len().saturating_sub(1)));
        (rows, on)
    }

    /// A press at window pixel (x, y) is on the list: the list's own,
    /// never a click away from the field (`commit_typing_at`).
    pub(crate) fn on_variable_list(&self, x: f32, y: f32) -> bool {
        on_list(x, y) && !self.variable_list().0.is_empty()
    }

    /// A key while the list shows; `false` for the field's own.
    pub(crate) fn variable_list_key(&mut self, key: &str, m: KeyMods) -> bool {
        if m.cmd || m.alt || (m.shift && key != "tab") {
            return false;
        }
        let (rows, on) = self.variable_list();
        if rows.is_empty() {
            return false;
        }
        let lit = match (key, on) {
            ("down", None) => Some(0),
            ("down", Some(i)) => Some((i + 1).min(rows.len() - 1)),
            // up from the first: back in the field, nothing lit
            ("up", Some(0)) => None,
            ("up", Some(i)) => Some(i - 1),
            ("enter" | "tab", Some(i)) => {
                self.variable_list_pick(i);
                return true;
            }
            ("escape", Some(_)) => {
                self.variable_list.closed = true;
                return true;
            }
            _ => return false,
        };
        self.variable_list = VariableList {
            on: lit,
            closed: false,
            text: self.variable_typing().map(|t| t.text).unwrap_or_default(),
        };
        true
    }

    /// Row `i` picked, by Enter or a click: its name goes in where the
    /// name was being typed, and the field stays open for the rest.
    pub fn variable_list_pick(&mut self, i: usize) {
        let (rows, _) = self.variable_list();
        let (Some(row), Some(t)) = (rows.get(i), self.variable_typing()) else {
            return;
        };
        let name = row.name.as_str();
        if t.braces {
            // `{{name}}`, the braces closed, the caret after them
            let (text, caret) = cad_core::text_vars::complete_variable(&t.text, t.caret, name);
            if let Some(edit) = self.active_mut().and_then(|d| d.pane.typing.as_mut()) {
                edit.buf.replace_all(&text, false);
                edit.buf.move_to(caret, false);
            }
            self.variable_list = VariableList {
                on: None,
                closed: true,
                text,
            };
            return;
        }
        let Some(word) = word(&t.text, t.caret) else {
            return;
        };
        if let Some(edit) = self.active_mut().and_then(|d| d.pane.typing.as_mut()) {
            edit.buf.move_to(word.start, false);
            edit.buf.move_to(word.end, true);
            edit.buf.insert(name);
        } else if self
            .active_mut()
            .and_then(|d| d.feature_tool.as_mut())
            .is_some_and(|t| t.complete_entry(word.clone(), name))
        {
            self.flush_feature();
        } else if let Some(f) = self.assembly_entry_mut() {
            f.complete(word.clone(), name);
        } else if self
            .active_mut()
            .and_then(|d| match d.pane_editor().is_some() {
                true => d.pane_editor_mut(),
                false => d.editor.as_mut(),
            })
            .is_some_and(|e| e.complete_typed(word.clone(), name))
        {
            self.after_sketch_input();
        }
        // the name is in: the list is away until more is typed
        self.variable_list = VariableList {
            on: None,
            closed: true,
            text: self.variable_typing().map(|t| t.text).unwrap_or_default(),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(name: &str, expression: &str, value: f64) -> Variable {
        Variable {
            name: name.into(),
            expression: expression.into(),
            value,
            ..Default::default()
        }
    }

    /// A model's text property: its names are in
    /// braces, quoted text and units left alone; the one typed after `{{`
    /// is the word a pick replaces.
    #[test]
    fn names_in_braces_are_variables_or_unknown() {
        let vars = [var("d", "4", 4.0), var("length", "15", 15.0)];
        let text = r#"M{{d}} × {{length * 2}} {{"REV " + gone}} {{10mm}}"#;
        let got: Vec<(&str, Named)> = super::brace_names(text, None, &vars)
            .into_iter()
            .map(|(span, named)| (&text[span], named))
            .collect();
        assert_eq!(
            got,
            [
                ("d", Named::Variable),
                ("length", Named::Variable),
                ("gone", Named::Unknown),
            ]
        );
        // the word after `{{`, the rest of a name after the caret with it
        assert_eq!(super::brace_word("M{{le}}", 5), Some(3..5));
        assert_eq!(super::brace_word("M{{len}}", 5), Some(3..6));
        assert_eq!(super::brace_word("M{{}}", 3), Some(3..3));
        assert_eq!(super::brace_word("M{{d}} x", 8), None, "outside the braces");
    }

    #[test]
    fn names_in_a_field_are_variables_or_unknown_never_units_or_functions() {
        let vars = [var("width", "40mm", 40.0), var("wall", "2mm", 2.0)];
        let text = "=width/2 + max(wall, 3mm) + pi*gone + 10 mm";
        let got: Vec<(&str, Named)> = super::names(text, None, &vars)
            .into_iter()
            .map(|(span, named)| (&text[span], named))
            .collect();
        assert_eq!(
            got,
            [
                ("width", Named::Variable),
                ("wall", Named::Variable),
                ("gone", Named::Unknown),
            ]
        );
        // a name still being typed is no unknown one yet; one left behind is
        assert!(super::names("=wid", Some(4), &vars).is_empty());
        assert_eq!(
            super::names("=wid+2", Some(6), &vars),
            [(1..4, Named::Unknown)]
        );
        // once it is a variable's it is one, the caret still in it
        assert_eq!(
            super::names("=wall", Some(5), &vars),
            [(1..5, Named::Variable)]
        );
        // a text that does not read has none
        assert!(super::names("=width $", None, &vars).is_empty());
    }

    #[test]
    fn the_name_at_the_caret_and_never_a_unit() {
        assert_eq!(word("wid", 3), Some(0..3));
        assert_eq!(word("=wid", 4), Some(1..4));
        assert_eq!(word("=2*wi", 5), Some(3..5));
        assert_eq!(word("= (len_2", 8), Some(3..8));
        // inside a name: the whole of it is replaced
        assert_eq!(word("=width/2", 3), Some(1..6));
        // a number's letters are its unit, and a number is no name
        assert_eq!(word("10m", 3), None);
        assert_eq!(word("=1.5in", 6), None);
        assert_eq!(word("12", 2), None);
        // nothing typed of one, but `=` alone lists them all
        assert_eq!(word("=width/", 7), None);
        assert_eq!(word("", 0), None);
        assert_eq!(word("=", 1), Some(1..1));
        assert_eq!(word(" = ", 3), Some(3..3));
        // any script
        assert_eq!(word("=lä", 4), Some(1..4));
    }

    #[test]
    fn rows_start_with_what_is_typed_then_have_it() {
        let mut vars = vec![
            var("height", "30", 30.0),
            var("width", "40mm", 40.0),
            var("half_width", "=width/2", 20.0),
            var("Wall", "2", 2.0),
        ];
        vars[1].comment = "Across the flats".into();
        vars[3].varies = true;
        let names = |typed: &str, own: Option<&str>| -> Vec<String> {
            rows(&vars, typed, own, cad_core::units::Units::MM)
                .into_iter()
                .map(|r| r.name)
                .collect()
        };
        assert_eq!(names("w", None), ["width", "Wall", "half_width"]);
        assert_eq!(names("wid", None), ["width", "half_width"]);
        assert_eq!(names("", None).len(), 4, "`=` alone: all of them");
        // a variable's own value never offers itself
        assert_eq!(names("wid", Some("width")), ["half_width"]);
        // the one name typed whole: nothing left to offer
        assert!(names("height", None).is_empty());
        assert!(names("nope", None).is_empty());
        let r = rows(&vars, "w", None, cad_core::units::Units::MM);
        assert_eq!(
            (r[0].value.as_str(), r[0].note.as_str()),
            ("40 mm", "Across the flats")
        );
        assert_eq!(r[1].note, "varies");
    }

    // ------------------------------------------- through the mock kernel

    use crate::LaunchOptions;
    use crate::sketch_edit::Mods;
    use cad_commands::CommandHandler;
    use cad_core::document::OriginPlane;
    use cad_sketch::{ConstraintId, Point2};
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};

    const W: f64 = 1200.0;
    const H: f64 = 900.0;

    fn settle(s: &mut AppState) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.is_animating() && Instant::now() < deadline {
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(2));
        }
        s.tick(Instant::now() + Duration::from_secs(10));
    }

    fn run(s: &mut AppState, id: &str, args: Value) {
        let spec = s.commands.get(id).unwrap().id;
        s.execute(spec, args).unwrap();
        settle(s);
    }

    fn click(s: &mut AppState, p: Point2) {
        let d = s.active().unwrap();
        let (x, y) = d
            .camera
            .project(d.sketch_to_world(p).unwrap(), W, H)
            .unwrap();
        s.sketch_pointer_move(x, y, W, H, Mods::default());
        s.sketch_click(x, y, W, H, Mods::default());
        settle(s);
    }

    fn typed(s: &mut AppState, text: &str) {
        for c in text.chars() {
            assert!(s.text_input(&c.to_string(), Some(c), false), "{c}");
        }
    }

    fn names(s: &AppState) -> Vec<String> {
        s.variable_list().0.into_iter().map(|r| r.name).collect()
    }

    /// A name typed into a field that takes variables lists those it could
    /// be; nothing is lit until ↓, so Enter stays the field's; ↓ then
    /// Enter puts the name in and the field stays open; Esc with a row lit
    /// drops the list alone.
    #[test]
    fn a_name_typed_lists_the_variables_and_down_enter_picks_one() {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        settle(&mut s);
        for (name, expression) in [("width", "40"), ("wall", "2"), ("height", "30")] {
            run(
                &mut s,
                "variable.set",
                json!({ "name": name, "expression": expression }),
            );
        }
        assert!(names(&s).is_empty(), "nothing typed in");

        // a variable's own value: opened selected, nothing listed; typed,
        // the others it could be, never itself
        run(
            &mut s,
            "variable.edit",
            json!({ "name": "wall", "field": "value" }),
        );
        assert!(names(&s).is_empty());
        typed(&mut s, "=");
        assert_eq!(names(&s), ["width", "height"], "`=` alone: all of them");
        typed(&mut s, "w");
        assert_eq!(names(&s), ["width"]);
        assert_eq!(s.variable_list().1, None, "nothing lit until ↓");
        // ↑ with nothing lit is the field's own
        assert!(s.text_input("down", None, false));
        assert_eq!(s.variable_list().1, Some(0));
        // Esc with a row lit: the list goes, the field and its text stay
        assert!(s.text_input("escape", None, false));
        assert!(names(&s).is_empty());
        let text = |s: &AppState| {
            s.active()
                .unwrap()
                .pane
                .typing
                .as_ref()
                .map(|e| e.buf.text.clone())
        };
        assert_eq!(text(&s).as_deref(), Some("=w"));
        // typing brings it back; ↓ and Enter put the name in
        typed(&mut s, "i");
        assert_eq!(names(&s), ["width"]);
        assert!(s.text_input("down", None, false));
        assert!(s.text_input("enter", None, false));
        assert_eq!(
            text(&s).as_deref(),
            Some("=width"),
            "in, and still typed in"
        );
        assert!(names(&s).is_empty(), "away until more is typed");
        typed(&mut s, "/2");
        // nothing lit: Enter is the field's, and keeps the value
        assert!(s.text_input("enter", None, false));
        settle(&mut s);
        let vars = s.active().unwrap().state.variables().to_vec();
        let wall = vars.iter().find(|v| v.name == "wall").unwrap();
        assert_eq!((wall.expression.as_str(), wall.value), ("=width/2", 20.0));

        // a sketch's dimension: the same list, the name in by a click
        let top = s
            .active()
            .unwrap()
            .plane_object(OriginPlane::Top)
            .unwrap()
            .to_string();
        run(&mut s, "selection.set", json!({ "object": top }));
        run(&mut s, "sketch.line", Value::Null);
        click(&mut s, [5.0, 5.0]);
        click(&mut s, [30.0, 9.0]);
        run(&mut s, "sketch.cancel", Value::Null);
        run(&mut s, "sketch.cancel", Value::Null);
        run(
            &mut s,
            "sketch.select",
            json!({ "items": [{ "type": "edge", "geo": 0 }] }),
        );
        run(&mut s, "constraint.dimension", Value::Null);
        click(&mut s, [18.0, 20.0]);
        assert!(s.sketch_editor().unwrap().dim_edit.is_some());
        assert!(names(&s).is_empty(), "opened on its value, selected");
        // a number's letters are a unit, never a name
        typed(&mut s, "10m");
        assert!(names(&s).is_empty());
        for _ in 0..3 {
            assert!(s.text_input("backspace", None, false));
        }
        typed(&mut s, "he");
        assert_eq!(names(&s), ["height"]);
        // a press on the list is the list's, not a click away
        super::list_drawn([100., 100., 220., 60.]);
        assert!(s.on_variable_list(150., 120.));
        assert!(!s.commit_typing_at(150., 120.));
        s.variable_list_pick(0);
        let field = s
            .sketch_editor()
            .unwrap()
            .typed_value()
            .unwrap()
            .text()
            .to_owned();
        assert_eq!(field, "height");
        assert!(s.text_input("enter", None, false));
        settle(&mut s);
        let c = s
            .sketch_editor()
            .unwrap()
            .constraint(ConstraintId(0))
            .cloned()
            .unwrap();
        assert_eq!(c.expression.as_deref(), Some("=height"));
    }
}
