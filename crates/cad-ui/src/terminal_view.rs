//! The Terminal panel: a tab for each of the document's
//! terminals, a + for another, the agents found, and the terminal showing,
//! drawn in the theme's colours. A view of its own, woken by its shell's
//! output alone, so what a program writes draws this and not the panes.
//!
//! Text is the app's fixed-width font on a grid of cells. Boxes and blocks
//! (what full-screen programs draw their frames with) are drawn as shapes,
//! so they meet from line to line whatever the font has.

use crate::app_state::AppState;
use crate::assets::MONO;
use crate::kit::{TextFit, Tooltip, c, command, ic};
use crate::targets::Named as _;
use crate::terminals::{Mark, Terminal, palette};
use crate::windows::WinId;
use cad_core::ids::DocId;
use cad_terminal::keys::{Act, Held, Mouse};
use cad_terminal::screen::Underline;
use cad_terminal::session::Select;
use cad_terminal::{Colour, CursorShape, Screen, Size, Style};
use cad_theme::{Rgba, Theme};
use cad_words::ui::terminal_view as words;
use gpui::{
    App, Bounds, ContentMask, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, PathBuilder, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, div, fill, point,
    prelude::FluentBuilder as _, px, size,
};
use serde_json::json;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// The text's size, and a line's height in it.
const TEXT: f32 = 12.5;
const LINE: f32 = 1.35;
/// Round the text.
const PAD: f32 = 8.;
/// How often output redraws it at most.
const FRAME: Duration = Duration::from_millis(16);
/// The dock narrower than this shows the agents as icons alone.
const NARROW: f32 = 280.;

/// What of the app's it is drawn from: the panes' state, the document, the
/// terminal asked about, whether it is typed in, the marks.
type Key = (
    u64,
    Option<DocId>,
    Option<u64>,
    bool,
    Vec<(u64, Option<Mark>)>,
);

pub struct TerminalView {
    state: Entity<AppState>,
    win: WinId,
    /// Where the text was drawn, and a cell's size.
    grid: Rc<Cell<Grid>>,
    /// The left button went down in the text: selecting, or a program's.
    drag: Rc<Cell<Option<Drag>>>,
    /// What the wheel has turned that is not a whole line yet.
    wheel: f32,
    width: Rc<Cell<f32>>,
    /// What it was last drawn from of the app's: moving the camera draws
    /// it no more.
    key: Key,
    _wake: Option<gpui::Task<()>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Grid {
    bounds: Bounds<Pixels>,
    cell: (f32, f32),
}

impl Grid {
    /// The cell a place is in, and whether in its right half.
    fn at(&self, p: Point<Pixels>, size: Size) -> ((usize, usize), bool) {
        let x = f32::from(p.x - self.bounds.origin.x).max(0.);
        let y = f32::from(p.y - self.bounds.origin.y).max(0.);
        let (w, h) = (self.cell.0.max(1.), self.cell.1.max(1.));
        let col = (x / w) as usize;
        let last = usize::from(size.cols).saturating_sub(1);
        let row = ((y / h) as usize).min(usize::from(size.rows).saturating_sub(1));
        ((col.min(last), row), col > last || (x / w).fract() > 0.5)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Select,
    /// A program reads the mouse.
    Program,
}

/// What a mark is drawn as: its shape says it, and its colour.
fn mark_icon(s: &AppState, mark: Mark, size: f32) -> gpui::Div {
    let u = &s.theme.ui;
    let (icon, color) = match mark {
        Mark::Open => ("dock-terminal", u.text_muted),
        Mark::Running => ("dock-terminal", u.accent),
        Mark::Finished => ("check-circle", u.success),
        Mark::Failed => ("error-circle", u.error),
        Mark::Asking => ("bell", u.warning),
    };
    ic(icon, size, color)
}

/// What a document's tab has after its name: what it had, and a mark while
/// a program runs in its terminals, which run on
/// behind another document's: that an agent works, has finished, or needs
/// an answer. It holds still: a spinner's would draw the window at every
/// frame while an agent works.
pub fn tab_mark(
    s: &AppState,
    doc: DocId,
    extra: Option<gpui::AnyElement>,
) -> Option<gpui::AnyElement> {
    let Some((mark, says)) = s.terminal_mark(doc) else {
        return extra;
    };
    let t = s.theme.clone();
    let mark = div()
        .id(SharedString::from(format!("tab-terminal-{}", doc.0)))
        .flex_none()
        .child(mark_icon(s, mark, 13.))
        .tooltip(move |_, cx| Tooltip::view(says.clone(), None, &t, cx))
        .named(move || format!("terminal/mark/{}", doc.0));
    Some(
        div()
            .flex()
            .items_center()
            .gap(crate::kit::dense(6.))
            .children(extra)
            .child(mark)
            .into_any_element(),
    )
}

impl TerminalView {
    pub fn new(state: Entity<AppState>, win: WinId, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, move |this, s, cx| {
            let s = s.read(cx);
            let key = (
                s.pane_gen,
                s.terminals_of(win),
                s.terminals.closing,
                s.terminal_typed_in(),
                s.terminals.marks(),
            );
            if this.key != key {
                this.key = key;
                cx.notify();
            }
        })
        .detach();
        let mut this = TerminalView {
            state: state.clone(),
            win,
            grid: Rc::default(),
            drag: Rc::default(),
            wheel: 0.,
            width: Rc::new(Cell::new(0.)),
            key: Default::default(),
            _wake: None,
        };
        // the first view hears every terminal, and tells each window's
        let rx = state.update(cx, |s, _| s.terminals.take_wake());
        if let Some(mut rx) = rx {
            let state = state.downgrade();
            this._wake = Some(cx.spawn(async move |_, cx| {
                use futures::StreamExt as _;
                while rx.next().await.is_some() {
                    // what else came by now goes in one draw
                    while matches!(rx.try_recv(), Ok(())) {}
                    let told = state.update(cx, |s, cx| {
                        if s.terminals_tick() {
                            cx.notify();
                        }
                        let views: Vec<_> = s.terminals.views.values().cloned().collect();
                        for v in views {
                            v.update(cx, |_, cx| cx.notify());
                        }
                    });
                    if told.is_err() {
                        return;
                    }
                    cx.background_executor().timer(FRAME).await;
                }
            }));
        }
        this
    }

