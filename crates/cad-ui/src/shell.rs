//! Window layout, island style: a title bar with the document tabs and the
//! command search, then the feature tree, the command bar over the viewport,
//! and the property panel as rounded islands on a darker backdrop, and a
//! status bar. Keys go through the registry keymap (one code path with
//! clicks).

use crate::app_state::{AppState, KernelStatus, Mode};
use crate::assets::MONO;
use crate::kit::{TextFit as _, Tooltip, c, command, ic, key_hint};
use crate::targets::Named as _;
use crate::viewport::Viewport;
use cad_brand::pdm;
use cad_words::ui::shell as words;
use futures::StreamExt as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnimationExt as _, AppContext, Context, CursorStyle, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Render, StatefulInteractiveElement, Styled,
    Task, Window, div, px,
};
use serde_json::Value;
use std::time::Duration;

pub struct Workspace {
    state: Entity<AppState>,
    /// Which window this is: it enters it as it draws and
    /// before anything in it hears an event.
    win: crate::windows::WinId,
    viewport: Entity<Viewport>,
    /// The two branches' models beside a merge's own, the viewport.
    merge_views: [Entity<Viewport>; 2],
    /// A drawing's: the branches' sheets and the merge's between them.
    merge_sheets: [Entity<crate::pdm_merge_sheet::SheetPicture>; 3],
    canvas: Entity<crate::drawing_canvas::DrawingCanvas>,
    /// A part's left pane, cached.
    part_pane: Entity<crate::feature_tree::PartPane>,
    /// The left, right and bottom docks, each its own
    /// view, cached while it shows a part's tabs.
    dock_panes: [Entity<crate::dock_views::DockPane>; 3],
    focus: FocusHandle,
    /// The primary's alone: one loop takes the kernel's replies and
    /// steps every window's animations.
    _ticker: Option<Task<()>>,
    /// The window's title as last set (it follows the open tab).
    title: String,
    /// The document tabs' strip, scrolled to the open tab when it changes
    /// (and only then, so it scrolls by hand too).
    tabs_scroll: gpui::ScrollHandle,
    tab_shown: std::cell::Cell<Option<usize>>,
    /// The Start page's scroll, this window's own: back at the top each
    /// time the page comes up (the tab bar's +, the last tab closed), as a
    /// new tab is, never where the last one was left.
    start_scroll: gpui::ScrollHandle,
    /// Whether the Start page showed in the last frame.
    start_shown: bool,
    /// The title bar pressed where nothing takes the press: the window
    /// moves once the pointer does ([`moves_window`]).
    title_press: std::rc::Rc<std::cell::Cell<bool>>,
    /// A dialog or a menu is over the window: it takes the title bar's presses
    /// ([`moves_when_covered`]).
    covered: std::rc::Rc<std::cell::Cell<bool>>,
    /// The title bar's height the Mac's traffic lights were last centred
    /// for (`window_shell::follow_lights`).
    lights_placed: Option<f32>,
}

/// The keymap chord for a key event: `cmd-enter`, `ctrl-1`, `shift-r`, `s`.
/// On Windows and Linux Ctrl is `cmd`, as what ⌘ does on a Mac Ctrl does
/// there (`cad_commands::keymap::chord_of`).
pub fn chord(event: &KeyDownEvent) -> String {
    use cad_commands::keymap::{Held, Keyboard, chord_of};
    let k = &event.keystroke;
    let m = &k.modifiers;
    let held = Held {
        platform: m.platform,
        control: m.control,
        alt: m.alt,
        shift: m.shift,
    };
    chord_of(Keyboard::current(), held, &k.key)
}

/// Whether the modifier that does what ⌘ does on a Mac is held: ⌘ there,
/// Ctrl on Windows and Linux. A click with it extends a selection; held
/// while drawing, it turns off snapping and automatic relations.
pub fn primary(modifiers: impl std::borrow::Borrow<gpui::Modifiers>) -> bool {
    let m = modifiers.borrow();
    cad_commands::keymap::Keyboard::current().primary(m.platform, m.control)
}

/// What a click on a row of a list asks for, from the keys held: Shift a range, ⌘ (Ctrl off the Mac) one row in or out.
pub fn row_click(modifiers: impl std::borrow::Borrow<gpui::Modifiers>) -> cad_core::rows::Click {
    let m = modifiers.borrow();
    cad_core::rows::Click::of(m.shift, primary(m))
}

impl Workspace {
    pub fn new(
        state: Entity<AppState>,
        win: crate::windows::WinId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // the viewport and the panes are made in this window
        state.update(cx, |s, _| s.enter_window(win));
        let viewport = cx.new(|cx| Viewport::new(state.clone(), window, cx));
        let merge_views = {
            use cad_protocol::merge::Side;
            [Side::Ours, Side::Theirs]
                .map(|side| cx.new(|cx| Viewport::beside(state.clone(), side, cx)))
        };
        let merge_sheets = {
            use crate::pdm_merge_sheet::SheetPicture;
            use cad_protocol::merge::Side;
            [Some(Side::Ours), None, Some(Side::Theirs)]
                .map(|side| cx.new(|cx| SheetPicture::new(state.clone(), side, cx)))
        };
        let canvas = cx.new(|cx| crate::drawing_canvas::DrawingCanvas::new(state.clone(), cx));
        let part_pane = cx.new(|cx| crate::feature_tree::PartPane::new(state.clone(), cx));
        let dock_panes = crate::docks::Side::ALL
            .map(|side| cx.new(|cx| crate::dock_views::DockPane::new(state.clone(), side, cx)));
        // the Terminal panel's own view, which draws as its shell writes
        let terminal = cx.new(|cx| crate::terminal_view::TerminalView::new(state.clone(), win, cx));
        state.update(cx, |s, _| s.terminals.views.insert(win, terminal));
        let preview = cx.new(|cx| crate::look_preview::LookPreview::new(state.clone(), cx));
        state.update(cx, |s, _| s.look_previews.insert(win, preview));
        // the Script panel's editor, made with its window
        let script =
            cx.new(|cx| crate::script_editor::ScriptView::new(state.clone(), win, window, cx));
        state.update(cx, |s, _| s.scripts.views.insert(win, script));
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // what had the focus is drawn no more (the Script panel's editor, its
        // tab left): the keys are the window's again, or they would go to
        // nothing until the view is clicked
        cx.on_focus_lost(window, |this, window, cx| window.focus(&this.focus, cx))
            .detach();
        if !win.is_primary() {
            // closing it closes its tabs, asking about what is unsaved;
            // the window goes once they have (`window_shell::pump`)
            let closing = state.clone();
            window.on_window_should_close(cx, move |_, cx| {
                closing.update(cx, |s, cx| {
                    s.enter_used(win);
                    s.run("window.close", serde_json::json!({ "window": win.0 }));
                    cx.notify();
                });
                let pumped = closing.clone();
                cx.defer(move |cx| crate::window_shell::pump(&pumped, cx));
                false
            });
            return Self {
                state,
                win,
                viewport,
                merge_views,
                merge_sheets,
                canvas,
                part_pane,
                dock_panes,
                focus,
                _ticker: None,
                title: String::new(),
                tabs_scroll: gpui::ScrollHandle::new(),
                tab_shown: std::cell::Cell::new(None),
                start_scroll: gpui::ScrollHandle::new(),
                start_shown: false,
                title_press: Default::default(),
                covered: Default::default(),
                lights_placed: None,
            };
        }
        // what the state asks of the windows, done as it asks: after the update that asked, outside any
        // window's own
        cx.observe(&state, |_, state, cx| {
            if state.read(cx).windows.requests.is_empty() {
                return;
            }
            cx.defer(move |cx| crate::window_shell::pump(&state, cx));
        })
        .detach();
        // Kernel replies are applied the moment they land (the kernel
        // thread wakes this loop); camera animations step at frame rate,
        // and status messages expire on the idle tick.
        let ticker_state = state.clone();
        let mut wake = state.update(cx, |s, _| s.take_wake());
        // closing the window is quitting: asked first when anything is
        // unsaved (`files`)
        let closing = state.clone();
        window.on_window_should_close(cx, move |_, cx| {
            let close = closing.update(cx, |s, cx| {
                s.enter_used(win);
                let close = s.window_should_close();
                cx.notify();
                close
            });
            if close {
                closing.update(cx, |s, _| s.clean_exit());
                cx.quit();
            }
            close
        });
        let ticker = cx.spawn_in(window, async move |_, cx| {
            loop {
                let animating = ticker_state.update(cx, |s, cx| {
                    if s.tick(crate::clock::now()) {
                        if s.only_animated {
                            s.view_moved(cx);
                        } else {
                            cx.notify();
                        }
                    }
                    s.documents_animating()
                });
                // the native dialogs and quitting the state asked for
                let _ = cx.update(|_, cx| crate::file_views::pump(&ticker_state, cx));
                // and the windows
                let _ = cx.update(|_, cx| crate::window_shell::pump(&ticker_state, cx));
                // a kernel started again has its own wake (`recovery`)
                if wake.is_none() {
                    wake = ticker_state.update(cx, |s, _| s.take_wake());
                }
                let wait = if animating { 8 } else { 50 };
                let timer = cx.background_executor().timer(Duration::from_millis(wait));
                match wake.as_mut() {
                    Some(w) => {
                        let woke = futures::future::select(timer, w.next()).await;
                        if let futures::future::Either::Right((None, _)) = woke {
                            wake = None; // the kernel thread is gone
                        }
                    }
                    None => timer.await,
                }
            }
        });
        Self {
            state,
            win,
            viewport,
            merge_views,
            merge_sheets,
            canvas,
            part_pane,
            dock_panes,
            focus,
            _ticker: Some(ticker),
            title: String::new(),
            tabs_scroll: gpui::ScrollHandle::new(),
            tab_shown: std::cell::Cell::new(None),
            start_scroll: gpui::ScrollHandle::new(),
            start_shown: false,
            title_press: Default::default(),
            covered: Default::default(),
            lights_placed: None,
        }
    }

    /// The viewport's bounds in the window as last laid out (the harness
    /// turns sketch and world points into window pixels with it).
    pub fn viewport_bounds(&self, cx: &gpui::App) -> gpui::Bounds<gpui::Pixels> {
        self.viewport.read(cx).bounds()
    }

    /// The drawing canvas's bounds as laid out last (the harness turns
    /// sheet points into window pixels with it).
    pub fn canvas_bounds(&self, cx: &gpui::App) -> gpui::Bounds<gpui::Pixels> {
        self.canvas.read(cx).bounds()
    }

    /// Resolves a key through the keymap in the current context and runs
    /// the command; a value being typed in a sketch takes its keys first.
    /// Also the harness's `key` step (`ch` is then the chord itself when it
    /// is one character).
    pub fn press(state: &Entity<AppState>, chord: &str, cx: &mut gpui::App) -> bool {
        let mut chars = chord.chars();
        let ch = match (chars.next(), chars.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        };
        Self::key(state, chord, chord, ch, cx)
    }

