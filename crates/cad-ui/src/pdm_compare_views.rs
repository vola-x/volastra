//! The compare on an item's page: two versions side by
//! side, the older on the left, and what the newer adds, changes and
//! removes. Simple lists the features that differ, each beside itself as
//! it was, as Commit lists what changed; Detailed shows every feature,
//! and under each one that differs its settings before and after and its
//! sketch drawn as it was and as it is. State: `pdm_compare`, the
//! diff `pdm_diff`. An algorithmic part's two scripts compare as text
//! instead, line by line in the editor's colours (`pdm_script_diff`).

use crate::app_state::AppState;
use crate::kit::{c, ic};
use crate::pdm_compare::{Described, version_name};
use crate::pdm_diff::{
    Change, Curve, Diff, FeatureRow, Is, Moved, Pair, SketchDiff, manifest_pairs,
};
use crate::pdm_marks::{Btn, btn, dropdown};
use crate::pdm_script_diff::{Hunk, Mark, ScriptDiff, hunk_words};
use cad_protocol::sketch::Geometry;
use cad_theme::{Rgba, Theme};
use cad_words::ui::pdm_compare_views as words;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    PathBuilder, StatefulInteractiveElement, Styled, StyledText, canvas, div, point, px,
};
use pdm_protocol::{ItemId, ItemKind, Version};
use serde_json::json;

/// The middle column between the two sides: what happened to the row.
const GUTTER: f32 = 30.;

/// The widest the two sides grow together, about a third of a 16:9
/// screen, centred: on a wide window the halves
/// stay near each other, so the eye goes across a row without a long way
/// between.
const MAX_WIDTH: f32 = 640.;

/// The widest two scripts compared grow: a line of code is longer than a
/// feature's row.
const SCRIPT_WIDTH: f32 = 960.;

/// The compare of `from` (left) with `to` (right).
pub fn compare(
    state_entity: &Entity<AppState>,
    state: &AppState,
    item: ItemId,
    from: &Version,
    to: &Version,
    detailed: bool,
) -> Div {
    let t = &state.theme;
    let kind = state.pdm.summary(item).map_or(ItemKind::Part, |s| s.kind);
    let diff = state
        .pdm
        .view
        .compare
        .as_ref()
        .and_then(|c| c.diff.as_ref())
        .filter(|d| d.0 == (from.id, to.id))
        .map(|d| d.1.clone());
    // an algorithmic part's: its scripts, line by line
    let algo = from.manifest.algo.is_some() && to.manifest.algo.is_some();
    let script = state.pdm.compared.scripts.get(&(from.id, to.id)).cloned();
    let mut body = div()
        .w_full()
        .max_w(px(if algo { SCRIPT_WIDTH } else { MAX_WIDTH }))
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(16.));
    body = body.child(heads(state, item, kind, from, to));
    match (&diff, &script) {
        (_, Some(d)) if algo => body = body.child(script_section(t, d, from, to)),
        (_, None) if algo => body = body.child(reading(state, item, from, to)),
        (Some(d), _) => {
            body = body.child(features(t, d, kind, detailed, from, to));
            let bodies: Vec<&Pair> = d.bodies.iter().filter(|p| detailed || p.differs).collect();
            if !bodies.is_empty() {
                body = body.child(section(t, words::BODIES.text(), pair_rows(t, &bodies)));
            }
            let vars: Vec<&Pair> = d
                .variables
                .iter()
                .filter(|p| detailed || p.differs)
                .collect();
            if !vars.is_empty() {
                body = body.child(section(t, words::VARIABLES.text(), pair_rows(t, &vars)));
            }
        }
        (None, _) => body = body.child(reading(state, item, from, to)),
    }
    let props = manifest_pairs(&from.manifest, &to.manifest, state.units_of_item(item));
    let props: Vec<&Pair> = props.iter().filter(|p| detailed || p.differs).collect();
    if !props.is_empty() {
        body = body.child(section(t, words::PROPERTIES.text(), pair_rows(t, &props)));
    }
    let (pane, scroll) = crate::controls::scroll_y("pdm-compare");
    let pane = pane.flex_1().min_h_0().p(px(20.)).child(body);
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(toolbar(
            state_entity,
            state,
            diff.as_deref().filter(|_| !algo),
            script.as_deref().filter(|_| algo),
            detailed,
        ))
        .child(crate::controls::with_thumb(pane, scroll, true, t))
}

