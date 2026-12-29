//! The start page (the tab bar's +, ⌘T, and what shows when nothing is
//! open): the Oculus.
//!
//! - A band across the top. While the PDM is on, the temple's coffered dome
//!   seen from below, ruled as an engraver would (`scripts/ruled-art.py`) and
//!   turning very slowly, faint, its oculus holding the PDM's mark, the
//!   organisation's name under it and a search into the PDM with Open PDM beside
//!   it; what the words find drops from the field (`start_search`). With the PDM
//!   off, an aqueduct's arches, ruled in the accent, run across it, moving very
//!   slowly from right to left, behind a plate holding the three ways to start
//!   under the app's name (the ruled art).
//!   Scripted runs hold them still.
//! - New Part, New Assembly and New Drawing… as three figures drawn in
//!   line (a column, a temple built of it, the column's drawing:
//!   `scripts/start-art.py`), Open… and the other ways in under them.
//! - Recent as a table, the files opened or saved lately with the PDM's
//!   items opened among them (All, This Computer, the PDM), each with its
//!   picture (`recent_pictures`), where it is and the versions of it opened
//!   (`pdm_recent`).
//! - The items locked by the user down the right, while the PDM is on.
//!
//! Everything on it is a command.

use crate::app_state::AppState;
use crate::files::{Recent, RecentShow};
use crate::kit::{c, command, ic, key_hint};
use crate::pdm_marks::{item_thumb, kind_icon, lock_mark, mono, revision, sep, state_mark};
use crate::pdm_pane::START_SEARCH;
use crate::pdm_state::Link;
use crate::start_search::StartFound;
use crate::targets::Named as _;
use cad_brand::{app, pdm};
use cad_theme::{Rgba, Theme};
use cad_words::ui::start_page as words;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, div, px, svg,
};
use pdm_protocol::{ItemKind, ItemSummary};
use serde_json::{Value, json};

/// The band's height, and how far it and the columns under it sit in
/// from the page's edges (at 1920 by 1080).
const BAND_H: f32 = 392.;
const INSET: f32 = 18.;
const SIDE: f32 = 40.;
/// The oculus's centre from the band's top, and the field's top and size.
const OCULUS_Y: f32 = 150.;
const FIELD_Y: f32 = OCULUS_Y + 128.;
const FIELD_W: f32 = 700.;
const FIELD_H: f32 = 52.;
/// The art behind the band (`scripts/ruled-art.py`), drawn in pieces that
/// repeat: GPUI draws an SVG as a raster of its whole box, four pixels a
/// point on a high-density screen, and keeps it on the GPU, so the dome
/// whole (1872 points square) would be a raster of 224 MB while drawn and
/// 56 MB kept. The dome is half of one of its coffers,
/// laid round the eye 56 times, every other one mirrored: the piece's box
/// has its corner `DOME_LEFT` right of the eye and `DOME_TOP` below it, the
/// coffer's edge along the line through the eye. The aqueduct is one bay,
/// laid side by side as many times as the widest window's band needs.
const DOME_COFFERS: usize = 28;
const DOME_LEFT: f32 = 60.;
const DOME_TOP: f32 = -1.;
const DOME_W: f32 = 866.;
const DOME_H: f32 = 106.;
const AQUEDUCT_BAY: f32 = 156.;
const AQUEDUCT_BAYS: usize = 32;
/// How fast they move: the dome a turn in twelve
/// minutes, the aqueduct a bay in 46.8 seconds; drawn again this often
/// while the page shows, a step of a third of a point or less, so the
/// motion reads as smooth.
const TURN_PER_SEC: f32 = std::f32::consts::TAU / 720.;
const DRIFT_PER_SEC: f32 = AQUEDUCT_BAY / 46.8;
pub(crate) const MOTION_EVERY: std::time::Duration = std::time::Duration::from_millis(100);
/// How strong the art behind a plate is: half as first drawn. The dome is a fifth of the 0.58 of
/// that it was first given on the start page, as faint behind the Imbrex tab (`DOME_FADE`: it
/// overpowered the page).
pub(crate) const FADE: f32 = 0.5;
pub(crate) const DOME_FADE: f32 = FADE * 0.58 * 0.2;
/// New's column (the PDM on) and the other ways in's (off).
const NEW_W: f32 = 460.;
const WAYS_OFF_W: f32 = 392.;
/// A window narrower puts the items locked by the user under the ways in,
/// so Recent keeps room for its columns.
const LOCKED_BESIDE: f32 = 1680.;

/// Where the figures are drawn: under New on the page, or on the plate.
#[derive(Clone, Copy, PartialEq)]
enum At {
    Page,
    Plate,
}

impl At {
    fn word(self) -> &'static str {
        match self {
            At::Page => "page",
            At::Plate => "plate",
        }
    }

    /// Each figure's width, and their height: the art is drawn at these.
    fn widths(self) -> [f32; 3] {
        match self {
            At::Page => [130., 168., 138.],
            At::Plate => [160., 250., 190.],
        }
    }

    fn height(self) -> f32 {
        match self {
            At::Page => 160.,
            At::Plate => 176.,
        }
    }

    /// The room between two figures.
    fn gap(self) -> f32 {
        match self {
            At::Page => 12.,
            At::Plate => 0.,
        }
    }
}

/// One of the three ways to start, as a figure.
struct Fig {
    art: &'static str,
    layers: &'static [&'static str],
    title: cad_words::Msg,
    note: cad_words::Msg,
    command: &'static str,
}

const FIGS: [Fig; 3] = [
    Fig {
        art: "column",
        layers: &["fill", "hatch", "line"],
        title: words::NEW_PART,
        note: words::A_SOLID_FROM_A_SKETCH,
        command: "file.new",
    },
    Fig {
        art: "temple",
        layers: &["fill", "hole", "hatch", "line"],
        title: words::NEW_ASSEMBLY,
        note: words::PARTS_PUT_TOGETHER_WITH_MATES,
        command: "file.new_assembly",
    },
    Fig {
        art: "drawing",
        layers: &["fill", "line"],
        title: words::NEW_DRAWING,
        note: words::A_SHEET_FROM_A_TEMPLATE,
        command: "drawing.new",
    },
];

