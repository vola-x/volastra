//! The motion showing in an extension's tab, drawn over its view: the caption chip at
//! the top left, Exaggeration ×1 | ×N (or what the view looks from) at the top right,
//! the labels at their points (the height against the start, the runs' names, the
//! forces, the angle, the CG and neutral point), and at the foot the playback bar (play
//! or pause, the name, the time, the trace with the part played, the rate, close) or,
//! along an axis that is not time, the scrubber (its zones, marks and thumb, the
//! readout under it). Also a panel's bound playhead (`Control::Playhead`: a report's
//! speed bar) and its playback (`Control::Playback`: a plot's Exaggeration and Playback
//! in its tool pane, which the bar and the corner then leave out). The bar fits between
//! the tool pane at the bottom left and the legends at the bottom right. Every click
//! and drag runs a `playback.*` command; the state is `extension_motion`'s. Theme
//! tokens only.

use crate::app_state::AppState;
use crate::assets::MONO;
use crate::controls::{Segment, Tone, segmented};
use crate::extension_motion::{Label, LabelTone, Place, Symbol, track};
use crate::extension_state::{ExtTab, format_value};
use crate::kit::{TextFit as _, Tooltip, c, float_shadow, ic};
use cad_extension::motion::{CameraHint, MotionTrack};
use cad_extension::protocol::{Control, PlaybackControl, PlayheadControl, Tone as NoteTone};
use cad_theme::{Rgba, Theme};
use cad_words::ui::extension_motion_views as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Div, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, PathBuilder, SharedString, StatefulInteractiveElement, Styled, Window, canvas,
    div, point, px,
};
use serde_json::{Value, json};
use std::rc::Rc;

/// Whether a panel showing binds the playback of the motion group
/// showing (`Control::Playback`, a plot's tool pane): its Exaggeration and
/// rates are there, so the bar and the corner leave them out.
pub fn bound_in_panel(tab: &ExtTab) -> bool {
    let Some(s) = &tab.motion.showing else {
        return false;
    };
    tab.view.controls().any(|c| match c {
        Control::Playback(p) => {
            crate::extension_motion::group_of(tab, &p.layer).as_deref() == Some(s.group.as_str())
        }
        _ => false,
    })
}

fn tone_rgba(t: &Theme, tone: LabelTone) -> Rgba {
    match tone {
        LabelTone::Accent => t.ui.accent,
        LabelTone::Muted => t.ui.text_muted,
        LabelTone::Strong => t.ui.text_strong,
        LabelTone::Good => t.ui.success,
        LabelTone::Warning => t.ui.warning,
        LabelTone::Error => t.ui.error,
    }
}

fn note_rgba(t: &Theme, tone: NoteTone) -> Rgba {
    match tone {
        NoteTone::Good => t.ui.success,
        NoteTone::Warning => t.ui.warning,
        NoteTone::Error => t.ui.error,
        NoteTone::Muted => t.ui.text_muted,
        NoteTone::Info => t.ui.accent,
    }
}

/// A rate as the bar says it: ¼×, ½×, 1×, 2×.
pub fn rate_label(r: f64) -> String {
    let named = [(0.125, "⅛"), (0.25, "¼"), (0.5, "½"), (0.75, "¾")];
    for (v, s) in named {
        if (r - v).abs() < 1e-9 {
            return format!("{s}×");
        }
    }
    format!("{}×", format_value(r, 2))
}

/// A place along the axis in its unit: "9.6 s", "9.8 m/s".
pub fn axis_text(v: f64, unit: &str) -> String {
    let d = if v.abs() < 100.0 { 1 } else { 0 };
    let s = format!("{v:.d$}", d = d as usize);
    if unit.is_empty() {
        s
    } else {
        format!("{s} {unit}")
    }
}

fn run(state: &Entity<AppState>, id: &'static str, args: Value, cx: &mut App) {
    state.update(cx, |s, cx| {
        s.run(id, args);
        cx.notify();
    });
}

