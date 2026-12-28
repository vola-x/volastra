//! The property panel while a sketch is open ("Sketch mode"): the active
//! tool's options, Automode Dimension and relation picking, what is
//! selected with the relations that apply to it, a selected dimension's
//! value, the solver's verdict, and conflicts with a one-click fix.

use crate::app_state::AppState;
use crate::assets::MONO;
use crate::kit::{c, command, ic, key_hint};
use crate::properties::{heading, section, value_row};
use crate::sketch_edit::{EditMode, Editor, geo_name};
use crate::targets::Named as _;
use cad_sketch::dimension::{self, DimSpec};
use cad_sketch::items::SketchItem;
use cad_sketch::{ConstraintId, GeoId, SolveStatus};
use cad_theme::{Rgba, Theme};
use cad_words::ui::sketch_panel as words;
use gpui::{
    AnyElement, App, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use serde_json::{Value, json};

fn checkbox(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    label: &str,
    on: bool,
    keys: &str,
    cmd: Option<&'static str>,
) -> impl IntoElement {
    let mut row = div()
        .id(id)
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .h(crate::kit::dense(24.))
        .text_size(px(12.))
        .child(
            div()
                .size(crate::kit::dense(14.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(3.))
                .when_else(
                    on,
                    |d| d.bg(c(t.ui.accent)),
                    |d| {
                        d.border_1()
                            .border_color(c(t.ui.border_strong))
                            .bg(c(t.ui.bg_base))
                    },
                )
                .children(on.then(|| ic("check", 11., t.ui.accent_fg))),
        )
        .child(div().flex_1().child(label.to_owned()))
        .child(key_hint(keys.to_owned(), t.ui.text_faint, 11.));
    if let Some(cmd) = cmd {
        row = row
            .cursor_pointer()
            .on_click(command(state, cmd, Value::Null));
    }
    row
}

trait WhenElse: Sized {
    fn when_else(
        self,
        cond: bool,
        a: impl FnOnce(Self) -> Self,
        b: impl FnOnce(Self) -> Self,
    ) -> Self {
        if cond { a(self) } else { b(self) }
    }
}
impl WhenElse for Div {}
impl WhenElse for gpui::Stateful<Div> {}

fn note(t: &Theme, text: impl Into<String>) -> Div {
    div()
        .text_size(px(11.5))
        .line_height(px(16.))
        .text_color(c(t.ui.text_muted))
        .child(text.into())
}

pub(crate) fn banner(
    t: &Theme,
    color: Rgba,
    bg: Rgba,
    icon: &str,
    title: &str,
    text: String,
) -> Div {
    div()
        .flex()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(11.))
        .py(crate::kit::dense(9.))
        .rounded(crate::kit::radius(8.))
        .bg(c(bg))
        .text_size(px(12.))
        .line_height(px(17.))
        .child(div().mt(crate::kit::dense(1.)).child(ic(icon, 16., color)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(crate::kit::dense(2.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(color))
                        .child(title.to_owned()),
                )
                .child(div().text_color(c(t.ui.text)).child(text)),
        )
}

fn chip(t: &Theme, label: String) -> Div {
    div()
        .h(crate::kit::dense(22.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(4.))
        .bg(c(t.ui.accent_bg))
        .border_1()
        .border_color(c(t.cad.sketch_selected))
        .text_size(px(12.))
        .text_color(c(t.ui.text_strong))
        .child(label)
}

fn item_name(e: &Editor, item: &SketchItem) -> String {
    match *item {
        SketchItem::Edge { geo } => geo_name(&e.model, geo),
        SketchItem::Point { geo, pos } if geo.is_axis() => {
            let _ = pos;
            words::ORIGIN.text().into()
        }
        // a control point is named by its curve, its centre is it
        SketchItem::Point { geo, .. } if e.model.is_control_point(geo) => geo_name(&e.model, geo),
        SketchItem::Point { geo, pos } => crate::sketch_edit::point_name(&e.model, geo, pos),
        SketchItem::Constraint { id } => e.describe(id).0,
    }
}

/// A row for a relation or dimension: glyph, name, what it ties, delete.
/// `marked`: the one suggested to delete, in the colour the sketch draws
/// its trouble in.
fn constraint_row(
    state: &Entity<AppState>,
    e: &Editor,
    t: &Theme,
    id: ConstraintId,
    marked: Option<Rgba>,
    n: usize,
) -> impl IntoElement {
    let (title, sub) = e.describe(id);
    let kind = e.constraint(id).map(|c| c.kind);
    let icon = match kind {
        Some(k) if k.is_dimensional() => "dimension",
        // held on the model (On Edge, On Intersection, Pierce)
        Some(_) if let Some(hold) = e.model.hold_kind_of(id) => crate::sketch_edit::hold_icon(hold),
        Some(k) => e.constraint_icon(id, k),
        None => "relation",
    };
    let bad = marked.is_some();
    let color = marked.unwrap_or(t.cad.sketch_constraint_glyph);
    let item = SketchItem::Constraint { id };
    let hovered = e.hovered() == Some(item);
    let hs = state.clone();
    let del = state.clone();
    let sel = state.clone();
    div()
        .id(("constraint-row", n))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(8.))
        .py(crate::kit::dense(5.))
        .mx(px(-4.))
        .rounded(crate::kit::radius(5.))
        .when_else(hovered, |d| d.bg(c(t.ui.bg_hover)), |d| d)
        .child(
            div()
                .size(crate::kit::dense(18.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(3.))
                .border_1()
                .border_color(c(color))
                .child(ic(icon, 12., color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_strong))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_muted))
                        .truncate()
                        .child(sub),
                ),
        )
        .children((!e.read_only).then(|| {
            div()
                .id(("constraint-delete", n))
                .h(crate::kit::dense(24.))
                .px(px(if bad { 8. } else { 0. }))
                .min_w(crate::kit::dense(24.))
                .flex()
                .items_center()
                .justify_center()
                .gap(crate::kit::dense(4.))
                .rounded(crate::kit::radius(4.))
                .when_else(
                    bad,
                    |d| {
                        d.bg(c(color))
                            .text_color(c(t.ui.bg_base))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(12.))
                            .child(words::DELETE.text())
                    },
                    |d| {
                        d.border_1().border_color(c(t.ui.border_strong)).child(ic(
                            "trash",
                            13.,
                            t.ui.text_muted,
                        ))
                    },
                )
                .hover(|s| s.opacity(0.85))
                .on_click(move |_, _: &mut Window, cx: &mut App| {
                    del.update(cx, |s, cx| {
                        s.run("sketch.select", json!({ "items": [item] }));
                        s.run("edit.delete", Value::Null);
                        cx.notify();
                    });
                })
        }))
        .on_click(move |_, _: &mut Window, cx: &mut App| {
            sel.update(cx, |s, cx| {
                s.run("sketch.select", json!({ "items": [item] }));
                cx.notify();
            });
        })
        .on_hover(move |on: &bool, _: &mut Window, cx: &mut App| {
            hs.update(cx, |s, cx| {
                if s.sketch_hover_widget(on.then_some(item)) {
                    cx.notify();
                }
            });
        })
}

