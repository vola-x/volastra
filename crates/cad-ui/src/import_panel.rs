//! Import's floating panel, in the feature panel's frame
//! (`feature_overlay::panel`): the file, with how far the read is while it
//! loads; "Make a body of" Each solid / Each part (one of a choice:
//! `controls::segmented`); the options (switches); and the bodies found,
//! an All tick over a well of their own that scrolls, each ticked or not,
//! "N more to read" below while they come. Under the file, Update from
//! File and what it last did. Every click runs a command (`app_import`).

use crate::app_state::AppState;
use crate::controls::{Segment, Tone, segmented, switch_row};
use crate::feature_edit::FeatureTool;
use crate::feature_overlay::stop;
use crate::import_edit::{ImportOp, Ticks};
use crate::kit::{c, ic};
use crate::tool_words::ImportMake;
use cad_core::document::BodyKind;
use cad_theme::Theme;
use cad_words::ui::import_panel as words;
use gpui::{
    Div, Entity, FontWeight, InteractiveElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px, relative,
};
use serde_json::json;

use crate::feature_overlay::{Keys, finish_and, finish_keys, typed};

fn run(
    state: &Entity<AppState>,
    id: &'static str,
    args: serde_json::Value,
) -> impl Fn(&mut gpui::App) + use<> {
    let st = state.clone();
    move |cx| {
        st.update(cx, |s, cx| {
            s.run(id, args.clone());
            cx.notify();
        })
    }
}

/// A tick box: on, off, or some of a list (All).
pub fn checkbox(t: &Theme, ticks: Ticks) -> Div {
    let on = ticks != Ticks::None;
    let mut b = div()
        .size(crate::kit::dense(14.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(3.))
        .border_1()
        .border_color(c(if on { t.ui.accent } else { t.ui.border_strong }))
        .bg(c(if on { t.ui.accent } else { t.ui.bg_base }));
    match ticks {
        Ticks::All => b = b.child(ic("check", 11., t.ui.accent_fg)),
        Ticks::Some => {
            b = b.child(
                div()
                    .w(crate::kit::dense(8.))
                    .h(px(2.))
                    .rounded(px(1.))
                    .bg(c(t.ui.accent_fg)),
            )
        }
        Ticks::None => {}
    }
    b
}

/// A section as the feature panel draws them: its header folds it away
/// (remembered per key); `folded` folds it whatever was asked (Options,
/// while the bodies come in); `count` after the title.
#[allow(clippy::too_many_arguments)]
fn section(
    state: &Entity<AppState>,
    app: &AppState,
    t: &Theme,
    key: &'static str,
    title: &'static str,
    count: Option<String>,
    folded: bool,
    body: Div,
) -> Div {
    let folded = folded || app.folded.contains(key);
    let why = app.viewing().then(|| app.locked_why()).flatten();
    let st = state.clone();
    let mut head = div()
        .id(key)
        .flex_none()
        .h(crate::kit::dense(30.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .px(crate::kit::dense(10.))
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.text_muted))
        .hover(|s| s.text_color(c(t.ui.text)))
        .child(ic(
            if folded {
                "chevron-right"
            } else {
                "chevron-down"
            },
            11.,
            t.ui.text_muted,
        ))
        .child(title);
    if let Some(count) = count.filter(|c| !c.is_empty()) {
        head = head.child(div().ml(crate::kit::dense(4.)).child(count));
    }
    let head = head
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.toggle_tool_section(key);
                cx.notify();
            });
        });
    let mut sec = div()
        .flex_none()
        .mt(crate::kit::dense(6.))
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(head);
    if !folded {
        sec = sec.child(crate::kit::inert(
            key,
            body.px(crate::kit::dense(10.))
                .pb(crate::kit::dense(4.))
                .flex()
                .flex_col()
                .gap(crate::kit::dense(4.)),
            why.as_ref(),
            t,
        ));
    }
    sec
}

