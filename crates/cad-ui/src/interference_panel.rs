//! Interference Analysis' panel: what is compared, how far
//! it is, and a row for each two that overlap, touch or come near. State and
//! commands: `interference.rs`; the card it is drawn in: `evaluate_panels.rs`.

use crate::app_state::{AppState, OpenDocument};
use crate::assets::MONO;
use crate::evaluate_panels::{group, note, row_cross, rule_field, stop, table_button};
use crate::interference::{Found, Interference, only_label};
use crate::kit::c;
use crate::part_state::PartField;
use crate::pick_box::{PickEntry, pick_box};
use crate::targets::Named as _;
use cad_core::units::Quantity;
use cad_theme::Theme;
use cad_words::ui::interference_panel as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Div, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::{Value, json};

/// A row's height, the same for each: only those in view are built, a list of
/// hundreds costing a screen a frame (`controls::rows_in_view`).
fn pitch(problem: bool) -> f32 {
    crate::kit::dense_f(if problem { 40. } else { 25. })
}

/// The panel's body.
pub(crate) fn body(state_entity: &Entity<AppState>, t: &Theme, d: &OpenDocument) -> Div {
    let i = &d.evaluate.interference;
    let assembly = d.state.assembly.is_some();
    let mut out = div()
        .flex()
        .flex_col()
        .child(compared(state_entity, t, d, i, assembly));
    if let Some(bar) = run_row(state_entity, t, i, assembly) {
        out = out.child(bar);
    }
    if let Some(why) = &i.error {
        out = out.child(group(t, words::NOT_COMPARED.text()).child(note(
            t,
            crate::kit::Said::said(why),
            true,
        )));
    }
    if let Some((pair, why)) = &i.undrawn
        && i.chosen.as_ref() == Some(pair)
    {
        out = out.child(group(t, words::THE_OVERLAP_IS_NOT_DRAWN.text()).child(note(
            t,
            crate::kit::Said::said(why),
            true,
        )));
    }
    // the list, faint where it is of the model as it was
    let overlaps = i.found.iter().filter(|f| f.overlap.is_some()).count();
    let near = i
        .found
        .iter()
        .filter(|f| f.overlap.is_none() && f.distance.is_some())
        .count();
    let failed = i.found.len() - overlaps - near;
    let whole = !i.running && !i.stopped && i.error.is_none();
    // where the list starts in the pane, about: a screen more either side is
    // built than shows
    let mut top = crate::kit::dense_f(100. + 30. * i.only.len().min(8) as f32);
    if overlaps > 0 || (i.running && i.pairs > 0) {
        let title = match i.running {
            true => words::n_interferences_so_far(overlaps),
            false => words::n_interferences(overlaps),
        }
        .to_string();
        out = out.child(rows(state_entity, t, d, title, 0..overlaps, &mut top));
    } else if whole && !i.stale {
        out = out.child(
            div()
                .px(crate::kit::dense(12.))
                .py(crate::kit::dense(8.))
                .border_t_1()
                .border_color(c(t.ui.border))
                .text_color(c(match i.compared {
                    0 | 1 => t.ui.text_muted,
                    _ => t.ui.success,
                }))
                .child(match (i.compared, assembly) {
                    (0 | 1, true) => words::NOTHING_TO_COMPARE_THERE_ARE_FEWER.text(),
                    (0 | 1, false) => words::NOTHING_TO_COMPARE_THERE_ARE_FEWER_2.text(),
                    _ => words::NO_INTERFERENCES.text(),
                }),
        );
    }
    if near > 0 {
        let within = i
            .near
            .map(|n| d.units.show(n, Quantity::Length))
            .unwrap_or_default();
        let title = match i.near {
            Some(n) if n > 0.0 => words::near_within_within(&near, within).to_string(),
            _ => words::near_touching(&near).to_string(),
        };
        out = out.child(rows(
            state_entity,
            t,
            d,
            title,
            overlaps..overlaps + near,
            &mut top,
        ));
    }
    if failed > 0 {
        let title = words::n_pairs_not_compared(failed).to_string();
        out = out.child(rows(
            state_entity,
            t,
            d,
            title,
            overlaps + near..i.found.len(),
            &mut top,
        ));
    }
    match foot(i, assembly, whole) {
        lines if lines.is_empty() => out,
        lines => out.child(
            div()
                .flex()
                .flex_col()
                .gap(crate::kit::dense(3.))
                .px(crate::kit::dense(12.))
                .pt(crate::kit::dense(8.))
                .border_t_1()
                .border_color(c(t.ui.border))
                .text_size(px(11.))
                .line_height(px(15.))
                .text_color(c(t.ui.text_muted))
                .children(lines.into_iter().map(|l| div().min_w_0().child(l))),
        ),
    }
}