/// The page in a window `width` wide, scrolled by its window's `scroll`
/// (the shell puts it back at the top each time the page comes up).
pub fn render(
    state_entity: &Entity<AppState>,
    state: &AppState,
    scroll: &gpui::ScrollHandle,
    width: f32,
) -> impl IntoElement {
    let t = &state.theme;
    let on = state.pdm.on();
    let moves = state.start_moves();
    let secs = if moves { motion_secs() } else { 0. };
    let pane = div()
        .id("start-page-scroll")
        .overflow_y_scroll()
        .track_scroll(scroll);
    let page = div()
        .w_full()
        .flex()
        .flex_col()
        .p(px(INSET))
        .child(if on {
            band_on(state_entity, state, secs * TURN_PER_SEC)
        } else {
            band_off(state_entity, state, (secs * DRIFT_PER_SEC) % AQUEDUCT_BAY)
        })
        .child(lower(state_entity, state, on, width >= LOCKED_BESIDE));
    div()
        .id("start-page")
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_surface))
        .overflow_hidden()
        .child(crate::controls::with_thumb(
            pane.size_full().child(page),
            scroll.clone(),
            true,
            t,
        ))
        // a file picked here opens behind it; a long
        // task's hold says so in its place
        .relative()
        .children((state.loading() && state.held_task().is_none()).then(|| {
            crate::kit::loading_overlay(t, state.loading_held(), state.loading_step(), None)
        }))
}

// ----------------------------------------------------------- the motion

/// Seconds since the motifs started moving: their angle and shift come
/// from it, so each frame is where the time says.
fn motion_secs() -> f32 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    EPOCH
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f32()
}

/// How far the dome is turned now, if it `moves`: the start page's and the
/// Imbrex tab's from the same clock, so going from one to the other it
/// carries on where it was.
pub(crate) fn dome_turn(moves: bool) -> f32 {
    if moves {
        motion_secs() * TURN_PER_SEC
    } else {
        0.
    }
}

impl AppState {
    /// Whether the start page's motif moves: while the page shows, and
    /// never in a scripted run (its captures would differ) or a test.
    pub(crate) fn start_moves(&self) -> bool {
        self.start_page
            && self.page_tab == crate::app_state::PageTab::Start
            && !self.fixed_clock
            && !cfg!(test)
    }

    /// Whether the dome behind the Imbrex tab turns: while the tab shows the ways in or the page to sign in
    /// again (`pdm_tab::render`), and as the start page's, never in a
    /// scripted run or a test.
    pub(crate) fn door_moves(&self) -> bool {
        self.start_page
            && self.page_tab == crate::app_state::PageTab::Pdm
            && !self.fixed_clock
            && !cfg!(test)
            && (self.pdm_not_connected()
                || matches!(self.pdm.link, crate::pdm_state::Link::SignedOut))
    }

    /// Whether the page is drawn again for its motif to move on: at most
    /// every [`MOTION_EVERY`], and only while it moves.
    pub(crate) fn start_motion_due(&mut self, now: std::time::Instant) -> bool {
        if !self.start_moves() && !self.door_moves() {
            self.start_moved = None;
            return false;
        }
        if self.start_moved.is_some_and(|t| now < t + MOTION_EVERY) {
            return false;
        }
        self.start_moved = Some(now);
        true
    }
}

// ----------------------------------------------------------- the line art

/// A drawing of `scripts/start-art.py`'s, its layers tinted bottom to
/// top: the paper as the page, an opening, the hatching, the lines.
/// `hover`: the group whose hover lights its lines in the accent (an SVG
/// takes its colour as it paints, so a group's hover reaches it; a text's
/// is set before, so a title under it cannot follow).
fn art(
    t: &Theme,
    base: String,
    layers: &[&str],
    w: f32,
    h: f32,
    hover: Option<SharedString>,
) -> Div {
    let mut el = div().relative().w(px(w)).h(px(h)).flex_none();
    for layer in layers {
        let colour = match *layer {
            "fill" => t.ui.bg_surface,
            "hole" => t.ornament.engrave_hole,
            "hatch" => t.ornament.engrave_hatch,
            _ => t.ornament.engrave,
        };
        let mut s = svg()
            .path(SharedString::from(format!("start/{base}.{layer}.svg")))
            .absolute()
            .top_0()
            .left_0()
            .w(px(w))
            .h(px(h))
            .text_color(c(colour));
        if *layer == "line"
            && let Some(g) = hover.clone()
        {
            let lit = c(t.ui.accent);
            s = s.group_hover(g, move |s| s.text_color(lit));
        }
        el = el.child(s);
    }
    el
}

/// A brand's mark (`cad-mark` or `pdm-mark`): its lines and its
/// warm dot.
fn mark(t: &Theme, name: &str, size: f32, line: Rgba) -> Div {
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(
            svg()
                .path(SharedString::from(format!("start/{name}.line.svg")))
                .absolute()
                .size(px(size))
                .text_color(c(line)),
        )
        .child(
            svg()
                .path(SharedString::from(format!("start/{name}.dot.svg")))
                .absolute()
                .size(px(size))
                .text_color(c(t.ornament.dot)),
        )
}

/// A colour and the plate's, the lighter first: what ruled art is filled
/// with and what its lines are drawn in, so it is a positive in a light
/// theme and in a dark one.
pub(crate) fn two_tones(colour: Rgba, plate: Rgba) -> (Rgba, Rgba) {
    if colour.luminance() >= plate.luminance() {
        (colour, plate)
    } else {
        (plate, colour)
    }
}

/// A plate as the band's: the surface inside two rules.
pub(crate) fn plate(t: &Theme) -> Div {
    div()
        .relative()
        .rounded(crate::kit::radius(4.))
        .bg(c(t.ui.bg_surface))
        .border_1()
        .border_color(c(t.ui.border_strong))
        // its inner rule
        .child(
            div()
                .absolute()
                .top(px(5.))
                .left(px(5.))
                .right(px(5.))
                .bottom(px(5.))
                .rounded(crate::kit::radius(2.))
                .border_1()
                .border_color(c(t.ui.border)),
        )
}

