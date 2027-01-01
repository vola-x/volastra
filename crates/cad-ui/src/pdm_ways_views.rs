//! Imbrex's ways in and out, drawn: the three figures, the three ways in
//! (the Imbrex tab while not connected, Get Started's step 4), Settings ›
//! Imbrex while not connected, the guided dialog every way in and out is
//! drawn in, and Disconnect…. Views only: the state and commands are
//! `pdm_ways`.

use crate::app_state::AppState;
use crate::kit::{c, command, ic};
use crate::pdm_marks::{Btn, btn, btn_off};
use crate::pdm_ways::{Host, Way};
use cad_brand::pdm;
use cad_theme::{Rgba, Theme};
use cad_words::ui::pdm_ways_views as words;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px, svg,
};
use serde_json::json;

// ---------------------------------------------------------------- figures

/// The sizes `scripts/ruled-art.py` writes each figure at (points).
const SCROLL: &[u32] = &[116, 104, 52, 44];
const AMPHORA: &[u32] = &[116, 112, 104, 64, 52];
const THOLOS: &[u32] = &[116, 112, 104, 64, 52];

/// The drawing made for the size nearest `px` (one a little larger
/// scaled down, else the largest): its lines keep their weight.
fn nearest(sizes: &[u32], px: f32) -> u32 {
    let want = px.round() as u32;
    sizes
        .iter()
        .copied()
        .filter(|s| *s >= want)
        .min()
        .unwrap_or_else(|| sizes.iter().copied().max().unwrap_or(want))
}

/// A way's colour (`pdm.invite`, `pdm.host_local`, `pdm.host_cloud`).
pub(crate) fn tint(t: &Theme, way: Way) -> Rgba {
    match way {
        Way::Join => t.pdm.invite,
        Way::Local => t.pdm.host_local,
        Way::Cloud => t.pdm.host_cloud,
    }
}

/// A way's figure, `size` points square: the scroll, the storage jar, the
/// round temple on a cloud with the sun behind it, ruled as an engraver would
/// (`scripts/ruled-art.py`). Each in its way's colour: filled with the lighter
/// of it and the plate's, its lines in the darker, so it is a positive in a
/// light theme and a dark one; the sun `ornament.dot`.
pub(crate) fn figure(t: &Theme, way: Way, size: f32) -> Div {
    let (fill, line) = crate::start_page::two_tones(tint(t, way), t.ui.bg_surface);
    let layer = |path: String, colour: Rgba| {
        svg()
            .path(SharedString::from(path))
            .absolute()
            .top_0()
            .left_0()
            .size(px(size))
            .text_color(c(colour))
    };
    let (name, sizes, sun) = match way {
        Way::Join => ("scroll", SCROLL, false),
        Way::Local => ("amphora", AMPHORA, false),
        Way::Cloud => ("tholos", THOLOS, true),
    };
    let base = format!("start/{name}-{}", nearest(sizes, size));
    let mut el = div().relative().size(px(size)).flex_none();
    // the sun first: the temple stands in front of it
    if sun {
        el = el.child(layer(format!("{base}.dot.svg"), t.ornament.dot));
    }
    el.child(layer(format!("{base}.sil.svg"), fill))
        .child(layer(format!("{base}.line.svg"), line))
}

/// Imbrex's mark, as the start page draws it.
pub(crate) fn oculus(t: &Theme, size: f32, line: Rgba, dot: Rgba) -> Div {
    let layer = |path: &'static str, colour: Rgba| {
        svg()
            .path(SharedString::from(path))
            .absolute()
            .top_0()
            .left_0()
            .size(px(size))
            .text_color(c(colour))
    };
    let _ = t;
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(layer("start/pdm-mark.line.svg", line))
        .child(layer("start/pdm-mark.dot.svg", dot))
}

/// A server's figure: where it runs.
pub(crate) fn host_figure(t: &Theme, host: Host, size: f32) -> Div {
    figure(t, Way::from(host), size)
}

// -------------------------------------------------------- the server's card

/// Where a server runs, as its card says it over the organisation.
pub(crate) fn where_words(host: Host) -> &'static str {
    match host {
        Host::Local => words::ON_THIS_COMPUTER.text(),
        Host::Network => words::ON_YOUR_NETWORK.text(),
        Host::Cloud => words::IN_THE_CLOUD.text(),
    }
}

/// A cell under the server's card (`.cell`): what it is, its value, and a
/// line under that.
pub(crate) struct Cell {
    pub name: String,
    pub value: AnyElement,
    pub line: Option<String>,
}

/// A cell's value in words.
pub(crate) fn cell_words(t: &Theme, text: impl Into<String>) -> AnyElement {
    div()
        .min_w_0()
        .truncate()
        .text_size(px(13.))
        .text_color(c(t.ui.text_strong))
        .child(text.into())
        .into_any_element()
}

/// A chip saying how a thing is (`.chip`): Connected, Running.
pub(crate) fn chip(text: &str, fg: Rgba, bg: Rgba) -> Div {
    div()
        .h(px(22.))
        .px(px(9.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded(px(11.))
        .bg(c(bg))
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(fg))
        .child(div().size(px(6.)).rounded(px(3.)).bg(c(fg)))
        .child(text.to_owned())
}

/// The server's card (`big` on the Server page): its figure, where it runs in the figure's colour, the
/// organisation, a line under it (the address, in mono, or a sentence),
/// how it is (`chip`), a button at the right, and the cells under it.
/// `dim` is a server that cannot be used now.
pub(crate) struct Card {
    pub host: Host,
    pub org: String,
    pub sub: String,
    pub sub_mono: bool,
    pub chip: Option<AnyElement>,
    pub right: Option<AnyElement>,
    pub cells: Vec<Cell>,
    /// A sentence under the card in place of the cells (out of date: both
    /// versions).
    pub line: Option<String>,
    pub dim: bool,
    pub big: bool,
}

pub(crate) fn server_card(t: &Theme, card: Card) -> Div {
    let Card {
        host,
        org,
        sub,
        sub_mono,
        chip,
        right,
        cells,
        line,
        dim,
        big,
    } = card;
    let way = Way::from(host);
    let mut fig = host_figure(t, host, if big { 112. } else { 64. });
    if dim {
        fig = fig.opacity(0.55);
    }
    let mut sub_el = div()
        .mt(px(if big { 4. } else { 2. }))
        .text_size(px(if big { 13. } else { 12. }))
        .text_color(c(t.ui.text_muted))
        .min_w_0()
        .truncate()
        .child(sub);
    if sub_mono {
        sub_el = sub_el.font_family(crate::assets::MONO);
    }
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(if big { 12.5 } else { 11.5 }))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(tint(t, way)))
                .child(where_words(host)),
        )
        .child(
            div()
                .mt(px(1.))
                .text_size(px(if big { 24. } else { 17. }))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(if dim { t.ui.text } else { t.ui.text_strong }))
                .min_w_0()
                .truncate()
                .child(org),
        )
        .child(sub_el);
    let mut top = div()
        .flex()
        .items_center()
        .gap(px(if big { 24. } else { 16. }))
        .py(px(if big { 22. } else { 16. }))
        .px(px(if big { 24. } else { 18. }))
        .child(fig)
        .child(words);
    // the big card stacks its chip over its button
    top = if big {
        top.child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(10.))
                .children(chip)
                .children(right),
        )
    } else {
        top.children(chip).children(right)
    };
    let mut el = div()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .overflow_hidden()
        .child(top);
    if !cells.is_empty() {
        let mut grid = div().flex().border_t_1().border_color(c(t.ui.border));
        for (i, cell) in cells.into_iter().enumerate() {
            let mut el = div()
                .flex_1()
                .min_w_0()
                .py(px(11.))
                .px(px(18.))
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_muted))
                        .child(cell.name),
                )
                .child(cell.value)
                .children(cell.line.map(|l| {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(l)
                }));
            if i > 0 {
                el = el.border_l_1().border_color(c(t.ui.border));
            }
            grid = grid.child(el);
        }
        el = el.child(grid);
    }
    if let Some(line) = line {
        el = el.child(
            div()
                .py(px(12.))
                .px(px(18.))
                .border_t_1()
                .border_color(c(t.ui.border))
                .text_size(px(13.))
                .text_color(c(t.ui.text))
                .child(line),
        );
    }
    el
}