/// Which two, Simple or Detailed, and what changed in a few words.
fn toolbar(
    state_entity: &Entity<AppState>,
    state: &AppState,
    diff: Option<&Diff>,
    script: Option<&ScriptDiff>,
    detailed: bool,
) -> Div {
    let t = &state.theme;
    let Some((item, from, to)) = state.pdm_compared() else {
        return div();
    };
    let d = state.pdm.details.get(&item);
    let name = |v| {
        d.and_then(|d| d.version(v))
            .map(version_name)
            .unwrap_or_default()
    };
    let st = state_entity.clone();
    let mode = crate::controls::segmented(
        "pdm-compare-mode",
        t,
        crate::controls::Tone::Subtle,
        vec![
            crate::controls::Segment::new(false, words::SIMPLE.text()),
            crate::controls::Segment::new(true, words::DETAILED.text()),
        ],
        Some(&detailed),
        move |d, _, cx| {
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.ui",
                    json!({ "what": "compare_view", "value": if d { "detailed" } else { "simple" } }),
                );
                cx.notify();
            })
        },
    );
    // two scripts: the lines added and removed
    let lines = script.map(|d| {
        let mut s = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted));
        for (n, col) in [(d.added, t.pdm.added), (d.removed, t.pdm.removed)] {
            if n > 0 {
                s = s.child(div().size(px(7.)).rounded_full().bg(c(col)));
            }
        }
        s.child(d.words())
    });
    let summary = diff.map(|d| {
        let (a, ch, r) = d.counts();
        let mut s = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted));
        let assembly = state
            .pdm
            .summary(item)
            .is_some_and(|s| s.kind == ItemKind::Assembly);
        if a + ch + r == 0 && !assembly {
            s = s.child(words::NO_FEATURE_CHANGED.text());
        }
        for (n, word, col) in [
            (a, "added", t.pdm.added),
            (ch, "changed", t.pdm.changed),
            (r, "removed", t.pdm.removed),
        ] {
            if n > 0 {
                s = s.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .child(div().size(px(7.)).rounded_full().bg(c(col)))
                        .child(format!("{n} {word}")),
                );
            }
        }
        s
    });
    // the one compared with is the release before the newer one's (the
    // one picked in the Releases view, else its newest): said so
    let release_before = d.and_then(|d| {
        let newer = d.version(to)?;
        let picked = state
            .pdm
            .view
            .release
            .filter(|r| newer.revisions.iter().any(|x| x.release == *r));
        let rel = picked.or_else(|| crate::pdm_releases::newest(newer).map(|r| r.release))?;
        crate::pdm_releases::before(&d.versions, rel).map(|b| b.version.id)
    });
    let caption = (release_before == Some(from)).then(|| {
        div()
            .flex_none()
            .text_size(px(11.))
            .text_color(c(t.ui.text_muted))
            .child(words::THE_RELEASE_BEFORE.text())
    });
    let swap = {
        let st = state_entity.clone();
        let theme = t.clone();
        div()
            .id("pdm-compare-swap")
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(5.))
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(c(t.ui.text_muted))
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child("→")
            .tooltip(move |_, cx| {
                crate::kit::Tooltip::view(words::SWAP_THEM.text(), None, &theme, cx)
            })
            .on_click(move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("pdm.ui", json!({ "what": "compare_swap" }));
                    cx.notify();
                })
            })
    };
    div()
        .flex_none()
        .h(px(52.))
        .px(px(16.))
        .flex()
        .items_center()
        .gap(px(10.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .child(ic("compare", 15., t.ui.text_muted))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::COMPARE.text()),
        )
        .child(dropdown(
            state_entity,
            t,
            "pdm-compare-from",
            name(from),
            "compare_from",
        ))
        .children(caption)
        .child(swap)
        .child(dropdown(
            state_entity,
            t,
            "pdm-compare-to",
            name(to),
            "compare_to",
        ))
        .children(summary)
        .children(lines)
        .child(div().flex_1())
        .children((script.is_none()).then_some(mode))
        .child(btn(
            state_entity,
            t,
            "pdm-compare-open",
            words::OPEN_BOTH.text(),
            Some("open"),
            Btn::Outline,
            "pdm.compare_versions",
            json!({ "item": item, "versions": [from, to], "open": true }),
        ))
        .child(btn(
            state_entity,
            t,
            "pdm-compare-done",
            words::DONE.text(),
            None,
            Btn::Quiet,
            "pdm.ui",
            json!({ "what": "compare_close" }),
        ))
}