/// The dome from below, `strength` of `ornament.engrave` over `ground`,
/// turned by `turn` (radians), filling the box it is put in, its eye
/// across the box's middle and `eye_y` down: a fraction of the box's
/// height and points more. Half a coffer, drawn once, laid 56 times round
/// the eye, every other one mirrored (`scripts/ruled-art.py`).
///
/// The pieces overlap a little where they meet, so no gap opens as they
/// turn, and are drawn opaque, mixed with the ground, so the overlap does
/// not show. They are painted on a canvas, in one layer the size of the
/// box: GPUI puts in front whatever is painted later over an element's box
/// before it is turned, and the pieces all share one such box beside the
/// eye, so a field below the eye drawn after them would be under them.
/// GPUI also drops a sprite whose box before turning is outside what
/// shows, so the box each piece is given is where what shows of the dome
/// begins, its way to the eye in the turn.
pub(crate) fn dome(
    t: &Theme,
    ground: Rgba,
    strength: f32,
    turn: f32,
    eye_y: (f32, f32),
) -> impl IntoElement {
    let colour = c(ground.mix(t.ornament.engrave, strength));
    gpui::canvas(
        |_, _, _| (),
        move |b, _, window, cx| {
            let eye = gpui::point(
                b.origin.x + b.size.width / 2.,
                b.origin.y + b.size.height * eye_y.0 + px(eye_y.1),
            );
            let shows = b.intersect(&window.content_mask().bounds);
            if shows.is_empty() {
                return;
            }
            let scale = window.scale_factor();
            // on a whole device pixel, so it is drawn where the turn says
            let whole = |v: gpui::Pixels| px((f32::from(v) * scale).floor() / scale);
            let given = gpui::point(whole(shows.origin.x), whole(shows.origin.y));
            let piece = gpui::Bounds::new(given, gpui::size(px(DOME_W), px(DOME_H)));
            // from the box given to where the piece lies before it is turned
            let to_place = gpui::point(
                eye.x + px(DOME_LEFT) - given.x,
                eye.y + px(DOME_TOP) - given.y,
            )
            .scale(scale);
            let at = eye.scale(scale);
            let step = std::f32::consts::TAU / DOME_COFFERS as f32;
            window.paint_layer(b, |window| {
                for k in 0..DOME_COFFERS {
                    for flip in [1., -1.] {
                        // turned about the eye; the mirrored one about the
                        // line through it first
                        let moved = gpui::TransformationMatrix::unit()
                            .translate(at)
                            .rotate(gpui::radians(turn + k as f32 * step))
                            .scale(gpui::size(1., flip))
                            .translate(eye.scale(-scale))
                            .translate(to_place);
                        let _ = window.paint_svg(
                            piece,
                            SharedString::from("start/dome-wedge.svg"),
                            None,
                            moved,
                            colour,
                            cx,
                        );
                    }
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// The aqueduct across the band, shifted `by` to the left: bays side by
/// side about the band's middle, each its outline and its lines, in the
/// accent and the plate's colour at `FADE` over `ground`. The tones are
/// mixed with the ground rather than drawn see-through, as the lines
/// would show the outline through them.
fn aqueduct(t: &Theme, ground: Rgba, by: f32) -> Div {
    let (light, dark) = two_tones(t.ui.accent, t.ui.bg_surface);
    let (fill, line) = (ground.mix(light, FADE), ground.mix(dark, FADE));
    let layer = |name: &'static str, colour: Rgba| {
        svg()
            .path(name)
            .absolute()
            .top_0()
            .left_0()
            .w(px(AQUEDUCT_BAY))
            .h(px(BAND_H))
            .text_color(c(colour))
    };
    let bay = || {
        div()
            .relative()
            .flex_none()
            .w(px(AQUEDUCT_BAY))
            .h(px(BAND_H))
            .child(layer("start/aqueduct.sil.svg", fill))
            .child(layer("start/aqueduct.line.svg", line))
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(BAND_H))
        .flex()
        .justify_center()
        .child(
            div()
                .flex_none()
                .flex()
                .relative()
                .left(px(-by))
                .children((0..AQUEDUCT_BAYS).map(|_| bay())),
        )
}

/// A name set as the brand's are, in Cinzel's capitals, spaced (`em` of
/// the size): its lower case is small capitals, so a name keeps its
/// initials.
pub(crate) fn lettered(t: &Theme, text: &str, size: f32, em: f32) -> Div {
    div()
        .font_family(crate::assets::CINZEL)
        .text_size(px(size))
        .letter_spacing(px(size * em))
        .text_color(c(t.ui.text_strong))
        .child(text.to_owned())
}

/// A key as a chip after a title (`⌘N`).
fn key_chip(t: &Theme, key: String) -> Div {
    div()
        .flex_none()
        .h(px(17.))
        .px(px(5.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(3.))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .child(key_hint(key, t.ui.text_muted, 10.5))
}

// ----------------------------------------------------------- New

/// New Part, New Assembly and New Drawing… as figures side by side, a
/// faint rule between each; `captions` under each.
fn figures(state_entity: &Entity<AppState>, state: &AppState, at: At, captions: bool) -> Div {
    let t = &state.theme;
    let h = at.height();
    let gap = at.gap();
    let mut row = div().flex().items_start();
    for (i, (f, w)) in FIGS.iter().zip(at.widths()).enumerate() {
        if i > 0 {
            // a very faint rule between one figure and the next
            row = row.child(
                div()
                    .w(px(gap.max(1.)))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .mt(px(h * 0.12))
                            .w(px(1.))
                            .h(px(h * 0.88 + if captions { 44. } else { 0. }))
                            .bg(c(t.ui.border.with_alpha(0.55))),
                    ),
            );
        }
        let group = SharedString::from(format!("start-fig-{}-{}", at.word(), f.art));
        let key = state.key_label(f.command);
        let title = f.title.text();
        let mut fig = div()
            .id(group.clone())
            .group(group.clone())
            .w(px(w))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            // a hover style of its own: without one GPUI does not draw the
            // page again as the pointer comes in, and its lines stay unlit
            .hover(|s| s.cursor_pointer())
            .child(art(
                t,
                format!("{}-{}", f.art, at.word()),
                f.layers,
                w,
                h,
                Some(group.clone()),
            ));
        if captions {
            fig = fig
                .child(
                    div()
                        .mt(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(title)
                        .children(key.map(|k| key_chip(t, k))),
                )
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .text_size(px(11.5))
                        .line_height(px(15.))
                        .text_color(c(t.ui.text_muted))
                        .child(f.note.text()),
                );
        }
        row = row.child(
            fig.on_click(command(state_entity, f.command, Value::Null))
                .named(move || format!("start/{}", title.trim_end_matches('…'))),
        );
    }
    row
}

/// Open… and the other ways in, a row each, its key at the right; those
/// that open a dialog end in "…", as Open… does.
fn ways(state_entity: &Entity<AppState>, state: &AppState) -> Div {
    let t = &state.theme;
    let items: [(&str, &str, &str, &str, Value); 7] = [
        (
            "start-open",
            "d-folder",
            words::OPEN.text(),
            "file.open",
            Value::Null,
        ),
        // a part made by a script, where the engine has them
        (
            "start-algo",
            "algo-part",
            words::NEW_ALGORITHMIC_PART.text(),
            "file.new_algo",
            Value::Null,
        ),
        // templates and bend tables, the PDM on or off
        (
            "start-library",
            "library",
            words::LIBRARY.text(),
            "library.show",
            Value::Null,
        ),
        (
            "start-settings",
            "gear",
            words::SETTINGS.text(),
            "window.settings",
            Value::Null,
        ),
        (
            "start-keys",
            "keyboard",
            words::KEYBOARD_SHORTCUTS.text(),
            "window.settings",
            json!({ "page": "keymap" }),
        ),
        (
            "start-commands",
            "search",
            words::ALL_COMMANDS.text(),
            "window.palette",
            Value::Null,
        ),
        (
            "start-get-started",
            "info",
            words::GET_STARTED.text(),
            "window.get_started",
            Value::Null,
        ),
    ];
    let mut list = div().flex().flex_col().gap(px(2.));
    for (id, icon, title, cmd, args) in items {
        if !state.engine_builds(cmd) {
            continue;
        }
        // Keyboard Shortcuts is Settings' page: no key of its own
        let key = (id != "start-keys").then(|| state.key_label(cmd)).flatten();
        list = list.child(
            div()
                .id(id)
                .h(px(32.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(crate::kit::radius(8.))
                .text_size(px(12.5))
                .text_color(c(t.ui.text_muted))
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic(icon, 15., t.ui.text_muted))
                .child(div().flex_1().min_w_0().truncate().child(title))
                .children(key.map(|k| key_hint(k, t.ui.text_faint, 11.)))
                .on_click(command(state_entity, cmd, args))
                .named(move || format!("start/{title}")),
        );
    }
    list
}

// ----------------------------------------------------------- the band

/// The band's ground: the well, its motif clipped to it.
fn ground(t: &Theme, motif: Div) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_base))
        .overflow_hidden()
        .child(motif)
}

/// The PDM on: the dome turned by `turn` about its oculus, the oculus
/// with the PDM's mark, the organisation's name, the search and Open
/// PDM, and what the words find dropping from the field.
fn band_on(state_entity: &Entity<AppState>, state: &AppState, turn: f32) -> Div {
    let t = &state.theme;
    let name = state.pdm.org_name().unwrap_or(pdm!()).to_owned();
    let centred = |top: f32| {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(top))
            .flex()
            .justify_center()
    };
    // the dome turning about the oculus
    let dome = dome(t, t.ui.bg_base, DOME_FADE, turn, (0., OCULUS_Y));
    let behind = div().absolute().inset_0().child(dome);
    let mut band = div()
        .relative()
        .w_full()
        .h(px(BAND_H))
        .flex_none()
        .child(ground(t, behind))
        .child(centred(OCULUS_Y - 25.).child(mark(t, "pdm-mark", 50., t.ui.text_muted)))
        .child(centred(OCULUS_Y + 82.).child(lettered(t, &name, 17., 0.26)));
    let mismatch = state.pdm_mismatch_words();
    let signed_out = matches!(state.pdm.link, crate::pdm_state::Link::SignedOut);
    band = band.child(
        centred(FIELD_Y).child(match (&mismatch, signed_out) {
            // a server of another version: why, and the tab, which says more
            (Some(words), _) => div()
                .w(px(FIELD_W))
                .h(px(FIELD_H))
                .px(px(16.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(crate::kit::radius(10.))
                .bg(c(t.ui.bg_surface))
                .border_1()
                .border_color(c(t.ui.border_strong))
                .child(ic("error-circle", 16., t.ui.warning))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(c(t.ui.text))
                        .child(
                            words::title_open_imbrex_for_what_to(words.title.clone()).to_string(),
                        ),
                )
                .into_any_element(),
            // signed out: the way in
            (None, true) => div()
                .w(px(FIELD_W))
                .h(px(FIELD_H))
                .px(px(16.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(crate::kit::radius(10.))
                .bg(c(t.ui.bg_surface))
                .border_1()
                .border_color(c(t.ui.border_strong))
                .child(ic("search", 18., t.ui.text_faint))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .text_color(c(t.ui.text_faint))
                        .child(words::SIGN_IN_TO_SEARCH_YOUR_ORGANISATIONS.text()),
                )
                .child(crate::pdm_marks::btn(
                    state_entity,
                    t,
                    "start-sign-in",
                    words::SIGN_IN.text(),
                    None,
                    crate::pdm_marks::Btn::Primary,
                    "pdm.find",
                    json!({}),
                ))
                .into_any_element(),
            (None, false) => hero_field(state_entity, state).into_any_element(),
        }),
    );
    // Open PDM to the field's right, the field staying centred
    let key = state.key_label("pdm.find");
    band = band.child(
        div()
            .absolute()
            .top(px(FIELD_Y))
            .left(gpui::relative(0.5))
            .ml(px(FIELD_W / 2. + 12.))
            .child(
                div()
                    .id("start-open-pdm")
                    .h(px(FIELD_H))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(crate::kit::radius(10.))
                    .bg(c(t.ui.bg_surface))
                    .border_1()
                    .border_color(c(t.ui.border_strong))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(t.ui.text))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .child(ic("dock-pdm", 15., t.ui.text_muted))
                    .child(words::OPEN_IMBREX.text())
                    .children(key.map(|k| key_chip(t, k)))
                    .on_click(command(state_entity, "pdm.find", Value::Null))
                    .named(|| "start/Open the PDM".to_owned()),
            ),
    );
    // what the words find, over the page under the band
    let typing = state
        .pdm
        .view
        .field
        .as_ref()
        .is_some_and(|f| f.key == START_SEARCH);
    let f = crate::start_search::found(state);
    if typing && !f.words.is_empty() {
        band = band.child(
            centred(FIELD_Y + FIELD_H + 8.)
                .child(gpui::deferred(results(state_entity, state, &f)).priority(2)),
        );
    }
    band
}

/// The search into the PDM: its words typed in place with a caret, or
/// its hint; a click starts typing (`pdm.edit`), the × clears it.
fn hero_field(state_entity: &Entity<AppState>, state: &AppState) -> impl IntoElement {
    let t = &state.theme;
    let key = START_SEARCH;
    let v = &state.pdm.view;
    let editing = v.field.as_ref().filter(|f| f.key == key);
    let text = v.text(key).to_owned();
    let hint = words::SEARCH_IMBREXS_PARTS_ASSEMBLIES_AND_DRAWINGS.text();
    let mut ring = crate::kit::float_shadow(t, 6., 24.);
    if editing.is_some() {
        ring.push(gpui::BoxShadow::new(px(0.), px(0.), c(t.ui.accent_bg)).spread_radius(px(3.)));
    }
    let field = div()
        .id("start-search")
        .relative()
        .w(px(FIELD_W))
        .h(px(FIELD_H))
        .px(px(16.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_surface))
        .border_1()
        .border_color(c(if editing.is_some() {
            t.ui.accent
        } else {
            t.ui.border_strong
        }))
        .shadow(ring)
        .text_size(px(15.))
        .text_color(c(t.ui.text_strong))
        .overflow_hidden()
        .cursor_text()
        .child(ic(
            "search",
            18.,
            if editing.is_some() {
                t.ui.text_muted
            } else {
                t.ui.text_faint
            },
        ));
    let faint = |s: &str| {
        div()
            .min_w_0()
            .truncate()
            .text_color(c(t.ui.text_faint))
            .child(s.to_owned())
    };
    let body = match editing {
        Some(f) if f.buf.text.is_empty() => div()
            .relative()
            .child(faint(hint))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .child(crate::settings_view::typed(t, &f.buf)),
            )
            .into_any_element(),
        Some(f) => crate::settings_view::typed(t, &f.buf).into_any_element(),
        None if text.is_empty() => faint(hint).into_any_element(),
        None => div()
            .min_w_0()
            .truncate()
            .child(text.clone())
            .into_any_element(),
    };
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        editing.map_or(text.as_str(), |f| f.buf.text.as_str()),
        crate::assets::SANS,
        15.,
        crate::field_mouse::buf(move |s| {
            s.pdm
                .view
                .field
                .as_mut()
                .filter(|f| f.key == key)
                .map(|f| &mut f.buf)
        }),
        move |s| s.run("pdm.edit", json!({ "key": key })),
    );
    let words = editing.map_or(!text.is_empty(), |f| !f.buf.text.is_empty());
    let mut field = field
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .child(mouse.mark())
                .child(body),
        )
        .children(words.then(|| {
            div()
                .id("start-search-clear")
                .size(px(22.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(crate::kit::radius(5.))
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic("x", 12., t.ui.text_faint))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(command(
                    state_entity,
                    "pdm.ui",
                    json!({ "what": "start_clear" }),
                ))
                .named(|| "start/Clear Search".to_owned())
        }));
    if editing.is_some() {
        field = field.child(crate::pdm_marks::probe(state));
    }
    mouse.on(field).named(|| "start/Search".to_owned())
}

/// What the words find, dropping from the field: the project's items, then
/// other projects', the one lit opening with Enter; then the way to the
/// PDM tab's search of all of it.
fn results(state_entity: &Entity<AppState>, state: &AppState, f: &StartFound<'_>) -> AnyElement {
    let t = &state.theme;
    let p = &state.pdm;
    let lit = f.lit(p.view.start_selected);
    let mut pop = div()
        .id("start-results")
        .relative()
        .w(px(FIELD_W))
        .flex()
        .flex_col()
        .p(px(6.))
        .rounded(crate::kit::radius(10.))
        .bg(c(t.ui.bg_surface))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .shadow(crate::kit::float_shadow(t, 18., 44.))
        .occlude()
        // a press inside it does not close the field
        .child(crate::pdm_marks::probe(state));
    let group = |title: String| {
        div()
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .child(crate::kit::heading(t, title))
    };
    let elsewhere_title = if f.here.is_empty() && f.project.is_none() {
        None
    } else {
        Some(words::IN_OTHER_PROJECTS.text().to_owned())
    };
    if !f.here.is_empty() {
        if let Some(pr) = f.project {
            pop = pop.child(group(words::in_pr(&p.project_name(pr)).to_string()));
        }
        for s in &f.here {
            pop = pop.child(result_row(
                state_entity,
                state,
                s,
                &f.words,
                lit == Some(s.id),
                false,
            ));
        }
    }
    if !f.elsewhere.is_empty() {
        if let Some(title) = elsewhere_title {
            pop = pop.child(group(title).mt(px(4.)));
        }
        for s in &f.elsewhere {
            pop = pop.child(result_row(
                state_entity,
                state,
                s,
                &f.words,
                lit == Some(s.id),
                true,
            ));
        }
    }
    if f.here.is_empty() && f.elsewhere.is_empty() {
        pop = pop.child(
            div()
                .h(px(40.))
                .px(px(10.))
                .flex()
                .items_center()
                .text_size(px(12.5))
                .text_color(c(t.ui.text_faint))
                .child(if f.sending {
                    words::SEARCHING.text()
                } else {
                    words::NOTHING_MATCHES.text()
                }),
        );
    }
    let words = f.words.clone();
    pop = pop
        .child(div().h(px(1.)).mx(px(4.)).my(px(6.)).bg(c(t.ui.border)))
        .child(
            div()
                .id("start-search-all")
                .h(px(34.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(crate::kit::radius(6.))
                .cursor_pointer()
                .hover(|s| s.bg(c(t.ui.bg_hover)))
                .child(ic("arrow-right", 14., t.ui.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(c(t.ui.text_muted))
                        .child(words::search_all_of_imbrex_for_words(&words).to_string()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_faint))
                        .child(if f.more {
                            words::MORE_IN_THE_IMBREX_TAB.text()
                        } else {
                            words::IN_THE_IMBREX_TAB.text()
                        }),
                )
                .on_click(command(
                    state_entity,
                    "pdm.ui",
                    json!({ "what": "start_find" }),
                ))
                .named(|| "start/Search All of the PDM".to_owned()),
        );
    pop.into_any_element()
}

/// The words' place in a title lit, as the palette lights them.
fn lit_words(t: &Theme, title: &str, words: &str) -> gpui::StyledText {
    let lower = title.to_lowercase();
    let mut ranges: Vec<std::ops::Range<usize>> = words
        .split_whitespace()
        .filter_map(|w| {
            let w = w.to_lowercase();
            let at = lower.find(&w)?;
            // lower-casing kept the title's byte lengths (ASCII and most
            // letters): else nothing is lit rather than the wrong letters
            (lower.len() == title.len()
                && title.is_char_boundary(at)
                && title.is_char_boundary(at + w.len()))
            .then(|| at..at + w.len())
        })
        .collect();
    ranges.sort_by_key(|r| r.start);
    ranges.dedup_by(|b, a| b.start < a.end);
    let style = gpui::HighlightStyle {
        color: Some(c(t.ui.accent)),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    gpui::StyledText::new(title.to_owned()).with_highlights(ranges.into_iter().map(|r| (r, style)))
}

/// A row of what the words find: its picture, kind and title, its number,
/// revision, state and lock (and its project, found in another); lit, it
/// says Enter opens it. A click opens it.
fn result_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    words: &str,
    lit: bool,
    project: bool,
) -> AnyElement {
    let t = &state.theme;
    let id = s.id;
    let title = s.title.clone();
    let mut row = div()
        .id(SharedString::from(format!("start-found-{}", s.id.0)))
        .h(px(52.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(crate::kit::radius(8.))
        .cursor_pointer()
        .child(item_thumb(state, s, 40.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(13.))
                        .text_color(c(t.ui.text_strong))
                        .child(ic(kind_icon(s.kind), 12., t.ui.text_faint))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(lit_words(t, &s.title, words)),
                        ),
                )
                .child(item_facts(state, s, project, true)),
        );
    if lit {
        row = row
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.accent))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_faint))
                    .child(words::OPEN_2.text())
                    .child(key_chip(t, "↵".into())),
            );
    } else {
        row = row.hover(|x| x.bg(c(t.ui.bg_hover)));
    }
    row.on_click(command(
        state_entity,
        "pdm.ui",
        json!({ "what": "start_open", "item": id }),
    ))
    .named(move || format!("start-found/{title}"))
    .into_any_element()
}

