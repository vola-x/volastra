//! Small building blocks shared by the panels: icons, key chips, buttons,
//! tooltips, and the command dispatch closure every clickable uses.

use crate::app_state::AppState;
use crate::assets::{MONO, icon};
use crate::icon_look::{IconSize, IconStyle};
use crate::theme_bridge::hsla;
use cad_theme::{Rgba, Theme};
use cad_words::ui::kit as words;
use gpui::{
    AnyView, App, AppContext, BoxShadow, ClickEvent, Context, Entity, Hsla, IntoElement,
    ParentElement, Render, SharedString, Styled, Svg, Window, div, px, svg,
};
use serde_json::Value;

/// Corner radius (Settings › Appearance): Relaxed is the islands as
/// drawn (10 px islands), Tight halves every corner, Square has none, as
/// classic CAD. Circles and pills stay round (`rounded_full`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corners {
    Square,
    Tight,
    Relaxed,
}

/// Density (Settings › Appearance): how large icons are and how much room
/// is round them, the gaps between panels included. Regular is as drawn;
/// text keeps its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Compact,
    Regular,
    Comfortable,
}

impl Corners {
    pub fn from_id(id: &str) -> Corners {
        match id {
            "square" => Corners::Square,
            "tight" => Corners::Tight,
            _ => Corners::Relaxed,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Corners::Square => "square",
            Corners::Tight => "tight",
            Corners::Relaxed => "relaxed",
        }
    }
}

impl Density {
    pub fn from_id(id: &str) -> Density {
        match id {
            "compact" => Density::Compact,
            "comfortable" => Density::Comfortable,
            _ => Density::Regular,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Density::Compact => "compact",
            Density::Regular => "regular",
            Density::Comfortable => "comfortable",
        }
    }

    fn factor(self) -> f32 {
        match self {
            Density::Compact => 0.84,
            Density::Regular => 1.0,
            Density::Comfortable => 1.2,
        }
    }
}

// One shell, one style: read by every view as it renders, set by
// Settings. Global rather than threaded through every builder (there are
// some 170 radii and as many sizes).
static CORNERS: Look = Look::new(2);
static DENSITY: Look = Look::new(1);

/// One of Settings' looks, the same for every window. A test has its own: the
/// tests beside it set theirs as they make their app states.
struct Look(std::sync::atomic::AtomicU8);

impl Look {
    const fn new(of: u8) -> Self {
        Self(std::sync::atomic::AtomicU8::new(of))
    }

    #[cfg(not(test))]
    fn set(&self, of: u8) {
        self.0.store(of, std::sync::atomic::Ordering::Relaxed);
    }

    #[cfg(not(test))]
    fn get(&self) -> u8 {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }

    #[cfg(test)]
    fn set(&self, of: u8) {
        TEST_LOOKS.with(|l| l.borrow_mut().insert(std::ptr::from_ref(self), of));
    }

    #[cfg(test)]
    fn get(&self) -> u8 {
        TEST_LOOKS
            .with(|l| l.borrow().get(&std::ptr::from_ref(self)).copied())
            .unwrap_or_else(|| self.0.load(std::sync::atomic::Ordering::Relaxed))
    }
}

#[cfg(test)]
thread_local! {
    static TEST_LOOKS: std::cell::RefCell<std::collections::HashMap<*const Look, u8>> =
        std::cell::RefCell::default();
}

pub fn set_corners(corners: Corners) {
    CORNERS.set(corners as u8);
}

pub fn corners() -> Corners {
    match CORNERS.get() {
        0 => Corners::Square,
        1 => Corners::Tight,
        _ => Corners::Relaxed,
    }
}

pub fn set_density(density: Density) {
    DENSITY.set(density as u8);
}

pub fn density() -> Density {
    match DENSITY.get() {
        0 => Density::Compact,
        2 => Density::Comfortable,
        _ => Density::Regular,
    }
}

/// A corner drawn at `relaxed` px with Relaxed corners, as set.
pub fn radius(relaxed: f32) -> gpui::Pixels {
    px(radius_f(relaxed))
}

