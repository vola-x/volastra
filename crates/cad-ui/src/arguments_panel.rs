//! The Arguments panel: a row for each argument the script declares, in
//! its order, each changed by what it takes (a value field, segments or a
//! menu, a switch), and the part number and description the set comes to
//! under them. Its header says while a change builds, else offers
//! Defaults. What the rows are is `app_algo_args`'s.

use cad_theme::Theme;
use cad_words::ui::arguments_panel as words;
use gpui::prelude::*;
use gpui::{AnyElement, Div, Entity, MouseButton, div, px};
use serde_json::{Value, json};

use crate::app_algo_args::{ArgRow, Control, off_default, rows};
use crate::app_script_run::Asked;
use crate::app_state::AppState;
use crate::kit::{TextFit, c, command, dense, ic};
use crate::part_state::PartField;
use crate::targets::Named as _;

/// The labels' column.
pub(crate) const LABEL: f32 = 92.;

/// Whose arguments a row changes: the tab's own part's (`algo.*`), or a
/// component's set in an assembly (`assembly.*`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ArgsOf {
    Part,
    Component(cad_core::ids::ObjectName),
    /// The running Import's.
    Import,
}

impl ArgsOf {
    /// The command and its arguments that open `name`'s field.
    fn edit(&self, name: &str) -> (&'static str, Value) {
        match self {
            ArgsOf::Part => ("algo.edit_argument", json!({ "name": name })),
            ArgsOf::Component(c) => (
                "assembly.edit_argument",
                json!({ "component": c.0, "name": name }),
            ),
            ArgsOf::Import => ("import.edit_argument", json!({ "name": name })),
        }
    }

    /// The command and its arguments that set `name` to `value`.
    fn set(&self, name: &str, value: Value) -> (&'static str, Value) {
        match self {
            ArgsOf::Part => ("algo.set_argument", json!({ "name": name, "value": value })),
            ArgsOf::Component(c) => (
                "assembly.set_argument",
                json!({ "component": c.0, "name": name, "value": value }),
            ),
            ArgsOf::Import => (
                "import.set_argument",
                json!({ "name": name, "value": value }),
            ),
        }
    }

    /// The rows' form, for Tab (`tab_order`): begun where they are drawn.
    pub(crate) fn form(&self) -> &'static str {
        match self {
            ArgsOf::Part => "arguments",
            ArgsOf::Component(_) => "component-arguments",
            ArgsOf::Import => "import-arguments",
        }
    }

    /// `name`'s menu of choices, under the pointer.
    fn choices(&self, s: &mut AppState, name: &str, at: (f32, f32)) {
        match self {
            ArgsOf::Part => s.open_argument_choices(name, at),
            ArgsOf::Component(c) => s.open_component_choices(c, name, at),
            ArgsOf::Import => s.open_import_choices(name, at),
        }
    }
}
/// A value field's width.
const FIELD: f32 = 120.;