    fn held(m: &gpui::Modifiers) -> Held {
        Held {
            shift: m.shift,
            alt: m.alt,
            ctrl: m.control,
        }
    }

    fn down(&mut self, button: Mouse, ev: &gpui::MouseDownEvent, cx: &mut Context<Self>) {
        let (grid, win) = (self.grid.get(), self.win);
        let drag = self.drag.clone();
        self.state.update(cx, |s, cx| {
            s.terminals.focused = s.terminals_of(win).map(|d| (win, d));
            let Some(t) = s.terminal_in(win) else {
                return;
            };
            let (cell, right) = grid.at(ev.position, t.session.size());
            let held = Self::held(&ev.modifiers);
            // Shift and a press selects in a program that reads the mouse
            if t.session.reads_mouse() && !held.shift {
                t.session.mouse(button, Act::Press, cell, held);
                drag.set((button == Mouse::Left).then_some(Drag::Program));
            } else if button == Mouse::Left {
                let what = match ev.click_count {
                    2 => Select::Word,
                    n if n >= 3 => Select::Line,
                    _ => Select::Text,
                };
                if held.shift && ev.click_count == 1 && t.session.selected().is_some() {
                    t.session.select_to(cell, right);
                } else {
                    t.session.select(what, cell, right);
                }
                drag.set(Some(Drag::Select));
            }
            cx.notify();
        });
        cx.notify();
    }

    fn scrolled(&mut self, ev: &gpui::ScrollWheelEvent, cx: &mut Context<Self>) {
        let grid = self.grid.get();
        let h = grid.cell.1.max(1.);
        let turned = match ev.delta {
            gpui::ScrollDelta::Lines(l) => l.y,
            gpui::ScrollDelta::Pixels(p) => f32::from(p.y) / h,
        };
        self.wheel += turned;
        let lines = self.wheel.trunc();
        self.wheel -= lines;
        if lines == 0. {
            return;
        }
        let win = self.win;
        let held = Self::held(&ev.modifiers);
        self.state.update(cx, |s, _| {
            if let Some(t) = s.terminal_in(win) {
                let (cell, _) = grid.at(ev.position, t.session.size());
                t.session.scroll(lines as i32, cell, held);
            }
        });
    }

