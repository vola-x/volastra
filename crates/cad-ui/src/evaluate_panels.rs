//! The Evaluate tab's floating panel, at the view's bottom
//! left as a feature tool's is: Measure's picks and what they measure,
//! Mass Properties of the part (its inertia at the centre of mass) and each body, each body's mass a field to type
//! over its material's and its centre three more under a disclosure, Section View's plane, offset and flip, and Draft
//! Analysis's pull, angle and the key to its colours.
//! One at a time; none while a tool runs or a sketch is open. State and
//! logic: `evaluate.rs`.

use crate::app_state::{AppState, Mode, OpenDocument};
use crate::assets::MONO;
use crate::controls::{Segment, Tone, segmented};
use crate::evaluate::{BodyMass, EvalPanel, PullRef, inertia_readings, picks, readings};
use crate::kit::{TextFit as _, Tooltip, c, command, float_shadow, ic};
use crate::part_state::PartField;
use crate::targets::Named as _;
use cad_brand::pdm;
use cad_core::document::OriginPlane;
use cad_core::ids::ElementKind;
use cad_core::units::{Quantity, Units};
use cad_protocol::methods::shape::Form;
use cad_theme::Theme;
use cad_words::Shown;
use cad_words::ui::evaluate_panels as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px,
};
use serde_json::{Value, json};

/// The Evaluate panel's fields, and Section View's card's, for Tab
/// (`tab_order`).
const EVALUATE_FORM: &str = "evaluate";
const SECTION_FORM: &str = "section";

pub(crate) fn stop(_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// The panel, when one is open.
pub fn panel(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let d = state.active()?;
    if d.feature_tool.is_some() || !matches!(d.mode, Mode::Model) {
        return None;
    }
    let which = d.evaluate.panel?;
    d.pane.tab_order.begin(EVALUATE_FORM);
    let t = &state.theme;
    let (icon, title, body) = match which {
        EvalPanel::Measure => (
            "measure",
            words::MEASURE.text(),
            measure(state_entity, state, d),
        ),
        EvalPanel::Mass => (
            "mass",
            words::MASS_PROPERTIES.text(),
            mass(state_entity, t, state, d),
        ),
        EvalPanel::Performance => (
            "performance",
            words::PART_PERFORMANCE.text(),
            performance(state_entity, t, d),
        ),
        EvalPanel::Bends => (
            "bend-data",
            words::BEND_DATA.text(),
            bends(state_entity, state, t, d),
        ),
        EvalPanel::SheetChecks => (
            "sheet-checks",
            words::SHEET_CHECKS.text(),
            sheet_checks(state_entity, t, d),
        ),
        // (in an assembly too, where a mate or a component going in takes it)
        EvalPanel::Interference if !crate::interference::active(d) => return None,
        EvalPanel::Interference => (
            "interference",
            words::INTERFERENCE_ANALYSIS.text(),
            crate::interference_panel::body(state_entity, t, d),
        ),
        // a tool's card of its own (`section_tool`)
        EvalPanel::Section => return None,
        EvalPanel::Draft => (
            "draft-analysis",
            words::DRAFT_ANALYSIS.text(),
            draft(state_entity, t, d),
        ),
    };
    let header = div()
        .flex_none()
        .h(crate::kit::dense(40.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(12.))
        .child(ic(icon, 16., t.ui.text_strong))
        .child(
            div()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .text_size(px(13.))
                .truncate()
                .child(title),
        )
        .child(close_button(state_entity, t));
    let (scroll, handle) = crate::controls::scroll_y("evaluate-panel-body");
    let body = scroll.flex().flex_col().min_h_0().child(body);
    let card = div()
        .relative()
        // as wide as its edge was dragged
        .w(crate::feature_overlay::panel_width(
            state,
            crate::settings::ToolPanel::Evaluate,
        ))
        .flex()
        .flex_col()
        .pb(crate::kit::dense(8.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 20.))
        .text_size(px(12.))
        // the pointer over it lights nothing in the view under it, as a click there
        // takes nothing
        .occlude()
        .on_mouse_down(MouseButton::Left, stop)
        // the wheel scrolls the panel, not the view under it
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .child(header)
        .child(crate::controls::with_thumb(body, handle, false, t))
        .child(crate::feature_overlay::panel_edge(
            state_entity,
            state,
            crate::settings::ToolPanel::Evaluate,
        ));
    Some(
        div()
            .absolute()
            .left(px(14.))
            // under Freeform's selection pane
            .top(px(crate::feature_overlay::card_top(state)))
            .bottom(px(14.))
            .flex()
            .flex_col()
            .justify_end()
            .child(card.max_h_full())
            .into_any_element(),
    )
}

fn close_button(state_entity: &Entity<AppState>, t: &Theme) -> impl IntoElement {
    let theme = t.clone();
    div()
        .id("evaluate-close")
        .size(crate::kit::dense(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(5.))
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic("x", 13., t.ui.text_muted))
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(command(state_entity, "evaluate.close", Value::Null))
        .tooltip(move |_, cx| Tooltip::view(words::CLOSE_ESC.text(), None, &theme, cx))
}

/// A section of the panel: a heading over its rows.
pub(crate) fn group(t: &Theme, title: impl Into<gpui::SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(4.))
        .px(crate::kit::dense(12.))
        .pt(crate::kit::dense(8.))
        .pb(crate::kit::dense(6.))
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                .pb(crate::kit::dense(2.))
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_muted))
                .child(title.into()),
        )
}

/// A label and its value, the value in the numbers' face.
fn value_row(t: &Theme, label: &str, value: String) -> Div {
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .min_h(crate::kit::dense(20.))
        // the number whole; the label wraps beside it
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(c(t.ui.text_muted))
                .child(label.to_owned()),
        )
        .child(
            div()
                .font_family(MONO)
                .text_size(px(11.5))
                .text_color(c(t.ui.text_strong))
                .grows_to_text()
                .child(value),
        )
}

/// A label and a measured value a click copies (`kit::copy_value`), "Copied" for a moment after.
fn copy_row(st: &Entity<AppState>, s: &AppState, label: &str, value: String) -> Div {
    let t = &s.theme;
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .min_h(crate::kit::dense(20.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(c(t.ui.text_muted))
                .child(label.to_owned()),
        )
        .child(crate::kit::copy_value(
            st,
            s,
            format!("evaluate:{label}:{value}"),
            value,
            11.5,
        ))
}

pub(crate) fn note(t: &Theme, text: impl Into<gpui::SharedString>, warn: bool) -> Div {
    div()
        .flex()
        .items_start()
        .gap(crate::kit::dense(6.))
        .text_size(px(11.5))
        .line_height(px(16.))
        .text_color(c(if warn { t.ui.warning } else { t.ui.text_muted }))
        .child(
            ic(
                if warn { "alert" } else { "info" },
                12.,
                if warn { t.ui.warning } else { t.ui.accent },
            )
            .flex_none()
            .mt(px(2.)),
        )
        .child(div().flex_1().min_w_0().child(text.into()))
}

fn form_name(f: Form) -> &'static str {
    match f {
        Form::Plane => words::PLANE.text(),
        Form::Cylinder => words::CYLINDER.text(),
        Form::Cone => words::CONE.text(),
        Form::Sphere => words::SPHERE.text(),
        Form::Torus => words::TORUS.text(),
        Form::Line => words::LINE.text(),
        Form::Arc => words::ARC.text(),
        Form::Circle => words::CIRCLE.text(),
        Form::Ellipse => words::ELLIPSE.text(),
        Form::Point => words::POINT.text(),
        Form::Freeform => words::FREEFORM.text(),
    }
}

/// A point as the panel says it, in the part's units: `1, 2, 3 in`.
fn point(p: [f64; 3], units: Units) -> String {
    Shown::list([
        units.number(p[0], Quantity::Length),
        units.number(p[1], Quantity::Length),
        units.show(p[2], Quantity::Length),
    ])
    .to_string()
}

// ------------------------------------------------------------- measure

fn measure(st: &Entity<AppState>, state: &AppState, d: &OpenDocument) -> Div {
    use crate::evaluate::MeasureMode;
    let t = &state.theme;
    // faces, edges and vertices, or two points anywhere on the model
    let mode = d.evaluate.measure_mode;
    let pick = st.clone();
    let modes = segmented(
        "measure-mode",
        t,
        Tone::Accent,
        vec![
            Segment::new(MeasureMode::Elements, words::FACES_AND_EDGES.text())
                .tip(words::CLICK_FACES_EDGES_AND_VERTICES_TO.text()),
            Segment::new(MeasureMode::Points, words::POINT_TO_POINT.text())
                .tip(words::CLICK_TWO_POINTS_ANYWHERE_ON_THE.text()),
        ],
        Some(&mode),
        move |m: MeasureMode, _, cx| {
            pick.update(cx, |s, cx| {
                s.run("evaluate.measure_mode", json!({ "mode": m.id() }));
                cx.notify();
            });
        },
    );
    let out = div().flex().flex_col().child(
        div()
            .px(crate::kit::dense(12.))
            .pb(crate::kit::dense(8.))
            .child(modes),
    );
    match mode {
        MeasureMode::Elements => out.child(measure_elements(st, state, d)),
        MeasureMode::Points => out.child(measure_points(st, state, d)),
    }
}

/// Measure's faces, edges and vertices: each listed, then what they come
/// to, the shortest, centre and longest distance together where one is
/// round.
fn measure_elements(st: &Entity<AppState>, state: &AppState, d: &OpenDocument) -> Div {
    let t = &state.theme;
    let picks = picks(d);
    let mut out = div().flex().flex_col();
    let mut list = group(t, words::picked_count(&picks.len()).to_string());
    if picks.is_empty() {
        // a Precise section's cut picks too
        let hint = match crate::section_cut::shown(d) {
            Some(_) => words::SELECT_ON_THE_MODEL_OR_CUT.text(),
            None => words::CLICK_FACES_EDGES_OR_VERTICES_TO.text(),
        };
        list = list.child(note(t, hint, false));
    }
    // each where its component is, in an assembly
    let placed: Vec<_> = picks
        .iter()
        .filter_map(|p| crate::evaluate::info_of(d, p))
        .collect();
    let infos: Vec<&cad_protocol::methods::shape::ElementInfo> =
        placed.iter().map(|i| &**i).collect();
    let assembly = d.state.assembly.as_ref();
    for (i, (object, element)) in picks.iter().enumerate() {
        let kind = match element.parse().map(|(k, _)| k) {
            Some(ElementKind::Face) => words::FACE.text(),
            Some(ElementKind::Edge) => words::EDGE.text(),
            Some(ElementKind::Vertex) => words::VERTEX.text(),
            _ => words::ELEMENT.text(),
        };
        let form = d
            .element_info
            .get(&(object.clone(), element.clone()))
            .map_or("…", |info| form_name(info.form));
        // which component it is of, in an assembly; on a Precise
        // section's cut, the body or component it cuts
        let of = match crate::section_cut::is_cut(object) {
            true => Some(match crate::section_cut::cut_of(d, element) {
                Some(name) => words::cut_of(&name).to_string(),
                None => words::SECTION_CUT.text().to_string(),
            }),
            false => assembly
                .and_then(|a| a.component(object))
                .map(|c| c.display_name()),
        };
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .h(crate::kit::dense(22.))
                .child(
                    div()
                        .size(crate::kit::dense(16.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(c(t.ui.accent_bg))
                        .text_size(px(10.))
                        .text_color(c(t.ui.accent))
                        .child((i + 1).to_string()),
                )
                .child(div().text_color(c(t.ui.text)).child(kind))
                .child(div().text_color(c(t.ui.text_faint)).child(form))
                .when_some(of, |row, of| {
                    row.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(c(t.ui.text_faint))
                            .child(of),
                    )
                }),
        );
    }
    out = out.child(list);
    if picks.is_empty() {
        return out;
    }
    let distance = crate::evaluate::measured(d, &picks);
    let mut results = group(t, words::MEASURED.text());
    if infos.len() < picks.len()
        || (picks.len() == 2 && distance.is_none() && d.evaluate.error.is_none())
    {
        results = results.child(note(t, words::MEASURING.text(), false));
    }
    for r in readings(&infos, distance, d.units) {
        results = results.child(copy_row(st, state, r.label, r.value));
    }
    if let Some(e) = &d.evaluate.error {
        results = results.child(note(t, crate::kit::Said::said(e), true));
    }
    out.child(results)
}

