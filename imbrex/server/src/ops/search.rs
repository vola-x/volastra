//! The search across every project the caller is in:
//! the Search page's and every Smart Bookmark's. Words find titles, part
//! numbers, properties' values and a configuration's name, part number
//! or properties' values; filters each match any of their values;
//! each filter's values are counted with the other filters as they are, so
//! a menu says how many each tick would find.
//!
//! The database picks the candidates (the caller's projects, the words, in
//! the order a project's list sorts them) from `item_current`, one row per
//! item kept by the database itself (migration 0010), so a candidate costs
//! a row, not a walk of its versions and releases. The filters and counts
//! are worked out here from each candidate's summary, so a state or a lock
//! means exactly what a list row shows (`ItemState::of`); every candidate
//! is counted, and only the first [`SEARCH_MAX`] that pass go back.
//! `tests/scale.rs` holds it to its budget on a generated organisation of
//! 20,000 items.

use crate::AppState;
use crate::auth::Caller;
use crate::error::Result;
use crate::ops::items::{SummaryRow, escape_like, locks_of, summary, summary_select};
use pdm_protocol::{
    BookmarkId, Changed, Count, Counts, Found, ItemKind, ItemState, ItemSummary, LockedBy,
    SEARCH_MAX, Search, UserId, UserRef,
};
use sqlx::PgConnection;
use std::collections::HashMap;
use uuid::Uuid;

/// What one candidate is, filter by filter.
struct Candidate {
    summary: ItemSummary,
    state: ItemState,
    /// Me and Others together when the caller holds one branch and someone
    /// else another.
    locked: Vec<LockedBy>,
    bookmarks: Vec<BookmarkId>,
    changed: Changed,
    created_by: Option<UserRef>,
}

/// The filters, each counted with the others applied.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    Kind,
    State,
    Locked,
    Project,
    Bookmark,
    Changed,
    CreatedBy,
}

impl Candidate {
    /// Whether it passes every filter of `s` but `except`.
    fn passes(&self, s: &Search, except: Option<Filter>) -> bool {
        let on = |f: Filter| except != Some(f);
        (!on(Filter::Kind) || s.kinds.is_empty() || s.kinds.contains(&self.summary.kind))
            && (!on(Filter::State) || s.states.is_empty() || s.states.contains(&self.state))
            && (!on(Filter::Locked)
                || s.locked.is_empty()
                || self.locked.iter().any(|l| s.locked.contains(l)))
            && (!on(Filter::Project)
                || s.projects.is_empty()
                || s.projects.contains(&self.summary.project))
            && (!on(Filter::Bookmark)
                || s.bookmarks.is_empty()
                || self.bookmarks.iter().any(|b| s.bookmarks.contains(b)))
            && (!on(Filter::Changed) || s.changed.is_empty() || s.changed.contains(&self.changed))
            && (!on(Filter::CreatedBy)
                || s.created_by.is_empty()
                || self
                    .created_by
                    .as_ref()
                    .is_some_and(|u| s.created_by.contains(&u.id)))
    }
}

pub async fn search(s: &AppState, caller: &Caller, p: Search) -> Result<Found> {
    let mut c = s.pool.acquire().await?;
    let candidates = candidates(&mut c, caller, &p).await?;
    let mut counts = counts(&candidates, &p);
    name_missing_people(&mut c, caller, &p, &mut counts.created_by).await?;
    let mut items = Vec::new();
    let mut total = 0u32;
    for cand in candidates {
        if !cand.passes(&p, None) {
            continue;
        }
        total += 1;
        if items.len() < SEARCH_MAX {
            items.push(cand.summary);
        }
    }
    Ok(Found {
        items,
        total,
        counts,
    })
}

