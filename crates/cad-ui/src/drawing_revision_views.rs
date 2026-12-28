//! The panels of a drawing's revisions: New Revision, Revision Cloud and
//! Revision Mark while they run, and the table's, a cloud's or a mark's
//! settings while selected. Logic is `drawing_revisions`.

use crate::app_state::AppState;
use crate::drawing_edit::{DrawingEditor, Field};
use crate::drawing_panels::{
    dropdown, input_with, key_row, label, row, seg, small_button, small_icon,
};
use crate::drawing_revisions::{Draws, Making, RevisionTool, revision_said};
use crate::kit::c;
use cad_drawing::model::{AnnId, AnnKind};
use cad_drawing::revisions::{Marked, RevisionOf, RevisionTable};
use cad_theme::Theme;
use cad_words::ui::drawing_revisions as words;
use gpui::prelude::*;
use gpui::{Div, Entity, div, px};
use serde_json::{Value, json};

fn set(prop: &str, value: Value) -> Value {
    json!({ "target": "revision", "prop": prop, "value": value })
}

fn switch(
    st: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    title: &str,
    on: bool,
    args: impl Fn(bool) -> Value + 'static,
) -> impl IntoElement {
    let st = st.clone();
    crate::kit::unless_refused(
        id,
        "drawing.set",
        crate::controls::switch_row(id, t, title, None, on, move |on, _, cx| {
            st.update(cx, |s, cx| {
                s.run("drawing.set", args(on));
                cx.notify();
            })
        }),
        t,
    )
}

fn said(t: &Theme, text: &str) -> Div {
    div()
        .min_w_0()
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .child(text.to_owned())
}

/// Which clouds and marks the sheets show.
fn shown(st: &Entity<AppState>, t: &Theme, e: &DrawingEditor) -> Div {
    let now = e.drawing.revisions.marked;
    let all = [
        (Marked::Latest, "latest", words::LATEST.text()),
        (Marked::All, "all", words::ALL.text()),
        (Marked::None, "none", words::NO_CLOUDS.text()),
    ];
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(4.))
        .child(label(t, words::SHOW_ON_THE_SHEET.text()))
        .child(seg(
            st,
            t,
            "rev-shown",
            all.iter()
                .map(|(_, k, l)| ((*l).to_owned(), "drawing.set", set("shown", json!(k))))
                .collect(),
            all.iter().position(|(m, ..)| *m == now),
        ))
}

/// The revision a cloud or mark belongs to, the newest first.
fn of_menu(
    st: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    of: &RevisionOf,
    ann: Option<AnnId>,
) -> Div {
    let revs = &e.drawing.revisions;
    let arg = |k: Value| {
        let mut a = set("of", k);
        if let Some(n) = ann {
            a["ann"] = json!(n.0);
        }
        a
    };
    let mut options = Vec::new();
    if revs.draft() || revs.latest().is_none() {
        options.push((
            words::NEXT_REVISION.text().to_owned(),
            "drawing.set",
            arg(Value::Null),
        ));
    }
    for r in revs.rows().rev() {
        options.push((revision_said(r), "drawing.set", arg(json!(r.key))));
    }
    let now = revs
        .of(of)
        .map_or_else(|| words::NEXT_REVISION.text().to_owned(), revision_said);
    row(
        t,
        words::REVISION.text(),
        dropdown(st, t, e, "rev-of", now, options),
    )
}