/// Point to Point: its two points where they are on the
/// model, and the distance between them.
fn measure_points(st: &Entity<AppState>, state: &AppState, d: &OpenDocument) -> Div {
    let t = &state.theme;
    let units = d.units;
    let mm = |v: f64| units.show(v, Quantity::Length);
    let xyz = |p: glam::DVec3| {
        Shown::list([
            units.number(p.x, Quantity::Length),
            units.number(p.y, Quantity::Length),
            mm(p.z),
        ])
        .to_string()
    };
    let [a, b] = d.evaluate.points;
    let mut list = group(t, words::POINTS.text());
    match (a, b) {
        (None, _) => {
            list = list.child(note(t, words::CLICK_TWO_POINTS_ON_THE_MODEL.text(), false));
        }
        (Some(a), None) => {
            list = list
                .child(copy_row(st, state, words::POINT_1.text(), xyz(a)))
                .child(note(t, words::CLICK_THE_SECOND_POINT.text(), false));
        }
        (Some(a), Some(b)) => {
            list = list
                .child(copy_row(st, state, words::POINT_1.text(), xyz(a)))
                .child(copy_row(st, state, words::POINT_2.text(), xyz(b)))
                .child(note(
                    t,
                    words::DRAG_EITHER_POINT_OVER_THE_MODEL.text(),
                    false,
                ));
        }
    }
    let out = div().flex().flex_col().child(list);
    let (Some(a), Some(b)) = (a, b) else {
        return out;
    };
    let gap = b - a;
    out.child(
        group(t, words::MEASURED.text())
            .child(copy_row(
                st,
                state,
                words::DISTANCE.text(),
                mm(gap.length()).to_string(),
            ))
            .child(copy_row(st, state, "dX", mm(gap.x.abs()).to_string()))
            .child(copy_row(st, state, "dY", mm(gap.y.abs()).to_string()))
            .child(copy_row(st, state, "dZ", mm(gap.z.abs()).to_string())),
    )
}

// --------------------------------------------------------------- mass

/// Part Performance: three figures over the slowest
/// features of a timed rebuild, each with a bar against the slowest, and
/// the bodies by the triangles that draw them. A row's click selects it.
fn performance(state_entity: &Entity<AppState>, t: &Theme, d: &OpenDocument) -> Div {
    use crate::evaluate::{count_text, mesh_rows, time_rows, took_text};
    if d.state.assembly.is_some() {
        return assembly_performance(state_entity, t, d);
    }
    let e = &d.evaluate;
    // an algorithmic part's by the script's lines
    let algo = d.state.algo.as_ref();
    let rows = match (&e.performance, algo) {
        (Some(r), Some(a)) => crate::evaluate::line_rows(r, &a.lines, &a.script),
        (Some(r), None) => time_rows(r),
        (None, _) => vec![],
    };
    let meshes = mesh_rows(d);
    let triangles: u64 = meshes.iter().map(|m| m.triangles).sum();
    let rebuild = match (&e.performance, e.timing) {
        (_, true) => "…".to_owned(),
        (Some(r), _) => took_text(r.total),
        (None, _) => "\u{2014}".to_owned(),
    };
    let counted = match &e.performance {
        Some(r) => crate::evaluate::features_timed(d, r).to_string(),
        None => "\u{2014}".to_owned(),
    };
    // the longest lists cut to their first, Show All for the rest
    const FIRST: usize = 10;
    let all = e.performance_all;
    let figures = div()
        .flex()
        .flex_wrap()
        .gap(crate::kit::dense(6.))
        .px(crate::kit::dense(12.))
        .pb(crate::kit::dense(10.))
        .child(figure(t, words::REBUILD.text(), rebuild, true))
        .child(figure(t, words::FEATURES.text(), counted, true))
        .child(figure(
            t,
            words::TRIANGLES.text(),
            count_text(triangles),
            true,
        ));
    // a full rebuild, as long as Rebuild takes: asked for, never on its own
    let (label, tip) = if e.performance.is_some() {
        (
            words::TIME_AGAIN.text(),
            words::REBUILD_THE_PART_WHOLE_AGAIN_TIMING.text(),
        )
    } else {
        (
            words::TIME_REBUILD.text(),
            words::REBUILD_THE_PART_WHOLE_TIMING_EACH.text(),
        )
    };
    let button = table_button(
        state_entity,
        t,
        "performance-time".into(),
        label.into(),
        ("evaluate.time_rebuild", Value::Null),
        tip.into(),
        e.timing
            .then(|| words::TIMING_THE_REBUILD.text().to_owned()),
    );
    let mut times = group(t, words::REBUILD_TIME.text()).child(
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(c(t.ui.text_muted))
                    .child(match (&e.performance, e.timing) {
                        (_, true) => words::REBUILDING_THE_PART_EACH_FEATURE_TIMED.text(),
                        (Some(_), _) if algo.is_some() => words::EACH_LINES_OWN_TIME_IN_A.text(),
                        (Some(_), _) => words::EACH_FEATURES_OWN_TIME_IN_A.text(),
                        (None, _) => words::HOW_LONG_EACH_FEATURE_TAKES_TO.text(),
                    }),
            )
            .child(button),
    );
    if let Some(why) = &e.performance_error {
        times = times.child(note(t, crate::kit::Said::said(why), true));
    }
    if let Some(r) = &e.performance {
        if e.performance_stale {
            times = times.child(note(t, words::THE_PART_HAS_CHANGED_SINCE_IT.text(), true));
        }
        let added: f64 = r.objects.iter().map(|o| o.seconds).sum();
        if added > r.total * 1.2 {
            times = times.child(note(
                t,
                words::features_build_side_by_side_where(&took_text(added)).to_string(),
                false,
            ));
        }
        for (i, row) in rows
            .iter()
            .enumerate()
            .take(if all { usize::MAX } else { FIRST })
        {
            let hot = row.share >= 0.25;
            let fill = if row.failed {
                t.ui.error
            } else if hot {
                t.ui.warning
            } else {
                t.ui.accent
            };
            times = times.child(bar_row(
                state_entity,
                t,
                format!("performance-feature-{i}"),
                ("selection.set", json!({ "object": row.object.to_string() })),
                row.label.clone(),
                took_text(row.seconds),
                format!("{:.0}%", row.share * 100.0),
                row.of_slowest,
                fill,
                row.failed,
                None,
            ));
        }
    }
    if rows.len() > FIRST {
        times = times.child(show_all(state_entity, t, all, rows.len()));
    }
    let mut drawn = group(t, words::TRIANGLES_BY_BODY.text());
    for (i, m) in meshes
        .iter()
        .enumerate()
        .take(if all { usize::MAX } else { FIRST })
    {
        drawn = drawn.child(bar_row(
            state_entity,
            t,
            format!("performance-body-{i}"),
            // as its row in the Outliner selects it
            ("selection.body", json!({ "body": m.body.to_string() })),
            m.label.clone(),
            count_text(m.triangles),
            String::new(),
            m.of_most,
            t.ui.accent,
            false,
            None,
        ));
    }
    if meshes.is_empty() {
        drawn = drawn.child(note(t, words::THE_PART_HAS_NO_BODIES_YET.text(), false));
    } else if meshes.len() > FIRST {
        drawn = drawn.child(show_all(state_entity, t, all, meshes.len()));
    }
    div()
        .flex()
        .flex_col()
        .child(figures)
        .child(times)
        .child(drawn)
}

/// An assembly's Part Performance: what it draws, each
/// part at each level with its uses, the triangles of one and of them all;
/// a row's click selects its components, for Mesh Quality › in their menu.
fn assembly_performance(state_entity: &Entity<AppState>, t: &Theme, d: &OpenDocument) -> Div {
    use crate::evaluate::{count_text, use_rows};
    use cad_core::assembly::MeshLevel;
    let rows = use_rows(d);
    let drawn: usize = rows.iter().map(|r| r.components.len()).sum();
    let fast: usize = rows
        .iter()
        .filter(|r| r.level == MeshLevel::Fast)
        .map(|r| r.components.len())
        .sum();
    let triangles: u64 = rows.iter().map(|r| r.total).sum();
    let figures = div()
        .flex()
        .flex_wrap()
        .gap(crate::kit::dense(6.))
        .px(crate::kit::dense(12.))
        .pb(crate::kit::dense(10.))
        .child(figure(t, words::COMPONENTS.text(), drawn.to_string(), true))
        .child(figure(t, words::FAST.text(), fast.to_string(), true))
        .child(figure(
            t,
            words::TRIANGLES.text(),
            count_text(triangles),
            true,
        ));
    let mut list = group(t, words::TRIANGLES_BY_PART.text()).child(note(
        t,
        words::SET_A_PART_USED_MANY_TIMES.text(),
        false,
    ));
    for (i, r) in rows.iter().enumerate() {
        let items: Vec<Value> = r
            .components
            .iter()
            .map(|c| json!({ "object": c.to_string() }))
            .collect();
        let uses = match r.components.len() {
            1 => r.level.name().to_owned(),
            n => words::name_n_each_each(&count_text(r.each), &n, &r.level.name()).to_string(),
        };
        // its uses on a line of their own under the name: beside it they took
        // the room and left a long name blank or an ellipsis; a right-click
        // sets their Mesh Quality
        list = list.child(bar_row(
            state_entity,
            t,
            format!("performance-use-{i}"),
            ("selection.set", json!({ "items": items })),
            r.label.clone(),
            count_text(r.total),
            String::new(),
            r.of_most,
            if r.level == MeshLevel::Fast {
                t.ui.text_muted
            } else {
                t.ui.accent
            },
            false,
            Some((uses, i)),
        ));
    }
    if rows.is_empty() {
        list = list.child(note(t, words::NOTHING_SHOWS_YET.text(), false));
    }
    div().flex().flex_col().child(figures).child(list)
}

/// Part Performance's Show All, or Show Fewer once all show.
fn show_all(state_entity: &Entity<AppState>, t: &Theme, all: bool, n: usize) -> impl IntoElement {
    let label = if all {
        words::SHOW_FEWER.text().to_owned()
    } else {
        words::show_all_n(&n).to_string()
    };
    div()
        .id(gpui::SharedString::from(format!("performance-all-{n}")))
        .self_start()
        .py(crate::kit::dense(2.))
        .text_color(c(t.ui.accent))
        .cursor_pointer()
        .hover(|s| s.underline())
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(command(
            state_entity,
            "evaluate.performance_all",
            Value::Null,
        ))
        .child(label)
}