/// How bad a banner is (`.ban.err`, `.ban.warn`), or that it only tells.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Severity {
    Error,
    Warning,
    Info,
}

/// A banner over the server's card (`.ban`): what must be done, what
/// is disabled until then, and its one button.
pub(crate) fn banner(
    t: &Theme,
    severity: Severity,
    icon: &str,
    title: &str,
    body: Option<String>,
    button: Option<AnyElement>,
) -> Div {
    let (col, bg) = match severity {
        Severity::Error => (t.ui.error, t.ui.error_bg),
        Severity::Warning => (t.ui.warning, t.ui.warning_bg),
        Severity::Info => (t.ui.accent, t.ui.bg_hover),
    };
    div()
        .py(px(14.))
        .px(px(18.))
        .flex()
        .items_center()
        .gap(px(14.))
        .rounded(crate::kit::radius(12.))
        .bg(c(bg))
        .border_1()
        .border_color(c(col.with_alpha(0.5)))
        .child(
            div()
                .size(px(34.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(9.))
                .bg(c(col))
                .child(ic(icon, 18., t.ui.bg_window)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(title.to_owned()),
                )
                .children(body.map(|b| {
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(c(t.ui.text))
                        .child(b)
                })),
        )
        .children(button)
}

/// A banner's button (`.btn.go.lg`): the one thing to do.
pub(crate) fn banner_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    icon: Option<&str>,
    text: &str,
    run: (&'static str, serde_json::Value),
) -> AnyElement {
    div()
        .id(id)
        .h(px(36.))
        .px(px(16.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.accent))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.accent_fg))
        .cursor_pointer()
        .hover(|s| s.opacity(0.9))
        .children(icon.map(|i| ic(i, 13., t.ui.accent_fg)))
        .child(text.to_owned())
        .on_click(command(state_entity, run.0, run.1))
        .into_any_element()
}

/// An icon's button (`.btn.sm` holding an icon): its name in its tooltip.
pub(crate) fn icon_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    icon: &str,
    tip: &'static str,
    run: (&'static str, serde_json::Value),
) -> AnyElement {
    let theme = t.clone();
    div()
        .id(id)
        .size(px(26.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic(icon, 13., t.ui.text))
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip, None, &theme, cx))
        .on_click(command(state_entity, run.0, run.1))
        .into_any_element()
}

/// The Warning Zone (`.wz`): what cannot be taken back lightly, each row
/// its name, what it does and its button.
pub(crate) fn warning_zone(t: &Theme, rows: Vec<(&str, &str, AnyElement)>) -> Div {
    let edge = t.ui.error.with_alpha(0.42);
    let rule = t.ui.error.with_alpha(0.22);
    let mut zone = div()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(12.))
        .border_1()
        .border_color(c(edge))
        .child(
            div()
                .py(px(11.))
                .px(px(18.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.error))
                .child(ic("warn", 14., t.ui.error))
                .child(words::WARNING_ZONE.text()),
        );
    for (name, line, button) in rows {
        zone = zone.child(
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .py(px(12.))
                .px(px(18.))
                .border_t_1()
                .border_color(c(rule))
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
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(t.ui.text_strong))
                                .child(name.to_owned()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .text_color(c(t.ui.text_muted))
                                .child(line.to_owned()),
                        ),
                )
                .child(button),
        );
    }
    zone
}

// -------------------------------------------------------------- the doors

/// The three ways in side by side, a rule between each (the tab's plate,
/// Get Started's step 4), each figure `size` points.
pub(crate) fn doors(state_entity: &Entity<AppState>, state: &AppState, size: f32) -> Div {
    let t = &state.theme;
    let door = |way: Way,
                id: &'static str,
                name: &'static str,
                lines: [&'static str; 2],
                meta: &'static str,
                button: &'static str,
                run: (&'static str, serde_json::Value),
                first: bool| {
        let mut d = div()
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(10.))
            .px(px(26.))
            .pb(px(26.))
            .child(figure(t, way, size))
            .child(
                div()
                    .mt(px(4.))
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text_strong))
                    .child(name),
            )
            .child(
                div()
                    .mt(px(4.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .text_color(c(t.ui.text_muted))
                    .child(lines[0])
                    .child(lines[1]),
            )
            .child(
                div()
                    .mt(px(10.))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.text))
                    .child(meta),
            )
            .child(
                div()
                    .id(id)
                    .mt(px(14.))
                    .min_w(px(112.))
                    .h(px(30.))
                    .px(px(13.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(crate::kit::radius(7.))
                    .border_1()
                    .border_color(c(t.ui.border_strong))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(t.ui.text_strong))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .child(button)
                    .on_click({
                        // from Get Started's step 4 it closes Get Started and opens
                        // the way
                        let st = state_entity.clone();
                        let (cmd, args) = run;
                        move |_, _, cx| {
                            let args = args.clone();
                            st.update(cx, |s, cx| {
                                if s.get_started {
                                    s.run("settings.get_started_done", serde_json::Value::Null);
                                }
                                s.run(cmd, args);
                                cx.notify();
                            })
                        }
                    }),
            );
        if !first {
            d = d.child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(26.))
                    .bottom(px(30.))
                    .w(px(1.))
                    .bg(c(t.ui.border)),
            );
        }
        d
    };
    div()
        .w_full()
        .flex()
        .child(door(
            Way::Join,
            "imbrex-way-join",
            words::JOIN_MY_TEAM.text(),
            [
                words::SOMEONE_INVITED_YOU.text(),
                words::OR_YOU_HAVE_AN_ACCOUNT.text(),
            ],
            words::NO_SETUP.text(),
            words::JOIN.text(),
            ("pdm.join", json!({ "from": "door" })),
            true,
        ))
        .child(door(
            Way::Local,
            "imbrex-way-local",
            words::ON_THIS_COMPUTER.text(),
            [
                words::JUST_YOU_OR_A_SMALL_OFFICE.text(),
                words::IMBREX_RUNS_RIGHT_HERE.text(),
            ],
            words::FREE.text(),
            words::SET_UP.text(),
            ("pdm.set_up", json!({ "what": "open", "from": "door" })),
            false,
        ))
        .child(door(
            Way::Cloud,
            "imbrex-way-cloud",
            words::IN_THE_CLOUD.text(),
            [words::A_TEAM_ANYWHERE.text(), words::ALWAYS_ON.text()],
            words::SELF_HOST_FROM_6_A_MONTH.text(),
            words::SET_UP.text(),
            ("pdm.set_up_cloud", json!({})),
            false,
        ))
}