/// What goes in: the bodies or components compared, and how near counts.
fn compared(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    i: &Interference,
    assembly: bool,
) -> Div {
    let mut picks = pick_box("interference-only")
        .active(true)
        .whole(
            if assembly { "part" } else { "solid" },
            if assembly {
                words::EVERY_COMPONENT.text()
            } else {
                words::EVERY_SOLID_BODY.text()
            },
        )
        .entries(i.only.len(), |k| {
            let who = i.only[k].clone();
            PickEntry::new("interference-pick", k, only_label(d, &who))
                .remove_cmd("evaluate.interference_pick", json!({ "who": who.as_str() }))
                .on_hover(move |on, s| {
                    let Some(d) = s.active_mut() else {
                        return false;
                    };
                    let want = on.then(|| who.clone());
                    let hover = &mut d.evaluate.interference.hover;
                    let changed = *hover != want;
                    *hover = want;
                    changed
                })
        });
    if i.only.len() == 1 {
        picks = picks.note(crate::pick_box::muted_row(
            t,
            None,
            if assembly {
                words::COMPARED_WITH_EVERY_OTHER_COMPONENT.text()
            } else {
                words::COMPARED_WITH_EVERY_OTHER_SOLID_BODY.text()
            },
        ));
    }
    let shown = i.near.map_or_else(
        || "off".to_owned(),
        |n| d.units.number(n, Quantity::Length).to_string(),
    );
    let unit = match i.near {
        Some(_) => d.units.suffix(Quantity::Length),
        None => String::new(),
    };
    let field = div()
        .flex_none()
        .w(crate::kit::dense(84.))
        .flex()
        .child(rule_field(
            state_entity,
            t,
            d,
            "interference-near".into(),
            PartField::InterferenceNear,
            shown,
            unit,
            "evaluate.interference_near",
            Value::Null,
        ));
    let mut near = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(4.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(t.ui.text))
                .child(words::ALSO_THOSE_WITHIN.text()),
        )
        .child(field);
    if i.near.is_some() {
        near = near.child(row_cross(
            state_entity,
            t,
            "interference-near-clear".into(),
            "evaluate.interference_near_clear",
            Value::Null,
        ));
    }
    group(
        t,
        if assembly {
            words::COMPONENTS.text()
        } else {
            words::BODIES.text()
        },
    )
    .child(picks.render(state_entity, t))
    .child(near)
}

/// How far it is, with Stop; or that the list is not of the model as it is,
/// with Run Again.
fn run_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    i: &Interference,
    assembly: bool,
) -> Option<Div> {
    let row = || {
        div()
            .px(crate::kit::dense(12.))
            .py(crate::kit::dense(8.))
            .border_t_1()
            .border_color(c(t.ui.border))
            .flex()
            .flex_col()
            .gap(crate::kit::dense(6.))
    };
    let line = |said: String, color, button: gpui::AnyElement| {
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .child(div().flex_1().min_w_0().text_color(c(color)).child(said))
            .child(button)
    };
    let again = || {
        table_button(
            state_entity,
            t,
            "interference-run".into(),
            words::RUN_AGAIN.text().into(),
            ("evaluate.interference_run", Value::Null),
            words::COMPARE_THEM_AS_THEY_ARE_NOW.text().into(),
            None,
        )
        .into_any_element()
    };
    if i.running {
        let said = match i.pairs {
            0 => words::COMPARING.text().to_owned(),
            n => words::done_of_pairs(&i.done, n as usize).to_string(),
        };
        let stop_it = table_button(
            state_entity,
            t,
            "interference-stop".into(),
            words::STOP.text().into(),
            ("evaluate.interference_stop", Value::Null),
            words::KEEP_WHAT_IS_FOUND_SO_FAR.text().into(),
            None,
        )
        .into_any_element();
        let part = match i.pairs {
            0 => 0.0,
            n => i.done as f32 / n as f32,
        };
        return Some(
            row().child(line(said, t.ui.text, stop_it)).child(
                div().h(px(4.)).rounded(px(2.)).bg(c(t.ui.bg_base)).child(
                    div()
                        .h_full()
                        .rounded(px(2.))
                        .w(gpui::relative(part))
                        .bg(c(t.ui.accent)),
                ),
            ),
        );
    }
    if i.stale {
        let said = match assembly {
            true => words::THE_ASSEMBLY_HAS_CHANGED_SINCE.text(),
            false => words::THE_PART_HAS_CHANGED_SINCE.text(),
        };
        return Some(row().child(line(said.into(), t.ui.warning, again())));
    }
    if i.stopped {
        let said = match i.pairs {
            0 => words::STOPPED.text().to_owned(),
            n => words::stopped_at_done_of_pairs(&i.done, n as usize).to_string(),
        };
        return Some(row().child(line(said, t.ui.text_muted, again())));
    }
    None
}