/// One of Part Performance's three figures: what it is over its value.
fn figure(t: &Theme, what: &'static str, value: String, number: bool) -> Div {
    use crate::kit::TextFit;
    // as wide as its text, the row of them wrapping where they do not fit:
    // a third each cut "Components" and a triangle count to an ellipsis
    let value = div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.text_strong))
        .grows_to_text()
        .child(value);
    div()
        .flex_auto()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .px(crate::kit::dense(8.))
        .py(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(c(t.ui.text_muted))
                .grows_to_text()
                .child(what),
        )
        .child(if number {
            value.font_family(MONO)
        } else {
            value
        })
}

/// A row of Part Performance: its name and figures over a bar `part` of
/// the longest; a click runs `click`, selecting what it names as its row in
/// the tree or the Outliner does.
#[allow(clippy::too_many_arguments)]
fn bar_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    (click, args): (&'static str, Value),
    label: String,
    value: String,
    share: String,
    part: f32,
    fill: cad_theme::Rgba,
    failed: bool,
    // an assembly's row: its uses on a line under the name, and the row's
    // number for its right-click menu
    uses: Option<(String, usize)>,
) -> impl IntoElement {
    let name = label.clone();
    let menu = uses.as_ref().map(|(_, i)| *i);
    let st = state_entity.clone();
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(3.))
        .py(crate::kit::dense(3.))
        .px(crate::kit::dense(6.))
        .mx(crate::kit::dense(-6.))
        .rounded(crate::kit::radius(5.))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(command(state_entity, click, args))
        .when_some(menu, |el, i| {
            el.on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                cx.stop_propagation();
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                st.update(cx, |s, cx| {
                    s.open_performance_menu(i, at);
                    cx.notify();
                });
            })
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(if failed { t.ui.error } else { t.ui.text }))
                        .child(name),
                )
                .when(!share.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_none()
                            .font_family(MONO)
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_faint))
                            .child(share),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_strong))
                        .child(value),
                ),
        )
        .when_some(uses, |el, (uses, _)| {
            el.child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(MONO)
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_muted))
                    .child(uses),
            )
        })
        .child(
            div().h(px(4.)).rounded(px(2.)).bg(c(t.ui.bg_base)).child(
                div()
                    .h_full()
                    .rounded(px(2.))
                    .w(gpui::relative(part.clamp(0.0, 1.0)))
                    .bg(c(fill)),
            ),
        )
}

fn mass(state_entity: &Entity<AppState>, t: &Theme, state: &AppState, d: &OpenDocument) -> Div {
    let assembly = d.state.assembly.is_some();
    let whole = if assembly {
        words::ASSEMBLY.text()
    } else {
        words::PART.text()
    };
    let out = div().flex().flex_col();
    let Some(r) = &d.evaluate.mass else {
        // the engine's failure under the heading, not Measuring… for good
        let said = match &d.evaluate.mass_error {
            Some(e) => note(t, crate::kit::Said::said(e), true),
            None => note(t, words::MEASURING.text(), false),
        };
        return out.child(group(t, whole).child(said));
    };
    // the bodies selected, else the part; an assembly's
    // components
    let (m, chosen) = if assembly {
        crate::evaluate::chosen_components(d, r)
    } else {
        crate::evaluate::chosen_mass(d, r, &d.library())
    };
    let show = |v: f64, q: Quantity| {
        if assembly {
            d.units.show_any_size(v, q)
        } else {
            d.units.show(v, q)
        }
    };
    let weighed = m.bodies.iter().filter(|b| b.mass.is_some()).count();
    let heading = match chosen {
        Some((n, of)) if assembly => words::selected_n_of_of_components(&n, &of).to_string(),
        Some((n, of)) => words::selected_n_of_of_bodies(&n, &of).to_string(),
        None => whole.to_owned(),
    };
    let mut part = group(t, heading).child(copy_row(
        state_entity,
        state,
        words::MASS.text(),
        if m.waits {
            words::MEASURING.text().to_owned()
        } else if weighed > 0 {
            show(m.mass, Quantity::Mass).to_string()
        } else {
            "\u{2014}".into()
        },
    ));
    part = part
        .child(copy_row(
            state_entity,
            state,
            words::VOLUME.text(),
            show(m.volume, Quantity::Volume).to_string(),
        ))
        .child(copy_row(
            state_entity,
            state,
            words::SURFACE_AREA.text(),
            show(m.area, Quantity::Area).to_string(),
        ));
    if let Some(cm) = m.centre {
        part = part.child(copy_row(
            state_entity,
            state,
            if weighed > 0 {
                words::CENTRE_OF_MASS.text()
            } else {
                words::CENTRE_OF_VOLUME.text()
            },
            point(cm, d.units),
        ));
    }
    match (m.unweighed.as_slice(), weighed) {
        ([], _) => {}
        // not a material missing: a weight on its way
        _ if m.waits => {}
        (_, 0) if assembly => {
            part = part.child(note(t, words::NO_COMPONENT_HAS_A_MATERIAL.text(), true));
        }
        (some, _) if assembly => {
            part = part.child(note(
                t,
                words::components_lack_a_material(
                    &some.len(),
                    &some.join(cad_words::app::LIST_SEPARATOR.text()),
                )
                .to_string(),
                true,
            ));
        }
        (_, 0) => {
            part = part.child(note(t, words::NO_BODY_HAS_A_MATERIAL_SO.text(), true));
        }
        ([one], _) => {
            part = part.child(note(
                t,
                words::one_has_no_material_its_mass(&one).to_string(),
                true,
            ));
        }
        (many, _) => {
            part = part.child(note(
                t,
                words::count_bodies_have_no_material_their(
                    &many.len(),
                    &many.join(cad_words::app::LIST_SEPARATOR.text()),
                )
                .to_string(),
                true,
            ));
        }
    }
    // hidden bodies are weighed: said
    match m.hidden.as_slice() {
        [] => {}
        some if assembly => {
            part = part.child(note(
                t,
                words::includes_hidden_components(
                    &some.len(),
                    &some.join(cad_words::app::LIST_SEPARATOR.text()),
                )
                .to_string(),
                false,
            ));
        }
        [one] => {
            part = part.child(note(
                t,
                words::includes_one_which_is_hidden(&one).to_string(),
                false,
            ));
        }
        many => {
            part = part.child(note(
                t,
                words::includes_count_hidden_bodies(&many.len()).to_string(),
                false,
            ));
        }
    }
    let typed: Vec<&BodyMass> = m
        .bodies
        .iter()
        .filter(|b| b.typed.is_some() && b.mass.is_some())
        .collect();
    match typed.as_slice() {
        [] => {}
        [one] if one.mass_typed() => {
            part = part.child(note(
                t,
                words::label_s_mass_is_typed_over(&one.label).to_string(),
                false,
            ));
        }
        [one] => {
            part = part.child(note(
                t,
                words::label_s_centre_of_mass_is(&one.label).to_string(),
                false,
            ));
        }
        many => {
            part = part.child(note(
                t,
                words::typed_over_their_materials_join(
                    &(many
                        .iter()
                        .map(|b| b.label.as_str())
                        .collect::<Vec<_>>()
                        .join(cad_words::app::LIST_SEPARATOR.text())),
                )
                .to_string(),
                false,
            ));
        }
    }
    let inertia = m.inertia.map(|i| inertia_group(state_entity, state, &i));
    if assembly {
        let mut rows = group(t, words::components_count(&m.bodies.len()).to_string());
        for b in &m.bodies {
            rows = rows.child(component_row(t, d, b));
        }
        return out.child(part).children(inertia).child(rows);
    }
    let mut bodies = group(t, words::bodies_count(&m.bodies.len()).to_string());
    for b in &m.bodies {
        bodies = bodies.child(body_rows(state_entity, t, d, b));
    }
    out.child(part).children(inertia).child(bodies)
}