    /// The tabs, the + and the agents, over the terminal.
    fn bar(&self, s: &AppState) -> impl IntoElement {
        let t = &s.theme;
        let st = &self.state;
        let doc = s.terminals_of(self.win);
        let showing = s.terminal_in(self.win).map(|t| t.id);
        let mut tabs = div()
            .id("terminal-tabs")
            .min_w_0()
            .flex()
            .items_center()
            .gap(crate::kit::dense(4.))
            .overflow_x_scroll();
        for x in doc.iter().flat_map(|d| s.terminals.of(*d)) {
            tabs = tabs.child(self.tab(s, x, showing == Some(x.id)));
        }
        let button = |id: &'static str, icon: &'static str, label: Option<&'static str>| {
            div()
                .id(id)
                .flex_none()
                .h(crate::kit::dense(22.))
                .px(crate::kit::dense(if label.is_some() { 7. } else { 4. }))
                .flex()
                .items_center()
                .gap(crate::kit::dense(5.))
                .rounded(crate::kit::radius(6.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .hover(|h| h.bg(c(t.ui.bg_hover)).text_color(c(t.ui.text)))
                .child(ic(icon, 13., t.ui.text_muted))
                // the button is as wide as its label: nothing round it is fixed
                .children(label.map(|l| div().grows_to_text().child(l)))
        };
        let tip = |title: &'static str, key: Option<String>| {
            let theme = t.clone();
            move |_: &mut Window, cx: &mut App| Tooltip::view(title, key.clone(), &theme, cx)
        };
        let narrow = self.width.get() < NARROW;
        let agents = s.terminals.agents.clone().unwrap_or_default();
        div()
            .flex_none()
            .h(crate::kit::dense(30.))
            .px(crate::kit::dense(6.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(4.))
            .child(tabs)
            .child(
                button("terminal-new", "plus", None)
                    .on_click(command(st, "terminal.new", json!({})))
                    .tooltip(tip(words::NEW_TERMINAL.text(), s.key_label("terminal.new")))
                    .named(|| "terminal/new".into()),
            )
            .child(div().flex_1())
            .children(agents.into_iter().map(|a| {
                let theme = t.clone();
                let title = words::open_name(&a.name).to_string();
                let waits = s.agents_wait();
                let off = waits.is_some();
                let why = waits
                    .unwrap_or_else(|| words::STARTS_IN_THIS_DOCUMENTS_FOLDER_IT.text().to_owned());
                button(a.id, "agent", (!narrow).then_some(a.name))
                    .when(off, |d| d.opacity(0.4))
                    .when(!off, |d| {
                        d.on_click(command(st, "terminal.agent", json!({ "agent": a.id })))
                    })
                    .tooltip(move |_, cx| {
                        Tooltip::why(title.clone(), None, Some(why.clone()), &theme, cx)
                    })
                    .named(move || format!("terminal/agent/{}", a.id))
            }))
    }

    fn tab(&self, s: &AppState, x: &Terminal, on: bool) -> impl IntoElement + use<> {
        let t = &s.theme;
        let id = x.id;
        let group = SharedString::from(format!("terminal-tab-{id}"));
        let theme = t.clone();
        let tip = t.clone();
        let label = x.label();
        let folder = x.folder.as_ref().map(|f| f.display().to_string());
        div()
            .id(("terminal-tab", id as usize))
            .group(group.clone())
            .flex_none()
            .max_w(px(220.))
            .h(crate::kit::dense(22.))
            .pl(crate::kit::dense(8.))
            .pr(crate::kit::dense(4.))
            .flex()
            .items_center()
            .gap(crate::kit::dense(4.))
            .rounded(crate::kit::radius(6.))
            .text_size(px(11.5))
            .when(on, |d| d.bg(c(t.ui.bg_selected)))
            .when(!on, |d| d.hover(|h| h.bg(c(t.ui.bg_hover))))
            .text_color(c(if on { t.ui.text } else { t.ui.text_muted }))
            .on_click(command(&self.state, "terminal.select", json!({ "id": id })))
            .tooltip(move |_, cx| Tooltip::why(label.clone(), None, folder.clone(), &tip, cx))
            .children(
                x.mark()
                    .filter(|(m, _)| m.calls())
                    .map(|(m, _)| mark_icon(s, m, 11.)),
            )
            .child(div().min_w_0().truncate().child(x.label()))
            .child(
                div()
                    .id(("terminal-close", id as usize))
                    .flex_none()
                    .size(crate::kit::dense(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(crate::kit::radius(4.))
                    .when(!on, |d| {
                        d.invisible().group_hover(group, gpui::Styled::visible)
                    })
                    .hover(|h| h.bg(c(t.ui.bg_hover)))
                    .child(ic("x", 10., t.ui.text_muted))
                    .tooltip(move |_, cx| {
                        Tooltip::view(words::CLOSE_TERMINAL.text(), None, &theme, cx)
                    })
                    .on_click({
                        let st = self.state.clone();
                        move |_, _, cx| {
                            cx.stop_propagation();
                            st.update(cx, |s, cx| {
                                s.run("terminal.close", json!({ "id": id }));
                                cx.notify();
                            });
                        }
                    })
                    .named(move || format!("terminal/close/{id}")),
            )
            .named(move || format!("terminal/tab/{id}"))
    }

    /// A line over the terminal: what is asked, or that its shell ended.
    fn note(&self, s: &AppState) -> Option<gpui::Div> {
        let t = &s.theme;
        let st = &self.state;
        let line = |text: String| {
            div()
                .flex_none()
                .mx(crate::kit::dense(8.))
                .mb(crate::kit::dense(4.))
                .px(crate::kit::dense(8.))
                .py(crate::kit::dense(4.))
                .flex()
                .items_center()
                .gap(crate::kit::dense(6.))
                .rounded(crate::kit::radius(6.))
                .bg(c(t.ui.warning_bg))
                .text_size(px(12.))
                .child(div().flex_1().min_w_0().truncate().child(text))
        };
        let button = |id: &'static str, label: &'static str, cmd: &'static str, args| {
            div()
                .id(id)
                .flex_none()
                .h(crate::kit::dense(22.))
                .px(crate::kit::dense(8.))
                .flex()
                .items_center()
                .rounded(crate::kit::radius(5.))
                .border_1()
                .border_color(c(t.ui.border_strong))
                .text_size(px(11.5))
                .hover(|h| h.bg(c(t.ui.bg_hover)))
                .child(label)
                .on_click(command(st, cmd, args))
                .named(move || id.to_owned())
        };
        if let Some((win, why)) = &s.terminals.refused
            && *win == self.win
        {
            return Some(line(why.render().into_owned()).child(button(
                "terminal-dismiss",
                words::DISMISS.text(),
                "terminal.dismiss",
                json!({}),
            )));
        }
        let x = s.terminal_in(self.win)?;
        if s.terminals.closing == Some(x.id) {
            let what = x.running().unwrap_or_else(|| x.name.clone());
            return Some(
                line(words::what_is_running_close_it(&what).to_string())
                    .child(button(
                        "terminal-keep",
                        words::KEEP_OPEN.text(),
                        "terminal.dismiss",
                        json!({}),
                    ))
                    .child(button(
                        "terminal-close-anyway",
                        words::CLOSE.text(),
                        "terminal.close",
                        json!({ "id": x.id, "anyway": true }),
                    )),
            );
        }
        x.ended.then(|| {
            line(words::THE_SHELL_ENDED_AS_SOON_AS.text().into())
                .child(button(
                    "terminal-again",
                    words::NEW_TERMINAL.text(),
                    "terminal.new",
                    json!({}),
                ))
                .child(button(
                    "terminal-close-ended",
                    words::CLOSE.text(),
                    "terminal.close",
                    json!({ "id": x.id }),
                ))
        })
    }

    /// What shows with no terminal: how to open one.
    fn empty(&self, s: &AppState) -> impl IntoElement {
        let t = &s.theme;
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.))
            .text_color(c(t.ui.text_faint))
            .child(if s.looking_for_agents() {
                words::LOOKING_FOR_AGENTS_ON_THIS_COMPUTER.text()
            } else {
                words::NO_TERMINAL_IS_OPEN.text()
            })
    }
}

impl Render for TerminalView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        // one to start with, the panel showing with none
        if let Some(doc) = s.terminals_of(self.win)
            && s.terminals.of(doc).next().is_none()
            && !s.terminals.left_empty(doc)
        {
            let (state, win) = (self.state.clone(), self.win);
            cx.defer(move |cx| {
                state.update(cx, |s, cx| {
                    s.enter_window(win);
                    s.ensure_terminal();
                    cx.notify();
                });
            });
        }
        let s = self.state.read(cx);
        let has = s.terminal_in(self.win).is_some();
        let (grid, width, drag) = (self.grid.clone(), self.width.clone(), self.drag.clone());
        let (state, win) = (self.state.clone(), self.win);
        let body = canvas(
            {
                let (state, grid) = (state.clone(), grid.clone());
                move |bounds, window, cx| {
                    lay_out(&state, win, bounds, &grid, window, cx);
                }
            },
            move |bounds, (), window, cx| {
                paint(&state, win, bounds, &grid, &drag, window, cx);
            },
        )
        .size_full();
        let body = div()
            .id("terminal-body")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .cursor_text()
            .child(body)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    this.down(Mouse::Left, ev, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    this.down(Mouse::Middle, ev, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    this.down(Mouse::Right, ev, cx);
                }),
            )
            .on_scroll_wheel(cx.listener(|this, ev, _, cx| this.scrolled(ev, cx)))
            .named(|| "terminal/text".into());
        div()
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                canvas(
                    move |b, _, _| width.set(f32::from(b.size.width)),
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(self.bar(s))
            .children(self.note(s))
            .map(|d| {
                if has {
                    d.child(body)
                } else {
                    d.child(self.empty(s))
                }
            })
    }
}