/// The Imbrex tab while not connected: the dome from below behind, the
/// plate with the mark, the name and what Imbrex does, the three ways
/// in, and under it the three things it keeps on a strip of plate.
pub fn front_door(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    let t = &state.theme;
    let plate = div()
        .relative()
        .w_full()
        .flex()
        .flex_col()
        .pt(px(28.))
        .px(px(10.))
        .pb(px(6.))
        .rounded(crate::kit::radius(3.))
        .bg(c(t.ui.bg_surface))
        .border_1()
        .border_color(c(t.ui.border_strong))
        // its outer rule, as the start page's plate
        .child(
            div()
                .absolute()
                .top(px(-6.))
                .left(px(-6.))
                .right(px(-6.))
                .bottom(px(-6.))
                .rounded(crate::kit::radius(5.))
                .border_1()
                .border_color(c(t.ui.border_strong)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .pb(px(14.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(oculus(t, 28., t.ornament.engrave, t.ornament.dot))
                        .child(crate::start_page::lettered(
                            t,
                            &pdm!().to_uppercase(),
                            18.,
                            0.32,
                        )),
                )
                .child(
                    div()
                        .text_size(px(13.5))
                        .text_color(c(t.ui.text_muted))
                        .child(words::KEEPS_EVERY_VERSION_OF_YOUR_WORK.text()),
                ),
        )
        .child(doors(state_entity, state, 116.));
    // the notes on a strip of plate, its edges on the plate's outer rule
    let why = |icon: &'static str, title: &'static str, line: &'static str| {
        div()
            .w(px(280.))
            .min_w_0()
            .flex()
            .items_start()
            .gap(px(9.))
            .child(div().mt(px(2.)).child(ic(icon, 14., t.ui.text_muted)))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(title),
                    )
                    .child(div().text_color(c(t.ui.text_muted)).child(line)),
            )
    };
    let whys = crate::start_page::plate(t)
        .mx(px(-6.))
        .h(px(NOTES_H))
        .pl(px(41.))
        .flex()
        .items_center()
        .child(why(
            "history",
            words::EVERY_VERSION_KEPT.text(),
            words::GO_BACK_TO_ANY_SAVE_ANY.text(),
        ))
        .child(why(
            "lock",
            words::ONE_PERSON_AT_A_TIME.text(),
            words::A_PART_IS_YOURS_WHILE_YOU.text(),
        ))
        .child(why(
            "tag",
            words::RELEASES.text(),
            words::REVISIONS_WITH_DRAWINGS_AND_STEP.text(),
        ));
    div()
        .flex_1()
        .min_w_0()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_surface))
        .overflow_hidden()
        // the eye at the plate's middle, above the notes
        .child(dome_behind(state, -(NOTES_GAP + NOTES_H) / 2.))
        .child(
            div()
                .relative()
                .w(px(880.))
                .flex()
                .flex_col()
                .gap(px(NOTES_GAP))
                .child(plate)
                .child(whys),
        )
        .into_any_element()
}

/// The notes' strip under the Imbrex tab's plate: how tall, and how far
/// below the plate's own border (its outer rule 6 outside it).
const NOTES_H: f32 = 70.;
const NOTES_GAP: f32 = 22.;

/// The dome from below behind a page's plate, as faint as the start page's
/// and turning very slowly as it does (`AppState::door_moves`), its eye
/// `dy` from the page's middle.
fn dome_behind(state: &AppState, dy: f32) -> Div {
    div().absolute().inset_0().child(crate::start_page::dome(
        &state.theme,
        state.theme.ui.bg_surface,
        crate::start_page::DOME_FADE,
        crate::start_page::dome_turn(state.door_moves()),
        (0.5, dy),
    ))
}

/// The Imbrex tab signed out: the server's figure, Signed out in the
/// largest words, the organisation and where it runs, the email and
/// password to sign in again, and A different server? Disconnect….
pub fn signed_out_door(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    use crate::pdm_join::{EMAIL, SIGN_IN_PASSWORD};
    let t = &state.theme;
    let p = &state.pdm;
    let st = &state.settings.pdm;
    let host = state.pdm_host();
    let org = p
        .hello
        .as_ref()
        .map(|h| h.name.clone())
        .or_else(|| st.me.as_ref().map(|m| m.org.name.clone()))
        .filter(|o| !o.trim().is_empty());
    let mut said = Vec::new();
    said.extend(org);
    said.push(cad_words::lowered(&where_words(host)));
    let field = |name: &str, key: &'static str, placeholder: &str| {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(label(t, name))
            .child(big_field(state_entity, state, key, placeholder, false))
    };
    let go = if p.signing_in {
        div()
            .id("imbrex-tab-sign-in")
            .h(px(38.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(7.))
            .bg(c(t.ui.accent))
            .opacity(0.6)
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(t.ui.accent_fg))
            .child(words::SIGNING_IN.text())
    } else if let Some(why) = state.sign_in_refused(false) {
        // greyed, saying why, until the email and password are typed
        big_button_off(t, "imbrex-tab-sign-in", words::SIGN_IN.text(), why.text())
    } else {
        big_button(
            state_entity,
            t,
            "imbrex-tab-sign-in",
            words::SIGN_IN.text(),
            ("pdm.sign_in", json!({ "from": "tab" })),
        )
    };
    let plate = div()
        .relative()
        .w(px(460.))
        .pt(px(34.))
        .px(px(40.))
        .pb(px(30.))
        .flex()
        .flex_col()
        .items_center()
        .rounded(crate::kit::radius(3.))
        .bg(c(t.ui.bg_surface))
        .border_1()
        .border_color(c(t.ui.border_strong))
        // its outer rule, as the start page's plate
        .child(
            div()
                .absolute()
                .top(px(-6.))
                .left(px(-6.))
                .right(px(-6.))
                .bottom(px(-6.))
                .rounded(crate::kit::radius(5.))
                .border_1()
                .border_color(c(t.ui.border_strong)),
        )
        .child(host_figure(t, host, 104.))
        .child(
            div()
                .mt(px(10.))
                .text_size(px(30.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::SIGNED_OUT.text()),
        )
        .child(
            div()
                .mt(px(6.))
                .text_size(px(13.5))
                .text_color(c(t.ui.text_muted))
                .child(said.join(cad_words::app::CLAUSE_SEPARATOR.text())),
        )
        .child(
            div()
                .mt(px(26.))
                .w_full()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(field(words::EMAIL.text(), EMAIL, "you@example.com"))
                .child(field(
                    words::PASSWORD.text(),
                    SIGN_IN_PASSWORD,
                    words::PASSWORD.text(),
                ))
                .child(div().mt(px(4.)).flex().flex_col().child(go))
                .children(p.sign_in_error.as_ref().map(|e| {
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(c(t.ui.error))
                        .child(e.render().into_owned())
                })),
        )
        .child(
            div()
                .mt(px(22.))
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(4.))
                .text_size(px(12.5))
                .text_color(c(t.ui.text_muted))
                .child(words::A_DIFFERENT_SERVER.text())
                .child(link(
                    state_entity,
                    t,
                    "imbrex-tab-disconnect",
                    words::DISCONNECT.text(),
                    ("pdm.disconnect", json!({})),
                ))
                .child(words::YOUR_ACCOUNT_WILL_NOT_BE_DELETED.text()),
        );
    div()
        .size_full()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_surface))
        .overflow_hidden()
        .child(dome_behind(state, 0.))
        .child(plate)
        .into_any_element()
}

