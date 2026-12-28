//! The modelling tools' values (`feature_ops`) as the one
//! tool panel draws them (`tool_panel`): each value's
//! field like the main one's, and what it shows. Every op but Import
//! (its own panel, `import_panel`) is on its contract.

use crate::app_state::AppState;
use crate::feature_edit::FeatureTool;
use crate::feature_ops::Field;
use cad_core::units::{Quantity, Vars};
use cad_sketch::tools::FieldKind;
use cad_theme::Theme;
use cad_words::ui::feature_ops_panel as words;
use gpui::{Entity, InteractiveElement, MouseButton};

/// A field's value as the panel shows it: the typing in it, else the
/// expression it is bound to and what that comes to, else
/// the value with its unit.
pub fn shown(tool: &FeatureTool, index: usize) -> String {
    // a hole through all has no depth to show
    if index == 0
        && tool.entry.is_none()
        && tool
            .op
            .as_ref()
            .and_then(crate::feature_ops::Op::hole)
            .is_some_and(|h| h.through)
    {
        return words::THROUGH_ALL.text().into();
    }
    match &tool.entry {
        Some(f) if tool.field == index => f.text().to_owned(),
        _ => {
            // a hem's size at 0 is its kind's, and says so
            let hem_word = match (&tool.op, crate::feature_ops::fields(tool).get(index)) {
                (Some(crate::feature_ops::Op::Hem(h)), Some(f)) if f.value == 0.0 => {
                    crate::feature_sheet::hem_empty_word(h.kind, index)
                }
                _ => None,
            };
            let plain = match crate::feature_ops::fields(tool).get(index) {
                Some(_) if hem_word.is_some() => hem_word.unwrap_or_default().to_owned(),
                Some(Field {
                    value, whole: true, ..
                }) => tool
                    .units
                    .number(value.round(), Quantity::Number)
                    .to_string(),
                Some(Field {
                    value,
                    kind: FieldKind::Angle,
                    ..
                }) => tool.units.show(*value, Quantity::Angle).to_string(),
                // a sheet ruled by a table or an allowance has its K there, not
                // missing
                Some(Field {
                    value,
                    kind: FieldKind::Factor,
                    ..
                }) if *value == 0.0
                    && matches!(&tool.op, Some(crate::feature_ops::Op::BaseFlange(b))
                        if !crate::feature_sheet::wants_k(b)) =>
                {
                    words::BEND_DATA.text().to_owned()
                }
                // a ratio has no unit; none yet is said, not a zero that
                // reads as an answer (a K-factor)
                Some(Field {
                    value,
                    kind: FieldKind::Factor,
                    ..
                }) if *value == 0.0 => words::NOT_SET.text().to_owned(),
                // a relief's size at 0 reaches the corner, and says so
                Some(Field { value, .. })
                    if *value == 0.0
                        && matches!(tool.op, Some(crate::feature_ops::Op::CornerRelief(_))) =>
                {
                    crate::feature_sheet::RELIEF_WORD.text().to_owned()
                }
                Some(Field { value, label, .. })
                    if *value == 0.0
                        && matches!(
                            tool.op,
                            Some(
                                crate::feature_ops::Op::SketchedBend(_)
                                    | crate::feature_ops::Op::Jog(_)
                            )
                        )
                        && crate::feature_sheet::bend_empty_word(label).is_some() =>
                {
                    crate::feature_sheet::bend_empty_word(label)
                        .unwrap_or_default()
                        .to_owned()
                }
                // a size at 0 follows the sheet, and says so
                Some(Field { value, .. })
                    if *value == 0.0
                        && matches!(tool.op, Some(crate::feature_ops::Op::EdgeFlange(_)))
                        && crate::feature_sheet::empty_word(index).is_some() =>
                {
                    crate::feature_sheet::empty_word(index)
                        .unwrap_or_default()
                        .to_owned()
                }
                Some(Field {
                    value,
                    kind: FieldKind::Factor,
                    ..
                }) => tool.units.number(*value, Quantity::Number).to_string(),
                // a move's are signed
                Some(Field { value, .. }) if crate::feature_ops::signed(tool) => {
                    tool.units.show(*value, Quantity::Length).to_string()
                }
                // an extrude's Start offset, either side of its profile's
                // plane
                Some(Field {
                    value,
                    path: Some("start_offset"),
                    ..
                }) => tool.units.show(*value, Quantity::Length).to_string(),
                Some(Field { value, .. }) => {
                    tool.units.show(value.abs(), Quantity::Length).to_string()
                }
                None => String::new(),
            };
            let kind = crate::feature_ops::fields(tool)
                .get(index)
                .map(|f| cad_sketch::entry::kind_of(f.kind))
                .unwrap_or_default();
            match tool.bound_at(index) {
                Some(expression) => crate::value_field::bound_label(
                    expression,
                    &plain,
                    kind,
                    tool.units,
                    &Vars(&tool.variables),
                ),
                None => plain,
            }
        }
    }
}

/// One of an op's values beyond the main one, as the main one is drawn
/// (`feature_overlay::panel`'s field): a click types it.
pub(crate) fn field_row(
    state: &Entity<AppState>,
    tool: &FeatureTool,
    t: &Theme,
    index: usize,
    label: &'static str,
) -> gpui::Div {
    let typing = tool.entry.as_ref().filter(|_| tool.field == index);
    crate::expression_view::row(
        t,
        label, // bound: the expression and what it comes to
        crate::expression_view::field(
            ("op-field", index),
            t,
            &tool.variables,
            typing,
            shown(tool, index),
            tool.bound_at(index),
            if tool.bound_at(index).is_some() {
                150.
            } else {
                96.
            },
            true,
            // a press types it, the caret where it lands
            Some(
                crate::field_mouse::ValueCaret::new(state, crate::field_mouse::feature_buf(index))
                    .opens(move |s| {
                        s.run("feature.type_value", serde_json::json!({ "field": index }));
                    }),
            ),
        )
        // Vary by Configuration, Show Variable, Unlink
        .on_mouse_down(MouseButton::Right, {
            let st = state.clone();
            move |ev, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                st.update(cx, |s, cx| {
                    s.open_field_menu(index, at);
                    cx.notify();
                });
            }
        }),
    )
}
