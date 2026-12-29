//! Finding things in the PDM: bookmarks in place of folders, nested under
//! each project, an item in any number of them; a project's top lists its
//! bookmarks, then what none of them holds; the Search page across every
//! project, with Smart Bookmarks that keep a search; an assembly's bill of
//! materials in the middle island, with the way back always in view (a ‹
//! button naming where it came from, a path back to any step, Esc). What
//! the views show of the server's bookmarks, searches and BOMs, and the
//! commands that change them. No GPUI.

use crate::app_state::{AppState, PageTab};
use crate::pdm_dialogs::{Dialog, Popover};
use crate::pdm_view::{Filters, Page};
use crate::pdm_worker::Apply;
use cad_words::ui::pdm_browse as words;
use futures::FutureExt as _;
use pdm_protocol::methods as m;
use pdm_protocol::{
    Bom, BomLine, BomQuery, BomVersions, Bookmark, BookmarkId, Changed, Found, ItemId, ItemKind,
    ItemState, ItemSummary, Links, LockedBy, NewBookmark, OnBookmark, ProjectId, Search, SetSearch,
    UserId, VersionId,
};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};

/// The Search page's words: the `find` field's text.
pub const FIND: &str = "find";
/// The words that narrow a project's or a bookmark's own list.
pub const LIST_SEARCH: &str = "search";
/// The name typed in the bookmark dialogs.
pub const NAME: &str = "bookmark.name";
/// The words that narrow the Bookmark… popover's list.
pub const POP_FIND: &str = "bookmarks.find";
/// The words in the right pane's Browse.
pub const PANE_SEARCH: &str = "pane.search";

/// Where Browse looks (and Insert from the PDM's dialog): every project the
/// user is in, the default (most searches are of everything), or one project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Project(ProjectId),
}

impl Scope {
    /// The filters the server is asked with: every project's list is the
    /// server's, so it filters it; one project's list is here, filtered as
    /// it is drawn.
    pub fn filters(self, f: &Filters) -> Filters {
        match self {
            Scope::All => f.clone(),
            Scope::Project(_) => Filters::default(),
        }
    }
}

impl crate::pdm_view::View {
    /// Where Browse looks; none while one project is picked and no project
    /// is known yet.
    pub fn pane_scope(&self) -> Option<Scope> {
        if self.pane_in_project {
            self.pane_project.map(Scope::Project)
        } else {
            Some(Scope::All)
        }
    }
}

/// What the server found for a library's words (Browse's, Insert from
/// the PDM's; `AppState::pdm_pane_search`): in every project, the items
/// best first; in one, its items, and how many each other project holds, so a
/// list that finds nothing where it looks says where they are.
#[derive(Clone, Debug, Default)]
pub struct PaneFound {
    /// Where, the words and the filters it answers; none before an answer.
    pub asked: Option<(Scope, String, Filters)>,
    /// What it found, best first (at most [`pdm_protocol::SEARCH_MAX`]),
    /// and the same as a set.
    pub order: Vec<ItemId>,
    pub items: HashSet<ItemId>,
    /// How many there are in all.
    pub total: u32,
    /// The other projects holding items the words find, the most first.
    pub elsewhere: Vec<(ProjectId, u32)>,
    pub sending: bool,
    /// The words changed while it was sent: asked again when it comes.
    pub again: bool,
    /// Asked again though the words are the same (the link came back),
    /// what it found shown until then.
    pub stale: bool,
}

impl PaneFound {
    /// The server's answer to `q` with `filters`, where `scope` says.
    pub fn answered(&mut self, scope: Scope, q: String, filters: Filters, found: &Found) {
        self.order = found.items.iter().map(|s| s.id).collect();
        self.items = self.order.iter().copied().collect();
        self.total = found.total;
        self.elsewhere = match scope {
            Scope::All => Vec::new(),
            Scope::Project(project) => {
                let mut elsewhere: Vec<(ProjectId, u32)> = found
                    .counts
                    .projects
                    .iter()
                    .filter(|c| c.value != project && c.n > 0)
                    .map(|c| (c.value, c.n))
                    .collect();
                elsewhere.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
                elsewhere
            }
        };
        self.asked = Some((scope, q, filters));
    }

    /// What it found, when it answers these words here with these filters.
    pub fn for_now(&self, scope: Scope, q: &str, filters: &Filters) -> Option<&Self> {
        self.asked
            .as_ref()
            .is_some_and(|(s, w, f)| *s == scope && w == q.trim() && f == filters)
            .then_some(self)
    }
}

/// A search for `q` where `scope` says, with `f`; only parts and assemblies
/// when `insert` (what goes into an assembly).
pub fn pane_search(scope: Scope, q: String, f: &Filters, takes: &[ItemKind]) -> Search {
    let mut kinds: Vec<ItemKind> = f.kind.into_iter().collect();
    if kinds.is_empty() {
        kinds = takes.to_vec();
    }
    let states = match f.state.as_deref() {
        Some("draft") => vec![ItemState::Draft],
        Some("review") => vec![ItemState::InReview],
        Some("prototype") => vec![ItemState::Prototype],
        Some("production") => vec![ItemState::Production],
        Some("obsolete") => vec![ItemState::Obsolete],
        _ => Vec::new(),
    };
    let locked = match f.locked.as_deref() {
        Some("me") => vec![LockedBy::Me],
        Some("others") => vec![LockedBy::Others],
        _ => Vec::new(),
    };
    Search {
        q,
        kinds,
        states,
        locked,
        projects: match scope {
            Scope::All => Vec::new(),
            Scope::Project(p) => vec![p],
        },
        ..Default::default()
    }
}

/// How soon after the last search one is sent again because of what was
/// heard (what the user types or ticks is sent at once).
pub const SEARCH_AGAIN: std::time::Duration = std::time::Duration::from_secs(1);

/// The PDM's bookmarks, the Search page and the bill of materials open.
#[derive(Clone, Debug, Default)]
pub struct Browse {
    /// The bookmarks of every project the user is in, as the server last
    /// said; Smart Bookmarks among them.
    pub bookmarks: Bookmarks,
    pub loaded: bool,
    pub(crate) loading: bool,
    /// They changed while a reading of them was out: read again when it
    /// comes, so a change heard then is not lost.
    pub(crate) reload: bool,
    /// Bookmarks shown open in the sidebar (their bookmarks under them).
    pub open: BTreeSet<BookmarkId>,
    /// A bookmark just shown, to open in the sidebar once it is known: its
    /// project and the bookmarks it is in, so the sidebar says where the
    /// page is, as a project's page opens its project. Once a showing, so
    /// a project closed by hand stays closed while the page stays.
    pub(crate) reveal: Option<BookmarkId>,
    /// The Search page's filters; its words are the `find` field's.
    pub search: Search,
    /// The Smart Bookmark open on the Search page: its search, until changed.
    pub smart: Option<BookmarkId>,
    /// What the server found for `asked`.
    pub found: Option<Found>,
    pub(crate) asked: Option<Search>,
    pub(crate) searching: bool,
    /// The search changed while one was out: asked again when it comes.
    pub(crate) again: bool,
    /// Enter was pressed before it came: its first item is picked then.
    pub(crate) pick_first: bool,
    /// What it finds may have changed (an item, a lock, a release heard
    /// of): asked again by the tick, at most once in [`SEARCH_AGAIN`], so
    /// a busy organisation's events do not each send a search.
    pub(crate) stale: bool,
    pub(crate) sent_at: Option<std::time::Instant>,
    /// What the user has locked, anywhere: Locked by me's items and its
    /// count, a search (`locked: me`) read again when one of their locks
    /// changes, not every project's list.
    pub mine: Option<Found>,
    pub(crate) mine_asking: bool,
    pub(crate) mine_again: bool,
    /// The last reading of it failed, which said why, and none is out.
    pub(crate) mine_failed: bool,
    /// The bill of materials in the middle island: where it came from.
    pub bom: Option<BomOpen>,
    /// The bills read, by assembly version and how each line's version is
    /// found.
    pub boms: HashMap<(VersionId, BomVersions), Result<Bom, cad_words::Text>>,
    pub(crate) bom_asked: BTreeSet<(VersionId, BomVersions)>,
    /// Bills an event may have changed: still shown, read again.
    pub(crate) bom_stale: BTreeSet<(VersionId, BomVersions)>,
    pub bom_versions: BomVersions,
    /// Counts the bills read: what [`bom_shown`] keeps is of one of them.
    pub(crate) bom_read: u64,
    pub(crate) bom_shown: std::cell::RefCell<BomShown>,
    /// Parts only, quantities multiplied down; else indented.
    pub bom_flat: bool,
    /// Sub-assemblies folded, by their line's number (`3`, `3.2`).
    pub bom_folded: BTreeSet<String>,
}

/// A bill of materials open, and the way back ("ensure it's easy to
/// navigate to/from this view").
#[derive(Clone, Debug, PartialEq)]
pub struct BomOpen {
    /// The page it was opened from, and what was picked there.
    pub from: Page,
    pub from_item: Option<ItemId>,
    pub from_version: Option<VersionId>,
    /// The assemblies opened, the first from the list, each next a
    /// sub-assembly of the one before; the last is shown.
    pub trail: Vec<(ItemId, VersionId)>,
}

/// One of the Search page's filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Facet {
    Kind,
    State,
    Locked,
    Project,
    Bookmark,
    Changed,
    CreatedBy,
}

impl Facet {
    pub const ALL: [Facet; 7] = [
        Facet::Kind,
        Facet::State,
        Facet::Locked,
        Facet::Project,
        Facet::Bookmark,
        Facet::Changed,
        Facet::CreatedBy,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Facet::Kind => "kind",
            Facet::State => "state",
            Facet::Locked => "locked",
            Facet::Project => "project",
            Facet::Bookmark => "bookmark",
            Facet::Changed => "changed",
            Facet::CreatedBy => "created_by",
        }
    }

    pub fn parse(s: &str) -> Option<Facet> {
        Facet::ALL.into_iter().find(|f| f.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Facet::Kind => words::KIND.text(),
            Facet::State => words::STATE.text(),
            Facet::Locked => words::LOCKED_BY.text(),
            Facet::Project => words::PROJECT.text(),
            Facet::Bookmark => words::BOOKMARK.text(),
            Facet::Changed => words::CHANGED.text(),
            Facet::CreatedBy => words::CREATED_BY.text(),
        }
    }
}

/// A filter's value, as its menu shows it: what it sends, what it says,
/// how many it would find, whether it is ticked.
#[derive(Clone, Debug, PartialEq)]
pub struct FacetValue {
    pub value: String,
    pub label: String,
    pub count: Option<u32>,
    pub on: bool,
}

pub fn kind_word(k: ItemKind) -> &'static str {
    match k {
        ItemKind::Part => words::PART.text(),
        ItemKind::Assembly => words::ASSEMBLY.text(),
        ItemKind::Drawing => words::DRAWING.text(),
    }
}

