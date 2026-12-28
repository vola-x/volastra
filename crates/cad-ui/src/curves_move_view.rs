//! The card of Freeform's Move, Rotate, Scale or Duplicate of the Curves, Move or Rotate Component's: what to drag; Orientation
//! and Pivot (W, V and Alt+V); the
//! distances along X, Y and Z, the angle about the axis chosen, or the scale
//! (Uniform, else X, Y and Z apart), typed; the keys bottom right, clear of
//! the Curves' docks.

use crate::app_state::AppState;
use crate::controls::{Segment, Tone, segmented, switch_row};
use crate::curves_move::{CurvesMove, Field, How, axis_name};
use crate::feature_overlay::{
    card_left, card_note, card_top, choice, keys_card_at, keys_right, tool_card, tool_section,
};
use crate::kit::c;
use crate::targets::Named as _;
use crate::transform_frame::{Orientation, Pivot};
use cad_theme::Theme;
use cad_words::ui::curves_move_view as words;
use gpui::{AnyElement, Entity, IntoElement, ParentElement, Styled, div, px};

/// A quiet line under a choice: what a key does there.
fn hint(t: &Theme, text: String) -> gpui::Div {
    div()
        .mt(crate::kit::dense(6.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(text)
}

/// One value's row: its label and its field, a click typing in it.
fn value_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    m: &CurvesMove,
    f: Field,
) -> gpui::Div {
    let t = &state.theme;
    let open = m.entry.as_ref().filter(|_| m.field == f);
    let shown = match open {
        Some(e) => e.text().to_owned(),
        // in the part's units, as every value reads
        None => state
            .units()
            .show(m.value_of(f), m.field_kind(f).into())
            .to_string(),
    };
    crate::expression_view::row(
        t,
        m.label_of(f),
        crate::expression_view::field(
            format!("curves-transform-{}", f.word()),
            t,
            state.variables(),
            open,
            shown,
            None,
            96.,
            true,
            Some(
                crate::field_mouse::ValueCaret::new(
                    state_entity,
                    crate::field_mouse::curves_move_buf(f),
                )
                .opens(move |s| {
                    s.run(
                        "curves.transform_type",
                        serde_json::json!({ "field": f.word() }),
                    );
                }),
            ),
        ),
    )
}

/// The card and the keys, while it runs.
pub fn panel(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let Some(m) = state.active().and_then(|d| d.curves_move.as_ref()) else {
        return vec![];
    };
    let mut card = tool_card(
        state_entity,
        state,
        m.icon(),
        m.title().to_owned(),
        false,
        None,
    );
    let what = match m.how {
        How::Move if m.copy => words::THE_COPIES_FOLLOW_DRAG_AN_ARROW.text(),
        How::Move => words::DRAG_AN_ARROW_A_SQUARE_OR.text(),
        How::Rotate => words::DRAG_A_RING_TO_TURN_THEM.text(),
        How::Scale => words::DRAG_THE_CIRCLE_TO_SCALE_THEM.text(),
    };
    card = card.child(card_note(t, what.to_owned(), false));

    // Freestyle running: what it asks for, and Scale's Ratio, Length or
    // Uniform
    if let Some(f) = state.active().and_then(|d| d.freestyle.as_ref()) {
        use crate::freestyle::{Kind, ScaleBy};
        let mut body = div().child(card_note(t, f.prompt().text().to_owned(), false));
        if f.kind == Kind::Scale {
            body = body.child(choice(
                state_entity,
                t,
                "curves-transform-freestyle-by",
                ScaleBy::ALL
                    .into_iter()
                    .map(|b| Segment::new(b, b.label()))
                    .collect(),
                &f.by,
                |b, s| {
                    s.run(
                        "transform.freestyle_by",
                        serde_json::json!({ "to": b.word() }),
                    )
                },
            ));
        }
        card = card.child(tool_section(
            state_entity,
            state,
            t,
            "curves-transform-freestyle",
            words::FREESTYLE.text(),
            body,
        ));
    }

    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "curves-transform-orientation",
        words::ORIENTATION.text(),
        div().child(choice(
            state_entity,
            t,
            "curves-transform-orientation",
            Orientation::ALL
                .into_iter()
                .map(|o| Segment::new(o, o.label()).tip(o.tip()))
                .collect(),
            &m.choice.orientation,
            |o, s| {
                s.run(
                    "transform.orientation",
                    serde_json::json!({ "to": o.word() }),
                )
            },
        )),
    ));

    // a pivot placed stands in for all three, none of them lit
    let st = state_entity.clone();
    let mut pivot = div().child(segmented(
        "curves-transform-pivot",
        t,
        Tone::Accent,
        Pivot::ALL
            .into_iter()
            .map(|p| Segment::new(p, p.label()).tip(crate::transform_frame::pivot_tip(p)))
            .collect(),
        m.choice.placed.is_none().then_some(&m.choice.pivot),
        move |p: Pivot, _, cx| {
            st.update(cx, |s, cx| {
                s.run("transform.pivot", serde_json::json!({ "to": p.word() }));
                cx.notify();
            });
        },
    ));
    if m.placing {
        pivot = pivot.child(
            card_note(
                t,
                words::CLICK_WHERE_THE_PIVOT_GOES_A.text().to_owned(),
                false,
            )
            .mx_0()
            .mt(crate::kit::dense(6.)),
        );
    } else if m.choice.placed.is_some() {
        pivot = pivot.child(hint(
            t,
            match state.key_label("transform.clear_pivot") {
                Some(k) => words::placed_where_you_clicked_k_takes(&k).to_string(),
                None => words::PLACED_WHERE_YOU_CLICKED.text().to_owned(),
            },
        ));
    } else if let Some(k) = state.key_label("transform.place_pivot") {
        pivot = pivot.child(hint(t, words::k_and_a_click_places_it(&k).to_string()));
    }
    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "curves-transform-pivot",
        words::PIVOT.text(),
        pivot,
    ));

    let mut values = div().flex().flex_col();
    if m.how == How::Rotate {
        values = values.child(choice(
            state_entity,
            t,
            "curves-transform-axis",
            (0..3)
                .map(|i| {
                    Segment::new(i, axis_name(i))
                        .tip(words::about_the_orientations_i(&axis_name(i)).to_string())
                })
                .collect(),
            &m.axis,
            |i, s| s.run("curves.transform_axis", serde_json::json!({ "axis": i })),
        ));
    }
    if m.how == How::Scale {
        let st = state_entity.clone();
        values = values.child(switch_row(
            "curves-transform-uniform",
            t,
            words::UNIFORM.text(),
            Some(if m.arcs {
                words::AN_ARC_OR_A_CIRCLE_SCALES.text().into()
            } else {
                words::THE_SAME_EVERY_WAY_ELSE_X.text().into()
            }),
            m.uniform,
            move |on, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("curves.transform_uniform", serde_json::json!({ "on": on }));
                    cx.notify();
                });
            },
        ));
    }
    for f in m.fields() {
        values = values.child(value_row(state_entity, state, m, f));
    }
    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "curves-transform-values",
        match m.how {
            How::Move if m.copy => words::MOVE_THE_COPIES.text(),
            How::Move => words::MOVE.text(),
            How::Rotate => words::ROTATE.text(),
            How::Scale => words::SCALE.text(),
        },
        values,
    ));

    let mut keys: Vec<(&'static str, Option<String>)> = vec![
        (
            cad_words::app::OK.text(),
            Some(crate::command_bar::OK_KEYS.text().to_owned()),
        ),
        (
            cad_words::app::CANCEL.text(),
            state.key_label("selection.clear"),
        ),
        (words::TYPE_A_VALUE.text(), Some("0\u{2013}9".to_owned())),
    ];
    keys.push((
        words::ORIENTATION.text(),
        state.key_label("transform.orientation"),
    ));
    keys.push((
        words::PLACE_PIVOT.text(),
        state.key_label("transform.place_pivot"),
    ));
    if m.choice.placed.is_some() {
        keys.push((
            words::CLEAR_PIVOT.text(),
            state.key_label("transform.clear_pivot"),
        ));
    }
    // the pointer drives it along an axis, in a plane or freely
    keys.extend(state.drive_keys());
    let at = div()
        .absolute()
        .left(px(card_left(state)))
        .top(px(card_top(state)))
        .bottom(px(14.))
        .flex()
        .flex_col()
        .justify_end()
        .child(card.max_h_full().region(|| "tool-panel".into()))
        .into_any_element();
    vec![
        at,
        keys_card_at(
            state_entity,
            t,
            &keys,
            "curves.transform_accept",
            "curves.transform_cancel",
            None,
            keys_right(state),
        ),
    ]
}
