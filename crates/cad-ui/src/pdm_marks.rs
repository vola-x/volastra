//! The PDM's small marks, one look everywhere: a state is a small dot in its
//! level's colour (a ring for Draft) before its word in the muted text; a
//! revision is plain mono text, an obsolete one struck through; a lock is
//! its icon in `pdm.lock_mine` or `pdm.lock_other` with who holds it; a
//! person is their initials in a circle; an item is its kind's icon.

use crate::assets::MONO;
use crate::kit::{TextFit as _, c, ic};
use crate::pdm_view::ItemState;
use cad_theme::{Rgba, Theme};
use cad_words::ui::pdm_marks as words;
use gpui::{Div, IntoElement, ParentElement, Styled, div, px};
use pdm_protocol::{ItemKind, Level, Revision};

/// A state's colour.
pub fn state_color(t: &Theme, s: ItemState) -> Rgba {
    match s {
        ItemState::Draft => t.pdm.draft,
        ItemState::InReview => t.pdm.review,
        ItemState::Prototype => t.pdm.prototype,
        ItemState::Production => t.pdm.production,
        ItemState::Obsolete => t.pdm.obsolete,
    }
}

/// A level's colour (its revision labels).
pub fn level_color(t: &Theme, l: Level) -> Rgba {
    match l {
        Level::Production => t.pdm.production,
        Level::Prototype => t.pdm.prototype,
    }
}

/// The dot before a state's word: a ring for Draft.
pub fn dot(t: &Theme, s: ItemState, size: f32) -> Div {
    let col = state_color(t, s);
    let d = div().size(px(size)).flex_none().rounded_full();
    if s == ItemState::Draft {
        d.border_1().border_color(c(col))
    } else {
        d.bg(c(col))
    }
}

/// "○ Draft", "● Production": the dot and the word.
pub fn state_mark(t: &Theme, s: ItemState, size: f32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .flex_none()
        .text_size(px(size))
        .text_color(c(t.ui.text_muted))
        .child(dot(t, s, (size * 0.5).max(5.)))
        .child(s.word())
}

/// A revision's label: mono, struck through when obsolete; in its level's
/// colour when `tinted` (the graph's), else plain.
pub fn revision(t: &Theme, r: &Revision, size: f32, tinted: bool) -> Div {
    let col = if r.obsolete {
        t.ui.text_faint
    } else if tinted {
        level_color(t, r.level)
    } else {
        t.ui.text
    };
    let mut d = div()
        .flex_none()
        .font_family(MONO)
        .text_size(px(size))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(c(col))
        .child(r.label.clone());
    if r.obsolete {
        d = d.line_through();
    }
    d
}

/// A revision's tag's colours: its text and what is behind it.
pub fn revision_colors(t: &Theme, r: &Revision) -> (Rgba, Rgba) {
    if r.obsolete {
        (t.pdm.obsolete, t.pdm.obsolete_bg)
    } else {
        match r.level {
            Level::Production => (t.pdm.production, t.pdm.production_bg),
            Level::Prototype => (t.pdm.prototype, t.pdm.prototype_bg),
        }
    }
}

/// A revision as a tag on its version (a small pill in its level's tint,
/// as plain as Open was, so a release is seen at a glance in the graph);
/// struck through and grey when obsolete.
pub fn revision_pill(t: &Theme, r: &Revision, size: f32) -> Div {
    let (col, bg) = revision_colors(t, r);
    let mut d = div()
        .flex_none()
        .h(px(size + 5.))
        .px(px(5.))
        .flex()
        .items_center()
        .rounded(crate::kit::radius(4.))
        .bg(c(bg))
        .font_family(MONO)
        .text_size(px(size))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(c(col))
        .child(r.label.clone());
    if r.obsolete {
        d = d.line_through();
    }
    d
}

/// A branch's name where it has got to (the graph says the branch, not
/// only the version): on its latest version's row, in its lane's colour,
/// so a lane two branches share says where one ends and the next goes on.
/// A long name ends in …, giving way to the row's message, which keeps
/// some room (`BRANCH_PILL_ROOM`).
pub fn branch_pill(
    t: &Theme,
    id: impl Into<gpui::SharedString>,
    name: &str,
    lane: Rgba,
    size: f32,
) -> gpui::Stateful<Div> {
    let tip = words::name_the_branchs_latest_version(&name).to_string();
    branch_pill_saying(t, id, name, lane, size, tip)
}