fn chip(t: &Theme) -> Div {
    div()
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 4., 14.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// Everything the motion showing draws over the view.
pub fn overlays(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    w: f64,
    h: f64,
) -> Vec<AnyElement> {
    let t = &state.theme;
    let mut out = Vec::new();
    let Some(showing) = &tab.motion.showing else {
        return out;
    };
    let Some(main) = showing.layers.first().and_then(|id| track(tab, id)) else {
        return out;
    };
    let Some(head) = tab.motion.head() else {
        return out;
    };
    for l in &tab.motion.labels {
        if let Some(el) = label(t, tab, l, w, h) {
            out.push(el);
        }
    }
    // the caption at the top left (PlotsFlightOne: the tool pane stands at
    // the foot, under it); the bar beside the tool pane
    let left = 14.
        + if tab.view.settings.is_some() {
            // as wide as its edge was dragged
            crate::kit::dense_f(
                state
                    .settings
                    .tool_panels
                    .get(crate::settings::ToolPanel::Extension),
            ) + 14.
        } else {
            0.
        };
    out.push(caption(t, main, head.at, 14.).into_any_element());
    let bound = bound_in_panel(tab);
    let foot = if main.meta.is_time() {
        playback_bar(state_entity, t, &showing.layers[0], main, head, bound)
    } else {
        scrubber_bar(state_entity, t, &showing.layers[0], main, head)
    };
    // between the tool pane at the bottom left and the legends at the
    // bottom right (PlotsFlightOne): neither moves for it
    let right = 14.
        + match crate::extension_views::legend_column_width(tab) {
            w if w > 0.0 => w + 14.,
            _ => 0.,
        };
    out.push(
        div()
            .absolute()
            .left(px(left))
            .right(px(right))
            .bottom(px(14.))
            .child(foot)
            .into_any_element(),
    );
    out
}

/// A label at its point: words in its tone, or a marker's symbol.
fn label(t: &Theme, tab: &ExtTab, l: &Label, w: f64, h: f64) -> Option<AnyElement> {
    let (x, y) = tab.camera.project(l.at, w, h)?;
    if !(0.0..=w).contains(&x) || !(0.0..=h).contains(&y) {
        return None;
    }
    let (x, y) = (x as f32, y as f32);
    let color = tone_rgba(t, l.tone);
    if let Some(symbol) = l.symbol {
        let s = 16.0;
        let ring = c(t.ui.text_strong);
        let ground = c(t.cad.viewport_bg_bottom);
        let accent = c(t.ui.accent);
        let glyph = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let (cx0, cy0) = (
                    f32::from(b.origin.x) + s / 2.0,
                    f32::from(b.origin.y) + s / 2.0,
                );
                let r = s / 2.0 - 1.5;
                let at = |a: f32, rr: f32| point(px(cx0 + rr * a.cos()), px(cy0 + rr * a.sin()));
                match symbol {
                    Symbol::Cg => {
                        // the roundel: a ring, two quarters filled
                        let mut disc = PathBuilder::fill();
                        disc.move_to(at(0.0, r));
                        for k in 1..=32 {
                            disc.line_to(at(k as f32 / 32.0 * std::f32::consts::TAU, r));
                        }
                        disc.close();
                        if let Ok(p) = disc.build() {
                            window.paint_path(p, ground);
                        }
                        for q in [0usize, 2] {
                            let mut f = PathBuilder::fill();
                            f.move_to(point(px(cx0), px(cy0)));
                            for k in 0..=8 {
                                let a = (q as f32 + k as f32 / 8.0) * std::f32::consts::FRAC_PI_2
                                    - std::f32::consts::FRAC_PI_2;
                                f.line_to(at(a, r));
                            }
                            f.close();
                            if let Ok(p) = f.build() {
                                window.paint_path(p, ring);
                            }
                        }
                        let mut o = PathBuilder::stroke(px(1.5));
                        o.move_to(at(0.0, r));
                        for k in 1..=32 {
                            o.line_to(at(k as f32 / 32.0 * std::f32::consts::TAU, r));
                        }
                        if let Ok(p) = o.build() {
                            window.paint_path(p, ring);
                        }
                    }
                    Symbol::Diamond => {
                        let mut d = PathBuilder::stroke(px(2.0));
                        let rr = r - 1.0;
                        d.move_to(point(px(cx0), px(cy0 - rr)));
                        d.line_to(point(px(cx0 + rr), px(cy0)));
                        d.line_to(point(px(cx0), px(cy0 + rr)));
                        d.line_to(point(px(cx0 - rr), px(cy0)));
                        d.close();
                        if let Ok(p) = d.build() {
                            window.paint_path(p, accent);
                        }
                    }
                }
            },
        )
        .size(px(s));
        // the symbol on its point, its name under it and to its right
        // (clear of lines through the point)
        let mut el = div()
            .absolute()
            .left(px(x - s / 2.0))
            .top(px(y - s / 2.0))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(2.))
            .child(glyph);
        if !l.text.is_empty() {
            el = el.child(
                div()
                    .ml(px(s / 2.0 + 4.0))
                    .text_size(px(10.5))
                    .text_color(c(t.ui.text_muted))
                    .grows_to_text()
                    .child(l.text.clone()),
            );
        }
        return Some(el.into_any_element());
    }
    let text = div()
        .text_size(px(11.5))
        .text_color(c(color))
        .grows_to_text()
        .child(l.text.clone());
    Some(match l.place {
        Place::Right | Place::On => div()
            .absolute()
            .left(px(x))
            .top(px(y - 9.0))
            .h(px(18.))
            .flex()
            .items_center()
            .child(text)
            .into_any_element(),
        Place::Left => div()
            .absolute()
            .left(px(x - 240.0))
            .top(px(y - 9.0))
            .w(px(240.))
            .h(px(18.))
            .flex()
            .items_center()
            .justify_end()
            .child(text)
            .into_any_element(),
        Place::Below => div()
            .absolute()
            .left(px(x - 160.0))
            .top(px(y))
            .w(px(320.))
            .flex()
            .justify_center()
            .child(text)
            .into_any_element(),
    })
}

