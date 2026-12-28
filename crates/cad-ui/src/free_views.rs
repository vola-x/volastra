//! Freeform's views: the Convert to Freeform question, over the window as
//! Confirm Delete's is. The counts and the refusals are the state's
//! (`OpenDocument::convert_counts`, `convert_refusal`); this lays them out.

use crate::app_state::AppState;
use crate::app_state::free::{ConvertCounts, ConvertRefusal};
use crate::file_views::{button, button_waiting};
use crate::kit::{c, ic};
use cad_theme::Theme;
use cad_words::ui::free_views as words;
use gpui::{Entity, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px};
use serde_json::json;

/// What goes, as the question lists it: a count and what it counts.
pub fn goes(n: &ConvertCounts) -> Vec<(usize, String)> {
    [
        (n.features, words::features(n.features)),
        (
            n.hidden_sketches,
            words::sketches_that_do_not_show(n.hidden_sketches),
        ),
        (n.relations, words::relations_and_dimensions(n.relations)),
        (n.links, words::links_to_variables(n.links)),
    ]
    .into_iter()
    .filter(|(k, _)| *k > 0)
    .map(|(k, text)| (k, text.to_string()))
    .collect()
}

/// What stays: a count (none for what is not counted) and what it is.
pub fn stays(n: &ConvertCounts) -> Vec<(Option<usize>, String)> {
    let mut out: Vec<(Option<usize>, String)> = [
        (n.bodies, words::bodies_with_their_names(n.bodies)),
        (n.display_states, words::display_states(n.display_states)),
        (n.planes, words::planes_where_they_are(n.planes)),
        (n.axes, words::axes_where_they_are(n.axes)),
        (n.points, words::points_where_they_are(n.points)),
        (
            n.curves,
            words::curves_of_shown_sketches(n.curves, n.shown_sketches),
        ),
        (
            n.shown_curves,
            words::projected_curves_that_show(n.shown_curves),
        ),
    ]
    .into_iter()
    .filter(|(k, _)| *k > 0)
    .map(|(k, text)| (Some(k), text.to_string()))
    .collect();
    out.push((None, words::VARIABLES_AND_PROPERTIES.text().into()));
    out
}

/// The line for sheet metal bodies, when the part has any.
pub fn sheet_line(n: &ConvertCounts) -> Option<String> {
    (n.sheet_bodies > 0).then(|| words::sheet_metal_bodies_become(n.sheet_bodies).to_string())
}

/// What the question says first: what Freeform is, for this part.
pub fn sentence(label: &str, refused: bool) -> String {
    if refused {
        words::label_will_keep_no_history_every(&label).to_string()
    } else {
        words::label_will_keep_no_history_every_2(&label).to_string()
    }
}

/// One line of a list: its count in a column of its own, then what.
fn line(t: &Theme, count: Option<usize>, text: String) -> gpui::Div {
    div()
        .flex()
        .items_start()
        .gap(crate::kit::dense(8.))
        .child(
            div()
                .flex_none()
                .w(crate::kit::dense(26.))
                .text_right()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(count.map(|k| k.to_string()).unwrap_or_default()),
        )
        .child(div().flex_1().min_w_0().child(text))
}