pub fn state_word(s: ItemState) -> &'static str {
    match s {
        ItemState::Draft => words::DRAFT.text(),
        ItemState::InReview => words::IN_REVIEW.text(),
        ItemState::Prototype => words::PROTOTYPE.text(),
        ItemState::Production => words::PRODUCTION.text(),
        ItemState::Obsolete => words::OBSOLETE.text(),
    }
}

pub fn locked_word(l: LockedBy) -> &'static str {
    match l {
        LockedBy::Me => words::ME.text(),
        LockedBy::Others => words::SOMEONE_ELSE.text(),
        LockedBy::Nobody => words::NO_ONE.text(),
    }
}

pub fn changed_word(c: Changed) -> &'static str {
    match c {
        Changed::Day => words::LAST_24_HOURS.text(),
        Changed::Week => words::LAST_7_DAYS.text(),
        Changed::Earlier => words::EARLIER.text(),
    }
}

/// A value as the wire spells it (`"in_review"`, an id).
fn wire<T: serde::Serialize>(v: &T) -> String {
    match serde_json::to_value(v) {
        Ok(Value::String(s)) => s,
        Ok(other) => other.to_string(),
        Err(_) => String::new(),
    }
}

/// Ticks `value` on in `facet`, or off when it is on.
pub fn toggle(search: &mut Search, facet: Facet, value: &str) -> Result<(), cad_words::Text> {
    fn flip<T: PartialEq + serde::de::DeserializeOwned>(
        list: &mut Vec<T>,
        value: &str,
    ) -> Result<(), cad_words::Text> {
        let v: T = serde_json::from_value(Value::String(value.to_owned()))
            .map_err(|_| words::not_a_value_of_this_filter(&value))?;
        match list.iter().position(|x| *x == v) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(v),
        }
        Ok(())
    }
    match facet {
        Facet::Kind => flip(&mut search.kinds, value),
        Facet::State => flip(&mut search.states, value),
        Facet::Locked => flip(&mut search.locked, value),
        Facet::Project => flip(&mut search.projects, value),
        Facet::Bookmark => flip(&mut search.bookmarks, value),
        Facet::Changed => flip(&mut search.changed, value),
        Facet::CreatedBy => flip(&mut search.created_by, value),
    }
}

/// The values a filter's menu lists: every value of a fixed set (kinds,
/// states, …), else those the server counted and those the search names,
/// with the counts the server last gave.
pub fn facet_values(state: &AppState, facet: Facet) -> Vec<FacetValue> {
    let p = &state.pdm;
    let b = &p.browse;
    let s = &b.search;
    let counts = b.found.as_ref().map(|f| &f.counts);
    fn n<T: PartialEq>(list: Option<&Vec<pdm_protocol::Count<T>>>, v: &T) -> Option<u32> {
        list.map(|l| l.iter().find(|c| c.value == *v).map_or(0, |c| c.n))
    }
    match facet {
        Facet::Kind => [ItemKind::Part, ItemKind::Assembly, ItemKind::Drawing]
            .into_iter()
            .map(|k| FacetValue {
                value: wire(&k),
                label: kind_word(k).into(),
                count: n(counts.map(|c| &c.kinds), &k),
                on: s.kinds.contains(&k),
            })
            .collect(),
        Facet::State => ItemState::ALL
            .into_iter()
            .map(|v| FacetValue {
                value: wire(&v),
                label: state_word(v).into(),
                count: n(counts.map(|c| &c.states), &v),
                on: s.states.contains(&v),
            })
            .collect(),
        Facet::Locked => [LockedBy::Me, LockedBy::Others, LockedBy::Nobody]
            .into_iter()
            .map(|v| FacetValue {
                value: wire(&v),
                label: locked_word(v).into(),
                count: n(counts.map(|c| &c.locked), &v),
                on: s.locked.contains(&v),
            })
            .collect(),
        Facet::Changed => Changed::ALL
            .into_iter()
            .map(|v| FacetValue {
                value: wire(&v),
                label: changed_word(v).into(),
                count: n(counts.map(|c| &c.changed), &v),
                on: s.changed.contains(&v),
            })
            .collect(),
        Facet::Project => p
            .projects
            .iter()
            .map(|pr| FacetValue {
                value: wire(&pr.id),
                label: pr.name.clone(),
                count: n(counts.map(|c| &c.projects), &pr.id),
                on: s.projects.contains(&pr.id),
            })
            .collect(),
        Facet::Bookmark => {
            // those that find something, and those ticked
            let mut ids: Vec<BookmarkId> = counts
                .map(|c| c.bookmarks.iter().map(|x| x.value).collect())
                .unwrap_or_default();
            for id in &s.bookmarks {
                if !ids.contains(id) {
                    ids.push(*id);
                }
            }
            let mut out: Vec<FacetValue> = ids
                .into_iter()
                .filter_map(|id| {
                    let bm = b.bookmarks.get(id)?;
                    Some(FacetValue {
                        value: wire(&id),
                        label: bookmark_label(&b.bookmarks, bm, &p.project_name(bm.project)),
                        count: n(counts.map(|c| &c.bookmarks), &id),
                        on: s.bookmarks.contains(&id),
                    })
                })
                .collect();
            out.sort_by_cached_key(|v| v.label.to_lowercase());
            out
        }
        Facet::CreatedBy => {
            let me = p.me_id();
            let mut people: Vec<(UserId, String)> = counts
                .map(|c| {
                    c.created_by
                        .iter()
                        .map(|x| (x.value.id, x.value.name.clone()))
                        .collect()
                })
                .unwrap_or_default();
            for id in &s.created_by {
                if !people.iter().any(|(u, _)| u == id) {
                    people.push((*id, String::new()));
                }
            }
            // the user first, as Me
            people.sort_by_cached_key(|(u, name)| (Some(*u) != me, name.to_lowercase()));
            people
                .into_iter()
                .map(|(u, name)| FacetValue {
                    value: wire(&u),
                    label: if Some(u) == me {
                        words::ME.text().into()
                    } else if name.is_empty() {
                        words::SOMEONE.text().into()
                    } else {
                        name
                    },
                    count: counts.map(|c| {
                        c.created_by
                            .iter()
                            .find(|x| x.value.id == u)
                            .map_or(0, |x| x.n)
                    }),
                    on: s.created_by.contains(&u),
                })
                .collect()
        }
    }
}

/// What a filter's button says: "State: Draft, In Review +1", or "Any".
pub fn facet_summary(values: &[FacetValue]) -> String {
    let on: Vec<&str> = values
        .iter()
        .filter(|v| v.on)
        .map(|v| v.label.as_str())
        .collect();
    match on.len() {
        0 => words::ANY.text().into(),
        1 | 2 => on.join(cad_words::app::LIST_SEPARATOR.text()),
        n => format!(
            "{} +{}",
            on[..2].join(cad_words::app::LIST_SEPARATOR.text()),
            n - 2
        ),
    }
}

// ------------------------------------------------------------ bookmarks

/// The bookmarks as the server last said, with what the views ask of them
/// worked out once each time they change: each by id, each place's
/// bookmarks in order, each item's plain bookmarks, each project's items
/// held. The sidebar, the popover, the facets and every row ask per node
/// and per row on every render, so a walk of the whole list there grows
/// with the organisation times what is shown (the performance review).
/// Reads as the list it holds.
#[derive(Clone, Debug, Default)]
pub struct Bookmarks {
    all: Vec<Bookmark>,
    by_id: HashMap<BookmarkId, usize>,
    /// By project and parent (none: the project's top), plain ones by
    /// name, then Smart Bookmarks by name.
    children: HashMap<(ProjectId, Option<BookmarkId>), Vec<usize>>,
    /// The plain bookmarks linking each item, by name.
    of_item: HashMap<ItemId, Vec<usize>>,
    /// The items each project's own bookmarks hold.
    held: HashMap<ProjectId, HashSet<ItemId>>,
}

impl std::ops::Deref for Bookmarks {
    type Target = [Bookmark];
    fn deref(&self) -> &[Bookmark] {
        &self.all
    }
}

impl From<Vec<Bookmark>> for Bookmarks {
    fn from(all: Vec<Bookmark>) -> Self {
        let mut b = Bookmarks {
            all,
            ..Default::default()
        };
        b.index();
        b
    }
}

impl Bookmarks {
    fn index(&mut self) {
        self.by_id.clear();
        self.children.clear();
        self.of_item.clear();
        self.held.clear();
        for (i, b) in self.all.iter().enumerate() {
            self.by_id.insert(b.id, i);
            self.children
                .entry((b.project, b.parent))
                .or_default()
                .push(i);
            if b.search.is_none() {
                for item in &b.items {
                    self.of_item.entry(*item).or_default().push(i);
                }
            }
            self.held
                .entry(b.project)
                .or_default()
                .extend(b.items.iter().copied());
        }
        let all = &self.all;
        for v in self.children.values_mut() {
            v.sort_by_cached_key(|&i| (all[i].search.is_some(), all[i].name.to_lowercase()));
        }
        for v in self.of_item.values_mut() {
            v.sort_by_cached_key(|&i| all[i].name.to_lowercase());
        }
    }

    pub fn get(&self, id: BookmarkId) -> Option<&Bookmark> {
        self.by_id.get(&id).map(|&i| &self.all[i])
    }

    /// `b` as the server now says, in place of the one it was.
    pub fn put(&mut self, b: Bookmark) {
        match self.by_id.get(&b.id) {
            Some(&i) => self.all[i] = b,
            None => self.all.push(b),
        }
        self.index();
    }

    /// `id` gone, and every bookmark inside it with it (the server deletes
    /// them together).
    pub fn remove(&mut self, id: BookmarkId) {
        let gone = subtree(self, id);
        self.all.retain(|b| !gone.contains(&b.id));
        self.index();
    }
}

/// The bookmarks directly in `parent` (none: the project's top), plain
/// ones by name, then Smart Bookmarks by name.
pub fn children(bms: &Bookmarks, project: ProjectId, parent: Option<BookmarkId>) -> Vec<&Bookmark> {
    bms.children
        .get(&(project, parent))
        .map(|v| v.iter().map(|&i| &bms.all[i]).collect())
        .unwrap_or_default()
}

/// The bookmarks above `b`, its project's top first; `b` not among them.
pub fn ancestors<'a>(bms: &'a Bookmarks, b: &Bookmark) -> Vec<&'a Bookmark> {
    let mut out = Vec::new();
    let mut at = b.parent;
    // a loop in what the server said cannot hang the window
    while let Some(id) = at {
        let Some(p) = bms.get(id) else {
            break;
        };
        if out.iter().any(|x: &&Bookmark| x.id == p.id) || out.len() > 64 {
            break;
        }
        out.push(p);
        at = p.parent;
    }
    out.reverse();
    out
}