/// The running tool's panel, under its title.
pub(crate) fn tool(
    st: &Entity<AppState>,
    t: &Theme,
    e: &DrawingEditor,
    tool: &RevisionTool,
    mut p: Div,
) -> Div {
    if matches!(tool.making, Making::Cloud) {
        p = p.child(row(
            t,
            words::SHAPE.text(),
            seg(
                st,
                t,
                "rev-shape",
                vec![
                    (
                        words::RECTANGLE.text().into(),
                        "drawing.set",
                        set("freehand", json!(false)),
                    ),
                    (
                        words::FREEHAND.text().into(),
                        "drawing.set",
                        set("freehand", json!(true)),
                    ),
                ],
                Some(usize::from(tool.freehand)),
            ),
        ));
    }
    if !matches!(tool.making, Making::Revision(_)) {
        p = p.child(of_menu(st, t, e, &tool.of, None));
        if tool.making == Making::Cloud {
            p = p.child(switch(
                st,
                t,
                "rev-mark",
                words::MARK.text(),
                tool.with_mark,
                |on| set("mark", json!(on)),
            ));
        }
        return p.child(shown(st, t, e));
    }
    let field = |which: &'static str, value: &str, hint: Option<&str>| {
        input_with(
            st,
            t,
            e,
            Field::RevisionForm(which),
            json!({ "field": "revision_form", "which": which }),
            value.to_owned(),
            None,
            false,
            hint.map(str::to_owned),
        )
    };
    let after = match tool.making {
        Making::Revision(None) => e.revision_after(),
        _ => None,
    };
    p = p
        .child(row(
            t,
            words::REVISION.text(),
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(div().w(crate::kit::dense(64.)).flex_none().child(field(
                    "label",
                    &tool.row.label,
                    None,
                )))
                .children(after.map(|a| said(t, &words::after_label(&a).to_string()))),
        ))
        .child(label(t, words::WHAT_CHANGED.text()))
        .child(field("description", &tool.row.description, None))
        .child(row(
            t,
            words::DATE.text(),
            field("date", &tool.row.date, None),
        ))
        .child(row(
            t,
            words::APPROVED.text(),
            field("approved", &tool.row.approved, Some(words::NAME.text())),
        ))
        .child(label(t, words::MARKS.text()));
    for (i, name) in tool.made_names().into_iter().enumerate() {
        p = p.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .h(crate::kit::dense(26.))
                .child(div().text_size(px(12.)).child(name))
                .child(small_icon(
                    st,
                    t,
                    format!("rev-drop-{i}"),
                    "x",
                    12.,
                    words::REMOVE.text().into(),
                    "drawing.set",
                    set("drop", json!(i)),
                    true,
                )),
        );
    }
    let draw = |d: Draws, id: &'static str, icon: &'static str, text: &str, key: &str| {
        let on = tool.draws == Some(d);
        let s = st.clone();
        let args = set("draw", json!(key));
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .justify_center()
            .gap(crate::kit::dense(6.))
            .h(crate::kit::dense(28.))
            .rounded(crate::kit::radius(6.))
            .border_1()
            .border_color(c(if on { t.ui.accent } else { t.ui.border }))
            .bg(c(if on { t.ui.accent_bg } else { t.ui.bg_base }))
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .text_size(px(12.))
            .child(crate::kit::ic(
                icon,
                14.,
                if on { t.ui.accent } else { t.ui.text_muted },
            ))
            .child(text.to_owned())
            .on_click(move |_, _, cx| {
                s.update(cx, |s, cx| {
                    s.run("drawing.set", args.clone());
                    cx.notify();
                })
            })
    };
    p = p.child(
        div()
            .flex()
            .gap(crate::kit::dense(6.))
            .child(draw(
                Draws::Cloud,
                "rev-draw-cloud",
                "d-revision-cloud",
                words::DRAW_CLOUD.text(),
                "cloud",
            ))
            .child(draw(
                Draws::Mark,
                "rev-place-mark",
                "d-revision-mark",
                words::PLACE_MARK.text(),
                "mark",
            )),
    );
    p
}