/// The panel's body.
pub fn panel(st: &Entity<AppState>, s: &AppState) -> AnyElement {
    let t = &s.theme;
    let Some(d) = s.active() else {
        return div().into_any_element();
    };
    let Some(algo) = &d.state.algo else {
        return div().into_any_element();
    };
    d.pane.tab_order.begin(ArgsOf::Part.form());
    let running = d.script.running.is_some();
    let typing = d.pane.typing.as_ref().and_then(|e| match &e.target {
        PartField::Argument(name) => Some((name.as_str(), &e.buf)),
        _ => None,
    });
    let (list, _) = crate::controls::scroll_y_in("arguments", Some(d.id));
    let mut list = list
        .size_full()
        .flex()
        .flex_col()
        .py(dense(4.))
        .text_size(px(12.5));
    let all = rows(algo, d.units);
    if all.is_empty() {
        list = list.child(
            div()
                .px(dense(14.))
                .py(dense(8.))
                .min_w_0()
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(words::THE_SCRIPT_HAS_NO_ARGUMENTS_AN.text()),
        );
    }
    for r in &all {
        let typed = typing.filter(|(name, _)| *name == r.name).map(|(_, b)| b);
        list = list.child(row(st, s, t, r, typed, running, &ArgsOf::Part));
        if typed.is_some()
            && let Some(why) = d.pane.argument_error.clone()
        {
            list = list.child(
                div()
                    .ml(dense(LABEL + 20.))
                    .mr(dense(12.))
                    .mb(dense(4.))
                    .min_w_0()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.error))
                    .child(crate::kit::Said::said(&why)),
            );
        }
    }
    // what the set comes to (E-A: the script must give one)
    let number: AnyElement = match &algo.part_number {
        Some(n) => div()
            .min_w_0()
            .truncate()
            .font_family(crate::assets::MONO)
            .text_size(px(12.))
            .text_color(c(t.ui.text_strong))
            .child(n.clone())
            .into_any_element(),
        None => div()
            .text_color(c(t.ui.error))
            .child(words::NOT_GIVEN.text())
            .into_any_element(),
    };
    // the part's own number and description over the set's, the same whatever
    // its arguments; not given, only where Imbrex, which
    // asks for the number, is on
    let own = |given: Option<&String>, mono: bool| {
        (!all.is_empty())
            .then_some(given)
            .filter(|n| n.is_some() || s.pdm.on())
            .map(|n| match n {
                Some(n) if mono => div()
                    .min_w_0()
                    .truncate()
                    .font_family(crate::assets::MONO)
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_strong))
                    .child(n.clone())
                    .into_any_element(),
                Some(n) => div()
                    .min_w_0()
                    .truncate()
                    .text_color(c(t.ui.text))
                    .child(n.clone())
                    .into_any_element(),
                None => div()
                    .text_color(c(t.ui.text_faint))
                    .child(words::NOT_GIVEN.text())
                    .into_any_element(),
            })
    };
    let base = own(algo.base_number.as_ref(), true);
    let described = own(algo.base_description.as_ref(), false);
    let ruled = |row: Div| {
        row.mt(dense(4.))
            .pt(dense(6.))
            .border_t_1()
            .border_color(c(t.ui.border))
    };
    let number = frame(t, words::PART_NUMBER.text(), number);
    let mut above = [
        (words::BASE_NUMBER.text(), base),
        (words::BASE_DESCRIPTION.text(), described),
    ]
    .into_iter()
    .filter_map(|(label, value)| Some(frame(t, label, value?)))
    .chain([number]);
    list = list.children(above.next().map(ruled)).children(above);
    if let Some(desc) = &algo.description {
        list = list.child(frame(
            t,
            words::DESCRIPTION.text(),
            div()
                .min_w_0()
                .truncate()
                .text_color(c(t.ui.text))
                .child(desc.clone())
                .into_any_element(),
        ));
    }
    // a change waits while the part builds (`app_algo_args::BUSY`)
    list.opacity(if running { 0.55 } else { 1.0 })
        .into_any_element()
}