/// The items of the caller's projects that the words find, best first,
/// each with what the filters ask of it.
async fn candidates(c: &mut PgConnection, caller: &Caller, p: &Search) -> Result<Vec<Candidate>> {
    let q = p.q.trim();
    let q = (!q.is_empty()).then(|| q.to_string());
    // every word must be found somewhere; or the whole is close to a title
    let words: Vec<String> = q
        .as_deref()
        .unwrap_or_default()
        .split_whitespace()
        .map(|w| format!("%{}%", escape_like(w)))
        .collect();
    let rows: Vec<SummaryRow> = sqlx::query_as(&format!(
        "{} where p.org_id = $1
            and ($2 or exists (select 1 from memberships m
                                where m.project_id = p.id and m.user_id = $3))
            and ($4::text is null
                 or v.title % $4
                 or not exists (select 1 from unnest($5::text[]) w
                                 where not (v.title ilike w
                                            or coalesce(v.part_number, '') ilike w
                                            or exists (select 1 from jsonb_each_text(v.properties) pv
                                                        where pv.value ilike w)
                                            -- a configuration's part number
                                            -- or name
                                            or exists (
                                                select 1 from versions sv,
                                                       jsonb_array_elements(coalesce(
                                                           sv.manifest -> 'configurations',
                                                           '[]'::jsonb)) cf
                                                 where sv.id = v.shown_id
                                                   -- one made to show something
                                                   -- is no product
                                                   and not coalesce(
                                                       (cf ->> 'display_only')::boolean, false)
                                                   and (cf ->> 'name' ilike w
                                                        or coalesce(cf ->> 'part_number', '')
                                                           ilike w
                                                        -- what its properties come
                                                        -- to
                                                        or exists (
                                                            select 1 from jsonb_each_text(coalesce(
                                                                cf -> 'properties', '{{}}'::jsonb)) cp
                                                             where cp.value ilike w))))))
          order by case when $4::text is null then 0
                        else greatest(similarity(v.title, $4),
                                      similarity(coalesce(v.part_number, ''), $4)) end desc,
                   lower(v.title), i.id",
        summary_select()
    ))
    .bind(caller.org.0)
    .bind(caller.admin)
    .bind(caller.user.0)
    .bind(&q)
    .bind(&words)
    .fetch_all(&mut *c)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let mut locks = locks_of(c, &ids).await?;
    let mut marks = bookmarks_of(c, caller, &ids).await?;
    let now: i64 = sqlx::query_scalar("select (extract(epoch from now()) * 1000)::int8")
        .fetch_one(&mut *c)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let id = r.id;
        let summary = summary(r, locks.remove(&id).unwrap_or_default())?;
        let mut locked = Vec::new();
        if summary.locks.iter().any(|l| l.user.id == caller.user) {
            locked.push(LockedBy::Me);
        }
        if summary.locks.iter().any(|l| l.user.id != caller.user) {
            locked.push(LockedBy::Others);
        }
        if summary.locks.is_empty() {
            locked.push(LockedBy::Nobody);
        }
        out.push(Candidate {
            state: ItemState::of(&summary),
            locked,
            bookmarks: marks.remove(&id).unwrap_or_default(),
            changed: Changed::of(summary.changed_at, now),
            created_by: summary.created_by.clone(),
            summary,
        });
    }
    Ok(out)
}

/// The bookmarks holding each item, of the projects the caller is in.
async fn bookmarks_of(
    c: &mut PgConnection,
    caller: &Caller,
    items: &[Uuid],
) -> Result<HashMap<Uuid, Vec<BookmarkId>>> {
    // the ids joined as a set: a cached generic plan of `= any($1)` goes
    // through them once per link
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "select bi.item_id, bi.bookmark_id from bookmark_items bi
           join (select distinct id from unnest($1::uuid[]) as want (id)) want
             on want.id = bi.item_id
           join bookmarks b on b.id = bi.bookmark_id
           join projects p on p.id = b.project_id
          where p.org_id = $2
            and ($3 or exists (select 1 from memberships m
                                where m.project_id = p.id and m.user_id = $4))",
    )
    .bind(items)
    .bind(caller.org.0)
    .bind(caller.admin)
    .bind(caller.user.0)
    .fetch_all(&mut *c)
    .await?;
    let mut out: HashMap<Uuid, Vec<BookmarkId>> = HashMap::new();
    for (i, b) in rows {
        out.entry(i).or_default().push(BookmarkId(b));
    }
    Ok(out)
}

/// How many of each value a filter found, in the order first found.
struct Tally<K, T> {
    at: HashMap<K, usize>,
    counts: Vec<Count<T>>,
}

impl<K: Eq + std::hash::Hash, T: Clone> Tally<K, T> {
    fn new() -> Self {
        Tally {
            at: HashMap::new(),
            counts: Vec::new(),
        }
    }

    /// One more of `value`, known by `key`.
    fn add(&mut self, key: K, value: &T) {
        match self.at.get(&key) {
            Some(&i) => self.counts[i].n += 1,
            None => {
                self.at.insert(key, self.counts.len());
                self.counts.push(Count {
                    value: value.clone(),
                    n: 1,
                });
            }
        }
    }

    /// The values the search names that found nothing, counted as none, so
    /// a tick stays in its menu.
    fn keep_named(&mut self, named: &[T], key: impl Fn(&T) -> K) {
        for v in named {
            if !self.at.contains_key(&key(v)) {
                self.at.insert(key(v), self.counts.len());
                self.counts.push(Count {
                    value: v.clone(),
                    n: 0,
                });
            }
        }
    }
}

/// A tally of values that are their own key.
fn tally<T: Copy + Eq + std::hash::Hash>() -> Tally<T, T> {
    Tally::new()
}

