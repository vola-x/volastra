//! Which versions of an Imbrex item were opened here lately: Recent has one line for an
//! item and a pill for each version of it opened, the latest first. A click
//! on a pill opens that version, a click on the line the first.
//!
//! - What counts as a version is what the tabs count as one
//!   (`AppState::pdm_viewed`): a release opened as main
//!   and as itself is one, and a branch is its latest version unless there
//!   is work on it not committed.
//! - It is recorded from the documents open, in one place
//!   ([`AppState::pdm_note_opened`]), so every way of opening one, a
//!   tab gone to, a branch locked and one let go all count.
//! - Kept in Settings with each item opened. What a pill says is kept with
//!   it, so Recent asks the server for nothing: an item's versions are read
//!   only once a document of it is open.

use crate::app_state::AppState;
use crate::assets::MONO;
use crate::fit_row::FitRow;
use crate::kit::{Tooltip, c, command, ic};
use crate::menus::{MenuEntry, MenuItem};
use crate::pdm_docs::{DocLink, Line};
use crate::pdm_view::Pick;
use crate::targets::Named as _;
use cad_theme::{Rgba, Theme};
use cad_words::Text;
use cad_words::ui::pdm_recent as words;
use gpui::{
    Div, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, div, px,
};
use pdm_protocol::{BranchId, ItemId, ItemSummary, Level, Lock, Revision};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// As many versions of one item as are kept.
pub const OPENED_MAX: usize = 8;

/// A version of an item opened here, or a branch with work on it, and what
/// its pill says of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Opened {
    #[serde(flatten)]
    pub what: Pick,
    /// The version's number; 0 for work on a branch, which has none yet.
    #[serde(default)]
    pub number: u32,
    /// The branch it is on, and its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<BranchId>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// What it was released as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<Revision>,
}

/// Each once, the latest first, as many as are kept.
pub fn tidy(list: &mut Vec<Opened>) {
    let mut seen: Vec<Pick> = Vec::new();
    list.retain(|o| {
        let new = !seen.contains(&o.what);
        seen.push(o.what);
        new
    });
    list.truncate(OPENED_MAX);
}

/// What `pdm.open_version` takes to open `o`; `None`: what the item
/// itself opens, nothing of it being known here.
pub fn opens(item: ItemId, o: Option<&Opened>) -> Value {
    match o.map(|o| o.what) {
        Some(Pick::Version(v)) => json!({ "item": item, "version": v }),
        Some(Pick::Work(b)) => json!({ "item": item, "line": { "branch": b } }),
        None => json!({ "item": item }),
    }
}

impl AppState {
    /// The versions of the documents open here, kept with their items in
    /// Recent: the one in front first, another never seen before after it.
    /// Run after every command and on every tick; a version is known once
    /// its item has been read. A new one is saved at once, an order alone
    /// as the app quits or with the next save, so going between two tabs
    /// writes nothing.
    pub(crate) fn pdm_note_opened(&mut self) {
        if !self.pdm.on() {
            return;
        }
        // the window last used: each is the current one as it draws
        let front = (!self.start_page && self.windows.current() == self.windows.front)
            .then(|| self.pdm_active_doc())
            .flatten();
        let mut found: Vec<(ItemId, Pick, bool)> = Vec::new();
        for (doc, l) in &self.pdm.docs.links {
            // opened by an assembly or a drawing, never by the user
            if self.doc(*doc).is_some_and(|d| d.background)
                // forgotten with the × or Clear… until it is opened again
                || !self.settings.pdm.recent.contains(&l.item)
            {
                continue;
            }
            let what = match (l.editing, l.branch()) {
                (true, Some(b)) => Some(Pick::Work(b)),
                _ => self.pdm_viewed(l),
            };
            found.extend(what.map(|w| (l.item, w, front == Some(*doc))));
        }
        let mut new = false;
        for (item, what, front) in found {
            let at = self
                .settings
                .pdm
                .opened
                .get(&item)
                .and_then(|l| l.iter().position(|o| o.what == what));
            match at {
                Some(0) => {}
                Some(i) if front => {
                    if let Some(list) = self.settings.pdm.opened.get_mut(&item) {
                        list[..=i].rotate_right(1);
                        self.pdm.docs.opened_moved = true;
                    }
                }
                Some(_) => {}
                None => {
                    let Some(o) = self.pdm_opened_as(item, what) else {
                        continue;
                    };
                    let list = self.settings.pdm.opened.entry(item).or_default();
                    let at = if front { 0 } else { list.len().min(1) };
                    list.insert(at, o);
                    list.truncate(OPENED_MAX);
                    new = true;
                }
            }
        }
        if new {
            self.pdm.docs.opened_moved = false;
            self.save_settings();
        }
    }