/// Settings › Imbrex while not connected: the mark, Not connected and
/// Connect to Imbrex…, which shows the three ways in.
pub(crate) fn not_connected(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let mut card = div()
        .max_w(px(760.))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .p(px(22.))
                .child(oculus(t, 56., t.ui.text_muted, t.ui.text_faint))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(17.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(words::NOT_CONNECTED.text()),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .text_size(px(12.5))
                                .text_color(c(t.ui.text_muted))
                                .child(words::JOIN_YOUR_TEAM_OR_SET_IMBREX.text()),
                        ),
                )
                .child(big_button(
                    state_entity,
                    t,
                    "imbrex-connect",
                    words::CONNECT_TO_IMBREX.text(),
                    ("pdm.connect", json!({})),
                )),
        );
    if state.pdm.start_failed {
        card = card.child(
            div()
                .px(px(22.))
                .pb(px(16.))
                .child(crate::pdm_settings_view::note(
                    t,
                    "error-circle",
                    t.ui.error,
                    crate::pdm_state::COULD_NOT_START.text(),
                )),
        );
    }
    card
}

/// The boards' large primary button (`.btn.go.lg`).
pub(crate) fn big_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    text: &'static str,
    run: (&'static str, serde_json::Value),
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .h(px(38.))
        .px(px(20.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.accent))
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.accent_fg))
        .cursor_pointer()
        .hover(|s| s.opacity(0.9))
        .child(text)
        .on_click(command(state_entity, run.0, run.1))
}

/// [`big_button`] that cannot be pressed yet: faint, no click, `why` in
/// its tooltip.
pub(crate) fn big_button_off(
    t: &Theme,
    id: &'static str,
    text: &'static str,
    why: &'static str,
) -> gpui::Stateful<Div> {
    let theme = t.clone();
    div()
        .id(id)
        .h(px(38.))
        .px(px(20.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.accent))
        .opacity(0.45)
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.accent_fg))
        .child(text)
        .tooltip(move |_, cx| crate::kit::Tooltip::view(SharedString::from(why), None, &theme, cx))
}

// ------------------------------------------------------- the guided dialog

/// What a guided dialog holds: its figure and title over its body, its
/// footer's words to the left of its buttons.
pub(crate) struct Guided {
    pub id: &'static str,
    pub width: f32,
    pub figure: AnyElement,
    pub title: String,
    pub sub: Option<String>,
    pub steps: Option<AnyElement>,
    pub body: Vec<AnyElement>,
    pub foot: Option<AnyElement>,
    pub buttons: Vec<AnyElement>,
    /// Ringed in the error's colour (Delete Server…).
    pub danger: bool,
}

/// A guided dialog over the window: the figure, the title and what it
/// does; the body; a rule, then the footer.
pub(crate) fn guided(t: &Theme, g: Guided) -> AnyElement {
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    let card = div()
        .id(g.id)
        .w(px(g.width))
        // one taller than the window scrolls between its title and its buttons
        .max_h(gpui::relative(0.96))
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(if g.danger {
            t.ui.error.with_alpha(0.6)
        } else {
            t.ui.border_strong
        }))
        .shadow(crate::kit::float_shadow(t, 24., 60.))
        .overflow_hidden()
        .text_color(c(t.ui.text))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(14.))
                .pt(px(20.))
                .px(px(24.))
                .pb(px(4.))
                .child(g.figure)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(17.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(g.title),
                        )
                        .children(g.sub.map(|s| {
                            div()
                                .mt(px(2.))
                                .text_size(px(12.5))
                                .line_height(px(18.))
                                .text_color(c(t.ui.text_muted))
                                .child(s)
                        })),
                )
                .children(g.steps),
        )
        .child(
            div()
                .id(gpui::SharedString::from(format!("{}-body", g.id)))
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .pt(px(16.))
                        .px(px(24.))
                        .pb(px(22.))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .children(g.body),
                ),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .py(px(14.))
                .px(px(24.))
                .border_t_1()
                .border_color(c(t.ui.border))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .children(g.foot),
                )
                .children(g.buttons),
        );
    gpui::deferred(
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
    .priority(3)
    .into_any_element()
}

/// A note in a dialog (`.note`): an icon and words on a tint.
pub(crate) fn note(t: &Theme, icon: &str, col: Rgba, bg: Rgba, strong: &str, line: &str) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(9.))
        .py(px(10.))
        .px(px(12.))
        .rounded(crate::kit::radius(8.))
        .bg(c(bg))
        .text_size(px(12.5))
        .line_height(px(18.))
        .child(div().mt(px(2.)).child(ic(icon, 14., col)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(strong.to_owned()),
                )
                .when(!line.is_empty(), |d| {
                    d.child(div().text_color(c(t.ui.text)).child(line.to_owned()))
                }),
        )
}

/// A switch's row in a dialog (`.sr`): its name, a line under it, the
/// switch at the right.
pub(crate) fn switch_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    name: &str,
    line: Option<String>,
    on: bool,
    run: (&'static str, serde_json::Value),
) -> Div {
    let st = state_entity.clone();
    let (cmd, args) = run;
    div()
        .min_h(px(34.))
        .flex()
        .items_center()
        .gap(px(14.))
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
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(t.ui.text))
                        .child(name.to_owned()),
                )
                .children(line.map(|l| {
                    div()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(c(t.ui.text_muted))
                        .child(l)
                })),
        )
        .child(crate::controls::switch(id, t, on, move |_, _, cx| {
            let args = args.clone();
            st.update(cx, |s, cx| {
                s.run(cmd, args);
                cx.notify();
            })
        }))
}

/// A switch's row whose switch cannot apply now: its name, faint, and the
/// line saying why, with no switch to turn on and be refused after.
pub(crate) fn unavailable_row(t: &Theme, name: &str, why: String) -> Div {
    div()
        .min_h(px(34.))
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(t.ui.text_muted))
                .child(name.to_owned()),
        )
        .child(
            div()
                .min_w_0()
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(c(t.ui.text_muted))
                .child(why),
        )
}