fn mono(bold: bool, italic: bool) -> gpui::Font {
    let mut f = gpui::font(MONO);
    // fonts by the names the system knows them by, in every language
    f.fallbacks = Some(gpui::FontFallbacks::from_fonts(vec![
        "Menlo".into(),
        "Apple Symbols".into(),
        "Apple Color Emoji".into(),
        "Segoe UI Symbol".into(),
        "DejaVu Sans Mono".into(),
        "Noto Color Emoji".into(),
    ]));
    if bold {
        f.weight = FontWeight::BOLD;
    }
    if italic {
        f.style = gpui::FontStyle::Italic;
    }
    f
}

/// Sizes the terminal to the room it has.
fn lay_out(
    state: &Entity<AppState>,
    win: WinId,
    bounds: Bounds<Pixels>,
    grid: &Cell<Grid>,
    window: &mut Window,
    cx: &mut App,
) {
    let id = window.text_system().resolve_font(&mono(false, false));
    let w = window
        .text_system()
        .advance(id, px(TEXT), '0')
        .map_or(TEXT * 0.6, |s| f32::from(s.width));
    let h = (TEXT * LINE).round();
    let inner = Bounds {
        origin: point(bounds.origin.x + px(PAD), bounds.origin.y + px(2.)),
        size: size(
            (bounds.size.width - px(PAD * 2.)).max(px(0.)),
            (bounds.size.height - px(6.)).max(px(0.)),
        ),
    };
    grid.set(Grid {
        bounds: inner,
        cell: (w, h),
    });
    let wanted = Size {
        cols: (f32::from(inner.size.width) / w).floor().clamp(2., 1000.) as u16,
        rows: (f32::from(inner.size.height) / h).floor().clamp(1., 1000.) as u16,
        cell: (w.round() as u16, h as u16),
    };
    state.update(cx, |s, _| {
        s.terminals.boxes.insert(
            win,
            [
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            ],
        );
        let colours = palette(&s.theme);
        let id = s.terminal_in(win).map(|t| t.id);
        if let Some(t) = id.and_then(|id| s.terminals.get_mut(id)) {
            t.session.resize(wanted);
            t.session.set_palette(colours);
        }
    });
}