/// The file, and while it loads how far it is.
fn file_section(state: &Entity<AppState>, app: &AppState, op: &ImportOp, t: &Theme) -> Div {
    let mut body = div().child(
        div()
            .h(crate::kit::dense(28.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .pl(crate::kit::dense(6.))
            .text_size(px(12.))
            .child(ic("file", 14., t.ui.text_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(c(t.ui.text))
                    .child(op.name().to_owned()),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(op.size_text()),
            ),
    );
    if op.loading() {
        // reading: nothing to update from yet
    } else if let Some(line) = op.update_line() {
        // what the last Update from File did
        body = body.child(
            div()
                .pl(crate::kit::dense(6.))
                .pb(crate::kit::dense(4.))
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(c(t.ui.text_muted))
                .child(line.render().into_owned()),
        );
    }
    if let Some(why) = &op.file.fixed {
        // it stands for a step of another program's file: why, and no file of
        // its own to read again
        body = body.child(
            div()
                .pl(crate::kit::dense(6.))
                .pb(crate::kit::dense(4.))
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(c(t.ui.text_muted))
                .child(crate::kit::Said::said(&words::not_editable_because(
                    why.clone(),
                ))),
        );
    } else if !op.loading() {
        body = body.child(
            div()
                .flex()
                .justify_end()
                .child(crate::feature_overlay::action_button(
                    state,
                    t,
                    "import-update",
                    words::UPDATE_FROM_FILE.text(),
                    None,
                    words::READ_THE_FILE_AGAIN_FROM_WHERE.text(),
                    |s| {
                        s.run("import.update_from_file", json!({}));
                    },
                )),
        );
    }
    if let Some((line, fraction)) = op.progress_line() {
        let bar = div()
            .h(px(4.))
            .rounded(px(2.))
            .bg(c(t.ui.bg_base))
            .overflow_hidden()
            .child(
                div()
                    .h(px(4.))
                    .rounded(px(2.))
                    .w(relative(fraction.unwrap_or(0.0).clamp(0.0, 1.0) as f32))
                    .bg(c(t.ui.accent)),
            );
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(crate::kit::dense(6.))
                .pt(crate::kit::dense(2.))
                .pb(crate::kit::dense(4.))
                .pl(crate::kit::dense(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(crate::kit::dense(8.))
                        .text_size(px(12.))
                        .text_color(c(t.ui.text))
                        .child(ic("spinner", 12., t.ui.accent))
                        .child(div().flex_1().child(line)),
                )
                .child(bar),
        );
    }
    section(
        state,
        app,
        t,
        "import.file",
        words::FILE.text(),
        None,
        false,
        body,
    )
}

/// An algorithmic part's arguments: the Arguments panel's rows for the set it
/// runs its script with, each change read again, and what the set comes to.
fn arguments_section(
    state: &Entity<AppState>,
    app: &AppState,
    op: &ImportOp,
    t: &Theme,
) -> Option<Div> {
    use crate::arguments_panel::{ArgsOf, LABEL, frame, row};
    use crate::part_state::PartField;
    use gpui::IntoElement as _;
    let set = op.file.algo.as_ref()?;
    let d = app.active()?;
    let typing = d.pane.typing.as_ref().and_then(|e| match &e.target {
        PartField::ImportArgument(name) => Some((name.as_str(), &e.buf)),
        _ => None,
    });
    d.pane.tab_order.begin(ArgsOf::Import.form());
    let mut body = div().mx(crate::kit::dense(-10.));
    for r in &crate::app_algo_args::rows_of(&set.declared, &set.values, d.units) {
        let typed = typing.filter(|(name, _)| *name == r.name).map(|(_, b)| b);
        body = body.child(row(state, app, t, r, typed, op.loading(), &ArgsOf::Import));
        if typed.is_some()
            && let Some(why) = d.pane.argument_error.clone()
        {
            body = body.child(
                div()
                    .ml(crate::kit::dense(LABEL + 20.))
                    .mr(crate::kit::dense(12.))
                    .mb(crate::kit::dense(4.))
                    .min_w_0()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.error))
                    .child(crate::kit::Said::said(&why)),
            );
        }
    }
    let number: gpui::AnyElement = match &set.part_number {
        Some(n) => div()
            .min_w_0()
            .truncate()
            .font_family(crate::assets::MONO)
            .text_size(px(12.))
            .text_color(c(t.ui.text_strong))
            .child(n.clone())
            .into_any_element(),
        None => div()
            .text_color(c(t.ui.text_faint))
            .child(words::NOT_GIVEN.text())
            .into_any_element(),
    };
    body = body.child(frame(t, words::PART_NUMBER.text(), number));
    if let Some(f) = &set.failed {
        let at = f
            .line
            .map(|l| words::its_script_fails_at_line_l(&l).to_string())
            .unwrap_or_default();
        body = body.child(
            div()
                .mx(crate::kit::dense(14.))
                .min_w_0()
                .text_size(px(11.5))
                .text_color(c(t.ui.error))
                .child(format!("{at}{}", f.message.trim_end())),
        );
    }
    Some(section(
        state,
        app,
        t,
        "import.arguments",
        words::ARGUMENTS.text(),
        None,
        false,
        body,
    ))
}

/// What it makes a body of: each solid, or each part of the file.
fn make_section(state: &Entity<AppState>, app: &AppState, op: &ImportOp, t: &Theme) -> Div {
    let st = state.clone();
    let choice = segmented(
        "import-make",
        t,
        Tone::Accent,
        vec![
            Segment::new(ImportMake::Solid, words::EACH_SOLID.text())
                .tip(words::A_BODY_OF_EACH_SOLID_AND.text()),
            Segment::new(ImportMake::Part, words::EACH_PART.text())
                .tip(words::A_BODY_OF_EACH_PART_OF.text()),
        ],
        Some(&op.make),
        move |make, _, cx| {
            let word = match make {
                ImportMake::Solid => "solid",
                ImportMake::Part => "part",
            };
            st.update(cx, |s, cx| {
                s.run("import.make", json!({ "make": word }));
                cx.notify();
            });
        },
    );
    section(
        state,
        app,
        t,
        "import.make",
        words::MAKE_A_BODY_OF.text(),
        None,
        false,
        div().child(choice),
    )
}

/// The options the engine honours, and what it does unasked.
fn options_section(state: &Entity<AppState>, app: &AppState, op: &ImportOp, t: &Theme) -> Div {
    let switch =
        |id: &'static str, label: &'static str, tip: &'static str, on: bool, key: &'static str| {
            let st = state.clone();
            switch_row(id, t, label, Some(tip.into()), on, move |v, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("import.option", json!({ key: v }));
                    cx.notify();
                });
            })
        };
    let left = if op.file.skipped.is_empty() {
        words::CURVES_AND_POINTS_ARE_LEFT_OUT.text().to_owned()
    } else {
        words::and_left_out(cad_words::and_list_of(&op.file.skipped)).to_string()
    };
    let body = div()
        .child(switch(
            "import-hidden",
            words::HIDDEN_PARTS.text(),
            words::THE_PARTS_THE_FILE_HIDES_ARE.text(),
            op.hidden,
            "hidden",
        ))
        .child(switch(
            "import-sew",
            words::SEW_LOOSE_FACES_INTO_SOLIDS.text(),
            words::LOOSE_FACES_WHOSE_EDGES_MEET_ARE.text(),
            op.sew,
            "sew",
        ))
        .child(
            div()
                .py(crate::kit::dense(2.))
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(c(t.ui.text_muted))
                .child(words::in_millimetres_as_the_file_is(&left).to_string()),
        );
    // folded while the bodies come in: the list is what changes
    section(
        state,
        app,
        t,
        "import.options",
        words::OPTIONS.text(),
        None,
        op.loading(),
        body,
    )
}