pub fn radius_f(relaxed: f32) -> f32 {
    match corners() {
        Corners::Square => 0.,
        Corners::Tight => (relaxed * 0.5).round().max(relaxed.min(1.)),
        Corners::Relaxed => relaxed,
    }
}

/// A size or a space drawn at `regular` px at Regular density, as set
/// (to the half pixel).
pub fn dense(regular: f32) -> gpui::Pixels {
    px(dense_f(regular))
}

/// How much Density scales sizes: 1 at Regular.
pub fn density_factor() -> f32 {
    density().factor()
}

pub fn dense_f(regular: f32) -> f32 {
    (regular * density().factor() * 2.).round() / 2.
}

/// Space between and round the panels: 6 px at Regular density.
pub fn gap(regular: f32) -> gpui::Pixels {
    px(match density() {
        Density::Compact => (regular * 0.5).round(),
        Density::Regular => regular,
        Density::Comfortable => (regular * 1.5).round(),
    })
}

pub fn c(color: Rgba) -> Hsla {
    hsla(color)
}

/// How one-line text fits its box. gpui lays out as
/// flexbox but measures text at its narrowest as the whole line, not the
/// longest word as a browser does: text in a flex row neither shrinks nor
/// wraps unless its box may be narrower than it (`min_w_0`, or
/// `overflow_hidden`, which `truncate` includes). Text that must stay on
/// one line says which of two it is:
/// - gpui's `truncate()`: ends in … where its box is narrower. Names,
///   titles, anything typed or read from a file. It holds the text alone,
///   not in a `.flex()` box, where the text is a flex item that keeps its
///   width and is cut without the ….
/// - `grows_to_text()`: its box is as wide as the text, and nothing round
///   it has a fixed width. A chip floating in the view, a button in a row
///   with room, a short word of the app's, typed text a field scrolls.
///
/// Wrapping is the default; in a flex row the text's box needs
/// `min_w_0`. `make check` refuses `whitespace_nowrap` anywhere but here
/// (`scripts/check-text-fit.sh`).
/// A catalogue text drawn in the language showing as it is drawn: a view's
/// one way to put a [`cad_words::Text`] or [`cad_words::Msg`] on
/// screen.
pub trait Said {
    fn said(&self) -> gpui::SharedString;
}

impl Said for cad_words::Text {
    fn said(&self) -> gpui::SharedString {
        match self.render() {
            std::borrow::Cow::Borrowed(s) => s.into(),
            std::borrow::Cow::Owned(s) => s.into(),
        }
    }
}

impl Said for cad_words::Msg {
    fn said(&self) -> gpui::SharedString {
        self.text().into()
    }
}

pub trait TextFit: Styled + Sized {
    /// One line, its box as wide as the text: only where nothing round it
    /// has a fixed width (else `truncate`).
    fn grows_to_text(self) -> Self {
        self.whitespace_nowrap()
    }
}

impl<E: Styled> TextFit for E {}

/// `text` as it is drawn where it wraps and may name a file: with a place to
/// break after each folder. A word is never broken, and a path is one word, which
/// would run out of its box.
pub fn paths_wrap(text: &str) -> String {
    const BREAK: char = '\u{200b}';
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        out.push(ch);
        if matches!(ch, '/' | '\\') {
            out.push(BREAK);
        }
    }
    out
}

/// A section's heading in a panel: sentence case as written (never
/// upper-cased, never Title Case), semibold, muted; the one heading every
/// panel uses, parts', drawings' and assemblies'.
pub fn heading(t: &Theme, text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(c(t.ui.text_muted))
        .child(text.into())
}

/// Icons (Settings › Appearance › Icons): one colour or
/// each family's, and how large, read by every icon as it draws (as
/// Corners and Density are), with the theme's icon colours the style
/// needs. Set by Settings and by `AppState::set_theme`.
static ICON_STYLE: Look = Look::new(IconStyle::Coloured as u8);
static ICON_SIZE: Look = Look::new(1);

thread_local! {
    /// The theme icons are coloured from (one theme for every window).
    static ICON_THEME: std::cell::RefCell<Option<Theme>> = const { std::cell::RefCell::new(None) };
}