/// An item's facts on one line: its project (`project`), number,
/// revision, state and, `lock`, who holds it.
fn item_facts(state: &AppState, s: &ItemSummary, project: bool, lock: bool) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let mut line = div().flex().items_center().gap(px(5.)).min_w_0();
    let mut first = true;
    let mut put = |line: Div, el: AnyElement| {
        let line = if first { line } else { line.child(sep(t)) };
        first = false;
        line.child(el)
    };
    if project {
        line = put(
            line,
            div()
                .min_w_0()
                .truncate()
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(p.project_name(s.project))
                .into_any_element(),
        );
    }
    if let Some(pn) = s.number_shown() {
        line = put(
            line,
            mono(t, pn.to_owned(), 11., t.ui.text_faint).into_any_element(),
        );
    }
    if let Some(r) = &s.revision {
        line = put(line, revision(t, r, 11., false).into_any_element());
    }
    line = put(
        line,
        state_mark(t, crate::pdm_tab::row_state(state, s), 11.).into_any_element(),
    );
    if lock && let Some(l) = s.locks.first() {
        let mine = Some(l.user.id) == p.me_id();
        line = put(
            line,
            lock_mark(t, mine, &l.user.name, 11.).into_any_element(),
        );
    }
    line
}

/// The PDM off: the aqueduct moved `drift` to the left (less than a
/// pitch of its arches, which repeat), the plate on it with the app's
/// name at its head and the three figures.
fn band_off(state_entity: &Entity<AppState>, state: &AppState, drift: f32) -> Div {
    let t = &state.theme;
    let (pw, ph) = (660., 326.);
    let plate = plate(t)
        .w(px(pw))
        .h(px(ph))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .mt(px(21.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(mark(t, "cad-mark", 26., t.ui.text_muted))
                .child(lettered(t, app!(), 14., 0.34)),
        )
        .child(
            div()
                .mt(px(19.))
                .child(figures(state_entity, state, At::Plate, true)),
        );
    div()
        .relative()
        .w_full()
        .h(px(BAND_H))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        // shifted about its middle, half a bay either way, so a wide
        // window's edges stay covered
        .child(ground(
            t,
            aqueduct(t, t.ui.bg_base, drift - AQUEDUCT_BAY / 2.),
        ))
        .child(plate)
}

// ----------------------------------------------------------- under the band

/// Under the band: New (the PDM on) and the ways in on the left, Recent,
/// and the items locked by the user on the right (the PDM on; `beside`,
/// else under the ways in).
fn lower(state_entity: &Entity<AppState>, state: &AppState, on: bool, beside: bool) -> Div {
    let t = &state.theme;
    let row = div()
        .w_full()
        .flex()
        .items_start()
        .gap(px(SIDE))
        .pt(px(34.))
        .px(px(SIDE - INSET))
        .pb(px(SIDE));
    if on {
        row.child(
            div()
                .w(px(NEW_W))
                .flex_none()
                .flex()
                .flex_col()
                .child(section_head(t, words::NEW.text(), None))
                .child(
                    div()
                        .mt(px(16.))
                        .child(figures(state_entity, state, At::Page, true)),
                )
                .child(div().mt(px(16.)).child(ways(state_entity, state)))
                .children((!beside).then(|| locked(state_entity, state, true).mt(px(28.)))),
        )
        .child(recent(state_entity, state, true))
        .children(beside.then(|| locked(state_entity, state, false)))
    } else {
        row.child(
            div()
                .w(px(WAYS_OFF_W))
                .flex_none()
                .pt(px(38.))
                .child(ways(state_entity, state)),
        )
        .child(recent(state_entity, state, false))
    }
}

/// A column's head: its name, and what is at its right.
fn section_head(t: &Theme, title: &str, right: Option<AnyElement>) -> Div {
    div()
        .h(px(30.))
        .px(px(4.))
        .flex()
        .items_center()
        .gap(px(10.))
        .child(crate::kit::heading(t, title.to_owned()))
        .child(div().flex_1())
        .children(right)
}

/// A cell's share of the row's width.
fn grow(d: Div, share: f32) -> Div {
    let mut d = d.flex_basis(px(0.)).min_w_0();
    d.style().flex_grow = Some(share);
    d.style().flex_shrink = Some(1.);
    d
}

/// How wide the versions opened are beside the name and the place.
const VERSIONS_SHARE: f32 = 1.25;

/// The table's columns: the PDM's (where, the versions opened) while it
/// is on, else the folder alone.
fn header_row(t: &Theme, pdm: bool) -> Div {
    let cell = |text: &str| div().truncate().child(text.to_owned());
    let mut row = div()
        .mt(px(8.))
        .h(px(28.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        .text_size(px(11.))
        .text_color(c(t.ui.text_faint))
        .border_b_1()
        .border_color(c(t.ui.border))
        .child(div().w(px(32.)).flex_none())
        .child(grow(cell(words::NAME.text()), 1.25))
        .child(grow(
            cell(if pdm {
                words::WHERE.text()
            } else {
                words::FOLDER.text()
            }),
            1.,
        ));
    if pdm {
        row = row.child(grow(cell(words::VERSIONS.text()), VERSIONS_SHARE));
    }
    row.child(
        div()
            .w(px(84.))
            .flex_none()
            .flex()
            .justify_end()
            .child(words::OPENED.text()),
    )
    .child(div().w(px(20.)).flex_none())
}

/// Recent: the files opened or saved lately and the PDM's items opened,
/// most recent first, as a table (All, This Computer, the PDM while it is
/// on); a click opens one, the × forgets it. An item is one line whichever
/// of its versions were opened, a pill for each of them: a pill opens its own, the line the first, the latest opened.
fn recent(state_entity: &Entity<AppState>, state: &AppState, pdm: bool) -> gpui::Stateful<Div> {
    let t = &state.theme;
    let listed = state.recent_listed();
    let show = if pdm {
        state.files.recent_show
    } else {
        RecentShow::All
    };
    let items = listed.iter().any(|r| matches!(r, Recent::Item(_)));
    let head = if state.files.ask_clear_recent {
        // Clear asks first, in its place: Esc keeps them,
        // Enter clears
        div()
            .h(px(30.))
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text))
                    .child(if items {
                        words::CLEAR_THE_RECENT_LIST_THE_FILES.text()
                    } else {
                        words::CLEAR_THE_RECENT_FILES_THE_FILES.text()
                    }),
            )
            .child(
                crate::controls::small_button(
                    "start-recent-keep",
                    t,
                    cad_words::app::CANCEL.text(),
                    true,
                )
                .on_click(command(
                    state_entity,
                    "recent.clear",
                    json!({ "cancel": true }),
                )),
            )
            .child(
                div()
                    .id("start-recent-clear-go")
                    .flex_none()
                    .h(crate::kit::dense(24.))
                    .px(crate::kit::dense(9.))
                    .flex()
                    .items_center()
                    .rounded(crate::kit::radius(6.))
                    .bg(c(t.ui.accent))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.accent_fg))
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|s| s.opacity(0.92))
                    .child(words::CLEAR.text())
                    .on_click(command(
                        state_entity,
                        "recent.clear",
                        json!({ "confirm": true }),
                    )),
            )
    } else {
        let st = state_entity.clone();
        let picker = pdm.then(|| {
            crate::controls::segmented(
                "start-recent-show",
                t,
                crate::controls::Tone::Subtle,
                vec![
                    crate::controls::Segment::new(RecentShow::All, words::ALL.text()),
                    crate::controls::Segment::new(
                        RecentShow::Computer,
                        words::THIS_COMPUTER.text(),
                    ),
                    crate::controls::Segment::new(RecentShow::Pdm, pdm!()),
                ],
                Some(&show),
                move |v: RecentShow, _, cx| {
                    st.update(cx, |s, cx| {
                        s.run("recent.show", json!({ "which": v.word() }));
                        cx.notify();
                    })
                },
            )
            .ml(px(8.))
        });
        div()
            .h(px(30.))
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(crate::kit::heading(t, words::RECENT.text()))
            .children(picker)
            .child(div().flex_1())
            .child(
                div()
                    .id("start-recent-clear")
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_faint))
                    .cursor_pointer()
                    .hover(|s| s.text_color(c(t.ui.text_muted)))
                    .child(words::CLEAR_2.text())
                    .on_click(command(state_entity, "recent.clear", Value::Null)),
            )
    };
    let mut table = div()
        .id("start-recent")
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(head)
        .child(header_row(t, pdm));
    let now = crate::pdm_time::now_ms();
    let rows: Vec<&Recent<'_>> = listed.iter().filter(|r| show.shows(r)).collect();
    if rows.is_empty() {
        table = table.child(
            div()
                .h(px(48.))
                .px(px(10.))
                .flex()
                .items_center()
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(match show {
                    _ if listed.is_empty() => words::THE_FILES_YOU_OPEN_OR_SAVE.text(),
                    RecentShow::Computer => words::NO_FILES_ON_THIS_COMPUTER_OPENED.text(),
                    RecentShow::Pdm => words::NO_ITEMS_OF_IMBREXS_OPENED_LATELY.text(),
                    RecentShow::All => words::NOTHING_OPENED_LATELY.text(),
                }),
        );
    }
    for (i, r) in rows.into_iter().enumerate() {
        table = table.child(recent_row(state_entity, state, i, r, pdm, now));
    }
    table
}