/// `b` and every bookmark inside it, at any depth.
pub fn subtree(bms: &Bookmarks, b: BookmarkId) -> BTreeSet<BookmarkId> {
    let mut out = BTreeSet::from([b]);
    let Some(project) = bms.get(b).map(|x| x.project) else {
        return out;
    };
    let mut todo = vec![b];
    while let Some(at) = todo.pop() {
        for k in children(bms, project, Some(at)) {
            if out.insert(k.id) {
                todo.push(k.id);
            }
        }
    }
    out
}

/// "Housing / Castings", with its project first when `project` is named.
pub fn bookmark_label(bms: &Bookmarks, b: &Bookmark, project: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if !project.is_empty() {
        parts.push(project);
    }
    let above = ancestors(bms, b);
    parts.extend(above.iter().map(|a| a.name.as_str()));
    parts.push(&b.name);
    parts.join(" / ")
}

/// The plain bookmarks that link `item`, by name.
pub fn marks_of(bms: &Bookmarks, item: ItemId) -> Vec<&Bookmark> {
    bms.of_item
        .get(&item)
        .map(|v| v.iter().map(|&i| &bms.all[i]).collect())
        .unwrap_or_default()
}

/// A project's items that none of its own bookmarks holds: what its top
/// lists under its bookmarks (A′). An item linked only from another
/// project's bookmark still shows at its own project's top.
pub fn unbookmarked<'a>(
    items: &'a [ItemSummary],
    bms: &Bookmarks,
    project: ProjectId,
) -> Vec<&'a ItemSummary> {
    let held = bms.held.get(&project);
    items
        .iter()
        .filter(|s| s.project == project && !held.is_some_and(|h| h.contains(&s.id)))
        .collect()
}

/// "New Bookmark", or "New Bookmark 2" when that is taken beside it.
pub fn unique_name(
    bms: &Bookmarks,
    project: ProjectId,
    parent: Option<BookmarkId>,
    base: &str,
) -> String {
    let here = children(bms, project, parent);
    let taken = |n: &str| here.iter().any(|b| b.name.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|i| format!("{base} {i}"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| base.to_owned())
}

/// A name for a search kept as a Smart Bookmark: its filters' values,
/// "Part · Draft, In Review", or its words.
pub fn search_name(state: &AppState, search: &Search) -> String {
    let mut parts: Vec<String> = Facet::ALL
        .into_iter()
        .map(|f| {
            facet_values(state, f)
                .into_iter()
                .filter(|v| v.on)
                .map(|v| v.label)
                .collect::<Vec<_>>()
                .join(cad_words::app::LIST_SEPARATOR.text())
        })
        .filter(|s| !s.is_empty())
        .collect();
    if !search.q.trim().is_empty() {
        parts.insert(0, format!("“{}”", search.q.trim()));
    }
    if parts.is_empty() {
        words::EVERYTHING.text().into()
    } else {
        parts.join(cad_words::app::CLAUSE_SEPARATOR.text())
    }
}

// ------------------------------------------------------------ the BOM

/// A row of the bill of materials as the table shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct BomRow {
    /// `1`, `3.2`; in a flat one, its place.
    pub no: String,
    pub depth: u32,
    /// Its line, in the bill's lines.
    pub at: usize,
    pub qty: u32,
    /// A sub-assembly with lines under it, and whether they are folded.
    pub parent: bool,
    pub folded: bool,
}

/// The rows shown: indented, numbered by place with folded sub-assemblies'
/// lines left out; or flat, parts only, their quantities multiplied down.
pub fn bom_rows(bom: &Bom, flat: bool, folded: &BTreeSet<String>) -> Vec<BomRow> {
    if flat {
        return bom
            .flat()
            .into_iter()
            .enumerate()
            .map(|(i, f)| BomRow {
                no: (i + 1).to_string(),
                depth: 0,
                at: f.at,
                qty: f.qty,
                parent: false,
                folded: false,
            })
            .collect();
    }
    let mut out = Vec::new();
    // the number of the line open at each depth
    let mut path: Vec<usize> = Vec::new();
    // hiding the lines under a folded one, below its depth
    let mut hide_below: Option<u32> = None;
    for (i, l) in bom.lines.iter().enumerate() {
        let d = l.depth as usize;
        path.truncate(d + 1);
        if path.len() == d + 1 {
            path[d] += 1;
        } else {
            path.resize(d + 1, 1);
        }
        let no = path
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(".");
        if let Some(h) = hide_below {
            if l.depth > h {
                continue;
            }
            hide_below = None;
        }
        let parent = bom.lines.get(i + 1).is_some_and(|n| n.depth > l.depth);
        let is_folded = parent && folded.contains(&no);
        if is_folded {
            hide_below = Some(l.depth);
        }
        out.push(BomRow {
            no,
            depth: l.depth,
            at: i,
            qty: l.qty,
            parent,
            folded: is_folded,
        });
    }
    out
}

/// "9 parts · 25 pieces · 15.8 kg in all": what the flat bill adds up to.
pub fn bom_totals(bom: &Bom, units: cad_core::units::Units) -> String {
    let flat = bom.flat();
    let pieces: u64 = flat.iter().map(|f| f.qty as u64).sum();
    let mass: Option<f64> = flat
        .iter()
        .try_fold(0.0, |a, f| f.line.mass_kg.map(|kg| a + kg * f.qty as f64));
    let mut s = words::parts_pieces(flat.len(), pieces).to_string();
    match mass {
        Some(kg) => s.push_str(&words::units_in_all(&mass_text(kg, units)).to_string()),
        None => s.push_str(words::SOME_PARTS_ARE_NOT_WEIGHED.text()),
    }
    s
}

/// The rows and the totals of the bill shown, as last worked out: kept
/// while the bill, Flat and the folds stay, since every render (each row
/// the pointer crosses) asked them anew of a bill of thousands of lines
/// (the performance review).
#[derive(Clone, Debug, Default)]
pub struct BomShown {
    of: Option<BomShownOf>,
    pub rows: std::rc::Rc<Vec<BomRow>>,
    pub totals: String,
}

#[derive(Clone, Debug, PartialEq)]
struct BomShownOf {
    key: (VersionId, BomVersions),
    /// What its masses read in.
    units: cad_core::units::Units,
    /// [`Browse::bom_read`] when the bill came.
    read: u64,
    flat: bool,
    folded: BTreeSet<String>,
}

/// The rows and totals of the bill at `key` as the table shows them now.
pub fn bom_shown(
    b: &Browse,
    key: (VersionId, BomVersions),
    bom: &Bom,
    units: cad_core::units::Units,
) -> BomShown {
    let of = BomShownOf {
        key,
        units,
        read: b.bom_read,
        flat: b.bom_flat,
        folded: b.bom_folded.clone(),
    };
    let mut kept = b.bom_shown.borrow_mut();
    if kept.of.as_ref() != Some(&of) {
        *kept = BomShown {
            rows: std::rc::Rc::new(bom_rows(bom, of.flat, &of.folded)),
            totals: bom_totals(bom, units),
            of: Some(of),
        };
    }
    kept.clone()
}

/// A mass as a list shows it, in Settings' units (an item is no open
/// document): `Units::show`, the one way a value reads.
pub fn mass_text(kg: f64, units: cad_core::units::Units) -> String {
    units.show(kg, cad_core::units::Quantity::Mass).to_string()
}

/// A line's material, as its committed properties say.
pub fn material(l: &BomLine) -> Option<&str> {
    l.properties
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("material"))
        .map(|(_, v)| v.as_str())
}

// ------------------------------------------------------------ the app

impl AppState {
    /// The Search page's search as it stands: its filters and the words in
    /// its field.
    pub(crate) fn pdm_search_now(&self) -> Search {
        let mut s = self.pdm.browse.search.clone();
        s.q = self.pdm.view.text(FIND).trim().to_owned();
        s
    }

    /// The Smart Bookmark open on the Search page, and whether its search
    /// was changed since (Save Changes).
    pub(crate) fn pdm_smart_open(&self) -> Option<(&Bookmark, bool)> {
        let b = &self.pdm.browse;
        let id = b.smart?;
        let bm = b.bookmarks.get(id)?;
        let kept = bm.search.clone().unwrap_or_default();
        Some((bm, kept != self.pdm_search_now()))
    }

    /// The bookmark named in `args[key]`: by id, or (scripts) by name.
    pub(crate) fn pdm_bookmark_arg(&self, args: &Value, key: &str) -> Option<BookmarkId> {
        let s = args.get(key).and_then(Value::as_str)?;
        let bms = &self.pdm.browse.bookmarks;
        uuid::Uuid::parse_str(s)
            .ok()
            .map(BookmarkId)
            .filter(|id| bms.iter().any(|b| b.id == *id))
            .or_else(|| {
                bms.iter()
                    .find(|b| b.name.eq_ignore_ascii_case(s))
                    .map(|b| b.id)
            })
    }

