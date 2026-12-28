//! What the PDM's views show and where: the PDM tab's page (Recent, Locked
//! by me, Waiting for my review, the release queue, Search, a project's
//! top, a bookmark, an item's page, a bill of materials), the right pane's
//! This Part and Browse, the text being typed into their fields, and the
//! commands that move between them. No GPUI.

use crate::app_state::{AppState, PageTab};
use crate::text_field::{KeyMods, TextField};
use cad_words::ui::pdm_view as words;
use pdm_protocol::{BranchId, ItemId, ItemKind, ItemSummary, ProjectId, ReleaseId, VersionId};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

/// A row picked in an item's versions graph in the PDM's tab
/// (every row picks there, since what the item shows follows
/// it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pick {
    Version(VersionId),
    /// A row of work not committed on a branch.
    Work(BranchId),
}

/// What the PDM tab shows (its sidebar's rows).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Recent,
    LockedByMe,
    Reviews,
    Queue,
    /// A project's top: its bookmarks, then the items none of them
    /// holds.
    Project {
        project: ProjectId,
    },
    /// A bookmark: the bookmarks in it, then the items it links.
    Bookmark {
        bookmark: pdm_protocol::BookmarkId,
    },
    /// Every project at once, found by words and filters, or a Smart
    /// Bookmark's search.
    Search,
    /// An assembly's version's bill of materials in the middle island; `pdm_browse::BomOpen` keeps the way back.
    Bom {
        item: ItemId,
        version: VersionId,
    },
    /// An item's page: its versions and the one selected.
    Item {
        item: ItemId,
    },
    /// A page of the sidebar's Library: the organisation's
    /// property templates, sheet templates or bend tables over the user's.
    Library {
        kind: crate::app_state::library::LibraryKind,
    },
}

impl Page {
    pub fn arg(&self) -> Value {
        match self {
            Page::Recent => serde_json::json!({ "page": "recent" }),
            Page::LockedByMe => serde_json::json!({ "page": "locked" }),
            Page::Reviews => serde_json::json!({ "page": "reviews" }),
            Page::Queue => serde_json::json!({ "page": "queue" }),
            Page::Project { project } => serde_json::json!({ "project": project }),
            Page::Bookmark { bookmark } => serde_json::json!({ "bookmark": bookmark }),
            Page::Search => serde_json::json!({ "page": "search" }),
            Page::Bom { item, version } => {
                serde_json::json!({ "page": "bom", "item": item, "version": version })
            }
            Page::Item { item } => serde_json::json!({ "item": item }),
            Page::Library { kind } => {
                serde_json::json!({ "page": "library", "kind": kind.word() })
            }
        }
    }
}

/// An item page's versions: all, or the revisions with the rest folded or
/// dimmed, or the releases alone in the order they were made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Versions {
    #[default]
    All,
    Revisions,
    Releases,
}

impl Versions {
    /// As `pdm.ui`'s `versions` and `pane_versions` take it.
    pub fn parse(s: Option<&str>) -> Versions {
        match s {
            Some("revisions") => Versions::Revisions,
            Some("releases") => Versions::Releases,
            _ => Versions::All,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Versions::All => "all",
            Versions::Revisions => "revisions",
            Versions::Releases => "releases",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Others {
    #[default]
    Folded,
    Dimmed,
}

/// The reviews page's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReviewTab {
    #[default]
    Waiting,
    Done,
    Submitted,
}

/// The right pane's tab when the PDM shares it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaneTab {
    #[default]
    ThisPart,
    Browse,
}

/// The lists' filters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filters {
    pub kind: Option<ItemKind>,
    /// "draft", "review", "prototype", "production", "obsolete".
    pub state: Option<String>,
    /// Locked by: none (anyone), "me", or "others".
    pub locked: Option<String>,
}

/// How a list shows its items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    List,
    Grid,
}

/// The item picked in the PDM tab's lists, shown in its right
/// island: beside the list, the item page's
/// versions, properties and where it is used, so the page itself is seldom
/// needed. Narrow, its parts go on tabs; wide, in two columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inspector {
    Tabs,
    Stacked,
    Columns,
}

/// Narrower than this, the right island's parts go on tabs ("if the user
/// resizes the right column to be small, then it switches").
pub const INSPECTOR_TABS_BELOW: f32 = 560.0;
/// From this wide, the versions sit beside the properties.
pub const INSPECTOR_COLUMNS_FROM: f32 = 900.0;
/// The right island is never narrower than this: the middle one gives way.
pub const INSPECTOR_MIN: f32 = 320.0;

/// How the right island lays the item out at `width` pixels.
pub fn inspector_layout(width: f32) -> Inspector {
    if width < INSPECTOR_TABS_BELOW {
        Inspector::Tabs
    } else if width < INSPECTOR_COLUMNS_FROM {
        Inspector::Stacked
    } else {
        Inspector::Columns
    }
}

/// The right island's tab when it is narrow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InspectorTab {
    #[default]
    Overview,
    Versions,
    UsedIn,
    Properties,
}

impl InspectorTab {
    pub fn parse(s: Option<&str>) -> InspectorTab {
        match s {
            Some("versions") => InspectorTab::Versions,
            Some("used_in") => InspectorTab::UsedIn,
            Some("properties") => InspectorTab::Properties,
            _ => InspectorTab::Overview,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            InspectorTab::Overview => "overview",
            InspectorTab::Versions => "versions",
            InspectorTab::UsedIn => "used_in",
            InspectorTab::Properties => "properties",
        }
    }
}

/// A text field being typed into: which, its text as edited, and where it
/// is on screen (so a press inside it does not confirm it).
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub key: String,
    pub buf: TextField,
    /// Shown as dots (a password).
    pub secret: bool,
    /// The text as it was when the field opened: a card's field left as
    /// it was sends nothing (nothing changes unless the user changed it).
    pub original: String,
}

/// The PDM's views' state.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// The PDM tab is in the tab bar.
    pub tab_open: bool,
    /// The organisation's settings tab is in the tab bar.
    pub org_open: bool,
    pub page: Page,
    /// Where each page was before (Back).
    pub back: Vec<Page>,
    /// The item selected in a list.
    pub selected: Option<ItemId>,
    /// The version selected on an item's page.
    pub version: Option<VersionId>,
    /// Or the row of work selected there, never both
    /// (`AppState::pdm_pick`).
    pub work: Option<BranchId>,
    /// Which of its releases, when picked in the Releases view (a version
    /// can be released more than once): its row is the one selected there,
    /// and its compare starts from the release before.
    pub release: Option<ReleaseId>,
    pub versions: Versions,
    pub others: Others,
    /// The item page's graph shows only this branch and those it came from: the one selected when it was asked, so picking
    /// a parent's version keeps it in view. None: every branch.
    pub branches: Option<BranchId>,
    /// Folded runs of versions opened, by the version they start at.
    pub unfolded: BTreeSet<VersionId>,
    /// The item page's early versions shown (v1 – v5 unfolded).
    pub early_shown: BTreeSet<ItemId>,
    pub filters: Filters,
    pub layout: Layout,
    pub review_tab: ReviewTab,
    /// The release whose card is selected on the reviews page.
    pub review_card: Option<ReleaseId>,
    /// The right pane's PDM section.
    pub pane: PaneTab,
    /// The project Browse lists.
    pub pane_project: Option<ProjectId>,
    /// Browse's project was picked (else it follows the open document's).
    pub pane_project_picked: bool,
    /// Browse lists `pane_project` alone, else every project the user is
    /// in (the default; `pane_scope`).
    pub pane_in_project: bool,
    /// An extension's tab shows the PDM in the right pane rather than
    /// its report.
    pub ext_pane_pdm: bool,
    /// A sketch open shows the PDM in the right pane rather than the
    /// solver's details.
    pub sketch_pane_pdm: bool,
    pub pane_selected: Option<ItemId>,
    /// The item selected in Insert from the PDM's dialog (its own, so the
    /// pane's Browse stays as it was).
    pub insert_selected: Option<ItemId>,
    /// The item selected in the start page's Browse (its own too).
    pub start_selected: Option<ItemId>,
    /// This Part's versions: all or revisions.
    pub pane_versions: Versions,
    /// This Part's graph shows only the document's branch and those it
    /// came from.
    pub pane_branches: bool,
    /// This Part's Configurations section is open; folded until asked
    /// for.
    pub pane_configurations: bool,
    /// A component or model row opened in This Assembly (its note and
    /// buttons show).
    pub pane_reference: Option<ItemId>,
    /// The text each field holds, by key, as typed so far.
    pub texts: HashMap<String, String>,
    /// The field being typed into.
    pub field: Option<Field>,
    /// Where the field is on screen (window pixels).
    pub field_boxes: Rc<RefCell<Vec<[f32; 4]>>>,
    /// The item list's projects shown open in the sidebar.
    pub open_projects: BTreeSet<ProjectId>,
    /// A dialog over the window (Commit, Release, Reject).
    pub dialog: Option<crate::pdm_dialogs::Dialog>,
    /// Why the dialog's last action was refused, said inside it: the
    /// status bar is under its scrim. Cleared by the next the PDM command
    /// that works.
    pub dialog_error: Option<cad_words::Text>,
    /// When something last tried to change the document showing, which
    /// cannot be changed here: its banner is lit for a moment, where New
    /// Branch From is.
    /// Counted, so that each try lights it again.
    pub banner_lit: Option<usize>,
    /// A popover by the lock (start a branch, someone else's lock).
    pub popover: Option<crate::pdm_dialogs::Popover>,
    /// Where a component's reference popover is on screen (window pixels),
    /// as last drawn (each frame it shows, so never stale while it is up):
    /// a press outside the list it opened closes the popover too only when
    /// it is outside this as well.
    pub popover_box: Rc<std::cell::Cell<Option<[f32; 4]>>>,
    /// A review open over its versions.
    pub review: Option<crate::pdm_release::ReviewOpen>,
    /// Two versions compared on their item's page (`pdm_compare`).
    pub compare: Option<crate::pdm_compare::Compare>,
    /// The right island's tab when it is narrow.
    pub inspector_tab: InspectorTab,
    /// How wide the middle island can be in this window, as last drawn:
    /// its edge goes no further.
    pub list_room: std::cell::Cell<f32>,
}