/// A file's kind as an item's, for its picture and icon.
fn file_kind(kind: &str) -> ItemKind {
    if kind == crate::files::KIND_DRAWING {
        ItemKind::Drawing
    } else if kind == crate::files::KIND_ASSEMBLY {
        ItemKind::Assembly
    } else {
        ItemKind::Part
    }
}

/// A file's picture (`recent_pictures`), its kind's icon in a well until
/// one is drawn.
fn file_picture(state: &AppState, path: &str, kind: ItemKind, size: f32) -> AnyElement {
    let t = &state.theme;
    let well = move |t: &Theme| crate::pdm_marks::thumb(t, kind, size);
    let Some((file, shown)) = state.recent_picture(path) else {
        return well(t).into_any_element();
    };
    let theme = t.clone();
    div()
        .size(px(size))
        .flex_none()
        .rounded(crate::kit::radius(size * 0.14))
        .bg(c(t.ui.bg_base))
        .overflow_hidden()
        .child(
            crate::pdm_marks::work_img(file, shown)
                .size_full()
                .with_fallback(move || well(&theme).into_any_element()),
        )
        .into_any_element()
}

fn recent_row(
    state_entity: &Entity<AppState>,
    state: &AppState,
    i: usize,
    r: &Recent<'_>,
    pdm: bool,
    now: i64,
) -> impl IntoElement {
    let t = &state.theme;
    let p = &state.pdm;
    let (picture, name, place, versions, at, remove, open) = match r {
        Recent::File(f) => {
            let path = std::path::Path::new(&f.path);
            // a STEP file or one of FreeCAD's says so, beside a part saved
            // from it
            let name = if crate::files::is_step(path) || crate::files::is_freecad(path) {
                crate::files::file_name(path)
            } else {
                path.file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| f.path.clone())
            };
            let folder = path
                .parent()
                .map(crate::file_views::home_relative)
                .unwrap_or_default();
            (
                file_picture(state, &f.path, file_kind(&f.kind), 32.),
                name,
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(ic("d-folder", 11., t.ui.text_faint))
                    .child(div().min_w_0().truncate().child(folder)),
                None,
                f.at,
                json!({ "path": f.path }),
                ("file.open_recent", json!({ "path": f.path })),
            )
        }
        // where it is in the PDM, its mark saying so
        Recent::Item(s) => {
            // its project, then its number, giving way from the end
            let mut words = p.project_name(s.project);
            if let Some(pn) = s.number_shown() {
                words = cad_words::app::clauses(&words, &pn).to_string();
            }
            let place = div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(ic("dock-pdm", 11., t.ui.text_faint))
                .child(div().min_w_0().truncate().child(words));
            // a lock is on its version's pill: beside the name it was read
            // as what the line opens
            let opened = state.pdm_opened(s);
            (
                item_thumb(state, s, 32.),
                s.title.clone(),
                place,
                Some(crate::pdm_recent::pills(
                    state_entity,
                    state,
                    s,
                    &opened,
                    "start-recent",
                )),
                state
                    .settings
                    .pdm
                    .recent_at
                    .get(&s.id)
                    .copied()
                    .unwrap_or(0),
                json!({ "item": s.id }),
                (
                    "pdm.open_version",
                    crate::pdm_recent::opens(s.id, opened.first()),
                ),
            )
        }
    };
    let group = SharedString::from(format!("start-recent-row-{i}"));
    let label = name.clone();
    let mut row = div()
        .id(("start-recent-row", i))
        .group(group.clone())
        .h(px(48.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        .border_b_1()
        .border_color(c(t.ui.border))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(picture)
        // a long name ends in … in its cell; the place gives way first
        .child(
            grow(div(), 1.25)
                .truncate()
                .text_size(px(13.))
                .text_color(c(t.ui.text_strong))
                .child(name),
        )
        .child(
            grow(place, 1.)
                .overflow_hidden()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_faint)),
        );
    if pdm {
        row = row.child(grow(div(), VERSIONS_SHARE).children(versions));
    }
    row.child(
        div()
            .w(px(84.))
            .flex_none()
            .flex()
            .justify_end()
            .text_size(px(11.5))
            .text_color(c(t.ui.text_faint))
            .child(if at > 0 {
                crate::pdm_time::when(at, now)
            } else {
                String::new()
            }),
    )
    .child(
        div()
            .id(("start-recent-x", i))
            .size(px(20.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(4.))
            .invisible()
            .group_hover(group, |s| s.visible())
            .hover(|s| s.bg(c(t.ui.bg_surface)))
            .child(ic("x", 11., t.ui.text_muted))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(command(state_entity, "recent.remove", remove)),
    )
    .on_click(command(state_entity, open.0, open.1))
    .named(move || format!("start-recent/{label}"))
}

