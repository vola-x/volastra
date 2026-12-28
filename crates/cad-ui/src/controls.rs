//! The app's two choice controls, shared by every panel:
//!
//! - [`segmented`]: one of several (OR). It takes the choices and the one
//!   chosen, so it cannot show two segments on: there is no way to say so.
//! - [`switch`] and [`switch_row`]: one thing on or off. Options that can be
//!   on together (AND: a loft's Ruled and Closed) are switches side by side,
//!   never segments.
//!
//! The look has three tones: `Accent` in the modelling tools' floating
//! panels, `Subtle` in the drawing panels, and `Pane` for a left pane's
//! tabs (the drawing's Outliner,
//! Models, Styles and the part's Features, Outliner, Materials).
//!
//! And every pane that scrolls up and down: [`scroll_y`] and
//! [`with_thumb`], a thin thumb floating at its edge.

use crate::assets::MONO;
use crate::kit::{TextFit as _, Tooltip, c};
use crate::targets::Named as _;
use cad_core::ids::DocId;
use cad_theme::Theme;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, Div, FontWeight, InteractiveElement, MouseButton, ParentElement, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window, canvas, div, point, px,
    size,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// How a segmented control looks; it behaves the same in both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// The chosen segment in the accent colour (tool panels).
    Accent,
    /// The chosen segment a raised grey (drawing panels).
    Subtle,
    /// A left pane's tabs: a sunken track, the open tab raised to the
    /// pane's own colour.
    Pane,
}

/// One choice of a [`segmented`] control.
pub struct Segment<T> {
    pub value: T,
    pub label: SharedString,
    /// A key that picks it, shown faint after the label.
    pub key: Option<SharedString>,
    pub tip: Option<SharedString>,
    /// Why it cannot be chosen here: greyed, it picks nothing, and its
    /// tooltip says why (an assembly's Export offers STEP only; "Not built yet" for a stub).
    pub waits: Option<SharedString>,
    /// Drawn in the label's place, which its tooltip says.
    pub icon: Option<&'static str>,
}

impl<T> Segment<T> {
    pub fn new(value: T, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
            key: None,
            tip: None,
            waits: None,
            icon: None,
        }
    }

    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Greyed, saying why it cannot be chosen.
    pub fn waits(mut self, why: impl Into<SharedString>) -> Self {
        self.waits = Some(why.into());
        self
    }

    /// Shown before it is built: greyed, its tooltip saying so
    /// (`command_bar::NOT_BUILT`).
    pub fn not_built(self) -> Self {
        self.waits(crate::command_bar::NOT_BUILT.text())
    }

    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        let key = key.into();
        self.key = (!key.is_empty()).then_some(key);
        self
    }

    /// Its key as the keymap has it where keys go now
    /// (`AppState::key_label`): faint after the label and
    /// in its tooltip; none where no key runs it here.
    pub fn keyed(self, key: Option<String>) -> Self {
        match key {
            Some(k) => self.key(k),
            None => self,
        }
    }

    pub fn tip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
        self
    }
}

/// Which of several flags holds, for a choice whose options are tested
/// one by one (each drawing view picked has this hidden-line mode...): at
/// most one may.
pub fn chosen(flags: &[bool]) -> Option<usize> {
    debug_assert!(
        flags.iter().filter(|f| **f).count() <= 1,
        "a one-of choice with several chosen: {flags:?}"
    );
    flags.iter().position(|f| *f)
}

