//! The file side's views: the native Open and Save As
//! dialogs the state asks for, the question under a tab that closes with
//! unsaved changes or a run it would stop, and the one when quitting; an
//! extension's Delete question. State and commands are in
//! `files.rs` and `extension_state.rs`; every button runs a command.

use crate::app_state::AppState;
use crate::extension_state::Running;
use crate::files::{FileDialog, Place, Target};
use crate::kit::{c, command, key_hint};
use crate::targets::Named as _;
use cad_theme::Theme;
use cad_words::ui::file_views as words;
use gpui::{
    App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use serde_json::{Value, json};

/// Shows the dialogs the state asked for, and quits when it says to.
/// Called by the window on every tick.
pub fn pump(state: &Entity<AppState>, cx: &mut App) {
    // asked to quit from outside (SIGTERM): as Quit, the window brought
    // forward to ask about unsaved work there
    if crate::files::term_asked() {
        log::info!("asked to quit (SIGTERM): quitting as Quit does");
        state.update(cx, |s, cx| {
            s.run("file.quit", Value::Null);
            cx.notify();
        });
        cx.activate(true);
    }
    // an Open panel macOS could not show: said, as a Save panel's is
    if let Some(why) = crate::path_pick::take_failure() {
        state.update(cx, |s, cx| {
            s.run("file.panel_failed", json!({ "why": why, "panel": "open" }));
            cx.notify();
        });
    }
    let (dialogs, quit, copy) = state.update(cx, |s, _| {
        // a value clicked to copy: the clipboard is the
        // window's; never the user's under the harness or in tests
        let copy = s.clipboard_out.take().filter(|_| s.clipboard_writes);
        let mut dialogs = std::mem::take(&mut s.files.dialogs);
        // a web page in the user's browser: the same rule as the clipboard
        if !s.clipboard_writes {
            dialogs.retain(|d| !matches!(d, crate::files::FileDialog::OpenUrl { .. }));
        }
        (dialogs, s.take_quit(), copy)
    });
    if let Some(text) = copy {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
    }
    for dialog in dialogs {
        show(state, dialog, cx);
    }
    if quit {
        state.update(cx, |s, _| s.clean_exit());
        cx.quit();
    }
}

/// Runs what a panel answered, in the window that asked for the panel: a part opened there opens in it.
fn run_later(
    state: &Entity<AppState>,
    win: crate::windows::WinId,
    id: &'static str,
    args: Value,
    cx: &mut gpui::AsyncApp,
) {
    state.update(cx, |s, cx| {
        s.enter_used(win);
        s.run(id, args);
        cx.notify();
    });
}

fn show(state: &Entity<AppState>, dialog: FileDialog, cx: &mut App) {
    let st = state.clone();
    // the window last used asked for it
    let win = state.read(cx).windows.front;
    match dialog {
        FileDialog::Open { .. } => {
            let pick = crate::path_pick::choose_files(cx, words::OPEN.text(), true);
            cx.spawn(async move |cx| {
                if let Some(paths) = pick.await {
                    let paths: Vec<String> =
                        paths.iter().map(|p| p.display().to_string()).collect();
                    run_later(&st, win, "file.open", json!({ "paths": paths }), cx);
                }
            })
            .detach();
        }
        FileDialog::AddModel { .. } => {
            let pick = crate::path_pick::choose_files(cx, words::ADD_MODEL.text(), false);
            cx.spawn(async move |cx| {
                if let Some(paths) = pick.await
                    && let Some(p) = paths.first()
                {
                    run_later(
                        &st,
                        win,
                        "drawing.add_model",
                        json!({ "path": p.display().to_string() }),
                        cx,
                    );
                }
            })
            .detach();
        }
        FileDialog::InsertComponent { .. } => {
            let pick = crate::path_pick::choose_files(cx, words::INSERT.text(), false);
            cx.spawn(async move |cx| {
                if let Some(paths) = pick.await
                    && let Some(p) = paths.first()
                {
                    run_later(
                        &st,
                        win,
                        "assembly.insert",
                        json!({ "path": p.display().to_string(), "place": true }),
                        cx,
                    );
                }
            })
            .detach();
        }
        FileDialog::Pick {
            prompt,
            command,
            args,
        } => {
            let pick = crate::path_pick::choose_files(cx, prompt, false);
            cx.spawn(async move |cx| {
                if let Some(paths) = pick.await
                    && let Some(p) = paths.first()
                {
                    let mut args = args;
                    if let Some(o) = args.as_object_mut() {
                        o.insert("path".into(), json!(p.display().to_string()));
                    } else {
                        args = json!({ "path": p.display().to_string() });
                    }
                    run_later(&st, win, command, args, cx);
                }
            })
            .detach();
        }
        FileDialog::LocatePart { component, .. } => {
            let pick = crate::path_pick::choose_files(cx, words::LOCATE.text(), false);
            cx.spawn(async move |cx| {
                if let Some(paths) = pick.await
                    && let Some(p) = paths.first()
                {
                    run_later(
                        &st,
                        win,
                        "assembly.locate_part",
                        json!({ "component": component, "path": p.display().to_string() }),
                        cx,
                    );
                }
            })
            .detach();
        }
        FileDialog::Import { prompt, .. } => {
            let pick = crate::path_pick::choose_files(cx, prompt, false);
            cx.spawn(async move |cx| {
                if let Some(paths) = pick.await
                    && let Some(p) = paths.first()
                {
                    run_later(
                        &st,
                        win,
                        "feature.import",
                        json!({ "path": p.display().to_string() }),
                        cx,
                    );
                }
            })
            .detach();
        }
        FileDialog::UpdateFrom { feature, .. } => {
            // the open panel starts in no folder of ours (gpui's did not
            // take one): the status bar
            // names the file and where it was
            let pick = crate::path_pick::choose_files(cx, words::UPDATE.text(), false);
            cx.spawn(async move |cx| {
                if let Some(paths) = pick.await
                    && let Some(p) = paths.first()
                {
                    run_later(
                        &st,
                        win,
                        "import.update_from_file",
                        json!({ "feature": feature.to_string(), "path": p.display().to_string() }),
                        cx,
                    );
                }
            })
            .detach();
        }
        FileDialog::Locate { model, .. } => {
            let pick = crate::path_pick::choose_files(cx, words::LOCATE.text(), false);
            cx.spawn(async move |cx| {
                if let Some(paths) = pick.await
                    && let Some(p) = paths.first()
                {
                    run_later(
                        &st,
                        win,
                        "drawing.locate_model",
                        json!({ "model": model, "path": p.display().to_string() }),
                        cx,
                    );
                }
            })
            .detach();
        }
        // the print panel shows on the window; what went wrong is said
        FileDialog::Print {
            pdf,
            size_mm,
            title,
            to,
        } => {
            let printing = crate::print_panel::print(
                cx,
                crate::print_panel::PrintJob {
                    pdf,
                    size_mm,
                    title,
                    to: to.clone(),
                },
            );
            cx.spawn(async move |cx| {
                let args = match printing.await {
                    Err(e) => match &to {
                        Some(p) => json!({ "failed": e, "path": p.display().to_string() }),
                        None => json!({ "failed": e }),
                    },
                    Ok(()) => match to {
                        Some(p) => json!({ "printed": p.display().to_string() }),
                        None => return,
                    },
                };
                run_later(&st, win, "file.print", args, cx);
            })
            .detach();
        }
        // the panel asks before replacing a file: not asked again
        FileDialog::Export { dir, name } => {
            let pick = crate::path_pick::choose_new_path(cx, &dir, Some(&name));
            cx.spawn(async move |cx| match pick.await {
                Ok(Some(path)) => run_later(
                    &st,
                    win,
                    "part.export_run",
                    json!({ "path": path.display().to_string(), "panel": true }),
                    cx,
                ),
                Ok(None) => {}
                Err(why) => run_later(&st, win, "file.panel_failed", json!({ "why": why }), cx),
            })
            .detach();
        }
        FileDialog::SaveTemplate { dir, name, uid } => {
            let pick = crate::path_pick::choose_new_path(cx, &dir, Some(&name));
            cx.spawn(async move |cx| match pick.await {
                Ok(Some(path)) => run_later(
                    &st,
                    win,
                    "part_template.write",
                    json!({ "uid": uid, "path": path.display().to_string() }),
                    cx,
                ),
                Ok(None) => {}
                Err(why) => run_later(&st, win, "file.panel_failed", json!({ "why": why }), cx),
            })
            .detach();
        }
        FileDialog::DrawingExport { dir, name } => {
            let pick = crate::path_pick::choose_new_path(cx, &dir, Some(&name));
            cx.spawn(async move |cx| match pick.await {
                Ok(Some(path)) => run_later(
                    &st,
                    win,
                    "drawing.export_run",
                    json!({ "path": path.display().to_string(), "panel": true }),
                    cx,
                ),
                Ok(None) => {}
                Err(why) => run_later(&st, win, "file.panel_failed", json!({ "why": why }), cx),
            })
            .detach();
        }
        FileDialog::Reveal { path } => cx.reveal_path(&path),
        FileDialog::OpenWithSystem { path } => cx.open_with_system(&path),
        FileDialog::OpenUrl { url } => cx.open_url(&url),
        FileDialog::SaveAs {
            target,
            dir,
            name,
            then,
        } => {
            let pick = crate::path_pick::choose_new_path(cx, &dir, Some(&name));
            let then = then.arg();
            cx.spawn(async move |cx| {
                let mut args = target;
                let mut failed = None;
                if let Some(map) = args.as_object_mut() {
                    map.insert("then".into(), json!(then));
                    match pick.await {
                        Ok(Some(path)) => {
                            map.insert("path".into(), json!(path.display().to_string()));
                        }
                        Ok(None) => {
                            map.insert("cancel".into(), json!(true));
                        }
                        // what waited on it stops as on Cancel, and the
                        // status bar says why
                        Err(why) => {
                            map.insert("cancel".into(), json!(true));
                            failed = Some(why);
                        }
                    }
                }
                run_later(&st, win, "file.save_as", args, cx);
                if let Some(why) = failed {
                    run_later(&st, win, "file.panel_failed", json!({ "why": why }), cx);
                }
            })
            .detach();
        }
    }
}

/// A folder as the user reads it: `~/Documents/Parts` (whole on Windows).
pub fn home_relative(dir: &std::path::Path) -> String {
    cad_kernel::written::shown(dir)
}

/// A button in a question: outlined, or filled when it is the answer
/// Enter gives.
pub(crate) fn button(
    state: &Entity<AppState>,
    t: &Theme,
    id: String,
    text: &str,
    key: Option<&str>,
    primary: bool,
    run: (&'static str, Value),
) -> impl IntoElement {
    button_waiting(state, t, id, text, key, primary, run, None)
}

/// [`button`], greyed while it `waits` (why, in its tooltip: every greyed
/// button says why it waits), when it runs nothing.
#[allow(clippy::too_many_arguments)]
pub(crate) fn button_waiting(
    state: &Entity<AppState>,
    t: &Theme,
    id: String,
    text: &str,
    key: Option<&str>,
    primary: bool,
    run: (&'static str, Value),
    waits: Option<String>,
) -> impl IntoElement {
    let name = format!("button/{text}");
    let mut b = div()
        .id(gpui::SharedString::from(id))
        .h(crate::kit::dense(28.))
        .px(crate::kit::dense(10.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(7.))
        .child(text.to_owned());
    if primary {
        b = b
            .bg(c(t.ui.accent))
            .text_color(c(t.ui.bg_base))
            .font_weight(FontWeight::SEMIBOLD);
    } else {
        b = b.border_1().border_color(c(t.ui.border));
    }
    if let Some(why) = waits {
        let (title, theme) = (text.to_owned(), t.clone());
        b = b.opacity(0.4).tooltip(move |_, cx| {
            crate::kit::Tooltip::why(title.clone(), None, Some(why.clone()), &theme, cx)
        });
        if let Some(k) = key {
            b = b.child(key_hint(
                k.to_owned(),
                if primary {
                    t.ui.bg_base
                } else {
                    t.ui.text_faint
                },
                11.,
            ));
        }
        return b.named(|| name);
    }
    b = b.cursor_pointer();
    b = if primary {
        b.hover(|s| s.opacity(0.9))
    } else {
        b.hover(|s| s.bg(c(t.ui.bg_hover)))
    };
    if let Some(k) = key {
        b = b.child(key_hint(
            k.to_owned(),
            if primary {
                t.ui.bg_base
            } else {
                t.ui.text_faint
            },
            11.,
        ));
    }
    b.on_click(command(state, run.0, run.1)).named(|| name)
}

/// A small round button inside a line of text: the Stop of a hold's pill
/// and of a tool's header while it builds.
pub(crate) fn small_button(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    text: &'static str,
    run: (&'static str, Value),
) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .h(crate::kit::dense(22.))
        .px(crate::kit::dense(9.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(11.))
        .border_1()
        .border_color(c(t.ui.border))
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(text)
        .on_click(command(state, run.0, run.1))
        .named(move || format!("button/{text}"))
}

/// "Save changes to Bracket before closing?" under a tab with unsaved
/// work (macOS' three answers: Don't Save, Cancel, Save).
pub fn close_question(state: &Entity<AppState>, s: &AppState, target: Target) -> gpui::AnyElement {
    let t = &s.theme;
    let name = s.target_name(target);
    let tab = target.args(s);
    let with = |extra: Value| {
        let mut a = tab.clone();
        if let (Some(m), Some(e)) = (a.as_object_mut(), extra.as_object()) {
            m.extend(e.clone());
        }
        a
    };
    let sketch_open = match target {
        Target::Part(id) => s
            .documents
            .iter()
            .find(|d| d.id == id)
            // a template's sketch is never exited: Save keeps it as drawn
            .is_some_and(|d| d.session().is_some() && !d.state.template),
        Target::Drawing(_) => false,
    };
    let why = if sketch_open {
        words::IT_HAS_A_SKETCH_OPEN_EXIT.text()
    } else {
        words::YOUR_CHANGES_ARE_LOST_IF_YOU.text()
    };
    // its open drawings go on from its file once it is closed: nothing to
    // say of them
    let why = why.to_owned();
    // an assembly's parts with changes: listed, Save saving them too
    let parts = match target {
        Target::Part(id) => s.changed_parts_of(id),
        Target::Drawing(_) => vec![],
    };
    let parts_note = (!parts.is_empty()).then(|| {
        let names: Vec<String> = parts
            .iter()
            .map(|p| s.target_name(Target::Part(*p)))
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(crate::kit::dense(6.))
            .child(
                div().text_color(c(t.ui.text_muted)).child(
                    words::names_which_it_uses_have_changes(
                        names.len(),
                        &cad_words::and_list(&names),
                    )
                    .to_string(),
                ),
            )
            .child(parts_list(s, &parts))
    });
    let key = match target {
        Target::Part(id) => format!("part-{}", id.0),
        Target::Drawing(id) => format!("drawing-{}", id.0),
    };
    // a run in one of its extensions' tabs, which closing stops; with nothing unsaved, that is the whole question
    let (running, unsaved) = match target {
        Target::Part(id) => (
            match s.ext_running(Some(id)) {
                Some(runs) => Some(runs),
                None => in_terminal(s, id),
            },
            s.doc(id).is_some_and(|d| s.has_unsaved_work(d)),
        ),
        Target::Drawing(id) => (
            in_terminal(s, crate::pdm_docs::drawing_doc(id)),
            s.drawings.iter().any(|d| d.id == id && d.modified),
        ),
    };
    if let Some(running) = running.clone().filter(|_| !unsaved) {
        return question_card(t)
            .child(question_title(
                t,
                words::running_stop_running2_and_close(&running.said, running.choice()).to_string(),
            ))
            .child(
                div().text_color(c(t.ui.text_muted)).child(
                    match running.said.ends_with(IN_TERMINAL.text()) {
                        true => words::closing_name_closes_its_terminal(&name).to_string(),
                        false => words::closing_name_stops_running_what_is(&name, running.choice())
                            .to_string(),
                    },
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(8.))
                    .child(div().flex_1())
                    .child(button(
                        state,
                        t,
                        format!("close-cancel-{key}"),
                        cad_words::app::CANCEL.text(),
                        Some(words::ESC.text()),
                        false,
                        ("file.close", with(json!({ "cancel": true }))),
                    ))
                    .child(button(
                        state,
                        t,
                        format!("close-stop-{key}"),
                        words::STOP_AND_CLOSE.text(),
                        Some("↵"),
                        true,
                        ("file.close", with(json!({ "force": true }))),
                    )),
            )
            .into_any_element();
    }
    div()
        .absolute()
        .top(px(34.))
        .left(px(0.))
        .w(crate::kit::dense(320.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(10.))
        .p(crate::kit::dense(14.))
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
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::save_changes_to_name_before_closing(&name).to_string()),
        )
        .child(div().text_color(c(t.ui.text_muted)).child(why))
        .children(parts_note)
        .children(running.map(|r| {
            run_warning(
                t,
                words::r_closing_stops_it(&r.said, r.choice()).to_string(),
            )
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(button(
                    state,
                    t,
                    format!("close-discard-{key}"),
                    words::DONT_SAVE.text(),
                    None,
                    false,
                    ("file.close", with(json!({ "force": true }))),
                ))
                .child(div().flex_1())
                .child(button(
                    state,
                    t,
                    format!("close-cancel-{key}"),
                    cad_words::app::CANCEL.text(),
                    Some(words::ESC.text()),
                    false,
                    ("file.close", with(json!({ "cancel": true }))),
                ))
                .child(button(
                    state,
                    t,
                    format!("close-save-{key}"),
                    words::SAVE.text(),
                    Some("↵"),
                    true,
                    ("file.close", with(json!({ "save": true }))),
                )),
        )
        .into_any_element()
}

const IN_TERMINAL: cad_words::Msg = words::IN_ITS_TERMINAL;

/// What runs in a document's terminals, as the question says it.
fn in_terminal(s: &AppState, doc: cad_core::ids::DocId) -> Option<Running> {
    let what = s.terminal_running(doc)?;
    Some(Running {
        said: format!("{}{IN_TERMINAL}", what.said),
        ..what
    })
}

/// The parts a question names, one a row, as the quit question lists
/// documents: icon, name, folder.
fn parts_list(s: &AppState, parts: &[cad_core::ids::DocId]) -> gpui::Div {
    let t = &s.theme;
    let mut list = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .p(crate::kit::dense(6.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border));
    for p in parts {
        let target = Target::Part(*p);
        let place = match s.target_place(target) {
            Place::Version { version, .. } => version,
            Place::Folder(f) => f,
        };
        list = list.child(
            div()
                .h(crate::kit::dense(26.))
                .px(crate::kit::dense(6.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(crate::kit::ic(
                    if s.doc(*p).is_some_and(|d| d.state.assembly.is_some()) {
                        "start-assembly"
                    } else {
                        "part"
                    },
                    13.,
                    t.ui.text_muted,
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text_strong))
                        .child(s.target_name(target)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(place),
                ),
        );
    }
    list
}

/// Save on an assembly whose parts have changes their files lack: [Assembly
/// Only] … [Cancel Esc] [Save All ↵], the parts listed.
pub fn save_parts_dialog(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement> {
    let q = s.files.save_parts.as_ref()?;
    let t = &s.theme;
    let name = s.target_name(Target::Part(q.assembly));
    let n = q.parts.len();
    let sub_assemblies = q
        .parts
        .iter()
        .any(|p| s.doc(*p).is_some_and(|d| d.state.assembly.is_some()));
    let card = div()
        .id("save-parts-dialog")
        .w(crate::kit::dense(420.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(12.))
        .p(crate::kit::dense(18.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 32.))
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c(t.ui.text))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(match (n, sub_assemblies) {
                    (1, false) => words::SAVE_THE_CHANGED_PART_TOO.text().to_owned(),
                    (1, true) => words::SAVE_THE_CHANGED_ASSEMBLY_TOO.text().to_owned(),
                    (n, false) => words::save_the_n_changed_parts_too(&n).to_string(),
                    (n, true) => words::save_the_n_changed_files_too(&n).to_string(),
                }),
        )
        .child(
            div().text_color(c(t.ui.text_muted)).child(
                words::name_uses_assemblies_with_changes_not(
                    n,
                    &name,
                    if sub_assemblies { "yes" } else { "no" },
                )
                .to_string(),
            ),
        )
        .child(parts_list(s, &q.parts))
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(button(
                    state,
                    t,
                    "save-parts-none".into(),
                    words::ASSEMBLY_ONLY.text(),
                    None,
                    false,
                    ("file.save", q.answer("none")),
                ))
                .child(div().flex_1())
                .child(button(
                    state,
                    t,
                    "save-parts-cancel".into(),
                    cad_words::app::CANCEL.text(),
                    Some(words::ESC.text()),
                    false,
                    ("file.save", q.answer("cancel")),
                ))
                .child(button(
                    state,
                    t,
                    "save-parts-all".into(),
                    words::SAVE_ALL.text(),
                    Some("↵"),
                    true,
                    ("file.save", q.answer("all")),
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
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card),
    )
}

/// A question's card under its tab (the close questions').
fn question_card(t: &Theme) -> gpui::Div {
    div()
        .children(crate::targets::mark_region(|| "question".into()))
        .absolute()
        .top(px(34.))
        .left(px(0.))
        .w(crate::kit::dense(320.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(10.))
        .p(crate::kit::dense(14.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 8., 24.))
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c(t.ui.text))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn question_title(t: &Theme, title: String) -> gpui::Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.text_strong))
        .child(title)
}

/// A line in a question about a run the answer stops, in the error's
/// colour with its sign.
fn run_warning(t: &Theme, text: String) -> gpui::Div {
    div()
        .flex()
        .items_start()
        .gap(crate::kit::dense(6.))
        .text_color(c(t.ui.error))
        .child(crate::kit::ic("alert", 13., t.ui.error))
        .child(div().flex_1().min_w_0().child(text))
}

/// "Wind Tunnel in General Simulation 001 is running: stop it and
/// close?" under an extension's tab closed while something runs in it: closing stops it; the rest stays with the part.
pub fn ext_close_question(
    state: &Entity<AppState>,
    s: &AppState,
    index: usize,
) -> Option<gpui::AnyElement> {
    let tab = s.extensions.tabs.get(index)?;
    if s.extensions.confirm_close != Some(tab.session) {
        return None;
    }
    let t = &s.theme;
    let running = tab.running_words()?;
    let mode = tab.mode_title(&s.extensions.host);
    Some(
        question_card(t)
            .child(question_title(
                t,
                words::running_stop_running2_and_close(&running.said, running.choice()).to_string(),
            ))
            .child(div().text_color(c(t.ui.text_muted)).child(
                words::closing_the_tab_stops_running_what(&mode, running.choice()).to_string(),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(8.))
                    .child(div().flex_1())
                    .child(button(
                        state,
                        t,
                        format!("ext-close-cancel-{index}"),
                        cad_words::app::CANCEL.text(),
                        Some(words::ESC.text()),
                        false,
                        ("file.close", json!({ "ext": index, "cancel": true })),
                    ))
                    .child(button(
                        state,
                        t,
                        format!("ext-close-stop-{index}"),
                        words::STOP_AND_CLOSE.text(),
                        Some("↵"),
                        true,
                        ("file.close", json!({ "ext": index, "stop": true })),
                    )),
            )
            .into_any_element(),
    )
}

/// Delete's question in an extension's tab: what goes
/// with the node and a run it stops, in the extension's words
/// (`Node::delete_ask`), else "Delete <name>?"; Cancel (Esc) and Delete
/// (Enter). Nothing an extension makes comes back once deleted: no undo
/// yet.
pub fn ext_delete_dialog(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement> {
    let (_, n) = s.ext_deleting()?;
    let t = &s.theme;
    let (title, text, warning) = match &n.delete_ask {
        Some(a) => (a.title.clone(), a.text.clone(), a.warning.clone()),
        None => (
            words::delete_label(&n.label).to_string(),
            Some(words::IT_CANT_BE_UNDONE.text().to_owned()),
            None,
        ),
    };
    let card = div()
        .id("ext-delete-dialog")
        .w(crate::kit::dense(420.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(10.))
        .p(crate::kit::dense(18.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 32.))
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c(t.ui.text))
        .child(
            div()
                .flex()
                .items_start()
                .gap(crate::kit::dense(8.))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(
                    div()
                        .pt(px(2.))
                        .child(crate::kit::ic("trash", 15., t.ui.text_muted)),
                )
                .child(div().flex_1().min_w_0().child(title)),
        )
        .children(text.map(|x| div().text_color(c(t.ui.text_muted)).child(x)))
        .children(warning.map(|w| run_warning(t, w)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(crate::kit::dense(8.))
                .child(button(
                    state,
                    t,
                    "ext-delete-cancel".into(),
                    cad_words::app::CANCEL.text(),
                    Some(words::ESC.text()),
                    false,
                    ("extension.delete", json!({ "cancel": true })),
                ))
                .child(
                    crate::pdm_marks::btn(
                        state,
                        t,
                        "ext-delete-go",
                        words::DELETE.text(),
                        Some("trash"),
                        crate::pdm_marks::Btn::Danger,
                        "extension.delete",
                        json!({ "confirm": true }),
                    )
                    .h(crate::kit::dense(28.))
                    .child(key_hint("↵", t.ui.error, 11.)),
                ),
        );
    // the scrim the other dialogs use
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

/// "Knob.step is already there", in the close question's
/// style and order: Replace where Don't Save is, Cancel, and Save As… the
/// answer Enter gives, so Enter never writes over a file. Over everything
/// (Quit's question waits on a save it holds), the window waiting for
/// the answer.
pub fn replace_question(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement> {
    let q = s.files.replace.as_ref()?;
    let t = &s.theme;
    let card = div()
        .id("replace-question")
        .w(crate::kit::dense(380.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(10.))
        .p(crate::kit::dense(14.))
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
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(q.title()),
        )
        .child(
            div()
                .min_w_0()
                .text_color(c(t.ui.text_muted))
                .child(q.sentence()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(button(
                    state,
                    t,
                    "replace-replace".into(),
                    words::REPLACE.text(),
                    None,
                    false,
                    ("file.replace_answer", json!({ "answer": "replace" })),
                ))
                .child(div().flex_1())
                .child(button(
                    state,
                    t,
                    "replace-cancel".into(),
                    cad_words::app::CANCEL.text(),
                    Some(words::ESC.text()),
                    false,
                    ("file.replace_answer", json!({ "answer": "cancel" })),
                ))
                .child(button(
                    state,
                    t,
                    "replace-save-as".into(),
                    words::SAVE_AS.text(),
                    Some("↵"),
                    true,
                    ("file.replace_answer", json!({ "answer": "save_as" })),
                )),
        );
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

/// Confirm Delete, in the close question's style: a delete that would
/// break features lists them under a Delete children switch, each with a
/// tick box (ticked, it goes too; unticked, it stays and fails), whether
/// the absorbed sketches go too, and Cancel and Delete. Over the window,
/// which waits for the answer (`delete`).
pub fn delete_question(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement> {
    use crate::import_edit::Ticks;
    let q = s.delete_question.as_ref()?;
    let d = s.doc(q.doc)?;
    let t = &s.theme;
    let option = |args: Value| {
        let st = state.clone();
        move |_: &mut gpui::Window, cx: &mut App| {
            st.update(cx, |s, cx| {
                s.run("edit.delete_option", args.clone());
                cx.notify();
            })
        }
    };
    let mut card = div()
        .id("delete-question")
        .w(crate::kit::dense(380.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(10.))
        .p(crate::kit::dense(14.))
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
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(q.title(&d.state)),
        )
        .child(lead_switch(
            "delete-question-children",
            t,
            words::DELETE_CHILDREN.text(),
            None,
            q.children,
            option(json!({ "children": !q.children })),
        ));
    // every child, one by one: ticked goes, unticked stays and fails
    let (list, scroll) = crate::controls::scroll_y("delete-question-list");
    let mut list = list
        .max_h(crate::kit::dense(160.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .p(crate::kit::dense(6.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border));
    for b in &q.breaks {
        let icon = d
            .state
            .objects
            .get(&b.name)
            .map(|o| crate::feature_tree::feature_icon(&o.kind))
            .unwrap_or("boss");
        let ticked = q.deletes(&b.name);
        let mut row = div()
            .id(gpui::SharedString::from(format!("delete-child/{}", b.name)))
            .children(crate::targets::mark(|| format!("delete-child/{}", b.label)))
            .flex_none()
            .h(crate::kit::dense(24.))
            .px(crate::kit::dense(6.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .rounded(crate::kit::radius(5.))
            .child(crate::import_panel::checkbox(
                t,
                if ticked { Ticks::All } else { Ticks::None },
            ))
            .child(crate::kit::ic(icon, 13., t.ui.text_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(c(t.ui.text_strong))
                    .child(b.label.clone()),
            );
        if !ticked {
            row = row.child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.warning))
                    .child(words::FAILS.text()),
            );
        }
        row = if q.children {
            let pick = option(json!({ "object": b.name.as_str(), "delete": !ticked }));
            row.cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .on_click(move |_, w, cx| pick(w, cx))
        } else {
            let theme = t.clone();
            row.opacity(0.45).tooltip(move |_, cx| {
                crate::kit::Tooltip::view(
                    words::TURN_ON_DELETE_CHILDREN_TO_CHOOSE.text(),
                    None,
                    &theme,
                    cx,
                )
            })
        };
        list = list.child(row);
    }
    card = card.child(crate::controls::with_thumb(list, scroll, false, t));
    // the absorbed sketches stay unless switched on (the default)
    let sketches = q.sketch_labels(&d.state);
    if !sketches.is_empty() {
        let tip = words::sketches_stay_as_separate_rows_when(
            &sketches.len(),
            crate::app_state::delete::listed(&sketches),
        )
        .to_string();
        card = card.child(lead_switch(
            "delete-question-sketches",
            t,
            words::DELETE_ABSORBED_SKETCHES.text(),
            Some(tip.into()),
            q.sketches,
            option(json!({ "sketches": !q.sketches })),
        ));
    }
    card = card.child(
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .child(button(
                state,
                t,
                "delete-cancel".into(),
                cad_words::app::CANCEL.text(),
                Some(words::ESC.text()),
                false,
                ("edit.delete_answer", json!({ "answer": "cancel" })),
            ))
            .child(div().flex_1())
            .child(button(
                state,
                t,
                "delete-confirm".into(),
                words::DELETE.text(),
                Some("↵"),
                true,
                ("edit.delete_answer", json!({ "answer": "delete" })),
            )),
    );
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

/// A switch with its label after it, the whole row clickable: the
/// question's own, its switches leading its rows (`controls::switch_row`
/// puts the switch last).
fn lead_switch(
    id: &'static str,
    t: &Theme,
    label: &'static str,
    tip: Option<gpui::SharedString>,
    on: bool,
    flip: impl Fn(&mut gpui::Window, &mut App) + 'static,
) -> impl IntoElement {
    let flip = std::rc::Rc::new(flip);
    let knob = flip.clone();
    let mut row = div()
        .id(gpui::SharedString::from(format!("{id}-row")))
        .children(crate::targets::mark(|| format!("row/{label}")))
        .h(crate::kit::dense(28.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .cursor_pointer()
        .child(crate::controls::switch(id, t, on, move |_, w, cx| {
            knob(w, cx)
        }))
        .child(div().min_w_0().truncate().child(label))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, w, cx| flip(w, cx));
    if let Some(tip) = tip {
        let theme = t.clone();
        row = row.tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx));
    }
    row
}

/// Delete of a material or finish bodies use, in Confirm
/// Delete's style: who uses it, in every open part (the library is every
/// part's), and Cancel (Esc) or Delete (Enter). Over the window, which
/// waits for the answer (`part_state`).
pub fn look_delete_question(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement> {
    let q = s.look_question.as_ref()?;
    let t = &s.theme;
    let card = div()
        .id("look-delete-question")
        .w(crate::kit::dense(380.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(10.))
        .p(crate::kit::dense(14.))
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
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(q.title()),
        )
        .child(
            div()
                .min_w_0()
                .text_color(c(t.ui.text_muted))
                .child(q.sentence()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(div().flex_1())
                .child(button(
                    state,
                    t,
                    "look-delete-cancel".into(),
                    cad_words::app::CANCEL.text(),
                    Some(words::ESC.text()),
                    false,
                    ("look.delete_answer", json!({ "answer": "cancel" })),
                ))
                .child(button(
                    state,
                    t,
                    "look-delete-ok".into(),
                    words::DELETE.text(),
                    Some("↵"),
                    true,
                    ("look.delete_answer", json!({ "answer": "delete" })),
                )),
        );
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

/// Discard's question when the sketch open changed (asked
/// on leaving a sketch): "Discard the changes to
/// Sketch3?", what goes, and Cancel (Esc) and Discard (↵), in the
/// delete question's style. Over the window, which waits for the answer
/// (`AppState::discard_sketch`).
pub fn discard_question(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement> {
    let d = s.doc(s.discard_question?)?;
    let session = d.session()?;
    let t = &s.theme;
    // a part's template edited in its tab goes by its own name
    let template = d.template_of.is_some();
    let label = if template {
        d.state.label.clone()
    } else {
        session.label.clone()
    };
    let what = if session.is_new && !template {
        words::label_is_new_it_goes_with(&label).to_string()
    } else {
        words::label_goes_back_to_how_it(&label).to_string()
    };
    let card = div()
        .id("discard-question")
        .w(crate::kit::dense(340.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(10.))
        .p(crate::kit::dense(14.))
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
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::discard_the_changes_to_label(&label).to_string()),
        )
        .child(div().min_w_0().text_color(c(t.ui.text_muted)).child(what))
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(div().flex_1())
                .child(button(
                    state,
                    t,
                    "discard-cancel".into(),
                    cad_words::app::CANCEL.text(),
                    Some(words::ESC.text()),
                    false,
                    (s.discard_command(), json!({ "cancel": true })),
                ))
                .child(button(
                    state,
                    t,
                    "discard-go".into(),
                    words::DISCARD.text(),
                    Some("↵"),
                    true,
                    (s.discard_command(), json!({ "force": true })),
                )),
        );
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

/// The question when quitting with unsaved work (Save
/// Modified Documents): which documents, and Save All, Don't Save,
/// Cancel.
pub fn quit_dialog(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement> {
    let q = s.files.quitting.as_ref()?;
    let t = &s.theme;
    let engine_running = s.kernel_status.running();
    let unsaved = s.unsaved_targets();
    // and a material or finish changed in the Library
    let look = s.look_unsaved();
    let n = unsaved.len() + usize::from(look.is_some());
    let mut list = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .p(crate::kit::dense(6.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border));
    for target in &unsaved {
        let icon = match target {
            Target::Part(p) if s.doc(*p).is_some_and(|d| d.state.assembly.is_some()) => {
                "start-assembly"
            }
            Target::Part(_) => "part",
            Target::Drawing(_) => "d-drawing",
        };
        let faint = || div().text_size(px(11.)).text_color(c(t.ui.text_faint));
        // the version whole beside the name, a branch's name before it in
        // at most half the row; a folder gives way to the name
        let place = match s.target_place(*target) {
            Place::Version { branch, version } => {
                let mut d = faint()
                    .flex_none()
                    .max_w(gpui::relative(0.5))
                    .flex()
                    .items_center()
                    .gap(px(4.));
                if let Some(b) = branch {
                    d = d.child(div().min_w_0().truncate().child(format!("{b} ·")));
                }
                d.child(div().flex_none().child(version))
            }
            Place::Folder(f) => faint().flex_1().min_w_0().truncate().child(f),
        };
        // a part an unsaved assembly uses says which
        let users = match target {
            Target::Part(id) => s.assemblies_using(*id),
            Target::Drawing(_) => vec![],
        };
        list = list.child(
            div()
                .h(crate::kit::dense(26.))
                .px(crate::kit::dense(6.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(crate::kit::ic(icon, 13., t.ui.text_muted))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text_strong))
                        .child(s.target_name(*target)),
                )
                .children((!users.is_empty()).then(|| {
                    faint()
                        .flex_none()
                        .child(words::in_users(&cad_words::and_list(&users)).to_string())
                }))
                .child(place),
        );
    }
    if let Some(e) = look {
        list = list.child(
            div()
                .h(crate::kit::dense(26.))
                .px(crate::kit::dense(6.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(crate::kit::ic("dock-materials", 13., t.ui.text_muted))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text_strong))
                        .child(e.name().to_owned()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(words::LIBRARY.text()),
                ),
        );
    }
    // a run in an extension's tab, which quitting stops:
    // with nothing unsaved, that is the whole question
    let running = s.ext_running(None);
    let title = match (n, &running) {
        (0, Some(r)) => words::r_stop_it_or_them_and(&r.said, r.choice()).to_string(),
        (1, _) => {
            let name = match look {
                Some(e) => e.name().to_owned(),
                None => s.target_name(unsaved[0]),
            };
            words::save_changes_to_unsaved_before_quitting(&name).to_string()
        }
        _ if look.is_some() => words::save_your_changes_before_quitting(&n).to_string(),
        _ => words::save_changes_to_n_documents_before(&n).to_string(),
    };
    let card = div()
        .id("quit-dialog")
        .w(crate::kit::dense(420.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(12.))
        .p(crate::kit::dense(18.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 32.))
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c(t.ui.text))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(title),
        )
        .child(div().text_color(c(t.ui.text_muted)).child(if q.saving {
            words::SAVING.text()
        } else if !engine_running {
            // what was autosaved stays for the next launch
            words::THE_ENGINE_IS_NOT_RUNNING_SO.text()
        } else if n == 0 {
            words::QUITTING_STOPS_WHAT_RUNS_WHAT_IS.text()
        } else {
            words::YOUR_CHANGES_ARE_LOST_IF_YOU.text()
        }))
        .children((n > 0).then_some(list))
        .children(running.filter(|_| n > 0).map(|r| {
            run_warning(
                t,
                words::r_quitting_stops_it_or_them(&r.said, r.choice()).to_string(),
            )
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .children((n > 0).then(|| {
                    button(
                        state,
                        t,
                        "quit-discard".into(),
                        words::DONT_SAVE.text(),
                        None,
                        false,
                        ("file.quit", json!({ "discard": true })),
                    )
                }))
                .child(div().flex_1())
                .child(button(
                    state,
                    t,
                    "quit-cancel".into(),
                    cad_words::app::CANCEL.text(),
                    Some(words::ESC.text()),
                    false,
                    ("file.quit", json!({ "cancel": true })),
                ))
                .child(button_waiting(
                    state,
                    t,
                    "quit-save".into(),
                    match n {
                        0 => words::STOP_AND_QUIT.text(),
                        1 => words::SAVE.text(),
                        _ => words::SAVE_ALL.text(),
                    },
                    Some("↵"),
                    true,
                    (
                        "file.quit",
                        if n == 0 {
                            json!({ "discard": true })
                        } else {
                            json!({ "save": true })
                        },
                    ),
                    (!engine_running).then(|| crate::files::NOTHING_SAVED.to_string()),
                )),
        );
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

/// At launch, after the app stopped with unsaved work: its autosaves,
/// offered back (Recover), thrown away (Discard), or kept for next time
/// (Not Now).
pub fn recovery_dialog(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement> {
    let offer = &s.files.recovery.offer;
    if offer.is_empty() {
        return None;
    }
    let t = &s.theme;
    let docs: Vec<&crate::recovery::Autosave> =
        offer.iter().flat_map(|(_, m)| &m.documents).collect();
    let mut list = div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .p(crate::kit::dense(6.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border));
    for a in &docs {
        // a scripted run's clock stands still, so its captures do too
        let now = if s.fixed_clock() {
            a.at + 300
        } else {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs())
        };
        let icon = if a.kind == crate::files::KIND_DRAWING {
            "d-drawing"
        } else if a.kind == crate::files::KIND_ASSEMBLY {
            "start-assembly"
        } else {
            "part"
        };
        // a virtual one's is the assembly it is in, not a folder of the app's
        let within = a.file.as_deref().map(std::path::Path::new).and_then(|f| {
            let own = f.parent().filter(|_| cad_core::assembly::kept_inside(f))?;
            docs.iter().find(|d| d.inside.as_deref() == Some(own))
        });
        let place: gpui::SharedString = match (within, &a.file) {
            (Some(d), _) => cad_words::ui::virtual_docs::in_assembly(&d.label)
                .to_string()
                .into(),
            (None, Some(f)) => s.file_place(std::path::Path::new(f)).into(),
            (None, None) => words::NOT_SAVED_YET.text().into(),
        };
        list = list.child(
            div()
                .h(crate::kit::dense(26.))
                .px(crate::kit::dense(6.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(crate::kit::ic(icon, 13., t.ui.text_muted))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(c(t.ui.text_strong))
                        .child(a.label.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(place),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_muted))
                        .child(
                            words::autosaved_now(&(crate::recovery::ago(a.at, now))).to_string(),
                        ),
                ),
        );
    }
    let n = docs.len();
    let title = if n == 1 {
        words::recover_label(&(docs[0].label)).to_string()
    } else {
        words::recover_n_documents(&n).to_string()
    };
    let card = div()
        .id("recovery-dialog")
        .w(crate::kit::dense(460.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(12.))
        .p(crate::kit::dense(18.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 32.))
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c(t.ui.text))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(title),
        )
        .child(
            div()
                .text_color(c(t.ui.text_muted))
                .child(words::VOLASTRA_STOPPED_BEFORE_THIS_WORK_WAS.text()),
        )
        .child(list)
        .child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .child(button(
                    state,
                    t,
                    "recover-discard".into(),
                    words::DISCARD.text(),
                    None,
                    false,
                    ("file.recover", json!({ "discard": true })),
                ))
                .child(div().flex_1())
                .child(button(
                    state,
                    t,
                    "recover-later".into(),
                    words::NOT_NOW.text(),
                    Some(words::ESC.text()),
                    false,
                    ("file.recover", json!({ "later": true })),
                ))
                .child(button(
                    state,
                    t,
                    "recover-open".into(),
                    words::RECOVER.text(),
                    Some("↵"),
                    true,
                    ("file.recover", Value::Null),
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
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card),
    )
}

/// The engine could not start: the window says so, why
/// in plain words, the engine's own text under Details, and Quit or Try
/// Again; nothing that needs the engine can be done meanwhile.
pub fn engine_dialog(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement> {
    let down = s.engine_card()?;
    let t = &s.theme;
    let open = s.engine_details_open;
    let card =
        div()
            .id("engine-dialog")
            .w(crate::kit::dense(460.))
            .flex()
            .flex_col()
            .gap(crate::kit::dense(12.))
            .p(crate::kit::dense(18.))
            .rounded(crate::kit::radius(12.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(crate::kit::float_shadow(t, 10., 32.))
            .text_size(px(12.5))
            .line_height(px(18.))
            .text_color(c(t.ui.text))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(10.))
                    .child(
                        div()
                            .size(crate::kit::dense(22.))
                            .flex_none()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .border_1()
                            .border_color(c(t.ui.error))
                            .child(crate::kit::ic("x", 12., t.ui.error)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(crate::engine::COULD_NOT_START.text()),
                    ),
            )
            .child(
                div()
                    .min_w_0()
                    .text_color(c(t.ui.text_muted))
                    .child(crate::kit::Said::said(&down.reason)),
            )
            .child(crate::shell::details_toggle(
                t,
                "engine-details".into(),
                open,
                crate::kit::command(state, "engine.details", Value::Null),
            ))
            .children(open.then(|| {
                crate::shell::raw_well(t, "engine-raw".into(), down.details.clone(), 220.)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(8.))
                    .child(div().flex_1())
                    .child(button(
                        state,
                        t,
                        "engine-quit".into(),
                        words::QUIT.text(),
                        s.key_label("file.quit").as_deref(),
                        false,
                        ("file.quit", Value::Null),
                    ))
                    .child(button(
                        state,
                        t,
                        "engine-retry".into(),
                        words::TRY_AGAIN.text(),
                        Some("↵"),
                        true,
                        ("engine.restart", Value::Null),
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
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card),
    )
}

/// Export over a part: the format, which bodies, for a mesh
/// how fine and whether a file a body; Export writes next to the part
/// (Documents/Cad for one never saved), Save As… asks where.
pub fn export_dialog(state: &Entity<AppState>, s: &AppState) -> Option<impl IntoElement> {
    use crate::controls::{Segment, Tone, segmented, switch_row};
    use crate::export::Quality;
    use cad_protocol::methods::part::ExportFormat;
    let e = s.files.export.as_ref()?;
    let d = s.documents.iter().find(|d| d.id == e.doc)?;
    let t = &s.theme;
    let all = d.bodies().len();
    let picked = d.selected_bodies().len();
    let bodies = s.export_bodies(e);
    let solids = d
        .bodies()
        .iter()
        .filter(|b| bodies.contains(&b.name) && b.kind == cad_core::document::BodyKind::Solid)
        .count();
    let run = |id: &'static str, args: Value| {
        let st = state.clone();
        move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut App| {
            st.update(cx, |s, cx| {
                s.run(id, args.clone());
                cx.notify();
            })
        }
    };
    let row = |label: &str, control: gpui::AnyElement| {
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(12.))
            .child(
                div()
                    .w(crate::kit::dense(110.))
                    .text_color(c(t.ui.text_muted))
                    .child(label.to_owned()),
            )
            .child(div().flex_1().child(control))
    };
    let option = |key: &'static str| {
        let st = state.clone();
        move |v: String, _: &mut gpui::Window, cx: &mut App| {
            st.update(cx, |s, cx| {
                s.run("part.export_option", json!({ key: v }));
                cx.notify();
            })
        }
    };
    // an assembly's: STEP only, the meshes greyed saying why
    let assembly = d.state.assembly.as_ref();
    let formats: Vec<Segment<String>> = ExportFormat::ALL
        .into_iter()
        .map(|f| {
            let seg = Segment::new(f.ext().to_owned(), crate::export::format_label(f));
            if crate::export::format_offered(d, f) {
                seg
            } else if assembly.is_some() {
                seg.waits(crate::export::ASSEMBLY_STEP_ONLY.text())
            } else {
                seg.waits(words::NO_BODY_HERE_IS_SHEET_METAL.text())
            }
        })
        .collect();
    let mut card = div()
        .id("export-dialog")
        .w(crate::kit::dense(480.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(12.))
        .p(crate::kit::dense(18.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 10., 32.))
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(c(t.ui.text))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::export_label(&d.state.label).to_string()),
        )
        .child(row(
            words::FORMAT.text(),
            segmented(
                "ex-part-fmt",
                t,
                Tone::Subtle,
                formats,
                Some(&e.format.ext().to_owned()),
                option("format"),
            )
            .into_any_element(),
        ))
        .child(match assembly {
            Some(a) => row(
                words::COMPONENTS.text(),
                div()
                    .text_color(c(t.ui.text))
                    .child(words::all_count_where_they_are(&a.components.len()).to_string())
                    .into_any_element(),
            ),
            None => row(
                words::BODIES.text(),
                segmented(
                    "ex-part-bodies",
                    t,
                    Tone::Subtle,
                    vec![
                        Segment::new("all".to_owned(), words::all_all(&all).to_string()),
                        Segment::new(
                            "selected".to_owned(),
                            words::selected_picked(&picked).to_string(),
                        )
                        .tip(words::THE_BODIES_A_FACE_OF_WHICH.text()),
                    ],
                    Some(&if e.selected { "selected" } else { "all" }.to_owned()),
                    option("bodies"),
                )
                .into_any_element(),
            ),
        });
    if e.format.is_mesh() {
        let qualities: Vec<Segment<String>> = Quality::ALL
            .into_iter()
            .map(|q| {
                Segment::new(
                    q.arg().to_owned(),
                    words::quality_tolerance(
                        q.name(),
                        d.units
                            .show(q.tolerance(), cad_core::units::Quantity::Length),
                    )
                    .to_string(),
                )
            })
            .collect();
        card = card.child(row(
            words::MESH.text(),
            segmented(
                "ex-part-quality",
                t,
                Tone::Subtle,
                qualities,
                Some(&e.quality.arg().to_owned()),
                option("quality"),
            )
            .into_any_element(),
        ));
        if e.format == ExportFormat::Stl && bodies.len() > 1 {
            let st = state.clone();
            card = card.child(row(
                "",
                switch_row(
                    "ex-part-per-body",
                    t,
                    words::A_FILE_PER_BODY.text(),
                    Some(words::ONE_STL_PER_BODY_NAMED_AFTER.text().into()),
                    e.per_body,
                    move |on, _, cx| {
                        st.update(cx, |s, cx| {
                            s.run("part.export_option", json!({ "per_body": on }));
                            cx.notify();
                        })
                    },
                )
                .into_any_element(),
            ));
        }
    }
    let n = bodies.len();
    let what = match e.format {
        ExportFormat::Step if assembly.is_some() => {
            let k = assembly.map(|a| a.components.len()).unwrap_or_default();
            words::components_where_they_are_exact_geometry(k).to_string()
        }
        ExportFormat::Step => words::bodies_exact_geometry(n).to_string(),
        ExportFormat::FlatDxf => words::bodies_laid_flat_1_1_in(s.active().map_or(0, |d| {
            d.bodies().iter().filter(|b| b.sheet.is_some()).count()
        }))
        .to_string(),
        ExportFormat::Stl | ExportFormat::ThreeMf => {
            let mut w = words::bodies_as_mesh_facets_within_units(
                solids,
                &(if e.format == ExportFormat::ThreeMf {
                    words::OBJECTS_IN_THEIR_MATERIALS_COLOURS.text()
                } else if e.per_body && solids > 1 {
                    words::A_FILE_EACH.text()
                } else {
                    words::ONE_MESH.text()
                }),
                d.units
                    .show(e.quality.tolerance(), cad_core::units::Quantity::Length),
            )
            .to_string();
            if solids < n {
                w.push_str(words::SURFACE_BODIES_ARE_LEFT_OUT.text());
            }
            w
        }
    };
    let target = s.export_path(e);
    card = card.child(
        div()
            .text_size(px(11.5))
            .text_color(c(t.ui.text_faint))
            .child(
                words::what_writes_target_in_home_relative(
                    &target.parent().map(home_relative).unwrap_or_default(),
                    &(crate::files::file_name(&target)),
                    &what,
                )
                .to_string(),
            ),
    );
    if let Some(w) = &e.written {
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.))
                .p(crate::kit::dense(8.))
                .rounded(crate::kit::radius(7.))
                .bg(c(t.ui.accent_bg))
                .child(crate::kit::ic("check", 14., t.ui.success))
                .child(
                    // a long folder ends in … inside the panel, as the
                    // drawing's does (text stays in its box)
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(words::written_w(w.clone()).to_string()),
                ),
        );
    }
    let busy = e.busy;
    card = card.child(
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .child(div().flex_1())
            .child(button(
                state,
                t,
                "ex-part-close".into(),
                words::CLOSE.text(),
                Some(words::ESC.text()),
                false,
                ("part.export_close", Value::Null),
            ))
            .child(
                div()
                    .id("ex-part-save-as")
                    .h(crate::kit::dense(28.))
                    .px(crate::kit::dense(10.))
                    .flex()
                    .items_center()
                    .rounded(crate::kit::radius(7.))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .child(words::SAVE_AS.text())
                    .on_click(run("part.export_run", json!({ "save_as": true }))),
            )
            .child(button(
                state,
                t,
                "ex-part-run".into(),
                if busy {
                    words::EXPORTING.text()
                } else {
                    words::EXPORT.text()
                },
                Some("↵"),
                true,
                ("part.export_run", Value::Null),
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
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card),
    )
}