/// Each version over its side: its picture, name, message, who and when.
fn heads(state: &AppState, item: ItemId, kind: ItemKind, from: &Version, to: &Version) -> Div {
    let t = &state.theme;
    let head = |v: &Version| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(12.))
            .p(px(10.))
            .rounded(crate::kit::radius(8.))
            .border_1()
            .border_color(c(t.ui.border))
            .child(
                div()
                    .size(px(56.))
                    .flex_none()
                    .rounded(crate::kit::radius(6.))
                    .overflow_hidden()
                    .bg(c(t.ui.bg_base))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(crate::pdm_marks::version_picture(
                        state, item, v.id, kind, 54.,
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    // its number and, released, its newest release's tag
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(format!("v{}", v.number))
                            .children(
                                crate::pdm_releases::newest(v)
                                    .map(|r| crate::pdm_marks::revision_pill(t, r, 11.)),
                            ),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text))
                            .child(if v.message.is_empty() {
                                words::NO_MESSAGE.text().to_owned()
                            } else {
                                v.message.clone()
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_muted))
                            .child(
                                cad_words::app::clauses(
                                    &v.created_by.name,
                                    &crate::pdm_time::date(v.created_at),
                                )
                                .to_string(),
                            ),
                    ),
            )
    };
    div()
        .flex()
        .items_stretch()
        .child(head(from))
        .child(div().w(px(GUTTER)).flex_none())
        .child(head(to))
}

/// Not read yet, or not readable: what each side is waiting for.
fn reading(state: &AppState, item: ItemId, from: &Version, to: &Version) -> AnyElement {
    let t = &state.theme;
    let kind = state.pdm.summary(item).map(|s| s.kind);
    let side = |v: &Version| {
        let (icon, text): (AnyElement, String) = match state.pdm.compared.versions.get(&v.id) {
            Some(Described::Failed(e)) => (
                ic("warn", 13., t.ui.warning).into_any_element(),
                words::v_number_could_not_be_read(e.clone(), &v.number).to_string(),
            ),
            Some(Described::NotAPart) => (
                ic("info", 13., t.ui.text_muted).into_any_element(),
                words::CHANGES_TO_A_DRAWING_ARE_NOT_LISTED.text().into(),
            ),
            Some(Described::Read(_) | Described::Script(_)) => (
                ic("check", 13., t.ui.text_faint).into_any_element(),
                words::v_number_read(&v.number).to_string(),
            ),
            _ => (
                crate::kit::spinner(
                    gpui::SharedString::from(format!("pdm-compare-reading-{}", v.id.0)),
                    13.,
                    t.ui.text_muted,
                ),
                words::reading_v_number(&v.number).to_string(),
            ),
        };
        div()
            .flex_1()
            .min_w_0()
            .h(px(40.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.bg_base))
            .text_size(px(12.))
            .text_color(c(t.ui.text_muted))
            .child(icon)
            .child(text)
    };
    if kind == Some(ItemKind::Drawing) {
        return div()
            .text_size(px(12.))
            .text_color(c(t.ui.text_muted))
            .child(words::CHANGES_TO_A_DRAWING_ARE_NOT_LISTED.text())
            .into_any_element();
    }
    div()
        .flex()
        .child(side(from))
        .child(div().w(px(GUTTER)).flex_none())
        .child(side(to))
        .into_any_element()
}

/// Two scripts' lines added and removed, in hunks with the lines round
/// them, each under its caption.
fn script_section(t: &Theme, d: &ScriptDiff, from: &Version, to: &Version) -> Div {
    let mut list = div().flex().flex_col().gap(px(10.));
    if d.hunks.is_empty() {
        list = list.child(
            div()
                .h(px(40.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(6.))
                .bg(c(t.ui.bg_base))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::the_script_is_the_same_in(&from.number, &to.number).to_string()),
        );
    }
    for h in &d.hunks {
        list = list.child(hunk(t, h));
    }
    section(t, words::SCRIPT.text(), list)
}