/// A branch's pill saying `tip` on hover (a row of work: what it is).
pub fn branch_pill_saying(
    t: &Theme,
    id: impl Into<gpui::SharedString>,
    name: &str,
    lane: Rgba,
    size: f32,
    tip: String,
) -> gpui::Stateful<Div> {
    use gpui::{InteractiveElement, StatefulInteractiveElement};
    let theme = t.clone();
    div()
        .id(id.into())
        .flex_shrink(1.)
        .min_w(px(56.))
        .max_w(px(150.))
        .h(px(size + 5.))
        .px(px(5.))
        .flex()
        .items_center()
        .gap(px(3.))
        .rounded(crate::kit::radius(4.))
        .bg(c(lane.with_alpha(0.14)))
        .child(ic("branch", size - 1., lane))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(MONO)
                .text_size(px(size))
                .text_color(c(lane))
                .child(name.to_owned()),
        )
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
}

/// The least a version's message keeps beside a branch's pill.
pub const BRANCH_PILL_ROOM: f32 = 72.;

/// A label typed as plain mono text (a revision in a list: "B", "P2").
pub fn mono(t: &Theme, text: impl Into<String>, size: f32, col: Rgba) -> Div {
    let _ = t;
    div()
        .flex_none()
        .font_family(MONO)
        .text_size(px(size))
        .text_color(c(col))
        .child(text.into())
}

/// A lock and who holds it: "🔒 You" in the user's colour, "🔒 Chloe
/// Sullivan" in another's.
pub fn lock_mark(t: &Theme, mine: bool, who: &str, size: f32) -> Div {
    let col = if mine {
        t.pdm.lock_mine
    } else {
        t.pdm.lock_other
    };
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .flex_none()
        .text_size(px(size))
        .text_color(c(if mine {
            t.pdm.lock_mine
        } else {
            t.ui.text_muted
        }))
        .child(ic("lock", size, col))
        .child(if mine {
            words::YOU.text().to_owned()
        } else {
            who.to_owned()
        })
}

/// A person's initials in a circle (Leo Hughes: LH).
pub fn avatar(t: &Theme, name: &str, size: f32) -> Div {
    let initials: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(c(t.ui.bg_selected))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(size * 0.4))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(c(t.ui.text))
        .child(initials)
}

/// An item's kind's icon name.
pub fn kind_icon(k: ItemKind) -> &'static str {
    match k {
        ItemKind::Part => "part",
        ItemKind::Assembly => "start-assembly",
        ItemKind::Drawing => "d-drawing",
    }
}

/// An item's picture: its kind drawn in a well (thumbnails come with
/// release outputs).
pub fn thumb(t: &Theme, k: ItemKind, size: f32) -> Div {
    kind_well(t.ui.bg_base, t.ui.border, t.ui.text_muted, k, size)
}

fn kind_well(bg: Rgba, border: Rgba, icon: Rgba, k: ItemKind, size: f32) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded(crate::kit::radius(size * 0.14))
        .bg(c(bg))
        .border_1()
        .border_color(c(border))
        .flex()
        .items_center()
        .justify_center()
        .child(ic(kind_icon(k), size * 0.55, icon))
}

/// What a version's picture is drawn from, owned, so a fallback can draw
/// it again: its folder in the store (none: the store away), its kind,
/// and the well's colours.
#[derive(Clone)]
struct Pic {
    folder: Option<std::path::PathBuf>,
    /// A served store's, its pictures fetched into the cache as lists ask:
    /// each image drawn again once its own file
    /// lands, and only it.
    served: bool,
    k: ItemKind,
    size: f32,
    bg: Rgba,
    border: Rgba,
    icon: Rgba,
}

