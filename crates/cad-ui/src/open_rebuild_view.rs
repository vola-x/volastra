//! What a part rebuilding as it opened shows over its view: the tag in the view's corner while its
//! saved geometry shows, the pill at the bottom saying why and how far, with Stop, and when it
//! ends a card saying so. A rebuild the app holds for shows the same pill in the hold's place
//! (`held_pill`) and the same card. The Features panel's marks are `tree_view`'s; the see-through
//! geometry `viewport_scene::ghost_as_saved`'s.

use crate::app_state::AppState;
use crate::kit::{c, command, dense, float_shadow, ic, radius};
use crate::open_rebuild::{AS_SAVED, Rebuild};
use crate::targets::Named as _;
use cad_words::ui::open_rebuild_view as words;
use gpui::prelude::*;
use gpui::{AnimationExt as _, Entity, Pixels, div, px};

/// The layer over the part showing, while it rebuilds as it opened or just
/// after: none for any other part.
pub fn layer(
    entity: &Entity<AppState>,
    state: &AppState,
    view: Option<gpui::Bounds<Pixels>>,
) -> Option<gpui::AnyElement> {
    let view = view?;
    let d = state.active()?;
    // a held rebuild running is the hold's pill (`held_pill`)
    let r = d
        .rebuild
        .as_ref()
        .filter(|r| r.shown && (r.opening() || !r.running()))?;
    let t = &state.theme;
    let place = div()
        .absolute()
        .left(view.origin.x)
        .top(view.origin.y)
        .w(view.size.width)
        .h(view.size.height);
    let mut root = place.child(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .justify_center()
            .px(dense(16.))
            .pb(dense(16.))
            .child(if r.running() {
                pill(entity, state, d.id, &d.state.label, r).into_any_element()
            } else {
                finished(entity, state, r).into_any_element()
            }),
    );
    if r.running() && r.saved {
        root = root.child(
            div()
                .absolute()
                .left(dense(14.))
                .top(dense(14.))
                .h(dense(24.))
                .flex()
                .items_center()
                .gap(dense(6.))
                .pl(dense(8.))
                .pr(dense(10.))
                .rounded_full()
                .bg(c(t.ui.bg_elevated))
                .border_1()
                .border_color(c(t.ui.border))
                .shadow(float_shadow(t, 4., 12.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(div().size(px(7.)).rounded_full().bg(c(t.ui.warning)))
                .child(AS_SAVED.text()),
        );
    }
    Some(root.into_any_element())
}

/// The pill while it rebuilds as it opened: what, how far, how long, Stop
/// (closing the part); why under it.
fn pill(
    entity: &Entity<AppState>,
    state: &AppState,
    doc: cad_core::ids::DocId,
    label: &str,
    r: &Rebuild,
) -> impl IntoElement {
    let t = &state.theme;
    let secs = r.started.elapsed().as_secs();
    let stop = crate::controls::small_button("open-rebuild-stop", t, words::STOP.text(), true)
        .tooltip({
            let theme = t.clone();
            let tip: gpui::SharedString = words::close_label_without_rebuilding_it_the(&label)
                .to_string()
                .into();
            move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx)
        })
        .on_click(command(
            entity,
            "file.close",
            serde_json::json!({ "doc": doc.0, "force": true }),
        ))
        .named(|| "rebuild/stop".into());
    frame(
        state,
        "open-rebuild-pill",
        words::rebuilding_label(&label).to_string(),
        r,
        (secs >= 3).then_some(secs),
        Some(stop.into_any_element()),
        Some(r.reason.clone()),
        r.pulse as usize,
    )
}

/// The hold's pill while the part showing rebuilds under it: the held task's name (Rebuilding, Undoing, Building
/// Fillet), how far, the hold's time and its own Stop (`task.stop`, from
/// `busy::STOP_AFTER`); the feature building under it.
pub fn held_pill(
    entity: &Entity<AppState>,
    state: &AppState,
    task: &str,
) -> Option<gpui::AnyElement> {
    let d = state.active()?;
    let r = state.held_rebuild()?;
    let t = &state.theme;
    let stop = state.stop_offered().then(|| {
        crate::file_views::small_button(
            entity,
            t,
            "hold-stop",
            words::STOP.text(),
            ("task.stop", serde_json::Value::Null),
        )
        .into_any_element()
    });
    let line = r.now_line(|n| d.label_of(&cad_core::ids::ObjectName::from(n)));
    Some(frame(
        state,
        "held-rebuild-pill",
        task.to_owned(),
        r,
        state.held_secs(),
        stop,
        line,
        state.hold_pulse,
    ))
}

/// The rebuild's pill, as it opens or held for: a spinner, `title`, the
/// bar, the count, `secs` and `stop` in a row, `line` under it; its border
/// lit and fading back for each `pulse` (a click on what waits).
#[allow(clippy::too_many_arguments)]
fn frame(
    state: &AppState,
    id: &'static str,
    title: String,
    r: &Rebuild,
    secs: Option<u64>,
    stop: Option<gpui::AnyElement>,
    line: Option<String>,
    pulse: usize,
) -> gpui::AnyElement {
    let t = &state.theme;
    let spinner = if state.hold_still() {
        ic("spinner", 13., t.ui.accent).into_any_element()
    } else {
        crate::kit::spinner("rebuild-spinner", 13., t.ui.accent)
    };
    let bar = div()
        .flex_1()
        .min_w(px(60.))
        .h(px(4.))
        .rounded(px(2.))
        .bg(c(t.ui.border))
        .child(
            div()
                .h(px(4.))
                .rounded(px(2.))
                .bg(c(t.ui.accent))
                .w(gpui::relative(r.fraction())),
        );
    let muted = |text: String| {
        div()
            .flex_none()
            .text_size(px(12.))
            .text_color(c(t.ui.text_muted))
            .child(text)
    };
    let pill = div()
        .id(id)
        .occlude()
        .w(dense(600.))
        .max_w_full()
        .flex()
        .flex_col()
        .gap(dense(3.))
        .py(dense(8.))
        .pl(dense(14.))
        .pr(dense(8.))
        .rounded(radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 18.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(dense(9.))
                .h(dense(26.))
                .child(spinner)
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(title),
                )
                .child(bar)
                .child(muted(r.count_line()))
                .children(secs.map(|s| muted(crate::busy::seconds(s))))
                .children(stop),
        )
        .children(line.map(|line| {
            div()
                .pl(dense(22.))
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(line)
        }));
    match pulse {
        0 => pill.into_any_element(),
        n => {
            let (lit, rest) = (t.ui.accent, t.ui.border);
            pill.with_animation(
                (id, n),
                gpui::Animation::new(std::time::Duration::from_millis(700)),
                move |el, k| el.border_color(c(lit.mix(rest, k))),
            )
            .into_any_element()
        }
    }
}