/// A row: its label, then what changes it.
pub(crate) fn row(
    st: &Entity<AppState>,
    s: &AppState,
    t: &Theme,
    r: &ArgRow,
    typed: Option<&crate::text_field::TextField>,
    running: bool,
    of: &ArgsOf,
) -> Div {
    let name = r.name.clone();
    let target = format!("arg/{name}");
    let (edit, edit_args) = of.edit(&name);
    // a component's argument may follow the assembly's variables: its expression, and what it comes to
    let component = match of {
        ArgsOf::Component(c) => Some(c.clone()),
        _ => None,
    };
    let bound = component.as_ref().and_then(|c| {
        let d = s.active()?;
        let e = crate::app_component_args::expression_of(d, c, &name)?;
        let kind = crate::app_component_args::set_of(d, c)?
            .declared
            .iter()
            .find(|x| x.name == name)
            .map(|x| crate::app_component_args::kind_of(x.kind))?;
        let vars = cad_core::units::Vars(d.state.variables());
        let label = crate::value_field::bound_label(&e, &r.shown, kind, d.units, &vars);
        Some((e, label))
    });
    let value: AnyElement = match r.control {
        Control::Field => {
            if let Some(d) = s.active() {
                let field = match of {
                    ArgsOf::Part => PartField::Argument(name.clone()),
                    ArgsOf::Component(c) => PartField::ComponentArgument(c.clone(), name.clone()),
                    ArgsOf::Import => PartField::ImportArgument(name.clone()),
                };
                d.pane
                    .tab_order
                    .add(of.form(), field, edit, edit_args.clone());
            }
            let field: AnyElement = match typed {
                Some(buf) if component.is_some() => div()
                    .w(dense(FIELD))
                    .flex_none()
                    .flex()
                    .child(expression_typed(st, s, t, buf))
                    .into_any_element(),
                Some(buf) => div()
                    .w(dense(FIELD))
                    .flex_none()
                    .flex()
                    .child(crate::properties_panel::field(
                        st,
                        s,
                        t,
                        buf,
                        false,
                        "arg-field",
                    ))
                    .into_any_element(),
                None => value_box(t)
                    .id(gpui::SharedString::from(format!("arg-{name}")))
                    // one that follows a variable grows to say so, the
                    // range beside it giving way
                    .when(bound.is_none(), |b| b.w(dense(FIELD)))
                    .when(bound.is_some(), |b| {
                        b.min_w(dense(FIELD)).max_w(dense(FIELD + 60.))
                    })
                    .cursor(gpui::CursorStyle::IBeam)
                    .child(match &bound {
                        Some((e, label)) => div()
                            .min_w_0()
                            .truncate()
                            .font_family(crate::assets::MONO)
                            .text_size(px(12.))
                            .text_color(c(t.ui.text))
                            .child(crate::expression_view::rest(
                                t,
                                label.clone(),
                                Some(e),
                                s.variables(),
                            )),
                        None => div()
                            .min_w_0()
                            .truncate()
                            .text_color(c(t.ui.text))
                            .child(r.shown.clone()),
                    })
                    .on_click(command(st, edit, edit_args))
                    .when_some(component.clone(), |b, comp| {
                        let st = st.clone();
                        let name = name.clone();
                        b.on_mouse_down(MouseButton::Right, move |ev, _, cx| {
                            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                            st.update(cx, |s, cx| {
                                s.open_component_argument_menu(&comp, &name, at);
                                cx.notify();
                            });
                            cx.stop_propagation();
                        })
                    })
                    .into_any_element(),
            };
            div()
                .flex()
                .items_center()
                .gap(dense(8.))
                .min_w_0()
                .child(field)
                .children(r.range.clone().map(|range| {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_faint))
                        .child(range)
                }))
                .into_any_element()
        }
        Control::Segments => {
            let chosen = r
                .choices
                .iter()
                .position(|(v, _)| cad_core::algo::same(v, &r.value));
            let segments = r
                .choices
                .iter()
                .enumerate()
                .map(|(i, (_, label))| crate::controls::Segment::new(i, label.clone()))
                .collect();
            let values: Vec<Value> = r.choices.iter().map(|(v, _)| v.clone()).collect();
            let st = st.clone();
            let of = of.clone();
            crate::controls::segmented(
                format!("arg-seg-{name}"),
                t,
                crate::controls::Tone::Subtle,
                segments,
                chosen.as_ref(),
                move |i, _, cx| {
                    let Some(v) = values.get(i).cloned() else {
                        return;
                    };
                    let (cmd, args) = of.set(&name, v);
                    st.update(cx, |s, cx| {
                        s.run(cmd, args);
                        cx.notify();
                    })
                },
            )
            .into_any_element()
        }
        Control::Menu => {
            let st = st.clone();
            let of = of.clone();
            value_box(t)
                .id(gpui::SharedString::from(format!("arg-{name}")))
                .w(dense(FIELD))
                .cursor_pointer()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text))
                        .child(r.shown.clone()),
                )
                .child(div().flex_1())
                .child(ic("chevron-down", 10., t.ui.text_muted))
                .on_click(move |ev, _, cx| {
                    let at = (f32::from(ev.position().x), f32::from(ev.position().y));
                    let name = name.clone();
                    st.update(cx, |s, cx| {
                        if !running {
                            of.choices(s, &name, at);
                        }
                        cx.notify();
                    })
                })
                .into_any_element()
        }
        Control::Switch => {
            let st = st.clone();
            let of = of.clone();
            let on = r.value.as_bool().unwrap_or(false);
            crate::controls::switch(format!("arg-switch-{name}"), t, on, move |on, _, cx| {
                let (cmd, args) = of.set(&name, json!(on));
                st.update(cx, |s, cx| {
                    s.run(cmd, args);
                    cx.notify();
                })
            })
            .into_any_element()
        }
    };
    let el = frame(t, &r.label, value.named(|| target).into_any_element());
    crate::kit::unless_refused(format!("arg-{}", r.name), edit, el, t)
}