impl Pic {
    fn of(
        state: &crate::app_state::AppState,
        item: pdm_protocol::ItemId,
        version: pdm_protocol::VersionId,
        k: ItemKind,
        size: f32,
    ) -> Pic {
        let t = &state.theme;
        // a served store's pictures are fetched into the cache, those not
        // there yet asked for on the next tick
        let (folder, served) = if state.pdm.served() {
            // the cache's own layout, as the client keeps it
            let folder = state
                .pdm_cache_root()
                .map(|root| root.join(item.0.to_string()).join(version.0.to_string()));
            if folder
                .as_ref()
                .is_some_and(|f| !f.join(crate::pdm_link::layout::THUMBNAIL).is_file())
            {
                state.pdm.want_picture(item, version);
            }
            (folder, true)
        } else {
            let store = state.settings.pdm.store.trim();
            let folder = (!store.is_empty()).then(|| {
                std::path::PathBuf::from(store)
                    .join(item.0.to_string())
                    .join(version.0.to_string())
            });
            (folder, false)
        };
        Pic {
            folder,
            served,
            k,
            size,
            bg: t.ui.bg_base,
            border: t.ui.border,
            icon: t.ui.text_muted,
        }
    }

    /// The image of `file`. A served store's is keyed on whether its file
    /// is there yet, so the one missing GPUI kept is let go once it lands,
    /// once, and nothing else on screen loads again; a version's pictures
    /// never change after.
    fn img(&self, file: std::path::PathBuf) -> gpui::Img {
        if self.served {
            let there = file.is_file();
            work_img(file, u64::from(there))
        } else {
            picture(file)
        }
    }

    /// Its thumbnail, filling a well of its own, else its kind's well.
    fn in_well(&self) -> gpui::AnyElement {
        use gpui::{IntoElement, StyledImage};
        let p = self.clone();
        let kind = move || kind_well(p.bg, p.border, p.icon, p.k, p.size).into_any_element();
        let Some(folder) = &self.folder else {
            return kind();
        };
        self.img(folder.join(crate::pdm_link::layout::THUMBNAIL))
            .size_full()
            .with_fallback(kind.clone())
            .with_loading(kind)
            .into_any_element()
    }

    /// Its picture filling a well `size` across (a grid card, the item
    /// page's version), else the kind's icon alone.
    fn filling(&self) -> gpui::AnyElement {
        use gpui::{IntoElement, StyledImage};
        let (k, size, col) = (self.k, self.size, self.icon);
        let make = move || {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(ic(kind_icon(k), size * 0.5, col))
                .into_any_element()
        };
        let Some(folder) = self.folder.clone() else {
            return make();
        };
        let thumbnail = folder.join(crate::pdm_link::layout::THUMBNAIL);
        let me = self.clone();
        let small = move || {
            me.img(thumbnail.clone())
                .size(px(size))
                .with_fallback(make)
                .with_loading(make)
                .into_any_element()
        };
        // bigger than a grid's card (the item beside the list): the large
        // picture, sharp on a high-density screen; a version committed
        // before it has only the thumbnail
        if size <= LARGE_FROM {
            return small();
        }
        self.img(folder.join(crate::pdm_link::layout::PICTURE))
            .size(px(size))
            .with_fallback(small.clone())
            .with_loading(small)
            .into_any_element()
    }
}

/// An item version's picture: the thumbnail committed with it, from the
/// store (loaded off the UI thread, kept by GPUI), else its kind drawn in
/// a well (none committed, or the store away).
pub fn thumb_at(
    state: &crate::app_state::AppState,
    item: pdm_protocol::ItemId,
    version: pdm_protocol::VersionId,
    k: ItemKind,
    size: f32,
) -> gpui::AnyElement {
    use gpui::IntoElement;
    let t = &state.theme;
    let pic = Pic::of(state, item, version, k, size);
    if pic.folder.is_none() {
        return thumb(t, k, size).into_any_element();
    }
    well(t, size).child(pic.in_well()).into_any_element()
}

/// A picture's well, `size` square.
fn well(t: &Theme, size: f32) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded(crate::kit::radius(size * 0.14))
        .overflow_hidden()
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(t.ui.border))
}