/// A hunk: its caption, then its lines, each with its number, + or −, and
/// its text in the editor's colours on the colour of what happened to it.
fn hunk(t: &Theme, h: &Hunk) -> Div {
    let mut lines = div()
        .flex()
        .flex_col()
        .py(px(4.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .font_family(crate::assets::MONO)
        .text_size(px(12.))
        .line_height(px(20.));
    for l in &h.lines {
        let (ground, mark, mark_col) = match l.mark {
            Mark::Same => (None, " ", t.code.line_number),
            Mark::Added => (Some(t.pdm.added.with_alpha(0.13)), "+", t.pdm.added),
            Mark::Removed => (Some(t.pdm.removed.with_alpha(0.13)), "−", t.pdm.removed),
        };
        let text = StyledText::new(l.text.clone()).with_highlights(l.styles.clone());
        let mut row = div()
            .flex()
            .items_center()
            .h(px(20.))
            .text_color(c(t.code.text))
            .child(
                div()
                    .w(px(44.))
                    .flex_none()
                    .pr(px(8.))
                    .flex()
                    .justify_end()
                    .text_color(c(t.code.line_number))
                    .child(l.number.to_string()),
            )
            .child(
                div()
                    .w(px(16.))
                    .flex_none()
                    .text_color(c(mark_col))
                    .child(mark),
            )
            .child(div().flex_1().min_w_0().pr(px(8.)).truncate().child(text));
        if let Some(g) = ground {
            row = row.bg(c(g));
        }
        lines = lines.child(row);
    }
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(hunk_words(h)),
        )
        .child(lines)
}

fn section(t: &Theme, title: &str, body: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(crate::pdm_marks::heading(t, title))
        .child(body)
}

/// The features: those that differ (Simple), or all of them (Detailed),
/// each beside itself as it was; an assembly's components and patterns, then
/// its mates.
fn features(
    t: &Theme,
    d: &Diff,
    kind: ItemKind,
    detailed: bool,
    from: &Version,
    to: &Version,
) -> Div {
    let shown: Vec<&FeatureRow> = d
        .features
        .iter()
        .filter(|r| detailed || r.change != Change::Same)
        .collect();
    if kind == ItemKind::Assembly && !shown.is_empty() {
        let mate = |r: &&FeatureRow| {
            let f = r.after.as_ref().or(r.before.as_ref());
            f.is_some_and(|f| matches!(f.kind, Is::Mate(_)))
        };
        let (mates, components): (Vec<_>, Vec<_>) = shown.into_iter().partition(mate);
        let mut out = div().flex().flex_col().gap(px(16.));
        for (title, rows) in [(words::COMPONENTS, components), (words::MATES, mates)] {
            if !rows.is_empty() {
                let rows = feature_rows(t, &rows, detailed, from, to);
                out = out.child(section(t, title.text(), rows));
            }
        }
        return out;
    }
    let mut list = feature_rows(t, &shown, detailed, from, to);
    if shown.is_empty() {
        list = list.child(
            div()
                .h(px(40.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(6.))
                .bg(c(t.ui.bg_base))
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(if kind == ItemKind::Assembly {
                    words::no_component_or_mate_changed(&from.number, &to.number).to_string()
                } else {
                    words::no_feature_changed_between_v_number(&from.number, &to.number).to_string()
                }),
        );
    }
    let title = match kind {
        ItemKind::Assembly => words::COMPONENTS,
        _ => words::FEATURES,
    };
    section(t, title.text(), list)
}

fn feature_rows(
    t: &Theme,
    rows: &[&FeatureRow],
    detailed: bool,
    from: &Version,
    to: &Version,
) -> Div {
    let mut list = div().flex().flex_col().gap(px(4.));
    for r in rows {
        list = list.child(feature_row(t, r, detailed, from, to));
        if detailed && r.change != Change::Same {
            list = list.child(feature_detail(t, r, from, to));
        }
    }
    list
}

/// A diff's features added, changed, removed or moved, a row each (its
/// mark, its name, what changed), and with `bodies` its bodies added,
/// changed and removed after them (a Freeform part's changes are its
/// bodies'), `shown` at most and how many more: the Release dialog's list
/// and the Commit dialog's for saved work. `None` where there is no row.
pub(crate) fn feature_change_rows(
    t: &Theme,
    d: &Diff,
    shown: usize,
    bodies: bool,
) -> Option<AnyElement> {
    let mut rows: Vec<(Change, String, String)> = d
        .features
        .iter()
        .filter(|r| r.change != Change::Same || r.moved.is_some())
        .map(|r| {
            let label = r
                .after
                .as_ref()
                .or(r.before.as_ref())
                .map(|f| f.label.clone())
                .unwrap_or_default();
            let what = match r.change {
                Change::Added => words::ADDED.text().to_owned(),
                Change::Removed => words::REMOVED.text().to_owned(),
                _ => r.what(),
            };
            (r.change, label, what)
        })
        .collect();
    if bodies {
        for b in d.kept_bodies.iter().filter(|b| b.differs) {
            let (change, what) = match (&b.before, &b.after) {
                (None, _) => (Change::Added, words::ADDED.text().to_owned()),
                (_, None) => (Change::Removed, words::REMOVED.text().to_owned()),
                _ => (Change::Changed, words::CHANGED.text().to_owned()),
            };
            rows.push((change, b.label.clone(), what));
        }
    }
    if rows.is_empty() {
        return None;
    }
    let mut list = div().flex().flex_col();
    for (change, label, what) in rows.iter().take(shown).cloned() {
        let (col, icon) = change_mark(t, change).unwrap_or((t.pdm.changed, "pencil"));
        list = list.child(
            div()
                .min_h(px(24.))
                .flex()
                .items_center()
                .gap(px(8.))
                .border_t_1()
                .border_color(c(t.ui.border))
                .text_size(px(11.5))
                .child(ic(icon, 11., col))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text))
                        .child(label),
                )
                .child(
                    div()
                        .flex_none()
                        .max_w(px(150.))
                        .truncate()
                        .text_color(c(t.ui.text_muted))
                        .child(what),
                ),
        );
    }
    if rows.len() > shown {
        list = list.child(
            div()
                .pt(px(4.))
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(words::and_shown_more(&(rows.len() - shown)).to_string()),
        );
    }
    Some(list.into_any_element())
}