/// One body, ticked or not: a click ticks or unticks it.
fn body_row(
    state: &Entity<AppState>,
    t: &Theme,
    i: usize,
    name: &str,
    kind: BodyKind,
    on: bool,
) -> impl gpui::IntoElement {
    let toggle = run(state, "import.toggle", json!({ "body": name }));
    div()
        .id(("import-body", i))
        .flex_none()
        .h(crate::kit::dense(26.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(8.))
        .rounded(crate::kit::radius(5.))
        .text_size(px(12.))
        .text_color(c(if on { t.ui.text } else { t.ui.text_muted }))
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(checkbox(t, if on { Ticks::All } else { Ticks::None }))
        .child(ic(
            if kind == BodyKind::Surface {
                "surface"
            } else {
                "solid"
            },
            13.,
            if on { t.ui.text_muted } else { t.ui.text_faint },
        ))
        .child(div().flex_1().min_w_0().truncate().child(name.to_owned()))
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(move |_, _, cx| toggle(cx))
}

/// The bodies found: All, then a well of them that scrolls, taking what
/// the panel has left.
fn bodies_section(state: &Entity<AppState>, app: &AppState, op: &ImportOp, t: &Theme) -> Div {
    let ticks = op.ticks();
    let all = run(state, "import.all", json!({ "on": ticks != Ticks::All }));
    let head = div()
        .id("import-all")
        .flex_none()
        .h(crate::kit::dense(28.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(8.))
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .child(checkbox(
            t,
            if op.found.is_empty() {
                Ticks::All
            } else {
                ticks
            },
        ))
        .child(div().flex_1().child(words::ALL.text()))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(words::OR_CLICK_THEM_IN_THE_VIEW.text()),
        )
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(move |_, _, cx| all(cx));
    let (pane, scroll) = crate::controls::scroll_y("import-bodies-well");
    let why = app.viewing().then(|| app.locked_why()).flatten();
    let mut list = div()
        .flex()
        .flex_col()
        .px(crate::kit::dense(3.))
        .py(crate::kit::dense(3.));
    for (i, b) in op.found.iter().enumerate() {
        list = list.child(body_row(state, t, i, &b.name, b.kind, b.ticked));
    }
    if let Some(more) = op.more_line() {
        list = list.child(
            div()
                .flex_none()
                .h(crate::kit::dense(26.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .px(crate::kit::dense(8.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(ic("spinner", 13., t.ui.text_faint))
                .child(more),
        );
    }
    // as tall as its bodies, shrinking (and scrolling) when the panel
    // reaches the view's height
    let well = div()
        .min_h_0()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .overflow_hidden()
        .child(crate::controls::with_thumb(
            pane.min_h_0()
                .child(crate::kit::inert("import-bodies", list, why.as_ref(), t)),
            scroll,
            false,
            t,
        ));
    let folded = app.folded.contains("import.bodies");
    let st = state.clone();
    let mut title = div()
        .id("import.bodies")
        .flex_none()
        .h(crate::kit::dense(30.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .px(crate::kit::dense(10.))
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.text_muted))
        .hover(|s| s.text_color(c(t.ui.text)))
        .child(ic(
            if folded {
                "chevron-right"
            } else {
                "chevron-down"
            },
            11.,
            t.ui.text_muted,
        ))
        .child(words::BODIES.text());
    let count = op.count_line();
    if !count.is_empty() {
        title = title.child(div().ml(crate::kit::dense(4.)).child(count));
    }
    let title = title
        .on_mouse_down(MouseButton::Left, stop)
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.toggle_tool_section("import.bodies");
                cx.notify();
            });
        });
    let mut sec = div()
        .mt(crate::kit::dense(6.))
        .flex()
        .flex_col()
        .min_h_0()
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(title);
    if folded {
        return sec.flex_none();
    }
    sec = sec.child(
        div()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(crate::kit::dense(4.))
            .px(crate::kit::dense(10.))
            .pb(crate::kit::dense(4.))
            .child(crate::kit::inert("import-all", head, why.as_ref(), t))
            .child(well),
    );
    sec
}

/// The panel's body below its header, and its keys.
pub fn body(state: &Entity<AppState>, app: &AppState, op: &ImportOp, t: &Theme) -> (Div, Keys) {
    // a CAD part's bodies come as it saved them: STEP's choices are
    // not shown for it
    let step = !op.of_part();
    let body = div()
        .min_h_0()
        .flex()
        .flex_col()
        .child(file_section(state, app, op, t))
        .children(arguments_section(state, app, op, t))
        .children(step.then(|| make_section(state, app, op, t)))
        .children(step.then(|| options_section(state, app, op, t)))
        .child(bodies_section(state, app, op, t));
    let keys = if op.loading() {
        finish_keys(app)
    } else {
        finish_and(
            app,
            vec![(
                words::TICK_OR_UNTICK_A_BODY.text(),
                typed(words::CLICK.text()),
            )],
        )
    };
    (body, keys)
}

/// Why OK waits while the file is read, in its greyed row's tooltip.
pub const OK_WAITS: cad_words::Msg = words::NOTHING_TO_KEEP_UNTIL_THE_FILE;

/// The OK key is faint while there is nothing to keep yet.
pub fn ok_waits(tool: &FeatureTool) -> bool {
    tool.op
        .as_ref()
        .and_then(crate::feature_ops::Op::import)
        .is_some_and(ImportOp::loading)
}

/// Import asking where its bodies come from: a STEP file from another
/// program, a CAD part's file, a part in the PDM, or an algorithmic part's
/// file with the arguments set in its panel, a row each over the window;
/// Cancel or Esc drops it. The PDM's row is greyed, saying why, while the PDM
/// is off or signed out.
pub fn source_dialog(st: &Entity<AppState>, s: &AppState) -> Option<gpui::AnyElement> {
    use gpui::IntoElement as _;
    if !s.files.import_from {
        return None;
    }
    let t = &s.theme;
    let pdm_not = s.import_from_pdm_not();
    let row = |id: &'static str,
               icon: &'static str,
               title: &'static str,
               note: &'static str,
               from: &'static str,
               why: Option<String>| {
        let on = why.is_none();
        let ink = if on {
            t.ui.text_strong
        } else {
            t.ui.text_faint
        };
        let mut el = div()
            .id(id)
            .flex()
            .items_center()
            .gap(crate::kit::dense(12.))
            .px(crate::kit::dense(12.))
            .py(crate::kit::dense(10.))
            .rounded(crate::kit::radius(8.))
            .border_1()
            .border_color(c(t.ui.border))
            .child(ic(
                icon,
                20.,
                if on { t.ui.text_muted } else { t.ui.text_faint },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(ink))
                            .child(title),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_faint))
                            .child(note),
                    ),
            );
        if let Some(why) = why {
            let theme = t.clone();
            el = el.tooltip(move |_, cx| {
                crate::kit::Tooltip::why(title, None, Some(why.clone()), &theme, cx)
            });
        } else {
            let (border, bg) = (c(t.ui.accent), c(t.ui.bg_hover));
            let go = run(st, "feature.import", json!({ "from": from }));
            el = el
                .cursor_pointer()
                .hover(move |x| x.border_color(border).bg(bg))
                .on_click(move |_, _, cx| go(cx));
        }
        crate::targets::Named::named(el, move || format!("import-from/{from}"))
    };
    let card = div()
        .id("import-from-dialog")
        .w(crate::kit::dense(440.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(10.))
        .p(crate::kit::dense(18.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 32.))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::IMPORT_FROM.text()),
        )
        .child(row(
            "import-from-step",
            "import-bodies",
            words::STEP_FILE.text(),
            words::BODIES_FROM_ANOTHER_CAD_PROGRAM.text(),
            "step",
            None,
        ))
        .child(row(
            "import-from-cad",
            "part",
            words::VOLASTRA_PART.text(),
            words::A_PARTS_BODIES_AS_IT_WAS.text(),
            "cad",
            None,
        ))
        .child(row(
            "import-from-pdm",
            "dock-pdm",
            words::IMBREX_PART.text(),
            words::A_PARTS_NEWEST_RELEASE_IN_IMBREX.text(),
            "pdm",
            pdm_not.map(|t| t.render().into_owned()),
        ))
        .child(row(
            "import-from-algo",
            "algo-part",
            words::ALGORITHMIC_PART.text(),
            words::A_PART_A_SCRIPT_MAKES_WITH.text(),
            "algo",
            None,
        ))
        .child(
            div()
                .pt(crate::kit::dense(4.))
                .flex()
                .child(div().flex_1())
                .child(crate::file_views::button(
                    st,
                    t,
                    "import-from-cancel".into(),
                    cad_words::app::CANCEL.text(),
                    Some(words::ESC.text()),
                    false,
                    ("feature.import", json!({ "cancel": true })),
                )),
        );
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
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card)
            .into_any_element(),
    )
}