impl View {
    /// The text a field holds (as typed so far while it is open).
    pub fn text(&self, key: &str) -> &str {
        match &self.field {
            Some(f) if f.key == key => &f.buf.text,
            _ => self.texts.get(key).map(String::as_str).unwrap_or(""),
        }
    }

    pub fn typing(&self, key: &str) -> bool {
        self.field.as_ref().is_some_and(|f| f.key == key)
    }
}

/// An item's state as its marks say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemState {
    Draft,
    InReview,
    Prototype,
    Production,
    Obsolete,
}

impl ItemState {
    pub fn word(self) -> &'static str {
        match self {
            ItemState::Draft => words::DRAFT.text(),
            ItemState::InReview => words::IN_REVIEW.text(),
            ItemState::Prototype => words::PROTOTYPE.text(),
            ItemState::Production => words::PRODUCTION.text(),
            ItemState::Obsolete => words::OBSOLETE.text(),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ItemState::Draft => "draft",
            ItemState::InReview => "review",
            ItemState::Prototype => "prototype",
            ItemState::Production => "production",
            ItemState::Obsolete => "obsolete",
        }
    }
}

/// What an item's list row says of it: in review, else its newest
/// version's state (Draft until it is released, then its revision's).
pub fn item_state(s: &ItemSummary, in_review: bool) -> ItemState {
    if in_review || s.in_review {
        return ItemState::InReview;
    }
    match &s.revision {
        Some(r) if r.version == s.latest => level_state(r),
        // released, and worked on since: Draft (its revision shows beside)
        Some(_) | None => ItemState::Draft,
    }
}

/// A revision's state: its level, or Obsolete.
pub fn level_state(r: &pdm_protocol::Revision) -> ItemState {
    if r.obsolete {
        ItemState::Obsolete
    } else {
        match r.level {
            pdm_protocol::Level::Production => ItemState::Production,
            pdm_protocol::Level::Prototype => ItemState::Prototype,
        }
    }
}

/// Whether `s` passes the list's filters and search.
pub fn shown(
    s: &ItemSummary,
    state: ItemState,
    f: &Filters,
    q: &str,
    me: Option<pdm_protocol::UserId>,
) -> bool {
    passes(s, state, f, me) && words_find(s, q)
}

/// Whether `s` passes the list's filters.
pub fn passes(
    s: &ItemSummary,
    state: ItemState,
    f: &Filters,
    me: Option<pdm_protocol::UserId>,
) -> bool {
    if f.kind.is_some_and(|k| k != s.kind) {
        return false;
    }
    if f.state.as_deref().is_some_and(|st| st != state.key()) {
        return false;
    }
    match f.locked.as_deref() {
        Some("me") => s.locks.iter().any(|l| Some(l.user.id) == me),
        Some("others") => s.locks.iter().any(|l| Some(l.user.id) != me),
        _ => true,
    }
}

/// Whether every word of `q` is in `s`'s title or part number (none: it
/// is).
pub fn words_find(s: &ItemSummary, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    q.split_whitespace().all(|w| {
        s.title.to_lowercase().contains(w)
            || s.part_number
                .as_deref()
                .is_some_and(|p| p.to_lowercase().contains(w))
    })
}

impl Filters {
    /// Whether any is on.
    pub fn any(&self) -> bool {
        *self != Filters::default()
    }

    pub fn kind_word(&self) -> &'static str {
        match self.kind {
            None => words::ANY.text(),
            Some(ItemKind::Part) => words::PARTS.text(),
            Some(ItemKind::Assembly) => words::ASSEMBLIES.text(),
            Some(ItemKind::Drawing) => words::DRAWINGS.text(),
        }
    }

    pub fn state_word(&self) -> &'static str {
        match self.state.as_deref() {
            Some("draft") => words::DRAFT.text(),
            Some("review") => words::IN_REVIEW.text(),
            Some("prototype") => words::PROTOTYPE.text(),
            Some("production") => words::PRODUCTION.text(),
            Some("obsolete") => words::OBSOLETE.text(),
            _ => words::ANY.text(),
        }
    }

    pub fn locked_word(&self) -> &'static str {
        match self.locked.as_deref() {
            Some("me") => words::ME.text(),
            Some("others") => words::SOMEONE_ELSE.text(),
            _ => words::ANYONE.text(),
        }
    }

    /// The ones on, as a list's filter button's tooltip says them.
    pub fn said(&self) -> String {
        let mut on = Vec::new();
        if self.kind.is_some() {
            on.push(words::kind_kind_word(&self.kind_word()).to_string());
        }
        if self.state.is_some() {
            on.push(words::state_state_word(&self.state_word()).to_string());
        }
        if self.locked.is_some() {
            on.push(words::locked_by_locked_word(&self.locked_word()).to_string());
        }
        on.join(cad_words::app::LIST_SEPARATOR.text())
    }
}

impl AppState {
    /// Shows the PDM tab, at `page` when given.
    pub(crate) fn pdm_show_tab(&mut self, page: Option<Page>) {
        let v = &mut self.pdm.view;
        v.tab_open = true;
        if let Some(p) = page
            && p != v.page
        {
            // shown from anywhere (Find, a link, an item revealed): the
            // sidebar opens to it (`Browse::reveal`)
            let reveal = match p {
                Page::Bookmark { bookmark } => Some(bookmark),
                _ => None,
            };
            let old = std::mem::replace(&mut v.page, p);
            v.back.push(old);
            v.selected = None;
            v.version = None;
            v.work = None;
            self.pdm.browse.reveal = reveal;
        }
        self.start_page = true;
        self.page_tab = PageTab::Pdm;
        // signed out: what answers at the address, which its card says
        // beside the ways in
        if matches!(self.pdm.link, crate::pdm_state::Link::SignedOut)
            && matches!(self.pdm.check, crate::pdm_state::Check::None)
        {
            let _ = self.pdm_check_server();
        }
        self.pdm_page_needs();
        self.pdm_item_default();
    }