/// A row's icon, as its tree has it.
fn row_icon(is: &Is) -> &'static str {
    match is {
        Is::Feature(kind) => crate::feature_tree::feature_icon(kind),
        Is::Component { assembly: true, .. } => "start-assembly",
        Is::Component {
            algorithmic: true, ..
        } => "algo-part",
        Is::Component { .. } => "part",
        Is::Pattern { circular: true } => "component-circular-pattern",
        Is::Pattern { .. } => "component-linear-pattern",
        Is::Mate(kind) => crate::assembly_edit::mate_icon(*kind),
    }
}

/// The colour and mark of a change.
pub(crate) fn change_mark(t: &Theme, ch: Change) -> Option<(Rgba, &'static str)> {
    match ch {
        Change::Added => Some((t.pdm.added, "plus")),
        Change::Removed => Some((t.pdm.removed, "minus")),
        Change::Changed => Some((t.pdm.changed, "pencil")),
        Change::Same => None,
    }
}

fn feature_row(t: &Theme, r: &FeatureRow, detailed: bool, from: &Version, to: &Version) -> Div {
    let mark = change_mark(t, r.change);
    // an absorbed sketch sits in under its feature, as in the tree
    let inset = if r
        .after
        .as_ref()
        .or(r.before.as_ref())
        .is_some_and(|f| f.parent.is_some())
    {
        28.
    } else {
        10.
    };
    let cell = |f: Option<&crate::pdm_diff::FeatureDesc>,
                tint: Option<Rgba>,
                words: String,
                empty: String| {
        let mut el = div()
            .flex_1()
            .min_w_0()
            .h(px(30.))
            .pl(px(inset))
            .pr(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(crate::kit::radius(6.))
            .text_size(px(12.5));
        match f {
            Some(f) => {
                let strong = r.change != Change::Same;
                el = el
                    .bg(c(match tint {
                        Some(col) => col.with_alpha(0.12),
                        None => t.ui.bg_base,
                    }))
                    .child(ic(
                        row_icon(&f.kind),
                        13.,
                        if strong {
                            t.ui.text_muted
                        } else {
                            t.ui.text_faint
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(c(if strong { t.ui.text } else { t.ui.text_muted }))
                            .when_struck(f.suppressed)
                            .child(f.label.clone()),
                    );
                if !words.is_empty() {
                    el = el.child(
                        div()
                            .flex_none()
                            .max_w(px(220.))
                            .truncate()
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_muted))
                            .child(words),
                    );
                }
            }
            None => {
                el = el
                    .border_1()
                    .border_color(c(t.ui.border))
                    .text_size(px(11.5))
                    .italic()
                    .text_color(c(t.ui.text_faint))
                    .child(empty)
            }
        }
        el
    };
    let (left_tint, right_tint) = match r.change {
        Change::Removed => (mark.map(|m| m.0), None),
        Change::Added | Change::Changed => (None, mark.map(|m| m.0)),
        Change::Same => (None, None),
    };
    // Simple says what changed beside the newer; Detailed shows it below
    let words = if detailed || r.change != Change::Changed {
        String::new()
    } else {
        r.what()
    };
    div()
        .flex()
        .items_center()
        .opacity(if r.change == Change::Same { 0.75 } else { 1.0 })
        .child(cell(
            r.before.as_ref(),
            left_tint,
            String::new(),
            words::not_in_v_number(&from.number).to_string(),
        ))
        .child(
            div()
                .w(px(GUTTER))
                .flex_none()
                .flex()
                .justify_center()
                // moved: which way, in the change's colour (its other
                // changes are in its words, or below it)
                .children(match (r.moved, mark) {
                    (Some(m), Some((col, _))) => Some(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(col))
                            .child(match m {
                                Moved::Up => "↑",
                                Moved::Down => "↓",
                            })
                            .into_any_element(),
                    ),
                    (None, Some((col, icon))) => Some(ic(icon, 12., col).into_any_element()),
                    (_, None) => None,
                }),
        )
        .child(cell(
            r.after.as_ref(),
            right_tint,
            words,
            words::removed_in_v_number(&to.number).to_string(),
        ))
}