/// A component in an assembly's Mass Properties: its name and its mass, set
/// in its part, so nothing here is typed over.
fn component_row(t: &Theme, d: &OpenDocument, b: &BodyMass) -> Div {
    let mass = b.mass.map_or_else(
        || "\u{2014}".to_owned(),
        |m| d.units.show_any_size(m, Quantity::Mass).to_string(),
    );
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .py(crate::kit::dense(3.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(c(t.ui.text))
                .child(b.label.clone()),
        )
        .child(
            div()
                .flex_none()
                .font_family(MONO)
                .text_size(px(11.))
                .text_color(c(if b.mass.is_some() {
                    t.ui.text_strong
                } else {
                    t.ui.warning
                }))
                .child(mass),
        )
}

/// A body in Mass Properties: its name and its mass, a field (faint as
/// its material gives it, typed over it, cleared back);
/// under it what it is made of and its size, what is typed over the
/// material's, and, disclosed, its centre on each axis, fields too.
fn body_rows(state_entity: &Entity<AppState>, t: &Theme, d: &OpenDocument, b: &BodyMass) -> Div {
    let open = d.evaluate.open_bodies.contains(&b.id);
    let id = b.id.to_string();
    let material = match (&b.material, b.volume) {
        (_, None) => words::SURFACE.text().to_owned(),
        (Some(name), _) if b.density.is_some() => name.clone(),
        (Some(name), _) => words::name_not_in_the_library(&name).to_string(),
        (None, _) => words::NO_MATERIAL.text().to_owned(),
    };
    let missing = b.mass.is_none() && (b.volume.is_some() || b.typed.is_some());
    let size = match b.volume {
        Some(v) => cad_words::app::clauses(
            d.units.show(v, Quantity::Volume),
            d.units.show(b.area, Quantity::Area),
        )
        .to_string(),
        None => d.units.show(b.area, Quantity::Area).to_string(),
    };
    let theme = t.clone();
    let chevron = div()
        .id(gpui::SharedString::from(format!("mass-body-open-{id}")))
        .flex_none()
        .size(crate::kit::dense(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(4.))
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic(
            if open {
                "chevron-down"
            } else {
                "chevron-right"
            },
            11.,
            t.ui.text_muted,
        ))
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(command(
            state_entity,
            "evaluate.body_details",
            json!({ "body": id }),
        ))
        .tooltip(move |_, cx| {
            Tooltip::view(
                if open {
                    words::HIDE_ITS_CENTRE_OF_MASS.text()
                } else {
                    words::SHOW_ITS_CENTRE_OF_MASS_TO.text()
                },
                None,
                &theme,
                cx,
            )
        });
    let shown = b
        .mass
        .map(|m| d.units.number(m, Quantity::Mass).to_string());
    let mass_typed = b.mass_typed();
    let field = typed_field(
        state_entity,
        t,
        d,
        format!("mass-body-{id}"),
        PartFieldKind::Mass,
        &b.id,
        shown,
        mass_typed,
        d.units.suffix(Quantity::Mass),
        "evaluate.body_mass",
        json!({ "body": id }),
        if mass_typed {
            words::TYPED_OVER_THE_MATERIALS_CLEAR_IT.text()
        } else {
            words::AS_THE_MATERIAL_GIVES_IT_TYPE.text()
        },
    );
    let mut rows = div()
        .flex()
        .flex_col()
        .py(crate::kit::dense(3.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(4.))
                .child(chevron)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text_strong))
                        .child(b.label.clone()),
                )
                .child(div().flex_none().w(crate::kit::dense(96.)).child(field)),
        )
        .child(
            div()
                .flex()
                .gap(crate::kit::dense(6.))
                .pl(crate::kit::dense(20.))
                .text_size(px(11.))
                .child(
                    div()
                        .text_color(c(if missing {
                            t.ui.warning
                        } else {
                            t.ui.text_muted
                        }))
                        .truncate()
                        .child(material),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(c(t.ui.text_faint))
                        .truncate()
                        .child(size),
                ),
        );
    if let Some(o) = b.typed {
        let axes: Vec<&str> = ["X", "Y", "Z"]
            .into_iter()
            .zip(o.centre)
            .filter(|(_, v)| v.is_some())
            .map(|(a, _)| a)
            .collect();
        let what = match (o.mass.is_some(), axes.as_slice()) {
            (true, []) => words::MASS_TYPED.text().to_owned(),
            (true, axes) => {
                words::mass_and_centre_join_typed(&axes.join(cad_words::app::LIST_SEPARATOR.text()))
                    .to_string()
            }
            (false, axes) => {
                words::centre_join_typed(&axes.join(cad_words::app::LIST_SEPARATOR.text()))
                    .to_string()
            }
        };
        let gives = match (o.mass.is_some(), b.computed_mass) {
            (false, _) => None,
            (true, Some(kg)) => Some(
                words::material_gives_kg(
                    d.units.show(kg, Quantity::Mass),
                    &b.material.as_deref().unwrap_or(words::ITS_MATERIAL.text()),
                )
                .to_string(),
            ),
            (true, None) if b.volume.is_none() => {
                Some(words::A_SURFACE_SPREAD_EVENLY.text().to_owned())
            }
            (true, None) => Some(words::NO_MATERIAL_2.text().to_owned()),
        };
        let line = match gives {
            Some(g) => cad_words::app::clauses(&what, &g).to_string(),
            None => what,
        };
        rows = rows.child(
            div()
                .flex()
                .items_start()
                .gap(crate::kit::dense(5.))
                .pl(crate::kit::dense(20.))
                .text_size(px(11.))
                .line_height(px(15.))
                .text_color(c(t.ui.accent))
                .child(ic("mass", 11., t.ui.accent).flex_none().mt(px(2.)))
                .child(div().flex_1().min_w_0().child(line)),
        );
    }
    // which way up it is printed, which its solid layers hang on
    if let Some(print) = b.print.filter(|_| open) {
        let st = state_entity.clone();
        let body = id.clone();
        let segments = cad_core::mass::PrintAxis::ALL
            .into_iter()
            .map(|a| {
                let mut s = crate::controls::Segment::new(a, a.name());
                s.tip = Some(words::layers_stack_along(&a.name()).to_string().into());
                s
            })
            .collect();
        rows = rows.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .pl(crate::kit::dense(20.))
                .pt(crate::kit::dense(4.))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::PRINT_DIRECTION.text()),
                )
                .child(div().flex_none().w(crate::kit::dense(96.)).child(
                    crate::controls::segmented(
                        format!("mass-body-print-{id}"),
                        t,
                        crate::controls::Tone::Subtle,
                        segments,
                        Some(&print),
                        move |a, _, cx| {
                            let args = json!({ "body": body, "axis": a });
                            st.update(cx, |s, cx| {
                                s.run("evaluate.body_print", args);
                                cx.notify();
                            })
                        },
                    ),
                )),
        );
    }
    if open {
        let mut centre = div()
            .flex()
            .flex_col()
            .gap(crate::kit::dense(3.))
            .pl(crate::kit::dense(20.))
            .pt(crate::kit::dense(4.))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_muted))
                    .child(if b.mass.is_some() {
                        words::CENTRE_OF_MASS.text()
                    } else {
                        words::CENTRE_OF_MASS_WHEN_IT_HAS.text()
                    }),
            );
        for (axis, name) in ["X", "Y", "Z"].into_iter().enumerate() {
            let typed = b.centre_typed(axis);
            let field = typed_field(
                state_entity,
                t,
                d,
                format!("mass-body-{id}-{name}"),
                PartFieldKind::Centre(axis),
                &b.id,
                Some(d.units.number(b.centre[axis], Quantity::Length).to_string()),
                typed,
                d.units.suffix(Quantity::Length),
                "evaluate.body_centre",
                json!({ "body": id, "axis": axis }),
                if typed {
                    words::TYPED_OVER_THE_COMPUTED_CENTRE_CLEAR.text()
                } else {
                    words::AS_COMPUTED_TYPE_WHERE_IT_IS.text()
                },
            );
            centre = centre.child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(8.))
                    .child(div().flex_1().text_color(c(t.ui.text_muted)).child(name))
                    .child(div().flex_none().w(crate::kit::dense(96.)).child(field)),
            );
        }
        rows = rows.child(centre);
    }
    rows
}

/// Which of a body's fields a typed field is.
#[derive(Clone, Copy)]
enum PartFieldKind {
    Mass,
    Centre(usize),
}

/// A number field in the part's typing (`PartField::BodyMass`,
/// `BodyCentre`): its value strong when typed, faint as computed; a click
/// runs `cmd` with `args` (which starts typing), and Enter, Tab or a
/// click anywhere keeps what is typed, empty going back to the computed.
#[allow(clippy::too_many_arguments)]
fn typed_field(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    key: String,
    which: PartFieldKind,
    body: &cad_core::ids::ObjectName,
    value: Option<String>,
    typed: bool,
    unit: String,
    cmd: &'static str,
    args: Value,
    tip: &'static str,
) -> impl IntoElement {
    let cover = key.clone();
    d.pane.tab_order.add(
        EVALUATE_FORM,
        match which {
            PartFieldKind::Mass => PartField::BodyMass { body: body.clone() },
            PartFieldKind::Centre(axis) => PartField::BodyCentre {
                body: body.clone(),
                axis,
            },
        },
        cmd,
        args.clone(),
    );
    let editing = d.pane.typing.as_ref().filter(|e| match (&e.target, which) {
        (PartField::BodyMass { body: b, .. }, PartFieldKind::Mass) => b == body,
        (PartField::BodyCentre { body: b, axis }, PartFieldKind::Centre(a)) => {
            b == body && *axis == a
        }
        _ => false,
    });
    let st = state_entity.clone();
    let theme = t.clone();
    let is_editing = editing.is_some();
    let placeholder = value.clone().filter(|_| !typed).unwrap_or_default();
    // typed: a press puts the caret where it lands, a drag selects
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        &editing.map_or("".into(), |e| e.buf.shown()),
        MONO,
        11.5,
        crate::field_mouse::part_buf(),
        |_| {},
    );
    let el = div()
        .id(gpui::SharedString::from(key))
        .relative()
        .w_full()
        .h(crate::kit::dense(22.))
        .flex()
        .items_center()
        .px(crate::kit::dense(6.))
        .rounded(crate::kit::radius(5.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if is_editing { t.ui.accent } else { t.ui.border }))
        .font_family(MONO)
        .text_size(px(11.5))
        .text_color(c(t.ui.text_strong))
        .overflow_hidden()
        .cursor(gpui::CursorStyle::IBeam)
        .map(|el| match editing {
            Some(e) if e.buf.text.is_empty() => el
                .child(crate::part_panels::edit_probe(d))
                .child(mouse.wrap(crate::drawing_panels::typed_text(t, &e.buf)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text_faint))
                        .child(placeholder),
                ),
            Some(e) => el.child(crate::part_panels::edit_probe(d)).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(mouse.wrap(crate::drawing_panels::typed_text(t, &e.buf))),
            ),
            None => el.hover(|s| s.border_color(c(t.ui.border_strong))).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(c(if typed {
                        t.ui.text_strong
                    } else {
                        t.ui.text_faint
                    }))
                    .child(value.unwrap_or_else(|| "\u{2014}".into())),
            ),
        })
        .child(
            div()
                .flex_none()
                .pl(crate::kit::dense(4.))
                .text_color(c(t.ui.text_faint))
                .child(unit),
        );
    let el = if is_editing {
        mouse.on(el)
    } else {
        el.on_mouse_down(MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            st.update(cx, |s, cx| {
                s.commit_typing();
                s.run(cmd, args.clone());
                cx.notify();
            })
        })
    };
    let el = el.when(!is_editing, |el| {
        el.tooltip(move |_, cx| Tooltip::view(tip, None, &theme, cx))
    });
    crate::kit::unless_refused(cover, cmd, el, t)
}

/// The part's inertia at its centre of mass (`inertia_readings`), the
/// unit in the heading.
fn inertia_group(st: &Entity<AppState>, s: &AppState, kg_mm2: &cad_core::mass::Tensor) -> Div {
    let t = &s.theme;
    let units = s.units();
    let mut g = group(
        t,
        words::inertia_at_the_centre_of_mass(&units.suffix(Quantity::Inertia)).to_string(),
    );
    for r in inertia_readings(kg_mm2, units) {
        g = g.child(copy_row(st, s, r.label, r.value));
    }
    g.child(
        div()
            .pt(crate::kit::dense(2.))
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(c(t.ui.text_faint))
            .child(words::P_PRINCIPAL_L_ALONG_X_Y.text()),
    )
}

// ------------------------------------------------------------- section

/// The banner (`view_banners`) while the flat pattern is asked for and a sheet will not
/// lie flat: what shows is the folded part, and why, for as long as it is so. Sheet Checks lights where.
pub fn folded_pill(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let d = state.active()?;
    let why = d.flat_refused()?;
    let checking = d.evaluate.panel == Some(EvalPanel::SheetChecks);
    let id = "folded-sheet-checks";
    let cmd = "evaluate.sheet_checks";
    let label = cad_words::ui::sheet_view::SHEET_CHECKS.text();
    let button = (!checking).then(|| {
        let el = crate::controls::small_button(id, t, label, true).on_click(command(
            state_entity,
            cmd,
            Value::Null,
        ));
        crate::kit::unless_refused(id, cmd, el, t)
    });
    Some(
        div()
            .min_h(px(32.))
            .max_w(px(720.))
            .px(px(12.))
            .py(px(5.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.warning))
            .text_size(px(12.5))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(cad_words::ui::sheet_view::SHOWN_FOLDED.text()),
            )
            .child(
                div()
                    .min_w_0()
                    .text_color(c(t.ui.text_muted))
                    .child(why.to_string()),
            )
            .children(button)
            .into_any_element(),
    )
}

