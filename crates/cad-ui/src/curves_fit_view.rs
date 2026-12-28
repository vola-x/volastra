//! The card of Fit Curve on Freeform's Curves, the Curves'
//! Move's look: what the fit came to (how many control points, how far from
//! the curves at most), the tolerance typed and the degree; the keys bottom
//! right, clear of the Curves' docks.

use crate::app_state::AppState;
use crate::controls::Segment;
use crate::curves_fit::DEGREES;
use crate::feature_overlay::{
    card_left, card_note, card_top, choice, keys_card_at, keys_right, tool_card, tool_section,
};
use crate::kit::c;
use crate::targets::Named as _;
use cad_words::ui::curves_fit_view as words;
use gpui::{AnyElement, Entity, IntoElement, ParentElement, Styled, div, px};

/// What the fit came to, quietly: no warning in it.
fn readout(t: &cad_theme::Theme, text: String) -> gpui::Div {
    div()
        .flex_none()
        .mx(crate::kit::dense(10.))
        .mt(crate::kit::dense(6.))
        .px(crate::kit::dense(2.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(c(t.ui.text_muted))
        .child(text)
}

/// The card and the keys, while it runs.
pub fn panel(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    let t = &state.theme;
    let Some(f) = state.active().and_then(|d| d.curves_fit.as_ref()) else {
        return vec![];
    };
    let units = state.units();
    let length = |v: f64| units.show(v, cad_core::expr::Kind::Length.into());
    let mut card = tool_card(
        state_entity,
        state,
        "bezier",
        f.title().to_owned(),
        false,
        None,
    );
    let curves = match f.run.len() {
        1 => words::THE_CURVE.text().to_owned(),
        n => words::n_curves_end_to_end(&n).to_string(),
    };
    card = card.child(match &f.fit {
        Some(fit) if fit.within => readout(
            t,
            words::curves_as_one_control_point_curve(&curves, length(fit.deviation), &fit.poles)
                .to_string(),
        ),
        Some(fit) => card_note(
            t,
            words::the_most_control_points_poles_come(length(fit.deviation), &fit.poles)
                .to_string(),
            false,
        ),
        None => card_note(
            t,
            words::THOSE_CURVES_MAKE_NO_CURVE_TO.text().to_owned(),
            true,
        ),
    });

    let open = f.entry.as_ref();
    let shown = match open {
        Some(e) => e.text().to_owned(),
        None => length(f.tolerance).to_string(),
    };
    let tolerance = crate::expression_view::row(
        t,
        words::TOLERANCE.text(),
        crate::expression_view::field(
            "curves-fit-tolerance".to_owned(),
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
                    crate::field_mouse::curves_fit_buf(),
                )
                .opens(|s| s.run("curves.fit_type", serde_json::Value::Null)),
            ),
        ),
    );
    let degree = div()
        .mt(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.5))
                .text_color(c(t.ui.text))
                .child(words::DEGREE.text()),
        )
        .child(choice(
            state_entity,
            t,
            "curves-fit-degree",
            DEGREES
                .into_iter()
                .map(|d| Segment::new(d, d.to_string()).tip(words::degree_d(&d).to_string()))
                .collect(),
            &f.degree,
            |d, s| s.run("curves.fit_degree", serde_json::json!({ "degree": d })),
        ));
    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "curves-fit-values",
        words::FIT.text(),
        div().flex().flex_col().child(tolerance).child(degree),
    ));

    let keys: Vec<(&'static str, Option<String>)> = vec![
        (
            cad_words::app::OK.text(),
            Some(crate::command_bar::OK_KEYS.text().to_owned()),
        ),
        (
            cad_words::app::CANCEL.text(),
            state.key_label("selection.clear"),
        ),
        (
            words::TYPE_A_TOLERANCE.text(),
            Some("0\u{2013}9".to_owned()),
        ),
    ];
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
            "curves.fit_accept",
            "curves.fit_cancel",
            None,
            keys_right(state),
        ),
    ]
}
