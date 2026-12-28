//! Finding things: bookmarks in place of folders, the
//! search across every project the caller is in and Smart Bookmarks, and an assembly's bill of materials.
//!
//! A bookmark lives in a project, as items do, and that project's roles
//! say who may change it; it links to items of any project, and who may
//! see or change an item is still its own project's. Bookmarks nest; an
//! item is in any number of them, or none. A Smart Bookmark keeps a
//! [`Search`] instead of links: its items are found anew each time.

use crate::*;

id!(
    /// A bookmark: a place in a project holding links to items, or a
    /// search kept (a Smart Bookmark).
    BookmarkId
);

/// A bookmark as the caller sees it ([`methods::ListBookmarks`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub id: BookmarkId,
    pub project: ProjectId,
    /// The bookmark it is in, of the same project; none: the project's top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<BookmarkId>,
    pub name: String,
    /// The items linked into it that the caller may see, in the order they
    /// were linked. A Smart Bookmark has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ItemId>,
    /// A Smart Bookmark's search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<Search>,
}

/// A new bookmark ([`methods::AddBookmark`]), in `parent` or at its
/// project's top; with `search`, a Smart Bookmark.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewBookmark {
    pub project: ProjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<BookmarkId>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<Search>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnBookmark {
    pub bookmark: BookmarkId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameBookmark {
    pub bookmark: BookmarkId,
    pub name: String,
}

/// A bookmark put in another of its project, or at its top (`parent`
/// none); never into itself or one inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveBookmark {
    pub bookmark: BookmarkId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<BookmarkId>,
}

/// Items linked into a bookmark or taken out of it; the items themselves
/// do not change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Links {
    pub bookmark: BookmarkId,
    pub items: Vec<ItemId>,
}

/// A Smart Bookmark's search, changed ([`methods::SetBookmarkSearch`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetSearch {
    pub bookmark: BookmarkId,
    pub search: Search,
}

/// An item's state as a list shows it: In Review while a release waiting
/// for review holds it, else its newest version's (Draft until that
/// version is released, then its revision's level, or Obsolete).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    Draft,
    InReview,
    Prototype,
    Production,
    Obsolete,
}

impl ItemState {
    pub const ALL: [ItemState; 5] = [
        ItemState::Draft,
        ItemState::InReview,
        ItemState::Prototype,
        ItemState::Production,
        ItemState::Obsolete,
    ];

    /// An item's state from its summary.
    pub fn of(s: &ItemSummary) -> ItemState {
        if s.in_review {
            return ItemState::InReview;
        }
        match &s.revision {
            Some(r) if r.version == s.latest => ItemState::of_revision(r),
            // released, and worked on since: Draft (its revision shows beside)
            Some(_) | None => ItemState::Draft,
        }
    }

    /// A revision's state: its level, or Obsolete.
    pub fn of_revision(r: &Revision) -> ItemState {
        if r.obsolete {
            ItemState::Obsolete
        } else {
            match r.level {
                Level::Production => ItemState::Production,
                Level::Prototype => ItemState::Prototype,
            }
        }
    }
}

/// Who holds a lock on one of an item's branches, as the caller sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockedBy {
    /// The caller, on any branch.
    Me,
    /// Someone else, on any branch.
    Others,
    /// Nobody: no branch is locked.
    Nobody,
}

/// When an item's newest version was committed, as long ago as the server
/// counts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Changed {
    /// In the last 24 hours.
    Day,
    /// In the last 7 days, before the last 24 hours.
    Week,
    Earlier,
}

impl Changed {
    pub const ALL: [Changed; 3] = [Changed::Day, Changed::Week, Changed::Earlier];
    pub const DAY_MS: i64 = 24 * 3600 * 1000;

    /// How long ago `at` is from `now`, both in milliseconds.
    pub fn of(at: i64, now: i64) -> Changed {
        let ago = now - at;
        if ago < Changed::DAY_MS {
            Changed::Day
        } else if ago < 7 * Changed::DAY_MS {
            Changed::Week
        } else {
            Changed::Earlier
        }
    }
}

