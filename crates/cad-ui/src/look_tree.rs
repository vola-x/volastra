//! The Materials tab's tree, without GPUI: a section's
//! categories, nested, each with its count; an entry under every category
//! it is in; "Not in a category" for the rest; categories of what entries
//! are for (3D Printing, Model Aircraft: `Category::by_use`) below a line.
//! Entries sort by name in a category, subcategories first in the
//! library's order. Search shows the entries whose names match (and every
//! entry of a category whose name does) with their categories open.
//! A section for each whose entries are whose ([`sections`]):
//! the organisation's, the user's library, the app's own, then "In this
//! part", the part's own entries ([`own_rows`]): what was
//! changed in the part, the library left as it was.
//!
//! What a row let go over another does is decided here too ([`drop_command`]): an
//! entry onto a category goes in it, a category onto one goes inside it
//! or beside it, taking its side of the line. The tab no longer drags
//! (the library is not changed from it); a screen of
//! the library's own would.
//!
//! The view state (which section, which categories are open, the search)
//! is the app's, for the session, shared by its parts as the library is.
//! Views: `part_panels.rs`; commands: `part_state.rs`.

use cad_core::materials::{Category, Library, LookKind, Shelf};
use cad_drawing::outline::DropAt;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// Where an entry in no category sits: the key of "Not in a category".
pub const NONE: &str = "none";

/// Where the part's own entries sit: below the
/// library, under "In this part". Not a category's id (theirs have no @).
pub const OWN: &str = "@part";
/// The heading of the part's own entries an Import brought.
pub const IMPORTED: &str = "@imported";

/// Whose the library's entries under a heading are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Organisation,
    Mine,
    BuiltIn,
}

/// The most entries a section of the organisation's or the user's lists as
/// they are; more are in their categories, where any has one.
const LISTED: usize = 12;

impl Owner {
    const ALL: [Owner; 3] = [Owner::Organisation, Owner::Mine, Owner::BuiltIn];

    /// What sets a section's rows apart from another's: the sections have the
    /// same categories.
    fn prefix(self) -> &'static str {
        match self {
            Owner::Organisation => "org:",
            Owner::Mine => "mine:",
            Owner::BuiltIn => "",
        }
    }

    fn of(shelf: Option<Shelf>) -> Owner {
        match shelf {
            Some(Shelf::Organisation) => Owner::Organisation,
            Some(Shelf::Mine) => Owner::Mine,
            None => Owner::BuiltIn,
        }
    }
}

/// What the Materials and Finishes panels show, kept for the session (not
/// saved, not undone).
#[derive(Clone, Debug, PartialEq)]
pub struct LookView {
    /// The panel worked in last, Materials or Finishes: what a command
    /// naming no kind acts on, and the one the search typed is in.
    pub section: LookKind,
    /// The categories open, by section and id ([`NONE`]: "Not in a
    /// category"). All start closed.
    pub open: BTreeSet<(LookKind, String)>,
    /// What each panel's tree is filtered by (none or empty: nothing).
    searches: BTreeMap<LookKind, String>,
    /// The selected entry was not picked in its row: the list scrolls to it
    /// as it is next drawn.
    pub to_show: Rc<Cell<bool>>,
}

impl Default for LookView {
    fn default() -> Self {
        LookView {
            section: LookKind::Material,
            open: BTreeSet::new(),
            searches: BTreeMap::new(),
            to_show: Rc::default(),
        }
    }
}

impl LookView {
    /// What `kind`'s panel is filtered by.
    pub fn search(&self, kind: LookKind) -> &str {
        self.searches.get(&kind).map_or("", String::as_str)
    }

    /// What the panel worked in last is filtered by, to change.
    pub fn search_mut(&mut self) -> &mut String {
        self.searches.entry(self.section).or_default()
    }