/// A reference the model lost: what it was and of what,
/// and what of the sketch holds to it. Hovered, it lights where it was;
/// a click selects what holds to it; Unlink frees that.
fn missing_row(
    state: &Entity<AppState>,
    app: &AppState,
    e: &Editor,
    t: &Theme,
    geo: cad_sketch::GeoId,
    n: usize,
) -> impl IntoElement {
    let vertex = matches!(
        e.model.geometry(geo).map(|g| &g.geometry),
        Some(cad_sketch::Geometry::Point { .. })
    );
    let of = e.model.link_of(geo).and_then(|l| {
        let d = app.active()?;
        Some(
            d.state
                .objects
                .get(&l.object)
                .map(|o| o.label.clone())
                .unwrap_or_else(|| l.object.to_string()),
        )
    });
    let title = match of {
        Some(of) => words::else_of_of(
            &(if vertex {
                words::VERTEX.text()
            } else {
                words::EDGE.text()
            }),
            &of,
        )
        .to_string(),
        None => (if vertex {
            words::A_MODEL_VERTEX.text()
        } else {
            words::A_MODEL_EDGE.text()
        })
        .to_owned(),
    };
    let (geos, constraints) = e.model.held_to(geo);
    let held: Vec<String> = geos
        .iter()
        .map(|g| geo_name(&e.model, *g))
        .chain(constraints.iter().map(|id| e.describe(*id).0))
        .collect();
    let sub = if held.is_empty() {
        words::NOTHING_HOLDS_TO_IT.text().to_owned()
    } else {
        words::holds_join(&held.join(cad_words::app::LIST_SEPARATOR.text())).to_string()
    };
    let color = t.cad.sketch_missing;
    let item = SketchItem::Edge { geo };
    let hovered = e.hovered() == Some(item);
    let hs = state.clone();
    let unlink = state.clone();
    let sel = state.clone();
    div()
        .id(("missing-row", n))
        .children(crate::targets::mark(|| format!("missing/{n}")))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(8.))
        .py(crate::kit::dense(5.))
        .mx(px(-4.))
        .rounded(crate::kit::radius(5.))
        .when_else(hovered, |d| d.bg(c(t.ui.bg_hover)), |d| d)
        .child(
            div()
                .size(crate::kit::dense(18.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(3.))
                .border_1()
                .border_color(c(color))
                .child(ic(if vertex { "snap-end" } else { "line" }, 12., color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_strong))
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_muted))
                        .truncate()
                        .child(sub),
                ),
        )
        .children((!e.read_only).then(|| {
            div()
                .id(("missing-unlink", n))
                .h(crate::kit::dense(24.))
                .px(crate::kit::dense(8.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(4.))
                .border_1()
                .border_color(c(t.ui.border_strong))
                .text_size(px(12.))
                .text_color(c(t.ui.text))
                .child(words::UNLINK.text())
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .on_click(move |_, _: &mut Window, cx: &mut App| {
                    cx.stop_propagation();
                    unlink.update(cx, |s, cx| {
                        s.run("sketch.unlink_missing", json!({ "geo": geo.0 }));
                        cx.notify();
                    });
                })
                .named(move || format!("missing/{n}/unlink"))
        }))
        .on_click(move |_, _: &mut Window, cx: &mut App| {
            sel.update(cx, |s, cx| {
                s.run("sketch.select_held", json!({ "geo": geo.0 }));
                cx.notify();
            });
        })
        .on_hover(move |on: &bool, _: &mut Window, cx: &mut App| {
            hs.update(cx, |s, cx| {
                if s.sketch_hover_widget(on.then_some(item)) {
                    cx.notify();
                }
            });
        })
}