/// The open dialog's last refusal, in the error's colour above its
/// buttons: a click refused is said where the click was.
fn error_line(state: &AppState) -> Option<AnyElement> {
    let e = state.pdm.view.dialog_error.as_ref()?;
    Some(
        div()
            .text_size(px(12.))
            .text_color(c(state.theme.ui.error))
            .child(e.render().into_owned())
            .into_any_element(),
    )
}

/// A dialog's button.
pub(crate) fn dialog_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    text: &str,
    kind: Btn,
    run: (&'static str, serde_json::Value),
) -> AnyElement {
    btn(
        state_entity,
        t,
        id,
        text.to_owned(),
        None,
        kind,
        run.0,
        run.1,
    )
    .into_any_element()
}

/// Gigabytes as a person reads them: "6 GB", "0.4 GB".
fn gigabytes(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 10. {
        format!("{gb:.0} GB")
    } else if gb >= 1. {
        format!("{:.0} GB", gb.round())
    } else {
        cad_words::Shown::new(format!("{gb:.1} GB")).to_string()
    }
}

// ------------------------------------------------------------- Disconnect

/// Disconnect…: the account stays; a local Imbrex server can be stopped
/// too; what was downloaded deleted, the files not changed unlocked.
pub fn disconnect_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let d = state.pdm.disconnect.as_ref()?;
    let t = &state.theme;
    let host = state.pdm_host();
    let org = state
        .pdm
        .org_name()
        .map(str::to_owned)
        .or_else(|| state.pdm.hello.as_ref().map(|h| h.name.clone()))
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| words::THIS_IMBREX_SERVER.text().to_owned());
    let mut body = vec![
        note(
            t,
            "check",
            t.ui.success,
            t.ui.success_bg,
            words::YOUR_ACCOUNT_WILL_NOT_BE_DELETED.text(),
            words::SIGN_IN_AGAIN_ANY_TIME_HERE.text(),
        )
        .into_any_element(),
    ];
    let mut rows = div().flex().flex_col().gap(px(2.));
    // only what can be done now is offered: unlocking needs the server, and
    // a local server an older build ran is never stopped from here
    // unlocking needs the server answering, not only a client
    let connected = state.pdm.link == crate::pdm_state::Link::Online
        && state.pdm.worker.as_ref().and_then(|w| w.client()).is_some();
    if host == Host::Local && state.pdm_local_stoppable() {
        rows = rows.child(switch_row(
            state_entity,
            t,
            "imbrex-disconnect-stop",
            words::STOP_THE_LOCAL_IMBREX_SERVER.text(),
            Some(words::SYNC_IS_DISABLED_FOR_EVERYONE_UNTIL.text().into()),
            d.stop_local,
            ("pdm.disconnect", json!({ "what": "stop_local" })),
        ));
    }
    let size = state
        .pdm
        .cache_use
        // nothing to speak of: no line under it
        .filter(|u| u.bytes >= 50_000_000)
        .map(|u| words::bytes_on_this_computer(&gigabytes(u.bytes)).to_string());
    // the files are on this computer: deleted signed in or not
    rows = rows.child(switch_row(
        state_entity,
        t,
        "imbrex-disconnect-delete",
        words::DELETE_DOWNLOADED_FILES.text(),
        size,
        d.delete_files,
        ("pdm.disconnect", json!({ "what": "delete_files" })),
    ));
    rows = rows.child(if connected {
        switch_row(
            state_entity,
            t,
            "imbrex-disconnect-unlock",
            words::UNLOCK_FILES_I_HAVENT_CHANGED.text(),
            None,
            d.unlock_unchanged,
            ("pdm.disconnect", json!({ "what": "unlock_unchanged" })),
        )
    } else {
        unavailable_row(
            t,
            words::UNLOCK_FILES_I_HAVENT_CHANGED.text(),
            if state.pdm.me.is_some() {
                words::THE_SERVER_MUST_BE_REACHABLE_TO.text().into()
            } else {
                words::SIGN_IN_TO_UNLOCK_THEM_YOUR.text().into()
            },
        )
    });
    body.push(rows.into_any_element());
    if let Some(e) = state.pdm.view.dialog_error.as_ref() {
        body.push(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.error))
                .child(e.render().into_owned())
                .into_any_element(),
        );
    }
    let going = d.going;
    Some(guided(
        t,
        Guided {
            id: "imbrex-disconnect",
            width: 480.,
            figure: host_figure(t, host, 52.).into_any_element(),
            title: words::disconnect_from_org(&org).to_string(),
            sub: Some(words::REMOVES_THE_SERVER_AND_YOUR_SIGN.text().into()),
            steps: None,
            body,
            foot: None,
            buttons: vec![
                dialog_button(
                    state_entity,
                    t,
                    "imbrex-disconnect-cancel",
                    cad_words::app::CANCEL.text(),
                    Btn::Outline,
                    ("pdm.disconnect", json!({ "what": "cancel" })),
                ),
                danger_button(
                    state_entity,
                    t,
                    "imbrex-disconnect-go",
                    if going {
                        words::DISCONNECTING.text()
                    } else {
                        words::DISCONNECT_2.text()
                    },
                    ("pdm.disconnect", json!({ "what": "go" })),
                ),
            ],
            danger: false,
        },
    ))
}

/// Stop Server… and Delete Server…: the local Imbrex server stopped,
/// or deleted with every file and version on it once the
/// organisation's name is typed. "Save a backup first" is not drawn:
/// backups are not built.
pub fn local_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    use crate::pdm_ways::{DELETE_ORG, LocalAsk};
    let ask = state.pdm.local_ask?;
    let t = &state.theme;
    let figure = host_figure(t, Host::Local, 52.).into_any_element();
    let cancel = |cmd: &'static str| {
        dialog_button(
            state_entity,
            t,
            "imbrex-local-cancel",
            cad_words::app::CANCEL.text(),
            Btn::Outline,
            (cmd, json!({ "what": "cancel" })),
        )
    };
    Some(match ask {
        LocalAsk::Stop => guided(
            t,
            Guided {
                id: "imbrex-stop-local",
                width: 460.,
                figure,
                title: words::STOP_THE_LOCAL_IMBREX_SERVER_2.text().into(),
                sub: None,
                steps: None,
                body: vec![
                    div()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .text_color(c(t.ui.text))
                        .child(words::SYNC_IS_DISABLED_FOR_EVERYONE_UNTIL.text())
                        .into_any_element(),
                ]
                .into_iter()
                .chain(error_line(state))
                .collect(),
                foot: None,
                buttons: vec![
                    cancel("pdm.stop_local"),
                    danger_button(
                        state_entity,
                        t,
                        "imbrex-stop-local-go",
                        words::STOP_SERVER.text(),
                        ("pdm.stop_local", json!({ "what": "go" })),
                    ),
                ],
                danger: false,
            },
        ),
        LocalAsk::Delete { going } => {
            let org = state.pdm.org_name().unwrap_or_default().to_owned();
            let mut body = vec![
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(label(t, &words::type_org_to_confirm(&org).to_string()))
                    .child(big_field(state_entity, state, DELETE_ORG, &org, false))
                    .into_any_element(),
            ];
            if let Some(e) = state.pdm.view.dialog_error.as_ref() {
                body.push(
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.error))
                        .child(e.render().into_owned())
                        .into_any_element(),
                );
            }
            let ready = state.pdm_delete_confirmed() && !going;
            let go = if ready {
                danger_button(
                    state_entity,
                    t,
                    "imbrex-delete-local-go",
                    words::DELETE_SERVER.text(),
                    ("pdm.delete_local", json!({ "what": "go" })),
                )
            } else {
                div()
                    .id("imbrex-delete-local-go")
                    .h(px(30.))
                    .px(px(13.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .rounded(crate::kit::radius(7.))
                    .bg(c(t.ui.error))
                    .opacity(0.45)
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.bg_window))
                    .child(if going {
                        words::DELETING.text()
                    } else {
                        words::DELETE_SERVER.text()
                    })
                    .into_any_element()
            };
            guided(
                t,
                Guided {
                    id: "imbrex-delete-local",
                    width: 480.,
                    figure,
                    title: words::DELETE_THE_LOCAL_IMBREX_SERVER.text().into(),
                    sub: Some(words::EVERY_FILE_AND_VERSION_ON_IT.text().into()),
                    steps: None,
                    body,
                    foot: None,
                    buttons: vec![cancel("pdm.delete_local"), go],
                    danger: true,
                },
            )
        }
    })
}