/// What to find ([`methods::SearchItems`]), in every project the caller is
/// in: its words, and filters that each match any of their values (none
/// given: any). A Smart Bookmark keeps one; "me" in it is whoever opens it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Search {
    /// Words in a title, a part number or a property's value; every word
    /// must be found.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub q: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<ItemKind>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<ItemState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked: Vec<LockedBy>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<ProjectId>,
    /// Items linked into any of these bookmarks (not those inside them).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bookmarks: Vec<BookmarkId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<Changed>,
    /// Who added the item to the PDM.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub created_by: Vec<UserId>,
}

impl Search {
    /// Whether it asks for anything: words or a filter.
    pub fn is_empty(&self) -> bool {
        self.q.trim().is_empty()
            && self.kinds.is_empty()
            && self.states.is_empty()
            && self.locked.is_empty()
            && self.projects.is_empty()
            && self.bookmarks.is_empty()
            && self.changed.is_empty()
            && self.created_by.is_empty()
    }
}

/// How many items one value of a filter would find, the other filters and
/// the words as they are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count<T> {
    pub value: T,
    pub n: u32,
}

/// What a search found ([`methods::SearchItems`]): the best matches first
/// (at most [`SEARCH_MAX`]), how many there are in all, and each filter's
/// counts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub items: Vec<ItemSummary>,
    pub total: u32,
    pub counts: Counts,
}

/// Each filter's values with how many items each would find; values that
/// would find none are left out, except a value the search names.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Counts {
    #[serde(default)]
    pub kinds: Vec<Count<ItemKind>>,
    #[serde(default)]
    pub states: Vec<Count<ItemState>>,
    #[serde(default)]
    pub locked: Vec<Count<LockedBy>>,
    #[serde(default)]
    pub projects: Vec<Count<ProjectId>>,
    #[serde(default)]
    pub bookmarks: Vec<Count<BookmarkId>>,
    #[serde(default)]
    pub changed: Vec<Count<Changed>>,
    #[serde(default)]
    pub created_by: Vec<Count<UserRef>>,
}

/// How many items a search answers at most; [`Found::total`] says how
/// many there are.
pub const SEARCH_MAX: usize = 200;

/// Which version of each line a bill of materials shows.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum BomVersions {
    /// As the assembly would open now: a line that follows main is at main's
    /// latest Production release, one that follows a branch at its head,
    /// a pinned one at its version. What is in one
    /// pinned or on main is as it was released with, else committed with.
    #[default]
    Opens,
    /// Each line at the version the assembly was committed with.
    Committed,
    /// What the release of the assembly's version froze: exact versions. A
    /// version not released has none, and says so.
    Released,
}

/// [`methods::GetBom`]'s params: one version of an assembly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BomQuery {
    pub version: VersionId,
    #[serde(default)]
    pub versions: BomVersions,
}

/// An assembly's bill of materials, indented: each line after the one it is
/// in, components only (a drawing's models are not lines). A flat one,
/// parts with their quantities multiplied down, is made from it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bom {
    pub lines: Vec<BomLine>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BomLine {
    /// 0 for the assembly's own components, 1 for theirs, …
    pub depth: u32,
    /// How many of it the line it is in holds.
    pub qty: u32,
    pub item: ItemId,
    pub kind: ItemKind,
    pub version: VersionId,
    /// Its version's number, `v4`.
    pub number: u32,
    pub title: String,
    /// Its part number: `set`'s own where the line is a set of arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_number: Option<String>,
    /// The set of an algorithmic part's arguments the line is: each set used has a line, `item`
    /// and `version` the algorithmic part it is made by. None: the line is
    /// the item itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<BomSet>,
    /// The configuration of the item the line is: each one
    /// used has a line, with its own part number and properties. None: the
    /// item has one, or the assembly's commit did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<BomConfiguration>,
    /// The line is a virtual part or sub-assembly, by its key
    /// ([`crate::VirtualPart`]): kept in the file of the assembly it is in, so
    /// `item`, `version` and `number` are that assembly's, and it has no
    /// revision. None: the line is an item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub virtual_part: Option<String>,
    /// What this version was released as, the highest level first; none:
    /// Draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<Revision>,
    /// Main, when it is newer than this version: the release it could move
    /// to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newer: Option<Revision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_kg: Option<f64>,
    /// The version's properties as committed (its material among them). A
    /// set's line has no `mass_kg` and no description: the version's mass is
    /// of the arguments that showed as it was committed, and its description
    /// the part's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, String>,
}

/// The configuration of its item a line is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BomConfiguration {
    /// Its lasting id in the item's document.
    pub id: u64,
    pub name: String,
}

