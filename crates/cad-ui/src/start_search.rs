//! The start page's search into the PDM: what its words find, as the
//! list dropping from the field shows it, the project's items first
//! and then other projects', and what its keys do. Every project is
//! searched, with none of Browse's filters: the field is the way into
//! all of the PDM.

use crate::app_state::AppState;
use crate::pdm_browse::Scope;
use crate::pdm_pane::START_SEARCH;
use crate::pdm_view::{Filters, words_find};
use pdm_protocol::{ItemId, ItemSummary, ProjectId};
use serde_json::json;
use std::collections::HashSet;

/// How many of the project's items the list shows, and of other
/// projects': the rest are the PDM tab's search.
pub const HERE_MAX: usize = 5;
pub const ELSEWHERE_MAX: usize = 3;

/// What the words find, as the list shows it.
pub struct StartFound<'a> {
    /// The words, trimmed.
    pub words: String,
    /// The project the user is in (Browse's), whose items come first;
    /// none: every item is one list.
    pub project: Option<ProjectId>,
    pub here: Vec<&'a ItemSummary>,
    pub elsewhere: Vec<&'a ItemSummary>,
    /// The server has not answered these words yet.
    pub sending: bool,
    /// More are found than shown.
    pub more: bool,
}

impl StartFound<'_> {
    /// The rows in order, as ↓ and ↑ go through them.
    pub fn ids(&self) -> Vec<ItemId> {
        self.here
            .iter()
            .chain(&self.elsewhere)
            .map(|s| s.id)
            .collect()
    }

    /// The row lit, which Enter opens: the one picked when it is still
    /// listed, else the first.
    pub fn lit(&self, picked: Option<ItemId>) -> Option<ItemId> {
        let ids = self.ids();
        picked
            .filter(|p| ids.contains(p))
            .or_else(|| ids.first().copied())
    }
}

/// What the start page's words find: the server's answer, best first,
/// then what the lists here hold that it has not said (typed since, or
/// added since), so the list fills as the words are typed.
pub fn found(state: &AppState) -> StartFound<'_> {
    let p = &state.pdm;
    let words = p.view.text(START_SEARCH).trim().to_owned();
    let project = p.view.pane_project;
    let answer = p
        .pane_found
        .get(START_SEARCH)
        .and_then(|f| f.for_now(Scope::All, &words, &Filters::default()));
    let sending = answer.is_none();
    let mut seen = HashSet::new();
    let all: Vec<&ItemSummary> = if words.is_empty() {
        Vec::new()
    } else {
        answer
            .into_iter()
            .flat_map(|f| f.order.iter())
            .filter_map(|&id| p.lists.summary(id))
            .chain(p.lists.known().filter(|s| words_find(s, &words)))
            .filter(|s| seen.insert(s.id))
            .collect()
    };
    let total = answer.map_or(all.len(), |f| (f.total as usize).max(all.len()));
    let (mut here, mut elsewhere): (Vec<_>, Vec<_>) = match project {
        Some(pr) => all.into_iter().partition(|s| s.project == pr),
        None => (all, Vec::new()),
    };
    // the other projects' share the room the project's leave
    let room = HERE_MAX + ELSEWHERE_MAX;
    let keep_here = here.len().min(room - elsewhere.len().min(ELSEWHERE_MAX));
    here.truncate(keep_here);
    elsewhere.truncate(room - here.len());
    let more = total > here.len() + elsewhere.len();
    StartFound {
        words,
        project,
        here,
        elsewhere,
        sending,
        more,
    }
}

impl AppState {
    /// The start page's field closes and `item` opens, as the PDM's
    /// lists open one (a double-click).
    pub(crate) fn start_search_open(&mut self, item: ItemId) {
        self.pdm_commit_field();
        self.pdm.view.start_selected = Some(item);
        self.run("pdm.open_version", json!({ "item": item }));
    }

    /// The start page's field closes and the PDM tab searches all of
    /// the PDM for its words.
    pub(crate) fn start_search_all(&mut self) {
        self.pdm_commit_field();
        let q = self.pdm.view.text(START_SEARCH).trim().to_owned();
        self.run("pdm.find", json!({ "q": q }));
    }

    /// The start page's words cleared, the field staying as it is.
    pub(crate) fn start_search_clear(&mut self) {
        self.pdm
            .view
            .texts
            .insert(START_SEARCH.to_owned(), String::new());
        if let Some(f) = self
            .pdm
            .view
            .field
            .as_mut()
            .filter(|f| f.key == START_SEARCH)
        {
            f.buf = crate::text_field::TextField::new(String::new(), false);
        }
        self.pdm.view.start_selected = None;
        self.pdm_pane_search(START_SEARCH);
    }