/// The Section tool's card and keys while it runs, a
/// part's tool's card as Reference Image's is: the plane it cuts at in a
/// pick box (any plane of the model or a flat face, clicked in the view or
/// the tree), its offset and Flip, Tilt and Turn, Fast or Precise; OK and
/// Cancel with the keys, bottom right.
pub fn section_tool(state_entity: &Entity<AppState>, state: &AppState) -> Vec<AnyElement> {
    use crate::feature_overlay::{tool_card, tool_card_at, tool_section};
    let t = &state.theme;
    let Some(d) = state.active() else {
        return vec![];
    };
    if d.feature_tool.is_some() || !matches!(d.mode, Mode::Model) || !d.section_tool_open() {
        return vec![];
    }
    d.pane.tab_order.begin(SECTION_FORM);
    let editing = d.evaluate.section_tool.as_ref().and_then(|x| x.editing);
    let title = match editing.and_then(|id| d.kept_sections.get(id)) {
        Some(k) => words::section_view_name(&k.name).to_string(),
        None => words::SECTION_VIEW.text().to_owned(),
    };
    let mut card = tool_card(
        state_entity,
        state,
        "section-view",
        title,
        editing.is_some(),
        None,
    );
    let s = d.evaluate.section.as_ref();

    // the plane, in a pick box (every tool's input)
    let entry: Vec<String> = s.map(|s| s.label(d)).into_iter().collect();
    let planes = crate::pick_box::pick_box("section-plane")
        .active(true)
        .empty(
            words::SELECT_A_PLANE_OR_A_FLAT_FACE.text(),
            words::NONE_YET.text(),
        )
        .entries(entry.len(), |i| {
            crate::pick_box::PickEntry::new("section-plane", i, entry[i].clone())
                .remove_cmd("evaluate.section_unpick", Value::Null)
        });
    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "section.plane",
        words::PLANE.text(),
        div().child(planes.render(state_entity, t)),
    ));
    let Some(s) = s else {
        return vec![tool_card_at(state, card), section_keys(state_entity, state)];
    };

    // how far along it, and which side goes
    let offset = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .child(section_field(
            state_entity,
            t,
            d,
            SectionField::Offset,
            s.offset,
        ))
        .child(action(
            state_entity,
            t,
            "section-flip",
            words::FLIP.text(),
            "evaluate.section_flip",
            words::CUT_AWAY_THE_OTHER_SIDE.text(),
        ));
    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "section.offset",
        words::OFFSET.text(),
        offset,
    ));

    // tilted about its own axes, as its gizmo's rings turn it
    let angle_row = |label: &'static str, which: usize| {
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .child(
                div()
                    .flex_none()
                    .w(crate::kit::dense(68.))
                    .text_color(c(t.ui.text_muted))
                    .child(label),
            )
            .child(section_field(
                state_entity,
                t,
                d,
                SectionField::Tilt(which),
                s.tilt[which],
            ))
    };
    let tilt = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(4.))
        .child(angle_row(words::TILT.text(), 0))
        .child(angle_row(words::TURN.text(), 1))
        .child(note(t, words::OR_DRAG_THE_ARROW_AND_RINGS.text(), false));
    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "section.tilt",
        words::TILT.text(),
        tilt,
    ));

    // Fast or Precise, one of two
    use cad_core::section_views::SectionMode;
    let st = state_entity.clone();
    let modes = segmented(
        "section-mode",
        t,
        Tone::Accent,
        vec![
            Segment::new(SectionMode::Fast, words::FAST.text())
                .tip(words::THE_VIEW_CUTS_THE_MODEL_AT.text()),
            Segment::new(SectionMode::Precise, words::PRECISE.text())
                .tip(words::EACH_SOLID_IS_CUT_ITS_CUT.text()),
        ],
        Some(&s.mode),
        move |m: SectionMode, _, cx| {
            let mode = m.id();
            st.update(cx, |s, cx| {
                s.run("evaluate.section_mode", json!({ "mode": mode }));
                cx.notify();
            });
        },
    );
    card = card.child(tool_section(
        state_entity,
        state,
        t,
        "section.display",
        words::DISPLAY.text(),
        div().child(modes),
    ));
    vec![tool_card_at(state, card), section_keys(state_entity, state)]
}

/// The Section tool's keys, bottom right: OK, faint while it has nothing
/// to cut at, and Cancel.
fn section_keys(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let keys: Vec<(&'static str, Option<String>)> = vec![
        (
            cad_words::app::OK.text(),
            Some(crate::command_bar::OK_KEYS.text().to_owned()),
        ),
        (
            cad_words::app::CANCEL.text(),
            state.key_label("selection.clear"),
        ),
        (words::DRAG_THE_ARROW_OR_A_RING.text(), None),
    ];
    crate::feature_overlay::keys_card(
        state_entity,
        &state.theme,
        &keys,
        "evaluate.section_accept",
        "evaluate.section_cancel",
        state.section_ok_waits().map(|w| w.text().to_owned()),
    )
}

fn draft(state_entity: &Entity<AppState>, t: &Theme, d: &OpenDocument) -> Div {
    let out = div().flex().flex_col();
    let Some(a) = &d.evaluate.draft else {
        return out;
    };
    // the standard planes, one of three, as Section View's; a made plane,
    // a face or an edge shows by name under them
    let standard = |which: OriginPlane| {
        d.all_planes()
            .iter()
            .find(|p| p.standard == Some(which))
            .map(|p| p.name.clone())
    };
    let chosen = match &a.pull {
        PullRef::Plane(name) => OriginPlane::ALL
            .into_iter()
            .find(|w| standard(*w).as_ref() == Some(name)),
        PullRef::Fixed { .. } => None,
    };
    let names: Vec<_> = OriginPlane::ALL
        .into_iter()
        .map(|w| (w, standard(w)))
        .collect();
    let st = state_entity.clone();
    let planes = segmented(
        "draft-planes",
        t,
        Tone::Accent,
        OriginPlane::ALL
            .into_iter()
            .map(|w| {
                let label = match w {
                    OriginPlane::Front => words::FRONT.text(),
                    OriginPlane::Top => words::TOP.text(),
                    OriginPlane::Right => words::RIGHT.text(),
                };
                Segment::new(w, label)
                    .tip(words::pull_square_to_the_display_name(&w.shown_name()).to_string())
            })
            .collect(),
        chosen.as_ref(),
        move |w, _, cx| {
            let Some(name) = names
                .iter()
                .find(|(x, _)| *x == w)
                .and_then(|(_, n)| n.clone())
            else {
                return;
            };
            st.update(cx, |s, cx| {
                s.run("evaluate.draft_pull", json!({ "plane": name.as_str() }));
                cx.notify();
            });
        },
    );
    let mut pull = group(t, words::DIRECTION_OF_PULL.text()).child(planes);
    if chosen.is_none() {
        pull = pull.child(value_row(t, words::ALONG.text(), a.label(d)));
    }
    let towards = a.direction(d).map_or_else(String::new, direction_text);
    pull = pull
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(div().flex_1().min_w_0().child(value_row(
                    t,
                    words::PULLS_TOWARDS.text(),
                    towards,
                )))
                .child(action(
                    state_entity,
                    t,
                    "draft-reverse",
                    words::REVERSE.text(),
                    "evaluate.draft_reverse",
                    words::PULL_THE_OTHER_WAY.text(),
                )),
        )
        .child(note(t, words::OR_CLICK_A_PLANE_A_FLAT.text(), false));
    let angle = group(t, words::DRAFT_ANGLE.text()).child(div().flex().items_center().child(
        section_field(state_entity, t, d, SectionField::DraftAngle, a.angle),
    ));
    // the key: what each colour in the view says
    let key_row = |colour: cad_theme::Rgba, label: &'static str, says: &'static str| {
        div()
            .flex()
            .items_start()
            .gap(crate::kit::dense(8.))
            .py(crate::kit::dense(2.))
            .child(
                div()
                    .flex_none()
                    .mt(px(2.))
                    .size(crate::kit::dense(12.))
                    .rounded(crate::kit::radius(3.))
                    .bg(c(colour)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().text_color(c(t.ui.text_strong)).child(label))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .line_height(px(16.))
                            .text_color(c(t.ui.text_muted))
                            .child(says),
                    ),
            )
    };
    let key = group(t, words::FACES.text())
        .child(key_row(
            t.cad.draft_positive,
            words::POSITIVE_DRAFT.text(),
            words::ALONG_THE_PULL_BY_THE_ANGLE.text(),
        ))
        .child(key_row(
            t.cad.draft_requires,
            words::REQUIRES_DRAFT.text(),
            words::WITHIN_THE_ANGLE_OF_SQUARE_TO.text(),
        ))
        .child(key_row(
            t.cad.draft_negative,
            words::NEGATIVE_DRAFT.text(),
            words::AGAINST_THE_PULL_BY_THE_ANGLE.text(),
        ));
    let off = div()
        .px(crate::kit::dense(12.))
        .pt(crate::kit::dense(8.))
        .border_t_1()
        .border_color(c(t.ui.border))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .child(
            div()
                .flex_1()
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(c(t.ui.text_muted))
                .child(words::STAYS_ON_WHEN_THIS_CLOSES.text()),
        )
        .child(action(
            state_entity,
            t,
            "draft-off",
            words::TURN_OFF.text(),
            "evaluate.draft_analysis",
            words::THE_PART_IN_ITS_LOOK_AGAIN.text(),
        ));
    out.child(pull).child(angle).child(key).child(off)
}

/// A direction as the panel says it: the axis it runs along ("+Z"), else
/// its three parts.
fn direction_text(v: glam::DVec3) -> String {
    let axis = [("X", v.x), ("Y", v.y), ("Z", v.z)]
        .into_iter()
        .find(|(_, c)| (c.abs() - 1.0).abs() < 1e-6);
    match axis {
        Some((a, c)) => format!("{}{a}", if c > 0.0 { "+" } else { "\u{2212}" }),
        None => Shown::list([
            Units::MM.number(v.x, Quantity::Number),
            Units::MM.number(v.y, Quantity::Number),
            Units::MM.number(v.z, Quantity::Number),
        ])
        .to_string(),
    }
}

// ---------------------------------------------------------- Bend Data

/// A number a click types over (`PartField`), with its unit: a rule's in Bend Data.
#[allow(clippy::too_many_arguments)]
pub(crate) fn rule_field(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    key: String,
    target: PartField,
    value: String,
    unit: String,
    cmd: &'static str,
    args: Value,
) -> impl IntoElement {
    d.pane
        .tab_order
        .add(EVALUATE_FORM, target.clone(), cmd, args.clone());
    let editing = d.pane.typing.as_ref().filter(|e| e.target == target);
    let cover = key.clone();
    let st = state_entity.clone();
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        &editing.map_or("".into(), |e| e.buf.shown()),
        MONO,
        11.5,
        crate::field_mouse::part_buf(),
        |_| {},
    );
    let typing_here = editing.is_some();
    let name = format!("field/{key}");
    let el = div()
        .id(gpui::SharedString::from(key))
        .children(crate::targets::mark(|| name))
        .relative()
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(24.))
        .flex()
        .items_center()
        .px(crate::kit::dense(8.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if editing.is_some() {
            t.ui.accent
        } else {
            t.ui.border
        }))
        .font_family(MONO)
        .text_size(px(11.5))
        .text_color(c(t.ui.text_strong))
        .cursor(gpui::CursorStyle::IBeam)
        .map(|el| match editing {
            Some(e) => el
                .child(crate::part_panels::edit_probe(d))
                .child(mouse.wrap(crate::drawing_panels::typed_text(t, &e.buf))),
            None => el
                .hover(|s| s.border_color(c(t.ui.border_strong)))
                .child(div().flex_1().min_w_0().truncate().child(value)),
        })
        .child(
            div()
                .flex_none()
                .pl(crate::kit::dense(6.))
                .text_color(c(t.ui.text_faint))
                .child(unit),
        );
    if typing_here {
        return mouse.on(el);
    }
    let el = el.on_mouse_down(MouseButton::Left, move |_, _, cx| {
        cx.stop_propagation();
        st.update(cx, |s, cx| {
            let typing = s
                .active()
                .and_then(|d| d.pane.typing.as_ref())
                .is_some_and(|e| e.target == target);
            if !typing {
                s.commit_typing();
                s.run(cmd, args.clone());
            }
            cx.notify();
        })
    });
    crate::kit::unless_refused(cover, cmd, el, t)
}