    /// An item's page opens on a version, never on an empty right side: its newest release not made obsolete, else its
    /// newest version. Picked as a click on its row picks it, so a release's
    /// changes are read as a click reads them. Only while nothing is picked,
    /// so a pick (a click, or `pdm.open_item`'s version) stays.
    pub(crate) fn pdm_item_default(&mut self) {
        let Page::Item { item } = self.pdm.view.page else {
            return;
        };
        if self.pdm_picked(item).is_some() {
            return;
        }
        let Some(d) = self.pdm.details.get(&item) else {
            return;
        };
        let released = crate::pdm_releases::releases(&d.versions)
            .into_iter()
            .find(|r| !r.revision.obsolete)
            .map(|r| (r.version.id, Some(r.revision.release)));
        let newest = || {
            self.pdm
                .summary(item)
                .map(|s| s.latest)
                .filter(|v| d.version(*v).is_some())
                .or_else(|| d.versions.iter().max_by_key(|v| v.created_at).map(|v| v.id))
                .map(|v| (v, None))
        };
        let Some((version, release)) = released.or_else(newest) else {
            return;
        };
        let mut args = serde_json::json!({ "what": "version", "version": version });
        if let Some(r) = release {
            args["release"] = serde_json::json!(r);
        }
        let _ = self.pdm_ui(&args);
    }

    /// What the page shows, asked for when it is not loaded.
    fn pdm_page_needs(&mut self) {
        if !self.pdm.browse.loaded {
            self.pdm_load_bookmarks();
        }
        match self.pdm.view.page.clone() {
            Page::Project { project } => {
                if !self.pdm.lists.contains_key(&project) {
                    self.pdm_load_items(project);
                }
                self.pdm.view.open_projects.insert(project);
            }
            // a bookmark links items of any project: theirs read by id
            Page::Bookmark { .. } => self.pdm_bookmark_needs(),
            Page::Bom { .. } => self.pdm_bom_needs(),
            Page::Search => self.pdm_search_run(false),
            Page::Item { item } => {
                if !self.pdm.details.contains_key(&item) {
                    self.pdm_load_item(item);
                }
            }
            // its items read by id, of any project
            Page::Recent => {
                let recent = self.settings.pdm.recent.clone();
                self.pdm_load_summaries(recent);
            }
            Page::LockedByMe => {
                if self.pdm.browse.mine.is_none() {
                    self.pdm_load_mine();
                }
            }
            Page::Reviews => {
                if !self.pdm.reviews.loaded {
                    self.pdm_load_reviews();
                }
            }
            Page::Queue | Page::Library { .. } => {}
        }
    }

    /// The projects came: the lists that wait for one get theirs.
    pub(crate) fn pdm_projects_loaded(&mut self, first: Option<ProjectId>) {
        // one no longer the user's (another organisation's server, a
        // membership gone) is never what an Add offers
        if let Some(p) = self.pdm.view.pane_project
            && !self.pdm.projects.iter().any(|q| q.id == p)
        {
            self.pdm.view.pane_project = None;
        }
        if self.pdm.view.pane_project.is_none() {
            self.pdm.view.pane_project = first;
            self.pdm_pane_searches();
        }
        if let Some(p) = self.pdm.view.pane_project
            && !self.pdm.lists.contains_key(&p)
        {
            self.pdm_load_items(p);
        }
        if self.pdm.view.tab_open {
            self.pdm_page_needs();
        }
    }

    pub(crate) fn pdm_item_loaded(&mut self, item: ItemId) {
        // what Recent's pills say of it is as it is now
        self.pdm_opened_read(item);
        // a review waiting on its item's history for the revision before
        self.pdm_review_changes();
        // its branch locked here and open with no working copy: made again
        let open: Vec<_> = self
            .pdm
            .docs
            .links
            .iter()
            .filter(|(_, l)| l.item == item)
            .map(|(d, _)| *d)
            .collect();
        for d in open {
            self.pdm_reclaim(d);
        }
        self.pdm_show_released(item);
        // its page shown with nothing picked: what it opens on
        self.pdm_item_default();
    }