/// Under a feature that differs (Detailed): its settings on each side,
/// then its sketch drawn as it was and as it is, its dimensions, its
/// relations.
fn feature_detail(t: &Theme, r: &FeatureRow, from: &Version, to: &Version) -> Div {
    // a feature on one side only: the other side stays empty
    let sides = Sides {
        before: r.before.is_some(),
        after: r.after.is_some(),
    };
    let mut d = div().flex().flex_col().gap(px(8.)).pt(px(4.)).pb(px(12.));
    let settings: Vec<&Pair> = r.settings.iter().collect();
    if let (Some(a), Some(b)) = (&r.before, &r.after)
        && a.label != b.label
    {
        d = d.child(pair_rows_on(
            t,
            &[&Pair {
                label: words::NAME.text().into(),
                before: Some(a.label.clone()),
                after: Some(b.label.clone()),
                differs: true,
            }],
            sides,
        ));
    }
    if let (Some(a), Some(b)) = (&r.before, &r.after)
        && a.suppressed != b.suppressed
    {
        let said = |on| Some(crate::pdm_merge_rows::on_off(on));
        d = d.child(pair_rows_on(
            t,
            &[&Pair {
                label: words::SUPPRESSED.text().into(),
                before: said(a.suppressed),
                after: said(b.suppressed),
                differs: true,
            }],
            sides,
        ));
    }
    if !settings.is_empty() {
        d = d.child(pair_rows_on(t, &settings, sides));
    }
    if let Some(sk) = &r.sketch {
        d = d.child(sketch_pictures(t, sk, r.change, from, to));
        let dims: Vec<&Pair> = sk.dimensions.iter().collect();
        if !dims.is_empty() {
            d = d.child(pair_rows_on(t, &dims, sides));
        }
        let rels: Vec<_> = sk
            .relations
            .iter()
            .filter(|x| x.before != x.after)
            .collect();
        if !rels.is_empty() {
            let mut chips = div().flex().flex_wrap().gap(px(6.));
            for x in rels {
                let col = if x.after > x.before {
                    t.pdm.added
                } else {
                    t.pdm.removed
                };
                chips = chips.child(
                    div()
                        .h(px(22.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .rounded(crate::kit::radius(5.))
                        .bg(c(col.with_alpha(0.12)))
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text))
                        .child(ic(
                            crate::sketch_edit::relation_icon(x.kind),
                            12.,
                            t.ui.text_muted,
                        ))
                        .child(crate::sketch_edit::relation_title(x.kind))
                        .child(
                            div()
                                .text_color(c(t.ui.text_muted))
                                .child(format!("{} → {}", x.before, x.after)),
                        ),
                );
            }
            d = d.child(chips);
        }
    }
    if r.settings.is_empty() && r.sketch.is_none() && r.before.is_some() && r.after.is_some() {
        d = d.child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint))
                .child(r.what()),
        );
    }
    d
}