    /// The order they were last looked at in, saved as the app quits.
    pub(crate) fn pdm_keep_opened(&mut self) {
        if std::mem::take(&mut self.pdm.docs.opened_moved) {
            self.save_settings();
        }
    }

    /// `item` read again: what its pills say is as it is now, and one whose
    /// version or branch is gone goes with it.
    pub(crate) fn pdm_opened_read(&mut self, item: ItemId) {
        let Some(kept) = self.settings.pdm.opened.get(&item) else {
            return;
        };
        let mut now: Vec<Opened> = kept
            .iter()
            .filter_map(|o| self.pdm_opened_as(item, o.what))
            .collect();
        tidy(&mut now);
        if *kept != now {
            self.settings.pdm.opened.insert(item, now);
            self.pdm.docs.opened_moved = true;
        }
    }

    /// `what` of `item` as its versions, read here, have it; `None` when it
    /// is gone, or the item has not been read.
    fn pdm_opened_as(&self, item: ItemId, what: Pick) -> Option<Opened> {
        let d = self.pdm.details.get(&item)?;
        let branches = &d.item.as_ref()?.branches;
        match what {
            Pick::Version(id) => {
                let v = d.version(id)?;
                let on = branches.iter().find(|b| b.id == v.branch);
                Some(Opened {
                    what,
                    number: v.number,
                    branch: Some(v.branch),
                    name: on.map(|b| b.name.clone()).unwrap_or_default(),
                    revision: v.revisions.iter().max_by_key(|r| r.at).cloned(),
                })
            }
            Pick::Work(id) => {
                let b = branches.iter().find(|b| b.id == id)?;
                let me = self.pdm.me_id();
                let mine = b.lock.as_ref().is_some_and(|l| Some(l.user.id) == me);
                // the user's own work, or what opening the branch shows: let
                // go since, its latest version
                let shows = if mine {
                    what
                } else {
                    self.pdm_viewed(&DocLink {
                        item,
                        line: Line::Branch(id),
                        version: b.head,
                        editing: false,
                    })?
                };
                if shows != what {
                    return self.pdm_opened_as(item, shows);
                }
                Some(Opened {
                    what,
                    number: 0,
                    branch: Some(id),
                    name: b.name.clone(),
                    revision: None,
                })
            }
        }
    }

    /// The versions of an item Recent has pills for, the one its line opens
    /// first. With none kept (opened before they were), the one that opens:
    /// the user's own branch, the release, else its newest version. Empty
    /// when that is not known without asking.
    pub(crate) fn pdm_opened(&self, s: &ItemSummary) -> Vec<Opened> {
        let read = self
            .pdm
            .details
            .get(&s.id)
            .is_some_and(|d| d.item.is_some());
        let mut out: Vec<Opened> = match self.settings.pdm.opened.get(&s.id) {
            // locked, let go or committed since it was read: as it is now
            Some(kept) if read => kept
                .iter()
                .filter_map(|o| self.pdm_opened_as(s.id, o.what))
                .collect(),
            Some(kept) => kept
                .iter()
                .cloned()
                .map(|mut o| {
                    // released since: the item's summary says as what
                    let now = [&s.main, &s.revision].into_iter().flatten();
                    if let Some(r) = now.into_iter().find(|r| o.what == Pick::Version(r.version)) {
                        o.revision = Some(r.clone());
                    }
                    o
                })
                .collect(),
            None => Vec::new(),
        };
        tidy(&mut out);
        if out.is_empty() {
            out.extend(self.pdm_opens_first(s));
        }
        out
    }

    /// What opening `s` with nothing named opens, as `pdm_open` finds
    /// it.
    fn pdm_opens_first(&self, s: &ItemSummary) -> Option<Opened> {
        let me = self.pdm.me_id();
        let mine = s
            .locks
            .iter()
            .filter(|l| Some(l.user.id) == me)
            .max_by_key(|l| l.taken_at);
        if let Some(l) = mine {
            return self.pdm_opened_as(s.id, Pick::Work(l.branch));
        }
        match &s.main {
            Some(r) => Some(Opened {
                what: Pick::Version(r.version),
                number: 0,
                branch: None,
                name: String::new(),
                revision: Some(r.clone()),
            }),
            None => self.pdm_opened_as(s.id, Pick::Version(s.latest)),
        }
    }