pub fn set_icon_style(style: IconStyle) {
    ICON_STYLE.set(style as u8);
}

pub fn icon_style() -> IconStyle {
    match ICON_STYLE.get() {
        1 => IconStyle::Coloured,
        _ => IconStyle::Plain,
    }
}

pub fn set_icon_size(size: IconSize) {
    ICON_SIZE.set(size as u8);
}

pub fn icon_size() -> IconSize {
    match ICON_SIZE.get() {
        0 => IconSize::Small,
        2 => IconSize::Large,
        _ => IconSize::Standard,
    }
}

/// The theme coloured icons take their colours from.
pub fn set_icon_theme(theme: &Theme) {
    ICON_THEME.with(|t| *t.borrow_mut() = Some(theme.clone()));
}

/// An icon drawn at `regular` px at Regular density and Standard icon
/// size, as set (to the half pixel): every icon's size, `ic`'s and an
/// extension's own.
pub fn icon_px(regular: f32) -> gpui::Pixels {
    px((regular * density().factor() * icon_size().factor() * 2.).round() / 2.)
}

/// A stroked icon from `assets/icons`, tinted `color`; coloured, its
/// layers in its family's colours (`icon_look`). Always a box of the
/// icon's size holding it, so a coloured one and a plain one lay out
/// alike.
pub fn ic(name: &str, size: f32, color: Rgba) -> gpui::Div {
    let s = icon_px(size);
    let layer = |path: SharedString, color: Rgba| {
        svg()
            .path(path)
            .absolute()
            .top_0()
            .left_0()
            .size(s)
            .text_color(c(color))
    };
    let paint = if icon_style() == IconStyle::Coloured {
        ICON_THEME.with(|t| {
            t.borrow()
                .as_ref()
                .and_then(|t| crate::icon_look::Paint::of(name, color, t))
        })
    } else {
        None
    };
    let el = div().relative().size(s).flex_none();
    let Some((look, paint)) = paint else {
        return el.child(layer(icon(name), color));
    };
    let base = crate::icon_look::base_of(name);
    let path = |layer: &str| SharedString::from(format!("icons/colour/{base}.{layer}.svg"));
    let el = match paint.fill {
        Some(fill) => el.child(layer(path("fill"), fill)),
        None => el,
    };
    if look.reference {
        el.child(layer(path("line"), paint.outline))
            .child(layer(path("ref"), paint.reference))
    } else {
        el.child(layer(icon(name), paint.outline))
    }
}

/// [`ic`] as one SVG, always plain: for what must be an SVG (the turning
/// spinner, which GPUI transforms).
pub fn ic_svg(name: &str, size: f32, color: Rgba) -> Svg {
    svg()
        .path(icon(name))
        .size(icon_px(size))
        .flex_none()
        .text_color(c(color))
}

/// Runs a registry command on click. Failures land in the status bar.
pub fn command(
    state: &Entity<AppState>,
    id: &'static str,
    args: Value,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let state = state.clone();
    move |_, _, cx| {
        state.update(cx, |s, cx| {
            s.run(id, args.clone());
            cx.notify();
        });
    }
}

/// A measured value a click copies: in the numbers' face,
/// lit under the pointer, its tooltip saying so; clicked, it goes onto
/// the clipboard as shown (`edit.copy_value`) and says "Copied" for a
/// moment. `key` tells it from the other values showing.
pub fn copy_value(
    state: &Entity<AppState>,
    s: &AppState,
    key: String,
    value: String,
    size: f32,
) -> gpui::Stateful<gpui::Div> {
    use gpui::{InteractiveElement, StatefulInteractiveElement};
    let t = &s.theme;
    let copied = s.just_copied(&key);
    let theme = t.clone();
    let hover = c(t.ui.bg_hover);
    let el = div()
        .id(SharedString::from(format!("copy:{key}")))
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(4.))
        .mr(px(-4.))
        .rounded(radius(4.))
        .text_size(px(size))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .grows_to_text();
    let el = if copied {
        el.text_color(c(t.ui.success))
            .child(ic("check", size, t.ui.success))
            .child(words::COPIED.text())
    } else {
        el.font_family(MONO)
            .text_color(c(t.ui.text_strong))
            .child(value.clone())
    };
    el.tooltip(move |_, cx| Tooltip::view(words::CLICK_TO_COPY.text(), None, &theme, cx))
        .on_click(command(
            state,
            "edit.copy_value",
            serde_json::json!({ "text": value, "key": key }),
        ))
}