/// A grid card's picture, filling its well: the work on this computer
/// (`pdm_work`), else the committed thumbnail, else the kind's icon
/// alone (the card is the well).
pub fn item_picture(
    state: &crate::app_state::AppState,
    s: &pdm_protocol::ItemSummary,
    size: f32,
) -> gpui::AnyElement {
    use gpui::{IntoElement, StyledImage};
    let v = s.main.as_ref().map_or(s.latest, |m| m.version);
    let Some(w) = state.pdm_work_here(s) else {
        return version_picture(state, s.id, v, s.kind, size);
    };
    // the version it stands on until a save draws its own
    let under = Pic::of(state, s.id, w.stands_on.unwrap_or(v), s.kind, size);
    let file = if size <= LARGE_FROM {
        w.thumbnail()
    } else {
        w.picture()
    };
    let pic = work_img(file, w.shown)
        .size(px(size))
        .with_fallback({
            let u = under.clone();
            move || u.filling()
        })
        .with_loading(move || under.filling())
        .into_any_element();
    work_marked(&state.theme, pic, size)
}

/// Wells wider than this show a version's large picture rather than its
/// thumbnail (256 px, sharp to 128 across on a high-density screen).
const LARGE_FROM: f32 = 128.;

/// A version's thumbnail filling a well `size` across (a grid card, the
/// item page's version), else the kind's icon alone.
pub fn version_picture(
    state: &crate::app_state::AppState,
    item: pdm_protocol::ItemId,
    version: pdm_protocol::VersionId,
    k: ItemKind,
    size: f32,
) -> gpui::AnyElement {
    Pic::of(state, item, version, k, size).filling()
}

/// An item's picture, as its list shows it: the work on this computer
/// (`pdm_work`), else its main's version, else its latest.
pub fn item_thumb(
    state: &crate::app_state::AppState,
    s: &pdm_protocol::ItemSummary,
    size: f32,
) -> gpui::AnyElement {
    use gpui::{IntoElement, StyledImage};
    let v = s.main.as_ref().map_or(s.latest, |m| m.version);
    let Some(w) = state.pdm_work_here(s) else {
        return thumb_at(state, s.id, v, s.kind, size);
    };
    let under = Pic::of(state, s.id, w.stands_on.unwrap_or(v), s.kind, size);
    let t = &state.theme;
    let pic = well(t, size)
        .child(
            work_img(w.thumbnail(), w.shown)
                .size_full()
                .with_fallback({
                    let u = under.clone();
                    move || u.in_well()
                })
                .with_loading(move || under.in_well()),
        )
        .into_any_element();
    work_marked(t, pic, size)
}

/// The image of a working copy's picture: a save rewrites its file under
/// the same name, and GPUI keeps an image by its path, so the one it holds
/// is let go whenever `shown` moved on (`pdm_work::WorkPictures`).
pub(crate) fn work_img(file: std::path::PathBuf, shown: u64) -> gpui::Img {
    let path: std::sync::Arc<std::path::Path> = file.into();
    let resource = gpui::Resource::Path(path.clone());
    gpui::img(move |window: &mut gpui::Window, cx: &mut gpui::App| {
        let seen = cx.default_global::<WorkSeen>();
        if seen.0.insert(path.clone(), shown) != Some(shown) {
            cx.remove_asset::<PictureLoader>(&resource);
        }
        window.use_asset::<PictureLoader>(&resource, cx)
    })
}

/// A picture from a file that may not be there, its fallback drawn then.
fn picture(file: std::path::PathBuf) -> gpui::Img {
    let resource = gpui::Resource::Path(file.into());
    gpui::img(move |window: &mut gpui::Window, cx: &mut gpui::App| {
        window.use_asset::<PictureLoader>(&resource, cx)
    })
}

/// GPUI's image loader, quiet about a picture that is not there: a version
/// committed without one, a working copy not yet drawn, each shown by its
/// fallback as meant, logged an error each. Any other failure (a picture
/// that cannot be read or decoded) is still logged.
enum PictureLoader {}

impl gpui::Asset for PictureLoader {
    type Source = gpui::Resource;
    type Output = Result<std::sync::Arc<gpui::RenderImage>, gpui::ImageCacheError>;