    /// Who has the branch `o` is on locked, where `o` is where that branch
    /// has got to: never on a release, nor on a version since passed.
    fn pdm_opened_lock<'a>(&self, s: &'a ItemSummary, o: &Opened) -> Option<&'a Lock> {
        let lock = s.locks.iter().find(|l| Some(l.branch) == o.branch)?;
        let Pick::Version(v) = o.what else {
            return Some(lock);
        };
        let head = self
            .pdm
            .details
            .get(&s.id)
            .and_then(|d| d.item.as_ref())
            .and_then(|i| i.branches.iter().find(|b| b.id == lock.branch))
            .map_or(s.latest, |b| b.head);
        (o.revision.is_none() && head == v).then_some(lock)
    }
}

impl AppState {
    /// The versions Recent's line has no place for, the first `after` shown:
    /// what `+3` opens.
    pub(crate) fn pdm_opened_menu(&self, args: &Value) -> Vec<MenuEntry> {
        let Some(s) = self.pdm_item_arg(args).and_then(|i| self.pdm.summary(i)) else {
            return Vec::new();
        };
        let after = args.get("after").and_then(Value::as_u64).unwrap_or(0) as usize;
        self.pdm_opened(s)
            .iter()
            .skip(after)
            .map(|o| {
                let p = self.pdm_pill(s, o);
                let icon = match (&o.revision, o.what) {
                    (None, Pick::Work(_)) => "branch",
                    _ => "layers",
                };
                let mut m = MenuItem::new(
                    p.is.to_string(),
                    icon,
                    "pdm.open_version",
                    opens(s.id, Some(o)),
                );
                m.key_for = None;
                MenuEntry::Item(m)
            })
            .collect()
    }

    /// What `o`'s pill says, and what it is in words.
    fn pdm_pill(&self, s: &ItemSummary, o: &Opened) -> Pill {
        let t = &self.theme;
        let lock = self.pdm_opened_lock(s, o);
        let mine = lock.is_some_and(|l| Some(l.user.id) == self.pdm.me_id());
        let who = lock.filter(|_| !mine).map(|l| l.user.name.as_str());
        let (label, is, tip): (String, Text, Text) = match (&o.revision, o.what) {
            (Some(r), _) => {
                let l = &r.label;
                let (is, tip) = match r.level {
                    Level::Production => (words::production(l), words::open_production(l)),
                    Level::Prototype => (words::prototype(l), words::open_prototype(l)),
                };
                (l.clone(), is, tip)
            }
            (None, Pick::Version(_)) => {
                let (b, n) = (&o.name, &o.number);
                let (is, tip) = match who {
                    Some(w) => (
                        words::version_locked(b, n, &w),
                        words::open_version_locked(b, n, &w),
                    ),
                    None => (words::version(b, n), words::open_version(b, n)),
                };
                (format!("v{n}"), is, tip)
            }
            (None, Pick::Work(_)) => {
                let b = &o.name;
                let (is, tip) = match who {
                    Some(w) => (
                        words::branch_locked(b, &w),
                        words::open_branch_locked(b, &w),
                    ),
                    None if mine => (words::your_work(b), words::open_your_work(b)),
                    None => (words::branch(b), words::open_branch(b)),
                };
                (b.clone(), is, tip)
            }
        };
        let (col, bg) = match &o.revision {
            Some(r) => crate::pdm_marks::revision_colors(t, r),
            None => (t.ui.text, neutral(t)),
        };
        Pill {
            label,
            is,
            tip: self.menu.is_none().then(|| tip.to_string()),
            col,
            bg,
            muted: t.ui.text_muted,
            lock: lock.map(|_| {
                if mine {
                    t.pdm.lock_mine
                } else {
                    t.pdm.lock_other
                }
            }),
            who: who.map(|w| w.split_whitespace().next().unwrap_or(w).to_owned()),
            branch: o.revision.is_none() && matches!(o.what, Pick::Work(_)),
            released: o.revision.is_some(),
            obsolete: o.revision.as_ref().is_some_and(|r| r.obsolete),
        }
    }
}

/// Behind a pill that is no release: a tint, so it shows on a row selected
/// or pointed at too.
fn neutral(t: &Theme) -> Rgba {
    t.ui.text.with_alpha(0.14)
}