/// The chip at the top left: the motion's name and the report's words;
/// along a scrubbed axis, the value in its zone's colour.
fn caption(t: &Theme, m: &MotionTrack, at: f64, left: f32) -> Div {
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(10.))
        .py(px(6.))
        .max_w(px(320.));
    let (title, color) = if m.meta.is_time() {
        let cap = m.meta.caption.as_ref();
        (
            cap.map_or(m.meta.title.clone(), |c| c.title.clone()),
            cap.map_or(t.ui.text_strong, |c| match c.tone {
                NoteTone::Info => t.ui.text_strong,
                tone => note_rgba(t, tone),
            }),
        )
    } else {
        // the value and its zone's words, in its colour (PlotsFlightOne)
        let value = axis_text(at, &m.meta.axis.unit);
        (
            match m
                .zone(at)
                .map(|z| z.label.as_str())
                .filter(|l| !l.is_empty())
            {
                Some(z) => words::value_zone(&value, &z).to_string(),
                None => value,
            },
            m.zone(at)
                .map_or(t.ui.text_strong, |z| note_rgba(t, z.tone)),
        )
    };
    col = col.child(
        div()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(color))
            .child(title),
    );
    let mut lines: Vec<String> = Vec::new();
    // along a scrubbed axis, what it does there first (the readout the
    // scrubber had under it)
    if !m.meta.is_time()
        && let Some(l) = m.line(at)
    {
        lines.push(l.to_owned());
    }
    lines.extend(
        m.meta
            .caption
            .as_ref()
            .map(|c| c.lines.clone())
            .unwrap_or_default(),
    );
    if let Some(n) = m.note(at) {
        lines.push(n.to_owned());
    }
    for l in lines {
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(l),
        );
    }
    div()
        .absolute()
        .left(px(left))
        .top(px(14.))
        .child(chip(t).child(col))
}

/// The chip at the top right of the motion showing, if it has one: the
/// viewport puts it under the display controls. While a
/// panel binds its playback, only the part's drawn scale.
pub fn corner_chip(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
) -> Option<AnyElement> {
    let showing = tab.motion.showing.as_ref()?;
    let main = showing.layers.first().and_then(|id| track(tab, id))?;
    let head = tab.motion.head()?;
    corner(
        state_entity,
        &state.theme,
        main,
        head,
        showing.scale,
        bound_in_panel(tab),
    )
}