/// The boards' filled red button (`.btn.kill`): what cannot be taken back
/// by a click.
pub(crate) fn danger_button(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    text: &str,
    run: (&'static str, serde_json::Value),
) -> AnyElement {
    div()
        .id(id)
        .h(px(30.))
        .px(px(13.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(crate::kit::radius(7.))
        .bg(c(t.ui.error))
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.bg_window))
        .cursor_pointer()
        .hover(|s| s.opacity(0.9))
        .child(text.to_owned())
        .on_click(command(state_entity, run.0, run.1))
        .into_any_element()
}

use gpui::prelude::FluentBuilder as _;

// ------------------------------------------------------ Join and Sign In

/// A field's label (`.field label`).
fn label(t: &Theme, text: &str) -> Div {
    div()
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.text_muted))
        .child(text.to_owned())
}

/// A hint under a field (`.hint`).
fn hint(t: &Theme, text: impl Into<String>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(c(t.ui.text_muted))
        .child(text.into())
}

/// A dialog's large field (`.in.lg`): Imbrex's text field, taller.
fn big_field(
    state_entity: &Entity<AppState>,
    state: &AppState,
    key: &'static str,
    placeholder: &str,
    mono: bool,
) -> gpui::Stateful<Div> {
    let f = crate::pdm_marks::input(state_entity, state, key, placeholder, None, 1)
        .h(px(40.))
        .px(px(12.))
        .text_size(px(13.5))
        .rounded(crate::kit::radius(7.));
    if mono {
        f.font_family(crate::assets::MONO)
    } else {
        f
    }
}

/// A link in a dialog's words or footer (`.lnk`).
pub(crate) fn link(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    text: &str,
    run: (&'static str, serde_json::Value),
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(t.ui.accent))
        .cursor_pointer()
        .hover(|s| s.opacity(0.8))
        .child(text.to_owned())
        .on_click(command(state_entity, run.0, run.1))
}

/// The host of an address, as the footer shows it.
fn host_of(url: &str) -> String {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .trim_end_matches('/')
        .to_owned()
}

/// Join My Team, Join <organisation>, Sign In to Imbrex and You're
/// in: one dialog, its screen `pdm.join.dialog`.
pub fn join_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    use crate::pdm_join::JoinStep;
    let j = &state.pdm.join;
    let t = &state.theme;
    Some(match j.dialog.clone()? {
        JoinStep::Done { org, name, project } => done(state_entity, t, &org, &name, project),
        JoinStep::SignIn => sign_in(state_entity, state),
        JoinStep::Join if j.invited.is_some() && j.refused.is_none() => {
            invited(state_entity, state)
        }
        JoinStep::Join => paste(state_entity, state),
    })
}

/// Join My Team: the link, or Sign In… for an account; an invitation
/// that does not work says why and what to do.
fn paste(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    use crate::pdm_join::{LINK, RefusedKind};
    let t = &state.theme;
    let j = &state.pdm.join;
    let mut body: Vec<AnyElement> = Vec::new();
    let field = big_field(state_entity, state, LINK, "https://…/join#…", true).h(px(46.));
    if let Some(r) = &j.refused {
        body.push(field.border_color(c(t.ui.error)).into_any_element());
        let (icon, col, bg) = match r.kind {
            RefusedKind::Used => ("warn", t.ui.error, t.ui.error_bg),
            RefusedKind::Expired => ("clock", t.ui.warning, t.ui.warning_bg),
            RefusedKind::Unreachable => ("cloud-off", t.ui.text_muted, t.ui.bg_base),
            RefusedKind::Other => ("error-circle", t.ui.error, t.ui.error_bg),
        };
        body.push(note(t, icon, col, bg, &r.title, &r.hint).into_any_element());
    } else {
        let st = state_entity.clone();
        body.push(
            div()
                .relative()
                .child(field.w_full())
                .child(
                    div().absolute().top(px(8.)).right(px(8.)).child(
                        div()
                            .id("imbrex-join-paste")
                            .h(px(30.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .rounded(crate::kit::radius(6.))
                            .border_1()
                            .border_color(c(t.ui.border_strong))
                            .bg(c(t.ui.bg_elevated))
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(t.ui.text_strong))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(t.ui.bg_hover)))
                            .child(ic("paste", 13., t.ui.text_muted))
                            .child(words::PASTE.text())
                            // the clipboard into the link field, taken
                            .on_click(move |_, _, cx| {
                                let text = cx
                                    .read_from_clipboard()
                                    .and_then(|c| c.text())
                                    .unwrap_or_default();
                                st.update(cx, |s, cx| {
                                    s.run("pdm.join", json!({ "link": text.trim() }));
                                    cx.notify();
                                })
                            }),
                    ),
                )
                .into_any_element(),
        );
        if j.asking {
            body.push(hint(t, words::CHECKING_THE_INVITATION.text()).into_any_element());
        }
        body.push(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().flex_1().h(px(1.)).bg(c(t.ui.border)))
                .child(hint(t, words::OR.text()))
                .child(div().flex_1().h(px(1.)).bg(c(t.ui.border)))
                .into_any_element(),
        );
        body.push(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(t.ui.text_strong))
                                .child(words::ALREADY_HAVE_AN_ACCOUNT.text()),
                        )
                        .child(hint(t, words::SIGN_IN_WITH_YOUR_SERVERS_ADDRESS.text())),
                )
                .child(dialog_button(
                    state_entity,
                    t,
                    "imbrex-join-sign-in",
                    words::SIGN_IN_2.text(),
                    Btn::Outline,
                    ("pdm.join", json!({ "what": "sign_in" })),
                ))
                .into_any_element(),
        );
    }
    let typed = !state.pdm.view.text(LINK).trim().is_empty();
    let mut buttons = vec![dialog_button(
        state_entity,
        t,
        "imbrex-join-cancel",
        cad_words::app::CANCEL.text(),
        Btn::Outline,
        ("pdm.join_cancel", json!({})),
    )];
    buttons.push(match &j.refused {
        Some(r) => dialog_button(
            state_entity,
            t,
            "imbrex-join-again",
            if r.again {
                words::TRY_AGAIN.text()
            } else {
                words::PASTE_ANOTHER_LINK.text()
            },
            Btn::Primary,
            ("pdm.join", json!({ "what": "again" })),
        ),
        None if typed && !j.asking => dialog_button(
            state_entity,
            t,
            "imbrex-join-continue",
            words::CONTINUE.text(),
            Btn::Primary,
            ("pdm.join", json!({})),
        ),
        None => crate::pdm_marks::btn_off(
            t,
            "imbrex-join-continue",
            words::CONTINUE.text(),
            None,
            words::PASTE_THE_INVITATION_LINK_YOU_WERE.text(),
        )
        .into_any_element(),
    });
    let refused = j.refused.is_some();
    guided(
        t,
        Guided {
            id: "imbrex-join",
            width: 480.,
            figure: figure(t, Way::Join, if refused { 44. } else { 52. }).into_any_element(),
            title: words::JOIN_MY_TEAM_2.text().into(),
            sub: (!refused).then(|| words::PASTE_THE_INVITATION_LINK_YOU_WERE.text().into()),
            steps: None,
            body,
            foot: None,
            buttons,
            danger: false,
        },
    )
}