/// A pill as it is drawn.
struct Pill {
    label: String,
    /// What it is, for the menu of those with no place in the line.
    is: Text,
    tip: Option<String>,
    col: Rgba,
    bg: Rgba,
    muted: Rgba,
    /// Its branch is locked: the lock's colour, and somebody else's first
    /// name.
    lock: Option<Rgba>,
    who: Option<String>,
    branch: bool,
    released: bool,
    obsolete: bool,
}

/// A pill's box, with a tooltip (none while a menu is open: over it).
fn pill_box(
    state_entity: &Entity<AppState>,
    id: String,
    (col, bg): (Rgba, Rgba),
    tip: Option<String>,
) -> gpui::Stateful<Div> {
    let st = state_entity.clone();
    let d = div()
        .id(gpui::SharedString::from(id))
        .h(px(20.))
        .px(px(6.))
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(crate::kit::radius(4.))
        .bg(c(bg))
        .border_1()
        .border_color(c(col.with_alpha(0.)))
        .cursor_pointer()
        .hover(move |x| x.border_color(c(col)))
        .font_family(MONO)
        .text_size(px(11.))
        .text_color(c(col))
        // the line under it opens another
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation());
    match tip {
        Some(tip) => d.tooltip(move |_, cx| {
            let theme = st.read(cx).theme.clone();
            Tooltip::view(tip.clone(), None, &theme, cx)
        }),
        None => d,
    }
}

impl Pill {
    /// Its box, no wider than `max`: the branch's name gives way.
    fn draw(&self, state_entity: &Entity<AppState>, id: String, max: f32) -> gpui::Stateful<Div> {
        let mut text = div().min_w_0().truncate().child(self.label.clone());
        if self.released {
            text = text.font_weight(gpui::FontWeight::SEMIBOLD);
        }
        if self.obsolete {
            text = text.line_through();
        }
        pill_box(state_entity, id, (self.col, self.bg), self.tip.clone())
            .max_w(px(max))
            .children(self.branch.then(|| ic("branch", 10., self.muted)))
            .child(text)
            .children(self.lock.map(|col| ic("lock", 10., col)))
            .children(self.who.clone().map(|w| {
                div()
                    .flex_none()
                    .font_family(crate::assets::SANS)
                    .text_color(c(self.muted))
                    .child(w)
            }))
    }
}

/// A pill for each version of `s` opened (`AppState::pdm_opened`),
/// each opening its own: a release's letter in its level's colour, a
/// version's number, or the branch there is work on, with its lock and,
/// when it is somebody else's, their first name. One line of them, as many
/// as fit, then `+3`, whose menu has the rest.
/// `list` names the list they are in.
pub(crate) fn pills(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    opened: &[Opened],
    list: &'static str,
) -> FitRow {
    let (item, title, count) = (s.id, s.title.clone(), opened.len());
    let drawn: Vec<(Pill, uuid::Uuid, Value)> = opened
        .iter()
        .map(|o| {
            let key = match o.what {
                Pick::Version(v) => v.0,
                Pick::Work(b) => b.0,
            };
            (state.pdm_pill(s, o), key, opens(item, Some(o)))
        })
        .collect();
    let (st, more_st) = (state_entity.clone(), state_entity.clone());
    let more_title = title.clone();
    let colors = (state.theme.ui.text_muted, neutral(&state.theme));
    let tips = state.menu.is_none();
    FitRow {
        count,
        height: 20.,
        gap: 4.,
        widest: 150.,
        item: Box::new(move |i, max| {
            let (p, key, args) = &drawn[i];
            let name = format!("{list}/{title}/{}", p.label);
            p.draw(&st, format!("{list}-{key}"), max)
                .on_click(command(&st, "pdm.open_version", args.clone()))
                .named(move || name)
                .into_any_element()
        }),
        more: Box::new(move |k| {
            let hidden = count - k;
            let name = format!("{list}/{more_title}/more");
            let st = more_st.clone();
            pill_box(
                &more_st,
                format!("{list}-more-{}", item.0),
                colors,
                tips.then(|| words::more_versions(&hidden).to_string()),
            )
            .child(format!("+{hidden}"))
            .on_click(move |ev, _, cx| {
                let at = ev.position();
                let at = [f32::from(at.x), f32::from(at.y)];
                st.update(cx, |s, cx| {
                    s.run(
                        "pdm.ui",
                        json!({ "what": "menu", "which": "opened", "item": item, "after": k, "at": at }),
                    );
                    cx.notify();
                })
            })
            .named(move || name)
            .into_any_element()
        }),
    }
}