// ----------------------------------------------------------- locked

/// The items the user has locked, the latest first: a card each with its
/// picture, number, revision and state, and since when; a click opens it.
/// `under`: in New's column, as wide as it, else a column of its own.
fn locked(state_entity: &Entity<AppState>, state: &AppState, under: bool) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let me = p.me_id();
    let mut mine: Vec<(&ItemSummary, i64)> = p
        .browse
        .mine
        .as_ref()
        .map(|f| {
            f.items
                .iter()
                .map(|s| {
                    // the newest of the user's locks on it
                    let since = s
                        .locks
                        .iter()
                        .filter(|l| Some(l.user.id) == me)
                        .map(|l| l.taken_at)
                        .max()
                        .unwrap_or(0);
                    // the list holds it as it is now, when it does
                    (p.summary(s.id).unwrap_or(s), since)
                })
                .collect()
        })
        .unwrap_or_default();
    mine.sort_by_key(|(_, since)| std::cmp::Reverse(*since));
    let count = (!mine.is_empty()).then(|| {
        div()
            .text_size(px(11.5))
            .text_color(c(t.ui.text_faint))
            .child(mine.len().to_string())
            .into_any_element()
    });
    let col = if under {
        div().w_full()
    } else {
        div()
            .w(gpui::relative(0.22))
            .min_w(px(280.))
            .max_w(px(408.))
            .flex_none()
    };
    let mut col = col.flex().flex_col().gap(px(10.)).child(section_head(
        t,
        words::LOCKED_BY_YOU.text(),
        count,
    ));
    if mine.is_empty() {
        col = col.child(
            div()
                .px(px(4.))
                .text_size(px(12.))
                .text_color(c(t.ui.text_faint))
                .child(match &p.link {
                    Link::SignedOut => words::SIGN_IN_TO_SEE_WHAT_YOU.text(),
                    _ if p.browse.mine.is_some() => words::NOTHING_IS_LOCKED_BY_YOU.text(),
                    // why was said as it failed
                    Link::Online if p.browse.mine_failed => {
                        cad_words::ui::pdm_tab::NOT_LOADED.text()
                    }
                    Link::Online | Link::Connecting => words::LOADING.text(),
                    _ => p.not_loaded().text(),
                }),
        );
    }
    let now = crate::pdm_time::now_ms();
    for (s, since) in mine {
        let id = s.id;
        let title = s.title.clone();
        let when = if since > 0 {
            words::locked_by_you_since_now(&(crate::pdm_time::when_lower(since, now))).to_string()
        } else {
            words::LOCKED_BY_YOU.text().to_owned()
        };
        col = col.child(
            div()
                .id(SharedString::from(format!("start-locked-{}", s.id.0)))
                .p(px(10.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(crate::kit::radius(10.))
                .border_1()
                .border_color(c(t.ui.border))
                .bg(c(t.ui.bg_elevated))
                .cursor_pointer()
                .hover(|x| x.border_color(c(t.ui.border_strong)))
                .child(item_thumb(state, s, 64.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(13.))
                                .text_color(c(t.ui.text_strong))
                                .child(ic(kind_icon(s.kind), 12., t.ui.text_faint))
                                .child(div().min_w_0().truncate().child(title.clone())),
                        )
                        .child(item_facts(state, s, false, false))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(11.))
                                .text_color(c(t.pdm.lock_mine))
                                .child(ic("lock", 11., t.pdm.lock_mine))
                                .child(div().min_w_0().truncate().child(when)),
                        ),
                )
                .on_click(command(
                    state_entity,
                    "pdm.open_version",
                    json!({ "item": id }),
                ))
                .named(move || format!("start-locked/{title}")),
        );
    }
    col
}
