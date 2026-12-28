//! An expression as every field that takes variables shows it: the text in the field's own colour, each name
//! that is one of the part's variables in the accent, as the variables'
//! list has it, and a name no variable has in the error's
//! (`variable_list::names`). One drawing for the two fields there are, a
//! pane's `TextField` ([`typed`]) and a tool's, a mate's and a sketch's
//! `ValueField` ([`value`]: the same text, selection and caret, the caret
//! at its end), and for an expression nobody is typing ([`shown`],
//! [`rest`]). A panel's value field is [`field`], box and all; a pane's
//! row and the box in the view keep their own boxes round the same text.

use crate::kit::{c, dense};
use crate::text_field::TextField;
use crate::value_field::ValueField;
use crate::variable_list::{self, Named};
use cad_core::document::Variable;
use cad_theme::{Rgba, Theme};
use gpui::{
    Div, HighlightStyle, InteractiveElement, IntoElement, ParentElement, Styled, StyledText,
};
use std::ops::Range;

/// The caret's height in a one-line field.
const CARET: f32 = 14.;

/// The parts of `text` in a colour of their own. `caret`: where a name is
/// still being typed (`variable_list::names`).
pub fn tones(
    t: &Theme,
    text: &str,
    caret: Option<usize>,
    vars: &[Variable],
) -> Vec<(Range<usize>, Rgba)> {
    variable_list::names(text, caret, vars)
        .into_iter()
        .map(|(span, named)| {
            let tone = match named {
                Named::Variable => t.ui.accent,
                Named::Unknown => t.ui.error,
            };
            (span, tone)
        })
        .collect()
}

/// An expression being typed in a pane's field: the selection lit, the
/// caret where it is, its names coloured.
pub fn typed(t: &Theme, fe: &TextField, vars: &[Variable]) -> Div {
    let caret = fe.selected().is_none().then_some(fe.caret);
    crate::drawing_panels::typed_lines_toned(t, fe, CARET, &tones(t, &fe.text, caret, vars))
        .into_iter()
        .next()
        .unwrap_or_else(gpui::div)
}

/// A value being typed (a tool's, a mate's, a sketch's): as [`typed`],
/// its selection lit and its caret where it is.
pub fn value(t: &Theme, f: &ValueField, vars: &[Variable]) -> Div {
    typed(t, &f.edit, vars)
}

/// [`value`] followed, while it is a bare number, by the unit it is in,
/// faint: the field said `132 mm` before it opened on
/// `132`, so its number stays where it was and a click on it lands on the
/// digit under the pointer. Where the field said no unit (a sketch's
/// dimension in the view draws its own), [`value`].
pub fn value_unit(t: &Theme, f: &ValueField, vars: &[Variable]) -> Div {
    let unit = unit_after(f);
    value(t, f, vars).children(unit.map(|u| gpui::div().text_color(c(t.ui.text_faint)).child(u)))
}

/// The unit a bare number typed in `f` is in, as the field writes it after
/// a value (`Units::show`: ` mm`, `°`); none for a number of no unit, an
/// empty field, or text that says its own unit or is an expression.
fn unit_after(f: &ValueField) -> Option<String> {
    let text = f.text().trim();
    if text.is_empty()
        || text
            .chars()
            .any(|c| c.is_alphabetic() || matches!(c, '=' | '°' | '"' | '\''))
    {
        return None;
    }
    let q: cad_core::units::Quantity = f.kind.into();
    let unit = f.units.suffix(q);
    match q {
        _ if unit.is_empty() => None,
        cad_core::units::Quantity::Angle => Some(unit),
        _ => Some(format!(" {unit}")),
    }
}

/// An expression nobody is typing, its names coloured: one run of text,
/// so its box can end it in "…". `text` is as it is kept, drawn with the
/// language's decimal mark.
pub fn shown(t: &Theme, text: &str, vars: &[Variable]) -> StyledText {
    StyledText::new(cad_words::Shown::new(text).to_string()).with_highlights(lit(t, text, vars))
}

/// What a value field says while nobody types in it: `label`, and where
/// it is bound (`value_field::bound_label`, the expression first), the
/// expression's names coloured. In a box too narrow for both the
/// expression ends in "…" and what it comes to stays whole.
pub fn rest(t: &Theme, label: String, expression: Option<&str>, vars: &[Variable]) -> Div {
    let row = gpui::div().flex().min_w_0();
    let said = expression.map(|e| cad_words::Shown::new(e).to_string());
    let bound = expression.zip(said.as_deref());
    match bound.and_then(|(e, said)| Some((e, label.strip_prefix(said)?))) {
        Some((e, value)) => row
            .child(gpui::div().min_w_0().truncate().child(shown(t, e, vars)))
            // its own space before it, which a box's edge would drop
            .child(gpui::div().flex_none().child(value.to_owned())),
        None => row.child(gpui::div().min_w_0().truncate().child(label)),
    }
}