/// One of several: the segment whose value is `chosen` is on, the rest
/// off (`None`: none is, e.g. a selection that mixes them); a click picks
/// its value. Segments share the width; in a panel, where their labels
/// do not fit side by side they wrap to a second row (a panel made
/// narrow); a pane's tabs
/// stay one row.
pub fn segmented<T: Clone + PartialEq + 'static>(
    id: impl Into<SharedString>,
    t: &Theme,
    tone: Tone,
    segments: Vec<Segment<T>>,
    chosen: Option<&T>,
    on_pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Div {
    let id: SharedString = id.into();
    let on_pick = Rc::new(on_pick);
    let (height, text, inner, outer, gap) = match tone {
        Tone::Accent => (26., 12., 6., 8., 2.),
        Tone::Subtle => (24., 11.5, 5., 7., 2.),
        Tone::Pane => (24., 12., 5., 6., 0.),
    };
    let mut group = div()
        .flex()
        // a panel's rows wrap; a pane's tabs stay one row, as narrow as
        // the pane lets them
        .when(tone != Tone::Pane, |g| g.flex_wrap())
        .gap(crate::kit::dense(gap))
        .p(crate::kit::dense(2.))
        .rounded(crate::kit::radius(outer))
        .bg(c(t.ui.bg_base));
    for (i, segment) in segments.into_iter().enumerate() {
        let on = chosen == Some(&segment.value);
        // greyed, saying why in its tooltip under what it is (its tip, else
        // its label); it picks nothing
        if let Some(why) = segment.waits {
            let theme = t.clone();
            let label = segment.tip.clone().unwrap_or_else(|| segment.label.clone());
            let name = format!("{id}/{}", segment.label);
            group = group.child(
                div()
                    .id(SharedString::from(format!("{id}-{i}")))
                    .flex_1()
                    .h(crate::kit::dense(height))
                    .px(crate::kit::dense(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(crate::kit::radius(inner))
                    .text_size(px(text))
                    .grows_to_text()
                    .text_color(c(t.ui.text_faint))
                    .child(segment.label)
                    .tooltip(move |_, cx| {
                        Tooltip::why(label.clone(), None, Some(why.to_string()), &theme, cx)
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .named(|| name),
            );
            continue;
        }
        let (fg, bg) = match (tone, on) {
            (Tone::Accent, true) => (t.ui.accent_fg, Some(t.ui.accent)),
            (Tone::Subtle, true) => (t.ui.text_strong, Some(t.ui.bg_selected)),
            (Tone::Pane, true) => (t.ui.text_strong, Some(t.ui.bg_surface)),
            (Tone::Accent, false) => (t.ui.text, None),
            (Tone::Subtle | Tone::Pane, false) => (t.ui.text_muted, None),
        };
        // as wide as each other, or as its label where that is wider: a
        // label cut to its share would cut words that fit; too many for
        // the row, the last go to the next (the group wraps: an item's
        // least width is its label's, which is what a line breaks at)
        let name = format!("{id}/{}", segment.label);
        let mut el = div()
            .id(SharedString::from(format!("{id}-{i}")))
            .flex_1()
            .h(crate::kit::dense(height))
            .px(crate::kit::dense(8.))
            .flex()
            .items_center()
            .justify_center()
            .gap(crate::kit::dense(5.))
            .rounded(crate::kit::radius(inner))
            .text_size(px(text))
            .grows_to_text()
            .text_color(c(fg))
            .map(|el| match segment.icon {
                Some(icon) => el.child(crate::kit::ic(icon, 15., fg)),
                None => el.child(segment.label),
            });
        el = match (bg, tone) {
            (Some(bg), _) => el.bg(c(bg)).font_weight(FontWeight::MEDIUM),
            // a pane's tabs keep their weight and only brighten on hover
            (None, Tone::Pane) => {
                let strong = c(t.ui.text_strong);
                el.font_weight(FontWeight::MEDIUM)
                    .hover(move |s| s.text_color(strong))
            }
            (None, _) => el.hover(|s| s.bg(c(t.ui.bg_hover))),
        };
        let tip_key = segment.key.as_ref().map(|k| k.to_string());
        if let Some(key) = segment.key {
            el = el.child(
                div()
                    .font_family(MONO)
                    .text_size(px(10.))
                    .opacity(0.7)
                    .child(key),
            );
        }
        if let Some(tip) = segment.tip {
            let theme = t.clone();
            el = el.tooltip(move |_, cx| Tooltip::view(tip.clone(), tip_key.clone(), &theme, cx));
        }
        let pick = on_pick.clone();
        let value = segment.value;
        group = group.child(
            el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| pick(value.clone(), window, cx))
                .named(|| name),
        );
    }
    group
}

/// One choice of a [`choice_list`].
pub struct Choice<T> {
    pub value: T,
    pub label: SharedString,
    /// What it takes, under the label.
    pub detail: Option<SharedString>,
    /// Picks only when enabled; shown faint otherwise.
    pub enabled: bool,
}

/// One of several as a list (radio rows), for more choices than a
/// segmented row holds, each with a line saying what it takes: the row
/// whose value is `chosen` is on. Like [`segmented`], it cannot show two.
pub fn choice_list<T: Clone + PartialEq + 'static>(
    id: impl Into<SharedString>,
    t: &Theme,
    choices: Vec<Choice<T>>,
    chosen: Option<&T>,
    on_pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Div {
    let id: SharedString = id.into();
    let on_pick = Rc::new(on_pick);
    let mut list = div().flex().flex_col().gap(crate::kit::dense(1.));
    for (i, choice) in choices.into_iter().enumerate() {
        let on = chosen == Some(&choice.value);
        let name = format!("{id}/{}", choice.label);
        let (fg, dot) = match (on, choice.enabled) {
            (true, _) => (t.ui.text_strong, t.ui.accent),
            (false, true) => (t.ui.text, t.ui.border_strong),
            (false, false) => (t.ui.text_faint, t.ui.border),
        };
        let mut row = div()
            .id(SharedString::from(format!("{id}-{i}")))
            .flex()
            .items_start()
            .gap(crate::kit::dense(8.))
            .px(crate::kit::dense(6.))
            .py(crate::kit::dense(4.))
            .rounded(crate::kit::radius(6.))
            .child(
                div()
                    .mt(px(2.))
                    .size(crate::kit::dense(12.))
                    .flex_none()
                    .rounded_full()
                    .border_1()
                    .border_color(c(dot))
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(on.then(|| {
                        div()
                            .size(crate::kit::dense(6.))
                            .rounded_full()
                            .bg(c(t.ui.accent))
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child({
                        let label = div().text_size(px(12.)).text_color(c(fg));
                        if on {
                            label.font_weight(FontWeight::MEDIUM)
                        } else {
                            label
                        }
                        .child(choice.label)
                    })
                    .children(choice.detail.map(|d| {
                        div()
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_faint))
                            .child(d)
                    })),
            );
        if choice.enabled {
            let pick = on_pick.clone();
            let value = choice.value;
            row = row
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| pick(value.clone(), window, cx));
        }
        list = list.child(row.named(|| name));
    }
    list
}

/// A switch: on or off, a click flips it (`on_toggle` gets the new state).
pub fn switch(
    id: impl Into<SharedString>,
    t: &Theme,
    on: bool,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    // the knob goes to the track's end, whatever its width at the
    // density set: a fixed 16 px left it short or past it
    let track = div();
    let track = if on {
        track.justify_end()
    } else {
        track.justify_start()
    };
    let id: SharedString = id.into();
    track
        .id(id.clone())
        .children(crate::targets::mark(|| format!("switch/{id}")))
        .flex_none()
        .w(crate::kit::dense(34.))
        .h(crate::kit::dense(18.))
        .rounded_full()
        .bg(c(if on { t.ui.accent } else { t.ui.bg_selected }))
        .flex()
        .items_center()
        .px(crate::kit::dense(2.))
        .child(
            div()
                .size(crate::kit::dense(14.))
                .rounded_full()
                .bg(c(t.ui.bg_surface)),
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| on_toggle(!on, window, cx))
}

/// A labelled switch: the label left, the switch right, the whole row
/// clickable.
pub fn switch_row(
    id: impl Into<SharedString>,
    t: &Theme,
    label: impl Into<SharedString>,
    tip: Option<SharedString>,
    on: bool,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let label: SharedString = label.into();
    let on_toggle = Rc::new(on_toggle);
    let flip = on_toggle.clone();
    let mut row = div()
        .id(SharedString::from(format!("{id}-row")))
        .children(crate::targets::mark(|| format!("row/{label}")))
        .h(crate::kit::dense(28.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .cursor_pointer()
        .child(div().flex_1().child(label))
        .child(switch(id, t, on, move |v, w, cx| on_toggle(v, w, cx)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| flip(!on, window, cx));
    if let Some(tip) = tip {
        let theme = t.clone();
        row = row.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx));
    }
    row
}

/// A switch row shown before what it switches is built: faint, off, still,
/// its tooltip saying what it will do and "Not built yet"
/// (`command_bar::NOT_BUILT`).
pub fn not_built_row(
    id: impl Into<SharedString>,
    t: &Theme,
    label: impl Into<SharedString>,
    tip: impl Into<SharedString>,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let tip: SharedString = tip.into();
    let theme = t.clone();
    div()
        .id(SharedString::from(format!("{id}-row")))
        .h(crate::kit::dense(28.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(8.))
        .text_size(px(12.))
        .text_color(c(t.ui.text_faint))
        .child(div().flex_1().child(label.into()))
        .child(
            div()
                .flex_none()
                .w(crate::kit::dense(34.))
                .h(crate::kit::dense(18.))
                .rounded_full()
                .bg(c(t.ui.bg_selected))
                .opacity(0.5)
                .flex()
                .items_center()
                .px(crate::kit::dense(2.))
                .child(
                    div()
                        .size(crate::kit::dense(14.))
                        .rounded_full()
                        .bg(c(t.ui.bg_surface)),
                ),
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .tooltip(move |_, cx| {
            Tooltip::why(
                tip.clone(),
                None,
                Some(crate::command_bar::NOT_BUILT.text().into()),
                &theme,
                cx,
            )
        })
}

/// A small text button in a panel (Flip, Re-pick, Exit Isolate): bordered,
/// its text as wide as it needs; faint and still when not `enabled`. The
/// caller says what a click does (the drawing's and
/// the assembly's were each their own).
pub fn small_button(
    id: impl Into<SharedString>,
    t: &Theme,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let el = div()
        .id(id.into())
        .children(crate::targets::mark(|| format!("button/{label}")))
        .flex_none()
        .h(crate::kit::dense(24.))
        .px(crate::kit::dense(9.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .text_size(px(11.5))
        .text_color(c(if enabled { t.ui.text } else { t.ui.text_faint }))
        .grows_to_text()
        .child(label)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    if enabled {
        let hover = t.ui.bg_hover;
        el.hover(move |s| s.bg(c(hover)))
    } else {
        el
    }
}

thread_local! {
    /// The slider being dragged, by id: one at a time.
    static HELD: std::cell::RefCell<Option<SharedString>> = const { std::cell::RefCell::new(None) };
}

#[derive(Clone)]
struct Held(SharedString);

impl Held {
    fn set(&self, on: bool) {
        HELD.with(|h| *h.borrow_mut() = on.then(|| self.0.clone()));
    }
    fn get(&self) -> bool {
        HELD.with(|h| h.borrow().as_ref() == Some(&self.0))
    }
    /// Lets go; whether it was held.
    fn replace(&self, on: bool) -> bool {
        let was = self.get();
        if was || on {
            self.set(on);
        }
        was
    }
}

/// A value from 0 to 1 dragged along a track (a finish's roughness):
/// `on_change(value, done)` as it is dragged (`done` false: show it) and
/// once more where it is let go (`done` true: keep it). A click jumps
/// there. Its ends are named, faint, under it.
pub fn slider(
    id: impl Into<SharedString>,
    t: &Theme,
    value: f32,
    ends: (&'static str, &'static str),
    on_change: impl Fn(f32, bool, &mut Window, &mut App) + 'static,
) -> Div {
    let id: SharedString = id.into();
    let value = value.clamp(0.0, 1.0);
    let on_change = Rc::new(on_change);
    // where the track is, as laid out; whether this slider is held (the
    // element is made again every frame, so that is kept by its id)
    let track: Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>> = Default::default();
    let held = Held(id.clone());
    // the knob stays inside the track at either end, where a panel that
    // scrolls would cut half of it off: its middle goes from half a knob in
    // to half a knob in
    let knob = crate::kit::dense(14.);
    let at = {
        let track = track.clone();
        move |x: gpui::Pixels| -> Option<f32> {
            let b = track.get()?;
            let w = f32::from(b.size.width - knob).max(1.0);
            Some((f32::from(x - b.origin.x - knob * 0.5) / w).clamp(0.0, 1.0))
        }
    };
    let probe = {
        let track = track.clone();
        gpui::canvas(move |b, _, _| track.set(Some(b)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    };
    let bar = div()
        .id(id.clone())
        .children(crate::targets::mark(|| format!("slider/{id}")))
        .relative()
        .h(crate::kit::dense(18.))
        .flex()
        .items_center()
        .cursor(gpui::CursorStyle::PointingHand)
        .child(probe)
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(crate::kit::dense(4.))
                .rounded_full()
                .bg(c(t.ui.bg_selected)),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .w(gpui::relative(value))
                .h(crate::kit::dense(4.))
                .rounded_full()
                .bg(c(t.ui.accent)),
        )
        .child(
            div()
                .absolute()
                .left(gpui::relative(value))
                .ml(-knob * value)
                .size(knob)
                .rounded_full()
                .bg(c(t.ui.text_strong))
                .border_2()
                .border_color(c(t.ui.accent)),
        )
        .on_mouse_down(MouseButton::Left, {
            let (held, at, on_change) = (held.clone(), at.clone(), on_change.clone());
            move |ev, window, cx| {
                cx.stop_propagation();
                held.set(true);
                if let Some(v) = at(ev.position.x) {
                    on_change(v, false, window, cx);
                }
            }
        })
        .on_mouse_move_all({
            let (held, at, on_change) = (held.clone(), at.clone(), on_change.clone());
            move |ev, phase, _, window, cx| {
                if phase != gpui::DispatchPhase::Bubble
                    || !held.get()
                    || ev.pressed_button != Some(MouseButton::Left)
                {
                    return;
                }
                if let Some(v) = at(ev.position.x) {
                    on_change(v, false, window, cx);
                }
            }
        })
        .on_mouse_up(MouseButton::Left, {
            let (held, at, on_change) = (held.clone(), at.clone(), on_change.clone());
            move |ev, window, cx| {
                if held.replace(false)
                    && let Some(v) = at(ev.position.x)
                {
                    on_change(v, true, window, cx);
                }
            }
        })
        .on_mouse_up_out(MouseButton::Left, {
            let (held, at, on_change) = (held.clone(), at.clone(), on_change.clone());
            move |ev, window, cx| {
                if held.replace(false)
                    && let Some(v) = at(ev.position.x)
                {
                    on_change(v, true, window, cx);
                }
            }
        });
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .child(bar)
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(10.5))
                .text_color(c(t.ui.text_faint))
                .child(ends.0)
                .child(ends.1),
        )
}

/// A slider's value (0 to 1) to be read: no knob to take.
pub fn meter(t: &Theme, value: f32, ends: (&'static str, &'static str)) -> Div {
    let bar = |w: f32, fill| {
        div()
            .absolute()
            .left_0()
            .w(gpui::relative(w))
            .h(crate::kit::dense(4.))
            .rounded_full()
            .bg(c(fill))
    };
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(2.))
        .child(
            div()
                .relative()
                .h(crate::kit::dense(18.))
                .flex()
                .items_center()
                .child(bar(1., t.ui.bg_selected))
                .child(bar(value.clamp(0., 1.), t.ui.text_muted)),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(10.5))
                .text_color(c(t.ui.text_faint))
                .child(ends.0)
                .child(ends.1),
        )
}

/// The edge under something whose height is dragged: lit under the pointer
/// and while it is held (`on`). A press takes hold of it (`take`, with where
/// the pointer is down the window); a double-click sets the height `reset` by
/// the command `cmd`.
pub(crate) fn height_edge(
    id: &'static str,
    t: &Theme,
    on: bool,
    reset: f32,
    cmd: &'static str,
    st: &gpui::Entity<crate::app_state::AppState>,
    take: fn(&mut crate::app_state::AppState, f32),
) -> gpui::Stateful<Div> {
    let st = st.clone();
    let rest = if on {
        t.ui.accent
    } else {
        cad_theme::Rgba::default()
    };
    div()
        .id(id)
        .flex_none()
        .h(px(8.))
        .flex()
        .items_center()
        .cursor(gpui::CursorStyle::ResizeUpDown)
        .group(id)
        .children(crate::targets::mark(|| format!("edge/{id}")))
        .child(
            div()
                .h(px(2.))
                .w_full()
                .rounded_full()
                .bg(c(rest))
                .group_hover(id, |s| s.bg(c(t.ui.border_strong))),
        )
        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            st.update(cx, |s, cx| {
                if ev.click_count >= 2 {
                    s.run(cmd, serde_json::json!({ "height": reset, "done": true }));
                } else {
                    take(s, f32::from(ev.position.y));
                }
                cx.notify();
            })
        })
}

// ---------------------------------------------------------- colour picker

thread_local! {
    /// The colour picker open, by its id, with the hue, saturation and value
    /// it shows and the colour they came to: kept while it is open, so a grey
    /// or a black keeps the hue it was dragged at, which its colour alone
    /// has lost. One at a time; a view's state, as a slider's hold is.
    static PICKER: RefCell<Option<(SharedString, [f32; 3], [u8; 3])>> = const { RefCell::new(None) };
}

/// Whether the colour picker `id` is open.
pub fn picker_open(id: &str) -> bool {
    PICKER.with(|p| {
        p.borrow()
            .as_ref()
            .is_some_and(|(at, ..)| at.as_ref() == id)
    })
}

/// Opens the colour picker `id` on `rgb`, or closes it where it is open.
pub fn toggle_picker(id: impl Into<SharedString>, rgb: [u8; 3]) {
    let id = id.into();
    PICKER.with(|p| {
        let mut p = p.borrow_mut();
        *p = match p.take() {
            Some((at, ..)) if at == id => None,
            _ => Some((id, hsv_of(rgb), rgb)),
        };
    });
}

/// Hue (degrees, 0 to 360), saturation and value (0 to 1) of a colour.
pub fn hsv_of([r, g, b]: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|x| f32::from(x) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= f32::EPSILON {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max <= f32::EPSILON { 0.0 } else { d / max };
    [h, s, max]
}

/// The colour of a hue (degrees), saturation and value (0 to 1).
pub fn rgb_of([h, s, v]: [f32; 3]) -> [u8; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r, g, b].map(|k| ((k + m) * 255.0).round().clamp(0.0, 255.0) as u8)
}

fn rgba_of([r, g, b]: [u8; 3], a: f32) -> cad_theme::Rgba {
    cad_theme::Rgba::new(
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        a,
    )
}

/// A colour picked by its saturation and value in a square and its hue on
/// a strip under it, for the picker `id` while
/// open (`toggle_picker`): `on_change(rgb, done)` as it is dragged (`done`
/// false: show it) and once more where it is let go (`done` true: keep it).
/// `rgb` is the colour now: one changed elsewhere (its hex typed) is taken
/// up. Its white and black are the square's own (no saturation, no value),
/// not the theme's: what the colour is made of.
pub fn colour_picker(
    id: impl Into<SharedString>,
    t: &Theme,
    rgb: [u8; 3],
    on_change: impl Fn([u8; 3], bool, &mut Window, &mut App) + 'static,
) -> Div {
    let id: SharedString = id.into();
    // the hue, saturation and value kept, unless the colour changed since
    let hsv = PICKER.with(|p| {
        let mut p = p.borrow_mut();
        match p.as_mut() {
            Some((at, hsv, was)) if *at == id => {
                if *was != rgb {
                    *hsv = hsv_of(rgb);
                    *was = rgb;
                }
                *hsv
            }
            _ => hsv_of(rgb),
        }
    });
    let on_change = Rc::new(on_change);
    let keep = {
        let id = id.clone();
        move |hsv: [f32; 3]| {
            let rgb = rgb_of(hsv);
            PICKER.with(|p| {
                if let Some((at, kept, was)) = p.borrow_mut().as_mut()
                    && *at == id
                {
                    *kept = hsv;
                    *was = rgb;
                }
            });
            rgb
        }
    };
    let white = rgba_of(rgb_of([0.0, 0.0, 1.0]), 1.0);
    let black = rgba_of(rgb_of([0.0, 0.0, 0.0]), 1.0);
    // where each part is, as laid out
    let square: Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>> = Default::default();
    let strip: Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>> = Default::default();
    let probe = |cell: &Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>| {
        let cell = cell.clone();
        gpui::canvas(move |b, _, _| cell.set(Some(b)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    };
    let fraction = |cell: &Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
                    at: gpui::Point<gpui::Pixels>|
     -> Option<(f32, f32)> {
        let b = cell.get()?;
        let w = f32::from(b.size.width).max(1.0);
        let h = f32::from(b.size.height).max(1.0);
        Some((
            (f32::from(at.x - b.origin.x) / w).clamp(0.0, 1.0),
            (f32::from(at.y - b.origin.y) / h).clamp(0.0, 1.0),
        ))
    };
    // a drag of one part, held by its id as a slider's is
    let part = |name: &str,
                cell: Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
                to: Rc<dyn Fn((f32, f32)) -> [f32; 3]>| {
        let held = Held(SharedString::from(format!("{id}/{name}")));
        let at = move |p: gpui::Point<gpui::Pixels>| fraction(&cell, p);
        let set = {
            let (keep, on_change) = (keep.clone(), on_change.clone());
            Rc::new(
                move |f: (f32, f32), done: bool, window: &mut Window, cx: &mut App| {
                    let rgb = keep(to(f));
                    on_change(rgb, done, window, cx);
                },
            )
        };
        div()
            .id(SharedString::from(format!("{id}-{name}")))
            .relative()
            .cursor(gpui::CursorStyle::Crosshair)
            .on_mouse_down(MouseButton::Left, {
                let (held, at, set) = (held.clone(), at.clone(), set.clone());
                move |ev, window, cx| {
                    cx.stop_propagation();
                    held.set(true);
                    if let Some(f) = at(ev.position) {
                        set(f, false, window, cx);
                    }
                }
            })
            .on_mouse_move_all({
                let (held, at, set) = (held.clone(), at.clone(), set.clone());
                move |ev, phase, _, window, cx| {
                    if phase != gpui::DispatchPhase::Bubble
                        || !held.get()
                        || ev.pressed_button != Some(MouseButton::Left)
                    {
                        return;
                    }
                    if let Some(f) = at(ev.position) {
                        set(f, false, window, cx);
                    }
                }
            })
            .on_mouse_up(MouseButton::Left, {
                let (held, at, set) = (held.clone(), at.clone(), set.clone());
                move |ev, window, cx| {
                    if held.replace(false)
                        && let Some(f) = at(ev.position)
                    {
                        set(f, true, window, cx);
                    }
                }
            })
            .on_mouse_up_out(MouseButton::Left, {
                let (held, at, set) = (held.clone(), at.clone(), set.clone());
                move |ev, window, cx| {
                    if held.replace(false)
                        && let Some(f) = at(ev.position)
                    {
                        set(f, true, window, cx);
                    }
                }
            })
    };
    let [h, sat, val] = hsv;
    let knob = crate::kit::dense(12.);
    let ring = |d: Div| {
        d.size(knob)
            .rounded_full()
            .border_2()
            .border_color(c(t.ui.text_strong))
            .bg(c(rgba_of(rgb_of(hsv), 1.0)))
            .shadow(crate::kit::float_shadow(t, 1., 3.))
    };
    // saturation across, value up, on the hue
    let sv = part("sv", square.clone(), Rc::new(move |(x, y)| [h, x, 1.0 - y]))
        .w_full()
        .h(crate::kit::dense(132.))
        .rounded(crate::kit::radius(6.))
        .overflow_hidden()
        .bg(c(rgba_of(rgb_of([h, 1.0, 1.0]), 1.0)))
        .child(probe(&square))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(gpui::linear_gradient(
                    90.,
                    gpui::linear_color_stop(c(white), 0.),
                    gpui::linear_color_stop(c(white.with_alpha(0.0)), 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(c(black.with_alpha(0.0)), 0.),
                    gpui::linear_color_stop(c(black), 1.),
                )),
        )
        .child(ring(
            div()
                .absolute()
                .left(gpui::relative(sat))
                .top(gpui::relative(1.0 - val))
                .ml(-knob * 0.5)
                .mt(-knob * 0.5),
        ));
    // the hue strip: six spans, each a gradient between its ends
    let mut hues = div().absolute().top_0().left_0().size_full().flex();
    for k in 0..6 {
        let at = |i: usize| rgba_of(rgb_of([i as f32 * 60.0, 1.0, 1.0]), 1.0);
        hues = hues.child(div().flex_1().h_full().bg(gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(c(at(k)), 0.),
            gpui::linear_color_stop(c(at(k + 1)), 1.),
        )));
    }
    let hue = part(
        "hue",
        strip.clone(),
        Rc::new(move |(x, _)| [x * 360.0, sat, val]),
    )
    .w_full()
    .h(crate::kit::dense(14.))
    .child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .rounded(crate::kit::radius(7.))
            .overflow_hidden()
            .child(hues),
    )
    .child(probe(&strip))
    .child(ring(
        div()
            .absolute()
            .left(gpui::relative(h / 360.0))
            .top(px(1.))
            .ml(-knob * 0.5)
            .bg(c(rgba_of(rgb_of([h, 1.0, 1.0]), 1.0))),
    ));
    div()
        .flex()
        .flex_col()
        .gap(crate::kit::dense(8.))
        .children(crate::targets::mark(|| format!("colour-picker/{id}")))
        .child(sv)
        .child(hue)
}

// ------------------------------------------------------------- scrolling

thread_local! {
    /// Each scrolling pane's handle, by its id: kept from frame to frame (a
    /// handle made afresh in each render would scroll back to the top), and
    /// to hand in any render function, which has no window to keep element
    /// state in. An id names one place in the UI, so this stays as small as
    /// the UI. GPUI renders on one thread.
    static SCROLLS: RefCell<HashMap<SharedString, ScrollHandle>> = RefCell::new(HashMap::new());
}

/// A pane that scrolls up and down, by its id, and its handle for
/// [`with_thumb`]. The caller sizes it and gives it its rows. A field in it
/// that Tab opens out of sight comes into view (`Presses::show_opened`).
pub fn scroll_y(id: impl Into<SharedString>) -> (Stateful<Div>, ScrollHandle) {
    let (pane, handle) = scrolls(id, false);
    (pane.overflow_y_scroll(), handle)
}

/// [`scroll_y`] for a row that scrolls sideways (a merge's configurations).
pub fn scroll_x(id: impl Into<SharedString>) -> (Stateful<Div>, ScrollHandle) {
    let (pane, handle) = scrolls(id, true);
    (pane.overflow_x_scroll(), handle)
}

/// [`scroll_y`] for a pane that scrolls sideways too (a table).
pub fn scroll_both(id: impl Into<SharedString>) -> Stateful<Div> {
    scrolls(id, true).0.overflow_scroll()
}

fn scrolls(id: impl Into<SharedString>, sideways: bool) -> (Stateful<Div>, ScrollHandle) {
    let id = id.into();
    let handle = SCROLLS.with(|s| s.borrow_mut().entry(id.clone()).or_default().clone());
    let shows = handle.clone();
    let pane = div()
        .on_children_prepainted(move |_, window, _| {
            if let Some(field) = window.take_autoscroll() {
                show_in(&shows, field, sideways);
                window.refresh();
            }
        })
        .id(id)
        .track_scroll(&handle);
    (pane, handle)
}

/// [`scroll_y`] for a pane that shows a document: each has its own place in
/// it, kept while another tab shows.
pub fn scroll_y_in(id: &'static str, doc: Option<DocId>) -> (Stateful<Div>, ScrollHandle) {
    match doc {
        Some(DocId(n)) => scroll_y(format!("{id}-{n}")),
        None => scroll_y(id),
    }
}

/// `frame` around a pane that scrolls inside another: the wheel over it
/// moves it alone until it is at its end that way, then the pane outside.
/// gpui moves both at once. `frame` hears the wheel after the pane in it has
/// moved, so where the pane was is where it is less this turn.
pub fn keeps_wheel(frame: Div, handle: ScrollHandle) -> Div {
    frame.on_scroll_wheel(move |ev, window, cx| {
        let turn = f32::from(ev.delta.pixel_delta(window.line_height()).y);
        let was = f32::from(handle.offset().y) - turn;
        let most = f32::from(handle.max_offset().y);
        let moved = if turn > 0. {
            was < -0.5
        } else {
            was > 0.5 - most
        };
        if turn != 0. && moved {
            cx.stop_propagation();
        }
    })
}

/// Scrolls the pane `id` names ([`scroll_y`]'s) back to its top: a list
/// shown afresh for something new (Confirm Delete's), whose
/// handle would otherwise keep where the last one was left.
pub fn scroll_top(id: &'static str) {
    SCROLLS.with(|s| {
        if let Some(h) = s.borrow().get(&SharedString::from(id)) {
            h.set_offset(point(px(0.), px(0.)));
        }
    });
}

/// Which rows of a long list to build: those in view of the pane that
/// scrolls by `handle`, and a screen either side so a fast scroll shows
/// no gap; with the height the rest take above and below them, so the
/// pane scrolls and its thumb shows as if every row were there. `tops`
/// holds each row's top from the list's, then where the last ends (one
/// more than the rows): heights known before they are drawn. The pane's
/// last frame says where it is; before the first, its start shows.
///
/// A list of thousands of items built whole on every render (and a hover
/// renders again on every row the pointer crosses) costs a frame many
/// times over (the performance review); this costs a screen.
pub fn rows_in_view(handle: &ScrollHandle, tops: &[f32]) -> (std::ops::Range<usize>, f32, f32) {
    let view = f32::from(handle.bounds().size.height);
    let scrolled = -f32::from(handle.offset().y);
    in_view(
        tops,
        scrolled.max(0.0),
        if view > 1.0 { view } else { 1200.0 },
    )
}

/// Scrolls the pane `handle` scrolls by as little as shows the row from
/// `top` to `bottom` (from the list's top), if it does not show: a row of
/// a list built in view only ([`rows_in_view`]) has no place among the
/// pane's children to scroll to. Before the pane's first frame it has no
/// height to go by, and leaves it.
pub fn reveal(handle: &ScrollHandle, top: f32, bottom: f32) {
    let view = f32::from(handle.bounds().size.height);
    let scrolled = -f32::from(handle.offset().y);
    if let Some(to) = reveal_to(top, bottom, scrolled, view) {
        handle.set_offset(point(handle.offset().x, px(-to)));
    }
}

/// Scrolls the pane `handle` scrolls by as little as shows `field`, a box in
/// it (window pixels), with a little room round it.
fn show_in(handle: &ScrollHandle, field: gpui::Bounds<gpui::Pixels>, sideways: bool) {
    const ROOM: f32 = 12.0;
    let (pane, was) = (handle.bounds(), handle.offset());
    let along = |from: gpui::Pixels, to: gpui::Pixels, start, size, was: gpui::Pixels| {
        let (from, to) = (f32::from(from - start - was), f32::from(to - start - was));
        reveal_to(from - ROOM, to + ROOM, -f32::from(was), f32::from(size))
            .map_or(was, |to| px(-to))
    };
    // the pane keeps it within its ends as it is next drawn
    handle.set_offset(point(
        if sideways {
            along(
                field.left(),
                field.right(),
                pane.left(),
                pane.size.width,
                was.x,
            )
        } else {
            was.x
        },
        along(
            field.top(),
            field.bottom(),
            pane.top(),
            pane.size.height,
            was.y,
        ),
    ));
}

/// Scrolls the pane `handle` scrolls by so the row from `top` to `bottom`
/// sits in its middle, as near as the list's ends let it (`total` its
/// height): the Features tree following a click on the model. Before the pane's first frame it leaves it.
pub fn centre(handle: &ScrollHandle, top: f32, bottom: f32, total: f32) {
    let view = f32::from(handle.bounds().size.height);
    if view <= 1.0 {
        return;
    }
    centre_in(handle, top, bottom, total, view);
}

/// [`centre`] in a pane known to be `view` tall, before its first frame too:
/// gpui learns that a pane scrolls as it paints it, so a list just opened
/// drops `ScrollHandle::scroll_to_item`.
pub fn centre_in(handle: &ScrollHandle, top: f32, bottom: f32, total: f32, view: f32) {
    let to = ((top + bottom) / 2.0 - view / 2.0).clamp(0.0, (total - view).max(0.0));
    handle.set_offset(point(handle.offset().x, px(-to)));
}

/// Where [`reveal`] scrolls a pane `view` tall, scrolled `scrolled` down,
/// to show the row from `top` to `bottom`: none when it shows.
fn reveal_to(top: f32, bottom: f32, scrolled: f32, view: f32) -> Option<f32> {
    if view <= 1.0 {
        None
    } else if top < scrolled {
        Some(top.max(0.0))
    } else if bottom > scrolled + view {
        Some((bottom - view).max(0.0))
    } else {
        None
    }
}

/// [`rows_in_view`] for a pane `view` tall scrolled `scrolled` down.
fn in_view(tops: &[f32], scrolled: f32, view: f32) -> (std::ops::Range<usize>, f32, f32) {
    let n = tops.len().saturating_sub(1);
    if n == 0 {
        return (0..0, 0.0, 0.0);
    }
    let (from, to) = (scrolled - view, scrolled + 2.0 * view);
    // the first row ending below `from`, the first starting at `to`
    let start = tops[1..].partition_point(|end| *end <= from);
    let end = tops[..n].partition_point(|top| *top < to).max(start);
    (start..end, tops[start], tops[n] - tops[end])
}

/// Each row's top and then the end, for [`rows_in_view`], from heights.
pub fn tops_of(heights: impl IntoIterator<Item = f32>) -> Vec<f32> {
    let mut y = 0.0;
    let mut out = vec![0.0];
    for h in heights {
        y += h;
        out.push(y);
    }
    out
}

/// The thumb's width and how far it keeps from the pane's edges.
const THUMB_WIDTH: f32 = 2.0;
const THUMB_INSET: f32 = 3.0;
const THUMB_MIN: f32 = 16.0;
const THUMB_MAX: f32 = 40.0;

/// Where the thumb goes in a pane `view` tall that scrolls `max` and is
/// scrolled `scrolled` down: its top from the pane's and its length; none
/// when everything shows. As long as the share showing, but short: between
/// `THUMB_MIN` and `THUMB_MAX` ("not much height"); it says there is
/// more and where you are, not how much.
fn thumb(view: f32, max: f32, scrolled: f32) -> Option<(f32, f32)> {
    if max < 0.5 || view <= 2.0 * THUMB_INSET {
        return None;
    }
    let track = view - 2.0 * THUMB_INSET;
    let len = (track * view / (view + max)).clamp(THUMB_MIN.min(track), THUMB_MAX.min(track));
    let at = (scrolled / max).clamp(0.0, 1.0);
    Some((THUMB_INSET + (track - len) * at, len))
}

/// `pane` (from [`scroll_y`], sized and filled) with a thin thumb floating
/// at its right edge while there is more than shows: 2 px wide and short,
/// over the rows, never a gutter. `grow`: the pane takes what its column
/// leaves (it is `flex_1().min_h_0()`); else it is as tall as it lets
/// itself be (a list with a `max_h`), shrinking when its column must.
pub fn with_thumb(pane: Stateful<Div>, handle: ScrollHandle, grow: bool, t: &Theme) -> Div {
    let color = c(t.ui.scroll_thumb);
    let paint = canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let view = handle.bounds();
            let max = f32::from(handle.max_offset().y);
            let scrolled = -f32::from(handle.offset().y);
            let Some((top, len)) = thumb(f32::from(view.size.height), max, scrolled) else {
                return;
            };
            let x = view.origin.x + view.size.width - px(THUMB_WIDTH + THUMB_INSET);
            let bounds = gpui::Bounds::new(
                point(x, view.origin.y + px(top)),
                size(px(THUMB_WIDTH), px(len)),
            );
            window.paint_quad(gpui::fill(bounds, color).corner_radii(px(THUMB_WIDTH / 2.0)));
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    let frame = div().relative().flex().flex_col().min_h_0();
    // its box's height too: in a box that is no flex box `flex_1` says nothing,
    // and the pane grew to its rows instead of scrolling
    let frame = if grow { frame.flex_1().h_full() } else { frame };
    frame.child(pane).child(paint)
}

#[cfg(test)]
mod tests {
    use super::{THUMB_INSET, THUMB_MAX, THUMB_MIN, chosen, in_view, thumb, tops_of};

    #[test]
    fn a_long_list_builds_the_rows_in_view_and_a_screen_either_side() {
        // a head 28 tall, then 10,000 rows of 48
        let tops = tops_of(std::iter::once(28.0).chain(std::iter::repeat_n(48.0, 10_000)));
        let end = tops[tops.len() - 1];
        // at the start: the head and three screens' rows, the rest below
        let (r, above, below) = in_view(&tops, 0.0, 480.0);
        assert_eq!(r.start, 0);
        assert_eq!(above, 0.0);
        assert!(r.len() < 40, "{r:?}");
        assert_eq!(above + (tops[r.end] - tops[r.start]) + below, end);
        // scrolled to the middle: a screen above and two below what shows
        let mid = 48.0 * 5_000.0;
        let (r, above, below) = in_view(&tops, mid, 480.0);
        assert!(tops[r.start] <= mid - 480.0 && tops[r.start + 1] > mid - 480.0);
        assert!(tops[r.end] >= mid + 960.0);
        assert_eq!(above, tops[r.start]);
        assert_eq!(above + (tops[r.end] - tops[r.start]) + below, end);
        // past the end (a list that got shorter): nothing below; the pane
        // scrolls back to its end at the next frame
        let (r, _, below) = in_view(&tops, end + 5_000.0, 480.0);
        assert_eq!(r.end, 10_001);
        assert_eq!(below, 0.0);
        assert!(in_view(&tops_of([]), 0.0, 480.0).0.is_empty());
    }

    /// A row above what shows scrolls to its top, one below to its
    /// bottom, one that shows stays.
    #[test]
    fn reveal_scrolls_by_as_little_as_shows_the_row() {
        use super::reveal_to;
        assert_eq!(reveal_to(100.0, 130.0, 200.0, 400.0), Some(100.0));
        assert_eq!(reveal_to(700.0, 730.0, 200.0, 400.0), Some(330.0));
        assert_eq!(reveal_to(300.0, 330.0, 200.0, 400.0), None);
        assert_eq!(reveal_to(300.0, 330.0, 0.0, 0.0), None, "not laid out yet");
    }

    #[test]
    fn the_thumb_is_short_and_runs_the_track() {
        assert_eq!(thumb(400.0, 0.0, 0.0), None, "everything shows");
        let track = 400.0 - 2.0 * THUMB_INSET;
        // half shows: short all the same, at the top, then at the bottom
        let (top, len) = thumb(400.0, 400.0, 0.0).unwrap();
        assert_eq!((top, len), (THUMB_INSET, THUMB_MAX));
        let (top, len) = thumb(400.0, 400.0, 400.0).unwrap();
        assert_eq!(top + len, THUMB_INSET + track);
        // halfway down, halfway along
        let (top, len) = thumb(400.0, 400.0, 200.0).unwrap();
        assert_eq!(top, THUMB_INSET + (track - len) / 2.0);
        // a long list: never shorter than the least
        let (_, len) = thumb(400.0, 100_000.0, 0.0).unwrap();
        assert_eq!(len, THUMB_MIN);
        // a short list that hardly scrolls: no longer than its pane
        let (_, len) = thumb(30.0, 5.0, 0.0).unwrap();
        assert!(len <= 30.0 - 2.0 * THUMB_INSET);
    }

    #[test]
    fn a_choice_is_the_one_flag_that_holds() {
        assert_eq!(chosen(&[false, true, false]), Some(1));
        assert_eq!(chosen(&[false, false]), None, "a mixed selection");
    }

    #[test]
    #[should_panic(expected = "a one-of choice with several chosen")]
    fn two_chosen_is_a_bug() {
        let _ = chosen(&[true, true]);
    }
}