/// The floating-panel shadow (popovers, toolbars, the HUD).
pub fn float_shadow(theme: &Theme, y: f32, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.), px(y), c(theme.ui.shadow)).blur_radius(px(blur))]
}

/// A monospace key hint, e.g. `S` or `⌘↵`.
pub fn key_hint(text: impl Into<SharedString>, color: Rgba, size: f32) -> impl IntoElement {
    div()
        .font_family(MONO)
        .text_size(px(size))
        .text_color(c(color))
        .child(text.into())
}

/// Keymap chord to the glyphs a Mac user reads: `cmd-enter` -> `⌘↵`,
/// `cmd-down` -> `⌘↓`; a sequence (`cmd-k cmd-t`) chord by chord, a
/// space between (the keymap's, framework-free and tested there).
pub use cad_commands::keymap::chord_label;

/// A short hover label, Zed style; a greyed control's says why under its
/// title.
pub struct Tooltip {
    text: SharedString,
    keys: Option<SharedString>,
    why: Option<SharedString>,
    theme: Theme,
    /// The key pressed last as it came up (`key_pressed`).
    keys_then: u64,
    /// [`MENU_OPEN`] as it was made.
    menu_then: bool,
}

/// How many keys were pressed since the app started: a tooltip up as one is
/// goes, as a dialog or a tool the key opens would lie under it.
static KEYS_PRESSED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A key was pressed in a window.
pub fn key_pressed() {
    KEYS_PRESSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// A menu is open: a tooltip up before it was lies over its rows, and goes. A row's own is made while it is open, and stays.
static MENU_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a menu is open, said as the window draws.
pub(crate) fn menu_open(open: bool) {
    MENU_OPEN.store(open, std::sync::atomic::Ordering::Relaxed);
}

/// `el`, a control or a group of them, where the document showing cannot be
/// changed here (`why`, `AppState::locked_why`): faint, as it
/// reads, nothing in it answering the pointer but the wheel, and `why` in its
/// tooltip. With no `why` it is `el` as it is.
pub fn inert(
    id: impl Into<SharedString>,
    el: impl IntoElement,
    why: Option<&SharedString>,
    t: &Theme,
) -> gpui::AnyElement {
    let Some(why) = why.cloned() else {
        return el.into_any_element();
    };
    div()
        .relative()
        .min_w_0()
        .child(div().opacity(INERT).child(el))
        .child(inert_cover(id.into(), why, t))
        .into_any_element()
}

/// What lies over a control that cannot be used: it takes the pointer, the
/// wheel aside, and says `why` in its tooltip.
fn inert_cover(id: SharedString, why: SharedString, t: &Theme) -> impl IntoElement {
    use gpui::{InteractiveElement as _, StatefulInteractiveElement as _};
    let t = t.clone();
    div()
        .id(gpui::ElementId::from(SharedString::from(format!(
            "inert-{id}"
        ))))
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .block_mouse_except_scroll()
        .tooltip(move |_, cx| Tooltip::view(why.clone(), None, &t, cx))
}

thread_local! {
    /// Where the pointer last moved on something laid over the 3D view or a
    /// drawing ([`OverView`]).
    static OVER_VIEW: std::cell::Cell<Option<gpui::Point<gpui::Pixels>>> =
        const { std::cell::Cell::new(None) };
}

/// A bar, dock or card laid over the 3D view or a drawing. The pointer on it is not on the
/// view, so nothing behind it lights; a drag begun in the view
/// goes on over it, which one that takes the pointer (`occlude`) would stop.
pub(crate) trait OverView: gpui::InteractiveElement + Sized {
    fn over_view(self) -> Self {
        self.on_mouse_move(|e, _, _| OVER_VIEW.set(Some(e.position)))
    }
}

impl<E: gpui::InteractiveElement> OverView for E {}

/// Whether the pointer's move to `at`, which the view hears after what lies
/// over it, was on something over the view.
pub(crate) fn on_what_is_over_the_view(at: gpui::Point<gpui::Pixels>) -> bool {
    OVER_VIEW.get() == Some(at)
}

/// How faint a control that cannot be used here is drawn: still read.
pub const INERT: f32 = 0.6;

thread_local! {
    /// What the document showing in the window being drawn refuses, set as
    /// the window starts to draw (`Workspace::view`): a control drawn with
    /// only the theme to hand asks it ([`refused`]), so one added needs
    /// nothing passed to it.
    static READ_ONLY: std::cell::RefCell<crate::app_state::read_only::ReadOnly> =
        std::cell::RefCell::new(crate::app_state::read_only::ReadOnly::default());
}

pub(crate) fn set_read_only(read_only: crate::app_state::read_only::ReadOnly) {
    READ_ONLY.with(|r| *r.borrow_mut() = read_only);
}

/// Why the document showing refuses `command` now: it changes it, and it
/// cannot be changed here. For what is drawn alone; state asks
/// `AppState::read_only`.
pub(crate) fn refused(command: &str) -> Option<SharedString> {
    READ_ONLY.with(|r| {
        r.borrow()
            .refuses(command)
            .map(|why| why.to_string().into())
    })
}

/// `el`, a control that runs `command`, as it is, or where the document
/// showing refuses the command faint and answering nothing, as [`inert`] has
/// it, its own box and place in the row kept.
pub(crate) fn unless_refused<E: Styled + ParentElement>(
    id: impl Into<SharedString>,
    command: &str,
    el: E,
    t: &Theme,
) -> E {
    match refused(command) {
        None => el,
        Some(why) => el
            .relative()
            .opacity(INERT)
            .child(inert_cover(id.into(), why, t)),
    }
}

impl Tooltip {
    pub fn view(
        text: impl Into<SharedString>,
        keys: Option<String>,
        theme: &Theme,
        cx: &mut App,
    ) -> AnyView {
        Self::why(text, keys, None, theme, cx)
    }

    /// With why the control cannot run now, under the title: "Not built
    /// yet" for a stub (decision 3), "Finish what you are doing first"
    /// (`app_state::FINISH_FIRST`), ...
    pub fn why(
        text: impl Into<SharedString>,
        keys: Option<String>,
        why: Option<String>,
        theme: &Theme,
        cx: &mut App,
    ) -> AnyView {
        let tip = Tooltip {
            text: text.into(),
            keys: keys.map(Into::into),
            why: why.map(Into::into),
            theme: theme.clone(),
            keys_then: KEYS_PRESSED.load(std::sync::atomic::Ordering::Relaxed),
            menu_then: MENU_OPEN.load(std::sync::atomic::Ordering::Relaxed),
        };
        cx.new(|_| tip).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = &self.theme;
        let menu = MENU_OPEN.load(std::sync::atomic::Ordering::Relaxed);
        if KEYS_PRESSED.load(std::sync::atomic::Ordering::Relaxed) != self.keys_then
            || menu && !self.menu_then
        {
            return div();
        }
        div()
            .font(crate::assets::ui_font())
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(4.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(float_shadow(t, 4., 12.))
            .text_size(px(12.))
            .text_color(c(t.ui.text))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(self.text.clone())
                    .children(self.why.clone().map(|w| {
                        div()
                            .text_size(px(11.5))
                            .text_color(c(t.ui.text_muted))
                            .child(w)
                    })),
            )
            .children(self.keys.clone().map(|k| key_hint(k, t.ui.text_faint, 11.)))
    }
}

/// "Loading" and a turning spinner, centred over what it is a child of
/// (the view, the start page) while a file opens or imports and its
/// first build runs. Clicks pass through it. `still`
/// holds the spinner where it starts, so a capture is the same each run
/// (the harness's `hold_loading`).
/// `step` is its second line, what the open is doing ("Meshing 15
/// parts"); `stop` beside them, the tab's Stop while its file opens
/// (`loading_stop`).
pub fn loading_overlay(
    theme: &Theme,
    still: bool,
    step: Option<String>,
    stop: Option<gpui::AnyElement>,
) -> gpui::AnyElement {
    let lines = div()
        .flex()
        .flex_col()
        .gap(dense(6.))
        .child(loading_row(theme, words::LOADING.text(), still))
        .children(step.map(|step| {
            div()
                .text_size(px(12.))
                .text_color(c(theme.ui.text_muted))
                .child(step)
        }));
    // Stop beside what it stops
    let card = loading_box(theme)
        .gap(dense(16.))
        .child(lines)
        .children(stop);
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(card)
        .into_any_element()
}

/// Stop on the Loading card of a tab opening: `close`,
/// the tab's `file.close`, which stops its file's read.
pub fn loading_stop(
    entity: &gpui::Entity<AppState>,
    theme: &Theme,
    label: &str,
    close: Value,
) -> gpui::AnyElement {
    use crate::targets::Named as _;
    use gpui::StatefulInteractiveElement as _;
    let tip: SharedString = words::stop_opening_label_and_close_its(&label)
        .to_string()
        .into();
    let tip_theme = theme.clone();
    crate::controls::small_button("loading-stop", theme, words::STOP.text(), true)
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &tip_theme, cx))
        .on_click(command(entity, "file.close", close))
        .named(|| "loading/stop".into())
        .into_any_element()
}