/// A panel's row for a value: `label`, and `field` at its right, under it
/// where the two do not fit beside each other.
pub(crate) fn row(t: &Theme, label: impl Into<gpui::SharedString>, field: impl IntoElement) -> Div {
    gpui::div()
        .min_h(dense(32.))
        .py(dense(3.))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap_x(dense(8.))
        .gap_y(dense(4.))
        .child(
            gpui::div()
                .flex_1()
                .text_size(gpui::px(12.5))
                .text_color(c(t.ui.text))
                .child(label.into()),
        )
        .child(field)
}

/// A panel's value field, the one box every tool's, mate's and sketch
/// tool's value is in: what is typed with its caret and its names
/// coloured ([`value`]), ringed while typed in and in the error's colour
/// while it does not read; else `label` ([`rest`]). `list`: the
/// variables' list goes under it while it is typed in
/// (`variable_list_view::probe`), false only where the value shows in the
/// view too and the list goes under it there. `caret`: a press in it puts
/// the caret where it lands and a drag selects; while
/// nobody types in it, a press opens it where `caret` says how
/// (`ValueCaret::opens`). Its other clicks are its owner's.
/// It is `least` wide, and grows with what it holds to the room there is; a
/// longer text being typed keeps its caret in sight.
#[allow(clippy::too_many_arguments)]
pub(crate) fn field(
    id: impl Into<gpui::ElementId>,
    t: &Theme,
    vars: &[Variable],
    typing: Option<&ValueField>,
    label: String,
    expression: Option<&str>,
    least: f32,
    list: bool,
    caret: Option<crate::field_mouse::ValueCaret>,
) -> gpui::Stateful<Div> {
    let error = typing.is_some_and(|f| f.error.is_some());
    let f = gpui::div()
        .id(id)
        .h(dense(26.))
        .px(dense(8.))
        .min_w(dense(least))
        .max_w_full()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_end()
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if error {
            t.ui.error
        } else if typing.is_some() {
            t.ui.border_focus
        } else {
            t.ui.border
        }))
        .cursor(gpui::CursorStyle::IBeam)
        .font_family(crate::assets::MONO)
        .text_size(gpui::px(12.))
        .text_color(c(t.ui.text_strong));
    match (typing, caret) {
        (Some(v), Some(caret)) => caret.kept_in_sight(v.edit.caret).on(
            f.children(list.then(crate::variable_list_view::probe)),
            &v.edit.shown(),
            value_unit(t, v, vars),
            crate::assets::MONO,
            12.,
        ),
        (Some(v), None) => f
            .children(list.then(crate::variable_list_view::probe))
            .child(value_unit(t, v, vars)),
        (None, Some(caret)) if caret.opens_on_press() => {
            let said = rest(t, label.clone(), expression, vars);
            caret.on_closed(f, &label, said, crate::assets::MONO, 12.)
        }
        (None, _) => f.child(rest(t, label, expression, vars)),
    }
}

fn lit(t: &Theme, text: &str, vars: &[Variable]) -> Vec<(Range<usize>, HighlightStyle)> {
    tones(t, text, None, vars)
        .into_iter()
        .map(|(span, tone)| {
            (
                span,
                HighlightStyle {
                    color: Some(c(tone)),
                    ..Default::default()
                },
            )
        })
        .collect()
}

/// A text whose names go in braces (a model's text property) being typed: as [`typed`], the names inside its
/// `{{…}}` coloured (`variable_list::brace_names`), the rest as written.
pub fn braced(t: &Theme, fe: &TextField, vars: &[Variable]) -> Div {
    let caret = fe.selected().is_none().then_some(fe.caret);
    crate::drawing_panels::typed_lines_toned(t, fe, CARET, &brace_tones(t, &fe.text, caret, vars))
        .into_iter()
        .next()
        .unwrap_or_else(gpui::div)
}

/// The same text nobody is typing: one run, so its box can end it in "…".
pub fn braced_shown(t: &Theme, text: &str, vars: &[Variable]) -> StyledText {
    let lit = brace_tones(t, text, None, vars)
        .into_iter()
        .map(|(span, tone)| {
            (
                span,
                HighlightStyle {
                    color: Some(c(tone)),
                    ..Default::default()
                },
            )
        })
        .collect::<Vec<_>>();
    StyledText::new(text.to_owned()).with_highlights(lit)
}

fn brace_tones(
    t: &Theme,
    text: &str,
    caret: Option<usize>,
    vars: &[Variable],
) -> Vec<(Range<usize>, Rgba)> {
    variable_list::brace_names(text, caret, vars)
        .into_iter()
        .map(|(span, named)| {
            let tone = match named {
                Named::Variable => t.ui.accent,
                Named::Unknown => t.ui.error,
            };
            (span, tone)
        })
        .collect()
}