/// A selected revision table's panel.
pub(crate) fn table(
    st: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    e: &DrawingEditor,
    a: AnnId,
    table: &RevisionTable,
    mut p: Div,
) -> Div {
    let revs = &e.drawing.revisions;
    let arg = move |prop: &str, v: Value| {
        let mut x = set(prop, v);
        x["ann"] = json!(a.0);
        x
    };
    if e.imbrex {
        match &revs.released {
            // the revision this version is
            Some(r) if r.label.is_some() => {
                let own = r.rows.last();
                p = p.child(row(
                    t,
                    words::REVISION.text(),
                    div()
                        .text_size(px(12.))
                        .child(r.label.clone().unwrap_or_default()),
                ));
                if let Some(own) = own {
                    p = p
                        .child(row(
                            t,
                            words::RELEASED.text(),
                            div().text_size(px(12.)).child(own.date.clone()),
                        ))
                        .child(row(
                            t,
                            words::APPROVED.text(),
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .child(own.approved.clone()),
                        ));
                }
            }
            _ => {
                p = p
                    .child(label(t, words::NEXT_REVISION.text()))
                    .child(input_with(
                        st,
                        t,
                        e,
                        Field::RevisionNext,
                        json!({ "field": "revision_next" }),
                        revs.next_text().to_owned(),
                        None,
                        false,
                        Some(words::WHAT_CHANGED.text().into()),
                    ))
                    .child(said(t, words::FILLED_IN_AS_THE_MESSAGE.text()));
            }
        }
    } else {
        // the typed ones, to change or take out
        p = p.child(label(t, words::REVISIONS.text()));
        if revs.typed.is_empty() {
            p = p.child(said(t, words::NO_REVISIONS_YET.text()));
        }
        for (i, r) in revs.typed.iter().enumerate().rev() {
            p = p.child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(4.))
                    .h(crate::kit::dense(26.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .child(revision_said(r)),
                    )
                    .child(small_icon(
                        st,
                        t,
                        format!("rev-edit-{i}"),
                        "edit",
                        12.,
                        words::EDIT_REVISION.text().into(),
                        "annotate.new_revision",
                        json!({ "edit": r.key }),
                        false,
                    ))
                    .child(small_icon(
                        st,
                        t,
                        format!("rev-remove-{i}"),
                        "x",
                        12.,
                        words::DELETE_REVISION.text().into(),
                        "drawing.set",
                        set("remove", json!(r.key)),
                        true,
                    )),
            );
        }
        p = p.child(small_button(
            st,
            t,
            "rev-new",
            words::NEW_REVISION.text(),
            "annotate.new_revision",
            Value::Null,
        ));
    }
    let rows = [
        (None, words::ALL.text().to_owned()),
        (Some(3), words::last_n(3).to_string()),
        (Some(5), words::last_n(5).to_string()),
    ];
    p = p.child(row(
        t,
        words::ROWS.text(),
        seg(
            st,
            t,
            "rev-rows",
            rows.iter()
                .map(|(n, l)| (l.clone(), "drawing.set", arg("rows", json!(n))))
                .collect(),
            rows.iter().position(|(n, _)| *n == table.rows),
        ),
    ));
    if e.imbrex {
        p = p.child(switch(
            st,
            t,
            "rev-prototypes",
            words::PROTOTYPES.text(),
            table.prototypes,
            move |on| arg("prototypes", json!(on)),
        ));
        if revs.draft() {
            p = p.child(switch(
                st,
                t,
                "rev-next-row",
                words::NEXT_ROW.text(),
                table.next_row,
                move |on| arg("next_row", json!(on)),
            ));
        }
    }
    p.child(keys(state, t))
}

/// A selected cloud's or mark's panel.
pub(crate) fn mark(
    st: &Entity<AppState>,
    state: &AppState,
    t: &Theme,
    e: &DrawingEditor,
    a: AnnId,
    kind: &AnnKind,
    p: Div,
) -> Div {
    let of = match kind {
        AnnKind::RevisionCloud(x) => &x.of,
        AnnKind::RevisionMark(x) => &x.of,
        _ => return p,
    };
    p.child(of_menu(st, t, e, of, Some(a)))
        .child(shown(st, t, e))
        .child(keys(state, t))
}

fn keys(state: &AppState, t: &Theme) -> Div {
    key_row(
        state,
        t,
        vec![
            ("drawing.grab", words::KEY_MOVE.text()),
            ("edit.delete", words::KEY_DELETE.text()),
        ],
    )
}