fn paint(
    state: &Entity<AppState>,
    win: WinId,
    bounds: Bounds<Pixels>,
    grid: &Rc<Cell<Grid>>,
    drag: &Rc<Cell<Option<Drag>>>,
    window: &mut Window,
    cx: &mut App,
) {
    let g = grid.get();
    let drawn = {
        let s = state.read(cx);
        let focused = s.terminal_typed_in() && (window.is_window_active() || s.sticky_status);
        s.terminal_in(win)
            .map(|t| (t.session.drawn(focused), s.theme.clone()))
    };
    let Some((screen, theme)) = drawn else {
        return;
    };
    window.with_content_mask(
        Some(ContentMask {
            bounds,
            ..Default::default()
        }),
        |window| {
            draw(&screen, &theme, g, window, cx);
        },
    );
    // a drag goes on wherever the pointer is
    let (st, gr, dr) = (state.clone(), grid.clone(), drag.clone());
    window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, cx| {
        if phase != gpui::DispatchPhase::Bubble {
            return;
        }
        let Some(how) = dr.get() else { return };
        if ev.pressed_button != Some(MouseButton::Left) {
            dr.set(None);
            return;
        }
        st.update(cx, |s, _| {
            if let Some(t) = s.terminal_in(win) {
                let (cell, right) = gr.get().at(ev.position, t.session.size());
                match how {
                    Drag::Select => t.session.select_to(cell, right),
                    Drag::Program => {
                        t.session.mouse(
                            Mouse::Left,
                            Act::Drag,
                            cell,
                            TerminalView::held(&ev.modifiers),
                        );
                    }
                }
            }
        });
    });
    let (st, gr, dr) = (state.clone(), grid.clone(), drag.clone());
    window.on_mouse_event(move |ev: &gpui::MouseUpEvent, phase, _, cx| {
        if phase != gpui::DispatchPhase::Bubble || ev.button != MouseButton::Left {
            return;
        }
        if let Some(Drag::Program) = dr.take() {
            st.update(cx, |s, _| {
                if let Some(t) = s.terminal_in(win) {
                    let (cell, _) = gr.get().at(ev.position, t.session.size());
                    t.session.mouse(
                        Mouse::Left,
                        Act::Release,
                        cell,
                        TerminalView::held(&ev.modifiers),
                    );
                }
            });
        }
    });
}

fn shade(t: &Theme, colour: Colour) -> Rgba {
    match colour {
        Colour::Text => t.terminal.text,
        Colour::Ground => t.terminal.ground,
        Colour::Ansi(i) => t.terminal.ansi[usize::from(i.min(15))],
        Colour::Rgb(r, g, b) => Rgba::rgb(
            f32::from(r) / 255.,
            f32::from(g) / 255.,
            f32::from(b) / 255.,
        ),
    }
}