    fn load(
        source: Self::Source,
        cx: &mut gpui::App,
    ) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        let load = <gpui::ImageAssetLoader as gpui::Asset>::load(source, cx);
        async move {
            let loaded = load.await;
            match &loaded {
                Err(gpui::ImageCacheError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => log::error!("a picture could not be loaded: {e}"),
                Ok(_) => {}
            }
            loaded
        }
    }
}

/// Which of its pictures each working copy's image was last loaded at.
#[derive(Default)]
struct WorkSeen(std::collections::HashMap<std::sync::Arc<std::path::Path>, u64>);

impl gpui::Global for WorkSeen {}

/// A picture of the work on this computer, marked so: a pencil in a disc at its corner, in the colour of the
/// user's own lock, so it is not taken for a committed version.
fn work_marked(t: &Theme, picture: gpui::AnyElement, size: f32) -> gpui::AnyElement {
    use gpui::IntoElement;
    let d = (size * 0.3).clamp(12., 20.);
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(picture)
        .child(
            div()
                .absolute()
                .right_0()
                .bottom_0()
                .size(px(d))
                .rounded_full()
                .bg(c(t.ui.bg_elevated))
                .border_1()
                .border_color(c(t.ui.border))
                .flex()
                .items_center()
                .justify_center()
                .child(ic("pencil", d * 0.62, t.pdm.lock_mine)),
        )
        .into_any_element()
}

/// " · " between words in a line of facts.
pub fn sep(t: &Theme) -> impl IntoElement {
    div().flex_none().text_color(c(t.ui.text_faint)).child("·")
}

/// A heading over a list or a column (Versions, Used in): `kit::heading`,
/// sentence case as written, a name as it is named (it
/// was upper-cased).
pub fn heading(t: &Theme, text: &str) -> Div {
    crate::kit::heading(t, text.to_owned())
}

/// How a button reads: the main thing (filled with the accent), a plain
/// one (outlined), or quiet (no border until hovered).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Outline,
    Quiet,
    /// Destroys or refuses (Reject): the error's colour.
    Danger,
}

/// A button that runs a command: its icon, its words, and a key hint.
#[allow(clippy::too_many_arguments)]
pub fn btn(
    state: &gpui::Entity<crate::app_state::AppState>,
    t: &Theme,
    id: impl Into<gpui::SharedString>,
    label: impl Into<String>,
    icon: Option<&str>,
    kind: Btn,
    cmd: &'static str,
    args: serde_json::Value,
) -> gpui::Stateful<Div> {
    use gpui::StatefulInteractiveElement;
    let id: gpui::SharedString = id.into();
    let b =
        btn_face(t, id.clone(), label, icon, kind).on_click(crate::kit::command(state, cmd, args));
    crate::kit::unless_refused(id, cmd, b, t)
}

/// [`btn`] for a command that opens a list: told where it was clicked (`at`),
/// for the list to open there.
#[allow(clippy::too_many_arguments)]
pub fn btn_opens(
    state: &gpui::Entity<crate::app_state::AppState>,
    t: &Theme,
    id: impl Into<gpui::SharedString>,
    label: impl Into<String>,
    icon: Option<&str>,
    kind: Btn,
    cmd: &'static str,
    args: serde_json::Value,
) -> gpui::Stateful<Div> {
    use gpui::StatefulInteractiveElement;
    let id: gpui::SharedString = id.into();
    let st = state.clone();
    let b = btn_face(t, id.clone(), label, icon, kind).on_click(move |ev, _, cx| {
        let p = ev.position();
        let mut args = args.clone();
        args["at"] = serde_json::json!([f32::from(p.x), f32::from(p.y)]);
        st.update(cx, |s, cx| {
            s.run(cmd, args);
            cx.notify();
        })
    });
    crate::kit::unless_refused(id, cmd, b, t)
}