/// Which sides a feature is on.
#[derive(Clone, Copy)]
struct Sides {
    before: bool,
    after: bool,
}

/// Rows of values, each side's beside it: the label and the value as it
/// was on the left, as it is on the right, what differs marked.
fn pair_rows(t: &Theme, pairs: &[&Pair]) -> Div {
    pair_rows_on(
        t,
        pairs,
        Sides {
            before: true,
            after: true,
        },
    )
}

/// The same for a feature on `sides`: a side it is not on stays empty,
/// and nothing is marked, since all of it is new (or gone).
fn pair_rows_on(t: &Theme, pairs: &[&Pair], sides: Sides) -> Div {
    let both = sides.before && sides.after;
    let mut rows = div().flex().flex_col();
    for p in pairs {
        let side = |v: &Option<String>, strong: bool, tint: Option<Rgba>| {
            let mut el = div()
                .flex_1()
                .min_w_0()
                .min_h(px(24.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(crate::kit::radius(4.))
                .text_size(px(12.))
                .child(
                    div()
                        .w(px(120.))
                        .flex_none()
                        .truncate()
                        .text_color(c(t.ui.text_faint))
                        .child(p.label.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(if strong {
                            t.ui.text_strong
                        } else {
                            t.ui.text_muted
                        }))
                        .child(v.clone().unwrap_or_else(|| "—".into())),
                );
            if let Some(col) = tint {
                el = el.bg(c(col.with_alpha(0.10)));
            }
            el
        };
        let (mark, tint) = match (&p.before, &p.after, p.differs) {
            _ if !both => (None, None),
            (_, _, false) => (None, None),
            (None, Some(_), true) => (Some((t.pdm.added, "plus")), Some(t.pdm.added)),
            (Some(_), None, true) => (Some((t.pdm.removed, "minus")), Some(t.pdm.removed)),
            _ => (Some((t.pdm.changed, "pencil")), Some(t.pdm.changed)),
        };
        let removed = p.after.is_none() && p.differs;
        rows = rows.child(
            div()
                .flex()
                .items_center()
                .child(if sides.before {
                    side(&p.before, false, if removed { tint } else { None })
                } else {
                    div().flex_1().min_w_0().px(px(10.))
                })
                .child(
                    div()
                        .w(px(GUTTER))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .children(mark.map(|(col, icon)| ic(icon, 10., col))),
                )
                .child(if sides.after {
                    side(
                        &p.after,
                        p.differs && both,
                        if removed { None } else { tint },
                    )
                } else {
                    div().flex_1().min_w_0().px(px(10.))
                }),
        );
    }
    rows
}

/// A sketch as it was and as it is, at one scale: curves gone in the
/// removed colour on the left, new ones in the added colour on the
/// right, the right showing where the gone ones were, faint.
fn sketch_pictures(
    t: &Theme,
    sk: &SketchDiff,
    change: Change,
    from: &Version,
    to: &Version,
) -> Div {
    let before: Vec<&Curve> = sk.before.iter().collect();
    let after: Vec<&Curve> = sk.after.iter().collect();
    // one frame for both, so the same curve sits in the same place
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for cv in before.iter().chain(after.iter()) {
        for p in crate::viewport_scene::polyline(&cv.geometry, 1e9) {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
    }
    if lo[0] > hi[0] {
        lo = [-1.0, -1.0];
        hi = [1.0, 1.0];
    }
    let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-6);
    let upp = extent / 300.0;
    let kept = t.ui.text_muted;
    let strokes = |cs: &[&Curve], ghosts: &[&Curve]| -> Vec<Stroke> {
        let mut out: Vec<Stroke> = ghosts
            .iter()
            .filter(|cv| cv.change == Change::Removed)
            .map(|cv| Stroke {
                points: crate::viewport_scene::polyline(&cv.geometry, upp),
                color: t.pdm.removed.with_alpha(0.35),
                width: 1.2,
                dashed: true,
                dot: matches!(cv.geometry, Geometry::Point { .. }),
            })
            .collect();
        for cv in cs {
            let (color, width) = match cv.change {
                Change::Added => (t.pdm.added, 2.0),
                Change::Removed => (t.pdm.removed, 2.0),
                _ => (kept, 1.3),
            };
            out.push(Stroke {
                points: crate::viewport_scene::polyline(&cv.geometry, upp),
                color: if cv.construction && cv.change == Change::Same {
                    t.ui.text_faint
                } else {
                    color
                },
                width,
                dashed: cv.construction,
                dot: matches!(cv.geometry, Geometry::Point { .. }),
            });
        }
        out
    };
    let frame = (lo, hi);
    let picture = |strokes: Vec<Stroke>, empty: bool, words: String| {
        let mut well = div()
            .flex_1()
            .min_w_0()
            .h(px(180.))
            .relative()
            .rounded(crate::kit::radius(6.))
            .border_1()
            .border_color(c(t.ui.border))
            .bg(c(t.ui.bg_base))
            .overflow_hidden();
        if empty {
            well = well
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.5))
                .italic()
                .text_color(c(t.ui.text_faint))
                .child(words);
        } else {
            well = well.child(paint(strokes, frame).absolute().inset_0().size_full());
        }
        well
    };
    div()
        .flex()
        .child(picture(
            strokes(&before, &[]),
            change == Change::Added,
            words::not_in_v_number(&from.number).to_string(),
        ))
        .child(div().w(px(GUTTER)).flex_none())
        .child(picture(
            strokes(&after, &before),
            change == Change::Removed,
            words::removed_in_v_number(&to.number).to_string(),
        ))
}