fn text_colour(t: &Theme, style: &Style) -> Rgba {
    let fg = shade(t, style.fg);
    if style.dim {
        let ground = style.bg.map_or(t.terminal.ground, |b| shade(t, b));
        fg.mix(ground, 0.45)
    } else {
        fg
    }
}

/// The screen on its grid: grounds, the selection, text, the cursor.
fn draw(screen: &Screen, t: &Theme, g: Grid, window: &mut Window, cx: &mut App) {
    let (w, h) = g.cell;
    let o = g.bounds.origin;
    let cell = |col: usize, row: usize, cells: usize| Bounds {
        origin: point(o.x + px(col as f32 * w), o.y + px(row as f32 * h)),
        size: size(px(cells as f32 * w), px(h)),
    };
    for (row, runs) in screen.rows.iter().enumerate() {
        for r in runs {
            let at = cell(r.col, row, r.cells);
            if let Some(bg) = r.style.bg {
                window.paint_quad(fill(at, c(shade(t, bg))));
            }
            if r.style.selected {
                window.paint_quad(fill(at, c(t.terminal.selection)));
            }
        }
    }
    // a block cursor is under its character, whose colour is the ground's
    let block = screen.cursor.filter(|k| k.shape == CursorShape::Block);
    if let Some(k) = block {
        let at = cell(k.col, k.row, if k.wide { 2 } else { 1 });
        window.paint_quad(fill(at, c(t.terminal.cursor)));
    }
    for (row, runs) in screen.rows.iter().enumerate() {
        for r in runs {
            let colour = text_colour(t, &r.style);
            let mut chars = r.text.chars();
            if let (Some(ch), None) = (chars.next(), chars.next())
                && shape(ch, cell(r.col, row, 1), colour, window)
            {
                continue;
            }
            if !r.text.trim().is_empty() {
                text(
                    &r.text,
                    &r.style,
                    colour,
                    cell(r.col, row, r.cells),
                    h,
                    window,
                    cx,
                );
            }
            rules(&r.style, colour, cell(r.col, row, r.cells), window);
        }
    }
    let Some(k) = screen.cursor else { return };
    let at = cell(k.col, k.row, if k.wide { 2 } else { 1 });
    let colour = c(t.terminal.cursor);
    match k.shape {
        CursorShape::Block => {
            // the character under it again, in the ground's colour
            let under = screen.rows.get(k.row).and_then(|runs| {
                runs.iter().find_map(|r| {
                    (k.col >= r.col && k.col < r.col + r.cells).then(|| {
                        if r.text.is_ascii() {
                            r.text.get(k.col - r.col..=k.col - r.col).map(str::to_owned)
                        } else {
                            Some(r.text.clone())
                        }
                        .map(|s| (s, r.style))
                    })
                })
            });
            if let Some(Some((s, style))) = under
                && !s.trim().is_empty()
            {
                text(&s, &style, t.terminal.cursor_text, at, h, window, cx);
            }
        }
        CursorShape::Underline => {
            let mut b = at;
            b.origin.y += px(h - 2.);
            b.size.height = px(2.);
            window.paint_quad(fill(b, colour));
        }
        CursorShape::Beam => {
            let mut b = at;
            b.size.width = px(2.);
            window.paint_quad(fill(b, colour));
        }
        CursorShape::Hollow => {
            let one = px(1.);
            let edges = [
                (at.origin, size(at.size.width, one)),
                (
                    point(at.origin.x, at.origin.y + at.size.height - one),
                    size(at.size.width, one),
                ),
                (at.origin, size(one, at.size.height)),
                (
                    point(at.origin.x + at.size.width - one, at.origin.y),
                    size(one, at.size.height),
                ),
            ];
            for (origin, size) in edges {
                window.paint_quad(fill(Bounds { origin, size }, colour));
            }
        }
    }
    // where in what it kept it shows
    if screen.back > 0 {
        let all = (screen.history + screen.rows.len()) as f32;
        let tall = screen.rows.len() as f32 * h;
        let thumb = (tall * screen.rows.len() as f32 / all).max(24.);
        let top =
            (tall - thumb) * (screen.history - screen.back) as f32 / (screen.history.max(1)) as f32;
        let x = g.bounds.origin.x + g.bounds.size.width + px(1.);
        window.paint_quad(gpui::quad(
            Bounds {
                origin: point(x, o.y + px(top)),
                size: size(px(4.), px(thumb)),
            },
            px(2.),
            c(t.ui.scroll_thumb),
            px(0.),
            gpui::transparent_black(),
            gpui::BorderStyle::default(),
        ));
    }
}