/// Join <organisation>: who is invited, a password chosen, this
/// computer's name.
fn invited(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    use crate::pdm_join::{CONFIRM, DEVICE, PASSWORD};
    let t = &state.theme;
    let j = &state.pdm.join;
    let who = j.invited.clone().unwrap_or(pdm_protocol::InvitedAs {
        org: String::new(),
        name: String::new(),
        email: String::new(),
        role: None,
        project: None,
        projects: 0,
    });
    let title = if who.org.is_empty() {
        words::JOIN_MY_TEAM_2.text().to_owned()
    } else {
        words::join_org(&who.org).to_string()
    };
    let mut body: Vec<AnyElement> = Vec::new();
    if !who.name.is_empty() {
        let chip = who.role.map(|r| {
            let role = crate::pdm_admin_views::role_word(r);
            match (&who.project, who.projects) {
                (Some(p), 0 | 1) => words::role_in_p(&p, &role).to_string(),
                (_, n) => words::role_in_n_projects(&n, &role).to_string(),
            }
        });
        body.push(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(12.))
                .px(px(14.))
                .rounded(crate::kit::radius(10.))
                .bg(c(t.ui.bg_base))
                .border_1()
                .border_color(c(t.ui.border))
                .child(crate::pdm_marks::avatar(t, &who.name, 36.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(who.name.clone()),
                        )
                        .child(
                            div()
                                .mt(px(1.))
                                .text_size(px(12.))
                                .text_color(c(t.ui.text_muted))
                                .child(who.email.clone()),
                        ),
                )
                .children(chip.map(|ch| {
                    div()
                        .h(px(22.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded(crate::kit::radius(6.))
                        .bg(c(t.ui.bg_hover))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_muted))
                        .child(ch)
                }))
                .into_any_element(),
        );
    }
    body.push(
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(label(t, words::CHOOSE_A_PASSWORD.text()))
            .child(big_field(state_entity, state, PASSWORD, "", false))
            .child(hint(t, words::AT_LEAST_8_CHARACTERS.text()))
            .into_any_element(),
    );
    body.push(
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(label(t, words::CONFIRM_PASSWORD.text()))
            .child(big_field(state_entity, state, CONFIRM, "", false))
            .into_any_element(),
    );
    body.push(if j.renaming {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(label(t, words::THIS_COMPUTERS_NAME.text()))
            .child(big_field(state_entity, state, DEVICE, "", false))
            .into_any_element()
    } else {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(c(t.ui.text_muted))
            .child(words::THIS_COMPUTER_WILL_BE_NAMED.text())
            .child(
                div()
                    .text_color(c(t.ui.text_strong))
                    .child(format!("{}.", state.pdm_join_device())),
            )
            .child(link(
                state_entity,
                t,
                "imbrex-join-rename",
                words::RENAME.text(),
                ("pdm.join", json!({ "what": "rename" })),
            ))
            .into_any_element()
    });
    if let Some(e) = &j.error {
        body.push(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.error))
                .child(e.render().into_owned())
                .into_any_element(),
        );
    }
    let host = j
        .taken
        .as_ref()
        .map(|(u, _)| host_of(u))
        .unwrap_or_default();
    guided(
        t,
        Guided {
            id: "imbrex-join",
            width: 480.,
            figure: figure(t, Way::Join, 52.).into_any_element(),
            title,
            sub: Some(words::YOU_ARE_INVITED_AS.text().into()),
            steps: None,
            body,
            foot: Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(ic("lock", 13., t.ui.success))
                    .child(host)
                    .into_any_element(),
            ),
            buttons: vec![
                dialog_button(
                    state_entity,
                    t,
                    "imbrex-join-cancel",
                    cad_words::app::CANCEL.text(),
                    Btn::Outline,
                    ("pdm.join_cancel", json!({})),
                ),
                // greyed, saying why, until the password is chosen
                match state.join_refused().filter(|_| !j.joining) {
                    Some(why) => btn_off(
                        t,
                        "imbrex-join-go",
                        words::JOIN_2.text(),
                        None,
                        why.render().into_owned(),
                    )
                    .into_any_element(),
                    None => dialog_button(
                        state_entity,
                        t,
                        "imbrex-join-go",
                        if j.joining {
                            words::JOINING.text()
                        } else {
                            words::JOIN_2.text()
                        },
                        Btn::Primary,
                        ("pdm.join_go", json!({})),
                    ),
                },
            ],
            danger: false,
        },
    )
}