/// The chip at the top right: Exaggeration ×1 | ×N with the part's drawn scale,
/// or what the view looks from and what to drag.
fn corner(
    state_entity: &Entity<AppState>,
    t: &Theme,
    m: &MotionTrack,
    head: &crate::extension_motion::Playhead,
    scale: f64,
    bound: bool,
) -> Option<AnyElement> {
    let muted = |s: String| {
        div()
            .text_size(px(12.))
            .text_color(c(t.ui.text_muted))
            .grows_to_text()
            .child(s)
    };
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .pl(px(10.))
        .pr(px(4.))
        .py(px(4.))
        .min_h(px(32.));
    let mut any = false;
    if bound {
        if scale > 1.0 {
            row = row.pr(px(10.)).child(muted(
                words::part_drawn_scale_larger(format_value(scale, 0)).to_string(),
            ));
            any = true;
        }
    } else if !m.meta.is_time() {
        let from = match m.meta.camera {
            Some(CameraHint::Right) => words::SEEN_FROM_THE_RIGHT.text(),
            Some(CameraHint::Behind) => words::SEEN_FROM_BEHIND.text(),
            Some(CameraHint::Above) => words::SEEN_FROM_ABOVE.text(),
            Some(CameraHint::Side) => words::SEEN_FROM_THE_SIDE.text(),
            None => "",
        };
        let what = m
            .meta
            .axis
            .label
            .clone()
            .unwrap_or_else(|| m.meta.axis.quantity.clone());
        let words = if from.is_empty() {
            words::drag_the_what(&what).to_string()
        } else {
            words::from_drag_the_what(&from, &what).to_string()
        };
        row = row.pr(px(10.)).child(muted(words));
        any = true;
    } else {
        if let Some(x) = &m.meta.exaggerated {
            let st = state_entity.clone();
            let n = x.factor;
            row = row
                .child(muted(words::EXAGGERATION.text().into()))
                .child(segmented(
                    "motion-factor",
                    t,
                    Tone::Subtle,
                    vec![
                        Segment::new(1usize, "×1").tip(words::THE_MOTION_AS_IT_IS.text()),
                        Segment::new(2usize, format!("×{}", format_value(n, 1)))
                            .tip(words::THE_MOTION_MADE_LARGER_SO_IT.text()),
                    ],
                    Some(&if head.exaggerated { 2usize } else { 1 }),
                    move |k, _, cx| {
                        let f = if k == 2 { n } else { 1.0 };
                        run(&st, "playback.motion", json!({ "factor": f }), cx)
                    },
                ));
            any = true;
        }
        if scale > 1.0 {
            row = row.child(muted(
                words::part_drawn_scale_larger(format_value(scale, 0)).to_string(),
            ));
            if m.meta.exaggerated.is_none() {
                row = row.pr(px(10.));
            }
            any = true;
        }
    }
    any.then(|| chip(t).child(row).into_any_element())
}

// ------------------------------------------------------- dragging a track

thread_local! {
    /// The track being dragged, by id: one at a time.
    static HELD: std::cell::RefCell<Option<SharedString>> = const { std::cell::RefCell::new(None) };
}

fn held(id: &SharedString) -> bool {
    HELD.with(|h| h.borrow().as_ref() == Some(id))
}

fn hold(id: Option<SharedString>) {
    HELD.with(|h| *h.borrow_mut() = id);
}

/// A track along the axis that a press, a drag and a release move the
/// playhead on (`playback.scrub`, `done` on the release); `layer` names
/// a group not showing (a bound control).
pub(crate) fn scrub_area(
    state: &Entity<AppState>,
    id: SharedString,
    layer: Option<String>,
    (lo, hi): (f64, f64),
    body: Div,
) -> gpui::Stateful<Div> {
    let bounds: Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>> = Default::default();
    let probe = {
        let bounds = bounds.clone();
        canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    };
    let at = {
        let bounds = bounds.clone();
        move |x: gpui::Pixels| -> Option<f64> {
            let b = bounds.get()?;
            let w = f32::from(b.size.width).max(1.0);
            let f = (f32::from(x - b.origin.x) / w).clamp(0.0, 1.0) as f64;
            Some(lo + f * (hi - lo))
        }
    };
    let send = {
        let state = state.clone();
        let layer = layer.clone();
        Rc::new(move |v: f64, done: bool, cx: &mut App| {
            let mut args = json!({ "at": v, "done": done });
            if let Some(l) = &layer {
                args["layer"] = json!(l);
            }
            run(&state, "playback.scrub", args, cx);
        })
    };
    body.id(id.clone())
        .relative()
        .cursor(gpui::CursorStyle::PointingHand)
        .child(probe)
        .on_mouse_down(MouseButton::Left, {
            let (id, at, send) = (id.clone(), at.clone(), send.clone());
            move |ev, _, cx| {
                cx.stop_propagation();
                hold(Some(id.clone()));
                if let Some(v) = at(ev.position.x) {
                    send(v, false, cx);
                }
            }
        })
        .on_mouse_move_all({
            let (id, at, send) = (id.clone(), at.clone(), send.clone());
            move |ev, phase, _, _, cx| {
                if phase != gpui::DispatchPhase::Bubble
                    || !held(&id)
                    || ev.pressed_button != Some(MouseButton::Left)
                {
                    return;
                }
                if let Some(v) = at(ev.position.x) {
                    send(v, false, cx);
                }
            }
        })
        .on_mouse_up(MouseButton::Left, {
            let (id, at, send) = (id.clone(), at.clone(), send.clone());
            move |ev, _, cx| {
                if held(&id) {
                    hold(None);
                    if let Some(v) = at(ev.position.x) {
                        send(v, true, cx);
                    }
                }
            }
        })
        .on_mouse_up_out(MouseButton::Left, {
            let (id, at, send) = (id, at, send);
            move |ev, _, cx| {
                if held(&id) {
                    hold(None);
                    if let Some(v) = at(ev.position.x) {
                        send(v, true, cx);
                    }
                }
            }
        })
}