    /// Opens what shows `name` everywhere it is in its section: each category
    /// it is in and those they are in, or "Not in a category". A version is
    /// where its material is.
    pub fn reveal(&mut self, lib: &Library, kind: LookKind, name: &str) {
        let shelf = |id: &str| lib.shelf_of(kind, id);
        let at = lib.id_of(kind, name).unwrap_or(name);
        let prefix = Owner::of(shelf(at)).prefix();
        let base = (kind == LookKind::Material)
            .then(|| lib.base_of(at))
            .flatten()
            .filter(|b| shelf(&b.id) == shelf(at));
        let at = base.map_or(at, |b| b.id.as_str());
        let cs = lib.categories_of(kind, at).unwrap_or_default();
        if cs.is_empty() {
            self.open.insert((kind, format!("{prefix}{NONE}")));
        }
        for c in cs {
            let mut at = lib.category(c);
            for _ in 0..=lib.categories.len() {
                let Some(x) = at else { break };
                self.open.insert((kind, format!("{prefix}{}", x.id)));
                at = x.parent.as_deref().and_then(|p| lib.category(p));
            }
        }
    }

    pub fn toggle(&mut self, kind: LookKind, key: &str) {
        let k = (kind, key.to_owned());
        if !self.open.remove(&k) {
            self.open.insert(k);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    Category {
        id: String,
        name: String,
        by_use: bool,
        /// What is in it and its subcategories, each once (while
        /// searching: those that match).
        count: usize,
        open: bool,
        /// It has something to open to (and is not forced open by a
        /// search): its chevron shows.
        chevron: bool,
    },
    /// "Not in a category": [`NONE`], or a section's own ([`Owner::prefix`]).
    Uncategorized {
        under: String,
        count: usize,
        open: bool,
    },
    /// Whose the library's entries that follow are.
    Owner { owner: Owner, count: usize },
    /// "In this part": the part's own entries follow.
    Own { count: usize },
    /// "Imported materials" or "Imported finishes": the part's own entries
    /// an Import brought follow, each under [`OWN`] as the
    /// others are, an entry being in one or the other.
    Imported { count: usize },
    /// A material or finish, under a category (by id) or [`NONE`].
    /// An entry: its id, the name it shows, and the row it
    /// is under (a category's id, [`NONE`], [`OWN`]).
    Entry {
        id: String,
        name: String,
        under: String,
    },
    /// The line between what entries are and what they are for.
    Divider,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub depth: usize,
    pub kind: RowKind,
}

impl Row {
    /// Unique among the section's rows: `c:<id>`, `none`, `e:<under>:<name>`,
    /// `divider`.
    pub fn key(&self) -> String {
        match &self.kind {
            RowKind::Category { id, .. } => category_key(id),
            RowKind::Uncategorized { under, .. } => under.clone(),
            RowKind::Owner { owner, .. } => format!("@{}", owner.prefix()),
            RowKind::Own { .. } => OWN.to_owned(),
            RowKind::Imported { .. } => IMPORTED.to_owned(),
            RowKind::Entry { id, under, .. } => format!("e:{under}:{id}"),
            RowKind::Divider => "divider".to_owned(),
        }
    }

    pub fn entry(&self) -> Option<&str> {
        match &self.kind {
            RowKind::Entry { id, .. } => Some(id),
            _ => None,
        }
    }

    /// Its categories named as a section's, `prefix` first.
    fn set_apart(&mut self, prefix: &str) {
        match &mut self.kind {
            RowKind::Category { id: at, .. }
            | RowKind::Entry { under: at, .. }
            | RowKind::Uncategorized { under: at, .. } => at.insert_str(0, prefix),
            _ => {}
        }
    }

    /// The name an entry's row shows.
    pub fn entry_name(&self) -> Option<&str> {
        match &self.kind {
            RowKind::Entry { name, .. } => Some(name),
            _ => None,
        }
    }
}

/// How near `name` is to what was searched for, the nearest 0: it whole, its
/// start, a word's start, somewhere in it, else found by a category it is in.
/// What Enter picks is the nearest, not the first listed: "pla" is PLA, before
/// the rest of the Plastics.
pub fn nearness(name: &str, query: &str) -> u8 {
    let (name, q) = (name.to_lowercase(), query.trim().to_lowercase());
    match () {
        _ if name == q => 0,
        _ if name.starts_with(&q) => 1,
        _ if name.split_whitespace().any(|w| w.starts_with(&q)) => 2,
        _ if name.contains(&q) => 3,
        _ => 4,
    }
}

pub fn category_key(id: &str) -> String {
    format!("c:{id}")
}

/// A section's rows as the tab shows them: categories of what entries are
/// (in the library's order), the line, categories of use, then "Not in a
/// category" when anything is.
pub fn rows(
    lib: &Library,
    kind: LookKind,
    open: &BTreeSet<(LookKind, String)>,
    query: &str,
) -> Vec<Row> {
    let q = query.trim().to_lowercase();
    let t = Tree {
        lib,
        kind,
        open,
        q: &q,
    };
    let tops = lib.subcategories(kind, None);
    let (uses, kinds): (Vec<&Category>, Vec<&Category>) = tops.into_iter().partition(|c| c.by_use);
    let mut out = Vec::new();
    for c in kinds {
        out.extend(t.category(c, 0, false).unwrap_or_default());
    }
    let mut below = Vec::new();
    for c in uses {
        below.extend(t.category(c, 0, false).unwrap_or_default());
    }
    if !below.is_empty() && !out.is_empty() {
        out.push(Row {
            depth: 0,
            kind: RowKind::Divider,
        });
    }
    out.extend(below);
    let none: Vec<(String, String)> = sorted(lib, kind, lib.uncategorized_ids(kind))
        .into_iter()
        .filter(|(_, n)| t.hit(n))
        .collect();
    if !none.is_empty() {
        let is_open = t.searching() || open.contains(&(kind, NONE.to_owned()));
        out.push(Row {
            depth: 0,
            kind: RowKind::Uncategorized {
                under: NONE.to_owned(),
                count: none.len(),
                open: is_open,
            },
        });
        if is_open {
            out.extend(none.into_iter().map(|(id, name)| Row {
                depth: 1,
                kind: RowKind::Entry {
                    id,
                    name,
                    under: NONE.to_owned(),
                },
            }));
        }
    }
    out
}

/// The part's own entries of a section, below the
/// library's: "In this part", then each by name, those matching the
/// search; nothing when it has none (or none match).
pub fn own_rows(own: &Library, kind: LookKind, query: &str) -> Vec<Row> {
    let q = query.trim().to_lowercase();
    let names: Vec<(String, String)> = sorted(own, kind, own.ids(kind))
        .into_iter()
        .filter(|(id, n)| {
            // one of a material of the part's own is under it ([`with_versions`])
            let under = kind == LookKind::Material && own.base_of(id).is_some();
            let versions = match kind {
                LookKind::Material => own.versions_of(id),
                LookKind::Finish => vec![],
            };
            let hit = |n: &str| n.to_lowercase().contains(&q);
            !under && (hit(n) || versions.iter().any(|v| hit(&v.name)))
        })
        .collect();
    // what was changed or made here, then what an Import brought
    let (brought, here): (Vec<_>, Vec<_>) = names
        .into_iter()
        .partition(|(id, _)| own.imported(kind, id));
    let mut out = vec![];
    for (heading, group) in [
        (RowKind::Own { count: here.len() }, here),
        (
            RowKind::Imported {
                count: brought.len(),
            },
            brought,
        ),
    ] {
        if group.is_empty() {
            continue;
        }
        out.push(Row {
            depth: 0,
            kind: heading,
        });
        out.extend(group.into_iter().map(|(id, name)| Row {
            depth: 0,
            kind: RowKind::Entry {
                id,
                name,
                under: OWN.to_owned(),
            },
        }));
    }
    out
}

/// `rows` with each material's versions that `lib` has under it.
fn with_versions(rows: Vec<Row>, lib: &Library) -> Vec<Row> {
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let versions: Vec<Row> = match &row.kind {
            RowKind::Entry { id, under, .. } => lib
                .versions_of(id)
                .into_iter()
                .map(|v| Row {
                    depth: row.depth + 1,
                    kind: RowKind::Entry {
                        id: v.id.clone(),
                        name: lib.version_label(&v.id).unwrap_or_else(|| v.name.clone()),
                        under: under.clone(),
                    },
                })
                .collect(),
            _ => vec![],
        };
        out.push(row);
        out.extend(versions);
    }
    out
}

/// A panel's rows: the organisation's entries, the user's,
/// the app's own, each under its heading, then the part's own. `app` is the
/// library, `sees` what the part sees of it (an older copy it keeps in the
/// library's place), `own` the part's entries. Those of the app's in `hidden`,
/// which another stands in for, are left out.
pub fn sections(
    app: &Library,
    sees: &Library,
    own: &Library,
    kind: LookKind,
    hidden: &BTreeSet<String>,
    open: &BTreeSet<(LookKind, String)>,
    query: &str,
) -> Vec<Row> {
    let q = query.trim().to_lowercase();
    let whose: HashMap<String, Owner> = app
        .ids(kind)
        .into_iter()
        .map(|id| {
            let owner = Owner::of(app.shelf_of(kind, &id));
            (id, owner)
        })
        .collect();
    let mut out = vec![];
    for owner in Owner::ALL {
        let lib = section(app, sees, kind, owner, &whose, hidden);
        let ids = lib.ids(kind);
        let all = ids.len();
        // with none in a category, the tree would be one closed folder,
        // "Not in a category"
        let plain = all <= LISTED
            || ids
                .iter()
                .all(|id| lib.categories_of(kind, id).is_none_or(<[_]>::is_empty));
        let found = match owner != Owner::BuiltIn && plain {
            true => listed(&lib, kind, &q),
            false => {
                let prefix = owner.prefix();
                let open = open
                    .iter()
                    .filter(|(k, _)| *k == kind)
                    .filter_map(|(k, id)| Some((*k, id.strip_prefix(prefix)?.to_owned())))
                    .collect();
                let mut found = rows(&lib, kind, &open, query);
                for row in &mut found {
                    row.set_apart(prefix);
                }
                found
            }
        };
        let found = with_versions(found, &lib);
        if found.is_empty() {
            continue;
        }
        let count = match q.is_empty() {
            true => all,
            false => found
                .iter()
                .filter_map(Row::entry)
                .collect::<BTreeSet<_>>()
                .len(),
        };
        out.push(Row {
            depth: 0,
            kind: RowKind::Owner { owner, count },
        });
        out.extend(found);
    }
    // those the library has are in its sections, the part's copy an older one
    let mut own = own.clone();
    own.materials.retain(|m| !whose.contains_key(&m.id));
    own.finishes.retain(|f| !whose.contains_key(&f.id));
    out.extend(with_versions(own_rows(&own, kind, query), &own));
    out
}

/// The entries of `sees` that are `owner`'s, in the categories that have any
/// of them (the app's, and any the user made and has not filled).
fn section(
    app: &Library,
    sees: &Library,
    kind: LookKind,
    owner: Owner,
    whose: &HashMap<String, Owner>,
    hidden: &BTreeSet<String>,
) -> Library {
    let theirs = |id: &str| whose.get(id) == Some(&owner) && !hidden.contains(id);
    let mut out = Library::default();
    match kind {
        LookKind::Material => {
            out.materials = (sees.materials.iter())
                .filter(|m| theirs(&m.id))
                .cloned()
                .collect();
        }
        LookKind::Finish => {
            out.finishes = (sees.finishes.iter())
                .filter(|f| theirs(&f.id))
                .cloned()
                .collect();
        }
    }
    out.categories = (app.categories.iter())
        .filter(|c| c.kind == kind)
        .cloned()
        .collect();
    let keeps: BTreeSet<String> = (out.categories.iter())
        .filter(|c| {
            !out.member_ids(&c.id, true).is_empty()
                || (owner == Owner::BuiltIn && app.member_ids(&c.id, true).is_empty())
        })
        .map(|c| c.id.clone())
        .collect();
    out.categories.retain(|c| keeps.contains(&c.id));
    out
}

/// A short section's entries by name, those the search `q` finds; a version
/// of one of them is under it.
fn listed(lib: &Library, kind: LookKind, q: &str) -> Vec<Row> {
    let hit = |n: &str| n.to_lowercase().contains(q);
    let versions = |id: &str| match kind {
        LookKind::Material => lib.versions_of(id),
        LookKind::Finish => vec![],
    };
    sorted(lib, kind, lib.ids(kind))
        .into_iter()
        .filter(|(id, _)| kind == LookKind::Finish || lib.base_of(id).is_none())
        .filter(|(id, n)| hit(n) || versions(id).iter().any(|v| hit(&v.name)))
        .map(|(id, name)| Row {
            depth: 0,
            kind: RowKind::Entry {
                id,
                name,
                under: NONE.to_owned(),
            },
        })
        .collect()
}

struct Tree<'a> {
    lib: &'a Library,
    kind: LookKind,
    open: &'a BTreeSet<(LookKind, String)>,
    /// The search, lower case; empty: none.
    q: &'a str,
}