    fn pdm_project_named(&self, args: &Value) -> Option<ProjectId> {
        let s = args.get("project").and_then(Value::as_str)?;
        uuid::Uuid::parse_str(s).ok().map(ProjectId).or_else(|| {
            self.pdm
                .projects
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(s))
                .map(|p| p.id)
        })
    }

    /// The bookmarks of every project the user is in, read again; asked
    /// while a reading is out, read once more when it comes.
    pub(crate) fn pdm_load_bookmarks(&mut self) {
        if self.pdm.browse.loading {
            self.pdm.browse.reload = true;
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        self.pdm.browse.loading = true;
        self.pdm.browse.reload = false;
        w.with_client(
            |c| {
                async move {
                    let r = c
                        .call::<m::ListBookmarks>(&m::BookmarkQuery::default())
                        .await;
                    Box::new(move |s: &mut AppState| {
                        s.pdm.browse.loading = false;
                        match r {
                            Ok(bms) => {
                                s.pdm.browse.bookmarks = Bookmarks::from(bms);
                                s.pdm.browse.loaded = true;
                                s.pdm_bookmarks_changed();
                            }
                            Err(e) => s.pdm_load_failed(e),
                        }
                        if s.pdm.browse.reload {
                            s.pdm_load_bookmarks();
                        }
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm.browse.loading = false,
        );
    }

    /// One bookmark read again: what an event says changed (one change
    /// sends that one, not every bookmark of the organisation). Gone, it
    /// goes with the bookmarks inside it. While the whole list is being
    /// read, that reading is asked again instead, so an answer from before
    /// the change cannot land after it.
    pub(crate) fn pdm_load_bookmark(&mut self, id: BookmarkId) {
        if self.pdm.browse.loading || !self.pdm.browse.loaded {
            self.pdm_load_bookmarks();
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c
                        .call::<m::ListBookmarks>(&m::BookmarkQuery { only: Some(id) })
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(mut found) => {
                            s.pdm_bookmark_now(id, found.pop());
                        }
                        Err(e) => s.pdm_load_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    /// What the server says `id` is now: it, or gone.
    fn pdm_bookmark_now(&mut self, id: BookmarkId, b: Option<Bookmark>) {
        let bms = &mut self.pdm.browse.bookmarks;
        match b {
            Some(b) => bms.put(b),
            None => bms.remove(id),
        }
        self.pdm_bookmarks_changed();
    }

    /// What follows the bookmarks changing: the open ones and the Smart
    /// Bookmark shown kept only if they still are, the page moved off one
    /// deleted.
    fn pdm_bookmarks_changed(&mut self) {
        let b = &mut self.pdm.browse;
        let bms = &b.bookmarks;
        b.open.retain(|i| bms.get(*i).is_some());
        if b.smart.is_some_and(|i| bms.get(i).is_none()) {
            b.smart = None;
        }
        self.pdm_bookmark_gone();
        self.pdm_bookmark_needs();
    }

    /// A bookmark shown was deleted (here or elsewhere): its project's top
    /// shows instead.
    fn pdm_bookmark_gone(&mut self) {
        let Page::Bookmark { bookmark } = self.pdm.view.page else {
            return;
        };
        if self.pdm.browse.bookmarks.get(bookmark).is_some() {
            return;
        }
        let project = self.pdm.projects.first().map(|p| p.id).unwrap_or_default();
        self.pdm.view.page = Page::Project { project };
    }

    /// The Search page's search asked of the server, unless it is what was
    /// found last; one at a time, the newest asked when the last comes.
    pub(crate) fn pdm_search_run(&mut self, force: bool) {
        let want = self.pdm_search_now();
        let b = &mut self.pdm.browse;
        if b.searching {
            if force {
                b.stale = true;
            } else {
                b.again = true;
            }
            return;
        }
        if !force && b.asked.as_ref() == Some(&want) && b.found.is_some() {
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        let b = &mut self.pdm.browse;
        b.searching = true;
        b.again = false;
        b.stale = false;
        b.sent_at = Some(std::time::Instant::now());
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<m::SearchItems>(&want).await;
                    Box::new(move |s: &mut AppState| {
                        let b = &mut s.pdm.browse;
                        b.searching = false;
                        match r {
                            Ok(found) => {
                                b.found = Some(found);
                                b.asked = Some(want);
                            }
                            Err(e) => s.pdm_load_failed(e),
                        }
                        let b = &mut s.pdm.browse;
                        if std::mem::take(&mut b.again) {
                            s.pdm_search_run(false);
                        } else if std::mem::take(&mut b.pick_first) {
                            s.pdm_pick_first();
                        }
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm.browse.searching = false,
        );
    }

    /// Enter in the Search page's box: the first item it found is picked,
    /// unless one of them is already; while the server is
    /// still asked, the first of what it finds.
    pub(crate) fn pdm_pick_first(&mut self) {
        let b = &mut self.pdm.browse;
        if b.searching {
            b.pick_first = true;
            return;
        }
        let items = b.found.as_ref().map_or(&[][..], |f| &f.items);
        let picked = self.pdm.view.selected;
        if items.iter().any(|i| Some(i.id) == picked) {
            return;
        }
        if let Some(first) = items.first().map(|i| i.id) {
            self.run("pdm.ui", json!({ "what": "select", "item": first }));
        }
    }

    /// The words in a library's field (`key`: Browse's, Insert from
    /// the PDM's) asked of the server, as the Search page asks them: a
    /// project's list holds titles and part numbers, not properties, and
    /// finds no title that is near the words without holding them. One
    /// asking at a time, the words as they are asked once more when it comes.
    pub(crate) fn pdm_pane_search(&mut self, key: &'static str) {
        let p = &mut self.pdm;
        // the start page's searches every project with no filters, and
        // only for words
        let start = key == crate::pdm_pane::START_SEARCH;
        let Some(scope) = (if start {
            Some(Scope::All)
        } else {
            p.view.pane_scope()
        }) else {
            return;
        };
        let q = p.view.text(key).trim().to_owned();
        let filters = if start {
            Filters::default()
        } else {
            scope.filters(&p.view.filters)
        };
        let f = p.pane_found.entry(key).or_default();
        // one project's list is here, and shows itself with no words; every
        // project's is the server's to give
        if q.is_empty() && (scope != Scope::All || start) {
            f.asked = None;
            f.order.clear();
            f.items.clear();
            f.elsewhere.clear();
            return;
        }
        if f.sending {
            f.again = true;
            return;
        }
        if !f.stale && f.asked.as_ref() == Some(&(scope, q.clone(), filters.clone())) {
            return;
        }
        let Some(w) = p.worker.as_mut() else {
            return;
        };
        f.sending = true;
        f.again = false;
        f.stale = false;
        // the dialog's: what goes into an assembly, or what Import takes
        let takes: &[ItemKind] = match &p.view.dialog {
            _ if key != crate::pdm_pane::INSERT_SEARCH => &[],
            Some(crate::pdm_dialogs::Dialog::Insert { import: true, .. }) => &[ItemKind::Part],
            _ => &[ItemKind::Part, ItemKind::Assembly],
        };
        let want = pane_search(scope, q.clone(), &filters, takes);
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<m::SearchItems>(&want).await;
                    Box::new(move |s: &mut AppState| {
                        let failed = match r {
                            Ok(found) => {
                                let f = s.pdm.pane_found.entry(key).or_default();
                                f.answered(scope, q, filters, &found);
                                // what it found is as it is now: the lists
                                // show it so
                                for x in found.items {
                                    s.pdm.lists.put(x);
                                }
                                None
                            }
                            Err(e) => Some(e),
                        };
                        let f = s.pdm.pane_found.entry(key).or_default();
                        f.sending = false;
                        let again = std::mem::take(&mut f.again);
                        if let Some(e) = failed {
                            s.pdm_load_failed(e);
                        }
                        if again {
                            s.pdm_pane_search(key);
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                s.pdm.pane_found.entry(key).or_default().sending = false;
            },
        );
    }

    /// Browse's search, Insert from the PDM's and the start page's asked
    /// again: where they look or the filters changed.
    pub(crate) fn pdm_pane_searches(&mut self) {
        self.pdm_pane_search(PANE_SEARCH);
        self.pdm_pane_search(crate::pdm_pane::INSERT_SEARCH);
        self.pdm_pane_search(crate::pdm_pane::START_SEARCH);
    }

    /// What the user has locked, read again (one reading at a time, the
    /// last asked once more when it comes).
    pub(crate) fn pdm_load_mine(&mut self) {
        let b = &mut self.pdm.browse;
        if b.mine_asking {
            b.mine_again = true;
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        let b = &mut self.pdm.browse;
        b.mine_asking = true;
        b.mine_again = false;
        b.mine_failed = false;
        let want = Search {
            locked: vec![LockedBy::Me],
            ..Default::default()
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<m::SearchItems>(&want).await;
                    Box::new(move |s: &mut AppState| {
                        s.pdm.browse.mine_asking = false;
                        match r {
                            Ok(found) => s.pdm.browse.mine = Some(found),
                            Err(e) => {
                                s.pdm.browse.mine_failed = true;
                                s.pdm_load_failed(e);
                            }
                        }
                        if s.pdm.browse.mine_again {
                            s.pdm_load_mine();
                        }
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm.browse.mine_asking = false,
        );
    }

    /// Whether `item` is among what the user has locked.
    fn pdm_mine_has(&self, item: ItemId) -> bool {
        self.pdm
            .browse
            .mine
            .as_ref()
            .is_some_and(|f| f.items.iter().any(|s| s.id == item))
    }

    /// The bill of an assembly's version, read unless it is.
    pub(crate) fn pdm_load_bom(&mut self, version: VersionId, versions: BomVersions) {
        let key = (version, versions);
        let b = &mut self.pdm.browse;
        if (b.boms.contains_key(&key) && !b.bom_stale.contains(&key)) || !b.bom_asked.insert(key) {
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            self.pdm.browse.bom_asked.remove(&key);
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<m::GetBom>(&BomQuery { version, versions }).await;
                    Box::new(move |s: &mut AppState| {
                        let b = &mut s.pdm.browse;
                        b.bom_asked.remove(&key);
                        b.bom_stale.remove(&key);
                        match r {
                            Ok(bom) => {
                                b.boms.insert(key, Ok(bom));
                                b.bom_read += 1;
                            }
                            // said in its place: a version never released
                            // has no bill as released
                            Err(e) => {
                                let why = crate::pdm_state::say(&e);
                                s.pdm.browse.boms.insert(key, Err(why));
                            }
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                s.pdm.browse.bom_asked.remove(&key);
            },
        );
    }

    /// What the bookmarks, the Search page and the bill of materials show
    /// is read again: their server said something changed.
    pub(crate) fn pdm_browse_heard(&mut self, e: &pdm_protocol::Event) {
        use pdm_protocol::Event;
        match e {
            Event::BookmarksChanged { bookmark } => {
                self.pdm_load_bookmark(*bookmark);
                self.pdm.browse.stale = true;
            }
            // a lock of the user's, taken or let go: Locked by me again
            Event::LockTaken { lock, .. } => {
                self.pdm.browse.stale = true;
                if Some(lock.user.id) == self.pdm.me_id() {
                    self.pdm_load_mine();
                }
            }
            Event::LockReleased { item, .. } => {
                self.pdm.browse.stale = true;
                if self.pdm_mine_has(*item) {
                    self.pdm_load_mine();
                }
            }
            Event::ItemAdded { .. }
            | Event::ReleaseSubmitted { .. }
            | Event::ReleaseApproved { .. }
            | Event::ReleaseBaking { .. }
            | Event::ReleaseNotReleased { .. }
            | Event::ReleaseRejected { .. } => self.pdm.browse.stale = true,
            // a new version, a branch gone or a release changes what
            // follows main or a branch: the bills with a line of that item
            Event::VersionAdded { item, .. } | Event::BranchDeleted { item, .. } => {
                self.pdm.browse.stale = true;
                self.pdm_boms_touched(&[*item]);
                if self.pdm_mine_has(*item) {
                    self.pdm_load_mine();
                }
            }
            Event::Released { revisions, .. } => {
                self.pdm.browse.stale = true;
                let items: Vec<ItemId> = revisions.iter().map(|r| r.item).collect();
                self.pdm_boms_touched(&items);
            }
            Event::RevisionObsoleted { revision } => {
                self.pdm.browse.stale = true;
                self.pdm_boms_touched(&[revision.item]);
            }
            _ => {}
        }
    }

    /// The bills with a line of one of these items, or of one of them: the
    /// one shown read again (shown as it was until the new one comes), the
    /// others forgotten, read when shown.
    pub(crate) fn pdm_boms_touched(&mut self, items: &[ItemId]) {
        let shown = match self.pdm.view.page {
            Page::Bom { version, .. } => Some((version, self.pdm.browse.bom_versions)),
            _ => None,
        };
        let b = &mut self.pdm.browse;
        let touched: Vec<(VersionId, BomVersions)> = b
            .boms
            .iter()
            .filter(|(_, bill)| match bill {
                Ok(bom) => bom.lines.iter().any(|l| items.contains(&l.item)),
                Err(_) => true,
            })
            .map(|(k, _)| *k)
            .collect();
        for k in touched {
            if Some(k) == shown {
                b.bom_stale.insert(k);
            } else {
                b.boms.remove(&k);
            }
        }
        self.pdm_bom_needs();
    }

    /// The Search page's search asked again when what it finds may have
    /// changed, not sooner than [`SEARCH_AGAIN`] after the last.
    pub(crate) fn pdm_browse_tick(&mut self) {
        let b = &self.pdm.browse;
        if !b.stale || b.searching {
            return;
        }
        if self.pdm.view.page != Page::Search {
            // asked when the page is shown again
            self.pdm.browse.found = None;
            self.pdm.browse.stale = false;
            return;
        }
        if b.sent_at.is_some_and(|t| t.elapsed() < SEARCH_AGAIN) {
            return;
        }
        self.pdm_search_run(true);
    }

    /// The bill shown, asked for when it is not read, and the titles of
    /// the assemblies on its way back.
    pub(crate) fn pdm_bom_needs(&mut self) {
        if let Page::Bom { version, .. } = self.pdm.view.page {
            let v = self.pdm.browse.bom_versions;
            self.pdm_load_bom(version, v);
            let trail: Vec<ItemId> = self
                .pdm
                .browse
                .bom
                .iter()
                .flat_map(|o| o.trail.iter().map(|(i, _)| *i))
                .collect();
            self.pdm_load_summaries(trail);
        }
    }

    /// The bookmark shown: the summaries of what it and the bookmarks in it
    /// link, of any project, read by id.
    pub(crate) fn pdm_bookmark_needs(&mut self) {
        let Page::Bookmark { bookmark } = self.pdm.view.page else {
            return;
        };
        let browse = &mut self.pdm.browse;
        if browse.reveal == Some(bookmark)
            && let Some(b) = browse.bookmarks.get(bookmark)
        {
            let above: Vec<BookmarkId> = ancestors(&browse.bookmarks, b)
                .iter()
                .map(|a| a.id)
                .collect();
            self.pdm.view.open_projects.insert(b.project);
            browse.open.extend(above);
            browse.reveal = None;
        }
        let bms = &self.pdm.browse.bookmarks;
        let items: Vec<ItemId> = subtree(bms, bookmark)
            .into_iter()
            .filter_map(|b| bms.get(b))
            .flat_map(|b| b.items.iter().copied())
            .collect();
        self.pdm_load_summaries(items);
    }

    /// Bookmarks, the Search page and the bill of materials: `None` when
    /// `id` is none of theirs.
    pub(crate) fn pdm_browse_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            "pdm.bookmark" => self.pdm_bookmark(args),
            "pdm.bookmark_new" => self.pdm_bookmark_new(args),
            "pdm.bookmark_rename" => self.pdm_bookmark_rename(args),
            "pdm.bookmark_delete" => self.pdm_bookmark_delete(args),
            "pdm.bookmark_move" => self.pdm_bookmark_move(args),
            "pdm.search" => self.pdm_search(args),
            "pdm.search_save" => self.pdm_search_save(args),
            "pdm.bom" => self.pdm_bom_open(args),
            "pdm.bom_back" => {
                let to = args.get("to").and_then(Value::as_i64);
                self.pdm_bom_back(to)
            }
            _ => return None,
        };
        Some(r)
    }

    /// `pdm.bookmark`: with `bookmark`, links the item (`item`, else
    /// the one picked) into it, or takes it out (`on: false`; without
    /// `on`, it toggles). Without, opens the Bookmark… popover by the item
    /// (`at`: where it was asked from).
    fn pdm_bookmark(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let item = self
            .pdm_item_arg(args)
            .or(self.pdm.view.selected)
            .ok_or(cad_words::Text::from(words::PICK_AN_ITEM_TO_BOOKMARK))?;
        if args.get("bookmark").is_some_and(|b| !b.is_null())
            && self.pdm_bookmark_arg(args, "bookmark").is_none()
        {
            return Err(words::NO_SUCH_BOOKMARK.into());
        }
        let Some(bookmark) = self.pdm_bookmark_arg(args, "bookmark") else {
            // from the palette: by the right island's head
            let at = args
                .get("at")
                .and_then(Value::as_array)
                .map(|a| {
                    let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                    (n(0), n(1))
                })
                .unwrap_or((
                    self.settings.left_pane + self.settings.pdm_list + 380.0,
                    110.0,
                ));
            let v = &mut self.pdm.view;
            v.texts.remove(POP_FIND);
            v.popover = Some(Popover::Bookmarks { item, at });
            return Ok(());
        };
        let bm = self
            .pdm
            .browse
            .bookmarks
            .iter()
            .find(|b| b.id == bookmark)
            .cloned()
            .ok_or(cad_words::Text::from(words::NO_SUCH_BOOKMARK))?;
        if bm.search.is_some() {
            return Err(words::name_is_a_smart_bookmark_it(&bm.name));
        }
        let on = args
            .get("on")
            .and_then(Value::as_bool)
            .unwrap_or(!bm.items.contains(&item));
        if on == bm.items.contains(&item) {
            return Ok(());
        }
        let title = self
            .pdm
            .summary(item)
            .map(|s| s.title.clone())
            .unwrap_or_else(|| words::THE_ITEM.text().into());
        // shown at once, as the server will say
        if let Some(mut b) = self.pdm.browse.bookmarks.get(bookmark).cloned() {
            if on {
                b.items.push(item);
            } else {
                b.items.retain(|i| *i != item);
            }
            self.pdm.browse.bookmarks.put(b);
        }
        let words = if on {
            words::bookmarked_title_in_name(&bm.name, &title)
        } else {
            words::took_title_out_of_name(&bm.name, &title)
        };
        self.say_status(words, false);
        let links = Links {
            bookmark,
            items: vec![item],
        };
        self.pdm_bookmark_call(move |c| {
            async move {
                if on {
                    c.call::<m::LinkItems>(&links).await.map(|b| vec![b])
                } else {
                    c.call::<m::UnlinkItems>(&links).await.map(|b| vec![b])
                }
            }
            .boxed()
        });
        Ok(())
    }

    /// A new item linked into its project's bookmark at `path` (`Housing/
    /// Castings`), the bookmarks on the way made where there are none:
    /// what scripts and tests file a new item with.
    pub(crate) fn pdm_file_in(&mut self, item: ItemId, project: ProjectId, path: String) {
        self.pdm_bookmark_call(move |c| {
            async move {
                let mut bms = c
                    .call::<m::ListBookmarks>(&m::BookmarkQuery::default())
                    .await?;
                let mut made = Vec::new();
                let mut parent: Option<BookmarkId> = None;
                for name in path.split('/').map(str::trim).filter(|n| !n.is_empty()) {
                    let here = bms
                        .iter()
                        .find(|b| {
                            b.project == project
                                && b.parent == parent
                                && b.search.is_none()
                                && b.name.eq_ignore_ascii_case(name)
                        })
                        .map(|b| b.id);
                    parent = Some(match here {
                        Some(id) => id,
                        None => {
                            let b = c
                                .call::<m::AddBookmark>(&NewBookmark {
                                    project,
                                    parent,
                                    name: name.to_owned(),
                                    search: None,
                                })
                                .await?;
                            let id = b.id;
                            bms.push(b.clone());
                            made.push(b);
                            id
                        }
                    });
                }
                if let Some(bookmark) = parent {
                    let b = c
                        .call::<m::LinkItems>(&Links {
                            bookmark,
                            items: vec![item],
                        })
                        .await?;
                    made.push(b);
                }
                Ok(made)
            }
            .boxed()
        });
    }

    /// A call that changes bookmarks, answering the bookmarks it changed
    /// as they are now: those put in place (the event each sends reads
    /// just that one again too). Failed, every bookmark is read again, so
    /// what was shown ahead of the answer goes back to what the server
    /// holds.
    fn pdm_bookmark_call(
        &mut self,
        call: impl FnOnce(
            std::sync::Arc<crate::pdm_link::Link>,
        ) -> futures::future::BoxFuture<
            'static,
            Result<Vec<Bookmark>, crate::pdm_link::Error>,
        > + Send
        + 'static,
    ) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = call(c).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(changed) => {
                            for b in changed {
                                s.pdm.browse.bookmarks.put(b);
                            }
                            s.pdm_bookmarks_changed();
                        }
                        Err(e) => {
                            s.pdm_action_failed(words::BOOKMARKS_NOT_CHANGED, e);
                            s.pdm_load_bookmarks();
                        }
                    }) as Apply
                }
                .boxed()
            },
            // shown ahead of the answer, so said and put back when no
            // call can go
            |s| {
                s.pdm_say_failed(words::bookmarks_not_changed_away(s.pdm.away()));
                s.pdm_load_bookmarks();
            },
        );
    }

    /// `pdm.bookmark_new {project?, parent?, name?, item?}`: with a
    /// name, made at once (and `item` linked into it); without, the New
    /// Bookmark dialog asks for one. In `parent`, else at its project's
    /// top (the page's, else the item's).
    fn pdm_bookmark_new(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let parent = self.pdm_bookmark_arg(args, "parent");
        let item = self.pdm_item_arg(args);
        let project = parent
            .and_then(|p| self.pdm.browse.bookmarks.get(p))
            .map(|b| b.project)
            .or_else(|| self.pdm_project_named(args))
            .or_else(|| item.and_then(|i| self.pdm.summary(i)).map(|s| s.project))
            .or(match &self.pdm.view.page {
                Page::Project { project } => Some(*project),
                _ => None,
            })
            .ok_or(cad_words::Text::from(words::WHICH_PROJECT_IS_IT_IN))?;
        if self.pdm.role(project) < Some(pdm_protocol::Role::Editor) {
            return Err(words::you_need_to_be_an_editor(
                &self.pdm.project_name(project),
            ));
        }
        let Some(name) = args.get("name").and_then(Value::as_str).map(str::trim) else {
            let base = unique_name(&self.pdm.browse.bookmarks, project, parent, "New Bookmark");
            let v = &mut self.pdm.view;
            v.popover = None;
            v.texts.insert(NAME.into(), base);
            v.dialog = Some(Dialog::Bookmark(BookmarkDialog::New {
                project,
                parent,
                item,
            }));
            self.pdm_focus(NAME);
            if let Some(f) = self.pdm.view.field.as_mut() {
                f.buf.select_all();
            }
            return Ok(());
        };
        if name.is_empty() {
            return Err(words::A_BOOKMARK_NEEDS_A_NAME.into());
        }
        let new = NewBookmark {
            project,
            parent,
            name: name.to_owned(),
            search: None,
        };
        if let Some(p) = parent {
            self.pdm.browse.open.insert(p);
        }
        self.pdm.view.open_projects.insert(project);
        self.pdm.view.dialog = None;
        self.pdm_bookmark_call(move |c| {
            async move {
                let mut b = c.call::<m::AddBookmark>(&new).await?;
                if let Some(i) = item {
                    b = c
                        .call::<m::LinkItems>(&Links {
                            bookmark: b.id,
                            items: vec![i],
                        })
                        .await?;
                }
                Ok(vec![b])
            }
            .boxed()
        });
        Ok(())
    }

    /// `pdm.bookmark_rename {bookmark, name?}`: without a name, the
    /// Rename dialog.
    fn pdm_bookmark_rename(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let bookmark = self
            .pdm_bookmark_arg(args, "bookmark")
            .ok_or(cad_words::Text::from(words::WHICH_BOOKMARK))?;
        let Some(name) = args.get("name").and_then(Value::as_str).map(str::trim) else {
            let now = self
                .pdm
                .browse
                .bookmarks
                .iter()
                .find(|b| b.id == bookmark)
                .map(|b| b.name.clone())
                .unwrap_or_default();
            let v = &mut self.pdm.view;
            v.texts.insert(NAME.into(), now);
            v.dialog = Some(Dialog::Bookmark(BookmarkDialog::Rename { bookmark }));
            self.pdm_focus(NAME);
            if let Some(f) = self.pdm.view.field.as_mut() {
                f.buf.select_all();
            }
            return Ok(());
        };
        if name.is_empty() {
            return Err(words::A_BOOKMARK_NEEDS_A_NAME.into());
        }
        let p = pdm_protocol::RenameBookmark {
            bookmark,
            name: name.to_owned(),
        };
        self.pdm.view.dialog = None;
        self.pdm_bookmark_call(move |c| {
            async move { c.call::<m::RenameBookmark>(&p).await.map(|b| vec![b]) }.boxed()
        });
        Ok(())
    }

    /// `pdm.bookmark_delete {bookmark, go?}`: asks first (the
    /// bookmarks in it go too; the items stay) unless `go`.
    fn pdm_bookmark_delete(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let bookmark = self
            .pdm_bookmark_arg(args, "bookmark")
            .ok_or(cad_words::Text::from(words::WHICH_BOOKMARK))?;
        if args.get("go").and_then(Value::as_bool) != Some(true) {
            self.pdm.view.dialog = Some(Dialog::Bookmark(BookmarkDialog::Delete { bookmark }));
            return Ok(());
        }
        self.pdm.view.dialog = None;
        self.pdm.browse.bookmarks.remove(bookmark);
        self.pdm_bookmarks_changed();
        self.pdm_bookmark_call(move |c| {
            async move {
                c.call::<m::DeleteBookmark>(&OnBookmark { bookmark })
                    .await
                    .map(|_| Vec::new())
            }
            .boxed()
        });
        Ok(())
    }

    /// `pdm.bookmark_move {bookmark, parent?}`: into another of its
    /// project (none: its top).
    fn pdm_bookmark_move(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let bookmark = self
            .pdm_bookmark_arg(args, "bookmark")
            .ok_or(cad_words::Text::from(words::WHICH_BOOKMARK))?;
        let parent = self.pdm_bookmark_arg(args, "parent");
        if parent.is_some_and(|p| subtree(&self.pdm.browse.bookmarks, bookmark).contains(&p)) {
            return Err(words::A_BOOKMARK_CANNOT_GO_INSIDE_ITSELF.into());
        }
        let p = pdm_protocol::MoveBookmark { bookmark, parent };
        self.pdm_bookmark_call(move |c| {
            async move { c.call::<m::MoveBookmark>(&p).await.map(|b| vec![b]) }.boxed()
        });
        Ok(())
    }

    /// `pdm.search`: the Search page shown and its search set, then
    /// asked: `q` (its words), `toggle: {facet, value}`, `clear: true`,
    /// `smart: bookmark` (a Smart Bookmark's search, opened).
    fn pdm_search(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if let Some(id) = self.pdm_bookmark_arg(args, "smart") {
            let kept = self
                .pdm
                .browse
                .bookmarks
                .iter()
                .find(|b| b.id == id)
                .and_then(|b| b.search.clone())
                .ok_or(cad_words::Text::from(words::THAT_IS_NOT_A_SMART_BOOKMARK))?;
            self.pdm.view.texts.insert(FIND.into(), kept.q.clone());
            let b = &mut self.pdm.browse;
            b.search = Search {
                q: String::new(),
                ..kept
            };
            b.smart = Some(id);
        } else if args.get("smart").is_none() && self.pdm.view.page != Page::Search {
            // the Search page opened afresh, not a Smart Bookmark's
            self.pdm.browse.smart = None;
        }
        if let Some(q) = args.get("q").and_then(Value::as_str) {
            self.pdm.view.texts.insert(FIND.into(), q.to_owned());
        }
        if args.get("clear").and_then(Value::as_bool) == Some(true) {
            self.pdm.browse.search = Search::default();
            self.pdm.view.texts.remove(FIND);
        }
        if let Some(t) = args.get("toggle") {
            let facet = t
                .get("facet")
                .and_then(Value::as_str)
                .and_then(Facet::parse)
                .ok_or(cad_words::Text::from(words::WHICH_FILTER))?;
            let value = self.pdm_facet_value(facet, t.get("value"))?;
            toggle(&mut self.pdm.browse.search, facet, &value)?;
        }
        // from a model's tab too, its page left on Search
        let shown = self.start_page && self.page_tab == PageTab::Pdm;
        if !shown || self.pdm.view.page != Page::Search {
            self.pdm_show_tab(Some(Page::Search));
        }
        self.pdm_search_run(false);
        Ok(())
    }

    /// A filter's value as `args` give it: on the wire's spelling, or
    /// (scripts) a project's or bookmark's name, "me" for the user.
    fn pdm_facet_value(&self, facet: Facet, v: Option<&Value>) -> Result<String, cad_words::Text> {
        let s = v.and_then(Value::as_str).ok_or(words::WHICH_VALUE)?;
        Ok(match facet {
            Facet::Project => self
                .pdm_project_named(&json!({ "project": s }))
                .map(|p| wire(&p))
                .ok_or_else(|| words::no_project_called_s(&s))?,
            Facet::Bookmark => self
                .pdm_bookmark_arg(&json!({ "bookmark": s }), "bookmark")
                .map(|b| wire(&b))
                .ok_or_else(|| words::no_bookmark_called_s(&s))?,
            Facet::CreatedBy if s == "me" => self
                .pdm
                .me_id()
                .map(|u| wire(&u))
                .ok_or(words::NOT_SIGNED_IN)?,
            _ => s.to_owned(),
        })
    }

    /// `pdm.search_save`: Save Changes to the Smart Bookmark open
    /// (`update: true`, or one is open and changed); else Save as Smart
    /// Bookmark: with `name` (and `project`) at once, without the dialog.
    fn pdm_search_save(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let search = self.pdm_search_now();
        let update = args.get("update").and_then(Value::as_bool);
        if let Some((bm, changed)) = self.pdm_smart_open()
            && update != Some(false)
            && (changed || update == Some(true))
        {
            let p = SetSearch {
                bookmark: bm.id,
                search: search.clone(),
            };
            self.say_status(words::saved_the_changes_to_name(&bm.name), false);
            if let Some(mut b) = self.pdm.browse.bookmarks.get(p.bookmark).cloned() {
                b.search = Some(search);
                self.pdm.browse.bookmarks.put(b);
            }
            self.pdm_bookmark_call(move |c| {
                async move { c.call::<m::SetBookmarkSearch>(&p).await.map(|b| vec![b]) }.boxed()
            });
            return Ok(());
        }
        let project = self
            .pdm_project_named(args)
            .or(match &self.pdm.view.dialog {
                Some(Dialog::Bookmark(BookmarkDialog::SaveSearch { project })) => Some(*project),
                _ => None,
            })
            .or_else(|| search.projects.first().copied())
            .or_else(|| self.pdm_most_found_project())
            .or_else(|| {
                self.pdm
                    .projects
                    .iter()
                    .find(|p| p.role >= pdm_protocol::Role::Editor)
                    .map(|p| p.id)
            })
            .ok_or(cad_words::Text::from(words::YOU_EDIT_NO_PROJECT_TO_KEEP))?;
        let Some(name) = args.get("name").and_then(Value::as_str).map(str::trim) else {
            let name = search_name(self, &search);
            let v = &mut self.pdm.view;
            v.texts.insert(NAME.into(), name);
            v.dialog = Some(Dialog::Bookmark(BookmarkDialog::SaveSearch { project }));
            self.pdm_focus(NAME);
            if let Some(f) = self.pdm.view.field.as_mut() {
                f.buf.select_all();
            }
            return Ok(());
        };
        if name.is_empty() {
            return Err(words::A_SMART_BOOKMARK_NEEDS_A_NAME.into());
        }
        let new = NewBookmark {
            project,
            parent: None,
            name: name.to_owned(),
            search: Some(search),
        };
        self.pdm.view.dialog = None;
        self.pdm.view.open_projects.insert(project);
        self.say_status(
            words::saved_name_in_project_under_its(&name, &self.pdm.project_name(project)),
            false,
        );
        let Some(w) = self.pdm.worker.as_mut() else {
            return Ok(());
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<m::AddBookmark>(&new).await;
                    Box::new(move |s: &mut AppState| {
                        match r {
                            // the Search page is that Smart Bookmark's now
                            Ok(b) => {
                                s.pdm.browse.smart = Some(b.id);
                                s.pdm.browse.bookmarks.put(b);
                            }
                            Err(e) => s.pdm_action_failed(words::THE_SEARCH_WAS_NOT_SAVED, e),
                        }
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(words::the_search_was_not_saved_away(s.pdm.away())),
        );
        Ok(())
    }

    /// The project the user edits that most of what the search found is in:
    /// where its Smart Bookmark most likely belongs.
    fn pdm_most_found_project(&self) -> Option<ProjectId> {
        let found = self.pdm.browse.found.as_ref()?;
        let mut n: HashMap<ProjectId, usize> = HashMap::new();
        for s in &found.items {
            if self.pdm.role(s.project) >= Some(pdm_protocol::Role::Editor) {
                *n.entry(s.project).or_default() += 1;
            }
        }
        n.into_iter()
            .max_by_key(|(p, k)| (*k, std::cmp::Reverse(self.pdm.project_name(*p))))
            .map(|(p, _)| p)
    }

    /// `pdm.bom {item?, version?}`: an assembly's bill of materials in
    /// the middle island (the version picked, else its newest). From the
    /// bill itself, a sub-assembly's adds a step to the way back.
    fn pdm_bom_open(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let item = self
            .pdm_item_arg(args)
            // the one in front, before what is picked in Imbrex's own tab
            .or_else(|| {
                let doc = self.pdm_active_doc()?;
                self.pdm_link(doc).map(|l| l.item)
            })
            .or(self.pdm.view.selected)
            .ok_or(cad_words::Text::from(words::PICK_AN_ASSEMBLY))?;
        let version = args
            .get("version")
            .and_then(Value::as_str)
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .map(VersionId)
            .or(self
                .pdm
                .view
                .version
                .filter(|_| self.pdm.view.selected == Some(item)))
            .or_else(|| self.pdm.summary(item).map(|s| s.latest))
            .ok_or(cad_words::Text::from(words::THAT_ITEM_IS_NOT_LOADED_YET))?;
        if self
            .pdm
            .summary(item)
            .is_some_and(|s| s.kind != ItemKind::Assembly)
        {
            return Err(words::ONLY_AN_ASSEMBLY_HAS_A_BILL.into());
        }
        // asked for with a document in front, too: it shows in Imbrex's tab
        self.pdm_show_tab(None);
        let v = &self.pdm.view;
        let open = match (&v.page, self.pdm.browse.bom.clone()) {
            (Page::Bom { .. }, Some(mut o)) => {
                // back to a step on the way, or a sub-assembly's added
                if let Some(at) = o.trail.iter().position(|(i, _)| *i == item) {
                    o.trail.truncate(at);
                }
                o.trail.push((item, version));
                o
            }
            _ => BomOpen {
                from: v.page.clone(),
                from_item: v.selected,
                from_version: v.version,
                trail: vec![(item, version)],
            },
        };
        let b = &mut self.pdm.browse;
        b.bom = Some(open);
        b.bom_folded.clear();
        let v = &mut self.pdm.view;
        v.page = Page::Bom { item, version };
        // the assembly itself on the right until a line is picked
        v.selected = Some(item);
        v.version = Some(version);
        v.popover = None;
        if !self.pdm.details.contains_key(&item) {
            self.pdm_load_item(item);
        }
        self.pdm_bom_needs();
        Ok(())
    }

    /// `pdm.bom_back {to?}`: one step back (the assembly before, else
    /// where the bill was opened from, as it was); `to` a step of the way
    /// (0 the first assembly), or below 0 the place it was opened from.
    pub(crate) fn pdm_bom_back(&mut self, to: Option<i64>) -> Result<(), cad_words::Text> {
        let Some(mut o) = self.pdm.browse.bom.clone() else {
            return Err(words::NO_BILL_OF_MATERIALS_IS_OPEN.into());
        };
        let step = match to {
            Some(n) if n < 0 => None,
            Some(n) => Some(n as usize),
            None => o.trail.len().checked_sub(2),
        };
        match step.filter(|s| *s + 1 < o.trail.len()) {
            Some(s) => {
                // the sub-assembly it came back from stays picked
                let from = o.trail[s + 1];
                o.trail.truncate(s + 1);
                let (item, version) = o.trail[s];
                self.pdm.browse.bom = Some(o);
                self.pdm.browse.bom_folded.clear();
                let v = &mut self.pdm.view;
                v.page = Page::Bom { item, version };
                v.selected = Some(from.0);
                v.version = Some(from.1);
                self.pdm_bom_needs();
            }
            None => {
                self.pdm.browse.bom = None;
                let v = &mut self.pdm.view;
                v.page = o.from;
                v.selected = o.from_item;
                v.version = o.from_version;
            }
        }
        Ok(())
    }

    /// `pdm.ui`'s bookmark and bill whats: `toggle_bookmark` (open or
    /// close it in the sidebar), `bom_flat`, `bom_versions`, `bom_fold`.
    pub(crate) fn pdm_browse_ui(
        &mut self,
        what: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
        match what {
            "toggle_bookmark" => {
                let Some(id) = self.pdm_bookmark_arg(args, "bookmark") else {
                    return Some(Err(words::WHICH_BOOKMARK.into()));
                };
                let open = &mut self.pdm.browse.open;
                if !open.remove(&id) {
                    open.insert(id);
                }
            }
            "bom_flat" => {
                self.pdm.browse.bom_flat = args
                    .get("value")
                    .and_then(Value::as_bool)
                    .unwrap_or(!self.pdm.browse.bom_flat);
            }
            "bom_versions" => {
                self.pdm.browse.bom_versions = match s("value").as_deref() {
                    Some("committed") => BomVersions::Committed,
                    Some("released") => BomVersions::Released,
                    _ => BomVersions::Opens,
                };
                self.pdm_bom_needs();
            }
            "bom_fold" => {
                let Some(no) = s("line") else {
                    return Some(Err(words::WHICH_LINE.into()));
                };
                let f = &mut self.pdm.browse.bom_folded;
                if !f.remove(&no) {
                    f.insert(no);
                }
            }
            _ => return None,
        }
        Some(Ok(()))
    }

    /// The menus of `pdm.ui`'s `menu`: an item row's right-click
    /// (`item`, and `bookmark` the page's when it is one), a bookmark's
    /// (`bookmark`), a search filter's ticks with their counts (`facet`).
    pub(crate) fn pdm_browse_menu(
        &self,
        which: &str,
        args: &Value,
    ) -> Vec<crate::menus::MenuEntry> {
        use crate::menus::{MenuEntry, MenuItem};
        let entry = |label: String, icon: &'static str, id: &'static str, a: Value| {
            let mut m = MenuItem::new(label, icon, id, a);
            m.key_for = None;
            m
        };
        match which {
            "facet" => {
                let Some(facet) = args
                    .get("facet")
                    .and_then(Value::as_str)
                    .and_then(Facet::parse)
                else {
                    return Vec::new();
                };
                let values = facet_values(self, facet);
                if values.is_empty() {
                    let mut none =
                        MenuItem::submenu(words::NOTHING_TO_PICK_YET.text(), "info", Vec::new());
                    none.enabled = false;
                    return vec![MenuEntry::Item(none)];
                }
                values
                    .into_iter()
                    .map(|v| {
                        let mut m = entry(
                            v.label,
                            "check",
                            "pdm.search",
                            json!({ "toggle": { "facet": facet.key(), "value": v.value } }),
                        )
                        .checked(v.on);
                        m.icon = None;
                        // how many it finds, the other filters as they are
                        m.keys = v.count.map(|n| n.to_string());
                        MenuEntry::Item(m)
                    })
                    .collect()
            }
            "item" => {
                let Some(item) = self.pdm_item_arg(args) else {
                    return Vec::new();
                };
                let at = args.get("at").cloned().unwrap_or(Value::Null);
                // from Recent, the version its row opens
                let recent = args.get("recent").and_then(Value::as_bool) == Some(true);
                let first = self
                    .pdm
                    .summary(item)
                    .filter(|_| recent)
                    .and_then(|s| self.pdm_opened(s).into_iter().next());
                let mut out = vec![
                    MenuEntry::Item(entry(
                        words::OPEN.text().into(),
                        "open",
                        "pdm.open_version",
                        crate::pdm_recent::opens(item, first.as_ref()),
                    )),
                    MenuEntry::Item(entry(
                        words::ITEM_PAGE.text().into(),
                        "layers",
                        "pdm.open_item",
                        json!({ "item": item }),
                    )),
                ];
                if self
                    .pdm
                    .summary(item)
                    .is_some_and(|s| s.kind == ItemKind::Assembly)
                {
                    out.push(MenuEntry::Item(entry(
                        words::BILL_OF_MATERIALS.text().into(),
                        "d-bom",
                        "pdm.bom",
                        json!({ "item": item }),
                    )));
                }
                out.push(MenuEntry::Separator);
                out.push(MenuEntry::Item(entry(
                    words::BOOKMARK_2.text().into(),
                    "bookmark",
                    "pdm.bookmark",
                    json!({ "item": item, "at": at }),
                )));
                // on a bookmark's page: out of this one
                if let Some(b) = self
                    .pdm_bookmark_arg(args, "bookmark")
                    .and_then(|id| self.pdm.browse.bookmarks.get(id))
                    && b.items.contains(&item)
                {
                    out.push(MenuEntry::Item(entry(
                        words::remove_from_name(&b.name).to_string(),
                        "minus",
                        "pdm.bookmark",
                        json!({ "item": item, "bookmark": b.id, "on": false }),
                    )));
                }
                out
            }
            "bookmark" => {
                let Some(b) = self
                    .pdm_bookmark_arg(args, "bookmark")
                    .and_then(|id| self.pdm.browse.bookmarks.get(id))
                else {
                    return Vec::new();
                };
                let edits = self.pdm.role(b.project) >= Some(pdm_protocol::Role::Editor);
                let mut out = Vec::new();
                if b.search.is_none() {
                    let mut new = entry(
                        words::NEW_BOOKMARK_INSIDE.text().into(),
                        "bookmark-plus",
                        "pdm.bookmark_new",
                        json!({ "parent": b.id }),
                    );
                    new.enabled = edits;
                    out.push(MenuEntry::Item(new));
                }
                let mut rename = entry(
                    words::RENAME.text().into(),
                    "pencil",
                    "pdm.bookmark_rename",
                    json!({ "bookmark": b.id }),
                );
                rename.enabled = edits;
                out.push(MenuEntry::Item(rename));
                if b.parent.is_some() {
                    let mut up = entry(
                        words::move_to_project_s_top(&self.pdm.project_name(b.project)).to_string(),
                        "arrow-left",
                        "pdm.bookmark_move",
                        json!({ "bookmark": b.id }),
                    );
                    up.enabled = edits;
                    out.push(MenuEntry::Item(up));
                }
                out.push(MenuEntry::Separator);
                let mut del = entry(
                    words::DELETE_BOOKMARK.text().into(),
                    "trash",
                    "pdm.bookmark_delete",
                    json!({ "bookmark": b.id }),
                );
                del.danger = true;
                del.enabled = edits;
                out.push(MenuEntry::Item(del));
                out
            }
            // which version of each line the bill shows
            "bom_versions" => {
                let now = self.pdm.browse.bom_versions;
                [
                    (BomVersions::Opens, "opens", words::AS_IT_OPENS_NOW.text()),
                    (
                        BomVersions::Committed,
                        "committed",
                        words::AS_COMMITTED.text(),
                    ),
                    (BomVersions::Released, "released", words::AS_RELEASED.text()),
                ]
                .into_iter()
                .map(|(v, key, label)| {
                    let mut m = entry(
                        label.into(),
                        "history",
                        "pdm.ui",
                        json!({ "what": "bom_versions", "value": key }),
                    )
                    .checked(now == v);
                    m.icon = None;
                    MenuEntry::Item(m)
                })
                .collect()
            }
            // the project a Smart Bookmark is saved in: one the user edits
            "save_project" => {
                let now = match &self.pdm.view.dialog {
                    Some(Dialog::Bookmark(BookmarkDialog::SaveSearch { project })) => {
                        Some(*project)
                    }
                    _ => None,
                };
                self.pdm
                    .projects
                    .iter()
                    .filter(|p| p.role >= pdm_protocol::Role::Editor)
                    .map(|p| {
                        MenuEntry::Item(
                            entry(
                                p.name.clone(),
                                "folder",
                                "pdm.dialog",
                                json!({ "what": "project", "project": p.id }),
                            )
                            .checked(now == Some(p.id)),
                        )
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// The bookmark dialog's Save, Rename, Delete or Make.
    pub(crate) fn pdm_bookmark_dialog(&mut self, d: BookmarkDialog) -> Result<(), cad_words::Text> {
        self.pdm_commit_field();
        let name = self.pdm.view.text(NAME).trim().to_owned();
        match d {
            BookmarkDialog::New {
                project,
                parent,
                item,
            } => {
                let mut a = json!({ "project": project, "name": name });
                if let Some(p) = parent {
                    a["parent"] = json!(p);
                }
                if let Some(i) = item {
                    a["item"] = json!(i);
                }
                self.pdm_bookmark_new(&a)
            }
            BookmarkDialog::Rename { bookmark } => {
                self.pdm_bookmark_rename(&json!({ "bookmark": bookmark, "name": name }))
            }
            BookmarkDialog::Delete { bookmark } => {
                self.pdm_bookmark_delete(&json!({ "bookmark": bookmark, "go": true }))
            }
            BookmarkDialog::SaveSearch { project } => {
                self.pdm_search_save(&json!({ "project": project, "name": name, "update": false }))
            }
        }
    }
}

/// The bookmark dialogs: New Bookmark, Rename, Delete, Save as Smart
/// Bookmark. The name is the `bookmark.name` field.
#[derive(Clone, Debug, PartialEq)]
pub enum BookmarkDialog {
    New {
        project: ProjectId,
        parent: Option<BookmarkId>,
        /// Linked into it once made (the Bookmark… popover's New Bookmark…).
        item: Option<ItemId>,
    },
    Rename {
        bookmark: BookmarkId,
    },
    Delete {
        bookmark: BookmarkId,
    },
    SaveSearch {
        project: ProjectId,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdm_protocol::Revision;

    fn bm(
        name: &str,
        project: ProjectId,
        parent: Option<BookmarkId>,
        items: &[ItemId],
    ) -> Bookmark {
        Bookmark {
            id: BookmarkId::new(),
            project,
            parent,
            name: name.into(),
            items: items.to_vec(),
            search: None,
        }
    }

    fn summary(project: ProjectId) -> ItemSummary {
        ItemSummary {
            id: ItemId::new(),
            project,
            kind: ItemKind::Part,
            title: "Part".into(),
            part_number: None,
            latest: VersionId::new(),
            main: None,
            revision: None,
            locks: vec![],
            in_review: false,
            created_by: None,
            changed_at: 0,
            configurations: Vec::new(),
        }
    }

    fn line(depth: u32, qty: u32, kind: ItemKind, kg: Option<f64>) -> BomLine {
        let item = ItemId::new();
        BomLine {
            depth,
            qty,
            item,
            kind,
            version: VersionId(item.0),
            number: 1,
            title: "Line".into(),
            part_number: None,
            set: None,
            configuration: None,
            virtual_part: None,
            revision: None::<Revision>,
            newer: None,
            mass_kg: kg,
            properties: Default::default(),
        }
    }

    /// What a render of the PDM pages asks, on a generated big
    /// organisation: 5,000 bookmarks five deep in ten projects linking
    /// 20,000 items, and a bill that explodes to 4,000 lines. Every row the
    /// pointer crosses renders again, so each must stay a small share of a
    /// frame.
    #[test]
    fn the_pages_lookups_hold_to_a_frame_on_a_big_organisation() {
        use std::time::{Duration, Instant};
        let projects: Vec<ProjectId> = (0..10).map(|_| ProjectId::new()).collect();
        let items: Vec<ItemId> = (0..20_000).map(|_| ItemId::new()).collect();
        let mut all = Vec::new();
        for (n, p) in projects.iter().enumerate() {
            // 500 a project: 100 at the top, each with a chain four below
            for top in 0..100 {
                let mut parent = None;
                for depth in 0..5 {
                    let k = (n * 500 + top * 5 + depth) * 4;
                    let b = bm(&format!("B{top}.{depth}"), *p, parent, &items[k..k + 4]);
                    parent = Some(b.id);
                    all.push(b);
                }
            }
        }
        let t0 = Instant::now();
        let bms = Bookmarks::from(all);
        let built = t0.elapsed();
        // a page of 200 rows: each row's bookmarks and their labels
        let t0 = Instant::now();
        let mut said = 0;
        for i in &items[..200] {
            for b in marks_of(&bms, *i) {
                said += bookmark_label(&bms, b, "Project").len();
            }
        }
        let rows = t0.elapsed();
        assert!(said > 0);
        // the Bookmark… popover: every project's tree, node by node
        let t0 = Instant::now();
        let mut nodes = 0;
        for p in &projects {
            let mut todo: Vec<&Bookmark> = children(&bms, *p, None);
            while let Some(b) = todo.pop() {
                nodes += 1;
                todo.extend(children(&bms, *p, Some(b.id)));
            }
        }
        let tree = t0.elapsed();
        assert_eq!(nodes, 5_000);
        let loose = vec![summary(projects[0]); 2_000];
        let t0 = Instant::now();
        assert_eq!(unbookmarked(&loose, &bms, projects[0]).len(), 2_000);
        let top = t0.elapsed();
        // a bill: 40 sub-assemblies of 99 parts each
        let mut lines = Vec::new();
        for _ in 0..40 {
            lines.push(line(0, 2, ItemKind::Assembly, Some(1.0)));
            for _ in 0..99 {
                lines.push(line(1, 3, ItemKind::Part, Some(0.1)));
            }
        }
        let bom = Bom { lines };
        let t0 = Instant::now();
        let shown = bom_rows(&bom, false, &BTreeSet::new()).len()
            + bom_rows(&bom, true, &BTreeSet::new()).len();
        let _ = bom_totals(&bom, cad_core::units::Units::MM);
        let bill = t0.elapsed();
        assert_eq!(shown, 4_000 + 3_960);
        // each a share of a frame (16 ms), built once per change at most
        let frame = Duration::from_millis(16);
        for (what, took, most) in [
            (
                "indexing the bookmarks (once a change)",
                built,
                crate::perf::TEST_BUDGET,
            ),
            ("200 rows' bookmarks", rows, frame / 4),
            ("the popover's whole tree", tree, frame / 2),
            ("a project's top", top, frame / 4),
            (
                "the bill's rows and totals (once a change)",
                bill,
                frame * 2,
            ),
        ] {
            eprintln!("{what}: {took:?}");
            assert!(took < most, "{what} took {took:?}, more than {most:?}");
        }
    }

    #[test]
    fn bookmarks_nest_and_say_where_they_are() {
        let p = ProjectId::new();
        let housing = bm("Housing", p, None, &[]);
        let castings = bm("Castings", p, Some(housing.id), &[]);
        let deep = bm("Iron", p, Some(castings.id), &[]);
        let mut smart = bm("Drafts", p, None, &[]);
        smart.search = Some(Search::default());
        let all = Bookmarks::from(vec![
            deep.clone(),
            smart.clone(),
            castings.clone(),
            housing.clone(),
        ]);
        let top: Vec<&str> = children(&all, p, None)
            .iter()
            .map(|b| b.name.as_str())
            .collect();
        assert_eq!(top, ["Housing", "Drafts"], "plain first, then smart");
        assert_eq!(
            bookmark_label(&all, &deep, "Pump Line"),
            "Pump Line / Housing / Castings / Iron"
        );
        assert_eq!(bookmark_label(&all, &castings, ""), "Housing / Castings");
        assert_eq!(
            subtree(&all, housing.id),
            BTreeSet::from([housing.id, castings.id, deep.id])
        );
        assert_eq!(unique_name(&all, p, None, "Housing"), "Housing 2");
        assert_eq!(unique_name(&all, p, Some(housing.id), "Housing"), "Housing");
    }

    #[test]
    fn a_projects_top_lists_what_none_of_its_own_bookmarks_holds() {
        let (pump, conveyor) = (ProjectId::new(), ProjectId::new());
        let (a, b, c) = (summary(pump), summary(pump), summary(pump));
        let items = vec![a.clone(), b.clone(), c.clone(), summary(conveyor)];
        let bms = Bookmarks::from(vec![
            bm("Housing", pump, None, &[a.id]),
            // linked only from another project's bookmark: still at its own top
            bm("Drive", conveyor, None, &[b.id]),
        ]);
        let top: Vec<ItemId> = unbookmarked(&items, &bms, pump)
            .iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(top, [b.id, c.id]);
        assert_eq!(marks_of(&bms, a.id).len(), 1);
        assert!(marks_of(&bms, c.id).is_empty());
    }

    #[test]
    fn a_filter_ticks_on_and_off_and_says_what_is_ticked() {
        let mut s = Search::default();
        toggle(&mut s, Facet::State, "in_review").unwrap();
        toggle(&mut s, Facet::State, "draft").unwrap();
        toggle(&mut s, Facet::Kind, "part").unwrap();
        assert_eq!(s.states, [ItemState::InReview, ItemState::Draft]);
        toggle(&mut s, Facet::State, "in_review").unwrap();
        assert_eq!(s.states, [ItemState::Draft]);
        assert!(toggle(&mut s, Facet::Locked, "everyone").is_err());
        let v = |label: &str, on: bool| FacetValue {
            value: String::new(),
            label: label.into(),
            count: None,
            on,
        };
        assert_eq!(facet_summary(&[v("Draft", false)]), "Any");
        assert_eq!(
            facet_summary(&[v("Draft", true), v("In Review", true), v("Prototype", true)]),
            "Draft, In Review +1"
        );
    }

    #[test]
    fn an_indented_bill_numbers_by_place_and_folds_sub_assemblies() {
        let bom = Bom {
            lines: vec![
                line(0, 1, ItemKind::Part, Some(3.6)),
                line(0, 2, ItemKind::Assembly, Some(1.0)),
                line(1, 1, ItemKind::Part, Some(0.84)),
                line(1, 4, ItemKind::Part, Some(0.012)),
                line(0, 12, ItemKind::Part, Some(0.012)),
            ],
        };
        let rows = bom_rows(&bom, false, &BTreeSet::new());
        let nos: Vec<&str> = rows.iter().map(|r| r.no.as_str()).collect();
        assert_eq!(nos, ["1", "2", "2.1", "2.2", "3"]);
        assert!(rows[1].parent && !rows[0].parent);
        let folded = bom_rows(&bom, false, &BTreeSet::from(["2".to_owned()]));
        let nos: Vec<&str> = folded.iter().map(|r| r.no.as_str()).collect();
        assert_eq!(nos, ["1", "2", "3"]);
        assert!(folded[1].folded);
        let flat = bom_rows(&bom, true, &BTreeSet::new());
        assert_eq!(
            flat.iter().map(|r| r.qty).collect::<Vec<_>>(),
            [1, 2, 8, 12]
        );
        // 3.6 + 2 × 0.84 + 8 × 0.012 + 12 × 0.012
        let metres = cad_core::units::Units::of(cad_core::units::LengthUnit::M);
        assert_eq!(
            bom_totals(&bom, metres),
            "4 parts · 23 pieces · 5.52 kg in all"
        );
        assert_eq!(mass_text(0.012, cad_core::units::Units::MM), "12 g");
    }
}