/// What the subtitle adds (" · Line"), the sections, and the footer.
pub fn sections(
    state: &Entity<AppState>,
    app: &AppState,
    e: &Editor,
) -> (String, Vec<AnyElement>, String) {
    let t = &app.theme;
    // a sketch only looked at: what sets it is greyed, and
    // nothing says how to change it
    let looked = e.read_only;
    let why = looked.then(|| app.locked_why()).flatten();
    let why = why.as_ref();
    let mut out: Vec<AnyElement> = vec![];
    let mut what = String::new();

    // ---- what the model lost, first: the sketch's
    // status says it, nothing else here would, and it stays put while
    // its rows select
    let missing = e.model.missing_externals();
    if !missing.is_empty() {
        let mut sec = section(t)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(6.))
                    .child(heading(t, words::MISSING_GEOMETRY.text()))
                    .child(
                        div()
                            .px(crate::kit::dense(6.))
                            .rounded(crate::kit::radius(8.))
                            .bg(c(t.cad.sketch_missing))
                            .text_color(c(t.ui.bg_base))
                            .font_family(MONO)
                            .text_size(px(11.))
                            .child(missing.len().to_string()),
                    ),
            )
            .children((!looked).then(|| note(t, words::THE_MODEL_NO_LONGER_HAS_WHAT.text())));
        for (n, geo) in missing.into_iter().enumerate() {
            sec = sec.child(missing_row(state, app, e, t, geo, n));
        }
        out.push(sec.into_any_element());
    }

    if let Some(tool) = &e.tool {
        what = format!(" · {}", tool.kind.title());
        use crate::app_state::SketchTool as T;
        // what typing sets while it draws; None: it is drawn by clicks alone
        let fields = match tool.kind {
            T::Line => Some(words::LENGTH_TAB_FOR_THE_ANGLE.text()),
            T::Circle | T::ArcThreePoint => Some(words::FIELD_RADIUS.text()),
            T::Ellipse | T::PartialEllipse => {
                Some(words::MAJOR_RADIUS_THEN_THE_MINOR_RADIUS.text())
            }
            T::ArcCenter => Some(words::RADIUS_THEN_THE_ANGLE_IT_SWEEPS.text()),
            T::Slot => Some(words::LENGTH_THEN_THE_WIDTH.text()),
            T::Polygon => Some(words::RADIUS_TAB_FOR_THE_SIDES_AND.text()),
            T::Text => Some(words::HEIGHT_TAB_FOR_THE_ANGLE.text()),
            T::Spline | T::Bezier | T::Point => None,
            T::Rectangle | T::RectangleCenter => Some(words::WIDTH_TAB_FOR_THE_HEIGHT.text()),
            T::Fillet => Some(words::RADIUS_KEPT_FOR_THE_NEXT_CORNER.text()),
            T::Chamfer => Some(words::DISTANCE_BACK_ALONG_EACH_LINE.text()),
            T::Offset => Some(words::FIELD_DISTANCE.text()),
            T::Move | T::Copy => Some(words::LENGTH_TAB_FOR_THE_ANGLE.text()),
            T::Rotate => Some(words::FIELD_ANGLE.text()),
            T::Scale => Some(words::FIELD_SCALE.text()),
            T::LinearPattern => Some(words::SPACING_TAB_FOR_THE_ANGLE_AND.text()),
            T::CircularPattern => Some(words::COUNT_TAB_FOR_THE_ANGLE.text()),
            T::Trim
            | T::TrimCorner
            | T::TrimInside
            | T::TrimOutside
            | T::Extend
            | T::Mirror
            | T::InsertControlPoint
            | T::Split => None,
            T::Bridge => None,
            T::SaveTemplate => None,
            T::InsertEntity => Some(words::ROTATION_TAB_FOR_THE_SCALE_AND.text()),
        };
        out.push(
            section(t)
                .child(heading(t, tool.kind.title()))
                .child(checkbox(
                    state,
                    t,
                    "opt-construction",
                    words::FOR_CONSTRUCTION.text(),
                    e.construction,
                    "X",
                    Some("sketch.construction"),
                ))
                .child(checkbox(
                    state,
                    t,
                    "opt-relations",
                    words::ADD_RELATIONS_AUTOMATICALLY.text(),
                    !e.mods.cmd,
                    words::HOLD_TO_SKIP.text(),
                    None,
                ))
                .child(note(
                    t,
                    if tool.kind == T::Bridge {
                        words::CLICK_WHERE_IT_STARTS_AND_WHERE.text().to_owned()
                    } else if fields.is_none() {
                        if tool.kind.edits() {
                            words::CLICK_THE_CURVES_IT_WORKS_ON.text().to_owned()
                        } else {
                            words::CLICK_TO_PLACE_ITS_POINTS_DIMENSION.text().to_owned()
                        }
                    } else {
                        words::type_a_number_while_drawing_to(&fields.unwrap_or_default())
                            .to_string()
                    },
                ))
                .into_any_element(),
        );
    }

    match &e.mode {
        EditMode::Dimension { picked } => {
            what = words::AUTOMODE_DIMENSION.text().into();
            let mut sec = section(t).child(heading(t, words::AUTOMODE_DIMENSION_2.text()));
            if picked.is_empty() {
                sec = sec.child(note(t, words::PICK_A_LINE_FOR_ITS_LENGTH.text()));
            } else {
                let mut chips = div().flex().flex_wrap().gap(crate::kit::dense(4.));
                for item in picked {
                    chips = chips.child(chip(t, item_name(e, item)));
                }
                sec = sec.child(chips);
                if let Some(spec) = e.dimension_preview() {
                    sec = sec
                        .child(value_row(
                            t,
                            words::TYPE.text(),
                            spec.describe(&e.model).into(),
                        ))
                        .child(value_row(
                            t,
                            words::MEASURES.text(),
                            dimension::label(&spec, e.units).to_string(),
                        ));
                }
                sec = sec.child(note(t, words::CLICK_EMPTY_SPACE_TO_PLACE_IT.text()));
            }
            out.push(sec.into_any_element());
        }
        EditMode::Relation { relation, picked } => {
            what = format!(" · {}", e.relation_title(*relation));
            let sec = section(t)
                .child(heading(
                    t,
                    words::add_title(&e.relation_title(*relation)).to_string(),
                ))
                .child(note(
                    t,
                    if relation.repeats().is_some() {
                        // the keymap's key
                        match app.key_label("sketch.cancel") {
                            Some(k) => words::pick_wants_it_applies_as_soon(&k, &relation.wants())
                                .to_string(),
                            None => words::pick_wants_it_applies_as_soon_2(&relation.wants())
                                .to_string(),
                        }
                    } else {
                        words::pick_wants_it_applies_as_soon_3(&relation.wants()).to_string()
                    },
                ));
            let mut chips = div().flex().flex_wrap().gap(crate::kit::dense(4.));
            for item in picked {
                chips = chips.child(chip(t, item_name(e, item)));
            }
            out.push(sec.child(chips).into_any_element());
        }
        EditMode::Project => {
            what = words::PROJECT_GEOMETRY.text().into();
            let sec = section(t)
                .child(heading(t, words::PROJECT_GEOMETRY_2.text()))
                .child(note(t, words::CLICK_AN_EDGE_OR_VERTEX_OF.text()));
            out.push(sec.into_any_element());
        }
        EditMode::Intersect { .. } => {
            what = words::INTERSECTION_CURVE.text().into();
            let sec = section(t)
                .child(heading(t, words::INTERSECTION_CURVE_2.text()))
                .child(note(
                    t,
                    // Enter is the mode's own; what ends it the keymap's
                    match app.key_label("sketch.cancel") {
                        Some(k) => words::click_a_face_or_a_body(&k).to_string(),
                        None => words::CLICK_A_FACE_OR_A_BODY_2.text().into(),
                    },
                ));
            out.push(sec.into_any_element());
        }
        EditMode::Select => {}
    }

    // ---- selection
    if e.tool.is_none() && matches!(e.mode, EditMode::Select) && !e.selection.is_empty() {
        let dims: Vec<_> = e
            .selection
            .iter()
            .filter_map(|i| match i {
                SketchItem::Constraint { id } => {
                    e.constraint(*id).filter(|c| c.kind.is_dimensional())
                }
                _ => None,
            })
            .collect();
        if let ([dim], 1) = (dims.as_slice(), e.selection.len()) {
            let spec = DimSpec::from_constraint(dim).unwrap_or(DimSpec {
                kind: dim.kind,
                refs: vec![],
                value: 0.0,
                driving: true,
            });
            let id = dim.id;
            let es = state.clone();
            let value = dimension::label(&spec, e.units);
            let mut sec = section(t)
                .child(heading(
                    t,
                    words::dimension_id(&e.dimension_name(id)).to_string(),
                ))
                .child(value_row(
                    t,
                    words::TYPE.text(),
                    spec.describe(&e.model).into(),
                ));
            // A circle's or arc's size as its diameter or
            // radius; a distance to one from its centre or its rim
            if let Some(row) = round_choices(state, e, t, dim) {
                sec = sec.child(crate::kit::inert("dim-round", row, why, t));
            }
            out.push(
                sec.child(
                    div()
                        .flex()
                        .items_center()
                        .text_size(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .text_color(c(t.ui.text_muted))
                                .child(words::VALUE.text()),
                        )
                        .child(crate::kit::inert(
                            "dim-value",
                            {
                                let field = div()
                                    .id("dim-value")
                                    .h(crate::kit::dense(26.))
                                    .min_w(crate::kit::dense(120.))
                                    .px(crate::kit::dense(8.))
                                    .flex()
                                    .items_center()
                                    .rounded(crate::kit::radius(6.))
                                    .border_1()
                                    .font_family(MONO)
                                    .child(div().flex_1().child(value.to_string()))
                                    .child(div().text_color(c(t.ui.text_faint)).child(
                                        e.units.suffix(if spec.is_angle() {
                                            cad_core::units::Quantity::Angle
                                        } else {
                                            cad_core::units::Quantity::Length
                                        }),
                                    ));
                                if dim.driving {
                                    field
                                        .bg(c(t.ui.bg_base))
                                        .border_color(c(t.ui.border))
                                        .text_color(c(t.ui.text_strong))
                                        .cursor_pointer()
                                        .hover(|s| s.border_color(c(t.ui.border_focus)))
                                        .on_click(move |_, _: &mut Window, cx: &mut App| {
                                            es.update(cx, |s, cx| {
                                                s.sketch_edit_dimension(id);
                                                cx.notify();
                                            });
                                        })
                                } else {
                                    // A reference reads; nothing to type.
                                    field
                                        .border_color(c(t.ui.border))
                                        .text_color(c(t.ui.text_muted))
                                }
                            },
                            why,
                            t,
                        )),
                )
                .children(
                    dim.expression
                        .as_deref()
                        .filter(|_| !looked)
                        .and_then(crate::value_field::follows)
                        .map(|name| {
                            let expression = dim.expression.as_deref().unwrap_or_default();
                            // why it is not typed over, where it is not (the note
                            // below says how to change any other)
                            let said =
                                crate::value_field::locked(expression, &e.variables).then(|| {
                                    crate::value_field::refused_note(expression, &e.variables)
                                        .render()
                                        .into_owned()
                                });
                            div()
                                .flex()
                                .flex_col()
                                .gap(crate::kit::dense(6.))
                                .children(said.map(|said| note(t, said)))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(crate::kit::dense(6.))
                                        .child(crate::file_views::button(
                                            state,
                                            t,
                                            "dim-show-variable".into(),
                                            words::SHOW_VARIABLE.text(),
                                            None,
                                            true,
                                            (
                                                "variable.show_bound",
                                                serde_json::json!({ "name": name }),
                                            ),
                                        ))
                                        .child(crate::file_views::button(
                                            state,
                                            t,
                                            "dim-unlink".into(),
                                            words::UNLINK.text(),
                                            None,
                                            false,
                                            (
                                                "variable.unlink_field",
                                                serde_json::json!({ "dimension": id.0 }),
                                            ),
                                        )),
                                )
                        }),
                )
                .children((!looked).then(|| {
                    note(
                        t,
                        if dim
                            .expression
                            .as_deref()
                            .is_some_and(|x| crate::value_field::locked(x, &e.variables))
                        {
                            words::IT_FOLLOWS_A_VARIABLE_THAT_VARIES.text()
                        } else if dim
                            .expression
                            .as_deref()
                            .and_then(crate::value_field::follows)
                            .is_some()
                        {
                            words::IT_FOLLOWS_A_VARIABLE_CLICK_THE.text()
                        } else if dim.driving {
                            words::CLICK_THE_VALUE_OR_DOUBLE_CLICK.text()
                        } else {
                            words::A_REFERENCE_DIMENSION_READS_THE_GEOMETRY.text()
                        },
                    )
                }))
                .child(crate::kit::inert(
                    "opt-driven",
                    checkbox(
                        state,
                        t,
                        "opt-driven",
                        words::DRIVEN_REFERENCE_ONLY.text(),
                        !dim.driving,
                        "",
                        Some("constraint.toggle_driving"),
                    ),
                    why,
                    t,
                ))
                .into_any_element(),
            );
        } else {
            let mut chips = div().flex().flex_wrap().gap(crate::kit::dense(4.));
            for item in e.selection.iter().take(12) {
                chips = chips.child(chip(t, item_name(e, item)));
            }
            if e.selection.len() > 12 {
                chips = chips.child(note(
                    t,
                    words::and_count_more(&(e.selection.len() - 12)).to_string(),
                ));
            }
            let mut sec = section(t)
                .child(heading(
                    t,
                    words::selected_count_selected(&e.selected_count()).to_string(),
                ))
                .child(chips);
            // A curve by control points: its degree,
            // raised exactly, lowered approximately.
            if let Some(degree) = e.selected_curve_degree() {
                let st = state.clone();
                sec = sec
                    .child(heading(t, words::DEGREE.text()))
                    .child(crate::kit::inert(
                        "curve-degree",
                        crate::controls::segmented(
                            "curve-degree",
                            t,
                            crate::controls::Tone::Subtle,
                            cad_sketch::spline::DEGREES
                                .map(|d| crate::controls::Segment::new(d, d.to_string()))
                                .collect(),
                            Some(&degree),
                            move |d, _, cx| {
                                st.update(cx, |s, cx| {
                                    s.run(
                                        "sketch.curve_degree",
                                        serde_json::json!({ "degree": d }),
                                    );
                                    cx.notify();
                                })
                            },
                        ),
                        why,
                        t,
                    ))
                    .children((!looked).then(|| {
                        note(
                            t,
                            words::RAISING_KEEPS_THE_SHAPE_LOWERING_APPROXIMATES.text(),
                        )
                    }));
            }
            let applicable = e.applicable();
            if !applicable.is_empty() && !looked {
                let mut grid = div().flex().flex_wrap().gap(crate::kit::dense(4.));
                for (i, r) in applicable.iter().enumerate() {
                    grid = grid.child(
                        div()
                            .id(("add-rel", i))
                            .h(crate::kit::dense(28.))
                            .px(crate::kit::dense(8.))
                            .flex()
                            .items_center()
                            .gap(crate::kit::dense(6.))
                            .rounded(crate::kit::radius(6.))
                            .border_1()
                            .border_color(c(t.ui.border))
                            .text_size(px(12.))
                            .hover(|s| s.bg(c(t.ui.bg_hover)))
                            .child(ic(e.relation_icon(*r), 14., t.cad.sketch_constraint_glyph))
                            .child(e.relation_title(*r))
                            .on_click(command(state, r.command(), Value::Null)),
                    );
                }
                sec = sec
                    .child(heading(t, words::ADD_RELATION.text()))
                    .child(grid);
            }
            // Relations and dimensions already on the selected geometry.
            let geos: Vec<_> = e.selection.iter().filter_map(|i| i.geo()).collect();
            let on = |c: &&cad_sketch::Constraint| {
                [Some(c.first), c.second, c.third]
                    .into_iter()
                    .flatten()
                    .any(|r| geos.contains(&r.geo))
            };
            let constraints = &e.model.state.constraints;
            // one on what the model lost holds to nothing
            let lost = e.model.lost_copies();
            // held on the model: one relation for its locks, listed below
            // (On Edge, On Intersection, Pierce)
            let held: Vec<(GeoId, ConstraintId)> = e
                .model
                .holds()
                .iter()
                .filter(|(g, _)| geos.contains(g))
                .filter_map(|(g, locks)| Some((*g, locks.first().copied()?)))
                .collect();
            let crossing = held.iter().any(|(_, id)| e.model.is_crossing_lock(*id));
            if looked {
                // what each is held to is listed below; the notes say how it
                // is freed
            } else if geos.iter().any(|g| lost.contains(g)) {
                sec = sec.child(note(t, words::WHAT_THIS_WAS_COPIED_FROM_IS.text()));
            } else if crossing {
                sec = sec.child(note(t, words::HELD_WHERE_THE_MODEL_CROSSES_THE.text()));
            } else if !held.is_empty() {
                sec = sec.child(note(t, words::PROJECTED_FROM_THE_MODEL_IT_FOLLOWS.text()));
            } else if constraints.iter().filter(on).any(|c| {
                c.kind == cad_sketch::ConstraintKind::Pattern
                    && c.second.is_some_and(|r| geos.contains(&r.geo))
            }) {
                // a pattern's copy
                sec = sec
                    .child(note(t, words::A_PATTERNS_COPY_IT_FOLLOWS_ITS.text()))
                    .child(
                        div()
                            .id("break-pattern")
                            .self_start()
                            .h(crate::kit::dense(24.))
                            .px(crate::kit::dense(8.))
                            .flex()
                            .items_center()
                            .rounded(crate::kit::radius(4.))
                            .border_1()
                            .border_color(c(t.ui.border_strong))
                            .text_size(px(12.))
                            .text_color(c(t.ui.text))
                            .child(words::BREAK_PATTERN_LINK.text())
                            .hover(|s| s.bg(c(t.ui.bg_hover)))
                            .on_click(command(state, "sketch.break_pattern", Value::Null)),
                    );
            } else if constraints.iter().filter(on).any(|c| {
                c.kind == cad_sketch::ConstraintKind::Offset
                    && c.second.is_some_and(|r| geos.contains(&r.geo))
            }) {
                // an offset's curve
                sec = sec.child(note(t, words::AN_OFFSET_IT_FOLLOWS_THE_CURVE.text()));
            } else if e.space.is_some()
                && constraints.iter().filter(on).any(|c| {
                    matches!(
                        c.first.pos,
                        cad_sketch::PointPos::Start | cad_sketch::PointPos::End
                    ) && geos.contains(&c.first.geo)
                        && c.second.is_some_and(|r| r.geo.is_external())
                })
            {
                // a curve's end held to the model: a bridge's
                sec = sec.child(note(t, words::ITS_ENDS_ARE_HELD_TO_WHAT.text()));
            }
            let existing: Vec<ConstraintId> = held
                .into_iter()
                .map(|(_, id)| id)
                .chain(
                    constraints
                        .iter()
                        .filter(on)
                        .filter(|c| !e.model.is_lock(c) && !e.model.is_internal_constraint(c))
                        .map(|c| c.id),
                )
                .collect();
            if !existing.is_empty() && e.selection.len() <= 2 {
                sec = sec.child(heading(t, words::EXISTING_RELATIONS.text()));
                for (n, id) in existing.into_iter().take(10).enumerate() {
                    sec = sec.child(constraint_row(state, e, t, id, None, 100 + n));
                }
            }
            out.push(sec.into_any_element());
        }
    }

    // ---- curvature combs shown: their scale and density
    if !e.combs.is_empty() {
        let slider = |id: &'static str, cmd: &'static str, value: f64, ends| {
            let st = state.clone();
            crate::controls::slider(id, t, value as f32, ends, move |v, _, _, cx| {
                st.update(cx, |s, cx| {
                    s.run(cmd, serde_json::json!({ "value": v }));
                    cx.notify();
                })
            })
        };
        out.push(
            section(t)
                .child(heading(t, words::CURVATURE_COMB.text()))
                .child(value_row(t, words::SCALE.text(), "".into()))
                .child(slider(
                    "comb-scale",
                    "sketch.comb_scale",
                    e.comb_scale,
                    (words::SHORTER.text(), words::LONGER.text()),
                ))
                .child(value_row(t, words::DENSITY.text(), "".into()))
                .child(slider(
                    "comb-density",
                    "sketch.comb_density",
                    e.comb_density,
                    (words::FEWER.text(), words::MORE.text()),
                ))
                .child(note(t, words::TEETH_STAND_AWAY_FROM_THE_CENTRE.text()))
                .into_any_element(),
        );
    }

    // ---- solver
    let solve = &e.model.state.solve;
    let cad = &t.cad;
    let empty = e.model.state.geometry.is_empty();
    // In the colours the dock and the geometry say it in.
    let conflicting = cad.sketch_conflicting;
    // keys from the keymap: a remapped one shows
    let undo = app.with_key(words::UNDO.text(), "edit.undo");
    let verdict = match solve.status {
        SolveStatus::Conflicting if looked => banner(
            t,
            conflicting,
            conflicting.with_alpha(0.12),
            "info",
            words::OVER_DEFINED.text(),
            words::n_items_cannot_all_hold(solve.conflicting.len()).to_string(),
        ),
        SolveStatus::Failed if looked => banner(
            t,
            conflicting,
            conflicting.with_alpha(0.12),
            "info",
            words::NO_SOLUTION_FOUND.text(),
            words::NO_SHAPE_LOOKED_AT.text().into(),
        ),
        SolveStatus::Malformed if looked => banner(
            t,
            conflicting,
            conflicting.with_alpha(0.12),
            "info",
            words::INVALID_RELATIONS.text(),
            words::relations_looked_at(solve.malformed.len()).to_string(),
        ),
        _ if empty && looked => banner(
            t,
            t.ui.text_muted,
            t.ui.bg_selected,
            "info",
            words::EMPTY_SKETCH.text(),
            words::NOTHING_DRAWN.text().into(),
        ),
        _ if solve.dof > 0 && looked => banner(
            t,
            cad.sketch_under_constrained,
            t.ui.accent_bg,
            "info",
            words::UNDER_DEFINED.text(),
            words::freedom_looked_at(solve.dof).to_string(),
        ),
        SolveStatus::Conflicting => banner(
            t,
            conflicting,
            conflicting.with_alpha(0.12),
            "info",
            words::OVER_DEFINED.text(),
            words::hold_red_geometry_is_not_solved(
                &(match solve.conflicting.len() {
                    n => words::n_items_cannot_all_hold(&n).to_string(),
                }),
                &undo,
            )
            .to_string(),
        ),
        // the solver gave up without finding a conflict: a value that
        // asks for a shape that cannot be, more often than too many
        SolveStatus::Failed => banner(
            t,
            conflicting,
            conflicting.with_alpha(0.12),
            "info",
            words::NO_SOLUTION_FOUND.text(),
            words::no_shape_holds_every_relation_and(&undo).to_string(),
        ),
        // relations that do not fit what they relate
        SolveStatus::Malformed => banner(
            t,
            conflicting,
            conflicting.with_alpha(0.12),
            "info",
            words::INVALID_RELATIONS.text(),
            words::relation_cannot_apply_to_what_they(solve.malformed.len(), &undo).to_string(),
        ),
        // a relation the others already hold is no fault: the sketch is as
        // defined as its freedom says
        _ if empty => banner(
            t,
            t.ui.text_muted,
            t.ui.bg_selected,
            "info",
            words::EMPTY_SKETCH.text(),
            words::draw_with_line_or_rectangle_relations(
                &app.with_key(words::LINE.text(), "sketch.line"),
                &app.with_key(words::CORNER_RECTANGLE.text(), "sketch.rectangle"),
            )
            .to_string(),
        ),
        _ if solve.dof == 0 => banner(
            t,
            cad.sketch_fully_constrained,
            t.ui.bg_selected,
            "check",
            words::FULLY_DEFINED.text(),
            words::NOTHING_CAN_MOVE_READY_FOR_A.text().into(),
        ),
        _ => banner(
            t,
            cad.sketch_under_constrained,
            t.ui.accent_bg,
            "info",
            words::UNDER_DEFINED.text(),
            words::dof_degree_else_of_freedom_left(solve.dof).to_string(),
        ),
    };
    out.push(
        section(t)
            .child(heading(t, words::SOLVER.text()))
            .child(verdict)
            .child(value_row(
                t,
                words::DEGREES_OF_FREEDOM.text(),
                solve.dof.max(0).to_string(),
            ))
            .child(value_row(
                t,
                words::RELATIONS.text(),
                e.relation_count().to_string(),
            ))
            .child(value_row(
                t,
                words::DIMENSIONS.text(),
                e.dimension_count().to_string(),
            ))
            .into_any_element(),
    );

    // ---- conflicts with the fix
    let malformed = solve.status == SolveStatus::Malformed && !solve.malformed.is_empty();
    // relations the others already hold are not listed: no fault
    let mut bad: Vec<ConstraintId> = if malformed {
        solve.malformed.clone()
    } else {
        solve.conflicting.clone()
    };
    let failed = matches!(
        solve.status,
        SolveStatus::Conflicting | SolveStatus::Failed | SolveStatus::Malformed
    );
    // FreeCAD sometimes fails without naming the conflict; the last change
    // is then the one to look at.
    let guessed = bad.is_empty() && failed && !e.last_added.is_empty();
    if guessed {
        bad = e.last_added.clone();
    }
    if !bad.is_empty() {
        let color = conflicting;
        let mut sec = section(t).child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .child(heading(
                    t,
                    if guessed {
                        words::LIKELY_CAUSE.text()
                    } else if malformed {
                        words::INVALID.text()
                    } else {
                        words::CONFLICTS.text()
                    },
                ))
                .child(
                    div()
                        .px(crate::kit::dense(6.))
                        .rounded(crate::kit::radius(8.))
                        .bg(c(color))
                        .text_color(c(t.ui.bg_base))
                        .font_family(MONO)
                        .text_size(px(11.))
                        .child(bad.len().to_string()),
                ),
        );
        // The newest is the likeliest mistake: suggested first.
        let mut ordered = bad.clone();
        ordered.sort_by(|a, b| b.cmp(a));
        for (n, id) in ordered.into_iter().enumerate() {
            sec = sec.child(constraint_row(
                state,
                e,
                t,
                id,
                (n == 0).then_some(color),
                n,
            ));
        }
        sec = sec.child(note(
            t,
            if looked {
                words::HOVER_A_ROW.text().into()
            } else if guessed {
                words::the_solver_did_not_say_which(&undo).to_string()
            } else if malformed {
                words::DELETING_THESE_LETS_THE_SKETCH_SOLVE.text().into()
            } else {
                words::DELETING_ANY_ONE_OF_THESE_FIXES.text().into()
            },
        ));
        out.push(sec.into_any_element());
    }

    let exits = app.key_does("sketch.exit", words::EXITS.text());
    let foot = match e.history.undo_label() {
        _ if looked => crate::app_state::clauses([exits]),
        Some(label) => crate::app_state::clauses([
            app.key_does(
                "edit.undo",
                &words::undoes_label(&cad_words::shown_step(label)).to_string(),
            ),
            exits,
        ]),
        None => crate::app_state::clauses([
            exits,
            Some(words::DISCARD_DROPS_THE_WHOLE_SESSION.text().into()),
        ]),
    };
    (what, out, foot)
}