/// The Convert to Freeform question (A2), or its refusal (F2): over the
/// window, which waits for the answer (`AppState::convert_question`).
pub fn convert_question(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement> {
    let doc = s.convert_question?;
    let d = s.doc(doc)?;
    let t = &s.theme;
    let refusal: Option<ConvertRefusal> = d.convert_refusal();
    let n = d.convert_counts();
    let mut card = div()
        .id("convert-question")
        .w(crate::kit::dense(600.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(12.))
        .p(crate::kit::dense(18.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 8., 24.))
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c(t.ui.text))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .min_w_0()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::CONVERT_TO_FREEFORM.text()),
        )
        .child(
            div()
                .min_w_0()
                .text_color(c(t.ui.text_muted))
                .child(sentence(&d.state.label, refusal.is_some())),
        );
    match refusal {
        Some(why) => {
            card = card.child(
                div()
                    .flex()
                    .items_start()
                    .gap(crate::kit::dense(8.))
                    .p(crate::kit::dense(10.))
                    .rounded(crate::kit::radius(7.))
                    .bg(c(t.ui.warning_bg))
                    .child(ic("alert", 14., t.ui.warning))
                    .child(div().flex_1().min_w_0().child(why.sentence())),
            );
        }
        None => {
            let column = |title: &str| {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(crate::kit::dense(4.))
                    .child(crate::kit::heading(t, title.to_owned()))
            };
            let mut gone = column(words::GOES.text());
            let listed = goes(&n);
            if listed.is_empty() {
                gone = gone.child(
                    div()
                        .text_color(c(t.ui.text_faint))
                        .child(words::NOTHING_THE_PART_HAS_NO_FEATURES.text()),
                );
            }
            for (k, text) in listed {
                gone = gone.child(line(t, Some(k), text));
            }
            let mut kept = column(words::STAYS.text());
            for (k, text) in stays(&n) {
                kept = kept.child(line(t, k, text));
            }
            card = card.child(
                div()
                    .flex()
                    .gap(crate::kit::dense(16.))
                    .p(crate::kit::dense(12.))
                    .rounded(crate::kit::radius(8.))
                    .bg(c(t.ui.bg_base))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .child(gone)
                    .child(kept),
            );
            if let Some(text) = sheet_line(&n) {
                card = card.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(crate::kit::dense(6.))
                        .text_color(c(t.ui.warning))
                        .child(ic("alert", 13., t.ui.warning))
                        .child(div().flex_1().min_w_0().child(text)),
                );
            }
        }
    }
    let mut foot = div().flex().items_center().gap(crate::kit::dense(8.));
    if let Some(why) = refusal {
        let (label, answer) = why.action();
        foot = foot.child(button(
            state,
            t,
            "convert-fix".into(),
            label,
            None,
            false,
            ("part.convert_answer", json!({ "answer": answer })),
        ));
    }
    foot = foot
        .child(div().flex_1())
        .child(button(
            state,
            t,
            "convert-cancel".into(),
            cad_words::app::CANCEL.text(),
            Some(words::ESC.text()),
            false,
            ("part.convert_answer", json!({ "answer": "cancel" })),
        ))
        .child(button_waiting(
            state,
            t,
            "convert-go".into(),
            words::CONVERT.text(),
            Some("↵"),
            true,
            ("part.convert_answer", json!({ "answer": "convert" })),
            refusal.map(|why| why.why().text().to_owned()),
        ));
    card = card.child(foot);
    // the scrim the other dialogs use (Settings')
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(scrim))
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_count_and_say_one_and_many() {
        let n = ConvertCounts {
            features: 9,
            hidden_sketches: 1,
            relations: 26,
            links: 3,
            bodies: 5,
            display_states: 2,
            planes: 1,
            shown_sketches: 2,
            curves: 7,
            sheet_bodies: 1,
            ..Default::default()
        };
        assert_eq!(
            goes(&n),
            [
                (9, "features".to_owned()),
                (1, "hidden sketch".to_owned()),
                (26, "relations and dimensions".to_owned()),
                (3, "links to variables".to_owned()),
            ]
        );
        let kept: Vec<String> = stays(&n).into_iter().map(|(_, t)| t).collect();
        assert_eq!(
            kept,
            [
                "bodies, with their names, materials and finishes",
                "display states",
                "plane, in its current position",
                "curves of the 2 visible sketches",
                "variables and properties",
            ]
        );
        assert_eq!(
            sheet_line(&n).as_deref(),
            Some("1 sheet metal body will become a plain solid.")
        );
        let one = ConvertCounts {
            features: 1,
            curves: 1,
            shown_sketches: 1,
            sheet_bodies: 2,
            ..Default::default()
        };
        assert_eq!(goes(&one), [(1, "feature".to_owned())]);
        assert!(
            stays(&one)
                .iter()
                .any(|(_, t)| t == "curve of the visible sketch")
        );
        assert_eq!(
            sheet_line(&one).as_deref(),
            Some("2 sheet metal bodies will become plain solids.")
        );
        assert_eq!(
            crate::app_state::free::ConvertRefusal::Bar(1).sentence(),
            "The rollback bar is above 1 feature. Move the rollback bar to the end first."
        );
    }
}