    /// The page named in `args`: `{"page": "recent" | "locked" | "reviews"
    /// | "queue" | "search"}`, `{"page": "library", "kind": "property" |
    /// "sheet" | "bend"}`, `{"project": id}`, `{"bookmark": id}`,
    /// `{"item": id}`.
    fn page_of(&self, args: &Value) -> Option<Page> {
        if args.get("page").and_then(Value::as_str) == Some("search") {
            return Some(Page::Search);
        }
        if let Some(b) = self.pdm_bookmark_arg(args, "bookmark") {
            return Some(Page::Bookmark { bookmark: b });
        }
        let id = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
        };
        // scripts may name them: an item by its title, a project by name
        let named = |k: &str| args.get(k).and_then(Value::as_str);
        if let Some(i) = id("item").map(ItemId).or_else(|| {
            let t = named("item")?;
            self.pdm
                .lists
                .known()
                .find(|s| s.title.eq_ignore_ascii_case(t))
                .map(|s| s.id)
        }) {
            return Some(Page::Item { item: i });
        }
        if let Some(p) = id("project").or_else(|| {
            let n = named("project")?;
            self.pdm
                .projects
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(n))
                .map(|p| p.id.0)
        }) {
            return Some(Page::Project {
                project: ProjectId(p),
            });
        }
        Some(match args.get("page").and_then(Value::as_str)? {
            "recent" => Page::Recent,
            "locked" => Page::LockedByMe,
            "reviews" => Page::Reviews,
            "queue" => Page::Queue,
            "library" => Page::Library {
                kind: args
                    .get("kind")
                    .and_then(Value::as_str)
                    .and_then(crate::app_state::library::LibraryKind::parse)
                    .unwrap_or_default(),
            },
            _ => return None,
        })
    }

    /// The views' commands: showing pages, picking, the pane, typing.
    pub(crate) fn pdm_view_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            // ⌘⇧O: the PDM tab's Search, the palette's words searched
            // there across every project
            "pdm.find" => {
                // a server of another version: the tab, its card saying so
                if matches!(self.pdm.link, crate::pdm_state::Link::Mismatch { .. }) {
                    self.pdm_show_tab(None);
                    return Some(Ok(()));
                }
                let page = self.page_of(args);
                if page.is_some() && page != Some(Page::Search) {
                    self.pdm_show_tab(page);
                    return Some(Ok(()));
                }
                let mut a = serde_json::json!({});
                if let Some(q) = args.get("q").and_then(Value::as_str) {
                    a["q"] = Value::String(q.to_owned());
                }
                let words = a.get("q").is_some();
                let r = self.run_result("pdm.search", a);
                if r.is_ok() {
                    self.pdm_focus(crate::pdm_browse::FIND);
                    // the last search's words, for the next to type over
                    if !words && let Some(f) = self.pdm.view.field.as_mut() {
                        f.buf.select_all();
                    }
                }
                r
            }
            "pdm.show" => {
                let page = self.page_of(args);
                self.pdm_show_tab(page);
                Ok(())
            }
            "pdm.open_item" => {
                let Some(page) = self
                    .page_of(args)
                    .or_else(|| self.pdm_active_link().map(|l| Page::Item { item: l.item }))
                else {
                    return Some(Err(words::WHICH_ITEM.into()));
                };
                self.pdm_show_tab(Some(page));
                if let Some(v) = args
                    .get("version")
                    .and_then(Value::as_str)
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                {
                    self.pdm.view.version = Some(VersionId(v));
                    self.pdm.view.work = None;
                    // not the release the page opened on
                    self.pdm.view.release = None;
                }
                Ok(())
            }
            "pdm.reviews" => {
                self.pdm_show_tab(Some(Page::Reviews));
                Ok(())
            }
            "pdm.queue" => {
                self.pdm_show_tab(Some(Page::Queue));
                Ok(())
            }
            "pdm.ui" => self.pdm_ui(args),
            "pdm.edit" => self.pdm_edit(args),
            "pdm.dialog" => self.pdm_dialog_command(args),
            "pdm.dismiss" => {
                self.pdm_dismiss();
                Ok(())
            }
            _ => return None,
        };
        Some(r)
    }

    /// Small view changes: a tab, a filter, a selection. `{"what": …}`.
    fn pdm_ui(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
        let uid = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
        };
        // Browse opens on the open document's project (until one is picked)
        let active_project = self
            .pdm_active_link()
            .and_then(|l| self.pdm.summary(l.item))
            .map(|s| s.project);
        if let Some(w) = s("what")
            && let Some(r) = self.pdm_browse_ui(&w, args)
        {
            return r;
        }
        match s("what").as_deref() {
            Some("reference") => return self.pdm_open_reference(args),
            Some(w @ ("admin_page" | "admin_tab" | "admin_kind" | "admin_devices")) => {
                return self.pdm_admin_ui(w, args);
            }
            Some("add_member") => return self.admin_add_member(args),
            Some(w) if w.starts_with("compare_") => return self.pdm_compare_ui(w, args),
            // a row of the graph picked: a version (a release of it in the
            // Releases view), or a row of work
            Some("version") => {
                let work = uid("work").map(BranchId);
                self.pdm.view.work = work;
                self.pdm.view.version = uid("version").map(VersionId).filter(|_| work.is_none());
                self.pdm.view.release = uid("release").map(ReleaseId).filter(|_| work.is_none());
                // a release picked: what changed since the one before is read
                if let Some(r) = self.pdm.view.release {
                    self.pdm_read_release(r);
                }
                // the newer side of a compare follows the selection
                self.pdm_compare_read();
                return Ok(());
            }
            // a release's row clicked where the graph selects nothing (This
            // Part): what changed since the release before is read, to say
            // under it
            Some("read_release") => {
                if let Some(r) = uid("release").map(ReleaseId) {
                    self.pdm_read_release(r);
                }
                return Ok(());
            }
            // an item picked in a list: the right island shows it, from
            // its newest version
            Some("select") => {
                // by id, or (scripts) by title
                let item = self.pdm_item_arg(args);
                let v = &mut self.pdm.view;
                if item != v.selected {
                    v.version = None;
                    v.work = None;
                    v.release = None;
                }
                v.selected = item;
                if let Some(i) = item
                    && !self.pdm.details.contains_key(&i)
                {
                    self.pdm_load_item(i);
                }
                return Ok(());
            }
            // an item shown where it is, it picked (a row of Where Used or
            // Contains): in the page shown when that lists it, else the
            // first of its project's bookmarks holding it, else its
            // project's top
            Some("reveal") => {
                let item = self
                    .pdm_item_arg(args)
                    .ok_or(cad_words::Text::from(words::WHICH_ITEM))?;
                let project = match self.pdm.summary(item) {
                    Some(sm) => sm.project,
                    None => uid("project")
                        .map(ProjectId)
                        .ok_or(cad_words::Text::from(words::WHICH_ITEM))?,
                };
                let bms = &self.pdm.browse.bookmarks;
                let listed_here = match &self.pdm.view.page {
                    Page::Bookmark { bookmark } => bms
                        .iter()
                        .any(|b| b.id == *bookmark && b.items.contains(&item)),
                    Page::Search => self
                        .pdm
                        .browse
                        .found
                        .as_ref()
                        .is_some_and(|f| f.items.iter().any(|s| s.id == item)),
                    _ => false,
                };
                if !listed_here {
                    let page = crate::pdm_browse::marks_of(bms, item)
                        .into_iter()
                        .find(|b| b.project == project)
                        .map(|b| Page::Bookmark { bookmark: b.id })
                        .unwrap_or(Page::Project { project });
                    self.pdm_show_tab(Some(page));
                }
                return self.pdm_ui(&serde_json::json!({ "what": "select", "item": item }));
            }
            // the item page's graph: every branch, or the one named (else
            // the selected version's, else the latest's) and where it came
            // from
            Some("branches") => {
                self.pdm.view.branches = match s("value").as_deref() {
                    Some("current") => Some(self.pdm_current_branch(args)?),
                    _ => None,
                };
                return Ok(());
            }
            _ => {}
        }
        let v = &mut self.pdm.view;
        match s("what").as_deref().unwrap_or_default() {
            "inspector_tab" => v.inspector_tab = InspectorTab::parse(s("value").as_deref()),
            "back" => {
                if let Some(p) = v.back.pop() {
                    v.page = p;
                    v.selected = None;
                    v.version = None;
                    v.work = None;
                }
            }
            "versions" => v.versions = Versions::parse(s("value").as_deref()),
            "others" => {
                v.others = if s("value").as_deref() == Some("dimmed") {
                    Others::Dimmed
                } else {
                    Others::Folded
                }
            }
            "unfold" => {
                if let Some(id) = uid("version").map(VersionId)
                    && !v.unfolded.remove(&id)
                {
                    v.unfolded.insert(id);
                }
            }
            "early" => {
                if let Some(i) = uid("item").map(ItemId)
                    && !v.early_shown.remove(&i)
                {
                    v.early_shown.insert(i);
                }
            }
            // every project's list is filtered by the server: asked again
            "kind" => {
                v.filters.kind = s("value").and_then(|k| ItemKind::parse(&k));
                self.pdm_pane_searches();
            }
            "state" => {
                v.filters.state = s("value").filter(|x| !x.is_empty());
                self.pdm_pane_searches();
            }
            "locked" => {
                v.filters.locked = s("value").filter(|x| !x.is_empty());
                self.pdm_pane_searches();
            }
            "layout" => {
                v.layout = if s("value").as_deref() == Some("grid") {
                    Layout::Grid
                } else {
                    Layout::List
                }
            }
            "review_tab" => {
                v.review_tab = match s("value").as_deref() {
                    Some("done") => ReviewTab::Done,
                    Some("submitted") => ReviewTab::Submitted,
                    _ => ReviewTab::Waiting,
                }
            }
            "review" => v.review_card = uid("release").map(ReleaseId),
            "pane" => {
                v.pane = if s("value").as_deref() == Some("browse") {
                    PaneTab::Browse
                } else {
                    PaneTab::ThisPart
                };
                if v.pane == PaneTab::Browse && !v.pane_project_picked && active_project.is_some() {
                    v.pane_project = active_project;
                }
                if v.pane == PaneTab::Browse
                    && let Some(p) = v.pane_project
                    && !self.pdm.lists.contains_key(&p)
                {
                    self.pdm_load_items(p);
                }
                self.pdm_pane_searches();
            }
            "pane_project" => {
                v.pane_project = uid("project").map(ProjectId);
                v.pane_project_picked = true;
                v.pane_in_project = true;
                v.pane_selected = None;
                v.start_selected = None;
                if let Some(p) = v.pane_project
                    && !self.pdm.lists.contains_key(&p)
                {
                    self.pdm_load_items(p);
                }
                self.pdm_pane_searches();
            }
            "pane_all" => {
                v.pane_in_project = false;
                v.pane_selected = None;
                v.start_selected = None;
                self.pdm_pane_searches();
            }
            "clear_filters" => {
                v.filters = Filters::default();
                self.pdm_pane_searches();
            }
            "pane_select" => v.pane_selected = uid("item").map(ItemId),
            "insert_select" => v.insert_selected = uid("item").map(ItemId),
            "start_select" => v.start_selected = uid("item").map(ItemId),
            // the start page's search: a row of its list
            // opened, all of the PDM searched, its words cleared
            "start_open" => {
                if let Some(item) = uid("item").map(ItemId) {
                    self.start_search_open(item);
                }
            }
            "start_find" => self.start_search_all(),
            "start_clear" => self.start_search_clear(),

            "pane_branches" => v.pane_branches = s("value").as_deref() == Some("current"),
            "pane_configurations" => v.pane_configurations = !v.pane_configurations,
            "pane_versions" => v.pane_versions = Versions::parse(s("value").as_deref()),
            "pane_reference" => {
                let id = uid("item").map(ItemId);
                v.pane_reference = if v.pane_reference == id { None } else { id };
            }
            "ext_pane" => v.ext_pane_pdm = s("value").as_deref() == Some("pdm"),
            "sketch_pane" => v.sketch_pane_pdm = s("value").as_deref() == Some("pdm"),
            "toggle_project" => {
                if let Some(p) = uid("project").map(ProjectId)
                    && !v.open_projects.remove(&p)
                {
                    v.open_projects.insert(p);
                }
            }
            "menu" => {
                let at = args
                    .get("at")
                    .and_then(serde_json::Value::as_array)
                    .map(|a| {
                        let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                        (n(0), n(1))
                    })
                    .unwrap_or((0.0, 0.0));
                let entries = self.pdm_menu(s("which").as_deref().unwrap_or_default(), args);
                if !entries.is_empty() {
                    self.menu = Some(crate::menus::OpenMenu::new(at, entries));
                }
            }
            other => return Err(words::pdm_ui_no_other(&other)),
        }
        // back on an item's page: what it opens on
        if s("what").as_deref() == Some("back") {
            self.pdm_item_default();
        }
        Ok(())
    }

    /// A component's reference popover, by its mark; the same mark again
    /// closes it.
    fn pdm_open_reference(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let doc = args
            .get("doc")
            .and_then(Value::as_u64)
            .map(|n| cad_core::ids::DocId(n as _))
            .or_else(|| self.active().map(|d| d.id));
        let item = self.pdm_item_arg(args);
        let components: Vec<cad_core::ids::ObjectName> = args
            .get("components")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(cad_core::ids::ObjectName::from)
                    .collect()
            })
            .unwrap_or_default();
        let at = args
            .get("at")
            .and_then(Value::as_array)
            .map(|a| {
                let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                (n(0), n(1))
            })
            .unwrap_or((self.settings.left_pane, 120.0));
        let (Some(doc), Some(item)) = (doc, item) else {
            return Err(words::WHICH_COMPONENT.into());
        };
        let v = &mut self.pdm.view;
        let same = matches!(
            &v.popover,
            Some(crate::pdm_dialogs::Popover::Reference { doc: d, components: c, .. })
                if *d == doc && *c == components
        );
        v.popover = (!same).then_some(crate::pdm_dialogs::Popover::Reference {
            doc,
            item,
            components,
            at,
        });
        if !same && !self.pdm.details.contains_key(&item) {
            self.pdm_load_item(item);
        }
        Ok(())
    }

    /// A drop-down's choices, each a command (`pdm.ui` `menu`).
    fn pdm_menu(&self, which: &str, args: &Value) -> Vec<crate::menus::MenuEntry> {
        use crate::menus::{MenuEntry, MenuItem};
        let item = |label: String, icon: &'static str, id: &'static str, a: Value, on: bool| {
            let mut m = MenuItem::new(label, icon, id, a).checked(on);
            m.key_for = None;
            MenuEntry::Item(m)
        };
        match which {
            "opened" => self.pdm_opened_menu(args),
            "cache_limit" => [10u32, 25, 50, 100, 200, 500]
                .into_iter()
                .map(|gb| {
                    item(
                        format!("{gb} GB"),
                        "cache",
                        "settings.set",
                        serde_json::json!({ "key": "pdm.cache_limit", "value": gb }),
                        self.settings.pdm.cache_limit_gb == gb,
                    )
                })
                .collect(),
            // where Browse looks: every project, or one
            "pane_project" => {
                let v = &self.pdm.view;
                let mut out = vec![
                    item(
                        words::ALL_PROJECTS.text().into(),
                        "layers",
                        "pdm.ui",
                        serde_json::json!({ "what": "pane_all" }),
                        !v.pane_in_project,
                    ),
                    MenuEntry::Separator,
                ];
                out.extend(self.pdm.projects.iter().map(|p| {
                    item(
                        p.name.clone(),
                        "folder",
                        "pdm.ui",
                        serde_json::json!({ "what": "pane_project", "project": p.id }),
                        v.pane_in_project && v.pane_project == Some(p.id),
                    )
                }));
                out
            }
            // the project a new item is added to
            "add_project" => self
                .pdm
                .projects
                .iter()
                .map(|p| {
                    let on = matches!(
                        &self.pdm.view.dialog,
                        Some(crate::pdm_dialogs::Dialog::Commit(c)) if c.add == Some(p.id)
                    );
                    item(
                        p.name.clone(),
                        "folder",
                        "pdm.dialog",
                        serde_json::json!({ "what": "project", "project": p.id }),
                        on,
                    )
                })
                .collect(),
            // the project of a row of the Add's tree: its
            // own, or its assembly's again
            "tree_project" => {
                let Some(t) = self.pdm.tree.as_ref() else {
                    return Vec::new();
                };
                let i = args.get("item").and_then(Value::as_u64).unwrap_or(0) as usize;
                if i >= t.items.len() {
                    return Vec::new();
                }
                let now = t.project_of(i);
                self.pdm
                    .projects
                    .iter()
                    .map(|p| {
                        item(
                            p.name.clone(),
                            "folder",
                            "pdm.dialog",
                            serde_json::json!({ "what": "project", "item": i, "project": p.id }),
                            p.id == now,
                        )
                    })
                    .collect()
            }
            // the two versions compared: every version, newest first
            "compare_from" | "compare_to" => {
                let Some((of, from, to)) = self.pdm_compared() else {
                    return Vec::new();
                };
                let Some(d) = self.pdm.details.get(&of) else {
                    return Vec::new();
                };
                let mut vs: Vec<&pdm_protocol::Version> = d.versions.iter().collect();
                vs.sort_by_key(|v| std::cmp::Reverse(v.number));
                vs.into_iter()
                    .map(|v| {
                        let (what, on) = if which == "compare_from" {
                            ("compare_from", v.id == from)
                        } else {
                            ("version", v.id == to)
                        };
                        item(
                            crate::pdm_compare::version_name(v),
                            "history",
                            "pdm.ui",
                            serde_json::json!({ "what": what, "version": v.id }),
                            on,
                        )
                    })
                    .collect()
            }
            // a row of the versions graph: its branch
            "branch" => {
                let Ok((of, branch)) = self.pdm_branch_arg(args) else {
                    return Vec::new();
                };
                let Some(d) = self.pdm.details.get(&of) else {
                    return Vec::new();
                };
                let Some(it) = d.item.as_ref() else {
                    return Vec::new();
                };
                let name = it
                    .branches
                    .iter()
                    .find(|b| b.id == branch)
                    .map_or(words::BRANCH.text(), |b| b.name.as_str());
                let mut del = MenuItem::new(
                    words::delete_name(&name).to_string(),
                    "trash",
                    "pdm.delete_branch",
                    serde_json::json!({ "item": of, "branch": branch }),
                );
                del.key_for = None;
                del.danger = true;
                // anyone's opens: locked by someone else, its last commit to
                // look at
                let mut open = MenuItem::new(
                    words::open_name(&name).to_string(),
                    "open",
                    "pdm.open_branch_head",
                    serde_json::json!({ "item": of, "line": { "branch": branch } }),
                );
                open.key_for = None;
                let mut open = vec![MenuEntry::Item(open)];
                // into any of the item's others
                open.extend(self.merge_row(of, branch));
                open.push(MenuEntry::Separator);
                let delete = match crate::pdm_graph::deletable(
                    &d.versions,
                    &it.branches,
                    branch,
                    self.pdm.me_id(),
                ) {
                    Ok(_) => vec![MenuEntry::Item(del)],
                    // why not, beneath it
                    Err(why) => {
                        del.enabled = false;
                        let mut reason =
                            MenuItem::submenu(why.render().into_owned(), "info", Vec::new());
                        reason.icon = None;
                        vec![MenuEntry::Item(del), MenuEntry::Item(reason)]
                    }
                };
                open.into_iter().chain(delete).collect()
            }
            // an item row's right-click, and a bookmark's, and a search
            // filter's ticks
            "item" | "bookmark" | "facet" | "bom_versions" | "save_project" => {
                self.pdm_browse_menu(which, args)
            }
            // Browse's one filter button: every filter the project page has,
            // since they are the same ones
            "pane_filters" => {
                let f = &self.pdm.view.filters;
                let mut out = vec![
                    MenuItem::submenu(
                        words::kind_kind_word(&f.kind_word()).to_string(),
                        "layers",
                        self.pdm_menu("kind", args),
                    )
                    .into(),
                ];
                out.push(
                    MenuItem::submenu(
                        words::state_state_word(&f.state_word()).to_string(),
                        "seal",
                        self.pdm_menu("state", args),
                    )
                    .into(),
                );
                out.push(
                    MenuItem::submenu(
                        words::locked_by_locked_word(&f.locked_word()).to_string(),
                        "lock",
                        self.pdm_menu("locked", args),
                    )
                    .into(),
                );
                out.push(MenuEntry::Separator);
                let mut clear = MenuItem::new(
                    words::CLEAR_FILTERS.text(),
                    "x",
                    "pdm.ui",
                    serde_json::json!({ "what": "clear_filters" }),
                );
                clear.key_for = None;
                clear.enabled = f.any();
                out.push(clear.into());
                out
            }
            "kind" => {
                let now = self.pdm.view.filters.kind;
                [
                    (None, words::ANY.text()),
                    (Some(ItemKind::Part), words::PARTS.text()),
                    (Some(ItemKind::Assembly), words::ASSEMBLIES.text()),
                    (Some(ItemKind::Drawing), words::DRAWINGS.text()),
                ]
                .into_iter()
                .map(|(k, label)| {
                    item(
                        label.into(),
                        k.map(crate::pdm_marks::kind_icon).unwrap_or("layers"),
                        "pdm.ui",
                        serde_json::json!({ "what": "kind", "value": k.map(ItemKind::as_str) }),
                        now == k,
                    )
                })
                .collect()
            }
            "state" => {
                let now = self.pdm.view.filters.state.clone();
                [
                    (None, words::ANY.text()),
                    (Some("draft"), words::DRAFT.text()),
                    (Some("review"), words::IN_REVIEW.text()),
                    (Some("prototype"), words::PROTOTYPE.text()),
                    (Some("production"), words::PRODUCTION.text()),
                    (Some("obsolete"), words::OBSOLETE.text()),
                ]
                .into_iter()
                .map(|(k, label)| {
                    item(
                        label.into(),
                        "seal",
                        "pdm.ui",
                        serde_json::json!({ "what": "state", "value": k }),
                        now.as_deref() == k,
                    )
                })
                .collect()
            }
            "locked" => {
                let now = self.pdm.view.filters.locked.clone();
                [
                    (None, words::ANYONE.text()),
                    (Some("me"), words::ME.text()),
                    (Some("others"), words::SOMEONE_ELSE.text()),
                ]
                .into_iter()
                .map(|(k, label)| {
                    item(
                        label.into(),
                        "lock",
                        "pdm.ui",
                        serde_json::json!({ "what": "locked", "value": k }),
                        now.as_deref() == k,
                    )
                })
                .collect()
            }
            // the organisation's tab
            "admin_role" | "admin_member_role" | "admin_add_role" => {
                let user = args.get("user").cloned().unwrap_or(Value::Null);
                let project = args.get("project").cloned();
                let now = args
                    .get("now")
                    .and_then(Value::as_str)
                    .and_then(pdm_protocol::Role::parse);
                let roles = [
                    (pdm_protocol::Role::Viewer, words::VIEWER.text(), "eye"),
                    (pdm_protocol::Role::Editor, words::EDITOR.text(), "edit"),
                    (pdm_protocol::Role::Approver, words::APPROVER.text(), "seal"),
                    (pdm_protocol::Role::Admin, words::ADMIN.text(), "shield"),
                ];
                let mut out: Vec<MenuEntry> = roles
                    .into_iter()
                    .filter(|(r, _, _)| {
                        which == "admin_role"
                            || *r != pdm_protocol::Role::Admin
                            || project.is_some()
                    })
                    .map(|(r, label, icon)| {
                        let (id, a) = match which {
                            "admin_add_role" => (
                                "pdm.dialog",
                                serde_json::json!({ "what": "role", "value": r.as_str() }),
                            ),
                            _ => {
                                let mut a = serde_json::json!({ "user": user, "role": r.as_str() });
                                if let Some(p) = &project {
                                    a["project"] = p.clone();
                                }
                                ("pdm.set_role", a)
                            }
                        };
                        item(label.into(), icon, id, a, now == Some(r))
                    })
                    .collect();
                if which == "admin_member_role"
                    && let Some(p) = &project
                {
                    let name = self
                        .pdm
                        .projects
                        .iter()
                        .find(|x| serde_json::json!(x.id) == *p)
                        .map(|x| x.name.clone())
                        .unwrap_or_else(|| words::THE_PROJECT.text().into());
                    out.push(MenuEntry::Separator);
                    out.push(item(
                        words::remove_from_name(&name).to_string(),
                        "x",
                        "pdm.set_role",
                        serde_json::json!({ "user": user, "project": p, "member": false }),
                        false,
                    ));
                }
                out
            }
            "admin_projects" => {
                let Some(m) = args
                    .get("user")
                    .and_then(Value::as_str)
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                    .and_then(|u| {
                        self.pdm
                            .admin
                            .members
                            .iter()
                            .flatten()
                            .find(|m| m.user.id.0 == u)
                    })
                else {
                    return vec![];
                };
                self.pdm
                    .projects
                    .iter()
                    .map(|p| {
                        let on = m.projects.iter().any(|x| x.project == p.id);
                        item(
                            p.name.clone(),
                            "folder",
                            "pdm.set_role",
                            serde_json::json!({ "user": m.user.id, "project": p.id, "member": !on }),
                            on,
                        )
                    })
                    .collect()
            }
            "admin_add_user" => {
                let project = args
                    .get("project")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let inside: Vec<pdm_protocol::UserId> = uuid::Uuid::parse_str(project)
                    .ok()
                    .and_then(|p| self.pdm.admin.project_members.get(&ProjectId(p)))
                    .map(|m| m.iter().map(|x| x.user.id).collect())
                    .unwrap_or_default();
                self.pdm
                    .admin
                    .members
                    .iter()
                    .flatten()
                    .filter(|m| !inside.contains(&m.user.id))
                    .map(|m| {
                        item(
                            m.user.name.clone(),
                            "user",
                            "pdm.dialog",
                            serde_json::json!({ "what": "user", "user": m.user.id }),
                            false,
                        )
                    })
                    .collect()
            }
            // who approves a level's releases: the roles from Approver up,
            // or Admin alone
            "admin_approved_by" => {
                let level = args.get("level").cloned().unwrap_or(Value::Null);
                let now = args.get("now").and_then(Value::as_str);
                [
                    ("approver", words::APPROVERS.text(), "seal"),
                    ("admin", words::ADMINS_ONLY.text(), "shield"),
                ]
                .into_iter()
                .map(|(role, label, icon)| {
                    item(
                        label.into(),
                        icon,
                        "pdm.set_level",
                        serde_json::json!({ "level": level, "what": "by", "value": role }),
                        now == Some(role),
                    )
                })
                .collect()
            }
            "admin_approvers" => {
                let level = args.get("level").cloned().unwrap_or(Value::Null);
                (1..=5)
                    .map(|n| {
                        item(
                            n.to_string(),
                            "user",
                            "pdm.set_level",
                            serde_json::json!({ "level": level, "what": "approvers", "value": n }),
                            args.get("now").and_then(Value::as_u64) == Some(n),
                        )
                    })
                    .collect()
            }
            "admin_raise" => {
                let level = args.get("level").cloned().unwrap_or(Value::Null);
                [
                    ("major", words::MAJOR.text()),
                    ("minor", words::MINOR.text()),
                    ("patch", words::PATCH.text()),
                ]
                .into_iter()
                .map(|(k, label)| {
                    item(
                        label.into(),
                        "seal",
                        "pdm.set_level",
                        serde_json::json!({ "level": level, "what": "raise", "value": k }),
                        args.get("now").and_then(Value::as_str) == Some(k),
                    )
                })
                .collect()
            }
            // a drawing's model: which version of its part it shows
            "drawing_model" => {
                let Some(model) = args
                    .get("model")
                    .and_then(Value::as_u64)
                    .map(|m| cad_drawing::model::ModelId(m as u32))
                else {
                    return vec![];
                };
                let Some(r) = self.pdm_model_ref(model) else {
                    return vec![];
                };
                let item_id = r.link.item;
                let d = self.pdm.details.get(&item_id);
                let words = |v: pdm_protocol::VersionId| {
                    let v = d.and_then(|d| d.version(v));
                    let rev = v
                        .and_then(|v| v.revisions.iter().max_by_key(|x| x.at))
                        .map(|x| format!("{} · ", x.label))
                        .unwrap_or_default();
                    v.map(|v| format!("{rev}v{}", v.number)).unwrap_or_default()
                };
                let base = serde_json::json!({ "model": model.0, "item": item_id });
                let with = |extra: serde_json::Value| {
                    let mut a = base.clone();
                    if let (Some(m), Value::Object(e)) = (a.as_object_mut(), extra) {
                        m.extend(e);
                    }
                    a
                };
                let work = self.pdm_work_of(item_id);
                let on_work = |b: pdm_protocol::BranchId| {
                    r.link.editing && r.link.line == crate::pdm_docs::Line::Branch(b)
                };
                let branch_name = |b: pdm_protocol::BranchId| {
                    d.and_then(|d| d.item.as_ref())
                        .and_then(|i| i.branches.iter().find(|x| x.id == b))
                        .map(|x| x.name.clone())
                        .unwrap_or_else(|| words::ITS_BRANCH.text().into())
                };
                let mut out = vec![item(
                    match (r.follows(), work.iter().find(|w| on_work(w.branch))) {
                        (_, Some(w)) => {
                            words::your_work_on_branch_words(&branch_name(w.branch), &w.words)
                                .to_string()
                        }
                        (Some(_), None) => {
                            words::version_following(&words(r.link.version)).to_string()
                        }
                        (None, None) => words::version_pinned(&words(r.link.version)).to_string(),
                    },
                    if r.follows().is_some() {
                        "follow"
                    } else {
                        "pin"
                    },
                    "pdm.dismiss",
                    serde_json::json!({}),
                    true,
                )];
                // the work saved and not committed of a branch locked here,
                // as Insert's reference popover offers it
                for w in work.iter().filter(|w| !on_work(w.branch)) {
                    out.push(item(
                        words::your_work_on_branch_words(&branch_name(w.branch), &w.words)
                            .to_string(),
                        "branch",
                        "pdm.reference_follow",
                        with(serde_json::json!({ "line": { "branch": w.branch } })),
                        false,
                    ));
                }
                if let Some(m) = crate::pdm_refs::newer_release(self, &r) {
                    out.push(item(
                        words::version_newer_release(&words(m.version)).to_string(),
                        "newer",
                        "pdm.reference_move_to_release",
                        with(serde_json::json!({})),
                        false,
                    ));
                }
                if let Some(m) = self.pdm.summary(item_id).and_then(|s| s.main.clone())
                    && r.follows() != Some(pdm_protocol::Follow::Main)
                {
                    out.push(item(
                        words::follow_main_label_now(&m.label).to_string(),
                        "follow",
                        "pdm.reference_follow",
                        with(serde_json::json!({ "line": "main" })),
                        false,
                    ));
                }
                if r.follows().is_some() {
                    out.push(item(
                        words::pin_to_version(&words(r.link.version)).to_string(),
                        "pin",
                        "pdm.reference_pin",
                        with(serde_json::json!({})),
                        false,
                    ));
                }
                out.push(MenuEntry::Separator);
                out.push(item(
                    words::FOLLOW_A_BRANCH.text().into(),
                    "branch",
                    "pdm.ui",
                    with(serde_json::json!({ "what": "menu", "which": "reference_branch", "at": args.get("at") })),
                    false,
                ));
                out.push(item(
                    words::PIN_TO_A_VERSION.text().into(),
                    "pin",
                    "pdm.ui",
                    with(serde_json::json!({ "what": "menu", "which": "reference_version", "at": args.get("at") })),
                    false,
                ));
                out
            }
            // a reference's branch to follow, or version to pin
            "reference_branch" | "reference_version" => {
                let Some(of) = args
                    .get("item")
                    .and_then(Value::as_str)
                    .and_then(|s| uuid::Uuid::parse_str(s).ok())
                    .map(ItemId)
                else {
                    return vec![];
                };
                let Some(d) = self.pdm.details.get(&of) else {
                    return vec![];
                };
                let mut base = args.clone();
                if let Some(m) = base.as_object_mut() {
                    for k in ["what", "which", "at"] {
                        m.remove(k);
                    }
                }
                let with = |k: &str, v: Value| {
                    let mut a = base.clone();
                    if let Some(m) = a.as_object_mut() {
                        m.insert(k.into(), v);
                    }
                    a
                };
                if which == "reference_branch" {
                    // a branch locked here and open: following it is the
                    // work saved and not committed, so it says so
                    let work = self.pdm_work_of(of);
                    d.item
                        .iter()
                        .flat_map(|i| i.branches.iter())
                        .map(|b| {
                            let n = match work.iter().find(|w| w.branch == b.id) {
                                Some(w) => words::your_work_words(&w.words).to_string(),
                                None => d
                                    .version(b.head)
                                    .map(|v| words::v_number(&v.number).to_string())
                                    .unwrap_or_default(),
                            };
                            item(
                                format!("{}{n}", b.name),
                                "branch",
                                "pdm.reference_follow",
                                with("line", serde_json::json!({ "branch": b.id })),
                                false,
                            )
                        })
                        .collect()
                } else {
                    let mut vs: Vec<&pdm_protocol::Version> = d.versions.iter().collect();
                    vs.sort_by_key(|v| std::cmp::Reverse(v.number));
                    vs.into_iter()
                        .map(|v| {
                            let rev = v
                                .revisions
                                .iter()
                                .max_by_key(|r| r.at)
                                .map(|r| format!("{} · ", r.label))
                                .unwrap_or_default();
                            let msg: String = v.message.chars().take(40).collect();
                            item(
                                words::rev_v_number_msg(&msg, &v.number, &rev).to_string(),
                                if rev.is_empty() { "pin" } else { "seal" },
                                "pdm.reference_pin_version",
                                with("version", serde_json::json!(v.id)),
                                false,
                            )
                        })
                        .collect()
                }
            }
            _ => {
                let _ = args;
                vec![]
            }
        }
    }

    /// `{"key": …}` opens a field for typing (with `text`, sets it);
    /// `{"key", "text", "done": true}` types it whole (scripts).
    fn pdm_edit(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let Some(key) = args.get("key").and_then(Value::as_str).map(str::to_owned) else {
            return Err(words::WHICH_FIELD.into());
        };
        self.pdm_commit_field();
        let text = args.get("text").and_then(Value::as_str).map(str::to_owned);
        if let Some(t) = &text {
            self.pdm.view.texts.insert(key.clone(), t.clone());
            self.pdm_text_changed(&key);
        }
        if args.get("done").and_then(Value::as_bool) == Some(true) {
            self.pdm_field_done(&key, false);
            return Ok(());
        }
        let current = self.pdm.view.texts.get(&key).cloned().unwrap_or_default();
        self.pdm.view.field = Some(Field {
            secret: crate::pdm_marks::is_secret(&key),
            original: current.clone(),
            buf: match crate::look_edit::takes_number(&key) {
                true => TextField::number(current, false),
                false => TextField::new(current, false),
            },
            key,
        });
        Ok(())
    }

    /// A field's text changed: a search's field finds as it is typed (the
    /// Search page's, Browse's, Insert from the PDM's, the start page's).
    pub(crate) fn pdm_text_changed(&mut self, key: &str) {
        use crate::pdm_browse::{FIND, PANE_SEARCH};
        use crate::pdm_pane::{INSERT_SEARCH, START_SEARCH};
        match key {
            FIND => self.pdm_search_run(false),
            PANE_SEARCH => self.pdm_pane_search(PANE_SEARCH),
            INSERT_SEARCH => self.pdm_pane_search(INSERT_SEARCH),
            START_SEARCH => self.pdm_pane_search(START_SEARCH),
            // the Add's or the Commit's part number: who holds it asked
            // again
            "add.part_number" | crate::pdm_docs::COMMIT_NUMBER => {
                if let Some(crate::pdm_dialogs::Dialog::Commit(cd)) = &self.pdm.view.dialog
                    && let [doc] = cd.docs[..]
                {
                    self.pdm_check_numbers(doc);
                }
            }
            // a part number in the Add's tree: who holds it asked again
            k if k.starts_with("tree.number.") => self.pdm_tree_check_numbers(),
            crate::sheet_templates::SEARCH_KEY => self.template_search_typed(),
            // a pasted invitation goes on to who it is for
            crate::pdm_join::LINK => self.pdm_join_typed(),
            _ => {}
        }
    }

    /// Confirms the field being typed (a click elsewhere, Tab); whether
    /// there was one.
    pub(crate) fn pdm_commit_field(&mut self) -> bool {
        let Some(f) = self.pdm.view.field.take() else {
            return false;
        };
        // a card's field clicked into and left as it was: nothing sent
        let unchanged = f.buf.text == f.original;
        self.pdm.view.texts.insert(f.key.clone(), f.buf.text);
        if !(unchanged && f.key.starts_with("admin.level.")) {
            self.pdm_field_done(&f.key, false);
        }
        true
    }

    /// Escape: the field closes; a card's field goes back to what it was,
    /// nothing sent.
    fn pdm_cancel_field(&mut self) {
        let Some(f) = self.pdm.view.field.take() else {
            return;
        };
        if f.key.starts_with("admin.level.") || f.key.starts_with("look.") {
            self.pdm.view.texts.insert(f.key, f.original);
        } else if f.key == crate::app_state::library::LOOK_SEARCH {
            // the whole list again
            self.pdm.view.texts.remove(&f.key);
        } else {
            // what was typed stays (a dialog's message)
            self.pdm.view.texts.insert(f.key, f.buf.text);
        }
    }

    /// A field typed: what its text does (`enter`: Enter was pressed).
    fn pdm_field_done(&mut self, key: &str, enter: bool) {
        // a card's field (`admin.<level>.<what>`): set as typed
        if let Some(rest) = key.strip_prefix("admin.level.") {
            let mut parts = rest.splitn(2, '.');
            let (level, what) = (
                parts.next().unwrap_or_default(),
                parts.next().unwrap_or_default(),
            );
            let value = self.pdm.view.text(key).to_owned();
            let r = self.run_result(
                "pdm.set_level",
                serde_json::json!({ "level": level, "what": what, "value": value }),
            );
            if let Err(e) = r {
                self.pdm_say_failed(e);
            }
            return;
        }
        if key == crate::app_state::library::LOOK_SEARCH {
            self.library_searched(enter);
            return;
        }
        if enter && key == crate::pdm_browse::FIND {
            self.pdm_pick_first();
            return;
        }
        // a material's on the Library's page
        if key.starts_with("look.") {
            self.look_edit_typed(key);
            return;
        }
        // a configuration's number in a single part's Add: into the part as
        // it is left; Enter adds, once the part has it
        if key.starts_with(crate::pdm_docs::ADD_CONFIGURATION) {
            self.pdm_add_configuration_number(key);
            if enter {
                self.pdm_enter();
            }
            return;
        }
        // Sign In's server: the address kept and asked who it is as it is
        // left, so the dialog says the organisation found
        if key == crate::pdm_join::SERVER {
            let typed = self.pdm.view.text(key).trim().to_owned();
            if typed != self.settings.pdm.server.trim() {
                let _ = self.pdm_setting("pdm.server", &serde_json::json!(typed));
            }
        }
        self.pdm_dialog_field_done(key, enter);
    }

    /// A press at window `(x, y)` outside the field confirms it.
    pub(crate) fn pdm_press(&mut self, x: f32, y: f32) -> Option<bool> {
        self.pdm.view.field.as_ref()?;
        let inside = self
            .pdm
            .view
            .field_boxes
            .borrow()
            .iter()
            .any(|b| x >= b[0] && y >= b[1] && x <= b[0] + b[2] && y <= b[1] + b[3]);
        if inside {
            return Some(false);
        }
        Some(self.pdm_commit_field())
    }

    /// Whether the field typed in is a page's search box and the page no
    /// longer shows: left by a command, not a click, which would have
    /// confirmed it.
    fn pdm_field_left(&self) -> bool {
        let Some(f) = self.pdm.view.field.as_ref() else {
            return false;
        };
        let on = |tab: PageTab| self.start_page && self.page_tab == tab;
        match f.key.as_str() {
            crate::pdm_pane::START_SEARCH => !on(PageTab::Start),
            crate::pdm_browse::FIND => !on(PageTab::Pdm) || self.pdm.view.page != Page::Search,
            crate::pdm_browse::LIST_SEARCH => !on(PageTab::Pdm),
            crate::app_state::library::LOOK_SEARCH => !on(PageTab::Pdm) && !on(PageTab::Library),
            _ => false,
        }
    }

    /// Keys while a PDM field, dialog or popover is up: `None` when
    /// none is, else whether the key was taken.
    pub(crate) fn pdm_modal_key(
        &mut self,
        key: &str,
        ch: Option<char>,
        chord: &str,
    ) -> Option<bool> {
        // a page's field, the page gone (a key's command opened a part):
        // closed, so keys go where they now show
        if self.pdm_field_left() {
            self.pdm_commit_field();
        }
        // the start page's field: its list's keys
        if self
            .pdm
            .view
            .field
            .as_ref()
            .is_some_and(|f| f.key == crate::pdm_pane::START_SEARCH)
            && matches!(key, "up" | "down" | "enter")
            && chord == key
        {
            return Some(self.start_search_key(key));
        }
        if let Some(f) = self.pdm.view.field.as_mut() {
            let m = KeyMods::from_chord(chord);
            // a dialog's message is several lines: Enter is a new one, ⌘↵
            // its main button (which never comes back: commit, reject,
            // make obsolete)
            let message = is_message(&f.key);
            return Some(match key {
                "enter" if message && !m.cmd => {
                    f.buf.insert("\n");
                    let (k, t) = (f.key.clone(), f.buf.text.clone());
                    self.pdm.view.texts.insert(k, t);
                    true
                }
                "enter" => {
                    let f = self.pdm.view.field.take().expect("a field");
                    let k = f.key.clone();
                    let unchanged = f.buf.text == f.original;
                    self.pdm.view.texts.insert(f.key, f.buf.text);
                    if !(unchanged && k.starts_with("admin.level.")) {
                        self.pdm_field_done(&k, true);
                    }
                    if message && self.pdm.view.dialog.is_some() {
                        self.run("pdm.dialog", serde_json::json!({ "what": "go" }));
                    }
                    true
                }
                // the next field (Shift: the one before), as drawn
                "tab" => {
                    self.pdm_tab(m.shift);
                    true
                }
                "escape" => {
                    self.pdm_cancel_field();
                    true
                }
                _ => {
                    let used = f.buf.key(key, ch, m);
                    let (k, t) = (f.key.clone(), f.buf.text.clone());
                    self.pdm.view.texts.insert(k.clone(), t);
                    self.pdm_text_changed(&k);
                    used || !chord.starts_with("cmd-")
                }
            });
        }
        // Esc from a bill of materials goes back to where it was opened
        // (easy to get back from)
        if key == "escape"
            && self.pdm.view.dialog.is_none()
            && self.pdm.view.popover.is_none()
            && matches!(self.pdm.view.page, Page::Bom { .. })
            && self.start_page
            && self.page_tab == PageTab::Pdm
        {
            let _ = self.pdm_bom_back(None);
            return Some(true);
        }
        self.pdm_dialog_key(key, chord)
    }
}