/// The card once it has ended: rebuilt in so long, or which failed.
fn finished(entity: &Entity<AppState>, state: &AppState, r: &Rebuild) -> impl IntoElement {
    let t = &state.theme;
    let failed = r.finished.as_ref().is_some_and(|f| !f.failed.is_empty());
    let (icon, colour) = if failed {
        ("alert", t.ui.error)
    } else {
        ("check-circle", t.ui.success)
    };
    div()
        .id("open-rebuild-done")
        .occlude()
        .max_w(dense(520.))
        .flex()
        .flex_col()
        .gap(dense(2.))
        .py(dense(9.))
        .px(dense(14.))
        .rounded(radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 18.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(dense(9.))
                .child(ic(icon, 14., colour))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(r.finished_title().unwrap_or_default()),
                )
                .children(failed.then(|| show_button(entity, state, r))),
        )
        .children(failed.then(|| {
            let many = r.finished.as_ref().is_some_and(|f| f.failed.len() > 1);
            div()
                .pl(dense(23.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(if many {
                    words::THEIR_ROWS_IN_THE_FEATURES_PANEL.text()
                } else {
                    words::ITS_ROW_IN_THE_FEATURES_PANEL.text()
                })
        }))
}

/// The failed card's Show: selects what failed, so its row is lit and the
/// view shows what it made.
fn show_button(entity: &Entity<AppState>, state: &AppState, r: &Rebuild) -> gpui::AnyElement {
    let items: Vec<serde_json::Value> = r
        .finished
        .iter()
        .flat_map(|f| &f.failed_objects)
        .map(|n| serde_json::json!({ "object": n }))
        .collect();
    div()
        .ml(dense(6.))
        .child(
            crate::controls::small_button(
                "open-rebuild-show",
                &state.theme,
                words::SHOW.text(),
                true,
            )
            .on_click(command(
                entity,
                "selection.set",
                serde_json::json!({ "items": items }),
            ))
            .named(|| "rebuild/show".into()),
        )
        .into_any_element()
}