// ------------------------------------------------------- the playback bar

/// The trace along the bar: the whole of it faint, the part played in the
/// accent, the playhead, the marks.
fn trace_canvas(t: &Theme, m: &MotionTrack, at: f64) -> AnyElement {
    let (lo, hi) = (m.start(), m.end());
    let values: Vec<[f64; 2]> = match m.trace(0) {
        Some(v) => {
            let stride = (v.len() / 480).max(1);
            m.axis
                .iter()
                .zip(v)
                .step_by(stride)
                .map(|(x, y)| [*x, *y])
                .collect()
        }
        None => Vec::new(),
    };
    let marks: Vec<f64> = m.meta.marks.iter().map(|k| k.at).collect();
    let (faint, lit, head, mark) = (
        c(t.ui.border_strong),
        c(t.ui.accent),
        c(t.ui.text_strong),
        c(t.ui.warning.with_alpha(0.6)),
    );
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (bx, by) = (f64::from(b.origin.x), f64::from(b.origin.y));
            let (bw, bh) = (f64::from(b.size.width), f64::from(b.size.height));
            let sx = |x: f64| bx + (x - lo) / (hi - lo).max(1e-12) * bw;
            let (mut y0, mut y1) = (f64::MAX, f64::MIN);
            for p in &values {
                y0 = y0.min(p[1]);
                y1 = y1.max(p[1]);
            }
            let span = (y1 - y0).max(1e-9);
            let sy = |y: f64| by + 3.0 + (bh - 6.0) * (1.0 - (y - y0) / span);
            let line = |upto: f64, width: f32, color: gpui::Hsla, window: &mut Window| {
                let mut path = PathBuilder::stroke(px(width));
                let mut started = false;
                let mut last: Option<[f64; 2]> = None;
                for p in values.iter().filter(|p| p[0] <= upto) {
                    let q = point(px(sx(p[0]) as f32), px(sy(p[1]) as f32));
                    if started {
                        path.line_to(q);
                    } else {
                        path.move_to(q);
                        started = true;
                    }
                    last = Some(*p);
                }
                if started && let Ok(p) = path.build() {
                    window.paint_path(p, color);
                }
                last
            };
            if !values.is_empty() {
                line(f64::MAX, 1.2, faint, window);
                line(at, 1.8, lit, window);
            } else {
                // no trace: a plain track
                let mut g = PathBuilder::stroke(px(2.0));
                g.move_to(point(px(bx as f32), px((by + bh / 2.0) as f32)));
                g.line_to(point(px((bx + bw) as f32), px((by + bh / 2.0) as f32)));
                if let Ok(p) = g.build() {
                    window.paint_path(p, faint);
                }
                let mut g = PathBuilder::stroke(px(2.0));
                g.move_to(point(px(bx as f32), px((by + bh / 2.0) as f32)));
                g.line_to(point(px(sx(at) as f32), px((by + bh / 2.0) as f32)));
                if let Ok(p) = g.build() {
                    window.paint_path(p, lit);
                }
            }
            for k in &marks {
                let x = sx(*k) as f32;
                let mut g = PathBuilder::stroke(px(1.5));
                g.move_to(point(px(x), px(by as f32)));
                g.line_to(point(px(x), px((by + bh) as f32)));
                if let Ok(p) = g.build() {
                    window.paint_path(p, mark);
                }
            }
            // the playhead
            let x = sx(at) as f32;
            let mut g = PathBuilder::stroke(px(2.0));
            g.move_to(point(px(x), px(by as f32 - 2.0)));
            g.line_to(point(px(x), px((by + bh) as f32 + 2.0)));
            if let Ok(p) = g.build() {
                window.paint_path(p, head);
            }
        },
    )
    .size_full()
    .into_any_element()
}