    fn key(
        state: &Entity<AppState>,
        chord: &str,
        key: &str,
        ch: Option<char>,
        cx: &mut gpui::App,
    ) -> bool {
        state.update(cx, |s, cx| {
            // a terminal's keys are its own, a part being built or not
            if s.terminal_has_keys() {
                use crate::terminals::Pressed;
                match s.terminal_key(chord, ch) {
                    Pressed::App => {}
                    Pressed::Taken => return true,
                    // the user's clipboard only outside the harness, as a
                    // value copied (`AppState::clipboard_out`)
                    Pressed::Copy(text) => {
                        s.clipboard_out = Some(text);
                        return true;
                    }
                    Pressed::Paste => {
                        let text = s
                            .clipboard_writes
                            .then(|| cx.read_from_clipboard().and_then(|c| c.text()))
                            .flatten();
                        let win = s.windows.current();
                        if let (Some(text), Some(t)) = (text, s.terminal_in(win)) {
                            t.session.paste(&text);
                        }
                        return true;
                    }
                }
            }
            // the Script panel's editor takes what is typed while it has
            // the focus, Save and Quit apart: its own
            // keys (arrows, ⌘Z, ⌘C) are its bindings and never come here
            if s.script_has_keys() {
                use crate::script_editor::ScriptKey;
                match s.script_key(chord) {
                    ScriptKey::Editor => return false,
                    ScriptKey::App => {}
                    ScriptKey::AppLeaving => {
                        s.scripts.focused = None;
                        s.scripts.leaving = true;
                    }
                }
            }
            // a key can change the part's left pane: typed into its field
            s.pane_changed();
            // Ctrl+Tab's walk through the tabs goes on while Ctrl is held
            // and Tab pressed again; any other key ends it
            let walk = s
                .key_command(chord)
                .filter(|id| matches!(id.as_str(), "window.next_tab" | "window.previous_tab"));
            if walk.is_none() {
                s.end_tab_cycle();
            }
            // a long task holds the app: the keys wait with
            // the rest of the part, but Quit and Stop
            if s.held_task().is_some() {
                let used = s.held_key(key, chord);
                cx.notify();
                return used;
            }
            // Stop asking what it costs, over a tool's preview: Esc keeps waiting, Enter stops
            if s.stop_question_key(key) {
                cx.notify();
                return true;
            }
            if key == "escape" && s.close_menu() {
                // a component's versions: their popover with them
                s.pdm_menu_closed(None);
                cx.notify();
                return true;
            }
            // a command's key closes the menu open, as choosing it there
            // does: it would stay over another tab's document
            if s.menu.is_some() && s.key_command(chord).is_some() {
                s.close_menu();
                s.pdm_menu_closed(None);
                cx.notify();
            }
            // a component's arguments
            if key == "escape" && crate::component_args_view::escape(s) {
                cx.notify();
                return true;
            }
            // a tool group open beside the sketch's dock
            if key == "escape" && s.close_tool_group() {
                cx.notify();
                return true;
            }
            if key == "escape" && s.cancel_bar_pick() {
                cx.notify();
                return true;
            }
            // the question before writing over a file is over every other,
            // a tab's close question too
            if s.files.replace.is_some() && s.file_question_key(key, key) {
                cx.notify();
                return true;
            }
            if s.confirm_close.is_some() && key == "escape" {
                s.run("file.close", serde_json::json!({ "cancel": true }));
                cx.notify();
                return true;
            }
            // the engine's card is over the other questions but Quit's
            if s.engine_card_key(key, chord) {
                cx.notify();
                return true;
            }
            if s.file_question_key(key, chord) {
                cx.notify();
                return true;
            }
            if s.capture_key(chord) {
                cx.notify();
                return true;
            }
            // ⌘X, ⌘C and ⌘V in whichever field is typed in, the same in
            // every one; under the harness the scripts'
            // clipboard, never the user's
            if let Some(clip) = crate::text_field::Clip::of_chord(chord) {
                let pasted = match clip {
                    crate::text_field::Clip::Paste if s.clipboard_writes => {
                        cx.read_from_clipboard().and_then(|c| c.text())
                    }
                    crate::text_field::Clip::Paste => s.script_clipboard.clone(),
                    _ => None,
                };
                if let Some(out) = s.field_clip(clip, pasted.as_deref()) {
                    match out {
                        Some(text) if s.clipboard_writes => {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text))
                        }
                        Some(text) => s.script_clipboard = Some(text),
                        None => {}
                    }
                    cx.notify();
                    return true;
                }
            }
            // a modal surface takes the keyboard: Esc closes it, Enter does
            // its main thing, and nothing reaches the document behind
            if let Some(used) = s.modal_key(key, ch, chord) {
                cx.notify();
                return used;
            }
            // whatever field is typed in, as a browser's Ctrl+Tab: what is
            // typed kept, as a click on a tab keeps it, and the palette
            // closed
            if let Some(id) = walk {
                s.commit_typing();
                s.palette = None;
                s.run(&id, Value::Null);
                cx.notify();
                return true;
            }
            if s.text_input_chord(key, ch, chord) {
                cx.notify();
                return true;
            }
            let Some(id) = s.key_command(chord) else {
                return false;
            };
            s.run(&id, Value::Null);
            cx.notify();
            true
        })
    }

    /// The tab `key` is, as its strip draws it; `None` once it closed.
    fn tab_of(
        &self,
        state: &AppState,
        key: crate::windows::TabKey,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        use crate::windows::TabKey;
        let t = &state.theme;
        let shown = state.shown_tab() == Some(key);
        Some(match key {
            TabKey::Part(id) => {
                let i = state.documents.iter().position(|d| d.id == id)?;
                let d = &state.documents[i];
                // a review's version says so (the PDM)
                let review = state.pdm_review_label(d.id);
                // its file still being read, or on its way
                // from Imbrex: what it is taken to hold
                let reading = d.opening.as_ref().map(|o| state.opening_kind(o));
                let fetching = state.fetch_of(key).is_some();
                let mut tab = doc_tab(
                    &self.state,
                    t,
                    ("doc-tab", i),
                    if review.is_some() {
                        "eye"
                    } else if reading == Some(crate::files::KIND_ASSEMBLY) {
                        "start-assembly"
                    } else if reading == Some(crate::files::KIND_ALGO) {
                        "algo-part"
                    } else if d.state.assembly.is_some() {
                        "start-assembly"
                    } else if d.state.template {
                        "sketch-entity"
                    } else if d.state.algo.is_some() {
                        "algo-part"
                    } else {
                        "part"
                    },
                    review.clone().unwrap_or_else(|| state.tab_label(d)),
                    // rebuilding as it opened: how far, on its tab, so a part
                    // opened behind another says so; else its version and lock in
                    // the PDM, and what runs in its terminals
                    open_rebuild_tab_mark(state, d).or_else(|| {
                        if fetching {
                            return Some(crate::pdm_transfer_views::fetch_mark(state, key));
                        }
                        crate::terminal_view::tab_mark(
                            state,
                            d.id,
                            match review {
                                Some(_) => None,
                                None => crate::pdm_doc_views::tab_extra(state, d.id),
                            },
                        )
                    }),
                    shown && !state.start_page,
                    state.has_unsaved_work(d),
                    (
                        state.saving(crate::files::Target::Part(d.id)),
                        state.hold_still(),
                    ),
                    command(
                        &self.state,
                        "file.close",
                        serde_json::json!({ "doc": d.id.0 }),
                    ),
                    serde_json::json!({ "part": i }),
                );
                if fetching {
                    tab = tab
                        .relative()
                        .overflow_hidden()
                        .child(crate::pdm_transfer_views::fetch_line(state, key));
                }
                if state.confirm_close == Some(d.id) {
                    tab = tab.relative().child(
                        gpui::deferred(crate::file_views::close_question(
                            &self.state,
                            state,
                            crate::files::Target::Part(d.id),
                        ))
                        .priority(2),
                    );
                }
                tab
            }
            TabKey::Drawing(id) => {
                let j = state.drawings.iter().position(|d| d.id == id)?;
                self.drawing_tab(state, j)
            }
            TabKey::Ext(session) => {
                let j = state
                    .extensions
                    .tabs
                    .iter()
                    .position(|x| x.session == session)?;
                self.ext_tab(state, j)
            }
            TabKey::Pdm => doc_tab(
                &self.state,
                t,
                ("pdm-tab", 0),
                "layers",
                pdm!().into(),
                None,
                shown,
                false,
                (false, false),
                command(
                    &self.state,
                    "window.close_start",
                    serde_json::json!({ "page": "pdm" }),
                ),
                serde_json::json!({ "pdm": true }),
            ),
            TabKey::Org => doc_tab(
                &self.state,
                t,
                ("org-tab", 0),
                "shield",
                state
                    .pdm
                    .org_name()
                    .map(str::to_owned)
                    .unwrap_or_else(|| words::ORGANISATION.text().into()),
                None,
                shown,
                false,
                (false, false),
                command(
                    &self.state,
                    "window.close_start",
                    serde_json::json!({ "page": "org" }),
                ),
                serde_json::json!({ "org": true }),
            ),
            TabKey::Library => doc_tab(
                &self.state,
                t,
                ("library-tab", 0),
                "library",
                words::LIBRARY.text().into(),
                None,
                shown,
                false,
                (false, false),
                command(
                    &self.state,
                    "window.close_start",
                    serde_json::json!({ "page": "library" }),
                ),
                serde_json::json!({ "library": true }),
            ),
        })
    }

    /// A tab in its slot: pressed, it may be dragged
    /// along the strip, out into a window of its own or onto another
    /// window's strip; right-clicked, its menu; the slot's place kept for
    /// the drag. `along`: how far it is drawn from its slot, following the
    /// pointer along the strip, over the others.
    fn tab_slot(
        &self,
        key: crate::windows::TabKey,
        tab: gpui::Stateful<gpui::Div>,
        along: Option<f32>,
        name: String,
    ) -> impl IntoElement {
        let win = self.win;
        let press = self.state.clone();
        let menu = self.state.clone();
        let record = self.state.clone();
        let tab = tab
            .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                press.update(cx, |s, _| s.tab_pressed(key, win, at));
            })
            .on_mouse_down(gpui::MouseButton::Right, move |ev, _, cx| {
                let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                menu.update(cx, |s, cx| {
                    s.open_tab_menu(key, at);
                    cx.notify();
                });
                cx.stop_propagation();
            });
        let slot = div().flex_none().relative().child(
            gpui::canvas(
                move |bounds, _, cx| {
                    let r = crate::tab_drag::Rect::new(
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.y),
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                    );
                    if let Some(strip) = record.read(cx).windows.strips.borrow_mut().get_mut(&win) {
                        strip.tabs.push((key, r));
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );
        match along {
            // drawn over the others, under the pointer
            Some(dx) => slot
                .child(
                    gpui::deferred(
                        div()
                            .relative()
                            .left(px(dx))
                            .rounded(crate::kit::radius(7.))
                            .shadow_md()
                            .child(tab.named(|| name)),
                    )
                    .priority(1),
                )
                .into_any_element(),
            None => slot.child(tab.named(|| name)).into_any_element(),
        }
    }

    fn drawing_tab(&self, state: &AppState, j: usize) -> gpui::Stateful<gpui::Div> {
        let t = &state.theme;
        let e = &state.drawings[j];
        let active = state.active_drawing == Some(j) && !state.start_page;
        let key = crate::windows::TabKey::Drawing(e.id);
        // on its way from Imbrex
        let fetching = state.fetch_of(key).is_some();
        let mut tab = doc_tab(
            &self.state,
            t,
            ("drawing-tab", j),
            "d-drawing",
            e.label().to_owned(),
            // its version and lock in the PDM, and what runs in its
            // terminals
            match fetching {
                true => Some(crate::pdm_transfer_views::fetch_mark(state, key)),
                false => crate::terminal_view::tab_mark(
                    state,
                    crate::pdm_docs::drawing_doc(e.id),
                    crate::pdm_doc_views::tab_extra(state, crate::pdm_docs::drawing_doc(e.id)),
                ),
            },
            active,
            e.modified,
            (
                state.saving(crate::files::Target::Drawing(e.id)),
                state.hold_still(),
            ),
            command(
                &self.state,
                "file.close",
                serde_json::json!({ "drawing": j }),
            ),
            serde_json::json!({ "drawing": j }),
        );
        if fetching {
            tab = tab
                .relative()
                .overflow_hidden()
                .child(crate::pdm_transfer_views::fetch_line(state, key));
        }
        if state.confirm_close_drawing == Some(e.id) {
            tab = tab.relative().child(
                gpui::deferred(crate::file_views::close_question(
                    &self.state,
                    state,
                    crate::files::Target::Drawing(e.id),
                ))
                .priority(2),
            );
        }
        tab
    }

    fn ext_tab(&self, state: &AppState, j: usize) -> gpui::Stateful<gpui::Div> {
        let t = &state.theme;
        let e = &state.extensions.tabs[j];
        let active = state.active_ext == Some(j) && !state.start_page;
        let icon = e.icon(&state.extensions.host);
        let mut label = e.label(&state.extensions.host);
        if e.view.busy {
            label.push_str(" …");
        }
        let tab = doc_tab(
            &self.state,
            t,
            ("ext-tab", j),
            &icon,
            label,
            None,
            active,
            e.state != e.saved_state,
            (false, false),
            command(&self.state, "file.close", serde_json::json!({ "ext": j })),
            serde_json::json!({ "ext": j }),
        );
        // closing it while something runs asks first
        match crate::file_views::ext_close_question(&self.state, state, j) {
            Some(q) => tab.relative().child(gpui::deferred(q).priority(2)),
            None => tab,
        }
    }

    /// `maximized`: the window is, so Windows' Maximise reads Restore.
    fn title_bar(&self, state: &AppState, maximized: bool) -> impl IntoElement {
        let t = &state.theme;
        // many documents' tabs scroll sideways rather than push the
        // search and the buttons out of the window
        let mut tabs = div()
            .id("doc-tabs")
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.tabs_scroll)
            .flex()
            .items_center()
            .gap(crate::kit::dense(2.));
        // this window's tabs in its strip's order, each
        // in a slot whose place is kept for a drag
        let win = self.win;
        let shown = state.shown_tab();
        let start = state.start_page && state.page_tab == crate::app_state::PageTab::Start;
        let drag = state.windows.drag.as_ref();
        let mark = drag.and_then(|d| d.drop_mark(win));
        // drawn again from here; the last frame's places place a tab
        // being dragged
        let last = state
            .windows
            .strips
            .borrow_mut()
            .insert(win, crate::tab_drag::Strip::default())
            .unwrap_or_default();
        let (mut n, mut open) = (0, None);
        let mut others = 0;
        for &key in state.windows.tabs(win) {
            let Some(tab) = self.tab_of(state, key) else {
                continue;
            };
            if mark == Some(others) {
                tabs = tabs.child(drop_mark(t));
                n += 1;
            }
            if shown == Some(key) && !start {
                open = Some(n);
            }
            let along = drag
                .filter(|d| d.tab == key && d.from == win)
                .and_then(|d| {
                    let slot = last.tabs.iter().find(|x| x.0 == key).map(|x| x.1);
                    d.along_offset(slot?)
                });
            tabs = tabs.child(self.tab_slot(key, tab, along, tab_name(state, key)));
            n += 1;
            others += 1;
        }
        if mark.is_some_and(|m| m >= others) {
            tabs = tabs.child(drop_mark(t));
            n += 1;
        }
        if start {
            open = Some(n);
            tabs = tabs.child(
                doc_tab(
                    &self.state,
                    t,
                    ("start-tab", 0),
                    "home",
                    words::START.text().into(),
                    None,
                    true,
                    false,
                    (false, false),
                    command(&self.state, "window.close_start", Value::Null),
                    Value::Null,
                )
                .named(|| "tab/Start".into()),
            );
        }
        if open != self.tab_shown.get() {
            self.tab_shown.set(open);
            if let Some(ix) = open {
                self.tabs_scroll.scroll_to_item(ix);
            }
        }
        let theme = t.clone();
        let keys = state.key_label("window.start_page");
        // after the strip, not in it: always there
        let new_tab = div()
            .id("new-tab")
            .flex_none()
            .size(crate::kit::dense(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(7.))
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child(ic("plus", 15., t.ui.text_muted))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(command(&self.state, "window.start_page", Value::Null))
            .tooltip(move |_, cx| Tooltip::view(words::NEW.text(), keys.clone(), &theme, cx))
            .named(|| "tab/+".into());
        let icon_button = |id: &'static str,
                           icon: &'static str,
                           cmd: &'static str,
                           title: &'static str,
                           on: bool| {
            let theme = t.clone();
            let keys = state.key_label(cmd);
            div()
                .id(id)
                .w(crate::kit::dense(28.))
                .h(crate::kit::dense(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(6.))
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic(icon, 16., if on { t.ui.text } else { t.ui.text_faint }))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(command(&self.state, cmd, Value::Null))
                .tooltip(move |_, cx| Tooltip::view(title, keys.clone(), &theme, cx))
                .named(|| format!("title/{cmd}"))
        };
        let record = self.state.clone();
        // Windows' caption buttons end the bar at its corner (`window_controls`)
        let windows = cfg!(target_os = "windows");
        let bar = div()
            .id("title-bar")
            .h(crate::kit::dense(crate::window_shell::TITLE_BAR))
            .flex_none()
            .relative()
            .flex()
            .items_center()
            .gap(crate::kit::dense(2.))
            .pr(if windows {
                px(0.)
            } else {
                crate::kit::dense(6.)
            });
        moves_window(bar, &self.title_press)
            .child(moves_when_covered(&self.title_press, &self.covered))
            // the strip's band, kept for a tab dragged
            .child(
                gpui::canvas(
                    move |bounds, _, cx| {
                        if let Some(strip) =
                            record.read(cx).windows.strips.borrow_mut().get_mut(&win)
                        {
                            strip.area = crate::tab_drag::Rect::new(
                                f32::from(bounds.origin.x),
                                f32::from(bounds.origin.y),
                                f32::from(bounds.size.width),
                                f32::from(bounds.size.height),
                            );
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            // the native traffic lights sit in this space (they end at
            // about 70), with room to breathe before the first tab; Windows
            // has none there, its buttons at the right. The Mac's is fixed:
            // the lights keep their width at every density, so a space
            // scaled with them left too little at Compact and too much at
            // Comfortable
            .child(
                div()
                    .w(if windows {
                        crate::kit::dense(10.)
                    } else {
                        px(92.)
                    })
                    .flex_none(),
            )
            // the app menu, the app's mark: what a
            // File menu holds, in every window, with no tooltip. The windows
            // stack as a column: the main one, which quits, the
            // capital; the last opened the base; any between the shaft
            .child({
                let ids = state.windows.ids();
                let at = ids.iter().position(|w| *w == win).unwrap_or(0);
                let mark = match at {
                    0 => "cad-mark",
                    k if k + 1 == ids.len() => "cad-mark-base",
                    _ => "cad-mark-shaft",
                };
                let mark = ic(mark, 17., t.ui.text_muted);
                div()
                    .id("app-menu")
                    .relative()
                    .flex_none()
                    .mr(crate::kit::dense(6.))
                    .ml(crate::kit::dense(-4.))
                    .h(crate::kit::dense(26.))
                    .px(crate::kit::dense(5.))
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(3.))
                    .rounded(crate::kit::radius(6.))
                    .hover(|h| h.bg(c(t.ui.bg_hover)))
                    .child(mark)
                    .child(ic("chevron-down", 9., t.ui.text_faint))
                    .child(crate::dock_views::anchor(state, &self.state, "app-menu"))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(command(&self.state, "window.app_menu", Value::Null))
                    .named(|| "title/window.app_menu".into())
            })
            .child(tabs)
            .child(new_tab)
            .child(
                div()
                    .flex_1()
                    // the tabs give way to it, down to this
                    .min_w(crate::kit::dense(220.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(crate::kit::dense(12.))
                    .child(
                        div()
                            .id("search")
                            .w(crate::kit::dense(360.))
                            .max_w_full()
                            .overflow_hidden()
                            .h(crate::kit::dense(28.))
                            .flex()
                            .items_center()
                            .gap(crate::kit::dense(8.))
                            .pl(crate::kit::dense(10.))
                            .pr(crate::kit::dense(6.))
                            .rounded(crate::kit::radius(8.))
                            .bg(c(t.ui.bg_surface))
                            .text_size(px(12.))
                            .child(ic("search", 14., t.ui.text_faint))
                            .child(
                                div()
                                    .flex_1()
                                    .text_color(c(t.ui.text_muted))
                                    .child(words::SEARCH_COMMANDS.text()),
                            )
                            .child(
                                div()
                                    .px(crate::kit::dense(5.))
                                    .rounded(crate::kit::radius(3.))
                                    .border_1()
                                    .border_color(c(t.ui.border_strong))
                                    .children(
                                        state
                                            .key_label("window.palette")
                                            .map(|k| key_hint(k, t.ui.text_muted, 11.)),
                                    ),
                            )
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .on_click(command(&self.state, "window.palette", Value::Null))
                            .named(|| "title/window.palette".into()),
                    ),
            )
            .child(self.undo_buttons(state))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(2.))
                    .pr(crate::kit::dense(4.))
                    // the layout showing, its menu
                    .children(
                        state
                            .dock_kind()
                            .map(|_| crate::dock_views::layout_button(&self.state, state)),
                    )
                    // named for what they show here: a drawing's left pane
                    // is its outliner, and its properties float over the
                    // sheet (no right pane to toggle)
                    .child(icon_button(
                        "toggle-tree",
                        "panel-left",
                        "window.toggle_tree",
                        // an extension's tab: its tree (Flow's simulations),
                        // not a feature tree
                        if state.dock_kind().is_some() {
                            words::TOGGLE_LEFT_DOCK.text()
                        } else if state.ext_tab().is_some() {
                            words::TOGGLE_TREE.text()
                        } else {
                            words::TOGGLE_FEATURE_TREE.text()
                        },
                        state.show_tree,
                    ))
                    .child(icon_button(
                        "toggle-properties",
                        "panel-right",
                        "window.toggle_properties",
                        if state.dock_kind().is_some() {
                            words::TOGGLE_RIGHT_DOCK.text()
                        } else if state.ext_tab().is_some() {
                            words::TOGGLE_REPORT.text()
                        } else {
                            words::TOGGLE_PROPERTIES.text()
                        },
                        if state.ext_tab().is_some() {
                            state.show_report
                        } else if let Some(kind) = state.dock_kind() {
                            state.dock_shown(kind, crate::docks::Side::Right)
                        } else {
                            state.show_properties
                        },
                    ))
                    .children(state.dock_kind().map(|kind| {
                        icon_button(
                            "toggle-bottom",
                            "dock-bottom",
                            "window.toggle_bottom",
                            words::TOGGLE_BOTTOM_DOCK.text(),
                            state.dock_shown(kind, crate::docks::Side::Bottom),
                        )
                    }))
                    .child(icon_button(
                        "settings",
                        "gear",
                        "window.settings",
                        words::SETTINGS.text(),
                        true,
                    )),
            )
            .children(windows.then(|| window_controls(t, maximized)))
    }

    /// Undo and Redo, named after the step they would take back or redo.
    fn undo_buttons(&self, state: &AppState) -> impl IntoElement {
        let t = &state.theme;
        let doc = state.active();
        let drawing = state.drawing().map(|d| {
            (
                d.undo_label().map(str::to_owned),
                d.redo_label().map(str::to_owned),
            )
        });
        // a sketch open has an Undo of its own; the Curves in Freeform use
        // the part's
        let sketching = doc.is_some_and(|d| d.session().is_some());
        let (undo, redo) = match (doc, state.sketch_editor().filter(|_| sketching)) {
            _ if drawing.is_some() => drawing.unwrap_or_default(),
            (_, Some(e)) => (
                e.history.undo_label().map(cad_words::shown_step),
                e.history.redo_label().map(cad_words::shown_step),
            ),
            // most recent first (`DocumentState::undo`): the last was the
            // oldest step, so Undo named the first thing ever done
            (Some(d), None) => {
                let step = |s: &[String]| s.first().map(|n| cad_words::shown_step(n));
                (step(&d.state.undo), step(&d.state.redo))
            }
            _ => (None, None),
        };
        // a tool open holds the document's history: its step waits for
        // OK or Cancel
        let busy = doc.is_some_and(|d| d.feature_tool.is_some());
        let button = |id: &'static str,
                      icon: &'static str,
                      cmd: &'static str,
                      verb: &'static str,
                      label: Option<String>| {
            let theme = t.clone();
            let keys = state.key_label(cmd);
            // a step that would change what cannot be changed here
            let refused = crate::kit::refused(cmd).filter(|_| label.is_some());
            let on = label.is_some() && !busy && refused.is_none();
            let title = match &label {
                Some(l) => words::verb_step(l, verb).to_string(),
                None => words::nothing_to_verb(verb).to_string(),
            };
            let why = refused.map(|w| w.to_string()).or_else(|| {
                (busy && label.is_some()).then(|| crate::app_state::FINISH_FIRST.to_string())
            });
            let mut b = div()
                .id(id)
                .w(crate::kit::dense(28.))
                .h(crate::kit::dense(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(6.))
                .child(ic(icon, 16., if on { t.ui.text } else { t.ui.text_faint }))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .tooltip(move |_, cx| {
                    Tooltip::why(title.clone(), keys.clone(), why.clone(), &theme, cx)
                });
            if on {
                b = b.hover(|s| s.bg(c(t.ui.bg_hover))).on_click(command(
                    &self.state,
                    cmd,
                    Value::Null,
                ));
            }
            b.named(|| format!("title/{cmd}"))
        };
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(2.))
            .pr(crate::kit::dense(6.))
            // faint while a long task holds the app
            .opacity(if state.tab_waits() { 0.4 } else { 1.0 })
            .child(button(
                "undo",
                "undo",
                "edit.undo",
                words::UNDO.text(),
                undo,
            ))
            .child(button(
                "redo",
                "redo",
                "edit.redo",
                words::REDO.text(),
                redo,
            ))
    }

    fn status_bar(&self, state: &AppState) -> impl IntoElement {
        let t = &state.theme;
        let doc = state.active();
        let picking = doc.is_some_and(|d| matches!(d.mode, Mode::Picking { .. }));
        let (text, color) = match &state.status {
            Some((message, true)) => (message.to_string(), t.ui.error),
            Some((message, false)) => (message.to_string(), t.ui.text_muted),
            None => (
                state.hint(),
                if picking {
                    t.ui.accent
                } else {
                    t.ui.text_muted
                },
            ),
        };
        let (dot, kernel) = match &state.kernel_status {
            // the window is up before the engine
            KernelStatus::Starting => (t.ui.warning, crate::engine::STARTING_NOW.text().into()),
            KernelStatus::Ready => (t.ui.success, state.kernel_label.render().into_owned()),
            // this window's part's engine: another's work
            // is the other's
            KernelStatus::Busy if !state.engine_working() => {
                (t.ui.success, state.kernel_label.render().into_owned())
            }
            KernelStatus::Busy => (t.ui.warning, words::WORKING.text().to_owned()),
            // the engine, as everywhere else
            KernelStatus::Lost(_) => (t.ui.error, words::ENGINE_STOPPED.text().to_owned()),
            KernelStatus::Down(_) => (t.ui.error, words::ENGINE_NOT_RUNNING.text().to_owned()),
        };
        let theme = t.clone();
        // in the app's words, each a sentence: the pipe's ("failed to fill
        // whole buffer") are the toast's Details
        let description = match &state.kernel_status {
            KernelStatus::Starting => words::WHAT_YOU_ASK_OF_THE_ENGINE.text().to_owned(),
            KernelStatus::Lost(_) => words::THE_ENGINE_STOPPED_VOLASTRA_IS_STARTING
                .text()
                .to_owned(),
            KernelStatus::Down(down) => {
                words::reason_restart_engine_starts_it_again(down.reason.clone()).to_string()
            }
            _ => state.kernel_description.render().into_owned(),
        };
        div()
            .h(crate::kit::dense(30.))
            .flex_none()
            .flex()
            .items_center()
            .gap(crate::kit::dense(16.))
            .px(crate::kit::dense(14.))
            .text_size(px(12.))
            .text_color(c(t.ui.text_muted))
            // the bar's words keep to one line; the message gives way
            .grows_to_text()
            .child(div().truncate().text_color(c(color)).child(text))
            // a failure's Details: what the engine said
            .children(state.status_detail().map(|_| {
                let open = state.status_details_open;
                div()
                    .id("status-details")
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(4.))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .cursor_pointer()
                    .hover(|s| s.text_color(c(t.ui.text)))
                    .child(ic(
                        if open { "chevron-down" } else { "chevron-up" },
                        12.,
                        t.ui.text_muted,
                    ))
                    .child(words::DETAILS.text())
                    .on_click(command(&self.state, "window.status_details", Value::Null))
                    .named(|| "status/details".into())
            }))
            .child(div().flex_1())
            .children(selection_status(&self.state, state))
            .children(state.sketch_editor().map(|e| sketch_status(e, t)))
            .children(state.drawing().map(|e| drawing_status(e, t)))
            .children(
                state
                    .active()
                    // (nothing to say of one still on its way)
                    .filter(|d| d.opening.is_none())
                    .and_then(|d| d.state.assembly.as_ref())
                    .map(|a| {
                        let (text, bad) = crate::assembly_panels::definition_text(a);
                        div()
                            .text_color(c(if bad { t.ui.error } else { t.ui.text_muted }))
                            .child(text)
                    }),
            )
            // an algorithmic part: what it is, its bodies and the part
            // number its script gives
            .children(crate::app_script_run::status_item(state))
            .children(crate::configurations_view::status_item(&self.state, state))
            .children(crate::pdm_queue_views::status_pill(&self.state, state))
            .children(crate::pdm_tab::status(&self.state, state))
            .child(
                div()
                    .id("kernel-status")
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(6.))
                    .child(div().size(crate::kit::dense(7.)).rounded_full().bg(c(dot)))
                    .child(kernel)
                    .tooltip(move |_, cx| Tooltip::view(description.clone(), None, &theme, cx))
                    .named(|| "status/engine".into()),
            )
            .child({
                // the document's units: a click lists them
                let st = self.state.clone();
                let theme = t.clone();
                let hover = t.ui.text;
                let units = div()
                    .id("status-units")
                    .font_family(MONO)
                    .text_size(px(11.5))
                    .cursor_pointer()
                    .hover(move |s| s.text_color(c(hover)))
                    .child(state.units().length.suffix())
                    .on_click(move |ev, _, cx| {
                        let at = [f32::from(ev.position().x), f32::from(ev.position().y)];
                        st.update(cx, |s, cx| {
                            s.run("document.units_menu", serde_json::json!({ "at": at }));
                            cx.notify();
                        })
                    })
                    // not over the list it opens
                    .when(state.menu.is_none(), |el| {
                        el.tooltip(move |_, cx| {
                            Tooltip::view(
                                words::THE_DOCUMENTS_UNITS_A_CLICK_CHANGES.text(),
                                None,
                                &theme,
                                cx,
                            )
                        })
                    });
                crate::kit::unless_refused("status-units", "document.units", units, t)
                    .named(|| "status/units".into())
            })
    }
}

/// What the selection measures, in the status bar: each
/// reading's name, faint, and its value, which a click copies as the
/// Selection pane's does (`evaluate::status_readings`).
fn selection_status(
    state_entity: &gpui::Entity<AppState>,
    state: &AppState,
) -> Option<impl IntoElement> {
    let readings = crate::evaluate::status_readings(state.active()?);
    if readings.is_empty() {
        return None;
    }
    let t = &state.theme;
    let mut row = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(crate::kit::dense(12.));
    for r in readings {
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap(crate::kit::dense(4.))
                .child(div().text_color(c(t.ui.text_faint)).child(r.label))
                .child(crate::kit::copy_value(
                    state_entity,
                    state,
                    format!("status:{}:{}", r.label, r.value),
                    r.value,
                    12.,
                )),
        );
    }
    Some(row.named(|| "status/measure".into()))
}