/// A component's argument being typed: its names in the
/// variable list's colours, the list under it as a name is typed.
fn expression_typed(
    st: &Entity<AppState>,
    s: &AppState,
    t: &Theme,
    buf: &crate::text_field::TextField,
) -> gpui::Stateful<Div> {
    let error = s.active().is_some_and(|d| d.pane.argument_error.is_some());
    let f = div()
        .relative()
        .flex_1()
        .min_w_0()
        .h(dense(24.))
        .px(dense(7.))
        .flex()
        .items_center()
        .overflow_hidden()
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if error { t.ui.error } else { t.ui.accent }))
        .text_color(c(t.ui.text_strong))
        .child(crate::variable_list_view::probe());
    let mouse = crate::field_mouse::Mouse::new(
        st,
        &buf.shown(),
        crate::assets::MONO,
        12.,
        crate::field_mouse::part_buf(),
        |_| {},
    );
    let text = crate::expression_view::typed(t, buf, s.variables())
        .font_family(crate::assets::MONO)
        .text_size(px(12.));
    let f = f.child(mouse.wrap(text));
    mouse.on(f.id("arg-field"))
}

/// A label and its value.
pub(crate) fn frame(t: &Theme, label: &str, value: AnyElement) -> Div {
    div()
        .flex()
        .items_center()
        .min_h(dense(34.))
        .mx(dense(4.))
        .px(dense(10.))
        .child(
            div()
                // the gap before the value too: "Base description" needs it
                .w(dense(LABEL + 8.))
                .flex_none()
                .min_w_0()
                .truncate()
                .text_color(c(t.ui.text_muted))
                .child(label.to_owned()),
        )
        .child(div().flex_1().min_w_0().flex().items_center().child(value))
}

/// A value's box at rest.
fn value_box(t: &Theme) -> Div {
    div()
        .flex_none()
        .h(dense(24.))
        .px(dense(8.))
        .flex()
        .items_center()
        .gap(dense(6.))
        .overflow_hidden()
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
}

/// The panel's header, after its name: while a change of the arguments
/// builds, how long and Stop; else Defaults, greyed where every argument is
/// its default already.
pub fn head(st: &Entity<AppState>, s: &AppState) -> Option<AnyElement> {
    let d = s.active()?;
    let algo = d.state.algo.as_ref()?;
    let t = &s.theme;
    let row = div().flex().items_center().gap(dense(6.)).min_w_0();
    if let Some(since) = d
        .script
        .running
        .filter(|_| d.script.asked == Asked::Arguments)
    {
        let secs = since.elapsed().as_secs();
        let words = if secs >= 1 {
            words::building_secs_s(&secs).to_string()
        } else {
            words::BUILDING.text().into()
        };
        let key = s.key_label("algo.stop");
        return Some(
            row.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(words),
            )
            .child(
                crate::controls::small_button("args-stop", t, words::STOP.text(), true)
                    .gap(dense(6.))
                    .when_some(key, |b, key| {
                        b.child(div().text_color(c(t.ui.text_faint)).child(key))
                    })
                    .on_click(command(st, "algo.stop", Value::Null)),
            )
            .into_any_element(),
        );
    }
    let off = off_default(algo) && d.script.running.is_none();
    let theme = t.clone();
    Some(
        row.child(
            crate::controls::small_button("args-defaults", t, words::DEFAULTS.text(), off)
                .when(off, |b| {
                    b.on_click(command(st, "algo.reset_arguments", Value::Null))
                })
                .tooltip(move |_, cx| {
                    crate::kit::Tooltip::view(
                        if off {
                            words::RESET_ARGUMENTS_TO_DEFAULTS.text()
                        } else {
                            words::EVERY_ARGUMENT_IS_ITS_DEFAULT.text()
                        },
                        None,
                        &theme,
                        cx,
                    )
                })
                .grows_to_text(),
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .into_any_element(),
    )
}