impl Tree<'_> {
    fn searching(&self) -> bool {
        !self.q.is_empty()
    }

    fn hit(&self, name: &str) -> bool {
        name.to_lowercase().contains(self.q)
    }

    /// A category's row and, open, what is in it; `None` when a search
    /// leaves nothing of it. `all`: a category it is in matched by name,
    /// so all of it shows.
    fn category(&self, c: &Category, depth: usize, all: bool) -> Option<Vec<Row>> {
        let all = all || (self.searching() && self.hit(c.shown_name()));
        // a material shows for a version of it too
        let shows = |id: &str, n: &str| {
            !self.searching()
                || all
                || self.hit(n)
                || (self.kind == LookKind::Material
                    && self.lib.versions_of(id).iter().any(|v| self.hit(&v.name)))
        };
        let subs = self.lib.subcategories(self.kind, Some(&c.id));
        let direct = sorted(self.lib, self.kind, self.lib.member_ids(&c.id, false));
        let mut inside = Vec::new();
        for s in &subs {
            inside.extend(self.category(s, depth + 1, all).unwrap_or_default());
        }
        for (id, name) in direct.iter().filter(|(id, n)| shows(id, n)) {
            inside.push(Row {
                depth: depth + 1,
                kind: RowKind::Entry {
                    id: id.clone(),
                    name: name.clone(),
                    under: c.id.clone(),
                },
            });
        }
        if self.searching() && !all && inside.is_empty() {
            return None;
        }
        // searching, all of it shows (open): what shows, each once
        let count = if self.searching() {
            inside
                .iter()
                .filter_map(Row::entry)
                .collect::<BTreeSet<_>>()
                .len()
        } else {
            self.lib.member_ids(&c.id, true).len()
        };
        let open = self.searching() || self.open.contains(&(self.kind, c.id.clone()));
        let mut out = vec![Row {
            depth,
            kind: RowKind::Category {
                id: c.id.clone(),
                name: c.shown_name().to_owned(),
                by_use: c.by_use,
                count,
                open,
                chevron: !self.searching() && (!subs.is_empty() || !direct.is_empty()),
            },
        }];
        if open {
            out.extend(inside);
        }
        Some(out)
    }
}