/// Toasts, bottom right above the status bar: an error in red
/// (a warning in amber) or a success in the accent, its detail, its
/// buttons (each a command: Restart, Commit…), Reveal in Finder for a
/// file, the engine's own words behind Details, and a
/// close button. Each goes by itself after its kind's time, held while the
/// pointer is over it (`AppState::toast_hover`).
fn toasts(state_entity: &Entity<AppState>, state: &AppState) -> impl IntoElement {
    let t = &state.theme;
    let mut col = div()
        .absolute()
        .right(px(16.))
        .bottom(px(44.))
        .w(crate::kit::dense(380.))
        .flex()
        .flex_col()
        .gap(crate::kit::dense(8.));
    for toast in &state.toasts {
        let tone = if toast.ok {
            t.ui.accent
        } else if toast.warning {
            t.ui.warning
        } else {
            t.ui.error
        };
        let id = toast.id;
        let mut body = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(crate::kit::dense(3.))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(crate::kit::paths_wrap(&toast.title.to_string())),
            )
            .children(toast.detail.clone().map(|d| {
                div()
                    .font_family(MONO)
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_muted))
                    .child(crate::kit::paths_wrap(&d.to_string()))
            }));
        if let Some(path) = toast.file.clone() {
            body = body.child(
                div()
                    .id(gpui::SharedString::from(format!("toast-reveal-{id}")))
                    .mt(crate::kit::dense(4.))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.accent))
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(words::REVEAL_IN_FINDER.text())
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            );
        }
        if !toast.actions.is_empty() || toast.raw.is_some() {
            let mut row = div()
                .mt(crate::kit::dense(4.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(8.));
            for (i, (label, cmd, args)) in toast.actions.iter().enumerate() {
                row = row.child(crate::file_views::button(
                    state_entity,
                    t,
                    format!("toast-action-{id}-{i}"),
                    &label.to_string(),
                    None,
                    i == 0,
                    (*cmd, args.clone()),
                ));
            }
            if toast.raw.is_some() {
                row = row.child(details_toggle(
                    t,
                    format!("toast-details-{id}"),
                    toast.raw_open,
                    command(
                        state_entity,
                        "toast.details",
                        serde_json::json!({ "id": id }),
                    ),
                ));
            }
            body = body.child(row);
        }
        if let Some(raw) = toast.raw.clone().filter(|_| toast.raw_open) {
            body = body.child(raw_well(t, format!("toast-raw-{id}"), raw, 180.));
        }
        // it stays while the pointer is over it
        let hover = state_entity.clone();
        col = col.child(
            div()
                .id(gpui::SharedString::from(format!("toast-{id}")))
                .on_hover(move |on, _, cx| {
                    let on = *on;
                    hover.update(cx, |s, _| s.toast_hover(id, on));
                })
                .flex()
                .items_start()
                .gap(crate::kit::dense(10.))
                .p(crate::kit::dense(12.))
                .rounded(crate::kit::radius(8.))
                .bg(c(t.ui.bg_elevated))
                .border_1()
                .border_color(c(t.ui.border))
                .border_l_4()
                .border_color(c(tone))
                .shadow(crate::kit::float_shadow(t, 6., 18.))
                .child(
                    div()
                        .size(crate::kit::dense(20.))
                        .flex_none()
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(c(tone))
                        .child(ic(if toast.ok { "check" } else { "x" }, 11., tone)),
                )
                .child(body)
                .child(
                    div()
                        .id(gpui::SharedString::from(format!("toast-x-{id}")))
                        .size(crate::kit::dense(22.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(crate::kit::radius(5.))
                        .hover(|s| s.bg(c(t.ui.bg_hover)))
                        .child(ic("x", 11., t.ui.text_muted))
                        .on_click(command(
                            state_entity,
                            "toast.dismiss",
                            serde_json::json!({ "id": id }),
                        )),
                ),
        );
    }
    col
}

/// "Details" with its chevron: opens the raw words of a failure
/// (the status bar's, a toast's and the engine
/// card's).
pub(crate) fn details_toggle(
    t: &cad_theme::Theme,
    id: String,
    open: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(gpui::SharedString::from(id))
        .flex_none()
        .flex()
        .items_center()
        .gap(crate::kit::dense(4.))
        .text_size(px(11.5))
        .text_color(c(t.ui.text_muted))
        .cursor_pointer()
        .hover(|s| s.text_color(c(t.ui.text)))
        .child(ic(
            if open {
                "chevron-down"
            } else {
                "chevron-right"
            },
            12.,
            t.ui.text_muted,
        ))
        .child(words::DETAILS.text())
        .on_click(on_click)
}

/// The raw words of a failure, in a well that scrolls past `max_h`.
pub(crate) fn raw_well(
    t: &cad_theme::Theme,
    id: String,
    raw: String,
    max_h: f32,
) -> impl IntoElement {
    div()
        .id(gpui::SharedString::from(id))
        .mt(crate::kit::dense(4.))
        .max_h(px(max_h))
        .overflow_y_scroll()
        .p(crate::kit::dense(8.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .font_family(MONO)
        .text_size(px(11.))
        .line_height(px(15.))
        .text_color(c(t.ui.text_muted))
        .child(raw)
}

/// A drawing's place in the status bar: the sheet under the
/// pointer and where on it (from its bottom-left corner, in the
/// drawing's units), and the zoom (100%: paper at its real size on a
/// 96 dpi screen).
fn drawing_status(
    e: &crate::drawing_edit::DrawingEditor,
    t: &cad_theme::Theme,
) -> impl IntoElement {
    let d = &e.drawing;
    let at = e.cursor.and_then(|p| {
        let s = d.sheet_at(p)?;
        let sheet = d.sheet(s)?;
        let local = e.to_local(s, p);
        let h = sheet.size()[1];
        Some((
            sheet.name.clone(),
            d.units()
                .number(local[0], cad_core::units::Quantity::Length),
            d.units()
                .number(h - local[1], cad_core::units::Quantity::Length),
        ))
    });
    let zoom = e.camera.px_per_mm / cad_render::SheetCamera::ACTUAL_SIZE_PX_PER_MM * 100.0;
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(14.))
        .font_family(MONO)
        .text_size(px(11.5))
        .children(at.map(|(name, x, y)| {
            div()
                .flex()
                .gap(crate::kit::dense(10.))
                .child(div().text_color(c(t.ui.text_muted)).child(name))
                .child(words::x_x(x).to_string())
                .child(words::y_y(y).to_string())
        }))
        .child(
            div()
                .min_w(crate::kit::dense(44.))
                .child(format!("{zoom:.0}%")),
        )
}

/// The sketch's part of the status bar: the snap under the cursor and
/// where it is. The solver's verdict is in the view's bottom dock.
fn sketch_status(e: &crate::sketch_edit::Editor, t: &cad_theme::Theme) -> impl IntoElement {
    let snap = e.tool.as_ref().and_then(|_| e.snap_words()).map(|d| {
        div()
            .text_color(c(t.cad.sketch_snap))
            .child(words::snap_d(&d).to_string())
    });
    let mono = || div().font_family(MONO).text_size(px(11.5));
    div()
        .flex()
        .items_center()
        .gap(crate::kit::dense(16.))
        .children(snap)
        .children(e.cursor.map(|p| {
            // in the document's units
            let n = |v: f64| e.units.number(v, cad_core::units::Quantity::Length);
            mono().child(words::x_p_y_p2(n(p[0]), n(p[1])).to_string())
        }))
}

/// Redraws every window once the language changed
/// (`cad_words::set_language`): each view asks for its
/// text again as it draws, so nothing needs a restart. A redraw of the windows
/// passes gpui's cached views too (`Window::refresh`). The kit's own widgets
/// have no German or French: those of its words that show stay English.
fn sync_language(cx: &mut gpui::App) {
    static SHOWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = cad_words::generation();
    if SHOWN.swap(now, std::sync::atomic::Ordering::Relaxed) != now {
        gpui_component::set_locale(match cad_words::language() {
            cad_words::Language::It => "it",
            _ => "en",
        });
        cx.refresh_windows();
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // timed as commands are (`perf`): a render holds the window too
        let start = std::time::Instant::now();
        sync_language(cx);
        let view = self.view(window, cx);
        self.state
            .update(cx, |s, _| s.perf.record("render", start.elapsed()));
        view
    }
}

impl Workspace {
    fn view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // this window's view is the state's while it draws
        let win = self.win;
        // the Mac's traffic lights centred in the title bar at this density
        crate::window_shell::follow_lights(window, cx, &mut self.lights_placed);
        self.state.update(cx, |s, _| {
            s.enter_window(win);
            s.sync_tabs();
            // a panel asked for since shows in its dock
            s.sync_docks();
            // what its controls cannot change is drawn greyed
            crate::kit::set_read_only(s.read_only());
        });
        // a drag on the command bar let go where nothing takes it: off the
        // bar
        if self
            .state
            .read(cx)
            .bar_custom
            .as_ref()
            .is_some_and(|b| b.drag.is_some())
            && !cx.has_active_drag()
        {
            let ended = self.state.clone();
            cx.defer(move |cx| {
                ended.update(cx, |s, cx| {
                    if !cx.has_active_drag() {
                        s.bar_drag_ended();
                        cx.notify();
                    }
                })
            });
        }
        // a dock drag let go where nothing takes it ends
        if self.state.read(cx).docks.drag.is_some() && !cx.has_active_drag() {
            let ended = self.state.clone();
            cx.defer(move |cx| {
                ended.update(cx, |s, cx| {
                    if s.docks.drag.is_some() && !cx.has_active_drag() {
                        s.run("dock.drag", serde_json::Value::Null);
                        cx.notify();
                    }
                })
            });
        }
        let state = self.state.read(cx);
        // its size, for a window a tab is pulled out into
        let size = window.bounds().size;
        state
            .windows
            .sizes
            .borrow_mut()
            .insert(win, (f32::from(size.width), f32::from(size.height)));
        // the window is named for what is open in it (Mission Control,
        // the Window menu)
        // the file's name, " — Edited" while it has unsaved changes (as a
        // Mac document window says it), the close button's dot and the
        // file as the window's proxy icon
        let (title, edited, file) = state.window_title();
        if title != self.title {
            window.set_window_title(&title);
            window.set_window_edited(edited);
            window.set_document_path(file.as_deref());
            self.title = title;
        }
        let state = self.state.read(cx);
        let t = &state.theme;
        // where the PDM's fields are this frame: found again as drawn
        state.pdm.view.field_boxes.borrow_mut().clear();
        // islands apart by the shape's gap (Settings › Appearance)
        let mut body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap(crate::kit::gap(6.))
            .px(crate::kit::gap(6.));
        let drawing = state.drawing().is_some();
        let ext = state.ext_tab().is_some();
        let start = state.start_page;
        // the Start page comes up at its top, as a new tab does: its
        // scroll is put back each time it shows again
        let start_up = start && state.page_tab == crate::app_state::PageTab::Start;
        if start_up && !self.start_shown {
            self.start_scroll.set_offset(gpui::point(px(0.), px(0.)));
        }
        self.start_shown = start_up;
        // while a long task holds the app, what would change the part is
        // drawn faint where it is (`hold_layer`)
        let faint = if state.tab_waits() { 0.4 } else { 1.0 };
        // the docks: a part's, an assembly's or a
        // drawing's panels where the layout showing puts them; the start
        // page and an extension's tab keep their panes
        let docked = state.dock_kind();
        if let Some(kind) = docked {
            body = self.docked(body, state, kind, faint, window, cx);
        }
        if docked.is_none() && state.show_tree && !start {
            // an extension's left pane, at the left pane's width
            state.panel_w.set(state.settings.left_pane);
            let assembly = state.active().is_some_and(|d| d.state.assembly.is_some());
            let pane = if ext {
                crate::extension_views::left_pane(&self.state, state)
            } else if drawing {
                crate::drawing_panels::left_pane(&self.state, state).into_any_element()
            } else if assembly {
                crate::assembly_panels::left_pane(&self.state, state).into_any_element()
            } else {
                crate::feature_tree::PartPane::element(&self.part_pane, state, cx)
            };
            body = body.child(
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .opacity(faint)
                    .child(pane)
                    .child(pane_edge(&self.state, state)),
            );
        }
        if docked.is_none() {
            body = body.child(if start {
                match state.page_tab {
                    crate::app_state::PageTab::Pdm => crate::pdm_tab::render(
                        &self.state,
                        state,
                        f32::from(window.viewport_size().width),
                    ),
                    crate::app_state::PageTab::Org => {
                        crate::pdm_admin_views::render(&self.state, state)
                    }
                    crate::app_state::PageTab::Library => crate::library_views::tab(
                        &self.state,
                        state,
                        f32::from(window.viewport_size().width),
                    ),
                    crate::app_state::PageTab::Start => crate::start_page::render(
                        &self.state,
                        state,
                        &self.start_scroll,
                        f32::from(window.viewport_size().width),
                    )
                    .into_any_element(),
                }
            } else if ext {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(crate::kit::gap(6.))
                    .child(
                        div()
                            .opacity(faint)
                            .child(crate::extension_views::command_bar(&self.state, state)),
                    )
                    .child(self.viewport.clone())
                    .into_any_element()
            } else if drawing {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(crate::kit::gap(6.))
                    // the drawing's bar is the part's, as
                    // wide as the canvas under it
                    .child(div().opacity(faint).child(crate::command_bar::render(
                        &self.state,
                        state,
                        state.canvas_size.0 as f32,
                    )))
                    .children(crate::bar_custom_views::list(&self.state, state))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .relative()
                            .flex()
                            .child(self.canvas.clone())
                            // a read-only drawing's banner (the PDM)
                            .children(crate::view_banners::stack(
                                Vec::from_iter(crate::pdm_doc_views::banner(&self.state, state)),
                                (0., 0.),
                            )),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(crate::kit::gap(6.))
                    .child(
                        // a review's header in place of the bar (the PDM)
                        div().opacity(faint).child(
                            match crate::pdm_release_views::review_header(&self.state, state) {
                                Some(h) => h,
                                None => crate::command_bar::render(
                                    &self.state,
                                    state,
                                    // the bar is as wide as the view under it
                                    f32::from(self.viewport.read(cx).bounds().size.width),
                                )
                                .into_any_element(),
                            },
                        ),
                    )
                    .children(crate::bar_custom_views::list(&self.state, state))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .relative()
                            .flex()
                            .child(self.viewport.clone())
                            // a part edited in an assembly's context
                            .children(crate::in_context_view::ring(state)),
                    )
                    .into_any_element()
            });
        }
        // a drawing's properties are over its sheet, so its right pane is
        // the PDM's alone, where it is committed
        if docked.is_none()
            && state.show_properties
            && !start
            && !ext
            && (!drawing || state.pdm.on())
        {
            // under the PDM the right pane is its
            let sketching = state
                .active()
                .is_some_and(|d| matches!(d.mode, Mode::Sketch(_)));
            let pane = if drawing {
                crate::pdm_pane::render(&self.state, state)
            } else if state.pdm.on() {
                if sketching {
                    // a sketch's details share the pane,
                    // built only while their tab shows
                    let details = (!state.pdm.view.sketch_pane_pdm)
                        .then(|| crate::properties::render(&self.state, state).into_any_element());
                    crate::pdm_pane::shared_sketch(&self.state, state, details)
                } else {
                    // a review compares; else This Part and Browse
                    crate::pdm_release_views::compare_pane(&self.state, state)
                        .unwrap_or_else(|| crate::pdm_pane::render(&self.state, state))
                }
            } else {
                crate::properties::render(&self.state, state).into_any_element()
            };
            body = body.child(
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .opacity(faint)
                    .child(pane)
                    .child(right_pane_edge(&self.state, state)),
            );
        }
        // an extension's report or run (protocol 2): its own right pane,
        // shown and hidden as the right pane is (⌘]), its edge dragged
        if ext && !start && state.show_report {
            state
                .panel_w
                .set(crate::kit::dense_f(state.settings.right_pane));
            let report = crate::extension_views::right_pane(&self.state, state);
            // under the PDM the report shares the pane
            let pane = if state.pdm.on() && state.show_properties {
                Some(crate::pdm_pane::shared(&self.state, state, report))
            } else {
                report
            };
            body = body.children(pane.map(|pane| {
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .opacity(faint)
                    .child(pane)
                    .child(report_pane_edge(&self.state, state))
            }));
        }
        let key_state = self.state.clone();
        let shell_focus = self.focus.clone();
        let release_state = self.state.clone();
        let keys_viewport = self.viewport.clone();
        let hover_viewport = self.viewport.clone();
        let click_state = self.state.clone();
        let move_state = self.state.clone();
        let up_state = self.state.clone();
        let dragging = state.pane_drag.is_some()
            || state.panel_drag.is_some()
            || state.right_drag.is_some()
            || state.report_drag.is_some()
            || state.list_drag.is_some()
            || state.docks.sash.is_some_and(|s| s.across);
        // the bottom dock's edge, a sash between sections one above the
        // other
        let dragging_up_down = state.docks.edge.is_some()
            || state.merge_drag.is_some()
            || state.look_drag.is_some()
            || state.docks.sash.is_some_and(|s| !s.across);
        // app-wide dialogs show in one window: the one last
        // used when they opened, staying there until they close
        let owner = state
            .windows
            .dialogs_in
            .get()
            .unwrap_or(state.windows.front);
        let mine = owner == win;
        let any = std::cell::Cell::new(false);
        let over = std::cell::Cell::new(false);
        let root = div()
            .id("workspace")
            .track_focus(&self.focus)
            // a pane's edge follows the pointer anywhere in the window
            .cursor(if dragging_up_down {
                CursorStyle::ResizeUpDown
            } else if dragging {
                CursorStyle::ResizeLeftRight
            } else {
                CursorStyle::Arrow
            })
            .on_mouse_move(move |ev: &gpui::MouseMoveEvent, _, cx| {
                move_state.update(cx, |s, cx| {
                    if let Some((x0, w0)) = s.pane_drag {
                        let w = w0 + (f32::from(ev.position.x) - x0);
                        s.run("window.left_pane_width", serde_json::json!({ "width": w }));
                        cx.notify();
                    }
                    // the right pane grows as its edge goes left; its width
                    // is kept at Regular density, so the edge stays under
                    // the pointer at any density
                    if let Some((x0, w0)) = s.right_drag {
                        let f = crate::kit::density_factor();
                        let w = w0 - (f32::from(ev.position.x) - x0) / f;
                        s.run("window.right_pane_width", serde_json::json!({ "width": w }));
                        cx.notify();
                    }
                    if let Some((x0, w0)) = s.report_drag {
                        let f = crate::kit::density_factor();
                        let w = w0 - (f32::from(ev.position.x) - x0) / f;
                        s.run(
                            "window.report_pane_width",
                            serde_json::json!({ "width": w }),
                        );
                        cx.notify();
                    }
                    // a floating tool panel's right edge,
                    // its width kept at Regular density as the right
                    // pane's
                    if let Some((panel, x0, w0)) = s.panel_drag {
                        let f = crate::kit::density_factor();
                        let w = w0 + (f32::from(ev.position.x) - x0) / f;
                        s.run(
                            "window.tool_panel_width",
                            serde_json::json!({ "panel": panel.id(), "width": w }),
                        );
                        cx.notify();
                    }
                    // the bottom dock's top edge, a group's sash
                    if let Some((crate::docks::Side::Bottom, y0, h0)) = s.docks.edge {
                        let h = h0 - (f32::from(ev.position.y) - y0);
                        s.run(
                            "dock.size",
                            serde_json::json!({ "side": "bottom", "size": h }),
                        );
                        cx.notify();
                    }
                    if s.docks.sash.is_some() {
                        crate::dock_views::sash_moved(
                            s,
                            f32::from(ev.position.x),
                            f32::from(ev.position.y),
                            false,
                        );
                        cx.notify();
                    }
                    // the models over a merge's lists
                    if let Some((y0, h0)) = s.merge_drag {
                        let h = h0 + (f32::from(ev.position.y) - y0);
                        s.run(
                            "window.merge_models_height",
                            serde_json::json!({ "height": h }),
                        );
                        cx.notify();
                    }
                    if let Some((y0, h0)) = s.look_drag {
                        let h = h0 + (f32::from(ev.position.y) - y0);
                        s.run(
                            "window.look_preview_height",
                            serde_json::json!({ "height": h }),
                        );
                        cx.notify();
                    }
                    // the PDM tab's middle island
                    if let Some((x0, w0)) = s.list_drag {
                        let w = w0 + (f32::from(ev.position.x) - x0);
                        s.run("window.pdm_list_width", serde_json::json!({ "width": w }));
                        cx.notify();
                    }
                })
            })
            .on_mouse_up(gpui::MouseButton::Left, move |_, _, cx| {
                up_state.update(cx, |s, cx| {
                    // an Outliner row let go off every row
                    if crate::outline_drag::release(s) {
                        cx.notify();
                    }
                    if s.pane_drag.take().is_some() {
                        s.run(
                            "window.left_pane_width",
                            serde_json::json!({ "done": true }),
                        );
                        cx.notify();
                    }
                    if s.right_drag.take().is_some() {
                        s.run(
                            "window.right_pane_width",
                            serde_json::json!({ "done": true }),
                        );
                        cx.notify();
                    }
                    if s.report_drag.take().is_some() {
                        s.run(
                            "window.report_pane_width",
                            serde_json::json!({ "done": true }),
                        );
                        cx.notify();
                    }
                    if s.docks.edge.is_some() {
                        s.run(
                            "dock.size",
                            serde_json::json!({ "side": "bottom", "done": true }),
                        );
                        cx.notify();
                    }
                    if let Some(sh) = s.docks.sash {
                        // the last move's weights stand; saved now
                        let layout = s.layout().into_owned();
                        let kind = s.dock_kind().unwrap_or(crate::docks::Kind::Part);
                        let shares = &layout.arrangement(kind).shares;
                        let wa = shares.get(&sh.a).copied().unwrap_or(1.);
                        let wb = shares.get(&sh.b).copied().unwrap_or(1.);
                        s.run(
                            "dock.shares",
                            serde_json::json!({
                                "a": sh.a.id(), "b": sh.b.id(), "wa": wa, "wb": wb, "done": true
                            }),
                        );
                        cx.notify();
                    }
                    if s.merge_drag.take().is_some() {
                        s.run(
                            "window.merge_models_height",
                            serde_json::json!({ "done": true }),
                        );
                        cx.notify();
                    }
                    if s.look_drag.take().is_some() {
                        s.run(
                            "window.look_preview_height",
                            serde_json::json!({ "done": true }),
                        );
                        cx.notify();
                    }
                    if s.list_drag.take().is_some() {
                        s.run("window.pdm_list_width", serde_json::json!({ "done": true }));
                        cx.notify();
                    }
                    if let Some((panel, _, _)) = s.panel_drag.take() {
                        s.run(
                            "window.tool_panel_width",
                            serde_json::json!({ "panel": panel.id(), "done": true }),
                        );
                        cx.notify();
                    }
                })
            })
            // the harness's named targets start afresh each frame, before
            // anything names itself
            .child(crate::targets::frame_start())
            // Any click confirms what is being typed first (every input),
            // on a dialog too: heard by the window itself, before anything
            // under the pointer, since an element's own capture listener is
            // deaf under a layer that occludes it (Settings, the PDM's
            // dialogs: their buttons ran on the field's old text)
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let click_state = click_state.clone();
                        // every event in this window is heard in it: entered before anything in it
                        // reads the state; a tab dragged hears the
                        // pointer wherever it goes until let go
                        let enter = click_state.clone();
                        window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Capture {
                                return;
                            }
                            let at = (f32::from(ev.position.x), f32::from(ev.position.y));
                            enter.update(cx, |s, cx| {
                                s.enter_window(win);
                                if s.windows.drag.as_ref().is_some_and(|d| d.from == win) {
                                    let layout = crate::window_shell::layout(s);
                                    // the pointer on the screen: this
                                    // window's place and the pointer in it;
                                    // off the Mac, where no place is known,
                                    // its own points (`window_shell::layout`)
                                    let screen = crate::window_shell::frame_of(win).map_or_else(
                                        || {
                                            if cfg!(target_os = "macos") {
                                                crate::window_shell::pointer()
                                            } else {
                                                at
                                            }
                                        },
                                        |f| (f.x + at.0, f.y + at.1),
                                    );
                                    if s.tab_drag_moved(at, screen, &layout) {
                                        cx.notify();
                                    }
                                }
                            });
                            if enter.read(cx).windows.drag.is_some()
                                && !enter.read(cx).windows.requests.is_empty()
                            {
                                let pumped = enter.clone();
                                cx.defer(move |cx| crate::window_shell::pump(&pumped, cx));
                            }
                        });
                        let enter = click_state.clone();
                        window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Capture {
                                return;
                            }
                            enter.update(cx, |s, cx| {
                                s.enter_used(win);
                                s.field_presses.release();
                                if s.windows.drag.as_ref().is_some_and(|d| d.from == win) {
                                    s.tab_drag_released();
                                    cx.notify();
                                }
                            });
                        });
                        let enter = click_state.clone();
                        window.on_mouse_event(move |_: &gpui::ScrollWheelEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Capture {
                                enter.update(cx, |s, _| s.enter_window(win));
                            }
                        });
                        window.on_mouse_event(move |ev: &gpui::MouseDownEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Capture {
                                return;
                            }
                            let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
                            let right = ev.button == gpui::MouseButton::Right;
                            click_state.update(cx, |s, cx| {
                                s.enter_used(win);
                                // a click that opens a field puts its
                                // caret where it lands (field_mouse); a
                                // menu's row (Rename…) opens one selected
                                if ev.button == gpui::MouseButton::Left {
                                    let count = if s.menu.is_some() { 0 } else { ev.click_count };
                                    s.field_presses.press(x, y, count);
                                }
                                // a click ends Ctrl+Tab's walk where it is
                                s.end_tab_cycle();
                                let used = s.commit_typing_at(x, y);
                                s.right_click_spent = right && used;
                                if used {
                                    cx.notify();
                                }
                            });
                        });
                    },
                )
                .absolute()
                .size_0(),
            )
            .capture_key_down(|_, _, _| crate::kit::key_pressed())
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                // whether the Script panel's editor has the focus, read
                // as the key comes (its completions and search are in it)
                crate::script_editor::note_focus(&key_state, win, window, cx);
                let key = event.keystroke.key.to_lowercase();
                // What the key types; synthetic events (the harness) carry
                // no `key_char`, so a one-character key stands for itself.
                let single = |s: &str| {
                    let mut it = s.chars();
                    match (it.next(), it.next()) {
                        (Some(c), None) => Some(c),
                        _ => None,
                    }
                };
                let ch = event
                    .keystroke
                    .key_char
                    .as_deref()
                    .and_then(single)
                    .or_else(|| single(&event.keystroke.key));
                key_state.update(cx, |s, _| {
                    s.enter_used(win);
                    // a field a key opens is the keyboard's: all selected
                    s.field_presses.key();
                });
                // Shift and a digit come as the symbol they type, Shift let
                // go: read as the digit's chord, `shift-1`, where the
                // symbol binds nothing
                let mut pressed = chord(event);
                if window.modifiers().shift
                    && let Some(digit) = cad_commands::keymap::shifted_digit(&pressed)
                {
                    let s = key_state.read(cx);
                    if s.key_command(&pressed).is_none() && s.key_command(&digit).is_some() {
                        pressed = digit;
                    }
                }
                if Workspace::key(&key_state, &pressed, &key, ch, cx) {
                    cx.stop_propagation();
                }
                // a filter's number put the view's hover out: found again
                // where the pointer rests
                if key_state.update(cx, |s, _| std::mem::take(&mut s.hover_stale)) {
                    hover_viewport.update(cx, |v, cx| v.refind_hover(window, cx));
                }
                // a command let through from the Script panel's editor
                // takes the focus from it, for what it opened
                if key_state.update(cx, |s, _| std::mem::take(&mut s.scripts.leaving)) {
                    window.focus(&shell_focus, cx);
                }
            })
            .on_modifiers_changed(move |event: &gpui::ModifiersChangedEvent, window, cx| {
                // the view lights what a click with the keys now held would
                // take: it takes no focus, so it hears of them from here, this window's state entered first
                release_state.update(cx, |s, _| s.enter_window(win));
                keys_viewport.update(cx, |v, cx| v.modifiers_changed(event.modifiers, window, cx));
                // Ctrl let go ends Ctrl+Tab's walk on the tab showing; Ctrl itself on every platform
                if event.modifiers.control {
                    return;
                }
                release_state.update(cx, |s, cx| {
                    if s.windows.cycle.is_some() {
                        s.enter_used(win);
                        s.run("window.end_tab_cycle", Value::Null);
                        cx.notify();
                    }
                });
            })
            .size_full()
            .flex()
            .flex_col()
            .font(crate::assets::ui_font())
            .text_size(px(13.))
            .line_height(px(18.))
            .bg(c(t.ui.bg_window))
            .text_color(c(t.ui.text))
            .child(
                self.title_bar(state, window.is_maximized())
                    .region(|| "title-bar".into()),
            )
            .child(body)
            .child(self.status_bar(state).region(|| "status-bar".into()))
            // an algorithmic part's run that failed or stopped: how far it
            // built; under every dialog, which dims the view it is of
            .children(crate::app_script_run::view_tag(
                state,
                self.hold_view(state, cx),
            ))
            .children(seen(
                &over,
                crate::context_menu::render(&self.state, state, window),
            ))
            .children(crate::variable_list_view::render(
                &self.state,
                state,
                window,
            ))
            .children(seen(
                &over,
                crate::dock_views::layout_menu(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::dock_views::layout_reset_dialog(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::bar_custom_views::ask_dialog(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::import_panel::source_dialog(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::library_views::whose_dialog(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::dock_views::group_popover(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::component_args_view::popover(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::template_views::new_drawing_dialog(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::template_views::new_template_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_doc_views::popover(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_doc_views::commit_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_tree_view::tree_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_release_views::release_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_release_views::reject_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_admin_views::admin_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_queue_views::quit_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_browse_views::bookmark_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_pane::insert_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_release_views::obsolete_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_doc_views::delete_branch_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_merge_leave::dialog(&self.state, state),
            ))
            // the status bar's popovers: drawn in the view's corner where
            // there is a view (`docked`), here where there is none; open
            // either way, so the window keeps them
            .children(only(
                &any,
                mine && state.dock_kind().is_none(),
                crate::pdm_queue_views::popover(&self.state, state, false),
            ))
            .children(only(
                &any,
                mine && state.dock_kind().is_none(),
                crate::pdm_transfer_views::popover(&self.state, state, false),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_cloud_views::dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_cloud_delete_views::dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_here_views::dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_own_views::dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::templates_view::dialog(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::settings_view::render(&self.state, state),
            ))
            // asked from Settings: over it
            .children(only(
                &any,
                mine,
                crate::pdm_here_views::server_job_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::app_update_views::dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_ways_views::disconnect_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_ways_views::sign_out_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_ways_views::clear_cache_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_ways_views::local_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_ways_views::join_dialog(&self.state, state),
            ))
            // asked from Settings too: over it
            .children(only(
                &any,
                mine,
                crate::pdm_tab::quit_others_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_servers_views::dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::pdm_tab::moved_on_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::get_started_view::render(&self.state, state),
            ))
            .children(seen(&over, crate::palette::render(&self.state, state)))
            .children(seen(&over, crate::theme_picker::render(&self.state, state)))
            .children(only(
                &any,
                mine,
                crate::file_views::ext_delete_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::file_views::recovery_dialog(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::file_views::export_dialog(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::file_views::delete_question(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::file_views::look_delete_question(&self.state, state),
            ))
            // an engine that could not start: over what needs it
            .children(only(
                &any,
                mine,
                crate::file_views::engine_dialog(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::file_views::discard_question(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::interface_view::moved_question(&self.state, state),
            ))
            .children(seen(
                &over,
                crate::free_views::convert_question(&self.state, state),
            ))
            .children(only(
                &any,
                mine,
                crate::file_views::save_parts_dialog(&self.state, state),
            ))
            // over everything but Quit's question and the toasts
            .children(self.hold_layer(state, window, cx))
            .children(
                state
                    .held_task()
                    .is_none()
                    .then(|| {
                        crate::open_rebuild_view::layer(
                            &self.state,
                            state,
                            self.hold_view(state, cx),
                        )
                    })
                    .flatten(),
            )
            .children(seen(&over, self.stop_layer(state, cx)))
            .children(only(
                &any,
                mine,
                crate::file_views::quit_dialog(&self.state, state),
            ))
            // over Quit's question, whose Save All it may hold
            .children(only(
                &any,
                mine,
                crate::file_views::replace_question(&self.state, state),
            ))
            // the toasts in the window last used
            .children((state.windows.front == win).then(|| toasts(&self.state, state)))
            .children(status_details(state));
        state.windows.dialogs_in.set(any.get().then_some(owner));
        self.covered.set(over.get() || mine && any.get());
        // what is over the document has the keys, not a terminal in it
        let shows = state
            .panel_showing(crate::docks::PanelId::Terminal)
            .then(|| state.terminal_in(win).map(|t| t.id))
            .flatten();
        state
            .terminals
            .drawn(win, over.get() || mine && any.get(), shows);
        root
    }
}

impl Workspace {
    /// The window's body while a branch is merged into the part:
    /// the merge's columns in place of the docks, all but the one the Terminal
    /// is open in: an agent asked to merge is answered there.
    fn merging(
        &self,
        state: &AppState,
        kind: crate::docks::Kind,
        faint: f32,
        window: &Window,
        cx: &gpui::App,
    ) -> gpui::Div {
        use crate::dock_views::{DockPane, bottom_edge};
        use crate::docks::{PanelId, Side};
        let st = &self.state;
        let gap = f32::from(crate::kit::gap(6.));
        let room = window.viewport_size();
        let terminal = Side::ALL.into_iter().find(|side| {
            state.dock_shown(kind, *side)
                && state
                    .dock_open(kind, *side)
                    .is_some_and(|e| e.panels().contains(&PanelId::Terminal))
        });
        // no side docks beside it: the bottom one has the window's width
        if terminal == Some(Side::Bottom) {
            let w = (f32::from(room.width) - 2. * gap).max(120.);
            state.docks.bottom_w.set(w);
        }
        let dock = |side: Side| {
            let i = match side {
                Side::Left => 0,
                Side::Right => 1,
                Side::Bottom => 2,
            };
            let (w, h) = crate::dock_views::dock_size(state, side);
            div()
                .relative()
                .flex_none()
                .flex()
                .opacity(faint)
                .child(DockPane::element(
                    &self.dock_panes[i],
                    state,
                    kind,
                    w,
                    h,
                    cx,
                ))
        };
        let [ours, theirs] = &self.merge_views;
        let models = if state.merging().is_some_and(|m| m.drawing.is_some()) {
            (self.merge_sheets.each_ref()).map(|v| v.clone().into_any_element())
        } else {
            [ours, &self.viewport, theirs].map(|v| v.clone().into_any_element())
        };
        let under = match terminal {
            Some(Side::Bottom) => state.layout().sizes.bottom + gap,
            _ => 0.,
        };
        let merge = crate::pdm_merge_view::view(st, state, models, f32::from(room.height) - under);
        let mut body = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .gap(crate::kit::gap(6.));
        if terminal == Some(Side::Bottom) {
            body = body.flex_col();
        }
        body.children((terminal == Some(Side::Left)).then(|| dock(Side::Left)))
            .children(merge)
            .children((terminal == Some(Side::Bottom)).then(|| {
                dock(Side::Bottom).child(bottom_edge(st, state).named(|| "dock/bottom/edge".into()))
            }))
            .children((terminal == Some(Side::Right)).then(|| dock(Side::Right)))
    }

    /// The window's body as the docks lay it out: the
    /// left bar and dock, the command bar over the view with the bottom
    /// dock under it, the right dock and bar.
    fn docked(
        &self,
        mut body: gpui::Div,
        state: &AppState,
        kind: crate::docks::Kind,
        faint: f32,
        window: &Window,
        cx: &gpui::App,
    ) -> gpui::Div {
        use crate::dock_views::{DockPane, bar, bottom_edge, bottom_zone};
        use crate::docks::{Kind, Side};
        let st = &self.state;
        if state.merging().is_some() {
            return body.child(self.merging(state, kind, faint, window, cx));
        }
        let bars = state.layout().icon_bars;
        let drawing = kind == Kind::Drawing;
        if drawing {
            crate::drawing_panels::begin_panels(state);
        }
        let (sl, sr, sb) = (
            state.dock_shown(kind, Side::Left),
            state.dock_shown(kind, Side::Right),
            state.dock_shown(kind, Side::Bottom),
        );
        let lw = state.left_width();
        let rw = crate::kit::dense_f(state.settings.right_pane);
        // the bottom dock: the room between the side docks
        let gap = f32::from(crate::kit::gap(6.));
        let mut room = f32::from(window.viewport_size().width) - 2. * gap;
        if bars {
            room -= 2. * (crate::kit::dense_f(40.) + gap);
        }
        if sl {
            room -= lw + gap;
        }
        if sr {
            room -= rw + gap;
        }
        state.docks.bottom_w.set(room.max(120.));
        body = body.relative();
        if bars {
            body = body.child(div().h_full().flex().opacity(faint).child(bar(
                st,
                state,
                kind,
                Side::Left,
                false,
            )));
        }
        if sl {
            body = body.child(
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .opacity(faint)
                    .child(DockPane::element(
                        &self.dock_panes[0],
                        state,
                        kind,
                        lw,
                        0.,
                        cx,
                    ))
                    .child(pane_edge(st, state)),
            );
        }
        let view = div()
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .child(if drawing {
                self.canvas.clone().into_any_element()
            } else {
                self.viewport.clone().into_any_element()
            })
            // a read-only drawing's banner (the PDM); a part's or an
            // assembly's is among the view's own
            .children(
                drawing
                    .then(|| {
                        let banner = crate::pdm_doc_views::banner(st, state);
                        // a branch merged into it, not committed yet
                        let merged = crate::pdm_merge_view::strip(st, state);
                        crate::view_banners::stack(
                            banner.into_iter().chain(merged).collect(),
                            (0., 0.),
                        )
                    })
                    .flatten(),
            )
            // a part edited in an assembly's context
            .children(
                (!drawing)
                    .then(|| crate::in_context_view::ring(state))
                    .flatten(),
            )
            // while a drag runs, the band a drop docks it at the bottom
            .children(bottom_zone(st, state, kind));
        // the status bar's popovers, in the view's corner, in the window
        // that shows app-wide dialogs
        let view = if state
            .windows
            .dialogs_in
            .get()
            .unwrap_or(state.windows.front)
            == self.win
        {
            view.children(crate::pdm_queue_views::popover(st, state, true))
                .children(crate::pdm_transfer_views::popover(st, state, true))
        } else {
            view
        };
        let bar_row = if drawing {
            // the drawing's bar is the part's, as wide
            // as the canvas under it
            crate::command_bar::render(st, state, state.canvas_size.0 as f32).into_any_element()
        } else {
            // a review's header in place of the bar (the PDM)
            match crate::pdm_release_views::review_header(st, state) {
                Some(h) => h,
                None => crate::command_bar::render(
                    st,
                    state,
                    // the bar is as wide as the view under it
                    f32::from(self.viewport.read(cx).bounds().size.width),
                )
                .into_any_element(),
            }
        };
        let mut centre = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(crate::kit::gap(6.))
            .child(div().opacity(faint).child(bar_row))
            // customising the bar: its Commands list
            .children(crate::bar_custom_views::list(st, state))
            .child(view);
        if sb {
            let h = state.layout().sizes.bottom;
            centre = centre.child(
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .opacity(faint)
                    .child(DockPane::element(
                        &self.dock_panes[2],
                        state,
                        kind,
                        room.max(120.),
                        h,
                        cx,
                    ))
                    .child(bottom_edge(st, state).named(|| "dock/bottom/edge".into())),
            );
        }
        body = body.child(centre);
        if sr {
            body = body.child(
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .opacity(faint)
                    .child(DockPane::element(
                        &self.dock_panes[1],
                        state,
                        kind,
                        rw,
                        0.,
                        cx,
                    ))
                    .child(right_pane_edge(st, state)),
            );
        }
        if bars {
            body = body.child(div().h_full().flex().opacity(faint).child(bar(
                st,
                state,
                kind,
                Side::Right,
                false,
            )));
        } else if state.docks.drag.is_some() {
            // Icon Bars off: the bars come back while a drag runs, over
            // the docks' edges, to drop on
            body = body
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(gap))
                        .flex()
                        .child(bar(st, state, kind, Side::Left, true)),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right(px(gap))
                        .flex()
                        .child(bar(st, state, kind, Side::Right, true)),
                );
        }
        body
    }
}

/// The status bar's Details, open: the engine's own words of the failure
/// it says, in a well above its start.
fn status_details(state: &AppState) -> Option<impl IntoElement> {
    let detail = state
        .status_detail()
        .filter(|_| state.status_details_open)?;
    let t = &state.theme;
    Some(
        div()
            .absolute()
            .left(px(10.))
            .bottom(crate::kit::dense(34.))
            .max_w(px(560.))
            .p(crate::kit::dense(10.))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(crate::kit::float_shadow(t, 6., 20.))
            .child(
                div()
                    .min_w_0()
                    .px(crate::kit::dense(8.))
                    .py(crate::kit::dense(6.))
                    .rounded(crate::kit::radius(6.))
                    .bg(c(t.ui.bg_base))
                    .font_family(MONO)
                    .text_size(px(11.))
                    .line_height(px(16.))
                    .text_color(c(t.ui.text))
                    .child(detail.to_owned()),
            ),
    )
}

impl Workspace {
    /// While a long kernel task holds the app, quietly: nothing over the part. What would change it
    /// (the panes, the command bar) is drawn faint where it is and kept from the pointer by this
    /// layer, a click on it answering at once (`AppState::held_click`); the view of a part, an
    /// assembly or an extension stays live for the camera, the viewport keeping picks off it; a
    /// drawing's sheet and the start page wait whole. A pill at the bottom of the view names the
    /// task, says how long or how far, and offers Stop once it has lasted. The title bar stays
    /// clear of it: its tabs go to the other parts, which other engines build, and its own buttons
    /// ask `AppState::run`, which holds back what is this part's. Quit's question shows over it.
    fn hold_layer(
        &self,
        state: &AppState,
        window: &Window,
        cx: &gpui::App,
    ) -> Option<gpui::AnyElement> {
        let task = state.held_task()?;
        let t = &state.theme;
        let still = state.hold_still();
        let live = !state.start_page && state.drawing().is_none();
        let view = self.hold_view(state, cx);
        let size = window.viewport_size();
        // what waits takes the pointer, and answers it
        let answer = |x: Pixels, y: Pixels, w: Pixels, h: Pixels| {
            let (left, right) = (self.state.clone(), self.state.clone());
            let held = |st: Entity<AppState>| {
                move |_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut gpui::App| {
                    st.update(cx, |s, cx| {
                        s.held_click();
                        cx.notify();
                    });
                }
            };
            div()
                .absolute()
                .left(x)
                .top(y)
                .w(w.max(px(0.)))
                .h(h.max(px(0.)))
                .occlude()
                .on_mouse_down(gpui::MouseButton::Left, held(left))
                .on_mouse_down(gpui::MouseButton::Right, held(right))
        };
        let (zero, full_w, full_h) = (px(0.), size.width, size.height);
        // under the title bar, whose tabs answer
        let bar = crate::kit::dense(crate::window_shell::TITLE_BAR);
        let around: Vec<gpui::Div> = match view.filter(|_| live) {
            // around the view: above it, below it, either side
            Some(b) => {
                let (top, bottom) = (b.origin.y, b.origin.y + b.size.height);
                let (left, right) = (b.origin.x, b.origin.x + b.size.width);
                vec![
                    answer(zero, bar, full_w, top - bar),
                    answer(zero, bottom, full_w, full_h - bottom),
                    answer(zero, top, left, b.size.height),
                    answer(right, top, full_w - right, b.size.height),
                ]
            }
            None => vec![answer(zero, bar, full_w, full_h - bar)],
        };
        let place = bottom_of(view);
        let stop = state.stop_offered();
        // how far, when the task says (Update from File's bodies), else
        // how long, from `busy::TIME_AFTER`
        let meta = state
            .held_progress()
            .or_else(|| state.held_secs().map(crate::busy::seconds));
        let spinner = ic("spinner", 13., t.ui.accent);
        let spinner = if still {
            spinner.into_any_element()
        } else {
            crate::kit::spinner("hold-spinner", 13., t.ui.accent)
        };
        let pill = div()
            .id("hold-pill")
            // a click on the pill is its own, not the view's
            .occlude()
            .max_w(crate::kit::dense(640.))
            .h(crate::kit::dense(30.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(8.))
            .pl(crate::kit::dense(11.))
            .pr(crate::kit::dense(if stop { 4. } else { 14. }))
            .rounded_full()
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(crate::kit::float_shadow(t, 6., 18.))
            .child(spinner)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.5))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(c(t.ui.text_strong))
                    .child(format!("{task}…")),
            )
            .children(meta.map(|m| {
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(m)
            }))
            .children(stop.then(|| {
                crate::file_views::small_button(
                    &self.state,
                    t,
                    "hold-stop",
                    words::STOP.text(),
                    ("task.stop", Value::Null),
                )
            }));
        // a click on what waits: the pill pulses, its border lit and
        // fading back
        let pill = match state.hold_pulse {
            0 => pill.into_any_element(),
            n => {
                let (lit, rest) = (t.ui.accent, t.ui.border);
                pill.with_animation(
                    ("hold-pulse", n),
                    gpui::Animation::new(std::time::Duration::from_millis(700)),
                    move |el, k| el.border_color(c(lit.mix(rest, k))),
                )
                .into_any_element()
            }
        };
        // the part showing rebuilding under the hold says how far, unless the task says so its own way (Update
        // from File's bodies as it reads)
        let pill = match state
            .held_progress()
            .is_none()
            .then(|| crate::open_rebuild_view::held_pill(&self.state, state, task))
            .flatten()
        {
            Some(rebuilding) => rebuilding,
            None => pill,
        };
        // Stop asking what it costs takes the pill's place
        let pill = match stop_question(&self.state, state) {
            Some(q) => q.into_any_element(),
            None => pill,
        };
        Some(
            div()
                .id("hold")
                .absolute()
                .inset_0()
                .children(around)
                .child(
                    place
                        .flex()
                        .flex_col()
                        .justify_end()
                        .items_center()
                        .px(crate::kit::dense(16.))
                        .pb(crate::kit::dense(16.))
                        .child(pill),
                )
                .into_any_element(),
        )
    }
}

impl Workspace {
    /// The view the hold's pill sits at the bottom of: the part's, a
    /// drawing's sheet, or none (the start page: the window).
    fn hold_view(&self, state: &AppState, cx: &gpui::App) -> Option<gpui::Bounds<Pixels>> {
        if state.start_page {
            None
        } else if state.drawing().is_some() {
            Some(self.canvas.read(cx).bounds())
        } else {
            Some(self.viewport.read(cx).bounds())
        }
        .filter(|b| b.size.width > px(0.) && b.size.height > px(0.))
    }

    /// Stop asking what it costs while nothing holds the app (a tool's
    /// preview's Stop): where the hold's pill would be.
    fn stop_layer(&self, state: &AppState, cx: &gpui::App) -> Option<gpui::AnyElement> {
        if state.held_task().is_some() {
            return None;
        }
        let q = stop_question(&self.state, state)?;
        Some(
            bottom_of(self.hold_view(state, cx))
                .flex()
                .flex_col()
                .justify_end()
                .items_center()
                .px(crate::kit::dense(16.))
                .pb(crate::kit::dense(16.))
                .child(q)
                .into_any_element(),
        )
    }
}

/// The bottom of `view` (the part's, a drawing's sheet), else of the
/// window (the start page): where the hold's pill goes.
fn bottom_of(view: Option<gpui::Bounds<Pixels>>) -> gpui::Div {
    match view {
        Some(b) => div()
            .absolute()
            .left(b.origin.x)
            .top(b.origin.y)
            .w(b.size.width)
            .h(b.size.height),
        None => div()
            .absolute()
            .top(crate::kit::dense(42.))
            .left_0()
            .right_0()
            .bottom(crate::kit::dense(30.)),
    }
}

/// The hold's Stop asking first: the engine starts again
/// and every part opens as last saved or autosaved, so what that loses is
/// said, with Keep Waiting (Esc) and Stop (Enter), in the pill's place.
fn stop_question(state: &Entity<AppState>, s: &AppState) -> Option<gpui::Stateful<gpui::Div>> {
    let q = s.stop_question.as_ref()?;
    let t = &s.theme;
    Some(
        div()
            .id("stop-question")
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .max_w(crate::kit::dense(620.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(12.))
            .py(crate::kit::dense(10.))
            .pl(crate::kit::dense(14.))
            .pr(crate::kit::dense(10.))
            .rounded(crate::kit::radius(12.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(crate::kit::float_shadow(t, 6., 18.))
            .child(ic("alert", 15., t.ui.warning))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(crate::kit::dense(2.))
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(crate::recovery::StopQuestion::TITLE.text()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(c(t.ui.text_muted))
                            .child(s.stop_sentence(q)),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(8.))
                    .child(crate::file_views::button(
                        state,
                        t,
                        "stop-wait".into(),
                        words::KEEP_WAITING.text(),
                        Some(words::ESC.text()),
                        false,
                        ("task.stop", serde_json::json!({ "answer": "wait" })),
                    ))
                    .child(crate::file_views::button(
                        state,
                        t,
                        "stop-confirm".into(),
                        words::STOP.text(),
                        Some("↵"),
                        true,
                        ("task.stop", serde_json::json!({ "answer": "stop" })),
                    )),
            ),
    )
}

/// A document tab in the title bar: icon, name, unsaved dot, close.
#[allow(clippy::too_many_arguments)]
/// What the harness calls tab `key` (`targets`): `tab/` and its label.
fn tab_name(state: &AppState, key: crate::windows::TabKey) -> String {
    use crate::windows::TabKey;
    let label = match key {
        TabKey::Part(id) => state.documents.iter().find(|d| d.id == id).map(|d| {
            state
                .pdm_review_label(d.id)
                .unwrap_or_else(|| d.state.label.clone())
        }),
        TabKey::Drawing(id) => state
            .drawings
            .iter()
            .find(|d| d.id == id)
            .map(|e| e.label().to_owned()),
        TabKey::Ext(session) => state
            .extensions
            .tabs
            .iter()
            .find(|x| x.session == session)
            .map(|e| e.label(&state.extensions.host)),
        TabKey::Pdm => Some(pdm!().into()),
        TabKey::Org => Some(
            state
                .pdm
                .org_name()
                .map(str::to_owned)
                .unwrap_or_else(|| words::ORGANISATION.text().into()),
        ),
        TabKey::Library => Some(words::LIBRARY.text().into()),
    };
    format!("tab/{}", label.unwrap_or_default())
}

/// A part rebuilding as it opened, on its tab: a spinner and how far.
fn open_rebuild_tab_mark(
    state: &AppState,
    d: &crate::app_state::OpenDocument,
) -> Option<gpui::AnyElement> {
    let r = d.rebuild.as_ref().filter(|r| r.running() && r.shown)?;
    let t = &state.theme;
    let spinner = if state.hold_still() {
        ic("spinner", 12., t.ui.accent).into_any_element()
    } else {
        crate::kit::spinner(("tab-rebuilding", d.id.0 as usize), 12., t.ui.accent)
    };
    Some(
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(5.))
            .child(spinner)
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(c(t.ui.text_muted))
                    .child(r.count_line()),
            )
            .into_any_element(),
    )
}

fn doc_tab(
    state: &Entity<AppState>,
    t: &cad_theme::Theme,
    id: (&'static str, usize),
    icon: &str,
    label: String,
    extra: Option<gpui::AnyElement>,
    active: bool,
    dirty: bool,
    // its save running, and whether its spinner holds still for a capture
    (saving, still): (bool, bool),
    close: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    show: Value,
) -> gpui::Stateful<gpui::Div> {
    let theme = t.clone();
    let close_id = (
        match id.0 {
            "doc-tab" => "doc-close",
            "ext-tab" => "ext-close",
            "pdm-tab" => "pdm-close",
            "org-tab" => "org-close",
            "library-tab" => "library-close",
            "start-tab" => "start-close",
            _ => "drawing-close",
        },
        id.1,
    );
    // an icon of the app's by name, or an asset path (an extension's)
    let tab_icon = |color| {
        if icon.contains('/') {
            div().size(crate::kit::icon_px(14.)).flex_none().child(
                gpui::svg()
                    .path(gpui::SharedString::from(icon.to_owned()))
                    .size_full()
                    .text_color(c(color)),
            )
        } else {
            ic(icon, 14., color)
        }
    };
    let close_name = format!("tab/{label}/close");
    let mut tab = div()
        .id(id)
        // a tab's press is its own (dragged, it leaves the strip), never
        // the window's to move
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .flex_none()
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .h(crate::kit::dense(28.))
        .pl(crate::kit::dense(12.))
        .pr(crate::kit::dense(10.))
        .rounded(crate::kit::radius(7.))
        .text_size(px(13.))
        .text_color(c(if active {
            t.ui.text_strong
        } else {
            t.ui.text_muted
        }))
        .child(tab_icon(if active {
            t.ui.text_strong
        } else {
            t.ui.text_muted
        }))
        .child(label)
        .children(extra)
        // the dot turns while its save runs: nothing
        // holds the app for it
        .child(match saving {
            true => crate::kit::spinner_or_still(
                gpui::SharedString::from(format!("{}-saving-{}", id.0, id.1)),
                9.,
                t.ui.text_muted,
                still,
            ),
            false => div()
                .size(crate::kit::dense(7.))
                .rounded_full()
                .bg(c(t.ui.text_muted))
                .opacity(if dirty { 1.0 } else { 0.0 })
                .into_any_element(),
        })
        .child(
            div()
                .id(close_id)
                .size(crate::kit::dense(18.))
                .ml(px(-4.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(4.))
                .opacity(if active { 1.0 } else { 0.6 })
                .hover(|s| s.bg(c(t.ui.bg_hover)).opacity(1.0))
                .child(ic("x", 12., t.ui.text_muted))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(close)
                // ⌘W closes the tab showing, of any kind
                .tooltip({
                    let state = state.clone();
                    move |_, cx| {
                        let keys = state.read(cx).key_label("file.close");
                        Tooltip::view(words::CLOSE.text(), keys, &theme, cx)
                    }
                })
                .named(|| close_name),
        )
        .on_click(command(state, "window.show_tab", show));
    if active {
        tab = tab.bg(c(t.ui.bg_surface));
    } else {
        tab = tab.hover(|s| s.bg(c(t.ui.bg_hover)));
    }
    tab
}

/// The left pane's right edge: drag to resize (parts, drawings and the
/// PDM tab's sidebar share the width), double-click for the default.
/// It straddles the gap to the view.
pub(crate) fn pane_edge(state_entity: &Entity<AppState>, state: &AppState) -> impl IntoElement {
    let t = &state.theme;
    let on = state.pane_drag.is_some();
    let down = state_entity.clone();
    div()
        .id("left-pane-edge")
        .absolute()
        .top_0()
        .bottom_0()
        .right(px(-6.))
        .w(crate::kit::dense(6.))
        .flex()
        .justify_center()
        .cursor(CursorStyle::ResizeLeftRight)
        .group("pane-edge")
        .child(
            div()
                .w(crate::kit::dense(2.))
                .h_full()
                .rounded_full()
                .bg(c(if on {
                    t.ui.accent
                } else {
                    cad_theme::Rgba::default()
                }))
                .group_hover("pane-edge", |s| s.bg(c(t.ui.border_strong))),
        )
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            down.update(cx, |s, cx| {
                if ev.click_count >= 2 {
                    let w = s.left_default();
                    s.run(
                        "window.left_pane_width",
                        serde_json::json!({ "width": w, "done": true }),
                    );
                } else {
                    s.pane_drag = Some((f32::from(ev.position.x), s.left_width()));
                }
                cx.notify();
            })
        })
        .named(|| "edge/left".into())
}

/// The right pane's left edge: drag to resize (the properties pane and
/// the PDM's share the width), double-click for the default. It
/// straddles the gap to the view, as the left pane's does.
fn right_pane_edge(state_entity: &Entity<AppState>, state: &AppState) -> impl IntoElement {
    side_pane_edge(state_entity, state, false).named(|| "edge/right".into())
}

/// An extension's report pane's left edge, as the right pane's: its own width, kept in Settings.
fn report_pane_edge(state_entity: &Entity<AppState>, state: &AppState) -> impl IntoElement {
    side_pane_edge(state_entity, state, true).named(|| "edge/report".into())
}

/// A pane's left edge on the window's right: the right pane's, or the
/// report pane's (`report`).
fn side_pane_edge(
    state_entity: &Entity<AppState>,
    state: &AppState,
    report: bool,
) -> impl IntoElement {
    let t = &state.theme;
    let on = if report {
        state.report_drag.is_some()
    } else {
        state.right_drag.is_some()
    };
    let down = state_entity.clone();
    let (id, cmd, default) = if report {
        (
            "report-pane-edge",
            "window.report_pane_width",
            crate::settings::REPORT_PANE.1,
        )
    } else {
        (
            "right-pane-edge",
            "window.right_pane_width",
            crate::settings::RIGHT_PANE.1,
        )
    };
    div()
        .id(id)
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(-6.))
        .w(crate::kit::dense(6.))
        .flex()
        .justify_center()
        .cursor(CursorStyle::ResizeLeftRight)
        .group(id)
        .child(
            div()
                .w(crate::kit::dense(2.))
                .h_full()
                .rounded_full()
                .bg(c(if on {
                    t.ui.accent
                } else {
                    cad_theme::Rgba::default()
                }))
                .group_hover(id, |s| s.bg(c(t.ui.border_strong))),
        )
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            down.update(cx, |s, cx| {
                if ev.click_count >= 2 {
                    s.run(cmd, serde_json::json!({ "width": default, "done": true }));
                } else if report {
                    s.report_drag = Some((f32::from(ev.position.x), s.settings.report_pane));
                } else {
                    s.right_drag = Some((f32::from(ev.position.x), s.settings.right_pane));
                }
                cx.notify();
            })
        })
}

/// The title bar moves its window, as a Mac's does: left
/// to AppKit, every press in it moved the window, a tab's too, so a tab
/// could never be dragged out (`window_shell::options` takes the drag
/// from AppKit). A press nothing in front takes (a tab, a button) moves
/// the window once the pointer moves; a double-click does what the Mac's
/// settings say (zoom, minimise or nothing).
fn moves_window(
    bar: gpui::Stateful<gpui::Div>,
    press: &std::rc::Rc<std::cell::Cell<bool>>,
) -> gpui::Stateful<gpui::Div> {
    let (down, up, moved) = (press.clone(), press.clone(), press.clone());
    bar.on_mouse_down(gpui::MouseButton::Left, move |ev, window, _| {
        title_pressed(&down, ev, window);
    })
    .on_mouse_up(gpui::MouseButton::Left, move |_, _, _| up.set(false))
    .on_mouse_move(move |ev, window, _| {
        if moved.get() && ev.dragging() {
            moved.set(false);
            window.start_window_move();
        }
    })
}

fn title_pressed(press: &std::cell::Cell<bool>, ev: &gpui::MouseDownEvent, window: &mut Window) {
    let twice = ev.click_count == 2;
    press.set(!twice);
    if !twice {
        return;
    }
    // Windows has no such setting: a double-click maximises or restores, as its
    // own title bars do
    if cfg!(target_os = "windows") {
        window.zoom_window();
    } else {
        window.titlebar_double_click();
    }
}

/// [`moves_window`] while a dialog is open: what dims the
/// window lies over the title bar too and takes its presses, so the window
/// could not be moved off what the question was about. Heard before what is
/// over it, which has the press as well.
fn moves_when_covered(
    press: &std::rc::Rc<std::cell::Cell<bool>>,
    covered: &std::rc::Rc<std::cell::Cell<bool>>,
) -> impl IntoElement {
    let (press, covered) = (press.clone(), covered.clone());
    gpui::canvas(
        |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
        move |bounds, bar, window, _| {
            let (down, up) = (press.clone(), press.clone());
            let over = covered.clone();
            window.on_mouse_event(move |ev: &gpui::MouseDownEvent, phase, window, _| {
                if phase.capture()
                    && ev.button == gpui::MouseButton::Left
                    && over.get()
                    && bounds.contains(&ev.position)
                    // one that reaches the bar is the bar's
                    && !bar.is_hovered(window)
                {
                    title_pressed(&down, ev, window);
                }
            });
            window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, window, _| {
                if phase.capture() && covered.get() && ev.dragging() && press.replace(false) {
                    log::debug!("the window moves with a dialog open");
                    window.start_window_move();
                }
            });
            window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, _, _| {
                if phase.capture() {
                    up.set(false);
                }
            });
        },
    )
    .absolute()
    .size_full()
}

/// Windows' Minimise, Maximise (Restore once maximised) and Close, at the
/// right of the title bar: the app draws its title bar, which hides Windows'
/// own (`window_shell::options`), where the Mac draws its traffic lights in
/// it. Each is marked as the caption button it is (`WindowControlArea`), so
/// Windows answers it as its own: the click, Maximise's snap layouts under
/// the pointer, Close as Alt+F4 asks it (the window's `should_close`, which
/// asks about what is unsaved). Each button takes the bar's whole height,
/// Close the corner, its look a rounded pill inside as the bar's other
/// buttons have; Close's lights in the theme's red.
fn window_controls(t: &cad_theme::Theme, maximized: bool) -> impl IntoElement {
    use gpui::WindowControlArea as Area;
    let button = |id: &'static str, area: Area, icon: &'static str, title: &'static str| {
        let close = area == Area::Close;
        let group = gpui::SharedString::from(format!("window-control-{id}"));
        let (hover_bg, hover_fg) = if close {
            (t.ui.error, t.ui.bg_window)
        } else {
            (t.ui.bg_hover, t.ui.text)
        };
        let theme = t.clone();
        let el = div()
            .id(id)
            .group(group.clone())
            .h_full()
            .w(crate::kit::dense(if close { 46. } else { 42. }))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .window_control_area(area)
            .child(
                div()
                    .w(crate::kit::dense(34.))
                    .h(crate::kit::dense(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(crate::kit::radius(7.))
                    .group_hover(group.clone(), move |s| s.bg(c(hover_bg)))
                    .child(
                        crate::kit::ic_svg(icon, 16., t.ui.text_muted)
                            .group_hover(group, move |s| s.text_color(c(hover_fg))),
                    ),
            );
        // Maximise's pointer brings Windows' snap layouts, not a tooltip
        let el = if area == Area::Max {
            el
        } else {
            el.tooltip(move |_, cx| Tooltip::view(title, None, &theme, cx))
        };
        el.named(move || format!("title/{id}"))
    };
    let (max_icon, max_title) = if maximized {
        ("window-restore", words::RESTORE.text())
    } else {
        ("window-maximize", words::MAXIMISE.text())
    };
    div()
        .h_full()
        .flex()
        .flex_none()
        .items_center()
        .ml(crate::kit::dense(4.))
        .child(button(
            "window-minimise",
            Area::Min,
            "window-minimize",
            words::MINIMISE.text(),
        ))
        .child(button("window-maximise", Area::Max, max_icon, max_title))
        .child(button(
            "window-close",
            Area::Close,
            "window-close",
            words::CLOSE.text(),
        ))
}

/// Where a tab dragged over this strip would go in.
fn drop_mark(t: &cad_theme::Theme) -> impl IntoElement {
    div()
        .flex_none()
        .w(px(3.))
        .h(crate::kit::dense(24.))
        .mx(px(-1.))
        .rounded_full()
        .bg(c(t.ui.accent))
}

/// A layer of the window's, noting that there is one.
fn seen<T>(over: &std::cell::Cell<bool>, layer: Option<T>) -> Option<T> {
    if layer.is_some() {
        over.set(true);
    }
    layer
}

/// An app-wide dialog, shown only in `mine`'s window; `any` notes one is
/// open.
fn only<E>(any: &std::cell::Cell<bool>, mine: bool, e: Option<E>) -> Option<E> {
    if e.is_some() {
        any.set(true);
    }
    e.filter(|_| mine)
}