/// What would come back wrong from the shop, and the limits it is held to.
fn sheet_checks(state_entity: &Entity<AppState>, t: &Theme, d: &OpenDocument) -> Div {
    use crate::sheet_checks::{Limit, limit_words};
    let out = div().flex().flex_col();
    let Some(r) = &d.evaluate.checks else {
        let said = match &d.evaluate.checks_error {
            Some(e) => note(t, crate::kit::Said::said(e), true),
            None => note(t, words::READING_THE_SHEET.text(), false),
        };
        return out.child(group(t, words::SHEET_CHECKS.text()).child(said));
    };
    if r.bodies.is_empty() {
        return out.child(group(t, words::SHEET_CHECKS.text()).child(note(
            t,
            words::NO_BODY_HERE_IS_SHEET_METAL.text(),
            false,
        )));
    }
    let mut out = out;
    for (index, sheet) in r.bodies.iter().enumerate() {
        let label = d
            .bodies()
            .iter()
            .find(|b| b.name == sheet.body)
            .map_or_else(|| words::SHEET.text().to_owned(), |b| b.label.clone());
        let count = sheet.findings.len();
        let mut list = group(
            t,
            match count {
                0 => words::label_nothing_to_look_at(&label).to_string(),
                n => words::label_n_to_look_at(&label, &n).to_string(),
            },
        );
        if let Some(why) = &sheet.refused {
            list = list.child(note(
                t,
                words::it_could_not_be_read_why(why.clone()).to_string(),
                true,
            ));
        } else if count == 0 {
            list = list.child(note(
                t,
                crate::sheet_checks::looked_at(sheet.bends, sheet.holes),
                false,
            ));
        }
        for (i, f) in sheet.findings.iter().enumerate() {
            let chosen = d.evaluate.check_chosen == Some((index, i));
            list = list.child(
                div()
                    .id(gpui::SharedString::from(format!("check-{index}-{i}")))
                    .px(crate::kit::dense(4.))
                    .py(crate::kit::dense(3.))
                    .rounded(crate::kit::radius(5.))
                    .cursor_pointer()
                    .when(chosen, |el| el.bg(c(t.ui.bg_selected)))
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .on_click(command(
                        state_entity,
                        "evaluate.check_select",
                        json!({ "body": index, "finding": i }),
                    ))
                    .child(note(t, f.message.to_string(), true)),
            );
        }
        out = out.child(list);
    }
    // the limits, of the part: each says its rule, or that it was typed
    let first = &r.bodies[0];
    let mut limits = group(t, words::LIMITS.text());
    for which in Limit::ALL {
        let typed = which.typed(&r.limits);
        let words = limit_words(which, typed, first);
        let shown = typed.map_or_else(
            || which.shown(first, d.units),
            |v| d.units.number(v, Quantity::Length),
        );
        let line = div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(4.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_color(c(t.ui.text))
                            .child(which.label()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(14.))
                            .text_color(c(t.ui.text_faint))
                            .child(words),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .w(crate::kit::dense(84.))
                    .flex()
                    .child(rule_field(
                        state_entity,
                        t,
                        d,
                        format!("sheet-limit-{}", which.word()),
                        PartField::SheetLimit(which),
                        shown.to_string(),
                        d.units.suffix(Quantity::Length),
                        "evaluate.sheet_limit",
                        json!({ "which": which.word() }),
                    )),
            );
        limits = limits.child(if typed.is_some() {
            line.child(row_cross(
                state_entity,
                t,
                format!("sheet-limit-clear-{}", which.word()),
                "evaluate.sheet_limit_clear",
                json!({ "which": which.word() }),
            ))
        } else {
            line.child(div().flex_none().w(crate::kit::dense(18.)))
        });
    }
    out.child(limits)
}

/// A heading among a table list's rows.
fn list_label(t: &Theme, text: String) -> Div {
    div()
        .pt(crate::kit::dense(4.))
        .text_size(px(11.))
        .text_color(c(t.ui.text_faint))
        .truncate()
        .child(text)
}

/// A kept table to take, its figures in its tooltip's words; with `forget`, an × that
/// deletes it. A click takes a copy for this part, which is all anything here changes.
#[allow(clippy::too_many_arguments)]
fn table_choice(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    name: String,
    on: bool,
    tip: String,
    take: Value,
    forget: Option<Value>,
) -> Div {
    let theme = t.clone();
    let tip = gpui::SharedString::from(tip);
    let row = div()
        .id(gpui::SharedString::from(format!("table-{id}")))
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .min_h(crate::kit::dense(22.))
        .px(crate::kit::dense(6.))
        .rounded(crate::kit::radius(5.))
        .cursor_pointer()
        .text_color(c(if on { t.ui.accent } else { t.ui.text }))
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .on_click(command(state_entity, "evaluate.sheet_table", take))
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .child(div().flex_1().min_w_0().truncate().child(name.clone()));
    let out = div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(2.))
        .child(
            crate::kit::unless_refused(format!("table-{id}"), "evaluate.sheet_table", row, t)
                .named(|| format!("table/{name}")),
        );
    match forget {
        Some(args) => out.child(
            row_cross(
                state_entity,
                t,
                format!("table-forget-{id}"),
                "evaluate.table_forget",
                args,
            )
            .into_any_element(),
        ),
        None => out,
    }
}

/// A row's small ×.
pub(crate) fn row_cross(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    cmd: &'static str,
    args: Value,
) -> impl IntoElement {
    let cover = id.clone();
    let el = div()
        .id(gpui::SharedString::from(id))
        .flex_none()
        .w(crate::kit::dense(18.))
        .h(crate::kit::dense(18.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(4.))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic("x", 11., t.ui.text_faint))
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(command(state_entity, cmd, args));
    crate::kit::unless_refused(cover, cmd, el, t)
}

/// A button on a line of its own; greyed with why, where it cannot be used.
pub(crate) fn table_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: String,
    label: String,
    (cmd, args): (&'static str, Value),
    tip: String,
    why_not: Option<String>,
) -> impl IntoElement {
    let theme = t.clone();
    let can = why_not.is_none();
    let tip = gpui::SharedString::from(why_not.unwrap_or(tip));
    let name = format!("button/{label}");
    let cover = id.clone();
    let el = div()
        .id(gpui::SharedString::from(id))
        .flex_none()
        .self_start()
        .h(crate::kit::dense(24.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border))
        .text_color(c(if can { t.ui.text } else { t.ui.text_faint }))
        .grows_to_text()
        .child(label)
        .on_mouse_down(MouseButton::Left, stop)
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .when(can, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .on_click(command(state_entity, cmd, args))
        });
    crate::kit::unless_refused(cover, cmd, el, t).named(|| name)
}

/// What a sheet can take a table from: a material's, one of the user's own, one of the
/// organisation's, or a new one.
fn table_choices(
    state_entity: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    d: &OpenDocument,
    sheet: &cad_protocol::methods::part::SheetBends,
    mut head: Div,
) -> Div {
    use crate::sheet_bends::tabled_materials;
    use cad_core::sheet_metal::{BendRule, TableFrom};
    let body = sheet.body.as_str().to_owned();
    let (chosen, from) = match &sheet.rule {
        BendRule::Material { name, from, .. } => (Some(name.as_str()), from.as_ref()),
        _ => (None, None),
    };
    let source_of = |source: &str| {
        if source.is_empty() {
            words::WHERE_ITS_FIGURES_COME_FROM_IS.text().to_owned()
        } else {
            source.to_owned()
        }
    };
    head = head.child(list_label(t, words::FROM_A_MATERIAL.text().to_owned()));
    for (name, table) in tabled_materials(d) {
        let on = from.is_none() && chosen == Some(name.as_str());
        head = head.child(table_choice(
            state_entity,
            t,
            format!("{body}-material-{name}"),
            name.clone(),
            on,
            source_of(table.source()),
            json!({ "body": body, "material": name }),
            None,
        ));
    }
    if !state.library.bend_tables.is_empty() {
        head = head.child(list_label(t, words::MY_TABLES.text().to_owned()));
        for kept in &state.library.bend_tables {
            let on = matches!(from, Some(TableFrom::Library { id }) if *id == kept.id);
            head = head.child(table_choice(
                state_entity,
                t,
                format!("{body}-mine-{}", kept.id),
                kept.name.clone(),
                on,
                source_of(kept.table.source()),
                json!({ "body": body, "mine": kept.id }),
                Some(json!({ "mine": kept.id })),
            ));
        }
    }
    if let Some(org) = state.pdm.org_name() {
        head = head.child(list_label(t, words::org_s_tables(&org).to_string()));
        if state.pdm.bend_tables.is_empty() {
            head = head.child(note(t, words::NONE_YET.text(), false));
        }
        for kept in &state.pdm.bend_tables {
            let id = kept.id.0.to_string();
            let on = matches!(from, Some(TableFrom::Shared { id: i, .. }) if *i == id);
            head = head.child(table_choice(
                state_entity,
                t,
                format!("{body}-shared-{id}"),
                kept.body.name.clone(),
                on,
                words::revision_revision_source(&kept.revision, &source_of(&kept.body.source))
                    .to_string(),
                json!({ "body": body, "shared": id }),
                state.pdm.org_admin().then(|| json!({ "shared": id })),
            ));
        }
    }
    head = head.child(list_label(t, words::OR.text().to_owned()));
    head.child(table_choice(
        state_entity,
        t,
        format!("{body}-new"),
        words::NEW_TABLE.text().to_owned(),
        false,
        words::TYPE_ITS_FIGURES_THEN_KEEP_IT.text().to_owned(),
        json!({ "body": body, "new": true }),
        None,
    ))
}