/// The set of an algorithmic part's arguments a line is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BomSet {
    /// `UsedSet::key`.
    pub key: String,
    /// The values not their defaults, as a person reads them ("M4, 20 mm");
    /// empty: the defaults.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// One line of a flat bill of materials: a part and how many of it the
/// whole assembly holds.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatLine<'a> {
    pub line: &'a BomLine,
    /// Where `line` is in the bill's lines.
    pub at: usize,
    pub qty: u32,
}

impl Bom {
    /// Parts only, each once (at the version it is first met at; each set of
    /// an algorithmic part's arguments, each configuration and each virtual
    /// part a part of its own), with its
    /// quantities multiplied down through the assemblies holding it, in the
    /// order first met.
    pub fn flat(&self) -> Vec<FlatLine<'_>> {
        let mut out: Vec<FlatLine<'_>> = Vec::new();
        // where each part's line is in `out`: a bill of thousands of lines
        // is summed in one pass
        type Which<'a> = (
            ItemId,
            VersionId,
            Option<&'a str>,
            Option<u64>,
            Option<&'a str>,
        );
        let mut seen: std::collections::HashMap<Which, usize> = std::collections::HashMap::new();
        // how many of the line at each depth the whole holds
        let mut mult: Vec<u32> = Vec::new();
        for (at, l) in self.lines.iter().enumerate() {
            let d = l.depth as usize;
            mult.truncate(d);
            let above = mult.last().copied().unwrap_or(1);
            let n = above.saturating_mul(l.qty);
            mult.push(n);
            if l.kind == ItemKind::Assembly {
                continue;
            }
            let set = l.set.as_ref().map(|s| s.key.as_str());
            let configuration = l.configuration.as_ref().map(|c| c.id);
            let kept = l.virtual_part.as_deref();
            let key = (l.item, l.version, set, configuration, kept);
            match seen.get(&key) {
                Some(&i) => out[i].qty = out[i].qty.saturating_add(n),
                None => {
                    seen.insert(key, out.len());
                    out.push(FlatLine {
                        line: l,
                        at,
                        qty: n,
                    });
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(depth: u32, qty: u32, item: ItemId, kind: ItemKind) -> BomLine {
        BomLine {
            depth,
            qty,
            item,
            kind,
            version: VersionId(item.0),
            number: 1,
            title: String::new(),
            part_number: None,
            set: None,
            configuration: None,
            virtual_part: None,
            revision: None,
            newer: None,
            mass_kg: None,
            properties: BTreeMap::new(),
        }
    }

    #[test]
    fn a_flat_bom_multiplies_quantities_down_and_lists_parts_once() {
        let (housing, rotor, bolt, impeller) =
            (ItemId::new(), ItemId::new(), ItemId::new(), ItemId::new());
        let bom = Bom {
            lines: vec![
                line(0, 1, housing, ItemKind::Part),
                line(0, 2, rotor, ItemKind::Assembly),
                line(1, 1, impeller, ItemKind::Part),
                line(1, 4, bolt, ItemKind::Part),
                line(0, 12, bolt, ItemKind::Part),
            ],
        };
        let flat: Vec<(ItemId, u32)> = bom.flat().iter().map(|f| (f.line.item, f.qty)).collect();
        assert_eq!(flat, [(housing, 1), (impeller, 2), (bolt, 20)]);
    }

    #[test]
    fn a_search_says_its_filters_in_snake_case_and_reads_from_nothing() {
        let s = Search {
            states: vec![ItemState::InReview],
            locked: vec![LockedBy::Me],
            changed: vec![Changed::Week],
            ..Default::default()
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(
            v,
            json!({"states": ["in_review"], "locked": ["me"], "changed": ["week"]})
        );
        let empty: Search = serde_json::from_value(json!({})).unwrap();
        assert!(empty.is_empty());
        assert!(!s.is_empty());
    }

    #[test]
    fn changed_counts_a_day_and_a_week_back() {
        let now = 100 * Changed::DAY_MS;
        assert_eq!(Changed::of(now - 1, now), Changed::Day);
        assert_eq!(Changed::of(now - 3 * Changed::DAY_MS, now), Changed::Week);
        assert_eq!(
            Changed::of(now - 8 * Changed::DAY_MS, now),
            Changed::Earlier
        );
    }
}