fn text(
    s: &str,
    style: &Style,
    colour: Rgba,
    at: Bounds<Pixels>,
    h: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let run = gpui::TextRun {
        len: s.len(),
        font: mono(style.bold, style.italic),
        color: c(colour),
        background_color: None,
        underline: None,
        strikethrough: None,
        letter_spacing: None,
    };
    let line = window
        .text_system()
        .shape_line(SharedString::from(s.to_owned()), px(TEXT), &[run]);
    let paint = |x: Pixels, window: &mut Window, cx: &mut App| {
        let _ = line.paint(
            point(x, at.origin.y),
            px(h),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
    };
    paint(at.origin.x, window, cx);
    // the font has no bold of its own: drawn again a hair to the right
    if style.bold {
        paint(at.origin.x + px(0.4), window, cx);
    }
}

/// Underlines and strikes.
fn rules(style: &Style, colour: Rgba, at: Bounds<Pixels>, window: &mut Window) {
    let h = f32::from(at.size.height);
    let mut rule = |y: f32| {
        window.paint_quad(fill(
            Bounds {
                origin: point(at.origin.x, at.origin.y + px(y)),
                size: size(at.size.width, px(1.)),
            },
            c(colour),
        ));
    };
    if style.strike {
        rule((h * 0.52).round());
    }
    match style.underline {
        Underline::None => {}
        Underline::Double => {
            rule(h - 4.);
            rule(h - 2.);
        }
        _ => rule(h - 2.),
    }
}

/// A line's weight from the middle of a cell to one side of it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Arm {
    No,
    Light,
    Heavy,
    Double,
}

/// Draws a box or a block as the shape it is; false for any other character.
fn shape(ch: char, at: Bounds<Pixels>, colour: Rgba, window: &mut Window) -> bool {
    let (w, h) = (f32::from(at.size.width), f32::from(at.size.height));
    let put = |x0: f32, y0: f32, x1: f32, y1: f32, colour: Rgba, window: &mut Window| {
        window.paint_quad(fill(
            Bounds {
                origin: point(at.origin.x + px(x0 * w), at.origin.y + px(y0 * h)),
                size: size(px((x1 - x0) * w), px((y1 - y0) * h)),
            },
            c(colour),
        ));
    };
    match ch {
        // blocks: eighths from below, then from the left
        '▀' => put(0., 0., 1., 0.5, colour, window),
        '▁'..='█' => {
            let n = (ch as u32 - '▁' as u32 + 1) as f32 / 8.;
            put(0., 1. - n, 1., 1., colour, window);
        }
        '▉'..='▏' => {
            let n = 1. - (ch as u32 - '▉' as u32 + 1) as f32 / 8.;
            put(0., 0., n, 1., colour, window);
        }
        '▐' => put(0.5, 0., 1., 1., colour, window),
        '░' => put(0., 0., 1., 1., colour.with_alpha(0.25), window),
        '▒' => put(0., 0., 1., 1., colour.with_alpha(0.5), window),
        '▓' => put(0., 0., 1., 1., colour.with_alpha(0.75), window),
        '▔' => put(0., 0., 1., 0.125, colour, window),
        '▕' => put(0.875, 0., 1., 1., colour, window),
        '▖'..='▟' => {
            // lower left, lower right, upper left, upper right
            let parts: [bool; 4] = match ch {
                '▖' => [true, false, false, false],
                '▗' => [false, true, false, false],
                '▘' => [false, false, true, false],
                '▙' => [true, true, true, false],
                '▚' => [false, true, true, false],
                '▛' => [true, false, true, true],
                '▜' => [false, true, true, true],
                '▝' => [false, false, false, true],
                '▞' => [true, false, false, true],
                _ => [true, true, false, true],
            };
            let places = [(0., 0.5), (0.5, 0.5), (0., 0.), (0.5, 0.)];
            for (on, (x, y)) in parts.into_iter().zip(places) {
                if on {
                    put(x, y, x + 0.5, y + 0.5, colour, window);
                }
            }
        }
        '╭' | '╮' | '╯' | '╰' => round(ch, at, colour, window),
        // a bullet: fonts have it as a button's picture
        '⏺' => {
            let d = w.min(h) * 0.85;
            window.paint_quad(gpui::quad(
                Bounds {
                    origin: point(
                        at.origin.x + px((w - d) / 2.),
                        at.origin.y + px((h - d) / 2.),
                    ),
                    size: size(px(d), px(d)),
                },
                px(d / 2.),
                c(colour),
                px(0.),
                gpui::transparent_black(),
                gpui::BorderStyle::default(),
            ));
        }
        _ => {
            let Some(arms) = arms(ch) else { return false };
            lines(arms, at, colour, window);
        }
    }
    true
}