/// The rows of the list in `of`, under `title`; `top` is where they start in the
/// pane, and then where they end.
fn rows(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    title: String,
    of: std::ops::Range<usize>,
    top: &mut f32,
) -> Div {
    let i = &d.evaluate.interference;
    let problem = i.found.get(of.start).is_some_and(|f| f.order().0 == 2);
    let pitch = pitch(problem);
    let (_, handle) = crate::controls::scroll_y("evaluate-panel-body");
    let lead = *top + crate::kit::dense_f(34.);
    let tops =
        crate::controls::tops_of(std::iter::once(lead).chain(std::iter::repeat_n(pitch, of.len())));
    let (range, above, below) = crate::controls::rows_in_view(&handle, &tops);
    *top = lead + pitch * of.len() as f32;
    let first = range.start.max(1);
    let spacer = |h: f32| div().flex_none().h(px(h.max(0.0)));
    group(t, title).child(
        div()
            .flex()
            .flex_col()
            .child(spacer(if range.start == 0 { 0.0 } else { above - lead }))
            .children((first..range.end).map(|k| {
                let at = of.start + k - 1;
                found_row(state_entity, t, d, at, &i.found[at], pitch)
            }))
            .child(spacer(below)),
    )
}

fn found_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    k: usize,
    f: &Found,
    pitch: f32,
) -> impl IntoElement + use<> {
    let i = &d.evaluate.interference;
    let chosen = i.chosen.as_ref() == Some(&f.pair);
    let label = format!("{}, {}", f.labels.0, f.labels.1);
    let name = format!("interference/{label}");
    let (tip, theme) = (label, t.clone());
    let st = state_entity.clone();
    let args = json!({ "a": f.pair.0.as_str(), "b": f.pair.1.as_str() });
    let dot = |k: usize| {
        div()
            .flex_none()
            .size(px(8.))
            .rounded_full()
            .bg(c(t.cad.interference[k]))
    };
    let text = match (chosen, i.stale) {
        (true, _) => t.ui.text_strong,
        (_, true) => t.ui.text_muted,
        _ => t.ui.text,
    };
    div()
        .id(SharedString::from(format!("interference-{k}")))
        .flex_none()
        .h(px(pitch))
        .px(crate::kit::dense(4.))
        .flex()
        .flex_col()
        .justify_center()
        .rounded(crate::kit::radius(5.))
        .cursor_pointer()
        .text_color(c(text))
        .when(chosen, |el| el.bg(c(t.ui.bg_selected)))
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(move |ev, _, cx| {
            // a double click shows it as the first click of it did
            let cmd = match ev.click_count() >= 2 {
                true => "evaluate.interference_zoom",
                false => "evaluate.interference_select",
            };
            st.update(cx, |s, cx| {
                s.run(cmd, args.clone());
                cx.notify();
            });
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .when(chosen, |el| {
                    el.child(
                        div()
                            .flex_none()
                            .flex()
                            .gap(px(3.))
                            .child(dot(0))
                            .child(dot(1)),
                    )
                })
                // each name shortened by itself: in one text a long first one
                // left nothing of the second
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .child(shortened(
                            &f.labels.0,
                            cad_words::app::LIST_SEPARATOR.text().trim_end(),
                        ))
                        .child(shortened(&f.labels.1, "").pl(crate::kit::dense(4.))),
                )
                .child(
                    div()
                        .flex_none()
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .child(f.value(d.units)),
                ),
        )
        // why, where the engine could not compare them
        .when_some(
            f.problem.clone().filter(|_| f.overlap.is_none()),
            |el, why| {
                el.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.))
                        .line_height(px(14.))
                        .text_color(c(t.ui.warning))
                        .child(why.to_string()),
                )
            },
        )
        .named(|| name)
}

/// A component's name on one line, `after` it, its number kept as it is
/// shortened: of eight of one part it is all that tells them apart.
fn shortened(label: &str, after: &str) -> gpui::Div {
    let (name, number) = label.split_at(label.rfind('<').unwrap_or(label.len()));
    div()
        .flex_shrink(1.)
        .min_w_0()
        .flex()
        .child(div().min_w_0().truncate().child(name.to_owned()))
        .child(div().flex_none().child(format!("{number}{after}")))
}

/// What was looked at, and what could not be.
fn foot(i: &Interference, assembly: bool, whole: bool) -> Vec<String> {
    let mut out = vec![];
    if whole && !i.stale && i.began() && i.compared > 1 {
        let (n, pairs) = (i.compared as usize, i.pairs as usize);
        let mut line = match assembly {
            true => words::components_pairs_compared(n, pairs),
            false => words::bodies_pairs_compared(n, pairs),
        }
        .to_string();
        if i.took.as_secs_f64() >= 0.1 {
            line.push_str(
                &words::in_secs(cad_words::Shown::new(format!(
                    "{:.1}",
                    i.took.as_secs_f64()
                )))
                .to_string(),
            );
        }
        out.push(line);
    }
    if i.surfaces > 0 {
        out.push(words::surfaces_not_compared(i.surfaces).to_string());
    }
    if !i.missing.is_empty() {
        out.push(
            words::parts_missing(
                i.missing.len(),
                &i.missing.join(cad_words::app::LIST_SEPARATOR.text()),
            )
            .to_string(),
        );
    }
    out
}