/// Sign In to Imbrex: the server found as it is typed, then email and
/// password.
fn sign_in(state_entity: &Entity<AppState>, state: &AppState) -> AnyElement {
    use crate::pdm_join::{EMAIL, SERVER, SIGN_IN_PASSWORD};
    use crate::pdm_state::Check;
    let t = &state.theme;
    let p = &state.pdm;
    let same = p.view.text(SERVER).trim() == state.settings.pdm.server.trim();
    let found = match &p.check {
        Check::Found { org: Some(o), .. } if same && !o.is_empty() => Some(o.clone()),
        _ => None,
    };
    let server = div()
        .relative()
        .child(big_field(state_entity, state, SERVER, "imbrex.example.com", true).w_full())
        .children(found.map(|o| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right(px(12.))
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.success))
                .child(ic("check", 13., t.ui.success))
                .child(o)
        }));
    let mut body: Vec<AnyElement> = vec![
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(label(t, words::SERVER.text()))
            .child(server)
            .child(hint(t, words::NOT_SURE_ASK_AN_ADMIN.text()))
            .into_any_element(),
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(label(t, words::EMAIL.text()))
            .child(big_field(
                state_entity,
                state,
                EMAIL,
                "you@example.com",
                false,
            ))
            .into_any_element(),
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(label(t, words::PASSWORD.text()))
            .child(big_field(
                state_entity,
                state,
                SIGN_IN_PASSWORD,
                words::PASSWORD.text(),
                false,
            ))
            .into_any_element(),
    ];
    if let Some(e) = &p.sign_in_error {
        body.push(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.error))
                .child(e.render().into_owned())
                .into_any_element(),
        );
    }
    guided(
        t,
        Guided {
            id: "imbrex-sign-in",
            width: 480.,
            figure: oculus(t, 46., t.ornament.engrave, t.ornament.dot).into_any_element(),
            title: words::SIGN_IN_TO_IMBREX.text().into(),
            sub: None,
            steps: None,
            body,
            foot: Some(
                link(
                    state_entity,
                    t,
                    "imbrex-sign-in-invitation",
                    words::I_HAVE_AN_INVITATION.text(),
                    ("pdm.join", json!({ "what": "join" })),
                )
                .into_any_element(),
            ),
            buttons: vec![
                dialog_button(
                    state_entity,
                    t,
                    "imbrex-sign-in-cancel",
                    cad_words::app::CANCEL.text(),
                    Btn::Outline,
                    ("pdm.join_cancel", json!({})),
                ),
                // greyed, saying why, until the server, email and password
                // are typed
                match state.sign_in_refused(true).filter(|_| !p.signing_in) {
                    Some(why) => btn_off(
                        t,
                        "imbrex-sign-in-go",
                        words::SIGN_IN.text(),
                        None,
                        why.text(),
                    )
                    .into_any_element(),
                    None => dialog_button(
                        state_entity,
                        t,
                        "imbrex-sign-in-go",
                        if p.signing_in {
                            words::SIGNING_IN.text()
                        } else {
                            words::SIGN_IN.text()
                        },
                        Btn::Primary,
                        ("pdm.sign_in", json!({ "from": "dialog" })),
                    ),
                },
            ],
            danger: false,
        },
    )
}

/// You're in: the mark, the welcome, the project to browse.
fn done(
    state_entity: &Entity<AppState>,
    t: &Theme,
    org: &str,
    name: &str,
    project: Option<String>,
) -> AnyElement {
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    let label: String = match &project {
        Some(p) => words::browse_p(&p).to_string(),
        None => words::OPEN_IMBREX.text().into(),
    };
    let card = div()
        .id("imbrex-joined")
        .w(px(440.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.))
        .pt(px(32.))
        .px(px(24.))
        .pb(px(26.))
        .rounded(crate::kit::radius(12.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .shadow(crate::kit::float_shadow(t, 24., 60.))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(oculus(t, 76., t.ui.text_strong, t.ornament.dot))
        .child(
            div()
                .mt(px(14.))
                .text_size(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(words::YOURE_IN.text()),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(c(t.ui.text_muted))
                .child(words::welcome_to_org_name(&name, &org).to_string()),
        )
        .child(
            div().mt(px(18.)).child(
                div()
                    .id("imbrex-joined-browse")
                    .min_w(px(200.))
                    .h(px(38.))
                    .px(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(crate::kit::radius(7.))
                    .bg(c(t.ui.accent))
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(t.ui.accent_fg))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .child(label)
                    .on_click(command(
                        state_entity,
                        "pdm.join",
                        json!({ "what": "browse" }),
                    )),
            ),
        );
    gpui::deferred(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(scrim))
            .occlude()
            .child(card),
    )
    .priority(3)
    .into_any_element()
}

/// Clear Cache… (Settings › Imbrex › Cache): asks first, says what closes
/// and what is lost, and stays up saying so while the files are deleted.
pub fn clear_cache_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let ask = state.pdm.cache_clear?;
    let t = &state.theme;
    let (docs, drawings) = state.pdm_cache_open();
    let line = |text: cad_words::Msg| {
        div()
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(c(t.ui.text))
            .child(text.text())
            .into_any_element()
    };
    let mut body = Vec::new();
    if !docs.is_empty() || !drawings.is_empty() {
        body.push(line(words::CLEARING_THE_CACHE_CLOSES_THE));
    }
    // a file of the user's own would lose its changes: it holds the clear
    // back until saved or closed; said here unless the
    // refusal says it already
    let held = state
        .pdm_cache_busy()
        .map(cad_words::Text::from)
        .or_else(|| crate::pdm_state::cache_unsaved_said(&state.pdm_cache_unsaved()));
    if let Some(held) = held.filter(|h| state.pdm.view.dialog_error.as_ref() != Some(h)) {
        body.push(
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(c(t.ui.warning))
                .child(held.to_string())
                .into_any_element(),
        );
    }
    body.push(line(words::FILES_ARE_DOWNLOADED_AGAIN_WHEN));
    Some(guided(
        t,
        Guided {
            id: "imbrex-clear-cache",
            width: 440.,
            figure: oculus(t, 44., t.ornament.engrave, t.ornament.dot).into_any_element(),
            title: words::CLEAR_THE_IMBREX_CACHE.text().into(),
            sub: None,
            steps: None,
            body: body.into_iter().chain(error_line(state)).collect(),
            foot: None,
            buttons: vec![
                dialog_button(
                    state_entity,
                    t,
                    "imbrex-clear-cache-cancel",
                    cad_words::app::CANCEL.text(),
                    Btn::Outline,
                    ("pdm.clear_cache", json!({ "cancel": true })),
                ),
                danger_button(
                    state_entity,
                    t,
                    "imbrex-clear-cache-go",
                    if ask.going {
                        words::CLEARING.text()
                    } else {
                        words::CLEAR_CACHE.text()
                    },
                    ("pdm.clear_cache", json!({ "confirm": true })),
                ),
            ],
            danger: false,
        },
    ))
}

/// Sign Out…: asks first and says what is lost.
pub fn sign_out_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    if !state.pdm.sign_out_asking {
        return None;
    }
    let t = &state.theme;
    Some(guided(
        t,
        Guided {
            id: "imbrex-sign-out",
            width: 440.,
            figure: oculus(t, 44., t.ornament.engrave, t.ornament.dot).into_any_element(),
            title: words::SIGN_OUT_OF_IMBREX.text().into(),
            sub: None,
            steps: None,
            body: vec![
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(c(t.ui.text))
                    .child(words::LOCKS_AND_WORKING_COPIES_STAY_YOU.text())
                    .into_any_element(),
            ]
            .into_iter()
            .chain(error_line(state))
            .collect(),
            foot: None,
            buttons: vec![
                dialog_button(
                    state_entity,
                    t,
                    "imbrex-sign-out-cancel",
                    cad_words::app::CANCEL.text(),
                    Btn::Outline,
                    ("pdm.sign_out", json!({ "cancel": true })),
                ),
                dialog_button(
                    state_entity,
                    t,
                    "imbrex-sign-out-go",
                    words::SIGN_OUT.text(),
                    Btn::Primary,
                    ("pdm.sign_out", json!({ "confirm": true })),
                ),
            ],
            danger: false,
        },
    ))
}