/// The Loading card: what is under way and a turning spinner (a part
/// opening). A long kernel task holding the app says so in
/// a pill at the bottom of the view instead (`shell`).
pub fn loading_card(theme: &Theme, label: impl Into<SharedString>, still: bool) -> gpui::Div {
    loading_box(theme).child(loading_row(theme, label, still))
}

/// The Loading card's box.
fn loading_box(theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .px(dense(16.))
        .py(dense(10.))
        .rounded(radius(8.))
        .bg(c(theme.ui.bg_elevated))
        .border_1()
        .border_color(c(theme.ui.border))
        .shadow(float_shadow(theme, 6., 18.))
}

/// The Loading card's first line: what is under way and the spinner.
fn loading_row(theme: &Theme, label: impl Into<SharedString>, still: bool) -> gpui::Div {
    use gpui::{Animation, AnimationExt, Transformation, percentage};
    let spinner = ic_svg("spinner", 16., theme.ui.accent);
    let spinner = if still {
        spinner.into_any_element()
    } else {
        spinner
            .with_animation(
                "loading-spinner",
                Animation::new(std::time::Duration::from_millis(900)).repeat(),
                |icon, k| icon.with_transformation(Transformation::rotate(percentage(k))),
            )
            .into_any_element()
    };
    div()
        .flex()
        .items_center()
        .gap(dense(10.))
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(c(theme.ui.text_strong))
        .child(label.into())
        .child(spinner)
}

/// A spinner turning, or held still for a capture (the harness's
/// `hold_busy`, `AppState::hold_still`): one turning would differ from
/// run to run.
pub fn spinner_or_still(
    id: impl Into<gpui::ElementId>,
    size: f32,
    color: Rgba,
    still: bool,
) -> gpui::AnyElement {
    use gpui::IntoElement;
    if still {
        ic_svg("spinner", size, color).into_any_element()
    } else {
        spinner(id, size, color)
    }
}

/// A small spinner turning, for a button or a line whose work is under
/// way (a commit going up); `id` is unique where it shows.
pub fn spinner(id: impl Into<gpui::ElementId>, size: f32, color: Rgba) -> gpui::AnyElement {
    use gpui::{Animation, AnimationExt, IntoElement, Transformation, percentage};
    ic_svg("spinner", size, color)
        .with_animation(
            id,
            Animation::new(std::time::Duration::from_millis(900)).repeat(),
            |icon, k| icon.with_transformation(Transformation::rotate(percentage(k))),
        )
        .into_any_element()
}