/// Whether Imbrex's field `key` is a message of several lines (a commit's,
/// a rejection's comment, why a version is made obsolete): Enter is a new
/// line in it, and a paste keeps its lines.
pub(crate) fn is_message(key: &str) -> bool {
    matches!(key, "commit.message" | "reject.comment" | "obsolete.reason")
}

#[cfg(test)]
mod tests {
    use super::*;
    // the app's, beside the protocol's of the same name
    use super::ItemState;
    use pdm_protocol::*;

    fn summary(title: &str) -> ItemSummary {
        ItemSummary {
            id: ItemId::new(),
            project: ProjectId::new(),
            kind: ItemKind::Part,
            title: title.into(),
            part_number: Some("PL-1001".into()),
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

    #[test]
    fn a_search_matches_every_word_in_a_title_or_part_number() {
        let s = summary("Pump Housing");
        let f = Filters::default();
        let st = ItemState::Draft;
        assert!(shown(&s, st, &f, "pump hou", None));
        assert!(shown(&s, st, &f, "pl-10", None));
        assert!(!shown(&s, st, &f, "pump shaft", None));
        let f = Filters {
            kind: Some(ItemKind::Drawing),
            ..Default::default()
        };
        assert!(!shown(&s, st, &f, "", None));
    }

    #[test]
    fn the_item_beside_the_list_goes_to_tabs_when_narrow_and_columns_when_wide() {
        // Dragged small, it switches to tabs
        assert_eq!(inspector_layout(400.), Inspector::Tabs);
        assert_eq!(inspector_layout(INSPECTOR_TABS_BELOW), Inspector::Stacked);
        assert_eq!(inspector_layout(800.), Inspector::Stacked);
        assert_eq!(inspector_layout(INSPECTOR_COLUMNS_FROM), Inspector::Columns);
        // the narrowest the island goes still has room for its tabs
        const { assert!(INSPECTOR_MIN < INSPECTOR_TABS_BELOW) };
    }

    #[test]
    fn an_item_is_draft_until_its_newest_version_is_released() {
        let mut s = summary("Bracket");
        assert_eq!(item_state(&s, false), ItemState::Draft);
        assert_eq!(item_state(&s, true), ItemState::InReview);
        let r = Revision {
            item: s.id,
            level: Level::Production,
            label: "B".into(),
            version: s.latest,
            release: ReleaseId::new(),
            at: 0,
            obsolete: false,
        };
        s.revision = Some(r.clone());
        assert_eq!(item_state(&s, false), ItemState::Production);
        // worked on since
        s.latest = VersionId::new();
        assert_eq!(item_state(&s, false), ItemState::Draft);
    }
}