/// A selected dimension's own choices: a radius or
/// diameter shown as either (Display as Radius), a distance
/// to an arc or circle from its centre or its rim where it comes nearest
/// (the arc condition; the engine has no Max). Each a command.
fn round_choices(
    state: &Entity<AppState>,
    e: &Editor,
    t: &Theme,
    dim: &cad_sketch::Constraint,
) -> Option<gpui::AnyElement> {
    use crate::controls::{Segment, Tone, segmented};
    use cad_sketch::ConstraintKind as K;
    use cad_sketch::dimension::ArcCondition;
    let row = |label: &'static str, control: gpui::Div| {
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(c(t.ui.text_muted))
                    .child(label),
            )
            .child(control)
    };
    // a width across a centreline is no round one
    if matches!(dim.kind, K::Radius | K::Diameter) && dim.second.is_none() {
        let st = state.clone();
        return Some(
            row(
                words::SHOWN_AS.text(),
                segmented(
                    "dim-round",
                    t,
                    Tone::Subtle,
                    vec![
                        Segment::new(K::Diameter, words::DIAMETER.text()),
                        Segment::new(K::Radius, words::RADIUS.text()),
                    ],
                    Some(&dim.kind),
                    move |k, _, cx| {
                        let to = if k == K::Radius { "radius" } else { "diameter" };
                        st.update(cx, |s, cx| {
                            s.run("constraint.diameter_radius", json!({ "to": to }));
                            cx.notify();
                        })
                    },
                ),
            )
            .into_any_element(),
        );
    }
    let now = dimension::arc_condition(&e.model, dim)?;
    let st = state.clone();
    Some(
        row(
            words::ARC_CONDITION.text(),
            segmented(
                "dim-arc",
                t,
                Tone::Subtle,
                vec![
                    Segment::new(ArcCondition::Centre, words::CENTRE.text())
                        .tip(words::FROM_THE_ARCS_OR_CIRCLES_CENTRE.text()),
                    Segment::new(ArcCondition::Min, words::MIN.text())
                        .tip(words::FROM_ITS_RIM_WHERE_IT_COMES.text()),
                ],
                Some(&now),
                move |to, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run("constraint.arc_condition", json!({ "to": to.arg() }));
                        cx.notify();
                    })
                },
            ),
        )
        .into_any_element(),
    )
}