/// A round corner, from the middle of two sides.
fn round(ch: char, at: Bounds<Pixels>, colour: Rgba, window: &mut Window) {
    let (w, h) = (at.size.width, at.size.height);
    let mid = point(at.origin.x + w * 0.5, at.origin.y + h * 0.5);
    let (right, down) = match ch {
        '╭' => (true, true),
        '╮' => (false, true),
        '╯' => (false, false),
        _ => (true, false),
    };
    let x = if right { at.origin.x + w } else { at.origin.x };
    let y = if down { at.origin.y + h } else { at.origin.y };
    let r = w * 0.5;
    let (sx, sy) = (if right { r } else { -r }, if down { r } else { -r });
    let mut p = PathBuilder::stroke(px(1.));
    p.move_to(point(x, mid.y));
    p.line_to(point(mid.x + sx, mid.y));
    p.curve_to(point(mid.x, mid.y + sy), mid);
    p.line_to(point(mid.x, y));
    if let Ok(path) = p.build() {
        window.paint_path(path, c(colour));
    }
}

/// The arms of a box character: left, right, up, down.
fn arms(ch: char) -> Option<[Arm; 4]> {
    use Arm::{Double as D, Heavy as H, Light as L, No as N};
    Some(match ch {
        '─' | '┄' | '┈' | '╌' => [L, L, N, N],
        '━' | '┅' | '┉' | '╍' => [H, H, N, N],
        '│' | '┆' | '┊' | '╎' => [N, N, L, L],
        '┃' | '┇' | '┋' | '╏' => [N, N, H, H],
        '┌' => [N, L, N, L],
        '┏' => [N, H, N, H],
        '┐' => [L, N, N, L],
        '┓' => [H, N, N, H],
        '└' => [N, L, L, N],
        '┗' => [N, H, H, N],
        '┘' => [L, N, L, N],
        '┛' => [H, N, H, N],
        '├' => [N, L, L, L],
        '┣' => [N, H, H, H],
        '┠' => [N, L, H, H],
        '┤' => [L, N, L, L],
        '┫' => [H, N, H, H],
        '┨' => [L, N, H, H],
        '┬' => [L, L, N, L],
        '┳' => [H, H, N, H],
        '┯' => [H, H, N, L],
        '┴' => [L, L, L, N],
        '┻' => [H, H, H, N],
        '┷' => [H, H, L, N],
        '┼' => [L, L, L, L],
        '╋' => [H, H, H, H],
        '┿' => [H, H, L, L],
        '═' => [D, D, N, N],
        '║' => [N, N, D, D],
        '╔' => [N, D, N, D],
        '╗' => [D, N, N, D],
        '╚' => [N, D, D, N],
        '╝' => [D, N, D, N],
        '╠' => [N, D, D, D],
        '╣' => [D, N, D, D],
        '╦' => [D, D, N, D],
        '╩' => [D, D, D, N],
        '╬' => [D, D, D, D],
        '╴' => [L, N, N, N],
        '╵' => [N, N, L, N],
        '╶' => [N, L, N, N],
        '╷' => [N, N, N, L],
        '╸' => [H, N, N, N],
        '╹' => [N, N, H, N],
        '╺' => [N, H, N, N],
        '╻' => [N, N, N, H],
        _ => return None,
    })
}

/// A box character's arms, drawn to the cell's sides so they meet the next.
fn lines(arms: [Arm; 4], at: Bounds<Pixels>, colour: Rgba, window: &mut Window) {
    let (w, h) = (f32::from(at.size.width), f32::from(at.size.height));
    let (mx, my) = ((w * 0.5).floor(), (h * 0.5).floor());
    let mut put = |x: f32, y: f32, dx: f32, dy: f32| {
        window.paint_quad(fill(
            Bounds {
                origin: point(at.origin.x + px(x), at.origin.y + px(y)),
                size: size(px(dx), px(dy)),
            },
            c(colour),
        ));
    };
    // each as its strokes off the middle line and how thick
    let strokes = |a: Arm| -> &'static [(f32, f32)] {
        match a {
            Arm::No => &[],
            Arm::Light => &[(0., 1.)],
            Arm::Heavy => &[(-0.5, 2.)],
            Arm::Double => &[(-1.5, 1.), (1.5, 1.)],
        }
    };
    let [left, right, up, down] = arms;
    for (off, thick) in strokes(left) {
        put(0., my + off, mx + thick, *thick);
    }
    for (off, thick) in strokes(right) {
        put(mx, my + off, w - mx, *thick);
    }
    for (off, thick) in strokes(up) {
        put(mx + off, 0., *thick, my + thick);
    }
    for (off, thick) in strokes(down) {
        put(mx + off, my, *thick, h - my);
    }
}