    /// A key while the start page's field is typed in: ↓ and ↑ light the
    /// next and the one before, Enter opens the one lit, or searches all
    /// of the PDM when nothing is found. Whether it took the key.
    pub(crate) fn start_search_key(&mut self, key: &str) -> bool {
        let f = found(self);
        let ids = f.ids();
        let lit = f.lit(self.pdm.view.start_selected);
        let words = !f.words.is_empty();
        match key {
            "down" | "up" => {
                let Some(at) = lit.and_then(|l| ids.iter().position(|i| *i == l)) else {
                    return true;
                };
                let next = if key == "down" {
                    (at + 1).min(ids.len() - 1)
                } else {
                    at.saturating_sub(1)
                };
                self.pdm.view.start_selected = Some(ids[next]);
                true
            }
            "enter" => {
                match lit {
                    Some(item) => self.start_search_open(item),
                    None if words => self.start_search_all(),
                    None => {}
                }
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdm_protocol::{ItemKind, VersionId};

    fn item(title: &str, project: ProjectId, pn: &str) -> ItemSummary {
        ItemSummary {
            id: ItemId::new(),
            project,
            kind: ItemKind::Part,
            title: title.into(),
            part_number: Some(pn.into()),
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

    /// A state with items in two projects, Browse in the first, and the
    /// start page's words typed.
    fn typed(words: &str) -> (AppState, Vec<ItemId>) {
        let mut s = crate::files::tests::state();
        let (here, there) = (ProjectId::new(), ProjectId::new());
        let items = [
            item("Pump Housing", there, "TR-0420"),
            item("Gearbox Housing", here, "GB-2001"),
            item("Housing Cover", here, "GB-2002"),
            item("Drive Shaft", here, "GB-2014"),
        ];
        let ids = items.iter().map(|i| i.id).collect();
        for i in items {
            s.pdm.lists.put(i);
        }
        s.pdm.view.pane_project = Some(here);
        s.pdm
            .view
            .texts
            .insert(START_SEARCH.to_owned(), words.to_owned());
        (s, ids)
    }

    #[test]
    fn the_words_find_the_projects_items_first_then_others_before_the_server_answers() {
        let (s, ids) = typed("housing");
        let f = found(&s);
        assert!(f.sending, "nothing asked of a server here");
        let here: Vec<ItemId> = f.here.iter().map(|s| s.id).collect();
        assert_eq!(here.len(), 2);
        assert!(here.contains(&ids[1]) && here.contains(&ids[2]));
        assert_eq!(
            f.elsewhere.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![ids[0]]
        );
        // the shaft is not found; nothing is listed for no words
        assert!(!f.ids().contains(&ids[3]));
        let (s, _) = typed("  ");
        assert!(found(&s).ids().is_empty());
    }

    #[test]
    fn down_and_up_light_the_next_and_the_one_before_and_stop_at_the_ends() {
        let (mut s, _) = typed("housing");
        let rows = found(&s).ids();
        // the first is lit until one is picked
        assert_eq!(found(&s).lit(s.pdm.view.start_selected), Some(rows[0]));
        assert!(s.start_search_key("down"));
        assert_eq!(s.pdm.view.start_selected, Some(rows[1]));
        assert!(s.start_search_key("down"));
        assert!(s.start_search_key("down"));
        assert_eq!(
            s.pdm.view.start_selected,
            Some(rows[2]),
            "the last stays lit"
        );
        assert!(s.start_search_key("up"));
        assert_eq!(s.pdm.view.start_selected, Some(rows[1]));
        // a key the list does not take goes to the field
        assert!(!s.start_search_key("left"));
    }

    #[test]
    fn a_lit_row_found_no_more_gives_way_to_the_first() {
        let (mut s, ids) = typed("housing");
        s.pdm.view.start_selected = Some(ids[3]);
        let f = found(&s);
        assert_eq!(f.lit(s.pdm.view.start_selected), f.ids().first().copied());
    }

    #[test]
    fn clearing_the_words_empties_the_list_and_what_was_lit() {
        let (mut s, ids) = typed("housing");
        s.pdm.view.start_selected = Some(ids[1]);
        s.start_search_clear();
        assert_eq!(s.pdm.view.text(START_SEARCH), "");
        assert_eq!(s.pdm.view.start_selected, None);
        assert!(found(&s).ids().is_empty());
    }

    #[test]
    fn recent_shows_all_its_rows_or_one_sides() {
        use crate::files::RecentShow;
        let mut s = crate::files::tests::state();
        for (word, show) in [
            ("computer", RecentShow::Computer),
            ("pdm", RecentShow::Pdm),
            ("all", RecentShow::All),
        ] {
            s.run_result("recent.show", serde_json::json!({ "which": word }))
                .unwrap();
            assert_eq!(s.files.recent_show, show);
        }
        assert!(
            s.run_result("recent.show", serde_json::json!({ "which": "elsewhere" }))
                .is_err()
        );
        let file = crate::files::RecentFile {
            path: "/a.vola".into(),
            kind: crate::files::KIND_PART.into(),
            at: 0,
        };
        let row = crate::files::Recent::File(&file);
        assert!(RecentShow::All.shows(&row));
        assert!(RecentShow::Computer.shows(&row));
        assert!(!RecentShow::Pdm.shows(&row));
    }
}