/// Entries by id, each with its name, by name as a person reads a list (any
/// case).
fn sorted(lib: &Library, kind: LookKind, ids: Vec<String>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = ids
        .into_iter()
        .map(|id| {
            let name = lib.name_of(kind, &id).unwrap_or_default().to_owned();
            (id, name)
        })
        .collect();
    out.sort_by_key(|(_, n)| n.to_lowercase());
    out
}

/// How a row showing the selected entry is lit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lit {
    No,
    /// The one picked (where it was clicked, else the first).
    Selected,
    /// The same entry under another category.
    Elsewhere,
}

/// Each row's light: the selected entry's row under `under` (where it was
/// clicked) is the selection, else its first; its other rows show it is
/// the same one.
pub fn lit(rows: &[Row], selected: Option<&str>, under: Option<&str>) -> Vec<Lit> {
    let Some(sel) = selected else {
        return vec![Lit::No; rows.len()];
    };
    let is = |r: &Row| r.entry() == Some(sel);
    let primary = rows
        .iter()
        .position(|r| {
            is(r) && matches!(&r.kind, RowKind::Entry { under: u, .. } if Some(u.as_str()) == under)
        })
        .or_else(|| rows.iter().position(is));
    rows.iter()
        .enumerate()
        .map(|(i, r)| match (Some(i) == primary, is(r)) {
            (true, _) => Lit::Selected,
            (false, true) => Lit::Elsewhere,
            _ => Lit::No,
        })
        .collect()
}