/// One curve to draw, sketch coordinates.
struct Stroke {
    points: Vec<[f64; 2]>,
    color: Rgba,
    width: f32,
    dashed: bool,
    dot: bool,
}

/// The strokes fitted into the canvas, `frame` (low and high corners)
/// in the middle, y up.
fn paint(strokes: Vec<Stroke>, frame: ([f64; 2], [f64; 2])) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (lo, hi) = frame;
            let pad = 14.0_f64;
            let w = f64::from(f32::from(b.size.width));
            let h = f64::from(f32::from(b.size.height));
            let (bw, bh) = ((hi[0] - lo[0]).max(1e-9), (hi[1] - lo[1]).max(1e-9));
            let s = ((w - 2.0 * pad) / bw).min((h - 2.0 * pad) / bh).max(1e-9);
            let ox = f64::from(f32::from(b.origin.x)) + (w - bw * s) / 2.0;
            let oy = f64::from(f32::from(b.origin.y)) + (h + bh * s) / 2.0;
            let at = |p: [f64; 2]| {
                point(
                    px((ox + (p[0] - lo[0]) * s) as f32),
                    px((oy - (p[1] - lo[1]) * s) as f32),
                )
            };
            for st in &strokes {
                let mut pb = PathBuilder::stroke(px(st.width));
                if st.dashed {
                    pb = pb.dash_array(&[px(4.), px(3.)]);
                }
                if st.dot {
                    // a point: a small ring where it is
                    let Some(&p) = st.points.first() else {
                        continue;
                    };
                    let r = 2.5 / s;
                    let ring: Vec<[f64; 2]> = (0..=12)
                        .map(|i| {
                            let a = std::f64::consts::TAU * f64::from(i) / 12.0;
                            [p[0] + r * a.cos(), p[1] + r * a.sin()]
                        })
                        .collect();
                    pb.move_to(at(ring[0]));
                    for q in &ring[1..] {
                        pb.line_to(at(*q));
                    }
                } else {
                    let Some((first, rest)) = st.points.split_first() else {
                        continue;
                    };
                    pb.move_to(at(*first));
                    for q in rest {
                        pb.line_to(at(*q));
                    }
                }
                if let Ok(path) = pb.build() {
                    window.paint_path(path, c(st.color));
                }
            }
        },
    )
}

/// Struck through when suppressed.
trait Struck {
    fn when_struck(self, on: bool) -> Self;
}

impl Struck for Div {
    fn when_struck(self, on: bool) -> Self {
        if on { self.line_through() } else { self }
    }
}