/// How a button looks, with nothing to do yet.
fn btn_face(
    t: &Theme,
    id: gpui::SharedString,
    label: impl Into<String>,
    icon: Option<&str>,
    kind: Btn,
) -> gpui::Stateful<Div> {
    use gpui::InteractiveElement;
    let (bg, fg, border) = match kind {
        Btn::Primary => (Some(t.ui.accent), t.ui.accent_fg, None),
        Btn::Outline => (None, t.ui.text, Some(t.ui.border_strong)),
        Btn::Quiet => (None, t.ui.text_muted, None),
        Btn::Danger => (Some(t.ui.error_bg), t.ui.error, Some(t.ui.error)),
    };
    let mut b = div()
        .id(id)
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded(crate::kit::radius(6.))
        .text_size(px(12.))
        .text_color(c(fg))
        .cursor_pointer();
    if let Some(bg) = bg {
        b = b.bg(c(bg));
    }
    if let Some(bc) = border {
        b = b.border_1().border_color(c(bc));
    }
    b = match kind {
        Btn::Primary => b
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .hover(|s| s.opacity(0.9)),
        _ => b.hover(|s| s.bg(c(t.ui.bg_hover))),
    };
    if let Some(i) = icon {
        b = b.child(ic(i, 13., fg));
    }
    // ends in … where the button is made to give way (a banner's)
    b.child(div().min_w_0().truncate().child(label.into()))
}

/// A button that cannot be pressed now, as faint as its words say (a
/// Commit with nothing to commit): no hover, no click, `tip` saying why.
pub fn btn_off(
    t: &Theme,
    id: impl Into<gpui::SharedString>,
    label: impl Into<String>,
    icon: Option<gpui::AnyElement>,
    tip: impl Into<gpui::SharedString>,
) -> gpui::Stateful<Div> {
    use gpui::{InteractiveElement, StatefulInteractiveElement};
    let theme = t.clone();
    let tip: gpui::SharedString = tip.into();
    div()
        .id(id.into())
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border))
        .text_size(px(12.))
        .text_color(c(t.ui.text_faint))
        .children(icon)
        .child(label.into())
        .tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
}

/// A drop-down's face: its label and value, a chevron; a click opens its
/// menu (`pdm.ui` `menu`).
pub fn dropdown(
    state: &gpui::Entity<crate::app_state::AppState>,
    t: &Theme,
    id: impl Into<gpui::SharedString>,
    text: impl Into<String>,
    which: &'static str,
) -> gpui::Stateful<Div> {
    dropdown_for(state, t, id, text, which, serde_json::Value::Null)
}

/// [`dropdown`] whose menu is told `with`'s fields too (a row's item).
pub fn dropdown_for(
    state: &gpui::Entity<crate::app_state::AppState>,
    t: &Theme,
    id: impl Into<gpui::SharedString>,
    text: impl Into<String>,
    which: &'static str,
    with: serde_json::Value,
) -> gpui::Stateful<Div> {
    use gpui::InteractiveElement;
    let st = state.clone();
    div()
        .id(id.into())
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border))
        .bg(c(t.ui.bg_base))
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .children({
            // a face with no words is a filter's
            let text: String = text.into();
            if text.is_empty() {
                vec![ic("filter", 12., t.ui.text_muted).into_any_element()]
            } else {
                vec![div().child(text).into_any_element()]
            }
        })
        .child(ic("chevron-down", 12., t.ui.text_muted))
        .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let at = [f32::from(ev.position.x), f32::from(ev.position.y)];
            let mut args = serde_json::json!({ "what": "menu", "which": which, "at": at });
            if let (Some(a), serde_json::Value::Object(w)) = (args.as_object_mut(), &with) {
                a.extend(w.clone());
            }
            st.update(cx, |s, cx| {
                s.run("pdm.ui", args);
                cx.notify();
            })
        })
}