/// What is being dragged in the tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dragged {
    Entry(String),
    Category(String),
}

/// Where a row dragged over `target` would land, given where in it the
/// pointer is (`at`, from `drop_zone`): an entry goes into the category
/// of the row it is over (a category's row, or an entry's in one); a
/// category goes before, into or after a category. `None`: it cannot land
/// there.
pub fn drop_target(
    lib: &Library,
    kind: LookKind,
    dragged: &Dragged,
    target: &Row,
    at: DropAt,
) -> Option<(String, DropAt)> {
    match (dragged, &target.kind) {
        (Dragged::Entry(_), RowKind::Category { id, .. })
        | (Dragged::Entry(_), RowKind::Entry { under: id, .. })
            if id != NONE =>
        {
            Some((category_key(id), DropAt::Into))
        }
        (Dragged::Category(me), RowKind::Category { id, .. }) => {
            // not into itself or what is inside it
            let c = lib.category(id)?;
            (c.kind == kind && !lib.is_within(id, me)).then(|| (category_key(id), at))
        }
        _ => None,
    }
}

/// The command a drop runs: an entry into the category it was let go on
/// (nothing if it is in it already); a category inside another, or beside
/// it, before the sibling that follows, on its side of the line. `None`:
/// nothing to do.
pub fn drop_command(
    lib: &Library,
    kind: LookKind,
    dragged: &Dragged,
    target: &str,
    at: DropAt,
) -> Option<(&'static str, Value)> {
    let id = target.strip_prefix("c:")?;
    let onto = lib.category(id).filter(|c| c.kind == kind)?;
    match dragged {
        Dragged::Entry(name) => {
            let has = lib.categories_of(kind, name)?.iter().any(|c| c == id);
            (!has).then(|| {
                (
                    "look.add_to_category",
                    json!({ "kind": kind.arg(), "category": id, "name": name }),
                )
            })
        }
        Dragged::Category(me) if me == id => None,
        Dragged::Category(me) => {
            let (parent, before) = match at {
                DropAt::Into => (Some(id.to_owned()), None),
                DropAt::Before => (onto.parent.clone(), Some(id.to_owned())),
                DropAt::After => {
                    let sibs = lib.subcategories(kind, onto.parent.as_deref());
                    let next = sibs
                        .iter()
                        .skip_while(|c| c.id != id)
                        .skip(1)
                        .find(|c| &c.id != me)
                        .map(|c| c.id.clone());
                    (onto.parent.clone(), next)
                }
            };
            let mut args = json!({ "category": me, "parent": parent, "before": before });
            // at the top: on the side of the line it was let go on
            if parent.is_none() {
                args["by_use"] = json!(onto.by_use);
            }
            let c = lib.category(me)?;
            let same = c.parent == parent
                && before.is_none()
                && at == DropAt::Into
                && (parent.is_some() || c.by_use == onto.by_use);
            (!same).then_some(("look.move_category", args))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: LookKind = LookKind::Material;

    fn labels(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| {
                let pad = "  ".repeat(r.depth);
                match &r.kind {
                    RowKind::Category {
                        name, count, open, ..
                    } => format!("{pad}{}{name} {count}", if *open { "v " } else { "> " }),
                    RowKind::Uncategorized { count, open, .. } => format!(
                        "{pad}{}Not in a category {count}",
                        if *open { "v " } else { "> " }
                    ),
                    RowKind::Owner { owner, count } => format!("{pad}{owner:?} {count}"),
                    RowKind::Own { count } => format!("{pad}In this part {count}"),
                    RowKind::Imported { count } => format!("{pad}Imported {count}"),
                    RowKind::Entry { name, .. } => format!("{pad}{name}"),
                    RowKind::Divider => "---".into(),
                }
            })
            .collect()
    }

    fn open(keys: &[&str]) -> BTreeSet<(LookKind, String)> {
        keys.iter().map(|k| (M, (*k).to_owned())).collect()
    }

    /// Closed, the section is its top categories with their counts, the
    /// line before what entries are for; nothing is in no category.
    #[test]
    fn closed_the_tree_is_its_top_categories_and_the_line() {
        let lib = Library::builtin();
        let rows = rows(&lib, M, &BTreeSet::new(), "");
        assert_eq!(
            labels(&rows),
            [
                "> Metals 7",
                "> Plastics 7",
                "> Woods 8",
                "> Foams 3",
                "> Composites 2",
                "> Stone and Plaster 5",
                "> Other 2",
                "---",
                "> 3D Printing 4",
                "> Model Aircraft 7",
            ]
        );
        let finishes = super::rows(&lib, LookKind::Finish, &BTreeSet::new(), "");
        assert_eq!(
            labels(&finishes),
            ["> Paints 5", "> Platings 3", "> Anodising and Oxides 3"],
            "no line: no finish category is by use"
        );
    }

    /// Open, a category shows its subcategories, then its entries by name;
    /// an entry in two categories shows in both; one in none in "Not in a
    /// category", last.
    #[test]
    fn open_categories_show_what_is_in_them_everywhere_it_is() {
        let mut lib = Library::builtin();
        let mine = lib.add(M, None);
        let rows = rows(
            &lib,
            M,
            &open(&["metals", "ferrous", "woods", "aircraft", NONE]),
            "",
        );
        let l = labels(&rows);
        assert_eq!(
            &l[..6],
            [
                "v Metals 7",
                "  v Ferrous 3",
                "    Cast Iron",
                "    Stainless Steel",
                "    Steel",
                "  > Non-ferrous 4",
            ]
        );
        let woods = l.iter().position(|r| r == "v Woods 8").unwrap();
        assert_eq!(
            &l[woods + 1..woods + 4],
            ["  Balsa", "  Birch Plywood", "  Mahogany"],
            "by name, not the library's order"
        );
        let balsa: Vec<&Row> = rows
            .iter()
            .filter(|r| r.entry_name() == Some("Balsa"))
            .collect();
        assert_eq!(balsa.len(), 2, "a wood and a model aircraft's");
        assert_ne!(balsa[0].key(), balsa[1].key(), "keys tell them apart");
        assert_eq!(
            &l[l.len() - 2..],
            ["v Not in a category 1".to_owned(), format!("  {mine}")]
        );
    }

    /// Search: the matches under each category they are in, open; a
    /// category whose name matches shows all of it; counts say what
    /// matches; nothing left, no rows.
    #[test]
    fn search_shows_matches_with_their_categories_open() {
        let lib = Library::builtin();
        let rows = rows(&lib, M, &BTreeSet::new(), " bals");
        assert_eq!(
            labels(&rows),
            [
                "v Woods 1",
                "  Balsa",
                "---",
                "v Model Aircraft 1",
                "  Balsa"
            ]
        );
        assert!(
            rows.iter()
                .all(|r| !matches!(r.kind, RowKind::Category { chevron: true, .. })),
            "no chevrons while searching: all open"
        );
        let steel = super::rows(&lib, M, &BTreeSet::new(), "STEEL");
        assert_eq!(
            labels(&steel),
            [
                "v Metals 2",
                "  v Ferrous 2",
                "    Stainless Steel",
                "    Steel"
            ]
        );
        let metals = super::rows(&lib, M, &BTreeSet::new(), "ferrous");
        assert_eq!(metals.len(), 2 + 3 + 1 + 4, "both, whole");
        assert_eq!(labels(&metals)[0], "v Metals 7", "what shows under it");
        assert!(super::rows(&lib, M, &BTreeSet::new(), "unobtainium").is_empty());
    }

    /// The selected entry: lit where it was clicked, else first; its other
    /// rows say it is the same one.
    #[test]
    fn the_selection_is_lit_where_clicked_and_shown_elsewhere() {
        let lib = Library::builtin();
        let balsa = lib.id_of(M, "Balsa").unwrap().to_owned();
        let rows = rows(&lib, M, &open(&["woods", "aircraft"]), "");
        let at = |lit: &[Lit], under: &str| {
            let i = rows
                .iter()
                .position(|r| r.key() == format!("e:{under}:{balsa}"))
                .unwrap();
            lit[i]
        };
        // rows know their entries by id
        let l = lit(&rows, Some(&balsa), Some("aircraft"));
        assert_eq!(at(&l, "aircraft"), Lit::Selected);
        assert_eq!(at(&l, "woods"), Lit::Elsewhere);
        let l = lit(&rows, Some(&balsa), None);
        assert_eq!(at(&l, "woods"), Lit::Selected, "the first");
        assert_eq!(l.iter().filter(|x| **x != Lit::No).count(), 2);
        assert!(lit(&rows, None, None).iter().all(|x| *x == Lit::No));
    }

    /// The part's own: under "In this part" by name,
    /// the search taking them too; nothing while it has none.
    #[test]
    fn the_parts_own_are_listed_below() {
        let lib = Library::builtin();
        assert!(own_rows(&Library::default(), M, "").is_empty());
        let mut own = Library::default();
        own.take_copy(&lib, M, "Steel");
        own.take_copy(&lib, M, "Balsa");
        own.take_copy(&lib, LookKind::Finish, "Gloss Paint");
        let rows = own_rows(&own, M, "");
        assert_eq!(labels(&rows), ["In this part 2", "Balsa", "Steel"]);
        assert_eq!(
            rows[1].key(),
            format!("e:@part:{}", lib.id_of(M, "Balsa").unwrap())
        );
        assert_eq!(
            labels(&own_rows(&own, M, "ste")),
            ["In this part 1", "Steel"]
        );
        assert!(own_rows(&own, M, "oak").is_empty());
    }

    /// Revealing an entry opens every category it is in, and theirs.
    #[test]
    fn revealing_opens_each_place_it_is() {
        let mut lib = Library::builtin();
        let mut v = LookView::default();
        v.reveal(&lib, M, "Steel");
        assert_eq!(v.open, open(&["ferrous", "metals"]));
        let mine = lib.add(M, None);
        v.reveal(&lib, M, &mine);
        // among the user's own, in no category
        assert!(v.open.contains(&(M, format!("mine:{NONE}"))));
        v.toggle(M, "metals");
        assert!(!v.open.contains(&(M, "metals".to_owned())));
        v.toggle(M, "metals");
        assert!(v.open.contains(&(M, "metals".to_owned())));
    }

    /// Drops: an entry into the category under the pointer (not twice);
    /// a category inside another, before or after one, taking its side of
    /// the line at the top; never inside itself.
    #[test]
    fn drops_put_entries_in_and_move_categories() {
        let lib = Library::builtin();
        let rows = rows(&lib, M, &open(&["woods"]), "");
        let row = |key: &str| rows.iter().find(|r| r.key() == key).unwrap().clone();
        // an entry's row is keyed by its id
        let oak = format!("e:woods:{}", lib.id_of(M, "Oak").unwrap());
        let balsa = Dragged::Entry("Balsa".into());
        // over a wood's row: into Woods
        assert_eq!(
            drop_target(&lib, M, &balsa, &row(&oak), DropAt::Before),
            Some(("c:woods".into(), DropAt::Into))
        );
        assert_eq!(
            drop_command(&lib, M, &balsa, "c:woods", DropAt::Into),
            None,
            "in it"
        );
        let (cmd, args) = drop_command(&lib, M, &balsa, "c:foams", DropAt::Into).unwrap();
        assert_eq!(cmd, "look.add_to_category");
        assert_eq!(args["category"], "foams");
        assert_eq!(args["name"], "Balsa");
        // categories
        let foams = Dragged::Category("foams".into());
        let (cmd, args) = drop_command(&lib, M, &foams, "c:metals", DropAt::Into).unwrap();
        assert_eq!(cmd, "look.move_category");
        assert_eq!(args["parent"], "metals");
        assert!(args.get("by_use").is_none());
        let (_, args) = drop_command(&lib, M, &foams, "c:aircraft", DropAt::Before).unwrap();
        assert_eq!(
            (&args["parent"], &args["before"], &args["by_use"]),
            (&Value::Null, &json!("aircraft"), &json!(true)),
            "below the line"
        );
        let (_, args) = drop_command(&lib, M, &foams, "c:woods", DropAt::After).unwrap();
        assert_eq!(args["before"], "composites", "skips itself");
        assert_eq!(args["by_use"], false);
        let printing = Dragged::Category("printing".into());
        let (_, args) = drop_command(&lib, M, &printing, "c:other", DropAt::After).unwrap();
        assert_eq!(args["by_use"], false, "above the line");
        assert_eq!(drop_command(&lib, M, &foams, "c:foams", DropAt::Into), None);
        let metals = Dragged::Category("metals".into());
        assert_eq!(
            drop_target(&lib, M, &metals, &row("c:metals"), DropAt::Into),
            None
        );
        let mut nested = Library::builtin();
        nested.move_category("foams", Some("metals"), None).unwrap();
        let rows = super::rows(&nested, M, &open(&["metals"]), "");
        let foam_row = rows.iter().find(|r| r.key() == "c:foams").unwrap();
        assert_eq!(
            drop_target(&nested, M, &metals, foam_row, DropAt::Into),
            None,
            "not into what is inside it"
        );
        assert_eq!(drop_target(&lib, M, &foams, &row(&oak), DropAt::Into), None);
    }
}