/// The playback bar: pause or play, Restart (from the start, playing, whatever it was doing), the name and the time, the trace with the part played (drag it to scrub), the
/// end, the rate, close.
fn playback_bar(
    state_entity: &Entity<AppState>,
    t: &Theme,
    layer: &str,
    m: &MotionTrack,
    head: &crate::extension_motion::Playhead,
    bound: bool,
) -> AnyElement {
    let unit = m.meta.axis.unit.clone();
    let (at, end) = (head.at, m.end());
    let st = state_entity.clone();
    let play = div()
        .id("playback-toggle")
        .flex_none()
        .size(px(30.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.accent))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(ic(
            if head.playing { "pause" } else { "play" },
            12.,
            t.ui.accent_fg,
        ))
        .on_click(move |_, _, cx| run(&st, "playback.toggle", Value::Null, cx));
    let st = state_entity.clone();
    let theme = t.clone();
    let restart = div()
        .id("playback-restart")
        .flex_none()
        .size(px(30.))
        .rounded(crate::kit::radius(8.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .active(|s| s.bg(c(t.ui.bg_selected)))
        .child(ic("restart", 14., t.ui.text))
        .tooltip(move |_, cx| Tooltip::view(words::RESTART.text(), None, &theme, cx))
        .on_click(move |_, _, cx| run(&st, "playback.restart", Value::Null, cx));
    let mono = |s: String, color: Rgba| {
        div()
            .flex_none()
            .font_family(MONO)
            .text_size(px(12.))
            .text_color(c(color))
            .child(s)
    };
    // a long title ends in …, leaving the trace its room
    let name = div()
        .flex_none()
        .max_w(px(240.))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .truncate()
                .child(m.meta.title.clone()),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .grows_to_text()
                .child(words::unit_of_end(format_value(end, 1), &axis_text(at, &unit)).to_string()),
        );
    let trace = scrub_area(
        state_entity,
        "playback-trace".into(),
        None,
        (m.start(), end),
        div().flex_1().min_w(px(80.)).h(px(30.)),
    )
    .child(trace_canvas(t, m, at));
    let choices = m.meta.playback.choices();
    let chosen = choices.iter().position(|r| (r - head.rate).abs() < 1e-9);
    let st = state_entity.clone();
    let rates = segmented(
        "playback-rate",
        t,
        Tone::Subtle,
        choices
            .iter()
            .enumerate()
            .map(|(i, r)| Segment::new(i, rate_label(*r)))
            .collect(),
        chosen.as_ref(),
        {
            let choices = choices.clone();
            move |i, _, cx| {
                if let Some(r) = choices.get(i) {
                    run(&st, "playback.rate", json!({ "rate": r }), cx);
                }
            }
        },
    )
    .flex_none();
    let st = state_entity.clone();
    let close = div()
        .id("playback-close")
        .flex_none()
        .size(px(24.))
        .rounded(crate::kit::radius(6.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic("x", 12., t.ui.text_muted))
        .on_click(move |_, _, cx| run(&st, "playback.close", Value::Null, cx));
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .py(px(8.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 20.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .id(SharedString::from(format!("playback-{layer}")))
        .child(play)
        .child(restart)
        .child(name)
        .child(mono(axis_text(at, &unit), t.ui.text_strong))
        .child(trace)
        .child(mono(axis_text(end, &unit), t.ui.text_muted))
        // a plot's tool pane has its rates; selecting another hides it
        .when(!bound, |d| d.child(rates).child(close))
        .into_any_element()
}

// ------------------------------------------------------------ the scrubber

/// The scrubber's track: its zones as bands, the thumb, the marks'
/// labels under (and over) it. `compact`: a panel's, a little smaller.
fn scrub_track(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &str,
    layer: Option<String>,
    m: &MotionTrack,
    at: f64,
    compact: bool,
) -> AnyElement {
    let (lo, hi) = (m.start(), m.end());
    let frac = |v: f64| ((v - lo) / (hi - lo).max(1e-12)).clamp(0.0, 1.0) as f32;
    let band_top = 16.;
    let mut bands = div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(band_top))
        .h(px(6.))
        .rounded(px(3.))
        .overflow_hidden()
        .bg(c(t.ui.bg_base));
    if let Some(s) = &m.meta.scrubber {
        for z in &s.zones {
            let (a, b) = (frac(z.from), frac(z.to));
            if b <= a {
                continue;
            }
            bands = bands.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(gpui::relative(a))
                    .w(gpui::relative(b - a))
                    .bg(c(note_rgba(t, z.tone).with_alpha(0.55))),
            );
        }
    }
    let knob = if compact { 14. } else { 16. };
    let mut area = div().h(px(46.)).child(bands).child(
        div()
            .absolute()
            .left(gpui::relative(frac(at)))
            .ml(px(-knob / 2.0))
            .top(px(band_top + 3.0 - knob / 2.0))
            .size(px(knob))
            .rounded_full()
            .bg(c(t.ui.text_strong))
            .border_3()
            .border_color(c(t.ui.accent)),
    );
    // marks' names under the track, over it where one would run into the
    // one before
    let mut marks: Vec<&cad_extension::motion::Mark> = m.meta.marks.iter().collect();
    marks.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut last_below: Option<f32> = None;
    for mk in marks {
        let x = frac(mk.at);
        let below = last_below.is_none_or(|b| x - b > 0.12);
        if below {
            last_below = Some(x);
        }
        let color = note_rgba(t, mk.tone);
        let text = format!("{} {}", mk.label, format_value(mk.at, 1));
        area = area.child(
            div()
                .absolute()
                .left(gpui::relative(x))
                .top(px(band_top - 3.0))
                .w(px(2.))
                .h(px(12.))
                .bg(c(color)),
        );
        // centred on its place: a box either side of it
        area = area.child(
            div()
                .absolute()
                .left(gpui::relative(x))
                .ml(px(-80.))
                .w(px(160.))
                .when(below, |d| d.top(px(band_top + 11.0)))
                .when(!below, |d| d.top(px(band_top - 17.0)))
                .flex()
                .justify_center()
                .text_size(px(11.))
                .text_color(c(color))
                .grows_to_text()
                .child(text),
        );
    }
    scrub_area(
        state_entity,
        SharedString::from(format!("scrub-{id}")),
        layer,
        (lo, hi),
        area.flex_1().min_w(px(80.)),
    )
    .into_any_element()
}

/// The speed scrubber at the view's foot: Play (through the axis from
/// its start) or Pause, its name, the value; under them the track with
/// its zones, marks and thumb. What it does at the value is the
/// caption's.
fn scrubber_bar(
    state_entity: &Entity<AppState>,
    t: &Theme,
    layer: &str,
    m: &MotionTrack,
    head: &crate::extension_motion::Playhead,
) -> AnyElement {
    let at = head.at;
    let name = m
        .meta
        .axis
        .label
        .clone()
        .unwrap_or_else(|| m.meta.title.clone());
    let value = div()
        .flex_none()
        .flex()
        .items_baseline()
        .font_family(MONO)
        .child(
            div()
                .text_size(px(15.))
                .text_color(c(t.ui.text_strong))
                .child(cad_words::Shown::new(format!("{at:.1}")).to_string()),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(format!(" {}", m.meta.axis.unit)),
        );
    let st = state_entity.clone();
    let theme = t.clone();
    let what = cad_words::lowered(&name);
    let tip = if head.playing {
        words::PAUSE.text().to_owned()
    } else {
        words::play_through_the_what_s(&what).to_string()
    };
    let play = div()
        .id("playback-toggle")
        .flex_none()
        .size(px(26.))
        .rounded(crate::kit::radius(7.))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(c(theme.ui.bg_hover)))
        .child(ic(
            if head.playing { "pause" } else { "play" },
            10.,
            t.ui.accent,
        ))
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .on_click(move |_, _, cx| run(&st, "playback.toggle", Value::Null, cx));
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(12.))
        .pt(px(8.))
        .pb(px(4.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(float_shadow(t, 6., 20.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(play)
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .text_color(c(t.ui.text_strong))
                        .child(name),
                )
                .child(value),
        )
        .child(
            div()
                .flex()
                .child(scrub_track(state_entity, t, layer, None, m, at, false)),
        )
        .into_any_element()
}

/// `Control::Playback`: the motion's Exaggeration (×1 or its ×N, where it
/// has one) and its rates, each a row of the panel, bound to its group's
/// playhead as the bar's were (`playback.motion`, `playback.rate`).
pub fn playback_control(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    p: &PlaybackControl,
) -> AnyElement {
    let t = &state.theme;
    let Some(m) = track(tab, &p.layer) else {
        return div().into_any_element();
    };
    let head =
        crate::extension_motion::group_of(tab, &p.layer).and_then(|g| tab.motion.heads.get(&g));
    let (exaggerated, rate) = head.map_or((false, m.meta.playback.first_rate()), |h| {
        (h.exaggerated, h.rate)
    });
    let mut col = div().flex().flex_col().gap(crate::kit::dense(6.));
    if let Some(x) = &m.meta.exaggerated {
        let st = state_entity.clone();
        let layer = p.layer.clone();
        let n = x.factor;
        col = col.child(crate::extension_views::labelled(
            t,
            words::EXAGGERATION.text(),
            segmented(
                SharedString::from(format!("motion-factor-{}", p.layer)),
                t,
                Tone::Subtle,
                vec![
                    Segment::new(1usize, "1×").tip(words::THE_MOTION_AS_IT_IS.text()),
                    Segment::new(2usize, format!("{}×", format_value(n, 1)))
                        .tip(words::THE_MOTION_MADE_LARGER_SO_IT.text()),
                ],
                Some(&if exaggerated { 2usize } else { 1 }),
                move |k, _, cx| {
                    let f = if k == 2 { n } else { 1.0 };
                    run(
                        &st,
                        "playback.motion",
                        json!({ "factor": f, "layer": layer }),
                        cx,
                    )
                },
            )
            .flex_1()
            .into_any_element(),
        ));
    }
    let choices = m.meta.playback.choices();
    let chosen = choices.iter().position(|r| (r - rate).abs() < 1e-9);
    let st = state_entity.clone();
    let layer = p.layer.clone();
    col = col.child(crate::extension_views::labelled(
        t,
        words::PLAYBACK.text(),
        segmented(
            SharedString::from(format!("playback-rate-{}", p.layer)),
            t,
            Tone::Subtle,
            choices
                .iter()
                .enumerate()
                .map(|(i, r)| Segment::new(i, rate_label(*r)))
                .collect(),
            chosen.as_ref(),
            {
                let choices = choices.clone();
                move |i, _, cx| {
                    if let Some(r) = choices.get(i) {
                        run(
                            &st,
                            "playback.rate",
                            json!({ "rate": r, "layer": layer }),
                            cx,
                        );
                    }
                }
            },
        )
        .flex_1()
        .into_any_element(),
    ));
    col.into_any_element()
}

// --------------------------------------------------- a panel's bound bar

/// Where a motion layer's playhead stands (its group's, shown or not):
/// the head's place, else the track's first value; None without the
/// layer (a panel's scale or chart bound to it).
pub(crate) fn bound_at(tab: &ExtTab, layer: &str) -> Option<f64> {
    let m = track(tab, layer)?;
    Some(
        crate::extension_motion::group_of(tab, layer)
            .and_then(|g| tab.motion.heads.get(&g))
            .map_or(m.first(), |h| h.at),
    )
}

/// `Control::Playhead`: the layer's scrubber (or, along time, its trace)
/// in a panel, bound to the same playhead as the view's; dragging it is
/// `playback.scrub {layer}`, which also shows a motion closed.
pub fn playhead_control(
    state_entity: &Entity<AppState>,
    state: &AppState,
    tab: &ExtTab,
    p: &PlayheadControl,
) -> AnyElement {
    let t = &state.theme;
    let mut col = div().flex().flex_col().gap(crate::kit::dense(4.));
    if let Some(l) = &p.label {
        col = col.child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_muted))
                .child(l.clone()),
        );
    }
    let Some(m) = track(tab, &p.layer) else {
        return col
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_faint))
                    .child(words::NOT_READY_YET.text()),
            )
            .into_any_element();
    };
    let at = crate::extension_motion::group_of(tab, &p.layer)
        .and_then(|g| tab.motion.heads.get(&g))
        .map_or(m.first(), |h| h.at);
    let bar = if m.meta.is_time() {
        scrub_area(
            state_entity,
            SharedString::from(format!("bound-{}", p.layer)),
            Some(p.layer.clone()),
            (m.start(), m.end()),
            div().w_full().h(px(30.)),
        )
        .child(trace_canvas(t, m, at))
        .into_any_element()
    } else {
        scrub_track(
            state_entity,
            t,
            &format!("bound-{}", p.layer),
            Some(p.layer.clone()),
            m,
            at,
            true,
        )
    };
    col.child(div().flex().child(bar))
        .child(
            div()
                .flex()
                .font_family(MONO)
                .text_size(px(11.))
                .text_color(c(t.ui.text_muted))
                .child(axis_text(m.start(), ""))
                .child(div().flex_1())
                .child(axis_text(m.end(), &m.meta.axis.unit)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_and_places_read_as_the_bar_says_them() {
        assert_eq!(rate_label(0.5), "½×");
        assert_eq!(rate_label(0.25), "¼×");
        assert_eq!(rate_label(1.0), "1×");
        assert_eq!(rate_label(2.0), "2×");
        assert_eq!(rate_label(1.5), "1.5×");
        assert_eq!(axis_text(9.6, "s"), "9.6 s");
        assert_eq!(axis_text(9.8, "m/s"), "9.8 m/s");
        assert_eq!(axis_text(120.0, "s"), "120 s");
    }
}