/// The sheet's own copy of its table: its name, where its figures come from, how it stands
/// against what it came from, and each figure a field.
fn table_copy(
    state_entity: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    d: &OpenDocument,
    sheet: &cad_protocol::methods::part::SheetBends,
    asked: bool,
    mut head: Div,
) -> Div {
    use crate::sheet_bends::short;
    use crate::sheet_tables::{Column, Stands, stands};
    use cad_core::sheet_metal::{BendRule, Between, TableFrom};
    let BendRule::Material { name, table, from } = &sheet.rule else {
        return head;
    };
    let body = sheet.body.as_str().to_owned();
    let org = state.pdm.org_name();
    let org_word = org.unwrap_or(pdm!()).to_owned();
    let shared = org.map(|_| state.pdm.bend_tables.as_slice());
    let stood = stands(name, table, from.as_ref(), &state.library, shared);
    if !asked {
        head = head.child(table_button(
            state_entity,
            t,
            format!("table-choose-{body}"),
            words::CHOOSE_A_TABLE.text().to_owned(),
            (
                "evaluate.sheet_rule",
                json!({ "body": body, "rule": "table" }),
            ),
            words::TAKE_A_TABLE_FROM_A_MATERIAL.text().to_owned(),
            None,
        ));
    }
    head = head.child(rule_field(
        state_entity,
        t,
        d,
        format!("table-name-{body}"),
        PartField::TableName {
            body: sheet.body.clone(),
        },
        name.clone(),
        String::new(),
        "evaluate.table_name",
        json!({ "body": body }),
    ));
    // where its figures come from, in full: nobody should cut metal on a number they
    // cannot trace
    let typing_source = matches!(
        d.pane.typing.as_ref().map(|e| &e.target),
        Some(PartField::TableSource { body: b }) if b == &sheet.body
    );
    if typing_source {
        head = head.child(rule_field(
            state_entity,
            t,
            d,
            format!("table-source-{body}"),
            PartField::TableSource {
                body: sheet.body.clone(),
            },
            table.source().to_owned(),
            String::new(),
            "evaluate.table_source",
            json!({ "body": body }),
        ));
    } else {
        let said = table.source();
        let theme = t.clone();
        head = head.child(crate::kit::unless_refused(
            format!("table-source-{body}"),
            "evaluate.table_source",
            div()
                .id(gpui::SharedString::from(format!("table-source-{body}")))
                .cursor_pointer()
                .rounded(crate::kit::radius(5.))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .on_mouse_down(MouseButton::Left, stop)
                .on_click(command(
                    state_entity,
                    "evaluate.table_source",
                    json!({ "body": body }),
                ))
                .tooltip(move |_, cx| {
                    Tooltip::view(
                        words::CLICK_TO_SAY_WHERE_ITS_FIGURES.text(),
                        None,
                        &theme,
                        cx,
                    )
                })
                .child(if said.is_empty() {
                    note(t, words::SOURCE_NOT_SAID_CLICK_TO_SAY.text(), true)
                } else if table.strays_from_source() {
                    note(t, words::changed_by_hand_from(&said).to_string(), true)
                } else {
                    note(t, words::source_said(&said).to_string(), false)
                }),
            t,
        ));
    }
    // how it stands
    let (words, behind) = match &stood {
        Stands::Unkept => (
            words::A_CHANGE_HERE_APPLIES_ONLY_TO.text().to_owned(),
            false,
        ),
        Stands::Mine => (words::AS_IT_IS_IN_MY_TABLES.text().to_owned(), false),
        Stands::MineChanged => (words::CHANGED_FROM_MY_TABLES.text().to_owned(), false),
        Stands::MineGone => (words::NO_LONGER_IN_MY_TABLES_THIS.text().to_owned(), false),
        Stands::Shared { revision } => (
            words::revision_revision_in_org_word(&org_word, &revision).to_string(),
            false,
        ),
        Stands::SharedChanged { revision } => (
            words::changed_from_revision_revision_in_org(&org_word, &revision).to_string(),
            false,
        ),
        Stands::SharedBehind { revision, latest } => (
            words::org_word_has_revision_latest_this(&latest, &org_word, &revision).to_string(),
            true,
        ),
        Stands::SharedGone { revision } => (
            words::revision_revision_since_deleted_from_org(&org_word, &revision).to_string(),
            false,
        ),
        Stands::SharedUnknown { revision } => (
            words::revision_revision_from_imbrex_sign_in(&revision).to_string(),
            false,
        ),
    };
    head = head.child(note(t, words, behind));
    // what can be done with it
    let mut buttons = div().flex().flex_wrap().gap(crate::kit::dense(4.));
    if !matches!(
        stood,
        Stands::Mine
            | Stands::SharedChanged { .. }
            | Stands::Shared { .. }
            | Stands::SharedBehind { .. }
    ) {
        let update = matches!(stood, Stands::MineChanged);
        buttons = buttons.child(table_button(
            state_entity,
            t,
            format!("table-keep-{body}"),
            if update {
                words::SAVE_TO_MY_TABLES.text()
            } else {
                words::ADD_TO_MY_TABLES.text()
            }
            .to_owned(),
            ("evaluate.table_keep", json!({ "body": body })),
            words::KEEP_THIS_TABLE_IN_YOUR_LIBRARY.text().to_owned(),
            None,
        ));
    }
    if let Some(org) = org {
        let admin = state.pdm.org_admin();
        let why_not = (!admin).then(|| words::only_an_admin_of_org_changes(&org).to_string());
        match &stood {
            Stands::Shared { .. } => {}
            Stands::SharedBehind { latest, .. } => {
                let Some(TableFrom::Shared { id, .. }) = from else {
                    return head;
                };
                buttons = buttons.child(table_button(
                    state_entity,
                    t,
                    format!("table-take-{body}"),
                    words::take_revision_latest(&latest).to_string(),
                    (
                        "evaluate.sheet_table",
                        json!({ "body": body, "shared": id }),
                    ),
                    words::THIS_PARTS_FLAT_CHANGES_TO_THE.text().to_owned(),
                    None,
                ));
            }
            Stands::SharedChanged { revision } => {
                buttons = buttons.child(table_button(
                    state_entity,
                    t,
                    format!("table-share-{body}"),
                    words::save_as_revision_revision(&(revision + 1)).to_string(),
                    ("evaluate.table_share", json!({ "body": body })),
                    words::everyone_in_org_sees_the_new(&org).to_string(),
                    why_not,
                ));
            }
            _ => {
                buttons = buttons.child(table_button(
                    state_entity,
                    t,
                    format!("table-share-{body}"),
                    words::share_in_org(&org).to_string(),
                    ("evaluate.table_share", json!({ "body": body })),
                    words::everyone_in_org_can_take_this(&org).to_string(),
                    why_not,
                ));
            }
        }
    }
    head = head.child(buttons);
    if table.between() == Between::Log {
        head = head.child(note(t, words::BETWEEN_ROWS_K_FOLLOWS_LG_R.text(), false));
    }
    if table.rows().len() == 1 {
        head = head.child(note(t, words::ONE_ROW_THIS_K_AT_ANY.text(), false));
    }
    // each figure a field
    let label = |text: &'static str| {
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(11.))
            .text_color(c(t.ui.text_faint))
            .child(text)
    };
    head = head.child(
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(4.))
            .child(label(words::THICKNESS.text()))
            .child(label("r/t"))
            .child(label("K"))
            .child(div().flex_none().w(crate::kit::dense(18.))),
    );
    let can_remove = table.rows().len() > 1;
    for (i, row) in table.rows().iter().enumerate() {
        let cell = |column: Column, value: String, unit: String| {
            rule_field(
                state_entity,
                t,
                d,
                format!("table-{}-{body}-{i}", column.word()),
                PartField::TableCell {
                    body: sheet.body.clone(),
                    row: i,
                    column,
                },
                value,
                unit,
                "evaluate.table_cell",
                json!({ "body": body, "row": i, "column": column.word() }),
            )
        };
        let thickness = if row.thickness > 0.0 {
            d.units.number(row.thickness, Quantity::Length).to_string()
        } else {
            words::ANY.text().to_owned()
        };
        let line = div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(4.))
            .child(cell(
                Column::Thickness,
                thickness,
                d.units.suffix(Quantity::Length),
            ))
            .child(cell(
                Column::RadiusOverThickness,
                short(row.r_over_t).to_string(),
                String::new(),
            ))
            .child(cell(Column::K, short(row.k).to_string(), String::new()));
        head = head.child(if can_remove {
            line.child(row_cross(
                state_entity,
                t,
                format!("table-remove-{body}-{i}"),
                "evaluate.table_remove_row",
                json!({ "body": body, "row": i }),
            ))
        } else {
            line.child(div().flex_none().w(crate::kit::dense(18.)))
        });
    }
    head.child(table_button(
        state_entity,
        t,
        format!("table-add-{body}"),
        words::ADD_ROW.text().to_owned(),
        ("evaluate.table_add_row", json!({ "body": body })),
        words::ONE_MORE_ROW_TO_TYPE_OVER.text().to_owned(),
        None,
    ))
}

/// A line of a bend table: a column each, the first taking what is left.
fn bend_columns(t: &Theme, cells: [String; 6]) -> Div {
    let [number, angle, radius, k, allowance, deduction] = cells;
    let cell = |text: String, w: f32| {
        div()
            .flex_none()
            .w(crate::kit::dense(w))
            .truncate()
            .child(text)
    };
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(4.))
        .font_family(MONO)
        .text_size(px(11.))
        .text_color(c(t.ui.text))
        .child(div().flex_1().min_w_0().truncate().child(number))
        .child(cell(angle, 44.))
        .child(cell(radius, 32.))
        .child(cell(k, 36.))
        .child(cell(allowance, 36.))
        .child(cell(deduction, 36.))
}