/// Where a PDM field is drawn, for `pdm_press`: a press inside
/// it does not confirm it.
pub(crate) fn probe(state: &crate::app_state::AppState) -> impl IntoElement {
    let boxes = state.pdm.view.field_boxes.clone();
    gpui::canvas(
        move |b, _, _| {
            boxes.borrow_mut().push([
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ]);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// A field whose text is shown as dots: a password, its confirmation, a
/// token.
pub fn is_secret(key: &str) -> bool {
    // the whole of a name's end: `pdm.join_password`, `cloud.delete_token` too
    key.ends_with("password") || key.ends_with(".confirm") || key.ends_with("token")
}

/// A text field of the PDM's (`pdm.edit`): its text, typed in place
/// with a caret, or its placeholder; `lines` above one wraps (a message).
pub fn input(
    state_entity: &gpui::Entity<crate::app_state::AppState>,
    state: &crate::app_state::AppState,
    key: &str,
    placeholder: &str,
    icon: Option<&str>,
    lines: usize,
) -> gpui::Stateful<Div> {
    use gpui::InteractiveElement;
    let t = &state.theme;
    let v = &state.pdm.view;
    let editing = v.field.as_ref().filter(|f| f.key == key);
    // a password's or a token's dots stand where its characters do, the
    // caret and the selection among them (Settings' own way)
    let secret = is_secret(key);
    let dots = |n: usize| "•".repeat(n);
    let masked = editing.filter(|_| secret).map(|f| {
        let mut m = f.buf.clone();
        let dot = |i: usize| f.buf.text[..i].chars().count() * '•'.len_utf8();
        m.text = dots(f.buf.text.chars().count());
        m.caret = dot(f.buf.caret);
        m.anchor = f.buf.anchor.map(dot);
        m
    });
    let editing_shown = masked.as_ref().or(editing.map(|f| &f.buf));
    let text = if secret {
        dots(v.text(key).chars().count())
    } else if crate::look_edit::takes_number(key) {
        cad_words::Shown::new(v.text(key)).to_string()
    } else {
        v.text(key).to_owned()
    };
    let multi = lines > 1;
    let mut field = div()
        .id(gpui::SharedString::from(format!("pdm-field-{key}")))
        .relative()
        .min_w_0()
        .px(px(8.))
        .flex()
        .gap(px(6.))
        .rounded(crate::kit::radius(6.))
        .bg(c(t.ui.bg_base))
        .border_1()
        .border_color(c(if editing.is_some() {
            t.ui.accent
        } else {
            t.ui.border
        }))
        .text_size(px(12.5))
        .text_color(c(t.ui.text))
        .overflow_hidden()
        .cursor_text();
    field = if multi {
        field
            .items_start()
            .py(px(7.))
            .h(px(18. * lines as f32 + 16.))
            .whitespace_normal()
    } else {
        // what is typed keeps to one line, the field clipping it; what is
        // shown ends in …
        field
            .items_center()
            .h(crate::kit::dense(28.))
            .grows_to_text()
    };
    let one_line = |d: gpui::Div| if multi { d } else { d.min_w_0().truncate() };
    if let Some(i) = icon {
        field = field.child(ic(i, 13., t.ui.text_faint));
    }
    let body = match editing_shown {
        // typing into an empty field: its hint stays, faint, behind the
        // caret (New Branch's name opens so)
        Some(b) if b.text.is_empty() && !placeholder.is_empty() => div()
            .relative()
            .child(
                one_line(div())
                    .text_color(c(t.ui.text_faint))
                    .child(placeholder.to_owned()),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .child(crate::settings_view::typed(t, b)),
            )
            .into_any_element(),
        Some(b) => crate::settings_view::typed(t, b).into_any_element(),
        None if text.is_empty() => one_line(div())
            .text_color(c(t.ui.text_faint))
            .child(placeholder.to_owned())
            .into_any_element(),
        None => one_line(div()).child(text.clone()).into_any_element(),
    };
    // a press puts the caret where it lands, a drag selects (field_mouse)
    let mouse = crate::field_mouse::Mouse::new(
        state_entity,
        &editing_shown.map_or(text.as_str().into(), |b| b.shown()),
        crate::assets::SANS,
        12.5,
        crate::field_mouse::buf({
            let key = key.to_owned();
            move |s| {
                s.pdm
                    .view
                    .field
                    .as_mut()
                    .filter(|f| f.key == key)
                    .map(|f| &mut f.buf)
            }
        }),
        {
            let key = key.to_owned();
            move |s| s.run("pdm.edit", serde_json::json!({ "key": key }))
        },
    );
    field = field.child(
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(mouse.mark())
            .child(body),
    );
    if editing.is_some() {
        field = field.child(probe(state));
    }
    mouse.on(field)
}