/// Each filter's values with how many candidates passing the other filters
/// have them: enums in their own order, the rest the most found first.
fn counts(candidates: &[Candidate], p: &Search) -> Counts {
    let (mut kinds, mut states, mut locked) = (tally(), tally(), tally());
    let (mut projects, mut bookmarks, mut changed) = (tally(), tally(), tally());
    let mut created_by: Tally<UserId, UserRef> = Tally::new();
    for cand in candidates {
        if cand.passes(p, Some(Filter::Kind)) {
            kinds.add(cand.summary.kind, &cand.summary.kind);
        }
        if cand.passes(p, Some(Filter::State)) {
            states.add(cand.state, &cand.state);
        }
        if cand.passes(p, Some(Filter::Locked)) {
            for l in &cand.locked {
                locked.add(*l, l);
            }
        }
        if cand.passes(p, Some(Filter::Project)) {
            projects.add(cand.summary.project, &cand.summary.project);
        }
        if cand.passes(p, Some(Filter::Bookmark)) {
            for b in &cand.bookmarks {
                bookmarks.add(*b, b);
            }
        }
        if cand.passes(p, Some(Filter::Changed)) {
            changed.add(cand.changed, &cand.changed);
        }
        if cand.passes(p, Some(Filter::CreatedBy))
            && let Some(u) = &cand.created_by
        {
            created_by.add(u.id, u);
        }
    }
    kinds.keep_named(&p.kinds, |v| *v);
    states.keep_named(&p.states, |v| *v);
    locked.keep_named(&p.locked, |v| *v);
    projects.keep_named(&p.projects, |v| *v);
    bookmarks.keep_named(&p.bookmarks, |v| *v);
    changed.keep_named(&p.changed, |v| *v);
    let mut k = Counts {
        kinds: kinds.counts,
        states: states.counts,
        locked: locked.counts,
        projects: projects.counts,
        bookmarks: bookmarks.counts,
        changed: changed.counts,
        created_by: created_by.counts,
    };
    const KINDS: [ItemKind; 3] = [ItemKind::Part, ItemKind::Assembly, ItemKind::Drawing];
    k.kinds
        .sort_by_key(|c| KINDS.iter().position(|x| *x == c.value));
    k.states.sort_by_key(|c| c.value);
    k.locked.sort_by_key(|c| c.value);
    k.changed.sort_by_key(|c| c.value);
    k.projects
        .sort_by(|a, b| b.n.cmp(&a.n).then(a.value.cmp(&b.value)));
    k.bookmarks
        .sort_by(|a, b| b.n.cmp(&a.n).then(a.value.cmp(&b.value)));
    k.created_by.sort_by(|a, b| {
        b.n.cmp(&a.n).then_with(|| {
            a.value
                .name
                .to_lowercase()
                .cmp(&b.value.name.to_lowercase())
        })
    });
    k
}

/// People the search names whom no candidate was made by: counted as none,
/// by name, so their tick stays.
async fn name_missing_people(
    c: &mut PgConnection,
    caller: &Caller,
    p: &Search,
    counts: &mut Vec<Count<UserRef>>,
) -> Result<()> {
    let missing: Vec<Uuid> = p
        .created_by
        .iter()
        .filter(|u| !counts.iter().any(|c| c.value.id == **u))
        .map(|u| u.0)
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let rows: Vec<(Uuid, String)> =
        sqlx::query_as("select id, name from users where id = any($1) and org_id = $2")
            .bind(&missing)
            .bind(caller.org.0)
            .fetch_all(&mut *c)
            .await?;
    for (id, name) in rows {
        counts.push(Count {
            value: UserRef {
                id: UserId(id),
                name,
            },
            n: 0,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdm_protocol::{ItemId, ProjectId, VersionId};

    fn cand(kind: ItemKind, state: ItemState, project: ProjectId) -> Candidate {
        Candidate {
            summary: ItemSummary {
                id: ItemId::new(),
                project,
                kind,
                title: String::new(),
                part_number: None,
                latest: VersionId::new(),
                main: None,
                revision: None,
                locks: Vec::new(),
                in_review: false,
                created_by: None,
                changed_at: 0,
                configurations: Vec::new(),
            },
            state,
            locked: vec![LockedBy::Nobody],
            bookmarks: Vec::new(),
            changed: Changed::Earlier,
            created_by: None,
        }
    }

    #[test]
    fn each_filter_is_counted_with_the_others_applied() {
        let (a, b) = (ProjectId::new(), ProjectId::new());
        let all = [
            cand(ItemKind::Part, ItemState::Draft, a),
            cand(ItemKind::Part, ItemState::Production, a),
            cand(ItemKind::Assembly, ItemState::Draft, b),
        ];
        let p = Search {
            kinds: vec![ItemKind::Part],
            states: vec![ItemState::Obsolete],
            ..Default::default()
        };
        let k = counts(&all, &p);
        // kinds counted against the state filter: nothing is obsolete, but
        // the tick named stays
        assert_eq!(
            k.kinds,
            [Count {
                value: ItemKind::Part,
                n: 0
            }]
        );
        // states counted against the kind filter: the two parts
        assert_eq!(
            k.states,
            [
                Count {
                    value: ItemState::Draft,
                    n: 1
                },
                Count {
                    value: ItemState::Production,
                    n: 1
                },
                Count {
                    value: ItemState::Obsolete,
                    n: 0
                },
            ]
        );
        assert!(all.iter().all(|c| !c.passes(&p, None)));
    }
}