fn bends(state_entity: &Entity<AppState>, state: &AppState, t: &Theme, d: &OpenDocument) -> Div {
    use crate::sheet_bends::{Typed, short, source_words};
    use cad_core::sheet_metal::BendRule;
    let out = div().flex().flex_col();
    let Some(r) = &d.evaluate.bends else {
        let said = match &d.evaluate.bends_error {
            Some(e) => note(t, crate::kit::Said::said(e), true),
            None => note(t, words::READING_THE_BENDS.text(), false),
        };
        return out.child(group(t, words::BENDS.text()).child(said));
    };
    if r.bodies.is_empty() {
        return out.child(group(t, words::BENDS.text()).child(note(
            t,
            words::NO_BODY_HERE_IS_SHEET_METAL.text(),
            false,
        )));
    }
    let run = |cmd: &'static str, args: Value| command(state_entity, cmd, args);
    let mut out = out;
    for sheet in &r.bodies {
        let label = d
            .bodies()
            .iter()
            .find(|b| b.name == sheet.body)
            .map_or_else(|| words::SHEET.text().to_owned(), |b| b.label.clone());
        let body = sheet.body.as_str().to_owned();
        // what its bends follow: on its Base Flange, unless this is a copy of it
        let mut head = group(
            t,
            words::label_thickness_thick(&label, d.units.show(sheet.thickness, Quantity::Length))
                .to_string(),
        );
        let asked = d.evaluate.table_asked.as_ref() == Some(&sheet.body);
        let kind = if asked || matches!(sheet.rule, BendRule::Material { .. } | BendRule::Table(_))
        {
            "table"
        } else {
            Typed::of_rule(&sheet.rule).map_or("k", Typed::word)
        };
        if sheet.rule_on.is_some() {
            let st = state_entity.clone();
            let of = body.clone();
            head = head.child(crate::kit::unless_refused(
                format!("sheet-rule-{body}"),
                "evaluate.sheet_rule",
                segmented(
                    format!("sheet-rule-{body}"),
                    t,
                    Tone::Accent,
                    vec![
                        Segment::new("k", "K").tip(words::ONE_K_FACTOR_FOR_ITS_BENDS.text()),
                        Segment::new("table", words::TABLE.text())
                            .tip(words::K_BY_THICKNESS_AND_BEND_RADIUS.text()),
                        Segment::new("allowance", words::ALLOWANCE.text())
                            .tip(words::A_BEND_ALLOWANCE_TYPED_A_LENGTH.text()),
                        Segment::new("deduction", words::DEDUCTION.text())
                            .tip(words::A_BEND_DEDUCTION_TYPED_A_LENGTH.text()),
                    ],
                    Some(&kind),
                    move |w, _, cx| {
                        let args = json!({ "body": of, "rule": w });
                        st.update(cx, |s, cx| {
                            s.run("evaluate.sheet_rule", args);
                            cx.notify();
                        });
                    },
                ),
                t,
            ));
            if asked {
                head = table_choices(state_entity, state, t, d, sheet, head);
            }
            if matches!(sheet.rule, BendRule::Material { .. }) {
                head = table_copy(state_entity, state, t, d, sheet, asked, head);
            } else if !asked
                && let (Some(which), Some(value)) =
                    (Typed::of_rule(&sheet.rule), Typed::value_of(&sheet.rule))
            {
                head = head.child(rule_field(
                    state_entity,
                    t,
                    d,
                    format!("sheet-value-{body}"),
                    PartField::SheetValue {
                        body: sheet.body.clone(),
                        kind: which,
                    },
                    which.shown(value, d.units).to_string(),
                    which.unit(d.units),
                    "evaluate.sheet_value",
                    json!({ "body": body }),
                ));
            }
            // a kind chosen and not yet typed
            if let Some(PartField::SheetValue { body: b, kind: k }) =
                d.pane.typing.as_ref().map(|e| &e.target)
                && b == &sheet.body
                && Typed::of_rule(&sheet.rule) != Some(*k)
            {
                head = head.child(rule_field(
                    state_entity,
                    t,
                    d,
                    format!("sheet-value-new-{body}"),
                    PartField::SheetValue {
                        body: sheet.body.clone(),
                        kind: *k,
                    },
                    String::new(),
                    k.unit(d.units),
                    "evaluate.sheet_value",
                    json!({ "body": body }),
                ));
            }
        } else {
            head = head.child(note(
                t,
                words::its_bends_follow_words_changed_on(sheet.rule.words()).to_string(),
                false,
            ));
        }
        out = out.child(head);
        // every bend
        let mut list = group(
            t,
            match sheet.bends.len() {
                0 => words::NO_BENDS.text().to_owned(),
                n => words::n_bends(&n).to_string(),
            },
        );
        if !sheet.bends.is_empty() {
            // in line with the rows under it, which are inset to light up
            let head = div()
                .px(crate::kit::dense(4.))
                .text_color(c(t.ui.text_faint));
            list = list.child(head.child(bend_columns(
                t,
                [
                    "#".into(),
                    words::ANGLE.text().into(),
                    "R".into(),
                    "K".into(),
                    words::BA.text().into(),
                    words::BD.text().into(),
                ],
            )));
        }
        for (i, bend) in sheet.bends.iter().enumerate() {
            let chosen = d.evaluate.bend_chosen == Some(bend.id);
            let dash = || "\u{2014}".to_owned();
            let l = bend.length.as_ref();
            let cells = [
                format!(
                    "{}{}",
                    i + 1,
                    if bend.own.is_some() { " \u{2022}" } else { "" }
                ),
                d.units.show(bend.angle, Quantity::Angle).to_string(),
                d.units.number(bend.radius, Quantity::Length).to_string(),
                l.map_or_else(dash, |l| short(l.k).to_string()),
                l.map_or_else(dash, |l| {
                    d.units.number(l.allowance, Quantity::Length).to_string()
                }),
                l.and_then(|l| l.deduction)
                    .map_or_else(dash, |v| d.units.number(v, Quantity::Length).to_string()),
            ];
            let tip = gpui::SharedString::from(format!(
                "{}, {}",
                bend.made_by,
                source_words(bend, sheet)
            ));
            let theme = t.clone();
            list = list.child(
                div()
                    .id(gpui::SharedString::from(format!("bend-{}", bend.id)))
                    .min_h(crate::kit::dense(22.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .px(crate::kit::dense(4.))
                    .rounded(crate::kit::radius(5.))
                    .cursor_pointer()
                    .when(chosen, |el| el.bg(c(t.ui.bg_selected)))
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .on_click(run("evaluate.bend_select", json!({ "bend": bend.id })))
                    .when(!chosen, |el| {
                        el.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                    })
                    .child(bend_columns(t, cells)),
            );
            if let Some(problem) = &bend.problem {
                list = list.child(note(t, problem.to_string(), true));
            }
            if chosen {
                let which = match &bend.own {
                    None => "sheet",
                    Some(rule) => Typed::of_rule(rule).map_or("sheet", Typed::word),
                };
                let typing = match d.pane.typing.as_ref().map(|e| &e.target) {
                    Some(PartField::BendValue { bend: b, kind }) if *b == bend.id => Some(*kind),
                    _ => None,
                };
                let shown = typing.map_or(which, Typed::word);
                let st = state_entity.clone();
                let id = bend.id;
                let mut own = div()
                    .flex()
                    .flex_col()
                    .gap(crate::kit::dense(4.))
                    .px(crate::kit::dense(4.))
                    .pb(crate::kit::dense(4.))
                    .child(
                        div()
                            .text_color(c(t.ui.text_muted))
                            .text_size(px(11.))
                            .truncate()
                            .child(format!("{}, {}", bend.made_by, source_words(bend, sheet))),
                    )
                    .child(crate::kit::unless_refused(
                        format!("bend-rule-{id}"),
                        "evaluate.bend_rule",
                        segmented(
                            format!("bend-rule-{id}"),
                            t,
                            Tone::Subtle,
                            vec![
                                Segment::new("sheet", words::SHEET.text())
                                    .tip(words::IT_FOLLOWS_WHAT_THE_SHEETS_BENDS.text()),
                                Segment::new("k", "K").tip(words::A_K_FACTOR_FOR_THIS_BEND.text()),
                                Segment::new("allowance", words::BA.text())
                                    .tip(words::A_BEND_ALLOWANCE_FOR_THIS_BEND.text()),
                                Segment::new("deduction", words::BD.text())
                                    .tip(words::A_BEND_DEDUCTION_FOR_THIS_BEND.text()),
                            ],
                            Some(&shown),
                            move |w, _, cx| {
                                let args = json!({ "bend": id, "rule": w });
                                st.update(cx, |s, cx| {
                                    s.commit_typing();
                                    s.run("evaluate.bend_rule", args);
                                    cx.notify();
                                });
                            },
                        ),
                        t,
                    ));
                let field = typing.or_else(|| bend.own.as_ref().and_then(Typed::of_rule));
                if let Some(kind) = field {
                    let value = bend
                        .own
                        .as_ref()
                        .filter(|r| Typed::of_rule(r) == Some(kind))
                        .and_then(Typed::value_of)
                        .map_or_else(String::new, |v| kind.shown(v, d.units).to_string());
                    own = own.child(rule_field(
                        state_entity,
                        t,
                        d,
                        format!("bend-value-{id}"),
                        PartField::BendValue { bend: id, kind },
                        value,
                        kind.unit(d.units),
                        "evaluate.bend_value",
                        json!({ "bend": id }),
                    ));
                }
                list = list.child(own);
            }
        }
        out = out.child(list);
    }
    out
}

/// Which typed value a field is: Section View's, or Draft Analysis's
/// angle.
#[derive(Clone, Copy, PartialEq)]
enum SectionField {
    Offset,
    Tilt(usize),
    DraftAngle,
}

impl SectionField {
    fn target(self) -> PartField {
        match self {
            SectionField::Offset => PartField::SectionOffset,
            SectionField::Tilt(w) => PartField::SectionTilt(w),
            SectionField::DraftAngle => PartField::DraftAngle,
        }
    }
}

/// A one-off action: a button.
fn action(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    label: &'static str,
    cmd: &'static str,
    tip: &'static str,
) -> impl IntoElement {
    let theme = t.clone();
    let el = div()
        .id(id)
        .flex_none()
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(10.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border))
        .text_color(c(t.ui.text))
        .grows_to_text()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(label)
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(command(state_entity, cmd, Value::Null))
        .tooltip(move |_, cx| Tooltip::view(tip, None, &theme, cx));
    crate::kit::unless_refused(id, cmd, el, t)
}

/// The offset, Tilt or Turn, typed: the part pane's typing
/// (`PartField::SectionOffset`, `SectionTilt`), kept on Enter, Tab or a
/// click anywhere.
fn section_field(
    state_entity: &Entity<AppState>,
    t: &Theme,
    d: &OpenDocument,
    field: SectionField,
    value: f64,
) -> impl IntoElement {
    let target = field.target();
    let editing = d.pane.typing.as_ref().filter(|e| e.target == target);
    let st = state_entity.clone();
    let (id, unit, cmd, args) = match field {
        SectionField::Offset => (
            "section-offset",
            d.units.suffix(Quantity::Length),
            "evaluate.section_offset",
            Value::Null,
        ),
        SectionField::Tilt(0) => (
            "section-tilt",
            "°".to_owned(),
            "evaluate.section_tilt",
            json!({ "which": 0 }),
        ),
        SectionField::Tilt(_) => (
            "section-turn",
            "°".to_owned(),
            "evaluate.section_tilt",
            json!({ "which": 1 }),
        ),
        SectionField::DraftAngle => (
            "draft-angle",
            "°".to_owned(),
            "evaluate.draft_angle",
            Value::Null,
        ),
    };
    // Section View's are in its tool's card, Draft Analysis' in the panel
    let form = match field {
        SectionField::DraftAngle => EVALUATE_FORM,
        _ => SECTION_FORM,
    };
    d.pane
        .tab_order
        .add(form, target.clone(), cmd, args.clone());
    // typed: a press puts the caret where it lands, a drag selects
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        &editing.map_or("".into(), |e| e.buf.shown()),
        MONO,
        11.5,
        crate::field_mouse::part_buf(),
        |_| {},
    );
    let typing_here = editing.is_some();
    let el = div()
        .id(id)
        .relative()
        .flex_1()
        .min_w_0()
        .h(crate::kit::dense(26.))
        .flex()
        .items_center()
        .px(crate::kit::dense(8.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if editing.is_some() {
            t.ui.accent
        } else {
            t.ui.border
        }))
        .font_family(MONO)
        .text_size(px(11.5))
        .text_color(c(t.ui.text_strong))
        .cursor(gpui::CursorStyle::IBeam)
        .map(|el| match editing {
            Some(e) => el
                .child(crate::part_panels::edit_probe(d))
                .child(mouse.wrap(crate::drawing_panels::typed_text(t, &e.buf))),
            None => el.hover(|s| s.border_color(c(t.ui.border_strong))).child(
                div().flex_1().child(
                    d.units
                        .number(
                            value,
                            if matches!(field, SectionField::Offset) {
                                Quantity::Length
                            } else {
                                Quantity::Angle
                            },
                        )
                        .to_string(),
                ),
            ),
        })
        .child(
            div()
                .flex_none()
                .pl(crate::kit::dense(6.))
                .text_color(c(t.ui.text_faint))
                .child(unit),
        );
    if typing_here {
        return mouse.on(el);
    }
    el.on_mouse_down(MouseButton::Left, move |_, _, cx| {
        cx.stop_propagation();
        st.update(cx, |s, cx| {
            let typing = s
                .active()
                .and_then(|d| d.pane.typing.as_ref())
                .is_some_and(|e| e.target == target);
            if !typing {
                s.commit_typing();
                s.run(cmd, args.clone());
            }
            cx.notify();
        })
    })
}
